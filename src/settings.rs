//! Penyimpanan pengaturan Wiinsland secara atomik (`.tmp` + `.bak` + migrasi dari v4.5).
//! Dimuat secara sinkron di awal `main()` SEBELUM jendela atau thread watcher mana pun dibuat.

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
}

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
            "medium" | "kecil" | "sedang" => Some(Self::Medium),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub clock_mode: ClockMode,
    pub idle_size: IdleSize,
    /// Saat OFF, deteksi fullscreen TIDAK PERNAH boleh menyembunyikan Island (termasuk saat autostart).
    pub auto_hide_fullscreen: bool,
    pub dynamic_theme: bool,
    pub show_lyrics: bool,
    pub clipboard_enabled: bool,
    pub show_quick_notes: bool,
    pub show_quick_schedule: bool,
    pub show_weather: bool,
    pub weather_city: String,
    pub weather_lat: Option<f64>,
    pub weather_lon: Option<f64>,
    pub spring_stiffness: f32,
    pub spring_damping: f32,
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
            auto_hide_fullscreen: false,
            dynamic_theme: true,
            show_lyrics: true,
            clipboard_enabled: true,
            show_quick_notes: true,
            show_quick_schedule: true,
            show_weather: true,
            weather_city: "Jakarta".into(),
            weather_lat: Some(-6.2088),
            weather_lon: Some(106.8456),
            spring_stiffness: 340.0,
            spring_damping: 26.0,
            pomodoro_focus_mins: 25,
            pomodoro_break_mins: 5,
            pomodoro_long_break_mins: 15,
            autostart_desired: false,
        }
    }
}

impl Settings {
    pub fn sanitize(&mut self) {
        self.pomodoro_focus_mins = self.pomodoro_focus_mins.clamp(1, 180);
        self.pomodoro_break_mins = self.pomodoro_break_mins.clamp(1, 60);
        self.pomodoro_long_break_mins = self.pomodoro_long_break_mins.clamp(1, 90);
        self.spring_stiffness = self.spring_stiffness.clamp(120.0, 900.0);
        self.spring_damping = self.spring_damping.clamp(8.0, 80.0);
        if self.weather_city.trim().is_empty() {
            self.weather_city = "Jakarta".into();
        }
    }
}

/// Menggunakan direktori `%LOCALAPPDATA%\WindowsIsland` agar seluruh data lama
/// (settings, clipboard, file-tray, calendar) langsung terbaca di v5.5!
pub fn data_dir() -> PathBuf {
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("WindowsIsland");
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(profile)
            .join("AppData")
            .join("Local")
            .join("WindowsIsland");
    }
    std::env::temp_dir().join("WindowsIsland")
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn settings_bak_path() -> PathBuf {
    data_dir().join("settings.json.bak")
}

fn read_json_settings(path: &Path) -> Option<Settings> {
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parsed: Settings = serde_json::from_str(trimmed).ok()?;
    parsed.sanitize();
    Some(parsed)
}

pub fn load_settings_from(
    json_path: &Path,
    bak_path: &Path,
    legacy_clock: Option<&Path>,
    legacy_idle: Option<&Path>,
) -> Settings {
    if let Some(s) = read_json_settings(json_path) {
        return s;
    }
    // Pulihkan dari cadangan `.bak` bila file utama rusak/terpotong saat mati mendadak.
    if let Some(s) = read_json_settings(bak_path) {
        let _ = save_settings_to(json_path, bak_path, &s);
        return s;
    }
    let mut settings = Settings::default();
    if let Some(raw) = legacy_clock.and_then(|p| std::fs::read_to_string(p).ok()) {
        if raw.trim() == "12" {
            settings.clock_mode = ClockMode::H12;
        } else if raw.trim() == "24" {
            settings.clock_mode = ClockMode::H24;
        }
    }
    if let Some(raw) = legacy_idle.and_then(|p| std::fs::read_to_string(p).ok()) {
        if let Some(size) = IdleSize::from_str(&raw) {
            settings.idle_size = size;
        }
    }
    settings
}

pub fn save_settings_to(path: &Path, bak_path: &Path, settings: &Settings) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err("Direktori pengaturan tidak valid".into());
    };
    std::fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder data: {e}"))?;
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Gagal memformat pengaturan: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)
            .map_err(|e| format!("Gagal membuat file sementara: {e}"))?;
        f.write_all(json.as_bytes())
            .map_err(|e| format!("Gagal menulis pengaturan: {e}"))?;
        let _ = f.sync_all();
    }
    if path.exists() {
        let _ = std::fs::copy(path, bak_path);
    }
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).map_err(|e| format!("Gagal mengganti settings.json: {e}"))?;
    }
    Ok(())
}

pub fn load_settings() -> Settings {
    let dir = data_dir();
    let json = dir.join("settings.json");
    let bak = dir.join("settings.json.bak");
    let legacy_clock = dir.join("clock-mode.txt");
    let legacy_idle = dir.join("idle-size.txt");
    load_settings_from(&json, &bak, Some(&legacy_clock), Some(&legacy_idle))
}

pub fn save_settings(settings: &Settings) {
    let _ = save_settings_to(&settings_path(), &settings_bak_path(), settings);
    let dir = data_dir();
    let _ = std::fs::write(dir.join("clock-mode.txt"), settings.clock_mode.hours().to_string());
    let _ = std::fs::write(dir.join("idle-size.txt"), settings.idle_size.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_auto_hide_is_off_and_backup_recovers_corrupt_json() {
        let dir = std::env::temp_dir().join(format!("wiinsland-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("settings.json");
        let bak = dir.join("settings.json.bak");

        let mut s = Settings::default();
        assert!(!s.auto_hide_fullscreen);
        s.auto_hide_fullscreen = true;
        s.weather_city = "Bandung".into();
        save_settings_to(&json, &bak, &s).unwrap();

        // Tulis ulang agar .bak terisi nilai sebelumnya.
        s.auto_hide_fullscreen = false;
        save_settings_to(&json, &bak, &s).unwrap();

        // Simulasikan JSON utama rusak saat shutdown mendadak.
        std::fs::write(&json, "{corrupt").unwrap();
        let recovered = load_settings_from(&json, &bak, None, None);
        assert_eq!(recovered.weather_city, "Bandung");
        assert!(recovered.auto_hide_fullscreen);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_v45_settings_fields() {
        let dir = std::env::temp_dir().join(format!("wiinsland-mig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("settings.json");
        let bak = dir.join("settings.json.bak");
        std::fs::write(
            &json,
            r#"{"clock_mode":"h12","idle_size":"small","auto_hide_fullscreen":false,"dynamic_theme":true}"#,
        )
        .unwrap();
        let loaded = load_settings_from(&json, &bak, None, None);
        assert_eq!(loaded.clock_mode, ClockMode::H12);
        assert!(!loaded.auto_hide_fullscreen);
        assert!(loaded.show_quick_notes);
        assert!(loaded.show_weather);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
