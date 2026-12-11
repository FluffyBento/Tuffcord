/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2026 Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::cli::{CliArgs, OzonePlatform};
use crate::constants::is_wayland;
use crate::settings::TuffcordSettings;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use tracing::info;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuDiagnostics {
    pub session_type: String,
    pub desktop: String,
    pub vendors: Vec<String>,
    pub is_hybrid_gpu: bool,
    pub dmabuf_sink_disabled: bool,
    pub videoconvert_scale_forced: bool,
    pub dmabuf_renderer_disabled: bool,
    pub safe_software_encoder_forced: bool,
}

pub fn detect_gpu_vendors() -> Vec<String> {
    let mut vendors = BTreeSet::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("card") || name_str.contains('-') {
            continue;
        }
        let vendor_path = entry.path().join("device/vendor");
        if let Ok(raw) = fs::read_to_string(vendor_path) {
            let lowered = raw.trim().to_ascii_lowercase();
            let label = match lowered.as_str() {
                "0x1002" => "AMD",
                "0x10de" => "NVIDIA",
                "0x8086" => "Intel",
                other => other,
            };
            vendors.insert(label.to_string());
        }
    }

    vendors.into_iter().collect()
}

/// Must be called BEFORE gtk::init() / WebKit initialization so WebKitGTK and GStreamer
/// pick up the DMA-BUF, videoconvert, and encoder rank fixes for Linux screensharing.
pub fn configure_pre_gtk_environment(settings: &TuffcordSettings, cli: &CliArgs) -> GpuDiagnostics {
    let wayland = is_wayland();
    let session_type = if wayland { "wayland" } else { "x11" }.to_string();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".to_string());
    let vendors = detect_gpu_vendors();
    let is_hybrid_gpu = vendors.len() > 1;

    if let Some(platform) = cli.ozone_platform {
        match platform {
            OzonePlatform::X11 => unsafe {
                std::env::set_var("GDK_BACKEND", "x11");
            },
            OzonePlatform::Wayland => unsafe {
                std::env::set_var("GDK_BACKEND", "wayland");
            },
        }
    }

    let disable_hw_accel = cli.disable_gpu || !settings.hardware_acceleration;
    if disable_hw_accel {
        unsafe {
            std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    let fix_black_lines = cli.fix_screenshare || settings.screenshare_fix_black_lines;
    let mut dmabuf_sink_disabled = false;
    let mut videoconvert_scale_forced = false;
    let mut dmabuf_renderer_disabled = disable_hw_accel;
    let mut safe_software_encoder_forced = false;

    if fix_black_lines {
        // Prevent WebKit's GStreamer video sink from importing cross-GPU tiled DMA-BUF buffers,
        // which causes black scanlines on GNOME/Wayland with hybrid AMD + NVIDIA GPUs.
        unsafe {
            std::env::set_var("WEBKIT_GST_DMABUF_SINK_DISABLED", "1");
            std::env::set_var("WEBKIT_GST_USE_VIDEOCONVERT_SCALE", "1");
        }
        dmabuf_sink_disabled = true;
        videoconvert_scale_forced = true;

        let mode = settings.screenshare_capture_mode.as_str();
        if mode == "shm-only" {
            unsafe {
                std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
            }
            dmabuf_renderer_disabled = true;
        }

        // If hardware video encoding is off or safe encoder workaround is enabled on hybrid GPUs,
        // deprioritize GStreamer VA-API / NVENC encoders that misalign PipeWire DMA-BUF strides.
        if settings.screenshare_safe_encoder && !settings.hardware_video_encoding {
            let existing = std::env::var("GST_PLUGIN_FEATURE_RANK").unwrap_or_default();
            let extra = "vah264enc:NONE,vaapih264enc:NONE,nvh264enc:NONE";
            let next_rank = if existing.is_empty() {
                extra.to_string()
            } else {
                format!("{existing},{extra}")
            };
            unsafe {
                std::env::set_var("GST_PLUGIN_FEATURE_RANK", next_rank);
            }
            safe_software_encoder_forced = true;
        }
    }

    let diag = GpuDiagnostics {
        session_type,
        desktop,
        vendors,
        is_hybrid_gpu,
        dmabuf_sink_disabled,
        videoconvert_scale_forced,
        dmabuf_renderer_disabled,
        safe_software_encoder_forced,
    };
    info!(?diag, "Configured Linux GPU & screenshare environment");
    diag
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn configures_dmabuf_and_videoconvert_mitigations_by_default() {
        let settings = TuffcordSettings::default();
        let cli = CliArgs::parse_from(["tuffcord"]);
        let diag = configure_pre_gtk_environment(&settings, &cli);
        assert!(diag.dmabuf_sink_disabled);
        assert!(diag.videoconvert_scale_forced);
        assert!(diag.safe_software_encoder_forced);
        assert_eq!(
            std::env::var("WEBKIT_GST_DMABUF_SINK_DISABLED").as_deref(),
            Ok("1")
        );
        assert_eq!(
            std::env::var("WEBKIT_GST_USE_VIDEOCONVERT_SCALE").as_deref(),
            Ok("1")
        );
    }
}
