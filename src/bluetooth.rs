//! Deteksi perangkat Bluetooth tersambung/terputus dan pembacaan persentase baterai
//! melalui WinRT `BluetoothDevice` + properti PnP `DEVPKEY_Bluetooth_BatteryLevel`.

use std::{collections::HashMap, os::windows::process::CommandExt, process::Command};
use windows::{
    Devices::{
        Bluetooth::{BluetoothConnectionStatus, BluetoothDevice},
        Enumeration::DeviceInformation,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtDeviceInfo {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtNotification {
    pub label: String,
    pub state_text: String,
    pub active: bool,
    pub low_battery: bool,
}

fn read_pnp_batteries() -> HashMap<String, u8> {
    let mut map = HashMap::new();
    let script = "Get-PnpDevice -Class Bluetooth -Status OK -EA SilentlyContinue | ForEach-Object { $p = Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2' -EA SilentlyContinue; if ($p -and $p.Data -ne $null) { \"$($_.FriendlyName)|$($p.Data)\" } }";
    let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else { return map; };
    if !out.status.success() { return map; }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some((name, val)) = line.trim().rsplit_once('|') {
            if let Ok(pct) = val.trim().parse::<u8>() {
                map.insert(name.trim().to_ascii_lowercase(), pct.min(100));
            }
        }
    }
    map
}

pub fn poll_devices() -> Vec<BtDeviceInfo> {
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut results = Vec::new();
    let Ok(selector) = BluetoothDevice::GetDeviceSelector() else { return results; };
    let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else { return results; };
    let Ok(list) = op.get() else { return results; };
    let count = list.Size().unwrap_or(0);
    let mut any_connected = false;
    for idx in 0..count {
        let Ok(dev) = list.GetAt(idx) else { continue; };
        let id = dev.Id().map(|s| s.to_string_lossy()).unwrap_or_default();
        let name = dev.Name().map(|s| s.to_string_lossy()).unwrap_or_default();
        if id.is_empty() || name.is_empty() { continue; }
        let connected = BluetoothDevice::FromIdAsync(&dev.Id().unwrap_or_default())
            .ok()
            .and_then(|o| o.get().ok())
            .and_then(|bd| bd.ConnectionStatus().ok())
            .is_some_and(|st| st == BluetoothConnectionStatus::Connected);
        if connected { any_connected = true; }
        results.push(BtDeviceInfo { id, name, connected, battery: None });
    }
    if any_connected {
        let bats = read_pnp_batteries();
        for d in &mut results {
            if d.connected {
                let key = d.name.to_ascii_lowercase();
                if let Some(&b) = bats.get(&key).or_else(|| bats.iter().find(|(k, _)| k.contains(&key) || key.contains(k.as_str())).map(|(_, v)| v)) {
                    d.battery = Some(b);
                }
            }
        }
    }
    results
}

pub struct BtTracker {
    prev: HashMap<String, BtDeviceInfo>,
    low_warned: HashMap<String, bool>,
    initialized: bool,
}

impl BtTracker {
    pub fn new() -> Self {
        Self { prev: HashMap::new(), low_warned: HashMap::new(), initialized: false }
    }

    pub fn update(&mut self, current: Vec<BtDeviceInfo>) -> Vec<BtNotification> {
        let mut notes = Vec::new();
        let mut next = HashMap::new();
        for dev in current {
            if self.initialized {
                match self.prev.get(&dev.id) {
                    Some(old) if old.connected != dev.connected => {
                        let text = if dev.connected {
                            dev.battery.map_or("Tersambung".into(), |b| format!("Tersambung \u{00b7} {b}%"))
                        } else {
                            "Terputus".into()
                        };
                        notes.push(BtNotification {
                            label: dev.name.clone(),
                            state_text: text,
                            active: dev.connected,
                            low_battery: dev.connected && dev.battery.is_some_and(|b| b <= 20),
                        });
                        if !dev.connected { self.low_warned.remove(&dev.id); }
                    }
                    None if dev.connected => {
                        notes.push(BtNotification {
                            label: dev.name.clone(),
                            state_text: dev.battery.map_or("Tersambung".into(), |b| format!("Tersambung \u{00b7} {b}%")),
                            active: true,
                            low_battery: dev.battery.is_some_and(|b| b <= 20),
                        });
                    }
                    _ => {}
                }
                if dev.connected {
                    if let Some(b) = dev.battery {
                        if b <= 20 && !self.low_warned.get(&dev.id).copied().unwrap_or(false) {
                            self.low_warned.insert(dev.id.clone(), true);
                            notes.push(BtNotification {
                                label: format!("{} rendah", dev.name),
                                state_text: format!("Baterai {b}%"),
                                active: false,
                                low_battery: true,
                            });
                        } else if b > 25 {
                            self.low_warned.remove(&dev.id);
                        }
                    }
                }
            }
            next.insert(dev.id.clone(), dev);
        }
        self.prev = next;
        self.initialized = true;
        notes
    }

    pub fn connected_devices(&self) -> Vec<BtDeviceInfo> {
        let mut list: Vec<BtDeviceInfo> = self.prev.values().filter(|d| d.connected).cloned().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }
}
