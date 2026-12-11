/*
 * Tuffcord GPU & Display Diagnostics (Cross-platform)
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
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
