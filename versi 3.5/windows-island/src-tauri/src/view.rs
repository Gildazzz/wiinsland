//! Data yang dikirim ke tampilan JavaScript.
//!
//! Semua teks (jam, tanggal, status lagu, label waktu) sudah diformat di sini
//! memakai logika yang sama dengan versi sebelumnya, jadi JavaScript tinggal
//! menaruhnya ke layar. Nama field di sini adalah kontrak dengan `src/main.js`.

use crate::{
    model::{ClockMode, Snapshot, format_clock},
    music::Track,
};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PowerView {
    /// "76%", "N/A", atau "--%".
    pub text: String,
    pub description: &'static str,
    /// "low", "plugged", "normal", atau "muted". Menentukan warna.
    pub tone: &'static str,
    /// Isi ikon baterai, 0 sampai 100. `None` jika tidak diketahui.
    pub percent: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClockView {
    pub time: String,
    pub date: String,
    pub weekday: &'static str,
    /// 12 atau 24.
    pub mode: u8,
    pub power: PowerView,
}

impl ClockView {
    pub fn new(snapshot: Snapshot, mode: ClockMode) -> Self {
        Self {
            time: format_clock(snapshot.hour, snapshot.minute, mode),
            date: snapshot.date(),
            weekday: snapshot.weekday_name(),
            mode: mode.hours(),
            power: PowerView {
                text: snapshot.power.percentage(),
                description: snapshot.power.description(),
                tone: snapshot.power.tone().as_str(),
                percent: snapshot.power.percent(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MusicView {
    pub title: String,
    pub artist: String,
    /// Nama pemutar, misalnya "Spotify" atau "Chrome (web)".
    pub source: String,
    pub playing: bool,
    /// "Diputar" atau "Dijeda".
    pub status: &'static str,
    /// "1:23 / 3:45", `None` jika pemutar tidak melaporkan durasi.
    pub time: Option<String>,
    /// 0 sampai 1, `None` jika pemutar tidak melaporkan durasi.
    pub progress: Option<f32>,
}

impl From<&Track> for MusicView {
    fn from(track: &Track) -> Self {
        Self {
            title: track.title.clone(),
            artist: track.artist.clone(),
            source: track.source.clone(),
            playing: track.playing,
            status: track.status_text(),
            time: track.time_label(),
            progress: track.progress(),
        }
    }
}

/// Jawaban untuk command `get_state`: kondisi awal saat tampilan selesai dimuat.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StateView {
    pub clock: ClockView,
    pub music: Option<MusicView>,
    /// Data URL gambar album / thumbnail video saat ini, `None` jika tidak tersedia.
    pub thumbnail: Option<String>,
    /// "small" atau "medium".
    pub idle_size: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Power;
    use serde_json::json;

    fn snapshot() -> Snapshot {
        Snapshot {
            year: 2026,
            month: 12,
            day: 20,
            weekday: 0,
            hour: 21,
            minute: 5,
            power: Power::Battery {
                percent: Some(76),
                plugged: Some(true),
                charging: true,
            },
        }
    }

    fn track() -> Track {
        Track {
            title: "Judul".into(),
            artist: "Artis".into(),
            source: "Spotify".into(),
            playing: true,
            position_secs: Some(83),
            duration_secs: Some(225),
        }
    }

    #[test]
    fn clock_view_has_the_shape_javascript_expects() {
        let view = ClockView::new(snapshot(), ClockMode::H12);
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            json!({
                "time": "9:05 PM",
                "date": "20/12/2026",
                "weekday": "Minggu",
                "mode": 12,
                "power": {
                    "text": "76%",
                    "description": "Sedang mengisi daya",
                    "tone": "plugged",
                    "percent": 76
                }
            })
        );
    }

    #[test]
    fn clock_view_follows_the_chosen_mode() {
        assert_eq!(ClockView::new(snapshot(), ClockMode::H24).time, "21:05");
        assert_eq!(ClockView::new(snapshot(), ClockMode::H24).mode, 24);
    }

    #[test]
    fn music_view_has_the_shape_javascript_expects() {
        let mut value = serde_json::to_value(MusicView::from(&track())).unwrap();
        // Pecahan desimal tidak dibandingkan persis; 83 dari 225 detik = 36,9%.
        let progress = value["progress"].as_f64().unwrap();
        assert!((progress - 83.0 / 225.0).abs() < 1e-6);
        value.as_object_mut().unwrap().remove("progress");
        assert_eq!(
            value,
            json!({
                "title": "Judul",
                "artist": "Artis",
                "source": "Spotify",
                "playing": true,
                "status": "Diputar",
                "time": "1:23 / 3:45"
            })
        );
    }

    #[test]
    fn music_view_without_duration_has_no_progress() {
        let mut live = track();
        live.position_secs = None;
        live.duration_secs = None;
        live.playing = false;
        let value = serde_json::to_value(MusicView::from(&live)).unwrap();
        assert_eq!(value["status"], "Dijeda");
        assert_eq!(value["playing"], false);
        assert!(value["time"].is_null());
        assert!(value["progress"].is_null());
    }

    #[test]
    fn no_track_is_sent_as_null() {
        let none: Option<MusicView> = None;
        assert!(serde_json::to_value(none).unwrap().is_null());
    }

    #[test]
    fn state_view_includes_idle_size_and_thumbnail() {
        let state = StateView {
            clock: ClockView::new(snapshot(), ClockMode::H24),
            music: Some(MusicView::from(&track())),
            thumbnail: Some("data:image/png;base64,AA==".into()),
            idle_size: "small",
        };
        let value = serde_json::to_value(&state).unwrap();
        assert_eq!(value["idle_size"], "small");
        assert_eq!(value["thumbnail"], "data:image/png;base64,AA==");
    }
}
