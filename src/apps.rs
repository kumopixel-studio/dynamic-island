//! Mainstream app notification adapters (QQ, WeChat, Orca, Feishu, DingTalk,
//! Telegram, Discord, Slack, Teams, Codex, VS Code, browsers, mail, Steam, etc.).
//!
//! Normalizes raw Windows `AppInfo` / `AppUserModelId` and toast text into clean
//! brand profiles, priority levels, category tags, and formatted Chinese copy.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppKind {
    WeChat,
    QQ,
    Orca,
    Feishu,
    DingTalk,
    Telegram,
    Discord,
    Slack,
    Teams,
    Codex,
    VsCode,
    Browser,
    Mail,
    Steam,
    Phone,
    System,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationPriority {
    Normal,
    /// Calls, approval requests, or urgent alerts get a longer banner + gentle brand pulse.
    High,
}

#[derive(Debug, Clone)]
pub struct AppProfile {
    pub kind: AppKind,
    pub display_name: String,
    pub accent_rgb: u32,
    pub monogram: String,
}

#[derive(Debug, Clone)]
pub struct AdaptedNotification {
    pub app: AppProfile,
    pub title: String,
    pub body: String,
    pub tag: Option<String>,
    pub priority: NotificationPriority,
    pub otp_code: Option<String>,
}

pub fn identify_app(raw_display_name: &str, aumid: &str) -> AppProfile {
    let name_l = raw_display_name.to_lowercase();
    let id_l = aumid.to_lowercase();
    let matches = |needle: &str| id_l.contains(needle) || name_l.contains(needle);

    let is_qq_non_chat = matches("qqmusic")
        || matches("qqbrowser")
        || matches("qqpinyin")
        || raw_display_name.contains("QQ音乐")
        || raw_display_name.contains("QQ浏览器")
        || raw_display_name.contains("QQ输入法");

    let (kind, display, accent) = if matches("wechat") || matches("weixin") || raw_display_name.contains("微信") {
        (AppKind::WeChat, "微信", 0x07C160)
    } else if !is_qq_non_chat
        && (id_l == "qq"
            || id_l.starts_with("tencent.qq")
            || id_l.starts_with("qqextension")
            || id_l.contains("\\qq")
            || id_l.contains(".qq")
            || id_l.contains("qqnt")
            || name_l == "qq"
            || name_l == "qqnt"
            || name_l == "tim"
            || raw_display_name.contains("腾讯QQ")
            || raw_display_name.contains("腾讯qq"))
    {
        (AppKind::QQ, "QQ", 0x12B7F5)
    } else if matches("com.stablyai.orca") || matches("orca") {
        (AppKind::Orca, "Orca", 0x22D3EE)
    } else if matches("feishu") || matches("lark") || raw_display_name.contains("飞书") {
        (AppKind::Feishu, "飞书", 0x3370FF)
    } else if matches("dingtalk") || raw_display_name.contains("钉钉") {
        (AppKind::DingTalk, "钉钉", 0x007FFF)
    } else if matches("telegram") {
        (AppKind::Telegram, "Telegram", 0x2AABEE)
    } else if matches("discord") {
        (AppKind::Discord, "Discord", 0x5865F2)
    } else if matches("slack") {
        (AppKind::Slack, "Slack", 0xE01E5A)
    } else if matches("teams") {
        (AppKind::Teams, "Teams", 0x6264A7)
    } else if matches("openai.codex") || matches("codex") || matches("dev.zcode") || matches("t3code") {
        (
            AppKind::Codex,
            if matches("codex") { "Codex" } else { raw_display_name },
            0x10A37F,
        )
    } else if matches("visual studio code") || matches("vscode") || matches("microsoft.vscode") {
        (AppKind::VsCode, "VS Code", 0x007ACC)
    } else if matches("chrome") || matches("msedge") || matches("edge") || matches("firefox") || matches("arc") {
        let label = if matches("chrome") {
            "Chrome"
        } else if matches("edge") {
            "Edge"
        } else if matches("firefox") {
            "Firefox"
        } else {
            "浏览器"
        };
        (AppKind::Browser, label, 0x3B82F6)
    } else if matches("outlook") || matches("thunderbird") || matches("mail") || raw_display_name.contains("邮件") {
        (AppKind::Mail, "邮件", 0x0A84FF)
    } else if matches("steam") {
        (AppKind::Steam, "Steam", 0x66C0F4)
    } else if matches("microsoft.yourphone")
        || matches("yourphone")
        || matches("phonelink")
        || matches("kdeconnect")
        || matches("kde connect")
        || raw_display_name.contains("手机连接")
        || name_l.contains("phone link")
    {
        (AppKind::Phone, "手机", 0x38BDF8)
    } else if raw_display_name.is_empty()
        || raw_display_name == "系统"
        || raw_display_name == "灵动岛"
        || matches("windows.")
        || matches("system")
    {
        (
            AppKind::System,
            if raw_display_name.is_empty() {
                "系统"
            } else {
                raw_display_name
            },
            0x0A84FF,
        )
    } else {
        (AppKind::Generic, raw_display_name, hash_accent(raw_display_name))
    };

    let display_name = display.to_string();
    let monogram = first_monogram(&display_name);

    AppProfile {
        kind,
        display_name,
        accent_rgb: accent,
        monogram,
    }
}

