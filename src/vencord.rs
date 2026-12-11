/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::{
    user_agent, vencord_files_dir, vencord_quickcss_file, vencord_settings_file, vencord_themes_dir,
    VENCORD_REPO,
};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

const REQUIRED_FILES: &[&str] = &["vencordDesktopRenderer.js", "vencordDesktopRenderer.css"];

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    assets: Vec<ReleaseAsset>,
}

pub fn resolve_vencord_dir(custom_dir: Option<&str>) -> PathBuf {
    if let Some(dir) = custom_dir {
        let path = PathBuf::from(dir);
        if is_valid_vencord_install(&path) {
            return path;
        }
    }
    vencord_files_dir()
}

pub fn is_valid_vencord_install(dir: &Path) -> bool {
    REQUIRED_FILES.iter().all(|name| dir.join(name).is_file())
}

/// If Vencord files already exist in a local cache, seed them once into Tuffcord's directory.
pub fn try_seed_from_local_cache(dest_dir: &Path) -> bool {
    if is_valid_vencord_install(dest_dir) {
        return true;
    }

    let Some(cfg) = dirs::config_dir() else {
        return false;
    };
    let legacy_dir = cfg.join("vesktop/sessionData/vencordFiles");
    if !is_valid_vencord_install(&legacy_dir) {
        return false;
    }

    if fs::create_dir_all(dest_dir).is_err() {
        return false;
    }

    for file in REQUIRED_FILES {
        if fs::copy(legacy_dir.join(file), dest_dir.join(file)).is_err() {
            return false;
        }
    }
    info!(
        "Seeded Vencord renderer files from local cache at {}",
        legacy_dir.display()
    );
    true
}

pub async fn download_vencord_files(dest_dir: &Path) -> Result<String, String> {
    fs::create_dir_all(dest_dir).map_err(|e| format!("Failed to create Vencord dir: {e}"))?;

    let client = reqwest::Client::builder()
        .user_agent(user_agent())
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

    let api_url = format!("https://api.github.com/repos/{VENCORD_REPO}/releases/latest");
    let mut req = client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json");
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        req = req.bearer_auth(token);
    }

    let release: GitHubRelease = req
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Vencord release: {e}"))?
        .error_for_status()
        .map_err(|e| format!("GitHub release HTTP error: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Failed to parse Vencord release JSON: {e}"))?;

    let assets: Vec<&ReleaseAsset> = release
        .assets
        .iter()
        .filter(|a| {
            REQUIRED_FILES
                .iter()
                .any(|req_name| a.name == *req_name)
        })
        .collect();

    if assets.len() < REQUIRED_FILES.len() {
        return Err("Latest Vencord release did not contain required desktop renderer files".into());
    }

    for asset in &assets {
        let bytes = client
            .get(&asset.browser_download_url)
            .send()
            .await
            .map_err(|e| format!("Failed to download {}: {e}", asset.name))?
            .error_for_status()
            .map_err(|e| format!("Download HTTP error for {}: {e}", asset.name))?
            .bytes()
            .await
            .map_err(|e| format!("Failed to read bytes for {}: {e}", asset.name))?;

        let tmp = dest_dir.join(format!("{}.tmp", asset.name));
        fs::write(&tmp, &bytes).map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, dest_dir.join(&asset.name))
            .map_err(|e| format!("Failed to finalize {}: {e}", asset.name))?;
    }

    info!("Downloaded Vencord {} to {}", release.tag_name, dest_dir.display());
    Ok(release.tag_name)
}

pub async fn ensure_vencord_files(custom_dir: Option<&str>, force_repair: bool) -> PathBuf {
    let dir = resolve_vencord_dir(custom_dir);
    if !force_repair && is_valid_vencord_install(&dir) {
        return dir;
    }

    if !force_repair && try_seed_from_local_cache(&dir) {
        return dir;
    }

    match download_vencord_files(&dir).await {
        Ok(tag) => info!("Vencord ready ({tag})"),
        Err(err) => warn!("Could not download Vencord files: {err}. Continuing with Tuffcord native layer."),
    }
    dir
}

pub fn read_vencord_renderer_js(dir: &Path) -> Option<String> {
    fs::read_to_string(dir.join("vencordDesktopRenderer.js")).ok()
}

pub fn read_vencord_renderer_css(dir: &Path) -> String {
    fs::read_to_string(dir.join("vencordDesktopRenderer.css")).unwrap_or_default()
}

pub fn read_vencord_settings_json() -> String {
    fs::read_to_string(vencord_settings_file()).unwrap_or_else(|_| "{}".to_string())
}

pub fn write_vencord_settings_json(content: &str) -> std::io::Result<()> {
    let path = vencord_settings_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn read_quick_css() -> String {
    fs::read_to_string(vencord_quickcss_file()).unwrap_or_default()
}

pub fn write_quick_css(css: &str) -> std::io::Result<()> {
    let path = vencord_quickcss_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, css)
}

pub fn list_themes() -> Vec<String> {
    let dir = vencord_themes_dir();
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".css") {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

pub fn read_theme_data(file_name: &str) -> Option<String> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return None;
    }
    let path = vencord_themes_dir().join(file_name);
    fs::read_to_string(path).ok()
}

pub fn delete_theme(file_name: &str) -> std::io::Result<()> {
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid theme filename",
        ));
    }
    let path = vencord_themes_dir().join(file_name);
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}
