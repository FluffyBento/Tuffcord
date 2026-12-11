/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::{data_dir, user_agent};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(unix)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, RwLock};
use tracing::debug;
#[cfg(unix)]
use tracing::warn;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectableGame {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub executables: Vec<GameExecutable>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameExecutable {
    pub name: String,
    #[serde(default)]
    pub os: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedRunningGame {
    pub id: String,
    pub name: String,
    pub pid: u32,
    pub exe_name: String,
    pub is_proton_or_wine: bool,
}

#[derive(Clone)]
pub struct RpcService {
    detectable: Arc<RwLock<HashMap<String, DetectableGame>>>,
    running_games: Arc<RwLock<Vec<DetectedRunningGame>>>,
    renderer_tx: mpsc::UnboundedSender<String>,
}

impl RpcService {
    pub fn start(renderer_tx: mpsc::UnboundedSender<String>, enable_rpc: bool) -> Self {
        let service = Self {
            detectable: Arc::new(RwLock::new(HashMap::new())),
            running_games: Arc::new(RwLock::new(Vec::new())),
            renderer_tx,
        };

        let loader_service = service.clone();
        tokio::spawn(async move {
            loader_service.load_or_fetch_detectable_games().await;
            loader_service.run_game_detection_loop().await;
        });

        #[cfg(unix)]
        if enable_rpc {
            let ipc_service = service.clone();
            tokio::spawn(async move {
                ipc_service.run_ipc_server().await;
            });
        }
        #[cfg(not(unix))]
        let _ = enable_rpc;

        service
    }

    pub async fn get_running_games(&self) -> Vec<DetectedRunningGame> {
        self.running_games.read().await.clone()
    }

    async fn load_or_fetch_detectable_games(&self) {
        let cache_path = data_dir().join("detectable-games.json");
        if let Ok(raw) = fs::read_to_string(&cache_path)
            && let Ok(games) = serde_json::from_str::<Vec<DetectableGame>>(&raw)
        {
            self.index_games(games).await;
            return;
        }

        let Ok(client) = reqwest::Client::builder().user_agent(user_agent()).build() else {
            return;
        };
        let Ok(resp) = client
            .get("https://discord.com/api/v9/applications/detectable")
            .send()
            .await
        else {
            return;
        };
        let Ok(games) = resp.json::<Vec<DetectableGame>>().await else {
            return;
        };

        if let Ok(serialized) = serde_json::to_string(&games) {
            let _ = fs::write(&cache_path, serialized);
        }
        self.index_games(games).await;
    }

    async fn index_games(&self, games: Vec<DetectableGame>) {
        let mut map = HashMap::new();
        for game in games {
            for exe in &game.executables {
                let normalized = normalize_exe_name(&exe.name);
                if !normalized.is_empty() {
                    map.entry(normalized).or_insert_with(|| game.clone());
                }
            }
        }
        debug!("Indexed {} detectable game executables", map.len());
        *self.detectable.write().await = map;
    }

    async fn run_game_detection_loop(&self) {
        let mut last_ids: Vec<String> = Vec::new();
        loop {
            let detected = {
                let guard = self.detectable.read().await;
                scan_proc_for_games(&guard)
            };
            let current_ids: Vec<String> = detected.iter().map(|g| g.id.clone()).collect();
            *self.running_games.write().await = detected.clone();

            if current_ids != last_ids {
                last_ids = current_ids;
                let payload = serde_json::to_string(&detected).unwrap_or_else(|_| "[]".into());
                let js = format!(
                    "window.__tuffcordOnGamesDetected && window.__tuffcordOnGamesDetected({payload});"
                );
                let _ = self.renderer_tx.send(js);
            }

            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        }
    }

    #[cfg(unix)]
    async fn run_ipc_server(&self) {
        let base_dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);

        for slot in 0..10 {
            let sock_path = base_dir.join(format!("discord-ipc-{slot}"));
            if sock_path.exists() {
                // Only replace stale sockets
                if UnixStream::connect(&sock_path).await.is_ok() {
                    continue;
                }
                let _ = fs::remove_file(&sock_path);
            }

            if let Ok(listener) = UnixListener::bind(&sock_path) {
                debug!("Listening for Discord RPC on {}", sock_path.display());
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => {
                            let tx = self.renderer_tx.clone();
                            tokio::spawn(handle_rpc_client(stream, tx));
                        }
                        Err(err) => {
                            warn!("RPC accept error: {err}");
                            break;
                        }
                    }
                }
                break;
            }
        }
    }
}

