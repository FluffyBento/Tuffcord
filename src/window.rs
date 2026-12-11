/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

#[cfg(target_os = "linux")]
use crate::cli::OzonePlatform;
use crate::cli::CliArgs;
#[cfg(target_os = "linux")]
use crate::constants::is_wayland;
use crate::constants::{
    is_allowed_embedded_url, is_discord_url, socket_path, APP_NAME, DEFAULT_HEIGHT,
    DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH,
};
use crate::gpu_info::GpuDiagnostics;
use crate::ipc::{open_external_url, AppCommand, IpcState};
use crate::settings::{SettingsStore, WindowBounds};
use crate::vencord;
use cef::{
    wrap_app, wrap_browser_process_handler, wrap_browser_view_delegate, wrap_client,
    wrap_display_handler, wrap_life_span_handler, wrap_load_handler, wrap_permission_handler,
    wrap_render_process_handler, wrap_request_handler, wrap_resource_request_handler, wrap_task,
    wrap_v8_handler, wrap_window_delegate, *,
};
use std::cell::RefCell;
use std::os::raw::c_int;
use std::path::{Path, PathBuf};
use tokio::runtime::Runtime;
use tracing::{debug, error, info};

pub fn discord_branch_url(branch: &str, deep_link_path: Option<&str>) -> String {
    let sub = match branch {
        "canary" => "canary.",
        "ptb" => "ptb.",
        _ => "",
    };
    let path = deep_link_path
        .map(|p| p.trim_start_matches('/'))
        .filter(|p| !p.is_empty())
        .unwrap_or("channels/@me");
    format!("https://{sub}discord.com/{path}")
}

fn cef_str(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}

pub fn build_init_scripts(
    store: &SettingsStore,
    gpu: &GpuDiagnostics,
    vencord_dir: &Path,
) -> Vec<String> {
    let bootstrap = crate::ipc::build_bootstrap_payload(store, gpu, vencord_dir);
    let bootstrap_json = serde_json::to_string(&bootstrap).unwrap_or_else(|_| "{}".into());

    let native_bridge = include_str!("assets/native_bridge.js");
    let screenshare_fix = include_str!("assets/screenshare_fix.js");
    let vencord_js = vencord::read_vencord_renderer_js(vencord_dir).unwrap_or_default();
    let tuffcord_renderer = include_str!("assets/tuffcord_renderer.js");

    let pre_script = format!(
        r#"(function() {{
if (!/(^|\.)discord\.com$/.test(location.hostname)) return;
if (window.__TUFFCORD_BOOTSTRAPPED__) return;
window.__TUFFCORD_BOOTSTRAPPED__ = true;
window.__TUFFCORD_BOOTSTRAP__ = {bootstrap_json};
try {{
{native_bridge}
}} catch (e) {{ console.error("[Tuffcord] native_bridge error:", e); }}
try {{
{screenshare_fix}
}} catch (e) {{ console.error("[Tuffcord] screenshare_fix error:", e); }}
}})();"#,
    );

    // Vencord defines `var Vencord = ...` at top-level; keep it out of an IIFE so `window.Vencord` is global.
    let vencord_script = if vencord_js.is_empty() {
        String::new()
    } else {
        format!(
            "if (/(^|\\.)discord\\.com$/.test(location.hostname) && !window.Vencord) {{\n\
             {vencord_js}\n\
             if (typeof Vencord !== 'undefined') window.Vencord = Vencord;\n\
             }}"
        )
    };

    let post_script = format!(
        r#"(function() {{
if (!/(^|\.)discord\.com$/.test(location.hostname)) return;
if (window.__TUFFCORD_RENDERER_RAN__) return;
window.__TUFFCORD_RENDERER_RAN__ = true;
try {{
{tuffcord_renderer}
}} catch (e) {{ console.error("[Tuffcord] renderer error:", e); }}
}})();"#,
    );

    if vencord_script.is_empty() {
        vec![pre_script, post_script]
    } else {
        vec![pre_script, vencord_script, post_script]
    }
}

