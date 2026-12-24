//! Data lagu yang sedang diputar.
//!
//! Modul ini sengaja tidak memakai API Windows sama sekali, sehingga seluruh
//! logikanya (nama sumber, pemilihan sesi, hitungan waktu) dapat diuji tanpa
//! pemutar musik sungguhan. Pembacaan dari Windows ada di `media_session.rs`;
//! pengubahan menjadi data untuk tampilan JavaScript ada di `view.rs`.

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
}

impl Track {
    pub fn status_text(&self) -> &'static str {
        if self.playing { "Diputar" } else { "Dijeda" }
    }

    /// Kemajuan lagu antara 0 dan 1. `None` jika pemutar tidak melaporkan durasi,
    /// misalnya siaran langsung.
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
}

pub fn format_time(total_secs: u64) -> String {
    let (hours, minutes, seconds) = (total_secs / 3600, total_secs / 60 % 60, total_secs % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Membersihkan teks dari pemutar sebelum digambar: karakter kontrol (misalnya
/// baris baru) diganti spasi dan teks yang terlalu panjang dipotong.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_TEXT_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Mengubah ID aplikasi dari Windows (AppUserModelId) menjadi nama yang mudah dibaca.
/// Pemutar di dalam browser diberi tanda "(web)" karena sumbernya bisa berupa
/// YouTube, Spotify Web, atau situs lain.
pub fn friendly_source(app_id: &str) -> String {
    let id = app_id.trim();
    let lower = id.to_ascii_lowercase();
    // Urutan penting: nama yang lebih spesifik harus berada di atas.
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
    // Firefox memakai ID berupa 16 digit heksadesimal.
    if id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit()) {
        return "Firefox (web)".into();
    }
    prettify(id)
}

fn prettify(id: &str) -> String {
    // Aplikasi Store: "Penerbit.Nama_hash!App". Bagian setelah "!" biasanya hanya "App".
    let id = id.split('!').next().unwrap_or(id);
    let id = id
        .strip_suffix(".exe")
        .or_else(|| id.strip_suffix(".EXE"))
        .unwrap_or(id);
    let id = id.split('_').next().unwrap_or(id); // buang hash penerbit
    let id = id.rsplit('.').next().unwrap_or(id); // "Penerbit.Aplikasi" -> "Aplikasi"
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

/// Mengembalikan indeks sesi terpilih. Lagu yang sedang diputar didahulukan;
/// di antara yang setara, sesi yang dianggap "saat ini" oleh Windows menang.
/// Jika tidak ada yang diputar, lagu yang dijeda ditampilkan.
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

/// Memilih satu sesi untuk ditampilkan. Lagu yang sedang diputar didahulukan;
/// di antara yang setara, sesi yang dianggap "saat ini" oleh Windows menang.
/// Jika tidak ada yang diputar, lagu yang dijeda ditampilkan.
#[cfg_attr(windows, allow(dead_code))]
pub fn choose(candidates: Vec<Candidate>, current_app_id: Option<&str>) -> Option<Track> {
    let idx = choose_index(&candidates, current_app_id)?;
    candidates.into_iter().nth(idx).map(|c| c.track)
}

/// Menentukan tipe MIME raster yang aman dari magic bytes terlebih dahulu,
/// lalu memakai petunjuk `ContentType` bila berupa gambar raster yang diizinkan.
/// Format seperti SVG/HTML sengaja ditolak.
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

/// Encoding Base64 RFC 4648 standar tanpa dependensi crate tambahan.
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

/// Mengubah byte gambar menjadi URL `data:` yang aman untuk `<img src>`.
pub fn thumbnail_data_url(bytes: &[u8], content_type: &str) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    let mime = detect_image_mime(bytes, content_type)?;
    let encoded = encode_base64(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

/// Menghitung posisi dan durasi dalam detik. Semua masukan memakai satuan 100 ns
/// (seperti `TimeSpan` dan `DateTime` Windows). `last_updated` dan `now` memakai
/// epoch yang sama. Pemutar hanya melaporkan posisi sesekali, jadi saat lagu
/// berjalan posisi diperkirakan dengan menambahkan waktu sejak laporan terakhir.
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
        assert_eq!(format_time(3599), "59:59");
        assert_eq!(format_time(3600), "1:00:00");
        assert_eq!(format_time(3725), "1:02:05");
    }

    #[test]
    fn names_known_players() {
        assert_eq!(friendly_source("Spotify.exe"), "Spotify");
        assert_eq!(
            friendly_source("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(friendly_source("Chrome"), "Chrome (web)");
        assert_eq!(friendly_source("chrome.exe"), "Chrome (web)");
        assert_eq!(friendly_source("MSEdge"), "Edge (web)");
        assert_eq!(friendly_source("308046B0AF4A39CB"), "Firefox (web)");
        assert_eq!(
            friendly_source("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Media Player"
        );
        assert_eq!(friendly_source("vlc.exe"), "VLC");
    }

    #[test]
    fn unknown_players_get_a_readable_name() {
        assert_eq!(friendly_source("MyPlayer.exe"), "MyPlayer");
        assert_eq!(
            friendly_source("Contoso.CoolPlayer_abc123!App"),
            "CoolPlayer"
        );
        assert_eq!(friendly_source("Contoso.CoolPlayer"), "CoolPlayer");
        assert_eq!(friendly_source(""), "Pemutar media");
    }

    #[test]
    fn sanitizes_player_text() {
        assert_eq!(sanitize("  Judul\nBaris dua\t "), "Judul Baris dua");
        assert_eq!(sanitize(&"a".repeat(500)).chars().count(), MAX_TEXT_CHARS);
        assert_eq!(sanitize("Tom & Jerry"), "Tom & Jerry");
    }

    #[test]
    fn prefers_playing_then_current_session() {
        let picked = choose(
            vec![
                candidate("Chrome", "Dijeda di browser", false),
                candidate("Spotify.exe", "Diputar di Spotify", true),
            ],
            Some("Chrome"),
        );
        assert_eq!(picked.unwrap().title, "Diputar di Spotify");

        let picked = choose(
            vec![
                candidate("A", "Pertama", true),
                candidate("B", "Kedua", true),
            ],
            Some("B"),
        );
        assert_eq!(picked.unwrap().title, "Kedua");

        let picked = choose(
            vec![
                candidate("A", "Dijeda A", false),
                candidate("B", "Dijeda B", false),
            ],
            Some("B"),
        );
        assert_eq!(picked.unwrap().title, "Dijeda B");

        assert!(choose(Vec::new(), None).is_none());
    }

    #[test]
    fn ties_keep_the_first_session() {
        let picked = choose(
            vec![candidate("A", "Satu", true), candidate("B", "Dua", true)],
            None,
        );
        assert_eq!(picked.unwrap().title, "Satu");
    }

    #[test]
    fn timeline_extrapolates_while_playing() {
        let s = TICKS_PER_SECOND;
        // Lagu 200 detik, dilaporkan di detik 30, lalu 5 detik berlalu.
        let (pos, dur) = timeline_secs(0, 200 * s, 30 * s, 1_000 * s, 1_005 * s, true);
        assert_eq!((pos, dur), (Some(35), Some(200)));
        // Saat dijeda posisi tidak maju.
        let (pos, _) = timeline_secs(0, 200 * s, 30 * s, 1_000 * s, 1_005 * s, false);
        assert_eq!(pos, Some(30));
        // Tidak melebihi durasi.
        let (pos, _) = timeline_secs(0, 200 * s, 199 * s, 1_000 * s, 1_060 * s, true);
        assert_eq!(pos, Some(200));
        // Awal tidak harus nol.
        let (pos, dur) = timeline_secs(10 * s, 110 * s, 40 * s, 0, 0, true);
        assert_eq!((pos, dur), (Some(30), Some(100)));
    }

    #[test]
    fn timeline_is_hidden_without_duration() {
        assert_eq!(timeline_secs(0, 0, 0, 0, 0, true), (None, None));
        assert_eq!(timeline_secs(5, 5, 9, 0, 0, true), (None, None));
    }

    #[test]
    fn progress_and_labels() {
        let mut t = track("Lagu", true);
        assert_eq!(t.progress(), None);
        assert_eq!(t.time_label(), None);
        t.position_secs = Some(50);
        t.duration_secs = Some(200);
        assert_eq!(t.progress(), Some(0.25));
        assert_eq!(t.time_label().as_deref(), Some("0:50 / 3:20"));
        assert_eq!(t.status_text(), "Diputar");
        t.playing = false;
        assert_eq!(t.status_text(), "Dijeda");
    }

    #[test]
    fn encodes_base64_rfc4648() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn detects_safe_image_mime_and_builds_data_url() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2];
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00];
        let webp = b"RIFF\x00\x00\x00\x00WEBP";
        let gif = b"GIF89a\x01\x00";
        let bmp = b"BM\x00\x00";

        assert_eq!(
            detect_image_mime(&png, "application/octet-stream"),
            Some("image/png")
        );
        assert_eq!(detect_image_mime(&jpeg, ""), Some("image/jpeg"));
        assert_eq!(detect_image_mime(webp, ""), Some("image/webp"));
        assert_eq!(detect_image_mime(gif, ""), Some("image/gif"));
        assert_eq!(detect_image_mime(bmp, ""), Some("image/bmp"));
        assert_eq!(detect_image_mime(b"<svg></svg>", "image/svg+xml"), None);
        assert_eq!(detect_image_mime(b"html", "text/html"), None);
        assert_eq!(detect_image_mime(b"raw", "image/jpg"), Some("image/jpeg"));

        let url = thumbnail_data_url(&png, "").unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        assert!(thumbnail_data_url(&[], "image/png").is_none());
        assert!(thumbnail_data_url(b"<svg/>", "image/svg+xml").is_none());
    }
}
