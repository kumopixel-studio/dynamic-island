//! Zero-dependency local preferences persisted as `%LOCALAPPDATA%\DynamicIsland\config.ini`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentTheme {
    Glacier,
    Lime,
    Coral,
    Amber,
    Violet,
}

impl AccentTheme {
    pub const ALL: [Self; 5] = [
        Self::Glacier,
        Self::Lime,
        Self::Coral,
        Self::Amber,
        Self::Violet,
    ];

    pub const fn rgb(self) -> u32 {
        match self {
            Self::Glacier => 0x38BDF8,
            Self::Lime => 0xA3E635,
            Self::Coral => 0xFF6B6B,
            Self::Amber => 0xF59E0B,
            Self::Violet => 0xA78BFA,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Glacier => "极光蓝",
            Self::Lime => "青柠绿",
            Self::Coral => "珊瑚红",
            Self::Amber => "琥珀橙",
            Self::Violet => "微光紫",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Glacier => "glacier",
            Self::Lime => "lime",
            Self::Coral => "coral",
            Self::Amber => "amber",
            Self::Violet => "violet",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_lowercase().as_str() {
            "lime" => Self::Lime,
            "coral" => Self::Coral,
            "amber" => Self::Amber,
            "violet" => Self::Violet,
            _ => Self::Glacier,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorMode {
    Primary,
    FollowCursor,
}

impl MonitorMode {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::FollowCursor => "follow_cursor",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_lowercase().as_str() {
            "follow_cursor" => Self::FollowCursor,
            _ => Self::Primary,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub accent: AccentTheme,
    pub monitor_mode: MonitorMode,
    pub auto_hide_fullscreen: bool,
    pub media_tracking_enabled: bool,
    pub quiet_mode: bool,
    pub phone_sync_enabled: bool,
    pub phone_sync_token: String,
    pub phone_sync_port: u16,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            accent: AccentTheme::Glacier,
            monitor_mode: MonitorMode::Primary,
            auto_hide_fullscreen: true,
            media_tracking_enabled: true,
            quiet_mode: false,
            phone_sync_enabled: true,
            phone_sync_token: String::new(),
            phone_sync_port: crate::phone_sync::DEFAULT_SYNC_PORT,
        }
    }
}

pub fn generate_pairing_token() -> String {
    let mut h = DefaultHasher::new();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos.hash(&mut h);
    std::process::id().hash(&mut h);
    let code = 100_000 + (h.finish() % 900_000);
    format!("{code:06}")
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("DynamicIsland")
            .join("config.ini")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let mut cfg = match std::fs::read_to_string(path) {
            Ok(content) => Self::parse(&content),
            Err(_) => Self::default(),
        };
        if cfg.phone_sync_token.trim().len() < 4 {
            cfg.phone_sync_token = generate_pairing_token();
            cfg.save();
        }
        cfg
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, self.serialize());
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "accent" => cfg.accent = AccentTheme::from_key(val),
                "monitor_mode" => cfg.monitor_mode = MonitorMode::from_key(val),
                "auto_hide_fullscreen" => cfg.auto_hide_fullscreen = parse_bool(val, true),
                "media_tracking_enabled" => cfg.media_tracking_enabled = parse_bool(val, true),
                "quiet_mode" => cfg.quiet_mode = parse_bool(val, false),
                "phone_sync_enabled" => cfg.phone_sync_enabled = parse_bool(val, true),
                "phone_sync_token" => cfg.phone_sync_token = val.to_string(),
                "phone_sync_port" => {
                    if let Ok(port) = val.parse::<u16>()
                        && port >= 1024
                    {
                        cfg.phone_sync_port = port;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn serialize(&self) -> String {
        format!(
            "accent={}\nmonitor_mode={}\nauto_hide_fullscreen={}\nmedia_tracking_enabled={}\nquiet_mode={}\nphone_sync_enabled={}\nphone_sync_token={}\nphone_sync_port={}\n",
            self.accent.key(),
            self.monitor_mode.key(),
            self.auto_hide_fullscreen,
            self.media_tracking_enabled,
            self.quiet_mode,
            self.phone_sync_enabled,
            self.phone_sync_token,
            self.phone_sync_port,
        )
    }
}

fn parse_bool(val: &str, default: bool) -> bool {
    match val.trim().to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_config_parse_and_serialize() {
        let cfg = AppConfig {
            accent: AccentTheme::Lime,
            monitor_mode: MonitorMode::FollowCursor,
            auto_hide_fullscreen: false,
            media_tracking_enabled: true,
            quiet_mode: true,
            phone_sync_enabled: true,
            phone_sync_token: "654321".to_string(),
            phone_sync_port: 19425,
        };
        let raw = cfg.serialize();
        let parsed = AppConfig::parse(&raw);
        assert_eq!(parsed, cfg);

        let fallback = AppConfig::parse("# comment\naccent=unknown\nbadline\n");
        assert_eq!(fallback.accent, AccentTheme::Glacier);
        assert_eq!(fallback.monitor_mode, MonitorMode::Primary);
        assert!(fallback.auto_hide_fullscreen);
        assert!(!fallback.quiet_mode);
        assert!(fallback.phone_sync_enabled);
        assert_eq!(fallback.phone_sync_port, crate::phone_sync::DEFAULT_SYNC_PORT);

        let tok = generate_pairing_token();
        assert_eq!(tok.len(), 6);
        assert!(tok.chars().all(|c| c.is_ascii_digit()));
    }
}
