<p align="center">
  <img src="./assets/icon-master.png" width="96" alt="Dynamic Island Icon" />
</p>

<h1 align="center">Dynamic Island（Windows 原生灵动岛）</h1>

<p align="center">
  基于 <b>Rust</b> 与 <b><a href="https://github.com/microsoft/windows-rs">microsoft/windows-rs</a></b> 打造的极轻量 Windows 10/11 原生灵动岛。<br/>
  圆形 Grok Bot 伴侣 · 安卓局域网直连 · 验证码一键复制 · 暗色哑光 Bento · 零 WebView。
</p>

<p align="center">
  <img src="./assets/banner.jpg" alt="Dynamic Island Hero Banner" />
</p>

[English](./README.md)

## 实机渲染效果截图

![实机渲染效果截图](./assets/screenshots-demo.png)

![内置开源扁平应用图标](./assets/icons-preview.png)

![形态演变展示](./assets/showcase-states.jpg)

## 特性

- **硬件加速原生渲染**：Win32 无边框置顶合成窗口（`WS_EX_NOREDIRECTIONBITMAP`）+ **Direct3D 11 + DirectComposition + Direct2D + DirectWrite**，搭配 GPU 高斯模糊阴影（`CLSID_D2D1Shadow`）与灰度文字抗锯齿，无虚影重影。
- **圆形 Grok Bot 伴侣形态**：空闲时不展开为一个纯平哑光圆球（`46×46`），支持自然眨眼（含双眨眼）、轻盈呼吸漂浮、**全局鼠标视线跟随**（仅转眼珠），30 秒无操作进入安静「打盹模式」；有未读通知时球体底部浮现一颗极简呼吸品牌光点，保持 100% 纯净圆形轮廓。
- **苹果极简流线胶囊通知**：纤细流线横幅（`332×50` 完全半圆两端）、无框极简展开卡片（矢量 `×` / 双勾清除按钮 + iOS 风格圆点分页指示器），**点击屏幕任意空白处即秒速优雅收回**。
- **原生自动更新**：内置基于 Windows WinHTTP 的 GitHub Releases 自动更新检查与一键静默升级（自动区分安装版 / 便携版并重启新版），无需任何第三方网络依赖库。
- **主流应用真实扁平图标与适配**：内置基于 **Remix Icon / IconPark / Material Design Icons**（Apache-2.0 开源图标库）统一制作的 **微信、QQ、Orca、飞书、钉钉、Telegram、Discord、Slack、Teams、Codex、VS Code、浏览器、Steam、邮件、系统通知** 15 款高清圆角扁平图标；其余已安装应用自动通过 Windows `AppInfo::DisplayInfo::GetLogo` 读取真实图标。
- **胶囊外真跨进程鼠标穿透**：采用「纯渲染穿透窗（`WS_EX_LAYERED | WS_EX_TRANSPARENT`）+ 精确圆角命中窗（`SetWindowRgn`）」双窗架构，胶囊与圆角外的所有点击和悬停在系统内核层直接穿透至浏览器标签栏与下方窗口，同时完整保留无裁剪阴影，并内置拖拽忽略与 140ms 空闲悬停防误触。
- **媒体控制（SMTC）**：实时读取系统媒体会话的歌名、歌手、封面缩略图（WIC 解码）、播放进度条，支持动画频谱和上一首 / 播放暂停 / 下一首控制。
- **安卓手机局域网直连同步（零云端 · 含开源伴侣 APK）**：
  - 电脑端内置极轻纯 Rust 局域网接收服务（UDP `19421` 自动发现 + TCP `19420` 6 位配对码鉴权，仅允许局域网/Tailscale 内网 IP）；
  - 配套原生 Kotlin 开源伴侣 App **[`android/`](./android/)**（零 AndroidX、零第三方依赖、GitHub Actions 自动签名构建），支持**扫码/一键扫描电脑**、**短信验证码秒级推送并一键复制**、**默认跳过微信/QQ 防电脑双弹窗**、**自定义屏蔽应用**，以及在灵动岛 Bento 卡片显示**手机电量圆环**；
  - 同一套 `/v1/notify` 协议也支持本地 **Orca / Claude Code / Codex** 等 AI Agent 推送状态与审批提醒（`"source":"agent"`）。
