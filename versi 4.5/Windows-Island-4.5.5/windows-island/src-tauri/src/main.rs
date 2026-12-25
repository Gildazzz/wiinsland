// Di build rilis aplikasi berjalan tanpa jendela konsol.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod autostart;
mod clipboard;
mod file_tray;
mod fullscreen;
mod lyrics;
mod media_session;
mod model;
#[cfg_attr(not(windows), allow(dead_code))]
mod music;
mod productivity;
mod status_watch;
mod sysmon;
mod view;
mod window;

use audio::AudioInfo;
use autostart::AutostartStatus;
use clipboard::ClipboardItem;
use file_tray::TrayItem;
use lyrics::LyricsService;
use media_session::MediaAction;
use model::{ClockMode, IdleSize, Settings, format_clock};
use music::{LrcLine, Track, lyric_at_time};
use productivity::ProductivityView;
use serde::Deserialize;
use std::{
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use sysmon::SysStats;
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent,
};
use view::{ClockView, EyeLookView, MusicView, StateView};
use window::{Bounds, IslandMode};

const EVENT_CLOCK: &str = "clock-update";
const EVENT_MUSIC: &str = "music-update";
const EVENT_THUMBNAIL: &str = "thumbnail-update";
const EVENT_LYRIC: &str = "lyric-update";
const EVENT_AUDIO: &str = "audio-update";
const EVENT_SYSMON: &str = "sysmon-update";
const EVENT_CLIPBOARD: &str = "clipboard-update";
const EVENT_TRAY: &str = "tray-update";
const EVENT_TRAY_DRAG: &str = "tray-drag-state";
const EVENT_PRODUCTIVITY: &str = "productivity-update";
const EVENT_POPUP: &str = "status-popup";
const EVENT_EYE_LOOK: &str = "eye-look";
const EVENT_FORCE_LEAVE_HOVER: &str = "force-leave-hover";
const EVENT_SETTINGS: &str = "settings-update";
const EVENT_FULLSCREEN_HIDDEN: &str = "fullscreen-hidden";
const MAIN_WINDOW: &str = "main";

const SHOW_FALLBACK: Duration = Duration::from_secs(5);
const HOVER_POLL: Duration = Duration::from_millis(120);
const HOVER_OUTSIDE_TICKS: u32 = 3;
const HOVER_MARGIN_PX: i32 = 16;
const EYE_POLL: Duration = Duration::from_millis(100);
const SYSMON_POLL: Duration = Duration::from_millis(1500);
const FULLSCREEN_POLL: Duration = Duration::from_millis(1000);

#[derive(Default)]
struct Inner {
    settings: Settings,
    launched_via_autostart: bool,
    mode: IslandMode,
    bounds: Option<Bounds>,
    music: Option<Track>,
    thumbnail: Option<String>,
    lyric_key: Option<String>,
    lyric_lines: Vec<LrcLine>,
    current_lyric: Option<String>,
    clock: Option<ClockView>,
    sysmon: SysStats,
    audio: AudioInfo,
    auto_hidden: bool,
}

#[derive(Default)]
struct AppState {
    inner: Mutex<Inner>,
    wake: Condvar,
    shown: AtomicBool,
    exiting: AtomicBool,
    lyrics: Mutex<Option<Arc<LyricsService>>>,
}

impl AppState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Deserialize)]
struct SettingsPatch {
    clock_mode: Option<u8>,
    idle_size: Option<String>,
    auto_hide_fullscreen: Option<bool>,
    dynamic_theme: Option<bool>,
    show_lyrics: Option<bool>,
    clipboard_enabled: Option<bool>,
}

fn track_lyric_key(track: &Track) -> String {
    format!("{}||{}", track.artist.to_lowercase(), track.title.to_lowercase())
}

#[tauri::command(async)]
fn get_state(state: State<'_, AppState>) -> StateView {
    let snapshot = model::read_snapshot();
    let audio_info = audio::read_audio();
    let sys = sysmon::sample();
    let clipboard_items = clipboard::list();
    let tray_items = file_tray::list();
    let prod = productivity::get_view();
    let auto = autostart::get_status();

    let mut inner = state.lock();
    let clock = ClockView::new(snapshot, inner.settings.clock_mode);
    inner.clock = Some(clock.clone());
    inner.audio = audio_info.clone();
    inner.sysmon = sys.clone();

    StateView {
        clock,
        music: inner.music.as_ref().map(MusicView::from),
        thumbnail: inner.thumbnail.clone(),
        lyric: inner.current_lyric.clone(),
        audio: audio_info,
        sysmon: sys,
        clipboard: clipboard_items,
        tray: tray_items,
        productivity: prod,
        settings: inner.settings.clone(),
        autostart: auto,
        launched_via_autostart: inner.launched_via_autostart,
    }
}

