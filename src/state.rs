//! Shared runtime state and layout decisions for the Dynamic Island.

use std::time::{Duration, Instant};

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
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub is_demo: bool,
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
            Self::Checking => "Checking notification access...",
            Self::Active => "System notifications active",
            Self::NeedsPackageIdentity => "Notifications need Sparse Package",
            Self::PermissionDenied => "Enable in Settings > Notifications",
            Self::Unavailable => "Notification API unavailable",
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
    pub notif_status: NotificationAccessStatus,
    pub system: SystemSnapshot,

    pub hovered: bool,
    pub pinned_expanded: bool,
    pub prefer_notifications_tab: bool,
    pub auto_hide_fullscreen: bool,
    pub media_tracking_enabled: bool,

    pub banner_until: Option<Instant>,
    pub next_demo_id: u32,
    pub eq_phase: f32,

    pub width: Spring,
    pub height: Spring,
    pub top: Spring,
    pub radius: Spring,
    pub expand_t: Spring,
    pub opacity: Spring,
}

impl IslandState {
    pub fn new() -> Self {
        Self {
            media: MediaInfo::default(),
            notifications: Vec::new(),
            notif_status: NotificationAccessStatus::Checking,
            system: SystemSnapshot::default(),
            hovered: false,
            pinned_expanded: false,
            prefer_notifications_tab: false,
            auto_hide_fullscreen: true,
            media_tracking_enabled: true,
            banner_until: None,
            next_demo_id: 900_000,
            eq_phase: 0.0,
            // Slightly tighter initial width so startup feels like a subtle pop-in.
            width: Spring::new(92.0, 290.0, 24.0),
            height: Spring::new(26.0, 290.0, 24.0),
            top: Spring::new(-44.0, 260.0, 23.0),
            radius: Spring::new(13.0, 290.0, 24.0),
            expand_t: Spring::new(0.0, 260.0, 26.0),
            opacity: Spring::new(0.0, 220.0, 24.0),
        }
    }

    pub fn push_notification(&mut self, item: NotificationItem, now: Instant) {
        if let Some(existing) = self.notifications.iter_mut().find(|n| n.id == item.id) {
            *existing = item;
            return;
        }
        self.notifications.insert(0, item);
        if self.notifications.len() > 20 {
            self.notifications.truncate(20);
        }
        self.banner_until = Some(now + Duration::from_secs(5));
        self.sync_targets(now);
    }

    pub fn push_demo_notification(&mut self, now: Instant) {
        let id = self.next_demo_id;
        self.next_demo_id = self.next_demo_id.wrapping_add(1);
        self.push_notification(
            NotificationItem {
                id,
                app_name: "Dynamic Island".to_string(),
                title: "Welcome to Dynamic Island".to_string(),
                body: "Hover or click to expand. Press Dismiss to clear.".to_string(),
                is_demo: true,
            },
            now,
        );
    }

    pub fn dismiss_top_notification(&mut self, now: Instant) -> Option<NotificationItem> {
        if self.notifications.is_empty() {
            return None;
        }
        let removed = self.notifications.remove(0);
        if self.notifications.is_empty() {
            self.banner_until = None;
            self.prefer_notifications_tab = false;
        }
        self.sync_targets(now);
        Some(removed)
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
                    (126.0, 34.0, 17.0, 0.0)
                } else {
                    (164.0, 34.0, 17.0, 0.0)
                }
            }
            IslandView::MediaCompact => (232.0, 36.0, 18.0, 0.0),
            IslandView::NotificationBanner => (348.0, 62.0, 22.0, 0.5),
            IslandView::ExpandedMedia => (388.0, 126.0, 28.0, 1.0),
            IslandView::ExpandedNotification => (388.0, 118.0, 26.0, 1.0),
            IslandView::ExpandedStatus => (368.0, 112.0, 26.0, 1.0),
        };

        self.width.set_target(w);
        self.height.set_target(h);
        self.radius.set_target(r);
        self.expand_t.set_target(exp);
    }

    pub fn current_pill_rect(&self) -> Rect {
        let w = self.width.value.clamp(64.0, CANVAS_W - 12.0);
        let h = self.height.value.clamp(22.0, 150.0);
        let x = (CANVAS_W - w) * 0.5;
        let y = self.top.value;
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
                if self.media_tracking_enabled && self.media.active && btns.tab.contains(x, y) {
                    return HitAction::SwitchTab;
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

        if self.media_tracking_enabled && self.media.active && self.media.playing && !self.is_hidden() {
            self.eq_phase = (self.eq_phase + dt * 5.2) % std::f32::consts::TAU;
        }
    }

    pub fn needs_animation(&self, now: Instant) -> bool {
        let springs_moving = !self.width.is_settled()
            || !self.height.is_settled()
            || !self.top.is_settled()
            || !self.radius.is_settled()
            || !self.expand_t.is_settled()
            || !self.opacity.is_settled();

        let eq_animating =
            self.media_tracking_enabled && self.media.active && self.media.playing && !self.is_hidden();

        springs_moving || eq_animating || self.has_active_banner(now)
    }
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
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

        let removed = state.dismiss_top_notification(t0);
        assert!(removed.is_some());
        assert_eq!(state.current_view(t0), IslandView::ExpandedStatus);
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
        assert_eq!(truncate_chars("你好世界欢迎使用", 4), "你好世界...");
        assert_eq!(truncate_chars("hi", 10), "hi");
    }
}