- **验证码自动提取与一键复制（Refract 灵感）**：收到短信 / QQ / 微信 / 手机连接（Phone Link）里的 4–8 位验证码时，自动突出显示等宽数字并在胶囊右侧出现 **「复制」** 按钮，点击即复制到剪贴板并变为「已复制」自动收回。
- **点击通知直达原应用窗口**：展开通知后点击卡片正文即可直接唤起 QQ / 微信 / Orca / 飞书 / 手机连接等对应窗口并自动消除提醒。
- **Refract 风暗色哑光 Bento 卡片与原生 HUD**：
  - 展开状态面板采用双列哑光 Bento 子卡（圆环电池电量 + 粗胶囊音量条，支持**点击静音 & 滚轮调音**），按下系统音量键或插拔电源自动弹出流畅 HUD 胶囊；
  - 媒体卡片自动提取专辑封面主色生成极克制的暗暖色微光底，搭配纯白圆形播放键；
  - 检测到麦克风 / 摄像头被调用时，圆球右上角亮起极简 Apple 风隐私微点（橙 / 绿）。
- **个性化与内存优化**：内置 **5 套纯平强调色主题**（极光蓝 / 青柠绿 / 珊瑚红 / 琥珀橙 / 微光紫）、**跟随鼠标所在屏幕（多显示器）**、**静默模式（仅亮呼吸光点）**、**开机自启**，并将内置图标改为按需懒加载 + 闲时自动回收冷页面内存。
- **双通道系统通知与 QQ / 微信消息监听**：
  - **通道 1（实时 Toast 监听）**：通过 `UserNotificationListener` 实时订阅 `NotificationChanged` 事件（零延迟捕获，兼容 `ToastGeneric` 与 Electron/Win32 传统模板，同 ID 内容更新自动刷新弹窗），完整获取应用图标、联系人标题与消息正文。
  - **通道 2（任务栏闪烁无侵入兜底）**：通过官方 Win32 `RegisterShellHookWindow`（`HSHELL_FLASH`，零注入、绿色版也可用）自动感知 **QQ / QQNT / TIM / 微信 4.x（Weixin.exe）/ 飞书 / 钉钉 / Telegram / Discord / Slack / Teams / Orca** 的任务栏新消息闪烁提醒；与系统 Toast 自动去重，切回聊天窗口后自动消除。