#[tauri::command(async)]
fn set_clock_mode(state: State<'_, AppState>, hours: u8) -> Result<ClockView, String> {
    let mode =
        ClockMode::from_hours(hours).ok_or_else(|| format!("Format jam {hours} tidak dikenal"))?;
    let snapshot = model::read_snapshot();
    let (view, settings_copy) = {
        let mut inner = state.lock();
        inner.settings.clock_mode = mode;
        let view = ClockView::new(snapshot, mode);
        inner.clock = Some(view.clone());
        (view, inner.settings.clone())
    };
    model::save_settings(&settings_copy);
    Ok(view)
}

#[tauri::command(async)]
fn set_idle_size(state: State<'_, AppState>, size: String) -> Result<&'static str, String> {
    let parsed = IdleSize::from_str(&size)
        .ok_or_else(|| format!("Ukuran idle '{size}' tidak dikenal"))?;
    let settings_copy = {
        let mut inner = state.lock();
        inner.settings.idle_size = parsed;
        inner.settings.clone()
    };
    state.wake.notify_all();
    model::save_settings(&settings_copy);
    Ok(parsed.as_str())
}

#[tauri::command(async)]
fn update_settings(app: AppHandle, state: State<'_, AppState>, patch: SettingsPatch) -> Result<Settings, String> {
    let (updated, lyrics_changed_on, clock_changed) = {
        let mut inner = state.lock();
        let mut clock_view = None;
        if let Some(h) = patch.clock_mode {
            let mode = ClockMode::from_hours(h)
                .ok_or_else(|| format!("Format jam {h} tidak dikenal"))?;
            inner.settings.clock_mode = mode;
            let view = ClockView::new(model::read_snapshot(), mode);
            inner.clock = Some(view.clone());
            clock_view = Some(view);
        }
        if let Some(ref s) = patch.idle_size {
            let parsed = IdleSize::from_str(s)
                .ok_or_else(|| format!("Ukuran idle '{s}' tidak dikenal"))?;
            inner.settings.idle_size = parsed;
        }
        if let Some(v) = patch.auto_hide_fullscreen {
            inner.settings.auto_hide_fullscreen = v;
            if !v && inner.auto_hidden {
                inner.auto_hidden = false;
                if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
                    let _ = w.show();
                }
                let _ = app.emit(EVENT_FULLSCREEN_HIDDEN, false);
            }
        }
        if let Some(v) = patch.dynamic_theme {
            inner.settings.dynamic_theme = v;
        }
        let mut lyrics_on = false;
        if let Some(v) = patch.show_lyrics {
            inner.settings.show_lyrics = v;
            lyrics_on = v;
            if !v {
                inner.current_lyric = None;
            }
        }
        if let Some(v) = patch.clipboard_enabled {
            inner.settings.clipboard_enabled = v;
            clipboard::set_enabled(v);
        }
        (inner.settings.clone(), lyrics_on, clock_view)
    };
    model::save_settings(&updated);
    state.wake.notify_all();
    if let Some(cv) = clock_changed {
        let _ = app.emit(EVENT_CLOCK, cv);
    }
    if !updated.show_lyrics {
        let _ = app.emit(EVENT_LYRIC, Option::<String>::None);
    } else if lyrics_changed_on {
        request_lyrics_for_current(&app);
    }
    let _ = app.emit(EVENT_SETTINGS, updated.clone());
    Ok(updated)
}

#[tauri::command(async)]
fn set_autostart(state: State<'_, AppState>, enabled: bool) -> Result<AutostartStatus, String> {
    let status = autostart::set_enabled(enabled)?;
    let settings_copy = {
        let mut inner = state.lock();
        inner.settings.autostart_desired = status.enabled;
        inner.settings.clone()
    };
    model::save_settings(&settings_copy);
    Ok(status)
}

