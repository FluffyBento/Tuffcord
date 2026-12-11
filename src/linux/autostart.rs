/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::{is_flatpak, APP_DESCRIPTION, APP_ID, APP_NAME};
use crate::linux::dbus;
use crate::settings::SettingsStore;
use std::fs;
use std::path::PathBuf;

fn desktop_file_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("autostart").join(format!("{APP_ID}.desktop"))
}

pub fn is_enabled(store: &SettingsStore) -> bool {
    if is_flatpak() {
        return store.get_state().linux_auto_start_enabled.unwrap_or(false);
    }
    desktop_file_path().is_file()
}

pub async fn enable(store: &SettingsStore) -> std::io::Result<()> {
    let auto_min = store.get_settings().auto_start_minimized;
    if is_flatpak() {
        let mut cmd = vec!["starttuffcord".to_string()];
        if auto_min {
            cmd.push("--start-minimized".to_string());
        }
        if dbus::request_background(true, &cmd).await {
            let _ = store.update_state(|s| s.linux_auto_start_enabled = Some(true));
        }
        return Ok(());
    }

    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("tuffcord"));
    let exec_line = if auto_min {
        format!("\"{}\" --start-minimized", exe.display())
    } else {
        format!("\"{}\"", exe.display())
    };

    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={APP_NAME}\n\
         Comment={APP_DESCRIPTION}\n\
         Exec={exec_line}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         StartupWMClass=tuffcord\n\
         Categories=Network;InstantMessaging;Chat;\n"
    );

    let path = desktop_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)
}

pub async fn disable(store: &SettingsStore) -> std::io::Result<()> {
    if is_flatpak() {
        if dbus::request_background(false, &[]).await {
            let _ = store.update_state(|s| s.linux_auto_start_enabled = Some(false));
        }
        return Ok(());
    }

    let path = desktop_file_path();
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}
