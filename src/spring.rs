//! Lightweight critically/under-damped spring physics for smooth 60/120fps morphing.

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advances the spring by `dt` seconds using semi-implicit Euler integration
    /// subdivided for stability across variable frame rates.
    pub fn step(&mut self, dt: f32) {
        let clamped_dt = dt.clamp(0.0, 0.05);
        let substeps = 4;
        let h = clamped_dt / substeps as f32;
        for _ in 0..substeps {
            let force = -self.stiffness * (self.value - self.target);
            let drag = -self.damping * self.velocity;
            let accel = force + drag;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.04 && self.velocity.abs() < 0.15
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    pub fn width(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn contains_rounded(&self, x: f32, y: f32, radius: f32) -> bool {
        if !self.contains(x, y) {
            return false;
        }
        let r = radius.min(self.width() * 0.5).min(self.height() * 0.5);
        let cx = x.clamp(self.left + r, self.right - r);
        let cy = y.clamp(self.top + r, self.bottom - r);
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= r * r
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitAction {
    None,
    PillBody,
    PrevTrack,
    PlayPause,
    NextTrack,
    DismissNotification,
    ClearAllNotifications,
    PrevNotification,
    NextNotification,
    CopyOtp,
    OpenNotificationApp,
    ToggleMute,
    OpenNotificationSettings,
    InstallUpdate,
    SwitchTab,
}

/// Logical canvas dimensions in DIPs (generous padding so GPU blur shadow & ripples never clip).
pub const CANVAS_W: f32 = 468.0;
pub const CANVAS_H: f32 = 186.0;
pub const TOP_MARGIN: f32 = 16.0;

/// Button layout rects inside an expanded pill rect.
#[derive(Debug, Clone, Copy)]
pub struct ExpandedButtons {
    pub prev: Rect,
    pub play_pause: Rect,
    pub next: Rect,
    pub dismiss: Rect,
    pub clear_all: Rect,
    pub notif_prev: Rect,
    pub notif_next: Rect,
    pub otp_copy: Rect,
    pub notif_open: Rect,
    pub status_volume: Rect,
    pub status_footer: Rect,
    pub tab: Rect,
}

pub fn banner_otp_button(pill: Rect) -> Rect {
    let cy = (pill.top + pill.bottom) * 0.5;
    Rect::from_xywh(pill.right - 66.0, cy - 13.0, 54.0, 26.0)
}

pub fn expanded_buttons(pill: Rect) -> ExpandedButtons {
    let btn_y = pill.bottom - 40.0;
    let center_x = (pill.left + pill.right) * 0.5;
    let tile_w = (pill.width() - 44.0) * 0.5;
    ExpandedButtons {
        prev: Rect::from_xywh(center_x - 56.0, btn_y, 32.0, 28.0),
        play_pause: Rect::from_xywh(center_x - 18.0, btn_y - 2.0, 36.0, 32.0),
        next: Rect::from_xywh(center_x + 24.0, btn_y, 32.0, 28.0),
        // Minimal frameless icon hit targets on top-right of expanded notification card.
        dismiss: Rect::from_xywh(pill.right - 38.0, pill.top + 11.0, 24.0, 24.0),
        clear_all: Rect::from_xywh(pill.right - 68.0, pill.top + 11.0, 24.0, 24.0),
        notif_prev: Rect::from_xywh(center_x - 56.0, pill.bottom - 28.0, 26.0, 20.0),
        notif_next: Rect::from_xywh(center_x + 30.0, pill.bottom - 28.0, 26.0, 20.0),
        otp_copy: Rect::from_xywh(pill.right - 82.0, pill.top + 53.0, 56.0, 26.0),
        notif_open: Rect::from_xywh(pill.left + 14.0, pill.top + 36.0, pill.width() - 28.0, 58.0),
        status_volume: Rect::from_xywh(pill.left + 18.0 + tile_w + 8.0, pill.top + 52.0, tile_w, 44.0),
        status_footer: Rect::from_xywh(pill.left + 18.0, pill.bottom - 28.0, pill.width() - 36.0, 22.0),
        tab: Rect::from_xywh(pill.right - 46.0, pill.top + 14.0, 30.0, 22.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        let mut s = Spring::new(120.0, 280.0, 24.0);
        s.set_target(380.0);
        for _ in 0..240 {
            s.step(1.0 / 120.0);
        }
        assert!(s.is_settled());
        assert!((s.value - 380.0).abs() < 0.01);
    }

    #[test]
    fn spring_handles_large_dt_without_exploding() {
        let mut s = Spring::new(0.0, 300.0, 22.0);
        s.set_target(100.0);
        s.step(10.0);
        assert!(s.value.is_finite());
        assert!(s.value >= 0.0 && s.value < 200.0);
    }

    #[test]
    fn rounded_rect_excludes_corners() {
        let r = Rect::from_xywh(100.0, 10.0, 200.0, 40.0);
        assert!(r.contains_rounded(200.0, 30.0, 20.0));
        assert!(!r.contains_rounded(101.0, 11.0, 20.0));
        assert!(!r.contains_rounded(50.0, 30.0, 20.0));
    }

    #[test]
    fn expanded_buttons_fit_inside_pill() {
        let pill = Rect::from_xywh(40.0, 14.0, 388.0, 130.0);
        let btns = expanded_buttons(pill);
        assert!(pill.contains(btns.prev.left, btns.prev.top));
        assert!(pill.contains(btns.play_pause.right, btns.play_pause.bottom));
        assert!(pill.contains(btns.next.right, btns.next.bottom));
        assert!(pill.contains(btns.dismiss.right, btns.dismiss.bottom));
        assert!(pill.contains(btns.clear_all.left, btns.clear_all.top));
        assert!(pill.contains(btns.notif_prev.left, btns.notif_prev.bottom));
        assert!(pill.contains(btns.notif_next.right, btns.notif_next.bottom));
        assert!(pill.contains(btns.otp_copy.right, btns.otp_copy.bottom));
        assert!(pill.contains(btns.notif_open.right, btns.notif_open.bottom));
        assert!(pill.contains(btns.status_volume.right, btns.status_volume.bottom));
        assert!(pill.contains(btns.status_footer.right, btns.status_footer.bottom));
        assert!(pill.contains(btns.tab.right, btns.tab.bottom));
        let otp_btn = banner_otp_button(Rect::from_xywh(62.0, 16.0, 344.0, 50.0));
        assert!(Rect::from_xywh(62.0, 16.0, 344.0, 50.0).contains(otp_btn.right, otp_btn.bottom));
    }
}
