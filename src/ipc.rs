/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::{
    data_dir, socket_path, vencord_quickcss_file, vencord_settings_dir, vencord_themes_dir,
    APP_DESCRIPTION, APP_VERSION,
};
use crate::gpu_info::GpuDiagnostics;
#[cfg(target_os = "linux")]
use crate::linux::{autostart, dbus, virtmic};
use crate::rpc::RpcService;
use crate::settings::{SettingsStore, TuffcordSettings};
use crate::vencord;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc::UnboundedSender;
use tracing::{debug, warn};
use url::Url;

#[derive(Debug, Clone)]
pub enum AppCommand {
    Focus,
    ShowHide,
    Minimize,
    Maximize,
    Close,
    Relaunch,
    RepairVencord,
    OpenAbout,
    EvalJs(String),
    RunShortcut(String),
    Navigate(String),
    Quit,
}

#[derive(Debug, Deserialize)]
pub struct IpcRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub version: String,
    pub description: String,
    pub platform: String,
    pub settings: TuffcordSettings,
    pub vencord_settings: Value,
    pub quick_css: String,
    pub themes: Vec<String>,
    pub vencord_css: String,
    pub glass_css: String,
    pub autostart_enabled: bool,
    pub keybind_socket_path: String,
    pub gpu: GpuDiagnostics,
}

#[derive(Clone)]
pub struct IpcState {
    pub store: SettingsStore,
    pub gpu: GpuDiagnostics,
    pub rpc: RpcService,
    pub proxy: UnboundedSender<AppCommand>,
    pub csp_overrides: Arc<RwLock<HashMap<String, Vec<String>>>>,
}

pub fn build_bootstrap_payload(
    store: &SettingsStore,
    gpu: &GpuDiagnostics,
    vencord_dir: &Path,
) -> BootstrapPayload {
    let settings = store.get_settings();
    let vencord_settings =
        serde_json::from_str(&vencord::read_vencord_settings_json()).unwrap_or(json!({}));
    let vencord_css = vencord::read_vencord_renderer_css(vencord_dir);

    #[cfg(target_os = "linux")]
    let autostart_enabled = autostart::is_enabled(store);
    #[cfg(not(target_os = "linux"))]
    let autostart_enabled = false;

    BootstrapPayload {
        version: APP_VERSION.to_string(),
        description: APP_DESCRIPTION.to_string(),
        platform: std::env::consts::OS.to_string(),
        settings,
        vencord_settings,
        quick_css: vencord::read_quick_css(),
        themes: vencord::list_themes(),
        vencord_css,
        glass_css: include_str!("assets/glass_theme.css").to_string(),
        autostart_enabled,
        keybind_socket_path: socket_path().to_string_lossy().to_string(),
        gpu: gpu.clone(),
    }
}

impl IpcState {
    #[allow(dead_code)]
    pub fn build_bootstrap(&self, vencord_dir: &Path) -> BootstrapPayload {
        build_bootstrap_payload(&self.store, &self.gpu, vencord_dir)
    }

    pub fn handle_message(&self, raw: &str) {
        let Ok(req) = serde_json::from_str::<IpcRequest>(raw) else {
            warn!("Invalid IPC message from WebView");
            return;
        };
        let state = self.clone();
        tokio::spawn(async move {
            let result = state.dispatch(&req.method, req.args).await;
            let js = match result {
                Ok(val) => {
                    let json_str = serde_json::to_string(&val).unwrap_or_else(|_| "null".into());
                    format!(
                        "window.__tuffcordResolveIpc && window.__tuffcordResolveIpc({}, true, {});",
                        req.id, json_str
                    )
                }
                Err(err) => {
                    let err_json = serde_json::to_string(&err).unwrap_or_else(|_| "\"IPC error\"".into());
                    format!(
                        "window.__tuffcordResolveIpc && window.__tuffcordResolveIpc({}, false, {});",
                        req.id, err_json
                    )
                }
            };
            let _ = state.proxy.send(AppCommand::EvalJs(js));
        });
    }

