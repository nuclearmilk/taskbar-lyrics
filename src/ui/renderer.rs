use crate::config::{AppConfig, ColorStyle, CoverIconMode, TextAlignment};
use crate::ui::monet::{ArtworkData, Rgba};
use crate::ui::RenderFrame;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::time::Instant;

#[cfg(windows)]
use windows::core::HSTRING;
#[cfg(windows)]
use windows::Foundation::Numerics::Matrix3x2;
#[cfg(windows)]
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1Geometry,
    ID2D1Layer, ID2D1LinearGradientBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_WRAP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE,
    D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
#[cfg(windows)]
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
};
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[cfg(windows)]
pub struct TaskbarRenderer {
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    render_target: ID2D1DCRenderTarget,
    layer_edge: ID2D1Layer,
    layer_pass: ID2D1Layer,
    layer_icon: ID2D1Layer,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    buf_w: i32,
    buf_h: i32,
    last_dpi: u32,
    cached_font_family: String,
    cached_sizes: (u32, u32, u32, bool),
    fmt_single: Option<IDWriteTextFormat>,
    fmt_two_main: Option<IDWriteTextFormat>,
    fmt_two_sub: Option<IDWriteTextFormat>,
    fmt_note_glyph: Option<IDWriteTextFormat>,
    // Cached 32x32 Direct2D bitmap for the left 16x16 album cover icon.
    cached_cover_ptr: Option<usize>,
    cached_cover_bmp: Option<ID2D1Bitmap>,
    // Smooth 240ms fade/slide line transition state.
    cur_line_key: (String, Option<String>),
    prev_line: Option<(String, Option<String>)>,
    transition_start: Option<Instant>,
    transition_dir: f32,
}

