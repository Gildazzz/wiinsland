use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockMode {
    H12,
    #[default]
    H24,
}

impl ClockMode {
    pub fn hours(self) -> u8 {
        match self {
            Self::H12 => 12,
            Self::H24 => 24,
        }
    }

    pub fn from_hours(hours: u8) -> Option<Self> {
        match hours {
            12 => Some(Self::H12),
            24 => Some(Self::H24),
            _ => None,
        }
    }
}

/// Ukuran pulau saat sedang idle (tidak diarahkan mouse dan tidak dibuka besar).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IdleSize {
    #[default]
    Small,
    Medium,
}

impl IdleSize {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            _ => None,
        }
    }
}

// Di luar Windows tidak ada pembacaan baterai, jadi varian ini tidak pernah dibuat di sana.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Unknown,
    NoBattery,
    Battery {
        percent: Option<u8>,
        plugged: Option<bool>,
        charging: bool,
    },
}

/// Warna yang dipakai tampilan untuk bagian baterai.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Low,
    Plugged,
    Normal,
    Muted,
}

impl Tone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Plugged => "plugged",
            Self::Normal => "normal",
            Self::Muted => "muted",
        }
    }
}

impl Power {
    pub fn percentage(self) -> String {
        match self {
            Self::Battery {
                percent: Some(value),
                ..
            } => format!("{value}%"),
            Self::NoBattery => "N/A".into(),
            _ => "--%".into(),
        }
    }

    pub fn percent(self) -> Option<u8> {
        match self {
            Self::Battery { percent, .. } => percent,
            _ => None,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Unknown => "Status daya tidak diketahui",
            Self::NoBattery => "Baterai tidak tersedia",
            Self::Battery { charging: true, .. } => "Sedang mengisi daya",
            Self::Battery {
                plugged: Some(true),
                ..
            } => "Terhubung ke listrik",
            Self::Battery {
                plugged: Some(false),
                ..
            } => "Menggunakan baterai",
            _ => "Status daya tidak diketahui",
        }
    }

