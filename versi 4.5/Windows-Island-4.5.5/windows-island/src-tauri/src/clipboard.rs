//! Riwayat Clipboard Windows berbasis `GetClipboardSequenceNumber()` (hemat CPU).
//! Menyimpan hingga 20 entri teks unik di `%LOCALAPPDATA%\WindowsIsland\clipboard.json`.

use crate::model::data_dir;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MAX_ITEMS: usize = 20;
const MAX_CHARS: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardItem {
    pub id: String,
    pub text: String,
    pub timestamp_secs: u64,
}

#[derive(Default)]
pub struct ClipboardStore {
    items: Vec<ClipboardItem>,
    next_seq: u64,
}

impl ClipboardStore {
    pub fn load_from(path: &Path) -> Self {
        let items: Vec<ClipboardItem> = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let next_seq = items.len() as u64 + 1;
        Self { items, next_seq }
    }

    pub fn save_to(&self, path: &Path) {
        let Some(parent) = path.parent() else {
            return;
        };
        if std::fs::create_dir_all(parent).is_ok() {
            if let Ok(json) = serde_json::to_string_pretty(&self.items) {
                let _ = std::fs::write(path, json);
            }
        }
    }

    pub fn items(&self) -> Vec<ClipboardItem> {
        self.items.clone()
    }

    pub fn push(&mut self, raw: &str, now_secs: u64) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let clipped: String = raw.chars().take(MAX_CHARS).collect();
        if self.items.first().is_some_and(|first| first.text == clipped) {
            return false;
        }
        self.items.retain(|item| item.text != clipped);
        self.next_seq = self.next_seq.saturating_add(1);
        let id = format!("{now_secs}-{}", self.next_seq);
        self.items.insert(
            0,
            ClipboardItem {
                id,
                text: clipped,
                timestamp_secs: now_secs,
            },
        );
        self.items.truncate(MAX_ITEMS);
        true
    }

    pub fn get_text(&self, id: &str) -> Option<String> {
        self.items.iter().find(|i| i.id == id).map(|i| i.text.clone())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

fn storage_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("clipboard.json"))
}

static STORE: Mutex<Option<ClipboardStore>> = Mutex::new(None);
static ENABLED: AtomicBool = AtomicBool::new(true);
static STOP: AtomicBool = AtomicBool::new(false);
static IGNORE_SEQ: AtomicU32 = AtomicU32::new(0);

fn with_store<R>(f: impl FnOnce(&mut ClipboardStore) -> R) -> R {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let store = guard.get_or_insert_with(|| {
        storage_path().map_or_else(ClipboardStore::default, |p| ClipboardStore::load_from(&p))
    });
    f(store)
}

