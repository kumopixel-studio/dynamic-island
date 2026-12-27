# Dynamic Island（Windows 原生灵动岛）

基于 **Rust** 与 **[microsoft/windows-rs](https://github.com/microsoft/windows-rs)** 打造的极轻量 Windows 10/11 原生灵动岛。无 WebView、无运行时依赖、单文件分发。

[English](./README.md)

## 特性

- **硬件加速原生渲染**：Win32 无边框置顶合成窗口（`WS_EX_NOREDIRECTIONBITMAP`）+ **Direct3D 11 + DirectComposition + Direct2D + DirectWrite**。
- **弹簧物理动画**：在空闲、媒体播放、通知横幅、展开面板之间丝滑变形；动画静止后自动销毁高频定时器，空闲几乎 0% CPU。
- **胶囊外鼠标穿透**：通过动态 `WM_NCHITTEST` 精确判断圆角胶囊范围，胶囊外的所有点击直接穿透到下方窗口。
- **媒体控制（SMTC）**：实时读取系统媒体会话的歌名、歌手、封面缩略图（WIC 解码）、播放进度条，支持动画频谱和上一首 / 播放暂停 / 下一首控制。
- **系统通知监听**：支持通过 `UserNotificationListener` 读取和清除 Windows Toast 通知（仓库内已提供 [`packaging/`](./packaging/) 稀疏包模板）。
- **状态面板**：展开查看当前时间、日期、电池/充电状态、系统音量与通知监听状态。
- **全屏自动隐藏**：打游戏、看视频或演示文稿时自动向上收起隐藏（`SHQueryUserNotificationState`）。
- **系统托盘菜单**：支持快速展开/收起、触发测试通知预览、开关全屏自动隐藏、开关媒体追踪与退出。
- **Per-Monitor DPI v2 高分屏适配**。

## 目录结构

仅依赖 **一个** crate：[`windows`](https://crates.io/crates/windows)（`windows-rs`）。

```text
src/
├── main.rs            # 单实例互斥锁、COM 初始化与入口
├── apps.rs            # 主流应用通知适配（微信/QQ/Orca/飞书/钉钉/Telegram/Discord/Codex 等）
├── spring.rs          # 阻尼弹簧物理引擎与命中测试几何计算
├── state.rs           # 灵动岛状态机与 Grok Bot 眨眼/微表情动画
├── renderer.rs        # D3D11 + DirectComposition + Direct2D 渲染与矢量品牌图标
├── window.rs          # Win32 置顶透明窗口、VSync 帧循环与系统托盘菜单
├── media.rs           # 后台 SMTC 媒体监听线程 + WIC 封面解码
├── notifications.rs   # 后台 UserNotificationListener 双向同步线程
└── system.rs          # 全屏检测、电池、音量与本地时间读取
```

## 构建与运行

需要 Windows 10/11 与 Rust（MSVC 工具链）。

```powershell
cargo test
cargo run --release
```

编译产物为单个精简 `.exe`（约 258 KB），位于 `target\release\dynamic-island.exe`。

> **提示**：右键系统托盘图标 → **发送测试通知**，无需配置稀疏包即可立即预览通知横幅与展开动画。

## 开启全部 Windows 系统通知接管（Sparse Package 稀疏包）

Windows 规定调用 `UserNotificationListener` 的应用必须拥有**包标识（Package Identity）**并经过用户授权。直接作为普通 `.exe` 运行时，程序会自动降级，不会报错，媒体控制、状态面板和多条测试通知仍可正常使用。

已内置完整双向同步（新消息弹出、多条翻页 `‹ 1 / N ›`、单条关闭、一键全部清空、与 Windows 通知中心同步移除）。如需接管真实系统通知：

1. 用**管理员 PowerShell** 在仓库根目录执行一条命令（会自动启用 `--features sparse-package` 编译、生成自签名开发证书、打包签名并注册稀疏包）：
   ```powershell
   .\packaging\register-sparse.ps1 -Build
   ```
   （也可先普通权限运行 `.\packaging\register-sparse.ps1 -PackOnly` 仅打包签名。）
2. 启动 `target\release\dynamic-island.exe`，在弹出的系统权限提示中点击**允许**。
3. **不想看到右下角重复系统弹窗？** Windows 不允许第三方应用直接劫持/吞掉系统原生 Toast，建议右键托盘图标 → **打开勿扰 / 专注模式设置** 开启勿扰模式（或只关闭对应应用的「显示通知横幅」并保留「通知中心」），即可由灵动岛接管所有消息展示。

## 开源协议

[MIT](./LICENSE) © 2026 KumoPixel Studio
