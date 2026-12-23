// Di build rilis aplikasi berjalan tanpa jendela konsol.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod media_session;
mod model;
#[cfg_attr(not(windows), allow(dead_code))]
mod music;
mod view;
mod window;

use model::{ClockMode, format_clock};
use music::Track;
use std::{
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent};
use view::{ClockView, MusicView, StateView};

/// Nama event ke JavaScript. Harus sama dengan `src/main.js`.
const EVENT_CLOCK: &str = "clock-update";
const EVENT_MUSIC: &str = "music-update";
const MAIN_WINDOW: &str = "main";
/// Jika tampilan tidak sempat memanggil `ready`, jendela dimunculkan juga setelah ini.
const SHOW_FALLBACK: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Inner {
    mode: ClockMode,
    expanded: bool,
    music: Option<Track>,
    /// Jam terakhir yang dikirim ke tampilan, supaya event hanya dikirim saat ada perubahan.
    clock: Option<ClockView>,
}

#[derive(Default)]
struct AppState {
    inner: Mutex<Inner>,
    shown: AtomicBool,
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
    let clock = ClockView::new(snapshot, inner.mode);
    inner.clock = Some(clock.clone());
    StateView {
        clock,
        music: inner.music.as_ref().map(MusicView::from),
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
        inner.mode = mode;
        let view = ClockView::new(snapshot, mode);
        inner.clock = Some(view.clone());
        view
    };
    model::save_mode(mode);
    Ok(view)
}

/// Membesarkan atau mengecilkan jendela. Tampilan membesarkannya sebelum panel
/// dianimasikan terbuka dan mengecilkannya setelah animasi tutup selesai.
#[tauri::command(async)]
fn set_expanded(window: WebviewWindow, state: State<'_, AppState>, expanded: bool) {
    state.lock().expanded = expanded;
    window::place(&window, expanded);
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
    let expanded = state.lock().expanded;
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        window::place(&window, expanded);
        let _ = window.show();
    }
}

/// Membaca jam dan baterai tiap detik dan mengirim event hanya jika tampilannya berubah.
fn refresh_clock(app: &AppHandle) {
    let snapshot = model::read_snapshot();
    let state = app.state::<AppState>();
    let changed = {
        let mut inner = state.lock();
        let view = ClockView::new(snapshot, inner.mode);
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
                thread::sleep(Duration::from_secs(1));
                refresh_clock(&app);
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
    media_session::start(move |track| {
        let view = track.as_ref().map(MusicView::from);
        app.state::<AppState>().lock().music = track;
        let _ = app.emit(EVENT_MUSIC, view);
    });
}

/// Jendela mengikuti perubahan skala layar (misalnya dipindah antar monitor atau
/// pengaturan tampilan Windows diubah).
fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::ScaleFactorChanged { .. } = event {
        let app = window.app_handle();
        let expanded = app.state::<AppState>().lock().expanded;
        if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
            window::place(&window, expanded);
        }
    }
}

fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_clock_mode,
            set_expanded,
            ready,
            quit_app
        ])
        .setup(|app| {
            let window = app
                .get_webview_window(MAIN_WINDOW)
                .ok_or("Jendela utama tidak ditemukan.")?;
            app.state::<AppState>().lock().mode = model::load_mode();
            // Jendela masih tersembunyi; ditempatkan dulu supaya muncul di posisi yang benar.
            window::place(&window, false);
            spawn_clock_watcher(app.handle().clone());
            start_music_watcher(app.handle().clone());
            spawn_show_fallback(app.handle().clone());
            Ok(())
        })
        .on_window_event(on_window_event)
        .build(tauri::generate_context!())?
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                media_session::stop();
            }
        });
    Ok(())
}

/// `--smoke-test`: memeriksa pembaca jam, baterai, dan media tanpa membuka jendela.
fn smoke_test() {
    let snapshot = model::read_snapshot();
    println!("Windows Island smoke test OK");
    println!(
        "Jam {} | tanggal {} | baterai {}",
        format_clock(snapshot.hour, snapshot.minute, ClockMode::H24),
        snapshot.date(),
        snapshot.power.percentage()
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
