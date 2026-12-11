/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vencord & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use url::Url;

pub const APP_NAME: &str = "Tuffcord";
pub const APP_ID: &str = "dev.fluffybento.tuffcord";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");
pub const REPO_URL: &str = "https://github.com/FluffyBento/Tuffcord";
pub const VENCORD_REPO: &str = "Vendicated/Vencord";

pub const MIN_WIDTH: u32 = 940;
pub const MIN_HEIGHT: u32 = 500;
pub const DEFAULT_WIDTH: u32 = 1280;
pub const DEFAULT_HEIGHT: u32 = 720;

pub const DISCORD_HOSTNAMES: &[&str] = &["discord.com", "canary.discord.com", "ptb.discord.com"];

pub fn is_discord_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    DISCORD_HOSTNAMES.contains(&host)
}

/// Domains allowed inside the embedded WebView (Discord + login captcha/challenge/auth frames)
pub fn is_allowed_embedded_url(raw: &str) -> bool {
    if raw.starts_with("about:") || raw.starts_with("blob:") || raw.starts_with("data:") {
        return true;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    h == "discord.com"
        || h.ends_with(".discord.com")
        || h == "discordapp.com"
        || h.ends_with(".discordapp.com")
        || h.ends_with(".discordapp.net")
        || h == "hcaptcha.com"
        || h.ends_with(".hcaptcha.com")
        || h.ends_with(".cloudflare.com")
        || h == "accounts.google.com"
        || h.ends_with(".gstatic.com")
        || h == "appleid.apple.com"
}

pub fn user_agent() -> String {
    format!("{APP_NAME}/{APP_VERSION} ({REPO_URL})")
}

pub fn browser_user_agent(custom: Option<&str>, os_override: Option<&str>) -> String {
    if let Some(ua) = custom {
        return ua.to_string();
    }
    let platform = os_override.unwrap_or(if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    });
    match platform {
        "windows" => "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36".to_string(),
        // On Linux WebKitGTK & macOS WKWebView, use a real WebKit/Safari UA so Discord enables Safari-compatible WebRTC
        _ => "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15".to_string(),
    }
}

pub fn data_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::var_os("TUFFCORD_USER_DATA_DIR")
            .or_else(|| std::env::var_os("VENCORD_USER_DATA_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::config_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("tuffcord")
            });

        let reset_marker = dir.join(".reset-pending");
        if reset_marker.exists() {
            for entry in [
                "sessionData",
                "settings",
                "themes",
                "userAssets",
                "settings.json",
                "state.json",
            ] {
                let target = dir.join(entry);
                if target.is_dir() {
                    let _ = fs::remove_dir_all(&target);
                } else if target.exists() {
                    let _ = fs::remove_file(&target);
                }
            }
            let _ = fs::remove_file(&reset_marker);
        }

        let _ = fs::create_dir_all(&dir);
        dir
    })
}

pub fn session_data_dir() -> PathBuf {
    let dir = data_dir().join("sessionData");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn vencord_settings_dir() -> PathBuf {
    let dir = data_dir().join("settings");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn vencord_quickcss_file() -> PathBuf {
    vencord_settings_dir().join("quickCss.css")
}

pub fn vencord_settings_file() -> PathBuf {
    vencord_settings_dir().join("settings.json")
}

pub fn vencord_themes_dir() -> PathBuf {
    let dir = data_dir().join("themes");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn vencord_files_dir() -> PathBuf {
    let dir = session_data_dir().join("vencordFiles");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn state_file() -> PathBuf {
    data_dir().join("state.json")
}

pub fn is_wayland() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false)
            || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub fn is_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
}

pub fn socket_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let base = PathBuf::from(runtime_dir);
        if let Ok(flatpak_id) = std::env::var("FLATPAK_ID") {
            return base.join("app").join(flatpak_id).join("tuffcord.sock");
        }
        return base.join("tuffcord.sock");
    }
    std::env::temp_dir().join("tuffcord.sock")
}

pub fn is_shortcut_action_valid(raw: &str) -> bool {
    let base = raw
        .strip_suffix(":down")
        .or_else(|| raw.strip_suffix(":up"))
        .unwrap_or(raw);
    matches!(
        base,
        "toggleMute" | "toggleDeafen" | "pushToTalk" | "toggleStream" | "toggleTheme"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_discord_urls_strictly() {
        assert!(is_discord_url("https://discord.com/channels/@me"));
        assert!(is_discord_url("https://canary.discord.com/app"));
        assert!(is_discord_url("https://ptb.discord.com/login"));
        assert!(!is_discord_url("http://discord.com/channels/@me"));
        assert!(!is_discord_url("https://evil-discord.com/channels/@me"));
        assert!(!is_discord_url("javascript:alert(1)"));
    }

    #[test]
    fn allows_login_captcha_and_discord_subdomains_in_embed() {
        assert!(is_allowed_embedded_url("https://newassets.hcaptcha.com/captcha/v1/123"));
        assert!(is_allowed_embedded_url("https://challenges.cloudflare.com/turnstile"));
        assert!(is_allowed_embedded_url("https://cdn.discordapp.com/assets/app.js"));
        assert!(!is_allowed_embedded_url("https://example.com/"));
    }

    #[test]
    fn validates_shortcut_commands() {
        assert!(is_shortcut_action_valid("toggleMute"));
        assert!(is_shortcut_action_valid("pushToTalk:down"));
        assert!(is_shortcut_action_valid("pushToTalk:up"));
        assert!(!is_shortcut_action_valid("invalidAction"));
    }
}
