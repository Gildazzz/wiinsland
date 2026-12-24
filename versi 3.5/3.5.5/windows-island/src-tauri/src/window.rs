//! Ukuran dan posisi jendela pulau: selalu di tengah paling atas layar utama,
//! menempel tepat di area kamera laptop.
//!
//! Ukuran dihitung dalam piksel logis (96 DPI), lalu dikalikan skala layar.
//! Tampilan HTML yang menganimasikan isi jendelanya; di sini jendela diubah
//! ukurannya sesuai mode (kecil/idle, sedang/hover, besar/detail).

use crate::model::IdleSize;
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

pub const SMALL: (i32, i32) = (58, 24);
pub const MEDIUM: (i32, i32) = (338, 44);
pub const LARGE: (i32, i32) = (420, 232);
/// Menempel tepat di tepi atas layar (sejajar posisi kamera laptop).
const TOP_MARGIN: i32 = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandMode {
    #[default]
    Small,
    Medium,
    Large,
}

impl IslandMode {
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            _ => None,
        }
    }

    pub fn from_idle_size(size: IdleSize) -> Self {
        match size {
            IdleSize::Small => Self::Small,
            IdleSize::Medium => Self::Medium,
        }
    }

    pub fn logical_size(self) -> (i32, i32) {
        match self {
            Self::Small => SMALL,
            Self::Medium => MEDIUM,
            Self::Large => LARGE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    pub fn contains_with_margin(self, x: i32, y: i32, margin: i32) -> bool {
        x >= self.x - margin
            && x <= self.x + self.width + margin
            && y >= self.y - margin
            && y <= self.y + self.height + margin
    }
}

/// Menghitung letak jendela di layar yang berposisi (`monitor_x`, `monitor_y`)
/// dengan lebar `monitor_width` piksel fisik dan skala `scale`.
pub fn bounds(
    monitor_x: i32,
    monitor_y: i32,
    monitor_width: i32,
    scale: f64,
    mode: IslandMode,
) -> Bounds {
    let (logical_width, logical_height) = mode.logical_size();
    let px = |value: i32| (f64::from(value) * scale).round() as i32;
    let (width, height) = (px(logical_width), px(logical_height));
    Bounds {
        x: monitor_x + (monitor_width - width) / 2,
        y: monitor_y + px(TOP_MARGIN),
        width,
        height,
    }
}

/// Memindahkan jendela ke tengah atas layar utama sesuai mode dan mengembalikan
/// koordinat fisiknya.
pub fn place(window: &WebviewWindow, mode: IslandMode) -> Option<Bounds> {
    let monitor = window
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| window.current_monitor().ok().flatten())?;
    let origin = monitor.position();
    let size = monitor.size();
    let target = bounds(
        origin.x,
        origin.y,
        i32::try_from(size.width).unwrap_or(i32::MAX),
        monitor.scale_factor(),
        mode,
    );
    apply(window, target);
    Some(target)
}

/// Posisi kursor saat ini dalam piksel fisik layar (hanya Windows).
#[cfg(windows)]
pub fn cursor_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

    let mut point = POINT { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut point) != 0 };
    ok.then_some((point.x, point.y))
}

#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}

/// Di Windows posisi dan ukuran diubah dengan satu panggilan `SetWindowPos`,
/// sehingga pulau tidak sempat melompat ke samping saat melebar dari tengah.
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
    fn docks_flush_at_the_top_center_for_all_modes() {
        // 1920 px lebar, skala 100%.
        assert_eq!(
            bounds(0, 0, 1920, 1.0, IslandMode::Small),
            Bounds {
                x: 931,
                y: 0,
                width: 58,
                height: 24
            }
        );
        assert_eq!(
            bounds(0, 0, 1920, 1.0, IslandMode::Medium),
            Bounds {
                x: 791,
                y: 0,
                width: 338,
                height: 44
            }
        );
        assert_eq!(
            bounds(0, 0, 1920, 1.0, IslandMode::Large),
            Bounds {
                x: 750,
                y: 0,
                width: 420,
                height: 232
            }
        );
    }

    #[test]
    fn scales_with_the_screen_dpi() {
        // 2880 px fisik lebar, skala 150%: 338 -> 507, 44 -> 66, margin 0 -> 0.
        assert_eq!(
            bounds(0, 0, 2880, 1.5, IslandMode::Medium),
            Bounds {
                x: 1186,
                y: 0,
                width: 507,
                height: 66
            }
        );
        assert_eq!(
            bounds(0, 0, 2880, 1.5, IslandMode::Small),
            Bounds {
                x: 1396,
                y: 0,
                width: 87,
                height: 36
            }
        );
    }

    #[test]
    fn respects_the_monitor_origin() {
        let b = bounds(-1920, 0, 1920, 1.0, IslandMode::Medium);
        assert_eq!((b.x, b.y), (-1920 + 791, 0));
    }

    #[test]
    fn the_center_stays_put_across_all_modes() {
        let small = bounds(0, 0, 1920, 1.0, IslandMode::Small);
        let medium = bounds(0, 0, 1920, 1.0, IslandMode::Medium);
        let large = bounds(0, 0, 1920, 1.0, IslandMode::Large);
        assert_eq!(
            small.x + small.width / 2,
            medium.x + medium.width / 2
        );
        assert_eq!(
            medium.x + medium.width / 2,
            large.x + large.width / 2
        );
    }

    #[test]
    fn hit_bounds_margin_and_mode_parsing() {
        let b = bounds(0, 0, 1920, 1.0, IslandMode::Medium);
        assert!(b.contains_with_margin(960, 20, 12));
        assert!(b.contains_with_margin(780, 50, 12));
        assert!(!b.contains_with_margin(750, 20, 12));
        assert!(!b.contains_with_margin(960, 100, 12));
        assert_eq!(IslandMode::from_str("small"), Some(IslandMode::Small));
        assert_eq!(IslandMode::from_str("medium"), Some(IslandMode::Medium));
        assert_eq!(IslandMode::from_str("large"), Some(IslandMode::Large));
        assert_eq!(IslandMode::from_str("invalid"), None);
        assert_eq!(
            IslandMode::from_idle_size(IdleSize::Small),
            IslandMode::Small
        );
        assert_eq!(
            IslandMode::from_idle_size(IdleSize::Medium),
            IslandMode::Medium
        );
    }
}