#[tauri::command(async)]
fn set_mode(window: WebviewWindow, state: State<'_, AppState>, mode: String) -> Result<(), String> {
    let parsed =
        IslandMode::from_str(&mode).ok_or_else(|| format!("Mode pulau '{mode}' tidak dikenal"))?;
    let bounds = window::place(&window, parsed);
    {
        let mut inner = state.lock();
        inner.mode = parsed;
        inner.bounds = bounds;
    }
    state.wake.notify_all();
    Ok(())
}

#[tauri::command(async)]
fn media_control(
    state: State<'_, AppState>,
    action: String,
    seek_secs: Option<u64>,
) -> Result<(), String> {
    match action.as_str() {
        "previous" => media_session::send_action(MediaAction::Previous),
        "toggle" => media_session::send_action(MediaAction::TogglePlayPause),
        "next" => media_session::send_action(MediaAction::Next),
        "seek" => {
            let target = seek_secs.ok_or_else(|| "Posisi seek tidak valid".to_string())?;
            let ticks = state
                .lock()
                .music
                .as_ref()
                .ok_or_else(|| "Tidak ada media aktif".to_string())?
                .seek_ticks(target);
            media_session::send_action(MediaAction::SeekTicks(ticks))
        }
        other => Err(format!("Aksi media '{other}' tidak dikenal")),
    }
}

#[tauri::command(async)]
fn audio_refresh(state: State<'_, AppState>) -> AudioInfo {
    let info = audio::read_audio();
    state.lock().audio = info.clone();
    info
}

#[tauri::command(async)]
fn audio_set_volume(app: AppHandle, state: State<'_, AppState>, percent: u8) -> Result<AudioInfo, String> {
    let info = audio::set_volume(percent)?;
    state.lock().audio = info.clone();
    let _ = app.emit(EVENT_AUDIO, info.clone());
    Ok(info)
}

#[tauri::command(async)]
fn audio_toggle_mute(app: AppHandle, state: State<'_, AppState>) -> Result<AudioInfo, String> {
    let info = audio::toggle_mute()?;
    state.lock().audio = info.clone();
    let _ = app.emit(EVENT_AUDIO, info.clone());
    Ok(info)
}

#[tauri::command(async)]
fn sysmon_refresh(app: AppHandle, state: State<'_, AppState>) -> SysStats {
    let stats = sysmon::sample();
    state.lock().sysmon = stats.clone();
    let _ = app.emit(EVENT_SYSMON, stats.clone());
    stats
}

#[tauri::command(async)]
fn clipboard_copy(app: AppHandle, id: String) -> Result<Vec<ClipboardItem>, String> {
    let items = clipboard::copy_item(&id)?;
    let _ = app.emit(EVENT_CLIPBOARD, items.clone());
    Ok(items)
}

#[tauri::command(async)]
fn clipboard_delete(app: AppHandle, id: String) -> Vec<ClipboardItem> {
    let items = clipboard::delete_item(&id);
    let _ = app.emit(EVENT_CLIPBOARD, items.clone());
    items
}

#[tauri::command(async)]
fn clipboard_clear(app: AppHandle) -> Vec<ClipboardItem> {
    let items = clipboard::clear_all();
    let _ = app.emit(EVENT_CLIPBOARD, items.clone());
    items
}

#[tauri::command(async)]
fn tray_add(app: AppHandle, paths: Vec<String>) -> Vec<TrayItem> {
    let items = file_tray::add_paths(&paths);
    let _ = app.emit(EVENT_TRAY, items.clone());
    items
}

#[tauri::command(async)]
fn tray_remove(app: AppHandle, path: String) -> Vec<TrayItem> {
    let items = file_tray::remove_path(&path);
    let _ = app.emit(EVENT_TRAY, items.clone());
    items
}

#[tauri::command(async)]
fn tray_clear(app: AppHandle) -> Vec<TrayItem> {
    let items = file_tray::clear();
    let _ = app.emit(EVENT_TRAY, items.clone());
    items
}

#[tauri::command(async)]
fn tray_open(path: String) -> Result<(), String> {
    file_tray::open_path(&path)
}

#[tauri::command(async)]
fn tray_reveal(path: String) -> Result<(), String> {
    file_tray::reveal_path(&path)
}

#[tauri::command(async)]
fn tray_copy_files(paths: Vec<String>) -> Result<(), String> {
    file_tray::copy_files_to_clipboard(&paths)
}

