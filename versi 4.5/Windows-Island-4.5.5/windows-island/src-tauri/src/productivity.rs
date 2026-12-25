//! Fitur produktivitas: Pomodoro Timer, Stopwatch, Kalender & Pengingat Jadwal
//! (dengan impor `.ics` dan notifikasi Windows Toast opsional).

use crate::{model::data_dir, status_watch::StatusPopup};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
            Self::LongBreak => "Istirahat Panjang",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "focus" | "fokus" => Some(Self::Focus),
            "short_break" | "break" | "istirahat" => Some(Self::ShortBreak),
            "long_break" | "panjang" => Some(Self::LongBreak),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PomodoroView {
    pub phase: &'static str,
    pub phase_label: &'static str,
    pub running: bool,
    pub remaining_secs: u64,
    pub total_secs: u64,
    pub completed_focus: u32,
    pub display: String,
    pub focus_mins: u32,
    pub break_mins: u32,
    pub long_break_mins: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StopwatchView {
    pub running: bool,
    pub elapsed_ms: u64,
    pub display: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    /// Format `YYYY-MM-DD`.
    pub date: String,
    /// Format `HH:MM`.
    pub time: String,
    pub remind_mins_before: u32,
    #[serde(default)]
    pub reminded: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CalendarEventView {
    pub id: String,
    pub title: String,
    pub date: String,
    pub time: String,
    pub remind_mins_before: u32,
    pub minutes_until: Option<i64>,
    pub soon: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProductivityView {
    pub pomodoro: PomodoroView,
    pub stopwatch: StopwatchView,
    pub events: Vec<CalendarEventView>,
    pub next_event: Option<CalendarEventView>,
    /// Label ringkas untuk mode Idle/Kecil jika salah satu timer aktif.
    pub compact_timer_kind: Option<&'static str>,
    pub compact_timer_text: Option<String>,
}

pub fn format_mm_ss(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Mengurai jadwal lokal `YYYY-MM-DD` dan `HH:MM` ke detik epoch (aproksimasi sipil kalender Gregorian)
/// untuk dibandingkan terhadap waktu lokal saat ini.
pub fn civil_minutes(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    let days = days_from_civil(year, month, day);
    days * 1440 + i64::from(hour) * 60 + i64::from(minute)
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn parse_event_minutes(date: &str, time: &str) -> Option<i64> {
    let mut d = date.trim().split('-');
    let y: i32 = d.next()?.parse().ok()?;
    let m: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let mut t = time.trim().split(':');
    let h: u32 = t.next()?.parse().ok()?;
    let min: u32 = t.next()?.parse().ok()?;
    if h > 23 || min > 59 {
        return None;
    }
    Some(civil_minutes(y, m, day, h, min))
}

/// Mengurai file `.ics` sederhana (`BEGIN:VEVENT` .. `SUMMARY` .. `DTSTART`).
pub fn parse_ics(content: &str) -> Vec<CalendarEvent> {
    let mut events = Vec::new();
    let mut in_event = false;
    let mut summary = String::new();
    let mut date = String::new();
    let mut time = String::new();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            summary.clear();
            date.clear();
            time.clear();
        } else if line.eq_ignore_ascii_case("END:VEVENT") {
            if in_event && !summary.is_empty() && !date.is_empty() {
                if time.is_empty() {
                    time = "09:00".into();
                }
                events.push(CalendarEvent {
                    id: format!("ics-{stamp}-{}", events.len() + 1),
                    title: summary.chars().take(120).collect(),
                    date: date.clone(),
                    time: time.clone(),
                    remind_mins_before: 10,
                    reminded: false,
                });
            }
            in_event = false;
        } else if in_event {
            if let Some(val) = line.strip_prefix("SUMMARY:") {
                summary = val.replace("\\,", ",").replace("\\n", " ").trim().to_string();
            } else if let Some((key, val)) = line.split_once(':') {
                if key == "DTSTART" || key.starts_with("DTSTART;") {
                    let v = val.trim();
                    if v.len() >= 8 && v.as_bytes()[..8].iter().all(u8::is_ascii_digit) {
                        date = format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8]);
                        if v.len() >= 13 && v.as_bytes()[8] == b'T' {
                            time = format!("{}:{}", &v[9..11], &v[11..13]);
                        }
                    }
                }
            }
        }
    }
    events
}

pub struct Engine {
    focus_mins: u32,
    break_mins: u32,
    long_break_mins: u32,
    phase: PomodoroPhase,
    pomo_running: bool,
    pomo_remaining_ms: u64,
    pomo_last_tick: Option<Instant>,
    completed_focus: u32,

    sw_running: bool,
    sw_accum_ms: u64,
    sw_last_tick: Option<Instant>,

    events: Vec<CalendarEvent>,
    seq: u64,
}

impl Engine {
    pub fn new(focus_mins: u32, break_mins: u32, long_break_mins: u32, events: Vec<CalendarEvent>) -> Self {
        let focus = focus_mins.clamp(1, 180);
        let brk = break_mins.clamp(1, 60);
        let long = long_break_mins.clamp(1, 90);
        Self {
            focus_mins: focus,
            break_mins: brk,
            long_break_mins: long,
            phase: PomodoroPhase::Focus,
            pomo_running: false,
            pomo_remaining_ms: u64::from(focus) * 60_000,
            pomo_last_tick: None,
            completed_focus: 0,
            sw_running: false,
            sw_accum_ms: 0,
            sw_last_tick: None,
            events,
            seq: 1,
        }
    }

    fn phase_total_ms(&self, phase: PomodoroPhase) -> u64 {
        let mins = match phase {
            PomodoroPhase::Focus => self.focus_mins,
            PomodoroPhase::ShortBreak => self.break_mins,
            PomodoroPhase::LongBreak => self.long_break_mins,
        };
        u64::from(mins) * 60_000
    }

    /// Mengembalikan notifikasi bila sesi Pomodoro selesai atau pengingat jadwal terpicu.
    pub fn tick(&mut self, now_local_mins: i64) -> Vec<StatusPopup> {
        let mut popups = Vec::new();
        let now = Instant::now();

        if self.pomo_running {
            if let Some(last) = self.pomo_last_tick {
                let dt = now.duration_since(last).as_millis() as u64;
                self.pomo_last_tick = Some(now);
                if dt >= self.pomo_remaining_ms {
                    let finished = self.phase;
                    self.pomo_running = false;
                    self.pomo_last_tick = None;
                    if finished == PomodoroPhase::Focus {
                        self.completed_focus = self.completed_focus.saturating_add(1);
                        self.phase = if self.completed_focus % 4 == 0 {
                            PomodoroPhase::LongBreak
                        } else {
                            PomodoroPhase::ShortBreak
                        };
                    } else {
                        self.phase = PomodoroPhase::Focus;
                    }
                    self.pomo_remaining_ms = self.phase_total_ms(self.phase);
                    popups.push(StatusPopup {
                        kind: "pomodoro",
                        label: format!("{} selesai", finished.label()),
                        state_text: format!("Lanjut: {}", self.phase.label()),
                        active: true,
                    });
                } else {
                    self.pomo_remaining_ms -= dt;
                }
            } else {
                self.pomo_last_tick = Some(now);
            }
        }

        if self.sw_running {
            if let Some(last) = self.sw_last_tick {
                self.sw_accum_ms = self.sw_accum_ms.saturating_add(now.duration_since(last).as_millis() as u64);
            }
            self.sw_last_tick = Some(now);
        }

        let mut dirty_events = false;
        for ev in &mut self.events {
            if ev.reminded {
                continue;
            }
            let Some(ev_mins) = parse_event_minutes(&ev.date, &ev.time) else {
                continue;
            };
            let diff = ev_mins - now_local_mins;
            if diff >= 0 && diff <= i64::from(ev.remind_mins_before) {
                ev.reminded = true;
                dirty_events = true;
                let when = if diff == 0 {
                    "Sekarang".to_string()
                } else {
                    format!("{diff} mnt lagi")
                };
                popups.push(StatusPopup {
                    kind: "reminder",
                    label: ev.title.clone(),
                    state_text: when,
                    active: true,
                });
            }
        }
        if dirty_events {
            save_events(&self.events);
        }

        popups
    }

    pub fn has_active_timer(&self) -> bool {
        let pomo_started = self.pomo_running || self.pomo_remaining_ms != self.phase_total_ms(self.phase);
        let sw_started = self.sw_running || self.sw_accum_ms > 0;
        pomo_started || sw_started
    }

    pub fn is_ticking(&self) -> bool {
        self.pomo_running || self.sw_running
    }

    pub fn snapshot(&self, now_local_mins: i64) -> ProductivityView {
        let pomo_secs = self.pomo_remaining_ms.div_ceil(1000);
        let total_secs = self.phase_total_ms(self.phase) / 1000;
        let pomo_display = format_mm_ss(pomo_secs);
        let sw_secs = self.sw_accum_ms / 1000;
        let sw_display = format_mm_ss(sw_secs);

        let mut views: Vec<CalendarEventView> = self
            .events
            .iter()
            .map(|ev| {
                let minutes_until = parse_event_minutes(&ev.date, &ev.time).map(|m| m - now_local_mins);
                let soon = minutes_until.is_some_and(|d| d >= 0 && d <= i64::from(ev.remind_mins_before.max(15)));
                CalendarEventView {
                    id: ev.id.clone(),
                    title: ev.title.clone(),
                    date: ev.date.clone(),
                    time: ev.time.clone(),
                    remind_mins_before: ev.remind_mins_before,
                    minutes_until,
                    soon,
                }
            })
            .collect();
        views.sort_by_key(|v| (v.date.clone(), v.time.clone()));

        let next_event = views
            .iter()
            .filter(|v| v.minutes_until.is_some_and(|d| d >= -5))
            .min_by_key(|v| v.minutes_until.unwrap_or(i64::MAX))
            .cloned();

        let pomo_started = self.pomo_running || self.pomo_remaining_ms != self.phase_total_ms(self.phase);
        let sw_started = self.sw_running || self.sw_accum_ms > 0;
        let (compact_timer_kind, compact_timer_text) = if self.pomo_running {
            (Some("pomodoro"), Some(pomo_display.clone()))
        } else if self.sw_running {
            (Some("stopwatch"), Some(sw_display.clone()))
        } else if pomo_started {
            (Some("pomodoro"), Some(pomo_display.clone()))
        } else if sw_started {
            (Some("stopwatch"), Some(sw_display.clone()))
        } else {
            (None, None)
        };

        ProductivityView {
            pomodoro: PomodoroView {
                phase: match self.phase {
                    PomodoroPhase::Focus => "focus",
                    PomodoroPhase::ShortBreak => "short_break",
                    PomodoroPhase::LongBreak => "long_break",
                },
                phase_label: self.phase.label(),
                running: self.pomo_running,
                remaining_secs: pomo_secs,
                total_secs,
                completed_focus: self.completed_focus,
                display: pomo_display,
                focus_mins: self.focus_mins,
                break_mins: self.break_mins,
                long_break_mins: self.long_break_mins,
            },
            stopwatch: StopwatchView {
                running: self.sw_running,
                elapsed_ms: self.sw_accum_ms,
                display: sw_display,
            },
            events: views,
            next_event,
            compact_timer_kind,
            compact_timer_text,
        }
    }

    pub fn pomo_action(&mut self, action: &str, phase: Option<&str>) {
        match action {
            "start" | "resume" => {
                if !self.pomo_running {
                    self.pomo_running = true;
                    self.pomo_last_tick = Some(Instant::now());
                }
            }
            "pause" => {
                let _ = self.tick(current_local_minutes());
                self.pomo_running = false;
                self.pomo_last_tick = None;
            }
            "reset" => {
                self.pomo_running = false;
                self.pomo_last_tick = None;
                self.pomo_remaining_ms = self.phase_total_ms(self.phase);
            }
            "phase" => {
                if let Some(p) = phase.and_then(PomodoroPhase::from_str) {
                    self.phase = p;
                    self.pomo_running = false;
                    self.pomo_last_tick = None;
                    self.pomo_remaining_ms = self.phase_total_ms(p);
                }
            }
            _ => {}
        }
    }

    pub fn set_durations(&mut self, focus: u32, brk: u32, long: u32) {
        self.focus_mins = focus.clamp(1, 180);
        self.break_mins = brk.clamp(1, 60);
        self.long_break_mins = long.clamp(1, 90);
        if !self.pomo_running {
            self.pomo_remaining_ms = self.phase_total_ms(self.phase);
        }
    }

    pub fn stopwatch_action(&mut self, action: &str) {
        match action {
            "start" | "resume" => {
                if !self.sw_running {
                    self.sw_running = true;
                    self.sw_last_tick = Some(Instant::now());
                }
            }
            "pause" => {
                let _ = self.tick(current_local_minutes());
                self.sw_running = false;
                self.sw_last_tick = None;
            }
            "reset" => {
                self.sw_running = false;
                self.sw_last_tick = None;
                self.sw_accum_ms = 0;
            }
            _ => {}
        }
    }

    pub fn add_event(&mut self, title: String, date: String, time: String, remind_mins: u32) -> Result<(), String> {
        let title = title.trim().chars().take(120).collect::<String>();
        if title.is_empty() {
            return Err("Judul jadwal wajib diisi".into());
        }
        if parse_event_minutes(&date, &time).is_none() {
            return Err("Format tanggal/jam tidak valid (YYYY-MM-DD, HH:MM)".into());
        }
        self.seq = self.seq.saturating_add(1);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.events.push(CalendarEvent {
            id: format!("ev-{stamp}-{}", self.seq),
            title,
            date: date.trim().to_string(),
            time: time.trim().to_string(),
            remind_mins_before: remind_mins.clamp(0, 1440),
            reminded: false,
        });
        save_events(&self.events);
        Ok(())
    }

    pub fn delete_event(&mut self, id: &str) {
        self.events.retain(|e| e.id != id);
        save_events(&self.events);
    }

    pub fn import_ics_text(&mut self, content: &str) -> usize {
        let parsed = parse_ics(content);
        let mut added = 0;
        for ev in parsed {
            if self
                .events
                .iter()
                .any(|e| e.title == ev.title && e.date == ev.date && e.time == ev.time)
            {
                continue;
            }
            self.events.push(ev);
            added += 1;
        }
        if added > 0 {
            save_events(&self.events);
        }
        added
    }
}

fn calendar_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("calendar.json"))
}

