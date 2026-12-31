//! File Tray (Drop Zone): terima `WM_DROPFILES`, simpan di `file-tray.json`,
//! buka/tampilkan di Explorer, salin `CF_HDROP`, serta drag-out native Windows OLE.

use crate::settings::data_dir;
use serde::{Deserialize, Serialize};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
use windows::{
    Win32::{
        Foundation::{
            BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC,
            E_NOTIMPL, GlobalFree, HANDLE, HGLOBAL, S_OK,
        },
        System::{
            Com::{
                DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl,
                IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DoDragDrop, IDropSource,
                IDropSource_Impl, OleInitialize,
            },
            SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS},
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HRESULT, PCWSTR, Ref, Result as WinResult, implement},
};

const MAX_ITEMS: usize = 30;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrayItem {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub ext: String,
}

#[derive(Default)]
struct Store {
    items: Vec<TrayItem>,
}

impl Store {
    fn load() -> Self {
        let mut items: Vec<TrayItem> = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        items.retain(|i| Path::new(&i.path).exists());
        Self { items }
    }

    fn save(&self) {
        let p = path();
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        if let Ok(j) = serde_json::to_string_pretty(&self.items) { let _ = std::fs::write(p, j); }
    }

    fn add(&mut self, paths: &[String]) {
        let mut changed = false;
        for raw in paths {
            let p = Path::new(raw.trim());
            let Ok(meta) = std::fs::metadata(p) else { continue; };
            let canonical = raw.trim().to_string();
            if self.items.iter().any(|i| i.path.eq_ignore_ascii_case(&canonical)) { continue; }
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| canonical.clone());
            let ext = if meta.is_dir() { "DIR".into() } else {
                p.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_else(|| "FILE".into())
            };
            self.items.insert(0, TrayItem { path: canonical, name, size_bytes: if meta.is_dir() { 0 } else { meta.len() }, is_dir: meta.is_dir(), ext });
            changed = true;
        }
        self.items.truncate(MAX_ITEMS);
        if changed { self.save(); }
    }
}

fn path() -> PathBuf { data_dir().join("file-tray.json") }
static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Store::load))
}

pub fn list() -> Vec<TrayItem> { with_store(|s| s.items.clone()) }
pub fn add_paths(paths: &[String]) -> Vec<TrayItem> { with_store(|s| { s.add(paths); s.items.clone() }) }
pub fn remove(p: &str) -> Vec<TrayItem> {
    with_store(|s| { s.items.retain(|i| !i.path.eq_ignore_ascii_case(p)); s.save(); s.items.clone() })
}
pub fn clear() -> Vec<TrayItem> { with_store(|s| { s.items.clear(); s.save(); s.items.clone() }) }

pub fn open_path(p: &str) {
    let v: Vec<u16> = "open\0".encode_utf16().collect();
    let t: Vec<u16> = p.encode_utf16().chain(Some(0)).collect();
    unsafe { let _ = ShellExecuteW(None, PCWSTR(v.as_ptr()), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL); }
}