pub struct UiState {
    pub store: SettingsStore,
    pub gpu: GpuDiagnostics,
    pub ipc: IpcState,
    pub rt: Runtime,
    pub vencord_dir: PathBuf,
    pub initial_url: String,
    pub start_minimized: bool,
    pub main_window: Option<Window>,
    pub main_browser_view: Option<BrowserView>,
    pub main_browser: Option<Browser>,
    pub about_window: Option<Window>,
    pub force_quit: bool,
    pub relaunch_on_exit: bool,
}

thread_local! {
    static UI_STATE: RefCell<Option<UiState>> = const { RefCell::new(None) };
}

pub fn init_ui_state(state: UiState) {
    UI_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state);
    });
}

pub fn take_relaunch_flag() -> bool {
    UI_STATE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|s| s.relaunch_on_exit)
            .unwrap_or(false)
    })
}

fn with_ui_state<R>(f: impl FnOnce(&mut UiState) -> R) -> Option<R> {
    UI_STATE.with(|cell| {
        let mut borrow = cell.borrow_mut();
        borrow.as_mut().map(f)
    })
}

pub fn post_app_command(cmd: AppCommand) {
    let mut task = TuffcordUiTask::new(cmd);
    let _ = cef::post_task(ThreadId::UI, Some(&mut task));
}

wrap_task! {
    struct TuffcordUiTask {
        cmd: AppCommand,
    }

    impl Task {
        fn execute(&self) {
            handle_app_command(&self.cmd);
        }
    }
}

fn handle_app_command(cmd: &AppCommand) {
    match cmd {
        AppCommand::Focus => {
            with_ui_state(|ui| {
                if let Some(ref w) = ui.main_window {
                    if w.is_minimized() != 0 {
                        w.restore();
                    }
                    w.show();
                    w.activate();
                }
            });
        }
        AppCommand::ShowHide => {
            with_ui_state(|ui| {
                if let Some(ref w) = ui.main_window {
                    if w.is_visible() != 0 {
                        w.hide();
                    } else {
                        if w.is_minimized() != 0 {
                            w.restore();
                        }
                        w.show();
                        w.activate();
                    }
                }
            });
        }
        AppCommand::Minimize => {
            with_ui_state(|ui| {
                if let Some(ref w) = ui.main_window {
                    w.minimize();
                }
            });
        }
        AppCommand::Maximize => {
            with_ui_state(|ui| {
                if let Some(ref w) = ui.main_window {
                    if w.is_maximized() != 0 {
                        w.restore();
                    } else {
                        w.maximize();
                    }
                }
            });
        }
        AppCommand::Close => {
            with_ui_state(|ui| {
                let s = ui.store.get_settings();
                if s.tray && s.minimize_to_tray {
                    if let Some(ref w) = ui.main_window {
                        w.hide();
                    }
                } else {
                    ui.force_quit = true;
                    if let Some(ref aw) = ui.about_window {
                        aw.close();
                    }
                    if let Some(ref w) = ui.main_window {
                        w.close();
                    } else {
                        cef::quit_message_loop();
                    }
                }
            });
        }
        AppCommand::EvalJs(js) => {
            with_ui_state(|ui| {
                if let Some(ref b) = ui.main_browser
                    && let Some(frame) = b.main_frame()
                {
                    frame.execute_java_script(
                        Some(&CefString::from(js.as_str())),
                        Some(&CefString::from("https://discord.com/tuffcord-eval.js")),
                        1,
                    );
                }
            });
        }
        AppCommand::RunShortcut(action) => {
            let js = format!(
                "window.__tuffcordOnShortcut && window.__tuffcordOnShortcut({:?}, true);",
                action
            );
            handle_app_command(&AppCommand::EvalJs(js));
        }
        AppCommand::Navigate(path) => {
            let js = format!(
                "window.__tuffcordNavigate && window.__tuffcordNavigate({:?});",
                path
            );
            handle_app_command(&AppCommand::EvalJs(js));
        }
        AppCommand::OpenAbout => {
            open_about_window();
        }
        AppCommand::RepairVencord => {
            with_ui_state(|ui| {
                let dir = vencord::resolve_vencord_dir(ui.store.get_state().vencord_dir.as_deref());
                let proxy = ui.ipc.proxy.clone();
                ui.rt.spawn(async move {
                    let _ = vencord::download_vencord_files(&dir).await;
                    let _ = proxy.send(AppCommand::Relaunch);
                });
            });
        }
        AppCommand::Relaunch => {
            with_ui_state(|ui| {
                ui.force_quit = true;
                ui.relaunch_on_exit = true;
                if let Some(ref aw) = ui.about_window {
                    aw.close();
                }
                if let Some(ref w) = ui.main_window {
                    w.close();
                } else {
                    cef::quit_message_loop();
                }
            });
        }
        AppCommand::Quit => {
            with_ui_state(|ui| {
                ui.force_quit = true;
                if let Some(ref aw) = ui.about_window {
                    aw.close();
                }
                if let Some(ref w) = ui.main_window {
                    w.close();
                } else {
                    cef::quit_message_loop();
                }
            });
        }
    }
}