pub fn adapt_notification(
    raw_display_name: &str,
    aumid: &str,
    raw_title: &str,
    raw_body: &str,
) -> AdaptedNotification {
    let app = identify_app(raw_display_name, aumid);
    let mut title = raw_title.trim().to_string();
    let mut body = raw_body.trim().to_string();
    let mut tag: Option<String> = None;
    let mut priority = NotificationPriority::Normal;

    match app.kind {
        AppKind::WeChat | AppKind::QQ => {
            // Strip noisy count prefixes like "[3条] " or "[2] ".
            let (cleaned_body, count_tag) = strip_count_prefix(&body);
            body = cleaned_body;
            if let Some(ct) = count_tag {
                tag = Some(ct);
            }

            if contains_any(&body, &["语音通话", "视频通话", "邀请你语音", "邀请你视频"])
                || contains_any(&title, &["语音通话", "视频通话", "来电"])
            {
                tag = Some("通话".to_string());
                priority = NotificationPriority::High;
            } else if body.starts_with("[图片]") || body.contains("[图片]") {
                tag = tag.or_else(|| Some("图片".to_string()));
            } else if body.starts_with("[语音]") {
                tag = tag.or_else(|| Some("语音".to_string()));
            } else if body.starts_with("[文件]") {
                tag = tag.or_else(|| Some("文件".to_string()));
            } else if body.starts_with("[视频]") {
                tag = tag.or_else(|| Some("视频".to_string()));
            } else if body.starts_with("[动画表情]") || body.starts_with("[表情]") {
                tag = tag.or_else(|| Some("表情".to_string()));
            }

            if title.is_empty() {
                title = app.display_name.clone();
            }
        }
        AppKind::Orca | AppKind::Codex => {
            let combined = format!("{title} {body}").to_lowercase();
            if contains_any(&combined, &["needs you", "需要你", "approval", "审批", "确认", "blocked", "阻塞"])
            {
                tag = Some("待处理".to_string());
                priority = NotificationPriority::High;
            } else if contains_any(&combined, &["failed", "error", "失败", "报错", "异常"]) {
                tag = Some("失败".to_string());
                priority = NotificationPriority::High;
            } else if contains_any(&combined, &["done", "finished", "completed", "完成", "已通过", "merged"])
            {
                tag = Some("已完成".to_string());
            } else if contains_any(&combined, &["pr", "review", "评审"]) {
                tag = Some("评审".to_string());
            }
            if title.is_empty() {
                title = app.display_name.clone();
            }
        }
        AppKind::Feishu | AppKind::DingTalk | AppKind::Slack | AppKind::Teams => {
            if contains_any(&body, &["@你", "@我", "提及了你", "mentioned you"]) {
                tag = Some("@你".to_string());
                priority = NotificationPriority::High;
            } else if contains_any(&body, &["审批", "待办", "会议即将开始", "日程"]) {
                tag = Some("提醒".to_string());
                priority = NotificationPriority::High;
            }
        }
        AppKind::Mail => {
            tag = Some("邮件".to_string());
        }
        AppKind::Steam => {
            if contains_any(&title, &["下载", "更新"]) || contains_any(&body, &["下载", "更新"]) {
                tag = Some("下载".to_string());
            }
        }
        _ => {}
    }

    if title.is_empty() {
        title = app.display_name.clone();
    }

    let otp_code = extract_otp_code(&title, &body);
    if otp_code.is_some() {
        tag = Some("验证码".to_string());
        priority = NotificationPriority::High;
    }

    AdaptedNotification {
        app,
        title,
        body,
        tag,
        priority,
        otp_code,
    }
}

