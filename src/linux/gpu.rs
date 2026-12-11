/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2026 Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::cli::{CliArgs, OzonePlatform};
use crate::constants::is_wayland;
use crate::gpu_info::GpuDiagnostics;
use crate::settings::TuffcordSettings;
use std::collections::BTreeSet;
use std::fs;
use tracing::debug;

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

/// Evaluates GPU / compositor state for CEF Chromium switches and Linux screenshare fixes.
pub fn diagnose_gpu_environment(settings: &TuffcordSettings, cli: &CliArgs) -> GpuDiagnostics {
    let wayland = is_wayland();
    let session_type = match cli.ozone_platform {
        Some(OzonePlatform::Wayland) => "wayland",
        Some(OzonePlatform::X11) => "x11",
        None if wayland => "wayland",
        None => "x11",
    }
    .to_string();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".to_string());
    let vendors = detect_gpu_vendors();
    let is_hybrid_gpu = vendors.len() > 1;

    let disable_hw_accel = cli.disable_gpu || !settings.hardware_acceleration;
    let has_nvidia = vendors.iter().any(|v| v == "NVIDIA");
    let fix_black_lines = cli.fix_screenshare || settings.screenshare_fix_black_lines;

    let mode = settings.screenshare_capture_mode.as_str();
    let dmabuf_renderer_disabled =
        disable_hw_accel || (fix_black_lines && (mode == "shm-only" || (mode != "off" && wayland && (is_hybrid_gpu || has_nvidia))));
    let safe_software_encoder_forced =
        fix_black_lines && settings.screenshare_safe_encoder && !settings.hardware_video_encoding;

    let diag = GpuDiagnostics {
        session_type,
        desktop,
        vendors,
        is_hybrid_gpu,
        dmabuf_sink_disabled: fix_black_lines,
        videoconvert_scale_forced: fix_black_lines,
        dmabuf_renderer_disabled,
        safe_software_encoder_forced,
    };
    debug!(?diag, "Diagnosed Linux GPU & CEF screenshare environment");
    diag
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn diagnoses_dmabuf_and_screenshare_mitigations_by_default() {
        let settings = TuffcordSettings::default();
        let cli = CliArgs::parse_from(["tuffcord"]);
        let diag = diagnose_gpu_environment(&settings, &cli);
        assert!(diag.dmabuf_sink_disabled);
        assert!(diag.videoconvert_scale_forced);
        assert!(diag.safe_software_encoder_forced);
    }
}
