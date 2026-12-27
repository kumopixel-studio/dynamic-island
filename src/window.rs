//! Win32 frameless topmost composition window with VSync-paced frame scheduling,
//! dynamic click-through hit-testing, hover debounce, and Chinese tray menu.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::INFINITE;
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
    AppendMenuW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, HTCLIENT, HTTRANSPARENT, IDI_APPLICATION,
    KillTimer, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostQuitMessage,
    QS_ALLINPUT, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, TrackPopupMenu, TranslateMessage, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_QUIT, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP, GWLP_USERDATA,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::media::{MediaCommand, MediaEvent, MediaWorker, spawn_media_worker};
use crate::notifications::{
    NotifCommand, NotifEvent, NotificationWorker, spawn_notification_worker,
};
use crate::renderer::Renderer;
use crate::spring::{CANVAS_H, CANVAS_W, HitAction};
use crate::state::IslandState;
use crate::system::query_system_snapshot;
use crate::updater::{
    CURRENT_VERSION, UpdateCommand, UpdateEvent, UpdateState, UpdaterWorker, spawn_updater_worker,
};

const TIMER_SYSTEM_ID: usize = 2;
const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_MEDIA_UPDATE: u32 = WM_APP + 2;
const WM_NOTIF_UPDATE: u32 = WM_APP + 3;
const WM_APP_UPDATE: u32 = WM_APP + 4;

const MENU_TOGGLE_EXPAND: usize = 1001;
const MENU_CLEAR_NOTIFS: usize = 1002;
const MENU_OPEN_NOTIF_SETTINGS: usize = 1003;
const MENU_OPEN_FOCUS_SETTINGS: usize = 1004;
const MENU_RETRY_NOTIF_ACCESS: usize = 1005;
const MENU_AUTO_HIDE_FS: usize = 1006;
const MENU_MEDIA_TRACK: usize = 1007;
const MENU_CHECK_UPDATE: usize = 1008;
const MENU_EXIT: usize = 1099;

const HOVER_LEAVE_DEBOUNCE: Duration = Duration::from_millis(110);

struct AppData {
    hwnd: HWND,
    dpi: f32,
    state: IslandState,
    renderer: Renderer,
    media: MediaWorker,
    notifs: NotificationWorker,
    updater: UpdaterWorker,
    last_frame: Instant,
    needs_render: bool,
    tracking_leave: bool,
    hover_leave_deadline: Option<Instant>,
    prev_mouse_down: bool,
    quitting: bool,
}