/// Extracts a 4–8 digit verification / OTP code when the notification contains a clear OTP cue.
pub fn extract_otp_code(title: &str, body: &str) -> Option<String> {
    let combined = format!("{title} {body}");
    let lower = combined.to_lowercase();
    const KEYWORDS: &[&str] = &[
        "验证码",
        "动态码",
        "校验码",
        "安全码",
        "确认码",
        "登录码",
        "口令",
        "verification code",
        "verify code",
        "security code",
        "login code",
        "passcode",
        "one-time",
        "otp",
        "2fa",
        "pin code",
        "auth code",
        "code is",
        "code:",
        "code：",
    ];

    let mut earliest_kw: Option<usize> = None;
    for kw in KEYWORDS {
        if let Some(pos) = lower.find(kw) {
            earliest_kw = Some(match earliest_kw {
                Some(prev) => prev.min(pos),
                None => pos,
            });
        }
    }
    let kw_pos = earliest_kw?;

    let bytes = combined.as_bytes();
    let mut i = 0usize;
    let mut fallback: Option<String> = None;

    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let end = i;
        let len = end - start;
        if !(4..=8).contains(&len) {
            continue;
        }

        // Reject numbers glued to dates/times/versions (e.g. 2026-12-28, 15:00, 1.2345).
        let prev_is_sep = start > 0
            && matches!(bytes[start - 1], b':' | b'.' | b'/' | b'-')
            && start > 1
            && bytes[start - 2].is_ascii_digit();
        let next_is_sep = end < bytes.len()
            && matches!(bytes[end], b':' | b'.' | b'/' | b'-')
            && end + 1 < bytes.len()
            && bytes[end + 1].is_ascii_digit();
        if prev_is_sep || next_is_sep {
            continue;
        }

        // Reject alphanumeric words containing digits (e.g. order IDs or URLs).
        let prev_alnum = start > 0 && bytes[start - 1].is_ascii_alphabetic();
        let next_alnum = end < bytes.len() && bytes[end].is_ascii_alphabetic();
        if prev_alnum || next_alnum {
            continue;
        }

        let token = &combined[start..end];
        if len == 4
            && let Ok(year) = token.parse::<u32>()
            && (2020..=2035).contains(&year)
            && combined[end..].starts_with('年')
        {
            continue;
        }

        if start >= kw_pos {
            return Some(token.to_string());
        }
        if fallback.is_none() {
            fallback = Some(token.to_string());
        }
    }

    fallback
}

/// Maps an Android package name (from Dynamic Island Bridge) to a cohesive app profile.
pub fn identify_android_package(pkg: &str, app_name: &str) -> AppProfile {
    let p = pkg.trim().to_lowercase();
    let known = match p.as_str() {
        "com.tencent.mm" => Some(("微信", "WeChat")),
        "com.tencent.mobileqq" | "com.tencent.tim" | "com.tencent.qqlite" => Some(("QQ", "QQ")),
        "com.ss.android.lark" | "com.ss.android.feishu" => Some(("飞书", "Feishu")),
        "com.alibaba.android.rimet" => Some(("钉钉", "DingTalk")),
        "org.telegram.messenger" | "org.telegram.messenger.web" | "nekox.messenger" => {
            Some(("Telegram", "Telegram.TelegramDesktop"))
        }
        "com.discord" => Some(("Discord", "com.squirrel.Discord.Discord")),
        "com.slack" => Some(("Slack", "Slack")),
        "com.microsoft.teams" => Some(("Teams", "Teams")),
        _ => None,
    };
    if let Some((disp, aumid)) = known {
        return identify_app(disp, aumid);
    }

    let cleaned = app_name.trim();
    let display_name = if cleaned.is_empty() {
        "手机".to_string()
    } else {
        cleaned.to_string()
    };
    let monogram = first_monogram(&display_name);
    AppProfile {
        kind: AppKind::Phone,
        display_name,
        accent_rgb: 0x38BDF8,
        monogram,
    }
}