#[cfg(unix)]
async fn handle_rpc_client(mut stream: UnixStream, renderer_tx: mpsc::UnboundedSender<String>) {
    let mut header = [0u8; 8];
    while stream.read_exact(&mut header).await.is_ok() {
        let opcode = u32::from_le_bytes(header[0..4].try_into().unwrap());
        let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        if len > 1024 * 1024 {
            break;
        }
        let mut buf = vec![0u8; len];
        if stream.read_exact(&mut buf).await.is_err() {
            break;
        }
        let Ok(payload) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };

        match opcode {
            0 => {
                // Handshake -> READY
                let reply = json!({
                    "cmd": "DISPATCH",
                    "evt": "READY",
                    "data": {
                        "v": 1,
                        "config": {
                            "cdn_host": "cdn.discordapp.com",
                            "api_endpoint": "//discord.com/api",
                            "environment": "production"
                        }
                    }
                });
                let _ = write_rpc_frame(&mut stream, 1, &reply).await;
            }
            1 => {
                let cmd = payload.get("cmd").and_then(Value::as_str).unwrap_or("");
                if cmd == "SET_ACTIVITY" {
                    let serialized = serde_json::to_string(&payload).unwrap_or_default();
                    let js = format!(
                        "window.__tuffcordOnRpcActivity && window.__tuffcordOnRpcActivity({serialized});"
                    );
                    let _ = renderer_tx.send(js);
                }
                let nonce = payload.get("nonce").cloned().unwrap_or(Value::Null);
                let reply = json!({
                    "cmd": cmd,
                    "data": payload.get("args").cloned().unwrap_or(Value::Null),
                    "evt": null,
                    "nonce": nonce
                });
                let _ = write_rpc_frame(&mut stream, 1, &reply).await;
            }
            3 => {
                // Ping -> Pong
                let _ = write_rpc_frame(&mut stream, 4, &payload).await;
            }
            2 => break,
            _ => {}
        }
    }
}

#[cfg(unix)]
async fn write_rpc_frame(stream: &mut UnixStream, opcode: u32, payload: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(payload)?;
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    stream.write_all(&frame).await
}

const WRAPPER_TOKENS: &[&str] = &[
    "env",
    "gamemoderun",
    "mangohud",
    "gamescope",
    "prime-run",
    "wine",
    "wine64",
    "wine-preloader",
    "wine64-preloader",
    "proton",
    "reaper",
    "steam-launch-wrapper",
    "umu-run",
    "pressure-vessel-wrap",
    "bwrap",
    "python",
    "python3",
    "sh",
    "bash",
];

fn normalize_exe_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

/// Extracts the real executable candidates from a Linux/Wine/Proton/Gamescope command line.
pub fn extract_game_candidates(cmdline_parts: &[String]) -> (Vec<String>, bool) {
    let mut is_wine_or_proton = false;
    let mut candidates = Vec::new();

    for part in cmdline_parts {
        if part.is_empty() || part.starts_with('-') {
            continue;
        }
        let lower = part.to_ascii_lowercase();
        if lower.contains("wine") || lower.contains("proton") || lower.ends_with(".exe") {
            is_wine_or_proton = true;
        }
        let base = normalize_exe_name(part);
        if base.is_empty() || WRAPPER_TOKENS.contains(&base.as_str()) {
            continue;
        }
        // Skip internal Wine/Proton helper processes
        if matches!(
            base.as_str(),
            "wineserver"
                | "services.exe"
                | "winedevice.exe"
                | "plugplay.exe"
                | "svchost.exe"
                | "explorer.exe"
                | "rpcss.exe"
                | "conhost.exe"
                | "tabtip.exe"
                | "rundll32.exe"
                | "start.exe"
        ) {
            continue;
        }
        candidates.push(base);
    }

    (candidates, is_wine_or_proton)
}

fn scan_proc_for_games(detectable: &HashMap<String, DetectableGame>) -> Vec<DetectedRunningGame> {
    let mut found = Vec::new();
    let mut seen_ids = HashSet::new();

    let Ok(entries) = fs::read_dir("/proc") else {
        return found;
    };

    for entry in entries.flatten() {
        let pid_str = entry.file_name();
        let Ok(pid) = pid_str.to_string_lossy().parse::<u32>() else {
            continue;
        };

        let Ok(raw_cmd) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if raw_cmd.is_empty() {
            continue;
        }

        let parts: Vec<String> = raw_cmd
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).to_string())
            .collect();

        let (candidates, is_proton_or_wine) = extract_game_candidates(&parts);
        for cand in candidates {
            if let Some(game) = detectable.get(&cand) {
                if seen_ids.insert(game.id.clone()) {
                    found.push(DetectedRunningGame {
                        id: game.id.clone(),
                        name: game.name.clone(),
                        pid,
                        exe_name: cand,
                        is_proton_or_wine,
                    });
                }
                break;
            }
        }
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_proton_and_gamescope_command_lines() {
        let cmd = vec![
            "/usr/bin/gamescope".into(),
            "-W".into(),
            "1920".into(),
            "--".into(),
            "/home/user/.steam/proton".into(),
            "waitforexitandrun".into(),
            "Z:\\home\\user\\Games\\EldenRing\\Game\\eldenring.exe".into(),
        ];
        let (cands, is_wine) = extract_game_candidates(&cmd);
        assert!(is_wine);
        assert!(cands.contains(&"eldenring.exe".to_string()));
        assert!(!cands.contains(&"gamescope".to_string()));
    }

    #[test]
    fn ignores_wine_system_helpers() {
        let cmd = vec!["C:\\windows\\system32\\svchost.exe".into()];
        let (cands, is_wine) = extract_game_candidates(&cmd);
        assert!(is_wine);
        assert!(cands.is_empty());
    }
}