fn create_main_browser_window() {
    let params = with_ui_state(|ui| {
        (
            ui.initial_url.clone(),
            ui.store.clone(),
            ui.start_minimized,
        )
    });
    let Some((initial_url, store, start_minimized)) = params else {
        return;
    };

    let mut client = TuffcordClient::new(true);
    let mut bv_delegate = TuffcordBrowserViewDelegate::new();
    let settings = BrowserSettings::default();

    let Some(browser_view) = cef::browser_view_create(
        Some(&mut client),
        Some(&CefString::from(initial_url.as_str())),
        Some(&settings),
        None,
        None,
        Some(&mut bv_delegate),
    ) else {
        error!("Failed to create CEF BrowserView");
        return;
    };

    let mut win_delegate = TuffcordMainWindowDelegate::new(browser_view.clone(), store, start_minimized);
    let Some(win) = cef::window_create_top_level(Some(&mut win_delegate)) else {
        error!("Failed to create CEF top-level Window");
        return;
    };

    with_ui_state(|ui| {
        ui.main_browser_view = Some(browser_view);
        ui.main_window = Some(win);
    });
}

pub fn open_about_window() {
    let existing = with_ui_state(|ui| {
        if let Some(ref aw) = ui.about_window
            && aw.is_closed() == 0
        {
            aw.show();
            aw.activate();
            return true;
        }
        false
    })
    .unwrap_or(false);

    if existing {
        return;
    }

    let html = include_str!("../static/views/about.html")
        .replace("{{APP_VERSION}}", crate::constants::APP_VERSION)
        .replace("{{APP_DESCRIPTION}}", crate::constants::APP_DESCRIPTION);

    // Percent-encode HTML fragment cleanly into a data: URL
    let encoded: String = html
        .bytes()
        .flat_map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                vec![b as char]
            }
            _ => format!("%{b:02X}").chars().collect(),
        })
        .collect();
    let data_url = format!("data:text/html;charset=utf-8,{encoded}");

    let mut client = TuffcordClient::new(false);
    let mut bv_delegate = TuffcordBrowserViewDelegate::new();
    let settings = BrowserSettings::default();
    let Some(bv) = cef::browser_view_create(
        Some(&mut client),
        Some(&CefString::from(data_url.as_str())),
        Some(&settings),
        None,
        None,
        Some(&mut bv_delegate),
    ) else {
        return;
    };

    let mut del = TuffcordAboutWindowDelegate::new(bv);
    if let Some(win) = cef::window_create_top_level(Some(&mut del)) {
        with_ui_state(|ui| {
            ui.about_window = Some(win);
        });
    }
}

