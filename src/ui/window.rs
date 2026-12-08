use crate::config::{AppConfig, AttachMode, ColorStyle, CoverIconMode, TaskbarAlignment, TextAlignment};
use crate::media::PlayerCommand;
use crate::ui::monet::{
    read_windows_accent_rgb, resolve_palette, resolve_secondary_palette, MonetPalette,
};
use crate::ui::renderer::{StartCoverRenderer, TaskbarRenderer};
use crate::ui::taskbar::{compute_start_cover_rect, query_taskbar_layout, TaskbarLayout};
use crate::ui::tray::{
    is_autostart_enabled, open_config_file, set_autostart_enabled, show_context_menu, TrayIcon,
    CMD_ALIGN_AUTO, CMD_ALIGN_CENTER, CMD_ALIGN_LEFT, CMD_ALIGN_RIGHT, CMD_ATTACH_EMBEDDED,
    CMD_ATTACH_OVERLAY, CMD_COLOR_AURORA_PRISM, CMD_COLOR_CUSTOM, CMD_COLOR_GOOGLE_BLUE,
    CMD_COLOR_LYRICON_DUAL, CMD_COLOR_MONET_DYNAMIC, CMD_COLOR_MONET_LAVENDER, CMD_COLOR_SAGE_MINT,
    CMD_COLOR_SAKURA_ROSE, CMD_COLOR_SYSTEM_ACCENT, CMD_COLOR_TASKBAR_NATIVE, CMD_COLOR_WARM_AMBER,
    CMD_COVER_HIDDEN, CMD_COVER_INLINE_LEFT, CMD_COVER_START_BUTTON, CMD_EXIT, CMD_FONT_LARGER,
    CMD_FONT_RESET, CMD_FONT_SMALLER, CMD_NEXT, CMD_OFFSET_EARLIER, CMD_OFFSET_LATER,
    CMD_OFFSET_RESET, CMD_OPEN_CONFIG, CMD_PLAY_PAUSE, CMD_PREV, CMD_REFRESH_LYRICS,
    CMD_RESET_COVER_OFFSET, CMD_SEC_COLOR_AURORA_PRISM, CMD_SEC_COLOR_CUSTOM,
    CMD_SEC_COLOR_GOOGLE_BLUE, CMD_SEC_COLOR_LYRICON_DUAL, CMD_SEC_COLOR_MONET_DYNAMIC,
    CMD_SEC_COLOR_MONET_LAVENDER, CMD_SEC_COLOR_SAGE_MINT, CMD_SEC_COLOR_SAKURA_ROSE,
    CMD_SEC_COLOR_SYSTEM_ACCENT, CMD_SEC_COLOR_TASKBAR_NATIVE, CMD_SEC_COLOR_WARM_AMBER,
    CMD_SEC_TOGGLE_FLOW_GRADIENT, CMD_SEC_TOGGLE_KARAOKE_SWEEP, CMD_START_COVER_LARGER,
    CMD_START_COVER_SMALLER, CMD_TEXT_ALIGN_CENTER, CMD_TEXT_ALIGN_LEFT, CMD_TEXT_ALIGN_RIGHT,
    CMD_TOGGLE_AUTOSTART, CMD_TOGGLE_CLICK_THROUGH, CMD_TOGGLE_COVER_CLICK_THROUGH,
    CMD_TOGGLE_FLOW_GRADIENT, CMD_TOGGLE_SHOW_IDLE, CMD_TOGGLE_TRANSLATION, WM_TRAY_CALLBACK,
};
use crate::ui::{RenderFrame, SharedState, UiControl};
use std::cell::RefCell;
use std::fs;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::mpsc;
use tracing::{info, warn};

#[cfg(windows)]
use windows::core::w;
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
#[cfg(windows)]
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(windows)]
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindow, GetWindowLongPtrW, KillTimer, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetParent, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, HWND_TOP,
    HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_DISPLAYCHANGE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_RENDER_ID: usize = 1;
const TIMER_LAYOUT_ID: usize = 2;

thread_local! {
    static APP_CTX: RefCell<Option<WindowApp>> = const { RefCell::new(None) };
}

struct WindowApp {
    hwnd: HWND,
    cover_hwnd: HWND,
    config: AppConfig,
    config_mtime: Option<SystemTime>,
    shared: SharedState,
    cmd_tx: mpsc::UnboundedSender<PlayerCommand>,
    refresh_lyrics_tx: mpsc::UnboundedSender<()>,
    ui_ctrl_rx: Option<mpsc::UnboundedReceiver<UiControl>>,
    notify_ipc_config: bool,
    renderer: TaskbarRenderer,
    cover_renderer: StartCoverRenderer,
    tray: TrayIcon,
    layout: Option<TaskbarLayout>,
    attached_parent: isize,
    is_visible: bool,
    cover_visible: bool,
    last_cover_render_sig: Option<(usize, i32, i32, i32, u32, u32, bool, bool)>,
    is_hovered: bool,
    dragging: bool,
    drag_start_cursor_x: i32,
    drag_start_custom_x: i32,
    cover_dragging: bool,
    cover_drag_start_cursor: (i32, i32),
    cover_drag_start_offset: (i32, i32),
    wm_taskbar_created: u32,
    last_tooltip: String,
    last_zorder_check: Instant,
    system_accent: Option<(u8, u8, u8)>,
    palette_from: Option<MonetPalette>,
    palette_target: Option<MonetPalette>,
    palette_current: Option<MonetPalette>,
    palette_anim_start: Option<Instant>,
    sec_palette_from: Option<MonetPalette>,
    sec_palette_target: Option<MonetPalette>,
    sec_palette_current: Option<MonetPalette>,
    sec_palette_anim_start: Option<Instant>,
    started_at: Instant,
}