#[cfg(windows)]
impl TaskbarRenderer {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                ..Default::default()
            };
            let render_target = d2d_factory.CreateDCRenderTarget(&rt_props)?;
            render_target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let layer_edge = render_target.CreateLayer(None)?;
            let layer_pass = render_target.CreateLayer(None)?;
            let layer_icon = render_target.CreateLayer(None)?;

            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(HWND::default(), screen_dc);

            let fmt_note_glyph = dwrite_factory
                .CreateTextFormat(
                    &HSTRING::from("Segoe UI Symbol"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    10.5,
                    &HSTRING::from("en-US"),
                )
                .ok()
                .map(|fmt| {
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    fmt
                });

            Ok(Self {
                d2d_factory,
                dwrite_factory,
                render_target,
                layer_edge,
                layer_pass,
                layer_icon,
                mem_dc,
                bitmap: HBITMAP::default(),
                old_obj: HGDIOBJ::default(),
                buf_w: 0,
                buf_h: 0,
                last_dpi: 96,
                cached_font_family: String::new(),
                cached_sizes: (0, 0, 0, false),
                fmt_single: None,
                fmt_two_main: None,
                fmt_two_sub: None,
                fmt_note_glyph,
                cached_cover_ptr: None,
                cached_cover_bmp: None,
                cur_line_key: (String::new(), None),
                prev_line: None,
                transition_start: None,
                transition_dir: 1.0,
            })
        }
    }

    fn ensure_surface(&mut self, width: i32, height: i32) {
        if self.buf_w == width && self.buf_h == height && !self.bitmap.0.is_null() {
            return;
        }
        unsafe {
            if !self.old_obj.0.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
                self.old_obj = HGDIOBJ::default();
            }
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap);
                self.bitmap = HBITMAP::default();
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // Top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            if let Ok(bmp) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                self.old_obj = SelectObject(self.mem_dc, bmp);
                self.bitmap = bmp;
                self.buf_w = width;
                self.buf_h = height;
            }
        }
    }

    fn ensure_text_formats(&mut self, config: &AppConfig) {
        let use_semibold = config.color_style != ColorStyle::TaskbarNative;
        let sizes = (
            (config.font_size * 10.0) as u32,
            (config.two_line_main_size * 10.0) as u32,
            (config.two_line_sub_size * 10.0) as u32,
            use_semibold,
        );
        if self.cached_font_family == config.font_family
            && self.cached_sizes == sizes
            && self.fmt_single.is_some()
        {
            return;
        }

        let family = HSTRING::from(config.font_family.as_str());
        let locale = HSTRING::from("zh-cn");
        let main_weight = if use_semibold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };

        let make_fmt = |size: f32, weight, para_align| -> Option<IDWriteTextFormat> {
            unsafe {
                let fmt = self
                    .dwrite_factory
                    .CreateTextFormat(
                        &family,
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        &locale,
                    )
                    .ok()?;
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = fmt.SetParagraphAlignment(para_align);
                Some(fmt)
            }
        };

        self.fmt_single = make_fmt(config.font_size, main_weight, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        self.fmt_two_main = make_fmt(
            config.two_line_main_size,
            main_weight,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        );
        self.fmt_two_sub = make_fmt(
            config.two_line_sub_size,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        );
        self.cached_font_family = config.font_family.clone();
        self.cached_sizes = sizes;
    }

    fn ensure_cover_bitmap(&mut self, artwork: Option<&ArtworkData>) -> Option<ID2D1Bitmap> {
        let Some(art) = artwork else {
            self.cached_cover_ptr = None;
            self.cached_cover_bmp = None;
            return None;
        };

        let ptr_id = Arc::as_ptr(&art.icon_bgra) as usize;
        if self.cached_cover_ptr == Some(ptr_id) {
            if let Some(ref bmp) = self.cached_cover_bmp {
                return Some(bmp.clone());
            }
        }

        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U {
            width: art.icon_width,
            height: art.icon_height,
        };
        let pitch = art.icon_width * 4;

        unsafe {
            match self.render_target.CreateBitmap(
                size,
                Some(art.icon_bgra.as_ptr() as *const core::ffi::c_void),
                pitch,
                &props,
            ) {
                Ok(bmp) => {
                    self.cached_cover_ptr = Some(ptr_id);
                    self.cached_cover_bmp = Some(bmp.clone());
                    Some(bmp)
                }
                Err(_) => None,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_layered(
        &mut self,
        hwnd: HWND,
        win_x: i32,
        win_y: i32,
        width: i32,
        height: i32,
        dpi: u32,
        use_screen_pos: bool,
        frame: &RenderFrame,
        config: &AppConfig,
    ) {
        if width <= 0 || height <= 0 {
            return;
        }

        self.ensure_surface(width, height);
        self.ensure_text_formats(config);

        let dpi_f = dpi.max(96) as f32;
        if self.last_dpi != dpi {
            unsafe {
                self.render_target.SetDpi(dpi_f, dpi_f);
            }
            self.last_dpi = dpi;
        }

        // Track smooth line transitions (240ms cubic ease-out).
        let incoming_key = (frame.primary_text.clone(), frame.secondary_text.clone());
        if self.cur_line_key.0.is_empty() {
            self.cur_line_key = incoming_key;
        } else if self.cur_line_key != incoming_key {
            self.prev_line = Some(std::mem::replace(&mut self.cur_line_key, incoming_key));
            self.transition_dir = -self.transition_dir;
            self.transition_start = Some(Instant::now());
        }

        let trans_eased: Option<f32> = self.transition_start.and_then(|start| {
            let p = start.elapsed().as_secs_f32() / 0.24;
            if p >= 1.0 {
                self.transition_start = None;
                self.prev_line = None;
                None
            } else {
                let rem = 1.0 - p;
                Some(1.0 - rem * rem * rem)
            }
        });

        let dip_w = (width as f32) * 96.0 / dpi_f;
        let dip_h = (height as f32) * 96.0 / dpi_f;
        let is_native_clean =
            config.color_style == ColorStyle::TaskbarNative && !config.flow_gradient;
        let show_inline_icon =
            config.cover_icon_mode == CoverIconMode::InlineLeft && !frame.is_osd;
        let cover_bmp = if show_inline_icon {
            self.ensure_cover_bitmap(frame.artwork.as_ref())
        } else {
            None
        };

        unsafe {
            let bind_rect = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            if self.render_target.BindDC(self.mem_dc, &bind_rect).is_err() {
                return;
            }

            self.render_target.BeginDraw();
            self.render_target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let to_d2d = |c: Rgba| D2D1_COLOR_F {
                r: c.r,
                g: c.g,
                b: c.b,
                a: c.a,
            };

            // Hover / OSD translucent pill.
            if frame.is_hovered || frame.is_osd {
                let bg = to_d2d(frame.palette.pill_bg);
                let border = to_d2d(frame.palette.pill_border);
                let pill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 2.0,
                        top: 4.0,
                        right: (dip_w - 2.0).max(4.0),
                        bottom: (dip_h - 4.0).max(6.0),
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                if let Ok(bg_brush) = self.render_target.CreateSolidColorBrush(&bg, None) {
                    self.render_target.FillRoundedRectangle(&pill, &bg_brush);
                }
                if let Ok(border_brush) = self.render_target.CreateSolidColorBrush(&border, None) {
                    self.render_target
                        .DrawRoundedRectangle(&pill, &border_brush, 0.8, None);
                }
            }

            let pad_left = 8.0f32;
            let pad_right = 8.0f32;

            // 1. Optional inline 16x16 rounded (4px radius) album cover on the left of lyrics.
            let text_left = if show_inline_icon {
                const ICON_SIZE: f32 = 16.0;
                const ICON_RADIUS: f32 = 4.0;
                const ICON_GAP: f32 = 7.0;
                let icon_top = ((dip_h - ICON_SIZE) * 0.5).max(1.0);
                let icon_rect = D2D_RECT_F {
                    left: pad_left,
                    top: icon_top,
                    right: pad_left + ICON_SIZE,
                    bottom: icon_top + ICON_SIZE,
                };
                let rounded = D2D1_ROUNDED_RECT {
                    rect: icon_rect,
                    radiusX: ICON_RADIUS,
                    radiusY: ICON_RADIUS,
                };

                if let Some(ref bmp) = cover_bmp {
                    if let Ok(geom) = self.d2d_factory.CreateRoundedRectangleGeometry(&rounded) {
                        let geom_base: ID2D1Geometry = geom.into();
                        let mut params = D2D1_LAYER_PARAMETERS {
                            contentBounds: icon_rect,
                            geometricMask: ManuallyDrop::new(Some(geom_base)),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: 1.0,
                            opacityBrush: ManuallyDrop::new(None),
                            layerOptions: D2D1_LAYER_OPTIONS_NONE,
                        };
                        self.render_target.PushLayer(&params, &self.layer_icon);
                        self.render_target.DrawBitmap(
                            bmp,
                            Some(&icon_rect),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                        self.render_target.PopLayer();
                        ManuallyDrop::drop(&mut params.geometricMask);
                        ManuallyDrop::drop(&mut params.opacityBrush);
                    }
                    // Ultra-subtle hairline ring around artwork icon so dark covers stay defined.
                    let ring_col = if frame.palette.unsung.r < 0.5 {
                        D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.14 }
                    } else {
                        D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.18 }
                    };
                    if let Ok(ring_brush) = self.render_target.CreateSolidColorBrush(&ring_col, None) {
                        self.render_target
                            .DrawRoundedRectangle(&rounded, &ring_brush, 0.6, None);
                    }
                } else {
                    // Elegant dual-color fallback badge when no album artwork is present.
                    let stops = [
                        D2D1_GRADIENT_STOP { position: 0.0, color: to_d2d(frame.palette.primary) },
                        D2D1_GRADIENT_STOP { position: 1.0, color: to_d2d(frame.palette.primary_end) },
                    ];
                    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: D2D_POINT_2F { x: icon_rect.left, y: icon_rect.top },
                        endPoint: D2D_POINT_2F { x: icon_rect.right, y: icon_rect.bottom },
                    };
                    if let Ok(coll) = self.render_target.CreateGradientStopCollection(
                        &stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    ) {
                        if let Ok(badge_brush) =
                            self.render_target.CreateLinearGradientBrush(&props, None, &coll)
                        {
                            self.render_target.FillRoundedRectangle(&rounded, &badge_brush);
                        }
                    }
                    if let Some(ref note_fmt) = self.fmt_note_glyph {
                        let note_col = if frame.palette.unsung.r < 0.5 {
                            D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.95 }
                        } else {
                            D2D1_COLOR_F { r: 0.05, g: 0.07, b: 0.12, a: 0.88 }
                        };
                        if let Ok(nb) = self.render_target.CreateSolidColorBrush(&note_col, None) {
                            let note_wide: Vec<u16> = "♪".encode_utf16().collect();
                            self.render_target.DrawText(
                                &note_wide,
                                note_fmt,
                                &icon_rect,
                                &nb,
                                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }

                pad_left + ICON_SIZE + ICON_GAP
            } else {
                pad_left
            };

            let text_right = (dip_w - pad_right).max(text_left + 20.0);
            let avail_w = (text_right - text_left).max(20.0);

            let two_line = config.show_translation
                && frame
                    .secondary_text
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
                && dip_h >= 34.0;

            if is_native_clean {
                // Clean mo-jinran/Taskbar-Lyrics pure white/black mode.
                self.draw_taskbar_native(
                    frame,
                    config,
                    trans_eased,
                    text_left,
                    text_right,
                    avail_w,
                    dip_h,
                );
            } else {
                // Lyricon Two-Layer Decoupled Rendering Pipeline:
                // - Outer Edge-Fade OpacityMask Layer (left 12px, right 24px when scrolling)
                // - Inner Pass 1: 35% unlit base masked by inverse feather brush
                // - Inner Pass 2: Dual-color (`primary -> primary_end`) static gradient masked by 15% feathered sweep brush
                self.draw_lyricon_pipeline(
                    frame,
                    config,
                    two_line,
                    trans_eased,
                    text_left,
                    text_right,
                    avail_w,
                    dip_h,
                );
            }

            let _ = self.render_target.EndDraw(None, None);

            // Commit premultiplied BGRA surface to the layered window (true per-pixel alpha on Win10 & Win11).
            let pt_dst = POINT { x: win_x, y: win_y };
            let pt_src = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: width,
                cy: height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                if use_screen_pos { Some(&pt_dst) } else { None },
                Some(&size),
                self.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// Lyricon decoupled two-layer rendering pipeline:
    /// - Static horizontal linear gradient `主色 1 -> 主色 2` spanning the lyric width
    /// - Dynamic millisecond OpacityMask with `15%` wide feathering transition (`100% -> 35%`)
    /// - Left `12px` / Right `24px` container edge-fade OpacityMask when scrolling
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_lyricon_pipeline(
        &self,
        frame: &RenderFrame,
        config: &AppConfig,
        two_line: bool,
        trans_eased: Option<f32>,
        text_left: f32,
        text_right: f32,
        avail_w: f32,
        dip_h: f32,
    ) {
        let to_d2d = |c: Rgba| D2D1_COLOR_F {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        };

        let main_fmt = if two_line {
            self.fmt_two_main.as_ref()
        } else {
            self.fmt_single.as_ref()
        };
        let Some(fmt) = main_fmt else {
            return;
        };

        let main_h = if two_line { dip_h } else { dip_h };

        let Some((layout, text_w, h1)) = self.create_layout(&frame.primary_text, fmt, main_h) else {
            return;
        };

        // Pre-create optional translation layout so both lines share balanced vertical centering.
        let sub_data = if two_line {
            frame
                .secondary_text
                .as_deref()
                .and_then(|s| self.fmt_two_sub.as_ref().and_then(|sf| self.create_layout(s, sf, dip_h)))
        } else {
            None
        };

        let (main_top, sub_top) = if let Some((_, _, h2)) = &sub_data {
            let margin_y = ((dip_h - h1 - *h2) / 2.0).max(0.0);
            (margin_y, margin_y + h1)
        } else {
            (0.0, dip_h * 0.52)
        };

        let sung_x = if frame.has_karaoke_sweep {
            measure_utf16_x(&layout, frame.sung_utf16_pos, text_w)
        } else {
            text_w
        };

        let overflow = text_w > avail_w;
        let (origin_x, scroll_x) = aligned_origin_x(
            text_left,
            avail_w,
            text_w,
            sung_x,
            frame.has_karaoke_sweep,
            config.text_alignment,
        );

        // Subtle fade-in on line switch (keeping Lyricon calm & crisp).
        let line_opacity = trans_eased.unwrap_or(1.0).clamp(0.15, 1.0);

        let container_rect = D2D_RECT_F {
            left: text_left,
            top: 0.0,
            right: text_right,
            bottom: dip_h,
        };

        // Build outer container edge-fade OpacityMask (Left 12px, Right 24px) when line overflows.
        let need_left_fade = overflow && scroll_x > 1.0;
        let need_right_fade = overflow && (text_w - scroll_x - avail_w) > 1.0;
        let edge_brush: Option<ID2D1Brush> = if need_left_fade || need_right_fade {
            let lf = if need_left_fade {
                (12.0 / avail_w).clamp(0.01, 0.28)
            } else {
                0.0
            };
            let rf = if need_right_fade {
                (24.0 / avail_w).clamp(0.01, 0.38)
            } else {
                0.0
            };
            let right_start = (1.0 - rf).max(lf + 0.01);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: if need_left_fade { 0.0 } else { 1.0 },
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: lf,
                    color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                },
                D2D1_GRADIENT_STOP {
                    position: right_start,
                    color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: if need_right_fade { 0.0 } else { 1.0 },
                    },
                },
            ];
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: text_left, y: 0.0 },
                endPoint: D2D_POINT_2F { x: text_right, y: 0.0 },
            };
            self.render_target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()
                .and_then(|c| self.render_target.CreateLinearGradientBrush(&props, None, &c).ok())
                .map(|b| b.into())
        } else {
            None
        };

        // Push outer container clip + optional edge-fade opacity mask layer.
        let mut outer_params = D2D1_LAYER_PARAMETERS {
            contentBounds: container_rect,
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: line_opacity,
            opacityBrush: ManuallyDrop::new(edge_brush),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        self.render_target.PushLayer(&outer_params, &self.layer_edge);

        // Color layer brush: Static dual-color gradient `主色 1 -> 主色 2` spanning full line width
        // (so even short sentences exhibit both colors!), or optional animated flow if user enabled it.
        let color_brush: Option<ID2D1LinearGradientBrush> = if config.flow_gradient {
            let s = frame.palette.flow_stops;
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.00, color: to_d2d(s[0]) },
                D2D1_GRADIENT_STOP { position: 0.25, color: to_d2d(s[1]) },
                D2D1_GRADIENT_STOP { position: 0.50, color: to_d2d(s[2]) },
                D2D1_GRADIENT_STOP { position: 0.75, color: to_d2d(s[3]) },
                D2D1_GRADIENT_STOP { position: 1.00, color: to_d2d(s[0]) },
            ];
            let period = 240.0f32;
            let phase = (frame.anim_time_secs * 58.0) % period;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: phase, y: 0.0 },
                endPoint: D2D_POINT_2F { x: phase + period, y: dip_h * 0.35 },
            };
            self.render_target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_WRAP)
                .ok()
                .and_then(|c| self.render_target.CreateLinearGradientBrush(&props, None, &c).ok())
        } else {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: to_d2d(frame.palette.primary) },
                D2D1_GRADIENT_STOP { position: 1.0, color: to_d2d(frame.palette.primary_end) },
            ];
            let grad_end = origin_x + text_w.max(36.0);
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: origin_x, y: 0.0 },
                endPoint: D2D_POINT_2F { x: grad_end, y: 0.0 },
            };
            self.render_target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()
                .and_then(|c| self.render_target.CreateLinearGradientBrush(&props, None, &c).ok())
        };

        let unlit_col = to_d2d(frame.palette.unsung);
        let fallback_primary_col = to_d2d(frame.palette.primary);

        if let (Ok(unlit_brush), Ok(fallback_brush)) = (
            self.render_target.CreateSolidColorBrush(&unlit_col, None),
            self.render_target.CreateSolidColorBrush(&fallback_primary_col, None),
        ) {
            let lit_brush: &ID2D1Brush = match color_brush.as_ref() {
                Some(b) => b,
                None => &fallback_brush,
            };

            if frame.has_karaoke_sweep {
                // Wide 15% feathering transition band (Lyricon signature soft sweep!).
                let feather_w = (text_w * 0.15).clamp(20.0, 96.0);
                let sweep_start = origin_x + sung_x;
                let sweep_end = sweep_start + feather_w;

                // Pass 1: Unsung 35% low-brightness base (0% -> 100% across [sweep_start, sweep_end])
                // Complementary mask ensures zero muddy overlap under the lit dual-color gradient.
                let unlit_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.0 },
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                    },
                ];
                let mask_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: sweep_start, y: 0.0 },
                    endPoint: D2D_POINT_2F { x: sweep_end, y: 0.0 },
                };
                if let Ok(coll) = self.render_target.CreateGradientStopCollection(
                    &unlit_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    if let Ok(mask_brush) =
                        self.render_target.CreateLinearGradientBrush(&mask_props, None, &coll)
                    {
                        let mask_base: ID2D1Brush = mask_brush.into();
                        let mut p1 = D2D1_LAYER_PARAMETERS {
                            contentBounds: container_rect,
                            geometricMask: ManuallyDrop::new(None),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: 1.0,
                            opacityBrush: ManuallyDrop::new(Some(mask_base)),
                            layerOptions: D2D1_LAYER_OPTIONS_NONE,
                        };
                        self.render_target.PushLayer(&p1, &self.layer_pass);
                        self.render_target.DrawTextLayout(
                            D2D_POINT_2F { x: origin_x, y: main_top },
                            &layout,
                            &unlit_brush,
                            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                        self.render_target.PopLayer();
                        ManuallyDrop::drop(&mut p1.geometricMask);
                        ManuallyDrop::drop(&mut p1.opacityBrush);
                    }
                }

                // Pass 2: Dual-color gradient (`主色 1 -> 主色 2`) with 15% wide feathered OpacityMask
                // (100% opaque for 0%..progress, smoothly feathering 100% -> 0% over +15% band).
                let lit_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.0 },
                    },
                ];
                if let Ok(coll) = self.render_target.CreateGradientStopCollection(
                    &lit_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    if let Ok(mask_brush) =
                        self.render_target.CreateLinearGradientBrush(&mask_props, None, &coll)
                    {
                        let mask_base: ID2D1Brush = mask_brush.into();
                        let mut p2 = D2D1_LAYER_PARAMETERS {
                            contentBounds: container_rect,
                            geometricMask: ManuallyDrop::new(None),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: 1.0,
                            opacityBrush: ManuallyDrop::new(Some(mask_base)),
                            layerOptions: D2D1_LAYER_OPTIONS_NONE,
                        };
                        self.render_target.PushLayer(&p2, &self.layer_pass);
                        self.render_target.DrawTextLayout(
                            D2D_POINT_2F { x: origin_x, y: main_top },
                            &layout,
                            lit_brush,
                            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                        self.render_target.PopLayer();
                        ManuallyDrop::drop(&mut p2.geometricMask);
                        ManuallyDrop::drop(&mut p2.opacityBrush);
                    }
                }
            } else {
                // Idle / song-title fallback: full dual-color gradient.
                self.render_target.DrawTextLayout(
                    D2D_POINT_2F { x: origin_x, y: main_top },
                    &layout,
                    lit_brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }

        // Optional translation line rendered with its OWN independent color style, flow toggle, and optional sweep!
        if let Some((sub_layout, sub_w, _)) = sub_data {
            let sub_prog = if frame.has_karaoke_sweep {
                (frame.sung_utf16_pos / frame.primary_text.encode_utf16().count().max(1) as f32)
                    .clamp(0.0, 1.0)
            } else {
                1.0
            };
            let sub_focus_x = sub_prog * sub_w;
            let (sub_origin_x, _) = aligned_origin_x(
                text_left,
                avail_w,
                sub_w,
                sub_focus_x,
                frame.has_karaoke_sweep,
                config.text_alignment,
            );
            self.draw_secondary_line(
                &sub_layout,
                sub_origin_x,
                sub_top,
                sub_w,
                sub_focus_x,
                frame.has_karaoke_sweep && config.secondary_karaoke_sweep,
                frame.secondary_palette,
                config.secondary_color_style,
                config.secondary_flow_gradient,
                frame.anim_time_secs,
                dip_h,
                container_rect,
                1.0,
            );
        }

        self.render_target.PopLayer();
        ManuallyDrop::drop(&mut outer_params.geometricMask);
        ManuallyDrop::drop(&mut outer_params.opacityBrush);
    }

    /// Render the second line (translation) using its independent `ColorStyle`, flow toggle, and optional 15% sweep.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_secondary_line(
        &self,
        sub_layout: &IDWriteTextLayout,
        origin_x: f32,
        sub_top: f32,
        sub_w: f32,
        sung_x: f32,
        enable_sweep: bool,
        pal: crate::ui::monet::MonetPalette,
        style: ColorStyle,
        flow_gradient: bool,
        anim_time_secs: f32,
        dip_h: f32,
        container_rect: D2D_RECT_F,
        opacity: f32,
    ) {
        if opacity <= 0.01 {
            return;
        }
        let to_d2d = |c: Rgba, alpha_scale: f32| D2D1_COLOR_F {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a * alpha_scale,
        };

        let is_native = style == ColorStyle::TaskbarNative && !flow_gradient;
        let grad_brush: Option<ID2D1LinearGradientBrush> = if is_native {
            None
        } else if flow_gradient {
            let s = pal.flow_stops;
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.00, color: to_d2d(s[0], opacity) },
                D2D1_GRADIENT_STOP { position: 0.25, color: to_d2d(s[1], opacity) },
                D2D1_GRADIENT_STOP { position: 0.50, color: to_d2d(s[2], opacity) },
                D2D1_GRADIENT_STOP { position: 0.75, color: to_d2d(s[3], opacity) },
                D2D1_GRADIENT_STOP { position: 1.00, color: to_d2d(s[0], opacity) },
            ];
            let period = 240.0f32;
            let phase = (anim_time_secs * 58.0) % period;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: phase, y: 0.0 },
                endPoint: D2D_POINT_2F { x: phase + period, y: dip_h * 0.35 },
            };
            self.render_target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_WRAP)
                .ok()
                .and_then(|c| self.render_target.CreateLinearGradientBrush(&props, None, &c).ok())
        } else {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: to_d2d(pal.primary, opacity) },
                D2D1_GRADIENT_STOP { position: 1.0, color: to_d2d(pal.primary_end, opacity) },
            ];
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: origin_x, y: 0.0 },
                endPoint: D2D_POINT_2F { x: origin_x + sub_w.max(36.0), y: 0.0 },
            };
            self.render_target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()
                .and_then(|c| self.render_target.CreateLinearGradientBrush(&props, None, &c).ok())
        };

        let solid_col = if is_native {
            to_d2d(pal.secondary, opacity)
        } else {
            to_d2d(pal.primary, opacity)
        };
        let unlit_col = to_d2d(pal.unsung, opacity);

        let (Ok(solid_brush), Ok(unlit_brush)) = (
            self.render_target.CreateSolidColorBrush(&solid_col, None),
            self.render_target.CreateSolidColorBrush(&unlit_col, None),
        ) else {
            return;
        };

        let lit_brush: &ID2D1Brush = match grad_brush.as_ref() {
            Some(b) => b,
            None => &solid_brush,
        };

        if enable_sweep && !is_native {
            let feather_w = (sub_w * 0.15).clamp(18.0, 84.0);
            let sweep_start = origin_x + sung_x;
            let sweep_end = sweep_start + feather_w;
            let mask_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: sweep_start, y: 0.0 },
                endPoint: D2D_POINT_2F { x: sweep_end, y: 0.0 },
            };

            // Pass 1: unlit base
            let unlit_stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.0 } },
                D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } },
            ];
            if let Ok(coll) = self.render_target.CreateGradientStopCollection(
                &unlit_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(mb) = self.render_target.CreateLinearGradientBrush(&mask_props, None, &coll) {
                    let mb_base: ID2D1Brush = mb.into();
                    let mut p1 = D2D1_LAYER_PARAMETERS {
                        contentBounds: container_rect,
                        geometricMask: ManuallyDrop::new(None),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: ManuallyDrop::new(Some(mb_base)),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    self.render_target.PushLayer(&p1, &self.layer_pass);
                    self.render_target.DrawTextLayout(
                        D2D_POINT_2F { x: origin_x, y: sub_top },
                        sub_layout,
                        &unlit_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                    self.render_target.PopLayer();
                    ManuallyDrop::drop(&mut p1.geometricMask);
                    ManuallyDrop::drop(&mut p1.opacityBrush);
                }
            }

            // Pass 2: lit feathered gradient
            let lit_stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } },
                D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.0 } },
            ];
            if let Ok(coll) = self.render_target.CreateGradientStopCollection(
                &lit_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(mb) = self.render_target.CreateLinearGradientBrush(&mask_props, None, &coll) {
                    let mb_base: ID2D1Brush = mb.into();
                    let mut p2 = D2D1_LAYER_PARAMETERS {
                        contentBounds: container_rect,
                        geometricMask: ManuallyDrop::new(None),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: ManuallyDrop::new(Some(mb_base)),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    self.render_target.PushLayer(&p2, &self.layer_pass);
                    self.render_target.DrawTextLayout(
                        D2D_POINT_2F { x: origin_x, y: sub_top },
                        sub_layout,
                        lit_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                    self.render_target.PopLayer();
                    ManuallyDrop::drop(&mut p2.geometricMask);
                    ManuallyDrop::drop(&mut p2.opacityBrush);
                }
            }
        } else {
            self.render_target.DrawTextLayout(
                D2D_POINT_2F { x: origin_x, y: sub_top },
                sub_layout,
                lit_brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }

    /// Optional pure white/black Windows native style (matching `mo-jinran/Taskbar-Lyrics`).
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_taskbar_native(
        &self,
        frame: &RenderFrame,
        config: &AppConfig,
        trans_eased: Option<f32>,
        text_left: f32,
        text_right: f32,
        avail_w: f32,
        dip_h: f32,
    ) {
        let to_d2d = |c: Rgba| D2D1_COLOR_F {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        };

        let draw_pair = |primary_s: &str,
                         secondary_s: Option<&str>,
                         opacity: f32,
                         shift_x: f32,
                         shift_y: f32| {
            if opacity <= 0.01 {
                return;
            }
            let mut p_col = to_d2d(frame.palette.primary);
            p_col.a *= opacity;
            let Ok(p_brush) = self.render_target.CreateSolidColorBrush(&p_col, None) else {
                return;
            };

            let has_sub = config.show_translation
                && secondary_s.map(|t| !t.trim().is_empty()).unwrap_or(false)
                && dip_h >= 34.0;

            if has_sub {
                if let (Some(f1), Some(f2)) = (self.fmt_two_main.as_ref(), self.fmt_two_sub.as_ref()) {
                    if let (Some((l1, w1, h1)), Some((l2, w2, h2))) = (
                        self.create_layout(primary_s, f1, dip_h),
                        self.create_layout(secondary_s.unwrap_or(""), f2, dip_h),
                    ) {
                        let margin_y = ((dip_h - h1 - h2) / 2.0).max(0.0);
                        let focus1 = if frame.has_karaoke_sweep {
                            measure_utf16_x(&l1, frame.sung_utf16_pos, w1)
                        } else {
                            0.0
                        };
                        let focus2 = if frame.has_karaoke_sweep {
                            let prog = (frame.sung_utf16_pos
                                / primary_s.encode_utf16().count().max(1) as f32)
                                .clamp(0.0, 1.0);
                            prog * w2
                        } else {
                            0.0
                        };
                        let (ox1, _) = aligned_origin_x(
                            text_left,
                            avail_w,
                            w1,
                            focus1,
                            frame.has_karaoke_sweep,
                            config.text_alignment,
                        );
                        let (ox2, _) = aligned_origin_x(
                            text_left,
                            avail_w,
                            w2,
                            focus2,
                            frame.has_karaoke_sweep,
                            config.text_alignment,
                        );
                        let clip = D2D_RECT_F {
                            left: text_left,
                            top: 0.0,
                            right: text_right,
                            bottom: dip_h,
                        };
                        self.render_target
                            .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        self.render_target.DrawTextLayout(
                            D2D_POINT_2F { x: ox1 + shift_x, y: margin_y + shift_y },
                            &l1,
                            &p_brush,
                            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        );
                        self.draw_secondary_line(
                            &l2,
                            ox2 + shift_x,
                            margin_y + h1 + shift_y,
                            w2,
                            focus2,
                            frame.has_karaoke_sweep && config.secondary_karaoke_sweep,
                            frame.secondary_palette,
                            config.secondary_color_style,
                            config.secondary_flow_gradient,
                            frame.anim_time_secs,
                            dip_h,
                            clip,
                            opacity,
                        );
                        self.render_target.PopAxisAlignedClip();
                    }
                }
            } else if let Some(f1) = self.fmt_single.as_ref() {
                if let Some((l1, w1, _)) = self.create_layout(primary_s, f1, dip_h) {
                    let focus1 = if frame.has_karaoke_sweep {
                        measure_utf16_x(&l1, frame.sung_utf16_pos, w1)
                    } else {
                        0.0
                    };
                    let (ox1, _) = aligned_origin_x(
                        text_left,
                        avail_w,
                        w1,
                        focus1,
                        frame.has_karaoke_sweep,
                        config.text_alignment,
                    );
                    let clip = D2D_RECT_F {
                        left: text_left,
                        top: 0.0,
                        right: text_right,
                        bottom: dip_h,
                    };
                    self.render_target
                        .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    self.render_target.DrawTextLayout(
                        D2D_POINT_2F { x: ox1 + shift_x, y: shift_y },
                        &l1,
                        &p_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                    self.render_target.PopAxisAlignedClip();
                }
            }
        };

        if let Some(eased) = trans_eased {
            if let Some((ref prev_p, ref prev_s)) = self.prev_line {
                draw_pair(
                    prev_p,
                    prev_s.as_deref(),
                    1.0 - eased,
                    -self.transition_dir * 10.0 * eased,
                    -2.0 * eased,
                );
            }
            draw_pair(
                &frame.primary_text,
                frame.secondary_text.as_deref(),
                eased,
                self.transition_dir * 10.0 * (1.0 - eased),
                2.0 * (1.0 - eased),
            );
        } else {
            draw_pair(&frame.primary_text, frame.secondary_text.as_deref(), 1.0, 0.0, 0.0);
        }
    }

    fn create_layout(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        height_dip: f32,
    ) -> Option<(IDWriteTextLayout, f32, f32)> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, 10000.0, height_dip.max(10.0))
                .ok()?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics).ok()?;
            Some((
                layout,
                metrics.widthIncludingTrailingWhitespace.max(metrics.width),
                metrics.height,
            ))
        }
    }
}

