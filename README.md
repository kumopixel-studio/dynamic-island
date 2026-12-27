# Dynamic Island

An ultra-lightweight native **Dynamic Island** for Windows 10/11 built with **Rust** and **[microsoft/windows-rs](https://github.com/microsoft/windows-rs)** — zero WebView, zero runtime dependencies, single executable.

[简体中文](./README.zh-CN.md)

## Features

- **Hardware-accelerated native rendering**: Win32 frameless topmost composition window (`WS_EX_NOREDIRECTIONBITMAP`) + **Direct3D 11 + DirectComposition + Direct2D + DirectWrite**.
- **Spring physics animations**: Smooth 60/120fps morphing between compact, media, notification banner, and expanded states. Sleeps at ~0% CPU when settled.
- **Click-through outside the pill**: Dynamic `WM_NCHITTEST` hit-testing lets clicks outside the rounded pill pass straight through to apps underneath.
- **Media playback (SMTC)**: Live track title, artist, album art thumbnail (decoded via WIC), animated equalizer bars, playback progress bar, and Previous / Play-Pause / Next controls.
- **System notification listener**: Supports Windows Toast notifications via `UserNotificationListener` when given a Package Identity (Sparse Package template included in [`packaging/`](./packaging/)).
- **Status overview**: Current time, date, battery/charging status, master volume, and notification listener status.
- **Fullscreen auto-hide**: Automatically slides away during fullscreen games, videos, or presentations (`SHQueryUserNotificationState`).
- **System tray icon**: Quick toggles for expand/collapse, test notification preview, fullscreen auto-hide, media tracking, and exit.
- **Per-Monitor DPI v2 aware**.

## Architecture

Only **one** crate dependency: [`windows`](https://crates.io/crates/windows) (`windows-rs`).

```text
src/
├── main.rs            # Single-instance mutex, COM init, entry point
├── spring.rs          # Damped spring physics & pill hit-test geometry
├── state.rs           # Shared island state machine & view transitions
├── renderer.rs        # D3D11 + DirectComposition + Direct2D + DirectWrite
├── window.rs          # Win32 overlay window, timers, tray menu
├── media.rs           # Background SMTC media worker + WIC thumbnail decode
├── notifications.rs   # Background UserNotificationListener worker
└── system.rs          # Fullscreen, battery, volume, and local clock probes
```

## Build & Run

Requires Windows 10/11 and Rust (MSVC toolchain).

```powershell
cargo test
cargo run --release
```

The release binary is compiled as a single stripped executable (~258 KB) in `target\release\dynamic-island.exe`.

> **Tip:** Right-click the tray icon and choose **发送测试通知** (Show Test Notification) to immediately preview the Dynamic Island notification banner and expanded view.

## Enabling Real Windows Toast Notifications (Sparse Package)

Windows requires apps calling `UserNotificationListener` to have a **Package Identity** and user consent. When run as a plain unpackaged `.exe`, Dynamic Island gracefully skips toast listening and still provides media controls, system status, animations, and demo notifications.

To enable system toast notifications locally:

1. Build the release binary:
   ```powershell
   cargo build --release
   ```
2. Run the helper script (creates a self-signed dev certificate, packs `packaging/AppxManifest.xml`, signs it, and registers the Sparse Package pointing at `target\release`):
   ```powershell
   .\packaging\register-sparse.ps1
   ```
3. Uncomment the `<msix ... />` block in [`packaging/app.manifest`](./packaging/app.manifest) and rebuild `cargo build --release`.
4. Launch `dynamic-island.exe` and accept the Windows notification access prompt.

## License

[MIT](./LICENSE) © 2026 KumoPixel Studio
