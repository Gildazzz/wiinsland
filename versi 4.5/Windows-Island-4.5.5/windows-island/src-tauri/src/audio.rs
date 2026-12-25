//! Kontrol volume cepat, mute, dan deteksi perangkat output audio aktif (Windows Core Audio).

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AudioInfo {
    pub available: bool,
    pub volume: u8,
    pub muted: bool,
    pub device_name: String,
    /// "headphones" | "bluetooth" | "usb" | "hdmi" | "speaker" | "unknown"
    pub device_kind: &'static str,
}

impl Default for AudioInfo {
    fn default() -> Self {
        Self {
            available: false,
            volume: 0,
            muted: false,
            device_name: "Perangkat audio tidak tersedia".into(),
            device_kind: "unknown",
        }
    }
}

pub fn classify_device(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("earphone")
        || lower.contains("earbud")
        || lower.contains("airpods")
        || lower.contains("buds")
        || lower.contains("hands-free")
    {
        "headphones"
    } else if lower.contains("bluetooth") {
        "bluetooth"
    } else if lower.contains("hdmi") || lower.contains("displayport") || lower.contains("nvidia") {
        "hdmi"
    } else if lower.contains("usb") {
        "usb"
    } else if lower.contains("speaker")
        || lower.contains("realtek")
        || lower.contains("audio")
        || !lower.trim().is_empty()
    {
        "speaker"
    } else {
        "unknown"
    }
}

#[cfg(windows)]
mod imp {
    use super::{AudioInfo, classify_device};
    use windows::{
        Win32::{
            Foundation::PROPERTYKEY,
            Media::Audio::{
                Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
                eMultimedia, eRender,
            },
            System::Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ,
            },
        },
        core::GUID,
    };

    /// `PKEY_Device_FriendlyName` (`{a45c254e-df1c-4efd-8020-67d146a850e0}`, pid 14).
    const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };

    fn init_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    fn open_default_device()
    -> windows::core::Result<(windows::Win32::Media::Audio::IMMDevice, IAudioEndpointVolume)> {
        init_com();
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
            .or_else(|_| unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) })?;
        let volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        Ok((device, volume))
    }

    fn read_device_name(device: &windows::Win32::Media::Audio::IMMDevice) -> String {
        unsafe {
            let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
                return "Output audio".into();
            };
            let Ok(value) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) else {
                return "Output audio".into();
            };
            let text = value.to_string();
            let trimmed = text.trim();
            if trimmed.is_empty() {
                "Output audio".into()
            } else {
                trimmed.to_string()
            }
        }
    }

    pub fn read_audio() -> AudioInfo {
        let Ok((device, endpoint)) = open_default_device() else {
            return AudioInfo::default();
        };
        let scalar = unsafe { endpoint.GetMasterVolumeLevelScalar() }.unwrap_or(0.0);
        let muted = unsafe { endpoint.GetMute() }
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let device_name = read_device_name(&device);
        let device_kind = classify_device(&device_name);
        AudioInfo {
            available: true,
            volume: (scalar.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted,
            device_name,
            device_kind,
        }
    }

    pub fn set_volume(percent: u8) -> Result<AudioInfo, String> {
        let (_, endpoint) =
            open_default_device().map_err(|e| format!("Audio tidak tersedia: {e}"))?;
        let scalar = (percent.min(100) as f32) / 100.0;
        unsafe { endpoint.SetMasterVolumeLevelScalar(scalar, std::ptr::null()) }
            .map_err(|e| format!("Gagal mengatur volume: {e}"))?;
        // Jika pengguna menaikkan volume > 0 saat sedang mute, otomatis nyalakan audio.
        if percent > 0 {
            let _ = unsafe { endpoint.SetMute(false, std::ptr::null()) };
        }
        Ok(read_audio())
    }

    pub fn toggle_mute() -> Result<AudioInfo, String> {
        let (_, endpoint) =
            open_default_device().map_err(|e| format!("Audio tidak tersedia: {e}"))?;
        let muted = unsafe { endpoint.GetMute() }
            .map(|b| b.as_bool())
            .unwrap_or(false);
        unsafe { endpoint.SetMute(!muted, std::ptr::null()) }
            .map_err(|e| format!("Gagal mengubah mute: {e}"))?;
        Ok(read_audio())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::AudioInfo;

    pub fn read_audio() -> AudioInfo {
        AudioInfo::default()
    }

    pub fn set_volume(_percent: u8) -> Result<AudioInfo, String> {
        Err("Kontrol audio hanya tersedia di Windows".into())
    }

    pub fn toggle_mute() -> Result<AudioInfo, String> {
        Err("Kontrol audio hanya tersedia di Windows".into())
    }
}

pub use imp::{read_audio, set_volume, toggle_mute};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_output_devices() {
        assert_eq!(classify_device("Headphones (Sony WH-1000XM5)"), "headphones");
        assert_eq!(classify_device("Galaxy Buds2 Pro"), "headphones");
        assert_eq!(classify_device("Speakers (Realtek High Definition Audio)"), "speaker");
        assert_eq!(classify_device("Bluetooth Audio Device"), "bluetooth");
        assert_eq!(classify_device("NVIDIA Output (HDMI)"), "hdmi");
        assert_eq!(classify_device("USB Audio DAC"), "usb");
    }
}
