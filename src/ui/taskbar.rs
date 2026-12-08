use crate::config::{AppConfig, TaskbarAlignment, ThemeMode};

#[cfg(windows)]
use windows::core::w;
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
};
#[cfg(windows)]
use windows::Win32::UI::HiDpi::GetDpiForWindow;
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowRect, IsWindowVisible,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarLayout {
    pub taskbar_hwnd: isize,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
    pub is_light_theme: bool,
    pub should_show: bool,
    pub taskbar_left: i32,
    pub taskbar_right: i32,
    /// Exact screen rect `(left, top, right, bottom)` of the Windows Start button (Win10 & Win11).
    pub start_button_rect: Option<(i32, i32, i32, i32)>,
}

/// Compute the centered physical-pixel `(x, y, size, size)` rect for the Start-button album cover
/// so it completely covers the 24 DIP Start logo while staying cleanly inside the taskbar height.
pub fn compute_start_cover_rect(
    start_rect: (i32, i32, i32, i32),
    taskbar_top: i32,
    taskbar_bottom: i32,
    dpi: u32,
    desired_dip: f32,
    offset_x: i32,
    offset_y: i32,
) -> (i32, i32, i32, i32) {
    let scale = (dpi.max(96) as f32) / 96.0;
    let tb_h_px = (taskbar_bottom - taskbar_top).max(24);
    let tb_h_dip = tb_h_px as f32 / scale;
    // Clamp so it never overflows the taskbar vertically even on 40 DIP Win10 taskbars.
    let icon_dip = desired_dip.clamp(24.0, (tb_h_dip - 4.0).max(24.0));
    // Include 4 DIPs of padding around the icon for subtle shadow/antialiasing without clipping.
    let canvas_dip = (icon_dip + 6.0).min(tb_h_dip);
    let canvas_px = (canvas_dip * scale).round() as i32;

    let center_x = (start_rect.0 + start_rect.2) / 2;
    let center_y = (start_rect.1 + start_rect.3) / 2;
    let x = center_x - canvas_px / 2 + offset_x;
    let y = (center_y - canvas_px / 2 + offset_y).clamp(taskbar_top, (taskbar_bottom - canvas_px).max(taskbar_top));
    (x, y, canvas_px, canvas_px)
}

/// Pure geometry solver (unit-testable on any host!) for both Win10 (left-aligned) and Win11 (centered/left).
#[allow(clippy::too_many_arguments)]
pub fn compute_slot_rect(
    taskbar_left: i32,
    taskbar_top: i32,
    taskbar_right: i32,
    taskbar_bottom: i32,
    tray_left: i32,
    task_list_right: i32,
    dpi: u32,
    is_win11_centered: bool,
    has_win11_widgets: bool,
    alignment: TaskbarAlignment,
    max_width_dip: i32,
    padding_px: i32,
    custom_x: i32,
) -> (i32, i32, i32, i32) {
    let scale = (dpi.max(96) as f32) / 96.0;
    let tb_w = (taskbar_right - taskbar_left).max(1);
    let tb_h = (taskbar_bottom - taskbar_top).max(1);
    let desired_w = ((max_width_dip.max(120) as f32) * scale).round() as i32;
    let safe_tray_left = if tray_left > taskbar_left && tray_left < taskbar_right {
        tray_left
    } else {
        taskbar_right - (220.0 * scale) as i32
    };

    let widgets_reserve = if is_win11_centered && has_win11_widgets {
        (168.0 * scale).round() as i32
    } else {
        (12.0 * scale).round() as i32
    };

    let (slot_left, slot_right) = match alignment {
        TaskbarAlignment::Custom => {
            let x = (taskbar_left + custom_x).clamp(taskbar_left, (safe_tray_left - 80).max(taskbar_left));
            let w = desired_w.min((safe_tray_left - x - padding_px).max(80));
            return (x, taskbar_top, w, tb_h);
        }
        TaskbarAlignment::Left => {
            let l = taskbar_left + widgets_reserve;
            let r = (l + desired_w).min(safe_tray_left - padding_px);
            (l, r)
        }
        TaskbarAlignment::Right => {
            let r = safe_tray_left - padding_px;
            let l = (r - desired_w).max(taskbar_left + padding_px);
            (l, r)
        }
        TaskbarAlignment::Center => {
            let center = taskbar_left + tb_w / 2;
            let half = desired_w / 2;
            let l = (center - half).max(taskbar_left + padding_px);
            let r = (l + desired_w).min(safe_tray_left - padding_px);
            (l, r)
        }
        TaskbarAlignment::Auto => {
            if is_win11_centered {
                // On Win11 centered taskbar, use the left open area (right of Widgets pill if enabled).
                let l = taskbar_left + widgets_reserve;
                // Keep clear of the centered app icons (~center - 220 DIP).
                let est_center_icons_left = taskbar_left + tb_w / 2 - (220.0 * scale).round() as i32;
                let max_right = est_center_icons_left
                    .max(l + (180.0 * scale).round() as i32)
                    .min(safe_tray_left - padding_px);
                let w = desired_w.min((max_right - l).max(120));
                (l, l + w)
            } else {
                // On Win10 & Win11 left-aligned taskbar, place cleanly right next to the system tray!
                let r = safe_tray_left - padding_px;
                let min_left = if task_list_right > taskbar_left && task_list_right < r - 120 {
                    task_list_right + padding_px
                } else {
                    taskbar_left + (tb_w / 2)
                };
                let avail = (r - min_left).max((180.0 * scale).round() as i32);
                let w = desired_w.min(avail);
                let l = (r - w).max(taskbar_left + padding_px);
                (l, r)
            }
        }
    };

    let final_w = (slot_right - slot_left).max(80);
    (slot_left, taskbar_top, final_w, tb_h)
}

