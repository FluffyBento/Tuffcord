/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::settings::AudioSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;
use tracing::{debug, warn};

const VIRTMIC_SINK_NAME: &str = "vencord-screen-share";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipeWireNode {
    pub id: u32,
    #[serde(flatten)]
    pub props: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtmicListResult {
    pub ok: bool,
    pub targets: Vec<HashMap<String, String>>,
    pub has_pipewire_pulse: bool,
    pub is_glib_cxx_outdated: bool,
}

static ACTIVE_MODULE_ID: Mutex<Option<String>> = Mutex::new(None);
static ACTIVE_LINKS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn has_pipewire_pulse() -> bool {
    Command::new("pactl")
        .arg("info")
        .output()
        .map(|o| {
            o.status.success()
                && String::from_utf8_lossy(&o.stdout)
                    .to_ascii_lowercase()
                    .contains("pipewire")
        })
        .unwrap_or(false)
}

fn dump_pipewire_nodes() -> Vec<PipeWireNode> {
    let Ok(output) = Command::new("pw-dump").output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let Ok(items) = serde_json::from_slice::<Vec<Value>>(&output.stdout) else {
        return Vec::new();
    };

    let mut nodes = Vec::new();
    for item in items {
        if item.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let Some(id) = item.get("id").and_then(Value::as_u64).map(|v| v as u32) else {
            continue;
        };
        let Some(props_obj) = item
            .get("info")
            .and_then(|i| i.get("props"))
            .and_then(Value::as_object)
        else {
            continue;
        };

        let mut props = HashMap::new();
        for (k, v) in props_obj {
            let val_str = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            props.insert(k.clone(), val_str);
        }
        nodes.push(PipeWireNode { id, props });
    }
    nodes
}

pub fn list_targets(granular: bool) -> VirtmicListResult {
    let my_pid = std::process::id().to_string();
    let nodes = dump_pipewire_nodes();
    let has_pw_pulse = has_pipewire_pulse();

    let mut targets = Vec::new();
    for node in nodes {
        let media_class = node.props.get("media.class").map(String::as_str).unwrap_or("");
        if !media_class.contains("Audio") {
            continue;
        }
        if node.props.get("application.process.id").map(String::as_str) == Some(&my_pid) {
            continue;
        }
        if node.props.get("node.name").map(String::as_str) == Some(VIRTMIC_SINK_NAME) {
            continue;
        }

        if granular {
            targets.push(node.props);
        } else {
            let mut filtered = HashMap::new();
            for key in [
                "application.name",
                "node.description",
                "node.name",
                "application.process.binary",
                "application.process.id",
                "media.class",
                "media.name",
                "device.id",
                "node.virtual",
            ] {
                if let Some(v) = node.props.get(key) {
                    filtered.insert(key.to_string(), v.clone());
                }
            }
            if !filtered.is_empty() {
                targets.push(filtered);
            }
        }
    }

    VirtmicListResult {
        ok: true,
        targets,
        has_pipewire_pulse: has_pw_pulse,
        is_glib_cxx_outdated: false,
    }
}

fn node_matches(node: &HashMap<String, String>, matcher: &HashMap<String, String>) -> bool {
    if matcher.is_empty() {
        return false;
    }
    matcher
        .iter()
        .all(|(k, v)| node.get(k).map(|nv| nv == v).unwrap_or(false))
}

fn ensure_virtmic_sink() -> bool {
    let mut guard = ACTIVE_MODULE_ID.lock().expect("virtmic lock");
    if guard.is_some() {
        return true;
    }

    let output = Command::new("pactl")
        .args([
            "load-module",
            "module-null-sink",
            &format!("sink_name={VIRTMIC_SINK_NAME}"),
            &format!("sink_properties=device.description={VIRTMIC_SINK_NAME}"),
            "channels=2",
            "rate=48000",
        ])
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let mod_id = String::from_utf8_lossy(&out.stdout).trim().to_string();
            debug!("Loaded PipeWire null sink module {mod_id}");
            *guard = Some(mod_id);
            true
        }
        Ok(out) => {
            warn!(
                "pactl load-module failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            false
        }
        Err(err) => {
            warn!("Failed to spawn pactl: {err}");
            false
        }
    }
}

pub fn start(
    include: Vec<HashMap<String, String>>,
    exclude: Vec<HashMap<String, String>>,
    entire_system: bool,
    audio_settings: &AudioSettings,
) -> bool {
    stop();

    if !ensure_virtmic_sink() {
        return false;
    }

    if audio_settings.mute {
        let _ = Command::new("pactl")
            .args(["set-sink-mute", VIRTMIC_SINK_NAME, "1"])
            .status();
    }

    let my_pid = std::process::id().to_string();
    let nodes = dump_pipewire_nodes();
    let mut links = Vec::new();

    for node in nodes {
        let media_class = node.props.get("media.class").map(String::as_str).unwrap_or("");
        if !media_class.contains("Stream/Output/Audio") {
            continue;
        }
        if node.props.get("application.process.id").map(String::as_str) == Some(&my_pid) {
            continue;
        }
        if audio_settings.ignore_devices && node.props.contains_key("device.id") {
            continue;
        }
        if audio_settings.ignore_virtual
            && node.props.get("node.virtual").map(String::as_str) == Some("true")
        {
            continue;
        }

        let included = if entire_system {
            !exclude.iter().any(|ex| node_matches(&node.props, ex))
        } else {
            include.iter().any(|inc| node_matches(&node.props, inc))
        };

        if !included {
            continue;
        }

        let Some(node_name) = node.props.get("node.name") else {
            continue;
        };

        for (out_port, in_port) in [
            (
                format!("{node_name}:output_FL"),
                format!("{VIRTMIC_SINK_NAME}:playback_FL"),
            ),
            (
                format!("{node_name}:output_FR"),
                format!("{VIRTMIC_SINK_NAME}:playback_FR"),
            ),
        ] {
            if let Ok(st) = Command::new("pw-link").args([&out_port, &in_port]).status()
                && st.success()
            {
                links.push((out_port, in_port));
            }
        }
    }

    *ACTIVE_LINKS.lock().expect("virtmic links") = links;
    true
}

pub fn unmute() -> bool {
    Command::new("pactl")
        .args(["set-sink-mute", VIRTMIC_SINK_NAME, "0"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn stop() {
    let links = {
        let mut guard = ACTIVE_LINKS.lock().expect("virtmic links");
        std::mem::take(&mut *guard)
    };
    for (out_port, in_port) in links {
        let _ = Command::new("pw-link")
            .args(["-d", &out_port, &in_port])
            .status();
    }

    let mod_id = ACTIVE_MODULE_ID.lock().expect("virtmic lock").take();
    if let Some(id) = mod_id {
        let _ = Command::new("pactl").args(["unload-module", &id]).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_matcher_requires_all_matcher_properties() {
        let mut node = HashMap::new();
        node.insert("application.name".into(), "Firefox".into());
        node.insert("node.name".into(), "alsa_playback.firefox".into());

        let mut match_ok = HashMap::new();
        match_ok.insert("application.name".into(), "Firefox".into());
        assert!(node_matches(&node, &match_ok));

        let mut match_fail = HashMap::new();
        match_fail.insert("application.name".into(), "Steam".into());
        assert!(!node_matches(&node, &match_fail));
    }
}
