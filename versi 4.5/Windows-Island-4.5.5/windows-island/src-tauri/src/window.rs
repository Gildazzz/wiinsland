//! Ukuran dan posisi jendela pulau: selalu di tengah paling atas layar utama,
//! menempel tepat di area kamera laptop.

use crate::model::IdleSize;
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

pub const SMALL: (i32, i32) = (58, 24);
pub const SMALL_TIMER: (i32, i32) = (122, 26);
pub const TOAST: (i32, i32) = (268, 44);
pub const MEDIUM: (i32, i32) = (376, 46);
pub const LARGE: (i32, i32) = (456, 352);
/// Menempel tepat di tepi atas layar (sejajar posisi kamera laptop).
const TOP_MARGIN: i32 = 0;

/// Mode ukuran jendela OS:
/// - `Small`      : titik Idle mepet kamera (58 × 24)
/// - `SmallTimer` : titik Idle + sisa waktu Pomodoro/Stopwatch ringkas (122 × 26)
/// - `Toast`      : pop-up singkat Caps/Num/Wi-Fi/BT/reminder (268 × 44)
/// - `Medium`     : mode Kecil berisi jam, tanggal, baterai, lirik/judul (376 × 46)
/// - `Large`      : kartu utama mode Sedang lengkap dengan tab & Settings (456 × 352)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandMode {
    #[default]
    Small,
    SmallTimer,
    Toast,
    Medium,
    Large,
}

impl IslandMode {
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "small" | "idle" => Some(Self::Small),
            "small-timer" => Some(Self::SmallTimer),
            "toast" => Some(Self::Toast),
            "medium" | "kecil" => Some(Self::Medium),
            "large" | "sedang" => Some(Self::Large),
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
            Self::SmallTimer => SMALL_TIMER,
            Self::Toast => TOAST,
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

    pub fn center(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }
}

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

/// Menghitung vektor arah pandang mata yang dinormalisasi (`-1.0..=1.0`) relatif ke pusat pulau.
pub fn eye_look_vector(bounds: Bounds, cursor_x: i32, cursor_y: i32) -> (f32, f32) {
    let (cx, cy) = bounds.center();
    let dx = (cursor_x - cx) as f32;
    let dy = (cursor_y - cy) as f32;
    let nx = (dx / 280.0).clamp(-1.0, 1.0);
    let ny = (dy / 220.0).clamp(-0.6, 1.0);
    (nx, ny)
}

#[cfg(windows)]
fn apply(window: &WebviewWindow, bounds: Bounds) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    if let Ok(hwnd) = window.hwnd() {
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
    fn docks_flush_and_centered_across_all_modes() {
        let small = bounds(0, 0, 1920, 1.0, IslandMode::Small);
        let timer = bounds(0, 0, 1920, 1.0, IslandMode::SmallTimer);
        let toast = bounds(0, 0, 1920, 1.0, IslandMode::Toast);
        let medium = bounds(0, 0, 1920, 1.0, IslandMode::Medium);
        let large = bounds(0, 0, 1920, 1.0, IslandMode::Large);

        for b in [small, timer, toast, medium, large] {
            assert_eq!(b.y, 0);
            assert_eq!(b.x + b.width / 2, 960);
        }
    }

    #[test]
    fn scales_with_dpi_and_computes_eye_vector() {
        let b = bounds(0, 0, 2880, 1.5, IslandMode::Medium);
        assert_eq!((b.width, b.height, b.y), (564, 69, 0));

        let idle = bounds(0, 0, 1920, 1.0, IslandMode::Small);
        assert_eq!(eye_look_vector(idle, 960, 12), (0.0, 0.0));
        let (rx, ry) = eye_look_vector(idle, 1920, 1080);
        assert!((rx - 1.0).abs() < 1e-4 && (ry - 1.0).abs() < 1e-4);
        let (lx, ly) = eye_look_vector(idle, 0, 0);
        assert!((lx + 1.0).abs() < 1e-4 && ly < 0.0);
    }

    #[test]
    fn parses_mode_aliases() {
        assert_eq!(IslandMode::from_str("idle"), Some(IslandMode::Small));
        assert_eq!(IslandMode::from_str("kecil"), Some(IslandMode::Medium));
        assert_eq!(IslandMode::from_str("sedang"), Some(IslandMode::Large));
        assert_eq!(IslandMode::from_str("toast"), Some(IslandMode::Toast));
        assert_eq!(IslandMode::from_str("nope"), None);
    }
}
