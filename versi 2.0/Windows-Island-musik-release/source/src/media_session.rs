//! Membaca lagu yang sedang diputar lewat System Media Transport Controls (SMTC).
//!
//! Windows mengumpulkan "sesi media" dari semua pemutar yang mendaftarkannya:
//! aplikasi Spotify, Chrome/Edge/Firefox (YouTube, Spotify Web, dan situs lain),
//! Media Player, VLC, serta pemutar offline lain. Itu sebabnya satu API ini
//! mencakup lagu online dan offline. Tidak ada audio, kata sandi, atau akun yang
//! disentuh; hanya judul, artis, status, dan posisi yang juga tampil di kontrol
//! media Windows.
//!
//! Pembacaan berjalan di thread sendiri supaya jendela tidak pernah menunggu.
//! Hasilnya dititipkan di `PENDING` lalu jendela diberi tahu dengan `WM_MUSIC`.
//! Profil rilis memakai `panic = "abort"`, jadi kode di sini tidak boleh panic.

use crate::music::{Candidate, Track, choose, friendly_source, sanitize, timeline_secs};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

/// Dikirim ke jendela saat ada pembaruan. Isinya diambil dengan `take_update`.
pub const WM_MUSIC: u32 = WM_APP + 1;

const POLL: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(10);
/// Sesi bisa hilang sekejap saat pindah lagu. Status "tidak ada lagu" baru
/// dikirim setelah beberapa pembacaan kosong berturut-turut agar tampilan tidak berkedip.
const MISSES_BEFORE_IDLE: u32 = 3;
/// Selisih antara epoch Unix (1970) dan epoch Windows (1601) dalam satuan 100 ns.
const UNIX_TO_WINDOWS_TICKS: i64 = 116_444_736_000_000_000;

static STOP: AtomicBool = AtomicBool::new(false);
/// `None`: belum ada pembaruan. `Some(x)`: pembaruan terbaru, dengan `x` = lagu atau tidak ada lagu.
static PENDING: Mutex<Option<Option<Track>>> = Mutex::new(None);

pub fn take_update() -> Option<Option<Track>> {
    PENDING.lock().ok().and_then(|mut slot| slot.take())
}

pub fn start(window: HWND) {
    // HWND adalah pointer mentah dan tidak bisa dikirim ke thread lain, nilainya bisa.
    let target = window as usize;
    STOP.store(false, Ordering::Relaxed);
    let _ = thread::Builder::new()
        .name("music-watcher".into())
        .spawn(move || watch(target));
}

pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

/// Untuk `--smoke-test`: memastikan API media tersedia dan mengembalikan jumlah sesi.
pub fn probe() -> Result<usize, String> {
    thread::spawn(|| -> Result<usize, String> {
        init_apartment();
        let manager = open_manager().map_err(|error| error.to_string())?;
        let sessions = manager.GetSessions().map_err(|error| error.to_string())?;
        Ok(sessions.Size().unwrap_or(0) as usize)
    })
    .join()
    .unwrap_or_else(|_| Err("pembaca media berhenti tiba-tiba".into()))
}

fn init_apartment() {
    // Thread ini tidak punya jendela, jadi apartemen multithreaded sudah cukup.
    // Kegagalan diabaikan: WinRT masih bisa jalan lewat apartemen implisit.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}

fn open_manager() -> windows::core::Result<Manager> {
    Manager::RequestAsync()?.get()
}

fn watch(target: usize) {
    init_apartment();
    let mut manager: Option<Manager> = None;
    let mut sent: Option<Option<Track>> = None;
    let mut misses = 0u32;
    while !STOP.load(Ordering::Relaxed) {
        if manager.is_none() {
            // Gagal pada Windows lama atau saat layanan media belum siap; dicoba lagi nanti.
            manager = open_manager().ok();
        }
        if let Some(manager) = &manager {
            match read_current(manager) {
                Some(track) => {
                    misses = 0;
                    publish(target, &mut sent, Some(track));
                }
                None => {
                    misses = misses.saturating_add(1);
                    if misses >= MISSES_BEFORE_IDLE {
                        publish(target, &mut sent, None);
                    }
                }
            }
        }
        thread::sleep(if manager.is_some() { POLL } else { RETRY });
    }
}

fn publish(target: usize, sent: &mut Option<Option<Track>>, value: Option<Track>) {
    if sent.as_ref() == Some(&value) {
        return;
    }
    if let Ok(mut slot) = PENDING.lock() {
        *slot = Some(value.clone());
    }
    *sent = Some(value);
    // Jika jendela sudah ditutup, pengiriman gagal dan itu tidak masalah.
    unsafe {
        PostMessageW(target as HWND, WM_MUSIC, 0, 0);
    }
}

fn read_current(manager: &Manager) -> Option<Track> {
    let current = manager
        .GetCurrentSession()
        .ok()
        .and_then(|session| session.SourceAppUserModelId().ok())
        .map(|id| id.to_string_lossy());
    let sessions = manager.GetSessions().ok()?;
    // Tidak memakai `into_iter()`: implementasinya memanggil `unwrap()` dan akan
    // mematikan aplikasi (panic = "abort") jika gagal.
    let count = sessions.Size().ok()?;
    let candidates: Vec<Candidate> = (0..count)
        .filter_map(|index| sessions.GetAt(index).ok())
        .filter_map(|session| read_session(&session))
        .collect();
    choose(candidates, current.as_deref())
}

fn read_session(session: &Session) -> Option<Candidate> {
    let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
    let playing = if status == Status::Playing {
        true
    } else if status == Status::Paused {
        false
    } else {
        return None;
    };
    let properties = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = sanitize(&properties.Title().ok()?.to_string_lossy());
    if title.is_empty() {
        return None;
    }
    let mut artist = properties
        .Artist()
        .map(|text| sanitize(&text.to_string_lossy()))
        .unwrap_or_default();
    if artist.is_empty() {
        // Sebagian sumber hanya mengisi nama album.
        artist = properties
            .AlbumTitle()
            .map(|text| sanitize(&text.to_string_lossy()))
            .unwrap_or_default();
    }
    let app_id = session
        .SourceAppUserModelId()
        .map(|id| id.to_string_lossy())
        .unwrap_or_default();
    let (position_secs, duration_secs) = read_timeline(session, playing);
    Some(Candidate {
        track: Track {
            title,
            artist,
            source: friendly_source(&app_id),
            playing,
            position_secs,
            duration_secs,
        },
        app_id,
    })
}

fn read_timeline(session: &Session, playing: bool) -> (Option<u64>, Option<u64>) {
    let Ok(timeline) = session.GetTimelineProperties() else {
        return (None, None);
    };
    timeline_secs(
        timeline.StartTime().map_or(0, |time| time.Duration),
        timeline.EndTime().map_or(0, |time| time.Duration),
        timeline.Position().map_or(0, |time| time.Duration),
        timeline
            .LastUpdatedTime()
            .map_or(0, |time| time.UniversalTime),
        now_ticks(),
        playing,
    )
}

fn now_ticks() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            (elapsed.as_nanos() / 100) as i64 + UNIX_TO_WINDOWS_TICKS
        })
}