/// Adapts a notification pushed from the Android Bridge companion app.
pub fn adapt_phone_notification(
    pkg: &str,
    app_name: &str,
    raw_title: &str,
    raw_body: &str,
    high_priority: bool,
) -> AdaptedNotification {
    let app = identify_android_package(pkg, app_name);
    let hint_aumid = match app.kind {
        AppKind::WeChat => "WeChat",
        AppKind::QQ => "QQ",
        AppKind::Feishu => "Feishu",
        AppKind::DingTalk => "DingTalk",
        AppKind::Telegram => "Telegram.TelegramDesktop",
        AppKind::Discord => "com.squirrel.Discord.Discord",
        AppKind::Slack => "Slack",
        AppKind::Teams => "Teams",
        _ => "Microsoft.YourPhone",
    };
    let mut adapted = adapt_notification(&app.display_name, hint_aumid, raw_title, raw_body);
    adapted.app = app;

    if adapted.otp_code.is_some() {
        adapted.tag = Some("手机 · 验证码".to_string());
        adapted.priority = NotificationPriority::High;
    } else if adapted.tag.as_deref() == Some("通话") {
        adapted.tag = Some("手机 · 通话".to_string());
        adapted.priority = NotificationPriority::High;
    } else if adapted.app.display_name == "手机" {
        adapted.tag = Some("手机".to_string());
    } else {
        adapted.tag = Some(format!("手机 · {}", adapted.app.display_name));
    }

    if high_priority {
        adapted.priority = NotificationPriority::High;
    }
    adapted
}

/// Extracts a lowercase `.exe` filename from an AUMID path when present.
pub fn extract_exe_from_aumid(aumid: &str) -> Option<String> {
    let trimmed = aumid.trim();
    if trimmed.is_empty() {
        return None;
    }
    let last = trimmed.rsplit(['\\', '/']).next()?.trim().to_lowercase();
    if last.ends_with(".exe") && last.len() > 4 {
        Some(last)
    } else {
        None
    }
}

/// Returns candidate lowercase Win32 executable names used for click-to-jump window activation.
pub fn app_process_names(kind: AppKind) -> &'static [&'static str] {
    match kind {
        AppKind::QQ => &["qq.exe", "qqnt.exe", "tim.exe"],
        AppKind::WeChat => &["weixin.exe", "wechat.exe"],
        AppKind::Orca => &["orca.exe"],
        AppKind::Feishu => &["feishu.exe", "lark.exe"],
        AppKind::DingTalk => &["dingtalk.exe"],
        AppKind::Telegram => &["telegram.exe"],
        AppKind::Discord => &["discord.exe"],
        AppKind::Slack => &["slack.exe"],
        AppKind::Teams => &["ms-teams.exe", "teams.exe"],
        AppKind::Codex => &["codex.exe"],
        AppKind::VsCode => &["code.exe"],
        AppKind::Browser => &["chrome.exe", "msedge.exe", "firefox.exe", "arc.exe"],
        AppKind::Mail => &["olk.exe", "outlook.exe", "thunderbird.exe"],
        AppKind::Steam => &["steam.exe"],
        AppKind::Phone => &["phoneexperiencehost.exe"],
        AppKind::System | AppKind::Generic => &[],
    }
}

/// Identifies mainstream IM/messaging apps from a Win32 executable name (for taskbar-flash fallback).
/// Only matches known messaging apps so random desktop windows flashing never spam the island.
pub fn identify_im_process(exe_path_or_name: &str) -> Option<AppProfile> {
    let base = exe_path_or_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe_path_or_name)
        .to_lowercase();

    match base.as_str() {
        "qq.exe" | "qqnt.exe" | "tim.exe" => Some(identify_app("QQ", "QQ")),
        "weixin.exe" | "wechat.exe" => Some(identify_app("微信", "WeChat")),
        "feishu.exe" | "lark.exe" => Some(identify_app("飞书", "Feishu")),
        "dingtalk.exe" => Some(identify_app("钉钉", "DingTalk")),
        "telegram.exe" => Some(identify_app("Telegram", "Telegram.TelegramDesktop")),
        "discord.exe" => Some(identify_app("Discord", "com.squirrel.Discord.Discord")),
        "slack.exe" => Some(identify_app("Slack", "Slack")),
        "ms-teams.exe" | "teams.exe" => Some(identify_app("Teams", "Teams")),
        "orca.exe" => Some(identify_app("Orca", "com.stablyai.orca")),
        _ => None,
    }
}