pub fn reveal_path(p: &str) {
    let _ = Command::new("explorer.exe")
        .arg(format!("/select,\"{p}\""))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn build_hdrop_bytes(paths: &[String]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&20u32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes());
    for p in paths {
        for u in p.encode_utf16() { out.extend_from_slice(&u.to_le_bytes()); }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub fn copy_files(paths: &[String]) -> Result<(), String> {
    const CF_HDROP: u32 = 15;
    let valid: Vec<String> = paths.iter().filter(|p| Path::new(p.as_str()).exists()).cloned().collect();
    if valid.is_empty() { return Err("Berkas tidak ditemukan".into()); }
    let bytes = build_hdrop_bytes(&valid);
    unsafe {
        OpenClipboard(None).map_err(|_| "Clipboard sibuk".to_string())?;
        let _ = EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| { let _ = CloseClipboard(); e.to_string() })?;
        let ptr = GlobalLock(mem) as *mut u8;
        if ptr.is_null() { let _ = GlobalFree(Some(mem)); let _ = CloseClipboard(); return Err("Gagal mengunci memori".into()); }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(mem);
        if SetClipboardData(CF_HDROP, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            let _ = CloseClipboard();
            return Err("Gagal menyalin berkas".into());
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

pub fn start_ole_drag(paths: Vec<String>) -> Result<u32, String> {
    const CF_HDROP: u16 = 15;
    const DATA_S_SAMEFORMATETC: HRESULT = HRESULT(0x0004_0130);

    #[implement(IDataObject)]
    struct FileData { hdrop: Vec<u8> }

    impl FileData {
        fn is_hdrop(fmt: *const FORMATETC) -> bool {
            if fmt.is_null() { return false; }
            let f = unsafe { &*fmt };
            f.cfFormat == CF_HDROP && f.dwAspect == DVASPECT_CONTENT.0 && (f.tymed & (TYMED_HGLOBAL.0 as u32)) != 0
        }
    }

    impl IDataObject_Impl for FileData_Impl {
        fn GetData(&self, fmt: *const FORMATETC) -> WinResult<STGMEDIUM> {
            if !FileData::is_hdrop(fmt) { return Err(DV_E_FORMATETC.into()); }
            unsafe {
                let h = GlobalAlloc(GMEM_MOVEABLE, self.hdrop.len())?;
                let p = GlobalLock(h) as *mut u8;
                if p.is_null() { return Err(DV_E_FORMATETC.into()); }
                std::ptr::copy_nonoverlapping(self.hdrop.as_ptr(), p, self.hdrop.len());
                let _ = GlobalUnlock(h);
                Ok(STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: HGLOBAL(h.0) },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                })
            }
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> WinResult<()> { Err(E_NOTIMPL.into()) }
        fn QueryGetData(&self, fmt: *const FORMATETC) -> HRESULT { if FileData::is_hdrop(fmt) { S_OK } else { DV_E_FORMATETC } }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
            if !out.is_null() { unsafe { (*out).ptd = std::ptr::null_mut(); } }
            DATA_S_SAMEFORMATETC
        }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> WinResult<()> { Err(E_NOTIMPL.into()) }
        fn EnumFormatEtc(&self, _: u32) -> WinResult<IEnumFORMATETC> { Err(E_NOTIMPL.into()) }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<'_, IAdviseSink>) -> WinResult<u32> { Err(E_NOTIMPL.into()) }
        fn DUnadvise(&self, _: u32) -> WinResult<()> { Err(E_NOTIMPL.into()) }
        fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> { Err(E_NOTIMPL.into()) }
    }

    #[implement(IDropSource)]
    struct DropSrc;
    impl IDropSource_Impl for DropSrc_Impl {
        fn QueryContinueDrag(&self, esc: BOOL, key: MODIFIERKEYS_FLAGS) -> HRESULT {
            if esc.as_bool() { return DRAGDROP_S_CANCEL; }
            if (key.0 & MK_LBUTTON.0) == 0 { return DRAGDROP_S_DROP; }
            S_OK
        }
        fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT { DRAGDROP_S_USEDEFAULTCURSORS }
    }

    let valid: Vec<String> = paths.into_iter().filter(|p| Path::new(p.as_str()).exists()).collect();
    if valid.is_empty() { return Err("Berkas tidak ditemukan".into()); }
    let data: IDataObject = FileData { hdrop: build_hdrop_bytes(&valid) }.into();
    let src: IDropSource = DropSrc.into();
    let mut eff = DROPEFFECT(0);
    unsafe {
        let _ = OleInitialize(None);
        let hr = DoDragDrop(&data, &src, DROPEFFECT_COPY | DROPEFFECT_LINK, &mut eff);
        if hr.is_ok() || hr == DRAGDROP_S_DROP || hr == DRAGDROP_S_CANCEL { Ok(eff.0) }
        else { Err(format!("Drag gagal: 0x{:08X}", hr.0 as u32)) }
    }
}