impl AppData {
    fn check_outside_click_collapse(&mut self, now: Instant) {
        let down = unsafe {
            (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0
        };
        let just_pressed = down && !self.prev_mouse_down;
        self.prev_mouse_down = down;

        if !just_pressed {
            return;
        }
        let open = self.state.hovered
            || self.state.pinned_expanded
            || self.state.has_active_banner(now);
        if !open {
            return;
        }

        let mut cur = POINT::default();
        if unsafe { GetCursorPos(&mut cur) }.is_err() {
            return;
        }
        let (dx, dy) = self.screen_to_dip(cur);
        if self.state.hit_test(dx, dy, now) == HitAction::None {
            self.hover_leave_deadline = None;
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

    fn position_top_center(&self) {
        let scale = self.dpi / 96.0;
        let px_w = (CANVAS_W * scale).round() as i32;
        let px_h = (CANVAS_H * scale).round() as i32;

        unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let rc = info.rcMonitor;
                let x = rc.left + (rc.right - rc.left - px_w) / 2;
                let y = rc.top;
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    x,
                    y,
                    px_w,
                    px_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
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
            HitAction::OpenNotificationSettings => {
                open_windows_uri(self.hwnd, w!("ms-settings:notifications"));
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
                self.state.pinned_expanded = !self.state.pinned_expanded;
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
                NotifEvent::Added(item) => self.state.push_notification(item, now),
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
                    self.state.pinned_expanded = !self.state.pinned_expanded;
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
                MENU_OPEN_FOCUS_SETTINGS => {
                    open_windows_uri(self.hwnd, w!("ms-settings:quiethours"));
                }
                MENU_RETRY_NOTIF_ACCESS => {
                    let _ = self.notifs.tx_cmd.send(NotifCommand::RetryAccess);
                }
                MENU_AUTO_HIDE_FS => {
                    self.state.auto_hide_fullscreen = !self.state.auto_hide_fullscreen;
                    self.mark_dirty(now);
                }
                MENU_MEDIA_TRACK => {
                    self.state.media_tracking_enabled = !self.state.media_tracking_enabled;
                    self.mark_dirty(now);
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
                            self.state.pinned_expanded = true;
                            let _ = self.updater.tx_cmd.send(UpdateCommand::CheckNow);
                            self.mark_dirty(now);
                        }
                    }
                }
                MENU_EXIT => {
                    let _ = DestroyWindow(self.hwnd);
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

        let app_icon = LoadIconW(Some(hinstance.into()), PCWSTR(1 as _))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            hIcon: app_icon,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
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

        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let renderer = Renderer::new(hwnd, dpi)?;
        let mut state = IslandState::new();
        state.system = query_system_snapshot();
        let now = Instant::now();
        state.sync_targets(now);

        let media = spawn_media_worker(hwnd.0 as isize, WM_MEDIA_UPDATE);
        let notifs = spawn_notification_worker(hwnd.0 as isize, WM_NOTIF_UPDATE);
        let updater = spawn_updater_worker(hwnd.0 as isize, WM_APP_UPDATE);

        let app = Box::new(AppData {
            hwnd,
            dpi,
            state,
            renderer,
            media,
            notifs,
            updater,
            last_frame: now,
            needs_render: true,
            tracking_leave: false,
            hover_leave_deadline: None,
            prev_mouse_down: false,
            quitting: false,
        });
        let app_ptr = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize);

        (*app_ptr).position_top_center();
        // Ensure swapchain matches DPI after window is placed on primary monitor.
        let placed_dpi = GetDpiForWindow(hwnd).max(96) as f32;
        if (placed_dpi - (*app_ptr).dpi).abs() >= 0.5 {
            (*app_ptr).dpi = placed_dpi;
            let _ = (*app_ptr).renderer.resize_for_dpi(placed_dpi);
        }

        add_tray_icon(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(Some(hwnd), TIMER_SYSTEM_ID, 2000, None);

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

            let animating = app_ref.needs_render || app_ref.state.needs_animation(now);
            let open_needs_click_poll = app_ref.state.hovered
                || app_ref.state.pinned_expanded
                || app_ref.state.has_active_banner(now);
            let idle_wakeup = if !animating {
                if open_needs_click_poll {
                    Some(Duration::from_millis(24))
                } else {
                    app_ref.state.next_idle_wakeup(now)
                }
            } else {
                None
            };
            let timeout_ms = match (animating, app_ref.hover_leave_deadline, idle_wakeup) {
                (true, _, _) => 100,
                (false, Some(deadline), _) => deadline
                    .saturating_duration_since(now)
                    .as_millis()
                    .clamp(1, 24) as u32,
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
        WM_MOUSEMOVE => {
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
            if !app.state.hovered {
                app.state.hovered = true;
                app.state.trigger_bounce(-70.0);
                app.last_frame = Instant::now();
                app.mark_dirty(app.last_frame);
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
            app.state.gaze_x.set_target(0.0);
            app.state.gaze_y.set_target(0.0);
            if app.state.hovered {
                // Short debounce avoids flicker when cursor grazes the morphing edge.
                app.hover_leave_deadline = Some(Instant::now() + HOVER_LEAVE_DEBOUNCE);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (dx, dy) = app.client_px_to_dip(x, y);
            let now = Instant::now();
            let action = app.state.hit_test(dx, dy, now);
            app.handle_click(action, now);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            app.show_tray_menu();
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_SYSTEM_ID {
                let prev_fs = app.state.system.fullscreen_active;
                let prev_vol = app.state.system.volume_percent;
                let prev_bat = app.state.system.battery_percent;
                app.state.system = query_system_snapshot();
                if prev_fs != app.state.system.fullscreen_active
                    || prev_vol != app.state.system.volume_percent
                    || prev_bat != app.state.system.battery_percent
                {
                    app.mark_dirty(Instant::now());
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
        WM_APP_UPDATE => {
            app.drain_updater_events();
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                app.show_tray_menu();
            } else if ev == WM_LBUTTONUP {
                app.state.pinned_expanded = !app.state.pinned_expanded;
                app.mark_dirty(Instant::now());
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            app.dpi = new_dpi.max(96.0);
            let _ = app.renderer.resize_for_dpi(app.dpi);
            app.position_top_center();
            app.mark_dirty(Instant::now());
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            app.position_top_center();
            app.mark_dirty(Instant::now());
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_SYSTEM_ID);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
