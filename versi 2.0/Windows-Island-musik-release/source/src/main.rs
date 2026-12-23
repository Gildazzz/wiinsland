#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod media_session;
mod model;
mod music;
#[cfg(test)]
mod preview;
mod ui;

use model::{ClockMode, Power, Snapshot};
use music::{Track, activity};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateRoundRectRgn,
        DeleteDC, DeleteObject, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject,
        SetWindowRgn, UpdateWindow,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};

const CLOCK_TIMER: usize = 1;
const ANIMATION_TIMER: usize = 2;
const ANIMATION_MS: f32 = 190.0;

#[derive(Clone, Copy)]
struct Animation {
    start: Instant,
    from: f32,
    to: f32,
}

#[derive(Clone, Copy)]
struct State {
    dpi: u32,
    mode: ClockMode,
    snapshot: Snapshot,
    expanded: bool,
    progress: f32,
    animation: Option<Animation>,
}

thread_local! {
    static STATE: Cell<State> = const { Cell::new(State {
        dpi: 96,
        mode: ClockMode::H24,
        snapshot: Snapshot {
            year: 0, month: 0, day: 0, weekday: 0, hour: 0, minute: 0,
            power: Power::Unknown,
        },
        expanded: false,
        progress: 0.0,
        animation: None,
    }) };
}

thread_local! {
    // Lagu terbaru dari thread pembaca media. Dipisah dari `State` karena berisi teks
    // sehingga tidak bisa `Copy`.
    static MUSIC: RefCell<Option<Track>> = const { RefCell::new(None) };
}

fn state() -> State {
    STATE.with(Cell::get)
}
fn set_state(value: State) {
    STATE.with(|cell| cell.set(value));
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn dimensions(s: State) -> (i32, i32) {
    let width = 338 + (62.0 * s.progress).round() as i32;
    let extra = (ui::EXPANDED_HEIGHT - ui::COLLAPSED_HEIGHT) as f32;
    let height = ui::COLLAPSED_HEIGHT + (extra * s.progress).round() as i32;
    (ui::scale(width, s.dpi), ui::scale(height, s.dpi))
}

unsafe fn position(hwnd: HWND) {
    let s = state();
    let (width, height) = dimensions(s);
    unsafe {
        let screen_width = GetSystemMetrics(SM_CXSCREEN);
        SetWindowPos(
            hwnd,
            null_mut(),
            (screen_width - width) / 2,
            ui::scale(10, s.dpi),
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let region = CreateRoundRectRgn(
            0,
            0,
            width + 1,
            height + 1,
            ui::scale(44, s.dpi),
            ui::scale(44, s.dpi),
        );
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            // Windows owns the region only after a successful SetWindowRgn.
            DeleteObject(region);
        }
        InvalidateRect(hwnd, null(), 0);
    }
}

unsafe fn paint(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut area: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut area);
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        if !dc.is_null() && width > 0 && height > 0 {
            let music = MUSIC.with(|cell| cell.borrow().clone());
            let memory = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, width, height);
            if !memory.is_null() && !bitmap.is_null() {
                let previous = SelectObject(memory, bitmap);
                ui::render(memory, state(), music.as_ref(), width, height);
                BitBlt(dc, 0, 0, width, height, memory, 0, 0, SRCCOPY);
                SelectObject(memory, previous);
            } else {
                ui::render(dc, state(), music.as_ref(), width, height);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !memory.is_null() {
                DeleteDC(memory);
            }
        }
        EndPaint(hwnd, &ps);
    }
}

unsafe fn toggle(hwnd: HWND) {
    let mut s = state();
    s.expanded = !s.expanded;
    s.animation = Some(Animation {
        start: Instant::now(),
        from: s.progress,
        to: if s.expanded { 1.0 } else { 0.0 },
    });
    set_state(s);
    unsafe {
        if SetTimer(hwnd, ANIMATION_TIMER, 16, None) == 0 {
            s.progress = if s.expanded { 1.0 } else { 0.0 };
            s.animation = None;
            set_state(s);
            position(hwnd);
        }
    }
}