fn persist(store: &ClipboardStore) {
    if let Some(path) = storage_path() {
        store.save_to(&path);
    }
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn list() -> Vec<ClipboardItem> {
    with_store(|s| s.items())
}

pub fn copy_item(id: &str) -> Result<Vec<ClipboardItem>, String> {
    let text = with_store(|s| s.get_text(id))
        .ok_or_else(|| "Item clipboard tidak ditemukan".to_string())?;
    write_clipboard_text(&text)?;
    let now = now_secs();
    let updated = with_store(|s| {
        s.push(&text, now);
        persist(s);
        s.items()
    });
    Ok(updated)
}

pub fn delete_item(id: &str) -> Vec<ClipboardItem> {
    with_store(|s| {
        if s.remove(id) {
            persist(s);
        }
        s.items()
    })
}

pub fn clear_all() -> Vec<ClipboardItem> {
    with_store(|s| {
        s.clear();
        persist(s);
        s.items()
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(windows)]
fn clipboard_seq() -> u32 {
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

#[cfg(not(windows))]
fn clipboard_seq() -> u32 {
    0
}

#[cfg(windows)]
fn read_clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    };
    const CF_UNICODETEXT: u32 = 13;

    for _ in 0..3 {
        let opened = unsafe { OpenClipboard(std::ptr::null_mut()) != 0 };
        if !opened {
            thread::sleep(Duration::from_millis(15));
            continue;
        }
        let result = unsafe {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                None
            } else {
                let ptr = GlobalLock(handle) as *const u16;
                if ptr.is_null() {
                    None
                } else {
                    let bytes = GlobalSize(handle);
                    let max_u16 = (bytes / 2).min(MAX_CHARS + 1);
                    let slice = std::slice::from_raw_parts(ptr, max_u16);
                    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    let text = String::from_utf16_lossy(&slice[..end]);
                    GlobalUnlock(handle);
                    Some(text)
                }
            }
        };
        unsafe {
            CloseClipboard();
        }
        return result;
    }
    None
}

#[cfg(not(windows))]
fn read_clipboard_text() -> Option<String> {
    None
}

#[cfg(windows)]
pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    const CF_UNICODETEXT: u32 = 13;

    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let byte_len = wide.len() * 2;
    let mut opened = false;
    for _ in 0..4 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) != 0 } {
            opened = true;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    if !opened {
        return Err("Clipboard sedang dipakai aplikasi lain".into());
    }
    unsafe {
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if mem.is_null() {
            CloseClipboard();
            return Err("Gagal mengalokasikan memori clipboard".into());
        }
        let ptr = GlobalLock(mem) as *mut u16;
        if ptr.is_null() {
            GlobalFree(mem);
            CloseClipboard();
            return Err("Gagal mengunci memori clipboard".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(mem);
        if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
            GlobalFree(mem);
            CloseClipboard();
            return Err("Gagal menyalin teks ke clipboard".into());
        }
        CloseClipboard();
    }
    IGNORE_SEQ.store(clipboard_seq(), Ordering::Relaxed);
    Ok(())
}

#[cfg(not(windows))]
pub fn write_clipboard_text(_text: &str) -> Result<(), String> {
    Err("Clipboard hanya tersedia di Windows".into())
}

pub fn start(enabled_initial: bool, on_change: impl Fn(Vec<ClipboardItem>) + Send + 'static) {
    ENABLED.store(enabled_initial, Ordering::Relaxed);
    STOP.store(false, Ordering::Relaxed);
    let _ = thread::Builder::new()
        .name("clipboard-watcher".into())
        .spawn(move || {
            let mut last_seq = clipboard_seq();
            while !STOP.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(500));
                if !ENABLED.load(Ordering::Relaxed) {
                    last_seq = clipboard_seq();
                    continue;
                }
                let seq = clipboard_seq();
                if seq == last_seq {
                    continue;
                }
                last_seq = seq;
                if seq == IGNORE_SEQ.load(Ordering::Relaxed) {
                    continue;
                }
                if let Some(text) = read_clipboard_text() {
                    let now = now_secs();
                    let changed = with_store(|s| {
                        let added = s.push(&text, now);
                        if added {
                            persist(s);
                        }
                        added.then(|| s.items())
                    });
                    if let Some(items) = changed {
                        on_change(items);
                    }
                }
            }
        });
}

pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_caps_and_deletes_history() {
        let mut store = ClipboardStore::default();
        assert!(!store.push("   ", 1));
        assert!(store.push("Pertama", 10));
        assert!(store.push("Kedua", 11));
        assert!(!store.push("Kedua", 12));
        assert!(store.push("Pertama", 13));
        assert_eq!(store.items().len(), 2);
        assert_eq!(store.items()[0].text, "Pertama");

        let first_id = store.items()[0].id.clone();
        assert!(store.remove(&first_id));
        assert_eq!(store.items().len(), 1);
        store.clear();
        assert!(store.items().is_empty());

        for i in 0..30 {
            store.push(&format!("Item {i}"), 100 + i);
        }
        assert_eq!(store.items().len(), MAX_ITEMS);
    }
}
