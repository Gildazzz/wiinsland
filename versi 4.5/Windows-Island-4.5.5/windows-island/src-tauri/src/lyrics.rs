//! Pengambilan lirik singkat tersinkronisasi (LRC) melalui LRCLIB dengan WinHTTP
//! bawaan Windows (tanpa crate HTTP tambahan), lengkap dengan cache memori.

use crate::music::{LrcLine, parse_lrc, percent_encode};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Mutex, mpsc},
    thread,
};

const MAX_CACHE_ENTRIES: usize = 48;
const MAX_RESPONSE_BYTES: usize = 512 * 1024;

#[derive(Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
}

struct LookupJob {
    key: String,
    artist: String,
    title: String,
    duration_secs: Option<u64>,
}

pub struct LyricsService {
    tx: mpsc::Sender<LookupJob>,
    cache: std::sync::Arc<Mutex<HashMap<String, Vec<LrcLine>>>>,
}

impl LyricsService {
    pub fn start(on_lyrics: impl Fn(String, Vec<LrcLine>) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<LookupJob>();
        let cache = std::sync::Arc::new(Mutex::new(HashMap::<String, Vec<LrcLine>>::new()));
        let cache_bg = std::sync::Arc::clone(&cache);
        let _ = thread::Builder::new()
            .name("lyrics-worker".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    if let Ok(map) = cache_bg.lock() {
                        if let Some(existing) = map.get(&job.key) {
                            on_lyrics(job.key, existing.clone());
                            continue;
                        }
                    }
                    let lines = fetch_lrclib(&job.artist, &job.title, job.duration_secs)
                        .unwrap_or_default();
                    if let Ok(mut map) = cache_bg.lock() {
                        if map.len() >= MAX_CACHE_ENTRIES {
                            map.clear();
                        }
                        map.insert(job.key.clone(), lines.clone());
                    }
                    on_lyrics(job.key, lines);
                }
            });
        Self { tx, cache }
    }

    pub fn lookup_cached(&self, key: &str) -> Option<Vec<LrcLine>> {
        self.cache.lock().ok()?.get(key).cloned()
    }

    pub fn request(&self, key: String, artist: String, title: String, duration_secs: Option<u64>) {
        if artist.trim().is_empty() || title.trim().is_empty() {
            return;
        }
        if let Ok(map) = self.cache.lock() {
            if map.contains_key(&key) {
                return;
            }
        }
        let _ = self.tx.send(LookupJob {
            key,
            artist,
            title,
            duration_secs,
        });
    }
}

#[cfg(windows)]
fn fetch_lrclib(artist: &str, title: &str, duration_secs: Option<u64>) -> Option<Vec<LrcLine>> {
    let mut path = format!(
        "/api/get?artist_name={}&track_name={}",
        percent_encode(artist),
        percent_encode(title)
    );
    if let Some(dur) = duration_secs.filter(|&d| d > 0) {
        path.push_str(&format!("&duration={dur}"));
    }
    let body = http_get_utf8("lrclib.net", &path)?;
    let parsed: LrcLibResponse = serde_json::from_str(&body).ok()?;
    let synced = parsed.synced_lyrics?;
    let lines = parse_lrc(&synced);
    (!lines.is_empty()).then_some(lines)
}

#[cfg(not(windows))]
fn fetch_lrclib(_artist: &str, _title: &str, _duration_secs: Option<u64>) -> Option<Vec<LrcLine>> {
    None
}

#[cfg(windows)]
fn http_get_utf8(host: &str, path: &str) -> Option<String> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Networking::WinHttp::{
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe {
        let ua = wide("WindowsIsland/4.5");
        let session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session, 3500, 3500, 3500, 4000);

        let host_w = wide(host);
        let connect = WinHttpConnect(session, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return None;
        }

        let verb_w = wide("GET");
        let path_w = wide(path);
        let request = WinHttpOpenRequest(
            connect,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return None;
        }

        let ok = WinHttpSendRequest(request, std::ptr::null(), 0, null_mut(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(request, null_mut()) != 0;

        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let status_ok = ok
            && WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut status_code as *mut u32 as *mut _,
                &mut status_len,
                null_mut(),
            ) != 0
            && status_code == 200;

        let mut data = Vec::new();
        if status_ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(MAX_RESPONSE_BYTES.saturating_sub(data.len()));
                if to_read == 0 {
                    break;
                }
                let start = data.len();
                data.resize(start + to_read, 0);
                let mut read: u32 = 0;
                if WinHttpReadData(
                    request,
                    data[start..].as_mut_ptr() as *mut _,
                    to_read as u32,
                    &mut read,
                ) == 0
                {
                    break;
                }
                data.truncate(start + read as usize);
                if read == 0 {
                    break;
                }
            }
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);

        if data.is_empty() {
            None
        } else {
            String::from_utf8(data).ok()
        }
    }
}
