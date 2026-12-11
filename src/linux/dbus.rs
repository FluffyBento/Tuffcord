/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2025 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use std::collections::HashMap;
use tracing::{debug, warn};
use zbus::{Connection, OwnedVariant, Variant};

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

/// Registers our host app ID with xdg-desktop-portal so portals (GlobalShortcuts,
/// Background, ScreenCast) can associate permissions & persistent settings with Tuffcord.
pub async fn register_host_app(app_id: &str) -> bool {
    let Ok(conn) = Connection::session().await else {
        return false;
    };
    let options: HashMap<&str, Variant<'_>> = HashMap::new();
    match conn
        .call_method(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(app_id, options),
        )
        .await
    {
        Ok(_) => {
            debug!("Registered host app ID '{app_id}' with portal");
            // Keep connection alive briefly or let caller keep session alive
            true
        }
        Err(err) => {
            debug!("Portal host app registration unavailable: {err}");
            false
        }
    }
}

pub async fn request_background(autostart: bool, commandline: &[String]) -> bool {
    let Ok(conn) = Connection::session().await else {
        return false;
    };

    let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
    options.insert("autostart", Variant::from(autostart));
    if !commandline.is_empty() {
        let refs: Vec<&str> = commandline.iter().map(String::as_str).collect();
        options.insert("commandline", Variant::from(refs));
    }

    match conn
        .call_method(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            Some("org.freedesktop.portal.Background"),
            "RequestBackground",
            &("", options),
        )
        .await
    {
        Ok(_) => true,
        Err(err) => {
            warn!("Background portal RequestBackground failed: {err}");
            false
        }
    }
}

#[allow(dead_code)]
pub async fn is_status_notifier_host_registered() -> bool {
    let Ok(conn) = Connection::session().await else {
        return false;
    };

    let reply = conn
        .call_method(
            Some("org.kde.StatusNotifierWatcher"),
            "/StatusNotifierWatcher",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(
                "org.kde.StatusNotifierWatcher",
                "IsStatusNotifierHostRegistered",
            ),
        )
        .await;

    let Ok(msg) = reply else {
        return false;
    };

    let Ok(val) = msg.body().deserialize::<OwnedVariant>() else {
        return false;
    };
    bool::try_from(val).unwrap_or(false)
}

pub async fn open_gnome_app_settings(app_id: &str) -> bool {
    let Ok(conn) = Connection::session().await else {
        return false;
    };

    let panel_args: Vec<Variant<'_>> = vec![Variant::from(app_id)];
    let action_params: Vec<Variant<'_>> = vec![Variant::from(("applications", panel_args))];
    let platform_data: HashMap<&str, Variant<'_>> = HashMap::new();

    conn.call_method(
        Some("org.gnome.Settings"),
        "/org/gnome/Settings",
        Some("org.freedesktop.Application"),
        "ActivateAction",
        &("launch-panel", action_params, platform_data),
    )
    .await
    .is_ok()
}
