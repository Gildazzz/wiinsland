//! Pemantauan CPU %, RAM %/GB, suhu CPU (PDH Thermal Zone), dan suhu GPU (NVML / nvidia-smi).

use std::{
    ffi::{CStr, c_char, c_void},
    os::windows::process::CommandExt,
    process::Command,
    ptr::null_mut,
    sync::Mutex,
};
use windows::{
    Win32::{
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
    },
    core::{PCSTR, PCWSTR},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SysStats {
    pub cpu_percent: u8,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub cpu_temp_c: Option<f32>,
    pub gpu_name: Option<String>,
    pub gpu_temp_c: Option<f32>,
    pub gpu_util_percent: Option<u8>,
}

fn ft_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

#[repr(C)]
struct NvmlUtil {
    gpu: u32,
    memory: u32,
}

struct Nvml {
    _lib: HMODULE,
    dev: *mut c_void,
    name: Option<String>,
    get_temp: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
    get_util: Option<unsafe extern "C" fn(*mut c_void, *mut NvmlUtil) -> i32>,
}
unsafe impl Send for Nvml {}

impl Nvml {
    fn try_load() -> Option<Self> {
        unsafe {
            let p1: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
            let mut lib = LoadLibraryW(PCWSTR(p1.as_ptr())).ok();
            if lib.is_none() {
                let p2: Vec<u16> = "C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll\0".encode_utf16().collect();
                lib = LoadLibraryW(PCWSTR(p2.as_ptr())).ok();
            }
            let lib = lib?;
            type InitFn = unsafe extern "C" fn() -> i32;
            type HandleFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
            type NameFn = unsafe extern "C" fn(*mut c_void, *mut c_char, u32) -> i32;
            type TempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
            type UtilFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtil) -> i32;

            let init: InitFn = std::mem::transmute(GetProcAddress(lib, PCSTR(b"nvmlInit_v2\0".as_ptr()))?);
            if init() != 0 { return None; }
            let gh: HandleFn = std::mem::transmute(GetProcAddress(lib, PCSTR(b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()))?);
            let mut dev: *mut c_void = null_mut();
            if gh(0, &mut dev) != 0 || dev.is_null() { return None; }
            let get_temp: TempFn = std::mem::transmute(GetProcAddress(lib, PCSTR(b"nvmlDeviceGetTemperature\0".as_ptr()))?);
            let get_util: Option<UtilFn> = GetProcAddress(lib, PCSTR(b"nvmlDeviceGetUtilizationRates\0".as_ptr())).map(|f| std::mem::transmute(f));
            let name = GetProcAddress(lib, PCSTR(b"nvmlDeviceGetName\0".as_ptr())).and_then(|f| {
                let gn: NameFn = std::mem::transmute(f);
                let mut buf = [0i8; 96];
                if gn(dev, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                    Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().trim().to_string())
                } else { None }
            });
            Some(Self { _lib: lib, dev, name, get_temp, get_util })
        }
    }

    fn read(&self) -> (Option<String>, Option<f32>, Option<u8>) {
        unsafe {
            let mut t = 0u32;
            let tc = ((self.get_temp)(self.dev, 0, &mut t) == 0).then_some(t as f32);
            let u = self.get_util.and_then(|f| {
                let mut util = NvmlUtil { gpu: 0, memory: 0 };
                (f(self.dev, &mut util) == 0).then_some(util.gpu.min(100) as u8)
            });
            (self.name.clone(), tc, u)
        }
    }
}

struct ThermalPdh {
    query: windows::Win32::System::Performance::PDH_HQUERY,
    counter: windows::Win32::System::Performance::PDH_HCOUNTER,
}
unsafe impl Send for ThermalPdh {}

