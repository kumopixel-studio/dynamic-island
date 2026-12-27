//! Background worker for Windows toast notification monitoring via UserNotificationListener.
//!
//! Note: Windows requires Package Identity (MSIX or Sparse Package) and user consent
//! to access `UserNotificationListener`. When run as an unpackaged `.exe`, this worker
//! gracefully reports `NotificationAccessStatus::NeedsPackageIdentity` instead of failing.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::state::{NotificationAccessStatus, NotificationItem};

pub enum NotifCommand {
    Dismiss(u32),
}

pub enum NotifEvent {
    Status(NotificationAccessStatus),
    Added(NotificationItem),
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
        // Drain channel quietly until shutdown so sender doesn't block or error.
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

    let access = listener
        .RequestAccessAsync()
        .and_then(|op| op.join())
        .unwrap_or(UserNotificationListenerAccessStatus::Unspecified);

    if access != UserNotificationListenerAccessStatus::Allowed {
        let _ = tx_event.send(NotifEvent::Status(
            NotificationAccessStatus::PermissionDenied,
        ));
        post_wakeup(hwnd_raw, notify_msg);
        return;
    }

    let _ = tx_event.send(NotifEvent::Status(NotificationAccessStatus::Active));
    post_wakeup(hwnd_raw, notify_msg);

    let mut seen_ids: HashSet<u32> = HashSet::new();
    let mut first_pass = true;

    loop {
        while let Ok(cmd) = rx_cmd.try_recv() {
            let NotifCommand::Dismiss(id) = cmd;
            let _ = listener.RemoveNotification(id);
            seen_ids.remove(&id);
        }

        if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast)
            && let Ok(list) = op.join()
        {
            let count = list.Size().unwrap_or(0);
            for idx in 0..count {
                let Ok(notif) = list.GetAt(idx) else {
                    continue;
                };
                let Ok(id) = notif.Id() else {
                    continue;
                };
                if !seen_ids.insert(id) {
                    continue;
                }
                // On initial startup snapshot, record existing notifications without popping banners.
                if first_pass {
                    continue;
                }

                let app_name = notif
                    .AppInfo()
                    .and_then(|a| a.DisplayInfo())
                    .and_then(|d| d.DisplayName())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_else(|_| "System".to_string());

                let (title, body) = extract_toast_text(&notif);
                if tx_event
                    .send(NotifEvent::Added(NotificationItem {
                        id,
                        app_name,
                        title,
                        body,
                        is_demo: false,
                    }))
                    .is_err()
                {
                    return;
                }
                post_wakeup(hwnd_raw, notify_msg);
            }
            first_pass = false;
        }

        match rx_cmd.recv_timeout(Duration::from_millis(1500)) {
            Ok(NotifCommand::Dismiss(id)) => {
                let _ = listener.RemoveNotification(id);
                seen_ids.remove(&id);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn extract_toast_text(notif: &windows::UI::Notifications::UserNotification) -> (String, String) {
    let binding = notif
        .Notification()
        .and_then(|n| n.Visual())
        .and_then(|v| {
            KnownNotificationBindings::ToastGeneric()
                .and_then(|name| v.GetBinding(&name))
        });

    let Ok(binding) = binding else {
        return ("Notification".to_string(), String::new());
    };

    let Ok(elements) = binding.GetTextElements() else {
        return ("Notification".to_string(), String::new());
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
        "Notification".to_string()
    } else {
        title
    };
    (title, body_parts.join(" · "))
}