unsafe fn animate(hwnd: HWND) {
    let mut s = state();
    if let Some(a) = s.animation {
        let t = (a.start.elapsed().as_secs_f32() * 1000.0 / ANIMATION_MS).min(1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        s.progress = a.from + (a.to - a.from) * eased;
        if t >= 1.0 {
            s.progress = a.to;
            s.animation = None;
            unsafe {
                KillTimer(hwnd, ANIMATION_TIMER);
            }
        }
        set_state(s);
        unsafe {
            position(hwnd);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match message {
            WM_CREATE => {
                if SetTimer(hwnd, CLOCK_TIMER, 1000, None) == 0 {
                    return -1;
                }
                0
            }
            WM_PAINT => {
                paint(hwnd);
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_TIMER if wparam == CLOCK_TIMER => {
                let mut s = state();
                let snapshot = model::read_snapshot();
                if snapshot != s.snapshot {
                    s.snapshot = snapshot;
                    set_state(s);
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_TIMER if wparam == ANIMATION_TIMER => {
                animate(hwnd);
                0
            }
            media_session::WM_MUSIC => {
                if let Some(update) = media_session::take_update() {
                    let expanded = state().expanded;
                    let redraw = MUSIC.with(|cell| {
                        let mut current = cell.borrow_mut();
                        // Saat panel tertutup hanya ikon kecil yang terlihat, jadi
                        // perubahan posisi lagu tidak perlu menggambar ulang.
                        let redraw =
                            expanded || activity(current.as_ref()) != activity(update.as_ref());
                        *current = update;
                        redraw
                    });
                    if redraw {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0
            }
            WM_LBUTTONUP => {
                let x = (lparam as u32 & 0xffff) as u16 as i16 as i32;
                let y = ((lparam as u32 >> 16) & 0xffff) as u16 as i16 as i32;
                match ui::hit_test(state(), x, y) {
                    ui::Action::Toggle => toggle(hwnd),
                    ui::Action::Mode(mode) => {
                        let mut s = state();
                        s.mode = mode;
                        set_state(s);
                        model::save_mode(mode);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    ui::Action::Quit => {
                        DestroyWindow(hwnd);
                    }
                    ui::Action::None => {}
                }
                0
            }
            WM_DPICHANGED => {
                let mut s = state();
                let dpi = (wparam & 0xffff) as u32;
                if dpi > 0 {
                    s.dpi = dpi;
                    set_state(s);
                    position(hwnd);
                }
                0
            }
            WM_DISPLAYCHANGE => {
                position(hwnd);
                0
            }
            WM_DESTROY => {
                media_session::stop();
                KillTimer(hwnd, CLOCK_TIMER);
                KillTimer(hwnd, ANIMATION_TIMER);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

unsafe fn verify_window(hwnd: HWND) -> Result<(), String> {
    use std::time::Duration;
    let dpi = state().dpi;
    let click = (ui::scale(10, dpi) as isize) << 16 | ui::scale(30, dpi) as isize;
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONUP, 0, click);
        std::thread::sleep(Duration::from_millis(ANIMATION_MS as u64 + 40));
        SendMessageW(hwnd, WM_TIMER, ANIMATION_TIMER, 0);
        let s = state();
        if !s.expanded || s.progress != 1.0 {
            return Err("Pengujian membuka jendela gagal.".into());
        }
        let mut bounds: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut bounds) == 0
            || bounds.right - bounds.left != dimensions(s).0
            || bounds.bottom - bounds.top != dimensions(s).1
        {
            return Err("Pengujian ukuran jendela gagal.".into());
        }
        let button_x = ui::scale(40, dpi);
        let button_y = ui::scale(ui::BUTTON_TOP + 13, dpi);
        if !matches!(
            ui::hit_test(s, button_x, button_y),
            ui::Action::Mode(ClockMode::H12)
        ) {
            return Err("Pengujian tombol format gagal.".into());
        }
        // Kartu musik hanya untuk dilihat; mengkliknya tidak boleh melakukan apa pun.
        if !matches!(
            ui::hit_test(s, ui::scale(200, dpi), ui::scale(120, dpi)),
            ui::Action::None
        ) {
            return Err("Pengujian kartu musik gagal.".into());
        }
        SendMessageW(hwnd, WM_LBUTTONUP, 0, click);
        std::thread::sleep(Duration::from_millis(ANIMATION_MS as u64 + 40));
        SendMessageW(hwnd, WM_TIMER, ANIMATION_TIMER, 0);
        if state().expanded || state().progress != 0.0 {
            return Err("Pengujian menutup jendela gagal.".into());
        }
    }
    Ok(())
}

fn run(smoke: bool) -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem().max(96);
        let mut s = state();
        s.dpi = dpi;
        s.mode = model::load_mode();
        s.snapshot = model::read_snapshot();
        set_state(s);

        let instance = GetModuleHandleW(null());
        if instance.is_null() {
            return Err("Gagal membaca modul aplikasi.".into());
        }
        let class = wide("WindowsIslandWindow");
        let title = wide("Windows Island");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return Err("Gagal mendaftarkan jendela.".into());
        }
        let (width, height) = dimensions(s);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err("Gagal membuat jendela.".into());
        }

        let actual_dpi = GetDpiForWindow(hwnd);
        if actual_dpi > 0 {
            s = state();
            s.dpi = actual_dpi;
            set_state(s);
        }
        position(hwnd);
        if smoke {
            let result = verify_window(hwnd);
            DestroyWindow(hwnd);
            if result.is_ok() {
                println!("Windows Island smoke test OK");
                // Hanya informasi: komputer tanpa layanan media tetap lulus.
                match media_session::probe() {
                    Ok(count) => println!("Pembaca media OK ({count} sesi media aktif)"),
                    Err(reason) => println!("Pembaca media tidak tersedia: {reason}"),
                }
            }
            return result;
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        UpdateWindow(hwnd);
        media_session::start(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result == 0 {
                break;
            }
            if result < 0 {
                return Err("Gagal membaca pesan jendela.".into());
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn main() {
    let smoke = std::env::args().any(|arg| arg == "--smoke-test");
    if let Err(message) = run(smoke) {
        eprintln!("{message}");
        if !smoke {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide(&message).as_ptr(),
                    wide("Windows Island").as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
