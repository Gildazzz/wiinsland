//! Deteksi penggunaan kamera dan mikrofon oleh aplikasi lain secara real-time
//! melalui Registry Windows `CapabilityAccessManager\ConsentStore`.

use windows::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_READ, REG_VALUE_TYPE,
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
        },
    },
    core::PCWSTR,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrivacyStatus {
    pub available: bool,
    pub camera_active: bool,
    pub mic_active: bool,
}

const CAM_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam";
const MIC_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn read_u64_value(hkey: HKEY, name: &str) -> Option<u64> {
    let w = wide(name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut val: u64 = 0;
    let mut size = std::mem::size_of::<u64>() as u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(w.as_ptr()),
            None,
            Some(&mut kind),
            Some(&mut val as *mut u64 as *mut u8),
            Some(&mut size),
        )
    };
    (res == ERROR_SUCCESS && size == 8).then_some(val)
}

fn is_key_currently_active(hkey: HKEY) -> bool {
    let start = read_u64_value(hkey, "LastUsedTimeStart").unwrap_or(0);
    let stop = read_u64_value(hkey, "LastUsedTimeStop").unwrap_or(0);
    start > 0 && stop == 0
}

fn scan_consent_key(path: &str, depth: u8) -> (bool, bool) {
    if depth > 2 {
        return (true, false);
    }
    let w = wide(path);
    let mut hkey = HKEY::default();
    let res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w.as_ptr()),
            Some(0),
            KEY_READ | KEY_ENUMERATE_SUB_KEYS,
            &mut hkey,
        )
    };
    if res != ERROR_SUCCESS {
        return (false, false);
    }
    let mut active = is_key_currently_active(hkey);
    let mut index: u32 = 0;
    let mut name_buf = [0u16; 256];
    while !active {
        let mut len = name_buf.len() as u32;
        let er = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        index = index.saturating_add(1);
        if er == ERROR_NO_MORE_ITEMS || er != ERROR_SUCCESS {
            break;
        }
        let child = String::from_utf16_lossy(&name_buf[..len as usize]);
        let child_path = format!("{path}\\{child}");
        let (_, child_active) = scan_consent_key(&child_path, depth + 1);
        if child_active {
            active = true;
            break;
        }
    }
    unsafe { let _ = RegCloseKey(hkey); }
    (true, active)
}

pub fn read_status() -> PrivacyStatus {
    let (cam_ok, camera_active) = scan_consent_key(CAM_KEY, 0);
    let (mic_ok, mic_active) = scan_consent_key(MIC_KEY, 0);
    PrivacyStatus {
        available: cam_ok || mic_ok,
        camera_active,
        mic_active,
    }
}
