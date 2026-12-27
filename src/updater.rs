//! Zero-dependency native Windows GitHub Releases auto-updater using WinHTTP.

use std::ffi::c_void;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, PCWSTR};

use crate::notifications::has_package_identity;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_API_URL: &str =
    "https://api.github.com/repos/kumopixel-studio/dynamic-island/releases/latest";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading(String),
    Failed(String),
}

pub enum UpdateCommand {
    CheckNow,
    DownloadAndInstall(UpdateInfo),
}

pub enum UpdateEvent {
    StateChanged(UpdateState),
    ReadyToRestart,
}

pub struct UpdaterWorker {
    pub tx_cmd: Sender<UpdateCommand>,
    pub rx_event: Receiver<UpdateEvent>,
}

pub fn spawn_updater_worker(hwnd_raw: isize, notify_msg: u32) -> UpdaterWorker {
    let (tx_cmd, rx_cmd) = channel::<UpdateCommand>();
    let (tx_event, rx_event) = channel::<UpdateEvent>();

    thread::Builder::new()
        .name("updater-worker".to_string())
        .spawn(move || {
            run_updater_loop(hwnd_raw, notify_msg, rx_cmd, tx_event);
        })
        .expect("failed to spawn updater worker thread");

    UpdaterWorker { tx_cmd, rx_event }
}

fn post_wakeup(hwnd_raw: isize, notify_msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_raw as _)), notify_msg, WPARAM(0), LPARAM(0));
    }
}

fn send_state(
    tx: &Sender<UpdateEvent>,
    hwnd_raw: isize,
    notify_msg: u32,
    state: UpdateState,
) -> bool {
    if tx.send(UpdateEvent::StateChanged(state)).is_err() {
        return false;
    }
    post_wakeup(hwnd_raw, notify_msg);
    true
}

