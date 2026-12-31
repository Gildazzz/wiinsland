//! Kontrol kecerahan layar (IOCTL `\\.\LCD` untuk panel internal laptop + DDC/CI monitor
//! eksternal) dan status/akses Night Light Windows.

use windows::{
    Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{CloseHandle, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE},
        Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::{
            IO::DeviceIoControl,
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_VALUE_TYPE,
                RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
            },
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::PCWSTR,
};

/// `IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS` = CTL_CODE(FILE_DEVICE_VIDEO(0x23), 0x126, METHOD_BUFFERED, FILE_ANY_ACCESS)
const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
/// `IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS` = CTL_CODE(FILE_DEVICE_VIDEO(0x23), 0x127, METHOD_BUFFERED, FILE_ANY_ACCESS)
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

const NIGHT_LIGHT_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisplayInfo {
    pub brightness_available: bool,
    pub brightness: u8,
    pub night_light_available: bool,
    pub night_light_on: bool,
}

#[repr(C)]
#[derive(Default)]
struct DisplayBrightness {
    display_policy: u8,
    ac_brightness: u8,
    dc_brightness: u8,
}

fn open_lcd() -> Option<HANDLE> {
    let path: Vec<u16> = "\\\\.\\LCD\0".encode_utf16().collect();
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()
        .filter(|h| !h.is_invalid())
    }
}

fn read_brightness_lcd() -> Option<u8> {
    let handle = open_lcd()?;
    let mut info = DisplayBrightness::default();
    let mut returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some(&mut info as *mut DisplayBrightness as *mut _),
            std::mem::size_of::<DisplayBrightness>() as u32,
            Some(&mut returned),
            None,
        )
        .is_ok()
    };
    unsafe { let _ = CloseHandle(handle); }
    if !ok {
        return None;
    }
    Some(info.ac_brightness.min(100))
}

fn set_brightness_lcd(percent: u8) -> bool {
    let Some(handle) = open_lcd() else {
        return false;
    };
    let val = percent.min(100);
    let info = DisplayBrightness {
        display_policy: 3, // terapkan pada AC dan DC
        ac_brightness: val,
        dc_brightness: val,
    };
    let mut returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some(&info as *const DisplayBrightness as *const _),
            std::mem::size_of::<DisplayBrightness>() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
        .is_ok()
    };
    unsafe { let _ = CloseHandle(handle); }
    ok
}

fn read_brightness_ddcci() -> Option<u8> {
    unsafe {
        let hmon = MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: 0, y: 0 },
            MONITOR_DEFAULTTOPRIMARY,
        );
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return None;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok = GetMonitorBrightness(monitors[0].hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b) != 0;
        let _ = DestroyPhysicalMonitors(&monitors);
        if ok && max_b > min_b {
            Some((((cur_b - min_b) as f32 / (max_b - min_b) as f32) * 100.0).round() as u8)
        } else {
            None
        }
    }
}

fn set_brightness_ddcci(percent: u8) -> bool {
    unsafe {
        let hmon = MonitorFromPoint(
            windows::Win32::Foundation::POINT { x: 0, y: 0 },
            MONITOR_DEFAULTTOPRIMARY,
        );
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return false;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok = if GetMonitorBrightness(monitors[0].hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b) != 0 && max_b > min_b {
            let target = min_b + ((u32::from(percent.min(100)) * (max_b - min_b)) / 100);
            SetMonitorBrightness(monitors[0].hPhysicalMonitor, target) != 0
        } else {
            false
        };
        let _ = DestroyPhysicalMonitors(&monitors);
        ok
    }
}