fn load_events_from(path: &Path) -> Vec<CalendarEvent> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_events(events: &[CalendarEvent]) {
    let Some(path) = calendar_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(events) {
            let _ = std::fs::write(path, json);
        }
    }
}

pub fn current_local_minutes() -> i64 {
    let s = crate::model::read_snapshot();
    civil_minutes(
        i32::from(s.year),
        u32::from(s.month),
        u32::from(s.day),
        u32::from(s.hour),
        u32::from(s.minute),
    )
}

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

pub fn init(focus_mins: u32, break_mins: u32, long_break_mins: u32) {
    let events = calendar_path().map_or_else(Vec::new, |p| load_events_from(&p));
    let mut guard = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Engine::new(focus_mins, break_mins, long_break_mins, events));
}

pub fn with_engine<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    let mut guard = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    let engine = guard.get_or_insert_with(|| {
        let events = calendar_path().map_or_else(Vec::new, |p| load_events_from(&p));
        Engine::new(25, 5, 15, events)
    });
    f(engine)
}

pub fn get_view() -> ProductivityView {
    let now = current_local_minutes();
    with_engine(|e| e.snapshot(now))
}

pub fn tick_and_snapshot() -> (ProductivityView, bool, Vec<StatusPopup>) {
    let now = current_local_minutes();
    with_engine(|e| {
        let popups = e.tick(now);
        let active = e.has_active_timer();
        (e.snapshot(now), active, popups)
    })
}