#[tauri::command(async)]
fn start_tray_drag(app: AppHandle, paths: Vec<String>) -> Result<u32, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let res = file_tray::start_ole_drag(paths);
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Gagal memulai drag-and-drop: {e}"))?;
    rx.recv_timeout(Duration::from_secs(30))
        .unwrap_or_else(|_| Err("Drag-and-drop habis waktu".into()))
}

#[tauri::command(async)]
fn pomo_control(app: AppHandle, action: String, phase: Option<String>) -> ProductivityView {
    let now = productivity::current_local_minutes();
    let view = productivity::with_engine(|e| {
        e.pomo_action(&action, phase.as_deref());
        e.snapshot(now)
    });
    let _ = app.emit(EVENT_PRODUCTIVITY, view.clone());
    view
}

#[tauri::command(async)]
fn pomo_set_durations(
    app: AppHandle,
    state: State<'_, AppState>,
    focus: u32,
    short_break: u32,
    long_break: u32,
) -> ProductivityView {
    let now = productivity::current_local_minutes();
    let view = productivity::with_engine(|e| {
        e.set_durations(focus, short_break, long_break);
        e.snapshot(now)
    });
    let settings_copy = {
        let mut inner = state.lock();
        inner.settings.pomodoro_focus_mins = view.pomodoro.focus_mins;
        inner.settings.pomodoro_break_mins = view.pomodoro.break_mins;
        inner.settings.pomodoro_long_break_mins = view.pomodoro.long_break_mins;
        inner.settings.clone()
    };
    model::save_settings(&settings_copy);
    let _ = app.emit(EVENT_PRODUCTIVITY, view.clone());
    view
}

#[tauri::command(async)]
fn stopwatch_control(app: AppHandle, action: String) -> ProductivityView {
    let now = productivity::current_local_minutes();
    let view = productivity::with_engine(|e| {
        e.stopwatch_action(&action);
        e.snapshot(now)
    });
    let _ = app.emit(EVENT_PRODUCTIVITY, view.clone());
    view
}

#[tauri::command(async)]
fn calendar_add(
    app: AppHandle,
    title: String,
    date: String,
    time: String,
    remind_mins: u32,
) -> Result<ProductivityView, String> {
    let now = productivity::current_local_minutes();
    let view = productivity::with_engine(|e| {
        e.add_event(title, date, time, remind_mins)?;
        Ok::<_, String>(e.snapshot(now))
    })?;
    let _ = app.emit(EVENT_PRODUCTIVITY, view.clone());
    Ok(view)
}

#[tauri::command(async)]
fn calendar_delete(app: AppHandle, id: String) -> ProductivityView {
    let now = productivity::current_local_minutes();
    let view = productivity::with_engine(|e| {
        e.delete_event(&id);
        e.snapshot(now)
    });
    let _ = app.emit(EVENT_PRODUCTIVITY, view.clone());
    view
}

#[tauri::command(async)]
fn calendar_import_ics(app: AppHandle, content: String) -> (usize, ProductivityView) {
    let now = productivity::current_local_minutes();
    let (added, view) = productivity::with_engine(|e| {
        let count = e.import_ics_text(&content);
        (count, e.snapshot(now))
    });
    let _ = app.emit(EVENT_PRODUCTIVITY, view.clone());
    (added, view)
}

#[tauri::command(async)]
fn ready(app: AppHandle) {
    show_island(&app);
}

#[tauri::command(async)]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn show_island(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    let mode = state.lock().mode;
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let bounds = window::place(&window, mode);
        state.lock().bounds = bounds;
        let _ = window.show();
    }
}

fn request_lyrics_for_current(app: &AppHandle) {
    let state = app.state::<AppState>();
    let target = {
        let inner = state.lock();
        if !inner.settings.show_lyrics {
            return;
        }
        inner.music.as_ref().map(|t| {
            (
                track_lyric_key(t),
                t.artist.clone(),
                t.title.clone(),
                t.duration_secs,
                t.position_secs.unwrap_or(0),
            )
        })
    };
    let Some((key, artist, title, dur, pos)) = target else {
        return;
    };
    let service = state
        .lyrics
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(service) = service {
        if let Some(cached) = service.lookup_cached(&key) {
            let line = lyric_at_time(&cached, pos);
            let mut inner = state.lock();
            inner.lyric_key = Some(key);
            inner.lyric_lines = cached;
            if inner.current_lyric != line {
                inner.current_lyric = line.clone();
                drop(inner);
                let _ = app.emit(EVENT_LYRIC, line);
            }
        } else {
            service.request(key, artist, title, dur);
        }
    }
}

