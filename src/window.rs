//! Win32 frameless topmost composition window with VSync-paced frame scheduling,
//! dynamic click-through hit-testing, hover debounce, and Chinese tray menu.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    ScreenToClient, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, INFINITE, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, BringWindowToTop, CW_USEDEFAULT, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DeregisterShellHookWindow, DestroyMenu, DestroyWindow,
    DispatchMessageW, EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA,
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, HCURSOR, HSHELL_WINDOWACTIVATED, HTCLIENT,
    HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDI_APPLICATION, IsIconic,
    IsWindow, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW, MF_CHECKED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
    PBT_APMPOWERSTATUSCHANGE, PM_REMOVE, PeekMessageW, PostQuitMessage, QS_ALLINPUT,
    RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SwitchToThisWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_POWERBROADCAST, WM_QUIT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, Result, w};

use crate::apps::{
    AppKind, adapt_flash_notification, app_process_names, extract_exe_from_aumid,
    identify_im_process,
};
use crate::config::{AccentTheme, AppConfig, MonitorMode, generate_pairing_token};
use crate::media::{MediaCommand, MediaEvent, MediaWorker, spawn_media_worker};
use crate::notifications::{
    NotifCommand, NotifEvent, NotificationWorker, launch_sparse_repair, spawn_notification_worker,
};
use crate::phone_sync::{PhoneSyncEvent, PhoneSyncWorker, spawn_phone_sync_worker};
use crate::renderer::Renderer;
use crate::spring::{CANVAS_H, CANVAS_W, HitAction};
use crate::state::{HudKind, IslandState, IslandView, NotificationItem};
use crate::system::{
    adjust_master_volume, copy_text_to_clipboard, is_autostart_enabled, local_time_strings,
    query_battery, query_master_volume, query_system_snapshot, set_autostart_enabled,
    toggle_master_mute, trim_idle_working_set,
};
use crate::updater::{
    CURRENT_VERSION, UpdateCommand, UpdateEvent, UpdateState, UpdaterWorker, spawn_updater_worker,
};

const TIMER_SYSTEM_ID: usize = 2;
const TIMER_AUDIO_ID: usize = 3;
const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_MEDIA_UPDATE: u32 = WM_APP + 2;
const WM_NOTIF_UPDATE: u32 = WM_APP + 3;
const WM_APP_UPDATE: u32 = WM_APP + 4;
const WM_PHONE_UPDATE: u32 = WM_APP + 5;

const MENU_TOGGLE_EXPAND: usize = 1001;
const MENU_CLEAR_NOTIFS: usize = 1002;
const MENU_OPEN_NOTIF_SETTINGS: usize = 1003;
const MENU_OPEN_FOCUS_SETTINGS: usize = 1004;
const MENU_RETRY_NOTIF_ACCESS: usize = 1005;
const MENU_AUTO_HIDE_FS: usize = 1006;
const MENU_MEDIA_TRACK: usize = 1007;
const MENU_CHECK_UPDATE: usize = 1008;
const MENU_FOLLOW_CURSOR: usize = 1009;
const MENU_QUIET_MODE: usize = 1010;
const MENU_AUTOSTART: usize = 1011;
const MENU_PHONE_SYNC_TOGGLE: usize = 1012;
const MENU_PHONE_COPY_PAIRING: usize = 1013;
const MENU_PHONE_RESET_TOKEN: usize = 1014;
const MENU_REPAIR_SPARSE: usize = 1015;
const MENU_ACCENT_BASE: usize = 1100;
const MENU_EXIT: usize = 1099;

const HOVER_ENTER_DWELL: Duration = Duration::from_millis(140);
const HOVER_LEAVE_DEBOUNCE: Duration = Duration::from_millis(110);
const HSHELL_FLASH_CODE: u32 = 0x8006; // HSHELL_REDRAW | HSHELL_HIGHBIT
const HSHELL_RUDEAPPACTIVATED_CODE: u32 = 0x8004; // HSHELL_WINDOWACTIVATED | HSHELL_HIGHBIT
const FLASH_NOTIF_ID_START: u32 = 0xF000_0001;

struct AppData {
    hwnd: HWND,
    hit_hwnd: HWND,
    cursor_arrow: HCURSOR,
    cursor_hand: HCURSOR,
    last_hit_rgn: Option<(i32, i32, i32, i32, i32)>,
    dpi: f32,
    config: AppConfig,
    last_monitor_rect: (i32, i32, i32, i32),
    startup_at: Instant,
    last_mem_trim: Instant,
    state: IslandState,
    renderer: Renderer,
    media: MediaWorker,
    notifs: NotificationWorker,
    phone_sync: PhoneSyncWorker,
    updater: UpdaterWorker,
    wm_shellhook: u32,
    shell_hook_registered: bool,
    next_flash_id: u32,
    recent_toast_by_app: HashMap<AppKind, Instant>,
    recent_flash_by_key: HashMap<(AppKind, isize), (Instant, String)>,
    last_frame: Instant,
    needs_render: bool,
    tracking_leave: bool,
    hover_enter_deadline: Option<Instant>,
    hover_leave_deadline: Option<Instant>,
    prev_mouse_down: bool,
    was_open: bool,
    quitting: bool,
}

