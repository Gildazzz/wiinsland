use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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

/// Mode tampilan default saat diam:
/// - `Small`: titik Idle kecil mepet kamera (`idle`).
/// - `Medium`: bilah Kecil berisi jam/tanggal/baterai (`kecil`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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
            "small" | "idle" => Some(Self::Small),
            "medium" | "kecil" => Some(Self::Medium),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub clock_mode: ClockMode,
    pub idle_size: IdleSize,
    pub auto_hide_fullscreen: bool,
    pub dynamic_theme: bool,
    pub show_lyrics: bool,
    pub clipboard_enabled: bool,
    pub pomodoro_focus_mins: u32,
    pub pomodoro_break_mins: u32,
    pub pomodoro_long_break_mins: u32,
    pub autostart_desired: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            clock_mode: ClockMode::H24,
            idle_size: IdleSize::Small,
            auto_hide_fullscreen: true,
            dynamic_theme: true,
            show_lyrics: true,
            clipboard_enabled: true,
            pomodoro_focus_mins: 25,
            pomodoro_break_mins: 5,
            pomodoro_long_break_mins: 15,
            autostart_desired: false,
        }
    }
}

impl Settings {
    pub fn clamp_durations(&mut self) {
        self.pomodoro_focus_mins = self.pomodoro_focus_mins.clamp(1, 180);
        self.pomodoro_break_mins = self.pomodoro_break_mins.clamp(1, 60);
        self.pomodoro_long_break_mins = self.pomodoro_long_break_mins.clamp(1, 90);
    }
}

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

/// Warna/ekspresi yang dipakai tampilan untuk bagian baterai & mata.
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

    /// Merah saat baterai <=15%, hijau saat terhubung/mengisi, putih normal, abu-abu tidak diketahui.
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

    let mut time: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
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

pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("WindowsIsland"))
}

fn settings_json_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("settings.json"))
}

fn legacy_clock_mode_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("clock-mode.txt"))
}

fn legacy_idle_size_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("idle-size.txt"))
}

fn read_mode(path: &Path) -> Option<ClockMode> {
    let saved = std::fs::read_to_string(path).ok()?;
    match saved.trim() {
        "12" => Some(ClockMode::H12),
        "24" => Some(ClockMode::H24),
        _ => None,
    }
}

fn read_idle_size(path: &Path) -> Option<IdleSize> {
    let saved = std::fs::read_to_string(path).ok()?;
    IdleSize::from_str(&saved)
}

pub fn load_settings_from(
    json_path: &Path,
    legacy_clock: Option<&Path>,
    legacy_idle: Option<&Path>,
) -> Settings {
    if let Ok(raw) = std::fs::read_to_string(json_path) {
        if let Ok(mut parsed) = serde_json::from_str::<Settings>(&raw) {
            parsed.clamp_durations();
            return parsed;
        }
    }
    let mut settings = Settings::default();
    if let Some(mode) = legacy_clock.and_then(read_mode) {
        settings.clock_mode = mode;
    }
    if let Some(size) = legacy_idle.and_then(read_idle_size) {
        settings.idle_size = size;
    }
    settings
}

pub fn save_settings_to(path: &Path, settings: &Settings) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err("Direktori pengaturan tidak valid".into());
    };
    std::fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder data: {e}"))?;
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Gagal memformat pengaturan: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("Gagal menulis pengaturan: {e}"))?;
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).map_err(|e| format!("Gagal menyimpan pengaturan: {e}"))?;
    }
    Ok(())
}

pub fn load_settings() -> Settings {
    let Some(json_path) = settings_json_path() else {
        return Settings::default();
    };
    let legacy_clock = legacy_clock_mode_path();
    let legacy_idle = legacy_idle_size_path();
    load_settings_from(&json_path, legacy_clock.as_deref(), legacy_idle.as_deref())
}

pub fn save_settings(settings: &Settings) {
    if let Some(path) = settings_json_path() {
        let _ = save_settings_to(&path, settings);
    }
    // Pertahankan file teks lama agar tetap kompatibel dengan versi sebelumnya.
    if let Some(path) = legacy_clock_mode_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
            let _ = std::fs::write(path, settings.clock_mode.hours().to_string());
        }
    }
    if let Some(path) = legacy_idle_size_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
            let _ = std::fs::write(path, settings.idle_size.as_str());
        }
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
        assert_eq!(battery(Some(15), Some(true)).tone(), Tone::Low);
        assert_eq!(battery(Some(0), Some(false)).tone(), Tone::Low);
        assert_eq!(battery(Some(16), Some(true)).tone(), Tone::Plugged);
        assert_eq!(battery(Some(16), Some(false)).tone(), Tone::Normal);
        assert_eq!(battery(None, Some(false)).tone(), Tone::Muted);
        assert_eq!(Power::NoBattery.tone(), Tone::Muted);
        assert_eq!(Power::Unknown.tone(), Tone::Muted);
    }

    #[test]
    fn settings_migrate_from_legacy_and_persist() {
        let folder =
            std::env::temp_dir().join(format!("windows-island-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let legacy_clock = folder.join("clock-mode.txt");
        let legacy_idle = folder.join("idle-size.txt");
        let json_path = folder.join("settings.json");

        std::fs::write(&legacy_clock, "12").unwrap();
        std::fs::write(&legacy_idle, "medium").unwrap();
        let migrated = load_settings_from(&json_path, Some(&legacy_clock), Some(&legacy_idle));
        assert_eq!(migrated.clock_mode, ClockMode::H12);
        assert_eq!(migrated.idle_size, IdleSize::Medium);
        assert!(migrated.auto_hide_fullscreen);
        assert!(migrated.dynamic_theme);

        let mut updated = migrated;
        updated.auto_hide_fullscreen = false;
        updated.pomodoro_focus_mins = 999;
        updated.clamp_durations();
        assert_eq!(updated.pomodoro_focus_mins, 180);
        save_settings_to(&json_path, &updated).unwrap();

        let reloaded = load_settings_from(&json_path, None, None);
        assert_eq!(reloaded.clock_mode, ClockMode::H12);
        assert!(!reloaded.auto_hide_fullscreen);
        assert_eq!(reloaded.pomodoro_focus_mins, 180);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn idle_size_aliases_parse() {
        assert_eq!(IdleSize::from_str("small"), Some(IdleSize::Small));
        assert_eq!(IdleSize::from_str("idle"), Some(IdleSize::Small));
        assert_eq!(IdleSize::from_str("medium"), Some(IdleSize::Medium));
        assert_eq!(IdleSize::from_str("kecil"), Some(IdleSize::Medium));
        assert_eq!(IdleSize::from_str("large"), None);
    }
}