fn refresh_clock_and_productivity(app: &AppHandle, last_prod_emit: &mut Option<ProductivityView>) {
    let snapshot = model::read_snapshot();
    let state = app.state::<AppState>();
    let changed_clock = {
        let mut inner = state.lock();
        let view = ClockView::new(snapshot, inner.settings.clock_mode);
        if inner.clock.as_ref() == Some(&view) {
            None
        } else {
            inner.clock = Some(view.clone());
            Some(view)
        }
    };
    if let Some(view) = changed_clock {
        let _ = app.emit(EVENT_CLOCK, view);
    }

    let (prod_view, _active, popups) = productivity::tick_and_snapshot();
    if last_prod_emit.as_ref() != Some(&prod_view) {
        *last_prod_emit = Some(prod_view.clone());
        let _ = app.emit(EVENT_PRODUCTIVITY, prod_view);
    }
    for popup in popups {
        let title = if popup.kind == "pomodoro" {
            format!("Pomodoro: {}", popup.label)
        } else {
            format!("Pengingat: {}", popup.label)
        };
        let body = popup.state_text.clone();
        let _ = app.emit(EVENT_POPUP, popup);
        thread::spawn(move || productivity::send_windows_toast(&title, &body));
    }
}

fn spawn_clock_watcher(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("clock-watcher".into())
        .spawn(move || {
            let mut last_prod: Option<ProductivityView> = None;
            loop {
                if app.state::<AppState>().exiting.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_secs(1));
                refresh_clock_and_productivity(&app, &mut last_prod);
            }
        });
}