impl AppData {
    fn check_outside_click_collapse(&mut self, now: Instant) {
        let open = self.state.hovered
            || self.state.pinned_expanded
            || self.state.has_active_banner(now);

        let (l_state, r_state) = unsafe {
            (
                GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16,
                GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16,
            )
        };
        let down = (l_state & 0x8000) != 0 || (r_state & 0x8000) != 0;
        let pressed_since_last = (l_state & 0x0001) != 0 || (r_state & 0x0001) != 0;

        if !open {
            self.was_open = false;
            self.prev_mouse_down = down;
            return;
        }
        // On the very first tick after opening, consume any stale click bit from the click that opened us.
        if !self.was_open {
            self.was_open = true;
            self.prev_mouse_down = down;
            return;
        }

        let clicked = (down && !self.prev_mouse_down) || pressed_since_last;
        self.prev_mouse_down = down;

        if !clicked {
            return;
        }

        let mut cur = POINT::default();
        if unsafe { GetCursorPos(&mut cur) }.is_err() {
            return;
        }
        let (dx, dy) = self.screen_to_dip(cur);
        if self.state.hit_test(dx, dy, now) == HitAction::None {
            self.hover_enter_deadline = None;
            self.hover_leave_deadline = None;
            self.tracking_leave = false;
            self.was_open = false;
            if self.state.collapse_immediately(now) {
                self.needs_render = true;
            }
        }
    }
    fn sample_global_interaction(&mut self) {
        let mut cur = POINT::default();
        if unsafe { GetCursorPos(&mut cur) }.is_err() {
            return;
        }
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let idle_ms = if unsafe { GetLastInputInfo(&mut lii) }.as_bool() {
            unsafe { GetTickCount() }.wrapping_sub(lii.dwTime)
        } else {
            0
        };

        // Convert orb center to global screen coordinates.
        let pill = self.state.current_pill_rect();
        let scale = self.dpi / 96.0;
        let mut orb_center = POINT {
            x: (((pill.left + pill.right) * 0.5) * scale).round() as i32,
            y: (((pill.top + pill.bottom) * 0.5) * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut orb_center);
        }

        let dx = (cur.x - orb_center.x) as f32;
        let dy = (cur.y - orb_center.y) as f32;
        let dist = (dx * dx + dy * dy).sqrt();
        self.state
            .update_user_interaction(dx, dy, dist, idle_ms);
    }
    fn mark_dirty(&mut self, now: Instant) {
        self.state.sync_targets(now);
        self.needs_render = true;
    }

