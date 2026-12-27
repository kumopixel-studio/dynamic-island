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

    AdaptedNotification {
        app,
        title,
        body,
        tag,
        priority,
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
}
