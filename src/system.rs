//! Lightweight Windows system probes and actions: fullscreen state, battery,
//! master volume control, clipboard copy, mic/cam privacy indicators, autostart,
//! idle working-set trimming, and local clock.

use windows::Win32::Foundation::{HANDLE, HGLOBAL, ERROR_SUCCESS};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, KEY_WRITE, REG_OPTION_NON_VOLATILE,
    REG_QWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW,
    RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::core::{HSTRING, PWSTR, w};

use crate::state::SystemSnapshot;

const CF_UNICODETEXT_U32: u32 = 13;
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE_NAME: &str = "DynamicIsland";

pub fn query_system_snapshot() -> SystemSnapshot {
    let (battery_percent, charging) = query_battery();
    let (volume_percent, muted) = query_master_volume().unwrap_or((50, false));
    let fullscreen_active = query_fullscreen_active();
    let (mic_active, cam_active) = query_privacy_active();

    SystemSnapshot {
        volume_percent,
        muted,
        battery_percent,
        charging,
        fullscreen_active,
        mic_active,
        cam_active,
    }
}

pub fn query_fullscreen_active() -> bool {
    let state = unsafe { SHQueryUserNotificationState() };
    matches!(
        state,
        Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_BUSY)
    )
}

pub fn query_battery() -> (Option<u8>, bool) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return (None, false);
    }
    // 128 indicates no system battery (desktop PC); 255 indicates unknown.
    let percent = if status.BatteryFlag & 128 != 0 || status.BatteryLifePercent == 255 {
        None
    } else {
        Some(status.BatteryLifePercent.min(100))
    };
    let charging = status.ACLineStatus == 1 && (status.BatteryFlag & 8 != 0 || percent.is_some());
    (percent, charging)
}

unsafe fn default_volume_endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        device.Activate(CLSCTX_INPROC_SERVER, None).ok()
    }
}

pub fn query_master_volume() -> Option<(u8, bool)> {
    unsafe {
        let endpoint = default_volume_endpoint()?;
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some(((level * 100.0).round().clamp(0.0, 100.0) as u8, muted))
    }
}

pub fn set_master_volume_percent(percent: u8) -> Option<u8> {
    let clamped = percent.min(100);
    unsafe {
        let endpoint = default_volume_endpoint()?;
        endpoint
            .SetMasterVolumeLevelScalar(clamped as f32 / 100.0, std::ptr::null())
            .ok()?;
        if clamped > 0 {
            let _ = endpoint.SetMute(false, std::ptr::null());
        }
        Some(clamped)
    }
}

pub fn adjust_master_volume(delta_percent: i32) -> Option<(u8, bool)> {
    let (current, _muted) = query_master_volume()?;
    let new_pct = (current as i32 + delta_percent).clamp(0, 100) as u8;
    let applied = set_master_volume_percent(new_pct)?;
    if applied == 0 {
        unsafe {
            if let Some(ep) = default_volume_endpoint() {
                let _ = ep.SetMute(true, std::ptr::null());
            }
        }
    }
    Some((applied, applied == 0))
}

pub fn toggle_master_mute() -> Option<(u8, bool)> {
    unsafe {
        let endpoint = default_volume_endpoint()?;
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        let next = !muted;
        endpoint.SetMute(next, std::ptr::null()).ok()?;
        Some(((level * 100.0).round().clamp(0.0, 100.0) as u8, next))
    }
}

