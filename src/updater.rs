/*
 * Tuffcord Desktop Self-Updater (GitHub Releases)
 * Copyright (c) 2026 Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::APP_VERSION;
use crate::ipc::{open_external_url, AppCommand};
use crate::settings::{SettingsStore, UpdaterState};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;

const RELEASES_API_URL: &str = "https://api.github.com/repos/FluffyBento/Tuffcord/releases/latest";

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub has_update: bool,
    pub current_version: String,
    pub latest_version: String,
    pub html_url: String,
    pub notes: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub asset_size: u64,
    pub install_mode: String,
    pub suppressed: bool,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn select_platform_asset(assets: &[GithubAsset]) -> (Option<&GithubAsset>, &'static str) {
    #[cfg(target_os = "windows")]
    {
        let asset = assets
            .iter()
            .find(|a| a.name.ends_with(".exe"))
            .or_else(|| assets.iter().find(|a| a.name.contains("windows")));
        return (asset, "exe");
    }

    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("APPIMAGE").is_some() {
            let asset = assets.iter().find(|a| a.name.ends_with(".AppImage"));
            return (asset, "appimage");
        }
        let asset = assets.iter().find(|a| a.name.ends_with(".rpm"));
        return (asset, "rpm");
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = assets;
        (None, "manual")
    }
}

fn is_trusted_release_url(raw: &str) -> bool {
    raw.starts_with("https://github.com/FluffyBento/Tuffcord/")
        || raw.starts_with("https://objects.githubusercontent.com/")
        || raw.starts_with("https://release-assets.githubusercontent.com/")
}

pub async fn check_for_update(store: &SettingsStore, force: bool) -> Result<UpdateCheckResult, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("Tuffcord/{APP_VERSION}"))
        .build()
        .map_err(|e| e.to_string())?;

    let rel: GithubRelease = client
        .get(RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("GitHub API error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Invalid release JSON: {e}"))?;

    if rel.draft || rel.prerelease {
        return Ok(UpdateCheckResult {
            has_update: false,
            current_version: APP_VERSION.to_string(),
            latest_version: APP_VERSION.to_string(),
            html_url: rel.html_url,
            notes: String::new(),
            asset_name: None,
            download_url: None,
            asset_size: 0,
            install_mode: "none".into(),
            suppressed: false,
        });
    }

    let latest_clean = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = is_newer_version(APP_VERSION, &latest_clean);
    let (asset, install_mode) = select_platform_asset(&rel.assets);

    let suppressed = if !force && has_update {
        let state = store.get_state();
        if let Some(up) = state.updater {
            let ignored = up
                .ignored_version
                .as_deref()
                .is_some_and(|v| v.trim_start_matches(['v', 'V']) == latest_clean);
            let snoozed = up.snooze_until.is_some_and(|ts| ts > now_unix_secs());
            ignored || snoozed
        } else {
            false
        }
    } else {
        false
    };

    let notes = rel
        .body
        .lines()
        .take(12)
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(900)
        .collect();

    Ok(UpdateCheckResult {
        has_update,
        current_version: APP_VERSION.to_string(),
        latest_version: latest_clean,
        html_url: rel.html_url,
        notes,
        asset_name: asset.map(|a| a.name.clone()),
        download_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size: asset.map(|a| a.size).unwrap_or(0),
        install_mode: install_mode.to_string(),
        suppressed,
    })
}

pub fn dismiss_update(store: &SettingsStore, mode: &str, version: &str) -> Result<Value, String> {
    let clean_ver = version.trim().trim_start_matches(['v', 'V']).to_string();
    store
        .update_state(|st| {
            let up = st.updater.get_or_insert_with(UpdaterState::default);
            match mode {
                "ignore" => {
                    if !clean_ver.is_empty() {
                        up.ignored_version = Some(clean_ver);
                    }
                }
                _ => {
                    up.snooze_until = Some(now_unix_secs().saturating_add(24 * 3600));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}

pub async fn download_and_install_update(
    download_url: &str,
    asset_name: &str,
    html_url: &str,
    proxy: &UnboundedSender<AppCommand>,
) -> Result<Value, String> {
    if !is_trusted_release_url(download_url) {
        if !html_url.is_empty() {
            let _ = open_external_url(html_url);
        }
        return Err("Untrusted download URL; opened release page instead".into());
    }

    let safe_name = Path::new(asset_name)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .ok_or("Invalid asset filename")?;

    let client = reqwest::Client::builder()
        .user_agent(format!("Tuffcord/{APP_VERSION}"))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Download HTTP error: {e}"))?;

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading update payload: {e}"))?;

    #[cfg(target_os = "linux")]
    {
        if let Some(appimage_env) = std::env::var_os("APPIMAGE") {
            let appimage_path = PathBuf::from(&appimage_env);
            let tmp_path = appimage_path.with_extension("AppImage.new");
            if fs::write(&tmp_path, &bytes).is_ok() {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755));
                if fs::rename(&tmp_path, &appimage_path).is_ok() {
                    let _ = Command::new(&appimage_path).spawn();
                    let _ = proxy.send(AppCommand::Quit);
                    return Ok(json!({
                        "started": true,
                        "message": "Updated AppImage and relaunching..."
                    }));
                }
            }
            let _ = fs::remove_file(&tmp_path);
        }

        let dl_path = std::env::temp_dir().join(safe_name);
        fs::write(&dl_path, &bytes).map_err(|e| format!("Failed writing update file: {e}"))?;
        if safe_name.ends_with(".rpm") {
            let spawned = Command::new("pkexec")
                .args(["dnf", "install", "-y"])
                .arg(&dl_path)
                .spawn()
                .or_else(|_| Command::new("pkexec").args(["rpm", "-Uvh"]).arg(&dl_path).spawn());
            if spawned.is_ok() {
                return Ok(json!({
                    "started": true,
                    "message": "Installer launched via pkexec. Restart Tuffcord after the package update completes."
                }));
            }
        }
        if !html_url.is_empty() {
            let _ = open_external_url(html_url);
        }
        return Ok(json!({
            "started": false,
            "message": format!("Downloaded update to {}", dl_path.display())
        }));
    }

    #[cfg(target_os = "windows")]
    {
        let dl_path = std::env::temp_dir().join(safe_name);
        fs::write(&dl_path, &bytes).map_err(|e| format!("Failed writing installer: {e}"))?;
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(&dl_path)
            .spawn()
            .map_err(|e| format!("Failed launching installer: {e}"))?;
        let _ = proxy.send(AppCommand::Quit);
        return Ok(json!({
            "started": true,
            "message": "Windows installer started. Closing Tuffcord to apply update..."
        }));
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (bytes, safe_name, proxy);
        if !html_url.is_empty() {
            let _ = open_external_url(html_url);
        }
        Ok(json!({
            "started": false,
            "message": "Opened release page in browser."
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer_version("1.8.7", "v1.8.8"));
        assert!(is_newer_version("1.8.7", "1.9.0"));
        assert!(is_newer_version("1.8.7", "2.0.0"));
        assert!(!is_newer_version("1.8.7", "v1.8.7"));
        assert!(!is_newer_version("1.8.7", "1.8.6"));
    }

    #[test]
    fn validates_trusted_github_urls() {
        assert!(is_trusted_release_url(
            "https://github.com/FluffyBento/Tuffcord/releases/download/v1.8.8/Tuffcord.AppImage"
        ));
        assert!(is_trusted_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!is_trusted_release_url("https://evil.example.com/payload.exe"));
    }
}
