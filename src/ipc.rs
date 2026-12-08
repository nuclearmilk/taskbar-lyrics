//! Direct host-pipe IPC mode (`--folia-ipc`) for deep Folia integration.
//!
//! When launched with `--folia-ipc`, `taskbar-lyrics.exe` reads newline-delimited JSON commands
//! from `stdin` (track metadata, already-parsed word-by-word lyrics & translations, playback clock,
//! base64/URL cover art, and live config patches) and writes newline-delimited JSON events to
//! `stdout` (`ready`, `config_changed`, `control`, `pong`, `already_running`).
//!
//! When `stdin` hits EOF (e.g. parent Folia exits or crashes), the sidecar immediately shuts down
//! so no orphan process is ever left behind.

use crate::config::AppConfig;
use crate::lyrics::{LyricDocument, LyricLine, LyricWord};
use crate::media::{MediaOrigin, MediaSnapshot, PlayerCommand, ProviderHint};
use crate::ui::monet::extract_artwork_from_image_bytes;
use crate::ui::{SharedState, UiControl};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

static STDOUT_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliOptions {
    pub folia_ipc: bool,
    pub config_path: Option<PathBuf>,
}

impl CliOptions {
    pub fn parse<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut opts = Self::default();
        let mut iter = args.into_iter().skip(1);
        while let Some(arg) = iter.next() {
            let s = arg.as_ref();
            if s == "--folia-ipc" {
                opts.folia_ipc = true;
            } else if s == "--config" {
                if let Some(val) = iter.next() {
                    let trimmed = val.as_ref().trim();
                    if !trimmed.is_empty() {
                        opts.config_path = Some(PathBuf::from(trimmed));
                    }
                }
            } else if let Some(val) = s.strip_prefix("--config=") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    opts.config_path = Some(PathBuf::from(trimmed));
                }
            }
        }
        opts
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct IpcTrack {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub cover_base64: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IpcLyricWord {
    pub start_ms: u64,
    #[serde(default)]
    pub end_ms: u64,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IpcLyricLine {
    pub start_ms: u64,
    #[serde(default)]
    pub end_ms: u64,
    pub text: String,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub words: Vec<IpcLyricWord>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InboundMessage {
    State {
        #[serde(default)]
        playing: bool,
        #[serde(default)]
        position_ms: u64,
        #[serde(default)]
        duration_ms: u64,
        #[serde(default)]
        offset_ms: Option<i64>,
        #[serde(default)]
        sampled_at_epoch_ms: Option<i64>,
        #[serde(default)]
        has_track: Option<bool>,
        #[serde(default)]
        track: Option<IpcTrack>,
    },
    Lyrics {
        #[serde(default)]
        track_id: Option<String>,
        #[serde(default)]
        is_synced: Option<bool>,
        #[serde(default)]
        lines: Vec<IpcLyricLine>,
    },
    Config {
        patch: serde_json::Value,
    },
    Ping,
    Shutdown,
}

#[derive(Debug, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum OutboundEvent<'a> {
    Ready {
        pid: u32,
        config: &'a AppConfig,
    },
    ConfigChanged {
        config: &'a AppConfig,
    },
    Control {
        action: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        position_ms: Option<u64>,
    },
    Pong,
    AlreadyRunning,
}

fn emit_json_line<T: Serialize>(payload: &T) {
    let Ok(line) = serde_json::to_string(payload) else {
        return;
    };
    let lock = STDOUT_LOCK.get_or_init(|| Mutex::new(()));
    if let Ok(_guard) = lock.lock() {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

pub fn emit_ready(config: &AppConfig) {
    emit_json_line(&OutboundEvent::Ready {
        pid: std::process::id(),
        config,
    });
}

pub fn emit_config_changed(config: &AppConfig) {
    emit_json_line(&OutboundEvent::ConfigChanged { config });
}

pub fn emit_control(cmd: PlayerCommand) {
    let (action, position_ms) = match cmd {
        PlayerCommand::TogglePlayPause => ("toggle_play_pause", None),
        PlayerCommand::Next => ("next", None),
        PlayerCommand::Previous => ("previous", None),
        PlayerCommand::SeekMs(ms) => ("seek", Some(ms)),
    };
    emit_json_line(&OutboundEvent::Control {
        action,
        position_ms,
    });
}

pub fn emit_pong() {
    emit_json_line(&OutboundEvent::Pong);
}

pub fn emit_already_running() {
    emit_json_line(&OutboundEvent::AlreadyRunning);
}

/// Merge a partial JSON object patch onto an existing `AppConfig`.
pub fn apply_config_patch(
    current: &AppConfig,
    patch: &serde_json::Value,
) -> Result<AppConfig, String> {
    let Some(patch_obj) = patch.as_object() else {
        return Err("config patch must be a JSON object".to_string());
    };
    let mut base = serde_json::to_value(current).map_err(|e| e.to_string())?;
    let Some(base_obj) = base.as_object_mut() else {
        return Err("failed to serialize base config as object".to_string());
    };
    for (k, v) in patch_obj {
        if base_obj.contains_key(k) {
            base_obj.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value::<AppConfig>(base).map_err(|e| e.to_string())
}

/// Convert IPC lyric payload directly into a `LyricDocument` without re-parsing or network lookup.
pub fn build_lyric_document(lines: Vec<IpcLyricLine>, is_synced: Option<bool>) -> Option<LyricDocument> {
    if lines.is_empty() {
        return None;
    }

    let mut parsed_lines: Vec<LyricLine> = lines
        .into_iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| {
            let words: Vec<LyricWord> = l
                .words
                .into_iter()
                .map(|w| {
                    let duration_ms = w
                        .duration_ms
                        .unwrap_or_else(|| w.end_ms.saturating_sub(w.start_ms));
                    LyricWord {
                        start_ms: w.start_ms,
                        duration_ms,
                        text: w.text,
                    }
                })
                .collect();
            let translation = l
                .translation
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            LyricLine {
                start_ms: l.start_ms,
                end_ms: l.end_ms,
                text: l.text,
                words,
                translation,
            }
        })
        .collect();

    if parsed_lines.is_empty() {
        return None;
    }

    parsed_lines.sort_by_key(|l| l.start_ms);

    // Fill missing end_ms from next line's start_ms so line progress sweeps smoothly.
    for i in 0..parsed_lines.len() {
        if parsed_lines[i].end_ms <= parsed_lines[i].start_ms {
            let next_start = parsed_lines
                .get(i + 1)
                .map(|next| next.start_ms)
                .filter(|&s| s > parsed_lines[i].start_ms);
            parsed_lines[i].end_ms =
                next_start.unwrap_or_else(|| parsed_lines[i].start_ms.saturating_add(4500));
        }
    }

    let synced = is_synced.unwrap_or_else(|| {
        parsed_lines.len() > 1 || parsed_lines.iter().any(|l| l.start_ms > 0 || !l.words.is_empty())
    });

    Some(LyricDocument {
        source_name: "Folia".to_string(),
        lines: parsed_lines,
        is_synced: synced,
    })
}

/// Minimal RFC 4648 base64 decoder (supports optional `data:...;base64,` URI prefix).
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let raw = match input.split_once(";base64,") {
        Some((_, b64)) => b64,
        None => input,
    };
    let mut out = Vec::with_capacity(raw.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;

    for b in raw.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1u32 << bits).saturating_sub(1);
        }
    }
    Some(out)
}

/// Start the Folia direct-IPC runtime:
/// - reads JSONL messages from `stdin` on a dedicated blocking thread,
/// - routes `state` / `lyrics` / `artwork` updates into `SharedState`,
/// - forwards `config` patches & `shutdown` (including stdin EOF) to `ui_ctrl_tx`,
/// - forwards `PlayerCommand` from `cmd_rx` out to `stdout`.
pub fn start_folia_ipc_bridge(
    rt_handle: tokio::runtime::Handle,
    shared: SharedState,
    mut cmd_rx: mpsc::UnboundedReceiver<PlayerCommand>,
    ui_ctrl_tx: mpsc::UnboundedSender<UiControl>,
) {
    // Outbound playback control forwarder (tray/click -> Folia main process -> renderer).
    rt_handle.spawn(async move {
        while let Some(cmd) = cmd_rx.recv().await {
            emit_control(cmd);
        }
    });

    // Inbound message channel from blocking stdin reader -> async handler.
    let (in_tx, mut in_rx) = mpsc::unbounded_channel::<InboundMessage>();
    let ui_eof_tx = ui_ctrl_tx.clone();

    std::thread::Builder::new()
        .name("folia-ipc-stdin".to_string())
        .spawn(move || {
            let stdin = io::stdin();
            let mut reader = io::BufReader::new(stdin.lock());
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        info!("Folia IPC stdin reached EOF; shutting down sidecar.");
                        let _ = ui_eof_tx.send(UiControl::Shutdown);
                        break;
                    }
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<InboundMessage>(trimmed) {
                            Ok(msg) => {
                                if in_tx.send(msg).is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                warn!("Failed to parse Folia IPC message: {e}");
                            }
                        }
                    }
                    Err(e) => {
                        warn!("Folia IPC stdin read error ({e}); shutting down sidecar.");
                        let _ = ui_eof_tx.send(UiControl::Shutdown);
                        break;
                    }
                }
            }
        })
        .expect("failed to spawn folia-ipc-stdin thread");

    // Async processor for state, lyrics, artwork, and config patches.
    rt_handle.spawn(async move {
        let cover_http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default();

        let mut last_track_id = String::new();
        let mut last_cover_sig = String::new();
        let mut active_cover_fetch: Option<tokio::task::JoinHandle<()>> = None;

        while let Some(msg) = in_rx.recv().await {
            match msg {
                InboundMessage::Ping => {
                    emit_pong();
                }
                InboundMessage::Shutdown => {
                    info!("Received explicit shutdown command from Folia host.");
                    let _ = ui_ctrl_tx.send(UiControl::Shutdown);
                    break;
                }
                InboundMessage::Config { patch } => {
                    let _ = ui_ctrl_tx.send(UiControl::ApplyConfigPatch(patch));
                }
                InboundMessage::Lyrics {
                    track_id,
                    is_synced,
                    lines,
                } => {
                    let doc = build_lyric_document(lines, is_synced);
                    let line_count = doc.as_ref().map(|d| d.lines.len()).unwrap_or(0);
                    if let Ok(mut st) = shared.write() {
                        // Ignore stale lyrics if a track_id was specified and does not match the current track.
                        let id_matches = match (&track_id, &st.snapshot) {
                            (Some(id), Some(snap)) if !id.is_empty() => snap
                                .provider_hint
                                .as_ref()
                                .map(|h| h.track_id == *id)
                                .unwrap_or(true),
                            _ => true,
                        };
                        if id_matches {
                            st.lyrics = doc;
                            st.lyrics_loading = false;
                        }
                    }
                    debug!(lines = line_count, "Updated direct lyrics from Folia IPC");
                }
                InboundMessage::State {
                    playing,
                    position_ms,
                    duration_ms,
                    offset_ms,
                    sampled_at_epoch_ms,
                    has_track,
                    track,
                } => {
                    let now = Instant::now();
                    if has_track == Some(false) {
                        last_track_id.clear();
                        last_cover_sig.clear();
                        if let Some(h) = active_cover_fetch.take() {
                            h.abort();
                        }
                        if let Ok(mut st) = shared.write() {
                            st.snapshot = None;
                            st.lyrics = None;
                            st.lyrics_loading = false;
                            st.artwork = None;
                            st.host_offset_ms = 0;
                            st.clock.reset();
                        }
                        continue;
                    }

                    let mut track_changed = false;
                    let mut next_cover_b64: Option<String> = None;
                    let mut next_cover_url: Option<String> = None;
                    let mut expected_track_key = String::new();

                    if let Ok(mut st) = shared.write() {
                        if let Some(off) = offset_ms {
                            st.host_offset_ms = off;
                        }

                        if let Some(t) = track {
                            let id_or_sig = if !t.id.is_empty() {
                                t.id.clone()
                            } else {
                                format!("{}|{}|{}", t.title, t.artist, t.album)
                            };
                            track_changed = id_or_sig != last_track_id;
                            if track_changed {
                                last_track_id = id_or_sig.clone();
                                st.lyrics = None;
                                st.lyrics_loading = false;
                                st.artwork = None;
                            }

                            let cover_sig = t
                                .cover_base64
                                .as_deref()
                                .map(|s| format!("b64:{}:{}", s.len(), &s[..s.len().min(32)]))
                                .or_else(|| t.cover_url.clone())
                                .unwrap_or_default();
                            if !cover_sig.is_empty() && (track_changed || cover_sig != last_cover_sig) {
                                last_cover_sig = cover_sig;
                                next_cover_b64 = t.cover_base64.clone();
                                next_cover_url = t.cover_url.clone();
                            } else if cover_sig.is_empty() && track_changed {
                                last_cover_sig.clear();
                            }

                            let snap = MediaSnapshot {
                                origin: MediaOrigin::FoliaIpc,
                                title: t.title,
                                artist: t.artist,
                                album: t.album,
                                duration_ms,
                                position_ms,
                                sampled_at_epoch_ms: sampled_at_epoch_ms.unwrap_or(0),
                                received_at: now,
                                is_playing: playing,
                                has_timeline: true,
                                can_seek: true,
                                provider_hint: Some(ProviderHint {
                                    provider: "folia".to_string(),
                                    track_id: id_or_sig,
                                }),
                                cover_url: t.cover_url,
                                artwork: st.artwork.clone(),
                            };
                            expected_track_key = snap.track_key();
                            st.snapshot = Some(snap);
                        } else if let Some(ref mut snap) = st.snapshot {
                            snap.is_playing = playing;
                            snap.position_ms = position_ms;
                            if duration_ms > 0 {
                                snap.duration_ms = duration_ms;
                            }
                            snap.sampled_at_epoch_ms = sampled_at_epoch_ms.unwrap_or(0);
                            snap.received_at = now;
                            expected_track_key = snap.track_key();
                        }

                        if st.snapshot.is_some() {
                            st.clock.apply_report(
                                position_ms,
                                duration_ms,
                                sampled_at_epoch_ms.unwrap_or(0),
                                playing,
                                true,
                                track_changed,
                                now,
                            );
                        }
                    }

                    // Decode base64 cover or fetch HTTP(S) cover asynchronously.
                    if next_cover_b64.is_some() || next_cover_url.is_some() {
                        if let Some(h) = active_cover_fetch.take() {
                            h.abort();
                        }
                        let state_ref = Arc::clone(&shared);
                        let http = cover_http.clone();
                        active_cover_fetch = Some(tokio::spawn(async move {
                            let bytes = if let Some(b64) = next_cover_b64 {
                                decode_base64(&b64)
                            } else if let Some(url) = next_cover_url {
                                if url.starts_with("http://") || url.starts_with("https://") {
                                    match http.get(&url).send().await {
                                        Ok(resp) if resp.status().is_success() => {
                                            resp.bytes().await.ok().map(|b| b.to_vec())
                                        }
                                        _ => None,
                                    }
                                } else {
                                    None
                                }
                            } else {
                                None
                            };

                            if let Some(raw_bytes) = bytes {
                                if let Some(art) = extract_artwork_from_image_bytes(&raw_bytes) {
                                    if let Ok(mut st) = state_ref.write() {
                                        let still_same = st
                                            .snapshot
                                            .as_ref()
                                            .map(|s| s.track_key() == expected_track_key)
                                            .unwrap_or(false);
                                        if still_same {
                                            st.artwork = Some(art);
                                        }
                                    }
                                }
                            }
                        }));
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ColorStyle, CoverIconMode, TextAlignment};

    #[test]
    fn parses_cli_flags() {
        let opts = CliOptions::parse(["taskbar-lyrics.exe", "--folia-ipc", "--config", "C:\\tmp\\cfg.json"]);
        assert!(opts.folia_ipc);
        assert_eq!(opts.config_path, Some(PathBuf::from("C:\\tmp\\cfg.json")));

        let opts2 = CliOptions::parse(["taskbar-lyrics.exe", "--config=custom.json"]);
        assert!(!opts2.folia_ipc);
        assert_eq!(opts2.config_path, Some(PathBuf::from("custom.json")));
    }

    #[test]
    fn applies_partial_config_patch_cleanly() {
        let base = AppConfig::default();
        let patch = serde_json::json!({
            "show_translation": true,
            "text_alignment": "left",
            "cover_icon_mode": "inline_left",
            "color_style": "aurora_prism",
            "secondary_color_style": "monet_dynamic",
            "secondary_karaoke_sweep": true,
            "unknown_ignored_field": 123
        });
        let merged = apply_config_patch(&base, &patch).unwrap();
        assert!(merged.show_translation);
        assert_eq!(merged.text_alignment, TextAlignment::Left);
        assert_eq!(merged.cover_icon_mode, CoverIconMode::InlineLeft);
        assert_eq!(merged.color_style, ColorStyle::AuroraPrism);
        assert_eq!(merged.secondary_color_style, ColorStyle::MonetDynamic);
        assert!(merged.secondary_karaoke_sweep);
        // Untouched fields stay intact.
        assert_eq!(merged.font_family, base.font_family);
    }

    #[test]
    fn builds_word_by_word_lyric_document_from_ipc() {
        let msg: InboundMessage = serde_json::from_str(
            r#"{"type":"lyrics","track_id":"song-1","is_synced":true,"lines":[
                {"start_ms":1000,"end_ms":4000,"text":"Hello world","translation":"你好世界","words":[
                    {"start_ms":1000,"end_ms":2000,"text":"Hello "},
                    {"start_ms":2000,"end_ms":4000,"text":"world"}
                ]}
            ]}"#,
        )
        .unwrap();

        let InboundMessage::Lyrics { lines, is_synced, .. } = msg else {
            panic!("expected Lyrics message");
        };
        let doc = build_lyric_document(lines, is_synced).unwrap();
        assert!(doc.is_synced);
        let active = doc.at(3000).unwrap();
        assert_eq!(active.text, "Hello world");
        assert_eq!(active.translation.as_deref(), Some("你好世界"));
        assert!(active.has_word_timing);
        // "Hello " (6) + half of "world" (2.5) = 8.5
        assert!((active.sung_utf16_pos - 8.5).abs() < 0.05);
    }

    #[test]
    fn decodes_base64_and_data_uri() {
        assert_eq!(decode_base64("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(
            decode_base64("data:image/png;base64,Rm9saWE=").unwrap(),
            b"Folia"
        );
    }
}