wrap_app! {
    pub struct TuffcordApp {
        settings: crate::settings::TuffcordSettings,
        cli: CliArgs,
        gpu: GpuDiagnostics,
        vencord_dir_arg: Option<String>,
        user_agent: String,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(cmd) = command_line else { return; };

            let append = |name: &str| {
                cmd.append_switch(Some(&CefString::from(name)));
            };
            let append_val = |name: &str, val: &str| {
                cmd.append_switch_with_value(
                    Some(&CefString::from(name)),
                    Some(&CefString::from(val)),
                );
            };

            if !self.user_agent.is_empty() {
                append_val("user-agent", &self.user_agent);
            }

            // Wayland / X11 platform selection
            #[cfg(target_os = "linux")]
            {
                let platform = match self.cli.ozone_platform {
                    Some(OzonePlatform::Wayland) => "wayland",
                    Some(OzonePlatform::X11) => "x11",
                    None if is_wayland() => "wayland",
                    None => "x11",
                };
                append_val("ozone-platform", platform);
            }

            // GPU & hardware video flags
            if self.cli.disable_gpu || !self.settings.hardware_acceleration {
                append("disable-gpu");
                append("disable-gpu-compositing");
            }

            // Screensharing + Wayland PipeWire + Hybrid GPU black-line mitigations
            append("enable-usermedia-screen-capturing");
            append("allow-http-screen-capture");
            append_val("autoplay-policy", "no-user-gesture-required");

            let fix_black_lines =
                self.cli.fix_screenshare || self.settings.screenshare_fix_black_lines;

            let mut enabled_features = vec!["WebRTCPipeWireCapturer"];
            if !self.settings.hardware_video_encoding {
                // Keep Chromium software H264/VP8 fallback healthy on Linux GPUs with broken VA-API stride
                enabled_features.push("VaapiVideoDecodeLinuxGL");
            }
            append_val("enable-features", &enabled_features.join(","));

            if fix_black_lines {
                // Prevent black lines/corrupted DMA-BUF scanlines on Wayland + hybrid AMD/NVIDIA GPUs
                append_val(
                    "disable-features",
                    "WaylandWpColorManagerV1,AcceleratedVideoDecodeLinuxZeroCopyGL",
                );
                if self.gpu.dmabuf_renderer_disabled {
                    append("disable-gpu-memory-buffer-video-frames");
                }
            }

            if self.settings.disable_smooth_scroll {
                append("disable-smooth-scrolling");
            }

            // Low-RAM optimizations while preserving WebRTC audio/video
            append_val("renderer-process-limit", "2");
            append("process-per-site");
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(TuffcordBrowserProcessHandler::new(
                self.vencord_dir_arg.clone(),
            ))
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(TuffcordRenderProcessHandler::new())
        }
    }
}

wrap_browser_process_handler! {
    struct TuffcordBrowserProcessHandler {
        vencord_dir_arg: Option<String>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            info!("CEF context initialized; creating Tuffcord main window");
            create_main_browser_window();
        }

        fn on_before_child_process_launch(&self, command_line: Option<&mut CommandLine>) {
            let Some(cmd) = command_line else { return; };
            if let Some(ref dir) = self.vencord_dir_arg {
                cmd.append_switch_with_value(
                    Some(&CefString::from("tuffcord-vencord-dir")),
                    Some(&CefString::from(dir.as_str())),
                );
            }
        }
    }
}

