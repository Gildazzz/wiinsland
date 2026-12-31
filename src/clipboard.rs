//! Riwayat Clipboard Windows berbasis `GetClipboardSequenceNumber()` (hemat CPU).

use crate::settings::data_dir;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
            OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
};

const MAX_ITEMS: usize = 20;
const MAX_CHARS: usize = 4000;
const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardItem {
    pub id: String,
    pub text: String,
    pub timestamp_secs: u64,
}

#[derive(Default)]
struct Store {
    items: Vec<ClipboardItem>,
    seq: u64,
}

impl Store {
    fn load() -> Self {
        let items: Vec<ClipboardItem> = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let seq = items.len() as u64 + 1;
        Self { items, seq }
    }

    fn save(&self) {
        let p = path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(j) = serde_json::to_string_pretty(&self.items) {
            let _ = std::fs::write(p, j);
        }
    }

    fn push(&mut self, raw: &str, now: u64) -> bool {
        if raw.trim().is_empty() { return false; }
        let clipped: String = raw.chars().take(MAX_CHARS).collect();
        if self.items.first().is_some_and(|f| f.text == clipped) { return false; }
        self.items.retain(|i| i.text != clipped);
        self.seq += 1;
        self.items.insert(0, ClipboardItem { id: format!("{now}-{}", self.seq), text: clipped, timestamp_secs: now });
        self.items.truncate(MAX_ITEMS);
        self.save();
        true
    }
}

fn path() -> PathBuf {
    data_dir().join("clipboard.json")
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static ENABLED: AtomicBool = AtomicBool::new(true);
static STOP: AtomicBool = AtomicBool::new(false);
static IGNORE_SEQ: AtomicU32 = AtomicU32::new(0);

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(Store::load);
    f(s)
}

pub fn set_enabled(v: bool) { ENABLED.store(v, Ordering::Relaxed); }
pub fn list() -> Vec<ClipboardItem> { with_store(|s| s.items.clone()) }

pub fn delete(id: &str) -> Vec<ClipboardItem> {
    with_store(|s| {
        s.items.retain(|i| i.id != id);
        s.save();
        s.items.clone()
    })
}

pub fn clear() -> Vec<ClipboardItem> {
    with_store(|s| {
        s.items.clear();
        s.save();
        s.items.clone()
    })
}

pub fn copy_item(id: &str) -> Result<Vec<ClipboardItem>, String> {
    let text = with_store(|s| s.items.iter().find(|i| i.id == id).map(|i| i.text.clone()))
        .ok_or_else(|| "Item tidak ditemukan".to_string())?;
    write_text(&text)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Ok(with_store(|s| { s.push(&text, now); s.items.clone() }))
}

fn read_text() -> Option<String> {
    for _ in 0..3 {
        if unsafe { OpenClipboard(None) }.is_err() {
            thread::sleep(Duration::from_millis(15));
            continue;
        }
        let out = unsafe {
            let h = GetClipboardData(CF_UNICODETEXT).ok();
            let res = h.and_then(|handle| {
                let g = HGLOBAL(handle.0);
                let ptr = GlobalLock(g) as *const u16;
                if ptr.is_null() { return None; }
                let max_u16 = (GlobalSize(g) / 2).min(MAX_CHARS + 1);
                let slice = std::slice::from_raw_parts(ptr, max_u16);
                let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                let text = String::from_utf16_lossy(&slice[..end]);
                let _ = GlobalUnlock(g);
                Some(text)
            });
            let _ = CloseClipboard();
            res
        };
        return out;
    }
    None
}

pub fn write_text(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * 2;
    let mut opened = false;
    for _ in 0..4 {
        if unsafe { OpenClipboard(None) }.is_ok() { opened = true; break; }
        thread::sleep(Duration::from_millis(20));
    }
    if !opened { return Err("Clipboard sedang dipakai".into()); }
    unsafe {
        let _ = EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| { let _ = CloseClipboard(); e.to_string() })?;
        let ptr = GlobalLock(mem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(Some(mem));
            let _ = CloseClipboard();
            return Err("Gagal mengunci memori clipboard".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(mem);
        if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            let _ = CloseClipboard();
            return Err("Gagal menyalin teks".into());
        }
        let _ = CloseClipboard();
        IGNORE_SEQ.store(GetClipboardSequenceNumber(), Ordering::Relaxed);
    }
    Ok(())
}

pub fn start(enabled: bool, on_change: impl Fn(Vec<ClipboardItem>) + Send + 'static) {
    ENABLED.store(enabled, Ordering::Relaxed);
    STOP.store(false, Ordering::Relaxed);
    let _ = thread::Builder::new()
        .name("clipboard-watcher".into())
        .spawn(move || {
            let mut last = unsafe { GetClipboardSequenceNumber() };
            while !STOP.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(500));
                let seq = unsafe { GetClipboardSequenceNumber() };
                if !ENABLED.load(Ordering::Relaxed) { last = seq; continue; }
                if seq == last { continue; }
                last = seq;
                if seq == IGNORE_SEQ.load(Ordering::Relaxed) { continue; }
                if let Some(txt) = read_text() {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let next = with_store(|s| s.push(&txt, now).then(|| s.items.clone()));
                    if let Some(items) = next {
                        on_change(items);
                    }
                }
            }
        });
}

pub fn stop() { STOP.store(true, Ordering::Relaxed); }
