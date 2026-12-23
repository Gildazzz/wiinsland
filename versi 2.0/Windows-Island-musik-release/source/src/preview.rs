use crate::{
    State,
    model::{ClockMode, Power, Snapshot},
    music::Track,
    ui,
};
use std::{mem::size_of, path::Path, ptr::null_mut};
use windows_sys::Win32::Graphics::Gdi::*;

// Generate a reference image using the same drawing code as the window.
#[test]
#[ignore = "Set ISLAND_PREVIEW_DIR to export reference images"]
fn export_previews() {
    let folder = std::env::var_os("ISLAND_PREVIEW_DIR").expect("set ISLAND_PREVIEW_DIR");
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).unwrap();
    let snapshot = Snapshot {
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
    };
    let track = Track {
        title: "Judul lagu yang cukup panjang sampai harus dipotong di ujung kanan".into(),
        artist: "Nama Artis".into(),
        source: "Spotify".into(),
        playing: true,
        position_secs: Some(83),
        duration_secs: Some(225),
    };
    let paused = Track {
        title: "Lagu yang dijeda".into(),
        artist: "Channel YouTube".into(),
        source: "Chrome (web)".into(),
        playing: false,
        position_secs: Some(30),
        duration_secs: Some(240),
    };
    for (name, expanded, width, height, music) in [
        ("collapsed", false, 338, ui::COLLAPSED_HEIGHT, Some(&track)),
        (
            "collapsed-paused",
            false,
            338,
            ui::COLLAPSED_HEIGHT,
            Some(&paused),
        ),
        ("collapsed-idle", false, 338, ui::COLLAPSED_HEIGHT, None),
        ("expanded", true, 400, ui::EXPANDED_HEIGHT, Some(&track)),
        (
            "expanded-paused",
            true,
            400,
            ui::EXPANDED_HEIGHT,
            Some(&paused),
        ),
        ("expanded-idle", true, 400, ui::EXPANDED_HEIGHT, None),
    ] {
        let state = State {
            dpi: 96,
            mode: ClockMode::H12,
            snapshot,
            expanded,
            progress: if expanded { 1.0 } else { 0.0 },
            animation: None,
        };
        unsafe {
            let screen = GetDC(null_mut());
            assert!(!screen.is_null(), "screen DC unavailable");
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            assert!(!dc.is_null() && !bitmap.is_null());
            let previous = SelectObject(dc, bitmap);
            ui::render(dc, state, music, width, height);
            SelectObject(dc, previous);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(
                screen,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            assert_eq!(lines, height);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);

            let mut bmp = Vec::new();
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
            bmp.extend_from_slice(&[0; 4]);
            bmp.extend_from_slice(&54u32.to_le_bytes());
            bmp.extend_from_slice(&40u32.to_le_bytes());
            bmp.extend_from_slice(&width.to_le_bytes());
            bmp.extend_from_slice(&(-height).to_le_bytes());
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&32u16.to_le_bytes());
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
            bmp.extend_from_slice(&[0; 16]);
            bmp.extend_from_slice(&pixels);
            std::fs::write(folder.join(format!("{name}.bmp")), bmp).unwrap();
        }
    }
}