#[cfg(windows)]
pub fn query_taskbar_layout(config: &AppConfig) -> Option<TaskbarLayout> {
    unsafe {
        let tb_hwnd = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        if tb_hwnd.0.is_null() {
            return None;
        }

        let mut tb_rect = RECT::default();
        if GetWindowRect(tb_hwnd, &mut tb_rect).is_err() {
            return None;
        }

        let tb_w = tb_rect.right - tb_rect.left;
        let tb_h = tb_rect.bottom - tb_rect.top;
        // Skip vertical taskbars (rare Win10 config) or collapsed 0-size rect.
        if tb_w <= 200 || tb_h <= 16 || tb_h > tb_w {
            return None;
        }

        let dpi = {
            let d = GetDpiForWindow(tb_hwnd);
            if d >= 96 { d } else { 96 }
        };

        // Check if taskbar is visible & not auto-hidden off-screen.
        let mut visible = IsWindowVisible(tb_hwnd).as_bool();
        if visible {
            let hmon = MonitorFromWindow(tb_hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let mon = mi.rcMonitor;
                if tb_rect.top >= mon.bottom - 2 || tb_rect.bottom <= mon.top + 2 {
                    visible = false;
                }
            }
        }

        // Hide automatically when a fullscreen game or video is running.
        if visible && is_fullscreen_active() {
            visible = false;
        }

        // Inspect child windows (`TrayNotifyWnd`, `ReBarWindow32`) to avoid overlap.
        let tray_left = FindWindowExW(tb_hwnd, HWND::default(), w!("TrayNotifyWnd"), None)
            .ok()
            .and_then(|h| {
                let mut r = RECT::default();
                GetWindowRect(h, &mut r).ok().map(|_| r.left)
            })
            .unwrap_or(tb_rect.right - ((220.0 * dpi as f32) / 96.0) as i32);

        let task_list_right = FindWindowExW(tb_hwnd, HWND::default(), w!("ReBarWindow32"), None)
            .ok()
            .and_then(|rebar| {
                FindWindowExW(rebar, HWND::default(), w!("MSTaskSwWClass"), None)
                    .ok()
                    .and_then(|sw| {
                        let mut r = RECT::default();
                        GetWindowRect(sw, &mut r).ok().map(|_| r.right)
                    })
            })
            .unwrap_or(0);

        let is_win11_centered = is_taskbar_centered_win11();
        let has_win11_widgets = is_win11_widgets_enabled();

        let (x, y, width, height) = compute_slot_rect(
            tb_rect.left,
            tb_rect.top,
            tb_rect.right,
            tb_rect.bottom,
            tray_left,
            task_list_right,
            dpi,
            is_win11_centered,
            has_win11_widgets,
            config.alignment,
            config.max_width,
            config.horizontal_padding,
            config.custom_x,
        );

        let is_light_theme = match config.theme {
            ThemeMode::Light => true,
            ThemeMode::Dark => false,
            ThemeMode::Auto => is_system_taskbar_light(),
        };

        let start_button_rect = locate_start_button_rect(tb_hwnd, tb_rect, dpi, is_win11_centered);

        Some(TaskbarLayout {
            taskbar_hwnd: tb_hwnd.0 as isize,
            x,
            y,
            width,
            height,
            dpi,
            is_light_theme,
            should_show: visible,
            taskbar_left: tb_rect.left,
            taskbar_right: tb_rect.right,
            start_button_rect,
        })
    }
}