/// Mengirim notifikasi Windows Toast asli (opsional, tidak gagal jika OS menolaknya).
#[cfg(windows)]
pub fn send_windows_toast(title: &str, body: &str) {
    use windows::{
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
        core::HSTRING,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW,
        RegSetValueExW,
    };

    const AUMID: &str = "com.windowsisland.desktop";

    fn escape_xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    // Daftarkan AppUserModelId ringan di HKCU agar Windows menampilkan nama aplikasi.
    unsafe {
        let subkey: Vec<u16> = format!("Software\\Classes\\AppUserModelId\\{AUMID}\0")
            .encode_utf16()
            .collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null_mut(),
            0,
            KEY_SET_VALUE,
            std::ptr::null_mut(),
            &mut hkey,
            std::ptr::null_mut(),
        ) == 0
        {
            let name: Vec<u16> = "DisplayName\0".encode_utf16().collect();
            let val: Vec<u16> = "Windows Island\0".encode_utf16().collect();
            let _ = RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                val.as_ptr() as *const u8,
                (val.len() * 2) as u32,
            );
            let _ = RegCloseKey(hkey);
        }
    }

    let xml_str = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escape_xml(title),
        escape_xml(body)
    );
    let Ok(doc) = XmlDocument::new() else {
        return;
    };
    if doc.LoadXml(&HSTRING::from(xml_str)).is_err() {
        return;
    }
    let Ok(toast) = ToastNotification::CreateToastNotification(&doc) else {
        return;
    };
    if let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))
    {
        let _ = notifier.Show(&toast);
    }
}

