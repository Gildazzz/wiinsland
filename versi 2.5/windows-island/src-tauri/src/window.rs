//! Ukuran dan posisi jendela pulau: selalu di tengah bagian atas layar utama.
//!
//! Ukuran dihitung dalam piksel logis (96 DPI) seperti versi sebelumnya, lalu
//! dikalikan skala layar. Tampilan HTML yang menganimasikan isi jendelanya;
//! di sini hanya jendelanya yang dibesarkan sebelum panel dibuka dan dikecilkan
//! setelah panel tertutup.

use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

pub const COLLAPSED: (i32, i32) = (338, 44);
pub const EXPANDED: (i32, i32) = (400, 198);
/// Jarak dari tepi atas layar.
const TOP_MARGIN: i32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Menghitung letak jendela di layar yang berposisi (`monitor_x`, `monitor_y`)
/// dengan lebar `monitor_width` piksel fisik dan skala `scale`.
pub fn bounds(
    monitor_x: i32,
    monitor_y: i32,
    monitor_width: i32,
    scale: f64,
    expanded: bool,
) -> Bounds {
    let (logical_width, logical_height) = if expanded { EXPANDED } else { COLLAPSED };
    let px = |value: i32| (f64::from(value) * scale).round() as i32;
    let (width, height) = (px(logical_width), px(logical_height));
    Bounds {
        x: monitor_x + (monitor_width - width) / 2,
        y: monitor_y + px(TOP_MARGIN),
        width,
        height,
    }
}

/// Memindahkan jendela ke tengah atas layar utama dengan ukuran tertutup atau terbuka.
pub fn place(window: &WebviewWindow, expanded: bool) {
    let monitor = window
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let origin = monitor.position();
    let size = monitor.size();
    apply(
        window,
        bounds(
            origin.x,
            origin.y,
            i32::try_from(size.width).unwrap_or(i32::MAX),
            monitor.scale_factor(),
            expanded,
        ),
    );
}

/// Di Windows posisi dan ukuran diubah dengan satu panggilan `SetWindowPos`,
/// seperti versi sebelumnya, sehingga pulau tidak sempat melompat ke samping
/// saat jendela melebar dari sisi tengah.
#[cfg(windows)]
fn apply(window: &WebviewWindow, bounds: Bounds) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    if let Ok(hwnd) = window.hwnd() {
        // Pegangan jendela dari Tauri adalah pointer yang sama dengan HWND windows-sys.
        let done = unsafe {
            SetWindowPos(
                hwnd.0 as _,
                std::ptr::null_mut(),
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        };
        if done != 0 {
            return;
        }
    }
    apply_with_tauri(window, bounds);
}

#[cfg(not(windows))]
fn apply(window: &WebviewWindow, bounds: Bounds) {
    apply_with_tauri(window, bounds);
}

fn apply_with_tauri(window: &WebviewWindow, bounds: Bounds) {
    let _ = window.set_size(PhysicalSize::new(
        bounds.width.max(1) as u32,
        bounds.height.max(1) as u32,
    ));
    let _ = window.set_position(PhysicalPosition::new(bounds.x, bounds.y));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_at_the_top_on_a_normal_screen() {
        // 1920 px lebar, skala 100%.
        assert_eq!(
            bounds(0, 0, 1920, 1.0, false),
            Bounds {
                x: 791,
                y: 10,
                width: 338,
                height: 44
            }
        );
        assert_eq!(
            bounds(0, 0, 1920, 1.0, true),
            Bounds {
                x: 760,
                y: 10,
                width: 400,
                height: 198
            }
        );
    }

    #[test]
    fn scales_with_the_screen_dpi() {
        // 2880 px fisik lebar, skala 150%: 338 -> 507, 44 -> 66, margin 10 -> 15.
        assert_eq!(
            bounds(0, 0, 2880, 1.5, false),
            Bounds {
                x: 1186,
                y: 15,
                width: 507,
                height: 66
            }
        );
    }

    #[test]
    fn respects_the_monitor_origin() {
        // Layar utama tidak harus berawal di (0, 0).
        let b = bounds(-1920, 0, 1920, 1.0, false);
        assert_eq!((b.x, b.y), (-1920 + 791, 10));
    }

    #[test]
    fn the_center_stays_put_when_the_panel_opens() {
        let closed = bounds(0, 0, 1920, 1.0, false);
        let open = bounds(0, 0, 1920, 1.0, true);
        assert_eq!(closed.x + closed.width / 2, open.x + open.width / 2);
    }
}
