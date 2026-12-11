/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2023 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use crate::constants::{
    is_allowed_embedded_url, is_discord_url, session_data_dir, APP_NAME, DEFAULT_HEIGHT,
    DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH,
};
use crate::ipc::{open_external_url, AppCommand, IpcState};
use crate::settings::{SettingsStore, WindowBounds};
use crate::vencord;
use std::path::Path;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::window::{Icon as WindowIcon, Window, WindowBuilder};
use tracing::info;
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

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

fn load_window_icon() -> Option<WindowIcon> {
    let bytes = include_bytes!("../static/tray/tray.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    WindowIcon::from_rgba(img.into_raw(), w, h).ok()
}

pub fn build_init_scripts(ipc: &IpcState, vencord_dir: &Path) -> Vec<String> {
    let bootstrap = ipc.build_bootstrap(vencord_dir);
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

pub struct MainWindowHandle {
    pub window: Window,
    pub webview: WebView,
    pub _web_context: WebContext,
}

pub fn create_main_window(
    event_loop: &EventLoopWindowTarget<AppCommand>,
    store: &SettingsStore,
    ipc: &IpcState,
    vencord_dir: &Path,
    user_agent: &str,
    start_minimized: bool,
    initial_url: String,
) -> Result<MainWindowHandle, String> {
    let settings = store.get_settings();
    let state = store.get_state();

    let bounds = state.window_bounds.unwrap_or(WindowBounds {
        x: None,
        y: None,
        width: DEFAULT_WIDTH,
        height: DEFAULT_HEIGHT,
    });

    let mut win_builder = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_inner_size(LogicalSize::new(bounds.width, bounds.height))
        .with_visible(!start_minimized)
        .with_maximized(state.maximized);

    if !settings.disable_min_size {
        win_builder = win_builder.with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT));
    }

    if let (Some(x), Some(y)) = (bounds.x, bounds.y) {
        win_builder = win_builder.with_position(LogicalPosition::new(x, y));
    }

    if let Some(icon) = load_window_icon() {
        win_builder = win_builder.with_window_icon(Some(icon));
    }

    let window = win_builder
        .build(event_loop)
        .map_err(|e| format!("Failed to create window: {e}"))?;

    let mut web_context = WebContext::new(Some(session_data_dir()));
    let init_scripts = build_init_scripts(ipc, vencord_dir);

    let ipc_handler_state = ipc.clone();
    let open_links_in_app = settings.open_links_with_electron;

    let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_user_agent(user_agent)
        .with_devtools(true)
        .with_ipc_handler(move |req| {
            ipc_handler_state.handle_message(req.body());
        })
        .with_new_window_req_handler(move |url, _features| {
            if is_allowed_embedded_url(&url) || open_links_in_app {
                NewWindowResponse::Allow
            } else {
                let _ = open_external_url(&url);
                NewWindowResponse::Deny
            }
        });

    for script in init_scripts {
        builder = builder.with_initialization_script(&script);
    }

    #[cfg(not(target_os = "linux"))]
    let builder = builder.with_navigation_handler(move |url| {
        if is_allowed_embedded_url(&url) || open_links_in_app {
            return true;
        }
        let _ = open_external_url(&url);
        false
    });

    #[cfg(target_os = "linux")]
    let webview = {
        use gtk::prelude::WidgetExt;
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window
            .default_vbox()
            .ok_or_else(|| "GTK window missing default_vbox".to_string())?;
        let wv = builder
            .build_gtk(vbox)
            .map_err(|e| format!("Failed to build WebKitGTK WebView: {e}"))?;
        vbox.show_all();
        wv
    };

    #[cfg(not(target_os = "linux"))]
    let webview = builder
        .build(&window)
        .map_err(|e| format!("Failed to build WebView: {e}"))?;

    #[cfg(target_os = "linux")]
    configure_webkit_gtk(&webview, &settings);

    // Load Discord AFTER WebKitSettings (enable_webrtc, enable_media_stream, cookies, policy) are configured
    if let Err(err) = webview.load_url(&initial_url) {
        return Err(format!("Failed to load initial URL {initial_url}: {err}"));
    }

    info!("Main window created -> {initial_url}");
    Ok(MainWindowHandle {
        window,
        webview,
        _web_context: web_context,
    })
}

