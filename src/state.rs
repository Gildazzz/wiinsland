//! State machine mode Wiinsland & geometri tombol/slider terpusat
//! sehingga rendering Direct2D dan hit-testing klik selalu 100% sinkron.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandMode {
    #[default]
    Idle,
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Music,
    Control,
    System,
    Utilities,
    Timer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UtilSub {
    #[default]
    Tray,
    Clipboard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimerSub {
    #[default]
    Pomodoro,
    Stopwatch,
    Calendar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFieldTarget {
    #[default]
    None,
    /// `None` = catatan baru, `Some(id)` = edit catatan yang sudah ada.
    QuickNote(Option<u64>),
    WeatherCity,
    CalTitle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitId {
    SettingsGear,
    SettingsClose,
    Tab(Tab),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    SeekBar,
    VolMute,
    VolBar,
    MicMute,
    BrightnessBar,
    NightLightToggle,
    NightLightOpenSettings,
    QuickNoteAdd,
    QuickNoteInput,
    QuickNoteDelete(u64),
    WeatherCityInput,
    WeatherRefresh,
    UtilSubTray,
    UtilSubClip,
    TrayClear,
    TrayItemOpen(usize),
    TrayItemCopy(usize),
    TrayItemReveal(usize),
    TrayItemRemove(usize),
    TrayItemDrag(usize),
    ClipClear,
    ClipCopy(usize),
    ClipDelete(usize),
    TimerSubPomo,
    TimerSubSw,
    TimerSubCal,
    PomoPhase(u8),
    PomoToggle,
    PomoReset,
    SwToggle,
    SwReset,
    CalTitleInput,
    CalAdd,
    CalDelete(usize),
    SetClock12,
    SetClock24,
    SetIdleSmall,
    SetIdleMedium,
    SetToggleAutoHide,
    SetToggleTheme,
    SetToggleLyrics,
    SetToggleClipboard,
    SetToggleNotes,
    SetToggleSchedule,
    SetToggleWeather,
    SetToggleAutostart,
    QuitApp,
    /// Area kosong kapsul di luar kontrol (klik di mode Besar -> tutup mode Besar).
    CapsuleBackground,
    /// Area header atas di luar tombol gerigi.
    HeaderBar,
}

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub rect: RectF,
    pub id: HitId,
}

pub const IDLE_BASE: (f32, f32, f32) = (60.0, 24.0, 12.0);
pub const IDLE_WIDE: (f32, f32, f32) = (130.0, 26.0, 13.0);
pub const TOAST_SIZE: (f32, f32, f32) = (284.0, 44.0, 20.0);
pub const MEDIUM_SIZE: (f32, f32, f32) = (392.0, 46.0, 20.0);
pub const LARGE_SIZE: (f32, f32, f32) = (472.0, 366.0, 22.0);

/// Shadow padding di sekeliling kapsul dalam buffer DIB transparan (piksel logis).
pub const SHADOW_PAD_X: f32 = 16.0;
pub const SHADOW_PAD_BOTTOM: f32 = 18.0;

pub fn target_capsule(mode: IslandMode, toast_active: bool, idle_has_badge: bool) -> (f32, f32, f32) {
    match mode {
        IslandMode::Large => LARGE_SIZE,
        IslandMode::Medium => MEDIUM_SIZE,
        IslandMode::Idle if toast_active => TOAST_SIZE,
        IslandMode::Idle if idle_has_badge => IDLE_WIDE,
        IslandMode::Idle => IDLE_BASE,
    }
}

/// Menentukan apakah mode Besar ditutup menuju Sedang (kursor masih di atas area Sedang)
/// atau Idle (kursor sudah keluar).
pub fn mode_after_closing_large(cursor_over_medium: bool, idle_is_medium: bool) -> IslandMode {
    if idle_is_medium || cursor_over_medium {
        IslandMode::Medium
    } else {
        IslandMode::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_close_returns_medium_or_idle_correctly() {
        assert_eq!(mode_after_closing_large(true, false), IslandMode::Medium);
        assert_eq!(mode_after_closing_large(false, false), IslandMode::Idle);
        assert_eq!(mode_after_closing_large(false, true), IslandMode::Medium);
    }

    #[test]
    fn rect_hit_testing_is_accurate() {
        let r = RectF::new(10.0, 20.0, 100.0, 30.0);
        assert!(r.contains(10.0, 20.0));
        assert!(r.contains(110.0, 50.0));
        assert!(!r.contains(9.0, 25.0));
        assert!(!r.contains(50.0, 55.0));
    }
}
