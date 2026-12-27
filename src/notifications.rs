//! Background worker for full two-way Windows toast notification sync via
//! `UserNotificationListener`.
//!
//! Note: Windows requires Package Identity (MSIX or Sparse Package) and user consent
//! to access `UserNotificationListener`. Run `packaging/register-sparse.ps1 -Build`
//! to enable real system notification takeover.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use windows::Foundation::Size;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::apps::adapt_notification;
use crate::media::decode_thumbnail_stream;
use crate::state::{NotificationAccessStatus, NotificationItem, RgbaImage};
use crate::system::local_time_strings;

pub enum NotifCommand {
    Dismiss(u32),
    ClearAll,
    RetryAccess,
}

pub enum NotifEvent {
    Status(NotificationAccessStatus),
    Added(NotificationItem),
    RemovedIds(Vec<u32>),
}

pub struct NotificationWorker {
    pub tx_cmd: Sender<NotifCommand>,
    pub rx_event: Receiver<NotifEvent>,
}

pub fn has_package_identity() -> bool {
    let mut length = 0u32;
    let err = unsafe { GetCurrentPackageFullName(&mut length, None) };
    err != APPMODEL_ERROR_NO_PACKAGE
}

pub fn spawn_notification_worker(hwnd_raw: isize, notify_msg: u32) -> NotificationWorker {
    let (tx_cmd, rx_cmd) = channel::<NotifCommand>();
    let (tx_event, rx_event) = channel::<NotifEvent>();

    thread::Builder::new()
        .name("notif-worker".to_string())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            run_notif_loop(hwnd_raw, notify_msg, rx_cmd, tx_event);
            CoUninitialize();
        })
        .expect("failed to spawn notification worker thread");

    NotificationWorker { tx_cmd, rx_event }
}

fn post_wakeup(hwnd_raw: isize, notify_msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_raw as _)), notify_msg, WPARAM(0), LPARAM(0));
    }
}

