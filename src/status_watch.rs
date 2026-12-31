//! Pop-up status perubahan Caps Lock, Num Lock, Wi-Fi, dan Bluetooth.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Devices::Radios::{Radio, RadioKind, RadioState},
    Win32::{
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL, VK_NUMLOCK},
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popup {
    pub kind: &'static str,
    pub label: String,
    pub state_text: String,
    pub active: bool,
    pub warn: bool,
}

static STOP: AtomicBool = AtomicBool::new(false);

fn toggled(vk: u16) -> bool {
    unsafe { (GetKeyState(i32::from(vk)) & 1) != 0 }
}

fn read_radios() -> (Option<bool>, Option<bool>) {
    let Ok(op) = Radio::GetRadiosAsync() else { return (None, None); };
    let Ok(list) = op.get() else { return (None, None); };
    let n = list.Size().unwrap_or(0);
    let mut wifi = None;
    let mut bt = None;
    for i in 0..n {
        let Ok(r) = list.GetAt(i) else { continue; };
        let Ok(k) = r.Kind() else { continue; };
        let Ok(s) = r.State() else { continue; };
        let on = s == RadioState::On;
        if k == RadioKind::WiFi {
            wifi = Some(wifi.unwrap_or(false) || on);
        } else if k == RadioKind::Bluetooth {
            bt = Some(bt.unwrap_or(false) || on);
        }
    }
    (wifi, bt)
}

pub fn start(on_popup: impl Fn(Popup) + Send + 'static) {
    STOP.store(false, Ordering::Relaxed);
    let _ = thread::Builder::new()
        .name("status-watcher".into())
        .spawn(move || {
            unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
            let mut p_caps = toggled(VK_CAPITAL.0);
            let mut p_num = toggled(VK_NUMLOCK.0);
            let (mut p_wifi, mut p_bt) = read_radios();
            let mut last_radio = Instant::now();

            while !STOP.load(Ordering::Relaxed) {
                let caps = toggled(VK_CAPITAL.0);
                if caps != p_caps {
                    p_caps = caps;
                    on_popup(Popup {
                        kind: "caps",
                        label: "Caps Lock".into(),
                        state_text: if caps { "ON" } else { "OFF" }.into(),
                        active: caps,
                        warn: false,
                    });
                }
                let num = toggled(VK_NUMLOCK.0);
                if num != p_num {
                    p_num = num;
                    on_popup(Popup {
                        kind: "num",
                        label: "Num Lock".into(),
                        state_text: if num { "ON" } else { "OFF" }.into(),
                        active: num,
                        warn: false,
                    });
                }
                if last_radio.elapsed() >= Duration::from_secs(3) {
                    last_radio = Instant::now();
                    let (w, b) = read_radios();
                    if let (Some(c), Some(p)) = (w, p_wifi) {
                        if c != p {
                            on_popup(Popup {
                                kind: "wifi",
                                label: "Wi-Fi".into(),
                                state_text: if c { "Aktif" } else { "Mati" }.into(),
                                active: c,
                                warn: false,
                            });
                        }
                    }
                    if w.is_some() { p_wifi = w; }
                    if let (Some(c), Some(p)) = (b, p_bt) {
                        if c != p {
                            on_popup(Popup {
                                kind: "bluetooth",
                                label: "Bluetooth".into(),
                                state_text: if c { "Aktif" } else { "Mati" }.into(),
                                active: c,
                                warn: false,
                            });
                        }
                    }
                    if b.is_some() { p_bt = b; }
                }
                thread::sleep(Duration::from_millis(160));
            }
        });
}

pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}
