//! File Tray (Drop Zone): menampung berkas sementara di Dynamic Island,
//! membuka/menampilkan di Explorer, menyalin sebagai `CF_HDROP`, serta
//! mendukung drag-and-drop keluar native Windows OLE (`DoDragDrop`).

use crate::model::data_dir;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX_TRAY_ITEMS: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub ext: String,
}

#[derive(Default)]
pub struct TrayStore {
    items: Vec<TrayItem>,
}

impl TrayStore {
    pub fn load_from(path: &Path) -> Self {
        let mut items: Vec<TrayItem> = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        items.retain(|i| Path::new(&i.path).exists());
        Self { items }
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

    pub fn items(&self) -> Vec<TrayItem> {
        self.items.clone()
    }

    pub fn add_paths(&mut self, paths: &[String]) -> bool {
        let mut changed = false;
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let p = Path::new(trimmed);
            let Ok(meta) = std::fs::metadata(p) else {
                continue;
            };
            let canonical = trimmed.to_string();
            if self
                .items
                .iter()
                .any(|item| item.path.eq_ignore_ascii_case(&canonical))
            {
                continue;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| canonical.clone());
            let ext = if meta.is_dir() {
                "folder".into()
            } else {
                p.extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
            };
            self.items.insert(
                0,
                TrayItem {
                    path: canonical,
                    name,
                    size_bytes: if meta.is_dir() { 0 } else { meta.len() },
                    is_dir: meta.is_dir(),
                    ext,
                },
            );
            changed = true;
        }
        self.items.truncate(MAX_TRAY_ITEMS);
        changed
    }

    pub fn remove(&mut self, path: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !i.path.eq_ignore_ascii_case(path));
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// Membangun struktur biner `DROPFILES` (UTF-16, diakhiri null ganda) untuk `CF_HDROP`.
pub fn build_hdrop_bytes(paths: &[String]) -> Vec<u8> {
    // Ukuran DROPFILES Win32 selalu 20 byte: u32 pFiles, i32 pt.x, i32 pt.y, i32 fNC, i32 fWide.
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.x
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.y
    out.extend_from_slice(&0i32.to_le_bytes()); // fNC
    out.extend_from_slice(&1i32.to_le_bytes()); // fWide = TRUE
    for path in paths {
        for unit in path.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn storage_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join("file-tray.json"))
}

static STORE: Mutex<Option<TrayStore>> = Mutex::new(None);

fn with_store<R>(f: impl FnOnce(&mut TrayStore) -> R) -> R {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let store = guard.get_or_insert_with(|| {
        storage_path().map_or_else(TrayStore::default, |p| TrayStore::load_from(&p))
    });
    f(store)
}

fn persist(store: &TrayStore) {
    if let Some(path) = storage_path() {
        store.save_to(&path);
    }
}

pub fn list() -> Vec<TrayItem> {
    with_store(|s| s.items())
}

pub fn add_paths(paths: &[String]) -> Vec<TrayItem> {
    with_store(|s| {
        if s.add_paths(paths) {
            persist(s);
        }
        s.items()
    })
}

pub fn remove_path(path: &str) -> Vec<TrayItem> {
    with_store(|s| {
        if s.remove(path) {
            persist(s);
        }
        s.items()
    })
}

pub fn clear() -> Vec<TrayItem> {
    with_store(|s| {
        s.clear();
        persist(s);
        s.items()
    })
}

#[cfg(windows)]
pub fn open_path(path: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    if !Path::new(path).exists() {
        return Err("Berkas sudah tidak ditemukan".into());
    }
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        Err("Tidak dapat membuka berkas".into())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn open_path(_path: &str) -> Result<(), String> {
    Err("Hanya tersedia di Windows".into())
}

#[cfg(windows)]
pub fn reveal_path(path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if !Path::new(path).exists() {
        return Err("Berkas sudah tidak ditemukan".into());
    }
    Command::new("explorer.exe")
        .arg(format!("/select,\"{path}\""))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Gagal membuka Explorer: {e}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn reveal_path(_path: &str) -> Result<(), String> {
    Err("Hanya tersedia di Windows".into())
}

#[cfg(windows)]
pub fn copy_files_to_clipboard(paths: &[String]) -> Result<(), String> {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };
    const CF_HDROP: u32 = 15;

    let valid: Vec<String> = paths
        .iter()
        .filter(|p| Path::new(p.as_str()).exists())
        .cloned()
        .collect();
    if valid.is_empty() {
        return Err("Tidak ada berkas valid untuk disalin".into());
    }
    let bytes = build_hdrop_bytes(&valid);
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("Clipboard sedang dipakai aplikasi lain".into());
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if mem.is_null() {
            CloseClipboard();
            return Err("Gagal mengalokasikan memori clipboard".into());
        }
        let ptr = GlobalLock(mem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(mem);
            CloseClipboard();
            return Err("Gagal mengunci memori clipboard".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        GlobalUnlock(mem);
        if SetClipboardData(CF_HDROP, mem).is_null() {
            GlobalFree(mem);
            CloseClipboard();
            return Err("Gagal menyalin berkas ke clipboard".into());
        }
        CloseClipboard();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_files_to_clipboard(_paths: &[String]) -> Result<(), String> {
    Err("Hanya tersedia di Windows".into())
}

/// Menjalankan drag-and-drop keluar native Windows OLE (`CF_HDROP`).
/// HARUS dipanggil di main UI thread (STA) melalui `run_on_main_thread`.
#[cfg(windows)]
pub fn start_ole_drag(paths: Vec<String>) -> Result<u32, String> {
    use windows::{
        Win32::{
            Foundation::{
                BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
                DV_E_FORMATETC, E_NOTIMPL, HGLOBAL, S_OK,
            },
            System::{
                Com::{
                    DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl,
                    IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
                },
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
                Ole::{
                    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DoDragDrop, IDropSource,
                    IDropSource_Impl, OleInitialize,
                },
                SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
            },
        },
        core::{HRESULT, Ref, Result as WinResult, implement},
    };

    const CF_HDROP: u16 = 15;
    const DATA_S_SAMEFORMATETC: HRESULT = HRESULT(0x0004_0130);

    #[implement(IDataObject)]
    struct FileDataObject {
        hdrop_bytes: Vec<u8>,
    }

    impl FileDataObject {
        fn is_hdrop(fmt: *const FORMATETC) -> bool {
            if fmt.is_null() {
                return false;
            }
            let f = unsafe { &*fmt };
            f.cfFormat == CF_HDROP
                && (f.dwAspect == DVASPECT_CONTENT.0)
                && (f.tymed & (TYMED_HGLOBAL.0 as u32)) != 0
        }

        fn alloc_hdrop(&self) -> WinResult<STGMEDIUM> {
            unsafe {
                let handle = GlobalAlloc(GMEM_MOVEABLE, self.hdrop_bytes.len())?;
                let ptr = GlobalLock(handle) as *mut u8;
                if ptr.is_null() {
                    return Err(DV_E_FORMATETC.into());
                }
                std::ptr::copy_nonoverlapping(
                    self.hdrop_bytes.as_ptr(),
                    ptr,
                    self.hdrop_bytes.len(),
                );
                let _ = GlobalUnlock(handle);
                Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: HGLOBAL(handle.0) },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                })
            }
        }
    }

    impl IDataObject_Impl for FileDataObject_Impl {
        fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
            if !FileDataObject::is_hdrop(pformatetcin) {
                return Err(DV_E_FORMATETC.into());
            }
            self.alloc_hdrop()
        }

        fn GetDataHere(&self, _pformatetc: *const FORMATETC, _pmedium: *mut STGMEDIUM) -> WinResult<()> {
            Err(E_NOTIMPL.into())
        }

        fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
            if FileDataObject::is_hdrop(pformatetc) {
                S_OK
            } else {
                DV_E_FORMATETC
            }
        }

        fn GetCanonicalFormatEtc(
            &self,
            _pformatectin: *const FORMATETC,
            pformatetcout: *mut FORMATETC,
        ) -> HRESULT {
            if !pformatetcout.is_null() {
                unsafe {
                    (*pformatetcout).ptd = std::ptr::null_mut();
                }
            }
            DATA_S_SAMEFORMATETC
        }

        fn SetData(
            &self,
            _pformatetc: *const FORMATETC,
            _pmedium: *const STGMEDIUM,
            _frelease: BOOL,
        ) -> WinResult<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumFormatEtc(&self, _dwdirection: u32) -> WinResult<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }

