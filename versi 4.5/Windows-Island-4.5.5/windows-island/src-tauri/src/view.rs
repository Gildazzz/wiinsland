//! Kontrak data JSON yang dikirim backend Rust ke tampilan JavaScript.

use crate::{
    audio::AudioInfo,
    autostart::AutostartStatus,
    clipboard::ClipboardItem,
    file_tray::TrayItem,
    model::{ClockMode, Settings, Snapshot, format_clock},
    music::Track,
    productivity::ProductivityView,
    sysmon::SysStats,
};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PowerView {
    pub text: String,
    pub description: &'static str,
    pub tone: &'static str,
    pub percent: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClockView {
    pub time: String,
    pub date: String,
    pub weekday: &'static str,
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
    pub source: String,
    pub playing: bool,
    pub status: &'static str,
    pub time: Option<String>,
    pub progress: Option<f32>,
    pub position_secs: Option<u64>,
    pub duration_secs: Option<u64>,
    pub can_previous: bool,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_seek: bool,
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
            position_secs: track.position_secs,
            duration_secs: track.duration_secs,
            can_previous: track.can_previous,
            can_play_pause: track.can_play_pause,
            can_next: track.can_next,
            can_seek: track.can_seek,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EyeLookView {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct StateView {
    pub clock: ClockView,
    pub music: Option<MusicView>,
    pub thumbnail: Option<String>,
    pub lyric: Option<String>,
    pub audio: AudioInfo,
    pub sysmon: SysStats,
    pub clipboard: Vec<ClipboardItem>,
    pub tray: Vec<TrayItem>,
    pub productivity: ProductivityView,
    pub settings: Settings,
    pub autostart: AutostartStatus,
    pub launched_via_autostart: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Power;
    use serde_json::json;

    #[test]
    fn music_view_includes_controls_and_positions() {
        let t = Track {
            title: "Lagu".into(),
            artist: "Artis".into(),
            source: "Spotify".into(),
            playing: true,
            position_secs: Some(60),
            duration_secs: Some(180),
            start_ticks: 0,
            can_previous: true,
            can_play_pause: true,
            can_next: false,
            can_seek: true,
        };
        let v = serde_json::to_value(MusicView::from(&t)).unwrap();
        assert_eq!(v["can_previous"], true);
        assert_eq!(v["can_next"], false);
        assert_eq!(v["can_seek"], true);
        assert_eq!(v["position_secs"], 60);
        assert_eq!(v["duration_secs"], 180);
    }

    #[test]
    fn clock_view_matches_contract() {
        let s = Snapshot {
            year: 2026,
            month: 12,
            day: 25,
            weekday: 5,
            hour: 16,
            minute: 40,
            power: Power::Battery {
                percent: Some(80),
                plugged: Some(true),
                charging: true,
            },
        };
        let v = serde_json::to_value(ClockView::new(s, ClockMode::H24)).unwrap();
        assert_eq!(
            v,
            json!({
                "time": "16:40",
                "date": "25/12/2026",
                "weekday": "Jumat",
                "mode": 24,
                "power": {
                    "text": "80%",
                    "description": "Sedang mengisi daya",
                    "tone": "plugged",
                    "percent": 80
                }
            })
        );
    }
}
