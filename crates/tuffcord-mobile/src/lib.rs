/*
 * Tuffcord Mobile (Pure-Rust JNI core for Android)
 * Copyright (c) 2026 Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jstring};
use jni::JNIEnv;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_DESCRIPTION: &str = "Tuffcord - Fast pure-Rust Discord client with Vencord, ColorOS 17 theming, and mobile + Linux enhancements";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MobileSettings {
    pub discord_branch: String,
    pub theme_style: String,
    pub color_os_accent: String,
    pub color_os_glass_intensity: String,
    pub mic_boost: f32,
    pub hardware_acceleration: bool,
    pub screenshare_fix_black_lines: bool,
    pub screenshare_capture_mode: String,
    pub screenshare_align_dimensions: bool,
    pub screenshare_safe_encoder: bool,
    pub screenshare_resolution: u32,
    pub screenshare_fps: u32,
    pub screenshare_audio_mode: String,
    pub screenshare_ask_before_share: bool,
    pub hardware_video_encoding: bool,
}

impl Default for MobileSettings {
    fn default() -> Self {
        Self {
            discord_branch: "stable".to_string(),
            theme_style: "coloros17".to_string(),
            color_os_accent: "aurora-blue".to_string(),
            color_os_glass_intensity: "balanced".to_string(),
            mic_boost: 1.4,
            hardware_acceleration: true,
            screenshare_fix_black_lines: false,
            screenshare_capture_mode: "auto".to_string(),
            screenshare_align_dimensions: true,
            screenshare_safe_encoder: false,
            screenshare_resolution: 1080,
            screenshare_fps: 30,
            screenshare_audio_mode: "none".to_string(),
            screenshare_ask_before_share: true,
            hardware_video_encoding: true,
        }
    }
}

fn settings_file(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

fn vencord_dir(dir: &Path) -> PathBuf {
    dir.join("vencord")
}

fn vencord_settings_file(dir: &Path) -> PathBuf {
    dir.join("vencord-settings").join("settings.json")
}

fn quick_css_file(dir: &Path) -> PathBuf {
    dir.join("vencord-settings").join("quickCss.css")
}

fn themes_dir(dir: &Path) -> PathBuf {
    dir.join("themes")
}

fn load_settings(dir: &Path) -> MobileSettings {
    fs::read_to_string(settings_file(dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_settings(dir: &Path, settings: &MobileSettings) -> Result<(), String> {
    let _ = fs::create_dir_all(dir);
    let data = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(settings_file(dir), data).map_err(|e| e.to_string())
}

pub fn build_bootstrap_scripts_json(dir: &Path) -> String {
    let settings = load_settings(dir);
    let v_settings: Value = fs::read_to_string(vencord_settings_file(dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));
    let quick_css = fs::read_to_string(quick_css_file(dir)).unwrap_or_default();
    let vdir = vencord_dir(dir);
    let vencord_js = fs::read_to_string(vdir.join("vencordDesktopRenderer.js")).unwrap_or_default();
    let vencord_css =
        fs::read_to_string(vdir.join("vencordDesktopRenderer.css")).unwrap_or_default();

    let themes: Vec<String> = fs::read_dir(themes_dir(dir))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".css") {
                Some(name)
            } else {
                None
            }
        })
        .collect();

    let bootstrap = json!({
        "version": APP_VERSION,
        "description": APP_DESCRIPTION,
        "platform": "android",
        "settings": settings,
        "vencordSettings": v_settings,
        "quickCss": quick_css,
        "themes": themes,
        "vencordCss": vencord_css,
        "colorOs17Css": include_str!("../../../src/assets/coloros17.css"),
        "autostartEnabled": false,
        "keybindSocketPath": "",
        "gpu": {
            "sessionType": "android",
            "desktop": "Android WebView",
            "vendors": ["Mobile GPU"],
            "isHybridGpu": false,
            "dmabufSinkDisabled": false,
            "videoconvertScaleForced": false,
            "dmabufRendererDisabled": false,
            "safeSoftwareEncoderForced": false
        }
    });
    let boot_json = serde_json::to_string(&bootstrap).unwrap_or_else(|_| "{}".to_string());

    let native_bridge = include_str!("../../../src/assets/native_bridge.js");
    let tuffcord_renderer = include_str!("../../../src/assets/tuffcord_renderer.js");

    let pre_script = format!(
        r#"(function() {{
if (!/(^|\.)discord\.com$/.test(location.hostname)) return;
if (window.__TUFFCORD_BOOTSTRAPPED__) return;
window.__TUFFCORD_BOOTSTRAPPED__ = true;
window.__TUFFCORD_BOOTSTRAP__ = {boot_json};
try {{
{native_bridge}
}} catch (e) {{ console.error("[Tuffcord] native_bridge error:", e); }}
}})();"#,
    );

    let vencord_script = if vencord_js.is_empty() {
        String::new()
    } else {
        format!(
            "if (/(^|\\.)discord\\.com$/.test(location.hostname) && !window.Vencord) {{\n\
             {vencord_js}\n\
             if (typeof Vencord !== 'undefined') window.Vencord = Vencord;\n\
             }}"
        )
    };

    let post_script = format!(
        r#"(function() {{
if (!/(^|\.)discord\.com$/.test(location.hostname)) return;
if (window.__TUFFCORD_RENDERER_RAN__) return;
window.__TUFFCORD_RENDERER_RAN__ = true;
try {{
{tuffcord_renderer}
}} catch (e) {{ console.error("[Tuffcord] renderer error:", e); }}
}})();"#,
    );

    let mut scripts = vec![pre_script];
    if !vencord_script.is_empty() {
        scripts.push(vencord_script);
    }
    scripts.push(post_script);

    serde_json::to_string(&scripts).unwrap_or_else(|_| "[]".to_string())
}

#[derive(Deserialize)]
struct IpcReq {
    id: u64,
    method: String,
    #[serde(default)]
    args: Value,
}

pub fn dispatch_ipc(dir: &Path, raw: &str) -> String {
    let Ok(req) = serde_json::from_str::<IpcReq>(raw) else {
        return json!({ "id": 0, "ok": false, "result": "Invalid JSON", "action": Value::Null })
            .to_string();
    };

    let mut action: Option<String> = None;
    let res: Result<Value, String> = match req.method.as_str() {
        "TuffcordGetSettings" => {
            serde_json::to_value(load_settings(dir)).map_err(|e| e.to_string())
        }
        "TuffcordSetSettings" => {
            match serde_json::from_value::<MobileSettings>(req.args) {
                Ok(next) => save_settings(dir, &next).map(|()| Value::Null),
                Err(e) => Err(format!("Invalid settings: {e}")),
            }
        }
        "VencordGetSettings" => {
            let s = fs::read_to_string(vencord_settings_file(dir)).unwrap_or_else(|_| "{}".into());
            Ok(Value::String(s))
        }
        "VencordSetSettings" => {
            let path = vencord_settings_file(dir);
            if let Some(p) = path.parent() {
                let _ = fs::create_dir_all(p);
            }
            let content = match req.args {
                Value::String(s) => s,
                other => serde_json::to_string_pretty(&other).unwrap_or_else(|_| "{}".into()),
            };
            fs::write(path, content)
                .map(|()| Value::Null)
                .map_err(|e| e.to_string())
        }
        "VencordGetQuickCss" => {
            Ok(Value::String(fs::read_to_string(quick_css_file(dir)).unwrap_or_default()))
        }
        "VencordSetQuickCss" => {
            let path = quick_css_file(dir);
            if let Some(p) = path.parent() {
                let _ = fs::create_dir_all(p);
            }
            let css = req.args.as_str().unwrap_or_default();
            fs::write(path, css)
                .map(|()| Value::Null)
                .map_err(|e| e.to_string())
        }
        "VencordGetThemesList" => {
            let list: Vec<String> = fs::read_dir(themes_dir(dir))
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.ends_with(".css") { Some(n) } else { None }
                })
                .collect();
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "VencordGetThemeData" => {
            let name = req.args.as_str().unwrap_or_default();
            if name.contains('/') || name.contains('\\') || name.contains("..") {
                Err("Invalid theme path".into())
            } else {
                Ok(Value::String(
                    fs::read_to_string(themes_dir(dir).join(name)).unwrap_or_default(),
                ))
            }
        }
        "VencordOpenExternal" => {
            if let Some(url) = req.args.as_str() {
                action = Some(format!("open_external:{url}"));
            }
            Ok(Value::Null)
        }
        "VencordCspIsDomainAllowed" => Ok(Value::Bool(true)),
        "AppRelaunch" => {
            action = Some("relaunch".into());
            Ok(Value::Null)
        }
        "RepairVencord" => {
            let _ = fs::remove_dir_all(vencord_dir(dir));
            action = Some("repair".into());
            Ok(Value::Null)
        }
        "ResetTuffcord" => {
            let _ = fs::remove_dir_all(dir);
            action = Some("repair".into());
            Ok(Value::Null)
        }
        _ => Ok(Value::Null),
    };

    match res {
        Ok(val) => json!({ "id": req.id, "ok": true, "result": val, "action": action }).to_string(),
        Err(err) => {
            json!({ "id": req.id, "ok": false, "result": err, "action": action }).to_string()
        }
    }
}

fn jstr_to_string(env: &mut JNIEnv, s: JString) -> String {
    env.get_string(&s)
        .map(|js| js.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn string_to_jstring(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_io_github_fluffybento_tuffcord_NativeBridge_hasVencordFiles(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
) -> jboolean {
    let dir = vencord_dir(&PathBuf::from(jstr_to_string(&mut env, data_dir)));
    let ok = dir.join("vencordDesktopRenderer.js").exists()
        && dir.join("vencordDesktopRenderer.css").exists();
    if ok { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_io_github_fluffybento_tuffcord_NativeBridge_saveVencordFiles(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
    js: JString,
    css: JString,
) {
    let dir = vencord_dir(&PathBuf::from(jstr_to_string(&mut env, data_dir)));
    let _ = fs::create_dir_all(&dir);
    let js_body = jstr_to_string(&mut env, js);
    let css_body = jstr_to_string(&mut env, css);
    if !js_body.is_empty() {
        let _ = fs::write(dir.join("vencordDesktopRenderer.js"), js_body);
    }
    if !css_body.is_empty() {
        let _ = fs::write(dir.join("vencordDesktopRenderer.css"), css_body);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_io_github_fluffybento_tuffcord_NativeBridge_buildBootstrapScripts(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
) -> jstring {
    let dir = PathBuf::from(jstr_to_string(&mut env, data_dir));
    let json = build_bootstrap_scripts_json(&dir);
    string_to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_io_github_fluffybento_tuffcord_NativeBridge_dispatchIpc(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
    payload: JString,
) -> jstring {
    let dir = PathBuf::from(jstr_to_string(&mut env, data_dir));
    let raw = jstr_to_string(&mut env, payload);
    let reply = dispatch_ipc(&dir, &raw);
    string_to_jstring(&env, &reply)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_io_github_fluffybento_tuffcord_NativeBridge_getStartUrl(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
) -> jstring {
    let dir = PathBuf::from(jstr_to_string(&mut env, data_dir));
    let settings = load_settings(&dir);
    let sub = match settings.discord_branch.as_str() {
        "canary" => "canary.",
        "ptb" => "ptb.",
        _ => "",
    };
    string_to_jstring(&env, &format!("https://{sub}discord.com/channels/@me"))
}
