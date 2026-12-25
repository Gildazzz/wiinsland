//! Pemantau perubahan status Caps Lock, Num Lock, Wi-Fi, dan Bluetooth
//! untuk memicu animasi pop-up singkat di Dynamic Island.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StatusPopup {
    /// "caps" | "num" | "wifi" | "bluetooth" | "reminder" | "pomodoro"
    pub kind: &'static str,
    pub label: String,
    pub state_text: String,
    pub active: bool,
}

#[cfg(windows)]
mod imp {
    use super::StatusPopup;
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        Devices::Radios::{Radio, RadioKind, RadioState},
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL, VK_NUMLOCK};

    const KEY_POLL: Duration = Duration::from_millis(160);
    const RADIO_POLL: Duration = Duration::from_secs(3);

    static STOP: AtomicBool = AtomicBool::new(false);

    fn key_toggled(vk: i32) -> bool {
        unsafe { (GetKeyState(vk) & 1) != 0 }
    }

    fn read_radios() -> (Option<bool>, Option<bool>) {
        let Ok(op) = Radio::GetRadiosAsync() else {
            return (None, None);
        };
        let Ok(list) = op.get() else {
            return (None, None);
        };
        let Ok(size) = list.Size() else {
            return (None, None);
        };
        let mut wifi: Option<bool> = None;
        let mut bt: Option<bool> = None;
        for idx in 0..size {
            let Ok(radio) = list.GetAt(idx) else {
                continue;
            };
            let Ok(kind) = radio.Kind() else {
                continue;
            };
            let Ok(state) = radio.State() else {
                continue;
            };
            let on = state == RadioState::On;
            if kind == RadioKind::WiFi {
                wifi = Some(wifi.unwrap_or(false) || on);
            } else if kind == RadioKind::Bluetooth {
                bt = Some(bt.unwrap_or(false) || on);
            }
        }
        (wifi, bt)
    }

    pub fn start(on_popup: impl Fn(StatusPopup) + Send + 'static) {
        STOP.store(false, Ordering::Relaxed);
        let _ = thread::Builder::new()
            .name("status-watcher".into())
            .spawn(move || {
                let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
                let mut prev_caps = key_toggled(VK_CAPITAL as i32);
                let mut prev_num = key_toggled(VK_NUMLOCK as i32);
                let (mut prev_wifi, mut prev_bt) = read_radios();
                let mut last_radio = Instant::now();

                while !STOP.load(Ordering::Relaxed) {
                    let caps = key_toggled(VK_CAPITAL as i32);
                    if caps != prev_caps {
                        prev_caps = caps;
                        on_popup(StatusPopup {
                            kind: "caps",
                            label: "Caps Lock".into(),
                            state_text: if caps { "ON" } else { "OFF" }.into(),
                            active: caps,
                        });
                    }
                    let num = key_toggled(VK_NUMLOCK as i32);
                    if num != prev_num {
                        prev_num = num;
                        on_popup(StatusPopup {
                            kind: "num",
                            label: "Num Lock".into(),
                            state_text: if num { "ON" } else { "OFF" }.into(),
                            active: num,
                        });
                    }

                    if last_radio.elapsed() >= RADIO_POLL {
                        last_radio = Instant::now();
                        let (wifi, bt) = read_radios();
                        if let (Some(curr), Some(prev)) = (wifi, prev_wifi) {
                            if curr != prev {
                                on_popup(StatusPopup {
                                    kind: "wifi",
                                    label: "Wi-Fi".into(),
                                    state_text: if curr { "Aktif" } else { "Mati" }.into(),
                                    active: curr,
                                });
                            }
                        }
                        if wifi.is_some() {
                            prev_wifi = wifi;
                        }
                        if let (Some(curr), Some(prev)) = (bt, prev_bt) {
                            if curr != prev {
                                on_popup(StatusPopup {
                                    kind: "bluetooth",
                                    label: "Bluetooth".into(),
                                    state_text: if curr { "Aktif" } else { "Mati" }.into(),
                                    active: curr,
                                });
                            }
                        }
                        if bt.is_some() {
                            prev_bt = bt;
                        }
                    }

                    thread::sleep(KEY_POLL);
                }
            });
    }

    pub fn stop() {
        STOP.store(true, Ordering::Relaxed);
    }
}

#[cfg(not(windows))]
mod imp {
    use super::StatusPopup;

    pub fn start(_on_popup: impl Fn(StatusPopup) + Send + 'static) {}
    pub fn stop() {}
}

pub use imp::{start, stop};
