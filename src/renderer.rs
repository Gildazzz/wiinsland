//! Renderer native Direct2D + DirectWrite + WIC untuk Wiinsland v5.5.
//! Semua `HitRegion` dicatat langsung selama menggambar sehingga tata letak visual
//! dan area klik selalu 100% sinkron.

use crate::{
    audio::AudioInfo,
    autostart::AutostartStatus,
    bluetooth::BtDeviceInfo,
    clipboard::ClipboardItem,
    display::DisplayInfo,
    extras::{NotesStore, WeatherInfo},
    file_tray::TrayItem,
    music::{Track, dominant_accent_from_bgra},
    power::{Snapshot, Tone, format_clock},
    privacy::PrivacyStatus,
    productivity::{Engine as ProdEngine, PomodoroPhase},
    settings::{ClockMode, IdleSize, Settings},
    state::{HitId, HitRegion, IslandMode, RectF, Tab, TextFieldTarget, TimerSub, UtilSub},
    status_watch::Popup,
    sysmon::SysStats,
    transfers::{TransferItem, format_bytes_short},
};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{
                Common::{D2D_POINT_2F, D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_DRAW_TEXT_OPTIONS_CLIP,
                D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
                D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT, D2D1CreateFactory,
                ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder,
                IWICFormatConverter, IWICImagingFactory, WICBitmapDitherTypeNone,
                WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
            },
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::SHCreateMemStream,
    },
    core::PCWSTR,
};

