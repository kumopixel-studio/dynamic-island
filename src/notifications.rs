//! Background worker for full two-way Windows toast notification sync via
//! `UserNotificationListener` (real-time `NotificationChanged` event + fast snapshot fallback).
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

use windows::Foundation::{Size, TypedEventHandler};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{
    KnownNotificationBindings, NotificationBinding, NotificationKinds, UserNotification,
    UserNotificationChangedEventArgs, UserNotificationChangedKind,
};
use windows::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::Ref;

use crate::apps::adapt_notification;
use crate::media::decode_thumbnail_stream;
use crate::state::{NotificationAccessStatus, NotificationItem, RgbaImage};
use crate::system::local_time_strings;

pub enum NotifCommand {
    Dismiss(u32),
    ClearAll,
    RetryAccess,
    #[doc(hidden)]
    ListenerChanged {
        id: u32,
        removed: bool,
    },
    #[doc(hidden)]
    Shutdown,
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

impl Drop for NotificationWorker {
    fn drop(&mut self) {
        let _ = self.tx_cmd.send(NotifCommand::Shutdown);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NotifFingerprint {
    created_at: i64,
    title: String,
    body: String,
}

pub fn has_package_identity() -> bool {
    let mut length = 0u32;
    let err = unsafe { GetCurrentPackageFullName(&mut length, None) };
    err != APPMODEL_ERROR_NO_PACKAGE
}

pub fn dump_diagnostics() -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "has_package_identity: {}", has_package_identity());
    let mut len = 0u32;
    let _ = unsafe { GetCurrentPackageFullName(&mut len, None) };
    if len > 0 {
        let mut buf = vec![0u16; len as usize];
        let _ = unsafe {
            GetCurrentPackageFullName(&mut len, Some(windows::core::PWSTR(buf.as_mut_ptr())))
        };
        let s = String::from_utf16_lossy(&buf[..buf.len().saturating_sub(1)]);
        let _ = writeln!(out, "package_full_name: {s}");
    }

    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => {
            let _ = writeln!(out, "UserNotificationListener::Current() ERR: {e:?}");
            return out;
        }
    };
    let _ = writeln!(out, "GetAccessStatus: {:?}", listener.GetAccessStatus());
    let req = listener.RequestAccessAsync().and_then(|op| op.join());
    let _ = writeln!(out, "RequestAccessAsync: {req:?}");

    let handler = TypedEventHandler::<UserNotificationListener, UserNotificationChangedEventArgs>::new(
        |_sender, _args| Ok(()),
    );
    match listener.NotificationChanged(&handler) {
        Ok(token) => {
            let _ = writeln!(out, "NotificationChanged subscribe: OK (token={token})");
            let _ = listener.RemoveNotificationChanged(token);
        }
        Err(e) => {
            let _ = writeln!(out, "NotificationChanged subscribe: ERR {e:?}");
        }
    }

    for (kind_name, kind) in [
        ("Toast", NotificationKinds::Toast),
        ("Unknown", NotificationKinds::Unknown),
    ] {
        match listener.GetNotificationsAsync(kind).and_then(|op| op.join()) {
            Ok(list) => {
                let count = list.Size().unwrap_or(0);
                let _ = writeln!(out, "\n=== GetNotificationsAsync({kind_name}) count={count} ===");
                for idx in 0..count {
                    let Ok(n) = list.GetAt(idx) else { continue };
                    let id = n.Id().ok();
                    let created = n.CreationTime().ok().map(|dt| dt.universal_time);
                    let app_info_res = n.AppInfo();
                    let _ = writeln!(out, "  [{idx}] id={id:?} created={created:?}");
                    match app_info_res {
                        Ok(ai) => {
                            let aid = ai.Id().ok().map(|s| s.to_string_lossy());
                            let aumid = ai.AppUserModelId().ok().map(|s| s.to_string_lossy());
                            let pfn = ai.PackageFamilyName().ok().map(|s| s.to_string_lossy());
                            let dname = ai
                                .DisplayInfo()
                                .ok()
                                .and_then(|d| d.DisplayName().ok())
                                .map(|s| s.to_string_lossy());
                            let _ = writeln!(
                                out,
                                "      AppInfo: display={dname:?} aumid={aumid:?} id={aid:?} pfn={pfn:?}"
                            );
                        }
                        Err(e) => {
                            let _ = writeln!(out, "      AppInfo: ERR {e:?}");
                        }
                    }
                    let (t, b) = extract_toast_text(&n);
                    let _ = writeln!(out, "      extracted: title={t:?} body={b:?}");
                }
            }
            Err(e) => {
                let _ = writeln!(out, "GetNotificationsAsync({kind_name}) ERR: {e:?}");
            }
        }
    }
    out
}

