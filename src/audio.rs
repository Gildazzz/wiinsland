//! Windows Core Audio: volume output, mute output, nama perangkat aktif,
//! serta Global Microphone Mute (input sistem).

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            Endpoints::IAudioEndpointVolume, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
            eCapture, eCommunications, eConsole, eMultimedia, eRender,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ,
        },
    },
    core::GUID,
};

const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioInfo {
    pub available: bool,
    pub volume: u8,
    pub muted: bool,
    pub device_name: String,
    pub device_kind: &'static str,
    pub mic_available: bool,
    pub mic_muted: bool,
    pub mic_name: String,
}

impl Default for AudioInfo {
    fn default() -> Self {
        Self {
            available: false,
            volume: 0,
            muted: false,
            device_name: "Tidak tersedia".into(),
            device_kind: "speaker",
            mic_available: false,
            mic_muted: false,
            mic_name: "Mikrofon tidak tersedia".into(),
        }
    }
}

pub fn classify_device(name: &str) -> &'static str {
    let l = name.to_ascii_lowercase();
    if l.contains("headphone") || l.contains("headset") || l.contains("earbud") || l.contains("airpods") || l.contains("buds") {
        "headphones"
    } else if l.contains("bluetooth") {
        "bluetooth"
    } else {
        "speaker"
    }
}

fn init_com() {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
}

fn open_endpoint(is_capture: bool) -> windows::core::Result<(IMMDevice, IAudioEndpointVolume)> {
    init_com();
    let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let flow = if is_capture { eCapture } else { eRender };
    let role_a = if is_capture { eCommunications } else { eMultimedia };
    let dev = unsafe { enumerator.GetDefaultAudioEndpoint(flow, role_a) }
        .or_else(|_| unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole) })?;
    let vol: IAudioEndpointVolume = unsafe { dev.Activate(CLSCTX_ALL, None)? };
    Ok((dev, vol))
}

fn friendly_name(dev: &IMMDevice) -> String {
    unsafe {
        let Ok(store) = dev.OpenPropertyStore(STGM_READ) else { return "Audio".into(); };
        let Ok(val) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) else { return "Audio".into(); };
        let t = val.to_string();
        if t.trim().is_empty() { "Audio".into() } else { t.trim().to_string() }
    }
}

pub fn read_audio() -> AudioInfo {
    let mut info = AudioInfo::default();
    if let Ok((dev, ep)) = open_endpoint(false) {
        let scalar = unsafe { ep.GetMasterVolumeLevelScalar() }.unwrap_or(0.0);
        let muted = unsafe { ep.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
        let name = friendly_name(&dev);
        info.available = true;
        info.volume = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
        info.muted = muted;
        info.device_kind = classify_device(&name);
        info.device_name = name;
    }
    if let Ok((mic, ep)) = open_endpoint(true) {
        info.mic_available = true;
        info.mic_muted = unsafe { ep.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
        info.mic_name = friendly_name(&mic);
    }
    info
}

pub fn set_volume(percent: u8) -> Result<AudioInfo, String> {
    let (_, ep) = open_endpoint(false).map_err(|e| format!("Audio tidak tersedia: {e}"))?;
    let scalar = (percent.min(100) as f32) / 100.0;
    unsafe { ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null()) }.map_err(|e| e.to_string())?;
    if percent > 0 {
        let _ = unsafe { ep.SetMute(false, std::ptr::null()) };
    }
    Ok(read_audio())
}

pub fn toggle_mute() -> Result<AudioInfo, String> {
    let (_, ep) = open_endpoint(false).map_err(|e| e.to_string())?;
    let muted = unsafe { ep.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
    unsafe { ep.SetMute(!muted, std::ptr::null()) }.map_err(|e| e.to_string())?;
    Ok(read_audio())
}

pub fn toggle_mic_mute() -> Result<AudioInfo, String> {
    let (_, ep) = open_endpoint(true).map_err(|e| format!("Mikrofon tidak tersedia: {e}"))?;
    let muted = unsafe { ep.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
    unsafe { ep.SetMute(!muted, std::ptr::null()) }.map_err(|e| e.to_string())?;
    Ok(read_audio())
}
