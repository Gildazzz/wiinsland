// Di build rilis aplikasi berjalan tanpa jendela konsol.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod media_session;
mod model;
#[cfg_attr(not(windows), allow(dead_code))]
mod music;
mod view;
mod window;

use model::{ClockMode, IdleSize, format_clock};
use music::Track;
use std::{
    sync::{
        Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent};
use view::{ClockView, MusicView, StateView};
use window::{Bounds, IslandMode};

/// Nama event ke JavaScript. Harus sama dengan `src/main.js`.
const EVENT_CLOCK: &str = "clock-update";
const EVENT_MUSIC: &str = "music-update";
const EVENT_THUMBNAIL: &str = "thumbnail-update";
const EVENT_FORCE_LEAVE_HOVER: &str = "force-leave-hover";
const MAIN_WINDOW: &str = "main";
/// Jika tampilan tidak sempat memanggil `ready`, jendela dimunculkan juga setelah ini.
const SHOW_FALLBACK: Duration = Duration::from_secs(5);
/// Interval pengecekan kursor saat hover di Windows (hanya aktif ketika sedang hover).
const HOVER_POLL: Duration = Duration::from_millis(120);
const HOVER_OUTSIDE_TICKS: u32 = 3;
const HOVER_MARGIN_PX: i32 = 16;

#[derive(Default)]
struct Inner {
    clock_mode: ClockMode,
    idle_size: IdleSize,
    mode: IslandMode,
    bounds: Option<Bounds>,
    music: Option<Track>,
    thumbnail: Option<String>,
    /// Jam terakhir yang dikirim ke tampilan, supaya event hanya dikirim saat ada perubahan.
    clock: Option<ClockView>,
}

#[derive(Default)]
struct AppState {
    inner: Mutex<Inner>,
    hover_wake: Condvar,
    shown: AtomicBool,
    exiting: AtomicBool,
}

impl AppState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Kondisi awal untuk tampilan yang baru selesai dimuat.
#[tauri::command(async)]
fn get_state(state: State<'_, AppState>) -> StateView {
    let snapshot = model::read_snapshot();
    let mut inner = state.lock();
    let clock = ClockView::new(snapshot, inner.clock_mode);
    inner.clock = Some(clock.clone());
    StateView {
        clock,
        music: inner.music.as_ref().map(MusicView::from),
        thumbnail: inner.thumbnail.clone(),
        idle_size: inner.idle_size.as_str(),
    }
}

/// Mengganti format jam (12 atau 24) dan menyimpannya untuk penggunaan berikutnya.
#[tauri::command(async)]
fn set_clock_mode(state: State<'_, AppState>, hours: u8) -> Result<ClockView, String> {
    let mode =
        ClockMode::from_hours(hours).ok_or_else(|| format!("Format jam {hours} tidak dikenal"))?;
    let snapshot = model::read_snapshot();
    let view = {
        let mut inner = state.lock();
        inner.clock_mode = mode;
        let view = ClockView::new(snapshot, mode);
        inner.clock = Some(view.clone());
        view
    };
    model::save_mode(mode);
    Ok(view)
}

/// Mengganti ukuran pulau saat idle ("small" atau "medium") dan menyimpannya.
#[tauri::command(async)]
fn set_idle_size(state: State<'_, AppState>, size: String) -> Result<&'static str, String> {
    let parsed = IdleSize::from_str(&size)
        .ok_or_else(|| format!("Ukuran idle '{size}' tidak dikenal"))?;
    {
        let mut inner = state.lock();
        inner.idle_size = parsed;
    }
    state.hover_wake.notify_all();
    model::save_idle_size(parsed);
    Ok(parsed.as_str())
}

/// Mengubah ukuran dan posisi jendela sesuai mode ("small", "medium", atau "large").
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
    state.hover_wake.notify_all();
    Ok(())
}

/// Dipanggil tampilan setelah isi pertama tergambar; baru sekarang jendela muncul,
/// jadi tidak ada kedipan kosong saat aplikasi dibuka.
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

/// Membaca jam dan baterai tiap detik dan mengirim event hanya jika tampilannya berubah.
fn refresh_clock(app: &AppHandle) {
    let snapshot = model::read_snapshot();
    let state = app.state::<AppState>();
    let changed = {
        let mut inner = state.lock();
        let view = ClockView::new(snapshot, inner.clock_mode);
        if inner.clock.as_ref() == Some(&view) {
            None
        } else {
            inner.clock = Some(view.clone());
            Some(view)
        }
    };
    if let Some(view) = changed {
        let _ = app.emit(EVENT_CLOCK, view);
    }
}

fn spawn_clock_watcher(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("clock-watcher".into())
        .spawn(move || {
            loop {
                if app.state::<AppState>().exiting.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_secs(1));
                refresh_clock(&app);
            }
        });
}