/// Locate the exact bounding rectangle of the Windows Start button:
/// 1. Windows 11 XAML taskbar: UI Automation `AutomationId == "StartButton"` (works for both Left and Centered!).
/// 2. Windows 10 classic taskbar: child HWND class `"Start"`.
/// 3. Fallback when left-aligned: left edge of `Shell_TrayWnd` (`4..48` DIPs).
#[cfg(windows)]
unsafe fn locate_start_button_rect(
    tb_hwnd: HWND,
    tb_rect: RECT,
    dpi: u32,
    is_win11_centered: bool,
) -> Option<(i32, i32, i32, i32)> {
    // 1. Try Windows UI Automation (works natively on Win11 left & centered taskbars and Win10).
    if let Some(r) = query_start_button_uia(tb_hwnd, tb_rect) {
        return Some(r);
    }

    // 2. Classic Win10 `Start` child window.
    if let Ok(start_hwnd) = FindWindowExW(tb_hwnd, HWND::default(), w!("Start"), None) {
        if !start_hwnd.0.is_null() {
            let mut r = RECT::default();
            if GetWindowRect(start_hwnd, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                return Some((r.left, r.top, r.right, r.bottom));
            }
        }
    }

    // 3. Geometric fallback for left-aligned taskbar (Start button sits at the far left corner).
    if !is_win11_centered {
        let scale = (dpi.max(96) as f32) / 96.0;
        let left = tb_rect.left + (4.0 * scale).round() as i32;
        let width = (40.0 * scale).round() as i32;
        return Some((left, tb_rect.top, left + width, tb_rect.bottom));
    }

    None
}

#[cfg(windows)]
unsafe fn query_start_button_uia(tb_hwnd: HWND, tb_rect: RECT) -> Option<(i32, i32, i32, i32)> {
    use windows::core::VARIANT;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId,
    };

    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let root = uia.ElementFromHandle(tb_hwnd).ok()?;
    let val = VARIANT::from("StartButton");
    let cond = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &val).ok()?;
    let start_el = root.FindFirst(TreeScope_Descendants, &cond).ok()?;
    let r = start_el.CurrentBoundingRectangle().ok()?;

    if r.right > r.left
        && r.bottom > r.top
        && r.left >= tb_rect.left - 4
        && r.right <= tb_rect.right + 4
        && r.bottom > tb_rect.top
    {
        Some((r.left, r.top, r.right, r.bottom))
    } else {
        None
    }
}

#[cfg(windows)]
fn read_hkcu_dword(subkey: windows::core::PCWSTR, value: windows::core::PCWSTR) -> Option<u32> {
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        Some(data)
    } else {
        None
    }
}

/// Reads Windows taskbar light theme (`SystemUsesLightTheme`, falling back to `AppsUseLightTheme`).
#[cfg(windows)]
pub fn is_system_taskbar_light() -> bool {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    read_hkcu_dword(key, w!("SystemUsesLightTheme"))
        .or_else(|| read_hkcu_dword(key, w!("AppsUseLightTheme")))
        .map(|v| v != 0)
        .unwrap_or(false)
}

/// Reads Win11 `TaskbarAl` (1 = Centered, 0 = Left). On Windows 10 this key does not exist -> false.
#[cfg(windows)]
fn is_taskbar_centered_win11() -> bool {
    // Only Win11 (Build >= 22000) has centered taskbar by default when TaskbarAl is absent or 1.
    let is_win11 = is_windows_11_or_newer();
    if !is_win11 {
        return false;
    }
    read_hkcu_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
        w!("TaskbarAl"),
    )
    .map(|v| v != 0)
    .unwrap_or(true)
}

#[cfg(windows)]
fn is_win11_widgets_enabled() -> bool {
    if !is_windows_11_or_newer() {
        return false;
    }
    read_hkcu_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
        w!("TaskbarDa"),
    )
    .map(|v| v != 0)
    .unwrap_or(false)
}

#[cfg(windows)]
fn is_windows_11_or_newer() -> bool {
    // Read CurrentBuildNumber from registry (works reliably without manifest version lies).
    use windows::Win32::System::Registry::RRF_RT_REG_SZ;
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        if let Ok(build) = s.trim().parse::<u32>() {
            return build >= 22000;
        }
    }
    false
}

#[cfg(windows)]
fn is_fullscreen_active() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            // Only hide for true exclusive D3D fullscreen or presentation mode, not generic QUNS_BUSY.
            return state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win11_centered_auto_places_on_left_with_widgets_margin() {
        let (x, y, w, h) = compute_slot_rect(
            0, 1032, 1920, 1080, 1680, 1200, 96, true, true, TaskbarAlignment::Auto, 400, 10, 0,
        );
        assert_eq!(y, 1032);
        assert_eq!(h, 48);
        assert!(x >= 160);
        assert!(w >= 180 && w <= 400);
    }

    #[test]
    fn win10_left_auto_places_beside_tray() {
        let (x, y, w, h) = compute_slot_rect(
            0, 1040, 1920, 1080, 1650, 900, 96, false, false, TaskbarAlignment::Auto, 400, 10, 0,
        );
        assert_eq!(y, 1040);
        assert_eq!(h, 40);
        assert_eq!(x + w, 1640);
        assert_eq!(w, 400);
    }

    #[test]
    fn centers_start_cover_completely_over_start_button() {
        // Win11 1080p 100% DPI: StartButton at (4, 1032, 48, 1080), center = (26, 1056)
        let (x, y, w, h) = compute_start_cover_rect((4, 1032, 48, 1080), 1032, 1080, 96, 32.0, 0, 0);
        assert_eq!(w, h);
        assert!(w >= 36 && w <= 42);
        assert_eq!(x + w / 2, 26);
        assert!(y >= 1032 && y + h <= 1080);
    }
}