pub fn spawn_notification_worker(hwnd_raw: isize, notify_msg: u32) -> NotificationWorker {
    let (tx_cmd, rx_cmd) = channel::<NotifCommand>();
    let (tx_event, rx_event) = channel::<NotifEvent>();
    let tx_internal = tx_cmd.clone();

    thread::Builder::new()
        .name("notif-worker".to_string())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            run_notif_loop(hwnd_raw, notify_msg, tx_internal, rx_cmd, tx_event);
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

fn subscribe_listener_events(
    listener: &UserNotificationListener,
    tx_internal: &Sender<NotifCommand>,
) -> Option<i64> {
    let tx = tx_internal.clone();
    let handler =
        TypedEventHandler::<UserNotificationListener, UserNotificationChangedEventArgs>::new(
            move |_sender: Ref<UserNotificationListener>,
                  args: Ref<UserNotificationChangedEventArgs>| {
                if let Some(a) = args.as_ref()
                    && let (Ok(id), Ok(kind)) = (a.UserNotificationId(), a.ChangeKind())
                {
                    let removed = kind == UserNotificationChangedKind::Removed;
                    let _ = tx.send(NotifCommand::ListenerChanged { id, removed });
                }
                Ok(())
            },
        );
    listener.NotificationChanged(&handler).ok()
}

fn run_notif_loop(
    hwnd_raw: isize,
    notify_msg: u32,
    tx_internal: Sender<NotifCommand>,
    rx_cmd: Receiver<NotifCommand>,
    tx_event: Sender<NotifEvent>,
) {
    if !has_package_identity() {
        let _ = tx_event.send(NotifEvent::Status(
            NotificationAccessStatus::NeedsPackageIdentity,
        ));
        post_wakeup(hwnd_raw, notify_msg);
        while let Ok(cmd) = rx_cmd.recv() {
            if matches!(cmd, NotifCommand::Shutdown) {
                break;
            }
        }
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
    let mut event_token = if active {
        subscribe_listener_events(&listener, &tx_internal)
    } else {
        None
    };

    let _ = tx_event.send(NotifEvent::Status(if active {
        NotificationAccessStatus::Active
    } else {
        NotificationAccessStatus::PermissionDenied
    }));
    post_wakeup(hwnd_raw, notify_msg);

    let mut known: HashMap<u32, NotifFingerprint> = HashMap::new();
    let mut logo_cache: HashMap<String, Option<(u64, RgbaImage)>> = HashMap::new();
    let mut first_pass = true;
    let mut pending_cmds: Vec<NotifCommand> = Vec::new();

    'main: loop {
        while let Ok(cmd) = rx_cmd.try_recv() {
            pending_cmds.push(cmd);
        }

        let mut force_retry = false;
        let mut pushed_any = false;

        for cmd in pending_cmds.drain(..) {
            match cmd {
                NotifCommand::Shutdown => break 'main,
                NotifCommand::Dismiss(id) => {
                    if active {
                        let _ = listener.RemoveNotification(id);
                    }
                    known.remove(&id);
                }
                NotifCommand::ClearAll => {
                    if active {
                        let _ = listener.ClearNotifications();
                    }
                    known.clear();
                }
                NotifCommand::RetryAccess => {
                    force_retry = true;
                }
                NotifCommand::ListenerChanged { id, removed } => {
                    if !active {
                        continue;
                    }
                    if removed {
                        if known.remove(&id).is_some() {
                            let _ = tx_event.send(NotifEvent::RemovedIds(vec![id]));
                            pushed_any = true;
                        }
                    } else if let Ok(notif) = listener.GetNotification(id) {
                        // Capture live event immediately (even for short-lived transient toasts).
                        let fp = extract_fingerprint(&notif);
                        if known.get(&id) != Some(&fp) {
                            let item = build_notification_item(id, &notif, &fp, &mut logo_cache);
                            known.insert(id, fp);
                            first_pass = false;
                            if tx_event.send(NotifEvent::Added(item)).is_err() {
                                break 'main;
                            }
                            pushed_any = true;
                        }
                    }
                }
            }
        }

        if !active && (force_retry || last_retry.elapsed() >= Duration::from_secs(5)) {
            last_retry = Instant::now();
            let now_active = request_access(&listener);
            if now_active {
                active = true;
                first_pass = false;
                if event_token.is_none() {
                    event_token = subscribe_listener_events(&listener, &tx_internal);
                }
                let _ = tx_event.send(NotifEvent::Status(NotificationAccessStatus::Active));
                pushed_any = true;
            }
        }

        if active
            && let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast)
            && let Ok(list) = op.join()
        {
            let count = list.Size().unwrap_or(0);
            let mut current_ids: HashSet<u32> = HashSet::with_capacity(count as usize);

            for idx in 0..count {
                let Ok(notif) = list.GetAt(idx) else {
                    continue;
                };
                let Ok(id) = notif.Id() else {
                    continue;
                };
                current_ids.insert(id);

                let fp = extract_fingerprint(&notif);
                if known.get(&id) == Some(&fp) {
                    continue;
                }

                // On startup snapshot, record fingerprints without flooding banners.
                if first_pass {
                    known.insert(id, fp);
                    continue;
                }

                let item = build_notification_item(id, &notif, &fp, &mut logo_cache);
                known.insert(id, fp);

                if tx_event.send(NotifEvent::Added(item)).is_err() {
                    break 'main;
                }
                pushed_any = true;
            }

            // Two-way sync: remove notifications that were already cleared in Windows Action Center.
            let removed: Vec<u32> = known
                .keys()
                .copied()
                .filter(|id| !current_ids.contains(id))
                .collect();
            if !removed.is_empty() {
                for id in &removed {
                    known.remove(id);
                }
                let _ = tx_event.send(NotifEvent::RemovedIds(removed));
                pushed_any = true;
            }

            first_pass = false;
        }

        if pushed_any {
            post_wakeup(hwnd_raw, notify_msg);
        }

        let wait_dur = if active {
            Duration::from_millis(350)
        } else {
            Duration::from_millis(1500)
        };
        match rx_cmd.recv_timeout(wait_dur) {
            Ok(NotifCommand::Shutdown) => break 'main,
            Ok(cmd) => pending_cmds.push(cmd),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break 'main,
        }
    }

    if let Some(token) = event_token {
        let _ = listener.RemoveNotificationChanged(token);
    }
}

