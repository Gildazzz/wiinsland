//! Data lagu, parsing lirik LRC, encoding thumbnail Base64, dan utilitas murni
//! tanpa API Windows agar mudah diuji unit.

const TICKS_PER_SECOND: i64 = 10_000_000;
const MAX_TEXT_CHARS: usize = 160;
/// Batas ukuran gambar album/thumbnail (2 MB) agar memori dan IPC tetap ringan.
pub const MAX_THUMBNAIL_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    /// Nama pemutar yang mudah dibaca, misalnya "Spotify" atau "Chrome (web)".
    pub source: String,
    pub playing: bool,
    pub position_secs: Option<u64>,
    pub duration_secs: Option<u64>,
    pub start_ticks: i64,
    pub can_previous: bool,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_seek: bool,
}

impl Track {
    pub fn status_text(&self) -> &'static str {
        if self.playing { "Diputar" } else { "Dijeda" }
    }

    pub fn progress(&self) -> Option<f32> {
        match (self.position_secs, self.duration_secs) {
            (Some(position), Some(duration)) if duration > 0 => {
                Some((position as f32 / duration as f32).clamp(0.0, 1.0))
            }
            _ => None,
        }
    }

    pub fn time_label(&self) -> Option<String> {
        match (self.position_secs, self.duration_secs) {
            (Some(position), Some(duration)) if duration > 0 => Some(format!(
                "{} / {}",
                format_time(position.min(duration)),
                format_time(duration)
            )),
            _ => None,
        }
    }

    pub fn seek_ticks(&self, target_secs: u64) -> i64 {
        let clamped = match self.duration_secs {
            Some(dur) if dur > 0 => target_secs.min(dur),
            _ => target_secs,
        };
        let delta = (clamped as i64).saturating_mul(TICKS_PER_SECOND);
        self.start_ticks.saturating_add(delta)
    }
}

pub fn format_time(total_secs: u64) -> String {
    let (hours, minutes, seconds) = (total_secs / 3600, total_secs / 60 % 60, total_secs % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_TEXT_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn friendly_source(app_id: &str) -> String {
    let id = app_id.trim();
    let lower = id.to_ascii_lowercase();
    const KNOWN: [(&str, &str); 19] = [
        ("spotify", "Spotify"),
        ("zunemusic", "Media Player"),
        ("wmplayer", "Windows Media Player"),
        ("vlc", "VLC"),
        ("foobar", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("aimp", "AIMP"),
        ("winamp", "Winamp"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("deezer", "Deezer"),
        ("tidal", "TIDAL"),
        ("youtube", "YouTube"),
        ("msedge", "Edge (web)"),
        ("microsoftedge", "Edge (web)"),
        ("chrome", "Chrome (web)"),
        ("firefox", "Firefox (web)"),
        ("brave", "Brave (web)"),
        ("opera", "Opera (web)"),
    ];
    if let Some((_, name)) = KNOWN.iter().find(|(needle, _)| lower.contains(needle)) {
        return (*name).to_string();
    }
    if lower.contains("vivaldi") {
        return "Vivaldi (web)".into();
    }
    if id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit()) {
        return "Firefox (web)".into();
    }
    prettify(id)
}

fn prettify(id: &str) -> String {
    let id = id.split('!').next().unwrap_or(id);
    let id = id
        .strip_suffix(".exe")
        .or_else(|| id.strip_suffix(".EXE"))
        .unwrap_or(id);
    let id = id.split('_').next().unwrap_or(id);
    let id = id.rsplit('.').next().unwrap_or(id);
    if id.is_empty() {
        "Pemutar media".into()
    } else {
        id.to_string()
    }
}

pub struct Candidate {
    pub app_id: String,
    pub track: Track,
}

pub fn choose_index(candidates: &[Candidate], current_app_id: Option<&str>) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| {
            let current = current_app_id.is_some_and(|id| id == c.app_id);
            u8::from(!c.track.playing) * 2 + u8::from(!current)
        })
        .map(|(idx, _)| idx)
}

#[cfg_attr(windows, allow(dead_code))]
pub fn choose(candidates: Vec<Candidate>, current_app_id: Option<&str>) -> Option<Track> {
    let idx = choose_index(&candidates, current_app_id)?;
    candidates.into_iter().nth(idx).map(|c| c.track)
}

pub fn timeline_secs(
    start: i64,
    end: i64,
    position: i64,
    last_updated: i64,
    now: i64,
    playing: bool,
) -> (Option<u64>, Option<u64>) {
    let duration = end.saturating_sub(start);
    if duration <= 0 {
        return (None, None);
    }
    let mut elapsed = position.saturating_sub(start).max(0);
    if playing && last_updated > 0 && now > last_updated {
        elapsed = elapsed.saturating_add(now - last_updated);
    }
    let elapsed = elapsed.min(duration);
    (
        Some((elapsed / TICKS_PER_SECOND) as u64),
        Some((duration / TICKS_PER_SECOND) as u64),
    )
}

pub fn detect_image_mime(bytes: &[u8], hinted: &str) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    match hinted.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "image/bmp" => Some("image/bmp"),
        _ => None,
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map_or(0, u32::from);
        let b2 = chunk.get(2).copied().map_or(0, u32::from);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn thumbnail_data_url(bytes: &[u8], content_type: &str) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    let mime = detect_image_mime(bytes, content_type)?;
    let encoded = encode_base64(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct LrcLine {
    pub time_secs: f64,
    pub text: String,
}

/// Mengurai format lirik tersinkronisasi LRC (`[mm:ss.xx] baris lirik`).
pub fn parse_lrc(raw: &str) -> Vec<LrcLine> {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut timestamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close_idx) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..close_idx];
            if let Some(secs) = parse_lrc_timestamp(tag) {
                timestamps.push(secs);
                rest = &after_open[close_idx + 1..];
            } else {
                // Tag metadata seperti [ar:...] atau [ti:...]
                timestamps.clear();
                rest = "";
                break;
            }
        }
        let text = sanitize(rest);
        if text.is_empty() {
            continue;
        }
        for time_secs in timestamps {
            lines.push(LrcLine {
                time_secs,
                text: text.clone(),
            });
        }
    }
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<f64> {
    let (mins_str, secs_part) = tag.split_once(':')?;
    if mins_str.is_empty() || !mins_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mins: f64 = mins_str.parse().ok()?;
    let (secs_str, frac_secs) = if let Some((s, frac)) = secs_part.split_once('.') {
        if !s.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let denom = 10f64.powi(frac.len().min(6) as i32);
        let frac_val: f64 = if frac.is_empty() {
            0.0
        } else {
            frac[..frac.len().min(6)].parse().ok()?
        };
        (s, frac_val / denom)
    } else if secs_part.bytes().all(|b| b.is_ascii_digit()) {
        (secs_part, 0.0)
    } else {
        return None;
    };
    let secs: f64 = secs_str.parse().ok()?;
    Some(mins * 60.0 + secs + frac_secs)
}