    /// Merah saat baterai 15% atau kurang, hijau saat terhubung ke listrik,
    /// putih saat memakai baterai, abu-abu jika persentase tidak diketahui.
    pub fn tone(self) -> Tone {
        match self {
            Self::Battery {
                percent: Some(0..=15),
                ..
            } => Tone::Low,
            Self::Battery {
                plugged: Some(true),
                ..
            } => Tone::Plugged,
            Self::Battery {
                percent: Some(_), ..
            } => Tone::Normal,
            _ => Tone::Muted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub weekday: u16,
    pub hour: u16,
    pub minute: u16,
    pub power: Power,
}

#[cfg(windows)]
pub fn read_snapshot() -> Snapshot {
    use windows_sys::Win32::{
        Foundation::SYSTEMTIME,
        System::{
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            SystemInformation::GetLocalTime,
        },
    };

    // These Win32 structures contain only integer fields.
    let mut time: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    // Both pointers refer to initialized, writable structures of the required type.
    let power_ok = unsafe {
        GetLocalTime(&mut time);
        GetSystemPowerStatus(&mut status) != 0
    };
    let power = if !power_ok {
        Power::Unknown
    } else if status.BatteryFlag != 255 && status.BatteryFlag & 128 != 0 {
        Power::NoBattery
    } else {
        Power::Battery {
            percent: (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
            plugged: match status.ACLineStatus {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            charging: status.BatteryFlag != 255 && status.BatteryFlag & 8 != 0,
        }
    };
    Snapshot {
        year: time.wYear,
        month: time.wMonth,
        day: time.wDay,
        weekday: time.wDayOfWeek,
        hour: time.wHour,
        minute: time.wMinute,
        power,
    }
}

/// Aplikasi ini hanya berjalan di Windows. Di sistem lain fungsi ini hanya ada
/// supaya kode bisa dikompilasi dan diuji; hasilnya bukan waktu sungguhan.
#[cfg(not(windows))]
pub fn read_snapshot() -> Snapshot {
    Snapshot {
        year: 1970,
        month: 1,
        day: 1,
        weekday: 4,
        hour: 0,
        minute: 0,
        power: Power::Unknown,
    }
}

pub fn format_clock(hour: u16, minute: u16, mode: ClockMode) -> String {
    match mode {
        ClockMode::H24 => format!("{hour:02}:{minute:02}"),
        ClockMode::H12 => {
            let h = match hour % 12 {
                0 => 12,
                h => h,
            };
            let period = if hour < 12 { "AM" } else { "PM" };
            format!("{h}:{minute:02} {period}")
        }
    }
}

impl Snapshot {
    pub fn date(self) -> String {
        format!("{:02}/{:02}/{:04}", self.day, self.month, self.year)
    }

    pub fn weekday_name(self) -> &'static str {
        const NAMES: [&str; 7] = [
            "Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu",
        ];
        NAMES
            .get(self.weekday as usize)
            .copied()
            .unwrap_or("Hari ini")
    }
}

// Lokasi dan isi file pengaturan format jam sama dengan versi sebelumnya, sehingga pilihan
// 12/24 jam yang sudah tersimpan tetap terbaca.
fn settings_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("WindowsIsland"))
}

fn settings_path() -> Option<PathBuf> {
    settings_dir().map(|dir| dir.join("clock-mode.txt"))
}

fn idle_size_path() -> Option<PathBuf> {
    settings_dir().map(|dir| dir.join("idle-size.txt"))
}

fn read_mode(path: &Path) -> ClockMode {
    let saved = std::fs::read_to_string(path).ok();
    if saved.as_deref().map(str::trim) == Some("12") {
        ClockMode::H12
    } else {
        ClockMode::H24
    }
}

fn write_mode(path: &Path, mode: ClockMode) {
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_ok() {
        let _ = std::fs::write(path, mode.hours().to_string());
    }
}

fn read_idle_size(path: &Path) -> IdleSize {
    let saved = std::fs::read_to_string(path).ok();
    saved
        .as_deref()
        .and_then(IdleSize::from_str)
        .unwrap_or(IdleSize::Small)
}

fn write_idle_size(path: &Path, size: IdleSize) {
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_ok() {
        let _ = std::fs::write(path, size.as_str());
    }
}

pub fn load_mode() -> ClockMode {
    settings_path().map_or_else(ClockMode::default, |path| read_mode(&path))
}

pub fn save_mode(mode: ClockMode) {
    if let Some(path) = settings_path() {
        write_mode(&path, mode);
    }
}

pub fn load_idle_size() -> IdleSize {
    idle_size_path().map_or_else(IdleSize::default, |path| read_idle_size(&path))
}

pub fn save_idle_size(size: IdleSize) {
    if let Some(path) = idle_size_path() {
        write_idle_size(&path, size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_handles_midnight_and_noon() {
        assert_eq!(format_clock(0, 5, ClockMode::H12), "12:05 AM");
        assert_eq!(format_clock(12, 0, ClockMode::H12), "12:00 PM");
        assert_eq!(format_clock(23, 9, ClockMode::H12), "11:09 PM");
        assert_eq!(format_clock(0, 5, ClockMode::H24), "00:05");
        assert_eq!(format_clock(23, 9, ClockMode::H24), "23:09");
    }

    #[test]
    fn date_and_battery_fallbacks() {
        let snapshot = Snapshot {
            year: 2026,
            month: 12,
            day: 3,
            weekday: 4,
            hour: 8,
            minute: 1,
            power: Power::NoBattery,
        };
        assert_eq!(snapshot.date(), "03/12/2026");
        assert_eq!(snapshot.weekday_name(), "Kamis");
        assert_eq!(snapshot.power.percentage(), "N/A");
        assert_eq!(Power::Unknown.percentage(), "--%");
    }

    fn battery(percent: Option<u8>, plugged: Option<bool>) -> Power {
        Power::Battery {
            percent,
            plugged,
            charging: false,
        }
    }

    #[test]
    fn battery_tone_follows_the_old_colors() {
        // Merah menang atas hijau: baterai hampir habis tetap diberi tanda bahaya.
        assert_eq!(battery(Some(15), Some(true)).tone(), Tone::Low);
        assert_eq!(battery(Some(0), Some(false)).tone(), Tone::Low);
        assert_eq!(battery(Some(16), Some(true)).tone(), Tone::Plugged);
        assert_eq!(battery(Some(16), Some(false)).tone(), Tone::Normal);
        assert_eq!(battery(None, Some(false)).tone(), Tone::Muted);
        assert_eq!(Power::NoBattery.tone(), Tone::Muted);
        assert_eq!(Power::Unknown.tone(), Tone::Muted);
    }

    #[test]
    fn battery_texts() {
        assert_eq!(battery(Some(76), Some(true)).percentage(), "76%");
        assert_eq!(battery(Some(76), Some(true)).percent(), Some(76));
        assert_eq!(battery(None, None).percentage(), "--%");
        assert_eq!(Power::NoBattery.percent(), None);
        assert_eq!(
            battery(Some(50), Some(false)).description(),
            "Menggunakan baterai"
        );
        assert_eq!(
            Power::Battery {
                percent: Some(50),
                plugged: Some(true),
                charging: true
            }
            .description(),
            "Sedang mengisi daya"
        );
    }

    #[test]
    fn clock_mode_converts_to_and_from_hours() {
        assert_eq!(ClockMode::from_hours(12), Some(ClockMode::H12));
        assert_eq!(ClockMode::from_hours(24), Some(ClockMode::H24));
        assert_eq!(ClockMode::from_hours(13), None);
        assert_eq!(ClockMode::H12.hours(), 12);
        assert_eq!(ClockMode::default(), ClockMode::H24);
    }

    #[test]
    fn saved_mode_survives_a_restart() {
        let folder =
            std::env::temp_dir().join(format!("windows-island-test-{}", std::process::id()));
        let path = folder.join("WindowsIsland").join("clock-mode.txt");
        // File belum ada: kembali ke 24 jam.
        assert_eq!(read_mode(&path), ClockMode::H24);
        write_mode(&path, ClockMode::H12);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "12");
        assert_eq!(read_mode(&path), ClockMode::H12);
        write_mode(&path, ClockMode::H24);
        assert_eq!(read_mode(&path), ClockMode::H24);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn idle_size_parses_and_survives_a_restart() {
        assert_eq!(IdleSize::default(), IdleSize::Small);
        assert_eq!(IdleSize::from_str("small"), Some(IdleSize::Small));
        assert_eq!(IdleSize::from_str(" MEDIUM "), Some(IdleSize::Medium));
        assert_eq!(IdleSize::from_str("large"), None);
        assert_eq!(IdleSize::Small.as_str(), "small");
        assert_eq!(IdleSize::Medium.as_str(), "medium");

        let folder = std::env::temp_dir().join(format!(
            "windows-island-idle-test-{}",
            std::process::id()
        ));
        let path = folder.join("WindowsIsland").join("idle-size.txt");
        assert_eq!(read_idle_size(&path), IdleSize::Small);
        write_idle_size(&path, IdleSize::Medium);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "medium");
        assert_eq!(read_idle_size(&path), IdleSize::Medium);
        write_idle_size(&path, IdleSize::Small);
        assert_eq!(read_idle_size(&path), IdleSize::Small);
        let _ = std::fs::remove_dir_all(folder);
    }
}
