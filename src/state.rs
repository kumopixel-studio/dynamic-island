//! Shared runtime state and layout decisions for the Dynamic Island.

use std::time::{Duration, Instant};

use crate::apps::{AppKind, AppProfile, NotificationPriority};
#[cfg(test)]
use crate::apps::adapt_notification;
use crate::config::AccentTheme;
use crate::phone_sync::PhoneStatus;
use crate::spring::{
    CANVAS_W, ExpandedButtons, HitAction, Rect, Spring, TOP_MARGIN, banner_otp_button,
    expanded_buttons,
};
use crate::updater::UpdateState;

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
    pub dominant_rgb: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct NotificationItem {
    pub id: u32,
    pub app: AppProfile,
    pub title: String,
    pub body: String,
    pub tag: Option<String>,
    pub priority: NotificationPriority,
    pub otp_code: Option<String>,
    pub source_hwnd: Option<isize>,
    pub source_aumid: Option<String>,
    pub time_label: String,
    // Real app logo fetched from Windows AppInfo::DisplayInfo::GetLogo when available.
    pub app_logo: Option<RgbaImage>,
    pub logo_id: u64,
    pub is_demo: bool,
    pub is_flash_alert: bool,
    pub is_remote: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudKind {
    Volume { percent: u8, muted: bool },
    Power { charging: bool, battery_percent: Option<u8> },
    PairingCopied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotMood {
    Calm,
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
            Self::NeedsPackageIdentity => "便携模式（聊天闪烁与手机同步中）",
            Self::PermissionDenied => "请在 系统设置 → 通知 中开启权限",
            Self::Unavailable => "当前系统不支持通知监听接口",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandView {
    IdleCompact,
    MediaCompact,
    HudBanner,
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
    pub mic_active: bool,
    pub cam_active: bool,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            volume_percent: 50,
            muted: false,
            battery_percent: None,
            charging: false,
            fullscreen_active: false,
            mic_active: false,
            cam_active: false,
        }
    }
}

pub struct IslandState {
    pub media: MediaInfo,
    pub notifications: Vec<NotificationItem>,
    pub selected_notif_index: usize,
    pub notif_status: NotificationAccessStatus,
    pub has_bundled_msix: bool,
    pub update_state: UpdateState,
    pub system: SystemSnapshot,

    pub hovered: bool,
    pub pinned_expanded: bool,
    pub pin_collapse_at: Option<Instant>,
    pub prefer_notifications_tab: bool,
    pub auto_hide_fullscreen: bool,
    pub media_tracking_enabled: bool,
    pub quiet_mode: bool,
    pub accent: AccentTheme,
    pub phone_status: Option<PhoneStatus>,

    pub hud: Option<(HudKind, Instant)>,
    pub otp_copied_until: Option<Instant>,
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
            has_bundled_msix: crate::notifications::has_bundled_sparse_package(),
            update_state: UpdateState::Idle,
            system: SystemSnapshot::default(),
            hovered: false,
            pinned_expanded: false,
            pin_collapse_at: None,
            prefer_notifications_tab: false,
            auto_hide_fullscreen: true,
            media_tracking_enabled: true,
            quiet_mode: false,
            accent: AccentTheme::Glacier,
            phone_status: None,
            hud: None,
            otp_copied_until: None,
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

    /// Updates global cursor gaze tracking (eyes-only!) and sleepy idle state.
    pub fn update_user_interaction(
        &mut self,
        dx_screen: f32,
        dy_screen: f32,
        dist_screen: f32,
        idle_ms: u32,
    ) {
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

        let prev_mood = self.mood;
        self.mood = if idle_ms >= 30_000 {
            BotMood::Sleepy
        } else {
            BotMood::Calm
        };

        if prev_mood == BotMood::Sleepy && self.mood != BotMood::Sleepy {
            self.trigger_bounce(-80.0);
        }

        let widen_target = match self.mood {
            BotMood::Sleepy => 0.46,
            BotMood::Calm => 1.0,
        };
        self.eye_widen.set_target(widen_target);
    }

    pub fn push_notification(&mut self, item: NotificationItem, now: Instant) {
        // When a real Toast arrives for an app, seamlessly upgrade any synthetic taskbar-flash alert.
        if !item.is_flash_alert {
            self.notifications
                .retain(|n| !(n.is_flash_alert && n.app.kind == item.app.kind));
        }

        // If a notification with the same ID is updated (e.g. QQ/IM replacing a grouped toast),
        // promote it to the front and pop a fresh banner so updates are never silently dropped.
        if let Some(pos) = self.notifications.iter().position(|n| n.id == item.id) {
            self.notifications.remove(pos);
        }

        let suppress_banner =
            self.quiet_mode && item.priority != NotificationPriority::High && item.otp_code.is_none();
        let duration = if item.otp_code.is_some() {
            Duration::from_secs(10)
        } else {
            match item.priority {
                NotificationPriority::High => Duration::from_secs(6),
                NotificationPriority::Normal => Duration::from_millis(3200),
            }
        };
        self.notifications.insert(0, item);
        if self.notifications.len() > 30 {
            self.notifications.truncate(30);
        }
        self.selected_notif_index = 0;
        self.otp_copied_until = None;
        if !suppress_banner {
            self.banner_until = Some(now + duration);
        }
        // Trigger lively alert blink, playful vertical hop, and expanding sonar ripple.
        self.blink_started_at = Some(now);
        self.blink_double = false;
        self.ripple_phase = 0.0;
        self.trigger_bounce(120.0);
        self.sync_targets(now);
    }

    /// Auto-dismisses synthetic taskbar-flash alerts for an app once the user focuses its window.
    pub fn dismiss_flash_alerts_for_app(&mut self, kind: AppKind, now: Instant) -> bool {
        let before = self.notifications.len();
        self.notifications
            .retain(|n| !(n.is_flash_alert && n.app.kind == kind));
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
                otp_code: adapted.otp_code,
                source_hwnd: None,
                source_aumid: None,
                time_label,
                app_logo: None,
                logo_id: 0,
                is_demo: true,
                is_flash_alert: false,
                is_remote: false,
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
            .retain(|n| n.is_demo || n.is_flash_alert || n.is_remote || !ids.contains(&n.id));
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

    /// Pins the expanded card open with a short auto-collapse countdown so it never feels stuck.
    pub fn set_pinned_expanded(&mut self, pinned: bool, now: Instant) {
        self.pinned_expanded = pinned;
        self.pin_collapse_at = if pinned {
            Some(now + Duration::from_millis(2600))
        } else {
            None
        };
        self.sync_targets(now);
    }

    /// Shows a transient system HUD capsule (volume, mute, power) for `duration`.
    pub fn show_hud(&mut self, kind: HudKind, duration: Duration, now: Instant) {
        self.hud = Some((kind, now + duration));
        self.sync_targets(now);
    }

    pub fn active_phone_status(&self, now: Instant) -> Option<&PhoneStatus> {
        self.phone_status
            .as_ref()
            .filter(|s| now.saturating_duration_since(s.last_seen) < Duration::from_secs(20 * 60))
    }

    pub fn has_active_hud(&self, now: Instant) -> bool {
        matches!(self.hud, Some((_, deadline)) if now < deadline)
    }

    pub fn is_otp_copied(&self, now: Instant) -> bool {
        matches!(self.otp_copied_until, Some(deadline) if now < deadline)
    }

    pub fn mark_otp_copied(&mut self, now: Instant) {
        let short = now + Duration::from_millis(1100);
        self.otp_copied_until = Some(short);
        self.banner_until = Some(short);
        if self.pinned_expanded {
            self.pin_collapse_at = Some(short);
        }
        self.trigger_bounce(-55.0);
        self.sync_targets(now);
    }

    /// Snappily collapses any expanded card or active notification banner back to the idle orb.
    pub fn collapse_immediately(&mut self, now: Instant) -> bool {
        let was_open = self.hovered
            || self.pinned_expanded
            || self.banner_until.is_some()
            || self.hud.is_some();
        if !was_open {
            return false;
        }
        self.hovered = false;
        self.pinned_expanded = false;
        self.pin_collapse_at = None;
        self.banner_until = None;
        self.hud = None;
        self.sync_targets(now);
        true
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
            } else if self.has_active_hud(now) {
            IslandView::HudBanner
        } else if self.has_active_banner(now) && has_notif {
                IslandView::ExpandedNotification
            } else if has_media {
                IslandView::ExpandedMedia
            } else if has_notif {
                IslandView::ExpandedNotification
            } else {
                IslandView::ExpandedStatus
            }
        } else if self.has_active_hud(now) {
            IslandView::HudBanner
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
                // Always stay a pure sleek round Grok Bot orb (unread cue lives subtly inside the orb).
                (46.0, 46.0, 23.0, 0.0)
            }
            IslandView::MediaCompact => (232.0, 38.0, 19.0, 0.0),
            IslandView::HudBanner => (256.0, 42.0, 21.0, 0.25),
            // Ultra-slim streamlined Apple-style capsule banner (perfect semicircular ends).
            IslandView::NotificationBanner => {
                let has_otp = self
                    .selected_notification()
                    .and_then(|n| n.otp_code.as_ref())
                    .is_some();
                let w = if has_otp { 344.0 } else { 332.0 };
                (w, 50.0, 25.0, 0.45)
            }
            IslandView::ExpandedMedia => (384.0, 126.0, 28.0, 1.0),
            IslandView::ExpandedNotification => {
                let has_otp = self
                    .selected_notification()
                    .and_then(|n| n.otp_code.as_ref())
                    .is_some();
                if has_otp && self.notifications.len() > 1 {
                    (368.0, 146.0, 26.0, 1.0)
                } else if self.notifications.len() > 1 || has_otp {
                    (368.0, 126.0, 26.0, 1.0)
                } else {
                    (368.0, 112.0, 26.0, 1.0)
                }
            }
            IslandView::ExpandedStatus => (368.0, 132.0, 26.0, 1.0),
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
        let y = self.top.value + self.bounce_offset.value + float_y;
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
                if let Some(notif) = self.selected_notification() {
                    if notif.otp_code.is_some() && btns.otp_copy.contains(x, y) {
                        return HitAction::CopyOtp;
                    }
                    return HitAction::OpenNotificationApp;
                }
            }
            IslandView::ExpandedStatus => {
                if btns.status_footer.contains(x, y) {
                    if matches!(self.update_state, UpdateState::Available(_)) {
                        return HitAction::InstallUpdate;
                    }
                    if self.notif_status == NotificationAccessStatus::PermissionDenied
                        || (self.notif_status == NotificationAccessStatus::NeedsPackageIdentity
                            && self.has_bundled_msix)
                    {
                        return HitAction::OpenNotificationSettings;
                    }
                }
                if btns.status_volume.contains(x, y) {
                    return HitAction::ToggleMute;
                }
            }
            IslandView::NotificationBanner => {
                if let Some(notif) = self.selected_notification() {
                    if notif.otp_code.is_some() && banner_otp_button(pill).contains(x, y) {
                        return HitAction::CopyOtp;
                    }
                    return HitAction::OpenNotificationApp;
                }
            }
            IslandView::HudBanner => {}
            _ => {}
        }

        HitAction::PillBody
    }

    pub fn step(&mut self, dt: f32, now: Instant) {
        if let Some((_, deadline)) = self.hud {
            if now >= deadline {
                self.hud = None;
            }
        }
        if let Some(deadline) = self.otp_copied_until {
            if now >= deadline {
                self.otp_copied_until = None;
            }
        }
        if let Some(deadline) = self.banner_until {
            if now >= deadline {
                self.banner_until = None;
            }
        }
        if self.pinned_expanded {
            if self.hovered {
                // Keep card open while the cursor is inside; retract briskly after cursor leaves.
                self.pin_collapse_at = Some(now + Duration::from_millis(1600));
            } else if matches!(self.pin_collapse_at, Some(deadline) if now >= deadline) {
                self.pinned_expanded = false;
                self.pin_collapse_at = None;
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
        if self.is_hidden() {
            return None;
        }
        if self.pinned_expanded && !self.hovered {
            if let Some(deadline) = self.pin_collapse_at {
                return Some(deadline.saturating_duration_since(now).max(Duration::from_millis(16)));
            }
        }
        if self.hovered || self.pinned_expanded {
            return None;
        }
        if self.blink_started_at.is_some() {
            return Some(Duration::from_millis(8));
        }
        if self.has_active_hud(now) {
            return self
                .hud
                .map(|(_, d)| d.saturating_duration_since(now).max(Duration::from_millis(16)));
        }
        if self.has_active_banner(now) {
            return self
                .banner_until
                .map(|d| d.saturating_duration_since(now).max(Duration::from_millis(16)));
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

        springs_moving
            || eq_animating
            || blinking
            || high_prio
            || ripple_running
            || orb_floating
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
    fn pinned_expanded_auto_collapses_after_mouse_leaves() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        state.set_pinned_expanded(true, t0);
        assert_eq!(state.current_view(t0), IslandView::ExpandedStatus);

        // Hovering keeps it open.
        state.hovered = true;
        let t_hover = t0 + Duration::from_secs(2);
        state.step(0.016, t_hover);
        assert!(state.pinned_expanded);

        // Leaving triggers crisp auto-collapse after 1.6s.
        state.hovered = false;
        let t_after = t_hover + Duration::from_millis(1700);
        state.step(0.016, t_after);
        assert!(!state.pinned_expanded);
        assert_eq!(state.current_view(t_after), IslandView::IdleCompact);
    }

    #[test]
    fn collapse_immediately_closes_expanded_and_banner() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        state.push_demo_notification(t0);
        state.pinned_expanded = true;
        state.hovered = true;
        assert!(state.collapse_immediately(t0));
        assert!(!state.pinned_expanded);
        assert!(!state.hovered);
        assert!(state.banner_until.is_none());
        assert_eq!(state.current_view(t0), IslandView::IdleCompact);
        assert!(!state.collapse_immediately(t0));
    }

    #[test]
    fn same_id_update_retriggers_banner_and_real_toast_replaces_flash_alert() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        let qq_flash = crate::apps::adapt_flash_notification(
            crate::apps::identify_app("QQ", "QQ"),
            "QQ",
        );
        state.push_notification(
            NotificationItem {
                id: 0xF000_0001,
                app: qq_flash.app,
                title: qq_flash.title,
                body: qq_flash.body,
                tag: qq_flash.tag,
                priority: qq_flash.priority,
                otp_code: None,
                source_hwnd: Some(0x1234),
                source_aumid: None,
                time_label: "02:00".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: true,
                is_remote: false,
            },
            t0,
        );
        assert_eq!(state.notifications.len(), 1);
        assert!(state.notifications[0].is_flash_alert);

        // Real QQ toast seamlessly upgrades the flash placeholder without duplicating.
        let t1 = t0 + Duration::from_millis(400);
        let qq_real = adapt_notification("QQ", "QQ", "老张", "在吗？");
        state.push_notification(
            NotificationItem {
                id: 42,
                app: qq_real.app.clone(),
                title: qq_real.title,
                body: qq_real.body,
                tag: qq_real.tag,
                priority: qq_real.priority,
                otp_code: None,
                source_hwnd: None,
                source_aumid: None,
                time_label: "02:00".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: false,
                is_remote: false,
            },
            t1,
        );
        assert_eq!(state.notifications.len(), 1);
        assert_eq!(state.notifications[0].id, 42);
        assert!(!state.notifications[0].is_flash_alert);

        // Banner expires, then QQ updates the SAME notification id with new text -> re-pops banner!
        let t2 = t1 + Duration::from_secs(5);
        state.step(0.016, t2);
        assert!(!state.has_active_banner(t2));
        state.push_notification(
            NotificationItem {
                id: 42,
                app: qq_real.app,
                title: "老张".to_string(),
                body: "[2条] 晚点开黑！".to_string(),
                tag: Some("2条".to_string()),
                priority: NotificationPriority::Normal,
                otp_code: None,
                source_hwnd: None,
                source_aumid: None,
                time_label: "02:01".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: false,
                is_remote: false,
            },
            t2,
        );
        assert_eq!(state.notifications.len(), 1);
        assert!(state.has_active_banner(t2));
        assert_eq!(state.notifications[0].body, "[2条] 晚点开黑！");
    }

    #[test]
    fn dismiss_flash_alerts_clears_only_matching_app_flash() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        let qq_flash = crate::apps::adapt_flash_notification(
            crate::apps::identify_app("QQ", "QQ"),
            "QQ",
        );
        state.push_notification(
            NotificationItem {
                id: 0xF000_0001,
                app: qq_flash.app,
                title: qq_flash.title,
                body: qq_flash.body,
                tag: qq_flash.tag,
                priority: qq_flash.priority,
                otp_code: None,
                source_hwnd: Some(0x5678),
                source_aumid: None,
                time_label: "02:00".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: true,
                is_remote: false,
            },
            t0,
        );
        assert!(!state.dismiss_flash_alerts_for_app(AppKind::WeChat, t0));
        assert_eq!(state.notifications.len(), 1);
        assert!(state.dismiss_flash_alerts_for_app(AppKind::QQ, t0));
        assert!(state.notifications.is_empty());
    }

    #[test]
    fn hud_expires_quiet_mode_and_otp_hit_tests_work() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        state.show_hud(
            HudKind::Volume {
                percent: 72,
                muted: false,
            },
            Duration::from_millis(1200),
            t0,
        );
        assert_eq!(state.current_view(t0), IslandView::HudBanner);
        let t1 = t0 + Duration::from_millis(1300);
        state.step(0.016, t1);
        assert_eq!(state.current_view(t1), IslandView::IdleCompact);

        // Quiet mode suppresses normal banners but lets OTP pop through.
        state.quiet_mode = true;
        let normal = adapt_notification("微信", "WeChat", "群聊", "晚安");
        state.push_notification(
            NotificationItem {
                id: 10,
                app: normal.app,
                title: normal.title,
                body: normal.body,
                tag: normal.tag,
                priority: normal.priority,
                otp_code: normal.otp_code,
                source_hwnd: None,
                source_aumid: None,
                time_label: "02:10".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: false,
                is_remote: false,
            },
            t1,
        );
        assert!(!state.has_active_banner(t1));

        let otp = adapt_notification(
            "手机连接",
            "Microsoft.YourPhone_8wekyb3d8bbwe!App",
            "短信",
            "验证码 482913",
        );
        state.push_notification(
            NotificationItem {
                id: 11,
                app: otp.app,
                title: otp.title,
                body: otp.body,
                tag: otp.tag,
                priority: otp.priority,
                otp_code: otp.otp_code,
                source_hwnd: None,
                source_aumid: None,
                time_label: "02:11".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: false,
                is_remote: false,
            },
            t1,
        );
        assert_eq!(state.current_view(t1), IslandView::NotificationBanner);
        for _ in 0..80 {
            state.step(0.01, t1);
        }
        let pill = state.current_pill_rect();
        let copy_btn = banner_otp_button(pill);
        assert_eq!(
            state.hit_test(
                (copy_btn.left + copy_btn.right) * 0.5,
                (copy_btn.top + copy_btn.bottom) * 0.5,
                t1,
            ),
            HitAction::CopyOtp
        );

        state.hovered = true;
        state.sync_targets(t1);
        for _ in 0..80 {
            state.step(0.01, t1);
        }
        let exp_pill = state.current_pill_rect();
        let btns = expanded_buttons(exp_pill);
        assert_eq!(
            state.hit_test(
                (btns.otp_copy.left + btns.otp_copy.right) * 0.5,
                (btns.otp_copy.top + btns.otp_copy.bottom) * 0.5,
                t1,
            ),
            HitAction::CopyOtp
        );
        assert_eq!(
            state.hit_test(exp_pill.left + 40.0, exp_pill.top + 60.0, t1),
            HitAction::OpenNotificationApp
        );
    }

    #[test]
    fn notification_click_opens_app_from_banner_and_expanded_header() {
        let mut state = IslandState::new();
        let t0 = Instant::now();
        let msg = adapt_notification("QQ", "QQ", "老张", "今晚开黑吗？");
        state.push_notification(
            NotificationItem {
                id: 77,
                app: msg.app,
                title: msg.title,
                body: msg.body,
                tag: msg.tag,
                priority: msg.priority,
                otp_code: None,
                source_hwnd: None,
                source_aumid: Some("QQ".to_string()),
                time_label: "14:40".to_string(),
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: false,
                is_remote: false,
            },
            t0,
        );
        for _ in 0..80 {
            state.step(0.01, t0);
        }
        let banner = state.current_pill_rect();
        assert_eq!(state.current_view(t0), IslandView::NotificationBanner);
        assert_eq!(
            state.hit_test((banner.left + banner.right) * 0.5, (banner.top + banner.bottom) * 0.5, t0),
            HitAction::OpenNotificationApp
        );

        state.hovered = true;
        state.sync_targets(t0);
        for _ in 0..80 {
            state.step(0.01, t0);
        }
        let exp = state.current_pill_rect();
        let btns = expanded_buttons(exp);
        assert_eq!(state.current_view(t0), IslandView::ExpandedNotification);
        assert_eq!(
            state.hit_test(exp.left + 60.0, exp.top + 18.0, t0),
            HitAction::OpenNotificationApp
        );
        assert_eq!(
            state.hit_test(
                (btns.dismiss.left + btns.dismiss.right) * 0.5,
                (btns.dismiss.top + btns.dismiss.bottom) * 0.5,
                t0,
            ),
            HitAction::DismissNotification
        );
    }

    #[test]
    fn truncate_handles_cjk_safely() {
        assert_eq!(truncate_chars("你好世界欢迎使用", 4), "你好世界…");
        assert_eq!(truncate_chars("hi", 10), "hi");
    }
}