        fn DAdvise(
            &self,
            _pformatetc: *const FORMATETC,
            _advf: u32,
            _padvsink: Ref<'_, IAdviseSink>,
        ) -> WinResult<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _dwconnection: u32) -> WinResult<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    #[implement(IDropSource)]
    struct SimpleDropSource;

    impl IDropSource_Impl for SimpleDropSource_Impl {
        fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
            if fescapepressed.as_bool() {
                return DRAGDROP_S_CANCEL;
            }
            if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
                return DRAGDROP_S_DROP;
            }
            S_OK
        }

        fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    let valid: Vec<String> = paths
        .into_iter()
        .filter(|p| Path::new(p.as_str()).exists())
        .collect();
    if valid.is_empty() {
        return Err("Tidak ada berkas valid untuk diseret".into());
    }
    let hdrop_bytes = build_hdrop_bytes(&valid);
    let data_obj: IDataObject = FileDataObject { hdrop_bytes }.into();
    let drop_source: IDropSource = SimpleDropSource.into();
    let mut effect = DROPEFFECT(0);
    unsafe {
        let _ = OleInitialize(None);
        let hr = DoDragDrop(
            &data_obj,
            &drop_source,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );
        if hr.is_ok() || hr == DRAGDROP_S_DROP || hr == DRAGDROP_S_CANCEL {
            Ok(effect.0)
        } else {
            Err(format!("Drag-and-drop gagal (HRESULT 0x{:08X})", hr.0 as u32))
        }
    }
}

#[cfg(not(windows))]
pub fn start_ole_drag(_paths: Vec<String>) -> Result<u32, String> {
    Err("Drag-and-drop keluar hanya tersedia di Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_hdrop_wide_header_and_double_null() {
        let bytes = build_hdrop_bytes(&[r"C:\a.txt".into(), r"D:\b.png".into()]);
        let p_files = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let f_wide = i32::from_le_bytes(bytes[16..20].try_into().unwrap());
        assert_eq!(p_files, 20);
        assert_eq!(f_wide, 1);
        assert!(bytes.ends_with(&[0, 0, 0, 0]));
    }
}