#[derive(Clone, Copy)]
pub struct FrameData<'a> {
    pub cap_w: f32,
    pub cap_h: f32,
    pub cap_r: f32,
    pub pad_x: f32,
    pub scale: f32,
    pub content_alpha: f32,
    pub dwm_enabled: bool,
    pub mode: IslandMode,
    pub tab: Tab,
    pub util_sub: UtilSub,
    pub timer_sub: TimerSub,
    pub settings_open: bool,
    pub drag_hover: bool,
    pub toast: Option<&'a Popup>,
    pub clock: &'a Snapshot,
    pub settings: &'a Settings,
    pub autostart: &'a AutostartStatus,
    pub music: Option<&'a Track>,
    pub lyric: Option<&'a str>,
    pub lyric_flip: bool,
    pub audio: &'a AudioInfo,
    pub privacy: PrivacyStatus,
    pub display: DisplayInfo,
    pub bt_devices: &'a [BtDeviceInfo],
    pub transfers: &'a [TransferItem],
    pub transfer_done: Option<(&'a str, bool)>,
    pub sysmon: &'a SysStats,
    pub clipboard: &'a [ClipboardItem],
    pub tray: &'a [TrayItem],
    pub prod: &'a ProdEngine,
    pub now_local_mins: i64,
    pub notes: &'a NotesStore,
    pub weather: Option<&'a WeatherInfo>,
    pub active_input: TextFieldTarget,
    pub input_buffer: &'a str,
    pub look_x: f32,
    pub look_y: f32,
    pub anim_time_s: f32,
    pub inline_notice: Option<(&'a str, bool)>,
    pub accent: [u8; 3],
    pub hover_hit: Option<&'a HitId>,
}

pub struct Renderer {
    d2d_factory: ID2D1Factory,
    rt: ID2D1DCRenderTarget,
    fmt_xs: IDWriteTextFormat,
    fmt_sm: IDWriteTextFormat,
    fmt_sm_bold: IDWriteTextFormat,
    fmt_md_bold: IDWriteTextFormat,
    fmt_lg: IDWriteTextFormat,
    fmt_timer: IDWriteTextFormat,
    wic: Option<IWICImagingFactory>,
    thumb_raw: Option<Vec<u8>>,
    thumb_bmp: Option<ID2D1Bitmap>,
    pub thumb_landscape: bool,
    pub thumb_accent: [u8; 3],
}

fn color(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn make_format(dwrite: &IDWriteFactory, size: f32, weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT) -> windows::core::Result<IDWriteTextFormat> {
    let font_w: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
    let loc_w: Vec<u16> = "en-us\0".encode_utf16().collect();
    unsafe {
        let fmt = dwrite.CreateTextFormat(
            PCWSTR(font_w.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(loc_w.as_ptr()),
        )?;
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Ok(sign) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = fmt.SetTrimming(&trim, &sign);
        }
        Ok(fmt)
    }
}

impl Renderer {
    pub fn new() -> windows::core::Result<Self> {
        let d2d_factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = unsafe { d2d_factory.CreateDCRenderTarget(&props)? };
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };

        Ok(Self {
            fmt_xs: make_format(&dwrite, 10.5, DWRITE_FONT_WEIGHT_MEDIUM)?,
            fmt_sm: make_format(&dwrite, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            fmt_sm_bold: make_format(&dwrite, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            fmt_md_bold: make_format(&dwrite, 14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            fmt_lg: make_format(&dwrite, 18.0, DWRITE_FONT_WEIGHT_BOLD)?,
            fmt_timer: make_format(&dwrite, 42.0, DWRITE_FONT_WEIGHT_BOLD)?,
            d2d_factory,
            rt,
            wic,
            thumb_raw: None,
            thumb_bmp: None,
            thumb_landscape: false,
            thumb_accent: [110, 178, 255],
        })
    }

    pub fn set_thumbnail(&mut self, bytes: Option<Vec<u8>>) {
        self.thumb_bmp = None;
        self.thumb_landscape = false;
        self.thumb_accent = [110, 178, 255];
        if let Some(ref raw) = bytes {
            self.decode_thumbnail(raw);
        }
        self.thumb_raw = bytes;
    }

    fn decode_thumbnail(&mut self, bytes: &[u8]) {
        let Some(ref wic) = self.wic else { return; };
        unsafe {
            let Some(stream) = SHCreateMemStream(Some(bytes)) else { return; };
            let Ok(decoder): windows::core::Result<IWICBitmapDecoder> =
                wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            else { return; };
            let Ok(frame) = decoder.GetFrame(0) else { return; };
            let (mut w, mut h) = (0u32, 0u32);
            let _ = frame.GetSize(&mut w, &mut h);
            self.thumb_landscape = h > 0 && (w as f32 / h as f32) > 1.35;

            let Ok(conv): windows::core::Result<IWICFormatConverter> = wic.CreateFormatConverter() else { return; };
            if conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            ).is_err() {
                return;
            }
            if w > 0 && h > 0 {
                // Sample grid 16x16 untuk menghitung warna dominan dengan sangat cepat.
                let mut bgra = vec![0u8; (w * h * 4) as usize];
                if conv.CopyPixels(std::ptr::null(), w * 4, &mut bgra).is_ok() {
                    let step = ((w * h) / 256).max(1) as usize;
                    let mut sampled = Vec::with_capacity(256 * 4);
                    for i in (0..(w * h) as usize).step_by(step) {
                        let o = i * 4;
                        if o + 4 <= bgra.len() { sampled.extend_from_slice(&bgra[o..o + 4]); }
                    }
                    self.thumb_accent = dominant_accent_from_bgra(&sampled);
                }
            }
            if let Ok(bmp) = self.rt.CreateBitmapFromWicBitmap(&conv, None) {
                self.thumb_bmp = Some(bmp);
            }
        }
    }

    pub fn render(&mut self, hdc: HDC, width_px: i32, height_px: i32, fd: &FrameData<'_>) -> Vec<HitRegion> {
        let mut hits = Vec::with_capacity(32);
        let rc = RECT { left: 0, top: 0, right: width_px, bottom: height_px };
        unsafe {
            let _ = self.rt.BindDC(hdc, &rc);
            self.rt.SetDpi(96.0 * fd.scale, 96.0 * fd.scale);
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));

            let cx = fd.pad_x;
            let cap = RectF::new(cx, 0.0, fd.cap_w, fd.cap_h);
            let r = fd.cap_r.min(fd.cap_h * 0.5).min(fd.cap_w * 0.5);

            // Soft layered drop shadow di bawah kapsul (efek kedalaman halus).
            for (i, alpha) in [(10.0f32, 0.08f32), (6.0, 0.12), (2.5, 0.18)] {
                let sh = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cap.x - i * 0.55,
                        top: -r,
                        right: cap.x + cap.w + i * 0.55,
                        bottom: cap.y + cap.h + i * 0.75,
                    },
                    radiusX: r + i * 0.4,
                    radiusY: r + i * 0.4,
                };
                self.fill_rrect(&sh, color(0, 0, 0, alpha));
            }

            // Latar kapsul obsidian semi-transparan (material Acrylic/DWM atau fallback solid).
            let bg_alpha = if fd.dwm_enabled { 0.92 } else { 0.98 };
            let pill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: cap.x, top: -r, right: cap.x + cap.w, bottom: cap.y + cap.h },
                radiusX: r,
                radiusY: r,
            };
            self.fill_rrect(&pill, color(10, 13, 19, bg_alpha));

            // Kilau tepi glass halus.
            let border_col = if fd.drag_hover {
                color(fd.accent[0], fd.accent[1], fd.accent[2], 0.85)
            } else if fd.mode == IslandMode::Idle && fd.music.is_some_and(|m| m.playing) {
                color(fd.accent[0], fd.accent[1], fd.accent[2], 0.48)
            } else {
                color(255, 255, 255, 0.11)
            };
            self.stroke_rrect(&pill, border_col, if fd.drag_hover { 1.8 } else { 1.0 });

            // Clip isi ke dalam kapsul.
            let clip_rect = D2D_RECT_F { left: cap.x, top: 0.0, right: cap.x + cap.w, bottom: cap.y + cap.h };
            self.rt.PushAxisAlignedClip(&clip_rect, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            if fd.mode == IslandMode::Large && fd.cap_h > 180.0 {
                self.draw_large(cap, fd, &mut hits);
            } else if fd.mode == IslandMode::Medium && fd.cap_w > 240.0 {
                self.draw_medium(cap, fd, &mut hits);
            } else if let Some(toast) = fd.toast {
                if fd.cap_w > 180.0 {
                    self.draw_toast(cap, toast, fd);
                }
            } else {
                self.draw_idle(cap, fd);
            }

            self.rt.PopAxisAlignedClip();
            let _ = self.rt.EndDraw(None, None);
        }
        hits
    }

    fn draw_idle(&self, cap: RectF, fd: &FrameData<'_>) {
        let playing = fd.music.is_some_and(|m| m.playing);
        let paused = fd.music.is_some_and(|m| !m.playing);
        let timer_txt = fd.prod.compact_timer_text();
        let has_dl = !fd.transfers.is_empty();
        let has_badge = timer_txt.is_some() || has_dl;
        let cy = cap.y + cap.h * 0.5;
        let visual_cx = if has_badge { cap.x + 28.0 } else { cap.x + cap.w * 0.5 };

        if playing || paused {
            self.draw_vinyl(visual_cx, cy, 8.8, fd.anim_time_s, playing, fd.accent);
        } else {
            // Dua mata ekspresif mengikuti kursor + ekspresi baterai!
            let tone = fd.clock.power.tone();
            let blink_phase = fd.anim_time_s % 4.6;
            let blink_scale = if blink_phase > 4.35 && blink_phase < 4.52 { 0.16 } else { 1.0 };
            let ox = fd.look_x * 4.0;
            let oy = fd.look_y * 2.2;
            let eye_col = match tone {
                Tone::Plugged => color(92, 224, 150, 0.98),
                Tone::Low => color(255, 107, 107, 0.98),
                _ => color(fd.accent[0], fd.accent[1], fd.accent[2], 0.98),
            };
            for side in [-1.0f32, 1.0f32] {
                let ex = visual_cx + side * 6.0 + ox;
                let ey = cy + oy;
                match tone {
                    Tone::Plugged => {
                        // Ekspresi senyum bahagia (^ ^)
                        let r_h = (3.4f32 * blink_scale).max(0.8);
                        self.draw_line(ex - 3.6, ey + 1.2, ex, ey - r_h, eye_col, 2.0);
                        self.draw_line(ex, ey - r_h, ex + 3.6, ey + 1.2, eye_col, 2.0);
                    }
                    Tone::Low => {
                        // Ekspresi lemah/mengantuk
                        let h = (2.1f32 * blink_scale).max(0.8);
                        self.draw_line(ex - 3.2, ey - side * 1.1, ex + 3.2, ey + side * 1.1, eye_col, h.max(2.0));
                    }
                    _ => {
                        let ew = 2.6;
                        let eh = (4.1f32 * blink_scale).max(0.9);
                        self.fill_ellipse(ex, ey, ew, eh, color(242, 247, 255, 0.96));
                        self.fill_ellipse(ex, ey + 0.5, ew * 0.72, eh * 0.55, eye_col);
                    }
                }
            }
        }

        // Indikator privasi kamera (hijau) & mikrofon (oranye).
        self.draw_privacy_dots(cap.x + cap.w - 7.0, cap.y + 6.0, fd.privacy);

        if let Some(txt) = timer_txt {
            let tr = RectF::new(cap.x + 48.0, cap.y, cap.w - 58.0, cap.h);
            self.draw_text(&txt, tr, &self.fmt_sm_bold, color(fd.accent[0], fd.accent[1], fd.accent[2], 1.0), DWRITE_TEXT_ALIGNMENT_TRAILING);
        } else if has_dl {
            self.draw_spinner(cap.x + cap.w - 22.0, cy, 6.0, fd.anim_time_s, color(fd.accent[0], fd.accent[1], fd.accent[2], 1.0));
        }
    }

    fn draw_toast(&self, cap: RectF, toast: &Popup, fd: &FrameData<'_>) {
        let a = fd.content_alpha;
        let cy = cap.y + cap.h * 0.5;
        let accent = if toast.warn {
            color(255, 107, 107, a)
        } else if toast.active {
            color(fd.accent[0], fd.accent[1], fd.accent[2], a)
        } else {
            color(154, 164, 182, a)
        };
        let badge_bg = if toast.warn {
            color(255, 107, 107, 0.22 * a)
        } else if toast.active {
            color(fd.accent[0], fd.accent[1], fd.accent[2], 0.22 * a)
        } else {
            color(255, 255, 255, 0.09 * a)
        };
        self.fill_ellipse(cap.x + 22.0, cy, 10.0, 10.0, badge_bg);
        self.fill_ellipse(cap.x + 22.0, cy, 4.0, 4.0, accent);
        self.draw_text(&toast.label, RectF::new(cap.x + 38.0, cap.y, cap.w - 134.0, cap.h), &self.fmt_sm_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        let pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: cap.x + cap.w - 92.0, top: cy - 11.0, right: cap.x + cap.w - 12.0, bottom: cy + 11.0 },
            radiusX: 11.0,
            radiusY: 11.0,
        };
        self.fill_rrect(&pill, badge_bg);
        self.draw_text(&toast.state_text, RectF::new(cap.x + cap.w - 90.0, cy - 11.0, 76.0, 22.0), &self.fmt_xs, accent, DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    fn draw_medium(&self, cap: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let cy = cap.y + 23.0;
        let clock_str = format_clock(fd.clock.hour, fd.clock.minute, fd.settings.clock_mode);

        // Marker musik
        if let Some(m) = fd.music {
            if m.playing {
                self.draw_vinyl(cap.x + 20.0, cy, 8.0, fd.anim_time_s, true, fd.accent);
            } else {
                self.fill_rect(RectF::new(cap.x + 15.0, cy - 5.0, 3.0, 10.0), color(160, 170, 185, a));
                self.fill_rect(RectF::new(cap.x + 21.0, cy - 5.0, 3.0, 10.0), color(160, 170, 185, a));
            }
        } else {
            self.fill_ellipse(cap.x + 20.0, cy, 3.2, 3.2, color(fd.accent[0], fd.accent[1], fd.accent[2], a));
        }

        // Jam
        self.draw_text(&clock_str, RectF::new(cap.x + 34.0, cap.y, 68.0, 46.0), &self.fmt_md_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_line(cap.x + 104.0, cy - 7.0, cap.x + 104.0, cy + 7.0, color(255, 255, 255, 0.14 * a), 1.0);

        // Bagian tengah: lirik 1 baris bergantian judul lagu, atau tanggal
        let mut right_edge = cap.x + cap.w - 76.0;
        if fd.privacy.camera_active || fd.privacy.mic_active {
            self.draw_privacy_dots(right_edge - 8.0, cy, fd.privacy);
            right_edge -= 22.0;
        }
        if !fd.transfers.is_empty() {
            self.draw_spinner(right_edge - 8.0, cy, 6.0, fd.anim_time_s, color(fd.accent[0], fd.accent[1], fd.accent[2], a));
            right_edge -= 20.0;
        }
        if let Some(t) = fd.prod.compact_timer_text() {
            let pr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: right_edge - 52.0, top: cy - 10.0, right: right_edge - 4.0, bottom: cy + 10.0 },
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.fill_rrect(&pr, color(fd.accent[0], fd.accent[1], fd.accent[2], 0.2 * a));
            self.draw_text(&t, RectF::new(right_edge - 52.0, cy - 10.0, 48.0, 20.0), &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_CENTER);
            right_edge -= 56.0;
        }

        let center_w = (right_edge - (cap.x + 112.0)).max(20.0);
        let (center_txt, is_lyric) = if let Some(m) = fd.music {
            if m.playing && fd.settings.show_lyrics {
                if let Some(l) = fd.lyric.filter(|_| fd.lyric_flip) {
                    (l.to_string(), true)
                } else {
                    (m.title.clone(), false)
                }
            } else {
                (m.title.clone(), false)
            }
        } else {
            (fd.clock.date(), false)
        };
        let col = if is_lyric { color(fd.accent[0], fd.accent[1], fd.accent[2], a) } else { color(166, 176, 194, a) };
        self.draw_text(&center_txt, RectF::new(cap.x + 112.0, cap.y, center_w, 46.0), &self.fmt_sm, col, DWRITE_TEXT_ALIGNMENT_CENTER);

        self.draw_battery(cap.x + cap.w - 70.0, cy, fd.clock, a);
        hits.push(HitRegion { rect: cap, id: HitId::HeaderBar });
    }

    fn draw_large(&self, cap: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let cy = cap.y + 23.0;
        let clock_str = format_clock(fd.clock.hour, fd.clock.minute, fd.settings.clock_mode);

        // Header bar (area klik untuk menutup mode Besar!)
        if let Some(m) = fd.music {
            if m.playing {
                self.draw_vinyl(cap.x + 22.0, cy, 8.0, fd.anim_time_s, true, fd.accent);
            } else {
                self.fill_ellipse(cap.x + 22.0, cy, 3.2, 3.2, color(160, 170, 185, a));
            }
        } else {
            self.fill_ellipse(cap.x + 22.0, cy, 3.2, 3.2, color(fd.accent[0], fd.accent[1], fd.accent[2], a));
        }
        self.draw_text(&clock_str, RectF::new(cap.x + 36.0, cap.y, 70.0, 46.0), &self.fmt_md_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_text(&format!("{} \u{00b7} {}", fd.clock.weekday_name(), fd.clock.date()), RectF::new(cap.x + 112.0, cap.y, 176.0, 46.0), &self.fmt_sm, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_privacy_dots(cap.x + cap.w - 126.0, cy, fd.privacy);
        self.draw_battery(cap.x + cap.w - 108.0, cy, fd.clock, a);

        // Tombol Settings (ikon gerigi di pojok kanan atas)
        let gear = RectF::new(cap.x + cap.w - 38.0, cap.y + 8.0, 30.0, 30.0);
        if fd.settings_open || fd.hover_hit == Some(&HitId::SettingsGear) {
            self.fill_rrect(&rrect(gear, 8.0), color(255, 255, 255, if fd.settings_open { 0.14 } else { 0.08 }));
        }
        self.draw_gear_icon(gear.x + 15.0, gear.y + 15.0, color(220, 226, 238, a));
        hits.push(HitRegion { rect: gear, id: HitId::SettingsGear });

        let hdr = RectF::new(cap.x, cap.y, cap.w - 42.0, 46.0);
        hits.push(HitRegion { rect: hdr, id: HitId::HeaderBar });

        self.draw_line(cap.x + 14.0, cap.y + 46.0, cap.x + cap.w - 14.0, cap.y + 46.0, color(255, 255, 255, 0.1), 1.0);

        if fd.settings_open {
            self.draw_settings(RectF::new(cap.x, cap.y + 47.0, cap.w, cap.h - 47.0), fd, hits);
        } else {
            // Tab strip
            let tabs = [
                (Tab::Music, "Musik"),
                (Tab::Control, "Kontrol"),
                (Tab::System, "Sistem"),
                (Tab::Utilities, "Utilitas"),
                (Tab::Timer, "Timer"),
            ];
            let bar = RectF::new(cap.x + 14.0, cap.y + 54.0, cap.w - 28.0, 30.0);
            self.fill_rrect(&rrect(bar, 10.0), color(255, 255, 255, 0.05));
            let tw = (bar.w - 4.0) / tabs.len() as f32;
            for (i, (tab, label)) in tabs.iter().enumerate() {
                let tr = RectF::new(bar.x + 2.0 + tw * i as f32, bar.y + 2.0, tw, bar.h - 4.0);
                if fd.tab == *tab {
                    self.fill_rrect(&rrect(tr, 8.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.25));
                    self.stroke_rrect(&rrect(tr, 8.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.45), 1.0);
                }
                let tc = if fd.tab == *tab { color(245, 247, 251, a) } else { color(154, 164, 182, a) };
                self.draw_text(label, tr, &self.fmt_sm_bold, tc, DWRITE_TEXT_ALIGNMENT_CENTER);
                hits.push(HitRegion { rect: tr, id: HitId::Tab(*tab) });
            }

            let body = RectF::new(cap.x + 14.0, cap.y + 92.0, cap.w - 28.0, cap.h - 104.0);
            match fd.tab {
                Tab::Music => self.draw_tab_music(body, fd, hits),
                Tab::Control => self.draw_tab_control(body, fd, hits),
                Tab::System => self.draw_tab_system(body, fd),
                Tab::Utilities => self.draw_tab_utilities(body, fd, hits),
                Tab::Timer => self.draw_tab_timer(body, fd, hits),
            }
        }

        // Notifikasi inline kecil (mis. "Disalin", "Tersimpan", dll.)
        if let Some((msg, err)) = fd.inline_notice {
            let nr = RectF::new(cap.x + cap.w * 0.5 - 120.0, cap.y + cap.h - 32.0, 240.0, 24.0);
            self.fill_rrect(&rrect(nr, 12.0), if err { color(65, 22, 26, 0.96) } else { color(24, 30, 44, 0.96) });
            self.stroke_rrect(&rrect(nr, 12.0), if err { color(255, 107, 107, 0.65) } else { color(fd.accent[0], fd.accent[1], fd.accent[2], 0.55) }, 1.0);
            self.draw_text(msg, nr, &self.fmt_xs, color(245, 247, 251, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        // Terakhir (prioritas paling rendah): area kosong kapsul menutup mode Besar.
        hits.push(HitRegion { rect: cap, id: HitId::CapsuleBackground });
    }

    fn draw_tab_music(&self, body: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let card = RectF::new(body.x, body.y, body.w, 152.0);
        self.fill_rrect(&rrect(card, 14.0), color(21, 25, 34, 0.92));
        // Glow aksen lembut dari sampul album
        self.fill_rrect(&rrect(card, 14.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.08));
        self.stroke_rrect(&rrect(card, 14.0), color(255, 255, 255, 0.08), 1.0);

        let (tw, th) = if self.thumb_bmp.is_some() && self.thumb_landscape { (98.0, 56.0) } else { (64.0, 64.0) };
        let tile = RectF::new(card.x + 12.0, card.y + 12.0 + (64.0 - th) * 0.5, tw, th);
        if let Some(ref bmp) = self.thumb_bmp {
            let dr = D2D_RECT_F { left: tile.x, top: tile.y, right: tile.x + tile.w, bottom: tile.y + tile.h };
            unsafe { self.rt.DrawBitmap(bmp, Some(&dr), a, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
        } else {
            self.fill_rrect(&rrect(tile, 10.0), color(11, 13, 18, 0.95));
            self.draw_vinyl(tile.x + tw * 0.5, tile.y + th * 0.5, 19.0, fd.anim_time_s, fd.music.is_some_and(|m| m.playing), fd.accent);
        }
        self.stroke_rrect(&rrect(tile, 8.0), color(255, 255, 255, 0.14), 1.0);

        let mx = tile.x + tile.w + 12.0;
        let mw = (card.x + card.w - 12.0) - mx;
        if let Some(m) = fd.music {
            self.draw_text(&format!("{} \u{00b7} {}", m.source, m.status_text()), RectF::new(mx, card.y + 12.0, mw - 74.0, 16.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            if let Some(tl) = m.time_label() {
                self.draw_text(&tl, RectF::new(mx + mw - 74.0, card.y + 12.0, 74.0, 16.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
            self.draw_text(&m.title, RectF::new(mx, card.y + 30.0, mw, 22.0), &self.fmt_md_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_text(&m.artist, RectF::new(mx, card.y + 52.0, mw, 18.0), &self.fmt_sm, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        } else {
            self.draw_text("Aktivitas musik", RectF::new(mx, card.y + 16.0, mw, 16.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_text("Tidak ada lagu diputar", RectF::new(mx, card.y + 34.0, mw, 22.0), &self.fmt_md_bold, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_text("Putar lagu di Spotify, YouTube, dll.", RectF::new(mx, card.y + 56.0, mw, 18.0), &self.fmt_sm, color(120, 130, 148, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        // Progress bar interaktif (seek)
        let seek_rect = RectF::new(card.x + 12.0, card.y + 84.0, card.w - 24.0, 16.0);
        let track_r = RectF::new(seek_rect.x, seek_rect.y + 5.5, seek_rect.w, 5.0);
        self.fill_rrect(&rrect(track_r, 2.5), color(255, 255, 255, 0.16));
        let prog = fd.music.and_then(|m| m.progress()).unwrap_or(0.0);
        if prog > 0.0 {
            self.fill_rrect(&rrect(RectF::new(track_r.x, track_r.y, (track_r.w * prog).max(5.0), 5.0), 2.5), color(fd.accent[0], fd.accent[1], fd.accent[2], a));
            self.fill_ellipse(track_r.x + track_r.w * prog, track_r.y + 2.5, 5.0, 5.0, color(245, 247, 251, a));
        }
        hits.push(HitRegion { rect: seek_rect, id: HitId::SeekBar });

        // Tombol Previous / Play-Pause / Next tepat di bawah progress bar
        let btn_cy = card.y + 124.0;
        let ccx = card.x + card.w * 0.5;
        let prev = RectF::new(ccx - 66.0, btn_cy - 16.0, 32.0, 32.0);
        let play = RectF::new(ccx - 19.0, btn_cy - 19.0, 38.0, 38.0);
        let next = RectF::new(ccx + 34.0, btn_cy - 16.0, 32.0, 32.0);
        self.fill_ellipse(prev.x + 16.0, btn_cy, 16.0, 16.0, color(255, 255, 255, if fd.hover_hit == Some(&HitId::MediaPrev) { 0.16 } else { 0.08 }));
        self.fill_ellipse(play.x + 19.0, btn_cy, 19.0, 19.0, color(fd.accent[0], fd.accent[1], fd.accent[2], 1.0));
        self.fill_ellipse(next.x + 16.0, btn_cy, 16.0, 16.0, color(255, 255, 255, if fd.hover_hit == Some(&HitId::MediaNext) { 0.16 } else { 0.08 }));
        self.draw_prev_icon(prev.x + 16.0, btn_cy, color(245, 247, 251, a));
        if fd.music.is_some_and(|m| m.playing) {
            self.draw_pause_icon(play.x + 19.0, btn_cy, color(10, 14, 20, 1.0));
        } else {
            self.draw_play_icon(play.x + 19.0, btn_cy, color(10, 14, 20, 1.0));
        }
        self.draw_next_icon(next.x + 16.0, btn_cy, color(245, 247, 251, a));
        hits.push(HitRegion { rect: prev, id: HitId::MediaPrev });
        hits.push(HitRegion { rect: play, id: HitId::MediaPlayPause });
        hits.push(HitRegion { rect: next, id: HitId::MediaNext });

        // Baris lirik tersinkronisasi (jika ada)
        if let Some(l) = fd.lyric.filter(|_| fd.settings.show_lyrics && fd.music.is_some()) {
            let lr = RectF::new(body.x, body.y + 160.0, body.w, 26.0);
            self.fill_rrect(&rrect(lr, 8.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.14));
            self.stroke_rrect(&rrect(lr, 8.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.35), 1.0);
            self.draw_text(l, RectF::new(lr.x + 8.0, lr.y, lr.w - 16.0, lr.h), &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        // Baris Volume cepat, Mute, Output Device & Global Mic Mute
        let ar = RectF::new(body.x, body.y + body.h - 46.0, body.w, 42.0);
        self.fill_rrect(&rrect(ar, 11.0), color(255, 255, 255, 0.05));
        self.stroke_rrect(&rrect(ar, 11.0), color(255, 255, 255, 0.08), 1.0);

        let mute_btn = RectF::new(ar.x + 6.0, ar.y + 7.0, 28.0, 28.0);
        self.fill_rrect(&rrect(mute_btn, 7.0), color(255, 255, 255, if fd.audio.muted { 0.18 } else { 0.07 }));
        self.draw_speaker_icon(
            mute_btn.x + 14.0,
            mute_btn.y + 14.0,
            fd.audio.muted,
            if fd.audio.muted { color(255, 107, 107, a) } else { color(245, 247, 251, a) },
        );
        hits.push(HitRegion { rect: mute_btn, id: HitId::VolMute });

        let vol_bar = RectF::new(ar.x + 40.0, ar.y + 13.0, 110.0, 16.0);
        let vt = RectF::new(vol_bar.x, vol_bar.y + 5.5, vol_bar.w, 5.0);
        self.fill_rrect(&rrect(vt, 2.5), color(255, 255, 255, 0.15));
        let vp = if fd.audio.muted { 0.0 } else { fd.audio.volume as f32 / 100.0 };
        self.fill_rrect(&rrect(RectF::new(vt.x, vt.y, vt.w * vp, 5.0), 2.5), color(fd.accent[0], fd.accent[1], fd.accent[2], a));
        hits.push(HitRegion { rect: vol_bar, id: HitId::VolBar });

        self.draw_text(&format!("{}%", if fd.audio.muted { 0 } else { fd.audio.volume }), RectF::new(ar.x + 154.0, ar.y, 34.0, ar.h), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);

        // Nama output device
        self.draw_text(&fd.audio.device_name, RectF::new(ar.x + 190.0, ar.y, ar.w - 282.0, ar.h), &self.fmt_xs, color(175, 185, 202, a), DWRITE_TEXT_ALIGNMENT_TRAILING);

        // Tombol Global Mic Mute
        let mic_btn = RectF::new(ar.x + ar.w - 86.0, ar.y + 7.0, 80.0, 28.0);
        let mic_bg = if fd.audio.mic_muted { color(255, 107, 107, 0.22) } else { color(255, 255, 255, 0.08) };
        self.fill_rrect(&rrect(mic_btn, 7.0), mic_bg);
        self.draw_text(
            if fd.audio.mic_available { if fd.audio.mic_muted { "Mic Mute" } else { "Mic ON" } } else { "Mic N/A" },
            mic_btn,
            &self.fmt_xs,
            if fd.audio.mic_muted { color(255, 145, 145, a) } else { color(235, 240, 248, a) },
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
        hits.push(HitRegion { rect: mic_btn, id: HitId::MicMute });
    }

    fn draw_tab_control(&self, body: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let mut y = body.y;

        // 1. Privacy + Brightness + Night Light
        let box1 = RectF::new(body.x, y, body.w, 80.0);
        self.fill_rrect(&rrect(box1, 12.0), color(255, 255, 255, 0.05));
        self.stroke_rrect(&rrect(box1, 12.0), color(255, 255, 255, 0.08), 1.0);

        let priv_txt = match (fd.privacy.available, fd.privacy.camera_active, fd.privacy.mic_active) {
            (false, _, _) => "Privasi: Status tidak tersedia",
            (true, true, true) => "Privasi: Kamera & Mikrofon aktif",
            (true, true, false) => "Privasi: Kamera sedang digunakan",
            (true, false, true) => "Privasi: Mikrofon sedang digunakan",
            (true, false, false) => "Privasi: Kamera & Mikrofon aman",
        };
        self.draw_text(priv_txt, RectF::new(box1.x + 12.0, box1.y + 7.0, 250.0, 22.0), &self.fmt_sm_bold, color(235, 240, 248, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        let mic_btn = RectF::new(box1.x + box1.w - 102.0, box1.y + 6.0, 90.0, 25.0);
        self.fill_rrect(&rrect(mic_btn, 7.0), if fd.audio.mic_muted { color(255, 107, 107, 0.25) } else { color(92, 224, 150, 0.16) });
        self.draw_text(if fd.audio.mic_muted { "Mic Bisu" } else { "Mic Aktif" }, mic_btn, &self.fmt_xs, if fd.audio.mic_muted { color(255, 155, 155, a) } else { color(92, 224, 150, a) }, DWRITE_TEXT_ALIGNMENT_CENTER);
        hits.push(HitRegion { rect: mic_btn, id: HitId::MicMute });

        // Brightness slider
        let br_lbl = if fd.display.brightness_available {
            format!("Kecerahan {}%", fd.display.brightness)
        } else {
            "Kecerahan N/A".into()
        };
        self.draw_text(&br_lbl, RectF::new(box1.x + 12.0, box1.y + 40.0, 105.0, 24.0), &self.fmt_xs, color(166, 176, 194, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        let b_bar = RectF::new(box1.x + 114.0, box1.y + 44.0, 162.0, 16.0);
        let bt = RectF::new(b_bar.x, b_bar.y + 5.5, b_bar.w, 5.0);
        self.fill_rrect(&rrect(vt_rect(bt), 2.5), color(255, 255, 255, 0.15));
        if fd.display.brightness_available {
            let p = fd.display.brightness as f32 / 100.0;
            self.fill_rrect(&rrect(RectF::new(bt.x, bt.y, bt.w * p, 5.0), 2.5), color(245, 185, 91, a));
        }
        hits.push(HitRegion { rect: b_bar, id: HitId::BrightnessBar });

        // Night Light
        let nl_btn = RectF::new(box1.x + 286.0, box1.y + 39.0, 96.0, 26.0);
        self.fill_rrect(&rrect(nl_btn, 7.0), if fd.display.night_light_on { color(245, 185, 91, 0.25) } else { color(255, 255, 255, 0.08) });
        self.draw_text(
            if fd.display.night_light_available { if fd.display.night_light_on { "Night ON" } else { "Night OFF" } } else { "Night Set" },
            nl_btn, &self.fmt_xs, if fd.display.night_light_on { color(245, 185, 91, a) } else { color(220, 226, 238, a) }, DWRITE_TEXT_ALIGNMENT_CENTER,
        );
        hits.push(HitRegion { rect: nl_btn, id: HitId::NightLightToggle });

        let nl_set = RectF::new(box1.x + 388.0, box1.y + 39.0, 44.0, 26.0);
        self.fill_rrect(&rrect(nl_set, 7.0), color(255, 255, 255, 0.07));
        self.draw_gear_icon(nl_set.x + nl_set.w * 0.5, nl_set.y + nl_set.h * 0.5, color(190, 200, 215, a));
        hits.push(HitRegion { rect: nl_set, id: HitId::NightLightOpenSettings });
        y += 86.0;

        // 2. Bluetooth & Transfer Downloads (menampilkan daftar multi-transfer hingga 3 baris)
        let box2_h = match fd.transfers.len() {
            0 | 1 => 48.0,
            2 => 64.0,
            _ => 76.0,
        };
        let box2 = RectF::new(body.x, y, body.w, box2_h);
        self.fill_rrect(&rrect(box2, 10.0), color(255, 255, 255, 0.04));
        if !fd.transfers.is_empty() {
            if fd.transfers.len() == 1 {
                let dl = &fd.transfers[0];
                let spd = if dl.speed_bps > 1.0 { format!(" \u{00b7} {}/s", format_bytes_short(dl.speed_bps as u64)) } else { String::new() };
                self.draw_spinner(box2.x + 20.0, box2.y + 24.0, 7.0, fd.anim_time_s, color(fd.accent[0], fd.accent[1], fd.accent[2], a));
                self.draw_text(&format!("Unduhan: {}", dl.name), RectF::new(box2.x + 36.0, box2.y + 6.0, box2.w - 48.0, 18.0), &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_text(&format!("{}{spd}", format_bytes_short(dl.bytes)), RectF::new(box2.x + 36.0, box2.y + 24.0, box2.w - 48.0, 18.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            } else {
                let mut ty = box2.y + 6.0;
                self.draw_text(&format!("{} unduhan aktif", fd.transfers.len()), RectF::new(box2.x + 12.0, ty, box2.w - 24.0, 15.0), &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_LEADING);
                ty += 16.0;
                for dl in fd.transfers.iter().take(3) {
                    let spd = if dl.speed_bps > 1.0 { format!(" \u{00b7} {}/s", format_bytes_short(dl.speed_bps as u64)) } else { String::new() };
                    self.draw_spinner(box2.x + 18.0, ty + 8.5, 4.5, fd.anim_time_s, color(fd.accent[0], fd.accent[1], fd.accent[2], a));
                    self.draw_text(&dl.name, RectF::new(box2.x + 28.0, ty, box2.w - 150.0, 17.0), &self.fmt_xs, color(238, 242, 249, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                    self.draw_text(&format!("{}{spd}", format_bytes_short(dl.bytes)), RectF::new(box2.x + box2.w - 120.0, ty, 108.0, 17.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    ty += 18.0;
                }
            }
        } else if let Some((name, failed)) = fd.transfer_done {
            self.draw_text(&format!("{} {}", if failed { "Transfer gagal:" } else { "Selesai:" }, name), RectF::new(box2.x + 12.0, box2.y, box2.w - 24.0, box2.h), &self.fmt_sm, if failed { color(255, 107, 107, a) } else { color(92, 224, 150, a) }, DWRITE_TEXT_ALIGNMENT_LEADING);
        } else if let Some(bt) = fd.bt_devices.first() {
            let bat = bt.battery.map_or(String::new(), |b| format!(" \u{00b7} {b}%"));
            self.draw_text(&format!("Bluetooth: {}{bat}", bt.name), RectF::new(box2.x + 12.0, box2.y + 7.0, box2.w - 24.0, 18.0), &self.fmt_sm_bold, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_text(&format!("{} perangkat tersambung", fd.bt_devices.len()), RectF::new(box2.x + 12.0, box2.y + 25.0, box2.w - 24.0, 16.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        } else {
            self.draw_text("Tidak ada unduhan aktif \u{00b7} Bluetooth standby", RectF::new(box2.x + 12.0, box2.y, box2.w - 24.0, box2.h), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        y += box2_h + 6.0;

        // 3. Kartu opsional: Cuaca Lokal, Quick Notes, Quick Schedule
        let half = (body.w - 8.0) * 0.5;
        if fd.settings.show_weather {
            let wr = RectF::new(body.x, y, if fd.settings.show_quick_schedule { half } else { body.w }, 50.0);
            self.fill_rrect(&rrect(wr, 10.0), color(255, 255, 255, 0.045));
            let editing_city = fd.active_input == TextFieldTarget::WeatherCity;
            if editing_city {
                self.stroke_rrect(&rrect(wr, 10.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.7), 1.2);
                self.draw_text("Kota cuaca (Enter simpan):", RectF::new(wr.x + 10.0, wr.y + 5.0, wr.w - 46.0, 16.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_text(&format!("{}|", fd.input_buffer), RectF::new(wr.x + 10.0, wr.y + 24.0, wr.w - 46.0, 20.0), &self.fmt_sm_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            } else if let Some(w) = fd.weather {
                self.draw_weather_icon(wr.x + 18.0, wr.y + 16.0, w.code, w.is_day, a);
                let off = if w.offline { " (offline)" } else { "" };
                self.draw_text(&format!("{:.0}°C  {}", w.temp_c, w.condition), RectF::new(wr.x + 30.0, wr.y + 5.0, wr.w - 66.0, 20.0), &self.fmt_sm_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_text(&format!("{}{off} \u{00b7} {}", w.city, w.updated_label), RectF::new(wr.x + 10.0, wr.y + 26.0, wr.w - 46.0, 18.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            } else {
                self.draw_text("Cuaca lokal", RectF::new(wr.x + 10.0, wr.y + 5.0, wr.w - 46.0, 20.0), &self.fmt_sm_bold, color(200, 210, 225, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_text(&format!("{} (klik ubah)", fd.settings.weather_city), RectF::new(wr.x + 10.0, wr.y + 26.0, wr.w - 46.0, 18.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let rf = RectF::new(wr.x + wr.w - 32.0, wr.y + 12.0, 24.0, 26.0);
            self.fill_rrect(&rrect(rf, 6.0), color(255, 255, 255, 0.08));
            self.draw_refresh_icon(rf.x + 12.0, rf.y + 13.0, color(220, 226, 238, a));
            hits.push(HitRegion { rect: rf, id: HitId::WeatherRefresh });
            hits.push(HitRegion { rect: RectF::new(wr.x, wr.y, wr.w - 34.0, wr.h), id: HitId::WeatherCityInput });
        }
        if fd.settings.show_quick_schedule {
            let sx = if fd.settings.show_weather { body.x + half + 8.0 } else { body.x };
            let sw = if fd.settings.show_weather { half } else { body.w };
            let sr = RectF::new(sx, y, sw, 50.0);
            self.fill_rrect(&rrect(sr, 10.0), color(255, 255, 255, 0.045));
            if let Some((ev, mins)) = fd.prod.next_event(fd.now_local_mins) {
                let eta = if mins <= 0 { "Sekarang".into() } else if mins < 60 { format!("{mins} mnt") } else { format!("{}j {}m", mins / 60, mins % 60) };
                self.draw_text(&ev.title, RectF::new(sr.x + 10.0, sr.y + 5.0, sr.w - 20.0, 20.0), &self.fmt_sm_bold, color(245, 185, 91, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_text(&format!("{} \u{00b7} {eta}", ev.time), RectF::new(sr.x + 10.0, sr.y + 26.0, sr.w - 20.0, 18.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            } else {
                self.draw_text("Jadwal", RectF::new(sr.x + 10.0, sr.y + 5.0, sr.w - 20.0, 20.0), &self.fmt_sm_bold, color(200, 210, 225, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                self.draw_text("Tidak ada agenda dekat", RectF::new(sr.x + 10.0, sr.y + 26.0, sr.w - 20.0, 18.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
        if fd.settings.show_weather || fd.settings.show_quick_schedule {
            y += 56.0;
        }
        let rem_h = (body.y + body.h) - y;
        if fd.settings.show_quick_notes && rem_h >= 30.0 {
            let nr = RectF::new(body.x, y, body.w, rem_h.min(32.0));
            self.fill_rrect(&rrect(nr, 9.0), color(255, 255, 255, 0.05));
            let active = matches!(fd.active_input, TextFieldTarget::QuickNote(_));
            if active {
                self.stroke_rrect(&rrect(nr, 9.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.7), 1.2);
            }
            let txt = if active {
                format!("{}|", fd.input_buffer)
            } else if let Some(n) = fd.notes.items.first() {
                format!("Catatan: {}", n.text)
            } else {
                "Klik untuk tambah Quick Note…".into()
            };
            self.draw_text(&txt, RectF::new(nr.x + 10.0, nr.y, nr.w - 76.0, nr.h), &self.fmt_xs, color(230, 236, 246, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            hits.push(HitRegion { rect: RectF::new(nr.x, nr.y, nr.w - 66.0, nr.h), id: HitId::QuickNoteInput });
            let add = RectF::new(nr.x + nr.w - 62.0, nr.y + 3.0, 28.0, nr.h - 6.0);
            self.fill_rrect(&rrect(add, 6.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.25));
            self.draw_text("+", add, &self.fmt_sm_bold, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_CENTER);
            hits.push(HitRegion { rect: add, id: HitId::QuickNoteAdd });
            if let Some(n) = fd.notes.items.first() {
                let del = RectF::new(nr.x + nr.w - 30.0, nr.y + 3.0, 24.0, nr.h - 6.0);
                self.fill_rrect(&rrect(del, 6.0), color(255, 107, 107, 0.16));
                self.draw_text("×", del, &self.fmt_sm_bold, color(255, 145, 145, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                hits.push(HitRegion { rect: del, id: HitId::QuickNoteDelete(n.id) });
            }
        }
    }

    fn draw_tab_system(&self, body: RectF, fd: &FrameData<'_>) {
        let a = fd.content_alpha;
        let gap = 10.0;
        let cw = (body.w - gap) * 0.5;
        let ch = (body.h - gap - 20.0) * 0.5;
        let cards = [
            (0, 0, "CPU", format!("{}%", fd.sysmon.cpu_percent), "Penggunaan total".into(), fd.sysmon.cpu_percent as f32 / 100.0, color(fd.accent[0], fd.accent[1], fd.accent[2], a)),
            (1, 0, "RAM", format!("{}%", fd.sysmon.ram_percent), format!("{:.1} / {:.1} GB", fd.sysmon.ram_used_gb, fd.sysmon.ram_total_gb), fd.sysmon.ram_percent as f32 / 100.0, color(fd.accent[0], fd.accent[1], fd.accent[2], a)),
            (0, 1, "Suhu CPU", fd.sysmon.cpu_temp_c.map_or("N/A".into(), |t| format!("{t:.0}°C")), if fd.sysmon.cpu_temp_c.is_some() { "Thermal Zone" } else { "Sensor tidak tersedia" }.into(), fd.sysmon.cpu_temp_c.map_or(0.0, |t| ((t - 20.0) / 80.0).clamp(0.0, 1.0)), temp_col(fd.sysmon.cpu_temp_c, a)),
            (1, 1, "Suhu GPU", fd.sysmon.gpu_temp_c.map_or("N/A".into(), |t| format!("{t:.0}°C")), fd.sysmon.gpu_name.as_deref().unwrap_or("Tidak terdeteksi").replace("NVIDIA GeForce ", ""), fd.sysmon.gpu_temp_c.map_or(0.0, |t| ((t - 20.0) / 80.0).clamp(0.0, 1.0)), temp_col(fd.sysmon.gpu_temp_c, a)),
        ];
        for (col_i, row_i, title, val, sub, pct, bar_col) in cards {
            let r = RectF::new(body.x + col_i as f32 * (cw + gap), body.y + row_i as f32 * (ch + gap), cw, ch);
            self.fill_rrect(&rrect(r, 12.0), color(255, 255, 255, 0.05));
            self.stroke_rrect(&rrect(r, 12.0), color(255, 255, 255, 0.08), 1.0);
            self.draw_text(title, RectF::new(r.x + 14.0, r.y + 12.0, 100.0, 20.0), &self.fmt_sm, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_text(&val, RectF::new(r.x + r.w - 110.0, r.y + 8.0, 96.0, 32.0), &self.fmt_lg, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
            self.draw_text(&sub, RectF::new(r.x + 14.0, r.y + 44.0, r.w - 28.0, 20.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            let bt = RectF::new(r.x + 14.0, r.y + r.h - 18.0, r.w - 28.0, 5.0);
            self.fill_rrect(&rrect(bt, 2.5), color(255, 255, 255, 0.12));
            if pct > 0.0 {
                self.fill_rrect(&rrect(RectF::new(bt.x, bt.y, (bt.w * pct).max(4.0), 5.0), 2.5), bar_col);
            }
        }
        self.draw_text("Pembaruan otomatis saat tab Sistem terbuka", RectF::new(body.x, body.y + body.h - 16.0, body.w, 16.0), &self.fmt_xs, color(120, 130, 148, a), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    fn draw_tab_utilities(&self, body: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let t_btn = RectF::new(body.x, body.y, 122.0, 26.0);
        let c_btn = RectF::new(body.x + 128.0, body.y, 122.0, 26.0);
        self.fill_rrect(&rrect(t_btn, 7.0), if fd.util_sub == UtilSub::Tray { color(fd.accent[0], fd.accent[1], fd.accent[2], 0.25) } else { color(255, 255, 255, 0.06) });
        self.fill_rrect(&rrect(c_btn, 7.0), if fd.util_sub == UtilSub::Clipboard { color(fd.accent[0], fd.accent[1], fd.accent[2], 0.25) } else { color(255, 255, 255, 0.06) });
        self.draw_text(&format!("File Tray ({})", fd.tray.len()), t_btn, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        self.draw_text(&format!("Clipboard ({})", fd.clipboard.len()), c_btn, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        hits.push(HitRegion { rect: t_btn, id: HitId::UtilSubTray });
        hits.push(HitRegion { rect: c_btn, id: HitId::UtilSubClip });

        let clr = RectF::new(body.x + body.w - 78.0, body.y, 78.0, 26.0);
        self.fill_rrect(&rrect(clr, 7.0), color(255, 107, 107, 0.14));
        self.draw_text("Kosongkan", clr, &self.fmt_xs, color(255, 148, 148, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        hits.push(HitRegion { rect: clr, id: if fd.util_sub == UtilSub::Tray { HitId::TrayClear } else { HitId::ClipClear } });

        let mut y = body.y + 34.0;
        if fd.util_sub == UtilSub::Tray {
            if fd.tray.is_empty() {
                let er = RectF::new(body.x, y, body.w, body.h - 38.0);
                self.fill_rrect(&rrect(er, 12.0), color(255, 255, 255, 0.03));
                self.stroke_rrect(&rrect(er, 12.0), color(255, 255, 255, 0.18), 1.0);
                self.draw_text("Seret berkas ke Wiinsland untuk ditampung sementara", er, &self.fmt_sm, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_CENTER);
            } else {
                for (idx, it) in fd.tray.iter().take(5).enumerate() {
                    let row = RectF::new(body.x, y, body.w, 38.0);
                    self.fill_rrect(&rrect(row, 9.0), color(255, 255, 255, 0.05));
                    self.draw_text(&it.ext, RectF::new(row.x + 8.0, row.y + 7.0, 38.0, 24.0), &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    self.draw_text(&it.name, RectF::new(row.x + 50.0, row.y + 4.0, row.w - 224.0, 18.0), &self.fmt_sm_bold, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                    self.draw_text("Seret keluar \u{00b7} Buka/Salin/Folder", RectF::new(row.x + 50.0, row.y + 20.0, row.w - 224.0, 14.0), &self.fmt_xs, color(140, 150, 168, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                    hits.push(HitRegion { rect: RectF::new(row.x, row.y, row.w - 172.0, row.h), id: HitId::TrayItemDrag(idx) });

                    let b_open = RectF::new(row.x + row.w - 168.0, row.y + 7.0, 40.0, 24.0);
                    let b_copy = RectF::new(row.x + row.w - 124.0, row.y + 7.0, 40.0, 24.0);
                    let b_dir = RectF::new(row.x + row.w - 80.0, row.y + 7.0, 46.0, 24.0);
                    let b_del = RectF::new(row.x + row.w - 30.0, row.y + 7.0, 24.0, 24.0);
                    self.fill_rrect(&rrect(b_open, 6.0), color(255, 255, 255, 0.09));
                    self.fill_rrect(&rrect(b_copy, 6.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.18));
                    self.fill_rrect(&rrect(b_dir, 6.0), color(255, 255, 255, 0.09));
                    self.fill_rrect(&rrect(b_del, 6.0), color(255, 107, 107, 0.16));
                    self.draw_text("Buka", b_open, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    self.draw_text("Salin", b_copy, &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    self.draw_text("Folder", b_dir, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    self.draw_text("×", b_del, &self.fmt_xs, color(255, 150, 150, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    hits.push(HitRegion { rect: b_open, id: HitId::TrayItemOpen(idx) });
                    hits.push(HitRegion { rect: b_copy, id: HitId::TrayItemCopy(idx) });
                    hits.push(HitRegion { rect: b_dir, id: HitId::TrayItemReveal(idx) });
                    hits.push(HitRegion { rect: b_del, id: HitId::TrayItemRemove(idx) });
                    y += 44.0;
                }
            }
        } else if fd.clipboard.is_empty() {
            let er = RectF::new(body.x, y, body.w, body.h - 38.0);
            self.fill_rrect(&rrect(er, 12.0), color(255, 255, 255, 0.03));
            self.draw_text("Belum ada riwayat salinan teks", er, &self.fmt_sm, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        } else {
            for (idx, it) in fd.clipboard.iter().take(5).enumerate() {
                let row = RectF::new(body.x, y, body.w, 38.0);
                self.fill_rrect(&rrect(row, 9.0), color(255, 255, 255, 0.05));
                let clean = it.text.replace(['\r', '\n', '\t'], " ");
                self.draw_text(&clean, RectF::new(row.x + 10.0, row.y, row.w - 94.0, row.h), &self.fmt_sm, color(238, 242, 249, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                let b_cp = RectF::new(row.x + row.w - 82.0, row.y + 7.0, 46.0, 24.0);
                let b_del = RectF::new(row.x + row.w - 32.0, row.y + 7.0, 24.0, 24.0);
                self.fill_rrect(&rrect(b_cp, 6.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.2));
                self.fill_rrect(&rrect(b_del, 6.0), color(255, 107, 107, 0.16));
                self.draw_text("Salin", b_cp, &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_CENTER);
                self.draw_text("×", b_del, &self.fmt_xs, color(255, 150, 150, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                hits.push(HitRegion { rect: b_cp, id: HitId::ClipCopy(idx) });
                hits.push(HitRegion { rect: b_del, id: HitId::ClipDelete(idx) });
                y += 44.0;
            }
        }
    }

    fn draw_tab_timer(&self, body: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let sub = [
            (TimerSub::Pomodoro, "Pomodoro", HitId::TimerSubPomo),
            (TimerSub::Stopwatch, "Stopwatch", HitId::TimerSubSw),
            (TimerSub::Calendar, "Jadwal", HitId::TimerSubCal),
        ];
        for (i, (k, label, hid)) in sub.into_iter().enumerate() {
            let r = RectF::new(body.x + i as f32 * 96.0, body.y, 90.0, 26.0);
            self.fill_rrect(&rrect(r, 7.0), if fd.timer_sub == k { color(fd.accent[0], fd.accent[1], fd.accent[2], 0.25) } else { color(255, 255, 255, 0.06) });
            self.draw_text(label, r, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
            hits.push(HitRegion { rect: r, id: hid });
        }
        self.draw_text(&format!("{} sesi", fd.prod.completed_focus), RectF::new(body.x + body.w - 72.0, body.y, 72.0, 26.0), &self.fmt_xs, color(fd.accent[0], fd.accent[1], fd.accent[2], a), DWRITE_TEXT_ALIGNMENT_TRAILING);

        let box_r = RectF::new(body.x, body.y + 34.0, body.w, body.h - 38.0);
        self.fill_rrect(&rrect(box_r, 12.0), color(255, 255, 255, 0.045));
        match fd.timer_sub {
            TimerSub::Pomodoro => {
                let phases = [(0u8, "Fokus", PomodoroPhase::Focus), (1, "Istirahat", PomodoroPhase::ShortBreak), (2, "Panjang", PomodoroPhase::LongBreak)];
                let start_x = box_r.x + (box_r.w - 234.0) * 0.5;
                for (code, lbl, ph) in phases {
                    let pr = RectF::new(start_x + code as f32 * 80.0, box_r.y + 14.0, 74.0, 24.0);
                    self.fill_rrect(&rrect(pr, 12.0), if fd.prod.phase == ph { color(fd.accent[0], fd.accent[1], fd.accent[2], 0.26) } else { color(255, 255, 255, 0.06) });
                    self.draw_text(lbl, pr, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    hits.push(HitRegion { rect: pr, id: HitId::PomoPhase(code) });
                }
                self.draw_text(&fd.prod.pomo_display(), RectF::new(box_r.x, box_r.y + 46.0, box_r.w, 64.0), &self.fmt_timer, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                let bt = RectF::new(box_r.x + 86.0, box_r.y + 118.0, box_r.w - 172.0, 5.0);
                self.fill_rrect(&rrect(bt, 2.5), color(255, 255, 255, 0.14));
                let total = fd.prod.phase_total_ms().max(1) as f32;
                let done = ((total - fd.prod.pomo_remaining_ms as f32) / total).clamp(0.0, 1.0);
                if done > 0.0 {
                    self.fill_rrect(&rrect(RectF::new(bt.x, bt.y, bt.w * done, 5.0), 2.5), color(fd.accent[0], fd.accent[1], fd.accent[2], a));
                }
                let btn_lbl = if fd.prod.pomo_running { "Jeda" } else if fd.prod.pomo_remaining_ms < fd.prod.phase_total_ms() { "Lanjutkan" } else { "Mulai" };
                let b1 = RectF::new(box_r.x + box_r.w * 0.5 - 94.0, box_r.y + 140.0, 90.0, 32.0);
                let b2 = RectF::new(box_r.x + box_r.w * 0.5 + 4.0, box_r.y + 140.0, 90.0, 32.0);
                self.fill_rrect(&rrect(b1, 8.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 1.0));
                self.fill_rrect(&rrect(b2, 8.0), color(255, 255, 255, 0.09));
                self.draw_text(btn_lbl, b1, &self.fmt_sm_bold, color(10, 14, 20, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                self.draw_text("Reset", b2, &self.fmt_sm_bold, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                hits.push(HitRegion { rect: b1, id: HitId::PomoToggle });
                hits.push(HitRegion { rect: b2, id: HitId::PomoReset });
            }
            TimerSub::Stopwatch => {
                self.draw_text("STOPWATCH", RectF::new(box_r.x, box_r.y + 24.0, box_r.w, 22.0), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                self.draw_text(&fd.prod.sw_display(), RectF::new(box_r.x, box_r.y + 52.0, box_r.w, 66.0), &self.fmt_timer, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                let lbl = if fd.prod.sw_running { "Jeda" } else if fd.prod.sw_accum_ms > 0 { "Lanjutkan" } else { "Mulai" };
                let b1 = RectF::new(box_r.x + box_r.w * 0.5 - 94.0, box_r.y + 136.0, 90.0, 32.0);
                let b2 = RectF::new(box_r.x + box_r.w * 0.5 + 4.0, box_r.y + 136.0, 90.0, 32.0);
                self.fill_rrect(&rrect(b1, 8.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 1.0));
                self.fill_rrect(&rrect(b2, 8.0), color(255, 255, 255, 0.09));
                self.draw_text(lbl, b1, &self.fmt_sm_bold, color(10, 14, 20, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                self.draw_text("Reset", b2, &self.fmt_sm_bold, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                hits.push(HitRegion { rect: b1, id: HitId::SwToggle });
                hits.push(HitRegion { rect: b2, id: HitId::SwReset });
            }
            TimerSub::Calendar => {
                let inp = RectF::new(box_r.x + 10.0, box_r.y + 10.0, box_r.w - 86.0, 28.0);
                self.fill_rrect(&rrect(inp, 7.0), color(0, 0, 0, 0.35));
                if fd.active_input == TextFieldTarget::CalTitle {
                    self.stroke_rrect(&rrect(inp, 7.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 0.7), 1.2);
                }
                let hint = if fd.active_input == TextFieldTarget::CalTitle {
                    format!("{}|", fd.input_buffer)
                } else {
                    "Judul jadwal baru (+1 jam)…".into()
                };
                self.draw_text(&hint, RectF::new(inp.x + 8.0, inp.y, inp.w - 16.0, inp.h), &self.fmt_xs, color(230, 236, 246, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                hits.push(HitRegion { rect: inp, id: HitId::CalTitleInput });

                let add = RectF::new(box_r.x + box_r.w - 70.0, box_r.y + 10.0, 60.0, 28.0);
                self.fill_rrect(&rrect(add, 7.0), color(fd.accent[0], fd.accent[1], fd.accent[2], 1.0));
                self.draw_text("Tambah", add, &self.fmt_xs, color(10, 14, 20, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                hits.push(HitRegion { rect: add, id: HitId::CalAdd });

                let mut y = box_r.y + 46.0;
                if fd.prod.events.is_empty() {
                    self.draw_text("Belum ada jadwal tersimpan", RectF::new(box_r.x, y + 36.0, box_r.w, 30.0), &self.fmt_sm, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                } else {
                    for (idx, ev) in fd.prod.events.iter().take(4).enumerate() {
                        let rr = RectF::new(box_r.x + 10.0, y, box_r.w - 20.0, 32.0);
                        self.fill_rrect(&rrect(rr, 8.0), color(255, 255, 255, 0.05));
                        self.draw_text(&ev.title, RectF::new(rr.x + 10.0, rr.y, rr.w - 134.0, rr.h), &self.fmt_sm, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.draw_text(&format!("{} {}", ev.date, ev.time), RectF::new(rr.x + rr.w - 132.0, rr.y, 98.0, rr.h), &self.fmt_xs, color(154, 164, 182, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
                        let del = RectF::new(rr.x + rr.w - 28.0, rr.y + 4.0, 22.0, 24.0);
                        self.fill_rrect(&rrect(del, 6.0), color(255, 107, 107, 0.16));
                        self.draw_text("×", del, &self.fmt_xs, color(255, 150, 150, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                        hits.push(HitRegion { rect: del, id: HitId::CalDelete(idx) });
                        y += 37.0;
                    }
                }
            }
        }
    }

    fn draw_settings(&self, area: RectF, fd: &FrameData<'_>, hits: &mut Vec<HitRegion>) {
        let a = fd.content_alpha;
        let pad = 14.0;
        let w = area.w - pad * 2.0;
        let x = area.x + pad;
        let mut y = area.y + 8.0;

        self.draw_text("Pengaturan", RectF::new(x, y, 160.0, 24.0), &self.fmt_md_bold, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        let done_b = RectF::new(x + w - 62.0, y, 62.0, 24.0);
        self.fill_rrect(&rrect(done_b, 7.0), color(255, 255, 255, 0.1));
        self.draw_text("Selesai", done_b, &self.fmt_xs, color(240, 244, 250, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        hits.push(HitRegion { rect: done_b, id: HitId::SettingsClose });
        y += 30.0;

        // Baris 1: Format waktu + Mode diam
        let c12 = RectF::new(x + w - 116.0, y, 56.0, 24.0);
        let c24 = RectF::new(x + w - 56.0, y, 56.0, 24.0);
        self.draw_text("Format waktu", RectF::new(x, y, 160.0, 24.0), &self.fmt_sm, color(220, 226, 238, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_seg(c12, "12 jam", fd.settings.clock_mode == ClockMode::H12, fd.accent, a);
        self.draw_seg(c24, "24 jam", fd.settings.clock_mode == ClockMode::H24, fd.accent, a);
        hits.push(HitRegion { rect: c12, id: HitId::SetClock12 });
        hits.push(HitRegion { rect: c24, id: HitId::SetClock24 });
        y += 28.0;

        let m_idle = RectF::new(x + w - 116.0, y, 56.0, 24.0);
        let m_med = RectF::new(x + w - 56.0, y, 56.0, 24.0);
        self.draw_text("Mode saat diam", RectF::new(x, y, 160.0, 24.0), &self.fmt_sm, color(220, 226, 238, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.draw_seg(m_idle, "Idle", fd.settings.idle_size == IdleSize::Small, fd.accent, a);
        self.draw_seg(m_med, "Sedang", fd.settings.idle_size == IdleSize::Medium, fd.accent, a);
        hits.push(HitRegion { rect: m_idle, id: HitId::SetIdleSmall });
        hits.push(HitRegion { rect: m_med, id: HitId::SetIdleMedium });
        y += 30.0;

        // Grid 2 kolom toggle fitur
        let col_w = (w - 10.0) * 0.5;
        let toggles = [
            (0, 0, "Auto-hide Fullscreen", fd.settings.auto_hide_fullscreen, HitId::SetToggleAutoHide),
            (1, 0, "Tema Dinamis", fd.settings.dynamic_theme, HitId::SetToggleTheme),
            (0, 1, "Lirik Mode Sedang", fd.settings.show_lyrics, HitId::SetToggleLyrics),
            (1, 1, "Riwayat Clipboard", fd.settings.clipboard_enabled, HitId::SetToggleClipboard),
            (0, 2, "Quick Notes", fd.settings.show_quick_notes, HitId::SetToggleNotes),
            (1, 2, "Quick Schedule", fd.settings.show_quick_schedule, HitId::SetToggleSchedule),
            (0, 3, "Cuaca Lokal", fd.settings.show_weather, HitId::SetToggleWeather),
            (1, 3, "Start with Windows", fd.autostart.enabled, HitId::SetToggleAutostart),
        ];
        for (ci, ri, lbl, on, hid) in toggles {
            let rr = RectF::new(x + ci as f32 * (col_w + 10.0), y + ri as f32 * 30.0, col_w, 25.0);
            self.fill_rrect(&rrect(rr, 7.0), color(255, 255, 255, 0.045));
            self.draw_text(lbl, RectF::new(rr.x + 8.0, rr.y, rr.w - 46.0, rr.h), &self.fmt_xs, color(230, 236, 246, a), DWRITE_TEXT_ALIGNMENT_LEADING);
            self.draw_switch(rr.x + rr.w - 34.0, rr.y + 4.5, on, fd.accent);
            hits.push(HitRegion { rect: rr, id: hid });
        }
        y += 126.0;

        // Status autostart
        let status_txt = fd.autostart.error.as_deref().unwrap_or(&fd.autostart.message);
        let status_col = if fd.autostart.error.is_some() { color(255, 130, 130, a) } else { color(154, 164, 182, a) };
        self.draw_text(&format!("Startup: {status_txt}"), RectF::new(x, y, w, 20.0), &self.fmt_xs, status_col, DWRITE_TEXT_ALIGNMENT_LEADING);
        y += 28.0;

        self.draw_line(x, y, x + w, y, color(255, 255, 255, 0.1), 1.0);
        self.draw_text("Wiinsland v5.5 Native (Rust + Direct2D)", RectF::new(x, y + 6.0, 280.0, 26.0), &self.fmt_xs, color(140, 150, 168, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        let q = RectF::new(x + w - 76.0, y + 6.0, 76.0, 26.0);
        self.fill_rrect(&rrect(q, 7.0), color(255, 107, 107, 0.18));
        self.stroke_rrect(&rrect(q, 7.0), color(255, 107, 107, 0.4), 1.0);
        self.draw_text("Keluar", q, &self.fmt_sm_bold, color(255, 155, 155, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        hits.push(HitRegion { rect: q, id: HitId::QuitApp });
    }

    fn draw_seg(&self, r: RectF, label: &str, active: bool, accent: [u8; 3], a: f32) {
        self.fill_rrect(&rrect(r, 6.0), if active { color(accent[0], accent[1], accent[2], 0.28) } else { color(255, 255, 255, 0.06) });
        if active { self.stroke_rrect(&rrect(r, 6.0), color(accent[0], accent[1], accent[2], 0.5), 1.0); }
        self.draw_text(label, r, &self.fmt_xs, color(245, 247, 251, a), DWRITE_TEXT_ALIGNMENT_CENTER);
    }

    fn draw_switch(&self, x: f32, y: f32, on: bool, accent: [u8; 3]) {
        let track = RectF::new(x, y, 28.0, 16.0);
        self.fill_rrect(&rrect(track, 8.0), if on { color(accent[0], accent[1], accent[2], 0.95) } else { color(255, 255, 255, 0.2) });
        let kx = if on { x + 20.0 } else { x + 8.0 };
        self.fill_ellipse(kx, y + 8.0, 6.0, 6.0, color(255, 255, 255, 1.0));
    }

    fn draw_vinyl(&self, cx: f32, cy: f32, r: f32, time_s: f32, spin: bool, accent: [u8; 3]) {
        self.fill_ellipse(cx, cy, r, r, color(20, 24, 32, 1.0));
        self.stroke_ellipse(cx, cy, r * 0.78, r * 0.78, color(255, 255, 255, 0.14), 0.8);
        self.stroke_ellipse(cx, cy, r * 0.56, r * 0.56, color(255, 255, 255, 0.1), 0.7);
        let angle = if spin { time_s * 2.4 } else { 0.4 };
        let sx = angle.cos() * r * 0.72;
        let sy = angle.sin() * r * 0.72;
        self.draw_line(cx - sx * 0.4, cy - sy * 0.4, cx + sx, cy + sy, color(255, 255, 255, 0.42), 1.3);
        self.fill_ellipse(cx, cy, r * 0.42, r * 0.42, color(accent[0], accent[1], accent[2], 0.95));
        self.fill_ellipse(cx, cy, r * 0.14, r * 0.14, color(10, 13, 19, 1.0));
    }

    fn draw_privacy_dots(&self, rx: f32, cy: f32, p: PrivacyStatus) {
        let mut x = rx;
        if p.mic_active {
            self.fill_ellipse(x, cy, 3.0, 3.0, color(255, 149, 0, 1.0)); // oranye = mikrofon
            x -= 9.0;
        }
        if p.camera_active {
            self.fill_ellipse(x, cy, 3.0, 3.0, color(48, 209, 88, 1.0)); // hijau = kamera
        }
    }

    fn draw_battery(&self, x: f32, cy: f32, clock: &Snapshot, a: f32) {
        let col = match clock.power.tone() {
            Tone::Low => color(255, 107, 107, a),
            Tone::Plugged => color(92, 224, 150, a),
            Tone::Normal => color(245, 247, 251, a),
            Tone::Muted => color(154, 164, 182, a),
        };
        let shell = RectF::new(x, cy - 5.5, 19.0, 11.0);
        self.stroke_rrect(&rrect(shell, 2.5), col, 1.3);
        self.fill_rect(RectF::new(x + 19.5, cy - 2.0, 2.0, 4.0), col);
        if let Some(pct) = clock.power.percent() {
            let fw = (13.0 * (pct as f32 / 100.0)).max(1.0);
            self.fill_rrect(&rrect(RectF::new(x + 3.0, cy - 2.5, fw, 5.0), 1.0), col);
        }
        self.draw_text(&clock.power.percentage(), RectF::new(x + 25.0, cy - 10.0, 40.0, 20.0), &self.fmt_sm_bold, col, DWRITE_TEXT_ALIGNMENT_LEADING);
    }

    fn draw_prev_icon(&self, cx: f32, cy: f32, col: D2D1_COLOR_F) {
        self.fill_rrect(&rrect(RectF::new(cx - 5.8, cy - 5.5, 2.2, 11.0), 1.0), col);
        self.fill_triangle((cx - 3.0, cy), (cx + 5.2, cy - 5.2), (cx + 5.2, cy + 5.2), col);
    }

    fn draw_next_icon(&self, cx: f32, cy: f32, col: D2D1_COLOR_F) {
        self.fill_triangle((cx + 3.0, cy), (cx - 5.2, cy - 5.2), (cx - 5.2, cy + 5.2), col);
        self.fill_rrect(&rrect(RectF::new(cx + 3.6, cy - 5.5, 2.2, 11.0), 1.0), col);
    }

    fn draw_play_icon(&self, cx: f32, cy: f32, col: D2D1_COLOR_F) {
        self.fill_triangle((cx + 6.2, cy), (cx - 4.0, cy - 6.6), (cx - 4.0, cy + 6.6), col);
    }

    fn draw_pause_icon(&self, cx: f32, cy: f32, col: D2D1_COLOR_F) {
        self.fill_rrect(&rrect(RectF::new(cx - 5.2, cy - 6.0, 3.6, 12.0), 1.2), col);
        self.fill_rrect(&rrect(RectF::new(cx + 1.6, cy - 6.0, 3.6, 12.0), 1.2), col);
    }

    fn draw_speaker_icon(&self, cx: f32, cy: f32, muted: bool, col: D2D1_COLOR_F) {
        self.fill_rrect(&rrect(RectF::new(cx - 6.5, cy - 2.6, 3.4, 5.2), 0.8), col);
        self.fill_triangle((cx - 4.0, cy), (cx + 0.8, cy - 5.2), (cx + 0.8, cy + 5.2), col);
        if muted {
            self.draw_line(cx + 2.8, cy - 2.8, cx + 7.2, cy + 2.8, col, 1.6);
            self.draw_line(cx + 7.2, cy - 2.8, cx + 2.8, cy + 2.8, col, 1.6);
        } else {
            self.draw_line(cx + 3.2, cy - 2.6, cx + 4.4, cy, col, 1.4);
            self.draw_line(cx + 4.4, cy, cx + 3.2, cy + 2.6, col, 1.4);
            self.draw_line(cx + 5.4, cy - 4.4, cx + 7.0, cy, col, 1.3);
            self.draw_line(cx + 7.0, cy, cx + 5.4, cy + 4.4, col, 1.3);
        }
    }

    fn draw_refresh_icon(&self, cx: f32, cy: f32, col: D2D1_COLOR_F) {
        let r = 5.0f32;
        let segs = 10;
        for i in 0..segs {
            let a1 = -0.3 + i as f32 * (5.1 / segs as f32);
            let a2 = -0.3 + (i + 1) as f32 * (5.1 / segs as f32);
            self.draw_line(cx + a1.cos() * r, cy + a1.sin() * r, cx + a2.cos() * r, cy + a2.sin() * r, col, 1.5);
        }
        self.fill_triangle((cx + 5.6, cy - 0.6), (cx + 2.2, cy - 4.4), (cx + 6.4, cy - 4.6), col);
    }

    fn draw_weather_icon(&self, cx: f32, cy: f32, code: u32, is_day: bool, a: f32) {
        match code {
            0..=2 if is_day => {
                self.fill_ellipse(cx, cy, 4.5, 4.5, color(255, 204, 80, a));
                if code > 0 {
                    self.fill_ellipse(cx + 2.0, cy + 2.6, 4.0, 2.8, color(220, 230, 244, 0.92 * a));
                }
            }
            0..=2 => {
                self.fill_ellipse(cx, cy, 4.4, 4.4, color(198, 212, 244, a));
                self.fill_ellipse(cx + 1.8, cy - 1.2, 3.2, 3.2, color(18, 22, 32, a));
            }
            51..=67 | 80..=99 => {
                self.fill_ellipse(cx, cy - 1.5, 5.2, 3.2, color(185, 200, 222, a));
                self.draw_line(cx - 2.6, cy + 2.6, cx - 3.6, cy + 5.2, color(110, 178, 255, a), 1.4);
                self.draw_line(cx + 1.6, cy + 2.6, cx + 0.6, cy + 5.2, color(110, 178, 255, a), 1.4);
            }
            _ => {
                self.fill_ellipse(cx - 1.8, cy + 0.6, 3.8, 3.0, color(195, 206, 224, a));
                self.fill_ellipse(cx + 2.0, cy + 0.2, 4.2, 3.2, color(215, 224, 238, a));
            }
        }
    }

    fn fill_triangle(&self, p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), col: D2D1_COLOR_F) {
        let Some(brush) = self.brush(col) else { return; };
        unsafe {
            let Ok(geo) = self.d2d_factory.CreatePathGeometry() else { return; };
            let Ok(sink) = geo.Open() else { return; };
            sink.BeginFigure(D2D_POINT_2F { x: p1.0, y: p1.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: p2.0, y: p2.1 });
            sink.AddLine(D2D_POINT_2F { x: p3.0, y: p3.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.rt.FillGeometry(&geo, &brush, None);
            }
        }
    }

    fn draw_gear_icon(&self, cx: f32, cy: f32, col: D2D1_COLOR_F) {
        self.stroke_ellipse(cx, cy, 5.2, 5.2, col, 1.6);
        self.fill_ellipse(cx, cy, 2.0, 2.0, col);
        for i in 0..8 {
            let ang = i as f32 * std::f32::consts::FRAC_PI_4;
            let x1 = cx + ang.cos() * 5.8;
            let y1 = cy + ang.sin() * 5.8;
            let x2 = cx + ang.cos() * 8.0;
            let y2 = cy + ang.sin() * 8.0;
            self.draw_line(x1, y1, x2, y2, col, 1.7);
        }
    }

    fn draw_spinner(&self, cx: f32, cy: f32, r: f32, t: f32, col: D2D1_COLOR_F) {
        self.stroke_ellipse(cx, cy, r, r, color(255, 255, 255, 0.16), 1.8);
        let a0 = t * 5.0;
        let x1 = cx + a0.cos() * r;
        let y1 = cy + a0.sin() * r;
        let x2 = cx + (a0 + 1.1).cos() * r;
        let y2 = cy + (a0 + 1.1).sin() * r;
        self.draw_line(x1, y1, x2, y2, col, 2.0);
    }

    fn brush(&self, col: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
        use windows::core::Interface;
        let base: windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = self.rt.cast().ok()?;
        unsafe { base.CreateSolidColorBrush(&col, None).ok() }
    }

    fn fill_rect(&self, r: RectF, col: D2D1_COLOR_F) {
        if let Some(b) = self.brush(col) {
            unsafe { self.rt.FillRectangle(&D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }, &b); }
        }
    }

    fn fill_rrect(&self, rr: &D2D1_ROUNDED_RECT, col: D2D1_COLOR_F) {
        if let Some(b) = self.brush(col) {
            unsafe { self.rt.FillRoundedRectangle(rr, &b); }
        }
    }

    fn stroke_rrect(&self, rr: &D2D1_ROUNDED_RECT, col: D2D1_COLOR_F, width: f32) {
        if let Some(b) = self.brush(col) {
            unsafe { self.rt.DrawRoundedRectangle(rr, &b, width, None); }
        }
    }

    fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, col: D2D1_COLOR_F) {
        if let Some(b) = self.brush(col) {
            unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry }, &b); }
        }
    }

    fn stroke_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, col: D2D1_COLOR_F, w: f32) {
        if let Some(b) = self.brush(col) {
            unsafe { self.rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry }, &b, w, None); }
        }
    }

    fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, col: D2D1_COLOR_F, w: f32) {
        if let Some(b) = self.brush(col) {
            unsafe { self.rt.DrawLine(D2D_POINT_2F { x: x1, y: y1 }, D2D_POINT_2F { x: x2, y: y2 }, &b, w, None); }
        }
    }

    fn draw_text(
        &self,
        text: &str,
        r: RectF,
        fmt: &IDWriteTextFormat,
        col: D2D1_COLOR_F,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    ) {
        if let Some(b) = self.brush(col) {
            let wide: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                let _ = fmt.SetTextAlignment(align);
                let rc = D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
                self.rt.DrawText(&wide, fmt, &rc, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    }
}

fn rrect(r: RectF, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h },
        radiusX: rad,
        radiusY: rad,
    }
}

fn vt_rect(r: RectF) -> RectF { r }

fn temp_col(temp: Option<f32>, a: f32) -> D2D1_COLOR_F {
    match temp {
        Some(t) if t >= 82.0 => color(255, 107, 107, a),
        Some(t) if t >= 68.0 => color(245, 185, 91, a),
        Some(_) => color(92, 224, 150, a),
        None => color(140, 150, 168, a),
    }
}