fn read_night_light_bytes() -> Option<Vec<u8>> {
    let key_w: Vec<u16> = NIGHT_LIGHT_KEY.encode_utf16().chain(Some(0)).collect();
    let val_w: Vec<u16> = "Data\0".encode_utf16().collect();
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()), Some(0), KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return None;
    }
    let mut kind = REG_VALUE_TYPE(0);
    let mut size: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(hkey, PCWSTR(val_w.as_ptr()), None, Some(&mut kind), None, Some(&mut size)) == ERROR_SUCCESS
            && size >= 24
    };
    if !ok {
        unsafe { let _ = RegCloseKey(hkey); }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ok2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        ) == ERROR_SUCCESS
    };
    unsafe { let _ = RegCloseKey(hkey); }
    ok2.then_some(buf)
}

pub fn read_info() -> DisplayInfo {
    let (brightness_available, brightness) = if let Some(b) = read_brightness_lcd() {
        (true, b)
    } else if let Some(b) = read_brightness_ddcci() {
        (true, b)
    } else {
        (false, 0)
    };
    let (night_light_available, night_light_on) = match read_night_light_bytes() {
        Some(bytes) if bytes.len() > 18 => (true, bytes[18] == 0x15),
        _ => (false, false),
    };
    DisplayInfo {
        brightness_available,
        brightness,
        night_light_available,
        night_light_on,
    }
}

pub fn set_brightness(percent: u8) -> bool {
    let p = percent.min(100);
    if set_brightness_lcd(p) {
        return true;
    }
    set_brightness_ddcci(p)
}

/// Mengubah status Night Light Windows pada blob CloudStore. Mengembalikan `Err` bila format
/// tidak didukung sehingga UI dapat membuka halaman pengaturan Windows (`ms-settings:nightlight`).
pub fn toggle_night_light() -> Result<bool, String> {
    let data = read_night_light_bytes()
        .ok_or_else(|| "Night Light tidak tersedia; buka Pengaturan Windows.".to_string())?;
    if data.len() < 25 {
        return Err("Format Night Light tidak dikenali.".into());
    }
    let currently_on = data[18] == 0x15;
    let new_on = !currently_on;

    // Skema biner CloudStore Windows 10/11:
    // - ON  menambah 2 byte [0x10, 0x00] pada index 23..25 dan byte [18] = 0x15.
    // - OFF menghapus 2 byte [0x10, 0x00] dan byte [18] = 0x13.
    let mut next = if new_on {
        let mut out = vec![0u8; data.len() + 2];
        out[..23].copy_from_slice(&data[..23]);
        out[18] = 0x15;
        out[23] = 0x10;
        out[24] = 0x00;
        out[25..].copy_from_slice(&data[23..]);
        out
    } else {
        if data.len() < 27 {
            return Err("Format state Night Light tidak dapat diubah langsung.".into());
        }
        let mut out = vec![0u8; data.len() - 2];
        out[..23].copy_from_slice(&data[..23]);
        out[18] = 0x13;
        out[23..].copy_from_slice(&data[25..]);
        out
    };

    // Naikkan byte timestamp sederhana agar Windows Shell mengenali pembaruan.
    for i in 10..15 {
        if i < next.len() && next[i] != 0xFF {
            next[i] = next[i].saturating_add(1);
            break;
        }
    }

    let key_w: Vec<u16> = NIGHT_LIGHT_KEY.encode_utf16().chain(Some(0)).collect();
    let val_w: Vec<u16> = "Data\0".encode_utf16().collect();
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr()), Some(0), KEY_SET_VALUE, &mut hkey) } != ERROR_SUCCESS {
        return Err("Akses Registry Night Light ditolak.".into());
    }
    let write = unsafe { RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), Some(0), REG_BINARY, Some(&next)) };
    unsafe { let _ = RegCloseKey(hkey); }
    if write != ERROR_SUCCESS {
        return Err("Gagal menyimpan status Night Light.".into());
    }
    Ok(new_on)
}

pub fn open_night_light_settings() {
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let uri: Vec<u16> = "ms-settings:nightlight\0".encode_utf16().collect();
    unsafe {
        let _ = ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(uri.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}