fn spawn_hover_watcher(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("hover-watcher".into())
        .spawn(move || {
            let mut outside_ticks = 0u32;
            loop {
                let bounds = {
                    let state = app.state::<AppState>();
                    let mut inner = state.lock();
                    loop {
                        if state.exiting.load(Ordering::Relaxed) {
                            return;
                        }
                        if inner.settings.idle_size == IdleSize::Small
                            && inner.mode == IslandMode::Medium
                            && !inner.auto_hidden
                        {
                            break inner.bounds;
                        }
                        outside_ticks = 0;
                        inner = state
                            .wake
                            .wait(inner)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                };

                if let (Some(bounds), Some((cx, cy))) = (bounds, window::cursor_pos()) {
                    if bounds.contains_with_margin(cx, cy, HOVER_MARGIN_PX) {
                        outside_ticks = 0;
                    } else {
                        outside_ticks = outside_ticks.saturating_add(1);
                        if outside_ticks >= HOVER_OUTSIDE_TICKS {
                            outside_ticks = 0;
                            let _ = app.emit(EVENT_FORCE_LEAVE_HOVER, ());
                            thread::sleep(Duration::from_millis(320));
                            continue;
                        }
                    }
                }
                thread::sleep(HOVER_POLL);
            }
        });
}

/// Melacak posisi kursor agar dua mata pada mode Idle mengikuti kursor secara halus.
/// Tidur di Condvar (0% CPU) ketika sedang di mode lain atau memutar musik.
fn spawn_eye_watcher(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("eye-watcher".into())
        .spawn(move || {
            let mut last_vec = (0.0f32, 0.0f32);
            loop {
                let bounds = {
                    let state = app.state::<AppState>();
                    let mut inner = state.lock();
                    loop {
                        if state.exiting.load(Ordering::Relaxed) {
                            return;
                        }
                        let playing = inner.music.as_ref().is_some_and(|t| t.playing);
                        if matches!(inner.mode, IslandMode::Small | IslandMode::SmallTimer)
                            && !playing
                            && !inner.auto_hidden
                        {
                            break inner.bounds;
                        }
                        inner = state
                            .wake
                            .wait(inner)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                };

                if let (Some(bounds), Some((cx, cy))) = (bounds, window::cursor_pos()) {
                    let (nx, ny) = window::eye_look_vector(bounds, cx, cy);
                    if (nx - last_vec.0).abs() >= 0.07 || (ny - last_vec.1).abs() >= 0.07 {
                        last_vec = (nx, ny);
                        let _ = app.emit(EVENT_EYE_LOOK, EyeLookView { x: nx, y: ny });
                    }
                }
                thread::sleep(EYE_POLL);
            }
        });
}

/// Polling monitor sistem & audio hanya aktif saat kartu utama (`Large`) terbuka (0% CPU saat Idle).
fn spawn_sysmon_watcher(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("sysmon-watcher".into())
        .spawn(move || {
            loop {
                {
                    let state = app.state::<AppState>();
                    let mut inner = state.lock();
                    loop {
                        if state.exiting.load(Ordering::Relaxed) {
                            return;
                        }
                        if inner.mode == IslandMode::Large && !inner.auto_hidden {
                            break;
                        }
                        inner = state
                            .wake
                            .wait(inner)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                }
                let stats = sysmon::sample();
                let audio_info = audio::read_audio();
                let (send_audio, send_sys) = {
                    let state = app.state::<AppState>();
                    let mut inner = state.lock();
                    let a_changed = inner.audio != audio_info;
                    if a_changed {
                        inner.audio = audio_info.clone();
                    }
                    let s_changed = inner.sysmon != stats;
                    if s_changed {
                        inner.sysmon = stats.clone();
                    }
                    (a_changed, s_changed)
                };
                if send_sys {
                    let _ = app.emit(EVENT_SYSMON, stats);
                }
                if send_audio {
                    let _ = app.emit(EVENT_AUDIO, audio_info);
                }
                thread::sleep(SYSMON_POLL);
            }
        });
}

/// Auto-hide ketika aplikasi lain sedang berjalan fullscreen.
fn spawn_fullscreen_watcher(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("fullscreen-watcher".into())
        .spawn(move || {
            loop {
                {
                    let state = app.state::<AppState>();
                    let mut inner = state.lock();
                    loop {
                        if state.exiting.load(Ordering::Relaxed) {
                            return;
                        }
                        if inner.settings.auto_hide_fullscreen {
                            break;
                        }
                        inner = state
                            .wake
                            .wait(inner)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                }

                let self_hwnd = app
                    .get_webview_window(MAIN_WINDOW)
                    .and_then(|w| hwnd_raw(&w));
                let fs = fullscreen::is_foreground_fullscreen(self_hwnd);
                let toggle = {
                    let state = app.state::<AppState>();
                    let mut inner = state.lock();
                    if inner.settings.auto_hide_fullscreen && inner.auto_hidden != fs {
                        inner.auto_hidden = fs;
                        Some(fs)
                    } else {
                        None
                    }
                };
                if let Some(hide) = toggle {
                    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
                        if hide {
                            let _ = w.hide();
                        } else {
                            let mode = app.state::<AppState>().lock().mode;
                            let _ = window::place(&w, mode);
                            let _ = w.show();
                        }
                    }
                    app.state::<AppState>().wake.notify_all();
                    let _ = app.emit(EVENT_FULLSCREEN_HIDDEN, hide);
                }
                thread::sleep(FULLSCREEN_POLL);
            }
        });
}

#[cfg(windows)]
fn hwnd_raw(window: &WebviewWindow) -> Option<isize> {
    window.hwnd().ok().map(|h| h.0 as isize)
}

#[cfg(not(windows))]
fn hwnd_raw(_window: &WebviewWindow) -> Option<isize> {
    None
}

fn spawn_show_fallback(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("show-fallback".into())
        .spawn(move || {
            thread::sleep(SHOW_FALLBACK);
            show_island(&app);
        });
}

fn start_music_and_lyrics(app: AppHandle) {
    let lyric_app = app.clone();
    let service = Arc::new(LyricsService::start(move |key, lines| {
        let state = lyric_app.state::<AppState>();
        let emit_line = {
            let mut inner = state.lock();
            if inner.lyric_key.as_deref() != Some(key.as_str()) {
                return;
            }
            let pos = inner
                .music
                .as_ref()
                .and_then(|t| t.position_secs)
                .unwrap_or(0);
            inner.lyric_lines = lines;
            let active = if inner.settings.show_lyrics {
                lyric_at_time(&inner.lyric_lines, pos)
            } else {
                None
            };
            if inner.current_lyric != active {
                inner.current_lyric = active.clone();
                Some(active)
            } else {
                None
            }
        };
        if let Some(line) = emit_line {
            let _ = lyric_app.emit(EVENT_LYRIC, line);
        }
    }));
    *app.state::<AppState>()
        .lyrics
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&service));

    let track_app = app.clone();
    let thumb_app = app;
    media_session::start(
        move |track| {
            let view = track.as_ref().map(MusicView::from);
            let state = track_app.state::<AppState>();
            let (lyric_emit, fetch_req) = {
                let mut inner = state.lock();
                let prev_key = inner.lyric_key.clone();
                inner.music = track.clone();
                match &track {
                    Some(t) => {
                        let key = track_lyric_key(t);
                        let mut fetch = None;
                        if prev_key.as_deref() != Some(key.as_str()) {
                            inner.lyric_key = Some(key.clone());
                            inner.lyric_lines.clear();
                            if inner.settings.show_lyrics {
                                if let Some(cached) = service.lookup_cached(&key) {
                                    inner.lyric_lines = cached;
                                } else {
                                    fetch = Some((
                                        key,
                                        t.artist.clone(),
                                        t.title.clone(),
                                        t.duration_secs,
                                    ));
                                }
                            }
                        }
                        let active = if inner.settings.show_lyrics {
                            lyric_at_time(&inner.lyric_lines, t.position_secs.unwrap_or(0))
                        } else {
                            None
                        };
                        let emit = if inner.current_lyric != active {
                            inner.current_lyric = active.clone();
                            Some(active)
                        } else {
                            None
                        };
                        (emit, fetch)
                    }
                    None => {
                        inner.lyric_key = None;
                        inner.lyric_lines.clear();
                        let emit = if inner.current_lyric.take().is_some() {
                            Some(None)
                        } else {
                            None
                        };
                        (emit, None)
                    }
                }
            };
            state.wake.notify_all();
            let _ = track_app.emit(EVENT_MUSIC, view);
            if let Some(line) = lyric_emit {
                let _ = track_app.emit(EVENT_LYRIC, line);
            }
            if let Some((key, artist, title, dur)) = fetch_req {
                service.request(key, artist, title, dur);
            }
        },
        move |thumbnail| {
            thumb_app.state::<AppState>().lock().thumbnail = thumbnail.clone();
            let _ = thumb_app.emit(EVENT_THUMBNAIL, thumbnail);
        },
    );
}

fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let app = window.app_handle();
    match event {
        WindowEvent::ScaleFactorChanged { .. } => {
            let mode = app.state::<AppState>().lock().mode;
            if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
                let bounds = window::place(&w, mode);
                app.state::<AppState>().lock().bounds = bounds;
            }
        }
        WindowEvent::DragDrop(ev) => match ev {
            DragDropEvent::Enter { .. } => {
                let _ = app.emit(EVENT_TRAY_DRAG, true);
            }
            DragDropEvent::Leave => {
                let _ = app.emit(EVENT_TRAY_DRAG, false);
            }
            DragDropEvent::Drop { paths, .. } => {
                let strs: Vec<String> = paths
                    .iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                let items = file_tray::add_paths(&strs);
                let _ = app.emit(EVENT_TRAY, items);
                let _ = app.emit(EVENT_TRAY_DRAG, false);
            }
            _ => {}
        },
        _ => {}
    }
}