/// Cadangan untuk Windows/WebView2: pada jendela `focusable: false`, event
/// `mouseleave` kadang terlewat saat kursor bergerak cepat keluar dari pulau.
/// Thread ini hanya aktif saat mode sedang hover (`idle_size == Small && mode == Medium`)
/// dan memakai nol CPU saat tidur.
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
                        if inner.idle_size == IdleSize::Small && inner.mode == IslandMode::Medium {
                            break inner.bounds;
                        }
                        outside_ticks = 0;
                        inner = state
                            .hover_wake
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
                            // Beri waktu JS menyelesaikan animasi tutup sebelum mengecek lagi.
                            thread::sleep(Duration::from_millis(320));
                            continue;
                        }
                    }
                }
                thread::sleep(HOVER_POLL);
            }
        });
}

fn spawn_show_fallback(app: AppHandle) {
    let _ = thread::Builder::new()
        .name("show-fallback".into())
        .spawn(move || {
            thread::sleep(SHOW_FALLBACK);
            show_island(&app);
        });
}

fn start_music_watcher(app: AppHandle) {
    let track_app = app.clone();
    let thumb_app = app;
    media_session::start(
        move |track| {
            let view = track.as_ref().map(MusicView::from);
            track_app.state::<AppState>().lock().music = track;
            let _ = track_app.emit(EVENT_MUSIC, view);
        },
        move |thumbnail| {
            thumb_app.state::<AppState>().lock().thumbnail = thumbnail.clone();
            let _ = thumb_app.emit(EVENT_THUMBNAIL, thumbnail);
        },
    );
}

/// Jendela mengikuti perubahan skala layar (misalnya dipindah antar monitor atau
/// pengaturan tampilan Windows diubah).
fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::ScaleFactorChanged { .. } = event {
        let app = window.app_handle();
        let mode = app.state::<AppState>().lock().mode;
        if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
            let bounds = window::place(&window, mode);
            app.state::<AppState>().lock().bounds = bounds;
        }
    }
}

fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_clock_mode,
            set_idle_size,
            set_mode,
            ready,
            quit_app
        ])
        .setup(|app| {
            let window = app
                .get_webview_window(MAIN_WINDOW)
                .ok_or("Jendela utama tidak ditemukan.")?;
            let clock_mode = model::load_mode();
            let idle_size = model::load_idle_size();
            let initial_mode = IslandMode::from_idle_size(idle_size);
            // Jendela masih tersembunyi; ditempatkan dulu sesuai mode idle awal.
            let bounds = window::place(&window, initial_mode);
            {
                let state = app.state::<AppState>();
                let mut inner = state.lock();
                inner.clock_mode = clock_mode;
                inner.idle_size = idle_size;
                inner.mode = initial_mode;
                inner.bounds = bounds;
            }
            spawn_clock_watcher(app.handle().clone());
            spawn_hover_watcher(app.handle().clone());
            start_music_watcher(app.handle().clone());
            spawn_show_fallback(app.handle().clone());
            Ok(())
        })
        .on_window_event(on_window_event)
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let state = app.state::<AppState>();
                state.exiting.store(true, Ordering::Relaxed);
                state.hover_wake.notify_all();
                media_session::stop();
            }
        });
    Ok(())
}

/// `--smoke-test`: memeriksa pembaca jam, baterai, dan media tanpa membuka jendela.
fn smoke_test() {
    let snapshot = model::read_snapshot();
    let idle_size = model::load_idle_size();
    println!("Windows Island smoke test OK");
    println!(
        "Jam {} | tanggal {} | baterai {} | idle {}",
        format_clock(snapshot.hour, snapshot.minute, ClockMode::H24),
        snapshot.date(),
        snapshot.power.percentage(),
        idle_size.as_str()
    );
    // Hanya informasi: komputer tanpa layanan media tetap lulus.
    match media_session::probe() {
        Ok(count) => println!("Pembaca media OK ({count} sesi media aktif)"),
        Err(reason) => println!("Pembaca media tidak tersedia: {reason}"),
    }
}

fn main() {
    if std::env::args().any(|arg| arg == "--smoke-test") {
        smoke_test();
        return;
    }
    if let Err(error) = run() {
        let message = format!(
            "Windows Island tidak bisa dibuka.\n\n{error}\n\nPastikan Microsoft Edge WebView2 Runtime sudah terpasang."
        );
        report_fatal(&message);
        std::process::exit(1);
    }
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