#[cfg(target_os = "linux")]
fn configure_webkit_gtk(webview: &WebView, settings: &crate::settings::TuffcordSettings) {
    use gtk::prelude::{Cast, ObjectExt};
    use webkit2gtk::{
        CacheModel, CookieAcceptPolicy, CookieManagerExt, HardwareAccelerationPolicy,
        NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType,
        NotificationPermissionRequest, PermissionRequestExt, PolicyDecisionExt, PolicyDecisionType,
        SettingsExt, URIRequestExt, UserMediaPermissionRequest, UserMediaPermissionRequestExt,
        WebContextExt, WebViewExt,
    };
    use wry::WebViewExtUnix;

    let wk = webview.webview();

    if let Some(ctx) = wk.context() {
        // DocumentBrowser keeps decoded page caches compact to eliminate Electron-like RAM bloat
        ctx.set_cache_model(CacheModel::DocumentBrowser);
        if let Some(cm) = ctx.cookie_manager() {
            // Allow auth/captcha challenge cookies (hCaptcha, Cloudflare, Discord subdomains) during login
            cm.set_accept_policy(CookieAcceptPolicy::Always);
        }
    }

    if let Some(wk_settings) = WebViewExt::settings(&wk) {
        wk_settings.set_enable_webrtc(true);
        wk_settings.set_enable_media_stream(true);
        wk_settings.set_enable_mediasource(true);
        wk_settings.set_enable_webaudio(true);
        wk_settings.set_enable_webgl(true);
        wk_settings.set_enable_html5_local_storage(true);
        wk_settings.set_enable_html5_database(true);
        wk_settings.set_enable_javascript(true);
        wk_settings.set_enable_site_specific_quirks(true);
        wk_settings.set_enable_smooth_scrolling(!settings.disable_smooth_scroll);
        wk_settings.set_enable_developer_extras(true);
        wk_settings.set_javascript_can_access_clipboard(true);
        if std::env::var_os("TUFFCORD_DEBUG_CONSOLE").is_some() {
            wk_settings.set_enable_write_console_messages_to_stdout(true);
        }
        wk_settings.set_hardware_acceleration_policy(if settings.hardware_acceleration {
            HardwareAccelerationPolicy::Always
        } else {
            HardwareAccelerationPolicy::Never
        });
        info!(
            webrtc = wk_settings.enables_webrtc(),
            media_stream = wk_settings.enables_media_stream(),
            "WebKitGTK media settings applied"
        );
    }

    // Only intercept explicit user link clicks to external sites; never block login/captcha iframes or redirects
    let open_links_in_app = settings.open_links_with_electron;
    wk.connect_decide_policy(move |_view, decision, decision_type| {
        if decision_type != PolicyDecisionType::NavigationAction {
            return false;
        }
        let Some(nav_policy) = decision.downcast_ref::<NavigationPolicyDecision>() else {
            return false;
        };
        let Some(action) = nav_policy.navigation_action() else {
            return false;
        };
        if action.navigation_type() != NavigationType::LinkClicked {
            return false;
        }
        let Some(req) = action.request() else {
            return false;
        };
        let Some(uri) = req.uri() else {
            return false;
        };
        let uri_str = uri.as_str();
        if open_links_in_app || is_allowed_embedded_url(uri_str) {
            return false;
        }
        let _ = open_external_url(uri_str);
        decision.ignore();
        true
    });

    wk.connect_load_changed(|view, event| {
        let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        tracing::debug!(?event, uri = %uri, "WebKit load state changed");
    });

    wk.connect_web_process_terminated(|_view, reason| {
        tracing::error!(?reason, "WebKit web process terminated");
    });

    wk.connect_permission_request(|view, request| {
        let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        if !is_discord_url(&uri) {
            request.deny();
            return true;
        }

        if let Some(media_req) = request.downcast_ref::<UserMediaPermissionRequest>() {
            let is_audio = media_req.is_for_audio_device();
            let is_video = media_req.is_for_video_device();
            info!(
                is_audio, is_video, "Allowing Discord WebRTC media/display permission"
            );
            request.allow();
            return true;
        }

        if request.is::<NotificationPermissionRequest>() {
            request.allow();
            return true;
        }

        false
    });
}

pub fn open_about_window(event_loop: &EventLoopWindowTarget<AppCommand>) -> Option<(Window, WebView)> {
    let win = WindowBuilder::new()
        .with_title(format!("About {APP_NAME}"))
        .with_inner_size(LogicalSize::new(520, 620))
        .with_resizable(false)
        .build(event_loop)
        .ok()?;

    let html = include_str!("../static/views/about.html")
        .replace("{{APP_VERSION}}", crate::constants::APP_VERSION)
        .replace("{{APP_DESCRIPTION}}", crate::constants::APP_DESCRIPTION);

    let builder = WebViewBuilder::new()
        .with_html(html)
        .with_new_window_req_handler(|url, _| {
            let _ = open_external_url(&url);
            NewWindowResponse::Deny
        });

    #[cfg(target_os = "linux")]
    let wv = {
        use gtk::prelude::WidgetExt;
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = win.default_vbox()?;
        let wv = builder.build_gtk(vbox).ok()?;
        vbox.show_all();
        wv
    };

    #[cfg(not(target_os = "linux"))]
    let wv = builder.build(&win).ok()?;

    Some((win, wv))
}
