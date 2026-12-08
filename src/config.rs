use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

static CUSTOM_CONFIG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Alignment preference on the Windows taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskbarAlignment {
    /// Automatically choose the best free area (left of centered icons on Win11, or right side on Win10/left-aligned).
    Auto,
    Left,
    Center,
    Right,
    /// User dragged or configured an explicit X pixel offset relative to the taskbar left edge.
    Custom,
}

impl Default for TaskbarAlignment {
    fn default() -> Self {
        Self::Auto
    }
}

/// How the lyrics window attaches to the Windows taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachMode {
    /// Topmost layered popup aligned to the taskbar rect (best Win10 + Win11 compatibility).
    Overlay,
    /// Child window parented to Shell_TrayWnd (optional, classic Win10 style).
    Embedded,
}

impl Default for AttachMode {
    fn default() -> Self {
        Self::Overlay
    }
}

/// Horizontal alignment of lyric text lines inside the taskbar strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlignment {
    Left,
    Center,
    Right,
}

impl Default for TextAlignment {
    fn default() -> Self {
        Self::Center
    }
}

/// Where the album cover icon is rendered on the taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverIconMode {
    /// Overlay the album cover cleanly over the Windows Start button (100% click-through!).
    StartButton,
    /// Render a 16x16 rounded cover icon inline on the left of the lyric strip.
    InlineLeft,
    /// Hide the cover icon completely (text only).
    Hidden,
}

impl Default for CoverIconMode {
    fn default() -> Self {
        Self::StartButton
    }
}

/// Visual theme mode for text colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Auto,
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Auto
    }
}

/// Material Design 3 / Monet color scheme strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorStyle {
    /// Lyricon style: dual dominant cover colors (HSL clustered) + 15% feathered karaoke sweep.
    LyriconDual,
    /// Clean native Windows taskbar style (pure white on dark / pure black on light, matching mo-jinran/Taskbar-Lyrics).
    TaskbarNative,
    /// Extract Monet dynamic aurora gradient from current album cover (fallback to Windows system accent).
    MonetDynamic,
    /// Multi-hue Material Aurora Prism (Sky Blue -> Mint -> Lavender -> Sakura Pink).
    AuroraPrism,
    /// Map Windows system accent color through the Material Design 3 tonal palette.
    SystemAccent,
    /// Google Blue (#4285F4) MD3 palette.
    GoogleBlue,
    /// Material You Lavender (#6750A4) MD3 palette.
    MonetLavender,
    /// Material You Sage Mint (#006C4C) MD3 palette.
    SageMint,
    /// Material You Sakura Rose (#B3266B) MD3 palette.
    SakuraRose,
    /// Material You Warm Amber (#9A6700) MD3 palette.
    WarmAmber,
    /// Explicit hex colors from `dark_accent_hex` / `light_accent_hex`.
    Custom,
}

impl Default for ColorStyle {
    fn default() -> Self {
        Self::LyriconDual
    }
}

