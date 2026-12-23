use std::path::PathBuf;
use windows_sys::Win32::{
    Foundation::SYSTEMTIME,
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::GetLocalTime,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockMode {
    H12,
    H24,
}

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

pub fn read_snapshot() -> Snapshot {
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

fn settings_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("WindowsIsland")
            .join("clock-mode.txt")
    })
}

pub fn load_mode() -> ClockMode {
    let saved = settings_path().and_then(|path| std::fs::read_to_string(path).ok());
    if saved.as_deref().map(str::trim) == Some("12") {
        ClockMode::H12
    } else {
        ClockMode::H24
    }
}

pub fn save_mode(mode: ClockMode) {
    if let Some(path) = settings_path() {
        if let Some(parent) = path.parent() {
            let value = if mode == ClockMode::H12 { "12" } else { "24" };
            if std::fs::create_dir_all(parent).is_ok() {
                let _ = std::fs::write(path, value);
            }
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
}
