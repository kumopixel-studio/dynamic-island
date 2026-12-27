//! Shared runtime state and layout decisions for the Dynamic Island.

use std::time::{Duration, Instant};

use crate::apps::{AppProfile, NotificationPriority};
#[cfg(test)]
use crate::apps::adapt_notification;
use crate::spring::{CANVAS_W, ExpandedButtons, HitAction, Rect, Spring, TOP_MARGIN, expanded_buttons};

#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA8 bytes ready for Direct2D bitmap upload.
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct MediaInfo {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub progress: Option<f32>,
    pub thumbnail_id: u64,
    pub thumbnail: Option<RgbaImage>,
}

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub id: u32,
    pub app: AppProfile,
    pub title: String,
    pub body: String,
    pub tag: Option<String>,
    pub priority: NotificationPriority,
    pub time_label: String,
    pub is_demo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotMood {
    Calm,
    Typing,
    Sleepy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationAccessStatus {
    Checking,
    Active,
    NeedsPackageIdentity,
    PermissionDenied,
    Unavailable,
}

impl NotificationAccessStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "正在检查系统通知权限…",
            Self::Active => "系统通知监听已启用",
            Self::NeedsPackageIdentity => "需注册稀疏包以监听系统通知（详见 README）",
            Self::PermissionDenied => "请在 系统设置 → 通知 中开启权限",
            Self::Unavailable => "当前系统不支持通知监听接口",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandView {
    IdleCompact,
    MediaCompact,
    NotificationBanner,
    ExpandedMedia,
    ExpandedNotification,
    ExpandedStatus,
}

#[derive(Debug, Clone, Copy)]
pub struct SystemSnapshot {
    pub volume_percent: u8,
    pub muted: bool,
    pub battery_percent: Option<u8>,
    pub charging: bool,
    pub fullscreen_active: bool,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            volume_percent: 50,
            muted: false,
            battery_percent: None,
            charging: false,
            fullscreen_active: false,
        }
    }
}

pub struct IslandState {
    pub media: MediaInfo,
    pub notifications: Vec<NotificationItem>,
    pub selected_notif_index: usize,
    pub notif_status: NotificationAccessStatus,
    pub system: SystemSnapshot,

    pub hovered: bool,
    pub pinned_expanded: bool,
    pub prefer_notifications_tab: bool,
    pub auto_hide_fullscreen: bool,
    pub media_tracking_enabled: bool,

    pub banner_until: Option<Instant>,
    #[cfg(test)]
    pub next_demo_id: u32,
    pub eq_phase: f32,

    // Expressive round Grok Bot orb animation state.
    pub mood: BotMood,
    pub next_blink_at: Instant,
    pub blink_started_at: Option<Instant>,
    pub blink_double: bool,
    pub eye_scale_y: f32,
    pub eye_widen: Spring,
    pub gaze_x: Spring,
    pub gaze_y: Spring,
    pub float_phase: f32,
    pub bounce_offset: Spring,
    pub typing_energy: f32,
    pub typing_phase: f32,
    pub typing_arc_angle: f32,
    pub typing_squash: Spring,
    pub typing_pulse_ring: f32,
    pub typing_was_active: bool,
    pub ripple_phase: f32,
    pub pulse_phase: f32,
    pub anim_seed: u32,

    pub width: Spring,
    pub height: Spring,
    pub top: Spring,
    pub radius: Spring,
    pub expand_t: Spring,
    pub opacity: Spring,
}

