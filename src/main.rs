#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod ipc;
mod lyrics;
mod media;
mod ui;

use crate::config::AppConfig;
use crate::ipc::CliOptions;
use crate::lyrics::provider::LyricsProvider;
use crate::media::coordinator::MediaCoordinator;
use crate::media::PlayerCommand;
use crate::ui::{SharedState, UiControl};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;
use tracing::{info, warn};

fn init_logging() {
    let log_dir = dirs::cache_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("TaskbarLyrics");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("taskbar-lyrics.log");

    // Capture any unexpected panic into the log file so GUI-subsystem crashes are always diagnosable.
    let panic_log_path = log_path.clone();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&panic_log_path)
        {
            let _ = writeln!(f, "[PANIC] {info}");
        }
    }));

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_target(false)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_target(false)
            .init();
    }
}

#[cfg(windows)]
fn acquire_single_instance_lock() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\TaskbarLyricsRustSingleInstance")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return None;
        }
        Some(handle)
    }
}

fn main() {
    init_logging();

    let cli = CliOptions::parse(std::env::args());
    if let Some(ref cfg_path) = cli.config_path {
        AppConfig::set_custom_config_path(cfg_path.clone());
    }

    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_lock() {
        Some(h) => h,
        None => {
            info!("Another Taskbar Lyrics instance is already running; exiting duplicate launch.");
            if cli.folia_ipc {
                ipc::emit_already_running();
            }
            return;
        }
    };

    let config = AppConfig::load();
    info!(
        config_path = %AppConfig::config_path().display(),
        folia_ipc = cli.folia_ipc,
        "Starting Taskbar Lyrics"
    );

    let shared: SharedState = Arc::new(std::sync::RwLock::new(Default::default()));
    let (refresh_tx, mut refresh_rx) = mpsc::unbounded_channel::<()>();

    // Start Tokio async runtime on background threads.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("failed to build Tokio runtime");

    let (cmd_tx, ui_ctrl_rx) = if cli.folia_ipc {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<PlayerCommand>();
        let (ui_ctrl_tx, ui_ctrl_rx) = mpsc::unbounded_channel::<UiControl>();
        ipc::start_folia_ipc_bridge(rt.handle().clone(), Arc::clone(&shared), cmd_rx, ui_ctrl_tx);
        ipc::emit_ready(&config);
        (cmd_tx, Some(ui_ctrl_rx))
    } else {
        let (cmd_tx, mut active_rx) = {
            let _guard = rt.enter();
            let coord = MediaCoordinator::start(&config);
            (coord.command_tx, coord.active_rx)
        };

        let shared_bg = Arc::clone(&shared);
        let lookup_other = config.lookup_other_players;
        let provider = LyricsProvider::new();
        let cover_http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default();

        rt.spawn(async move {
            let mut last_track_key = String::new();
            let mut last_cover_url = String::new();
            let mut active_fetch: Option<tokio::task::JoinHandle<()>> = None;
            let mut active_cover_fetch: Option<tokio::task::JoinHandle<()>> = None;

            loop {
                let mut force_refresh = false;

                tokio::select! {
                    res = active_rx.changed() => {
                        if res.is_err() {
                            break;
                        }
                    }
                    Some(()) = refresh_rx.recv() => {
                        force_refresh = true;
                    }
                }

                let snap_opt = active_rx.borrow().clone();
                let now = Instant::now();

                match snap_opt {
                    None => {
                        last_track_key.clear();
                        last_cover_url.clear();
                        if let Some(handle) = active_fetch.take() {
                            handle.abort();
                        }
                        if let Some(handle) = active_cover_fetch.take() {
                            handle.abort();
                        }
                        if let Ok(mut st) = shared_bg.write() {
                            st.snapshot = None;
                            st.lyrics = None;
                            st.lyrics_loading = false;
                            st.artwork = None;
                            st.clock.reset();
                        }
                    }
                    Some(snap) => {
                        let key = snap.track_key();
                        let track_changed = key != last_track_key;

                        if let Ok(mut st) = shared_bg.write() {
                            st.clock.apply_report(
                                snap.position_ms,
                                snap.duration_ms,
                                snap.sampled_at_epoch_ms,
                                snap.is_playing,
                                snap.has_timeline,
                                track_changed,
                                now,
                            );
                            st.snapshot = Some(snap.clone());
                            if track_changed {
                                st.artwork = snap.artwork.clone();
                            } else if snap.artwork.is_some() {
                                st.artwork = snap.artwork.clone();
                            }
                            if track_changed || force_refresh {
                                st.lyrics = None;
                                st.lyrics_loading = true;
                            }
                        }

                        // Async cover & dual-color extraction when Folia Stage API provides a cover_url.
                        if let Some(ref url) = snap.cover_url {
                            if track_changed || *url != last_cover_url {
                                last_cover_url = url.clone();
                                if let Some(handle) = active_cover_fetch.take() {
                                    handle.abort();
                                }
                                let http = cover_http.clone();
                                let url_owned = url.clone();
                                let state_ref = Arc::clone(&shared_bg);
                                let expected_key = key.clone();
                                active_cover_fetch = Some(tokio::spawn(async move {
                                    if let Ok(resp) = http.get(&url_owned).send().await {
                                        if resp.status().is_success() {
                                            if let Ok(bytes) = resp.bytes().await {
                                                if let Some(art) =
                                                    crate::ui::monet::extract_artwork_from_image_bytes(&bytes)
                                                {
                                                    if let Ok(mut st) = state_ref.write() {
                                                        let still_same = st
                                                            .snapshot
                                                            .as_ref()
                                                            .map(|s| s.track_key() == expected_key)
                                                            .unwrap_or(false);
                                                        if still_same {
                                                            st.artwork = Some(art);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }));
                            }
                        } else if track_changed {
                            last_cover_url.clear();
                        }

                        if track_changed || force_refresh {
                            info!(
                                source = %snap.origin.display_label(),
                                title = %snap.title,
                                artist = %snap.artist,
                                playing = snap.is_playing,
                                has_timeline = snap.has_timeline,
                                "Active track updated"
                            );
                            last_track_key = key.clone();
                            if force_refresh {
                                provider.clear_cached(&key);
                            }
                            if let Some(handle) = active_fetch.take() {
                                handle.abort();
                            }

                            let prov = provider.clone();
                            let state_ref = Arc::clone(&shared_bg);
                            let snap_for_fetch = snap.clone();
                            let expected_key = key.clone();

                            active_fetch = Some(tokio::spawn(async move {
                                let doc = prov
                                    .fetch(&snap_for_fetch, lookup_other, force_refresh)
                                    .await;
                                if let Ok(mut st) = state_ref.write() {
                                    let still_same = st
                                        .snapshot
                                        .as_ref()
                                        .map(|s| s.track_key() == expected_key)
                                        .unwrap_or(false);
                                    if still_same {
                                        st.lyrics = doc;
                                        st.lyrics_loading = false;
                                    }
                                }
                            }));
                        }
                    }
                }
            }
        });

        (cmd_tx, None)
    };

    // Run native Win32 UI + Direct2D/DirectWrite render loop on the main thread.
    #[cfg(windows)]
    if let Err(e) = ui::window::run_ui_loop(
        config,
        shared,
        cmd_tx,
        refresh_tx,
        ui_ctrl_rx,
        cli.folia_ipc,
    ) {
        warn!("UI loop exited with error: {e}");
    }

    drop(rt);
}
