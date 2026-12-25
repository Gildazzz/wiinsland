//! Pengaturan Launch at Startup (Windows Registry `HKCU\...\Run`).
//!
//! Menggunakan `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` sehingga
//! bekerja untuk file `.exe` portabel tanpa membutuhkan hak Administrator.
//! Menambahkan argumen `--autostart` agar aplikasi selalu dimulai dalam mode Idle.

use serde::Serialize;

pub const AUTOSTART_ARG: &str = "--autostart";
#[cfg_attr(not(windows), allow(dead_code))]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg_attr(not(windows), allow(dead_code))]
const VALUE_NAME: &str = "WindowsIsland";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AutostartStatus {
    pub enabled: bool,
    pub matches_exe: bool,
    pub command: Option<String>,
    pub message: Option<String>,
    pub error: Option<String>,
}

pub fn format_command(exe_path: &str) -> String {
    format!("\"{exe_path}\" {AUTOSTART_ARG}")
}

#[cfg(windows)]
mod imp {
    use super::{AutostartStatus, RUN_SUBKEY, VALUE_NAME, format_command};
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW,
            RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        },
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn current_exe_command() -> Result<String, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Tidak dapat menentukan lokasi aplikasi: {e}"))?;
        let text = exe
            .to_str()
            .ok_or_else(|| "Lokasi aplikasi mengandung karakter yang tidak valid".to_string())?;
        Ok(format_command(text))
    }

    fn read_registered() -> Result<Option<String>, String> {
        let subkey = wide(RUN_SUBKEY);
        let value = wide(VALUE_NAME);
        let mut hkey: HKEY = null_mut();
        let open = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if open == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if open != ERROR_SUCCESS {
            return Err(format!("Gagal membaca Registry startup (kode {open})"));
        }

        let mut kind: u32 = 0;
        let mut size: u32 = 0;
        let query_len = unsafe {
            RegQueryValueExW(
                hkey,
                value.as_ptr(),
                null_mut(),
                &mut kind,
                null_mut(),
                &mut size,
            )
        };
        if query_len == ERROR_FILE_NOT_FOUND {
            unsafe {
                RegCloseKey(hkey);
            }
            return Ok(None);
        }
        if query_len != ERROR_SUCCESS || size == 0 {
            unsafe {
                RegCloseKey(hkey);
            }
            return Err(format!("Gagal membaca entri startup (kode {query_len})"));
        }

        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let query = unsafe {
            RegQueryValueExW(
                hkey,
                value.as_ptr(),
                null_mut(),
                &mut kind,
                buf.as_mut_ptr() as *mut u8,
                &mut size,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if query != ERROR_SUCCESS {
            return Err(format!("Gagal membaca nilai startup (kode {query})"));
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Ok(Some(String::from_utf16_lossy(&buf[..end])))
    }

    pub fn get_status() -> AutostartStatus {
        let expected = current_exe_command().ok();
        match read_registered() {
            Ok(Some(command)) => {
                let matches_exe = expected
                    .as_deref()
                    .is_some_and(|exp| command.eq_ignore_ascii_case(exp));
                let message = if matches_exe {
                    Some("Aktif — akan berjalan saat masuk Windows.".into())
                } else {
                    Some("Aktif tetapi mengarah ke lokasi file lain. Matikan lalu nyalakan lagi untuk memperbarui.".into())
                };
                AutostartStatus {
                    enabled: true,
                    matches_exe,
                    command: Some(command),
                    message,
                    error: None,
                }
            }
            Ok(None) => AutostartStatus {
                enabled: false,
                matches_exe: false,
                command: None,
                message: Some("Nonaktif.".into()),
                error: None,
            },
            Err(error) => AutostartStatus {
                enabled: false,
                matches_exe: false,
                command: None,
                message: None,
                error: Some(error),
            },
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<AutostartStatus, String> {
        let subkey = wide(RUN_SUBKEY);
        let value = wide(VALUE_NAME);
        let mut hkey: HKEY = null_mut();
        if enabled {
            let cmd = current_exe_command()?;
            let cmd_wide = wide(&cmd);
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    null_mut(),
                    0,
                    KEY_SET_VALUE | KEY_READ,
                    null_mut(),
                    &mut hkey,
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                return Err(format!("Gagal membuka Registry startup (kode {status})"));
            }
            let byte_len = (cmd_wide.len() * 2) as u32;
            let write = unsafe {
                RegSetValueExW(
                    hkey,
                    value.as_ptr(),
                    0,
                    REG_SZ,
                    cmd_wide.as_ptr() as *const u8,
                    byte_len,
                )
            };
            unsafe {
                RegCloseKey(hkey);
            }
            if write != ERROR_SUCCESS {
                return Err(format!("Gagal menyimpan entri startup (kode {write})"));
            }
        } else {
            let status =
                unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) };
            if status == ERROR_SUCCESS {
                let delete = unsafe { RegDeleteValueW(hkey, value.as_ptr()) };
                unsafe {
                    RegCloseKey(hkey);
                }
                if delete != ERROR_SUCCESS && delete != ERROR_FILE_NOT_FOUND {
                    return Err(format!("Gagal menghapus entri startup (kode {delete})"));
                }
            } else if status != ERROR_FILE_NOT_FOUND {
                return Err(format!("Gagal mengakses Registry startup (kode {status})"));
            }
        }
        Ok(get_status())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::AutostartStatus;

    pub fn get_status() -> AutostartStatus {
        AutostartStatus {
            enabled: false,
            matches_exe: false,
            command: None,
            message: None,
            error: Some("Autostart hanya tersedia di Windows".into()),
        }
    }

    pub fn set_enabled(_enabled: bool) -> Result<AutostartStatus, String> {
        Err("Autostart hanya tersedia di Windows".into())
    }
}

pub use imp::{get_status, set_enabled};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_autostart_command_with_quotes_and_flag() {
        assert_eq!(
            format_command(r"C:\Program Files\Windows Island\Windows-Island.exe"),
            r#""C:\Program Files\Windows Island\Windows-Island.exe" --autostart"#
        );
    }
}
