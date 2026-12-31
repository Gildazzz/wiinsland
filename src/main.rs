// Build rilis berjalan tanpa jendela konsol.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod animation;
mod audio;
mod autostart;
mod bluetooth;
mod clipboard;
mod display;
mod extras;
mod file_tray;
mod fullscreen;
mod lyrics;
mod media_session;
mod music;
mod power;
mod privacy;
mod productivity;
mod renderer;
mod settings;
mod state;
mod status_watch;
mod sysmon;
mod transfers;
mod window;

use animation::{IslandSprings, windows_prefers_reduced_motion};
use audio::AudioInfo;
use autostart::AutostartStatus;
use bluetooth::{BtDeviceInfo, BtTracker};
use clipboard::ClipboardItem;
use display::DisplayInfo;
use extras::{NotesStore, WeatherInfo, fetch_weather, geocode_city, load_cached_weather};
use file_tray::TrayItem;
use lyrics::LyricsService;
use media_session::MediaAction;
use music::{LrcLine, Track, lyric_at_time};
use power::{Snapshot, format_clock};
use privacy::PrivacyStatus;
use productivity::{Engine as ProdEngine, PomodoroPhase};
use renderer::{FrameData, Renderer};
use settings::{ClockMode, IdleSize, Settings};
use state::{
    HitId, HitRegion, IslandMode, SHADOW_PAD_X, Tab, TextFieldTarget, TimerSub, UtilSub,
    mode_after_closing_large, target_capsule,
};
use status_watch::Popup;
use sysmon::SysStats;
use transfers::TransferMonitor;

use std::{
    cell::RefCell,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetMessageW,
                GetWindowLongPtrW, KillTimer, LoadCursorW, LoadImageW, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, SetTimer, SetWindowLongPtrW, TranslateMessage,
                WM_APP, WM_CHAR, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_KEYDOWN,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_TIMER, WNDCLASSW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
                IDC_ARROW,
            },
        },
    },
    core::PCWSTR,
};

const WM_APP_EVENT: u32 = WM_APP + 10;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_ANIM: usize = 1;
const TIMER_SECOND: usize = 2;
const TIMER_FAST: usize = 3;
const TIMER_LEAVE: usize = 4;
const TIMER_TOAST: usize = 5;
const TIMER_NOTICE: usize = 6;
const TIMER_WEATHER: usize = 7;

enum AppEvent {
    Track(Option<Track>),
    Thumb(Option<Vec<u8>>),
    Lyrics(String, Vec<LrcLine>),
    Popup(Popup),
    Clipboard(Vec<ClipboardItem>),
    Weather(Option<WeatherInfo>, Option<(String, f64, f64)>),
    SysStats(SysStats),
    BtUpdate(Vec<BtDeviceInfo>, Vec<Popup>),
}

enum DragSlider {
    None,
    Seek,
    Volume,
    Brightness,
}

struct App {
    hwnd: HWND,
    surface: window::LayeredSurface,
    renderer: Renderer,
    springs: IslandSprings,
    rx: mpsc::Receiver<AppEvent>,
    tx: mpsc::Sender<AppEvent>,
    lyrics_svc: Arc<LyricsService>,

    settings: Settings,
    autostart: AutostartStatus,
    dwm_enabled: bool,
    reduced_motion: bool,

    mode: IslandMode,
    fullscreen_active: bool,
    window_hidden: bool,
    tab: Tab,
    util_sub: UtilSub,
    timer_sub: TimerSub,
    settings_open: bool,
    drag_hover: bool,

    toast: Option<Popup>,
    inline_notice: Option<(String, bool)>,
    hover_hit: Option<HitId>,
    hits: Vec<HitRegion>,
    cursor_inside: bool,
    tracking_leave: bool,

    clock: Snapshot,
    music: Option<Track>,
    lyric_key: Option<String>,
    lyric_lines: Vec<LrcLine>,
    lyric: Option<String>,
    lyric_flip: bool,
    lyric_flip_secs: u32,
    audio: AudioInfo,
    privacy: PrivacyStatus,
    display: DisplayInfo,
    bt_devices: Vec<BtDeviceInfo>,
    transfers: TransferMonitor,
    sysmon: SysStats,
    clipboard: Vec<ClipboardItem>,
    tray: Vec<TrayItem>,
    prod: ProdEngine,
    notes: NotesStore,
    weather: Option<WeatherInfo>,

    active_input: TextFieldTarget,
    input_buffer: String,
    active_slider: DragSlider,
    armed_tray_drag: Option<(usize, i32, i32)>,

    anim_running: bool,
    anim_start: Instant,
    last_frame: Instant,
    last_slow_tick: Instant,
    second_counter: u32,
}

impl App {
    fn new(hwnd: HWND, settings: Settings, launched_via_autostart: bool) -> windows::core::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let ltx = tx.clone();
        let lyrics_svc = Arc::new(LyricsService::start(move |k, lines| {
            let _ = ltx.send(AppEvent::Lyrics(k, lines));
        }));

        let initial_mode = if launched_via_autostart {
            IslandMode::Idle
        } else {
            match settings.idle_size {
                IdleSize::Small => IslandMode::Idle,
                IdleSize::Medium => IslandMode::Medium,
            }
        };
        let (iw, ih, ir) = target_capsule(initial_mode, false, false);
        let reduced_motion = windows_prefers_reduced_motion();
        let dwm_enabled = window::dwm_composition_enabled();
        let springs = IslandSprings::new(iw, ih, ir, settings.spring_stiffness, settings.spring_damping);
        let scale = window::dpi_scale(hwnd);
        let mon = window::primary_monitor_rect();
        let (_, _, ww, wh) = window::capsule_window_bounds(mon, scale, iw, ih);
        let surface = window::LayeredSurface::create(ww, wh).expect("Gagal membuat DIB surface");
        let renderer = Renderer::new()?;

