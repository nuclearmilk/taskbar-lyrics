use crate::media::players::{pick_session, SessionCandidate};
use crate::media::{MediaOrigin, MediaSnapshot, PlayerCommand};
use std::sync::{mpsc as std_mpsc, Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tracing::{debug, info, warn};

/// Windows FILETIME ticks (100ns) between 1601-01-01 and 1970-01-01.
const WIN_TO_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

fn win_datetime_to_epoch_ms(universal_time: i64) -> i64 {
    if universal_time <= WIN_TO_UNIX_EPOCH_TICKS {
        return 0;
    }
    (universal_time - WIN_TO_UNIX_EPOCH_TICKS) / 10_000
}

fn timespan_to_ms(duration_ticks: i64) -> u64 {
    if duration_ticks <= 0 {
        0
    } else {
        (duration_ticks / 10_000) as u64
    }
}

/// Starts a dedicated WinRT MTA worker thread that monitors Windows SMTC sessions
/// (works on Windows 10 1809+ and Windows 11).
pub fn spawn_smtc_worker(
    preferred_source: Arc<RwLock<String>>,
    snapshot_tx: watch::Sender<Option<MediaSnapshot>>,
) -> std_mpsc::Sender<PlayerCommand> {
    let (cmd_tx, cmd_rx) = std_mpsc::channel::<PlayerCommand>();

    std::thread::Builder::new()
        .name("smtc-worker".to_string())
        .spawn(move || {
            #[cfg(windows)]
            run_smtc_thread(preferred_source, snapshot_tx, cmd_rx);
            #[cfg(not(windows))]
            {
                let _ = (preferred_source, snapshot_tx, cmd_rx);
            }
        })
        .expect("failed to spawn SMTC worker thread");

    cmd_tx
}

#[cfg(windows)]
fn run_smtc_thread(
    preferred_source: Arc<RwLock<String>>,
    snapshot_tx: watch::Sender<Option<MediaSnapshot>>,
    cmd_rx: std_mpsc::Receiver<PlayerCommand>,
) {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut cached_thumb_key = String::new();
    let mut cached_artwork: Option<crate::ui::monet::ArtworkData> = None;
    let mut thumb_attempts: u8 = 0;

    loop {
        if manager.is_none() {
            match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.get())
            {
                Ok(m) => {
                    info!("Connected to Windows SMTC SessionManager");
                    manager = Some(m);
                }
                Err(e) => {
                    warn!("Failed to request Windows SMTC manager: {e}");
                    let _ = snapshot_tx.send(None);
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            }
        }

        let Some(ref mgr) = manager else {
            continue;
        };

        let pref = preferred_source
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "auto".to_string());

        let selected = select_smtc_session(mgr, &pref);

        // Process any queued user playback commands immediately against the chosen session.
        while let Ok(cmd) = cmd_rx.try_recv() {
            if let Some(ref session) = selected {
                execute_smtc_command(session, cmd);
            }
        }

        let snapshot = selected.as_ref().and_then(|s| {
            read_session_snapshot(
                s,
                &mut cached_thumb_key,
                &mut cached_artwork,
                &mut thumb_attempts,
            )
        });
        if snapshot_tx.send(snapshot).is_err() {
            break;
        }

        // Wait up to 350ms or wake immediately on a playback command.
        match cmd_rx.recv_timeout(Duration::from_millis(350)) {
            Ok(cmd) => {
                if let Some(ref session) = select_smtc_session(mgr, &pref) {
                    execute_smtc_command(session, cmd);
                }
            }
            Err(std_mpsc::RecvTimeoutError::Timeout) => {}
            Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    unsafe {
        CoUninitialize();
    }

    fn select_smtc_session(
        mgr: &GlobalSystemMediaTransportControlsSessionManager,
        preference: &str,
    ) -> Option<GlobalSystemMediaTransportControlsSession> {
        let sessions_view = mgr.GetSessions().ok()?;
        let count = sessions_view.Size().ok()? as usize;
        if count == 0 {
            return None;
        }

        let current_app_id = mgr
            .GetCurrentSession()
            .ok()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|h| h.to_string())
            .unwrap_or_default();

        let mut sessions = Vec::with_capacity(count);
        let mut candidates = Vec::with_capacity(count);

        for i in 0..count {
            let Ok(session) = sessions_view.GetAt(i as u32) else {
                continue;
            };
            let app_id = session
                .SourceAppUserModelId()
                .map(|h| h.to_string())
                .unwrap_or_default();
            let is_playing = session
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
                .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);
            let has_timeline = session
                .GetTimelineProperties()
                .map(|tl| {
                    let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
                    let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                    end > start
                })
                .unwrap_or(false);

            let idx = sessions.len();
            candidates.push(SessionCandidate {
                index: idx,
                app_id: app_id.clone(),
                is_current: !current_app_id.is_empty() && app_id == current_app_id,
                is_playing,
                has_timeline,
            });
            sessions.push(session);
        }

        let picked = pick_session(&candidates, preference)?;
        sessions.into_iter().nth(picked)
    }

    fn read_session_snapshot(
        session: &GlobalSystemMediaTransportControlsSession,
        cached_thumb_key: &mut String,
        cached_artwork: &mut Option<crate::ui::monet::ArtworkData>,
        thumb_attempts: &mut u8,
    ) -> Option<MediaSnapshot> {
        let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        let title = props.Title().ok()?.to_string();
        let title = title.trim().to_string();
        if title.is_empty() {
            return None;
        }
        let artist = props
            .Artist()
            .ok()
            .map(|h| h.to_string().trim().to_string())
            .unwrap_or_default();
        let album = props
            .AlbumTitle()
            .ok()
            .map(|h| h.to_string().trim().to_string())
            .unwrap_or_default();
        let app_id = session
            .SourceAppUserModelId()
            .ok()
            .map(|h| h.to_string())
            .unwrap_or_default();

        // Extract dual HSL colors + 32x32 BGRA icon from SMTC thumbnail once per song (lazy retries for late covers).
        let thumb_key = format!("{app_id}|{title}|{artist}");
        if *cached_thumb_key != thumb_key {
            *cached_thumb_key = thumb_key;
            *cached_artwork = None;
            *thumb_attempts = 0;
        }
        if cached_artwork.is_none() && *thumb_attempts < 6 {
            *thumb_attempts += 1;
            if let Some(bytes) = read_thumbnail_bytes(&props) {
                if let Some(art) = crate::ui::monet::extract_artwork_from_image_bytes(&bytes) {
                    debug!(title = %title, dual = ?art.dual_colors, "Extracted Lyricon cover & dual colors from SMTC");
                    *cached_artwork = Some(art);
                }
            }
        }

        let playback_info = session.GetPlaybackInfo().ok();
        let is_playing = playback_info
            .as_ref()
            .and_then(|i| i.PlaybackStatus().ok())
            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);
        let can_seek = playback_info
            .as_ref()
            .and_then(|i| i.Controls().ok())
            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
            .unwrap_or(false);

        let (duration_ms, position_ms, sampled_at_epoch_ms, has_timeline) =
            match session.GetTimelineProperties() {
                Ok(tl) => {
                    let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
                    let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                    let pos = tl.Position().map(|t| t.Duration).unwrap_or(0);
                    let updated = tl.LastUpdatedTime().map(|t| t.UniversalTime).unwrap_or(0);
                    let dur_ticks = end - start;
                    let has_tl = dur_ticks > 0;
                    (
                        if has_tl { timespan_to_ms(dur_ticks) } else { 0 },
                        timespan_to_ms(pos - start),
                        win_datetime_to_epoch_ms(updated),
                        has_tl,
                    )
                }
                Err(_) => (0, 0, 0, false),
            };

        Some(MediaSnapshot {
            origin: MediaOrigin::Smtc { app_id },
            title,
            artist,
            album,
            duration_ms,
            position_ms,
            sampled_at_epoch_ms,
            received_at: Instant::now(),
            is_playing,
            has_timeline,
            can_seek,
            provider_hint: None,
            cover_url: None,
            artwork: cached_artwork.clone(),
        })
    }

    fn read_thumbnail_bytes(
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<Vec<u8>> {
        use windows::Storage::Streams::DataReader;

        let thumb = props.Thumbnail().ok()?;
        let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 10_000_000 {
            return None;
        }
        let size_u32 = size as u32;
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let loaded = reader.LoadAsync(size_u32).ok()?.get().ok()?;
        if loaded == 0 {
            return None;
        }
        let mut buf = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut buf).ok()?;
        Some(buf)
    }

    fn execute_smtc_command(
        session: &GlobalSystemMediaTransportControlsSession,
        cmd: PlayerCommand,
    ) {
        let res = match cmd {
            PlayerCommand::TogglePlayPause => session.TryTogglePlayPauseAsync().and_then(|o| o.get()),
            PlayerCommand::Next => session.TrySkipNextAsync().and_then(|o| o.get()),
            PlayerCommand::Previous => session.TrySkipPreviousAsync().and_then(|o| o.get()),
            PlayerCommand::SeekMs(ms) => {
                let ticks = (ms as i64) * 10_000;
                session.TryChangePlaybackPositionAsync(ticks).and_then(|o| o.get())
            }
        };
        if let Err(e) = res {
            debug!("SMTC command {cmd:?} failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_windows_filetime_to_unix_ms() {
        assert_eq!(win_datetime_to_epoch_ms(0), 0);
        // 1970-01-01T00:00:01Z = WIN_TO_UNIX_EPOCH_TICKS + 10_000_000
        assert_eq!(
            win_datetime_to_epoch_ms(WIN_TO_UNIX_EPOCH_TICKS + 10_000_000),
            1_000
        );
    }
}