fn run(launched_via_autostart: bool) -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_clock_mode,
            set_idle_size,
            update_settings,
            set_autostart,
            set_mode,
            media_control,
            audio_refresh,
            audio_set_volume,
            audio_toggle_mute,
            sysmon_refresh,
            clipboard_copy,
            clipboard_delete,
            clipboard_clear,
            tray_add,
            tray_remove,
            tray_clear,
            tray_open,
            tray_reveal,
            tray_copy_files,
            start_tray_drag,
            pomo_control,
            pomo_set_durations,
            stopwatch_control,
            calendar_add,
            calendar_delete,
            calendar_import_ics,
            ready,
            quit_app
        ])
        .setup(move |app| {
            let window = app
                .get_webview_window(MAIN_WINDOW)
                .ok_or("Jendela utama tidak ditemukan.")?;
            let settings = model::load_settings();
            productivity::init(
                settings.pomodoro_focus_mins,
                settings.pomodoro_break_mins,
                settings.pomodoro_long_break_mins,
            );
            // Saat dijalankan melalui autostart Windows, selalu mulai dari mode Idle tanpa kartu utama.
            let initial_mode = if launched_via_autostart {
                IslandMode::Small
            } else {
                IslandMode::from_idle_size(settings.idle_size)
            };
            let bounds = window::place(&window, initial_mode);
            let clip_enabled = settings.clipboard_enabled;
            {
                let state = app.state::<AppState>();
                let mut inner = state.lock();
                inner.settings = settings;
                inner.launched_via_autostart = launched_via_autostart;
                inner.mode = initial_mode;
                inner.bounds = bounds;
            }
            let app_handle = app.handle().clone();
            let clip_app = app_handle.clone();
            clipboard::start(clip_enabled, move |items| {
                let _ = clip_app.emit(EVENT_CLIPBOARD, items);
            });
            let pop_app = app_handle.clone();
            status_watch::start(move |popup| {
                let _ = pop_app.emit(EVENT_POPUP, popup);
            });
            spawn_clock_watcher(app_handle.clone());
            spawn_hover_watcher(app_handle.clone());
            spawn_eye_watcher(app_handle.clone());
            spawn_sysmon_watcher(app_handle.clone());
            spawn_fullscreen_watcher(app_handle.clone());
            start_music_and_lyrics(app_handle.clone());
            spawn_show_fallback(app_handle);
            Ok(())
        })
        .on_window_event(on_window_event)
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let state = app.state::<AppState>();
                state.exiting.store(true, Ordering::Relaxed);
                state.wake.notify_all();
                media_session::stop();
                status_watch::stop();
                clipboard::stop();
            }
        });
    Ok(())
}

