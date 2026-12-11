/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::{settings_file, state_file, DEFAULT_HEIGHT, DEFAULT_WIDTH};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AudioSettings {
    #[serde(default)]
    pub workaround: bool,
    #[serde(default)]
    pub device_select: bool,
    #[serde(default)]
    pub granular_select: bool,
    #[serde(default)]
    pub ignore_virtual: bool,
    #[serde(default = "default_true")]
    pub ignore_devices: bool,
    #[serde(default = "default_true")]
    pub ignore_input_media: bool,
    #[serde(default = "default_true")]
    pub mute: bool,
    #[serde(default = "default_true")]
    pub only_speakers: bool,
    #[serde(default = "default_true")]
    pub only_default_speakers: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            workaround: false,
            device_select: false,
            granular_select: false,
            ignore_virtual: false,
            ignore_devices: true,
            ignore_input_media: true,
            mute: true,
            only_speakers: true,
            only_default_speakers: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBind {
    pub id: String,
    #[serde(default)]
    pub shortcut: Vec<u32>,
    #[serde(default)]
    pub action: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuffcordSettings {
    #[serde(default = "default_branch")]
    pub discord_branch: String,
    #[serde(default = "default_none")]
    pub transparency_option: String,
    #[serde(default = "default_policy")]
    pub web_rtc_ip_handling_policy: String,
    #[serde(default = "default_true")]
    pub tray: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub auto_start_minimized: bool,
    #[serde(default)]
    pub open_links_with_electron: bool,
    #[serde(default)]
    pub static_title: bool,
    #[serde(default)]
    pub enable_menu: bool,
    #[serde(default = "default_true")]
    pub enable_shadow: bool,
    #[serde(default = "default_true")]
    pub enable_rounded_corners: bool,
    #[serde(default)]
    pub disable_smooth_scroll: bool,
    #[serde(default = "default_true")]
    pub hardware_acceleration: bool,
    #[serde(default)]
    pub hardware_video_acceleration: bool,
    #[serde(default)]
    pub hardware_video_encoding: bool,
    #[serde(default = "default_true")]
    pub ar_rpc: bool,
    #[serde(default = "default_true")]
    pub app_badge: bool,
    #[serde(default)]
    pub enable_taskbar_flashing: bool,
    #[serde(default)]
    pub disable_min_size: bool,
    #[serde(default)]
    pub click_tray_to_show_hide: bool,
    #[serde(default)]
    pub native_title_bar: bool,

    #[serde(default = "default_true")]
    pub enable_splash_screen: bool,
    #[serde(default = "default_true")]
    pub splash_theming: bool,
    #[serde(default)]
    pub splash_pixelated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splash_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splash_background: Option<String>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_check_languages: Option<Vec<String>>,

    #[serde(default)]
    pub audio: AudioSettings,

    #[serde(default)]
    pub key_binds: Vec<KeyBind>,

    #[serde(default)]
    pub global_shortcuts_portal: bool,

    // --- Tuffcord Design & Liquid Glass Theme Options ---
    /// "default" | "glass"
    #[serde(default = "default_theme_style")]
    pub theme_style: String,
    /// "aurora-blue" | "jade-emerald" | "sunset-coral" | "orchid-violet" | "titanium-silver"
    #[serde(default = "default_glass_accent")]
    pub glass_accent: String,
    /// "subtle" | "balanced" | "vivid"
    #[serde(default = "default_glass_intensity")]
    pub glass_intensity: String,
    /// When true, replaces Discord's canvas with the translucent aurora background; when false, keeps the native/custom theme background while keeping Liquid Glass panels
    #[serde(default = "default_true")]
    pub glass_background: bool,

    // --- Tuffcord Screenshare Black-Line & Wayland/PipeWire Fixes ---
    /// Mitigates black horizontal/diagonal lines & DMA-BUF stride corruption on Linux Wayland/hybrid GPUs
    #[serde(default = "default_true")]
    pub screenshare_fix_black_lines: bool,
    /// "auto" | "linear-sanitizer" | "shm-only" | "off"
    #[serde(default = "default_capture_mode")]
    pub screenshare_capture_mode: String,
    /// Force even/16-aligned capture & encode dimensions so YUV420/NV12 strides never misalign
    #[serde(default = "default_true")]
    pub screenshare_align_dimensions: bool,
    /// Prefer clean software WebRTC encoding when VA-API/NVENC DMA-BUF causes scanline artifacts
    #[serde(default = "default_true")]
    pub screenshare_safe_encoder: bool,
    /// Preferred stream vertical resolution (720, 1080, 1440, or 0 for native source)
    #[serde(default = "default_screenshare_resolution")]
    pub screenshare_resolution: u32,
    /// Preferred stream FPS (15, 30, 60)
    #[serde(default = "default_screenshare_fps")]
    pub screenshare_fps: u32,
    /// Default stream audio behavior: "ask" | "none" | "app" | "system" | "browser"
    #[serde(default = "default_screenshare_audio_mode")]
    pub screenshare_audio_mode: String,
    /// Show Tuffcord Pre-Stream setup dialog before starting a screen share
    #[serde(default = "default_true")]
    pub screenshare_ask_before_share: bool,

    /// Microphone input gain multiplier (1.0 = 100%, up to 3.0 = 300%)
    #[serde(default = "default_mic_boost")]
    pub mic_boost: f32,

    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

fn default_true() -> bool {
    true
}
fn default_branch() -> String {
    "stable".to_string()
}
fn default_none() -> String {
    "none".to_string()
}
fn default_policy() -> String {
    "default".to_string()
}
fn default_theme_style() -> String {
    "glass".to_string()
}
fn default_glass_accent() -> String {
    "aurora-blue".to_string()
}
fn default_glass_intensity() -> String {
    "balanced".to_string()
}
fn default_capture_mode() -> String {
    "auto".to_string()
}
fn default_screenshare_resolution() -> u32 {
    1080
}
fn default_screenshare_fps() -> u32 {
    60
}
fn default_screenshare_audio_mode() -> String {
    "none".to_string()
}
fn default_mic_boost() -> f32 {
    1.0
}

impl Default for TuffcordSettings {
    fn default() -> Self {
        Self {
            discord_branch: default_branch(),
            transparency_option: default_none(),
            web_rtc_ip_handling_policy: default_policy(),
            tray: true,
            minimize_to_tray: true,
            auto_start_minimized: false,
            open_links_with_electron: false,
            static_title: false,
            enable_menu: false,
            enable_shadow: true,
            enable_rounded_corners: true,
            disable_smooth_scroll: false,
            hardware_acceleration: true,
            hardware_video_acceleration: false,
            hardware_video_encoding: false,
            ar_rpc: true,
            app_badge: true,
            enable_taskbar_flashing: false,
            disable_min_size: false,
            click_tray_to_show_hide: false,
            native_title_bar: false,
            enable_splash_screen: true,
            splash_theming: true,
            splash_pixelated: false,
            splash_color: None,
            splash_background: None,
            spell_check_languages: None,
            audio: AudioSettings::default(),
            key_binds: Vec::new(),
            global_shortcuts_portal: false,
            theme_style: default_theme_style(),
            glass_accent: default_glass_accent(),
            glass_intensity: default_glass_intensity(),
            glass_background: true,
            screenshare_fix_black_lines: true,
            screenshare_capture_mode: default_capture_mode(),
            screenshare_align_dimensions: true,
            screenshare_safe_encoder: true,
            screenshare_resolution: default_screenshare_resolution(),
            screenshare_fps: default_screenshare_fps(),
            screenshare_audio_mode: default_screenshare_audio_mode(),
            screenshare_ask_before_share: true,
            mic_boost: default_mic_boost(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
}

impl Default for WindowBounds {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snooze_until: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TuffcordState {
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub minimized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_bounds: Option<WindowBounds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_launch: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linux_auto_start_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vencord_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updater: Option<UpdaterState>,
}

pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[derive(Clone)]
pub struct SettingsStore {
    settings: Arc<RwLock<TuffcordSettings>>,
    state: Arc<RwLock<TuffcordState>>,
}

impl SettingsStore {
    pub fn load() -> Self {
        let mut settings = load_json_or_default::<TuffcordSettings>(&settings_file());
        if settings.theme_style != "default" {
            settings.theme_style = "glass".to_string();
        }
        let state = load_json_or_default::<TuffcordState>(&state_file());
        Self {
            settings: Arc::new(RwLock::new(settings)),
            state: Arc::new(RwLock::new(state)),
        }
    }

    pub fn get_settings(&self) -> TuffcordSettings {
        self.settings.read().expect("settings lock").clone()
    }

    pub fn set_settings(&self, next: TuffcordSettings) -> std::io::Result<()> {
        {
            let mut guard = self.settings.write().expect("settings lock");
            *guard = next.clone();
        }
        atomic_write_json(&settings_file(), &next)
    }

    pub fn update_settings<F: FnOnce(&mut TuffcordSettings)>(&self, f: F) -> std::io::Result<TuffcordSettings> {
        let updated = {
            let mut guard = self.settings.write().expect("settings lock");
            f(&mut guard);
            guard.clone()
        };
        atomic_write_json(&settings_file(), &updated)?;
        Ok(updated)
    }

    pub fn get_state(&self) -> TuffcordState {
        self.state.read().expect("state lock").clone()
    }

    pub fn update_state<F: FnOnce(&mut TuffcordState)>(&self, f: F) -> std::io::Result<TuffcordState> {
        let updated = {
            let mut guard = self.state.write().expect("state lock");
            f(&mut guard);
            guard.clone()
        };
        atomic_write_json(&state_file(), &updated)?;
        Ok(updated)
    }
}

fn load_json_or_default<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => T::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_enable_screenshare_fixes_and_preserve_glass_fields() {
        let s = TuffcordSettings::default();
        assert!(s.screenshare_fix_black_lines);
        assert!(s.screenshare_align_dimensions);
        assert!(s.screenshare_safe_encoder);
        assert_eq!(s.theme_style, "glass");
        assert_eq!(s.glass_accent, "aurora-blue");

        let json = serde_json::to_string(&s).unwrap();
        let parsed: TuffcordSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.theme_style, "glass");
        assert!(parsed.screenshare_fix_black_lines);
    }

    #[test]
    fn roundtrips_glass_theme_selection() {
        let s = TuffcordSettings {
            theme_style: "glass".to_string(),
            glass_accent: "jade-emerald".to_string(),
            glass_intensity: "vivid".to_string(),
            ..Default::default()
        };

        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["themeStyle"], "glass");
        assert_eq!(json["glassAccent"], "jade-emerald");
        assert_eq!(json["glassIntensity"], "vivid");

        let back: TuffcordSettings = serde_json::from_value(json).unwrap();
        assert_eq!(back.theme_style, "glass");
        assert_eq!(back.glass_accent, "jade-emerald");
    }
}
