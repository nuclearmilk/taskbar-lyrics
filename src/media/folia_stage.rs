use crate::media::{MediaOrigin, MediaSnapshot, PlayerCommand, ProviderHint};
use futures_util::StreamExt;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::connect_async;
use tracing::{debug, info, warn};

/// Connection info written by Folia when Stage API is enabled (`electron/stageConnectionFile.cjs`).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct StageConnectionFile {
    pub version: u32,
    pub pid: u32,
    pub port: u16,
    pub base_url: String,
    pub token: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StageCurrentTrack {
    #[serde(default)]
    id: serde_json::Value,
    #[serde(default)]
    source: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    cover_url: Option<String>,
}

impl StageCurrentTrack {
    fn id_string(&self) -> String {
        match &self.id {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StageWsMessage {
    event: String,
    #[serde(default)]
    current: Option<StageCurrentTrack>,
    #[serde(default)]
    player_state: String,
    #[serde(default)]
    position_ms: Option<u64>,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    sampled_at_ms: Option<i64>,
}

/// Dynamically locate Folia's `stage/connection.json` (zero hardcoded usernames or paths).
pub fn discover_connection_file(custom_path: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }

    if let Some(roaming) = dirs::config_dir() {
        // Default userData folder for nuclearmilk/folia-mod (`productName = "Folia"`).
        let primary = roaming.join("Folia").join("stage").join("connection.json");
        if primary.is_file() {
            return Some(primary);
        }

        // Dynamic scan for renamed forks (e.g., `Folia Mod`, `folia-major`, etc.).
        if let Ok(entries) = fs::read_dir(&roaming) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.contains("folia") {
                    let candidate = entry.path().join("stage").join("connection.json");
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    None
}

pub fn read_connection_file(path: &PathBuf) -> Option<StageConnectionFile> {
    let raw = fs::read_to_string(path).ok()?;
    let parsed: StageConnectionFile = serde_json::from_str(&raw).ok()?;
    if parsed.port == 0 || parsed.token.trim().is_empty() {
        return None;
    }
    Some(parsed)
}

/// Background task that watches for Folia's Stage API connection file, maintains a live
/// WebSocket connection to `/stage/player/ws`, and forwards playback control commands.
pub async fn run_folia_stage_loop(
    custom_path: Option<String>,
    snapshot_tx: watch::Sender<Option<MediaSnapshot>>,
    mut cmd_rx: mpsc::UnboundedReceiver<PlayerCommand>,
) {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap_or_default();

    loop {
        let Some(conn_path) = discover_connection_file(custom_path.as_deref()) else {
            let _ = snapshot_tx.send(None);
            // Drain any stale commands while disconnected.
            while cmd_rx.try_recv().is_ok() {}
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        };

        let Some(conn) = read_connection_file(&conn_path) else {
            let _ = snapshot_tx.send(None);
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        };

        let ws_url = format!(
            "ws://127.0.0.1:{}/stage/player/ws?token={}",
            conn.port,
            urlencoding::encode(&conn.token)
        );

        match connect_async(&ws_url).await {
            Ok((ws_stream, _)) => {
                info!(
                    port = conn.port,
                    pid = conn.pid,
                    "Connected to Folia Stage API WebSocket"
                );
                let (_write, mut read) = ws_stream.split();
                let mut active_track: Option<StageCurrentTrack> = None;
                let mut last_is_playing = false;
                let mut last_position_ms: u64 = 0;
                let mut last_duration_ms: u64 = 0;

                loop {
                    tokio::select! {
                        msg = read.next() => {
                            match msg {
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) => {
                                    if let Ok(ev) = serde_json::from_str::<StageWsMessage>(&text) {
                                        let is_playing = ev.player_state.eq_ignore_ascii_case("PLAYING");
                                        let sampled_at = ev.sampled_at_ms.unwrap_or(0);

                                        match ev.event.as_str() {
                                            "STATUS" => {
                                                active_track = ev.current;
                                                last_is_playing = is_playing;
                                                last_position_ms = ev.position_ms.unwrap_or(0);
                                                last_duration_ms = ev.duration_ms
                                                    .or_else(|| active_track.as_ref().map(|t| t.duration_ms))
                                                    .unwrap_or(0);
                                            }
                                            "TRACK_CHANGED" => {
                                                active_track = ev.current;
                                                last_is_playing = is_playing;
                                                last_position_ms = ev.position_ms.unwrap_or(0);
                                                last_duration_ms = ev.duration_ms
                                                    .or_else(|| active_track.as_ref().map(|t| t.duration_ms))
                                                    .unwrap_or(0);
                                            }
                                            "PLAYBACK_UPDATED" => {
                                                last_is_playing = is_playing;
                                                if let Some(pos) = ev.position_ms {
                                                    last_position_ms = pos;
                                                }
                                                if let Some(dur) = ev.duration_ms {
                                                    if dur > 0 {
                                                        last_duration_ms = dur;
                                                    }
                                                }
                                            }
                                            _ => continue,
                                        }

                                        let snap = active_track.as_ref().and_then(|t| {
                                            if t.title.trim().is_empty() {
                                                return None;
                                            }
                                            let dur = if last_duration_ms > 0 { last_duration_ms } else { t.duration_ms };
                                            let id_str = t.id_string();
                                            let provider_hint = if !t.source.is_empty() && !id_str.is_empty() {
                                                Some(ProviderHint {
                                                    provider: t.source.clone(),
                                                    track_id: id_str,
                                                })
                                            } else {
                                                None
                                            };
                                            let resolved_cover = t.cover_url.as_deref().and_then(|raw| {
                                                let trimmed = raw.trim();
                                                if trimmed.is_empty() {
                                                    None
                                                } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                                                    Some(trimmed.to_string())
                                                } else if trimmed.starts_with('/') {
                                                    Some(format!("{}{}", conn.base_url.trim_end_matches('/'), trimmed))
                                                } else {
                                                    None
                                                }
                                            });
                                            Some(MediaSnapshot {
                                                origin: MediaOrigin::FoliaStage,
                                                title: t.title.trim().to_string(),
                                                artist: t.artist.trim().to_string(),
                                                album: t.album.trim().to_string(),
                                                duration_ms: dur,
                                                position_ms: last_position_ms,
                                                sampled_at_epoch_ms: sampled_at,
                                                received_at: Instant::now(),
                                                is_playing: last_is_playing,
                                                has_timeline: dur > 0 || ev.position_ms.is_some(),
                                                can_seek: true,
                                                provider_hint,
                                                cover_url: resolved_cover,
                                                artwork: None,
                                            })
                                        });
                                        let _ = snapshot_tx.send(snap);
                                    }
                                }
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Close(_))) | None => {
                                    info!("Folia Stage API WebSocket closed");
                                    break;
                                }
                                Some(Err(e)) => {
                                    warn!("Folia Stage API WebSocket error: {e}");
                                    break;
                                }
                                _ => {}
                            }
                        }
                        Some(cmd) = cmd_rx.recv() => {
                            let body = match cmd {
                                PlayerCommand::TogglePlayPause => {
                                    let action = if last_is_playing { "pause" } else { "resume" };
                                    serde_json::json!({ "action": action })
                                }
                                PlayerCommand::Next => serde_json::json!({ "action": "next" }),
                                PlayerCommand::Previous => serde_json::json!({ "action": "prev" }),
                                PlayerCommand::SeekMs(ms) => {
                                    serde_json::json!({ "action": "seek", "positionMs": ms })
                                }
                            };
                            let url = format!("{}/stage/player/control", conn.base_url.trim_end_matches('/'));
                            let res = http
                                .post(&url)
                                .bearer_auth(&conn.token)
                                .json(&body)
                                .send()
                                .await;
                            if let Err(e) = res {
                                debug!("Folia Stage control command failed: {e}");
                            }
                        }
                    }
                }
            }
            Err(e) => {
                debug!("Folia Stage API not reachable ({e}); will retry");
            }
        }

        let _ = snapshot_tx.send(None);
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stage_status_message() {
        let json = r#"{
            "event": "STATUS",
            "playbackContext": "normal-playback",
            "current": {
                "id": 186016,
                "source": "netease",
                "title": "晴天",
                "artist": "周杰伦",
                "album": "叶惠美",
                "durationMs": 269000,
                "coverUrl": null
            },
            "playerState": "PLAYING",
            "positionMs": 42500,
            "durationMs": 269000,
            "sampledAtMs": 1733000000000
        }"#;
        let msg: StageWsMessage = serde_json::from_str(json).unwrap();
        assert_eq!(msg.event, "STATUS");
        let cur = msg.current.unwrap();
        assert_eq!(cur.id_string(), "186016");
        assert_eq!(cur.source, "netease");
        assert_eq!(cur.title, "晴天");
        assert_eq!(msg.position_ms, Some(42500));
    }
}