    fn position_top_center(&mut self, force: bool) {
        unsafe {
            let monitor = match self.config.monitor_mode {
                MonitorMode::Primary => {
                    MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
                }
                MonitorMode::FollowCursor => {
                    let mut cur = POINT::default();
                    let _ = GetCursorPos(&mut cur);
                    MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST)
                }
            };
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let rc = info.rcMonitor;
            let key = (rc.left, rc.top, rc.right, rc.bottom);
            if !force && key == self.last_monitor_rect {
                return;
            }
            self.last_monitor_rect = key;

            let scale = self.dpi / 96.0;
            let px_w = (CANVAS_W * scale).round() as i32;
            let px_h = (CANVAS_H * scale).round() as i32;
            let x = rc.left + (rc.right - rc.left - px_w) / 2;
            let y = rc.top;
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                px_w,
                px_h,
                SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                self.hit_hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                px_w,
                px_h,
                SWP_NOACTIVATE,
            );
            let placed_dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            if (placed_dpi - self.dpi).abs() >= 0.5 {
                self.dpi = placed_dpi;
                let _ = self.renderer.resize_for_dpi(placed_dpi);
                let scale2 = self.dpi / 96.0;
                let px_w2 = (CANVAS_W * scale2).round() as i32;
                let px_h2 = (CANVAS_H * scale2).round() as i32;
                let x2 = rc.left + (rc.right - rc.left - px_w2) / 2;
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    x2,
                    y,
                    px_w2,
                    px_h2,
                    SWP_NOACTIVATE,
                );
                let _ = SetWindowPos(
                    self.hit_hwnd,
                    Some(HWND_TOPMOST),
                    x2,
                    y,
                    px_w2,
                    px_h2,
                    SWP_NOACTIVATE,
                );
            }
            self.last_hit_rgn = None;
            self.sync_hit_region(Instant::now());
        }
    }

    /// Synchronizes the invisible shaped input window's Win32 region to the exact
    /// rounded pill geometry so clicks outside the pill pass straight through to
    /// other processes (e.g. browser tabs & address bar).
    fn sync_hit_region(&mut self, _now: Instant) {
        if self.hit_hwnd.0.is_null() {
            return;
        }
        let target = if self.state.is_hidden() || self.state.opacity.value < 0.08 {
            (0, 0, 0, 0, 0)
        } else {
            let stable_idle_orb = !self.state.hovered
                && !self.state.pinned_expanded
                && self.state.expand_t.value < 0.05
                && self.state.width.is_settled()
                && self.state.height.is_settled()
                && self.state.top.is_settled()
                && self.state.bounce_offset.is_settled();
            let scale = self.dpi / 96.0;
            let (left, top, right, bottom, rad_dip) = if stable_idle_orb {
                let w = self.state.width.value.clamp(24.0, CANVAS_W - 12.0);
                let h = self.state.height.value.clamp(24.0, 154.0);
                let x = (CANVAS_W - w) * 0.5;
                // Cover the ±1.4 DIP breathing float with a static region to avoid SetWindowRgn churn.
                let y_top = self.state.top.value - 2.0;
                let y_bot = self.state.top.value + h + 2.0;
                let r = self.state.radius.value.min(w * 0.5).min(h * 0.5);
                (x, y_top, x + w, y_bot, r)
            } else {
                let pill = self.state.current_pill_rect();
                let r = self
                    .state
                    .radius
                    .value
                    .min(pill.width() * 0.5)
                    .min(pill.height() * 0.5);
                (pill.left, pill.top, pill.right, pill.bottom, r)
            };
            let l = (left * scale).floor() as i32;
            let t = (top * scale).floor() as i32;
            let r = (right * scale).ceil() as i32;
            let b = (bottom * scale).ceil() as i32;
            let rad = (rad_dip * scale).round() as i32;
            (l, t, r, b, (rad * 2).max(0))
        };

        if self.last_hit_rgn == Some(target) {
            return;
        }
        self.last_hit_rgn = Some(target);

        unsafe {
            let rgn = if target.2 <= target.0 || target.3 <= target.1 {
                CreateRectRgn(0, 0, 0, 0)
            } else {
                // CreateRoundRectRgn right/bottom edges are exclusive; +1 matches full pixel bounds.
                CreateRoundRectRgn(target.0, target.1, target.2 + 1, target.3 + 1, target.4, target.4)
            };
            if !rgn.0.is_null() && SetWindowRgn(self.hit_hwnd, Some(rgn), false) == 0 {
                let _ = DeleteObject(rgn.into());
            }
        }
    }

    fn client_px_to_dip(&self, x_px: i32, y_px: i32) -> (f32, f32) {
        let inv = 96.0 / self.dpi;
        (x_px as f32 * inv, y_px as f32 * inv)
    }

    fn screen_to_dip(&self, mut pt: POINT) -> (f32, f32) {
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut pt);
        }
        self.client_px_to_dip(pt.x, pt.y)
    }

    fn handle_click(&mut self, action: HitAction, now: Instant) {
        match action {
            HitAction::PrevTrack => {
                let _ = self.media.tx_cmd.send(MediaCommand::Previous);
            }
            HitAction::PlayPause => {
                let _ = self.media.tx_cmd.send(MediaCommand::TogglePlayPause);
            }
            HitAction::NextTrack => {
                let _ = self.media.tx_cmd.send(MediaCommand::Next);
            }
            HitAction::DismissNotification => {
                if let Some(removed) = self.state.dismiss_selected_notification(now)
                    && !removed.is_demo
                    && !removed.is_flash_alert
                    && !removed.is_remote
                {
                    let _ = self.notifs.tx_cmd.send(NotifCommand::Dismiss(removed.id));
                }
            }
            HitAction::ClearAllNotifications => {
                self.state.clear_all_notifications(now);
                let _ = self.notifs.tx_cmd.send(NotifCommand::ClearAll);
            }
            HitAction::PrevNotification => {
                self.state.select_prev_notification();
            }
            HitAction::NextNotification => {
                self.state.select_next_notification();
            }
            HitAction::CopyOtp => {
                if let Some(code) = self
                    .state
                    .selected_notification()
                    .and_then(|n| n.otp_code.clone())
                    && copy_text_to_clipboard(&code)
                {
                    self.state.mark_otp_copied(now);
                }
            }
            HitAction::OpenNotificationApp => {
                if let Some(notif) = self.state.selected_notification().cloned() {
                    if let Some(removed) = self.state.dismiss_selected_notification(now)
                        && !removed.is_demo
                        && !removed.is_flash_alert
                        && !removed.is_remote
                    {
                        let _ = self.notifs.tx_cmd.send(NotifCommand::Dismiss(removed.id));
                    }
                    self.state.collapse_immediately(now);

                    if !notif.is_remote {
                        let direct = notif
                            .source_hwnd
                            .map(|h| HWND(h as _))
                            .filter(|h| is_usable_target_window(*h));
                        let target = direct.or_else(|| {
                            find_window_for_app(
                                notif.app.kind,
                                &notif.app.display_name,
                                &notif.title,
                                notif.source_aumid.as_deref(),
                            )
                        });
                        if let Some(hwnd) = target {
                            bring_window_to_front(hwnd);
                        } else if let Some(aumid) = notif.source_aumid.as_deref() {
                            activate_app_by_aumid(aumid);
                        }
                    }
                }
            }
            HitAction::ToggleMute => {
                if let Some((vol, muted)) = toggle_master_mute() {
                    self.state.system.volume_percent = vol;
                    self.state.system.muted = muted;
                }
            }
            HitAction::OpenNotificationSettings => {
                if self.state.notif_status == crate::state::NotificationAccessStatus::NeedsPackageIdentity
                    && self.state.has_bundled_msix
                {
                    let _ = launch_sparse_repair();
                } else {
                    open_windows_uri(self.hwnd, w!("ms-settings:notifications"));
                }
            }
            HitAction::InstallUpdate => {
                if let UpdateState::Available(info) = self.state.update_state.clone() {
                    let _ = self
                        .updater
                        .tx_cmd
                        .send(UpdateCommand::DownloadAndInstall(info));
                }
            }
            HitAction::SwitchTab => {
                self.state.prefer_notifications_tab = !self.state.prefer_notifications_tab;
            }
            HitAction::PillBody => {
                let next = !self.state.pinned_expanded;
                self.state.set_pinned_expanded(next, now);
            }
            HitAction::None => {}
        }
        self.mark_dirty(now);
    }

    fn drain_media_events(&mut self) {
        let mut changed = false;
        while let Ok(MediaEvent::Updated(info)) = self.media.rx_event.try_recv() {
            self.state.media = info;
            changed = true;
        }
        if changed {
            self.mark_dirty(Instant::now());
        }
    }

    fn drain_notif_events(&mut self) {
        let mut changed = false;
        let now = Instant::now();
        while let Ok(ev) = self.notifs.rx_event.try_recv() {
            match ev {
                NotifEvent::Status(status) => self.state.notif_status = status,
                NotifEvent::Added(item) => {
                    self.recent_toast_by_app.insert(item.app.kind, now);
                    self.state.push_notification(item, now);
                }
                NotifEvent::RemovedIds(ids) => {
                    self.state.remove_notifications_by_ids(&ids, now);
                }
            }
            changed = true;
        }
        if changed {
            self.mark_dirty(now);
        }
    }

    fn handle_shell_flash(&mut self, target_hwnd: HWND) {
        if target_hwnd.0.is_null() || target_hwnd == self.hwnd {
            return;
        }
        if unsafe { GetForegroundWindow() } == target_hwnd {
            return;
        }
        let Some(exe_name) = process_exe_name_for_hwnd(target_hwnd) else {
            return;
        };
        let Some(app) = identify_im_process(&exe_name) else {
            return;
        };

        let now = Instant::now();
        // Suppress flash fallback when a real Windows Toast already arrived for this app.
        if let Some(last_toast) = self.recent_toast_by_app.get(&app.kind)
            && now.saturating_duration_since(*last_toast) < Duration::from_secs(4)
        {
            return;
        }

        let title = window_title_for_hwnd(target_hwnd);
        let key = (app.kind, target_hwnd.0 as isize);
        if let Some((last_flash, prev_title)) = self.recent_flash_by_key.get(&key) {
            let elapsed = now.saturating_duration_since(*last_flash);
            if elapsed < Duration::from_millis(1500)
                || (*prev_title == title && elapsed < Duration::from_secs(8))
            {
                return;
            }
        }
        self.recent_flash_by_key.insert(key, (now, title.clone()));

        let adapted = adapt_flash_notification(app, &title);
        let (time_label, _) = local_time_strings();
        let id = self.next_flash_id;
        self.next_flash_id = if self.next_flash_id >= 0xFFFF_FFFE {
            FLASH_NOTIF_ID_START
        } else {
            self.next_flash_id + 1
        };

        self.state.push_notification(
            NotificationItem {
                id,
                app: adapted.app,
                title: adapted.title,
                body: adapted.body,
                tag: adapted.tag,
                priority: adapted.priority,
                otp_code: adapted.otp_code,
                source_hwnd: Some(target_hwnd.0 as isize),
                source_aumid: None,
                time_label,
                app_logo: None,
                logo_id: 0,
                is_demo: false,
                is_flash_alert: true,
                is_remote: false,
            },
            now,
        );
        self.mark_dirty(now);
    }

    fn handle_shell_window_activated(&mut self, target_hwnd: HWND) {
        if target_hwnd.0.is_null() || target_hwnd == self.hwnd {
            return;
        }
        let Some(exe_name) = process_exe_name_for_hwnd(target_hwnd) else {
            return;
        };
        let Some(app) = identify_im_process(&exe_name) else {
            return;
        };

        self.recent_flash_by_key
            .retain(|(kind, _), _| *kind != app.kind);
        let now = Instant::now();
        if self.state.dismiss_flash_alerts_for_app(app.kind, now) {
            self.mark_dirty(now);
        }
    }

    fn drain_phone_events(&mut self) {
        let mut changed = false;
        let now = Instant::now();
        while let Ok(ev) = self.phone_sync.rx_event.try_recv() {
            match ev {
                PhoneSyncEvent::Notification(item) => {
                    self.state.push_notification(item, now);
                }
                PhoneSyncEvent::Status(status) => {
                    self.state.phone_status = Some(status);
                }
            }
            changed = true;
        }
        if changed {
            self.mark_dirty(now);
        }
    }

    fn drain_updater_events(&mut self) {
        let mut changed = false;
        let now = Instant::now();
        while let Ok(ev) = self.updater.rx_event.try_recv() {
            match ev {
                UpdateEvent::StateChanged(new_state) => {
                    self.state.update_state = new_state;
                    changed = true;
                }
                UpdateEvent::ReadyToRestart => unsafe {
                    let _ = DestroyWindow(self.hwnd);
                    return;
                },
            }
        }
        if changed {
            self.mark_dirty(now);
        }
    }

    fn show_tray_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let expand_label = if self.state.pinned_expanded {
                w!("收起灵动岛")
            } else {
                w!("展开灵动岛")
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_EXPAND, expand_label);
            let _ = AppendMenuW(menu, MF_STRING, MENU_CLEAR_NOTIFS, w!("清空所有通知"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            if self.state.notif_status == crate::state::NotificationAccessStatus::NeedsPackageIdentity
                && self.state.has_bundled_msix
            {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    MENU_REPAIR_SPARSE,
                    w!("一键启用系统通知监听"),
                );
            }
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MENU_OPEN_NOTIF_SETTINGS,
                w!("打开系统通知设置"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MENU_OPEN_FOCUS_SETTINGS,
                w!("打开勿扰 / 专注模式设置"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MENU_RETRY_NOTIF_ACCESS,
                w!("重新检测通知权限"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            let fs_flags = if self.state.auto_hide_fullscreen {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, fs_flags, MENU_AUTO_HIDE_FS, w!("全屏时自动隐藏"));

            let media_flags = if self.state.media_tracking_enabled {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, media_flags, MENU_MEDIA_TRACK, w!("追踪媒体播放"));

            let follow_flags = if self.config.monitor_mode == MonitorMode::FollowCursor {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, follow_flags, MENU_FOLLOW_CURSOR, w!("跟随鼠标所在屏幕"));

            let quiet_flags = if self.state.quiet_mode {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, quiet_flags, MENU_QUIET_MODE, w!("静默模式（仅亮光点）"));

            let autostart_on = is_autostart_enabled();
            let autostart_flags = if autostart_on {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, autostart_flags, MENU_AUTOSTART, w!("开机自动启动"));

            if let Ok(phone_menu) = CreatePopupMenu() {
                let sync_flags = if self.config.phone_sync_enabled {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                };
                let _ = AppendMenuW(
                    phone_menu,
                    sync_flags,
                    MENU_PHONE_SYNC_TOGGLE,
                    w!("启用局域网手机同步"),
                );
                let pair_label = HSTRING::from(format!(
                    "复制配对信息（配对码: {}）",
                    self.config.phone_sync_token
                ));
                let _ = AppendMenuW(
                    phone_menu,
                    MF_STRING,
                    MENU_PHONE_COPY_PAIRING,
                    &pair_label,
                );
                let _ = AppendMenuW(
                    phone_menu,
                    MF_STRING,
                    MENU_PHONE_RESET_TOKEN,
                    w!("重置 6 位配对码"),
                );
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    phone_menu.0 as usize,
                    w!("手机同步 (Android)"),
                );
            }

            if let Ok(theme_menu) = CreatePopupMenu() {
                for (idx, theme) in AccentTheme::ALL.iter().enumerate() {
                    let flags = if self.state.accent == *theme {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING | MF_UNCHECKED
                    };
                    let label = HSTRING::from(theme.label());
                    let _ = AppendMenuW(theme_menu, flags, MENU_ACCENT_BASE + idx, &label);
                }
                let _ = AppendMenuW(
                    menu,
                    MF_POPUP,
                    theme_menu.0 as usize,
                    w!("强调色主题"),
                );
            }

            let update_label = match &self.state.update_state {
                UpdateState::Available(info) => format!("立即更新到 {}", info.version),
                UpdateState::Downloading(ver) => format!("正在下载更新 {ver}…"),
                UpdateState::Checking => "正在检查更新…".to_string(),
                _ => format!("检查更新 (v{CURRENT_VERSION})"),
            };
            let update_label_w = HSTRING::from(update_label);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, MENU_CHECK_UPDATE, &update_label_w);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("退出"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            let now = Instant::now();
            match cmd.0 as usize {
                MENU_TOGGLE_EXPAND => {
                    let next = !self.state.pinned_expanded;
                    self.state.set_pinned_expanded(next, now);
                    self.state.trigger_bounce(-80.0);
                    self.mark_dirty(now);
                }
                MENU_CLEAR_NOTIFS => {
                    self.state.clear_all_notifications(now);
                    let _ = self.notifs.tx_cmd.send(NotifCommand::ClearAll);
                    self.mark_dirty(now);
                }
                MENU_OPEN_NOTIF_SETTINGS => {
                    open_windows_uri(self.hwnd, w!("ms-settings:notifications"));
                }
                MENU_REPAIR_SPARSE => {
                    let _ = launch_sparse_repair();
                }
                MENU_OPEN_FOCUS_SETTINGS => {
                    open_windows_uri(self.hwnd, w!("ms-settings:quiethours"));
                }
                MENU_RETRY_NOTIF_ACCESS => {
                    let _ = self.notifs.tx_cmd.send(NotifCommand::RetryAccess);
                }
                MENU_AUTO_HIDE_FS => {
                    self.state.auto_hide_fullscreen = !self.state.auto_hide_fullscreen;
                    self.config.auto_hide_fullscreen = self.state.auto_hide_fullscreen;
                    self.config.save();
                    self.mark_dirty(now);
                }
                MENU_MEDIA_TRACK => {
                    self.state.media_tracking_enabled = !self.state.media_tracking_enabled;
                    self.config.media_tracking_enabled = self.state.media_tracking_enabled;
                    self.config.save();
                    self.mark_dirty(now);
                }
                MENU_FOLLOW_CURSOR => {
                    self.config.monitor_mode = match self.config.monitor_mode {
                        MonitorMode::Primary => MonitorMode::FollowCursor,
                        MonitorMode::FollowCursor => MonitorMode::Primary,
                    };
                    self.config.save();
                    self.position_top_center(true);
                    self.mark_dirty(now);
                }
                MENU_QUIET_MODE => {
                    self.state.quiet_mode = !self.state.quiet_mode;
                    self.config.quiet_mode = self.state.quiet_mode;
                    self.config.save();
                    self.mark_dirty(now);
                }
                MENU_AUTOSTART => {
                    let _ = set_autostart_enabled(!is_autostart_enabled());
                }
                MENU_PHONE_SYNC_TOGGLE => {
                    self.config.phone_sync_enabled = !self.config.phone_sync_enabled;
                    self.phone_sync.set_enabled(self.config.phone_sync_enabled);
                    self.config.save();
                }
                MENU_PHONE_COPY_PAIRING => {
                    let info = self.phone_sync.pairing_summary();
                    if copy_text_to_clipboard(&info) {
                        self.state.show_hud(
                            HudKind::PairingCopied,
                            Duration::from_millis(1800),
                            now,
                        );
                        self.mark_dirty(now);
                    }
                }
                MENU_PHONE_RESET_TOKEN => {
                    let token = generate_pairing_token();
                    self.config.phone_sync_token = token.clone();
                    self.phone_sync.set_token(token);
                    self.config.save();
                    let info = self.phone_sync.pairing_summary();
                    if copy_text_to_clipboard(&info) {
                        self.state.show_hud(
                            HudKind::PairingCopied,
                            Duration::from_millis(1800),
                            now,
                        );
                        self.mark_dirty(now);
                    }
                }
                MENU_CHECK_UPDATE => {
                    match self.state.update_state.clone() {
                        UpdateState::Available(info) => {
                            let _ = self
                                .updater
                                .tx_cmd
                                .send(UpdateCommand::DownloadAndInstall(info));
                        }
                        UpdateState::Downloading(_) | UpdateState::Checking => {}
                        _ => {
                            self.state.set_pinned_expanded(true, now);
                            let _ = self.updater.tx_cmd.send(UpdateCommand::CheckNow);
                            self.mark_dirty(now);
                        }
                    }
                }
                MENU_EXIT => {
                    let _ = DestroyWindow(self.hwnd);
                }
                other if (MENU_ACCENT_BASE..MENU_ACCENT_BASE + AccentTheme::ALL.len()).contains(&other) => {
                    let idx = other - MENU_ACCENT_BASE;
                    self.state.accent = AccentTheme::ALL[idx];
                    self.config.accent = self.state.accent;
                    self.config.save();
                    self.mark_dirty(now);
                }
                _ => {}
            }
        }
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("DynamicIslandOverlayWindow");
        let hit_class_name = w!("DynamicIslandHitWindow");

        let app_icon = LoadIconW(Some(hinstance.into()), PCWSTR(1 as _))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
        let cursor_arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let cursor_hand = LoadCursorW(None, IDC_HAND).unwrap_or_default();

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            hIcon: app_icon,
            hCursor: cursor_arrow,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hit_wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance.into(),
            lpszClassName: hit_class_name,
            hCursor: cursor_arrow,
            ..Default::default()
        };
        RegisterClassW(&hit_wc);

        // Visual-only DirectComposition window: WS_EX_LAYERED | WS_EX_TRANSPARENT guarantees
        // kernel-level cross-process click-through across the full shadow canvas.
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT,
            class_name,
            w!("灵动岛"),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CANVAS_W as i32,
            CANVAS_H as i32,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;

        // Invisible shaped hit-test window clipped tightly to the rounded pill via SetWindowRgn.
        let hit_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            hit_class_name,
            w!(""),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CANVAS_W as i32,
            CANVAS_H as i32,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;

        let config = AppConfig::load();
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let renderer = Renderer::new(hwnd, dpi)?;
        let mut state = IslandState::new();
        state.accent = config.accent;
        state.auto_hide_fullscreen = config.auto_hide_fullscreen;
        state.media_tracking_enabled = config.media_tracking_enabled;
        state.quiet_mode = config.quiet_mode;
        state.system = query_system_snapshot();
        let now = Instant::now();
        state.sync_targets(now);

        let media = spawn_media_worker(hwnd.0 as isize, WM_MEDIA_UPDATE);
        let notifs = spawn_notification_worker(hwnd.0 as isize, WM_NOTIF_UPDATE);
        let phone_sync = spawn_phone_sync_worker(
            hwnd.0 as isize,
            WM_PHONE_UPDATE,
            config.phone_sync_enabled,
            config.phone_sync_token.clone(),
            config.phone_sync_port,
        );
        let updater = spawn_updater_worker(hwnd.0 as isize, WM_APP_UPDATE);
        let wm_shellhook = RegisterWindowMessageW(w!("SHELLHOOK"));
        let shell_hook_registered = RegisterShellHookWindow(hwnd).as_bool();

        let app = Box::new(AppData {
            hwnd,
            hit_hwnd,
            cursor_arrow,
            cursor_hand,
            last_hit_rgn: None,
            dpi,
            config,
            last_monitor_rect: (0, 0, 0, 0),
            startup_at: now,
            last_mem_trim: now,
            state,
            renderer,
            media,
            notifs,
            phone_sync,
            updater,
            wm_shellhook,
            shell_hook_registered,
            next_flash_id: FLASH_NOTIF_ID_START,
            recent_toast_by_app: HashMap::new(),
            recent_flash_by_key: HashMap::new(),
            last_frame: now,
            needs_render: true,
            tracking_leave: false,
            hover_enter_deadline: None,
            hover_leave_deadline: None,
            prev_mouse_down: false,
            was_open: false,
            quitting: false,
        });
        let app_ptr = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize);
        SetWindowLongPtrW(hit_hwnd, GWLP_USERDATA, app_ptr as isize);

        (*app_ptr).position_top_center(true);

        add_tray_icon(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(hit_hwnd, SW_SHOWNOACTIVATE);
        (*app_ptr).sync_hit_region(now);
        let _ = SetTimer(Some(hwnd), TIMER_SYSTEM_ID, 2000, None);
        let _ = SetTimer(Some(hwnd), TIMER_AUDIO_ID, 250, None);

        // VSync-paced frame loop via DXGI frame latency waitable object.
        // Sleeps completely (0% CPU) when settled and idle.
        let waitable = (*app_ptr).renderer.frame_waitable();
        let mut msg = MSG::default();

        while !(*app_ptr).quitting {
            // Drain all queued window messages first so input stays ultra-responsive.
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    (*app_ptr).quitting = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if (*app_ptr).quitting {
                break;
            }

            let app_ref = &mut *app_ptr;
            let now = Instant::now();

            // Check idle orb hover-enter dwell (prevents accidental expansion when grazing browser tabs).
            if let Some(deadline) = app_ref.hover_enter_deadline
                && now >= deadline
            {
                app_ref.hover_enter_deadline = None;
                let mouse_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
                if app_ref.tracking_leave && !mouse_down && !app_ref.state.hovered {
                    let mut cur = POINT::default();
                    if GetCursorPos(&mut cur).is_ok() {
                        let (dx, dy) = app_ref.screen_to_dip(cur);
                        if app_ref.state.hit_test(dx, dy, now) != HitAction::None {
                            app_ref.state.hovered = true;
                            app_ref.state.trigger_bounce(-70.0);
                            app_ref.last_frame = now;
                            app_ref.mark_dirty(now);
                        }
                    }
                }
            }

            // Check hover-leave debounce timer.
            if let Some(deadline) = app_ref.hover_leave_deadline
                && now >= deadline
            {
                app_ref.hover_leave_deadline = None;
                if app_ref.state.hovered {
                    app_ref.state.hovered = false;
                    app_ref.mark_dirty(now);
                }
            }

            // Always poll outside clicks when expanded/banner is visible so clicking anywhere collapses snappily.
            app_ref.check_outside_click_collapse(now);

            // Trim cold startup pages once settled in idle orb state to keep resident RAM ultra-low.
            if !app_ref.needs_render
                && app_ref.state.current_view(now) == IslandView::IdleCompact
                && app_ref.startup_at.elapsed() >= Duration::from_secs(5)
                && app_ref.last_mem_trim.elapsed() >= Duration::from_secs(30)
            {
                app_ref.last_mem_trim = now;
                trim_idle_working_set();
            }

            let animating = app_ref.needs_render || app_ref.state.needs_animation(now);
            let open_needs_click_poll = app_ref.state.hovered
                || app_ref.state.pinned_expanded
                || app_ref.state.has_active_banner(now)
                || app_ref.state.has_active_hud(now);
            let idle_wakeup = if !animating {
                if open_needs_click_poll {
                    Some(Duration::from_millis(16))
                } else {
                    app_ref.state.next_idle_wakeup(now)
                }
            } else {
                None
            };
            let hover_deadline = match (app_ref.hover_enter_deadline, app_ref.hover_leave_deadline) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            let timeout_ms = match (animating, hover_deadline, idle_wakeup) {
                (true, _, _) => 100,
                (false, Some(deadline), _) => deadline
                    .saturating_duration_since(now)
                    .as_millis()
                    .clamp(1, 16) as u32,
                (false, None, Some(dur)) => dur.as_millis().clamp(16, 6000) as u32,
                (false, None, None) => INFINITE,
            };

            let wait_res = if animating {
                let handles = [waitable];
                MsgWaitForMultipleObjectsEx(
                    Some(&handles),
                    timeout_ms,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            } else {
                MsgWaitForMultipleObjectsEx(None, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };

            if wait_res == WAIT_OBJECT_0 && animating {
                let frame_now = Instant::now();
                let dt = frame_now
                    .duration_since(app_ref.last_frame)
                    .as_secs_f32()
                    .clamp(0.001, 0.033);
                app_ref.last_frame = frame_now;
                app_ref.sample_global_interaction();
                app_ref.state.step(dt, frame_now);
                app_ref.sync_hit_region(frame_now);
                let _ = app_ref.renderer.render(&app_ref.state, frame_now);
                app_ref.needs_render = false;
            } else if wait_res == windows::Win32::Foundation::WAIT_TIMEOUT && !animating {
                // Check outside clicks immediately on timeout wakeup, and drive Grok Bot blink if due.
                let wake_now = Instant::now();
                app_ref.check_outside_click_collapse(wake_now);
                if !app_ref.needs_render {
                    app_ref.state.step(0.008, wake_now);
                    if app_ref.state.needs_animation(wake_now) {
                        app_ref.last_frame = wake_now;
                        app_ref.needs_render = true;
                    }
                }
            } else if animating {
                // Keep last_frame fresh if woken by input or timeout.
                app_ref.last_frame = Instant::now();
            }
        }

        remove_tray_icon(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        drop(Box::from_raw(app_ptr));
        Ok(())
    }
}

fn open_windows_uri(hwnd: HWND, uri: PCWSTR) {
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("open"),
            uri,
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let icon = LoadIconW(Some(hinstance.into()), PCWSTR(1 as _))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: icon,
            ..Default::default()
        };
        let tip: Vec<u16> = "灵动岛".encode_utf16().collect();
        let len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..len].copy_from_slice(&tip[..len]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
            as *mut AppData
    };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let app = unsafe { &mut *ptr };

    match msg {
        WM_NCHITTEST => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (dx, dy) = app.screen_to_dip(POINT { x, y });
            let now = Instant::now();
            if app.state.hit_test(dx, dy, now) != HitAction::None {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut cur = POINT::default();
                let cursor = if unsafe { GetCursorPos(&mut cur).is_ok() } {
                    let (dx, dy) = app.screen_to_dip(cur);
                    let action = app.state.hit_test(dx, dy, Instant::now());
                    if !matches!(action, HitAction::None | HitAction::PillBody) {
                        app.cursor_hand
                    } else {
                        app.cursor_arrow
                    }
                } else {
                    app.cursor_arrow
                };
                unsafe {
                    let _ = SetCursor(Some(cursor));
                }
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_MOUSEMOVE => {
            let mouse_down = unsafe {
                (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0
            };
            if mouse_down {
                app.hover_enter_deadline = None;
                return LRESULT(0);
            }
            if !app.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
                app.tracking_leave = true;
            }
            app.hover_leave_deadline = None;
            let now = Instant::now();
            if !app.state.hovered {
                if app.state.current_view(now) == IslandView::IdleCompact {
                    if app.hover_enter_deadline.is_none() {
                        app.hover_enter_deadline = Some(now + HOVER_ENTER_DWELL);
                    }
                } else {
                    app.hover_enter_deadline = None;
                    app.state.hovered = true;
                    app.state.trigger_bounce(-70.0);
                    app.last_frame = now;
                    app.mark_dirty(now);
                }
            }
            // Gently track gaze toward the cursor when hovering the orb/pill.
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (dx, dy) = app.client_px_to_dip(x, y);
            let pill = app.state.current_pill_rect();
            let cx = (pill.left + pill.right) * 0.5;
            let cy = (pill.top + pill.bottom) * 0.5;
            app.state.gaze_x.set_target(((dx - cx) * 0.12).clamp(-3.0, 3.0));
            app.state.gaze_y.set_target(((dy - cy) * 0.12).clamp(-2.2, 2.2));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            app.tracking_leave = false;
            app.hover_enter_deadline = None;
            app.state.gaze_x.set_target(0.0);
            app.state.gaze_y.set_target(0.0);
            if app.state.hovered {
                // Short debounce avoids flicker when cursor grazes the morphing edge.
                app.hover_leave_deadline = Some(Instant::now() + HOVER_LEAVE_DEBOUNCE);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            app.hover_enter_deadline = None;
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (dx, dy) = app.client_px_to_dip(x, y);
            let now = Instant::now();
            let action = app.state.hit_test(dx, dy, now);
            app.handle_click(action, now);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let step = if delta > 0 { 4 } else { -4 };
            let now = Instant::now();
            if let Some((vol, muted)) = adjust_master_volume(step) {
                app.state.system.volume_percent = vol;
                app.state.system.muted = muted;
                if !app.state.hovered && !app.state.pinned_expanded {
                    app.state.show_hud(
                        HudKind::Volume { percent: vol, muted },
                        Duration::from_millis(1600),
                        now,
                    );
                }
                app.mark_dirty(now);
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE {
                let (battery_percent, charging) = query_battery();
                let prev_charging = app.state.system.charging;
                app.state.system.battery_percent = battery_percent;
                app.state.system.charging = charging;
                let now = Instant::now();
                if charging != prev_charging {
                    app.state.show_hud(
                        HudKind::Power {
                            charging,
                            battery_percent,
                        },
                        Duration::from_millis(2200),
                        now,
                    );
                }
                app.mark_dirty(now);
            }
            LRESULT(1)
        }
        WM_RBUTTONUP => {
            app.show_tray_menu();
            LRESULT(0)
        }
        WM_TIMER => {
            let now = Instant::now();
            if wparam.0 == TIMER_SYSTEM_ID {
                let prev_fs = app.state.system.fullscreen_active;
                let prev_bat = app.state.system.battery_percent;
                let prev_chg = app.state.system.charging;
                let prev_mic = app.state.system.mic_active;
                let prev_cam = app.state.system.cam_active;
                app.state.system = query_system_snapshot();
                if prev_fs != app.state.system.fullscreen_active
                    || prev_bat != app.state.system.battery_percent
                    || prev_chg != app.state.system.charging
                    || prev_mic != app.state.system.mic_active
                    || prev_cam != app.state.system.cam_active
                {
                    app.mark_dirty(now);
                }
                if app.config.monitor_mode == MonitorMode::FollowCursor
                    && !app.state.hovered
                    && !app.state.pinned_expanded
                    && !app.state.has_active_banner(now)
                    && !app.state.has_active_hud(now)
                {
                    app.position_top_center(false);
                }
            } else if wparam.0 == TIMER_AUDIO_ID
                && let Some((vol, muted)) = query_master_volume()
            {
                if vol != app.state.system.volume_percent || muted != app.state.system.muted {
                    app.state.system.volume_percent = vol;
                    app.state.system.muted = muted;
                    if !app.state.hovered && !app.state.pinned_expanded {
                        app.state.show_hud(
                            HudKind::Volume { percent: vol, muted },
                            Duration::from_millis(1600),
                            now,
                        );
                    }
                    app.mark_dirty(now);
                }
            }
            LRESULT(0)
        }
        WM_MEDIA_UPDATE => {
            app.drain_media_events();
            LRESULT(0)
        }
        WM_NOTIF_UPDATE => {
            app.drain_notif_events();
            LRESULT(0)
        }
        WM_PHONE_UPDATE => {
            app.drain_phone_events();
            LRESULT(0)
        }
        WM_APP_UPDATE => {
            app.drain_updater_events();
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                app.show_tray_menu();
            } else if ev == WM_LBUTTONUP {
                let now = Instant::now();
                let next = !app.state.pinned_expanded;
                app.state.set_pinned_expanded(next, now);
                app.mark_dirty(now);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if hwnd == app.hwnd {
                let new_dpi = (wparam.0 & 0xFFFF) as f32;
                app.dpi = new_dpi.max(96.0);
                let _ = app.renderer.resize_for_dpi(app.dpi);
                app.position_top_center(true);
                app.mark_dirty(Instant::now());
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            if hwnd == app.hwnd {
                app.position_top_center(true);
                app.mark_dirty(Instant::now());
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if hwnd == app.hwnd {
                unsafe {
                    if !app.hit_hwnd.0.is_null() {
                        SetWindowLongPtrW(app.hit_hwnd, GWLP_USERDATA, 0);
                        let _ = DestroyWindow(app.hit_hwnd);
                        app.hit_hwnd = HWND(std::ptr::null_mut());
                    }
                    if app.shell_hook_registered {
                        let _ = DeregisterShellHookWindow(hwnd);
                        app.shell_hook_registered = false;
                    }
                    let _ = KillTimer(Some(hwnd), TIMER_SYSTEM_ID);
                    let _ = KillTimer(Some(hwnd), TIMER_AUDIO_ID);
                    PostQuitMessage(0);
                }
            }
            LRESULT(0)
        }
        _ => {
            if app.wm_shellhook != 0 && msg == app.wm_shellhook {
                let code = wparam.0 as u32;
                let target_hwnd = HWND(lparam.0 as _);
                if code == HSHELL_FLASH_CODE {
                    app.handle_shell_flash(target_hwnd);
                } else if code == HSHELL_WINDOWACTIVATED || code == HSHELL_RUDEAPPACTIVATED_CODE {
                    app.handle_shell_window_activated(target_hwnd);
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn is_ignored_aux_class(cls: &str) -> bool {
    const EXACT_OR_SUB: &[&str] = &[
        "IME",
        "MSCTFIME",
        "SoPY_Hint",
        "Sogou_TSF_UI",
        "OleDdeWndClass",
        "TrayIcon",
        "Tooltip",
        "_q_titlebar",
        "Chrome_SystemMessageWindow",
        "DiscordDesktopOverlayInputTrap",
    ];
    EXACT_OR_SUB.iter().any(|needle| cls.contains(needle))
}

fn is_usable_target_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)).as_bool() } {
        return false;
    }
    let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
    if let Ok(o) = owner
        && !o.0.is_null()
    {
        return false;
    }
    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
    if (ex_style & WS_EX_TOOLWINDOW.0 as i32) != 0 {
        return false;
    }
    let cls = window_class_for_hwnd(hwnd);
    if is_ignored_aux_class(&cls) {
        return false;
    }
    true
}

fn find_window_for_app(
    kind: AppKind,
    app_display: &str,
    notif_title: &str,
    aumid: Option<&str>,
) -> Option<HWND> {
    let mut targets: Vec<String> = app_process_names(kind)
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    if let Some(id) = aumid
        && let Some(exe) = extract_exe_from_aumid(id)
        && !targets.contains(&exe)
    {
        targets.push(exe);
    }

    struct SearchCtx {
        targets: Vec<String>,
        app_display_l: String,
        notif_title_l: String,
        best: Option<HWND>,
        best_score: i32,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut SearchCtx) };
        if !is_usable_target_window(hwnd) {
            return BOOL(1);
        }

        let Some(exe) = process_exe_name_for_hwnd(hwnd) else {
            return BOOL(1);
        };
        let exe_l = exe.to_lowercase();
        let exe_stem = exe_l.strip_suffix(".exe").unwrap_or(&exe_l);
        let title = window_title_for_hwnd(hwnd);
        let title_l = title.to_lowercase();

        let matched = if !ctx.targets.is_empty() {
            ctx.targets.iter().any(|t| t == &exe_l)
        } else {
            let app_len = ctx.app_display_l.chars().count();
            app_len >= 2
                && (exe_stem.contains(&ctx.app_display_l) || title_l.contains(&ctx.app_display_l))
        };
        if !matched {
            return BOOL(1);
        }

        let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        let iconic = unsafe { IsIconic(hwnd).as_bool() };
        let mut rc = RECT::default();
        let has_rect = unsafe { GetWindowRect(hwnd, &mut rc).is_ok() };
        let width = (rc.right - rc.left).max(0);
        let height = (rc.bottom - rc.top).max(0);

        if !iconic && !visible && has_rect && (width < 100 || height < 80) {
            return BOOL(1);
        }

        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
        let mut score = 0i32;
        if visible {
            score += 100;
            if !iconic {
                score += 25;
            }
        }
        if ctx.notif_title_l.chars().count() >= 2 && title_l.contains(&ctx.notif_title_l) {
            score += 35;
        }
        if !ctx.app_display_l.is_empty() && title_l.contains(&ctx.app_display_l) {
            score += 20;
        }
        if !title.is_empty() {
            score += 15;
        }
        if (ex_style & WS_EX_APPWINDOW.0 as i32) != 0
            || (style & (WS_CAPTION.0 | WS_THICKFRAME.0) as i32) != 0
        {
            score += 25;
        }
        if !iconic && has_rect && width >= 200 && height >= 150 {
            score += 15;
        }

        if score > ctx.best_score {
            ctx.best_score = score;
            ctx.best = Some(hwnd);
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        targets,
        app_display_l: app_display.trim().to_lowercase(),
        notif_title_l: notif_title.trim().to_lowercase(),
        best: None,
        best_score: 0,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut SearchCtx as isize));
    }
    ctx.best
}

fn activate_app_by_aumid(aumid: &str) {
    let trimmed = aumid.trim();
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.contains('"')
        || trimmed.chars().any(|c| c.is_control())
    {
        return;
    }
    let arg = HSTRING::from(format!("shell:AppsFolder\\{trimmed}"));
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), w!("explorer.exe"), &arg, None, SW_SHOWNORMAL);
    }
}