pub fn lyric_at_time(lines: &[LrcLine], pos_secs: u64) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let target = pos_secs as f64 + 0.35;
    let idx = lines.partition_point(|l| l.time_secs <= target);
    if idx == 0 {
        None
    } else {
        Some(lines[idx - 1].text.clone())
    }
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, playing: bool) -> Track {
        Track {
            title: title.into(),
            artist: "Artis".into(),
            source: "Sumber".into(),
            playing,
            position_secs: None,
            duration_secs: None,
            start_ticks: 0,
            can_previous: true,
            can_play_pause: true,
            can_next: true,
            can_seek: true,
        }
    }

    fn candidate(app_id: &str, title: &str, playing: bool) -> Candidate {
        Candidate {
            app_id: app_id.into(),
            track: track(title, playing),
        }
    }

    #[test]
    fn formats_minutes_and_hours() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(65), "1:05");
        assert_eq!(format_time(3600), "1:00:00");
        assert_eq!(format_time(3725), "1:02:05");
    }

    #[test]
    fn names_known_players() {
        assert_eq!(friendly_source("Spotify.exe"), "Spotify");
        assert_eq!(friendly_source("chrome.exe"), "Chrome (web)");
        assert_eq!(friendly_source("308046B0AF4A39CB"), "Firefox (web)");
        assert_eq!(friendly_source(""), "Pemutar media");
    }

    #[test]
    fn prefers_playing_then_current_session() {
        let picked = choose(
            vec![
                candidate("Chrome", "Dijeda", false),
                candidate("Spotify.exe", "Diputar", true),
            ],
            Some("Chrome"),
        );
        assert_eq!(picked.unwrap().title, "Diputar");
    }

    #[test]
    fn timeline_and_seek_ticks_work() {
        let s = TICKS_PER_SECOND;
        let (pos, dur) = timeline_secs(0, 200 * s, 30 * s, 1_000 * s, 1_005 * s, true);
        assert_eq!((pos, dur), (Some(35), Some(200)));

        let mut t = track("Lagu", true);
        t.start_ticks = 10 * s;
        t.duration_secs = Some(200);
        assert_eq!(t.seek_ticks(50), 60 * s);
        assert_eq!(t.seek_ticks(500), 210 * s);
    }

    #[test]
    fn encodes_base64_and_detects_mime() {
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2];
        assert_eq!(detect_image_mime(&png, ""), Some("image/png"));
        assert_eq!(detect_image_mime(b"<svg></svg>", "image/svg+xml"), None);
    }

    #[test]
    fn parses_lrc_and_looks_up_active_line() {
        let raw = "[ti:Test]\n[00:05.00]Baris satu\n[00:12.50][00:40.00]Reff\n[00:20]Baris dua\n";
        let parsed = parse_lrc(raw);
        assert_eq!(parsed.len(), 4);
        assert_eq!(lyric_at_time(&parsed, 2), None);
        assert_eq!(lyric_at_time(&parsed, 5).as_deref(), Some("Baris satu"));
        assert_eq!(lyric_at_time(&parsed, 15).as_deref(), Some("Reff"));
        assert_eq!(lyric_at_time(&parsed, 22).as_deref(), Some("Baris dua"));
        assert_eq!(lyric_at_time(&parsed, 45).as_deref(), Some("Reff"));
    }

    #[test]
    fn percent_encodes_query_strings() {
        assert_eq!(percent_encode("A & B/C"), "A%20%26%20B%2FC");
    }
}
