<p align="center">
  <img src="./assets/icon-master.png" width="96" alt="Dynamic Island Icon" />
</p>

<h1 align="center">Dynamic Island</h1>

<p align="center">
  An ultra-lightweight native <b>Dynamic Island</b> for Windows 10/11 built with <b>Rust</b> and <b><a href="https://github.com/microsoft/windows-rs">microsoft/windows-rs</a></b>.<br/>
  Round Grok Bot orb · Android LAN sync · One-click OTP copy · Matte Bento cards · Zero WebView.
</p>

<p align="center">
  <img src="./assets/banner.jpg" alt="Dynamic Island Hero Banner" />
</p>

[简体中文](./README.zh-CN.md)

## Real Rendered Screenshots

![Rendered UI Screenshots](./assets/screenshots-demo.png)

![Built-in Open-Source Flat App Icons](./assets/icons-preview.png)

![Morphing States](./assets/showcase-states.jpg)

## Features

- **Hardware-accelerated native rendering**: Win32 frameless topmost composition window (`WS_EX_NOREDIRECTIONBITMAP`) + **Direct3D 11 + DirectComposition + Direct2D + DirectWrite** with GPU Gaussian blur shadow (`CLSID_D2D1Shadow`) and grayscale text AA.
- **Round Grok Bot orb mascot**: Floats as a pure flat matte circular orb (`46×46`) when idle with natural blinking, gentle breathing, **global eyes-only mouse gaze tracking**, and sleepy mode after 30s idle; unread messages show only a refined breathing brand-colored light dot nestled inside the bottom rim.
- **Apple-style minimal streamlined capsules**: Ultra-slim semicircular notification banner (`332×50`), frameless expanded card with minimalist vector `×` / clear-all icons and iOS page dots, and **instant click-anywhere-outside collapse**.
- **Built-in GitHub auto-updater**: Zero-dependency WinHTTP background update check & one-click self-update from GitHub Releases (automatically matching Setup vs Portable builds).
- **Unified open-source flat app icons & adapters**: 15 crisp rounded flat icons built from **Remix Icon / IconPark / Material Design Icons** (Apache-2.0) covering **WeChat, QQ, Orca, Feishu, DingTalk, Telegram, Discord, Slack, Teams, Codex, VS Code, Chrome/browsers, Steam, Mail, and System** — plus automatic Windows `AppInfo::DisplayInfo::GetLogo` fetching for every other installed app.
- **True cross-process click-through outside the pill**: Splits rendering (`WS_EX_LAYERED | WS_EX_TRANSPARENT`) from an invisible shaped input window (`SetWindowRgn`) so clicks and hovers outside the rounded pill pass straight through to browser tabs and other apps at the OS level, with drag-ignore and 140ms idle hover dwell guards.
- **Media playback (SMTC)**: Live track title, artist, album art thumbnail (decoded via WIC), animated equalizer bars, playback progress bar, and Previous / Play-Pause / Next controls.
- **Android Phone LAN Notification Sync (Zero-Cloud + Open-Source Companion APK)**:
  - Built-in pure-Rust LAN receiver (UDP `19421` auto-discovery + TCP `19420` 6-digit pairing token auth, restricted to private LAN / Tailscale IPs);
  - Companion pure-Kotlin native Android app in [`android/`](./android/) (zero AndroidX, zero third-party deps, CI-signed release APK) with **one-tap Wi-Fi discovery**, **instant SMS OTP forwarding**, **default WeChat/QQ skip (no double popups)**, **per-app exclusion list**, and **phone battery ring** right inside the desktop Bento card;
  - The same local `/v1/notify` endpoint also accepts **AI Agent hooks** (Orca / Claude Code / Codex) by sending `"source":"agent"`.
- **OTP / Verification Code Auto-Extract & One-Click Copy**: Automatically detects 4–8 digit verification codes from SMS (via Windows Phone Link / KDE Connect), QQ, WeChat, or mail, renders crisp spaced tabular digits, and puts a one-click **Copy** pill right inside the capsule (flips to **Copied** and retracts).
- **Click Notification to Jump Straight to App**: Clicking an expanded notification card activates its source window (QQ / WeChat / Orca / Feishu / Phone Link, etc.) and clears the alert automatically.
- **Refract-Inspired Matte Bento Cards & Native HUD**:
  - Expanded status dashboard uses sleek dual matte Bento cards (circular battery ring + fat solid volume pill with **click-to-mute & scroll-wheel adjustment**), plus live **volume / mute / power HUD** capsules on hardware key presses or charger plug-in;
  - Media card samples album art dominant color for a subtle ambient tint and uses a solid white circular play/pause button;
  - Apple-style **microphone (amber) / camera (green) privacy indicator dot** tucked inside the orb rim when active.