#[cfg(windows)]
pub fn run_ui_loop(
    config: AppConfig,
    shared: SharedState,
    cmd_tx: mpsc::UnboundedSender<PlayerCommand>,
    refresh_lyrics_tx: mpsc::UnboundedSender<()>,
    ui_ctrl_rx: Option<mpsc::UnboundedReceiver<UiControl>>,
    notify_ipc_config: bool,
) -> windows::core::Result<()> {
    unsafe {
        // Initialize COM STA for Direct2D/DirectWrite/ShellExecuteW on the UI thread.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        // Per-Monitor V2 DPI awareness (gracefully ignored on pre-1703 Windows 10).
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("TaskbarLyricsRustClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        if config.click_through {
            ex_style |= WS_EX_TRANSPARENT;
        }

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            w!("Taskbar Lyrics"),
            WS_POPUP,
            0,
            0,
            320,
            40,
            HWND::default(),
            None,
            hinstance,
            None,
        )?;

        let cover_class = w!("TaskbarLyricsCoverClass");
        let wc_cover = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(cover_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: cover_class,
            ..Default::default()
        };
        RegisterClassExW(&wc_cover);

        let mut cover_ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        if config.cover_click_through {
            cover_ex |= WS_EX_TRANSPARENT;
        }
        let cover_hwnd = CreateWindowExW(
            cover_ex,
            cover_class,
            w!("Taskbar Lyrics Cover"),
            WS_POPUP,
            0,
            0,
            40,
            40,
            HWND::default(),
            None,
            hinstance,
            None,
        )?;

        let renderer = TaskbarRenderer::new()?;
        let cover_renderer = StartCoverRenderer::new()?;
        let tray = TrayIcon::new(hwnd);
        let wm_taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let config_mtime = fs::metadata(AppConfig::config_path())
            .and_then(|m| m.modified())
            .ok();

        let fps = config.fps.clamp(10, 60);
        let frame_interval_ms = (1000 / fps).max(16);

        // Show a brief startup banner on the taskbar so the user immediately sees it is running.
        if let Ok(mut st) = shared.write() {
            if st.snapshot.is_none() {
                st.osd_message = Some((
                    "♪ Taskbar Lyrics 已就绪".to_string(),
                    Instant::now() + Duration::from_secs(4),
                ));
            }
        }

        let mut app = WindowApp {
            hwnd,
            cover_hwnd,
            config,
            config_mtime,
            shared,
            cmd_tx,
            refresh_lyrics_tx,
            ui_ctrl_rx,
            notify_ipc_config,
            renderer,
            cover_renderer,
            tray,
            layout: None,
            attached_parent: 0,
            is_visible: false,
            cover_visible: false,
            last_cover_render_sig: None,
            is_hovered: false,
            dragging: false,
            drag_start_cursor_x: 0,
            drag_start_custom_x: 0,
            cover_dragging: false,
            cover_drag_start_cursor: (0, 0),
            cover_drag_start_offset: (0, 0),
            wm_taskbar_created,
            last_tooltip: String::new(),
            last_zorder_check: Instant::now(),
            system_accent: read_windows_accent_rgb(),
            palette_from: None,
            palette_target: None,
            palette_current: None,
            palette_anim_start: None,
            sec_palette_from: None,
            sec_palette_target: None,
            sec_palette_current: None,
            sec_palette_anim_start: None,
            started_at: Instant::now(),
        };

        app.refresh_layout();
        app.render_tick();

        APP_CTX.with(|cell| {
            *cell.borrow_mut() = Some(app);
        });

        SetTimer(hwnd, TIMER_RENDER_ID, frame_interval_ms, None);
        SetTimer(hwnd, TIMER_LAYOUT_ID, 600, None);

        info!("Taskbar Lyrics Win32 UI loop started");

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = KillTimer(hwnd, TIMER_RENDER_ID);
        let _ = KillTimer(hwnd, TIMER_LAYOUT_ID);
        let _ = DestroyWindow(cover_hwnd);

        APP_CTX.with(|cell| {
            *cell.borrow_mut() = None;
        });

        CoUninitialize();
    }

    Ok(())
}

#[cfg(windows)]
impl WindowApp {
    fn refresh_layout(&mut self) {
        self.check_config_hot_reload();
        self.system_accent = read_windows_accent_rgb();
        let next = query_taskbar_layout(&self.config);
        if next != self.layout {
            info!(?next, mode = ?self.config.attach_mode, "Taskbar layout updated");
        }
        self.layout = next;

        if let Some(layout) = next {
            self.sync_attach_mode(&layout);
        }
    }

    fn sync_attach_mode(&mut self, layout: &TaskbarLayout) {
        unsafe {
            match self.config.attach_mode {
                AttachMode::Embedded => {
                    if self.attached_parent != layout.taskbar_hwnd && layout.taskbar_hwnd != 0 {
                        let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                        let new_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
                        SetWindowLongPtrW(self.hwnd, GWL_STYLE, new_style);
                        let _ = SetParent(self.hwnd, HWND(layout.taskbar_hwnd as *mut core::ffi::c_void));
                        self.attached_parent = layout.taskbar_hwnd;
                    }
                }
                AttachMode::Overlay => {
                    if self.attached_parent != 0 {
                        let _ = SetParent(self.hwnd, HWND::default());
                        let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                        let new_style = (style & !(WS_CHILD.0 as isize)) | (WS_POPUP.0 as isize);
                        SetWindowLongPtrW(self.hwnd, GWL_STYLE, new_style);
                        self.attached_parent = 0;
                    }
                }
            }
        }
    }

