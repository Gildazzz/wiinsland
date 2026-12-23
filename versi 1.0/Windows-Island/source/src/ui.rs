use crate::State;
use crate::model::{ClockMode, Power, format_clock};
use windows_sys::Win32::{
    Foundation::{COLORREF, RECT},
    Graphics::Gdi::*,
};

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

unsafe fn label(dc: HDC, text: &str, mut area: RECT, color: COLORREF, face: HFONT, centered: bool) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let old = if face.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(dc, face)
        };
        SetTextColor(dc, color);
        let flags = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | if centered { DT_CENTER } else { 0 };
        DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut area, flags);
        if !old.is_null() {
            SelectObject(dc, old);
        }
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

pub unsafe fn render(dc: HDC, state: State, width: i32, height: i32) {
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
        rounded(
            dc,
            rect(left + 14, 19, left + 20, 25, dpi),
            scale(6, dpi),
            ACCENT,
        );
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
            for (x, right, title, selected) in [
                (16, 80, "12 jam", state.mode == ClockMode::H12),
                (86, 150, "24 jam", state.mode == ClockMode::H24),
                (320, 384, "Keluar", false),
            ] {
                rounded(
                    dc,
                    rect(x, 82, right, 108, dpi),
                    scale(10, dpi),
                    if selected { SELECTED } else { BUTTON },
                );
                label(
                    dc,
                    title,
                    rect(x, 82, right, 108, dpi),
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
    if (0..44).contains(&y) {
        return Action::Toggle;
    }
    if state.expanded && state.progress >= 0.99 && (82..=108).contains(&y) {
        return match x {
            16..=80 => Action::Mode(ClockMode::H12),
            86..=150 => Action::Mode(ClockMode::H24),
            320..=384 => Action::Quit,
            _ => Action::None,
        };
    }
    Action::None
}
