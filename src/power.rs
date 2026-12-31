//! Pembacaan jam lokal, tanggal, hari, dan status baterai via Win32.

use crate::settings::ClockMode;
use windows::Win32::{
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::GetLocalTime,
    },
};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Low,
    Plugged,
    Normal,
    Muted,
}

impl Power {
    pub fn percentage(self) -> String {
        match self {
            Self::Battery { percent: Some(v), .. } => format!("{v}%"),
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
            Self::Unknown => "Daya tidak diketahui",
            Self::NoBattery => "Tanpa baterai",
            Self::Battery { charging: true, .. } => "Sedang mengisi daya",
            Self::Battery { plugged: Some(true), .. } => "Terhubung listrik",
            Self::Battery { plugged: Some(false), .. } => "Menggunakan baterai",
            _ => "Daya tidak diketahui",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Self::Battery { percent: Some(0..=15), .. } => Tone::Low,
            Self::Battery { plugged: Some(true), .. } => Tone::Plugged,
            Self::Battery { percent: Some(_), .. } => Tone::Normal,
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

pub fn read_snapshot() -> Snapshot {
    let mut status = SYSTEM_POWER_STATUS::default();
    let (time, ok) = unsafe { (GetLocalTime(), GetSystemPowerStatus(&mut status).is_ok()) };
    let power = if !ok {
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
            let p = if hour < 12 { "AM" } else { "PM" };
            format!("{h}:{minute:02} {p}")
        }
    }
}

impl Snapshot {
    pub fn date(self) -> String {
        format!("{:02}/{:02}/{:04}", self.day, self.month, self.year)
    }

    pub fn iso_date(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn weekday_name(self) -> &'static str {
        const NAMES: [&str; 7] = [
            "Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu",
        ];
        NAMES.get(self.weekday as usize).copied().unwrap_or("Hari ini")
    }
}
