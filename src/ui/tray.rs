use crate::config::{AppConfig, AttachMode, ColorStyle, CoverIconMode, TaskbarAlignment, TextAlignment};

#[cfg(windows)]
use windows::core::{w, HSTRING, PCWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, POINT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU, ICONINFO, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, SW_SHOWNORMAL, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 10;

pub const CMD_PLAY_PAUSE: usize = 1001;
pub const CMD_PREV: usize = 1002;
pub const CMD_NEXT: usize = 1003;
pub const CMD_OFFSET_EARLIER: usize = 1010;
pub const CMD_OFFSET_LATER: usize = 1011;
pub const CMD_OFFSET_RESET: usize = 1012;
pub const CMD_ALIGN_AUTO: usize = 1020;
pub const CMD_ALIGN_LEFT: usize = 1021;
pub const CMD_ALIGN_CENTER: usize = 1022;
pub const CMD_ALIGN_RIGHT: usize = 1023;
pub const CMD_ATTACH_OVERLAY: usize = 1030;
pub const CMD_ATTACH_EMBEDDED: usize = 1031;
pub const CMD_TOGGLE_TRANSLATION: usize = 1040;
pub const CMD_TOGGLE_CLICK_THROUGH: usize = 1041;
pub const CMD_REFRESH_LYRICS: usize = 1042;
pub const CMD_OPEN_CONFIG: usize = 1043;
pub const CMD_TOGGLE_AUTOSTART: usize = 1044;
pub const CMD_TOGGLE_SHOW_IDLE: usize = 1045;
pub const CMD_COVER_START_BUTTON: usize = 1046;
pub const CMD_COVER_INLINE_LEFT: usize = 1047;
pub const CMD_COVER_HIDDEN: usize = 1070;
pub const CMD_START_COVER_LARGER: usize = 1071;
pub const CMD_START_COVER_SMALLER: usize = 1072;
pub const CMD_TOGGLE_COVER_CLICK_THROUGH: usize = 1073;
pub const CMD_RESET_COVER_OFFSET: usize = 1074;

pub const CMD_COLOR_LYRICON_DUAL: usize = 1048;
pub const CMD_COLOR_TASKBAR_NATIVE: usize = 1049;
pub const CMD_COLOR_MONET_DYNAMIC: usize = 1050;
pub const CMD_COLOR_AURORA_PRISM: usize = 1058;
pub const CMD_COLOR_SYSTEM_ACCENT: usize = 1051;
pub const CMD_COLOR_GOOGLE_BLUE: usize = 1052;
pub const CMD_COLOR_MONET_LAVENDER: usize = 1053;
pub const CMD_COLOR_SAGE_MINT: usize = 1054;
pub const CMD_COLOR_SAKURA_ROSE: usize = 1055;
pub const CMD_COLOR_WARM_AMBER: usize = 1056;
pub const CMD_COLOR_CUSTOM: usize = 1057;
pub const CMD_TOGGLE_FLOW_GRADIENT: usize = 1059;

pub const CMD_SEC_COLOR_LYRICON_DUAL: usize = 1100;
pub const CMD_SEC_COLOR_TASKBAR_NATIVE: usize = 1101;
pub const CMD_SEC_COLOR_MONET_DYNAMIC: usize = 1102;
pub const CMD_SEC_COLOR_AURORA_PRISM: usize = 1103;
pub const CMD_SEC_COLOR_SYSTEM_ACCENT: usize = 1104;
pub const CMD_SEC_COLOR_GOOGLE_BLUE: usize = 1105;
pub const CMD_SEC_COLOR_MONET_LAVENDER: usize = 1106;
pub const CMD_SEC_COLOR_SAGE_MINT: usize = 1107;
pub const CMD_SEC_COLOR_SAKURA_ROSE: usize = 1108;
pub const CMD_SEC_COLOR_WARM_AMBER: usize = 1109;
pub const CMD_SEC_COLOR_CUSTOM: usize = 1110;
pub const CMD_SEC_TOGGLE_FLOW_GRADIENT: usize = 1111;
pub const CMD_SEC_TOGGLE_KARAOKE_SWEEP: usize = 1112;
pub const CMD_FONT_LARGER: usize = 1060;
pub const CMD_FONT_SMALLER: usize = 1061;
pub const CMD_FONT_RESET: usize = 1062;
pub const CMD_TEXT_ALIGN_LEFT: usize = 1065;
pub const CMD_TEXT_ALIGN_CENTER: usize = 1066;
pub const CMD_TEXT_ALIGN_RIGHT: usize = 1067;
pub const CMD_EXIT: usize = 1099;

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "TaskbarLyrics";

#[cfg(windows)]
pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

#[cfg(windows)]
impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_music_note_icon();
        let mut tray = Self {
            hwnd,
            icon,
            added: false,
        };
        tray.add("Taskbar Lyrics - 等待播放");
        tray
    }

    pub fn add(&mut self, tooltip: &str) {
        let mut nid = self.build_nid(tooltip);
        unsafe {
            self.added = Shell_NotifyIconW(NIM_ADD, &mut nid).as_bool();
        }
    }

    pub fn update_tooltip(&self, tooltip: &str) {
        if !self.added {
            return;
        }
        let mut nid = self.build_nid(tooltip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &mut nid);
        }
    }

    pub fn remove(&mut self) {
        if !self.added {
            return;
        }
        let mut nid = self.build_nid("");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &mut nid);
        }
        self.added = false;
    }

    fn build_nid(&self, tooltip: &str) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: self.icon,
            ..Default::default()
        };
        let utf16: Vec<u16> = tooltip.encode_utf16().take(127).collect();
        for (i, ch) in utf16.into_iter().enumerate() {
            nid.szTip[i] = ch;
        }
        nid
    }
}

