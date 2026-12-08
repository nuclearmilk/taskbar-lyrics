pub mod monet;
pub mod renderer;
pub mod taskbar;
pub mod tray;
pub mod window;

use crate::lyrics::LyricDocument;
use crate::media::clock::MediaClock;
use crate::media::MediaSnapshot;
use crate::ui::monet::{ArtworkData, MonetPalette};
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Control messages sent from an external host (e.g. Folia IPC) into the Win32 UI loop.
#[derive(Debug, Clone)]
pub enum UiControl {
    ApplyConfigPatch(serde_json::Value),
    Shutdown,
}

/// Live shared state read by the Win32 UI thread at render cadence and updated by async Tokio tasks.
pub struct SharedPlaybackState {
    pub snapshot: Option<MediaSnapshot>,
    pub clock: MediaClock,
    pub lyrics: Option<LyricDocument>,
    pub lyrics_loading: bool,
    pub artwork: Option<ArtworkData>,
    pub osd_message: Option<(String, Instant)>,
    /// Additional lyric timing offset supplied by the host player (e.g. Folia per-song offset).
    pub host_offset_ms: i64,
}

impl Default for SharedPlaybackState {
    fn default() -> Self {
        Self {
            snapshot: None,
            clock: MediaClock::new(),
            lyrics: None,
            lyrics_loading: false,
            artwork: None,
            osd_message: None,
            host_offset_ms: 0,
        }
    }
}

pub type SharedState = Arc<RwLock<SharedPlaybackState>>;

/// Frame data passed from the window timer into the Direct2D/DirectWrite renderer.
#[derive(Debug, Clone)]
pub struct RenderFrame {
    pub primary_text: String,
    pub secondary_text: Option<String>,
    pub sung_utf16_pos: f32,
    pub has_karaoke_sweep: bool,
    pub palette: MonetPalette,
    pub secondary_palette: MonetPalette,
    pub artwork: Option<ArtworkData>,
    pub anim_time_secs: f32,
    pub is_hovered: bool,
    pub is_osd: bool,
}
