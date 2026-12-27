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

    let (kind, display, accent) = if matches("wechat") || matches("weixin") || raw_display_name.contains("微信") {
        (AppKind::WeChat, "微信", 0x07C160)
    } else if id_l == "qq"
        || id_l.starts_with("tencent.qq")
        || id_l.contains("\\qq")
        || id_l.contains(".qq")
        || name_l == "qq"
        || name_l.contains("tim")
        || raw_display_name.contains("腾讯QQ")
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