pub fn copy_text_to_clipboard(text: &str) -> bool {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let mut ok = false;
        if EmptyClipboard().is_ok()
            && let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len)
        {
            let ptr = GlobalLock(hmem);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
                let _ = GlobalUnlock(hmem);
                if SetClipboardData(CF_UNICODETEXT_U32, Some(HANDLE(hmem.0))).is_ok() {
                    ok = true;
                } else {
                    let _ = windows::Win32::Foundation::GlobalFree(Some(HGLOBAL(hmem.0)));
                }
            } else {
                let _ = windows::Win32::Foundation::GlobalFree(Some(HGLOBAL(hmem.0)));
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

/// Checks Windows CapabilityAccessManager registry timestamps to detect active mic / camera usage.
pub fn query_privacy_active() -> (bool, bool) {
    (
        is_capability_in_use(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"),
        is_capability_in_use(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam"),
    )
}

fn is_capability_in_use(base_path: &str) -> bool {
    if check_consent_children(base_path, true) {
        return true;
    }
    let non_packaged = format!(r"{base_path}\NonPackaged");
    check_consent_children(&non_packaged, false)
}

fn check_consent_children(subkey_path: &str, skip_non_packaged: bool) -> bool {
    unsafe {
        let mut hbase = HKEY::default();
        let path_w = HSTRING::from(subkey_path);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &path_w, None, KEY_READ, &mut hbase) != ERROR_SUCCESS {
            return false;
        }

        let mut in_use = false;
        let mut index = 0u32;
        let mut name_buf = [0u16; 260];
        loop {
            let mut name_len = name_buf.len() as u32;
            let err = RegEnumKeyExW(
                hbase,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            );
            if err != ERROR_SUCCESS {
                break;
            }
            index += 1;
            let child = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if skip_non_packaged && child.eq_ignore_ascii_case("NonPackaged") {
                continue;
            }

            let mut hchild = HKEY::default();
            let child_w = HSTRING::from(&child);
            if RegOpenKeyExW(hbase, &child_w, None, KEY_READ, &mut hchild) == ERROR_SUCCESS {
                let start = query_reg_u64(hchild, w!("LastUsedTimeStart")).unwrap_or(0);
                let stop = query_reg_u64(hchild, w!("LastUsedTimeStop")).unwrap_or(1);
                let _ = RegCloseKey(hchild);
                if start > 0 && stop == 0 {
                    in_use = true;
                    break;
                }
            }
        }

        let _ = RegCloseKey(hbase);
        in_use
    }
}

unsafe fn query_reg_u64(hkey: HKEY, value_name: windows::core::PCWSTR) -> Option<u64> {
    let mut data: u64 = 0;
    let mut data_len = std::mem::size_of::<u64>() as u32;
    let mut val_type = REG_VALUE_TYPE::default();
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut val_type),
            Some(&mut data as *mut u64 as *mut u8),
            Some(&mut data_len),
        )
    };
    if err == ERROR_SUCCESS && val_type == REG_QWORD && data_len == 8 {
        Some(data)
    } else {
        None
    }
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey_w = HSTRING::from(RUN_SUBKEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey_w, None, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let val_w = HSTRING::from(AUTOSTART_VALUE_NAME);
        let mut data_len = 0u32;
        let err = RegQueryValueExW(hkey, &val_w, None, None, None, Some(&mut data_len));
        let _ = RegCloseKey(hkey);
        err == ERROR_SUCCESS && data_len > 2
    }
}

pub fn set_autostart_enabled(enabled: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey_w = HSTRING::from(RUN_SUBKEY);
        let val_w = HSTRING::from(AUTOSTART_VALUE_NAME);
        if enabled {
            let Ok(exe) = std::env::current_exe() else {
                return false;
            };
            let cmd = format!("\"{}\"", exe.display());
            let mut wide: Vec<u16> = cmd.encode_utf16().collect();
            wide.push(0);
            let bytes = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * std::mem::size_of::<u16>(),
            );

            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &subkey_w,
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            ) != ERROR_SUCCESS
            {
                return false;
            }
            let err = RegSetValueExW(hkey, &val_w, None, REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
            err == ERROR_SUCCESS
        } else {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey_w, None, KEY_SET_VALUE, &mut hkey)
                != ERROR_SUCCESS
            {
                return true;
            }
            let _ = RegDeleteValueW(hkey, &val_w);
            let _ = RegCloseKey(hkey);
            true
        }
    }
}

/// Hints Windows to reclaim cold startup pages while the island rests idle.
pub fn trim_idle_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn local_time_strings() -> (String, String) {
    let st = unsafe { GetLocalTime() };
    let time = format!("{:02}:{:02}", st.wHour, st.wMinute);
    let weekday = match st.wDayOfWeek {
        0 => "周日",
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        _ => "周六",
    };
    let date = format!("{}月{}日 {weekday}", st.wMonth, st.wDay);
    (time, date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_and_snapshot_probes_succeed() {
        let (_mic, _cam) = query_privacy_active();
        let snap = query_system_snapshot();
        assert!(snap.volume_percent <= 100);
    }
}