fn run_updater_loop(
    hwnd_raw: isize,
    notify_msg: u32,
    rx_cmd: Receiver<UpdateCommand>,
    tx_event: Sender<UpdateEvent>,
) {
    // Wait briefly after startup before doing the first silent check so boot stays instant.
    match rx_cmd.recv_timeout(Duration::from_secs(6)) {
        Ok(cmd) => handle_cmd(cmd, hwnd_raw, notify_msg, &tx_event),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            check_latest(hwnd_raw, notify_msg, &tx_event, true);
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
    }

    // Periodic silent check every 6 hours + immediate response to manual commands.
    loop {
        match rx_cmd.recv_timeout(Duration::from_secs(6 * 3600)) {
            Ok(cmd) => handle_cmd(cmd, hwnd_raw, notify_msg, &tx_event),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                check_latest(hwnd_raw, notify_msg, &tx_event, true);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn handle_cmd(
    cmd: UpdateCommand,
    hwnd_raw: isize,
    notify_msg: u32,
    tx_event: &Sender<UpdateEvent>,
) {
    match cmd {
        UpdateCommand::CheckNow => {
            let _ = send_state(tx_event, hwnd_raw, notify_msg, UpdateState::Checking);
            check_latest(hwnd_raw, notify_msg, tx_event, false);
        }
        UpdateCommand::DownloadAndInstall(info) => {
            let _ = send_state(
                tx_event,
                hwnd_raw,
                notify_msg,
                UpdateState::Downloading(info.version.clone()),
            );
            match download_and_launch_installer(&info) {
                Ok(()) => {
                    let _ = tx_event.send(UpdateEvent::ReadyToRestart);
                    post_wakeup(hwnd_raw, notify_msg);
                }
                Err(msg) => {
                    let _ = send_state(tx_event, hwnd_raw, notify_msg, UpdateState::Failed(msg));
                }
            }
        }
    }
}

fn check_latest(
    hwnd_raw: isize,
    notify_msg: u32,
    tx_event: &Sender<UpdateEvent>,
    silent: bool,
) {
    let headers = "Accept: application/vnd.github+json\r\n";
    let body = match winhttp_get(GITHUB_API_URL, Some(headers), 512 * 1024) {
        Ok(bytes) => bytes,
        Err(err) => {
            if !silent {
                let _ = send_state(tx_event, hwnd_raw, notify_msg, UpdateState::Failed(err));
            }
            return;
        }
    };

    let Ok(json) = std::str::from_utf8(&body) else {
        if !silent {
            let _ = send_state(
                tx_event,
                hwnd_raw,
                notify_msg,
                UpdateState::Failed("响应格式无效".to_string()),
            );
        }
        return;
    };

    let prefer_setup = has_package_identity();
    if let Some(info) = parse_release_json(json, prefer_setup) {
        if is_newer_version(&info.version, CURRENT_VERSION) {
            let _ = send_state(
                tx_event,
                hwnd_raw,
                notify_msg,
                UpdateState::Available(info),
            );
        } else if !silent {
            let _ = send_state(tx_event, hwnd_raw, notify_msg, UpdateState::UpToDate);
        }
    } else if !silent {
        let _ = send_state(
            tx_event,
            hwnd_raw,
            notify_msg,
            UpdateState::Failed("未找到可用版本".to_string()),
        );
    }
}

fn download_and_launch_installer(info: &UpdateInfo) -> Result<(), String> {
    let bytes = winhttp_get(&info.download_url, None, 32 * 1024 * 1024)?;
    // Verify ZIP magic header `PK\x03\x04`.
    if bytes.len() < 4 || &bytes[..4] != b"PK\x03\x04" {
        return Err("下载的安装包格式无效".to_string());
    }

    let update_dir = std::env::temp_dir().join("DynamicIsland-Update");
    fs::create_dir_all(&update_dir).map_err(|_| "无法创建临时目录".to_string())?;
    let zip_path = update_dir.join("release.zip");
    fs::write(&zip_path, &bytes).map_err(|_| "写入安装包失败".to_string())?;

    let current_exe = std::env::current_exe().map_err(|_| "无法定位当前程序路径".to_string())?;
    let exe_dir = current_exe
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| "无法定位安装目录".to_string())?;

    let script_path = update_dir.join("apply-update.ps1");
    let pid = std::process::id();
    let is_packaged = if has_package_identity() { "$true" } else { "$false" };

    let script = format!(
        r#"param()
$ErrorActionPreference = 'SilentlyContinue'
$pidToWait = {pid}
$zipPath   = '{zip}'
$unpackDir = '{unpack}'
$exeDir    = '{exe_dir}'
$targetExe = '{target_exe}'
$packaged  = {is_packaged}

try {{
    Wait-Process -Id $pidToWait -Timeout 10
}} catch {{}}
Start-Sleep -Milliseconds 350

if (Test-Path $unpackDir) {{ Remove-Item $unpackDir -Recurse -Force }}
Expand-Archive -Path $zipPath -DestinationPath $unpackDir -Force

$newExe = Get-ChildItem -Path $unpackDir -Filter 'dynamic-island.exe' -Recurse | Select-Object -First 1
if ($newExe) {{
    for ($i = 0; $i -lt 10; $i++) {{
        try {{
            Copy-Item -Path $newExe.FullName -Destination $targetExe -Force -ErrorAction Stop
            break
        }} catch {{
            Start-Sleep -Milliseconds 300
        }}
    }}
}}

if ($packaged) {{
    $msix = Get-ChildItem -Path $unpackDir -Filter '*.msix' -Recurse | Select-Object -First 1
    if ($msix) {{
        $destMsix = Join-Path $exeDir $msix.Name
        Copy-Item -Path $msix.FullName -Destination $destMsix -Force
        Add-AppxPackage -Path $destMsix -ExternalLocation $exeDir -ForceApplicationShutdown
    }}
}}

if (Test-Path $targetExe) {{
    Start-Process -FilePath $targetExe
}}
"#,
        pid = pid,
        zip = escape_ps_single(&zip_path.to_string_lossy()),
        unpack = escape_ps_single(&update_dir.join("unpacked").to_string_lossy()),
        exe_dir = escape_ps_single(&exe_dir.to_string_lossy()),
        target_exe = escape_ps_single(&current_exe.to_string_lossy()),
        is_packaged = is_packaged,
    );

    fs::write(&script_path, script).map_err(|_| "写入更新脚本失败".to_string())?;

    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "无法启动更新程序".to_string())?;

    Ok(())
}

fn escape_ps_single(s: &str) -> String {
    s.replace('\'', "''")
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn winhttp_get(
    url: &str,
    extra_headers: Option<&str>,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let (host, port, path) =
        parse_https_url(url).ok_or_else(|| "无效的更新地址".to_string())?;

    unsafe {
        let agent = HSTRING::from(format!("dynamic-island/{CURRENT_VERSION}"));
        let session = WinHttpHandle(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("网络初始化失败".to_string());
        }

        // Follow HTTPS redirects (needed for GitHub Release asset downloads).
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS.to_ne_bytes();
        let _ = WinHttpSetOption(
            Some(session.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy),
        );

        let host_w = HSTRING::from(host);
        let connect = WinHttpHandle(WinHttpConnect(session.0, &host_w, port, 0));
        if connect.0.is_null() {
            return Err("无法连接 GitHub".to_string());
        }

        let verb = HSTRING::from("GET");
        let path_w = HSTRING::from(path);
        let request = WinHttpHandle(WinHttpOpenRequest(
            connect.0,
            &verb,
            &path_w,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err("创建请求失败".to_string());
        }

        let headers_wide: Option<Vec<u16>> =
            extra_headers.map(|h| h.encode_utf16().collect());
        WinHttpSendRequest(
            request.0,
            headers_wide.as_deref(),
            None,
            0,
            0,
            0,
        )
        .map_err(|_| "网络请求发送失败".to_string())?;

        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|_| "等待服务器响应失败".to_string())?;

        let mut out = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut avail)
                .map_err(|_| "读取响应失败".to_string())?;
            if avail == 0 {
                break;
            }
            if out.len().saturating_add(avail as usize) > max_bytes {
                return Err("下载文件超出大小限制".to_string());
            }
            let start = out.len();
            out.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                out[start..].as_mut_ptr().cast(),
                avail,
                &mut read,
            )
            .map_err(|_| "读取数据失败".to_string())?;
            out.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        Ok(out)
    }
}