- **Preferences & Memory Slimming**: **5 flat accent themes**, **multi-monitor Follow Cursor mode**, **Quiet mode (light dot only)**, **Launch at startup**, lazy-loaded built-in icons, and automatic idle working-set trimming.
- **Dual-channel notification & QQ / WeChat listening**:
  - **Channel 1 (Real-time Windows Toast)**: Subscribes to `UserNotificationListener::NotificationChanged` for near-zero-latency capture, parses both `ToastGeneric` and legacy Win32/Electron templates (`ToastText02` / `ToastImageAndText02`), and re-triggers banners on same-ID content updates.
  - **Channel 2 (Zero-injection taskbar-flash fallback)**: Uses official Win32 `RegisterShellHookWindow` (`HSHELL_FLASH`, works even in Portable mode) to detect new messages from **QQ / QQNT / TIM / WeChat 4.x (`Weixin.exe`) / Feishu / DingTalk / Telegram / Discord / Slack / Teams / Orca** even when Windows Toast banners aren't emitted — with automatic Toast deduplication and auto-dismiss when you focus the chat window.
- **Status overview**: Current time, date, battery/charging status, master volume, explicit "No new messages" status, and crisp 1.6s auto-collapse after cursor leaves.
- **Fullscreen auto-hide**: Automatically slides away during fullscreen games, videos, or presentations (`SHQueryUserNotificationState`).
- **System tray icon**: Quick toggles for expand/collapse, clear all notifications, jump to Windows Notification / Do Not Disturb settings, auto-update check, fullscreen auto-hide, media tracking, and exit.
- **Per-Monitor DPI v2 aware**.

## Architecture

