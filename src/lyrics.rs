//! Layanan lirik LRC via LRCLIB menggunakan WinHTTP (`extras::http_get_utf8`).

use crate::{
    extras::http_get_utf8,
    music::{LrcLine, parse_lrc, percent_encode},
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    thread,
};

const MAX_CACHE: usize = 48;

#[derive(Deserialize)]
struct LrcLibResp {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
}

struct Job {
    key: String,
    artist: String,
    title: String,
    duration_secs: Option<u64>,
}

pub struct LyricsService {
    tx: mpsc::Sender<Job>,
    cache: Arc<Mutex<HashMap<String, Vec<LrcLine>>>>,
}

impl LyricsService {
    pub fn start(on_result: impl Fn(String, Vec<LrcLine>) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let cache = Arc::new(Mutex::new(HashMap::<String, Vec<LrcLine>>::new()));
        let bg = Arc::clone(&cache);
        let _ = thread::Builder::new()
            .name("lyrics-worker".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    if let Ok(map) = bg.lock() {
                        if let Some(lines) = map.get(&job.key) {
                            on_result(job.key, lines.clone());
                            continue;
                        }
                    }
                    let mut path = format!(
                        "/api/get?artist_name={}&track_name={}",
                        percent_encode(&job.artist),
                        percent_encode(&job.title)
                    );
                    if let Some(dur) = job.duration_secs.filter(|&d| d > 0) {
                        path.push_str(&format!("&duration={dur}"));
                    }
                    let lines = http_get_utf8("lrclib.net", &path)
                        .and_then(|body| serde_json::from_str::<LrcLibResp>(&body).ok())
                        .and_then(|r| r.synced_lyrics)
                        .map(|raw| parse_lrc(&raw))
                        .unwrap_or_default();
                    if let Ok(mut map) = bg.lock() {
                        if map.len() >= MAX_CACHE {
                            map.clear();
                        }
                        map.insert(job.key.clone(), lines.clone());
                    }
                    on_result(job.key, lines);
                }
            });
        Self { tx, cache }
    }

    pub fn lookup_cached(&self, key: &str) -> Option<Vec<LrcLine>> {
        self.cache.lock().ok()?.get(key).cloned()
    }

    pub fn request(&self, key: String, artist: String, title: String, duration_secs: Option<u64>) {
        if artist.trim().is_empty() || title.trim().is_empty() { return; }
        if let Ok(map) = self.cache.lock() {
            if map.contains_key(&key) { return; }
        }
        let _ = self.tx.send(Job { key, artist, title, duration_secs });
    }
}
