//! Pembaca & kontrol sesi media Windows (SMTC), mengembalikan byte thumbnail mentah
//! agar langsung didekode ke bitmap Direct2D menggunakan WIC.

use crate::music::{
    Candidate, MAX_THUMBNAIL_BYTES, Track, choose_index, friendly_source, sanitize, timeline_secs,
};
use std::{
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    Foundation::IAsyncOperation,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProperties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{DataReader, IRandomAccessStreamWithContentType},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::Interface,
};

const POLL: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(10);
const MISSES_BEFORE_IDLE: u32 = 3;
const MAX_THUMB_RETRIES: u32 = 5;
const UNIX_TO_WINDOWS_TICKS: i64 = 116_444_736_000_000_000;

#[derive(Clone, Copy, Debug)]
pub enum MediaAction {
    Previous,
    TogglePlayPause,
    Next,
    SeekTicks(i64),
    Refresh,
    Stop,
}

static CONTROL_TX: Mutex<Option<mpsc::Sender<MediaAction>>> = Mutex::new(None);

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn start(
    on_track: impl Fn(Option<Track>) + Send + 'static,
    on_thumb: impl Fn(Option<Vec<u8>>) + Send + 'static,
) {
    let (tx, rx) = mpsc::channel();
    if let Ok(mut g) = CONTROL_TX.lock() {
        *g = Some(tx);
    }
    let _ = thread::Builder::new()
        .name("media-watcher".into())
        .spawn(move || watch(rx, on_track, on_thumb));
}

pub fn stop() {
    if let Ok(mut g) = CONTROL_TX.lock() {
        if let Some(tx) = g.take() {
            let _ = tx.send(MediaAction::Stop);
        }
    }
}

pub fn send_action(action: MediaAction) -> Result<(), String> {
    let res = match action {
        MediaAction::Refresh | MediaAction::Stop => Ok(()),
        other => {
            unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
            let manager = Manager::RequestAsync()
                .map_err(|e| e.to_string())?
                .get()
                .map_err(|e| e.to_string())?;
            let session = pick_session(&manager).ok_or_else(|| "Tidak ada pemutar aktif".to_string())?;
            let ok = match other {
                MediaAction::Previous => session.TrySkipPreviousAsync().ok().and_then(|o| o.get().ok()).unwrap_or(false),
                MediaAction::TogglePlayPause => session.TryTogglePlayPauseAsync().ok().and_then(|o| o.get().ok()).unwrap_or(false),
                MediaAction::Next => session.TrySkipNextAsync().ok().and_then(|o| o.get().ok()).unwrap_or(false),
                MediaAction::SeekTicks(t) => session.TryChangePlaybackPositionAsync(t).ok().and_then(|o| o.get().ok()).unwrap_or(false),
                _ => true,
            };
            if ok { Ok(()) } else { Err("Kontrol tidak didukung pemutar".into()) }
        }
    };
    if let Ok(g) = CONTROL_TX.lock() {
        if let Some(tx) = g.as_ref() {
            let _ = tx.send(MediaAction::Refresh);
        }
    }
    res
}

pub fn probe() -> Result<usize, String> {
    thread::spawn(|| {
        unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
        let m = Manager::RequestAsync().map_err(|e| e.to_string())?.get().map_err(|e| e.to_string())?;
        let s = m.GetSessions().map_err(|e| e.to_string())?;
        Ok(s.Size().unwrap_or(0) as usize)
    })
    .join()
    .unwrap_or_else(|_| Err("probe berhenti".into()))
}

fn watch(
    rx: mpsc::Receiver<MediaAction>,
    on_track: impl Fn(Option<Track>),
    on_thumb: impl Fn(Option<Vec<u8>>),
) {
    unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
    let mut manager: Option<Manager> = None;
    let mut sent_track: Option<Option<Track>> = None;
    let mut thumb_key: Option<(String, String, String)> = None;
    let mut thumb_ready = false;
    let mut thumb_retries = 0u32;
    let mut sent_sig: Option<(u64, usize)> = None;
    let mut misses = 0u32;

    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync().ok().and_then(|op| op.get().ok());
        }
        if let Some(mgr) = &manager {
            match read_current(mgr) {
                Some((app_id, track, props)) => {
                    misses = 0;
                    let key = (app_id, track.title.clone(), track.artist.clone());
                    if sent_track.as_ref() != Some(&Some(track.clone())) {
                        sent_track = Some(Some(track.clone()));
                        on_track(Some(track));
                    }
                    let changed = thumb_key.as_ref() != Some(&key);
                    if changed {
                        thumb_key = Some(key);
                        thumb_ready = false;
                        thumb_retries = 0;
                    }
                    if !thumb_ready && thumb_retries < MAX_THUMB_RETRIES {
                        thumb_retries += 1;
                        match read_thumbnail_bytes(&props) {
                            Some(bytes) => {
                                thumb_ready = true;
                                let sig = (fnv1a_64(&bytes), bytes.len());
                                if sent_sig != Some(sig) {
                                    sent_sig = Some(sig);
                                    on_thumb(Some(bytes));
                                }
                            }
                            None if changed && sent_sig.take().is_some() => {
                                on_thumb(None);
                            }
                            None => {}
                        }
                    }
                }
                None => {
                    misses = misses.saturating_add(1);
                    if misses >= MISSES_BEFORE_IDLE {
                        if sent_track.as_ref() != Some(&None) {
                            sent_track = Some(None);
                            on_track(None);
                        }
                        thumb_key = None;
                        thumb_ready = false;
                        thumb_retries = 0;
                        if sent_sig.take().is_some() {
                            on_thumb(None);
                        }
                    }
                }
            }
        }
        let wait = if manager.is_some() { POLL } else { RETRY };
        match rx.recv_timeout(wait) {
            Ok(MediaAction::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(MediaAction::Refresh) => thread::sleep(Duration::from_millis(100)),
            _ => {}
        }
    }
}

