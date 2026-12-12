/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vencord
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
mod updater;
mod vencord;
mod window;

use cef::{CefString, ImplCommandLine, LogSeverity, Settings};
use clap::Parser;
use cli::CliArgs;
use constants::{
    browser_user_agent, is_shortcut_action_valid, session_data_dir, socket_path, APP_NAME,
    APP_VERSION,
};
#[cfg(target_os = "linux")]
use constants::APP_ID;
use ipc::{AppCommand, IpcState};
use rpc::RpcService;
use settings::SettingsStore;
use std::collections::HashMap;
use std::fs;
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc::{self, UnboundedSender};
use tracing::info;
#[cfg(unix)]
use tracing::warn;
use url::Url;
use window::{
    discord_branch_url, init_ui_state, post_app_command, take_relaunch_flag, TuffcordApp, UiState,
};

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

fn spawn_socket_server(proxy: UnboundedSender<AppCommand>) {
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
                            let _ = proxy.send(AppCommand::RunShortcut(action.to_string()));
                        }
                    } else if let Some(url) = trimmed.strip_prefix("deep-link ") {
                        if let Some(path) = deep_link_path(Some(url)) {
                            let _ = proxy.send(AppCommand::Navigate(path));
                        }
                        let _ = proxy.send(AppCommand::Focus);
                    } else if trimmed == "focus" {
                        let _ = proxy.send(AppCommand::Focus);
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

    // CEF API hash check & subprocess delegation MUST run before anything else
    let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    let cef_args = cef::args::Args::new();
    let main_args = cef_args.as_main_args();

    let is_subprocess = cef_args
        .as_cmd_line()
        .map(|cmd| cmd.has_switch(Some(&CefString::from("type"))) != 0)
        .unwrap_or(false);

    if is_subprocess {
        let store = SettingsStore::load();
        let settings = store.get_settings();
        let cli = CliArgs::default_for_renderer();
        #[cfg(target_os = "linux")]
        let gpu = linux::gpu::diagnose_gpu_environment(&settings, &cli);
        #[cfg(not(target_os = "linux"))]
        let gpu = gpu_info::GpuDiagnostics::default();
        let ua = browser_user_agent(None, None);
        let mut sub_app = TuffcordApp::new(settings, cli, gpu, None, ua);
        let code = cef::execute_process(Some(main_args), Some(&mut sub_app), std::ptr::null_mut());
        std::process::exit(code);
    }

    // Main browser process CLI parsing & single-instance handoff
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

    if let Some(ref url) = cli.url {
        if send_socket_command(&format!("deep-link {url}")) {
            return;
        }
    } else if send_socket_command("focus") {
        info!("{APP_NAME} is already running; focused existing window");
        return;
    }

    info!("Starting {APP_NAME} v{APP_VERSION} (CEF engine)");

    let store = SettingsStore::load();
    if let Some(ref theme) = cli.theme {
        let _ = store.update_settings(|s| s.theme_style = theme.clone());
    }
    let settings = store.get_settings();

    #[cfg(target_os = "linux")]
    let gpu = linux::gpu::diagnose_gpu_environment(&settings, &cli);
    #[cfg(not(target_os = "linux"))]
    let gpu = gpu_info::GpuDiagnostics::default();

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

    // Propagate resolved vencord dir to CEF renderer child processes via env
    unsafe {
        std::env::set_var("TUFFCORD_VENCORD_DIR", &vencord_dir);
    }

    #[cfg(target_os = "linux")]
    rt.spawn(async {
        let _ = linux::dbus::register_host_app(APP_ID).await;
    });

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<AppCommand>();
    spawn_socket_server(cmd_tx.clone());

    // Bridge Tokio AppCommand channel onto CEF UI thread
    rt.spawn(async move {
        while let Some(cmd) = cmd_rx.recv().await {
            post_app_command(cmd);
        }
    });

    // Bridge JS eval messages from async RPC & GlobalShortcuts into AppCommand
    let (js_tx, mut js_rx) = mpsc::unbounded_channel::<String>();
    let eval_tx = cmd_tx.clone();
    rt.spawn(async move {
        while let Some(js) = js_rx.recv().await {
            let _ = eval_tx.send(AppCommand::EvalJs(js));
        }
    });

    let rpc = RpcService::start(js_tx.clone(), settings.ar_rpc);

    #[cfg(target_os = "linux")]
    if settings.global_shortcuts_portal {
        let shortcut_tx = js_tx.clone();
        rt.spawn(async move {
            let _portal =
                linux::portal::GlobalShortcutsPortal::connect(Arc::new(move |id, pressed| {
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
        gpu: gpu.clone(),
        rpc,
        proxy: cmd_tx.clone(),
        csp_overrides: Arc::new(RwLock::new(HashMap::new())),
    };

    let ua = browser_user_agent(
        cli.user_agent.as_deref(),
        cli.user_agent_os.map(|o| o.as_str()),
    );
    let initial_path = deep_link_path(cli.url.as_deref());
    let initial_url = discord_branch_url(&settings.discord_branch, initial_path.as_deref());

    let mut cef_app = TuffcordApp::new(
        settings.clone(),
        cli.clone(),
        gpu.clone(),
        Some(vencord_dir.to_string_lossy().into_owned()),
        ua.clone(),
    );

    // Give CEF execute_process a chance on Windows/non-zygote paths even in main process
    let sub_exit = cef::execute_process(Some(main_args), Some(&mut cef_app), std::ptr::null_mut());
    if sub_exit >= 0 {
        std::process::exit(sub_exit);
    }

    let cache_dir = session_data_dir();
    let _ = fs::create_dir_all(&cache_dir);
    let cache_str = cache_dir.to_string_lossy().into_owned();

    let cef_settings = Settings {
        no_sandbox: 1,
        root_cache_path: CefString::from(cache_str.as_str()),
        cache_path: CefString::from(cache_str.as_str()),
        persist_session_cookies: 1,
        user_agent: CefString::from(ua.as_str()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    init_ui_state(UiState {
        store: store.clone(),
        gpu,
        ipc,
        rt,
        vencord_dir,
        initial_url,
        start_minimized: cli.start_minimized,
        main_window: None,
        main_browser_view: None,
        main_browser: None,
        about_window: None,
        force_quit: false,
        relaunch_on_exit: false,
    });

    if cef::initialize(Some(main_args), Some(&cef_settings), Some(&mut cef_app), std::ptr::null_mut()) == 0 {
        eprintln!("Failed to initialize CEF");
        std::process::exit(1);
    }

    let _tray_guard = if settings.tray {
        tray::create_tray(cmd_tx)
    } else {
        None
    };

    cef::run_message_loop();
    cef::shutdown();

    let _ = fs::remove_file(socket_path());
    if take_relaunch_flag()
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = std::process::Command::new(exe).spawn();
    }
}