wrap_render_process_handler! {
    struct TuffcordRenderProcessHandler;

    impl RenderProcessHandler {
        fn on_context_created(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let (Some(frame), Some(context)) = (frame, context) else {
                return;
            };
            if frame.is_main() == 0 {
                return;
            }
            let url = cef_str(&frame.url());
            if !is_discord_url(&url) {
                return;
            }

            // Expose `window.ipc.postMessage(str)` synchronously to native_bridge.js
            if let Some(global) = context.global()
                && let Some(mut ipc_obj) = cef::v8_value_create_object(None, None)
            {
                let mut handler = TuffcordIpcV8Handler::new();
                if let Some(mut post_fn) = cef::v8_value_create_function(
                    Some(&CefString::from("postMessage")),
                    Some(&mut handler),
                ) {
                    ipc_obj.set_value_bykey(
                        Some(&CefString::from("postMessage")),
                        Some(&mut post_fn),
                        V8Propertyattribute::default(),
                    );
                    global.set_value_bykey(
                        Some(&CefString::from("ipc")),
                        Some(&mut ipc_obj),
                        V8Propertyattribute::default(),
                    );
                }
            }

            // Inject Tuffcord native bridge, screenshare fix, Vencord, and Liquid Glass renderer
            let store = SettingsStore::load();
            let vencord_dir = std::env::var("TUFFCORD_VENCORD_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| vencord::resolve_vencord_dir(store.get_state().vencord_dir.as_deref()));

            #[cfg(target_os = "linux")]
            let gpu = crate::linux::gpu::diagnose_gpu_environment(&store.get_settings(), &CliArgs::default_for_renderer());
            #[cfg(not(target_os = "linux"))]
            let gpu = GpuDiagnostics::default();

            let scripts = build_init_scripts(&store, &gpu, &vencord_dir);
            let script_url = CefString::from("https://discord.com/tuffcord-init.js");
            for (idx, script) in scripts.iter().enumerate() {
                let mut retval: Option<V8Value> = None;
                let mut exception = None;
                let ok = context.eval(
                    Some(&CefString::from(script.as_str())),
                    Some(&script_url),
                    (idx as i32) + 1,
                    Some(&mut retval),
                    Some(&mut exception),
                );
                if ok == 0 {
                    error!(stage = idx, "Failed to evaluate Tuffcord init script in V8 context");
                }
            }
        }
    }
}

wrap_v8_handler! {
    struct TuffcordIpcV8Handler;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let Some(args) = arguments else { return 0; };
            let Some(Some(first)) = args.first() else {
                return 0;
            };
            if first.is_string() == 0 {
                return 0;
            }
            let payload = cef_str(&first.string_value());

            if let Some(ctx) = cef::v8_context_get_current_context()
                && let Some(frame) = ctx.frame()
                && let Some(mut msg) = cef::process_message_create(Some(&CefString::from("tuffcord_ipc")))
            {
                if let Some(arg_list) = msg.argument_list() {
                    arg_list.set_string(0, Some(&CefString::from(payload.as_str())));
                }
                frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
            }
            1
        }
    }
}

wrap_client! {
    struct TuffcordClient {
        is_main: bool,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(TuffcordDisplayHandler::new(self.is_main))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(TuffcordLifeSpanHandler::new(self.is_main))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(TuffcordLoadHandler::new(self.is_main))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(TuffcordPermissionHandler::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(TuffcordRequestHandler::new())
        }

        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> c_int {
            if !self.is_main {
                return 0;
            }
            let Some(msg) = message else { return 0; };
            if cef_str(&msg.name()) != "tuffcord_ipc" {
                return 0;
            }
            let Some(args) = msg.argument_list() else {
                return 1;
            };
            let raw = cef_str(&args.string(0));
            with_ui_state(|ui| {
                ui.ipc.handle_message(&raw);
            });
            1
        }
    }
}

wrap_display_handler! {
    struct TuffcordDisplayHandler {
        is_main: bool,
    }

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            if !self.is_main {
                return;
            }
            let Some(title) = title else { return; };
            let t = title.to_string();
            let final_title = if t.is_empty() || t == "Discord" {
                APP_NAME.to_string()
            } else {
                t
            };
            with_ui_state(|ui| {
                if let Some(ref w) = ui.main_window {
                    w.set_title(Some(&CefString::from(final_title.as_str())));
                }
            });
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            level: LogSeverity,
            message: Option<&CefString>,
            source: Option<&CefString>,
            line: c_int,
        ) -> c_int {
            let msg = message.map(|m| m.to_string()).unwrap_or_default();
            if msg.contains("[Tuffcord]") || msg.contains("[Vencord]") || level == LogSeverity::ERROR {
                let src = source.map(|s| s.to_string()).unwrap_or_default();
                info!(line, source = %src, "[Renderer] {msg}");
            }
            0
        }
    }
}

wrap_life_span_handler! {
    struct TuffcordLifeSpanHandler {
        is_main: bool,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if !self.is_main {
                return;
            }
            let Some(browser) = browser else { return; };
            info!(is_popup = browser.is_popup(), "CEF main browser created");
            if browser.is_popup() == 0 {
                let cloned = browser.clone();
                with_ui_state(|ui| {
                    ui.main_browser = Some(cloned);
                });
            }
        }

        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: cef::WindowOpenDisposition,
            _user_gesture: c_int,
            _popup_features: Option<&cef::PopupFeatures>,
            _window_info: Option<&mut cef::WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<cef::DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            if is_allowed_embedded_url(&url) {
                0
            } else {
                if !url.is_empty() {
                    let _ = open_external_url(&url);
                }
                1
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if !self.is_main {
                return;
            }
            if let Some(b) = browser
                && b.is_popup() == 0
            {
                with_ui_state(|ui| {
                    ui.main_browser = None;
                });
            }
        }
    }
}

