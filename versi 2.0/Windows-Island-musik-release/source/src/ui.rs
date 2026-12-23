use crate::State;
use crate::model::{ClockMode, Power, format_clock};
use crate::music::{Activity, Track, activity};
use windows_sys::Win32::{
    Foundation::{COLORREF, RECT},
    Graphics::Gdi::*,
};

// Tata letak dalam piksel logis (96 DPI).
pub const COLLAPSED_HEIGHT: i32 = 44;
pub const EXPANDED_HEIGHT: i32 = 198;
const CARD_TOP: i32 = 82;
const CARD_BOTTOM: i32 = 156;
pub const BUTTON_TOP: i32 = 164;
pub const BUTTON_BOTTOM: i32 = 190;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

const BACKGROUND: COLORREF = rgb(20, 22, 27);
const TEXT: COLORREF = rgb(244, 246, 250);
const MUTED: COLORREF = rgb(166, 174, 189);
const DIVIDER: COLORREF = rgb(57, 62, 73);
const ACCENT: COLORREF = rgb(113, 176, 255);
const GREEN: COLORREF = rgb(120, 220, 161);
const RED: COLORREF = rgb(255, 110, 110);
const BUTTON: COLORREF = rgb(39, 43, 52);
const SELECTED: COLORREF = rgb(42, 73, 112);

pub fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

fn rect(x: i32, y: i32, right: i32, bottom: i32, dpi: u32) -> RECT {
    RECT {
        left: scale(x, dpi),
        top: scale(y, dpi),
        right: scale(right, dpi),
        bottom: scale(bottom, dpi),
    }
}

unsafe fn fill(dc: HDC, area: RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        if !brush.is_null() {
            FillRect(dc, &area, brush);
            DeleteObject(brush);
        }
    }
}

unsafe fn rounded(dc: HDC, area: RECT, diameter: i32, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let pen = CreatePen(PS_SOLID, 1, color);
        if brush.is_null() || pen.is_null() {
            if !brush.is_null() {
                DeleteObject(brush);
            }
            if !pen.is_null() {
                DeleteObject(pen);
            }
            return;
        }
        let old_brush = SelectObject(dc, brush);
        let old_pen = SelectObject(dc, pen);
        RoundRect(
            dc,
            area.left,
            area.top,
            area.right,
            area.bottom,
            diameter,
            diameter,
        );
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
        DeleteObject(pen);
        DeleteObject(brush);
    }
}

unsafe fn font(size: i32, weight: u32, dpi: u32) -> HFONT {
    let face: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
    unsafe {
        CreateFontW(
            -scale(size, dpi),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        )
    }
}

unsafe fn label_with(
    dc: HDC,
    text: &str,
    mut area: RECT,
    color: COLORREF,
    face: HFONT,
    alignment: u32,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let old = if face.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(dc, face)
        };
        SetTextColor(dc, color);
        // Judul lagu bisa panjang, jadi teks yang tidak muat dipotong dengan "...".
        let flags = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | alignment;
        DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut area, flags);
        if !old.is_null() {
            SelectObject(dc, old);
        }
    }
}

unsafe fn label(dc: HDC, text: &str, area: RECT, color: COLORREF, face: HFONT, centered: bool) {
    unsafe {
        label_with(
            dc,
            text,
            area,
            color,
            face,
            if centered { DT_CENTER } else { 0 },
        );
    }
}

unsafe fn label_right(dc: HDC, text: &str, area: RECT, color: COLORREF, face: HFONT) {
    unsafe {
        label_with(dc, text, area, color, face, DT_RIGHT);
    }
}

fn battery_color(power: Power) -> COLORREF {
    match power {
        Power::Battery {
            percent: Some(0..=15),
            ..
        } => RED,
        Power::Battery {
            plugged: Some(true),
            ..
        } => GREEN,
        Power::Battery {
            percent: Some(_), ..
        } => TEXT,
        _ => MUTED,
    }
}

