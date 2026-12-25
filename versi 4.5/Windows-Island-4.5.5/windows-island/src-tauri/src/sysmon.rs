//! Pemantauan sistem real-time: CPU %, RAM % / GB, suhu GPU (NVML / nvidia-smi),
//! dan suhu CPU (PDH Thermal Zone bila tersedia pada perangkat).

use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SysStats {
    pub cpu_percent: u8,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub cpu_temp_c: Option<f32>,
    pub cpu_temp_note: Option<&'static str>,
    pub gpu_name: Option<String>,
    pub gpu_temp_c: Option<f32>,
    pub gpu_util_percent: Option<u8>,
    pub gpu_note: Option<&'static str>,
}

pub fn cpu_usage_from_deltas(idle_delta: u64, kernel_delta: u64, user_delta: u64) -> u8 {
    // Di Win32 GetSystemTimes, kernel_delta sudah mencakup idle_delta.
    let total = kernel_delta.saturating_add(user_delta);
    if total == 0 {
        return 0;
    }
    let busy = total.saturating_sub(idle_delta);
    ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
}

pub fn kelvin_to_valid_celsius(kelvin: f64) -> Option<f32> {
    let c = kelvin - 273.15;
    if (15.0..=115.0).contains(&c) {
        Some((c * 10.0).round() as f32 / 10.0)
    } else {
        None
    }
}

pub fn parse_nvidia_smi_csv(line: &str) -> Option<(String, Option<f32>, Option<u8>)> {
    let first = line.lines().find(|l| !l.trim().is_empty())?;
    let mut parts = first.split(',').map(str::trim);
    let name = parts.next()?.to_string();
    let temp = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|&t| (0.0..=125.0).contains(&t));
    let util = parts
        .next()
        .and_then(|s| s.parse::<f32>().ok())
        .map(|u| u.round().clamp(0.0, 100.0) as u8);
    Some((name, temp, util))
}