wrap_load_handler! {
    struct TuffcordLoadHandler {
        is_main: bool,
    }

    impl LoadHandler {
        fn on_load_start(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            if self.is_main
                && let Some(frame) = frame
                && frame.is_main() != 0
            {
                info!(url = %cef_str(&frame.url()), "CEF main frame load started");
            }
        }

        fn on_load_end(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            http_status_code: c_int,
        ) {
            if !self.is_main {
                return;
            }
            let Some(frame) = frame else { return; };
            if frame.is_main() == 0 {
                return;
            }
            let url = cef_str(&frame.url());
            info!(http_status_code, %url, "CEF main frame load finished");
            if !is_discord_url(&url) {
                return;
            }
            // Idempotent fallback injection in case RenderProcessHandler ran before document URL settled
            with_ui_state(|ui| {
                let scripts = build_init_scripts(&ui.ipc.store, &ui.gpu, &ui.vencord_dir);
                let script_url = CefString::from("https://discord.com/tuffcord-fallback.js");
                for (idx, script) in scripts.iter().enumerate() {
                    frame.execute_java_script(
                        Some(&CefString::from(script.as_str())),
                        Some(&script_url),
                        (idx as c_int) + 1,
                    );
                }
            });
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            if self.is_main && frame.map(|f| f.is_main() != 0).unwrap_or(false) {
                let err = error_text.map(|e| e.to_string()).unwrap_or_default();
                let url = failed_url.map(|u| u.to_string()).unwrap_or_default();
                error!(?error_code, %err, %url, "CEF frame load error");
            }
        }
    }
}

wrap_permission_handler! {
    struct TuffcordPermissionHandler;

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> c_int {
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            let Some(cb) = callback else { return 0; };
            if is_discord_url(&origin) {
                info!(%origin, requested_permissions, "Granting Discord WebRTC media/display capture permission");
                cb.cont(requested_permissions);
            } else {
                cb.cancel();
            }
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> c_int {
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            let Some(cb) = callback else { return 0; };
            if is_discord_url(&origin) {
                debug!(%origin, requested_permissions, "Accepting Discord browser permission prompt");
                cb.cont(PermissionRequestResult::ACCEPT);
            } else {
                cb.cont(PermissionRequestResult::DENY);
            }
            1
        }
    }
}

wrap_request_handler! {
    struct TuffcordRequestHandler;

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: c_int,
            _is_redirect: c_int,
        ) -> c_int {
            let Some(req) = request else { return 0; };
            let url = cef_str(&req.url());
            let allow = url.starts_with("data:")
                || url.starts_with("about:")
                || url.starts_with("blob:")
                || url.starts_with("devtools:")
                || is_allowed_embedded_url(&url);
            debug!(allow, %url, "CEF on_before_browse");
            if allow {
                0
            } else {
                let _ = open_external_url(&url);
                1
            }
        }

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: c_int,
            error_string: Option<&CefString>,
        ) {
            error!(
                ?status,
                error_code,
                err = %error_string.map(|s| s.to_string()).unwrap_or_default(),
                "CEF render process terminated"
            );
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: c_int,
            _is_download: c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(TuffcordResourceRequestHandler::new())
        }
    }
}

wrap_resource_request_handler! {
    struct TuffcordResourceRequestHandler;

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CONTINUE
        }

        fn on_resource_response(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
        ) -> c_int {
            let (Some(req), Some(resp)) = (request, response) else {
                return 0;
            };
            let url = cef_str(&req.url());
            if !is_discord_url(&url) {
                return 0;
            }
            let csp_name = CefString::from("content-security-policy");
            let current = cef_str(&resp.header_by_name(Some(&csp_name)));
            if !current.is_empty() && !current.contains("vencord.dev") {
                let patched = relax_vencord_csp(&current);
                resp.set_header_by_name(
                    Some(&csp_name),
                    Some(&CefString::from(patched.as_str())),
                    1,
                );
            }
            0
        }
    }
}

