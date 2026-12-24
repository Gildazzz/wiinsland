//! Membaca lagu yang sedang diputar lewat System Media Transport Controls (SMTC).
//!
//! Windows mengumpulkan "sesi media" dari semua pemutar yang mendaftarkannya:
//! aplikasi Spotify, Chrome/Edge/Firefox (YouTube, Spotify Web, dan situs lain),
//! Media Player, VLC, serta pemutar offline lain. Itu sebabnya satu API ini
//! mencakup lagu online dan offline. Tidak ada audio, kata sandi, atau akun yang
//! disentuh; hanya judul, artis, status, posisi, serta gambar album/thumbnail
//! yang juga tampil di kontrol media Windows.
//!
//! Pembacaan berjalan di thread sendiri supaya aplikasi tidak pernah menunggu.
//! Profil rilis memakai `panic = "abort"`, jadi kode di sini tidak boleh panic.

pub use imp::{probe, start, stop};

#[cfg(windows)]
mod imp {
    use crate::music::{
        Candidate, MAX_THUMBNAIL_BYTES, Track, choose_index, friendly_source, sanitize,
        thumbnail_data_url, timeline_secs,
    };
    use std::{
        sync::atomic::{AtomicBool, Ordering},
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
    /// Sesi bisa hilang sekejap saat pindah lagu. Status "tidak ada lagu" baru
    /// dikirim setelah beberapa pembacaan kosong berturut-turut agar tampilan tidak berkedip.
    const MISSES_BEFORE_IDLE: u32 = 3;
    /// Beberapa pemutar (terutama browser) mengirim judul lebih dulu lalu thumbnail
    /// menyusul sejenak kemudian. Jika thumbnail belum siap, dicoba lagi beberapa kali.
    const MAX_THUMB_RETRIES: u32 = 5;
    /// Selisih antara epoch Unix (1970) dan epoch Windows (1601) dalam satuan 100 ns.
    const UNIX_TO_WINDOWS_TICKS: i64 = 116_444_736_000_000_000;

    static STOP: AtomicBool = AtomicBool::new(false);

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
                    // Saat lagu berganti dan thumbnail lagu baru belum siap, hapus
                    // gambar lama segera supaya tidak menampilkan sampul lagu sebelumnya.
                    if changed && self.sent_signature.take().is_some() {
                        on_thumbnail(None);
                    }
                }
            }
        }
    }

    /// Hash ringan (FNV-1a 64-bit) untuk menghindari pengiriman ulang thumbnail yang identik.
    fn fnv1a_64(bytes: &[u8]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    /// Memulai thread pembaca.
    /// - `on_track(Some(lagu))` dipanggil saat lagu atau posisinya berubah,
    ///   `on_track(None)` saat tidak ada lagu lagi.
    /// - `on_thumbnail(Some(data_url))` dipanggil hanya saat gambar album / thumbnail berubah.
    pub fn start(
        on_track: impl Fn(Option<Track>) + Send + 'static,
        on_thumbnail: impl Fn(Option<String>) + Send + 'static,
    ) {
        STOP.store(false, Ordering::Relaxed);
        let _ = thread::Builder::new()
            .name("music-watcher".into())
            .spawn(move || watch(on_track, on_thumbnail));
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

    fn watch(on_track: impl Fn(Option<Track>), on_thumbnail: impl Fn(Option<String>)) {
        init_apartment();
        let mut manager: Option<Manager> = None;
        let mut sent_track: Option<Option<Track>> = None;
        let mut thumb_cache = ThumbCache::new();
        let mut misses = 0u32;
        while !STOP.load(Ordering::Relaxed) {
            if manager.is_none() {
                // Gagal pada Windows lama atau saat layanan media belum siap; dicoba lagi nanti.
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
            thread::sleep(if manager.is_some() { POLL } else { RETRY });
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

    fn read_current(manager: &Manager) -> Option<(String, Track, MediaProperties)> {
        let current = manager
            .GetCurrentSession()
            .ok()
            .and_then(|session| session.SourceAppUserModelId().ok())
            .map(|id| id.to_string_lossy());
        let sessions = manager.GetSessions().ok()?;
        // Tidak memakai `into_iter()`: implementasinya memanggil `unwrap()` dan akan
        // mematikan aplikasi (panic = "abort") jika gagal.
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
        Some((
            Candidate {
                track: Track {
                    title,
                    artist,
                    source: friendly_source(&app_id),
                    playing,
                    position_secs,
                    duration_secs,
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
}

/// Sistem selain Windows tidak punya kontrol media ini. Bagian ini hanya ada
/// supaya proyek bisa dikompilasi dan diuji di sana; tidak ada lagu yang terbaca.
#[cfg(not(windows))]
mod imp {
    use crate::music::Track;

    pub fn start(
        _on_track: impl Fn(Option<Track>) + Send + 'static,
        _on_thumbnail: impl Fn(Option<String>) + Send + 'static,
    ) {
    }

    pub fn stop() {}

    pub fn probe() -> Result<usize, String> {
        Err("hanya tersedia di Windows".into())
    }
}
