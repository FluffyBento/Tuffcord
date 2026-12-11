/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

mod cli;
mod constants;
mod gpu_info;
mod ipc;
#[cfg(target_os = "linux")]
mod linux;
mod rpc;
mod settings;
mod tray;
mod vencord;
mod window;

use clap::Parser;
use cli::CliArgs;
use constants::{browser_user_agent, is_shortcut_action_valid, socket_path, APP_NAME, APP_VERSION};
#[cfg(target_os = "linux")]
use constants::APP_ID;
use ipc::{AppCommand, IpcState};
use rpc::RpcService;
use settings::{SettingsStore, WindowBounds};
use std::collections::HashMap;
use std::fs;
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, RwLock};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowId;
use tokio::sync::mpsc;
use tracing::{info, warn};
use url::Url;
use window::{create_main_window, discord_branch_url, open_about_window};

fn send_socket_command(cmd: &str) -> bool {
    #[cfg(unix)]
    {
        let sock = socket_path();
        let Ok(mut stream) = UnixStream::connect(&sock) else {
            return false;
        };
        let _ = writeln!(stream, "{cmd}");
        true
    }
    #[cfg(not(unix))]
    {
        let _ = cmd;
        false
    }
}

fn deep_link_path(uri: Option<&str>) -> Option<String> {
    let raw = uri?;
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "discord" {
        return None;
    }
    Some(parsed.path().to_string())
}

