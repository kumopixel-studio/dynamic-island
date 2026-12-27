#![windows_subsystem = "windows"]

mod apps;
mod config;
mod media;
mod notifications;
mod phone_sync;
mod renderer;
mod spring;
mod state;
mod system;
mod updater;
mod window;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

fn install_panic_logger() {
    std::panic::set_hook(Box::new(|info| {
        let mut msg = format!("PANIC: {info}\n");
        if let Some(loc) = info.location() {
            msg.push_str(&format!("LOCATION: {}:{}:{}\n", loc.file(), loc.line(), loc.column()));
        }
        let path = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("DynamicIsland")
            .join("panic.log");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, msg);
    }));
}

fn main() {
    install_panic_logger();

    if std::env::args().any(|a| a == "--diag") {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let report = notifications::dump_diagnostics();
        let path = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("DynamicIsland")
            .join("diag.txt");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, report);
        unsafe {
            CoUninitialize();
        }
        return;
    }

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
