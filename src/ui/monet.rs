use crate::config::{parse_hex_rgb, AppConfig, ColorStyle};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;

/// RGBA color in normalized `0.0..=1.0` sRGB space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let k = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * k,
            g: self.g + (other.g - self.g) * k,
            b: self.b + (other.b - self.b) * k,
            a: self.a + (other.a - self.a) * k,
        }
    }
}

/// Extracted album cover payload (cheap to clone across channels via `Arc`).
#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkData {
    /// Dual dominant colors `(primary_1, primary_2)` extracted via HSL clustering.
    pub dual_colors: Option<((u8, u8, u8), (u8, u8, u8))>,
    /// 32x32 premultiplied BGRA8 bitmap pixels for crisp 16x16 DIP rounded taskbar icon.
    pub icon_bgra: Arc<Vec<u8>>,
    pub icon_width: u32,
    pub icon_height: u32,
}

/// Complete palette used by the Lyricon dual-color gradient + feathered opacity mask renderer
/// (as well as optional Native / Monet / Aurora presets).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonetPalette {
    /// Gradient start color (`主色 1`).
    pub primary: Rgba,
    /// Gradient end color (`主色 2`).
    pub primary_end: Rgba,
    /// 4-stop vivid harmonized band for optional flowing aurora mode.
    pub flow_stops: [Rgba; 4],
    /// Soft outer glow aura (used only in optional flowing aurora mode).
    pub glow: Rgba,
    /// Unlit lyric base color (`35%` translucent white on dark taskbar / `35%` translucent black on light).
    pub unsung: Rgba,
    /// Optional translation / secondary line color.
    pub secondary: Rgba,
    /// Translucent pill backdrop on hover or OSD.
    pub pill_bg: Rgba,
    /// Subtle hairline border around hover/OSD pill.
    pub pill_border: Rgba,
    /// Subtle readability shadow.
    pub shadow: Rgba,
}

impl MonetPalette {
    /// Lyricon specification palette built from dual RGB seeds `(c1, c2)` with strict HSL
    /// lightness clamping (`65%..=80%` on dark taskbar, `35%..=50%` on light taskbar).
    pub fn from_dual_rgb(
        c1: (u8, u8, u8),
        c2: (u8, u8, u8),
        is_light_taskbar: bool,
    ) -> Self {
        let (h1, s1, l1) = rgb_to_hsl(c1.0 as f32 / 255.0, c1.1 as f32 / 255.0, c1.2 as f32 / 255.0);
        let (h2, s2, l2) = rgb_to_hsl(c2.0 as f32 / 255.0, c2.1 as f32 / 255.0, c2.2 as f32 / 255.0);

        let (min_l, max_l, min_s, max_s) = if is_light_taskbar {
            (0.35f32, 0.50f32, 0.58f32, 0.88f32)
        } else {
            (0.65f32, 0.80f32, 0.55f32, 0.86f32)
        };

        let adj_l1 = l1.clamp(min_l, max_l);
        let adj_l2 = l2.clamp(min_l, max_l);
        let adj_s1 = s1.clamp(min_s, max_s);
        let adj_s2 = s2.clamp(min_s, max_s);

        let (r1, g1, b1) = hsl_to_rgb(h1, adj_s1, adj_l1);
        let (r2, g2, b2) = hsl_to_rgb(h2, adj_s2, adj_l2);
        let col1 = Rgba::new(r1, g1, b1, 1.0);
        let col2 = Rgba::new(r2, g2, b2, 1.0);

        let mid = col1.lerp(col2, 0.5);
        let crest = if is_light_taskbar {
            Rgba::new(
                (mid.r * 0.85).clamp(0.0, 1.0),
                (mid.g * 0.85).clamp(0.0, 1.0),
                (mid.b * 0.85).clamp(0.0, 1.0),
                1.0,
            )
        } else {
            Rgba::new(
                (mid.r + (1.0 - mid.r) * 0.35).clamp(0.0, 1.0),
                (mid.g + (1.0 - mid.g) * 0.35).clamp(0.0, 1.0),
                (mid.b + (1.0 - mid.b) * 0.35).clamp(0.0, 1.0),
                1.0,
            )
        };

        if is_light_taskbar {
            Self {
                primary: col1,
                primary_end: col2,
                flow_stops: [col1, col2, crest, col1.lerp(col2, 0.25)],
                glow: Rgba::new(col1.r, col1.g, col1.b, 0.18),
                unsung: Rgba::new(0.0, 0.0, 0.0, 0.35),
                secondary: Rgba::new(0.10, 0.10, 0.12, 0.72),
                pill_bg: Rgba::new(0.96, 0.96, 0.98, 0.76),
                pill_border: Rgba::new(col1.r, col1.g, col1.b, 0.35),
                shadow: Rgba::new(1.0, 1.0, 1.0, 0.35),
            }
        } else {
            Self {
                primary: col1,
                primary_end: col2,
                flow_stops: [col1, col2, crest, col1.lerp(col2, 0.25)],
                glow: Rgba::new(col1.r, col1.g, col1.b, 0.32),
                unsung: Rgba::new(1.0, 1.0, 1.0, 0.35),
                secondary: Rgba::new(0.92, 0.94, 0.98, 0.72),
                pill_bg: Rgba::new(0.10, 0.11, 0.14, 0.65),
                pill_border: Rgba::new(col1.r, col1.g, col1.b, 0.38),
                shadow: Rgba::new(0.0, 0.0, 0.0, 0.45),
            }
        }
    }

