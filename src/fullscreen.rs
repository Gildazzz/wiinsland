//! Deteksi aplikasi fullscreen yang aman saat startup Windows (menunggu shell Explorer siap,
//! mengabaikan desktop/taskbar/cloaked/jendela Wiinsland sendiri).

use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        Shell::{
            QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
        },
        WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindowRect, IsIconic,
            IsWindowVisible,
        },
    },
};

pub fn is_shell_ready() -> bool {
    unsafe { GetShellWindow().0 as isize != 0 }
}

pub fn is_ignored_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "TaskListThumbnailWnd"
            | "MultitaskingViewFrame"
            | "NotifyIconOverflowWindow"
            | "WiinslandNativeWindow"
    )
}

pub fn is_foreground_fullscreen(self_hwnd: HWND) -> bool {
    if !is_shell_ready() {
        return false;
    }
    unsafe {
        if let Ok(quns) = SHQueryUserNotificationState() {
            if quns == QUNS_RUNNING_D3D_FULL_SCREEN || quns == QUNS_PRESENTATION_MODE {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == self_hwnd {
            return false;
        }
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }

        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if is_ignored_class(&class_name) {
                return false;
            }
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(fg, &mut win_rect).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return false;
        }
        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mon_info).as_bool() {
            return false;
        }
        let m = mon_info.rcMonitor;
        win_rect.left <= m.left + 1
            && win_rect.top <= m.top + 1
            && win_rect.right >= m.right - 1
            && win_rect.bottom >= m.bottom - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_shell_and_own_window_classes() {
        assert!(is_ignored_class("Progman"));
        assert!(is_ignored_class("WorkerW"));
        assert!(is_ignored_class("Shell_TrayWnd"));
        assert!(is_ignored_class("WiinslandNativeWindow"));
        assert!(!is_ignored_class("Chrome_WidgetWin_1"));
    }
}