/// Formats a clean Chinese notification for apps that signal new messages via taskbar flash
/// (e.g. QQ / WeChat 4.x when Windows Toast banners are disabled or unsupported).
pub fn adapt_flash_notification(app: AppProfile, window_title: &str) -> AdaptedNotification {
    let cleaned = window_title.trim();
    let lower = cleaned.to_lowercase();
    let generic_title = cleaned.is_empty()
        || lower == app.display_name.to_lowercase()
        || matches!(
            lower.as_str(),
            "qq" | "qqnt" | "tim" | "微信" | "wechat" | "weixin" | "飞书" | "feishu" | "lark"
                | "钉钉" | "dingtalk" | "telegram" | "discord" | "slack" | "teams" | "orca"
        );

    let (title, body) = if generic_title {
        (
            app.display_name.clone(),
            "收到新消息 · 切换窗口查看".to_string(),
        )
    } else {
        (cleaned.to_string(), "发来一条新消息".to_string())
    };

    AdaptedNotification {
        app,
        title,
        body,
        tag: Some("新消息".to_string()),
        priority: NotificationPriority::Normal,
        otp_code: None,
    }
}

fn contains_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

fn strip_count_prefix(text: &str) -> (String, Option<String>) {
    if let Some(rest) = text.strip_prefix('[')
        && let Some((prefix, after)) = rest.split_once(']')
        && prefix.ends_with("条")
    {
        let cleaned = after.trim_start().to_string();
        return (cleaned, Some(prefix.to_string()));
    }
    (text.to_string(), None)
}

fn first_monogram(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "通".to_string())
}