impl IslandState {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            media: MediaInfo::default(),
            notifications: Vec::new(),
            selected_notif_index: 0,
            notif_status: NotificationAccessStatus::Checking,
            system: SystemSnapshot::default(),
            hovered: false,
            pinned_expanded: false,
            prefer_notifications_tab: false,
            auto_hide_fullscreen: true,
            media_tracking_enabled: true,
            banner_until: None,
            #[cfg(test)]
            next_demo_id: 900_000,
            eq_phase: 0.0,
            mood: BotMood::Calm,
            next_blink_at: now + Duration::from_millis(2200),
            blink_started_at: None,
            blink_double: false,
            eye_scale_y: 1.0,
            eye_widen: Spring::new(1.0, 260.0, 22.0),
            gaze_x: Spring::new(0.0, 210.0, 20.0),
            gaze_y: Spring::new(0.0, 210.0, 20.0),
            float_phase: 0.0,
            bounce_offset: Spring::new(0.0, 360.0, 18.0),
            typing_energy: 0.0,
            typing_phase: 0.0,
            typing_arc_angle: 0.0,
            typing_squash: Spring::new(0.0, 420.0, 20.0),
            typing_pulse_ring: 1.0,
            typing_was_active: false,
            ripple_phase: 0.0,
            pulse_phase: 0.0,
            anim_seed: 17,
            // Starts as a sleek round orb popping gently from the top edge.
            width: Spring::new(28.0, 340.0, 24.0),
            height: Spring::new(28.0, 340.0, 24.0),
            top: Spring::new(-46.0, 280.0, 23.0),
            radius: Spring::new(14.0, 340.0, 24.0),
            expand_t: Spring::new(0.0, 280.0, 26.0),
            opacity: Spring::new(0.0, 240.0, 24.0),
        }
    }

    pub fn trigger_bounce(&mut self, impulse: f32) {
        self.bounce_offset.velocity += impulse;
    }

    /// Updates global cursor gaze tracking (eyes-only!) and privacy-safe typing mood.
    /// Never inspects or stores which keys were pressed.
    pub fn update_user_interaction(
        &mut self,
        dx_screen: f32,
        dy_screen: f32,
        dist_screen: f32,
        typing_pulse: bool,
        idle_ms: u32,
        now: Instant,
    ) {
        // Mouse movement strictly controls eye gaze position — no resizing, recoloring, or bounce.
        if dist_screen > 1.0 && idle_ms < 25_000 {
            let norm = (dist_screen / 240.0).clamp(0.0, 1.0);
            let ux = dx_screen / dist_screen;
            let uy = dy_screen / dist_screen;
            self.gaze_x.set_target(ux * 4.6 * norm);
            self.gaze_y.set_target(uy * 3.4 * norm);
        } else if idle_ms >= 25_000 {
            self.gaze_x.set_target(0.0);
            self.gaze_y.set_target(1.2);
        }

        if typing_pulse {
            self.typing_energy = (self.typing_energy + 0.42).min(1.0);
            // Crisp tactile squash/stretch pulse on each typing beat.
            self.typing_squash.velocity += 9.5;
            self.trigger_bounce(-38.0);
            if self.typing_pulse_ring >= 0.72 {
                self.typing_pulse_ring = 0.0;
            }
        }

        let prev_mood = self.mood;
        self.mood = if idle_ms >= 30_000 {
            BotMood::Sleepy
        } else if self.typing_energy > 0.14 {
            BotMood::Typing
        } else {
            BotMood::Calm
        };

        if prev_mood == BotMood::Sleepy && self.mood != BotMood::Sleepy {
            self.trigger_bounce(-90.0);
        }

        // Track typing burst end -> trigger a soft satisfied blink settle.
        if self.typing_was_active && self.mood != BotMood::Typing {
            self.blink_started_at = Some(now);
            self.blink_double = false;
        }
        self.typing_was_active = self.mood == BotMood::Typing;

        // Eyes stay calm and unchanged on mouse movement; only adapt for typing or sleepy rest.
        let widen_target = match self.mood {
            BotMood::Typing => 0.94,
            BotMood::Sleepy => 0.46,
            BotMood::Calm => 1.0,
        };
        self.eye_widen.set_target(widen_target);
    }

    pub fn push_notification(&mut self, item: NotificationItem, now: Instant) {
        if let Some(existing) = self.notifications.iter_mut().find(|n| n.id == item.id) {
            *existing = item;
            return;
        }
        let duration = match item.priority {
            NotificationPriority::High => Duration::from_secs(10),
            NotificationPriority::Normal => Duration::from_secs(5),
        };
        self.notifications.insert(0, item);
        if self.notifications.len() > 30 {
            self.notifications.truncate(30);
        }
        self.selected_notif_index = 0;
        self.banner_until = Some(now + duration);
        // Trigger lively alert blink, playful vertical hop, and expanding sonar ripple.
        self.blink_started_at = Some(now);
        self.blink_double = false;
        self.ripple_phase = 0.0;
        self.trigger_bounce(120.0);
        self.sync_targets(now);
    }

    #[cfg(test)]
    pub fn push_demo_notification(&mut self, now: Instant) {
        let id = self.next_demo_id;
        self.next_demo_id = self.next_demo_id.wrapping_add(1);
        let (time_label, _) = crate::system::local_time_strings();
        let adapted = adapt_notification("微信", "WeChat", "测试群", "[2条] 测试消息");
        self.push_notification(
            NotificationItem {
                id,
                app: adapted.app,
                title: adapted.title,
                body: adapted.body,
                tag: adapted.tag,
                priority: adapted.priority,
                time_label,
                is_demo: true,
            },
            now,
        );
    }

    pub fn selected_notification(&self) -> Option<&NotificationItem> {
        if self.notifications.is_empty() {
            return None;
        }
        let idx = self.selected_notif_index.min(self.notifications.len() - 1);
        self.notifications.get(idx)
    }

    pub fn select_prev_notification(&mut self) {
        if self.selected_notif_index > 0 {
            self.selected_notif_index -= 1;
        }
    }

    pub fn select_next_notification(&mut self) {
        if self.selected_notif_index + 1 < self.notifications.len() {
            self.selected_notif_index += 1;
        }
    }

    pub fn dismiss_selected_notification(&mut self, now: Instant) -> Option<NotificationItem> {
        if self.notifications.is_empty() {
            return None;
        }
        let idx = self.selected_notif_index.min(self.notifications.len() - 1);
        let removed = self.notifications.remove(idx);
        if self.notifications.is_empty() {
            self.selected_notif_index = 0;
            self.banner_until = None;
            self.prefer_notifications_tab = false;
        } else if self.selected_notif_index >= self.notifications.len() {
            self.selected_notif_index = self.notifications.len() - 1;
        }
        self.sync_targets(now);
        Some(removed)
    }

    pub fn remove_notifications_by_ids(&mut self, ids: &[u32], now: Instant) -> bool {
        if ids.is_empty() {
            return false;
        }
        let before = self.notifications.len();
        self.notifications
            .retain(|n| n.is_demo || !ids.contains(&n.id));
        if self.notifications.len() == before {
            return false;
        }
        if self.notifications.is_empty() {
            self.selected_notif_index = 0;
            self.banner_until = None;
            self.prefer_notifications_tab = false;
        } else if self.selected_notif_index >= self.notifications.len() {
            self.selected_notif_index = self.notifications.len() - 1;
        }
        self.sync_targets(now);
        true
    }

    pub fn clear_all_notifications(&mut self, now: Instant) {
        self.notifications.clear();
        self.selected_notif_index = 0;
        self.banner_until = None;
        self.prefer_notifications_tab = false;
        self.sync_targets(now);
    }

    pub fn is_hidden(&self) -> bool {
        self.auto_hide_fullscreen && self.system.fullscreen_active
    }

    pub fn has_active_banner(&self, now: Instant) -> bool {
        matches!(self.banner_until, Some(deadline) if now < deadline) && !self.notifications.is_empty()
    }

    pub fn current_view(&self, now: Instant) -> IslandView {
        let expanded = self.hovered || self.pinned_expanded;
        let has_media = self.media_tracking_enabled && self.media.active;
        let has_notif = !self.notifications.is_empty();

        if expanded {
            if self.prefer_notifications_tab && has_notif {
                IslandView::ExpandedNotification
            } else if self.has_active_banner(now) && has_notif {
                IslandView::ExpandedNotification
            } else if has_media {
                IslandView::ExpandedMedia
            } else if has_notif {
                IslandView::ExpandedNotification
            } else {
                IslandView::ExpandedStatus
            }
        } else if self.has_active_banner(now) && has_notif {
            IslandView::NotificationBanner
        } else if has_media {
            IslandView::MediaCompact
        } else {
            IslandView::IdleCompact
        }
    }

    pub fn sync_targets(&mut self, now: Instant) {
        if self.is_hidden() {
            self.top.set_target(-60.0);
            self.opacity.set_target(0.0);
            return;
        }

        self.top.set_target(TOP_MARGIN);
        self.opacity.set_target(1.0);

        let (w, h, r, exp) = match self.current_view(now) {
            IslandView::IdleCompact => {
                if self.notifications.is_empty() {
                    // Pure round Grok Bot orb (subtly swells from 44 -> 49 while actively typing!).
                    let d = 44.0 + self.typing_energy * 5.0;
                    (d, d, d * 0.5, 0.0)
                } else {
                    (82.0, 42.0, 21.0, 0.0)
                }
            }
            IslandView::MediaCompact => (236.0, 40.0, 20.0, 0.0),
            IslandView::NotificationBanner => (368.0, 66.0, 24.0, 0.5),
            IslandView::ExpandedMedia => (388.0, 126.0, 28.0, 1.0),
            IslandView::ExpandedNotification => {
                if self.notifications.len() > 1 {
                    (396.0, 138.0, 28.0, 1.0)
                } else {
                    (396.0, 124.0, 28.0, 1.0)
                }
            }
            IslandView::ExpandedStatus => (368.0, 112.0, 26.0, 1.0),
        };

        self.width.set_target(w);
        self.height.set_target(h);
        self.radius.set_target(r);
        self.expand_t.set_target(exp);
    }

    pub fn current_pill_rect(&self) -> Rect {
        let w = self.width.value.clamp(24.0, CANVAS_W - 12.0);
        let h = self.height.value.clamp(24.0, 154.0);
        let x = (CANVAS_W - w) * 0.5;
        let float_y = if !self.hovered && !self.pinned_expanded && self.expand_t.value < 0.15 {
            self.float_phase.sin() * 1.4
        } else {
            0.0
        };
        let y = self.top.value + self.bounce_offset.value + float_y + if self.mood == BotMood::Typing {
            self.typing_phase.sin().abs() * -1.4 * self.typing_energy
        } else {
            0.0
        };
        Rect::from_xywh(x, y, w, h)
    }

    pub fn hit_test(&self, x: f32, y: f32, now: Instant) -> HitAction {
        if self.is_hidden() || self.opacity.value < 0.08 {
            return HitAction::None;
        }
        let pill = self.current_pill_rect();
        if !pill.contains_rounded(x, y, self.radius.value) {
            return HitAction::None;
        }

        let btns: ExpandedButtons = expanded_buttons(pill);
        match self.current_view(now) {
            IslandView::ExpandedMedia => {
                if !self.notifications.is_empty() && btns.tab.contains(x, y) {
                    return HitAction::SwitchTab;
                }
                if btns.prev.contains(x, y) {
                    return HitAction::PrevTrack;
                }
                if btns.play_pause.contains(x, y) {
                    return HitAction::PlayPause;
                }
                if btns.next.contains(x, y) {
                    return HitAction::NextTrack;
                }
            }
            IslandView::ExpandedNotification => {
                if btns.dismiss.contains(x, y) {
                    return HitAction::DismissNotification;
                }
                if self.notifications.len() > 1 {
                    if btns.clear_all.contains(x, y) {
                        return HitAction::ClearAllNotifications;
                    }
                    if btns.notif_prev.contains(x, y) {
                        return HitAction::PrevNotification;
                    }
                    if btns.notif_next.contains(x, y) {
                        return HitAction::NextNotification;
                    }
                }
                if self.media_tracking_enabled && self.media.active && btns.tab.contains(x, y) {
                    return HitAction::SwitchTab;
                }
            }
            IslandView::ExpandedStatus => {
                if matches!(
                    self.notif_status,
                    NotificationAccessStatus::NeedsPackageIdentity
                        | NotificationAccessStatus::PermissionDenied
                ) && btns.status_footer.contains(x, y)
                {
                    return HitAction::OpenNotificationSettings;
                }
            }
            IslandView::NotificationBanner => {
                if btns.dismiss.contains(x, y) {
                    return HitAction::DismissNotification;
                }
            }
            _ => {}
        }

        HitAction::PillBody
    }

    pub fn step(&mut self, dt: f32, now: Instant) {
        if let Some(deadline) = self.banner_until {
            if now >= deadline {
                self.banner_until = None;
            }
        }
        self.sync_targets(now);
        self.width.step(dt);
        self.height.step(dt);
        self.top.step(dt);
        self.radius.step(dt);
        self.expand_t.step(dt);
        self.opacity.step(dt);
        self.eye_widen.step(dt);
        self.gaze_x.step(dt);
        self.gaze_y.step(dt);
        self.bounce_offset.step(dt);
        self.typing_squash.step(dt);

        // Smooth typing rhythm decay, orbiting arc spin, and burst ring propagation.
        self.typing_energy = (self.typing_energy - dt * 0.85).max(0.0);
        if self.typing_energy > 0.02 {
            self.typing_phase = (self.typing_phase + dt * 10.5) % std::f32::consts::TAU;
            self.typing_arc_angle =
                (self.typing_arc_angle + dt * (2.6 + 4.2 * self.typing_energy))
                    % std::f32::consts::TAU;
        }
        if self.typing_pulse_ring < 1.0 {
            self.typing_pulse_ring = (self.typing_pulse_ring + dt * 1.9).min(1.0);
        }

        // Drive gentle breathing/floating on the idle orb (slower when sleepy).
        if !self.is_hidden() {
            let speed = if self.mood == BotMood::Sleepy { 1.1 } else { 2.2 };
            self.float_phase = (self.float_phase + dt * speed) % std::f32::consts::TAU;
        }

        // Drive natural Grok Bot blink cycle & gentle subtle eye drift.
        self.update_blink(now);

        if self.media_tracking_enabled && self.media.active && self.media.playing && !self.is_hidden() {
            self.eq_phase = (self.eq_phase + dt * 5.2) % std::f32::consts::TAU;
        }
        if self.has_high_priority_alert(now) && !self.is_hidden() {
            self.pulse_phase = (self.pulse_phase + dt * 4.8) % std::f32::consts::TAU;
            self.ripple_phase = (self.ripple_phase + dt * 0.95) % 1.0;
        } else {
            self.pulse_phase = 0.0;
            if self.ripple_phase > 0.0 && self.ripple_phase < 1.0 {
                self.ripple_phase = (self.ripple_phase + dt * 1.4).min(1.0);
            }
        }
    }

    fn update_blink(&mut self, now: Instant) {
        if self.blink_started_at.is_none() && now >= self.next_blink_at {
            self.blink_started_at = Some(now);
            self.anim_seed = self.anim_seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let seed = self.anim_seed ^ (now.elapsed().as_nanos() as u32);
            self.blink_double = seed.is_multiple_of(4);
        }

        if let Some(start) = self.blink_started_at {
            let ms = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            let single = 155.0;
            let total = if self.blink_double { 360.0 } else { single };
            if ms >= total {
                self.blink_started_at = None;
                self.eye_scale_y = 1.0;
                self.anim_seed = self.anim_seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let extra = (self.anim_seed as u64) % 2400;
                self.next_blink_at = now + Duration::from_millis(3000 + extra);
            } else {
                let local = if ms <= single {
                    ms
                } else if ms < 205.0 {
                    self.eye_scale_y = 1.0;
                    return;
                } else {
                    ms - 205.0
                };
                let t = (local / single).clamp(0.0, 1.0);
                let close = (t * std::f32::consts::PI).sin();
                self.eye_scale_y = 1.0 - 0.92 * close * close;
            }
        } else {
            self.eye_scale_y = 1.0;
        }
    }

    pub fn has_high_priority_alert(&self, now: Instant) -> bool {
        self.has_active_banner(now)
            && self
                .selected_notification()
                .map(|n| n.priority == NotificationPriority::High)
                .unwrap_or(false)
    }

    pub fn next_idle_wakeup(&self, now: Instant) -> Option<Duration> {
        if self.is_hidden() || self.hovered || self.pinned_expanded {
            return None;
        }
        if self.blink_started_at.is_some() {
            return Some(Duration::from_millis(8));
        }
        if self.has_active_banner(now) {
            return self.banner_until.map(|d| d.saturating_duration_since(now).max(Duration::from_millis(16)));
        }
        Some(self.next_blink_at.saturating_duration_since(now).max(Duration::from_millis(16)))
    }

    pub fn needs_animation(&self, now: Instant) -> bool {
        let springs_moving = !self.width.is_settled()
            || !self.height.is_settled()
            || !self.top.is_settled()
            || !self.radius.is_settled()
            || !self.expand_t.is_settled()
            || !self.opacity.is_settled()
            || !self.gaze_x.is_settled()
            || !self.gaze_y.is_settled()
            || !self.bounce_offset.is_settled();

        let eq_animating =
            self.media_tracking_enabled && self.media.active && self.media.playing && !self.is_hidden();

        let blinking = self.blink_started_at.is_some() && !self.is_hidden();
        let high_prio = self.has_high_priority_alert(now) && !self.is_hidden();
        let ripple_running = self.ripple_phase > 0.0 && self.ripple_phase < 1.0 && !self.is_hidden();
        let orb_floating = !self.is_hidden() && !self.hovered && !self.pinned_expanded && self.expand_t.value < 0.05;
        let typing_anim = (self.typing_energy > 0.02
            || self.typing_pulse_ring < 1.0
            || !self.typing_squash.is_settled())
            && !self.is_hidden();

        springs_moving
            || eq_animating
            || blinking
            || high_prio
            || ripple_running
            || orb_floating
            || typing_anim
            || !self.eye_widen.is_settled()
    }
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_notification_switches_to_banner_and_dismisses() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        state.push_demo_notification(t0);
        assert_eq!(state.current_view(t0), IslandView::NotificationBanner);

        state.hovered = true;
        assert_eq!(state.current_view(t0), IslandView::ExpandedNotification);

        let removed = state.dismiss_selected_notification(t0);
        assert!(removed.is_some());
        assert_eq!(state.current_view(t0), IslandView::ExpandedStatus);
    }

    #[test]
    fn multiple_notifications_browse_and_clear() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        state.push_demo_notification(t0);
        state.push_demo_notification(t0);
        state.push_demo_notification(t0);
        assert_eq!(state.notifications.len(), 3);
        assert_eq!(state.selected_notif_index, 0);

        state.select_next_notification();
        assert_eq!(state.selected_notif_index, 1);
        state.select_next_notification();
        assert_eq!(state.selected_notif_index, 2);
        state.select_next_notification();
        assert_eq!(state.selected_notif_index, 2);
        state.select_prev_notification();
        assert_eq!(state.selected_notif_index, 1);

        state.clear_all_notifications(t0);
        assert!(state.notifications.is_empty());
        assert_eq!(state.selected_notif_index, 0);
    }

    #[test]
    fn banner_expires_back_to_media_compact() {
        let mut state = IslandState::new();
        state.media.active = true;
        state.media.playing = true;
        let t0 = Instant::now();
        state.push_demo_notification(t0);
        assert_eq!(state.current_view(t0), IslandView::NotificationBanner);

        let t_later = t0 + Duration::from_secs(6);
        state.step(0.016, t_later);
        assert_eq!(state.current_view(t_later), IslandView::MediaCompact);
    }

    #[test]
    fn truncate_handles_cjk_safely() {
        assert_eq!(truncate_chars("你好世界欢迎使用", 4), "你好世界…");
        assert_eq!(truncate_chars("hi", 10), "hi");
    }
}
