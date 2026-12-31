//! Logika murni musik: pemilihan sesi, hitung posisi/durasi, parser LRC, percent-encoding,
//! serta utilitas penyesuaian warna aksen dominan.

const TICKS_PER_SECOND: i64 = 10_000_000;
const MAX_TEXT_CHARS: usize = 160;
pub const MAX_THUMBNAIL_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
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
            (Some(pos), Some(dur)) if dur > 0 => Some((pos as f32 / dur as f32).clamp(0.0, 1.0)),
            _ => None,
        }
    }

    pub fn time_label(&self) -> Option<String> {
        match (self.position_secs, self.duration_secs) {
            (Some(pos), Some(dur)) if dur > 0 => {
                Some(format!("{} / {}", format_time(pos.min(dur)), format_time(dur)))
            }
            _ => None,
        }
    }

    pub fn seek_ticks(&self, target_secs: u64) -> i64 {
        let clamped = match self.duration_secs {
            Some(dur) if dur > 0 => target_secs.min(dur),
            _ => target_secs,
        };
        self.start_ticks
            .saturating_add((clamped as i64).saturating_mul(TICKS_PER_SECOND))
    }
}

pub fn format_time(total_secs: u64) -> String {
    let (h, m, s) = (total_secs / 3600, total_secs / 60 % 60, total_secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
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
    const KNOWN: [(&str, &str); 18] = [
        ("spotify", "Spotify"),
        ("zunemusic", "Media Player"),
        ("wmplayer", "Media Player"),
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
        ("chrome", "Chrome (web)"),
        ("firefox", "Firefox (web)"),
        ("brave", "Brave (web)"),
        ("opera", "Opera (web)"),
    ];
    if let Some((_, name)) = KNOWN.iter().find(|(n, _)| lower.contains(n)) {
        return (*name).into();
    }
    if id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit()) {
        return "Firefox (web)".into();
    }
    let clean = id.split('!').next().unwrap_or(id);
    let clean = clean.strip_suffix(".exe").or_else(|| clean.strip_suffix(".EXE")).unwrap_or(clean);
    let clean = clean.split('_').next().unwrap_or(clean);
    let clean = clean.rsplit('.').next().unwrap_or(clean);
    if clean.is_empty() { "Media".into() } else { clean.into() }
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
        .map(|(i, _)| i)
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

#[derive(Clone, Debug, PartialEq)]
pub struct LrcLine {
    pub time_secs: f64,
    pub text: String,
}

pub fn parse_lrc(raw: &str) -> Vec<LrcLine> {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some(end) = after.find(']') else { break };
            let tag = &after[..end];
            if let Some(secs) = parse_lrc_ts(tag) {
                times.push(secs);
                rest = &after[end + 1..];
            } else {
                times.clear();
                rest = "";
                break;
            }
        }
        let text = sanitize(rest);
        if text.is_empty() { continue; }
        for t in times {
            lines.push(LrcLine { time_secs: t, text: text.clone() });
        }
    }
    lines.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    lines
}

fn parse_lrc_ts(tag: &str) -> Option<f64> {
    let (m, s_part) = tag.split_once(':')?;
    let mins: f64 = m.parse().ok()?;
    let (s, frac) = if let Some((s, f)) = s_part.split_once('.') {
        let denom = 10f64.powi(f.len().min(6) as i32);
        let fv: f64 = f[..f.len().min(6)].parse().unwrap_or(0.0);
        (s, fv / denom)
    } else {
        (s_part, 0.0)
    };
    Some(mins * 60.0 + s.parse::<f64>().ok()? + frac)
}

pub fn lyric_at_time(lines: &[LrcLine], pos_secs: u64) -> Option<String> {
    if lines.is_empty() { return None; }
    let target = pos_secs as f64 + 0.35;
    let idx = lines.partition_point(|l| l.time_secs <= target);
    if idx == 0 { None } else { Some(lines[idx - 1].text.clone()) }
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Menghitung warna aksen hidup yang terbaca di latar gelap dari array piksel BGRA.
pub fn dominant_accent_from_bgra(bgra: &[u8]) -> [u8; 3] {
    let mut buckets = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 12];
    for px in bgra.chunks_exact(4) {
        let (b, g, r, a) = (px[0] as f32, px[1] as f32, px[2] as f32, px[3]);
        if a < 120 { continue; }
        let (h, s, l) = rgb_to_hsl(r / 255.0, g / 255.0, b / 255.0);
        if l < 0.12 || l > 0.90 || s < 0.16 { continue; }
        let w = s * (1.0 - (l - 0.52).abs());
        let i = ((h * 12.0) as usize).min(11);
        buckets[i].0 += w;
        buckets[i].1 += r * w;
        buckets[i].2 += g * w;
        buckets[i].3 += b * w;
    }
    let best = buckets.iter().max_by(|a, b| a.0.total_cmp(&b.0)).copied().unwrap_or((0.0, 0.0, 0.0, 0.0));
    if best.0 <= 0.25 {
        return [110, 178, 255];
    }
    let (h, s, l) = rgb_to_hsl((best.1 / best.0) / 255.0, (best.2 / best.0) / 255.0, (best.3 / best.0) / 255.0);
    let ts = (s * 1.15).clamp(0.55, 0.88);
    let tl = if l < 0.55 { 0.65 } else { l.clamp(0.58, 0.72) };
    hsl_to_rgb(h, ts, tl)
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-5 { return (0.0, 0.0, l); }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let chan = |mut t: f32| {
        if t < 0.0 { t += 1.0; }
        if t > 1.0 { t -= 1.0; }
        if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t }
        else if t < 0.5 { q }
        else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 }
        else { p }
    };
    [
        (chan(h + 1.0 / 3.0) * 255.0).round() as u8,
        (chan(h) * 255.0).round() as u8,
        (chan(h - 1.0 / 3.0) * 255.0).round() as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_and_computes_dominant_accent() {
        let lines = parse_lrc("[00:04.00]Halo\n[00:10.50]Dunia");
        assert_eq!(lyric_at_time(&lines, 5).as_deref(), Some("Halo"));
        assert_eq!(lyric_at_time(&lines, 12).as_deref(), Some("Dunia"));

        let red_bgra = [20u8, 30, 230, 255, 25, 35, 225, 255];
        let accent = dominant_accent_from_bgra(&red_bgra);
        assert!(accent[0] > accent[1] && accent[0] > accent[2]);
    }
}
