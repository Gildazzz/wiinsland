//! Launch at Startup native Windows (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
//! Mendukung migrasi dari entri lama `WindowsIsland` ke `Wiinsland` tanpa hak Administrator.

use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
            RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        },
    },
    core::PCWSTR,
};

pub const AUTOSTART_ARG: &str = "--autostart";
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "Wiinsland";
const LEGACY_VALUE_NAME: &str = "WindowsIsland";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostartStatus {
    pub enabled: bool,
    pub matches_exe: bool,
    pub message: String,
    pub error: Option<String>,
}

pub fn format_command(exe_path: &str) -> String {
    format!("\"{exe_path}\" {AUTOSTART_ARG}")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn current_exe_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Gagal membaca lokasi exe: {e}"))?;
    let text = exe
        .to_str()
        .ok_or_else(|| "Lokasi exe tidak valid".to_string())?;
    Ok(format_command(text))
}

fn read_value(name: &str) -> Result<Option<String>, String> {
    let subkey = wide(RUN_SUBKEY);
    let val_w = wide(name);
    let mut hkey = HKEY::default();
    let open = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), Some(0), KEY_READ, &mut hkey) };
    if open == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if open != ERROR_SUCCESS {
        return Err(format!("Gagal membaca Registry startup ({open:?})"));
    }

    let mut kind = REG_VALUE_TYPE(0);
    let mut size: u32 = 0;
    let qlen = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if qlen == ERROR_FILE_NOT_FOUND || size == 0 {
        unsafe { let _ = RegCloseKey(hkey); }
        return Ok(None);
    }
    if qlen != ERROR_SUCCESS {
        unsafe { let _ = RegCloseKey(hkey); }
        return Err(format!("Gagal membaca nilai startup ({qlen:?})"));
    }

    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    };
    unsafe { let _ = RegCloseKey(hkey); }
    if q != ERROR_SUCCESS {
        return Err(format!("Gagal membaca data startup ({q:?})"));
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(Some(String::from_utf16_lossy(&buf[..end])))
}

pub fn get_status() -> AutostartStatus {
    let expected = current_exe_command().ok();
    match read_value(VALUE_NAME) {
        Ok(Some(cmd)) => {
            let matches_exe = expected.as_deref().is_some_and(|exp| cmd.eq_ignore_ascii_case(exp));
            AutostartStatus {
                enabled: true,
                matches_exe,
                message: if matches_exe {
                    "Aktif — berjalan otomatis dalam mode Idle.".into()
                } else {
                    "Aktif (lokasi lama). Toggle ulang untuk memperbarui.".into()
                },
                error: None,
            }
        }
        Ok(None) => AutostartStatus {
            enabled: false,
            matches_exe: false,
            message: "Nonaktif.".into(),
            error: None,
        },
        Err(error) => AutostartStatus {
            enabled: false,
            matches_exe: false,
            message: String::new(),
            error: Some(error),
        },
    }
}

pub fn set_enabled(enabled: bool) -> Result<AutostartStatus, String> {
    let subkey = wide(RUN_SUBKEY);
    let val_w = wide(VALUE_NAME);
    let old_w = wide(LEGACY_VALUE_NAME);
    let mut hkey = HKEY::default();
    if enabled {
        let cmd = current_exe_command()?;
        let cmd_w = wide(&cmd);
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                None,
                windows::Win32::System::Registry::REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_READ,
                None,
                &mut hkey,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("Gagal membuka Registry startup ({status:?})"));
        }
        let bytes = unsafe { std::slice::from_raw_parts(cmd_w.as_ptr() as *const u8, cmd_w.len() * 2) };
        let write = unsafe { RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), Some(0), REG_SZ, Some(bytes)) };
        let _ = unsafe { RegDeleteValueW(hkey, PCWSTR(old_w.as_ptr())) };
        unsafe { let _ = RegCloseKey(hkey); }
        if write != ERROR_SUCCESS {
            return Err(format!("Gagal menyimpan startup ({write:?})"));
        }
    } else {
        let status = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), Some(0), KEY_SET_VALUE, &mut hkey)
        };
        if status == ERROR_SUCCESS {
            let del = unsafe { RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr())) };
            let _ = unsafe { RegDeleteValueW(hkey, PCWSTR(old_w.as_ptr())) };
            unsafe { let _ = RegCloseKey(hkey); }
            if del != ERROR_SUCCESS && del != ERROR_FILE_NOT_FOUND {
                return Err(format!("Gagal menghapus startup ({del:?})"));
            }
        } else if status != ERROR_FILE_NOT_FOUND {
            return Err(format!("Gagal mengakses Registry startup ({status:?})"));
        }
    }
    Ok(get_status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_autostart_command() {
        assert_eq!(
            format_command(r"C:\Apps\Wiinsland.exe"),
            r#""C:\Apps\Wiinsland.exe" --autostart"#
        );
    }
}
