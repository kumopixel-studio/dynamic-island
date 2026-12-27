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
    pub time_label: String,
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
            selected_notif_index: 0,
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
            // Tuned spring constants for crisp, Apple-like fluid morphing without jitter.
            width: Spring::new(104.0, 320.0, 29.0),
            height: Spring::new(30.0, 320.0, 29.0),
            top: Spring::new(-44.0, 260.0, 26.0),
            radius: Spring::new(15.0, 320.0, 29.0),
            expand_t: Spring::new(0.0, 280.0, 28.0),
            opacity: Spring::new(0.0, 240.0, 26.0),
        }
    }

    pub fn push_notification(&mut self, item: NotificationItem, now: Instant) {
        if let Some(existing) = self.notifications.iter_mut().find(|n| n.id == item.id) {
            *existing = item;
            return;
        }
        self.notifications.insert(0, item);
        if self.notifications.len() > 30 {
            self.notifications.truncate(30);
        }
        self.selected_notif_index = 0;
        self.banner_until = Some(now + Duration::from_secs(5));
        self.sync_targets(now);
    }

    pub fn push_demo_notification(&mut self, now: Instant) {
        let id = self.next_demo_id;
        self.next_demo_id = self.next_demo_id.wrapping_add(1);
        let (time_label, _) = crate::system::local_time_strings();
        let (app_name, title, body) = match id % 3 {
            0 => (
                "灵动岛",
                "欢迎使用灵动岛",
                "悬停或点击即可展开，支持浏览多条消息与一键清空。",
            ),
            1 => (
                "微信",
                "Kumo 工作室",
                "新的版本已经准备就绪，可以点击「关闭」或翻页查看下一条。",
            ),
            _ => (
                "系统通知",
                "下载已完成",
                "dynamic-island.exe 已编译完成（约 260 KB）。",
            ),
        };
        self.push_notification(
            NotificationItem {
                id,
                app_name: app_name.to_string(),
                title: title.to_string(),
                body: body.to_string(),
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
                    (126.0, 34.0, 17.0, 0.0)
                } else {
                    (164.0, 34.0, 17.0, 0.0)
                }
            }
            IslandView::MediaCompact => (232.0, 36.0, 18.0, 0.0),
            IslandView::NotificationBanner => (348.0, 62.0, 22.0, 0.5),
            IslandView::ExpandedMedia => (388.0, 126.0, 28.0, 1.0),
            IslandView::ExpandedNotification => {
                if self.notifications.len() > 1 {
                    (388.0, 132.0, 26.0, 1.0)
                } else {
                    (388.0, 118.0, 26.0, 1.0)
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