fn hash_accent(name: &str) -> u32 {
    const PALETTE: [u32; 8] = [
        0x0A84FF, 0x30D158, 0xBF5AF2, 0xFF9F0A, 0x64D2FF, 0xFF375F, 0x5E5CE6, 0x22D3EE,
    ];
    let mut h = DefaultHasher::new();
    name.hash(&mut h);
    PALETTE[(h.finish() as usize) % PALETTE.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_real_installed_aumids() {
        assert_eq!(identify_app("", "QQ").kind, AppKind::QQ);
        assert_eq!(identify_app("", "com.stablyai.orca").kind, AppKind::Orca);
        assert_eq!(
            identify_app("", "com.squirrel.Discord.Discord").kind,
            AppKind::Discord
        );
        assert_eq!(
            identify_app("", "Telegram.TelegramDesktop").kind,
            AppKind::Telegram
        );
        assert_eq!(
            identify_app("微信", "WeChat").kind,
            AppKind::WeChat
        );
        assert_eq!(
            identify_app("", "OpenAI.Codex_2p2nqsd0c76g0!App").kind,
            AppKind::Codex
        );
        assert_eq!(
            identify_app(
                "微信",
                "{6D809377-6AF0-444B-8957-A3773F02200E}\\Tencent\\Weixin\\Weixin.exe"
            )
            .kind,
            AppKind::WeChat
        );
        assert_eq!(
            identify_app("", "QQExtension_fv0hcek9q9tbw!QQExtension.Menu").kind,
            AppKind::QQ
        );
        // Must not misclassify QQMusic / QQBrowser as QQ chat.
        assert_ne!(identify_app("QQ音乐", "QQMusic").kind, AppKind::QQ);
        assert_ne!(identify_app("QQ浏览器", "QQBrowser").kind, AppKind::QQ);
    }

    #[test]
    fn identifies_im_processes_and_formats_flash_alerts() {
        let qq = identify_im_process(r"C:\Program Files\Tencent\QQNT\QQ.exe").unwrap();
        assert_eq!(qq.kind, AppKind::QQ);
        let generic = adapt_flash_notification(qq.clone(), "QQ");
        assert_eq!(generic.title, "QQ");
        assert_eq!(generic.tag.as_deref(), Some("新消息"));

        let chat = adapt_flash_notification(qq, "开发交流群");
        assert_eq!(chat.title, "开发交流群");
        assert_eq!(chat.body, "发来一条新消息");

        let wx = identify_im_process(r"C:\Program Files\Tencent\Weixin\Weixin.exe").unwrap();
        assert_eq!(wx.kind, AppKind::WeChat);

        assert!(identify_im_process(r"C:\Program Files\QQMusic\QQMusic.exe").is_none());
        assert!(identify_im_process("notepad.exe").is_none());
    }

    #[test]
    fn parses_wechat_count_prefix_and_call_priority() {
        let normal = adapt_notification("微信", "WeChat", "产品群", "[3条] 张三: [图片]");
        assert_eq!(normal.app.kind, AppKind::WeChat);
        assert_eq!(normal.body, "张三: [图片]");
        assert_eq!(normal.tag.as_deref(), Some("3条"));
        assert_eq!(normal.priority, NotificationPriority::Normal);

        let call = adapt_notification("微信", "WeChat", "李四", "邀请你语音通话");
        assert_eq!(call.tag.as_deref(), Some("通话"));
        assert_eq!(call.priority, NotificationPriority::High);
    }

    #[test]
    fn parses_orca_status_priority() {
        let urgent = adapt_notification(
            "Orca",
            "com.stablyai.orca",
            "Worker #2",
            "Needs you: confirm deployment",
        );
        assert_eq!(urgent.app.kind, AppKind::Orca);
        assert_eq!(urgent.tag.as_deref(), Some("待处理"));
        assert_eq!(urgent.priority, NotificationPriority::High);

        let done = adapt_notification("Orca", "com.stablyai.orca", "Build", "任务已完成");
        assert_eq!(done.tag.as_deref(), Some("已完成"));
    }

    #[test]
    fn extracts_otp_codes_and_identifies_phone_link() {
        assert_eq!(
            identify_app("手机连接", "Microsoft.YourPhone_8wekyb3d8bbwe!App").kind,
            AppKind::Phone
        );
        assert_eq!(
            extract_otp_code("短信", "【腾讯】您的验证码为 482913，5分钟内有效"),
            Some("482913".to_string())
        );
        assert_eq!(
            extract_otp_code("GitHub", "Your login code is 839201."),
            Some("839201".to_string())
        );
        assert_eq!(
            extract_otp_code("日历提醒", "2026年 下午 15:30 开会，共 2026 元"),
            None
        );

        let sms = adapt_notification(
            "手机连接",
            "Microsoft.YourPhone_8wekyb3d8bbwe!App",
            "银行短信",
            "您正在登录，动态码：739104，切勿泄露。",
        );
        assert_eq!(sms.app.kind, AppKind::Phone);
        assert_eq!(sms.otp_code.as_deref(), Some("739104"));
        assert_eq!(sms.tag.as_deref(), Some("验证码"));
        assert_eq!(sms.priority, NotificationPriority::High);
    }

    #[test]
    fn maps_android_packages_and_phone_notifications() {
        assert_eq!(
            identify_android_package("com.tencent.mm", "微信").kind,
            AppKind::WeChat
        );
        assert_eq!(
            identify_android_package("com.tencent.mobileqq", "QQ").kind,
            AppKind::QQ
        );
        assert_eq!(
            identify_android_package("com.sankuai.meituan", "美团").kind,
            AppKind::Phone
        );

        let sms = adapt_phone_notification(
            "com.android.mms",
            "短信",
            "招商银行",
            "您的登录验证码为 618293，请勿转发。",
            false,
        );
        assert_eq!(sms.app.kind, AppKind::Phone);
        assert_eq!(sms.otp_code.as_deref(), Some("618293"));
        assert_eq!(sms.tag.as_deref(), Some("手机 · 验证码"));
        assert_eq!(sms.priority, NotificationPriority::High);

        let meituan = adapt_phone_notification(
            "com.sankuai.meituan",
            "美团",
            "骑手即将到达",
            "您的外卖还有 200 米到达",
            false,
        );
        assert_eq!(meituan.app.display_name, "美团");
        assert_eq!(meituan.tag.as_deref(), Some("手机 · 美团"));
        assert_eq!(meituan.priority, NotificationPriority::Normal);
    }

    #[test]
    fn extracts_exe_from_aumid_paths() {
        assert_eq!(
            extract_exe_from_aumid(
                "{6D809377-6AF0-444B-8957-A3773F02200E}\\Tencent\\Weixin\\Weixin.exe"
            )
            .as_deref(),
            Some("weixin.exe")
        );
        assert_eq!(
            extract_exe_from_aumid("com.stablyai.orca"),
            None
        );
        assert_eq!(
            extract_exe_from_aumid("C:/Apps/Feishu/Feishu.exe").as_deref(),
            Some("feishu.exe")
        );
    }
}