fn run_notif_loop(
    hwnd_raw: isize,
    notify_msg: u32,
    rx_cmd: Receiver<NotifCommand>,
    tx_event: Sender<NotifEvent>,
) {
    if !has_package_identity() {
        let _ = tx_event.send(NotifEvent::Status(
            NotificationAccessStatus::NeedsPackageIdentity,
        ));
        post_wakeup(hwnd_raw, notify_msg);
        while rx_cmd.recv().is_ok() {}
        return;
    }

    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(_) => {
            let _ = tx_event.send(NotifEvent::Status(NotificationAccessStatus::Unavailable));
            post_wakeup(hwnd_raw, notify_msg);
            return;
        }
    };

    let mut active = request_access(&listener);
    let mut last_retry = Instant::now();
    let _ = tx_event.send(NotifEvent::Status(if active {
        NotificationAccessStatus::Active
    } else {
        NotificationAccessStatus::PermissionDenied
    }));
    post_wakeup(hwnd_raw, notify_msg);

    let mut known_ids: HashSet<u32> = HashSet::new();
    let mut logo_cache: HashMap<String, Option<(u64, RgbaImage)>> = HashMap::new();
    let mut first_pass = true;

    loop {
        let mut force_retry = false;
        while let Ok(cmd) = rx_cmd.try_recv() {
            match cmd {
                NotifCommand::Dismiss(id) => {
                    if active {
                        let _ = listener.RemoveNotification(id);
                    }
                    known_ids.remove(&id);
                }
                NotifCommand::ClearAll => {
                    if active {
                        let _ = listener.ClearNotifications();
                    }
                    known_ids.clear();
                }
                NotifCommand::RetryAccess => {
                    force_retry = true;
                }
            }
        }

        if !active && (force_retry || last_retry.elapsed() >= Duration::from_secs(5)) {
            last_retry = Instant::now();
            let now_active = request_access(&listener);
            if now_active {
                active = true;
                first_pass = false;
                let _ = tx_event.send(NotifEvent::Status(NotificationAccessStatus::Active));
                post_wakeup(hwnd_raw, notify_msg);
            }
        }

        if active
            && let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast)
            && let Ok(list) = op.join()
        {
            let count = list.Size().unwrap_or(0);
            let mut current_ids: HashSet<u32> = HashSet::with_capacity(count as usize);
            let mut pushed_any = false;

            for idx in 0..count {
                let Ok(notif) = list.GetAt(idx) else {
                    continue;
                };
                let Ok(id) = notif.Id() else {
                    continue;
                };
                current_ids.insert(id);

                if known_ids.contains(&id) {
                    continue;
                }

                // On first snapshot, remember existing notifications so startup doesn't flood banners.
                if first_pass {
                    continue;
                }

                let app_info = notif.AppInfo().ok();
                let raw_app_name = app_info
                    .as_ref()
                    .and_then(|a| a.DisplayInfo().ok())
                    .and_then(|d| d.DisplayName().ok())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let aumid = app_info
                    .as_ref()
                    .and_then(|a| a.AppUserModelId().ok())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();

                let (raw_title, raw_body) = extract_toast_text(&notif);
                let adapted = adapt_notification(&raw_app_name, &aumid, &raw_title, &raw_body);
                let (time_label, _) = local_time_strings();

                // Fetch & cache real installed Windows app icon via AppInfo::DisplayInfo::GetLogo.
                let cache_key = if !aumid.is_empty() {
                    aumid.clone()
                } else {
                    raw_app_name.clone()
                };
                let (logo_id, app_logo) = if let Some(cached) = logo_cache.get(&cache_key) {
                    match cached {
                        Some((lid, img)) => (*lid, Some(img.clone())),
                        None => (0, None),
                    }
                } else {
                    let fetched = app_info
                        .as_ref()
                        .and_then(|a| a.DisplayInfo().ok())
                        .and_then(|d| {
                            d.GetLogo(Size {
                                Width: 96.0,
                                Height: 96.0,
                            })
                            .ok()
                        })
                        .and_then(|r| r.OpenReadAsync().ok()?.join().ok())
                        .and_then(|stream| decode_thumbnail_stream(&stream))
                        .map(|img| {
                            let mut h = DefaultHasher::new();
                            cache_key.hash(&mut h);
                            (h.finish().max(1), img)
                        });
                    let out = match &fetched {
                        Some((lid, img)) => (*lid, Some(img.clone())),
                        None => (0, None),
                    };
                    logo_cache.insert(cache_key, fetched);
                    out
                };

                if tx_event
                    .send(NotifEvent::Added(NotificationItem {
                        id,
                        app: adapted.app,
                        title: adapted.title,
                        body: adapted.body,
                        tag: adapted.tag,
                        priority: adapted.priority,
                        time_label,
                        app_logo,
                        logo_id,
                        is_demo: false,
                    }))
                    .is_err()
                {
                    return;
                }
                pushed_any = true;
            }

            // Two-way sync: remove notifications that were already cleared in Windows Action Center.
            let removed: Vec<u32> = known_ids
                .difference(&current_ids)
                .copied()
                .collect();
            if !removed.is_empty() {
                let _ = tx_event.send(NotifEvent::RemovedIds(removed));
                pushed_any = true;
            }

            known_ids = current_ids;
            first_pass = false;

            if pushed_any {
                post_wakeup(hwnd_raw, notify_msg);
            }
        }

        let wait_dur = if active {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(1500)
        };
        match rx_cmd.recv_timeout(wait_dur) {
            Ok(NotifCommand::Dismiss(id)) => {
                if active {
                    let _ = listener.RemoveNotification(id);
                }
                known_ids.remove(&id);
            }
            Ok(NotifCommand::ClearAll) => {
                if active {
                    let _ = listener.ClearNotifications();
                }
                known_ids.clear();
            }
            Ok(NotifCommand::RetryAccess) => {
                last_retry = Instant::now() - Duration::from_secs(10);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn request_access(listener: &UserNotificationListener) -> bool {
    listener
        .RequestAccessAsync()
        .and_then(|op| op.join())
        .map(|s| s == UserNotificationListenerAccessStatus::Allowed)
        .unwrap_or(false)
}

fn extract_toast_text(notif: &windows::UI::Notifications::UserNotification) -> (String, String) {
    let binding = notif.Notification().and_then(|n| n.Visual()).and_then(|v| {
        KnownNotificationBindings::ToastGeneric().and_then(|name| v.GetBinding(&name))
    });

    let Ok(binding) = binding else {
        return ("通知".to_string(), String::new());
    };

    let Ok(elements) = binding.GetTextElements() else {
        return ("通知".to_string(), String::new());
    };

    let count = elements.Size().unwrap_or(0);
    let title = if count > 0 {
        elements
            .GetAt(0)
            .and_then(|e| e.Text())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default()
    } else {
        String::new()
    };

    let mut body_parts = Vec::new();
    for i in 1..count {
        if let Ok(text) = elements.GetAt(i).and_then(|e| e.Text()) {
            let s = text.to_string_lossy();
            if !s.is_empty() {
                body_parts.push(s);
            }
        }
    }

    let title = if title.is_empty() {
        "通知".to_string()
    } else {
        title
    };
    (title, body_parts.join(" · "))
}
