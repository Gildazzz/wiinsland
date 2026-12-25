//! Deteksi apakah aplikasi lain sedang berjalan dalam mode fullscreen di monitor utama
//! (untuk fitur Auto-hide saat fullscreen).

#[cfg(windows)]
pub fn is_foreground_fullscreen(self_hwnd_raw: Option<isize>) -> bool {
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        UI::{
            Shell::{
                QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{
                GetClassNameW, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible,
            },
        },
    };

    unsafe {
        let mut quns = 0i32;
        if SHQueryUserNotificationState(&mut quns) == 0
            && (quns == QUNS_RUNNING_D3D_FULL_SCREEN || quns == QUNS_PRESENTATION_MODE)
        {
            return true;
        }

        let fg: HWND = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        if let Some(self_raw) = self_hwnd_raw {
            if fg as isize == self_raw {
                return false;
            }
        }
        if IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
            return false;
        }

        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, class_buf.as_mut_ptr(), class_buf.len() as i32);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
            ) {
                return false;
            }
        }

        let mut win_rect: RECT = std::mem::zeroed();
        if GetWindowRect(fg, &mut win_rect) == 0 {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if hmon.is_null() {
            return false;
        }
        let mut mon_info: MONITORINFO = std::mem::zeroed();
        mon_info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mon_info) == 0 {
            return false;
        }
        let m = mon_info.rcMonitor;
        // Toleransi 1 px untuk batas jendela borderless.
        win_rect.left <= m.left + 1
            && win_rect.top <= m.top + 1
            && win_rect.right >= m.right - 1
            && win_rect.bottom >= m.bottom - 1
    }
}

#[cfg(not(windows))]
pub fn is_foreground_fullscreen(_self_hwnd_raw: Option<isize>) -> bool {
    false
}