#[cfg(windows)]
mod imp {
    use super::{SysStats, cpu_usage_from_deltas, kelvin_to_valid_celsius, parse_nvidia_smi_csv};
    use std::{
        ffi::{CStr, c_char, c_void},
        os::windows::process::CommandExt,
        process::Command,
        ptr::null_mut,
        sync::Mutex,
    };
    use windows_sys::Win32::{
        Foundation::{FILETIME, HMODULE},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Performance::{
                PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PdhAddEnglishCounterW,
                PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
            },
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn filetime_to_u64(ft: FILETIME) -> u64 {
        (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
    }

    struct CpuPrev {
        idle: u64,
        kernel: u64,
        user: u64,
    }

    struct NvmlApi {
        _lib: HMODULE,
        device: *mut c_void,
        name: Option<String>,
        get_temp: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
        get_util: Option<unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32>,
    }

    // Handle NVML hanya diakses di bawah Mutex sehingga aman lintas thread.
    unsafe impl Send for NvmlApi {}

    #[repr(C)]
    struct NvmlUtilization {
        gpu: u32,
        memory: u32,
    }

    impl NvmlApi {
        fn try_load() -> Option<Self> {
            unsafe {
                let dll: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
                let mut lib = LoadLibraryW(dll.as_ptr());
                if lib.is_null() {
                    let alt: Vec<u16> =
                        "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll\0"
                            .encode_utf16()
                            .collect();
                    lib = LoadLibraryW(alt.as_ptr());
                }
                if lib.is_null() {
                    return None;
                }
                type InitFn = unsafe extern "C" fn() -> i32;
                type GetHandleFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
                type GetNameFn = unsafe extern "C" fn(*mut c_void, *mut c_char, u32) -> i32;
                type GetTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
                type GetUtilFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;

                let init: InitFn = std::mem::transmute(GetProcAddress(lib, b"nvmlInit_v2\0".as_ptr())?);
                if init() != 0 {
                    return None;
                }
                let get_handle: GetHandleFn =
                    std::mem::transmute(GetProcAddress(lib, b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr())?);
                let mut device: *mut c_void = null_mut();
                if get_handle(0, &mut device) != 0 || device.is_null() {
                    return None;
                }
                let get_temp: GetTempFn =
                    std::mem::transmute(GetProcAddress(lib, b"nvmlDeviceGetTemperature\0".as_ptr())?);
                let get_util: Option<GetUtilFn> =
                    GetProcAddress(lib, b"nvmlDeviceGetUtilizationRates\0".as_ptr())
                        .map(|f| std::mem::transmute(f));
                let name = GetProcAddress(lib, b"nvmlDeviceGetName\0".as_ptr()).and_then(|f| {
                    let get_name: GetNameFn = std::mem::transmute(f);
                    let mut buf = [0i8; 96];
                    if get_name(device, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                        Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().trim().to_string())
                    } else {
                        None
                    }
                });
                Some(Self {
                    _lib: lib,
                    device,
                    name,
                    get_temp,
                    get_util,
                })
            }
        }

        fn read(&self) -> (Option<String>, Option<f32>, Option<u8>) {
            unsafe {
                let mut temp: u32 = 0;
                let temp_c = if (self.get_temp)(self.device, 0, &mut temp) == 0 {
                    Some(temp as f32)
                } else {
                    None
                };
                let util = self.get_util.and_then(|f| {
                    let mut u = NvmlUtilization { gpu: 0, memory: 0 };
                    if f(self.device, &mut u) == 0 {
                        Some(u.gpu.min(100) as u8)
                    } else {
                        None
                    }
                });
                (self.name.clone(), temp_c, util)
            }
        }
    }

    struct ThermalPdh {
        query: isize,
        counter: isize,
    }

    impl ThermalPdh {
        fn try_open() -> Option<Self> {
            unsafe {
                let mut query: isize = 0;
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 || query == 0 {
                    return None;
                }
                let path: Vec<u16> =
                    "\\Thermal Zone Information(*)\\Temperature\0".encode_utf16().collect();
                let mut counter: isize = 0;
                if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 || counter == 0 {
                    return None;
                }
                let _ = PdhCollectQueryData(query);
                Some(Self { query, counter })
            }
        }

        fn read_celsius(&self) -> Option<f32> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let mut buf_size: u32 = 0;
                let mut item_count: u32 = 0;
                let _ = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    null_mut(),
                );
                if buf_size == 0 || buf_size > 64 * 1024 {
                    return None;
                }
                let mut buf = vec![0u8; buf_size as usize];
                let status = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W,
                );
                if status != 0 || item_count == 0 {
                    return None;
                }
                let items = std::slice::from_raw_parts(
                    buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                    item_count as usize,
                );
                let mut best: Option<f32> = None;
                for item in items {
                    if item.FmtValue.CStatus != 0 {
                        continue;
                    }
                    let kelvin = item.FmtValue.Anonymous.doubleValue;
                    if let Some(c) = kelvin_to_valid_celsius(kelvin) {
                        best = Some(best.map_or(c, |prev| prev.max(c)));
                    }
                }
                best
            }
        }
    }

    pub struct Monitor {
        cpu_prev: Option<CpuPrev>,
        nvml: Option<NvmlApi>,
        nvml_tried: bool,
        smi_disabled: bool,
        thermal: Option<ThermalPdh>,
        thermal_tried: bool,
    }

    impl Monitor {
        pub fn new() -> Self {
            Self {
                cpu_prev: None,
                nvml: None,
                nvml_tried: false,
                smi_disabled: false,
                thermal: None,
                thermal_tried: false,
            }
        }

        pub fn sample(&mut self) -> SysStats {
            let cpu_percent = self.read_cpu_percent();
            let (ram_percent, ram_used_gb, ram_total_gb) = read_ram();

            if !self.thermal_tried {
                self.thermal_tried = true;
                self.thermal = ThermalPdh::try_open();
            }
            let cpu_temp_c = self.thermal.as_ref().and_then(ThermalPdh::read_celsius);
            let cpu_temp_note = if cpu_temp_c.is_none() {
                Some("Sensor suhu CPU tidak diekspos Windows tanpa driver tambahan")
            } else {
                None
            };

            if !self.nvml_tried {
                self.nvml_tried = true;
                self.nvml = NvmlApi::try_load();
            }
            let (gpu_name, gpu_temp_c, gpu_util_percent, gpu_note) = if let Some(nvml) = &self.nvml {
                let (name, temp, util) = nvml.read();
                (name, temp, util, if temp.is_none() { Some("Sensor GPU tidak terbaca") } else { None })
            } else if !self.smi_disabled {
                match read_nvidia_smi() {
                    Some((name, temp, util)) => (Some(name), temp, util, None),
                    None => {
                        self.smi_disabled = true;
                        (None, None, None, Some("Sensor suhu GPU tidak tersedia"))
                    }
                }
            } else {
                (None, None, None, Some("Sensor suhu GPU tidak tersedia"))
            };

            SysStats {
                cpu_percent,
                ram_percent,
                ram_used_gb,
                ram_total_gb,
                cpu_temp_c,
                cpu_temp_note,
                gpu_name,
                gpu_temp_c,
                gpu_util_percent,
                gpu_note,
            }
        }

        fn read_cpu_percent(&mut self) -> u8 {
            unsafe {
                let (mut idle_ft, mut kernel_ft, mut user_ft): (FILETIME, FILETIME, FILETIME) =
                    (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
                if GetSystemTimes(&mut idle_ft, &mut kernel_ft, &mut user_ft) == 0 {
                    return 0;
                }
                let curr = CpuPrev {
                    idle: filetime_to_u64(idle_ft),
                    kernel: filetime_to_u64(kernel_ft),
                    user: filetime_to_u64(user_ft),
                };
                let pct = match &self.cpu_prev {
                    Some(prev) => cpu_usage_from_deltas(
                        curr.idle.saturating_sub(prev.idle),
                        curr.kernel.saturating_sub(prev.kernel),
                        curr.user.saturating_sub(prev.user),
                    ),
                    None => 0,
                };
                self.cpu_prev = Some(curr);
                pct
            }
        }
    }

    fn read_ram() -> (u8, f32, f32) {
        unsafe {
            let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
            mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut mem) == 0 {
                return (0, 0.0, 0.0);
            }
            let total_gb = (mem.ullTotalPhys as f64 / 1_073_741_824.0) as f32;
            let used_bytes = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
            let used_gb = (used_bytes as f64 / 1_073_741_824.0) as f32;
            (
                mem.dwMemoryLoad.min(100) as u8,
                (used_gb * 10.0).round() / 10.0,
                (total_gb * 10.0).round() / 10.0,
            )
        }
    }

    fn read_nvidia_smi() -> Option<(String, Option<f32>, Option<u8>)> {
        let output = Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,temperature.gpu,utilization.gpu",
                "--format=csv,noheader,nounits",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        parse_nvidia_smi_csv(&text)
    }

    static MONITOR: Mutex<Option<Monitor>> = Mutex::new(None);

    pub fn sample() -> SysStats {
        let Ok(mut guard) = MONITOR.lock() else {
            return SysStats::default();
        };
        guard.get_or_insert_with(Monitor::new).sample()
    }
}

#[cfg(not(windows))]
mod imp {
    use super::SysStats;

    pub fn sample() -> SysStats {
        SysStats::default()
    }
}

pub use imp::sample;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_cpu_percent_correctly() {
        assert_eq!(cpu_usage_from_deltas(75, 100, 0), 25);
        assert_eq!(cpu_usage_from_deltas(50, 80, 20), 50);
        assert_eq!(cpu_usage_from_deltas(0, 0, 0), 0);
    }

    #[test]
    fn converts_kelvin_and_filters_outliers() {
        assert_eq!(kelvin_to_valid_celsius(323.15), Some(50.0));
        assert_eq!(kelvin_to_valid_celsius(0.0), None);
        assert_eq!(kelvin_to_valid_celsius(500.0), None);
    }

    #[test]
    fn parses_nvidia_smi_output() {
        let parsed = parse_nvidia_smi_csv("NVIDIA GeForce RTX 2050, 52.5, 14\n").unwrap();
        assert_eq!(parsed.0, "NVIDIA GeForce RTX 2050");
        assert_eq!(parsed.1, Some(52.5));
        assert_eq!(parsed.2, Some(14));
    }
}