fn bring_window_to_front(hwnd: HWND) {
    unsafe {
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let mut pid = 0u32;
        let target_tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));

        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        let attached_fg = if fg_tid != 0 && fg_tid != cur_tid {
            AttachThreadInput(cur_tid, fg_tid, true).as_bool()
        } else {
            false
        };
        let attached_target = if target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid {
            AttachThreadInput(cur_tid, target_tid, true).as_bool()
        } else {
            false
        };

        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if GetForegroundWindow() != hwnd {
            SwitchToThisWindow(hwnd, true);
        }
        if GetForegroundWindow() != hwnd {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(hwnd);
        }

        if attached_target {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attached_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

fn window_class_for_hwnd(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut buf);
        if len <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }
}

fn process_exe_name_for_hwnd(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Some(full.rsplit('\\').next().unwrap_or(&full).to_string())
    }
}

fn window_title_for_hwnd(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn shell_test_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    #[test]
    fn register_shell_hook_and_process_query_succeed() {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let class_name = w!("DynamicIslandShellHookTest");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(shell_test_wndproc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("ShellHookTestTitle"),
                WS_POPUP,
                0,
                0,
                16,
                16,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .expect("create shell hook test window");

            assert_ne!(RegisterWindowMessageW(w!("SHELLHOOK")), 0);
            assert!(RegisterShellHookWindow(hwnd).as_bool());
            assert_eq!(window_title_for_hwnd(hwnd), "ShellHookTestTitle");
            let exe = process_exe_name_for_hwnd(hwnd).expect("query own process exe name");
            assert!(exe.to_lowercase().ends_with(".exe"));

            let _ = DeregisterShellHookWindow(hwnd);
            let _ = DestroyWindow(hwnd);
        }
    }
}
