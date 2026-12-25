//! Membaca dan mengontrol lagu yang sedang diputar lewat System Media Transport Controls (SMTC).

pub use imp::{MediaAction, probe, send_action, start, stop};

#[cfg(windows)]
mod imp {
    use crate::music::{
        Candidate, MAX_THUMBNAIL_BYTES, Track, choose_index, friendly_source, sanitize,
        thumbnail_data_url, timeline_secs,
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

    type ThumbKey = (String, String, String);

    struct ThumbCache {
        key: Option<ThumbKey>,
        ready: bool,
        retries: u32,
        sent_signature: Option<(u64, usize)>,
    }

    impl ThumbCache {
        fn new() -> Self {
            Self {
                key: None,
                ready: false,
                retries: 0,
                sent_signature: None,
            }
        }

        fn clear(&mut self, on_thumbnail: &impl Fn(Option<String>)) {
            self.key = None;
            self.ready = false;
            self.retries = 0;
            if self.sent_signature.take().is_some() {
                on_thumbnail(None);
            }
        }

        fn update(
            &mut self,
            key: ThumbKey,
            properties: &MediaProperties,
            on_thumbnail: &impl Fn(Option<String>),
        ) {
            let changed = self.key.as_ref() != Some(&key);
            if changed {
                self.key = Some(key);
                self.ready = false;
                self.retries = 0;
            }
            if self.ready || self.retries >= MAX_THUMB_RETRIES {
                return;
            }
            self.retries = self.retries.saturating_add(1);
            match read_thumbnail(properties) {
                Some((bytes, content_type)) => {
                    let signature = (fnv1a_64(&bytes), bytes.len());
                    if let Some(data_url) = thumbnail_data_url(&bytes, &content_type) {
                        self.ready = true;
                        if self.sent_signature != Some(signature) {
                            self.sent_signature = Some(signature);
                            on_thumbnail(Some(data_url));
                        }
                    } else if changed && self.sent_signature.take().is_some() {
                        on_thumbnail(None);
                    }
                }
                None => {
                    if changed && self.sent_signature.take().is_some() {
                        on_thumbnail(None);
                    }
                }
            }
        }
    }

    fn fnv1a_64(bytes: &[u8]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    pub fn start(
        on_track: impl Fn(Option<Track>) + Send + 'static,
        on_thumbnail: impl Fn(Option<String>) + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut guard) = CONTROL_TX.lock() {
            *guard = Some(tx);
        }
        let _ = thread::Builder::new()
            .name("music-watcher".into())
            .spawn(move || watch(rx, on_track, on_thumbnail));
    }

    pub fn stop() {
        if let Ok(mut guard) = CONTROL_TX.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(MediaAction::Stop);
            }
        }
    }

    /// Menjalankan aksi kontrol media langsung di thread WinRT MTA (responsif tanpa tunggu polling).
    pub fn send_action(action: MediaAction) -> Result<(), String> {
        let action_result = match action {
            MediaAction::Refresh | MediaAction::Stop => Ok(()),
            other => {
                init_apartment();
                let manager = open_manager()
                    .map_err(|e| format!("Layanan kontrol media tidak tersedia: {e}"))?;
                let session = pick_session(&manager)
                    .ok_or_else(|| "Tidak ada pemutar media aktif".to_string())?;
                match other {
                    MediaAction::Previous => {
                        let ok = session
                            .TrySkipPreviousAsync()
                            .map_err(|e| format!("Tidak dapat pindah ke lagu sebelumnya: {e}"))?
                            .get()
                            .unwrap_or(false);
                        if !ok {
                            return Err("Pemutar tidak mendukung tombol Previous saat ini".into());
                        }
                        Ok(())
                    }
                    MediaAction::TogglePlayPause => {
                        let ok = session
                            .TryTogglePlayPauseAsync()
                            .map_err(|e| format!("Tidak dapat mengubah status putar: {e}"))?
                            .get()
                            .unwrap_or(false);
                        if !ok {
                            return Err("Pemutar tidak mendukung Play/Pause saat ini".into());
                        }
                        Ok(())
                    }
                    MediaAction::Next => {
                        let ok = session
                            .TrySkipNextAsync()
                            .map_err(|e| format!("Tidak dapat pindah ke lagu berikutnya: {e}"))?
                            .get()
                            .unwrap_or(false);
                        if !ok {
                            return Err("Pemutar tidak mendukung tombol Next saat ini".into());
                        }
                        Ok(())
                    }
                    MediaAction::SeekTicks(ticks) => {
                        let ok = session
                            .TryChangePlaybackPositionAsync(ticks)
                            .map_err(|e| format!("Tidak dapat menggeser posisi lagu: {e}"))?
                            .get()
                            .unwrap_or(false);
                        if !ok {
                            return Err("Pemutar tidak mendukung seek pada media ini".into());
                        }
                        Ok(())
                    }
                    MediaAction::Refresh | MediaAction::Stop => Ok(()),
                }
            }
        };

        if let Ok(guard) = CONTROL_TX.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(MediaAction::Refresh);
            }
        }
        action_result
    }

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
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }

    fn open_manager() -> windows::core::Result<Manager> {
        Manager::RequestAsync()?.get()
    }

    fn watch(
        rx: mpsc::Receiver<MediaAction>,
        on_track: impl Fn(Option<Track>),
        on_thumbnail: impl Fn(Option<String>),
    ) {
        init_apartment();
        let mut manager: Option<Manager> = None;
        let mut sent_track: Option<Option<Track>> = None;
        let mut thumb_cache = ThumbCache::new();
        let mut misses = 0u32;
        loop {
            if manager.is_none() {
                manager = open_manager().ok();
            }
            if let Some(manager) = &manager {
                match read_current(manager) {
                    Some((app_id, track, properties)) => {
                        misses = 0;
                        let key = (app_id, track.title.clone(), track.artist.clone());
                        publish(&on_track, &mut sent_track, Some(track));
                        thumb_cache.update(key, &properties, &on_thumbnail);
                    }
                    None => {
                        misses = misses.saturating_add(1);
                        if misses >= MISSES_BEFORE_IDLE {
                            publish(&on_track, &mut sent_track, None);
                            thumb_cache.clear(&on_thumbnail);
                        }
                    }
                }
            }
            let wait = if manager.is_some() { POLL } else { RETRY };
            match rx.recv_timeout(wait) {
                Ok(MediaAction::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(MediaAction::Refresh) => {
                    // Tunggu singkat agar pemutar selesai memperbarui metadata setelah tombol ditekan.
                    thread::sleep(Duration::from_millis(120));
                    while let Ok(msg) = rx.try_recv() {
                        if matches!(msg, MediaAction::Stop) {
                            return;
                        }
                    }
                }
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn publish(
        on_track: &impl Fn(Option<Track>),
        sent: &mut Option<Option<Track>>,
        value: Option<Track>,
    ) {
        if sent.as_ref() == Some(&value) {
            return;
        }
        *sent = Some(value.clone());
        on_track(value);
    }

    fn pick_session(manager: &Manager) -> Option<Session> {
        let current = manager
            .GetCurrentSession()
            .ok()
            .and_then(|session| session.SourceAppUserModelId().ok())
            .map(|id| id.to_string_lossy());
        let sessions = manager.GetSessions().ok()?;
        let count = sessions.Size().ok()?;
        let mut candidates = Vec::new();
        let mut session_list = Vec::new();
        for index in 0..count {
            if let Ok(session) = sessions.GetAt(index) {
                if let Some((candidate, _)) = read_session(&session) {
                    candidates.push(candidate);
                    session_list.push(session);
                }
            }
        }
        let chosen = choose_index(&candidates, current.as_deref())?;
        Some(session_list.swap_remove(chosen))
    }

    fn read_current(manager: &Manager) -> Option<(String, Track, MediaProperties)> {
        let current = manager
            .GetCurrentSession()
            .ok()
            .and_then(|session| session.SourceAppUserModelId().ok())
            .map(|id| id.to_string_lossy());
        let sessions = manager.GetSessions().ok()?;
        let count = sessions.Size().ok()?;
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut props_list: Vec<MediaProperties> = Vec::new();
        for index in 0..count {
            if let Ok(session) = sessions.GetAt(index) {
                if let Some((candidate, properties)) = read_session(&session) {
                    candidates.push(candidate);
                    props_list.push(properties);
                }
            }
        }
        let chosen = choose_index(&candidates, current.as_deref())?;
        let candidate = candidates.swap_remove(chosen);
        let properties = props_list.swap_remove(chosen);
        Some((candidate.app_id, candidate.track, properties))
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
        let can_previous = controls
            .as_ref()
            .and_then(|c| c.IsPreviousEnabled().ok())
            .unwrap_or(true);
        let can_play_pause = controls
            .as_ref()
            .and_then(|c| c.IsPlayPauseToggleEnabled().ok())
            .unwrap_or(true);
        let can_next = controls
            .as_ref()
            .and_then(|c| c.IsNextEnabled().ok())
            .unwrap_or(true);
        let can_seek = controls
            .as_ref()
            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
            .unwrap_or(false);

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
            artist = properties
                .AlbumTitle()
                .map(|text| sanitize(&text.to_string_lossy()))
                .unwrap_or_default();
        }
        let app_id = session
            .SourceAppUserModelId()
            .map(|id| id.to_string_lossy())
            .unwrap_or_default();
        let (position_secs, duration_secs, start_ticks) = read_timeline(session, playing);
        let effective_can_seek = can_seek && duration_secs.is_some_and(|d| d > 0);
        Some((
            Candidate {
                track: Track {
                    title,
                    artist,
                    source: friendly_source(&app_id),
                    playing,
                    position_secs,
                    duration_secs,
                    start_ticks,
                    can_previous,
                    can_play_pause,
                    can_next,
                    can_seek: effective_can_seek,
                },
                app_id,
            },
            properties,
        ))
    }

    fn read_thumbnail(properties: &MediaProperties) -> Option<(Vec<u8>, String)> {
        let thumb_ref = properties.Thumbnail().ok()?;
        let stream: IRandomAccessStreamWithContentType =
            thumb_ref.OpenReadAsync().ok()?.get().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > MAX_THUMBNAIL_BYTES as u64 {
            let _ = stream.Close();
            return None;
        }
        let count = u32::try_from(size).ok()?;
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        let load_op: Option<IAsyncOperation<u32>> =
            reader.LoadAsync(count).ok().and_then(|op| op.cast().ok());
        let loaded = match load_op.and_then(|op| op.get().ok()) {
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
        let content_type = stream
            .ContentType()
            .ok()
            .map(|text| text.to_string_lossy())
            .unwrap_or_default();
        let _ = reader.DetachStream();
        let _ = reader.Close();
        let _ = stream.Close();
        ok.then_some((bytes, content_type))
    }

    fn read_timeline(session: &Session, playing: bool) -> (Option<u64>, Option<u64>, i64) {
        let Ok(timeline) = session.GetTimelineProperties() else {
            return (None, None, 0);
        };
        let start = timeline.StartTime().map_or(0, |time| time.Duration);
        let (pos, dur) = timeline_secs(
            start,
            timeline.EndTime().map_or(0, |time| time.Duration),
            timeline.Position().map_or(0, |time| time.Duration),
            timeline
                .LastUpdatedTime()
                .map_or(0, |time| time.UniversalTime),
            now_ticks(),
            playing,
        );
        (pos, dur, start)
    }

    fn now_ticks() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                (elapsed.as_nanos() / 100) as i64 + UNIX_TO_WINDOWS_TICKS
            })
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::music::Track;

    #[derive(Clone, Copy, Debug)]
    pub enum MediaAction {
        Previous,
        TogglePlayPause,
        Next,
        SeekTicks(i64),
        Refresh,
        Stop,
    }

    pub fn start(
        _on_track: impl Fn(Option<Track>) + Send + 'static,
        _on_thumbnail: impl Fn(Option<String>) + Send + 'static,
    ) {
    }

    pub fn stop() {}

    pub fn send_action(_action: MediaAction) -> Result<(), String> {
        Err("Kontrol media hanya tersedia di Windows".into())
    }

    pub fn probe() -> Result<usize, String> {
        Err("hanya tersedia di Windows".into())
    }
}
