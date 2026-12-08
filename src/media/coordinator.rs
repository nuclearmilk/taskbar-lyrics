use crate::config::AppConfig;
use crate::media::folia_stage::run_folia_stage_loop;
use crate::media::smtc::spawn_smtc_worker;
use crate::media::{MediaOrigin, MediaSnapshot, PlayerCommand};
use std::sync::{mpsc as std_mpsc, Arc, RwLock};
use tokio::sync::{mpsc, watch};

/// Merged media coordinator:
/// - Prioritizes Folia Stage API when connected and active (millisecond timeline, works in WASAPI Exclusive, provides exact track IDs)
/// - Seamlessly falls back to universal Windows SMTC for all other players (or Folia without Stage API enabled)
#[allow(dead_code)]
pub struct MediaCoordinator {
    pub active_rx: watch::Receiver<Option<MediaSnapshot>>,
    pub command_tx: mpsc::UnboundedSender<PlayerCommand>,
    pub preferred_source: Arc<RwLock<String>>,
}

impl MediaCoordinator {
    pub fn start(config: &AppConfig) -> Self {
        let preferred_source = Arc::new(RwLock::new(config.preferred_source.clone()));

        let (folia_tx, mut folia_rx) = watch::channel::<Option<MediaSnapshot>>(None);
        let (folia_cmd_tx, folia_cmd_rx) = mpsc::unbounded_channel::<PlayerCommand>();
        let custom_path = config.folia_connection_file.clone();

        tokio::spawn(async move {
            run_folia_stage_loop(custom_path, folia_tx, folia_cmd_rx).await;
        });

        let (smtc_tx, mut smtc_rx) = watch::channel::<Option<MediaSnapshot>>(None);
        let smtc_cmd_tx: std_mpsc::Sender<PlayerCommand> =
            spawn_smtc_worker(Arc::clone(&preferred_source), smtc_tx);

        let (active_tx, active_rx) = watch::channel::<Option<MediaSnapshot>>(None);
        let (command_tx, mut command_rx) = mpsc::unbounded_channel::<PlayerCommand>();
        let pref_clone = Arc::clone(&preferred_source);

        tokio::spawn(async move {
            let mut active_origin: Option<MediaOrigin>;

            loop {
                let selected = {
                    let folia = folia_rx.borrow().clone();
                    let smtc = smtc_rx.borrow().clone();
                    let pref = pref_clone
                        .read()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| "auto".to_string());
                    select_active(folia, smtc, &pref)
                };

                active_origin = selected.as_ref().map(|s| s.origin.clone());
                if active_tx.send(selected).is_err() {
                    break;
                }

                tokio::select! {
                    res = folia_rx.changed() => {
                        if res.is_err() { break; }
                    }
                    res = smtc_rx.changed() => {
                        if res.is_err() { break; }
                    }
                    Some(cmd) = command_rx.recv() => {
                        match &active_origin {
                            Some(MediaOrigin::FoliaStage) => {
                                let _ = folia_cmd_tx.send(cmd);
                            }
                            Some(MediaOrigin::Smtc { .. }) => {
                                let _ = smtc_cmd_tx.send(cmd);
                            }
                            Some(MediaOrigin::FoliaIpc) | None => {}
                        }
                    }
                }
            }
        });

        Self {
            active_rx,
            command_tx,
            preferred_source,
        }
    }
}

pub fn select_active(
    folia: Option<MediaSnapshot>,
    smtc: Option<MediaSnapshot>,
    preferred: &str,
) -> Option<MediaSnapshot> {
    let pref = preferred.trim();
    if pref.eq_ignore_ascii_case("folia") {
        return folia.or(smtc);
    }
    if pref.eq_ignore_ascii_case("smtc") {
        return smtc;
    }
    if !pref.is_empty() && !pref.eq_ignore_ascii_case("auto") {
        // Explicit SMTC AppId requested.
        return smtc;
    }

    match (folia, smtc) {
        (Some(f), Some(s)) => {
            // Prefer Folia Stage API whenever Folia is playing OR SMTC isn't playing a different player.
            if f.is_playing {
                Some(f)
            } else if s.is_playing {
                // If SMTC is playing Folia itself, prefer Stage API's richer snapshot; otherwise follow the other playing app!
                if let MediaOrigin::Smtc { ref app_id } = s.origin {
                    if crate::media::players::is_folia_app_id(app_id) {
                        return Some(f);
                    }
                }
                Some(s)
            } else {
                Some(f)
            }
        }
        (Some(f), None) => Some(f),
        (None, Some(s)) => Some(s),
        (None, None) => None,
    }
}