impl ThermalPdh {
    fn try_open() -> Option<Self> {
        unsafe {
            let mut query = windows::Win32::System::Performance::PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query.0.is_null() { return None; }
            let path: Vec<u16> = "\\Thermal Zone Information(*)\\Temperature\0".encode_utf16().collect();
            let mut counter = windows::Win32::System::Performance::PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 || counter.0.is_null() { return None; }
            let _ = PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn read_c(&self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 { return None; }
            let mut bs = 0u32;
            let mut ic = 0u32;
            let _ = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bs, &mut ic, None);
            if bs == 0 || bs > 65536 { return None; }
            let mut buf = vec![0u8; bs as usize];
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bs,
                &mut ic,
                Some(buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W),
            ) != 0 || ic == 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(buf.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W, ic as usize);
            let mut best: Option<f32> = None;
            for it in items {
                if it.FmtValue.CStatus != 0 { continue; }
                let c = (it.FmtValue.Anonymous.doubleValue - 273.15) as f32;
                if (15.0..=115.0).contains(&c) {
                    let rounded = (c * 10.0).round() / 10.0;
                    best = Some(best.map_or(rounded, |p| p.max(rounded)));
                }
            }
            best
        }
    }
}

struct Monitor {
    prev_cpu: Option<(u64, u64, u64)>,
    nvml: Option<Nvml>,
    nvml_tried: bool,
    smi_off: bool,
    pdh: Option<ThermalPdh>,
    pdh_tried: bool,
}

impl Monitor {
    fn new() -> Self {
        Self { prev_cpu: None, nvml: None, nvml_tried: false, smi_off: false, pdh: None, pdh_tried: false }
    }

    fn sample(&mut self) -> SysStats {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let cpu_percent = unsafe {
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
                let curr = (ft_u64(idle), ft_u64(kernel), ft_u64(user));
                let pct = match self.prev_cpu {
                    Some((pi, pk, pu)) => {
                        let total = curr.1.saturating_sub(pk).saturating_add(curr.2.saturating_sub(pu));
                        if total == 0 { 0 } else {
                            let busy = total.saturating_sub(curr.0.saturating_sub(pi));
                            ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
                        }
                    }
                    None => 0,
                };
                self.prev_cpu = Some(curr);
                pct
            } else { 0 }
        };

        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let (ram_percent, ram_used_gb, ram_total_gb) = unsafe {
            if GlobalMemoryStatusEx(&mut mem).is_ok() {
                let total = (mem.ullTotalPhys as f64 / 1_073_741_824.0) as f32;
                let used = (mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys) as f64 / 1_073_741_824.0) as f32;
                (mem.dwMemoryLoad.min(100) as u8, (used * 10.0).round() / 10.0, (total * 10.0).round() / 10.0)
            } else { (0, 0.0, 0.0) }
        };

        if !self.pdh_tried {
            self.pdh_tried = true;
            self.pdh = ThermalPdh::try_open();
        }
        let cpu_temp_c = self.pdh.as_ref().and_then(ThermalPdh::read_c);

        if !self.nvml_tried {
            self.nvml_tried = true;
            self.nvml = Nvml::try_load();
        }
        let (gpu_name, gpu_temp_c, gpu_util_percent) = if let Some(ref nvml) = self.nvml {
            nvml.read()
        } else if !self.smi_off {
            match Command::new("nvidia-smi")
                .args(["--query-gpu=name,temperature.gpu,utilization.gpu", "--format=csv,noheader,nounits"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                Ok(out) if out.status.success() => {
                    let s = String::from_utf8_lossy(&out.stdout);
                    if let Some(line) = s.lines().find(|l| !l.trim().is_empty()) {
                        let mut p = line.split(',').map(str::trim);
                        let name = p.next().map(str::to_string);
                        let temp = p.next().and_then(|v| v.parse::<f32>().ok());
                        let util = p.next().and_then(|v| v.parse::<f32>().ok()).map(|v| v.round().clamp(0.0, 100.0) as u8);
                        (name, temp, util)
                    } else { (None, None, None) }
                }
                _ => {
                    self.smi_off = true;
                    (None, None, None)
                }
            }
        } else { (None, None, None) };

        SysStats { cpu_percent, ram_percent, ram_used_gb, ram_total_gb, cpu_temp_c, gpu_name, gpu_temp_c, gpu_util_percent }
    }
}

static MON: Mutex<Option<Monitor>> = Mutex::new(None);

pub fn sample() -> SysStats {
    let mut g = MON.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Monitor::new).sample()
}
