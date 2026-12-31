//! Sistem animasi berbasis spring physics (damped harmonic oscillator)
//! dengan dukungan pembalikan arah di tengah transisi dan preferensi animasi Windows.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub fn set_params(&mut self, stiffness: f32, damping: f32) {
        self.stiffness = stiffness.clamp(100.0, 900.0);
        self.damping = damping.clamp(8.0, 80.0);
    }

    /// Mengubah target tanpa menghapus kecepatan saat ini sehingga transisi bisa
    /// dibalik secara halus kapan saja saat pengguna berinteraksi cepat.
    pub fn set_target(&mut self, target: f32, reduced_motion: bool) {
        self.target = target;
        if reduced_motion {
            self.value = target;
            self.velocity = 0.0;
        }
    }

    pub fn snap(&mut self, val: f32) {
        self.value = val;
        self.target = val;
        self.velocity = 0.0;
    }

    /// Memajukan simulasi `dt` detik dengan sub-stepping stabil (anti-ledakan).
    /// Mengembalikan `true` bila animasi masih bergerak.
    pub fn step(&mut self, dt: f32, reduced_motion: bool) -> bool {
        if reduced_motion {
            let moved = (self.value - self.target).abs() > 0.001;
            self.snap(self.target);
            return moved;
        }
        let clamped_dt = dt.clamp(0.0, 0.05);
        let substeps = 3;
        let h = clamped_dt / substeps as f32;
        for _ in 0..substeps {
            let disp = self.value - self.target;
            let accel = -self.stiffness * disp - self.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        if (self.value - self.target).abs() < 0.08 && self.velocity.abs() < 0.8 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }

    pub fn is_active(&self) -> bool {
        (self.value - self.target).abs() > 0.05 || self.velocity.abs() > 0.5
    }
}

/// Animasi spring terpadu untuk kapsul Wiinsland.
#[derive(Clone, Copy, Debug)]
pub struct IslandSprings {
    pub width: Spring,
    pub height: Spring,
    pub radius: Spring,
    pub opacity: Spring,
    pub look_x: Spring,
    pub look_y: Spring,
    pub content_fade: Spring,
}

impl IslandSprings {
    pub fn new(w: f32, h: f32, r: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            width: Spring::new(w, stiffness, damping),
            height: Spring::new(h, stiffness, damping),
            radius: Spring::new(r, stiffness, damping),
            opacity: Spring::new(1.0, 260.0, 28.0),
            look_x: Spring::new(0.0, 240.0, 22.0),
            look_y: Spring::new(0.0, 240.0, 22.0),
            content_fade: Spring::new(1.0, 260.0, 28.0),
        }
    }

    pub fn set_params(&mut self, stiffness: f32, damping: f32) {
        self.width.set_params(stiffness, damping);
        self.height.set_params(stiffness, damping);
        self.radius.set_params(stiffness, damping);
    }

    pub fn set_capsule(&mut self, w: f32, h: f32, r: f32, reduced_motion: bool) {
        let changed = (self.width.target - w).abs() > 0.5 || (self.height.target - h).abs() > 0.5;
        self.width.set_target(w, reduced_motion);
        self.height.set_target(h, reduced_motion);
        self.radius.set_target(r, reduced_motion);
        if changed && !reduced_motion {
            self.content_fade.value = 0.25;
            self.content_fade.velocity = 0.0;
            self.content_fade.set_target(1.0, false);
        } else if reduced_motion {
            self.content_fade.snap(1.0);
        }
    }

    pub fn step(&mut self, dt: f32, reduced_motion: bool) -> bool {
        let mut active = false;
        active |= self.width.step(dt, reduced_motion);
        active |= self.height.step(dt, reduced_motion);
        active |= self.radius.step(dt, reduced_motion);
        active |= self.opacity.step(dt, reduced_motion);
        active |= self.look_x.step(dt, reduced_motion);
        active |= self.look_y.step(dt, reduced_motion);
        active |= self.content_fade.step(dt, reduced_motion);
        active
    }

    pub fn is_active(&self) -> bool {
        self.width.is_active()
            || self.height.is_active()
            || self.radius.is_active()
            || self.opacity.is_active()
            || self.look_x.is_active()
            || self.look_y.is_active()
            || self.content_fade.is_active()
    }
}

/// Menghormati pengaturan aksesibilitas Windows "Animation effects".
pub fn windows_prefers_reduced_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut i32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    ok && enabled == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_and_reverses_smoothly_and_honors_reduced_motion() {
        let mut s = Spring::new(58.0, 340.0, 26.0);
        s.set_target(384.0, false);
        for _ in 0..8 {
            s.step(0.016, false);
        }
        assert!(s.value > 150.0);
        assert!(s.velocity > 0.0);

        // Balik arah di tengah transisi: kecepatan tetap terjaga sesaat.
        let prev_v = s.velocity;
        s.set_target(58.0, false);
        assert_eq!(s.velocity, prev_v);

        for _ in 0..200 {
            s.step(0.016, false);
        }
        assert!((s.value - 58.0).abs() < 0.2);

        // Mode kurangi animasi langsung melompat tanpa iterasi.
        s.set_target(460.0, true);
        assert_eq!(s.value, 460.0);
        assert!(!s.is_active());
    }
}
