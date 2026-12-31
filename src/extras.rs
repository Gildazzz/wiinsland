//! Quick Notes (sticky note satu baris tersimpan lokal) dan Local Weather (Open-Meteo WinHTTP
//! dengan cache offline & lokasi manual).

use crate::{music::percent_encode, settings::data_dir};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickNote {
    pub id: u64,
    pub text: String,
}

#[derive(Default)]
pub struct NotesStore {
    pub items: Vec<QuickNote>,
    next_id: u64,
}

impl NotesStore {
    pub fn load() -> Self {
        let path = notes_path();
        let items: Vec<QuickNote> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let next_id = items.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        Self { items, next_id }
    }

    fn save(&self) {
        let path = notes_path();
        if let Some(p) = path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.items) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn add(&mut self, text: &str) {
        let clean = text.trim().chars().take(120).collect::<String>();
        if clean.is_empty() { return; }
        let id = self.next_id;
        self.next_id += 1;
        self.items.insert(0, QuickNote { id, text: clean });
        self.items.truncate(20);
        self.save();
    }

    pub fn update(&mut self, id: u64, text: &str) {
        let clean = text.trim().chars().take(120).collect::<String>();
        if clean.is_empty() {
            self.delete(id);
            return;
        }
        if let Some(item) = self.items.iter_mut().find(|n| n.id == id) {
            item.text = clean;
            self.save();
        }
    }

    pub fn delete(&mut self, id: u64) {
        self.items.retain(|n| n.id != id);
        self.save();
    }
}

fn notes_path() -> PathBuf {
    data_dir().join("notes.json")
}

// ---------- Cuaca Lokal (Open-Meteo, tanpa API key) ----------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherInfo {
    pub city: String,
    pub temp_c: f32,
    pub condition: String,
    pub code: u32,
    pub is_day: bool,
    pub updated_label: String,
    pub offline: bool,
}

fn weather_cache_path() -> PathBuf {
    data_dir().join("weather.json")
}

pub fn load_cached_weather() -> Option<WeatherInfo> {
    std::fs::read_to_string(weather_cache_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save_cached_weather(info: &WeatherInfo) {
    let p = weather_cache_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(info) {
        let _ = std::fs::write(p, json);
    }
}

pub fn weather_code_label(code: u32) -> &'static str {
    match code {
        0 => "Cerah",
        1..=2 => "Cerah berawan",
        3 => "Berawan",
        45 | 48 => "Berkabut",
        51..=57 => "Gerimis",
        61..=67 => "Hujan",
        71..=77 => "Salju",
        80..=82 => "Hujan deras",
        95..=99 => "Badai petir",
        _ => "Berawan",
    }
}

pub fn geocode_city(city: &str) -> Option<(String, f64, f64)> {
    let path = format!(
        "/v1/search?name={}&count=1&language=id&format=json",
        percent_encode(city.trim())
    );
    let body = http_get_utf8("geocoding-api.open-meteo.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let first = v.get("results")?.get(0)?;
    let name = first.get("name")?.as_str()?.to_string();
    let lat = first.get("latitude")?.as_f64()?;
    let lon = first.get("longitude")?.as_f64()?;
    Some((name, lat, lon))
}

pub fn fetch_weather(city: &str, lat: f64, lon: f64, now_label: &str) -> Option<WeatherInfo> {
    let path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,is_day"
    );
    let body = http_get_utf8("api.open-meteo.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let cur = v.get("current")?;
    let temp_c = cur.get("temperature_2m")?.as_f64()? as f32;
    let code = cur.get("weather_code").and_then(|c| c.as_u64()).unwrap_or(0) as u32;
    let is_day = cur.get("is_day").and_then(|d| d.as_u64()).unwrap_or(1) != 0;
    let info = WeatherInfo {
        city: city.to_string(),
        temp_c,
        condition: weather_code_label(code).into(),
        code,
        is_day,
        updated_label: now_label.to_string(),
        offline: false,
    };
    save_cached_weather(&info);
    Some(info)
}

pub fn http_get_utf8(host: &str, path: &str) -> Option<String> {
    use windows::{
        Win32::Networking::WinHttp::{
            INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
            WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
            WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
            WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
            WinHttpSetTimeouts,
        },
        core::PCWSTR,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe {
        let ua = wide("Wiinsland/5.5");
        let session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() { return None; }
        let _ = WinHttpSetTimeouts(session, 3500, 3500, 3500, 4000);

        let host_w = wide(host);
        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let verb = wide("GET");
        let path_w = wide(path);
        let request = WinHttpOpenRequest(
            connect,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return None;
        }
        let ok = WinHttpSendRequest(request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(request, std::ptr::null_mut()).is_ok();
        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let ok2 = ok
            && WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut _),
                &mut status_len,
                std::ptr::null_mut(),
            )
            .is_ok()
            && status == 200;

        let mut data = Vec::new();
        if ok2 {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let take = (avail as usize).min(262_144usize.saturating_sub(data.len()));
                if take == 0 { break; }
                let start = data.len();
                data.resize(start + take, 0);
                let mut read: u32 = 0;
                if WinHttpReadData(request, data[start..].as_mut_ptr() as *mut _, take as u32, &mut read).is_err() {
                    break;
                }
                data.truncate(start + read as usize);
                if read == 0 { break; }
            }
        }
        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        (!data.is_empty()).then(|| String::from_utf8(data).ok()).flatten()
    }
}