pub fn parse_https_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok()?),
        None => (authority, 443),
    };
    if host.is_empty() {
        return None;
    }
    Some((host.to_string(), port, path.to_string()))
}

pub fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn parse_release_json(json: &str, prefer_setup: bool) -> Option<UpdateInfo> {
    let tag = extract_json_string(json, "tag_name")?;
    let urls = extract_all_json_strings(json, "browser_download_url");
    let chosen = if prefer_setup {
        urls.iter()
            .find(|u| u.to_ascii_lowercase().contains("setup") && u.ends_with(".zip"))
            .or_else(|| urls.iter().find(|u| u.ends_with(".zip")))
    } else {
        urls.iter()
            .find(|u| u.to_ascii_lowercase().contains("portable") && u.ends_with(".zip"))
            .or_else(|| urls.iter().find(|u| u.ends_with(".zip")))
    };

    let download_url = chosen?.clone();
    Some(UpdateInfo {
        version: tag,
        download_url,
    })
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    extract_all_json_strings(json, key).into_iter().next()
}

fn extract_all_json_strings(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let mut results = Vec::new();
    let mut cursor = 0;

    while let Some(pos) = json[cursor..].find(&needle) {
        let after_key = cursor + pos + needle.len();
        let rest = &json[after_key..];
        let trimmed = rest.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            cursor = after_key;
            continue;
        };
        let val_start = after_colon.trim_start();
        if let Some(quoted) = val_start.strip_prefix('"') {
            let mut out = String::new();
            let mut escaped = false;
            let mut end_offset = 0;
            for (i, ch) in quoted.char_indices() {
                if escaped {
                    match ch {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        other => out.push(other),
                    }
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    end_offset = i + 1;
                    break;
                } else {
                    out.push(ch);
                }
            }
            if end_offset > 0 {
                results.push(out);
                cursor = after_key + (rest.len() - quoted.len()) + end_offset;
                continue;
            }
        }
        cursor = after_key;
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.2.0", "0.2.0"));
        assert!(!is_newer_version("v0.1.9", "0.2.0"));
    }

    #[test]
    fn parses_https_url_and_release_json() {
        let (h, p, path) =
            parse_https_url("https://api.github.com/repos/kumopixel-studio/dynamic-island/releases/latest")
                .unwrap();
        assert_eq!(h, "api.github.com");
        assert_eq!(p, 443);
        assert_eq!(path, "/repos/kumopixel-studio/dynamic-island/releases/latest");

        let sample = r#"{
          "tag_name": "v0.3.0",
          "html_url": "https://github.com/kumopixel-studio/dynamic-island/releases/tag/v0.3.0",
          "assets": [
            {"browser_download_url": "https://github.com/kumopixel-studio/dynamic-island/releases/download/v0.3.0/DynamicIsland-v0.3.0-x64-portable.zip"},
            {"browser_download_url": "https://github.com/kumopixel-studio/dynamic-island/releases/download/v0.3.0/DynamicIsland-v0.3.0-x64-Setup.zip"}
          ]
        }"#;
        let setup = parse_release_json(sample, true).unwrap();
        assert_eq!(setup.version, "v0.3.0");
        assert!(setup.download_url.contains("Setup.zip"));

        let portable = parse_release_json(sample, false).unwrap();
        assert!(portable.download_url.contains("portable.zip"));
    }
}