    async fn dispatch(&self, method: &str, args: Value) -> Result<Value, String> {
        debug!("IPC call: {method}");
        match method {
            "TuffcordGetSettings" => {
                serde_json::to_value(self.store.get_settings()).map_err(|e| e.to_string())
            }
            "TuffcordSetSettings" => {
                let next: TuffcordSettings =
                    serde_json::from_value(args).map_err(|e| format!("Invalid settings: {e}"))?;
                self.store
                    .set_settings(next)
                    .map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            "TuffcordGetDiagnostics" => {
                let games = self.rpc.get_running_games().await;
                Ok(json!({
                    "gpu": self.gpu,
                    "runningGames": games,
                    "version": APP_VERSION,
                    "description": APP_DESCRIPTION
                }))
            }
            "GamesList" => {
                let games = self.rpc.get_running_games().await;
                serde_json::to_value(games).map_err(|e| e.to_string())
            }
            "VencordGetSettings" => {
                let val: Value = serde_json::from_str(&vencord::read_vencord_settings_json())
                    .unwrap_or(json!({}));
                Ok(val)
            }
            "VencordSetSettings" => {
                let content = args
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| serde_json::to_string_pretty(&args).unwrap_or_else(|_| "{}".into()));
                vencord::write_vencord_settings_json(&content).map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            "VencordGetQuickCss" => Ok(Value::String(vencord::read_quick_css())),
            "VencordSetQuickCss" => {
                let css = args.as_str().unwrap_or_default();
                vencord::write_quick_css(css).map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            "VencordGetThemesList" => Ok(json!(vencord::list_themes())),
            "VencordGetThemeData" => {
                let name = args.as_str().ok_or("Missing theme name")?;
                Ok(vencord::read_theme_data(name)
                    .map(Value::String)
                    .unwrap_or(Value::Null))
            }
            "VencordDeleteTheme" => {
                let name = args.as_str().ok_or("Missing theme name")?;
                vencord::delete_theme(name).map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            "VencordOpenThemesFolder" => {
                open_path_in_os(&vencord_themes_dir());
                Ok(Value::Null)
            }
            "VencordOpenSettingsFolder" => {
                open_path_in_os(&vencord_settings_dir());
                Ok(Value::Null)
            }
            "VencordOpenQuickCss" => {
                let file = vencord_quickcss_file();
                if !file.exists() {
                    let _ = vencord::write_quick_css("");
                }
                open_path_in_os(&file);
                Ok(Value::Null)
            }
            "VencordOpenExternal" => {
                let url = args.as_str().ok_or("Missing URL")?;
                open_external_url(url)?;
                Ok(Value::Null)
            }
            "VencordCspIsDomainAllowed" => Ok(Value::Bool(true)),
            "VencordCspRequestAddOverride" => {
                if let Some(url) = args.get("url").and_then(Value::as_str) {
                    let dirs = args
                        .get("directives")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    self.csp_overrides
                        .write()
                        .expect("csp lock")
                        .insert(url.to_string(), dirs);
                }
                Ok(Value::String("ok".into()))
            }
            "VencordCspRemoveOverride" => {
                if let Some(url) = args.as_str() {
                    self.csp_overrides.write().expect("csp lock").remove(url);
                }
                Ok(Value::Null)
            }
            "TuffcordCheckUpdate" => {
                let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
                let info = crate::updater::check_for_update(&self.store, force).await?;
                serde_json::to_value(info).map_err(|e| e.to_string())
            }
            "TuffcordInstallUpdate" => {
                let download_url = args
                    .get("downloadUrl")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let asset_name = args
                    .get("assetName")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let html_url = args
                    .get("htmlUrl")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                crate::updater::download_and_install_update(
                    download_url,
                    asset_name,
                    html_url,
                    &self.proxy,
                )
                .await
            }
            "TuffcordDismissUpdate" => {
                let mode = args.get("mode").and_then(Value::as_str).unwrap_or("snooze");
                let version = args.get("version").and_then(Value::as_str).unwrap_or_default();
                crate::updater::dismiss_update(&self.store, mode, version)
            }
            "TuffcordHttpFetch" => {
                let raw_url = args
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or("Missing url")?;
                let parsed = Url::parse(raw_url).map_err(|e| format!("Invalid URL: {e}"))?;
                if parsed.scheme() != "https" {
                    return Err("Only HTTPS external fetch is allowed".into());
                }
                let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
                let is_allowed_host = host == "vencord.dev"
                    || host.ends_with(".vencord.dev")
                    || host == "raw.githubusercontent.com"
                    || host == "gist.githubusercontent.com"
                    || host == "api.github.com"
                    || host.ends_with(".github.io")
                    || self
                        .csp_overrides
                        .read()
                        .expect("csp lock")
                        .keys()
                        .any(|k| raw_url.starts_with(k) || k.contains(&host));
                if !is_allowed_host {
                    return Err(format!("Blocked unpermitted external fetch host: {host}"));
                }

                let method_str = args
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("GET")
                    .to_ascii_uppercase();
                let method = reqwest::Method::from_bytes(method_str.as_bytes())
                    .map_err(|e| format!("Invalid HTTP method: {e}"))?;

                let client = reqwest::Client::builder()
                    .user_agent(format!("Tuffcord/{APP_VERSION}"))
                    .build()
                    .map_err(|e| e.to_string())?;

                let mut req_builder = client.request(method, raw_url);
                if let Some(hdrs) = args.get("headers").and_then(Value::as_object) {
                    for (k, v) in hdrs {
                        if let Some(vs) = v.as_str() {
                            let lower = k.to_ascii_lowercase();
                            if lower != "host" && lower != "content-length" && lower != "origin" {
                                req_builder = req_builder.header(k.as_str(), vs);
                            }
                        }
                    }
                }
                req_builder = req_builder.header("Origin", "https://discord.com");

                if let Some(b64) = args.get("bodyBase64").and_then(Value::as_str) {
                    let bytes = decode_base64(b64).map_err(|e| format!("Invalid bodyBase64: {e}"))?;
                    req_builder = req_builder.body(bytes);
                } else if let Some(body) = args.get("body").and_then(Value::as_str) {
                    req_builder = req_builder.body(body.to_string());
                }

                let resp = req_builder.send().await.map_err(|e| e.to_string())?;
                let status = resp.status().as_u16();
                let status_text = resp
                    .status()
                    .canonical_reason()
                    .unwrap_or("")
                    .to_string();
                let mut out_headers = Vec::new();
                for (name, val) in resp.headers() {
                    if let Ok(s) = val.to_str() {
                        out_headers.push(json!([name.as_str(), s]));
                    }
                }
                let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
                let body_b64 = encode_base64(&bytes);

                Ok(json!({
                    "status": status,
                    "statusText": status_text,
                    "headers": out_headers,
                    "bodyBase64": body_b64
                }))
            }
            "AutostartEnable" => {
                #[cfg(target_os = "linux")]
                {
                    autostart::enable(&self.store)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Ok(Value::Null)
            }
            "AutostartDisable" => {
                #[cfg(target_os = "linux")]
                {
                    autostart::disable(&self.store)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Ok(Value::Null)
            }
            "VirtmicList" => {
                #[cfg(target_os = "linux")]
                {
                    let granular = self.store.get_settings().audio.granular_select;
                    let res = virtmic::list_targets(granular);
                    serde_json::to_value(res).map_err(|e| e.to_string())
                }
                #[cfg(not(target_os = "linux"))]
                Ok(json!({ "ok": false, "targets": [], "hasPipewirePulse": false, "isGlibCxxOutdated": false }))
            }
            "VirtmicStart" => {
                #[cfg(target_os = "linux")]
                {
                    let include: Vec<HashMap<String, String>> =
                        serde_json::from_value(args).unwrap_or_default();
                    let audio_cfg = self.store.get_settings().audio;
                    let ok = virtmic::start(include, Vec::new(), false, &audio_cfg);
                    Ok(Value::Bool(ok))
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = args;
                    Ok(Value::Bool(false))
                }
            }
            "VirtmicStartSystem" => {
                #[cfg(target_os = "linux")]
                {
                    let exclude: Vec<HashMap<String, String>> =
                        serde_json::from_value(args).unwrap_or_default();
                    let audio_cfg = self.store.get_settings().audio;
                    let ok = virtmic::start(Vec::new(), exclude, true, &audio_cfg);
                    Ok(Value::Bool(ok))
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = args;
                    Ok(Value::Bool(false))
                }
            }
            "VirtmicUnmute" => {
                #[cfg(target_os = "linux")]
                {
                    Ok(Value::Bool(virtmic::unmute()))
                }
                #[cfg(not(target_os = "linux"))]
                Ok(Value::Bool(false))
            }
            "VirtmicStop" => {
                #[cfg(target_os = "linux")]
                virtmic::stop();
                Ok(Value::Null)
            }
            "WinFocus" => {
                let _ = self.proxy.send(AppCommand::Focus);
                Ok(Value::Null)
            }
            "WinMinimize" => {
                let _ = self.proxy.send(AppCommand::Minimize);
                Ok(Value::Null)
            }
            "WinMaximize" => {
                let _ = self.proxy.send(AppCommand::Maximize);
                Ok(Value::Null)
            }
            "WinClose" => {
                let _ = self.proxy.send(AppCommand::Close);
                Ok(Value::Null)
            }
            "AppRelaunch" => {
                let _ = self.proxy.send(AppCommand::Relaunch);
                Ok(Value::Null)
            }
            "RepairVencord" => {
                let _ = self.proxy.send(AppCommand::RepairVencord);
                Ok(Value::Null)
            }
            "ResetTuffcord" => {
                let _ = std::fs::write(data_dir().join(".reset-pending"), "");
                let _ = self.proxy.send(AppCommand::Relaunch);
                Ok(Value::Null)
            }
            "OpenAboutWindow" => {
                let _ = self.proxy.send(AppCommand::OpenAbout);
                Ok(Value::Null)
            }
            "OpenGnomeAppSettings" => {
                #[cfg(target_os = "linux")]
                {
                    let ok = dbus::open_gnome_app_settings(crate::constants::APP_ID).await;
                    Ok(Value::Bool(ok))
                }
                #[cfg(not(target_os = "linux"))]
                Ok(Value::Bool(false))
            }
            "ClipboardCopyImage" => {
                let bytes_val = args
                    .get("bytes")
                    .and_then(Value::as_array)
                    .ok_or("Missing image bytes")?;
                let bytes: Vec<u8> = bytes_val
                    .iter()
                    .filter_map(|v| v.as_u64().map(|n| n as u8))
                    .collect();
                let img = image::load_from_memory(&bytes)
                    .map_err(|e| format!("Invalid image: {e}"))?
                    .into_rgba8();
                let (w, h) = img.dimensions();
                let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
                cb.set_image(arboard::ImageData {
                    width: w as usize,
                    height: h as usize,
                    bytes: std::borrow::Cow::Owned(img.into_raw()),
                })
                .map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            _ => Ok(Value::Null),
        }
    }
}

pub fn open_external_url(raw: &str) -> Result<(), String> {
    let parsed = Url::parse(raw).map_err(|e| format!("Invalid URL: {e}"))?;
    match parsed.scheme() {
        "https" | "http" | "mailto" => {}
        other => return Err(format!("Blocked external scheme: {other}")),
    }

    #[cfg(target_os = "linux")]
    let cmd = Command::new("xdg-open").arg(raw).spawn();
    #[cfg(target_os = "macos")]
    let cmd = Command::new("open").arg(raw).spawn();
    #[cfg(target_os = "windows")]
    let cmd = Command::new("cmd").args(["/C", "start", "", raw]).spawn();

    cmd.map_err(|e| format!("Failed to open URL: {e}"))?;
    Ok(())
}

fn open_path_in_os(path: &Path) {
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(path).spawn();
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in clean {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("Unexpected base64 character".into()),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        let raw = b"\x00\x01\xffhello vencord cloud\x78\x9c";
        let enc = encode_base64(raw);
        let dec = decode_base64(&enc).unwrap();
        assert_eq!(dec, raw);
    }
}
