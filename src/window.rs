//! Win32 frameless topmost composition window, dynamic hit-testing, timers, and tray icon.

use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::MonitorFromPoint;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HTCLIENT, HTTRANSPARENT,
    IDI_APPLICATION, KillTimer, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    MSG, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage,
    WM_APP, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

use crate::media::{MediaCommand, MediaEvent, MediaWorker, spawn_media_worker};
use crate::notifications::{
    NotifCommand, NotifEvent, NotificationWorker, spawn_notification_worker,
};
use crate::renderer::Renderer;
use crate::spring::{CANVAS_H, CANVAS_W, HitAction};
use crate::state::IslandState;
use crate::system::query_system_snapshot;

const TIMER_ANIM_ID: usize = 1;
const TIMER_SYSTEM_ID: usize = 2;
const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_MEDIA_UPDATE: u32 = WM_APP + 2;
const WM_NOTIF_UPDATE: u32 = WM_APP + 3;

const MENU_TOGGLE_EXPAND: usize = 1001;
const MENU_DEMO_NOTIF: usize = 1002;
const MENU_AUTO_HIDE_FS: usize = 1003;
const MENU_MEDIA_TRACK: usize = 1004;
const MENU_EXIT: usize = 1099;

struct AppData {
    hwnd: HWND,
    dpi: f32,
    state: IslandState,
    renderer: Renderer,
    media: MediaWorker,
    notifs: NotificationWorker,
    last_frame: Instant,
    anim_timer_active: bool,
    tracking_leave: bool,
}

impl AppData {
    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_active {
            unsafe {
                let _ = SetTimer(Some(self.hwnd), TIMER_ANIM_ID, 8, None);
            }
            self.last_frame = Instant::now();
            self.anim_timer_active = true;
        }
    }

    fn stop_anim_timer_if_idle(&mut self, now: Instant) {
        if self.anim_timer_active && !self.state.needs_animation(now) {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM_ID);
            }
            self.anim_timer_active = false;
        }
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
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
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
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt);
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
                if let Some(removed) = self.state.dismiss_top_notification(now)
                    && !removed.is_demo
                {
                    let _ = self.notifs.tx_cmd.send(NotifCommand::Dismiss(removed.id));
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
        self.state.sync_targets(now);
        self.ensure_anim_timer();
    }

    fn drain_media_events(&mut self) {
        let mut changed = false;
        while let Ok(MediaEvent::Updated(info)) = self.media.rx_event.try_recv() {
            self.state.media = info;
            changed = true;
        }
        if changed {
            let now = Instant::now();
            self.state.sync_targets(now);
            self.ensure_anim_timer();
        }
    }

    fn drain_notif_events(&mut self) {
        let mut changed = false;
        let now = Instant::now();
        while let Ok(ev) = self.notifs.rx_event.try_recv() {
            match ev {
                NotifEvent::Status(status) => self.state.notif_status = status,
                NotifEvent::Added(item) => self.state.push_notification(item, now),
            }
            changed = true;
        }
        if changed {
            self.state.sync_targets(now);
            self.ensure_anim_timer();
        }
    }

    fn show_tray_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let expand_label = if self.state.pinned_expanded {
                w!("Collapse Island")
            } else {
                w!("Expand Island")
            };
            let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_EXPAND, expand_label);
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                MENU_DEMO_NOTIF,
                w!("Show Test Notification"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let fs_flags = if self.state.auto_hide_fullscreen {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, fs_flags, MENU_AUTO_HIDE_FS, w!("Auto-hide in Fullscreen"));
            let media_flags = if self.state.media_tracking_enabled {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, media_flags, MENU_MEDIA_TRACK, w!("Track Media Playback"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | windows::Win32::UI::WindowsAndMessaging::TPM_RETURNCMD,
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
                    self.state.sync_targets(now);
                    self.ensure_anim_timer();
                }
                MENU_DEMO_NOTIF => {
                    self.state.push_demo_notification(now);
                    self.ensure_anim_timer();
                }
                MENU_AUTO_HIDE_FS => {
                    self.state.auto_hide_fullscreen = !self.state.auto_hide_fullscreen;
                    self.state.sync_targets(now);
                    self.ensure_anim_timer();
                }
                MENU_MEDIA_TRACK => {
                    self.state.media_tracking_enabled = !self.state.media_tracking_enabled;
                    self.state.sync_targets(now);
                    self.ensure_anim_timer();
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

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            hIcon: LoadIconW(None, IDI_APPLICATION)?,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            class_name,
            w!("Dynamic Island"),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            460,
            168,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;

        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let mut renderer = Renderer::new(hwnd, dpi)?;
        let mut state = IslandState::new();
        state.system = query_system_snapshot();
        let now = Instant::now();
        state.sync_targets(now);
        let _ = renderer.render(&state, now);

        let media = spawn_media_worker(hwnd.0 as isize, WM_MEDIA_UPDATE);
        let notifs = spawn_notification_worker(hwnd.0 as isize, WM_NOTIF_UPDATE);

        let app = Box::new(AppData {
            hwnd,
            dpi,
            state,
            renderer,
            media,
            notifs,
            last_frame: now,
            anim_timer_active: false,
            tracking_leave: false,
        });
        let app_ptr = Box::into_raw(app);
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            app_ptr as isize,
        );

        (*app_ptr).position_top_center();
        add_tray_icon(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        // Start animation timer for startup pop-in and low-frequency system probe timer.
        (*app_ptr).ensure_anim_timer();
        let _ = SetTimer(Some(hwnd), TIMER_SYSTEM_ID, 2000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            0,
        );
        drop(Box::from_raw(app_ptr));
        Ok(())
    }
}

fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Dynamic Island".encode_utf16().collect();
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
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
        ) as *mut AppData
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
            if !app.state.hovered {
                app.state.hovered = true;
                app.state.sync_targets(Instant::now());
                app.ensure_anim_timer();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            app.tracking_leave = false;
            if app.state.hovered {
                app.state.hovered = false;
                app.state.sync_targets(Instant::now());
                app.ensure_anim_timer();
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
            match wparam.0 {
                TIMER_ANIM_ID => {
                    let now = Instant::now();
                    let dt = now.duration_since(app.last_frame).as_secs_f32();
                    app.last_frame = now;
                    app.state.step(dt, now);
                    let _ = app.renderer.render(&app.state, now);
                    app.stop_anim_timer_if_idle(now);
                }
                TIMER_SYSTEM_ID => {
                    let prev_fs = app.state.system.fullscreen_active;
                    let prev_vol = app.state.system.volume_percent;
                    let prev_bat = app.state.system.battery_percent;
                    app.state.system = query_system_snapshot();
                    let now = Instant::now();
                    if prev_fs != app.state.system.fullscreen_active
                        || prev_vol != app.state.system.volume_percent
                        || prev_bat != app.state.system.battery_percent
                    {
                        app.state.sync_targets(now);
                        app.ensure_anim_timer();
                    }
                }
                _ => {}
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
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                app.show_tray_menu();
            } else if ev == WM_LBUTTONUP {
                let now = Instant::now();
                app.state.pinned_expanded = !app.state.pinned_expanded;
                app.state.sync_targets(now);
                app.ensure_anim_timer();
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            app.dpi = new_dpi.max(96.0);
            let _ = app.renderer.resize_for_dpi(app.dpi);
            app.position_top_center();
            app.ensure_anim_timer();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            app.position_top_center();
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ANIM_ID);
                let _ = KillTimer(Some(hwnd), TIMER_SYSTEM_ID);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