#[cfg(windows)]
impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
        unsafe {
            if !self.icon.0.is_null() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// Show the native Win32 context menu at the cursor position and return the chosen command ID.
#[cfg(windows)]
pub fn show_context_menu(hwnd: HWND, config: &AppConfig, status_line: &str) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;

        append_item(menu, MF_STRING | MF_GRAYED, 0, status_line);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        append_item(menu, MF_STRING, CMD_PLAY_PAUSE, "播放 / 暂停");
        append_item(menu, MF_STRING, CMD_PREV, "上一首");
        append_item(menu, MF_STRING, CMD_NEXT, "下一首");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        append_item(menu, MF_STRING, CMD_OFFSET_EARLIER, "歌词提前 0.5 秒 (+500ms)");
        append_item(menu, MF_STRING, CMD_OFFSET_LATER, "歌词延迟 0.5 秒 (-500ms)");
        append_item(
            menu,
            MF_STRING,
            CMD_OFFSET_RESET,
            &format!("重置歌词偏移 (当前: {:+}ms)", config.offset_ms),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        // Material You / Monet color submenu
        if let Ok(color_menu) = CreatePopupMenu() {
            let chk = |c: ColorStyle| {
                if config.color_style == c {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            append_item(color_menu, chk(ColorStyle::LyriconDual), CMD_COLOR_LYRICON_DUAL, "Lyricon 封面双色渐变 + 羽化扫光 (默认)");
            append_item(color_menu, chk(ColorStyle::TaskbarNative), CMD_COLOR_TASKBAR_NATIVE, "经典原生 (Taskbar-Lyrics 纯白/纯黑)");
            let _ = AppendMenuW(color_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(
                color_menu,
                if config.flow_gradient { MF_STRING | MF_CHECKED } else { MF_STRING },
                CMD_TOGGLE_FLOW_GRADIENT,
                "开启流光流动动画",
            );
            append_item(color_menu, chk(ColorStyle::MonetDynamic), CMD_COLOR_MONET_DYNAMIC, "莫奈动态流光 (随专辑封面)");
            append_item(color_menu, chk(ColorStyle::AuroraPrism), CMD_COLOR_AURORA_PRISM, "极光彩虹流光 (Aurora Prism)");
            append_item(color_menu, chk(ColorStyle::SystemAccent), CMD_COLOR_SYSTEM_ACCENT, "跟随系统主题色 (MD3)");
            let _ = AppendMenuW(color_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(color_menu, chk(ColorStyle::GoogleBlue), CMD_COLOR_GOOGLE_BLUE, "谷歌蓝 (Google Blue)");
            append_item(color_menu, chk(ColorStyle::MonetLavender), CMD_COLOR_MONET_LAVENDER, "莫奈薰衣草 (Material Purple)");
            append_item(color_menu, chk(ColorStyle::SageMint), CMD_COLOR_SAGE_MINT, "薄荷青 (Sage Mint)");
            append_item(color_menu, chk(ColorStyle::SakuraRose), CMD_COLOR_SAKURA_ROSE, "樱花粉 (Sakura Rose)");
            append_item(color_menu, chk(ColorStyle::WarmAmber), CMD_COLOR_WARM_AMBER, "琥珀金 (Warm Amber)");
            let _ = AppendMenuW(color_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(color_menu, chk(ColorStyle::Custom), CMD_COLOR_CUSTOM, "自定义颜色 (config.json)");
            let label = HSTRING::from("主歌词配色风格");
            let _ = AppendMenuW(menu, MF_POPUP, color_menu.0 as usize, &label);
        }

        // Secondary (translation) independent color submenu (exact same options as primary!)
        if let Ok(sec_color_menu) = CreatePopupMenu() {
            let chk = |c: ColorStyle| {
                if config.secondary_color_style == c {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            append_item(sec_color_menu, chk(ColorStyle::LyriconDual), CMD_SEC_COLOR_LYRICON_DUAL, "Lyricon 封面双色渐变");
            append_item(sec_color_menu, chk(ColorStyle::TaskbarNative), CMD_SEC_COLOR_TASKBAR_NATIVE, "经典原生 (纯白/纯黑)");
            let _ = AppendMenuW(sec_color_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(
                sec_color_menu,
                if config.secondary_flow_gradient { MF_STRING | MF_CHECKED } else { MF_STRING },
                CMD_SEC_TOGGLE_FLOW_GRADIENT,
                "副行开启流光流动动画",
            );
            append_item(
                sec_color_menu,
                if config.secondary_karaoke_sweep { MF_STRING | MF_CHECKED } else { MF_STRING },
                CMD_SEC_TOGGLE_KARAOKE_SWEEP,
                "副行同步羽化扫光",
            );
            append_item(sec_color_menu, chk(ColorStyle::MonetDynamic), CMD_SEC_COLOR_MONET_DYNAMIC, "莫奈动态流光 (随专辑封面)");
            append_item(sec_color_menu, chk(ColorStyle::AuroraPrism), CMD_SEC_COLOR_AURORA_PRISM, "极光彩虹流光 (Aurora Prism)");
            append_item(sec_color_menu, chk(ColorStyle::SystemAccent), CMD_SEC_COLOR_SYSTEM_ACCENT, "跟随系统主题色 (MD3)");
            let _ = AppendMenuW(sec_color_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(sec_color_menu, chk(ColorStyle::GoogleBlue), CMD_SEC_COLOR_GOOGLE_BLUE, "谷歌蓝 (Google Blue)");
            append_item(sec_color_menu, chk(ColorStyle::MonetLavender), CMD_SEC_COLOR_MONET_LAVENDER, "莫奈薰衣草 (Material Purple)");
            append_item(sec_color_menu, chk(ColorStyle::SageMint), CMD_SEC_COLOR_SAGE_MINT, "薄荷青 (Sage Mint)");
            append_item(sec_color_menu, chk(ColorStyle::SakuraRose), CMD_SEC_COLOR_SAKURA_ROSE, "樱花粉 (Sakura Rose)");
            append_item(sec_color_menu, chk(ColorStyle::WarmAmber), CMD_SEC_COLOR_WARM_AMBER, "琥珀金 (Warm Amber)");
            let _ = AppendMenuW(sec_color_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(sec_color_menu, chk(ColorStyle::Custom), CMD_SEC_COLOR_CUSTOM, "自定义颜色 (config.json)");
            let label = HSTRING::from("副行翻译配色风格 (双语独立设置)");
            let _ = AppendMenuW(menu, MF_POPUP, sec_color_menu.0 as usize, &label);
        }

        // Font size submenu
        if let Ok(font_menu) = CreatePopupMenu() {
            append_item(
                font_menu,
                MF_STRING,
                CMD_FONT_LARGER,
                &format!("增大字号 +2 (当前单行 {:.0}pt)", config.font_size),
            );
            append_item(font_menu, MF_STRING, CMD_FONT_SMALLER, "减小字号 -2");
            append_item(font_menu, MF_STRING, CMD_FONT_RESET, "重置默认字号 (Lyricon 14pt)");
            let label = HSTRING::from("字体大小");
            let _ = AppendMenuW(menu, MF_POPUP, font_menu.0 as usize, &label);
        }

        // Text alignment submenu (Left / Center / Right)
        if let Ok(text_align_menu) = CreatePopupMenu() {
            let chk = |a: TextAlignment| {
                if config.text_alignment == a {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            append_item(text_align_menu, chk(TextAlignment::Center), CMD_TEXT_ALIGN_CENTER, "居中对齐 (默认)");
            append_item(text_align_menu, chk(TextAlignment::Left), CMD_TEXT_ALIGN_LEFT, "靠左对齐");
            append_item(text_align_menu, chk(TextAlignment::Right), CMD_TEXT_ALIGN_RIGHT, "靠右对齐");
            let label = HSTRING::from("文字对齐方式");
            let _ = AppendMenuW(menu, MF_POPUP, text_align_menu.0 as usize, &label);
        }

        // Alignment submenu
        if let Ok(align_menu) = CreatePopupMenu() {
            let chk = |a: TaskbarAlignment| {
                if config.alignment == a {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            append_item(align_menu, chk(TaskbarAlignment::Auto), CMD_ALIGN_AUTO, "自动 (Win10/11 智能避让)");
            append_item(align_menu, chk(TaskbarAlignment::Left), CMD_ALIGN_LEFT, "靠左");
            append_item(align_menu, chk(TaskbarAlignment::Center), CMD_ALIGN_CENTER, "居中");
            append_item(align_menu, chk(TaskbarAlignment::Right), CMD_ALIGN_RIGHT, "靠右 (系统托盘旁)");
            let label = HSTRING::from("任务栏位置 (Alt+拖动可自由微调)");
            let _ = AppendMenuW(menu, MF_POPUP, align_menu.0 as usize, &label);
        }

        // Attach mode submenu
        if let Ok(attach_menu) = CreatePopupMenu() {
            let chk = |m: AttachMode| {
                if config.attach_mode == m {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            append_item(attach_menu, chk(AttachMode::Overlay), CMD_ATTACH_OVERLAY, "悬浮贴附 (推荐 Win10/11)");
            append_item(attach_menu, chk(AttachMode::Embedded), CMD_ATTACH_EMBEDDED, "嵌入任务栏 (经典 Win10)");
            let label = HSTRING::from("窗口挂载模式");
            let _ = AppendMenuW(menu, MF_POPUP, attach_menu.0 as usize, &label);
        }

        // Album cover position submenu
        if let Ok(cover_menu) = CreatePopupMenu() {
            let chk = |m: CoverIconMode| {
                if config.cover_icon_mode == m {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                }
            };
            append_item(
                cover_menu,
                chk(CoverIconMode::StartButton),
                CMD_COVER_START_BUTTON,
                "覆盖开始菜单按钮 (默认 · 点击可开开始菜单)",
            );
            append_item(
                cover_menu,
                chk(CoverIconMode::InlineLeft),
                CMD_COVER_INLINE_LEFT,
                "歌词左侧微缩图标 (16×16)",
            );
            append_item(cover_menu, chk(CoverIconMode::Hidden), CMD_COVER_HIDDEN, "隐藏封面图标");
            let _ = AppendMenuW(cover_menu, MF_SEPARATOR, 0, PCWSTR::null());
            append_item(
                cover_menu,
                if config.cover_click_through { MF_STRING | MF_CHECKED } else { MF_STRING },
                CMD_TOGGLE_COVER_CLICK_THROUGH,
                "封面鼠标穿透 (取消后可直接拖动/滚轮调大小)",
            );
            append_item(
                cover_menu,
                MF_STRING,
                CMD_START_COVER_LARGER,
                &format!("开始菜单封面放大 +2 (当前 {:.0}px)", config.start_cover_size),
            );
            append_item(cover_menu, MF_STRING, CMD_START_COVER_SMALLER, "开始菜单封面缩小 -2");
            append_item(
                cover_menu,
                MF_STRING,
                CMD_RESET_COVER_OFFSET,
                &format!(
                    "重置封面位置偏移 (当前 {}, {})",
                    config.start_cover_offset_x, config.start_cover_offset_y
                ),
            );
            let label = HSTRING::from("专辑封面设置 (位置/拖动/穿透)");
            let _ = AppendMenuW(menu, MF_POPUP, cover_menu.0 as usize, &label);
        }
        append_item(
            menu,
            if config.show_translation { MF_STRING | MF_CHECKED } else { MF_STRING },
            CMD_TOGGLE_TRANSLATION,
            "显示翻译 (双行模式)",
        );
        append_item(
            menu,
            if config.show_when_idle { MF_STRING | MF_CHECKED } else { MF_STRING },
            CMD_TOGGLE_SHOW_IDLE,
            "空闲时保持显示 (等待播放)",
        );
        append_item(
            menu,
            if config.click_through { MF_STRING | MF_CHECKED } else { MF_STRING },
            CMD_TOGGLE_CLICK_THROUGH,
            "鼠标穿透",
        );
        append_item(menu, MF_STRING, CMD_REFRESH_LYRICS, "强制刷新当前歌词");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        append_item(menu, MF_STRING, CMD_OPEN_CONFIG, "打开配置文件 (config.json)");
        append_item(
            menu,
            if is_autostart_enabled() { MF_STRING | MF_CHECKED } else { MF_STRING },
            CMD_TOGGLE_AUTOSTART,
            "开机自动启动",
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(menu, MF_STRING, CMD_EXIT, "退出");

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
        let _ = DestroyMenu(menu);

        if cmd.0 > 0 {
            Some(cmd.0 as usize)
        } else {
            None
        }
    }
}

#[cfg(windows)]
unsafe fn append_item(
    menu: HMENU,
    flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS,
    id: usize,
    text: &str,
) {
    let h = HSTRING::from(text);
    let _ = AppendMenuW(menu, flags, id, &h);
}

#[cfg(windows)]
pub fn open_config_file() {
    let path = AppConfig::config_path();
    let hpath = HSTRING::from(path.to_string_lossy().as_ref());
    unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            &hpath,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    let subkey = HSTRING::from(RUN_SUBKEY);
    let val = HSTRING::from(RUN_VALUE_NAME);
    let mut buf = [0u16; 260];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &subkey,
            &val,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    status.is_ok()
}

#[cfg(windows)]
pub fn set_autostart_enabled(enable: bool) {
    let subkey = HSTRING::from(RUN_SUBKEY);
    let val = HSTRING::from(RUN_VALUE_NAME);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, 0, KEY_SET_VALUE, &mut hkey).is_ok() {
            if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe.to_string_lossy());
                    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes =
                        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                    let _ = RegSetValueExW(hkey, &val, 0, REG_SZ, Some(bytes));
                }
            } else {
                let _ = RegDeleteValueW(hkey, &val);
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Generates a crisp 32x32 RGBA tray icon (rounded sky-blue badge with a white music note)
/// at runtime so the binary stays a single self-contained `.exe`.
#[cfg(windows)]
fn create_music_note_icon() -> HICON {
    const W: i32 = 32;
    const H: i32 = 32;

    let mut pixels = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let fx = (x as f32 + 0.5) - 16.0;
            let fy = (y as f32 + 0.5) - 16.0;
            let dist = (fx * fx + fy * fy).sqrt();

            // Circular gradient badge (radius 14)
            let (mut r, mut g, mut b, mut a) = if dist <= 13.5 {
                let t = (y as f32) / (H as f32);
                (
                    (24.0 + 32.0 * (1.0 - t)) as u8,
                    (155.0 + 55.0 * (1.0 - t)) as u8,
                    245u8,
                    255u8,
                )
            } else if dist <= 14.5 {
                let alpha = ((14.5 - dist) * 255.0).clamp(0.0, 255.0) as u8;
                (40, 180, 245, alpha)
            } else {
                (0, 0, 0, 0)
            };

            // Draw clean white eighth-note glyph inside the badge.
            let in_stem = x >= 15 && x <= 17 && y >= 8 && y <= 22;
            let in_flag = x >= 17 && x <= 23 && y >= 8 && y <= 11;
            let dx = (x as f32) - 13.5;
            let dy = (y as f32) - 21.5;
            let in_head = (dx * dx) / 14.0 + (dy * dy) / 9.5 <= 1.0;

            if in_stem || in_flag || in_head {
                r = 255;
                g = 255;
                b = 255;
                a = 255;
            }

            let idx = ((y * W + x) * 4) as usize;
            pixels[idx] = b;
            pixels[idx + 1] = g;
            pixels[idx + 2] = r;
            pixels[idx + 3] = a;
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: W,
                biHeight: -H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let dc = GetDC(HWND::default());
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let color_bmp: HBITMAP =
            match CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(_) => {
                    ReleaseDC(HWND::default(), dc);
                    return HICON::default();
                }
            };
        ReleaseDC(HWND::default(), dc);

        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
        }

        let mask_bits = vec![0u8; ((W * H) / 8) as usize];
        let mask_bmp = CreateBitmap(W, H, 1, 1, Some(mask_bits.as_ptr() as *const core::ffi::c_void));
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
    }
}