    /// Generate a harmonious dual-color palette from a single RGB seed by offsetting hue +36°.
    pub fn from_seed_rgb(r: u8, g: u8, b: u8, is_light_taskbar: bool) -> Self {
        let (h, s, l) = rgb_to_hsl(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let h2 = (h + 36.0).rem_euclid(360.0);
        let (r2, g2, b2) = hsl_to_rgb(h2, s.max(0.55), l.clamp(0.42, 0.68));
        Self::from_dual_rgb(
            (r, g, b),
            (
                (r2 * 255.0).round() as u8,
                (g2 * 255.0).round() as u8,
                (b2 * 255.0).round() as u8,
            ),
            is_light_taskbar,
        )
    }

    /// Vivid multi-hue Aurora Prism preset.
    pub fn aurora_prism(is_light_taskbar: bool) -> Self {
        if is_light_taskbar {
            let mut base = Self::from_dual_rgb((0x1D, 0x4E, 0xD8), (0xC0, 0x26, 0xD3), true);
            base.flow_stops = [
                Rgba::new(0.10, 0.32, 0.84, 1.0),
                Rgba::new(0.02, 0.50, 0.48, 1.0),
                Rgba::new(0.46, 0.18, 0.82, 1.0),
                Rgba::new(0.80, 0.14, 0.46, 1.0),
            ];
            base
        } else {
            let mut base = Self::from_dual_rgb((0x60, 0xA5, 0xFA), (0xF4, 0x72, 0xB6), false);
            base.flow_stops = [
                Rgba::new(0.56, 0.84, 1.00, 1.0),
                Rgba::new(0.46, 0.96, 0.86, 1.0),
                Rgba::new(0.86, 0.76, 1.00, 1.0),
                Rgba::new(1.00, 0.72, 0.88, 1.0),
            ];
            base
        }
    }

    /// Clean native Windows taskbar palette matching `mo-jinran/Taskbar-Lyrics`.
    pub fn taskbar_native(is_light_taskbar: bool) -> Self {
        if is_light_taskbar {
            let black = Rgba::new(0.0, 0.0, 0.0, 1.0);
            Self {
                primary: black,
                primary_end: black,
                flow_stops: [black, black, black, black],
                glow: Rgba::new(0.0, 0.0, 0.0, 0.0),
                unsung: Rgba::new(0.0, 0.0, 0.0, 0.35),
                secondary: Rgba::new(0.0, 0.0, 0.0, 0.90),
                pill_bg: Rgba::new(0.0, 0.0, 0.0, 0.07),
                pill_border: Rgba::new(0.0, 0.0, 0.0, 0.14),
                shadow: Rgba::new(1.0, 1.0, 1.0, 0.25),
            }
        } else {
            let white = Rgba::new(1.0, 1.0, 1.0, 1.0);
            Self {
                primary: white,
                primary_end: white,
                flow_stops: [white, white, white, white],
                glow: Rgba::new(1.0, 1.0, 1.0, 0.0),
                unsung: Rgba::new(1.0, 1.0, 1.0, 0.35),
                secondary: Rgba::new(1.0, 1.0, 1.0, 0.90),
                pill_bg: Rgba::new(1.0, 1.0, 1.0, 0.09),
                pill_border: Rgba::new(1.0, 1.0, 1.0, 0.16),
                shadow: Rgba::new(0.0, 0.0, 0.0, 0.35),
            }
        }
    }

    pub fn lerp(self, target: Self, t: f32) -> Self {
        Self {
            primary: self.primary.lerp(target.primary, t),
            primary_end: self.primary_end.lerp(target.primary_end, t),
            flow_stops: [
                self.flow_stops[0].lerp(target.flow_stops[0], t),
                self.flow_stops[1].lerp(target.flow_stops[1], t),
                self.flow_stops[2].lerp(target.flow_stops[2], t),
                self.flow_stops[3].lerp(target.flow_stops[3], t),
            ],
            glow: self.glow.lerp(target.glow, t),
            unsung: self.unsung.lerp(target.unsung, t),
            secondary: self.secondary.lerp(target.secondary, t),
            pill_bg: self.pill_bg.lerp(target.pill_bg, t),
            pill_border: self.pill_border.lerp(target.pill_border, t),
            shadow: self.shadow.lerp(target.shadow, t),
        }
    }
}

/// Resolve a palette for any `ColorStyle` + custom hex pair (reused for both primary and secondary lines!).
pub fn resolve_palette_for_style(
    style: ColorStyle,
    dark_custom_hex: &str,
    light_custom_hex: &str,
    artwork_dual: Option<((u8, u8, u8), (u8, u8, u8))>,
    system_accent: Option<(u8, u8, u8)>,
    is_light_taskbar: bool,
) -> MonetPalette {
    const GOOGLE_BLUE: (u8, u8, u8) = (0x42, 0x85, 0xF4);
    const MONET_LAVENDER: (u8, u8, u8) = (0x7E, 0x57, 0xC2);
    const SAGE_MINT: (u8, u8, u8) = (0x10, 0xB9, 0x81);
    const SAKURA_ROSE: (u8, u8, u8) = (0xEC, 0x48, 0x99);
    const WARM_AMBER: (u8, u8, u8) = (0xF5, 0x9E, 0x0B);

    match style {
        ColorStyle::LyriconDual | ColorStyle::MonetDynamic => {
            if let Some((c1, c2)) = artwork_dual {
                MonetPalette::from_dual_rgb(c1, c2, is_light_taskbar)
            } else {
                let (r, g, b) = system_accent.unwrap_or(GOOGLE_BLUE);
                MonetPalette::from_seed_rgb(r, g, b, is_light_taskbar)
            }
        }
        ColorStyle::TaskbarNative => MonetPalette::taskbar_native(is_light_taskbar),
        ColorStyle::AuroraPrism => MonetPalette::aurora_prism(is_light_taskbar),
        ColorStyle::SystemAccent => {
            let (r, g, b) = system_accent.unwrap_or(GOOGLE_BLUE);
            MonetPalette::from_seed_rgb(r, g, b, is_light_taskbar)
        }
        ColorStyle::GoogleBlue => {
            MonetPalette::from_seed_rgb(GOOGLE_BLUE.0, GOOGLE_BLUE.1, GOOGLE_BLUE.2, is_light_taskbar)
        }
        ColorStyle::MonetLavender => MonetPalette::from_seed_rgb(
            MONET_LAVENDER.0,
            MONET_LAVENDER.1,
            MONET_LAVENDER.2,
            is_light_taskbar,
        ),
        ColorStyle::SageMint => {
            MonetPalette::from_seed_rgb(SAGE_MINT.0, SAGE_MINT.1, SAGE_MINT.2, is_light_taskbar)
        }
        ColorStyle::SakuraRose => {
            MonetPalette::from_seed_rgb(SAKURA_ROSE.0, SAKURA_ROSE.1, SAKURA_ROSE.2, is_light_taskbar)
        }
        ColorStyle::WarmAmber => {
            MonetPalette::from_seed_rgb(WARM_AMBER.0, WARM_AMBER.1, WARM_AMBER.2, is_light_taskbar)
        }
        ColorStyle::Custom => {
            let hex = if is_light_taskbar {
                light_custom_hex
            } else {
                dark_custom_hex
            };
            let (r, g, b) = parse_hex_rgb(hex, (0.50, 0.80, 0.99));
            let mut pal = MonetPalette::from_seed_rgb(
                (r * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (b * 255.0).round() as u8,
                is_light_taskbar,
            );
            pal.primary = Rgba::new(r, g, b, 1.0);
            pal.primary_end = pal.primary;
            pal
        }
    }
}

/// Resolve the active primary palette based on `AppConfig::color_style`.
pub fn resolve_palette(
    config: &AppConfig,
    artwork_dual: Option<((u8, u8, u8), (u8, u8, u8))>,
    system_accent: Option<(u8, u8, u8)>,
    is_light_taskbar: bool,
) -> MonetPalette {
    resolve_palette_for_style(
        config.color_style,
        &config.dark_accent_hex,
        &config.light_accent_hex,
        artwork_dual,
        system_accent,
        is_light_taskbar,
    )
}

/// Resolve the active secondary (translation) palette based on `AppConfig::secondary_color_style`.
pub fn resolve_secondary_palette(
    config: &AppConfig,
    artwork_dual: Option<((u8, u8, u8), (u8, u8, u8))>,
    system_accent: Option<(u8, u8, u8)>,
    is_light_taskbar: bool,
) -> MonetPalette {
    resolve_palette_for_style(
        config.secondary_color_style,
        &config.secondary_dark_accent_hex,
        &config.secondary_light_accent_hex,
        artwork_dual,
        system_accent,
        is_light_taskbar,
    )
}

/// Decode encoded cover image bytes into a crisp `64×64` high-DPI premultiplied BGRA icon
/// (for razor-sharp 32×32 DIP Start-button or 16×16 DIP inline display) AND extract Lyricon
/// dual dominant colors via 32×32 HSL filtering & clustering.
pub fn extract_artwork_from_image_bytes(bytes: &[u8]) -> Option<ArtworkData> {
    let img = image::load_from_memory(bytes).ok()?;

    // 32x32 sample for fast, exact spec HSL dual-color clustering.
    let sample32 = img
        .resize_to_fill(32, 32, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let dual_colors = extract_dual_colors_from_rgba(sample32.as_raw());

    // 64x64 high-DPI icon bitmap (sharp up to 200% scaling on a 32 DIP Start-button overlay!).
    let icon64 = img
        .resize_to_fill(64, 64, image::imageops::FilterType::CatmullRom)
        .to_rgba8();
    let raw_rgba = icon64.as_raw();

    // Convert RGBA8 -> Premultiplied BGRA8 for Direct2D `DXGI_FORMAT_B8G8R8A8_UNORM`.
    let mut bgra = Vec::with_capacity(raw_rgba.len());
    for px in raw_rgba.chunks_exact(4) {
        let a = px[3] as f32 / 255.0;
        bgra.push((px[2] as f32 * a).round() as u8);
        bgra.push((px[1] as f32 * a).round() as u8);
        bgra.push((px[0] as f32 * a).round() as u8);
        bgra.push(px[3]);
    }

    Some(ArtworkData {
        dual_colors,
        icon_bgra: Arc::new(bgra),
        icon_width: 64,
        icon_height: 64,
    })
}

/// Lyricon HSL dual dominant color extractor (unit-testable on raw RGBA8 pixels):
/// 1. Converts pixels to HSL, rejecting too dark (`L < 20%`), too bright (`L > 85%`), and gray (`S < 25%`).
/// 2. Clusters valid pixels by quantized HSL sector, ranking clusters by population.
/// 3. Picks rank #1 as `primary_1`; searches subsequent clusters for `primary_2` with hue angle
///    separation `>= 30°` (or significant lightness contrast `|L1 - L2| >= 0.25`).
/// 4. If no distinct second cluster exists, synthesizes a harmonious `+36°` hue-shifted companion.
pub fn extract_dual_colors_from_rgba(rgba: &[u8]) -> Option<((u8, u8, u8), (u8, u8, u8))> {
    if rgba.len() < 4 {
        return None;
    }

    // Bucket key: (hue_bin 0..18 [20° each], light_bin 0..4, sat_bin 0..3)
    // Value: (count, r_sum, g_sum, b_sum)
    let mut clusters: HashMap<(u8, u8, u8), (u32, u64, u64, u64)> = HashMap::new();
    let mut total_valid: u32 = 0;

    for px in rgba.chunks_exact(4) {
        if px[3] < 128 {
            continue;
        }
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let (h, s, l) = rgb_to_hsl(r, g, b);

        // Spec pixel filter: reject L < 20%, L > 85%, S < 25%.
        if l < 0.20 || l > 0.85 || s < 0.25 {
            continue;
        }

        let h_bin = ((h / 20.0).floor() as u8) % 18;
        let l_bin = (((l - 0.20) / 0.65 * 4.0).floor() as u8).min(3);
        let s_bin = (((s - 0.25) / 0.75 * 3.0).floor() as u8).min(2);

        let entry = clusters.entry((h_bin, l_bin, s_bin)).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += px[0] as u64;
        entry.2 += px[1] as u64;
        entry.3 += px[2] as u64;
        total_valid += 1;
    }

    if total_valid == 0 {
        return None;
    }

    // Build sorted candidate list by cluster population descending.
    let mut ranked: Vec<(u32, (u8, u8, u8), (f32, f32, f32))> = clusters
        .into_values()
        .map(|(cnt, rs, gs, bs)| {
            let rgb = (
                (rs / cnt as u64) as u8,
                (gs / cnt as u64) as u8,
                (bs / cnt as u64) as u8,
            );
            let hsl = rgb_to_hsl(rgb.0 as f32 / 255.0, rgb.1 as f32 / 255.0, rgb.2 as f32 / 255.0);
            (cnt, rgb, hsl)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0));

    let (_, c1_rgb, (h1, s1, l1)) = ranked[0];
    let min_second_count = (total_valid as f32 * 0.025).max(2.0) as u32;

    // Search for Primary 2 with hue angle delta >= 30° (spec: 25° ~ 40°) or |L1 - L2| >= 0.25.
    let c2_rgb = ranked
        .iter()
        .skip(1)
        .find(|(cnt, _, (h2, _, l2))| {
            *cnt >= min_second_count && (hue_angle_diff(h1, *h2) >= 30.0 || (l1 - *l2).abs() >= 0.25)
        })
        .or_else(|| {
            // Relax population floor if cover has a crisp smaller accent color.
            ranked
                .iter()
                .skip(1)
                .find(|(_, _, (h2, _, l2))| {
                    hue_angle_diff(h1, *h2) >= 30.0 || (l1 - *l2).abs() >= 0.25
                })
        })
        .map(|&(_, rgb, _)| rgb)
        .unwrap_or_else(|| {
            // Monochromatic hue cover: synthesize a graceful +36° shifted companion color.
            let h2 = (h1 + 36.0).rem_euclid(360.0);
            let (r2, g2, b2) = hsl_to_rgb(h2, s1.clamp(0.45, 0.85), (l1 + 0.06).clamp(0.30, 0.78));
            (
                (r2 * 255.0).round() as u8,
                (g2 * 255.0).round() as u8,
                (b2 * 255.0).round() as u8,
            )
        });

    Some((c1_rgb, c2_rgb))
}

/// Shortest angular distance between two hues on the 360° color wheel (`0.0..=180.0`).
pub fn hue_angle_diff(h1: f32, h2: f32) -> f32 {
    let diff = (h1 - h2).abs().rem_euclid(360.0);
    if diff > 180.0 {
        360.0 - diff
    } else {
        diff
    }
}

/// Read Windows system accent color (`HKCU\Software\Microsoft\Windows\DWM\AccentColor`, ABGR DWORD).
#[cfg(windows)]
pub fn read_windows_accent_rgb() -> Option<(u8, u8, u8)> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let mut abgr: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut abgr as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        let r = (abgr & 0xFF) as u8;
        let g = ((abgr >> 8) & 0xFF) as u8;
        let b = ((abgr >> 16) & 0xFF) as u8;
        return Some((r, g, b));
    }
    None
}

#[cfg(not(windows))]
pub fn read_windows_accent_rgb() -> Option<(u8, u8, u8)> {
    None
}

// ---- HSL <-> sRGB conversions ----

pub fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let r = r.clamp(0.0, 1.0);
    let g = g.clamp(0.0, 1.0);
    let b = b.clamp(0.0, 1.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = 0.5 * (max + min);
    let d = max - min;

    if d < 1e-6 {
        return (0.0, 0.0, l);
    }

    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };

    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = h.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);

    if s < 1e-6 {
        return (l, l, l);
    }

    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;

    let hue2rgb = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };

    (
        hue2rgb(h + 1.0 / 3.0).clamp(0.0, 1.0),
        hue2rgb(h).clamp(0.0, 1.0),
        hue2rgb(h - 1.0 / 3.0).clamp(0.0, 1.0),
    )
}

