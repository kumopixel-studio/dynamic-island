//! Lightweight Windows system probes: fullscreen state, battery, volume, local clock.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};

use crate::state::SystemSnapshot;

pub fn query_system_snapshot() -> SystemSnapshot {
    let (battery_percent, charging) = query_battery();
    let (volume_percent, muted) = query_master_volume().unwrap_or((50, false));
    let fullscreen_active = query_fullscreen_active();

    SystemSnapshot {
        volume_percent,
        muted,
        battery_percent,
        charging,
        fullscreen_active,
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

pub fn query_master_volume() -> Option<(u8, bool)> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_INPROC_SERVER, None).ok()?;
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some(((level * 100.0).round().clamp(0.0, 100.0) as u8, muted))
    }
}

pub fn local_time_strings() -> (String, String) {
    let st = unsafe { GetLocalTime() };
    let time = format!("{:02}:{:02}", st.wHour, st.wMinute);
    let weekday = match st.wDayOfWeek {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    };
    let date = format!("{weekday}, {:02}-{:02}", st.wMonth, st.wDay);
    (time, date)
}
