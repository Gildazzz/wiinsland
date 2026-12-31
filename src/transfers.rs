//! Pemantau unduhan aktif nyata dari browser (`.crdownload`, `.part`, `.download`)
//! pada folder Downloads pengguna. Tidak pernah menampilkan persentase palsu bila ukuran
//! total tidak disediakan oleh browser.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::Instant,
};

#[derive(Clone, Debug, PartialEq)]
pub struct TransferItem {
    pub name: String,
    pub bytes: u64,
    pub speed_bps: f64,
    pub done: bool,
    pub failed: bool,
}

pub struct TransferMonitor {
    dir: Option<PathBuf>,
    prev_sizes: HashMap<String, (u64, Instant)>,
    pub active: Vec<TransferItem>,
    pub recent_done: Option<(String, bool, Instant)>, // (name, failed, when)
}

impl TransferMonitor {
    pub fn new() -> Self {
        let dir = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Downloads"))
            .filter(|p| p.is_dir());
        Self {
            dir,
            prev_sizes: HashMap::new(),
            active: Vec::new(),
            recent_done: None,
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(ref dir) = self.dir else {
            return false;
        };
        let now = Instant::now();
        let mut seen = HashMap::new();
        let mut list = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_string();
                let lower = fname.to_ascii_lowercase();
                let is_partial = lower.ends_with(".crdownload")
                    || lower.ends_with(".part")
                    || lower.ends_with(".opdownload");
                if !is_partial {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let speed_bps = match self.prev_sizes.get(&fname) {
                    Some((prev_size, prev_t)) => {
                        let dt = now.duration_since(*prev_t).as_secs_f64();
                        if dt > 0.2 && size >= *prev_size {
                            (size - *prev_size) as f64 / dt
                        } else {
                            0.0
                        }
                    }
                    None => 0.0,
                };
                let display_name = fname
                    .strip_suffix(".crdownload")
                    .or_else(|| fname.strip_suffix(".part"))
                    .or_else(|| fname.strip_suffix(".opdownload"))
                    .unwrap_or(&fname)
                    .to_string();
                seen.insert(fname.clone(), (size, now));
                list.push(TransferItem {
                    name: display_name,
                    bytes: size,
                    speed_bps,
                    done: false,
                    failed: false,
                });
            }
        }

        // Deteksi transfer yang baru selesai atau dibatalkan.
        for (old_name, _) in &self.prev_sizes {
            if !seen.contains_key(old_name) {
                let final_name = old_name
                    .strip_suffix(".crdownload")
                    .or_else(|| old_name.strip_suffix(".part"))
                    .or_else(|| old_name.strip_suffix(".opdownload"))
                    .unwrap_or(old_name);
                let final_path = dir.join(final_name);
                let failed = !final_path.exists();
                self.recent_done = Some((final_name.to_string(), failed, now));
            }
        }
        if let Some((_, _, when)) = self.recent_done {
            if now.duration_since(when).as_secs() > 4 {
                self.recent_done = None;
            }
        }

        let changed = self.active != list;
        self.prev_sizes = seen;
        self.active = list;
        changed
    }
}

pub fn format_bytes_short(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{:.2} GB", bytes as f64 / 1_073_741_824.0)
    }
}