fn spawn_socket_server(proxy: EventLoopProxy<AppCommand>) {
    #[cfg(unix)]
    {
        let sock = socket_path();
        if let Some(parent) = sock.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if sock.exists() {
            let _ = fs::remove_file(&sock);
        }

        let Ok(listener) = UnixListener::bind(&sock) else {
            warn!("Failed to bind Tuffcord control socket at {}", sock.display());
            return;
        };

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if let Some(action) = trimmed.strip_prefix("run-shortcut ") {
                        if is_shortcut_action_valid(action) {
                            let _ = proxy.send_event(AppCommand::RunShortcut(action.to_string()));
                        }
                    } else if let Some(url) = trimmed.strip_prefix("deep-link ") {
                        if let Some(path) = deep_link_path(Some(url)) {
                            let _ = proxy.send_event(AppCommand::Navigate(path));
                        }
                        let _ = proxy.send_event(AppCommand::Focus);
                    } else if trimmed == "focus" {
                        let _ = proxy.send_event(AppCommand::Focus);
                    }
                }
            }
        });
    }
    #[cfg(not(unix))]
    let _ = proxy;
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("tuffcord=info")),
        )
        .init();

    let cli = CliArgs::parse();

    if let Some(ref shortcut) = cli.run_shortcut {
        if !is_shortcut_action_valid(shortcut) {
            eprintln!("Invalid shortcut action: {shortcut}");
            std::process::exit(1);
        }
        if send_socket_command(&format!("run-shortcut {shortcut}")) {
            return;
        }
        eprintln!("{APP_NAME} is not running, so --run-shortcut has no effect");
        std::process::exit(1);
    }

    // Single-instance handoff
    if let Some(ref url) = cli.url {
        if send_socket_command(&format!("deep-link {url}")) {
            return;
        }
    } else if send_socket_command("focus") {
        info!("{APP_NAME} is already running; focused existing window");
        return;
    }

    info!("Starting {APP_NAME} v{APP_VERSION}");

    let store = SettingsStore::load();
    if let Some(ref theme) = cli.theme {
        let _ = store.update_settings(|s| s.theme_style = theme.clone());
    }
    let settings = store.get_settings();

    #[cfg(target_os = "linux")]
    let gpu = linux::gpu::configure_pre_gtk_environment(&settings, &cli);
    #[cfg(not(target_os = "linux"))]
    let gpu = Default::default();

    #[cfg(target_os = "linux")]
    {
        gtk::glib::set_prgname(Some(APP_ID));
        if let Err(err) = gtk::init() {
            eprintln!("Failed to initialize GTK: {err}");
            std::process::exit(1);
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime");
    let _rt_guard = rt.enter();

    let custom_vencord = store.get_state().vencord_dir;
    let vencord_dir = rt.block_on(vencord::ensure_vencord_files(
        custom_vencord.as_deref(),
        cli.repair,
    ));

    #[cfg(target_os = "linux")]
    rt.spawn(async {
        let _ = linux::dbus::register_host_app(APP_ID).await;
    });

    let event_loop = EventLoopBuilder::<AppCommand>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    spawn_socket_server(proxy.clone());

    // Bridge renderer JS eval messages from async tasks onto the main UI thread
    let (js_tx, mut js_rx) = mpsc::unbounded_channel::<String>();
    let eval_proxy = proxy.clone();
    rt.spawn(async move {
        while let Some(js) = js_rx.recv().await {
            let _ = eval_proxy.send_event(AppCommand::EvalJs(js));
        }
    });

    let rpc = RpcService::start(js_tx.clone(), settings.ar_rpc);

    #[cfg(target_os = "linux")]
    if settings.global_shortcuts_portal {
        let shortcut_tx = js_tx.clone();
        rt.spawn(async move {
            let _portal = linux::portal::GlobalShortcutsPortal::connect(Arc::new(move |id, pressed| {
                let js = format!(
                    "window.__tuffcordOnShortcut && window.__tuffcordOnShortcut({:?}, {});",
                    id, pressed
                );
                let _ = shortcut_tx.send(js);
            }))
            .await;
        });
    }

    let ipc = IpcState {
        store: store.clone(),
        gpu,
        rpc,
        proxy: proxy.clone(),
        csp_overrides: Arc::new(RwLock::new(HashMap::new())),
    };

    let ua = browser_user_agent(
        cli.user_agent.as_deref(),
        cli.user_agent_os.map(|o| o.as_str()),
    );
    let initial_path = deep_link_path(cli.url.as_deref());
    let initial_url = discord_branch_url(&settings.discord_branch, initial_path.as_deref());

    let main_handle = create_main_window(
        &event_loop,
        &store,
        &ipc,
        &vencord_dir,
        &ua,
        cli.start_minimized,
        initial_url,
    )
    .expect("Failed to create Tuffcord main window");

    let _tray_guard = if settings.tray {
        tray::create_tray(proxy.clone())
    } else {
        None
    };

    let mut about_win: Option<(tao::window::Window, wry::WebView)> = None;
    let main_id: WindowId = main_handle.window.id();

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id,
                event: win_event,
                ..
            } => {
                if let Some((ref aw, _)) = about_win
                    && window_id == aw.id()
                    && matches!(win_event, WindowEvent::CloseRequested)
                {
                    about_win = None;
                    return;
                }
                if window_id != main_id {
                    return;
                }
                match win_event {
                    WindowEvent::CloseRequested => {
                        let s = store.get_settings();
                        if s.tray && s.minimize_to_tray {
                            main_handle.window.set_visible(false);
                        } else {
                            #[cfg(target_os = "linux")]
                            linux::virtmic::stop();
                            let _ = fs::remove_file(socket_path());
                            *control_flow = ControlFlow::Exit;
                        }
                    }
                    WindowEvent::Resized(size) => {
                        let is_max = main_handle.window.is_maximized();
                        let _ = store.update_state(|st| {
                            st.maximized = is_max;
                            if !is_max && size.width > 100 && size.height > 100 {
                                let b = st.window_bounds.get_or_insert(WindowBounds {
                                    x: None,
                                    y: None,
                                    width: size.width,
                                    height: size.height,
                                });
                                b.width = size.width;
                                b.height = size.height;
                            }
                        });
                    }
                    WindowEvent::Moved(pos) if !main_handle.window.is_maximized() => {
                        let _ = store.update_state(|st| {
                            let b = st.window_bounds.get_or_insert_with(WindowBounds::default);
                            b.x = Some(pos.x);
                            b.y = Some(pos.y);
                        });
                    }
                    _ => {}
                }
            }
            Event::UserEvent(cmd) => match cmd {
                AppCommand::Focus => {
                    main_handle.window.set_visible(true);
                    main_handle.window.set_minimized(false);
                    main_handle.window.set_focus();
                }
                AppCommand::ShowHide => {
                    let vis = main_handle.window.is_visible();
                    main_handle.window.set_visible(!vis);
                    if !vis {
                        main_handle.window.set_focus();
                    }
                }
                AppCommand::Minimize => main_handle.window.set_minimized(true),
                AppCommand::Maximize => {
                    let max = main_handle.window.is_maximized();
                    main_handle.window.set_maximized(!max);
                }
                AppCommand::Close => {
                    let s = store.get_settings();
                    if s.tray && s.minimize_to_tray {
                        main_handle.window.set_visible(false);
                    } else {
                        #[cfg(target_os = "linux")]
                        linux::virtmic::stop();
                        *control_flow = ControlFlow::Exit;
                    }
                }
                AppCommand::EvalJs(js) => {
                    if let Err(err) = main_handle.webview.evaluate_script(&js) {
                        warn!("Failed to evaluate JS in WebView: {err}");
                    }
                }
                AppCommand::RunShortcut(action) => {
                    let js = format!(
                        "window.__tuffcordOnShortcut && window.__tuffcordOnShortcut({:?}, true);",
                        action
                    );
                    let _ = main_handle.webview.evaluate_script(&js);
                }
                AppCommand::Navigate(path) => {
                    let js = format!(
                        "window.__tuffcordNavigate && window.__tuffcordNavigate({:?});",
                        path
                    );
                    let _ = main_handle.webview.evaluate_script(&js);
                }
                AppCommand::OpenAbout => {
                    if about_win.is_none() {
                        about_win = open_about_window(target);
                    } else if let Some((ref aw, _)) = about_win {
                        aw.set_focus();
                    }
                }
                AppCommand::RepairVencord => {
                    let dir = vencord::resolve_vencord_dir(store.get_state().vencord_dir.as_deref());
                    let p = proxy.clone();
                    rt.spawn(async move {
                        let _ = vencord::download_vencord_files(&dir).await;
                        let _ = p.send_event(AppCommand::Relaunch);
                    });
                }
                AppCommand::Relaunch => {
                    #[cfg(target_os = "linux")]
                    linux::virtmic::stop();
                    let _ = fs::remove_file(socket_path());
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    *control_flow = ControlFlow::Exit;
                }
                AppCommand::Quit => {
                    #[cfg(target_os = "linux")]
                    linux::virtmic::stop();
                    let _ = fs::remove_file(socket_path());
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}