        let prod = ProdEngine::load(
            settings.pomodoro_focus_mins,
            settings.pomodoro_break_mins,
            settings.pomodoro_long_break_mins,
        );

        let now = Instant::now();
        Ok(Self {
            hwnd,
            surface,
            renderer,
            springs,
            rx,
            tx,
            lyrics_svc,
            settings,
            autostart: autostart::get_status(),
            dwm_enabled,
            reduced_motion,
            mode: initial_mode,
            fullscreen_active: false,
            window_hidden: true,
            tab: Tab::Music,
            util_sub: UtilSub::Tray,
            timer_sub: TimerSub::Pomodoro,
            settings_open: false,
            drag_hover: false,
            toast: None,
            inline_notice: None,
            hover_hit: None,
            hits: Vec::new(),
            cursor_inside: false,
            tracking_leave: false,
            clock: power::read_snapshot(),
            music: None,
            lyric_key: None,
            lyric_lines: Vec::new(),
            lyric: None,
            lyric_flip: false,
            lyric_flip_secs: 0,
            audio: audio::read_audio(),
            privacy: privacy::read_status(),
            display: display::read_info(),
            bt_devices: Vec::new(),
            transfers: TransferMonitor::new(),
            sysmon: SysStats::default(),
            clipboard: clipboard::list(),
            tray: file_tray::list(),
            prod,
            notes: NotesStore::load(),
            weather: load_cached_weather().map(|mut w| { w.offline = true; w }),
            active_input: TextFieldTarget::None,
            input_buffer: String::new(),
            active_slider: DragSlider::None,
            armed_tray_drag: None,
            anim_running: false,
            anim_start: now,
            last_frame: now,
            last_slow_tick: now,
            second_counter: 0,
        })
    }

    fn start_background_services(&self) {
        let hwnd_raw = self.hwnd.0 as isize;
        let notify = move || unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_APP_EVENT, WPARAM(0), LPARAM(0));
        };

        let tx_m = self.tx.clone();
        let n_m = notify.clone();
        let tx_th = self.tx.clone();
        let n_th = notify.clone();
        media_session::start(
            move |t| { let _ = tx_m.send(AppEvent::Track(t)); n_m(); },
            move |b| { let _ = tx_th.send(AppEvent::Thumb(b)); n_th(); },
        );

        let tx_p = self.tx.clone();
        let n_p = notify.clone();
        status_watch::start(move |pop| { let _ = tx_p.send(AppEvent::Popup(pop)); n_p(); });

        let tx_c = self.tx.clone();
        let n_c = notify.clone();
        clipboard::start(self.settings.clipboard_enabled, move |items| {
            let _ = tx_c.send(AppEvent::Clipboard(items));
            n_c();
        });

        // Bluetooth battery watcher (setiap 12 detik, hemat daya).
        let tx_bt = self.tx.clone();
        let n_bt = notify.clone();
        let _ = thread::Builder::new().name("bt-watcher".into()).spawn(move || {
            let mut tracker = BtTracker::new();
            loop {
                let devs = bluetooth::poll_devices();
                let notes = tracker.update(devs);
                let popups: Vec<Popup> = notes
                    .into_iter()
                    .map(|n| Popup {
                        kind: "bluetooth",
                        label: n.label,
                        state_text: n.state_text,
                        active: n.active,
                        warn: n.low_battery,
                    })
                    .collect();
                let _ = tx_bt.send(AppEvent::BtUpdate(tracker.connected_devices(), popups));
                n_bt();
                thread::sleep(Duration::from_secs(12));
            }
        });

        // Pembaruan awal cuaca jika diaktifkan.
        if self.settings.show_weather {
            self.trigger_weather_refresh(None);
        }

        unsafe {
            SetTimer(Some(self.hwnd), TIMER_SECOND, 1000, None);
            SetTimer(Some(self.hwnd), TIMER_FAST, 120, None);
            SetTimer(Some(self.hwnd), TIMER_WEATHER, 30 * 60 * 1000, None);
        }
    }

    fn trigger_weather_refresh(&self, new_city: Option<String>) {
        let tx = self.tx.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        let city = new_city.unwrap_or_else(|| self.settings.weather_city.clone());
        let lat = self.settings.weather_lat;
        let lon = self.settings.weather_lon;
        let now_lbl = format_clock(self.clock.hour, self.clock.minute, self.settings.clock_mode);
        let _ = thread::Builder::new().name("weather-fetch".into()).spawn(move || {
            let (resolved_city, rlat, rlon, changed_geo) = if let (Some(la), Some(lo), true) = (lat, lon, city.trim().is_empty()) {
                (city, la, lo, None)
            } else {
                match geocode_city(&city) {
                    Some((name, la, lo)) => (name.clone(), la, lo, Some((name, la, lo))),
                    None => match (lat, lon) {
                        (Some(la), Some(lo)) => (city, la, lo, None),
                        _ => {
                            let _ = tx.send(AppEvent::Weather(None, None));
                            unsafe { let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_APP_EVENT, WPARAM(0), LPARAM(0)); }
                            return;
                        }
                    },
                }
            };
            let info = fetch_weather(&resolved_city, rlat, rlon, &now_lbl);
            let _ = tx.send(AppEvent::Weather(info, changed_geo));
            unsafe { let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_APP_EVENT, WPARAM(0), LPARAM(0)); }
        });
    }

    fn current_accent(&self) -> [u8; 3] {
        if self.settings.dynamic_theme && self.music.is_some() {
            self.renderer.thumb_accent
        } else {
            [110, 178, 255]
        }
    }

    fn idle_has_badge(&self) -> bool {
        self.prod.compact_timer_text().is_some() || !self.transfers.active.is_empty()
    }

    fn update_spring_target(&mut self) {
        self.reduced_motion = windows_prefers_reduced_motion();
        let (tw, th, tr) = target_capsule(self.mode, self.toast.is_some(), self.idle_has_badge());
        self.springs.set_params(self.settings.spring_stiffness, self.settings.spring_damping);
        self.springs.set_capsule(tw, th, tr, self.reduced_motion);
        self.ensure_anim_timer();
    }

    fn set_mode(&mut self, next: IslandMode) {
        if next != IslandMode::Large {
            self.settings_open = false;
            self.end_text_input(false);
        }
        if self.mode == next {
            self.update_spring_target();
            return;
        }
        self.mode = next;
        unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_LEAVE); }
        if next == IslandMode::Large {
            self.audio = audio::read_audio();
            self.display = display::read_info();
            self.privacy = privacy::read_status();
            self.autostart = autostart::get_status();
        }
        self.update_spring_target();
        self.draw_now();
    }

    /// Satu sumber kebenaran visibilitas jendela: bila `auto_hide_fullscreen == false`,
    /// `fullscreen_active` TIDAK PERNAH bisa menyembunyikan Wiinsland!
    fn sync_visibility(&mut self) {
        let should_hide = self.settings.auto_hide_fullscreen && self.fullscreen_active;
        if should_hide != self.window_hidden {
            self.window_hidden = should_hide;
            window::set_visible(self.hwnd, !should_hide);
            if !should_hide {
                self.draw_now();
            }
        }
    }

    fn ensure_anim_timer(&mut self) {
        let needs_continuous = self.springs.is_active()
            || self.music.as_ref().is_some_and(|m| m.playing)
            || !self.transfers.active.is_empty();
        if needs_continuous && !self.anim_running {
            self.anim_running = true;
            self.last_frame = Instant::now();
            unsafe { SetTimer(Some(self.hwnd), TIMER_ANIM, 16, None); }
        } else if !needs_continuous && self.anim_running {
            self.anim_running = false;
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_ANIM); }
        }
    }

    fn show_toast(&mut self, popup: Popup) {
        if self.mode == IslandMode::Large {
            self.show_notice(format!("{} \u{00b7} {}", popup.label, popup.state_text), popup.warn);
            return;
        }
        self.toast = Some(popup);
        self.update_spring_target();
        self.draw_now();
        unsafe { SetTimer(Some(self.hwnd), TIMER_TOAST, 2500, None); }
    }

    fn show_notice(&mut self, text: impl Into<String>, err: bool) {
        self.inline_notice = Some((text.into(), err));
        unsafe { SetTimer(Some(self.hwnd), TIMER_NOTICE, 2300, None); }
        self.draw_now();
    }

    fn begin_text_input(&mut self, target: TextFieldTarget, initial: String) {
        self.active_input = target;
        self.input_buffer = initial;
        window::set_focusable(self.hwnd, true);
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.hwnd));
        }
        self.draw_now();
    }

    fn end_text_input(&mut self, commit: bool) {
        if self.active_input == TextFieldTarget::None {
            return;
        }
        let target = self.active_input;
        let text = self.input_buffer.trim().to_string();
        self.active_input = TextFieldTarget::None;
        self.input_buffer.clear();
        window::set_focusable(self.hwnd, false);

        if commit && !text.is_empty() {
            match target {
                TextFieldTarget::QuickNote(Some(id)) => {
                    self.notes.update(id, &text);
                    self.show_notice("Catatan diperbarui", false);
                }
                TextFieldTarget::QuickNote(None) => {
                    self.notes.add(&text);
                    self.show_notice("Catatan disimpan", false);
                }
                TextFieldTarget::WeatherCity => {
                    self.settings.weather_city = text.clone();
                    settings::save_settings(&self.settings);
                    self.trigger_weather_refresh(Some(text));
                    self.show_notice("Memperbarui cuaca…", false);
                }
                TextFieldTarget::CalTitle => {
                    let next_hour = (self.clock.hour + 1) % 24;
                    let date = self.clock.iso_date();
                    let time = format!("{next_hour:02}:{:02}", self.clock.minute);
                    if self.prod.add_event(&text, &date, &time, 10) {
                        self.show_notice(format!("Jadwal {time} ditambahkan"), false);
                    }
                }
                TextFieldTarget::None => {}
            }
        }
        self.draw_now();
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::Track(track) => {
                    let prev_key = self.lyric_key.clone();
                    self.music = track.clone();
                    match track {
                        Some(ref t) => {
                            let key = format!("{}||{}", t.artist.to_lowercase(), t.title.to_lowercase());
                            if prev_key.as_deref() != Some(key.as_str()) {
                                self.lyric_key = Some(key.clone());
                                self.lyric_lines.clear();
                                self.lyric = None;
                                if self.settings.show_lyrics {
                                    if let Some(c) = self.lyrics_svc.lookup_cached(&key) {
                                        self.lyric_lines = c;
                                    } else {
                                        self.lyrics_svc.request(key, t.artist.clone(), t.title.clone(), t.duration_secs);
                                    }
                                }
                            }
                            self.lyric = if self.settings.show_lyrics {
                                lyric_at_time(&self.lyric_lines, t.position_secs.unwrap_or(0))
                            } else { None };
                        }
                        None => {
                            self.lyric_key = None;
                            self.lyric_lines.clear();
                            self.lyric = None;
                        }
                    }
                    self.ensure_anim_timer();
                }
                AppEvent::Thumb(bytes) => {
                    self.renderer.set_thumbnail(bytes);
                }
                AppEvent::Lyrics(key, lines) => {
                    if self.lyric_key.as_deref() == Some(key.as_str()) {
                        self.lyric_lines = lines;
                        if let Some(ref t) = self.music {
                            self.lyric = if self.settings.show_lyrics {
                                lyric_at_time(&self.lyric_lines, t.position_secs.unwrap_or(0))
                            } else { None };
                        }
                    }
                }
                AppEvent::Popup(p) => {
                    self.show_toast(p);
                }
                AppEvent::Clipboard(items) => {
                    self.clipboard = items;
                }
                AppEvent::Weather(info, geo) => {
                    if let Some((city, la, lo)) = geo {
                        self.settings.weather_city = city;
                        self.settings.weather_lat = Some(la);
                        self.settings.weather_lon = Some(lo);
                        settings::save_settings(&self.settings);
                    }
                    if let Some(w) = info {
                        self.weather = Some(w);
                    } else if let Some(ref mut cached) = self.weather {
                        cached.offline = true;
                    }
                }
                AppEvent::SysStats(st) => {
                    self.sysmon = st;
                }
                AppEvent::BtUpdate(devs, popups) => {
                    self.bt_devices = devs;
                    for p in popups {
                        self.show_toast(p);
                    }
                }
            }
        }
        self.draw_now();
    }

    fn on_second_tick(&mut self) {
        self.second_counter = self.second_counter.wrapping_add(1);
        let prev_privacy = self.privacy;
        let prev_tone = self.clock.power.tone();
        self.clock = power::read_snapshot();
        self.privacy = privacy::read_status();

        let now_mins = productivity::current_local_minutes();
        let prod_popups = self.prod.tick(now_mins);
        for p in prod_popups {
            let title = p.label.clone();
            let body = p.state_text.clone();
            self.show_toast(p);
            thread::spawn(move || productivity::send_windows_toast(&title, &body));
        }

        if self.transfers.poll() {
            self.update_spring_target();
        }

        // Pergantian lirik 1 baris vs judul lagu tiap 4 detik.
        if self.music.as_ref().is_some_and(|m| m.playing) && self.lyric.is_some() && self.settings.show_lyrics {
            self.lyric_flip_secs += 1;
            if self.lyric_flip_secs >= 4 {
                self.lyric_flip_secs = 0;
                self.lyric_flip = !self.lyric_flip;
            }
        } else {
            self.lyric_flip = false;
            self.lyric_flip_secs = 0;
        }

        // Pemeriksaan fullscreen HANYA memengaruhi visibilitas jika `auto_hide_fullscreen == true`!
        if self.settings.auto_hide_fullscreen {
            let fs = fullscreen::is_foreground_fullscreen(self.hwnd);
            if fs != self.fullscreen_active {
                self.fullscreen_active = fs;
                self.sync_visibility();
            }
        } else if self.fullscreen_active || self.window_hidden {
            self.fullscreen_active = false;
            self.sync_visibility();
        }

        // Monitor sistem & audio hanya dipolling saat kartu Besar terbuka (hemat CPU!).
        if self.mode == IslandMode::Large && !self.window_hidden {
            self.audio = audio::read_audio();
            self.display = display::read_info();
            if self.tab == Tab::System && self.last_slow_tick.elapsed() >= Duration::from_millis(1200) {
                self.last_slow_tick = Instant::now();
                let tx = self.tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                thread::spawn(move || {
                    let st = sysmon::sample();
                    let _ = tx.send(AppEvent::SysStats(st));
                    unsafe { let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_APP_EVENT, WPARAM(0), LPARAM(0)); }
                });
            }
        }

        self.ensure_anim_timer();
        let idle_changed = self.privacy != prev_privacy
            || self.clock.power.tone() != prev_tone
            || self.music.is_some()
            || !self.transfers.active.is_empty()
            || self.prod.compact_timer_text().is_some()
            || self.toast.is_some();
        if !self.window_hidden && (self.mode != IslandMode::Idle || idle_changed) {
            self.draw_now();
        }
    }

    fn on_fast_tick(&mut self) {
        // Fallback jika WM_MOUSELEAVE terlewat saat kursor keluar cepat dari mode Sedang.
        if self.mode == IslandMode::Medium && self.settings.idle_size == IdleSize::Small && self.cursor_inside {
            if let Some((cx, cy)) = window::cursor_pos() {
                let mut rc = windows::Win32::Foundation::RECT::default();
                if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut rc).is_ok() } {
                    let inside = cx >= rc.left - 2 && cx <= rc.right + 2 && cy >= rc.top - 2 && cy <= rc.bottom + 2;
                    if !inside {
                        self.cursor_inside = false;
                        self.hover_hit = None;
                        unsafe { SetTimer(Some(self.hwnd), TIMER_LEAVE, 220, None); }
                    }
                }
            }
        }
        // Cursor tracking untuk dua mata di mode Idle (tanpa polling agresif saat di mode lain).
        if self.mode == IslandMode::Idle && !self.window_hidden && self.music.as_ref().is_none_or(|m| !m.playing) {
            if let Some((cx, cy)) = window::cursor_pos() {
                let mon = window::primary_monitor_rect();
                let center_x = (mon.left + mon.right) / 2;
                let nx = ((cx - center_x) as f32 / 280.0).clamp(-1.0, 1.0);
                let ny = ((cy - mon.top) as f32 / 220.0).clamp(-0.4, 1.0);
                let prev = (self.springs.look_x.target, self.springs.look_y.target);
                if (nx - prev.0).abs() > 0.05 || (ny - prev.1).abs() > 0.05 {
                    self.springs.look_x.set_target(nx, self.reduced_motion);
                    self.springs.look_y.set_target(ny, self.reduced_motion);
                    self.ensure_anim_timer();
                }
            }
            // Bangunkan animasi sebentar saat fase kedip mata.
            let t = self.anim_start.elapsed().as_secs_f32() % 4.6;
            if t > 4.25 && t < 4.58 && !self.window_hidden {
                self.draw_now();
            }
        }
    }

    fn on_anim_tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.springs.step(dt, self.reduced_motion);
        self.draw_now();
        self.ensure_anim_timer();
    }

    fn draw_now(&mut self) {
        if self.window_hidden {
            return;
        }
        let scale = window::dpi_scale(self.hwnd);
        let mon = window::primary_monitor_rect();
        let cap_w = self.springs.width.value.max(40.0);
        let cap_h = self.springs.height.value.max(18.0);
        let cap_r = self.springs.radius.value.max(4.0);
        let (wx, wy, ww, wh) = window::capsule_window_bounds(mon, scale, cap_w, cap_h);
        self.surface.ensure_size(ww, wh);

        let accent = self.current_accent();
        let transfer_done = self.transfers.recent_done.as_ref().map(|(n, f, _)| (n.as_str(), *f));
        let notice = self.inline_notice.as_ref().map(|(s, e)| (s.as_str(), *e));
        let fd = FrameData {
            cap_w,
            cap_h,
            cap_r,
            pad_x: SHADOW_PAD_X,
            scale,
            content_alpha: self.springs.content_fade.value.clamp(0.0, 1.0),
            dwm_enabled: self.dwm_enabled,
            mode: self.mode,
            tab: self.tab,
            util_sub: self.util_sub,
            timer_sub: self.timer_sub,
            settings_open: self.settings_open,
            drag_hover: self.drag_hover,
            toast: self.toast.as_ref(),
            clock: &self.clock,
            settings: &self.settings,
            autostart: &self.autostart,
            music: self.music.as_ref(),
            lyric: self.lyric.as_deref(),
            lyric_flip: self.lyric_flip,
            audio: &self.audio,
            privacy: self.privacy,
            display: self.display,
            bt_devices: &self.bt_devices,
            transfers: &self.transfers.active,
            transfer_done,
            sysmon: &self.sysmon,
            clipboard: &self.clipboard,
            tray: &self.tray,
            prod: &self.prod,
            now_local_mins: productivity::current_local_minutes(),
            notes: &self.notes,
            weather: self.weather.as_ref(),
            active_input: self.active_input,
            input_buffer: &self.input_buffer,
            look_x: self.springs.look_x.value,
            look_y: self.springs.look_y.value,
            anim_time_s: self.anim_start.elapsed().as_secs_f32(),
            inline_notice: notice,
            accent,
            hover_hit: self.hover_hit.as_ref(),
        };
        self.hits = self.renderer.render(self.surface.hdc, ww, wh, &fd);
        self.surface.present(self.hwnd, wx, wy);
    }

    fn hit_test(&self, px_logical: f32, py_logical: f32) -> Option<HitId> {
        for hr in &self.hits {
            if hr.rect.contains(px_logical, py_logical) {
                return Some(hr.id.clone());
            }
        }
        None
    }

    fn apply_slider(&mut self, px_logical: f32) {
        let Some(id) = (match self.active_slider {
            DragSlider::Seek => Some(HitId::SeekBar),
            DragSlider::Volume => Some(HitId::VolBar),
            DragSlider::Brightness => Some(HitId::BrightnessBar),
            DragSlider::None => None,
        }) else { return; };
        let Some(hr) = self.hits.iter().find(|h| h.id == id) else { return; };
        let pct = ((px_logical - hr.rect.x) / hr.rect.w).clamp(0.0, 1.0);
        match self.active_slider {
            DragSlider::Seek => {
                if let Some(ref m) = self.music {
                    if let Some(dur) = m.duration_secs.filter(|&d| d > 0) {
                        let target = (pct * dur as f32).round() as u64;
                        let ticks = m.seek_ticks(target);
                        thread::spawn(move || { let _ = media_session::send_action(MediaAction::SeekTicks(ticks)); });
                    }
                }
            }
            DragSlider::Volume => {
                let p = (pct * 100.0).round() as u8;
                if let Ok(info) = audio::set_volume(p) {
                    self.audio = info;
                    self.draw_now();
                }
            }
            DragSlider::Brightness => {
                let p = (pct * 100.0).round() as u8;
                if display::set_brightness(p) {
                    self.display.brightness = p;
                    self.draw_now();
                }
            }
            DragSlider::None => {}
        }
    }

    fn close_large(&mut self) {
        let med_rect = window::medium_screen_rect(self.hwnd);
        let over_medium = window::cursor_pos().is_some_and(|(cx, cy)| {
            cx >= med_rect.left && cx <= med_rect.right && cy >= med_rect.top && cy <= med_rect.bottom
        });
        let next = mode_after_closing_large(over_medium, self.settings.idle_size == IdleSize::Medium);
        self.set_mode(next);
    }

    fn handle_click(&mut self, px: f32, py: f32, raw_x: i32, raw_y: i32) {
        // Klik pada Idle atau Toast langsung membuka mode Besar.
        if self.mode == IslandMode::Idle {
            self.toast = None;
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_TOAST); }
            self.set_mode(IslandMode::Large);
            return;
        }
        let Some(hit) = self.hit_test(px, py) else {
            return;
        };

        if self.active_input != TextFieldTarget::None
            && !matches!(hit, HitId::QuickNoteInput | HitId::WeatherCityInput | HitId::CalTitleInput)
        {
            self.end_text_input(false);
        }

        match hit {
            HitId::HeaderBar => {
                if self.mode == IslandMode::Large {
                    self.close_large();
                } else {
                    self.set_mode(IslandMode::Large);
                }
            }
            HitId::CapsuleBackground => {
                if self.mode == IslandMode::Large && !self.settings_open {
                    self.close_large();
                }
            }
            HitId::SettingsGear => {
                self.settings_open = !self.settings_open;
                if self.settings_open {
                    self.autostart = autostart::get_status();
                }
                self.draw_now();
            }
            HitId::SettingsClose => {
                self.settings_open = false;
                self.draw_now();
            }
            HitId::Tab(t) => {
                self.tab = t;
                if t == Tab::System {
                    self.sysmon = sysmon::sample();
                }
                self.draw_now();
            }
            HitId::MediaPrev => {
                thread::spawn(|| { let _ = media_session::send_action(MediaAction::Previous); });
            }
            HitId::MediaPlayPause => {
                thread::spawn(|| { let _ = media_session::send_action(MediaAction::TogglePlayPause); });
            }
            HitId::MediaNext => {
                thread::spawn(|| { let _ = media_session::send_action(MediaAction::Next); });
            }
            HitId::SeekBar => {
                self.active_slider = DragSlider::Seek;
                unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd); }
                self.apply_slider(px);
            }
            HitId::VolBar => {
                self.active_slider = DragSlider::Volume;
                unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd); }
                self.apply_slider(px);
            }
            HitId::VolMute => {
                if let Ok(a) = audio::toggle_mute() { self.audio = a; self.draw_now(); }
            }
            HitId::MicMute => {
                match audio::toggle_mic_mute() {
                    Ok(a) => {
                        let txt = if a.mic_muted { "Mikrofon dibisukan" } else { "Mikrofon aktif" };
                        self.audio = a;
                        self.show_notice(txt, false);
                    }
                    Err(e) => self.show_notice(e, true),
                }
            }
            HitId::BrightnessBar => {
                self.active_slider = DragSlider::Brightness;
                unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(self.hwnd); }
                self.apply_slider(px);
            }
            HitId::NightLightToggle => {
                match display::toggle_night_light() {
                    Ok(on) => {
                        self.display.night_light_on = on;
                        self.display.night_light_available = true;
                        self.show_notice(if on { "Night Light ON" } else { "Night Light OFF" }, false);
                    }
                    Err(e) => {
                        self.show_notice(e, true);
                        display::open_night_light_settings();
                    }
                }
            }
            HitId::NightLightOpenSettings => display::open_night_light_settings(),
            HitId::QuickNoteInput => {
                if let Some(n) = self.notes.items.first() {
                    self.begin_text_input(TextFieldTarget::QuickNote(Some(n.id)), n.text.clone());
                } else {
                    self.begin_text_input(TextFieldTarget::QuickNote(None), String::new());
                }
            }
            HitId::QuickNoteAdd => self.begin_text_input(TextFieldTarget::QuickNote(None), String::new()),
            HitId::QuickNoteDelete(id) => {
                self.notes.delete(id);
                self.show_notice("Catatan dihapus", false);
            }
            HitId::WeatherCityInput => self.begin_text_input(TextFieldTarget::WeatherCity, self.settings.weather_city.clone()),
            HitId::WeatherRefresh => {
                self.trigger_weather_refresh(None);
                self.show_notice("Menyegarkan cuaca…", false);
            }
            HitId::UtilSubTray => { self.util_sub = UtilSub::Tray; self.draw_now(); }
            HitId::UtilSubClip => { self.util_sub = UtilSub::Clipboard; self.draw_now(); }
            HitId::TrayClear => { self.tray = file_tray::clear(); self.draw_now(); }
            HitId::TrayItemOpen(i) => if let Some(it) = self.tray.get(i) { file_tray::open_path(&it.path); },
            HitId::TrayItemCopy(i) => if let Some(it) = self.tray.get(i) {
                match file_tray::copy_files(&[it.path.clone()]) {
                    Ok(()) => self.show_notice("Berkas disalin ke clipboard", false),
                    Err(e) => self.show_notice(e, true),
                }
            },
            HitId::TrayItemReveal(i) => if let Some(it) = self.tray.get(i) { file_tray::reveal_path(&it.path); },
            HitId::TrayItemRemove(i) => if let Some(it) = self.tray.get(i) { let p = it.path.clone(); self.tray = file_tray::remove(&p); self.draw_now(); },
            HitId::TrayItemDrag(i) => { self.armed_tray_drag = Some((i, raw_x, raw_y)); }
            HitId::ClipClear => { self.clipboard = clipboard::clear(); self.draw_now(); }
            HitId::ClipCopy(i) => {
                if let Some(it) = self.clipboard.get(i) {
                    if let Ok(list) = clipboard::copy_item(&it.id) {
                        self.clipboard = list;
                        self.show_notice("Teks disalin ulang", false);
                    }
                }
            }
            HitId::ClipDelete(i) => {
                if let Some(it) = self.clipboard.get(i) {
                    self.clipboard = clipboard::delete(&it.id);
                    self.draw_now();
                }
            }
            HitId::TimerSubPomo => { self.timer_sub = TimerSub::Pomodoro; self.draw_now(); }
            HitId::TimerSubSw => { self.timer_sub = TimerSub::Stopwatch; self.draw_now(); }
            HitId::TimerSubCal => { self.timer_sub = TimerSub::Calendar; self.draw_now(); }
            HitId::PomoPhase(c) => {
                let p = match c { 1 => PomodoroPhase::ShortBreak, 2 => PomodoroPhase::LongBreak, _ => PomodoroPhase::Focus };
                self.prod.set_phase(p);
                self.draw_now();
            }
            HitId::PomoToggle => { self.prod.toggle_pomo(); self.update_spring_target(); self.draw_now(); }
            HitId::PomoReset => { self.prod.reset_pomo(); self.update_spring_target(); self.draw_now(); }
            HitId::SwToggle => { self.prod.toggle_sw(); self.update_spring_target(); self.draw_now(); }
            HitId::SwReset => { self.prod.reset_sw(); self.update_spring_target(); self.draw_now(); }
            HitId::CalTitleInput => self.begin_text_input(TextFieldTarget::CalTitle, String::new()),
            HitId::CalAdd => self.begin_text_input(TextFieldTarget::CalTitle, String::new()),
            HitId::CalDelete(i) => {
                if let Some(ev) = self.prod.events.get(i) {
                    let id = ev.id.clone();
                    self.prod.delete_event(&id);
                    self.draw_now();
                }
            }
            HitId::SetClock12 => { self.settings.clock_mode = ClockMode::H12; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetClock24 => { self.settings.clock_mode = ClockMode::H24; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetIdleSmall => { self.settings.idle_size = IdleSize::Small; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetIdleMedium => { self.settings.idle_size = IdleSize::Medium; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetToggleAutoHide => {
                self.settings.auto_hide_fullscreen = !self.settings.auto_hide_fullscreen;
                settings::save_settings(&self.settings);
                if self.settings.auto_hide_fullscreen {
                    self.fullscreen_active = fullscreen::is_foreground_fullscreen(self.hwnd);
                } else {
                    // Segera tampilkan kembali bila sebelumnya tersembunyi karena fullscreen!
                    self.fullscreen_active = false;
                }
                self.sync_visibility();
                self.draw_now();
            }
            HitId::SetToggleTheme => { self.settings.dynamic_theme = !self.settings.dynamic_theme; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetToggleLyrics => { self.settings.show_lyrics = !self.settings.show_lyrics; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetToggleClipboard => {
                self.settings.clipboard_enabled = !self.settings.clipboard_enabled;
                clipboard::set_enabled(self.settings.clipboard_enabled);
                settings::save_settings(&self.settings);
                self.draw_now();
            }
            HitId::SetToggleNotes => { self.settings.show_quick_notes = !self.settings.show_quick_notes; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetToggleSchedule => { self.settings.show_quick_schedule = !self.settings.show_quick_schedule; settings::save_settings(&self.settings); self.draw_now(); }
            HitId::SetToggleWeather => {
                self.settings.show_weather = !self.settings.show_weather;
                settings::save_settings(&self.settings);
                if self.settings.show_weather { self.trigger_weather_refresh(None); }
                self.draw_now();
            }
            HitId::SetToggleAutostart => {
                let desired = !self.autostart.enabled;
                match autostart::set_enabled(desired) {
                    Ok(st) => {
                        self.autostart = st;
                        self.settings.autostart_desired = self.autostart.enabled;
                        settings::save_settings(&self.settings);
                        self.show_notice(if desired { "Autostart aktif" } else { "Autostart nonaktif" }, false);
                    }
                    Err(e) => {
                        self.autostart.error = Some(e.clone());
                        self.show_notice(e, true);
                    }
                }
                self.draw_now();
            }
            HitId::QuitApp => unsafe {
                media_session::stop();
                status_watch::stop();
                clipboard::stop();
                PostQuitMessage(0);
            },
        }
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_EVENT => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.drain_events();
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            APP.with(|cell| {
                let mut binding = cell.borrow_mut();
                let Some(app) = binding.as_mut() else { return; };
                match wparam.0 {
                    TIMER_ANIM => app.on_anim_tick(),
                    TIMER_SECOND => app.on_second_tick(),
                    TIMER_FAST => app.on_fast_tick(),
                    TIMER_LEAVE => unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_LEAVE);
                        if !app.cursor_inside && app.mode == IslandMode::Medium && app.settings.idle_size == IdleSize::Small {
                            app.set_mode(IslandMode::Idle);
                        }
                    },
                    TIMER_TOAST => unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_TOAST);
                        app.toast = None;
                        app.update_spring_target();
                        app.draw_now();
                    },
                    TIMER_NOTICE => unsafe {
                        let _ = KillTimer(Some(hwnd), TIMER_NOTICE);
                        app.inline_notice = None;
                        app.draw_now();
                    },
                    TIMER_WEATHER => {
                        if app.settings.show_weather {
                            app.trigger_weather_refresh(None);
                        }
                    }
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            APP.with(|cell| {
                let mut binding = cell.borrow_mut();
                let Some(app) = binding.as_mut() else { return; };
                let scale = window::dpi_scale(hwnd);
                let px = x as f32 / scale;
                let py = y as f32 / scale;

                if !app.tracking_leave {
                    app.tracking_leave = true;
                    let mut tme = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                        dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut tme); }
                }
                app.cursor_inside = true;
                unsafe { let _ = KillTimer(Some(hwnd), TIMER_LEAVE); }

                if app.mode == IslandMode::Idle && app.toast.is_none() {
                    app.set_mode(IslandMode::Medium);
                    return;
                }
                if !matches!(app.active_slider, DragSlider::None) {
                    app.apply_slider(px);
                    return;
                }
                if let Some((idx, sx, sy)) = app.armed_tray_drag {
                    if ((x - sx).abs() + (y - sy).abs()) >= 8 {
                        app.armed_tray_drag = None;
                        if let Some(it) = app.tray.get(idx) {
                            let _ = file_tray::start_ole_drag(vec![it.path.clone()]);
                        }
                    }
                    return;
                }
                let next_hover = app.hit_test(px, py);
                if next_hover != app.hover_hit {
                    app.hover_hit = next_hover;
                    app.draw_now();
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                let mut binding = cell.borrow_mut();
                let Some(app) = binding.as_mut() else { return; };
                app.tracking_leave = false;
                app.cursor_inside = false;
                app.hover_hit = None;
                app.armed_tray_drag = None;
                if app.mode == IslandMode::Medium && app.settings.idle_size == IdleSize::Small {
                    unsafe { SetTimer(Some(hwnd), TIMER_LEAVE, 260, None); }
                } else {
                    app.draw_now();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let scale = window::dpi_scale(hwnd);
                    app.handle_click(x as f32 / scale, y as f32 / scale, x, y);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if !matches!(app.active_slider, DragSlider::None) {
                        unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture(); }
                    }
                    app.active_slider = DragSlider::None;
                    app.armed_tray_drag = None;
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = wparam.0 as u32;
            APP.with(|cell| {
                let mut binding = cell.borrow_mut();
                let Some(app) = binding.as_mut() else { return; };
                if app.active_input == TextFieldTarget::None { return; }
                match ch {
                    0x0D => app.end_text_input(true),  // Enter
                    0x1B => app.end_text_input(false), // Esc
                    0x08 => { app.input_buffer.pop(); app.draw_now(); } // Backspace
                    c if c >= 0x20 => {
                        if let Some(chr) = char::from_u32(c) {
                            if app.input_buffer.chars().count() < 100 {
                                app.input_buffer.push(chr);
                                app.draw_now();
                            }
                        }
                    }
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if app.active_input != TextFieldTarget::None {
                            app.end_text_input(false);
                        } else if app.mode == IslandMode::Large {
                            app.close_large();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let mut paths = Vec::new();
            unsafe {
                let count = DragQueryFileW(hdrop, u32::MAX, None);
                for i in 0..count {
                    let len = DragQueryFileW(hdrop, i, None);
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    paths.push(String::from_utf16_lossy(&buf[..end]));
                }
                DragFinish(hdrop);
            }
            if !paths.is_empty() {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.tray = file_tray::add_paths(&paths);
                        app.mode = IslandMode::Large;
                        app.tab = Tab::Utilities;
                        app.util_sub = UtilSub::Tray;
                        app.update_spring_target();
                        app.show_notice(format!("{} berkas ditambahkan ke File Tray", paths.len()), false);
                    }
                });
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.draw_now();
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                media_session::stop();
                status_watch::stop();
                clipboard::stop();
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn smoke_test() {
    let settings = settings::load_settings();
    let clock = power::read_snapshot();
    let audio_info = audio::read_audio();
    let priv_info = privacy::read_status();
    let disp = display::read_info();
    let sys = sysmon::sample();
    let auto = autostart::get_status();
    let bt = bluetooth::poll_devices();
    let mut tm = TransferMonitor::new();
    let _ = tm.poll();
    println!("Wiinsland v5.5 Native smoke test OK");
    println!(
        "Jam {} | tanggal {} | baterai {} ({}) | idle {} | auto_hide_fullscreen={}",
        format_clock(clock.hour, clock.minute, settings.clock_mode),
        clock.date(),
        clock.power.percentage(),
        clock.power.description(),
        settings.idle_size.as_str(),
        settings.auto_hide_fullscreen
    );
    println!(
        "Audio: {} | vol {}% | mute {} | mic_avail {} | mic_mute {}",
        audio_info.device_name, audio_info.volume, audio_info.muted, audio_info.mic_available, audio_info.mic_muted
    );
    println!(
        "Privasi: avail={} cam={} mic={}",
        priv_info.available, priv_info.camera_active, priv_info.mic_active
    );
    println!(
        "Display: bright_avail={} ({}%) | night_avail={} on={}",
        disp.brightness_available, disp.brightness, disp.night_light_available, disp.night_light_on
    );
    println!(
        "Sistem: RAM {}% ({:.1}/{:.1} GB) | CPU temp {:?} | GPU {:?} ({:?}°C)",
        sys.ram_percent, sys.ram_used_gb, sys.ram_total_gb, sys.cpu_temp_c, sys.gpu_name, sys.gpu_temp_c
    );
    println!("Bluetooth devices: {} | Downloads aktif: {} | DWM: {}", bt.len(), tm.active.len(), window::dwm_composition_enabled());
    println!("Autostart enabled: {}", auto.enabled);
    match media_session::probe() {
        Ok(n) => println!("SMTC OK ({n} sesi aktif)"),
        Err(e) => println!("SMTC tidak tersedia: {e}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--smoke-test") {
        smoke_test();
        return;
    }

    let Some(guard) = window::acquire_single_instance() else {
        return;
    };

    window::enable_dpi_awareness();
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }

    // MUAT PENGATURAN SECARA SINKRON DI AWAL (sebelum jendela / fullscreen watcher dibuat!).
    let settings = settings::load_settings();
    let launched_via_autostart = args.iter().any(|a| a == autostart::AUTOSTART_ARG);

    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_w: Vec<u16> = window::WINDOW_CLASS.encode_utf16().chain(Some(0)).collect();
        let icon_path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("assets").join("icon.ico")));
        let hicon = icon_path.and_then(|p| {
            let pw: Vec<u16> = p.to_string_lossy().encode_utf16().chain(Some(0)).collect();
            LoadImageW(None, PCWSTR(pw.as_ptr()), windows::Win32::UI::WindowsAndMessaging::IMAGE_ICON, 0, 0, windows::Win32::UI::WindowsAndMessaging::LR_LOADFROMFILE | windows::Win32::UI::WindowsAndMessaging::LR_DEFAULTSIZE).ok()
        });
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: hicon.map(|h| windows::Win32::UI::WindowsAndMessaging::HICON(h.0)).unwrap_or_default(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let title_w: Vec<u16> = "Wiinsland\0".encode_utf16().collect();
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            0,
            0,
            100,
            40,
            None,
            None,
            Some(hinst.into()),
            None,
        ).expect("Gagal membuat jendela Win32 Wiinsland");
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        window::configure_dwm(hwnd);
        DragAcceptFiles(hwnd, true);

        let mut app = App::new(hwnd, settings, launched_via_autostart)
            .expect("Gagal menginisialisasi renderer Direct2D Wiinsland");
        // Evaluasi fullscreen HANYA bila `auto_hide_fullscreen` aktif dan shell Explorer siap.
        app.fullscreen_active = app.settings.auto_hide_fullscreen
            && fullscreen::is_foreground_fullscreen(hwnd);
        app.window_hidden = false;
        app.draw_now();
        app.sync_visibility();
        if !app.window_hidden {
            window::set_visible(hwnd, true);
        }
        app.start_background_services();
        app.ensure_anim_timer();

        APP.with(|cell| { *cell.borrow_mut() = Some(app); });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    window::release_single_instance(guard);
}