Only **one** crate dependency: [`windows`](https://crates.io/crates/windows) (`windows-rs`).

```text
src/
├── main.rs            # Single-instance mutex, COM init, entry point
├── apps.rs            # App adapters (WeChat, QQ, Orca, Feishu, DingTalk, Telegram, Discord, Codex, etc.)
├── spring.rs          # Damped spring physics & pill hit-test geometry
├── state.rs           # Shared state machine & Grok Bot blink/gaze animations
├── renderer.rs        # D3D11 + DirectComposition + Direct2D + vector brand badges
├── window.rs          # Win32 overlay window, VSync frame loop, tray menu
├── media.rs           # Background SMTC media worker + WIC thumbnail decode
├── notifications.rs   # Background UserNotificationListener two-way sync worker
├── updater.rs         # Native WinHTTP GitHub Releases auto-updater worker
└── system.rs          # Fullscreen, battery, volume, and local clock probes
```

## Download & Install

Grab the latest release from [**GitHub Releases**](https://github.com/kumopixel-studio/dynamic-island/releases):

- **`DynamicIsland-v0.5.4-x64-Setup.exe`** *(Recommended — GUI Installer)*: One-click Inno Setup wizard with custom install directory picker, optional desktop shortcut & launch-at-startup, automatic Sparse Package notification registration (with stale-package cleanup), Private-network firewall rules, and standard Windows Apps & Features uninstaller.
- **`DynamicIsland-v0.5.4-x64-Setup.zip`**: Scripted archive kept for compatibility with the built-in updater in older versions.
- **`DynamicIsland-v0.5.4-x64-portable.zip`**: Zero-install portable single executable.
- **`DynamicIsland-Bridge-v0.5.4.apk`** *(Android companion app)*: Built & signed in CI with a persistent release keystore; **includes automatic startup update checking, manual check, and in-app APK download & install** (upgrading from `v0.5.0` requires uninstalling once before future seamless in-place updates). Connect your Android phone to the same Wi-Fi, grant **Notification Access** and **Direct SMS Forwarding**, click **Auto-scan LAN**, enter the 6-digit pairing code from Tray → **手机同步 (Android)**, and optionally tap **Send Test OTP** to verify end-to-end delivery.

### Xiaomi HyperOS / Android 13–15 Unlock Guide

Sideloaded APKs on Android 13+ / Xiaomi HyperOS show **"Restricted setting"** on Notification Access and redact OTP codes from `NotificationListenerService`. v0.5.0 adds a guided 3-step unlock wizard and a direct `SmsReceiver`:

1. Tap **② Open Notification Access** once to trigger the restricted-setting prompt.
2. Return and tap **① Open App Info** → `⋮` menu (or bottom) → **Allow restricted settings**.
3. Go back to **② Open Notification Access** and toggle it on.
4. Tap **③ Grant Direct SMS Forwarding** (and on Xiaomi, enable **Service / Notification SMS** under MIUI Permission Manager) plus **Ignore battery optimization**.
5. If your HyperOS build hides the `⋮` menu, unlock via ADB (one-tap copy inside the app):
   ```powershell
   adb shell appops set com.kumopixel.dynamicislandbridge ACCESS_RESTRICTED_SETTINGS allow
   adb shell cmd notification allow_listener com.kumopixel.dynamicislandbridge/com.kumopixel.dynamicislandbridge.IslandNotificationListener
   ```

### Windows SmartScreen & Code Signing

- Binaries embed full PE `VS_VERSION_INFO` metadata and are SHA-256 Authenticode-signed in CI (`dynamic-island.exe`, `DynamicIsland.msix`, and `Setup.exe`).
- When built without a commercial certificate secret, self-signed builds still trigger Windows SmartScreen for first-time downloaders (`More info → Run anyway`). Verify integrity with `SHA256SUMS.txt` or build from source.
- Maintainers can supply `WINDOWS_CERT_PFX_B64`, `WINDOWS_CERT_PASSWORD`, and `WINDOWS_CERT_PUBLISHER` repository Secrets for timestamped trusted signing; official long-term options to eliminate SmartScreen are **Microsoft Store**, **SignPath Foundation** (free OSS signing), or **Azure Trusted Signing / OV-EV** + Microsoft WDSI false-positive submission.

> Note: Production release builds contain **no** demo/test menu items.

## Build & Run

Requires Windows 10/11 and Rust (MSVC toolchain).

```powershell
cargo test
cargo build --release
```

The release binary is compiled as a single stripped executable (~300 KB) in `target\release\dynamic-island.exe`.

## Enabling Full Windows Toast Notification Takeover (Sparse Package)

Windows requires apps calling `UserNotificationListener` to have a **Package Identity** and user consent. When run as a plain unpackaged `.exe`, Dynamic Island gracefully falls back while still providing media controls, system status, animations, and taskbar-flash alerts for QQ/WeChat/IM apps.

Full two-way sync is built in (real-time `NotificationChanged` event + snapshot sync, multi-message `‹ 1 / N ›` pagination, single dismiss, clear-all, and automatic removal when dismissed in Windows Action Center). To enable real system notifications locally:

1. In an **elevated (Administrator) PowerShell**, run:
   ```powershell
   .\packaging\register-sparse.ps1 -Build
   ```
   This compiles with `--features sparse-package` (embedding `packaging/app.msix.manifest`), creates & trusts a self-signed dev certificate, packs & signs `DynamicIsland.msix`, and registers the Sparse Package pointing at `target\release`.
   (You can also run `.\packaging\register-sparse.ps1 -PackOnly` without elevation to just pack & sign.)
2. Launch `target\release\dynamic-island.exe` and allow notification access when prompted.
3. **QQ / WeChat notification tip:**
   - For full QQ sender names & message previews, make sure system message notifications are enabled in **QQ Settings → 消息通知** and **QQ** is enabled in **Windows Settings → System → Notifications**.
   - Even if QQ system banners are disabled — or for **WeChat 4.x (`Weixin.exe`)** which uses taskbar flashing instead of Windows Toasts — Dynamic Island automatically surfaces new message alerts via its taskbar-flash listener.
4. **Avoid duplicate bottom-right banners:** Windows does not expose a public API to suppress other apps' native Toast popups directly. Right-click the tray icon → **打开勿扰 / 专注模式设置** and turn on Do Not Disturb / Focus (or disable only the toast banner while keeping Notification Center enabled per app) so notifications still flow into Dynamic Island.

## License

[MIT](./LICENSE) © 2026 KumoPixel Studio
