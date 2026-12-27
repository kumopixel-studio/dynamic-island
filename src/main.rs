#![windows_subsystem = "windows"]

mod apps;
mod media;
mod notifications;
mod renderer;
mod spring;
mod state;
mod system;
mod window;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

fn main() {
    unsafe {
        // Prevent launching duplicate overlay instances.
        let _mutex = CreateMutexW(None, false, w!("Local\\KumoPixelDynamicIslandSingleton"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = window::run();
        CoUninitialize();
    }
}