#[cfg(not(windows))]
pub fn send_windows_toast(_title: &str, _body: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ics_events() {
        let ics = "\
BEGIN:VCALENDAR
BEGIN:VEVENT
SUMMARY:Meeting Tim\\, Penting
DTSTART:20261226T143000Z
END:VEVENT
BEGIN:VEVENT
SUMMARY:Ulang Tahun
DTSTART;VALUE=DATE:20261230
END:VEVENT
END:VCALENDAR";
        let events = parse_ics(ics);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].title, "Meeting Tim, Penting");
        assert_eq!(events[0].date, "2026-12-26");
        assert_eq!(events[0].time, "14:30");
        assert_eq!(events[1].date, "2026-12-30");
        assert_eq!(events[1].time, "09:00");
    }

    #[test]
    fn computes_event_minutes_and_reminder_trigger() {
        let now = civil_minutes(2026, 12, 25, 16, 40);
        let ev_time = parse_event_minutes("2026-12-25", "16:45").unwrap();
        assert_eq!(ev_time - now, 5);

        let mut engine = Engine::new(
            25,
            5,
            15,
            vec![CalendarEvent {
                id: "1".into(),
                title: "Standup".into(),
                date: "2026-12-25".into(),
                time: "16:45".into(),
                remind_mins_before: 10,
                reminded: false,
            }],
        );
        let popups = engine.tick(now);
        assert_eq!(popups.len(), 1);
        assert_eq!(popups[0].kind, "reminder");
        // Tidak memicu ulang setelah diingatkan.
        assert!(engine.tick(now).is_empty());
    }

    #[test]
    fn pomodoro_and_stopwatch_controls_work() {
        let mut engine = Engine::new(25, 5, 15, Vec::new());
        assert!(!engine.has_active_timer());
        engine.pomo_action("start", None);
        assert!(engine.is_ticking());
        engine.pomo_action("pause", None);
        assert!(!engine.is_ticking());
        engine.pomo_action("phase", Some("short_break"));
        assert_eq!(engine.snapshot(0).pomodoro.display, "05:00");
        engine.pomo_action("reset", None);

        engine.stopwatch_action("start");
        assert!(engine.has_active_timer());
        engine.stopwatch_action("reset");
        assert!(!engine.has_active_timer());
    }
}