/// Persistent user configuration loaded from `%APPDATA%/TaskbarLyrics/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Preferred media source: "auto" (Folia Stage API > SMTC), "folia", "smtc", or a specific SMTC AppId.
    pub preferred_source: String,
    /// Optional explicit path to Folia's `stage/connection.json`. If empty, auto-discovered dynamically.
    pub folia_connection_file: Option<String>,
    /// Global lyric timing offset in milliseconds (positive = show lyrics earlier).
    pub offset_ms: i64,
    /// Show translation / second line under the primary lyric when available.
    pub show_translation: bool,
    /// Show track title & artist when no lyrics are found or during long instrumental intros.
    pub show_track_fallback: bool,
    /// Keep a subtle idle indicator (`♪ 等待播放`) visible on the taskbar when no media is active.
    pub show_when_idle: bool,
    /// Where to render the album cover (`start_button` overlays the Start button click-through, `inline_left`, or `hidden`).
    pub cover_icon_mode: CoverIconMode,
    /// Independent click-through switch for the Start-button cover overlay.
    /// `true`: clicks pass through to open the Windows Start menu.
    /// `false`: directly drag the cover with left mouse button & resize with mouse wheel!
    pub cover_click_through: bool,
    /// Size in DIPs of the Start-button cover overlay (30~34 covers the 24px Win11 Start logo completely).
    pub start_cover_size: f32,
    /// Optional fine-tune pixel X offset for Start-button cover overlay.
    pub start_cover_offset_x: i32,
    /// Optional fine-tune pixel Y offset for Start-button cover overlay.
    pub start_cover_offset_y: i32,
    /// Legacy boolean kept for backwards compatibility with older config files.
    pub show_cover_icon: bool,
    /// Font family used by DirectWrite.
    pub font_family: String,
    /// Font size in DIPs for single-line mode.
    pub font_size: f32,
    /// Font size in DIPs for the main line in two-line mode.
    pub two_line_main_size: f32,
    /// Font size in DIPs for the translation line in two-line mode.
    pub two_line_sub_size: f32,
    /// Maximum width in DIPs of the taskbar lyrics strip.
    pub max_width: i32,
    /// Horizontal margin padding from taskbar edges / neighbor controls in physical pixels.
    pub horizontal_padding: i32,
    /// Alignment slot on the taskbar.
    pub alignment: TaskbarAlignment,
    /// Horizontal text alignment inside the lyric strip (`center` / `left` / `right`).
    pub text_alignment: TextAlignment,
    /// Custom X offset (from taskbar left edge, in pixels) when `alignment == Custom`.
    pub custom_x: i32,
    /// Window attachment mode (`overlay` recommended for Win10+Win11, or `embedded`).
    pub attach_mode: AttachMode,
    /// Theme color mode (`auto` reads Windows `SystemUsesLightTheme`).
    pub theme: ThemeMode,
    /// Primary lyric color strategy (`lyricon_dual`, `taskbar_native`, `monet_dynamic`, etc.).
    pub color_style: ColorStyle,
    /// Enable animated flowing aurora gradient on primary lyric.
    pub flow_gradient: bool,
    /// Accent color for primary lyric on dark taskbar (`#RRGGBB`, used when `color_style == custom`).
    pub dark_accent_hex: String,
    /// Accent color for primary lyric on light taskbar (`#RRGGBB`, used when `color_style == custom`).
    pub light_accent_hex: String,
    /// Independent color strategy for the second line (translation), with the exact same options as primary.
    pub secondary_color_style: ColorStyle,
    /// Enable animated flowing aurora gradient on the second line (translation).
    pub secondary_flow_gradient: bool,
    /// Enable synchronized feathered karaoke sweep on the second line (translation).
    pub secondary_karaoke_sweep: bool,
    /// Custom hex color for second line on dark taskbar (`secondary_color_style == custom`).
    pub secondary_dark_accent_hex: String,
    /// Custom hex color for second line on light taskbar (`secondary_color_style == custom`).
    pub secondary_light_accent_hex: String,
    /// Make the lyrics strip click-through (mouse passes to taskbar underneath).
    pub click_through: bool,
    /// Hide the lyrics strip when playback is paused for longer than `hide_when_paused_secs` (0 = never hide).
    pub hide_when_paused_secs: u64,
    /// Frame rate cap for smooth karaoke sweep & marquee scroll.
    pub fps: u32,
    /// Enable lyric lookup for non-whitelist players (e.g. browsers).
    pub lookup_other_players: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            preferred_source: "auto".to_string(),
            folia_connection_file: None,
            offset_ms: 0,
            show_translation: false,
            show_track_fallback: true,
            show_when_idle: true,
            cover_icon_mode: CoverIconMode::StartButton,
            cover_click_through: true,
            start_cover_size: 32.0,
            start_cover_offset_x: 0,
            start_cover_offset_y: 0,
            show_cover_icon: true,
            font_family: "Microsoft YaHei UI".to_string(),
            font_size: 14.0,
            two_line_main_size: 13.5,
            two_line_sub_size: 11.5,
            max_width: 480,
            horizontal_padding: 10,
            alignment: TaskbarAlignment::Auto,
            text_alignment: TextAlignment::Center,
            custom_x: 120,
            attach_mode: AttachMode::Overlay,
            theme: ThemeMode::Auto,
            color_style: ColorStyle::LyriconDual,
            flow_gradient: false,
            dark_accent_hex: "#A8C7FA".to_string(),
            light_accent_hex: "#0B57D0".to_string(),
            secondary_color_style: ColorStyle::LyriconDual,
            secondary_flow_gradient: false,
            secondary_karaoke_sweep: false,
            secondary_dark_accent_hex: "#D8E2FF".to_string(),
            secondary_light_accent_hex: "#374151".to_string(),
            click_through: true,
            hide_when_paused_secs: 0,
            fps: 30,
            lookup_other_players: true,
        }
    }
}

impl AppConfig {
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("TaskbarLyrics")
    }

    pub fn set_custom_config_path(path: PathBuf) {
        let _ = CUSTOM_CONFIG_PATH.set(path);
    }

    pub fn config_path() -> PathBuf {
        if let Some(custom) = CUSTOM_CONFIG_PATH.get() {
            return custom.clone();
        }
        Self::config_dir().join("config.json")
    }

    pub fn cache_dir() -> PathBuf {
        dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("TaskbarLyrics")
            .join("lyrics")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<Self>(&raw) {
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, content)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}

/// Parse `#RRGGBB` into normalized `(r, g, b)` floats in `0.0..=1.0`.
pub fn parse_hex_rgb(hex: &str, fallback: (f32, f32, f32)) -> (f32, f32, f32) {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&s[0..2], 16) else {
        return fallback;
    };
    let Ok(g) = u8::from_str_radix(&s[2..4], 16) else {
        return fallback;
    };
    let Ok(b) = u8::from_str_radix(&s[4..6], 16) else {
        return fallback;
    };
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors() {
        let (r, g, b) = parse_hex_rgb("#FF8000", (0.0, 0.0, 0.0));
        assert!((r - 1.0).abs() < 1e-4);
        assert!((g - 128.0 / 255.0).abs() < 1e-4);
        assert!(b.abs() < 1e-4);
        assert_eq!(parse_hex_rgb("bad", (0.1, 0.2, 0.3)), (0.1, 0.2, 0.3));
    }

    #[test]
    fn default_config_roundtrip() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.preferred_source, "auto");
        assert_eq!(parsed.alignment, TaskbarAlignment::Auto);
        assert_eq!(parsed.attach_mode, AttachMode::Overlay);
    }
}
