//! Pomodoro Timer, Stopwatch, Kalender/Pengingat Jadwal (`.ics` & `calendar.json`),
//! dan notifikasi Windows Toast asli.

use crate::{power, settings::data_dir, status_watch::Popup};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PomodoroPhase {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
}

impl PomodoroPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Fokus",
            Self::ShortBreak => "Istirahat",
            Self::LongBreak => "Panjang",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub date: String,
    pub time: String,
    pub remind_mins_before: u32,
    #[serde(default)]
    pub reminded: bool,
}

pub fn format_mm_ss(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

pub fn civil_minutes(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
    let yy = i64::from(y) - i64::from(m <= 2);
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let mp = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 1440 + i64::from(h) * 60 + i64::from(min)
}

pub fn parse_event_minutes(date: &str, time: &str) -> Option<i64> {
    let mut d = date.trim().split('-');
    let y: i32 = d.next()?.parse().ok()?;
    let m: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    let mut t = time.trim().split(':');
    let h: u32 = t.next()?.parse().ok()?;
    let min: u32 = t.next()?.parse().ok()?;
    Some(civil_minutes(y, m, day, h, min))
}

pub fn current_local_minutes() -> i64 {
    let s = power::read_snapshot();
    civil_minutes(s.year as i32, s.month as u32, s.day as u32, s.hour as u32, s.minute as u32)
}

pub struct Engine {
    pub focus_mins: u32,
    pub break_mins: u32,
    pub long_break_mins: u32,
    pub phase: PomodoroPhase,
    pub pomo_running: bool,
    pub pomo_remaining_ms: u64,
    pomo_last: Option<Instant>,
    pub completed_focus: u32,

    pub sw_running: bool,
    pub sw_accum_ms: u64,
    sw_last: Option<Instant>,

    pub events: Vec<CalendarEvent>,
}

impl Engine {
    pub fn load(focus: u32, brk: u32, long_brk: u32) -> Self {
        let events: Vec<CalendarEvent> = std::fs::read_to_string(cal_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let f = focus.clamp(1, 180);
        Self {
            focus_mins: f,
            break_mins: brk.clamp(1, 60),
            long_break_mins: long_brk.clamp(1, 90),
            phase: PomodoroPhase::Focus,
            pomo_running: false,
            pomo_remaining_ms: u64::from(f) * 60_000,
            pomo_last: None,
            completed_focus: 0,
            sw_running: false,
            sw_accum_ms: 0,
            sw_last: None,
            events,
        }
    }

    pub fn phase_total_ms(&self) -> u64 {
        let m = match self.phase {
            PomodoroPhase::Focus => self.focus_mins,
            PomodoroPhase::ShortBreak => self.break_mins,
            PomodoroPhase::LongBreak => self.long_break_mins,
        };
        u64::from(m) * 60_000
    }

    pub fn toggle_pomo(&mut self) {
        if self.pomo_running {
            self.tick(current_local_minutes());
            self.pomo_running = false;
            self.pomo_last = None;
        } else {
            self.pomo_running = true;
            self.pomo_last = Some(Instant::now());
        }
    }

    pub fn reset_pomo(&mut self) {
        self.pomo_running = false;
        self.pomo_last = None;
        self.pomo_remaining_ms = self.phase_total_ms();
    }

    pub fn set_phase(&mut self, phase: PomodoroPhase) {
        self.phase = phase;
        self.reset_pomo();
    }

    pub fn toggle_sw(&mut self) {
        if self.sw_running {
            self.tick(current_local_minutes());
            self.sw_running = false;
            self.sw_last = None;
        } else {
            self.sw_running = true;
            self.sw_last = Some(Instant::now());
        }
    }

    pub fn reset_sw(&mut self) {
        self.sw_running = false;
        self.sw_last = None;
        self.sw_accum_ms = 0;
    }

    pub fn pomo_display(&self) -> String {
        format_mm_ss(self.pomo_remaining_ms.div_ceil(1000))
    }

    pub fn sw_display(&self) -> String {
        format_mm_ss(self.sw_accum_ms / 1000)
    }

    pub fn compact_timer_text(&self) -> Option<String> {
        let p_started = self.pomo_running || self.pomo_remaining_ms != self.phase_total_ms();
        let s_started = self.sw_running || self.sw_accum_ms > 0;
        if self.pomo_running { Some(self.pomo_display()) }
        else if self.sw_running { Some(self.sw_display()) }
        else if p_started { Some(self.pomo_display()) }
        else if s_started { Some(self.sw_display()) }
        else { None }
    }

    pub fn next_event(&self, now_mins: i64) -> Option<(CalendarEvent, i64)> {
        self.events
            .iter()
            .filter_map(|e| {
                let em = parse_event_minutes(&e.date, &e.time)?;
                let diff = em - now_mins;
                (diff >= -5).then_some((e.clone(), diff))
            })
            .min_by_key(|(_, d)| *d)
    }

    pub fn add_event(&mut self, title: &str, date: &str, time: &str, remind: u32) -> bool {
        let t = title.trim();
        if t.is_empty() || parse_event_minutes(date, time).is_none() { return false; }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.events.push(CalendarEvent {
            id: format!("ev-{stamp}-{}", self.events.len() + 1),
            title: t.chars().take(120).collect(),
            date: date.trim().into(),
            time: time.trim().into(),
            remind_mins_before: remind.clamp(0, 1440),
            reminded: false,
        });
        self.events.sort_by(|a, b| (a.date.as_str(), a.time.as_str()).cmp(&(b.date.as_str(), b.time.as_str())));
        self.save_events();
        true
    }

    pub fn delete_event(&mut self, id: &str) {
        self.events.retain(|e| e.id != id);
        self.save_events();
    }

    fn save_events(&self) {
        let p = cal_path();
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        if let Ok(j) = serde_json::to_string_pretty(&self.events) { let _ = std::fs::write(p, j); }
    }

    pub fn tick(&mut self, now_mins: i64) -> Vec<Popup> {
        let mut out = Vec::new();
        let now = Instant::now();
        if self.pomo_running {
            if let Some(last) = self.pomo_last {
                let dt = now.duration_since(last).as_millis() as u64;
                self.pomo_last = Some(now);
                if dt >= self.pomo_remaining_ms {
                    let done = self.phase;
                    self.pomo_running = false;
                    self.pomo_last = None;
                    if done == PomodoroPhase::Focus {
                        self.completed_focus += 1;
                        self.phase = if self.completed_focus % 4 == 0 { PomodoroPhase::LongBreak } else { PomodoroPhase::ShortBreak };
                    } else {
                        self.phase = PomodoroPhase::Focus;
                    }
                    self.pomo_remaining_ms = self.phase_total_ms();
                    out.push(Popup {
                        kind: "pomodoro",
                        label: format!("{} selesai", done.label()),
                        state_text: format!("Lanjut: {}", self.phase.label()),
                        active: true,
                        warn: false,
                    });
                } else {
                    self.pomo_remaining_ms -= dt;
                }
            } else {
                self.pomo_last = Some(now);
            }
        }
        if self.sw_running {
            if let Some(last) = self.sw_last {
                self.sw_accum_ms = self.sw_accum_ms.saturating_add(now.duration_since(last).as_millis() as u64);
            }
            self.sw_last = Some(now);
        }
        let mut dirty = false;
        for ev in &mut self.events {
            if ev.reminded { continue; }
            if let Some(em) = parse_event_minutes(&ev.date, &ev.time) {
                let diff = em - now_mins;
                if diff >= 0 && diff <= i64::from(ev.remind_mins_before) {
                    ev.reminded = true;
                    dirty = true;
                    out.push(Popup {
                        kind: "reminder",
                        label: ev.title.clone(),
                        state_text: if diff == 0 { "Sekarang".into() } else { format!("{diff} mnt lagi") },
                        active: true,
                        warn: true,
                    });
                }
            }
        }
        if dirty { self.save_events(); }
        out
    }
}

fn cal_path() -> PathBuf { data_dir().join("calendar.json") }

pub fn send_windows_toast(title: &str, body: &str) {
    use windows::{
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
        Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
            RegCreateKeyExW, RegSetValueExW,
        },
        core::{HSTRING, PCWSTR},
    };
    const AUMID: &str = "com.wiinsland.native";
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }
    unsafe {
        let sk: Vec<u16> = format!("Software\\Classes\\AppUserModelId\\{AUMID}\0").encode_utf16().collect();
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), Some(0), None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut hkey, None).is_ok() {
            let nm: Vec<u16> = "DisplayName\0".encode_utf16().collect();
            let vl: Vec<u16> = "Wiinsland\0".encode_utf16().collect();
            let b = std::slice::from_raw_parts(vl.as_ptr() as *const u8, vl.len() * 2);
            let _ = RegSetValueExW(hkey, PCWSTR(nm.as_ptr()), Some(0), REG_SZ, Some(b));
            let _ = RegCloseKey(hkey);
        }
    }
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        esc(title), esc(body)
    );
    if let Ok(doc) = XmlDocument::new() {
        if doc.LoadXml(&HSTRING::from(xml)).is_ok() {
            if let Ok(t) = ToastNotification::CreateToastNotification(&doc) {
                if let Ok(n) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)) {
                    let _ = n.Show(&t);
                }
            }
        }
    }
}