unsafe fn battery_icon(dc: HDC, x: i32, y: i32, power: Power, dpi: u32) {
    let color = battery_color(power);
    unsafe {
        rounded(dc, rect(x, y, x + 21, y + 12, dpi), scale(4, dpi), color);
        rounded(
            dc,
            rect(x + 2, y + 2, x + 19, y + 10, dpi),
            scale(2, dpi),
            BACKGROUND,
        );
        fill(dc, rect(x + 21, y + 4, x + 23, y + 8, dpi), color);
        if let Power::Battery {
            percent: Some(percent),
            ..
        } = power
        {
            let width = (15 * i32::from(percent) + 99) / 100;
            if width > 0 {
                rounded(
                    dc,
                    rect(x + 3, y + 3, x + 3 + width, y + 9, dpi),
                    scale(2, dpi),
                    color,
                );
            }
        }
    }
}

/// Batang vertikal yang dipusatkan pada `center_y`; dipakai untuk ikon
/// equalizer (diputar), jeda, dan equalizer datar (tidak ada lagu).
unsafe fn bars(
    dc: HDC,
    x: i32,
    center_y: i32,
    heights: &[i32],
    bar_width: i32,
    gap: i32,
    color: COLORREF,
    dpi: u32,
) {
    for (index, &bar_height) in heights.iter().enumerate() {
        let left = x + index as i32 * (bar_width + gap);
        unsafe {
            rounded(
                dc,
                rect(
                    left,
                    center_y - bar_height / 2,
                    left + bar_width,
                    center_y - bar_height / 2 + bar_height,
                    dpi,
                ),
                scale(bar_width, dpi),
                color,
            );
        }
    }
}

/// Penanda kecil di bar yang tertutup. Saat tidak ada lagu tetap berupa titik biru seperti semula.
unsafe fn collapsed_marker(dc: HDC, left: i32, music: Option<&Track>, dpi: u32) {
    unsafe {
        match activity(music) {
            Activity::Idle => rounded(
                dc,
                rect(left + 14, 19, left + 20, 25, dpi),
                scale(6, dpi),
                ACCENT,
            ),
            Activity::Playing => bars(dc, left + 12, 22, &[8, 14, 10], 3, 2, GREEN, dpi),
            Activity::Paused => bars(dc, left + 14, 22, &[10, 10], 3, 4, MUTED, dpi),
        }
    }
}

/// Kartu "sedang diputar" di panel yang terbuka.
unsafe fn music_card(
    dc: HDC,
    music: Option<&Track>,
    title_font: HFONT,
    small_font: HFONT,
    dpi: u32,
) {
    let top = CARD_TOP;
    unsafe {
        rounded(
            dc,
            rect(16, top, 384, CARD_BOTTOM, dpi),
            scale(12, dpi),
            BUTTON,
        );
        rounded(
            dc,
            rect(26, top + 10, 62, top + 46, dpi),
            scale(8, dpi),
            BACKGROUND,
        );
        let icon_y = top + 28;
        match music {
            Some(track) => {
                if track.playing {
                    bars(dc, 35, icon_y, &[12, 20, 15], 4, 3, GREEN, dpi);
                } else {
                    bars(dc, 36, icon_y, &[16, 16], 5, 6, MUTED, dpi);
                }
                label(
                    dc,
                    &format!("{} \u{b7} {}", track.source, track.status_text()),
                    rect(74, top + 4, 276, top + 22, dpi),
                    MUTED,
                    small_font,
                    false,
                );
                if let Some(time) = track.time_label() {
                    label_right(
                        dc,
                        &time,
                        rect(280, top + 4, 374, top + 22, dpi),
                        MUTED,
                        small_font,
                    );
                }
                label(
                    dc,
                    &track.title,
                    rect(74, top + 21, 374, top + 43, dpi),
                    TEXT,
                    title_font,
                    false,
                );
                label(
                    dc,
                    &track.artist,
                    rect(74, top + 41, 374, top + 60, dpi),
                    MUTED,
                    small_font,
                    false,
                );
                if let Some(progress) = track.progress() {
                    let (start, end) = (26, 374);
                    let (bar_top, bar_bottom) = (top + 64, top + 67);
                    rounded(
                        dc,
                        rect(start, bar_top, end, bar_bottom, dpi),
                        scale(3, dpi),
                        DIVIDER,
                    );
                    let filled = ((end - start) as f32 * progress).round() as i32;
                    if filled >= 3 {
                        rounded(
                            dc,
                            rect(start, bar_top, start + filled, bar_bottom, dpi),
                            scale(3, dpi),
                            ACCENT,
                        );
                    }
                }
            }
            None => {
                bars(dc, 35, icon_y, &[4, 4, 4], 4, 3, DIVIDER, dpi);
                label(
                    dc,
                    "Aktivitas musik",
                    rect(74, top + 4, 374, top + 22, dpi),
                    MUTED,
                    small_font,
                    false,
                );
                label(
                    dc,
                    "Tidak ada lagu diputar",
                    rect(74, top + 21, 374, top + 43, dpi),
                    MUTED,
                    title_font,
                    false,
                );
                label(
                    dc,
                    "Putar lagu di Spotify, YouTube, dll.",
                    rect(74, top + 41, 374, top + 60, dpi),
                    MUTED,
                    small_font,
                    false,
                );
            }
        }
    }
}

