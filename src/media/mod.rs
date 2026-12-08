pub mod clock;
pub mod coordinator;
pub mod folia_stage;
pub mod players;
pub mod smtc;

use crate::ui::monet::ArtworkData;
use std::time::Instant;

/// Which backend provided the active playback state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaOrigin {
    FoliaIpc,
    FoliaStage,
    Smtc { app_id: String },
}

impl MediaOrigin {
    pub fn display_label(&self) -> String {
        match self {
            Self::FoliaIpc => "Folia (直连模式)".to_string(),
            Self::FoliaStage => "Folia (Stage API)".to_string(),
            Self::Smtc { app_id } => format!("SMTC ({})", players::friendly_name(app_id)),
        }
    }

    pub fn is_known_music_player(&self) -> bool {
        match self {
            Self::FoliaIpc | Self::FoliaStage => true,
            Self::Smtc { app_id } => players::is_music_player(app_id),
        }
    }
}

/// Optional provider-specific hint (populated by Folia Stage API so we can fetch exact lyrics by ID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderHint {
    pub provider: String,
    pub track_id: String,
}

/// Normalized track metadata & timeline report from any media source.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaSnapshot {
    pub origin: MediaOrigin,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    /// Unix epoch ms when the source sampled `position_ms` (0 if unknown).
    pub sampled_at_epoch_ms: i64,
    /// Monotonic local instant when we received this snapshot.
    pub received_at: Instant,
    pub is_playing: bool,
    pub has_timeline: bool,
    pub can_seek: bool,
    pub provider_hint: Option<ProviderHint>,
    /// Optional HTTP(S) cover URL (e.g. from Folia Stage API) for async cover & dual-color extraction.
    pub cover_url: Option<String>,
    /// Pre-extracted artwork (dual HSL colors + 32x32 BGRA icon) when thumbnail came directly from SMTC.
    pub artwork: Option<ArtworkData>,
}

impl MediaSnapshot {
    /// Stable identity for track-change detection & lyric cache keying.
    pub fn track_key(&self) -> String {
        if let Some(hint) = &self.provider_hint {
            if !hint.provider.is_empty() && !hint.track_id.is_empty() {
                return format!("folia:{}:{}|{}|{}", hint.provider, hint.track_id, self.title, self.artist);
            }
        }
        let origin_tag = match &self.origin {
            MediaOrigin::FoliaIpc => "folia_ipc",
            MediaOrigin::FoliaStage => "folia",
            MediaOrigin::Smtc { app_id } => app_id.as_str(),
        };
        format!("{}|{}|{}|{}", origin_tag, self.title, self.artist, self.album)
    }
}

/// Playback commands dispatched from taskbar clicks or tray menu to the active source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PlayerCommand {
    TogglePlayPause,
    Next,
    Previous,
    SeekMs(u64),
}