/// Menjamin hanya satu instance Windows Island yang berjalan sekaligus.
#[cfg(windows)]
fn acquire_single_instance() -> Option<isize> {
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    };

    let name: Vec<u16> = "Local\\WindowsIsland.SingleInstance.Mutex\0"
        .encode_utf16()
        .collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            windows_sys::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(handle as isize)
    }
}

#[cfg(not(windows))]
fn acquire_single_instance() -> Option<isize> {
    Some(1)
}

#[cfg(windows)]
fn release_single_instance(handle: isize) {
    unsafe {
        let _ = windows_sys::Win32::Foundation::CloseHandle(handle as _);
    }
}

#[cfg(not(windows))]
fn release_single_instance(_handle: isize) {}

fn smoke_test() {
    let snapshot = model::read_snapshot();
    let settings = model::load_settings();
    let audio_info = audio::read_audio();
    let sys = sysmon::sample();
    let auto = autostart::get_status();
    println!("Windows Island smoke test OK");
    println!(
        "Jam {} | tanggal {} | baterai {} | idle {}",
        format_clock(snapshot.hour, snapshot.minute, ClockMode::H24),
        snapshot.date(),
        snapshot.power.percentage(),
        settings.idle_size.as_str()
    );
    println!(
        "Audio: {} | vol {}% | mute {} | jenis {}",
        audio_info.device_name, audio_info.volume, audio_info.muted, audio_info.device_kind
    );
    println!(
        "Sistem: RAM {}% ({:.1}/{:.1} GB) | CPU temp {:?} | GPU {:?} ({:?}°C)",
        sys.ram_percent, sys.ram_used_gb, sys.ram_total_gb, sys.cpu_temp_c, sys.gpu_name, sys.gpu_temp_c
    );
    println!("Autostart enabled: {}", auto.enabled);
    match media_session::probe() {
        Ok(count) => println!("Pembaca media OK ({count} sesi media aktif)"),
        Err(reason) => println!("Pembaca media tidak tersedia: {reason}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--smoke-test") {
        smoke_test();
        return;
    }
    let Some(instance_guard) = acquire_single_instance() else {
        // Instance lain sudah berjalan; keluar diam-diam.
        return;
    };
    let launched_via_autostart = args.iter().any(|arg| arg == autostart::AUTOSTART_ARG);
    if let Err(error) = run(launched_via_autostart) {
        let message = format!(
            "Windows Island tidak bisa dibuka.\n\n{error}\n\nPastikan Microsoft Edge WebView2 Runtime sudah terpasang."
        );
        report_fatal(&message);
        release_single_instance(instance_guard);
        std::process::exit(1);
    }
    release_single_instance(instance_guard);
}

#[cfg(windows)]
fn report_fatal(message: &str) {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    eprintln!("{message}");
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide("Windows Island").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn report_fatal(message: &str) {
    eprintln!("{message}");
}