#[cfg(windows)]
impl Drop for TaskbarRenderer {
    fn drop(&mut self) {
        unsafe {
            if !self.old_obj.0.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
            }
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap);
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

/// Dedicated Direct2D layered renderer for the click-through Windows Start-button album cover overlay.
/// Renders a crisp 64x64 cover bitmap clipped to a Fluent rounded square completely covering the 24 DIP Start logo.
#[cfg(windows)]
pub struct StartCoverRenderer {
    d2d_factory: ID2D1Factory,
    render_target: ID2D1DCRenderTarget,
    layer: ID2D1Layer,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    buf_size: i32,
    last_dpi: u32,
    cached_cover_ptr: Option<usize>,
    cached_cover_bmp: Option<ID2D1Bitmap>,
}

#[cfg(windows)]
impl StartCoverRenderer {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                ..Default::default()
            };
            let render_target = d2d_factory.CreateDCRenderTarget(&rt_props)?;
            let layer = render_target.CreateLayer(None)?;

            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(HWND::default(), screen_dc);

            Ok(Self {
                d2d_factory,
                render_target,
                layer,
                mem_dc,
                bitmap: HBITMAP::default(),
                old_obj: HGDIOBJ::default(),
                buf_size: 0,
                last_dpi: 96,
                cached_cover_ptr: None,
                cached_cover_bmp: None,
            })
        }
    }

    fn ensure_surface(&mut self, size: i32) {
        if self.buf_size == size && !self.bitmap.0.is_null() {
            return;
        }
        unsafe {
            if !self.old_obj.0.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
                self.old_obj = HGDIOBJ::default();
            }
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap);
                self.bitmap = HBITMAP::default();
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size,
                    biHeight: -size,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            if let Ok(bmp) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                self.old_obj = SelectObject(self.mem_dc, bmp);
                self.bitmap = bmp;
                self.buf_size = size;
            }
        }
    }

    fn ensure_bitmap(&mut self, art: &ArtworkData) -> Option<ID2D1Bitmap> {
        let ptr_id = Arc::as_ptr(&art.icon_bgra) as usize;
        if self.cached_cover_ptr == Some(ptr_id) {
            if let Some(ref bmp) = self.cached_cover_bmp {
                return Some(bmp.clone());
            }
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U {
            width: art.icon_width,
            height: art.icon_height,
        };
        unsafe {
            match self.render_target.CreateBitmap(
                size,
                Some(art.icon_bgra.as_ptr() as *const core::ffi::c_void),
                art.icon_width * 4,
                &props,
            ) {
                Ok(bmp) => {
                    self.cached_cover_ptr = Some(ptr_id);
                    self.cached_cover_bmp = Some(bmp.clone());
                    Some(bmp)
                }
                Err(_) => None,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_cover(
        &mut self,
        hwnd: HWND,
        win_x: i32,
        win_y: i32,
        canvas_px: i32,
        dpi: u32,
        icon_dip: f32,
        is_light_taskbar: bool,
        drag_unlocked: bool,
        art: &ArtworkData,
    ) {
        if canvas_px <= 0 {
            return;
        }
        self.ensure_surface(canvas_px);
        let Some(bmp) = self.ensure_bitmap(art) else {
            return;
        };

        let dpi_f = dpi.max(96) as f32;
        if self.last_dpi != dpi {
            unsafe {
                self.render_target.SetDpi(dpi_f, dpi_f);
            }
            self.last_dpi = dpi;
        }

        let canvas_dip = (canvas_px as f32) * 96.0 / dpi_f;
        let draw_sz = icon_dip.min(canvas_dip - 2.0).max(20.0);
        let pad = (canvas_dip - draw_sz) * 0.5;
        let radius = (draw_sz * 0.22).clamp(5.0, 8.0);

        let icon_rect = D2D_RECT_F {
            left: pad,
            top: pad,
            right: pad + draw_sz,
            bottom: pad + draw_sz,
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: icon_rect,
            radiusX: radius,
            radiusY: radius,
        };

        unsafe {
            let bind_rect = RECT {
                left: 0,
                top: 0,
                right: canvas_px,
                bottom: canvas_px,
            };
            if self.render_target.BindDC(self.mem_dc, &bind_rect).is_err() {
                return;
            }

            self.render_target.BeginDraw();
            self.render_target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // 1. Subtle soft elevation shadow beneath the cover icon.
            let shadow_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: icon_rect.left,
                    top: icon_rect.top + 1.0,
                    right: icon_rect.right,
                    bottom: icon_rect.bottom + 1.2,
                },
                radiusX: radius,
                radiusY: radius,
            };
            let shadow_col = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: if is_light_taskbar { 0.16 } else { 0.30 },
            };
            if let Ok(sb) = self.render_target.CreateSolidColorBrush(&shadow_col, None) {
                self.render_target.FillRoundedRectangle(&shadow_rect, &sb);
            }

            // 2. Opaque album artwork clipped cleanly to the rounded square (100% hides Start logo underneath!).
            if let Ok(geom) = self.d2d_factory.CreateRoundedRectangleGeometry(&rounded) {
                let geom_base: ID2D1Geometry = geom.into();
                let mut params = D2D1_LAYER_PARAMETERS {
                    contentBounds: icon_rect,
                    geometricMask: ManuallyDrop::new(Some(geom_base)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                self.render_target.PushLayer(&params, &self.layer);
                self.render_target.DrawBitmap(
                    &bmp,
                    Some(&icon_rect),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
                self.render_target.PopLayer();
                ManuallyDrop::drop(&mut params.geometricMask);
                ManuallyDrop::drop(&mut params.opacityBrush);
            }

            // 3. Fluent hairline border ring (bright accent ring when cover drag mode is unlocked!).
            let (ring_col, ring_width) = if drag_unlocked {
                (D2D1_COLOR_F { r: 0.25, g: 0.65, b: 1.0, a: 0.95 }, 1.6)
            } else if is_light_taskbar {
                (D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.14 }, 0.75)
            } else {
                (D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.22 }, 0.75)
            };
            if let Ok(rb) = self.render_target.CreateSolidColorBrush(&ring_col, None) {
                self.render_target.DrawRoundedRectangle(&rounded, &rb, ring_width, None);
            }

            let _ = self.render_target.EndDraw(None, None);

            let pt_dst = POINT { x: win_x, y: win_y };
            let pt_src = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: canvas_px,
                cy: canvas_px,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                Some(&size),
                self.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

#[cfg(windows)]
impl Drop for StartCoverRenderer {
    fn drop(&mut self) {
        unsafe {
            if !self.old_obj.0.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
            }
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap);
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

/// Compute `(origin_x, scroll_x)` for a lyric line of width `text_w` inside `[text_left, text_left + avail_w]`.
/// - When `text_w <= avail_w`, aligns cleanly to `Left`, `Center`, or `Right`.
/// - When `text_w > avail_w`, scrolls smoothly to keep `focus_x` visible inside the slot.
pub fn aligned_origin_x(
    text_left: f32,
    avail_w: f32,
    text_w: f32,
    focus_x: f32,
    scrolling_enabled: bool,
    alignment: TextAlignment,
) -> (f32, f32) {
    if text_w > avail_w {
        let scroll_x = if scrolling_enabled {
            (focus_x - avail_w * 0.42).clamp(0.0, text_w - avail_w)
        } else {
            0.0
        };
        (text_left - scroll_x, scroll_x)
    } else {
        let offset = match alignment {
            TextAlignment::Left => 0.0,
            TextAlignment::Center => (avail_w - text_w) * 0.5,
            TextAlignment::Right => avail_w - text_w,
        };
        (text_left + offset, 0.0)
    }
}

/// Convert a fractional UTF-16 code-unit position into exact pixel X using DirectWrite hit-testing.
#[cfg(windows)]
fn measure_utf16_x(layout: &IDWriteTextLayout, utf16_pos: f32, total_width: f32) -> f32 {
    if utf16_pos <= 0.0 {
        return 0.0;
    }
    let idx = utf16_pos.floor() as u32;
    let frac = (utf16_pos - idx as f32).clamp(0.0, 1.0);

    unsafe {
        let mut x0 = 0.0f32;
        let mut y0 = 0.0f32;
        let mut m0 = Default::default();
        if layout.HitTestTextPosition(idx, false, &mut x0, &mut y0, &mut m0).is_err() {
            return total_width;
        }
        let mut x1 = x0;
        let mut y1 = 0.0f32;
        let mut m1 = Default::default();
        if layout.HitTestTextPosition(idx, true, &mut x1, &mut y1, &mut m1).is_ok() {
            (x0 + (x1 - x0) * frac).clamp(0.0, total_width)
        } else {
            x0.clamp(0.0, total_width)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_short_lines_left_center_right() {
        assert_eq!(aligned_origin_x(30.0, 400.0, 100.0, 50.0, true, TextAlignment::Left), (30.0, 0.0));
        assert_eq!(aligned_origin_x(30.0, 400.0, 100.0, 50.0, true, TextAlignment::Center), (180.0, 0.0));
        assert_eq!(aligned_origin_x(30.0, 400.0, 100.0, 50.0, true, TextAlignment::Right), (330.0, 0.0));
    }

    #[test]
    fn scrolls_overflowing_lines_smoothly() {
        let (ox, scroll) = aligned_origin_x(30.0, 200.0, 500.0, 200.0, true, TextAlignment::Center);
        assert!(scroll > 0.0 && scroll <= 300.0);
        assert!((ox - (30.0 - scroll)).abs() < 1e-4);
    }
}