fn relax_vencord_csp(csp: &str) -> String {
    let extra = " https://api.vencord.dev https://badges.vencord.dev https://*.vencord.dev https://raw.githubusercontent.com";
    let mut parts: Vec<String> = Vec::new();
    for directive in csp.split(';') {
        let trimmed = directive.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("connect-src ")
            || trimmed.starts_with("img-src ")
            || trimmed.starts_with("style-src ")
            || trimmed.starts_with("default-src ")
        {
            parts.push(format!("{trimmed}{extra}"));
        } else {
            parts.push(trimmed.to_string());
        }
    }
    parts.join("; ")
}

wrap_browser_view_delegate! {
    struct TuffcordBrowserViewDelegate {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::ALLOY
        }
    }
}

wrap_window_delegate! {
    struct TuffcordMainWindowDelegate {
        browser_view: BrowserView,
        store: SettingsStore,
        start_minimized: bool,
    }

    impl ViewDelegate {
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            if self.store.get_settings().disable_min_size {
                Size { width: 100, height: 100 }
            } else {
                Size {
                    width: MIN_WIDTH as i32,
                    height: MIN_HEIGHT as i32,
                }
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return; };
            window.set_title(Some(&CefString::from(APP_NAME)));
            let mut view = View::from(&self.browser_view);
            window.add_child_view(Some(&mut view));
            let _ = window.set_to_fill_layout();

            if !self.start_minimized {
                window.show();
                window.activate();
            }
        }

        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect {
            let bounds = self.store.get_state().window_bounds.unwrap_or(WindowBounds {
                x: None,
                y: None,
                width: DEFAULT_WIDTH,
                height: DEFAULT_HEIGHT,
            });
            Rect {
                x: bounds.x.unwrap_or(80),
                y: bounds.y.unwrap_or(80),
                width: bounds.width.max(400) as i32,
                height: bounds.height.max(300) as i32,
            }
        }

        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            if self.start_minimized {
                ShowState::MINIMIZED
            } else if self.store.get_state().maximized {
                ShowState::MAXIMIZED
            } else {
                ShowState::NORMAL
            }
        }

        fn on_window_bounds_changed(&self, window: Option<&mut Window>, new_bounds: Option<&Rect>) {
            let (Some(win), Some(rect)) = (window, new_bounds) else {
                return;
            };
            let is_max = win.is_maximized() != 0;
            let _ = self.store.update_state(|st| {
                st.maximized = is_max;
                if !is_max && rect.width > 100 && rect.height > 100 {
                    st.window_bounds = Some(WindowBounds {
                        x: Some(rect.x),
                        y: Some(rect.y),
                        width: rect.width as u32,
                        height: rect.height as u32,
                    });
                }
            });
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_close(&self, window: Option<&mut Window>) -> c_int {
            let force = with_ui_state(|ui| ui.force_quit).unwrap_or(false);
            let s = self.store.get_settings();
            if !force && s.tray && s.minimize_to_tray {
                if let Some(w) = window {
                    w.hide();
                }
                0
            } else {
                #[cfg(target_os = "linux")]
                crate::linux::virtmic::stop();
                let _ = std::fs::remove_file(socket_path());
                1
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            with_ui_state(|ui| {
                ui.main_window = None;
                ui.main_browser_view = None;
                ui.main_browser = None;
            });
            cef::quit_message_loop();
        }
    }
}

wrap_window_delegate! {
    struct TuffcordAboutWindowDelegate {
        browser_view: BrowserView,
    }

    impl ViewDelegate {}
    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return; };
            let title = format!("About {APP_NAME}");
            window.set_title(Some(&CefString::from(title.as_str())));
            let mut view = View::from(&self.browser_view);
            window.add_child_view(Some(&mut view));
            let _ = window.set_to_fill_layout();
            window.show();
        }

        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect {
            Rect {
                x: 160,
                y: 120,
                width: 520,
                height: 620,
            }
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> c_int {
            0
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> c_int {
            0
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_close(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            with_ui_state(|ui| {
                ui.about_window = None;
            });
        }
    }
}