fn pick_session(manager: &Manager) -> Option<Session> {
    let current = manager
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|id| id.to_string_lossy());
    let sessions = manager.GetSessions().ok()?;
    let count = sessions.Size().ok()?;
    let mut candidates = Vec::new();
    let mut list = Vec::new();
    for i in 0..count {
        if let Ok(s) = sessions.GetAt(i) {
            if let Some((c, _)) = read_session(&s) {
                candidates.push(c);
                list.push(s);
            }
        }
    }
    let idx = choose_index(&candidates, current.as_deref())?;
    Some(list.swap_remove(idx))
}

fn read_current(manager: &Manager) -> Option<(String, Track, MediaProperties)> {
    let current = manager
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|id| id.to_string_lossy());
    let sessions = manager.GetSessions().ok()?;
    let count = sessions.Size().ok()?;
    let mut candidates = Vec::new();
    let mut props = Vec::new();
    for i in 0..count {
        if let Ok(s) = sessions.GetAt(i) {
            if let Some((c, p)) = read_session(&s) {
                candidates.push(c);
                props.push(p);
            }
        }
    }
    let idx = choose_index(&candidates, current.as_deref())?;
    let c = candidates.swap_remove(idx);
    let p = props.swap_remove(idx);
    Some((c.app_id, c.track, p))
}

fn read_session(session: &Session) -> Option<(Candidate, MediaProperties)> {
    let info = session.GetPlaybackInfo().ok()?;
    let status = info.PlaybackStatus().ok()?;
    let playing = if status == Status::Playing {
        true
    } else if status == Status::Paused {
        false
    } else {
        return None;
    };
    let controls = info.Controls().ok();
    let can_previous = controls.as_ref().and_then(|c| c.IsPreviousEnabled().ok()).unwrap_or(true);
    let can_play_pause = controls.as_ref().and_then(|c| c.IsPlayPauseToggleEnabled().ok()).unwrap_or(true);
    let can_next = controls.as_ref().and_then(|c| c.IsNextEnabled().ok()).unwrap_or(true);
    let can_seek = controls.as_ref().and_then(|c| c.IsPlaybackPositionEnabled().ok()).unwrap_or(false);

    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = sanitize(&props.Title().ok()?.to_string_lossy());
    if title.is_empty() { return None; }
    let mut artist = props.Artist().map(|t| sanitize(&t.to_string_lossy())).unwrap_or_default();
    if artist.is_empty() {
        artist = props.AlbumTitle().map(|t| sanitize(&t.to_string_lossy())).unwrap_or_default();
    }
    let app_id = session.SourceAppUserModelId().map(|t| t.to_string_lossy()).unwrap_or_default();
    let (pos, dur, start_ticks) = match session.GetTimelineProperties() {
        Ok(tl) => {
            let st = tl.StartTime().map_or(0, |t| t.Duration);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |e| (e.as_nanos() / 100) as i64 + UNIX_TO_WINDOWS_TICKS);
            let (p, d) = timeline_secs(
                st,
                tl.EndTime().map_or(0, |t| t.Duration),
                tl.Position().map_or(0, |t| t.Duration),
                tl.LastUpdatedTime().map_or(0, |t| t.UniversalTime),
                now,
                playing,
            );
            (p, d, st)
        }
        Err(_) => (None, None, 0),
    };
    Some((
        Candidate {
            track: Track {
                title,
                artist,
                source: friendly_source(&app_id),
                playing,
                position_secs: pos,
                duration_secs: dur,
                start_ticks,
                can_previous,
                can_play_pause,
                can_next,
                can_seek: can_seek && dur.is_some_and(|d| d > 0),
            },
            app_id,
        },
        props,
    ))
}

fn read_thumbnail_bytes(props: &MediaProperties) -> Option<Vec<u8>> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream: IRandomAccessStreamWithContentType = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_THUMBNAIL_BYTES as u64 {
        let _ = stream.Close();
        return None;
    }
    let count = u32::try_from(size).ok()?;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let op: Option<IAsyncOperation<u32>> = reader.LoadAsync(count).ok().and_then(|o| o.cast().ok());
    let loaded = match op.and_then(|o| o.get().ok()) {
        Some(n) if n > 0 => n,
        _ => {
            let _ = reader.DetachStream();
            let _ = reader.Close();
            let _ = stream.Close();
            return None;
        }
    };
    let mut bytes = vec![0u8; loaded as usize];
    let ok = reader.ReadBytes(&mut bytes).is_ok();
    let _ = reader.DetachStream();
    let _ = reader.Close();
    let _ = stream.Close();
    ok.then_some(bytes)
}