fn request_access(listener: &UserNotificationListener) -> bool {
    if matches!(
        listener.GetAccessStatus(),
        Ok(UserNotificationListenerAccessStatus::Allowed)
    ) {
        return true;
    }
    listener
        .RequestAccessAsync()
        .and_then(|op| op.join())
        .map(|s| s == UserNotificationListenerAccessStatus::Allowed)
        .unwrap_or(false)
}

fn extract_fingerprint(notif: &UserNotification) -> NotifFingerprint {
    let created_at = notif
        .CreationTime()
        .ok()
        .map(|dt| dt.universal_time)
        .unwrap_or(0);
    let (title, body) = extract_toast_text(notif);
    NotifFingerprint {
        created_at,
        title,
        body,
    }
}

fn build_notification_item(
    id: u32,
    notif: &UserNotification,
    fp: &NotifFingerprint,
    logo_cache: &mut HashMap<String, Option<(u64, RgbaImage)>>,
) -> NotificationItem {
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

    let adapted = adapt_notification(&raw_app_name, &aumid, &fp.title, &fp.body);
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

    NotificationItem {
        id,
        app: adapted.app,
        title: adapted.title,
        body: adapted.body,
        tag: adapted.tag,
        priority: adapted.priority,
        otp_code: adapted.otp_code,
        source_hwnd: None,
        source_aumid: (!aumid.is_empty()).then_some(aumid),
        time_label,
        app_logo,
        logo_id,
        is_demo: false,
        is_flash_alert: false,
        is_remote: false,
    }
}

fn extract_binding_text(binding: &NotificationBinding) -> Option<(String, String)> {
    let elements = binding.GetTextElements().ok()?;
    let count = elements.Size().unwrap_or(0);
    if count == 0 {
        return None;
    }

    let mut non_empty: Vec<String> = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(text) = elements.GetAt(i).and_then(|e| e.Text()) {
            let s = text.to_string_lossy();
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                non_empty.push(trimmed.to_string());
            }
        }
    }

    if non_empty.is_empty() {
        return None;
    }
    let title = non_empty.remove(0);
    Some((title, non_empty.join(" · ")))
}

fn extract_toast_text(notif: &UserNotification) -> (String, String) {
    let Ok(visual) = notif.Notification().and_then(|n| n.Visual()) else {
        return ("通知".to_string(), String::new());
    };

    // Prefer ToastGeneric when present and populated.
    if let Ok(name) = KnownNotificationBindings::ToastGeneric()
        && let Ok(binding) = visual.GetBinding(&name)
        && let Some(parsed) = extract_binding_text(&binding)
    {
        return parsed;
    }

    // Fallback: iterate all bindings (handles legacy Win32/Electron ToastText02 / ToastImageAndText02).
    if let Ok(bindings) = visual.Bindings() {
        let count = bindings.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(binding) = bindings.GetAt(i)
                && let Some(parsed) = extract_binding_text(&binding)
            {
                return parsed;
            }
        }
    }

    ("通知".to_string(), String::new())
}

pub fn has_bundled_sparse_package() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    dir.join("DynamicIsland.msix").exists()
}

pub fn launch_sparse_repair() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let helper = dir.join("setup-helper.ps1");
    let msix = dir.join("DynamicIsland.msix");
    if !helper.exists() || !msix.exists() {
        return false;
    }

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&helper)
        .args(["-Action", "RepairAndRestart", "-InstallDir"])
        .arg(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .is_ok()
}