- **状态面板**：展开查看当前时间、日期、电池/充电状态、系统音量与通知监听状态（无消息时清晰提示「暂无新消息」，鼠标移出后 1.6 秒自动优雅收回）。
- **全屏自动隐藏**：打游戏、看视频或演示文稿时自动向上收起隐藏（`SHQueryUserNotificationState`）。
- **系统托盘菜单**：支持快速展开/收起、一键清空通知、快捷跳转通知/勿扰设置、自动检查更新、开关全屏自动隐藏、开关媒体追踪与退出。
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
├── updater.rs         # 原生 WinHTTP GitHub Releases 自动更新线程
└── system.rs          # 全屏检测、电池、音量与本地时间读取
```

## 下载与安装

前往 [**GitHub Releases**](https://github.com/kumopixel-studio/dynamic-island/releases) 下载对应安装包：

- **`DynamicIsland-v0.5.4-x64-Setup.exe`**（**推荐 · 图形化一键安装向导**）：双击运行即可自由选择安装目录、勾选桌面快捷方式与开机自启，自动完成 Sparse Package 通知身份注册（自动清理旧包冲突）与仅专用网络的局域网防火墙规则配置，支持在 Windows「应用和功能」中标准卸载。
- **`DynamicIsland-v0.5.4-x64-Setup.zip`**：脚本版安装包（保留用于兼容旧版内置自动更新器）。
- **`DynamicIsland-v0.5.4-x64-portable.zip`**：绿色免安装单文件版本，双击即用。
- **`DynamicIsland-Bridge-v0.5.4.apk`**（安卓伴侣 App）：由 GitHub Actions 自动使用固定发布签名构建，**内置启动自动检测更新、手动检查更新与一键下载安装**（从 `v0.5.0` 升级到 `v0.5.1` 需先卸载旧版安装一次，之后均可直接覆盖更新）。安装后与电脑连接同一 Wi-Fi：
  1. 在手机「灵动岛伴侣」开启 **系统通知使用权** 和 **短信直通转发**；
  2. 在电脑托盘右键 → **手机同步 (Android)** → **复制配对信息** 查看 6 位配对码；
  3. 手机点 **「自动扫描同 Wi-Fi 电脑」** → 输入配对码 → **「保存并测试连接」** → 可点 **「发送一条测试验证码到电脑」** 立刻验证！

### 小米 HyperOS / Android 13–15 权限与短信验证码解锁指引

由于 Android 13+ 及小米 HyperOS 会对侧载 APK 锁定「通知使用权」并在通知栏脱敏验证码，v0.5.0 伴侣 App 已内置完整解锁向导与 **`SmsReceiver` 短信直通转发**：

1. 先在 App 中点 **② 打开「通知使用权」** 触发一次系统提示（「出于安全考虑，此设置目前不可用」）；
2. 返回 App 点 **① 打开「应用信息」** → 点右上角 `⋮`（或页面底部）→ **「允许受限制的设置」**（验证指纹/锁屏密码）；
3. 再次点 **② 打开「通知使用权」** 开启开关；
4. 点 **③ 授权「短信直通转发」**，并在 **小米权限管理 → 短信** 中同时勾选 **「通知类短信 / 服务类短信」**，再点 **「关闭省电限制」** 防止后台被杀。
5. 如个别 HyperOS 版本隐藏了 `⋮` 菜单，连接电脑开启 USB 调试（及 USB 调试安全设置）后执行两行 ADB 命令即可解锁（App 内支持一键复制）：
   ```powershell
   adb shell appops set com.kumopixel.dynamicislandbridge ACCESS_RESTRICTED_SETTINGS allow
   adb shell cmd notification allow_listener com.kumopixel.dynamicislandbridge/com.kumopixel.dynamicislandbridge.IslandNotificationListener
   ```

### 关于 Windows SmartScreen / 安全拦截与代码签名说明

- 本项目已内置完整 PE 版本元数据（`VS_VERSION_INFO`），并在 GitHub Actions 中对 `dynamic-island.exe`、`DynamicIsland.msix` 与 `Setup.exe` 全部执行 SHA-256 Authenticode 签名。
- 开源项目默认使用自签名开发证书时，Windows SmartScreen 对首次下载的未知发布者安装包仍会显示蓝色提示（「仍要运行」），这是 Windows 信誉机制本身的行为，与程序安全性无关。可在发布前核对 Release 中的 `SHA256SUMS.txt` 或自行从源码构建。
- 如维护者配置仓库 Secrets（`WINDOWS_CERT_PFX_B64`、`WINDOWS_CERT_PASSWORD`、`WINDOWS_CERT_PUBLISHER`），CI 会自动切换为受信任的代码签名证书并附带 DigiCert 时间戳；长期彻底消除 SmartScreen 的官方路线为 **Microsoft Store 上架**、**SignPath Foundation 开源免费签名** 或 **Azure Trusted Signing / OV-EV 证书**，并可向 Microsoft WDSI 提交误报白名单。

> 说明：正式发布的用户版本已完全移除所有测试通知菜单与演示数据。

## 构建与运行

需要 Windows 10/11 与 Rust（MSVC 工具链）。

```powershell
cargo test
cargo build --release
```

编译产物为单个精简 `.exe`（约 300 KB），位于 `target\release\dynamic-island.exe`。

## 开启全部 Windows 系统通知接管（Sparse Package 稀疏包）

Windows 规定调用 `UserNotificationListener` 的应用必须拥有**包标识（Package Identity）**并经过用户授权。直接作为普通 `.exe` 运行时，程序会自动降级，不会报错，圆形伴侣、媒体控制、状态面板以及 QQ/微信等主流聊天软件的任务栏闪烁提醒仍可正常使用。

已内置完整双向同步（实时事件监听、多条翻页 `‹ 1 / N ›`、单条关闭、一键全部清空、与 Windows 通知中心同步移除）。如需接管全部系统通知正文：

1. 用**管理员 PowerShell** 在仓库根目录执行一条命令（会自动启用 `--features sparse-package` 编译、生成自签名开发证书、打包签名并注册稀疏包）：
   ```powershell
   .\packaging\register-sparse.ps1 -Build
   ```
   （也可先普通权限运行 `.\packaging\register-sparse.ps1 -PackOnly` 仅打包签名。）
2. 启动 `target\release\dynamic-island.exe`，在弹出的系统权限提示中点击**允许**。
3. **QQ / 微信消息提示说明**：
   - 如需在灵动岛显示 **QQ 好友昵称与具体消息预览**，请确保在 **QQ 设置 → 消息通知** 中开启新消息系统通知，并在 **Windows 设置 → 系统 → 通知** 中保持 **QQ** 为开启状态。
   - 即使关闭系统横幅，或使用不走 Windows Toast 通道的 **微信 4.x / 旧版 QQ**，灵动岛也会通过任务栏闪烁通道自动弹出新消息提醒。
4. **不想看到右下角重复系统弹窗？** Windows 不允许第三方应用直接劫持/吞掉系统原生 Toast，建议右键托盘图标 → **打开勿扰 / 专注模式设置** 开启勿扰模式（或只关闭对应应用的「显示通知横幅」并保留「通知中心」），即可由灵动岛接管所有消息展示。

## 开源协议

[MIT](./LICENSE) © 2026 KumoPixel Studio
