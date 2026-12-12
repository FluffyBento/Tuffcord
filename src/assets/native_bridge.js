/*
 * Tuffcord Native Bridge (Pure Rust WebView <-> Vencord/Discord IPC)
 * Copyright (c) 2023 Vendicated, Vencord & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
(function () {
    const BOOT = window.__TUFFCORD_BOOTSTRAP__ || {};
    let cachedSettings = Object.assign({}, BOOT.settings || {});
    let cachedVencordSettings = (BOOT.vencordSettings && typeof BOOT.vencordSettings === "object")
        ? BOOT.vencordSettings
        : {};
    let cachedQuickCss = String(BOOT.quickCss || "");
    const quickCssListeners = new Set();
    const themeListeners = new Set();
    const rendererCssListeners = new Set();

    let nextIpcId = 1;
    const pendingIpc = new Map();

    window.__tuffcordResolveIpc = function (id, ok, payload) {
        const entry = pendingIpc.get(id);
        if (!entry) return;
        pendingIpc.delete(id);
        if (ok) entry.resolve(payload);
        else entry.reject(new Error(typeof payload === "string" ? payload : "IPC call failed"));
    };

    function invoke(method, args) {
        return new Promise((resolve, reject) => {
            const id = nextIpcId++;
            pendingIpc.set(id, { resolve, reject });
            try {
                window.ipc.postMessage(JSON.stringify({ id, method, args: args === undefined ? null : args }));
            } catch (err) {
                pendingIpc.delete(id);
                reject(err);
            }
        });
    }

    // Mic Gain / Quiet-Mic Fix: preserve autoGainControl + optional WebAudio GainNode boost
    const origGetUserMedia = navigator.mediaDevices && navigator.mediaDevices.getUserMedia
        ? navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices)
        : null;

    if (origGetUserMedia) {
        let boostAudioCtx = null;
        navigator.mediaDevices.getUserMedia = async function (constraints) {
            if (constraints && constraints.audio) {
                if (typeof constraints.audio !== "object") {
                    constraints.audio = {};
                }
                const target = (Array.isArray(constraints.audio.advanced) &&
                    constraints.audio.advanced.find(o => Object.prototype.hasOwnProperty.call(o, "autoGainControl"))) ||
                    constraints.audio;
                if (target.autoGainControl === undefined) {
                    target.autoGainControl = true;
                }
            }
            const stream = await origGetUserMedia(constraints);
            const boost = Number(cachedSettings.micBoost || 1.0);
            if (boost > 1.01 && stream.getAudioTracks().length > 0 && typeof AudioContext !== "undefined") {
                try {
                    boostAudioCtx = boostAudioCtx || new AudioContext({ sampleRate: 48000 });
                    if (boostAudioCtx.state === "suspended") {
                        await boostAudioCtx.resume();
                    }
                    const src = boostAudioCtx.createMediaStreamSource(stream);
                    const gain = boostAudioCtx.createGain();
                    gain.gain.value = Math.min(Math.max(boost, 1.0), 3.0);
                    const dst = boostAudioCtx.createMediaStreamDestination();
                    src.connect(gain);
                    gain.connect(dst);
                    const boostedTrack = dst.stream.getAudioTracks()[0];
                    if (boostedTrack) {
                        const origTracks = stream.getAudioTracks();
                        origTracks.forEach(t => {
                            stream.removeTrack(t);
                            boostedTrack.addEventListener("ended", () => t.stop(), { once: true });
                        });
                        stream.addTrack(boostedTrack);
                    }
                } catch (err) {
                    console.warn("[Tuffcord] Mic boost fallback:", err);
                }
            }
            return stream;
        };
    }

    const pluginHelpers = new Proxy({}, {
        get(_target, prop) {
            if (typeof prop !== "string") return undefined;
            return new Proxy({}, {
                get(_t2, fn) {
                    if (typeof fn !== "string") return undefined;
                    return async (...args) => invoke("PluginHelper", { plugin: prop, method: fn, args });
                }
            });
        }
    });

    const VencordNative = {
        themes: {
            uploadTheme: async () => { throw new Error("uploadTheme is WEB only"); },
            deleteTheme: async (name) => invoke("VencordDeleteTheme", name),
            getThemesList: async () => invoke("VencordGetThemesList"),
            getThemeData: async (name) => invoke("VencordGetThemeData", name),
            getSystemValues: async () => ({
                osAccentColor: "#2563eb",
                supportsWindowsMaterial: false
            }),
            openFolder: async () => invoke("VencordOpenThemesFolder")
        },
        updater: {
            getRepo: async () => ({ ok: true, value: "https://github.com/Vendicated/Vencord" }),
            getUpdates: async () => ({ ok: true, value: [] }),
            fetchUpdate: async () => ({ ok: true, value: false }),
            applyUpdate: async () => ({ ok: true, value: false })
        },
        settings: {
            get: () => cachedVencordSettings,
            set: async (settings, _path) => {
                if (typeof settings === "string") {
                    try { cachedVencordSettings = JSON.parse(settings); } catch (_) {}
                    return invoke("VencordSetSettings", settings);
                }
                cachedVencordSettings = settings && typeof settings === "object" ? settings : {};
                return invoke("VencordSetSettings", JSON.stringify(cachedVencordSettings, null, 4));
            },
            openFolder: async () => invoke("VencordOpenSettingsFolder")
        },
        quickCss: {
            get: async () => {
                const latest = await invoke("VencordGetQuickCss");
                cachedQuickCss = latest || "";
                return cachedQuickCss;
            },
            set: async (css) => {
                cachedQuickCss = String(css || "");
                quickCssListeners.forEach(cb => { try { cb(cachedQuickCss); } catch (_) {} });
                return invoke("VencordSetQuickCss", cachedQuickCss);
            },
            addChangeListener(cb) { quickCssListeners.add(cb); },
            addThemeChangeListener(cb) { themeListeners.add(cb); },
            openFile: async () => invoke("VencordOpenQuickCss"),
            openEditor: async () => invoke("VencordOpenQuickCss"),
            getEditorTheme: () => "vs-dark"
        },
        native: {
            getVersions: () => ({
                tuffcord: BOOT.version || "1.7.2",
                rust: "native",
                webkit: navigator.userAgent
            }),
            supportsWindowsMaterial: () => false,
            openExternal: async (url) => invoke("VencordOpenExternal", url),
            getRendererCss: async () => BOOT.vencordCss || "",
            onRendererCssUpdate: (cb) => rendererCssListeners.add(cb)
        },
        csp: {
            isDomainAllowed: async (url, _type) => invoke("VencordCspIsDomainAllowed", url),
            removeOverride: async (url) => {
                try { allowedFetchHosts.delete(new URL(url).hostname.toLowerCase()); } catch (_) {}
                return invoke("VencordCspRemoveOverride", url);
            },
            requestAddOverride: async (url, directives, caller) => {
                try { allowedFetchHosts.add(new URL(url).hostname.toLowerCase()); } catch (_) {}
                return invoke("VencordCspRequestAddOverride", { url, directives, caller });
            }
        },
        pluginHelpers
    };

    // Bypass Discord CSP connect-src restrictions cleanly for Vencord Cloud & approved external endpoints
    const allowedFetchHosts = new Set([
        "api.vencord.dev",
        "badges.vencord.dev",
        "vencord.dev",
        "raw.githubusercontent.com",
        "gist.githubusercontent.com",
        "api.github.com"
    ]);

    function shouldProxyFetch(rawUrl) {
        try {
            const parsed = new URL(rawUrl, location.href);
            if (parsed.protocol !== "https:") return false;
            const host = parsed.hostname.toLowerCase();
            if (host === "discord.com" || host.endsWith(".discord.com") || host.endsWith(".discordapp.com") || host.endsWith(".discordapp.net")) {
                return false;
            }
            return host.endsWith(".vencord.dev") || host.endsWith(".github.io") || allowedFetchHosts.has(host);
        } catch (_) {
            return false;
        }
    }

    if (typeof window.fetch === "function") {
        const origFetch = window.fetch.bind(window);
        window.fetch = async function (input, init) {
            const url = (typeof input === "string")
                ? input
                : (input && typeof input.href === "string"
                    ? input.href
                    : (input && typeof input.url === "string" ? input.url : ""));
            if (!url || !shouldProxyFetch(url)) {
                return origFetch(input, init);
            }

            const opts = init || {};
            const method = (opts.method || (input && input.method) || "GET").toUpperCase();
            const headersObj = {};
            const rawHeaders = opts.headers || (input && input.headers);
            if (rawHeaders) {
                if (typeof Headers !== "undefined" && rawHeaders instanceof Headers) {
                    rawHeaders.forEach((v, k) => { headersObj[k] = v; });
                } else if (Array.isArray(rawHeaders)) {
                    rawHeaders.forEach(([k, v]) => { headersObj[k] = String(v); });
                } else if (typeof rawHeaders === "object") {
                    Object.keys(rawHeaders).forEach(k => { headersObj[k] = String(rawHeaders[k]); });
                }
            }

            let bodyStr = null;
            let bodyBase64 = null;
            const rawBody = opts.body;
            if (rawBody !== undefined && rawBody !== null) {
                if (typeof rawBody === "string") {
                    bodyStr = rawBody;
                } else if (typeof URLSearchParams !== "undefined" && rawBody instanceof URLSearchParams) {
                    bodyStr = rawBody.toString();
                } else if (typeof ArrayBuffer !== "undefined" && (rawBody instanceof ArrayBuffer || ArrayBuffer.isView(rawBody))) {
                    const u8 = rawBody instanceof ArrayBuffer
                        ? new Uint8Array(rawBody)
                        : new Uint8Array(rawBody.buffer, rawBody.byteOffset, rawBody.byteLength);
                    let bin = "";
                    for (let i = 0; i < u8.length; i++) bin += String.fromCharCode(u8[i]);
                    bodyBase64 = btoa(bin);
                } else if (typeof Blob !== "undefined" && rawBody instanceof Blob) {
                    const u8 = new Uint8Array(await rawBody.arrayBuffer());
                    let bin = "";
                    for (let i = 0; i < u8.length; i++) bin += String.fromCharCode(u8[i]);
                    bodyBase64 = btoa(bin);
                } else {
                    try { bodyStr = String(rawBody); } catch (_) {}
                }
            }

            const res = await invoke("TuffcordHttpFetch", {
                url,
                method,
                headers: headersObj,
                body: bodyStr,
                bodyBase64
            });

            const status = Number(res.status || 200);
            const hdrs = new Headers();
            if (Array.isArray(res.headers)) {
                res.headers.forEach(([k, v]) => {
                    try { hdrs.append(k, v); } catch (_) {}
                });
            }

            let bytes = null;
            if (status !== 204 && status !== 205 && status !== 304 && res.bodyBase64) {
                const bin = atob(res.bodyBase64);
                bytes = new Uint8Array(bin.length);
                for (let i = 0; i < bin.length; i++) {
                    bytes[i] = bin.charCodeAt(i);
                }
            }

            return new Response(bytes, {
                status,
                statusText: res.statusText || "",
                headers: hdrs
            });
        };
    }

    const VesktopNative = {
        app: {
            relaunch: () => invoke("AppRelaunch"),
            getVersion: () => BOOT.version || "1.7.2",
            setBadgeCount: () => Promise.resolve(),
            supportsWindowsTransparency: () => false,
            getEnableHardwareAcceleration: () => Boolean(cachedSettings.hardwareAcceleration),
            isOutdated: () => Promise.resolve(false),
            openUpdater: () => invoke("OpenAboutWindow"),
            getRendererCss: () => Promise.resolve(""),
            onRendererCssUpdate: () => {}
        },
        autostart: {
            isEnabled: () => Boolean(BOOT.autostartEnabled),
            enable: () => invoke("AutostartEnable"),
            disable: () => invoke("AutostartDisable")
        },
        fileManager: {
            isUsingCustomVencordDir: () => false,
            showCustomVencordDir: () => Promise.resolve(),
            selectVencordDir: () => Promise.resolve("cancelled"),
            chooseUserAsset: () => Promise.resolve("cancelled")
        },
        settings: {
            get: () => cachedSettings,
            set: (next) => {
                cachedSettings = Object.assign({}, next || {});
                window.__tuffcordApplyTheme && window.__tuffcordApplyTheme(cachedSettings);
                return invoke("TuffcordSetSettings", cachedSettings);
            }
        },
        spellcheck: {
            getAvailableLanguages: () => ["en-US", "de", "de-DE"],
            onSpellcheckResult: () => {},
            offSpellcheckResult: () => {},
            replaceMisspelling: () => Promise.resolve(),
            addToDictionary: () => Promise.resolve()
        },
        win: {
            focus: () => invoke("WinFocus"),
            close: () => invoke("WinClose"),
            minimize: () => invoke("WinMinimize"),
            maximize: () => invoke("WinMaximize"),
            flashFrame: () => Promise.resolve(),
            setDevtoolsCallbacks: () => {}
        },
        capturer: {
            getLargeThumbnail: () => Promise.resolve("")
        },
        virtmic: {
            list: () => invoke("VirtmicList"),
            start: (include) => invoke("VirtmicStart", include),
            startSystem: (exclude) => invoke("VirtmicStartSystem", exclude),
            unmute: () => invoke("VirtmicUnmute"),
            stop: () => invoke("VirtmicStop")
        },
        keybinds: {
            getStatus: () => Promise.resolve({}),
            getSocketPath: () => BOOT.keybindSocketPath || "",
            retry: () => Promise.resolve(),
            requestPermission: () => Promise.resolve(),
            configurePortal: () => invoke("OpenGnomeAppSettings")
        },
        clipboard: {
            copyImage: (imageBuffer) => {
                const arr = imageBuffer instanceof Uint8Array
                    ? Array.from(imageBuffer)
                    : Array.from(new Uint8Array(imageBuffer));
                return invoke("ClipboardCopyImage", { bytes: arr });
            }
        },
        debug: {
            launchGpu: () => invoke("TuffcordGetDiagnostics"),
            launchWebrtcInternals: () => Promise.resolve()
        },
        rpc: {
            ready: () => Promise.resolve(),
            send: () => Promise.resolve(),
            close: () => Promise.resolve()
        },
        commands: {
            onCommand: () => {},
            respond: () => {}
        },
        games: {
            list: () => invoke("GamesList")
        },
        diagnostics: {
            get: () => invoke("TuffcordGetDiagnostics")
        },
        about: {
            open: () => invoke("OpenAboutWindow")
        },
        updater: {
            check: (force) => invoke("TuffcordCheckUpdate", { force: Boolean(force) }),
            install: (info) => invoke("TuffcordInstallUpdate", info || {}),
            dismiss: (mode, version) => invoke("TuffcordDismissUpdate", { mode, version })
        },
        repairVencord: () => invoke("RepairVencord"),
        resetTuffcord: () => invoke("ResetTuffcord"),
        invoke
    };

    window.VencordNative = VencordNative;
    window.VesktopNative = VesktopNative;
    window.TuffcordNative = VesktopNative;
})();