pub unsafe fn render(dc: HDC, state: State, music: Option<&Track>, width: i32, height: i32) {
    let dpi = state.dpi;
    let logical_width = (width * 96 + dpi as i32 / 2) / dpi as i32;
    let left = (logical_width - 338) / 2;
    unsafe {
        fill(
            dc,
            RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            BACKGROUND,
        );
        SetBkMode(dc, TRANSPARENT as i32);
        let clock_font = font(16, FW_SEMIBOLD, dpi);
        let normal_font = font(15, FW_NORMAL, dpi);
        let small_font = font(13, FW_MEDIUM, dpi);
        collapsed_marker(dc, left, music, dpi);
        label(
            dc,
            &format_clock(state.snapshot.hour, state.snapshot.minute, state.mode),
            rect(left + 28, 0, left + 112, 44, dpi),
            TEXT,
            clock_font,
            false,
        );
        fill(dc, rect(left + 117, 14, left + 118, 30, dpi), DIVIDER);
        label(
            dc,
            &state.snapshot.date(),
            rect(left + 130, 0, left + 225, 44, dpi),
            MUTED,
            normal_font,
            false,
        );
        fill(dc, rect(left + 235, 14, left + 236, 30, dpi), DIVIDER);
        battery_icon(dc, left + 248, 16, state.snapshot.power, dpi);
        label(
            dc,
            &state.snapshot.power.percentage(),
            rect(left + 279, 0, left + 330, 44, dpi),
            battery_color(state.snapshot.power),
            normal_font,
            false,
        );

        if state.progress >= 0.99 && state.expanded {
            fill(dc, rect(16, 48, 384, 49, dpi), DIVIDER);
            label(
                dc,
                state.snapshot.weekday_name(),
                rect(18, 51, 160, 77, dpi),
                TEXT,
                normal_font,
                false,
            );
            label(
                dc,
                state.snapshot.power.description(),
                rect(164, 51, 382, 77, dpi),
                MUTED,
                small_font,
                false,
            );
            music_card(dc, music, clock_font, small_font, dpi);
            for (x, right, title, selected) in [
                (16, 80, "12 jam", state.mode == ClockMode::H12),
                (86, 150, "24 jam", state.mode == ClockMode::H24),
                (320, 384, "Keluar", false),
            ] {
                rounded(
                    dc,
                    rect(x, BUTTON_TOP, right, BUTTON_BOTTOM, dpi),
                    scale(10, dpi),
                    if selected { SELECTED } else { BUTTON },
                );
                label(
                    dc,
                    title,
                    rect(x, BUTTON_TOP, right, BUTTON_BOTTOM, dpi),
                    if selected { TEXT } else { MUTED },
                    small_font,
                    true,
                );
            }
        }
        for handle in [clock_font, normal_font, small_font] {
            if !handle.is_null() {
                DeleteObject(handle);
            }
        }
    }
}

pub enum Action {
    Toggle,
    Mode(ClockMode),
    Quit,
    None,
}

pub fn hit_test(state: State, pixel_x: i32, pixel_y: i32) -> Action {
    let x = pixel_x * 96 / state.dpi as i32;
    let y = pixel_y * 96 / state.dpi as i32;
    if (0..COLLAPSED_HEIGHT).contains(&y) {
        return Action::Toggle;
    }
    if state.expanded && state.progress >= 0.99 && (BUTTON_TOP..=BUTTON_BOTTOM).contains(&y) {
        return match x {
            16..=80 => Action::Mode(ClockMode::H12),
            86..=150 => Action::Mode(ClockMode::H24),
            320..=384 => Action::Quit,
            _ => Action::None,
        };
    }
    Action::None
}
