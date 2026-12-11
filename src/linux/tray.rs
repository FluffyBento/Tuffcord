/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::APP_NAME;
use crate::ipc::AppCommand;
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use std::sync::Arc;
use tao::event_loop::EventLoopProxy;
use tracing::warn;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

fn load_tray_icon() -> Option<Icon> {
    let bytes = include_bytes!("../../static/tray/tray.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Icon::from_rgba(img.into_raw(), width, height).ok()
}

pub fn create_tray(proxy: EventLoopProxy<AppCommand>) -> Option<TrayIcon> {
    let menu = Menu::new();
    let show_item = MenuItem::with_id("toggle", "Show / Hide Tuffcord", true, None);
    let mute_item = MenuItem::with_id("mute", "Toggle Mute", true, None);
    let deafen_item = MenuItem::with_id("deafen", "Toggle Deafen", true, None);
    let settings_item = MenuItem::with_id("settings", "Tuffcord Settings", true, None);
    let about_item = MenuItem::with_id("about", format!("About {APP_NAME}"), true, None);
    let repair_item = MenuItem::with_id("repair", "Repair Vencord", true, None);
    let quit_item = MenuItem::with_id("quit", format!("Quit {APP_NAME}"), true, None);

    let _ = menu.append_items(&[
        &show_item,
        &PredefinedMenuItem::separator(),
        &mute_item,
        &deafen_item,
        &PredefinedMenuItem::separator(),
        &settings_item,
        &about_item,
        &repair_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);

    let Some(icon) = load_tray_icon() else {
        warn!("Failed to decode tray icon PNG");
        return None;
    };

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(APP_NAME)
        .with_icon(icon)
        .build()
        .ok()?;

    let p_menu = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        let cmd = match ev.id().0.as_str() {
            "toggle" => AppCommand::ShowHide,
            "mute" => AppCommand::RunShortcut("toggleMute".into()),
            "deafen" => AppCommand::RunShortcut("toggleDeafen".into()),
            "settings" => AppCommand::EvalJs(
                "window.__tuffcordOpenSettings && window.__tuffcordOpenSettings();".into(),
            ),
            "about" => AppCommand::OpenAbout,
            "repair" => AppCommand::RepairVencord,
            "quit" => AppCommand::Quit,
            _ => return,
        };
        let _ = p_menu.send_event(cmd);
    })));

    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::Click { .. } = ev {
            let _ = proxy.send_event(AppCommand::ShowHide);
        }
    }));

    Some(tray)
}