#[allow(dead_code)]
fn _unused_pi_guard() -> f32 {
    PI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_extractor_filters_black_white_gray_and_separates_dual_hues() {
        // 50% pure black/white/gray (must be ignored) + 30% sky blue + 20% warm pink
        let mut px = Vec::with_capacity(100 * 4);
        for _ in 0..20 {
            px.extend_from_slice(&[10, 10, 12, 255]); // L < 20%
        }
        for _ in 0..15 {
            px.extend_from_slice(&[245, 245, 248, 255]); // L > 85%
        }
        for _ in 0..15 {
            px.extend_from_slice(&[125, 128, 130, 255]); // S < 25%
        }
        for _ in 0..30 {
            px.extend_from_slice(&[55, 145, 235, 255]); // Sky Blue (~210°)
        }
        for _ in 0..20 {
            px.extend_from_slice(&[235, 85, 155, 255]); // Sakura Pink (~332°)
        }

        let (c1, c2) = extract_dual_colors_from_rgba(&px).unwrap();
        let (h1, _, _) = rgb_to_hsl(c1.0 as f32 / 255.0, c1.1 as f32 / 255.0, c1.2 as f32 / 255.0);
        let (h2, _, _) = rgb_to_hsl(c2.0 as f32 / 255.0, c2.1 as f32 / 255.0, c2.2 as f32 / 255.0);

        assert!(c1.2 > 200, "primary 1 should be blue, got {c1:?}");
        assert!(c2.0 > 200, "primary 2 should be pink, got {c2:?}");
        assert!(
            hue_angle_diff(h1, h2) >= 30.0,
            "dual colors must differ by >= 30 deg, got h1={h1}, h2={h2}"
        );
    }

    #[test]
    fn hsl_extractor_returns_none_for_pure_monochrome() {
        let px = vec![20, 20, 20, 255, 128, 128, 128, 255, 245, 245, 245, 255];
        assert!(extract_dual_colors_from_rgba(&px).is_none());
    }

    #[test]
    fn lyricon_palette_clamps_hsl_lightness_for_dark_and_light_taskbars() {
        // Dark input seed & bright input seed
        let dark_pal = MonetPalette::from_dual_rgb((30, 40, 120), (220, 200, 250), false);
        let light_pal = MonetPalette::from_dual_rgb((30, 40, 120), (220, 200, 250), true);

        let (_, _, dl1) = rgb_to_hsl(dark_pal.primary.r, dark_pal.primary.g, dark_pal.primary.b);
        let (_, _, dl2) = rgb_to_hsl(dark_pal.primary_end.r, dark_pal.primary_end.g, dark_pal.primary_end.b);
        assert!((0.64..=0.81).contains(&dl1), "dark L1={dl1}");
        assert!((0.64..=0.81).contains(&dl2), "dark L2={dl2}");
        assert!((dark_pal.unsung.a - 0.35).abs() < 1e-4);

        let (_, _, ll1) = rgb_to_hsl(light_pal.primary.r, light_pal.primary.g, light_pal.primary.b);
        let (_, _, ll2) = rgb_to_hsl(light_pal.primary_end.r, light_pal.primary_end.g, light_pal.primary_end.b);
        assert!((0.34..=0.51).contains(&ll1), "light L1={ll1}");
        assert!((0.34..=0.51).contains(&ll2), "light L2={ll2}");
        assert!((light_pal.unsung.a - 0.35).abs() < 1e-4);
    }
}
