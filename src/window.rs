//! Utilitas jendela Win32: DPI, multi-monitor, layered per-pixel alpha DIB,
//! DWM composition check, fokus keyboard on-demand, dan single-instance mutex.

use crate::state::{LARGE_SIZE, MEDIUM_SIZE, SHADOW_PAD_BOTTOM, SHADOW_PAD_X};
use windows::{
    Win32::{
        Foundation::{COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, POINT, RECT, SIZE},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmIsCompositionEnabled, DwmSetWindowAttribute},
            Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
                CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
                GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY,
                MONITORINFO, MonitorFromPoint, ReleaseDC, SelectObject,
            },
        },
        System::Threading::CreateMutexW,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, HWND_TOPMOST, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                SetWindowLongPtrW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
                WS_EX_NOACTIVATE,
            },
        },
    },
    core::PCWSTR,
};

pub const WINDOW_CLASS: &str = "WiinslandNativeWindow";

pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn acquire_single_instance() -> Option<HANDLE> {
    let name: Vec<u16> = "Local\\Wiinsland.SingleInstance.Mutex\0".encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(h)
    }
}

pub fn release_single_instance(h: HANDLE) {
    unsafe { let _ = CloseHandle(h); }
}

pub fn dwm_composition_enabled() -> bool {
    unsafe { DwmIsCompositionEnabled().map(|b| b.as_bool()).unwrap_or(false) }
}

pub fn configure_dwm(hwnd: HWND) {
    let dark: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

pub fn primary_monitor_rect() -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            info.rcMonitor
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

pub fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt).ok()? };
    Some((pt.x, pt.y))
}

pub fn set_visible(hwnd: HWND, visible: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if visible {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

/// Hanya izinkan jendela menerima fokus keyboard saat pengguna mengetik di kotak teks.
pub fn set_focusable(hwnd: HWND, focusable: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if focusable {
            ex & !(WS_EX_NOACTIVATE.0 as isize)
        } else {
            ex | (WS_EX_NOACTIVATE.0 as isize)
        };
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// Menghitung batas fisik area kapsul Sedang (`Medium`) di monitor utama untuk hit-test tutup mode Besar.
pub fn medium_screen_rect(hwnd: HWND) -> RECT {
    let mon = primary_monitor_rect();
    let scale = dpi_scale(hwnd);
    let w = (MEDIUM_SIZE.0 * scale).round() as i32;
    let h = (MEDIUM_SIZE.1 * scale).round() as i32;
    let x = mon.left + ((mon.right - mon.left) - w) / 2;
    RECT { left: x, top: mon.top, right: x + w, bottom: mon.top + h }
}

/// Mengonversi ukuran buffer canvas (selalu mencakup ruang kapsul aktif + overshoot spring + shadow).
pub fn capsule_window_bounds(mon: RECT, scale: f32, cap_w: f32, cap_h: f32) -> (i32, i32, i32, i32) {
    let pad_x = (SHADOW_PAD_X * scale).round() as i32;
    let pad_b = (SHADOW_PAD_BOTTOM * scale).round() as i32;
    let max_w = ((LARGE_SIZE.0 + 48.0) * scale).round() as i32;
    let w = ((cap_w * scale).round() as i32 + pad_x * 2).min(max_w + pad_x * 2);
    let h = (cap_h * scale).round() as i32 + pad_b;
    let x = mon.left + ((mon.right - mon.left) - w) / 2;
    let y = mon.top;
    (x, y, w.max(1), h.max(1))
}

/// Buffer 32-bit premultiplied ARGB DIB Section untuk `ID2D1DCRenderTarget` + `UpdateLayeredWindow`.
pub struct LayeredSurface {
    pub hdc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    pub width: i32,
    pub height: i32,
}

impl LayeredSurface {
    pub fn create(width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            let screen_dc = GetDC(None);
            let hdc = CreateCompatibleDC(Some(screen_dc));
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(hdc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let _ = ReleaseDC(None, screen_dc);
            let old_obj = SelectObject(hdc, bitmap.into());
            Some(Self { hdc, bitmap, old_obj, width: w, height: h })
        }
    }

    pub fn ensure_size(&mut self, width: i32, height: i32) {
        if self.width == width && self.height == height {
            return;
        }
        if let Some(next) = Self::create(width, height) {
            *self = next;
        }
    }

    pub fn present(&self, hwnd: HWND, x: i32, y: i32) {
        unsafe {
            let dst_pt = POINT { x, y };
            let src_pt = POINT { x: 0, y: 0 };
            let sz = SIZE { cx: self.width, cy: self.height };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst_pt),
                Some(&sz),
                Some(self.hdc),
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.old_obj.0.is_null() {
                let _ = SelectObject(self.hdc, self.old_obj);
            }
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(self.bitmap.into());
            }
            if !self.hdc.0.is_null() {
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}