    fn apply_click_through(&self) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let next = if self.config.click_through {
                ex | (WS_EX_TRANSPARENT.0 as isize)
            } else {
                ex & !(WS_EX_TRANSPARENT.0 as isize)
            };
            if next != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            }
        }
    }

    fn apply_cover_click_through(&mut self) {
        unsafe {
            let ex = GetWindowLongPtrW(self.cover_hwnd, GWL_EXSTYLE);
            let next = if self.config.cover_click_through {
                ex | (WS_EX_TRANSPARENT.0 as isize)
            } else {
                ex & !(WS_EX_TRANSPARENT.0 as isize)
            };
            if next != ex {
                SetWindowLongPtrW(self.cover_hwnd, GWL_EXSTYLE, next);
            }
        }
        self.last_cover_render_sig = None;
    }

    fn check_config_hot_reload(&mut self) {
        let path = AppConfig::config_path();
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let Ok(mtime) = meta.modified() else {
            return;
        };
        if self.config_mtime == Some(mtime) {
            return;
        }
        self.config_mtime = Some(mtime);
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(new_cfg) = serde_json::from_str::<AppConfig>(&raw) {
                self.config = new_cfg;
                self.apply_click_through();
                self.apply_cover_click_through();
                if self.notify_ipc_config {
                    crate::ipc::emit_config_changed(&self.config);
                }
                info!("Hot-reloaded config.json");
            }
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = self.config.save() {
            warn!("Failed to save config.json: {e}");
        } else {
            self.config_mtime = fs::metadata(AppConfig::config_path())
                .and_then(|m| m.modified())
                .ok();
            if self.notify_ipc_config {
                crate::ipc::emit_config_changed(&self.config);
            }
        }
    }

    /// Drain host IPC control commands (`ApplyConfigPatch`, `Shutdown`) on the UI thread.
    /// Returns `true` if a shutdown was requested.
    fn poll_ui_controls(&mut self) -> bool {
        let mut patches: Vec<serde_json::Value> = Vec::new();
        let mut shutdown = false;

        if let Some(ref mut rx) = self.ui_ctrl_rx {
            while let Ok(ctrl) = rx.try_recv() {
                match ctrl {
                    UiControl::ApplyConfigPatch(patch) => patches.push(patch),
                    UiControl::Shutdown => {
                        shutdown = true;
                        break;
                    }
                }
            }
        }

        if shutdown {
            self.set_visible(false);
            self.set_cover_visible(false);
            unsafe {
                let _ = DestroyWindow(self.hwnd);
                PostQuitMessage(0);
            }
            return true;
        }

        if !patches.is_empty() {
            let mut changed = false;
            for patch in patches {
                match crate::ipc::apply_config_patch(&self.config, &patch) {
                    Ok(next) => {
                        self.config = next;
                        changed = true;
                    }
                    Err(e) => {
                        warn!("Rejected invalid IPC config patch: {e}");
                    }
                }
            }
            if changed {
                self.apply_click_through();
                self.apply_cover_click_through();
                self.palette_target = None;
                self.sec_palette_target = None;
                self.last_cover_render_sig = None;
                self.refresh_layout();
                self.save_config();
            }
        }

        false
    }

    fn show_osd(&mut self, msg: String) {
        if let Ok(mut st) = self.shared.write() {
            st.osd_message = Some((msg, Instant::now() + Duration::from_millis(1600)));
        }
    }

    fn build_status_line(&self) -> String {
        if let Ok(st) = self.shared.read() {
            if let Some(ref snap) = st.snapshot {
                let state_tag = if snap.is_playing { "播放中" } else { "已暂停" };
                return format!(
                    "{} · {} | {}",
                    snap.origin.display_label(),
                    state_tag,
                    snap.title
                );
            }
        }
        "等待播放器（支持 Folia Stage API / SMTC）".to_string()
    }

    fn render_tick(&mut self) {
        if self.poll_ui_controls() {
            return;
        }

        let Some(layout) = self.layout else {
            self.set_visible(false);
            self.set_cover_visible(false);
            return;
        };

        if !layout.should_show {
            self.set_visible(false);
            self.set_cover_visible(false);
            return;
        }

        // Track hover state lightly via cursor rect check (works even without WM_MOUSELEAVE quirks).
        if !self.config.click_through && !self.dragging {
            unsafe {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() {
                    self.is_hovered = pt.x >= layout.x
                        && pt.x <= layout.x + layout.width
                        && pt.y >= layout.y
                        && pt.y <= layout.y + layout.height;
                }
            }
        } else if self.config.click_through {
            self.is_hovered = false;
        }

        let now = Instant::now();
        let anim_time_secs = now.saturating_duration_since(self.started_at).as_secs_f32();

        let (frame_opt, tooltip) = {
            let Ok(st) = self.shared.read() else {
                return;
            };

            let dual_colors = st.artwork.as_ref().and_then(|a| a.dual_colors);
            let target_palette = resolve_palette(
                &self.config,
                dual_colors,
                self.system_accent,
                layout.is_light_theme,
            );
            let target_sec_palette = resolve_secondary_palette(
                &self.config,
                dual_colors,
                self.system_accent,
                layout.is_light_theme,
            );

            // Exact 300ms smooth dual-color transition for primary & secondary lines on song/cover/theme change.
            let palette = step_palette_300ms(
                target_palette,
                now,
                &mut self.palette_from,
                &mut self.palette_target,
                &mut self.palette_current,
                &mut self.palette_anim_start,
            );
            let secondary_palette = step_palette_300ms(
                target_sec_palette,
                now,
                &mut self.sec_palette_from,
                &mut self.sec_palette_target,
                &mut self.sec_palette_current,
                &mut self.sec_palette_anim_start,
            );

            let tip = match &st.snapshot {
                Some(snap) => {
                    if snap.artist.is_empty() {
                        format!("Taskbar Lyrics - {}", snap.title)
                    } else {
                        format!("Taskbar Lyrics - {} - {}", snap.title, snap.artist)
                    }
                }
                None => "Taskbar Lyrics - 等待播放".to_string(),
            };

            // Check OSD message first.
            if let Some((ref msg, until)) = st.osd_message {
                if now < until {
                    let frame = RenderFrame {
                        primary_text: msg.clone(),
                        secondary_text: None,
                        sung_utf16_pos: msg.encode_utf16().count() as f32,
                        has_karaoke_sweep: false,
                        palette,
                        secondary_palette,
                        artwork: None,
                        anim_time_secs,
                        is_hovered: false,
                        is_osd: true,
                    };
                    (Some(frame), tip)
                } else {
                    (
                        self.compute_lyric_frame(&st, palette, secondary_palette, anim_time_secs, now),
                        tip,
                    )
                }
            } else {
                (
                    self.compute_lyric_frame(&st, palette, secondary_palette, anim_time_secs, now),
                    tip,
                )
            }
        };

        if tooltip != self.last_tooltip {
            self.tray.update_tooltip(&tooltip);
            self.last_tooltip = tooltip;
        }

        let Some(frame) = frame_opt else {
            self.set_visible(false);
            self.set_cover_visible(false);
            return;
        };

        // Update click-through album cover overlay on the Windows Start button.
        self.update_start_cover(&layout, frame.artwork.as_ref());

        let was_visible = self.is_visible;

        // Compute coordinates depending on Overlay vs Embedded mode.
        let (draw_x, draw_y, use_screen_pos) = match self.config.attach_mode {
            AttachMode::Overlay => (layout.x, layout.y, true),
            AttachMode::Embedded => (layout.x - layout.taskbar_left, 0, false),
        };

        if !use_screen_pos {
            // In Embedded (`WS_CHILD`) mode, position relative to Shell_TrayWnd and keep above Win11 XAML bridge.
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    draw_x,
                    draw_y,
                    layout.width,
                    layout.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        self.renderer.render_layered(
            self.hwnd,
            draw_x,
            draw_y,
            layout.width,
            layout.height,
            layout.dpi,
            use_screen_pos,
            &frame,
            &self.config,
        );

        self.set_visible(true);

        // In Overlay mode, ensure our window stays immediately above Shell_TrayWnd whenever the taskbar
        // or TranslucentTB touches Z-order (checked cheaply every tick via GetWindow GW_HWNDPREV).
        if self.config.attach_mode == AttachMode::Overlay {
            let needs_lift = !was_visible
                || is_behind_taskbar(self.hwnd, layout.taskbar_hwnd)
                || now.duration_since(self.last_zorder_check) >= Duration::from_millis(1500);
            if needs_lift {
                self.last_zorder_check = now;
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }
    }

    fn compute_lyric_frame(
        &self,
        st: &crate::ui::SharedPlaybackState,
        palette: MonetPalette,
        secondary_palette: MonetPalette,
        anim_time_secs: f32,
        now: Instant,
    ) -> Option<RenderFrame> {
        let Some(snap) = st.snapshot.as_ref() else {
            if self.config.show_when_idle {
                let idle = "等待播放".to_string();
                return Some(RenderFrame {
                    sung_utf16_pos: idle.encode_utf16().count() as f32,
                    primary_text: idle,
                    secondary_text: None,
                    has_karaoke_sweep: false,
                    palette,
                    secondary_palette,
                    artwork: None,
                    anim_time_secs,
                    is_hovered: self.is_hovered,
                    is_osd: false,
                });
            }
            return None;
        };

        // Auto-hide when paused longer than configured threshold.
        if self.config.hide_when_paused_secs > 0
            && !st.clock.is_playing()
            && st.clock.paused_duration_secs(now) >= self.config.hide_when_paused_secs
        {
            return None;
        }

        let raw_pos = st.clock.position_ms_at(now) as i64;
        let effective_pos = (raw_pos + self.config.offset_ms + st.host_offset_ms).max(0) as u64;

        if let Some(ref doc) = st.lyrics {
            if let Some(active) = doc.at(effective_pos) {
                return Some(RenderFrame {
                    primary_text: active.text,
                    secondary_text: active.translation,
                    sung_utf16_pos: active.sung_utf16_pos,
                    has_karaoke_sweep: doc.is_synced,
                    palette,
                    secondary_palette,
                    artwork: st.artwork.clone(),
                    anim_time_secs,
                    is_hovered: self.is_hovered,
                    is_osd: false,
                });
            }
        }

        if !self.config.show_track_fallback {
            return None;
        }

        let fallback_primary = if snap.artist.is_empty() {
            snap.title.clone()
        } else {
            format!("{} - {}", snap.title, snap.artist)
        };
        let fallback_sub = if st.lyrics_loading {
            Some("正在加载歌词…".to_string())
        } else {
            None
        };

        Some(RenderFrame {
            primary_text: fallback_primary.clone(),
            secondary_text: fallback_sub,
            sung_utf16_pos: fallback_primary.encode_utf16().count() as f32,
            has_karaoke_sweep: false,
            palette,
            secondary_palette,
            artwork: st.artwork.clone(),
            anim_time_secs,
            is_hovered: self.is_hovered,
            is_osd: false,
        })
    }

    fn set_visible(&mut self, show: bool) {
        if self.is_visible == show {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        self.is_visible = show;
    }

    fn set_cover_visible(&mut self, show: bool) {
        if self.cover_visible == show {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.cover_hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        self.cover_visible = show;
        if !show {
            self.last_cover_render_sig = None;
        }
    }

    fn update_start_cover(
        &mut self,
        layout: &TaskbarLayout,
        artwork: Option<&crate::ui::monet::ArtworkData>,
    ) {
        if self.config.cover_icon_mode != CoverIconMode::StartButton {
            self.set_cover_visible(false);
            return;
        }
        let (Some(start_rect), Some(art)) = (layout.start_button_rect, artwork) else {
            self.set_cover_visible(false);
            return;
        };

        let (cx, cy, csz, _) = compute_start_cover_rect(
            start_rect,
            layout.y,
            layout.y + layout.height,
            layout.dpi,
            self.config.start_cover_size,
            self.config.start_cover_offset_x,
            self.config.start_cover_offset_y,
        );

        let art_ptr = std::sync::Arc::as_ptr(&art.icon_bgra) as usize;
        let size_key = (self.config.start_cover_size * 10.0) as u32;
        let drag_unlocked = !self.config.cover_click_through;
        let sig = (
            art_ptr,
            cx,
            cy,
            csz,
            layout.dpi,
            size_key,
            layout.is_light_theme,
            drag_unlocked,
        );
        let was_visible = self.cover_visible;

        if self.last_cover_render_sig != Some(sig) {
            self.cover_renderer.render_cover(
                self.cover_hwnd,
                cx,
                cy,
                csz,
                layout.dpi,
                self.config.start_cover_size,
                layout.is_light_theme,
                drag_unlocked,
                art,
            );
            self.last_cover_render_sig = Some(sig);
        }

        self.set_cover_visible(true);

        if !was_visible || is_behind_taskbar(self.cover_hwnd, layout.taskbar_hwnd) {
            unsafe {
                let _ = SetWindowPos(
                    self.cover_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    fn apply_menu_command(&mut self, cmd: usize) -> bool {
        match cmd {
            CMD_PLAY_PAUSE => {
                let _ = self.cmd_tx.send(PlayerCommand::TogglePlayPause);
            }
            CMD_PREV => {
                let _ = self.cmd_tx.send(PlayerCommand::Previous);
            }
            CMD_NEXT => {
                let _ = self.cmd_tx.send(PlayerCommand::Next);
            }
            CMD_OFFSET_EARLIER => {
                self.config.offset_ms += 500;
                self.save_config();
                self.show_osd(format!("歌词偏移 {:+}ms", self.config.offset_ms));
            }
            CMD_OFFSET_LATER => {
                self.config.offset_ms -= 500;
                self.save_config();
                self.show_osd(format!("歌词偏移 {:+}ms", self.config.offset_ms));
            }
            CMD_OFFSET_RESET => {
                self.config.offset_ms = 0;
                self.save_config();
                self.show_osd("歌词偏移已重置 (0ms)".to_string());
            }
            CMD_COLOR_LYRICON_DUAL => {
                self.config.color_style = ColorStyle::LyriconDual;
                self.config.flow_gradient = false;
                self.save_config();
                self.show_osd("配色: Lyricon 封面双色渐变 + 羽化扫光".to_string());
            }
            CMD_COLOR_TASKBAR_NATIVE => {
                self.config.color_style = ColorStyle::TaskbarNative;
                self.config.flow_gradient = false;
                self.save_config();
                self.show_osd("配色: 经典原生 (Taskbar-Lyrics 风格)".to_string());
            }
            CMD_TOGGLE_FLOW_GRADIENT => {
                self.config.flow_gradient = !self.config.flow_gradient;
                if self.config.flow_gradient && self.config.color_style == ColorStyle::TaskbarNative {
                    self.config.color_style = ColorStyle::MonetDynamic;
                }
                self.save_config();
                self.show_osd(if self.config.flow_gradient {
                    "已开启: 动态流光渐变".to_string()
                } else {
                    "已关闭: 动态流光渐变".to_string()
                });
            }
            CMD_COLOR_MONET_DYNAMIC => {
                self.config.color_style = ColorStyle::MonetDynamic;
                self.config.flow_gradient = true;
                self.save_config();
                self.show_osd("配色: 莫奈动态流光 (随专辑封面)".to_string());
            }
            CMD_COLOR_AURORA_PRISM => {
                self.config.color_style = ColorStyle::AuroraPrism;
                self.config.flow_gradient = true;
                self.save_config();
                self.show_osd("配色: 极光彩虹流光 (Aurora Prism)".to_string());
            }
            CMD_COLOR_SYSTEM_ACCENT => {
                self.config.color_style = ColorStyle::SystemAccent;
                self.system_accent = read_windows_accent_rgb();
                self.save_config();
                self.show_osd("配色: 跟随系统主题色 (MD3)".to_string());
            }
            CMD_COLOR_GOOGLE_BLUE => {
                self.config.color_style = ColorStyle::GoogleBlue;
                self.save_config();
                self.show_osd("配色: 谷歌蓝 (Google Blue)".to_string());
            }
            CMD_COLOR_MONET_LAVENDER => {
                self.config.color_style = ColorStyle::MonetLavender;
                self.save_config();
                self.show_osd("配色: 莫奈薰衣草".to_string());
            }
            CMD_COLOR_SAGE_MINT => {
                self.config.color_style = ColorStyle::SageMint;
                self.save_config();
                self.show_osd("配色: 薄荷青 (Sage Mint)".to_string());
            }
            CMD_COLOR_SAKURA_ROSE => {
                self.config.color_style = ColorStyle::SakuraRose;
                self.save_config();
                self.show_osd("配色: 樱花粉 (Sakura Rose)".to_string());
            }
            CMD_COLOR_WARM_AMBER => {
                self.config.color_style = ColorStyle::WarmAmber;
                self.save_config();
                self.show_osd("配色: 琥珀金 (Warm Amber)".to_string());
            }
            CMD_COLOR_CUSTOM => {
                self.config.color_style = ColorStyle::Custom;
                self.save_config();
                self.show_osd("主歌词配色: 自定义十六进制".to_string());
            }
            CMD_SEC_COLOR_LYRICON_DUAL => {
                self.config.secondary_color_style = ColorStyle::LyriconDual;
                self.config.secondary_flow_gradient = false;
                self.save_config();
                self.show_osd("副行配色: Lyricon 封面双色渐变".to_string());
            }
            CMD_SEC_COLOR_TASKBAR_NATIVE => {
                self.config.secondary_color_style = ColorStyle::TaskbarNative;
                self.config.secondary_flow_gradient = false;
                self.save_config();
                self.show_osd("副行配色: 经典原生 (纯白/纯黑)".to_string());
            }
            CMD_SEC_TOGGLE_FLOW_GRADIENT => {
                self.config.secondary_flow_gradient = !self.config.secondary_flow_gradient;
                if self.config.secondary_flow_gradient
                    && self.config.secondary_color_style == ColorStyle::TaskbarNative
                {
                    self.config.secondary_color_style = ColorStyle::MonetDynamic;
                }
                self.save_config();
                self.show_osd(if self.config.secondary_flow_gradient {
                    "副行: 已开启流光流动".to_string()
                } else {
                    "副行: 已关闭流光流动".to_string()
                });
            }
            CMD_SEC_TOGGLE_KARAOKE_SWEEP => {
                self.config.secondary_karaoke_sweep = !self.config.secondary_karaoke_sweep;
                self.save_config();
                self.show_osd(if self.config.secondary_karaoke_sweep {
                    "副行: 已开启同步羽化扫光".to_string()
                } else {
                    "副行: 已关闭同步扫光".to_string()
                });
            }
            CMD_SEC_COLOR_MONET_DYNAMIC => {
                self.config.secondary_color_style = ColorStyle::MonetDynamic;
                self.config.secondary_flow_gradient = true;
                self.save_config();
                self.show_osd("副行配色: 莫奈动态流光".to_string());
            }
            CMD_SEC_COLOR_AURORA_PRISM => {
                self.config.secondary_color_style = ColorStyle::AuroraPrism;
                self.config.secondary_flow_gradient = true;
                self.save_config();
                self.show_osd("副行配色: 极光彩虹流光".to_string());
            }
            CMD_SEC_COLOR_SYSTEM_ACCENT => {
                self.config.secondary_color_style = ColorStyle::SystemAccent;
                self.system_accent = read_windows_accent_rgb();
                self.save_config();
                self.show_osd("副行配色: 跟随系统主题色".to_string());
            }
            CMD_SEC_COLOR_GOOGLE_BLUE => {
                self.config.secondary_color_style = ColorStyle::GoogleBlue;
                self.save_config();
                self.show_osd("副行配色: 谷歌蓝".to_string());
            }
            CMD_SEC_COLOR_MONET_LAVENDER => {
                self.config.secondary_color_style = ColorStyle::MonetLavender;
                self.save_config();
                self.show_osd("副行配色: 莫奈薰衣草".to_string());
            }
            CMD_SEC_COLOR_SAGE_MINT => {
                self.config.secondary_color_style = ColorStyle::SageMint;
                self.save_config();
                self.show_osd("副行配色: 薄荷青".to_string());
            }
            CMD_SEC_COLOR_SAKURA_ROSE => {
                self.config.secondary_color_style = ColorStyle::SakuraRose;
                self.save_config();
                self.show_osd("副行配色: 樱花粉".to_string());
            }
            CMD_SEC_COLOR_WARM_AMBER => {
                self.config.secondary_color_style = ColorStyle::WarmAmber;
                self.save_config();
                self.show_osd("副行配色: 琥珀金".to_string());
            }
            CMD_SEC_COLOR_CUSTOM => {
                self.config.secondary_color_style = ColorStyle::Custom;
                self.save_config();
                self.show_osd("副行配色: 自定义十六进制".to_string());
            }
            CMD_FONT_LARGER => {
                self.config.font_size = (self.config.font_size + 2.0).clamp(12.0, 32.0);
                self.config.two_line_main_size = (self.config.two_line_main_size + 1.0).clamp(10.0, 22.0);
                self.config.two_line_sub_size = (self.config.two_line_sub_size + 1.0).clamp(9.0, 18.0);
                self.save_config();
                self.show_osd(format!("单行字号 {:.0}pt", self.config.font_size));
            }
            CMD_FONT_SMALLER => {
                self.config.font_size = (self.config.font_size - 2.0).clamp(12.0, 32.0);
                self.config.two_line_main_size = (self.config.two_line_main_size - 1.0).clamp(10.0, 22.0);
                self.config.two_line_sub_size = (self.config.two_line_sub_size - 1.0).clamp(9.0, 18.0);
                self.save_config();
                self.show_osd(format!("单行字号 {:.0}pt", self.config.font_size));
            }
            CMD_FONT_RESET => {
                let d = AppConfig::default();
                self.config.font_size = d.font_size;
                self.config.two_line_main_size = d.two_line_main_size;
                self.config.two_line_sub_size = d.two_line_sub_size;
                self.save_config();
                self.show_osd(format!("字号已重置 ({:.0}pt)", self.config.font_size));
            }
            CMD_TEXT_ALIGN_CENTER => {
                self.config.text_alignment = TextAlignment::Center;
                self.save_config();
                self.show_osd("文字对齐: 居中".to_string());
            }
            CMD_TEXT_ALIGN_LEFT => {
                self.config.text_alignment = TextAlignment::Left;
                self.save_config();
                self.show_osd("文字对齐: 靠左".to_string());
            }
            CMD_TEXT_ALIGN_RIGHT => {
                self.config.text_alignment = TextAlignment::Right;
                self.save_config();
                self.show_osd("文字对齐: 靠右".to_string());
            }
            CMD_ALIGN_AUTO => {
                self.config.alignment = TaskbarAlignment::Auto;
                self.save_config();
                self.refresh_layout();
            }
            CMD_ALIGN_LEFT => {
                self.config.alignment = TaskbarAlignment::Left;
                self.save_config();
                self.refresh_layout();
            }
            CMD_ALIGN_CENTER => {
                self.config.alignment = TaskbarAlignment::Center;
                self.save_config();
                self.refresh_layout();
            }
            CMD_ALIGN_RIGHT => {
                self.config.alignment = TaskbarAlignment::Right;
                self.save_config();
                self.refresh_layout();
            }
            CMD_ATTACH_OVERLAY => {
                self.config.attach_mode = AttachMode::Overlay;
                self.save_config();
                self.refresh_layout();
            }
            CMD_ATTACH_EMBEDDED => {
                self.config.attach_mode = AttachMode::Embedded;
                self.save_config();
                self.refresh_layout();
            }
            CMD_COVER_START_BUTTON => {
                self.config.cover_icon_mode = CoverIconMode::StartButton;
                self.save_config();
                self.show_osd("封面: 覆盖开始菜单按钮 (穿透可点击)".to_string());
            }
            CMD_COVER_INLINE_LEFT => {
                self.config.cover_icon_mode = CoverIconMode::InlineLeft;
                self.save_config();
                self.show_osd("封面: 歌词左侧 16×16 微缩图标".to_string());
            }
            CMD_COVER_HIDDEN => {
                self.config.cover_icon_mode = CoverIconMode::Hidden;
                self.save_config();
                self.show_osd("封面: 已隐藏".to_string());
            }
            CMD_TOGGLE_COVER_CLICK_THROUGH => {
                self.config.cover_click_through = !self.config.cover_click_through;
                self.apply_cover_click_through();
                self.save_config();
                self.show_osd(if self.config.cover_click_through {
                    "封面已锁定穿透 (点击打开开始菜单)".to_string()
                } else {
                    "封面已解锁: 左键拖动位置 / 滚轮调大小".to_string()
                });
            }
            CMD_RESET_COVER_OFFSET => {
                self.config.start_cover_offset_x = 0;
                self.config.start_cover_offset_y = 0;
                self.last_cover_render_sig = None;
                self.save_config();
                self.show_osd("已重置封面偏移 (0, 0)".to_string());
            }
            CMD_START_COVER_LARGER => {
                self.config.start_cover_size = (self.config.start_cover_size + 2.0).clamp(24.0, 42.0);
                self.last_cover_render_sig = None;
                self.save_config();
                self.show_osd(format!("开始菜单封面 {:.0}px", self.config.start_cover_size));
            }
            CMD_START_COVER_SMALLER => {
                self.config.start_cover_size = (self.config.start_cover_size - 2.0).clamp(24.0, 42.0);
                self.last_cover_render_sig = None;
                self.save_config();
                self.show_osd(format!("开始菜单封面 {:.0}px", self.config.start_cover_size));
            }
            CMD_TOGGLE_TRANSLATION => {
                self.config.show_translation = !self.config.show_translation;
                self.save_config();
            }
            CMD_TOGGLE_SHOW_IDLE => {
                self.config.show_when_idle = !self.config.show_when_idle;
                self.save_config();
            }
            CMD_TOGGLE_CLICK_THROUGH => {
                self.config.click_through = !self.config.click_through;
                self.apply_click_through();
                self.save_config();
            }
            CMD_REFRESH_LYRICS => {
                let _ = self.refresh_lyrics_tx.send(());
                self.show_osd("正在重新搜索歌词…".to_string());
            }
            CMD_OPEN_CONFIG => {
                open_config_file();
            }
            CMD_TOGGLE_AUTOSTART => {
                let next = !is_autostart_enabled();
                set_autostart_enabled(next);
                self.show_osd(if next {
                    "已开启开机自启".to_string()
                } else {
                    "已关闭开机自启".to_string()
                });
            }
            CMD_EXIT => {
                return true;
            }
            _ => {}
        }
        false
    }
}

/// Returns true if `taskbar_hwnd` currently sits above `hwnd` in the Win32 Z-order.
#[cfg(windows)]
fn is_behind_taskbar(hwnd: HWND, taskbar_hwnd: isize) -> bool {
    if taskbar_hwnd == 0 {
        return false;
    }
    let tb = HWND(taskbar_hwnd as *mut core::ffi::c_void);
    unsafe {
        let mut cur = hwnd;
        // Walk up toward the top of the Z-order; if we encounter Shell_TrayWnd above us, we are behind it!
        for _ in 0..32 {
            match GetWindow(cur, GW_HWNDPREV) {
                Ok(prev) if !prev.0.is_null() => {
                    if prev == tb {
                        return true;
                    }
                    cur = prev;
                }
                _ => break,
            }
        }
    }
    false
}

/// Show context menu WITHOUT holding any RefCell borrow across TrackPopupMenu's nested message loop!
#[cfg(windows)]
fn open_menu_reentrancy_safe(hwnd: HWND) {
    let menu_ctx = APP_CTX.with(|cell| {
        let Ok(borrow) = cell.try_borrow() else {
            return None;
        };
        let app = borrow.as_ref()?;
        Some((app.config.clone(), app.build_status_line()))
    });

    let Some((cfg_snapshot, status_line)) = menu_ctx else {
        return;
    };

    // No borrow held while TrackPopupMenu runs its nested Win32 modal loop!
    let Some(cmd) = show_context_menu(hwnd, &cfg_snapshot, &status_line) else {
        return;
    };

    let should_exit = APP_CTX.with(|cell| {
        let Ok(mut borrow) = cell.try_borrow_mut() else {
            return false;
        };
        match borrow.as_mut() {
            Some(app) => app.apply_menu_command(cmd),
            None => false,
        }
    });

    if should_exit {
        unsafe {
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
        }
    }
}

fn step_palette_300ms(
    target: MonetPalette,
    now: Instant,
    from_slot: &mut Option<MonetPalette>,
    target_slot: &mut Option<MonetPalette>,
    current_slot: &mut Option<MonetPalette>,
    start_slot: &mut Option<Instant>,
) -> MonetPalette {
    match *target_slot {
        None => {
            *from_slot = Some(target);
            *target_slot = Some(target);
            *current_slot = Some(target);
            *start_slot = None;
            target
        }
        Some(prev_target) => {
            if prev_target != target {
                *from_slot = current_slot.or(Some(prev_target));
                *target_slot = Some(target);
                *start_slot = Some(now);
            }
            if let (Some(from), Some(start)) = (*from_slot, *start_slot) {
                let p = now.saturating_duration_since(start).as_secs_f32() / 0.30;
                if p >= 1.0 {
                    *start_slot = None;
                    *from_slot = Some(target);
                    *current_slot = Some(target);
                    target
                } else {
                    let rem = 1.0 - p;
                    let eased = 1.0 - rem * rem * rem;
                    let blended = from.lerp(target, eased);
                    *current_slot = Some(blended);
                    blended
                }
            } else {
                *current_slot = Some(target);
                target
            }
        }
    }
}

/// Dedicated WndProc for the Start-button album cover window:
/// When `cover_click_through == false`, allows direct left-button dragging, wheel resizing, and right-click menu!
#[cfg(windows)]
unsafe extern "system" fn cover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = std::panic::catch_unwind(|| {
        if msg == WM_RBUTTONUP {
            let main_hwnd = APP_CTX.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|a| a.hwnd))
            });
            if let Some(mh) = main_hwnd {
                open_menu_reentrancy_safe(mh);
            }
            return true;
        }

        APP_CTX.with(|cell| {
            let Ok(mut borrow) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(app) = borrow.as_mut() else {
                return false;
            };

            match msg {
                WM_LBUTTONDOWN => {
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok() {
                        app.cover_dragging = true;
                        app.cover_drag_start_cursor = (pt.x, pt.y);
                        app.cover_drag_start_offset = (
                            app.config.start_cover_offset_x,
                            app.config.start_cover_offset_y,
                        );
                        SetCapture(hwnd);
                    }
                    true
                }
                WM_MOUSEMOVE => {
                    if app.cover_dragging {
                        let mut pt = POINT::default();
                        if GetCursorPos(&mut pt).is_ok() {
                            let dx = pt.x - app.cover_drag_start_cursor.0;
                            let dy = pt.y - app.cover_drag_start_cursor.1;
                            app.config.start_cover_offset_x =
                                (app.cover_drag_start_offset.0 + dx).clamp(-400, 1200);
                            app.config.start_cover_offset_y =
                                (app.cover_drag_start_offset.1 + dy).clamp(-60, 60);
                            app.last_cover_render_sig = None;
                            app.render_tick();
                        }
                    }
                    true
                }
                WM_LBUTTONUP => {
                    if app.cover_dragging {
                        app.cover_dragging = false;
                        let _ = ReleaseCapture();
                        app.save_config();
                        app.show_osd(format!(
                            "封面偏移 ({}, {}) 已保存",
                            app.config.start_cover_offset_x, app.config.start_cover_offset_y
                        ));
                    }
                    true
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam.0 >> 16) as u16) as i16;
                    let step = if delta > 0 { 2.0 } else { -2.0 };
                    app.config.start_cover_size =
                        (app.config.start_cover_size + step).clamp(24.0, 44.0);
                    app.last_cover_render_sig = None;
                    app.save_config();
                    app.show_osd(format!("封面大小 {:.0}px", app.config.start_cover_size));
                    app.render_tick();
                    true
                }
                _ => false,
            }
        })
    });

    match res {
        Ok(true) => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(windows)]
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Never allow a Rust panic to unwind across the Win32 FFI boundary (which causes 0xc0000409).
    let res = std::panic::catch_unwind(|| {
        // Handle menu triggers OUTSIDE APP_CTX borrow so TrackPopupMenu can safely re-enter wnd_proc.
        if msg == WM_RBUTTONUP {
            open_menu_reentrancy_safe(hwnd);
            return true;
        }
        if msg == WM_TRAY_CALLBACK {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                open_menu_reentrancy_safe(hwnd);
            }
            return true;
        }

        APP_CTX.with(|cell| {
            // Use try_borrow_mut so synchronous Win32 re-entry (e.g. ShowWindow -> WM_SHOWWINDOW,
            // SetWindowPos -> WM_WINDOWPOSCHANGED) safely falls through to DefWindowProcW.
            let Ok(mut borrow) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(app) = borrow.as_mut() else {
                return false;
            };

            if msg == app.wm_taskbar_created && app.wm_taskbar_created != 0 {
                // Explorer restarted: re-add tray icon & re-anchor taskbar geometry!
                app.attached_parent = 0;
                app.tray.add("Taskbar Lyrics");
                app.refresh_layout();
                return true;
            }

            match msg {
                WM_TIMER => {
                    if wparam.0 == TIMER_RENDER_ID {
                        app.render_tick();
                    } else if wparam.0 == TIMER_LAYOUT_ID {
                        app.refresh_layout();
                    }
                    true
                }
                WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                    app.refresh_layout();
                    app.render_tick();
                    true
                }
                WM_MBUTTONUP => {
                    let _ = app.cmd_tx.send(PlayerCommand::Next);
                    true
                }
                WM_LBUTTONDOWN => {
                    // Hold Ctrl (0x11) or Alt (0x12) + Left Drag to freely reposition along the taskbar.
                    let ctrl_held = (GetKeyState(0x11) as u16 & 0x8000) != 0;
                    let alt_held = (GetKeyState(0x12) as u16 & 0x8000) != 0;
                    if ctrl_held || alt_held {
                        let mut pt = POINT::default();
                        if GetCursorPos(&mut pt).is_ok() {
                            app.dragging = true;
                            app.drag_start_cursor_x = pt.x;
                            let current_rel = app
                                .layout
                                .map(|l| l.x - l.taskbar_left)
                                .unwrap_or(app.config.custom_x);
                            app.drag_start_custom_x = current_rel;
                            SetCapture(hwnd);
                        }
                    }
                    true
                }
                WM_MOUSEMOVE => {
                    if app.dragging {
                        let mut pt = POINT::default();
                        if GetCursorPos(&mut pt).is_ok() {
                            let dx = pt.x - app.drag_start_cursor_x;
                            app.config.alignment = TaskbarAlignment::Custom;
                            app.config.custom_x = (app.drag_start_custom_x + dx).max(0);
                            app.refresh_layout();
                            app.render_tick();
                        }
                    }
                    true
                }
                WM_LBUTTONUP => {
                    if app.dragging {
                        app.dragging = false;
                        let _ = ReleaseCapture();
                        app.save_config();
                        app.show_osd(format!("已保存自定义位置 X={}", app.config.custom_x));
                    } else {
                        let _ = app.cmd_tx.send(PlayerCommand::TogglePlayPause);
                    }
                    true
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam.0 >> 16) as u16) as i16;
                    let step = if delta > 0 { 200 } else { -200 };
                    app.config.offset_ms += step;
                    app.save_config();
                    app.show_osd(format!("歌词偏移 {:+}ms", app.config.offset_ms));
                    true
                }
                _ => false,
            }
        })
    });

    match res {
        Ok(true) => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
