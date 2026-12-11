/*
 * Tuffcord Renderer Integration
 * - Applies ColorOS 17 Theme live when enabled in Settings
 * - Registers Tuffcord Settings inside Vencord's Settings tab (keeping Vencord Plugins & Cloud Integration)
 * - Provides standalone Settings & Diagnostics modal (Ctrl+, or Tray -> Tuffcord Settings)
 * - Connects Rust game detection & shortcuts to Discord
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
(function () {
    const BOOT = window.__TUFFCORD_BOOTSTRAP__ || {};

    function getSettings() {
        return window.TuffcordNative.settings.get();
    }

    function savePatch(patch) {
        const next = Object.assign({}, getSettings(), patch);
        return window.TuffcordNative.settings.set(next);
    }

    function ensureStyleTag(id, cssText) {
        const mount = document.head || document.documentElement;
        if (!mount) return;
        let el = document.getElementById(id);
        if (!el) {
            el = document.createElement("style");
            el.id = id;
            mount.appendChild(el);
        }
        if (el.textContent !== cssText) {
            el.textContent = cssText;
        }
    }

    function applyTheme(settings) {
        const s = settings || getSettings();
        const root = document.documentElement;
        if (!root) return;

        // Always inject base CSS (contains both ColorOS 17 scoped rules and Tuffcord Settings card classes)
        ensureStyleTag("tuffcord-coloros17-style", BOOT.colorOs17Css || "");
        if (BOOT.vencordCss) {
            ensureStyleTag("tuffcord-vencord-style", BOOT.vencordCss);
        }

        if (s.themeStyle === "coloros17") {
            if (!root.classList.contains("tuffcord-coloros17")) {
                root.classList.add("tuffcord-coloros17");
            }
            root.setAttribute("data-tuffcord-theme", "coloros17");
        } else {
            root.classList.remove("tuffcord-coloros17");
            root.removeAttribute("data-tuffcord-theme");
        }
        root.setAttribute("data-coloros-accent", s.colorOsAccent || "aurora-blue");
        root.setAttribute("data-coloros-glass", s.colorOsGlassIntensity || "balanced");
        ensureThemeObserver(root);
    }

    let themeObserverAttached = false;
    function ensureThemeObserver(root) {
        if (themeObserverAttached || !root || typeof MutationObserver === "undefined") return;
        themeObserverAttached = true;
        let applying = false;
        const themeObserver = new MutationObserver(() => {
            if (applying) return;
            const s = getSettings();
            if (s.themeStyle === "coloros17" && !root.classList.contains("tuffcord-coloros17")) {
                applying = true;
                try {
                    applyTheme(s);
                } finally {
                    applying = false;
                }
            }
        });
        themeObserver.observe(root, { attributes: true, attributeFilter: ["class"] });
    }

    window.__tuffcordApplyTheme = applyTheme;

    if (document.documentElement) {
        applyTheme(getSettings());
    }
    window.addEventListener("DOMContentLoaded", () => {
        applyTheme(getSettings());
        try { localStorage.setItem("hideNag", "true"); } catch (_) {}
        if (BOOT.platform === "android" && document.body && !document.getElementById("tuffcord-mobile-fab")) {
            const fab = document.createElement("button");
            fab.id = "tuffcord-mobile-fab";
            fab.type = "button";
            fab.textContent = "T";
            fab.title = "Tuffcord Settings";
            fab.onclick = () => window.__tuffcordOpenSettings && window.__tuffcordOpenSettings();
            document.body.appendChild(fab);
        }
        setTimeout(() => {
            try {
                console.log("[Tuffcord] Status:", JSON.stringify({
                    href: location.href,
                    hasVencord: Boolean(window.Vencord),
                    hasWebRTC: typeof RTCRtpSender !== "undefined",
                    hasColorOS17: document.documentElement.classList.contains("tuffcord-coloros17"),
                    themeStyle: getSettings().themeStyle,
                    crashedText: (document.body && document.body.innerText || "").includes("Well, this is awkward")
                }));
            } catch (_) {}
        }, 3000);
    });

    // Helper: create DOM-based Tuffcord Settings Panel (works inside Vencord Settings OR standalone modal)
    const ACCENTS = [
        { id: "aurora-blue", label: "Aurora Blue", color: "linear-gradient(135deg,#2563eb,#38bdf8)" },
        { id: "jade-emerald", label: "Jade Emerald", color: "linear-gradient(135deg,#059669,#34d399)" },
        { id: "sunset-coral", label: "Sunset Coral", color: "linear-gradient(135deg,#ea580c,#fb7185)" },
        { id: "orchid-violet", label: "Orchid Violet", color: "linear-gradient(135deg,#7c3aed,#c084fc)" },
        { id: "titanium-silver", label: "Titanium Silver", color: "linear-gradient(135deg,#64748b,#cbd5e1)" }
    ];

    function renderSettingsDom(container, onClose) {
        const s = getSettings();
        const gpu = BOOT.gpu || {};
        const games = window.__tuffcordDetectedGames || [];
        container.innerHTML = "";

        const root = document.createElement("div");
        root.className = "tuffcord-settings-root";

        // Hero card
        const hero = document.createElement("div");
        hero.className = "tuffcord-hero-card";
        hero.innerHTML = `
            <div class="tuffcord-hero-title">
                <span>Tuffcord</span>
                <span class="tuffcord-badge">Pure Rust · v${BOOT.version || "1.7.2"}</span>
                ${onClose ? '<button id="tuffcord-close-drawer" style="margin-left:auto;border:none;background:rgba(255,255,255,0.12);color:#fff;border-radius:999px;padding:4px 12px;cursor:pointer;font-weight:600">Close</button>' : ""}
            </div>
            <div class="tuffcord-row-desc">${BOOT.description || "Fast pure-Rust Discord client with Vencord plugins, Cloud sync, ColorOS 17 styling, and Linux screenshare fixes."}</div>
            <div class="tuffcord-row-desc" style="margin-top:4px;opacity:0.9">
                Session: <b>${gpu.sessionType || BOOT.platform || "linux"}</b> ·
                GPUs: <b>${(gpu.vendors && gpu.vendors.length ? gpu.vendors.join(" + ") : "Detected")}</b> ·
                Black-Line Fix: <b>${s.screenshareFixBlackLines !== false ? "Active" : "Off"}</b> ·
                Detected Games: <b>${games.length ? games.map(g => g.name).join(", ") : "None"}</b>
            </div>
        `;
        root.appendChild(hero);
        if (onClose) {
            hero.querySelector("#tuffcord-close-drawer").onclick = onClose;
        }

        function addGroup(title) {
            const card = document.createElement("div");
            card.className = "tuffcord-card-group";
            const h = document.createElement("h4");
            h.className = "tuffcord-group-title";
            h.textContent = title;
            card.appendChild(h);
            root.appendChild(card);
            return card;
        }

        function addSwitchRow(card, key, label, desc, defaultVal) {
            const cur = s[key] === undefined ? defaultVal : Boolean(s[key]);
            const row = document.createElement("div");
            row.className = "tuffcord-row";
            row.innerHTML = `
                <div class="tuffcord-row-info">
                    <div class="tuffcord-row-label">${label}</div>
                    <div class="tuffcord-row-desc">${desc}</div>
                </div>
                <button type="button" class="tuffcord-switch" data-checked="${cur}"></button>
            `;
            const btn = row.querySelector("button");
            btn.onclick = () => {
                const next = btn.getAttribute("data-checked") !== "true";
                btn.setAttribute("data-checked", String(next));
                savePatch({ [key]: next });
            };
            card.appendChild(row);
        }

        function addSegmentedRow(card, key, label, desc, options, currentVal) {
            const row = document.createElement("div");
            row.className = "tuffcord-row";
            const info = document.createElement("div");
            info.className = "tuffcord-row-info";
            info.innerHTML = `<div class="tuffcord-row-label">${label}</div><div class="tuffcord-row-desc">${desc}</div>`;
            const seg = document.createElement("div");
            seg.className = "tuffcord-segmented";
            options.forEach(opt => {
                const b = document.createElement("button");
                b.type = "button";
                b.className = "tuffcord-seg-btn";
                b.textContent = opt.label;
                b.setAttribute("data-active", String(currentVal === opt.value));
                b.onclick = () => {
                    seg.querySelectorAll("button").forEach(x => x.setAttribute("data-active", "false"));
                    b.setAttribute("data-active", "true");
                    savePatch({ [key]: opt.value });
                };
                seg.appendChild(b);
            });
            row.appendChild(info);
            row.appendChild(seg);
            card.appendChild(row);
        }

        // 1. Design & ColorOS 17 Theme
        const themeCard = addGroup("Appearance & ColorOS 17 Design");
        addSegmentedRow(
            themeCard,
            "themeStyle",
            "Interface Theme",
            "Switch live between standard Discord and the ColorOS 17 Aquamorphic glass interface.",
            [
                { value: "default", label: "Default" },
                { value: "coloros17", label: "ColorOS 17" }
            ],
            s.themeStyle || "default"
        );

        const accentRow = document.createElement("div");
        accentRow.className = "tuffcord-row";
        accentRow.innerHTML = `
            <div class="tuffcord-row-info">
                <div class="tuffcord-row-label">ColorOS 17 Accent</div>
                <div class="tuffcord-row-desc">Luminous accent gradient for active channels, toggles, and buttons.</div>
            </div>
        `;
        const swatches = document.createElement("div");
        swatches.className = "tuffcord-swatches";
        ACCENTS.forEach(a => {
            const sw = document.createElement("button");
            sw.type = "button";
            sw.className = "tuffcord-swatch";
            sw.title = a.label;
            sw.style.background = a.color;
            sw.setAttribute("data-active", String((s.colorOsAccent || "aurora-blue") === a.id));
            sw.onclick = () => {
                swatches.querySelectorAll("button").forEach(x => x.setAttribute("data-active", "false"));
                sw.setAttribute("data-active", "true");
                savePatch({ colorOsAccent: a.id });
            };
            swatches.appendChild(sw);
        });
        accentRow.appendChild(swatches);
        themeCard.appendChild(accentRow);

        addSegmentedRow(
            themeCard,
            "colorOsGlassIntensity",
            "Glass Blur Intensity",
            "Adjusts backdrop translucency of floating ColorOS 17 panels.",
            [
                { value: "subtle", label: "Subtle" },
                { value: "balanced", label: "Balanced" },
                { value: "vivid", label: "Vivid" }
            ],
            s.colorOsGlassIntensity || "balanced"
        );

        // 2. Screenshare & Black-Line Fix
        const streamCard = addGroup("Screen Share & Black-Line Fixes");
        addSwitchRow(
            streamCard,
            "screenshareFixBlackLines",
            "Fix Screen Share Black Lines (Wayland / Hybrid GPU)",
            "Disables cross-GPU DMA-BUF tiling artifacts and sanitizes captured frames to eliminate horizontal/diagonal black lines.",
            true
        );
        addSegmentedRow(
            streamCard,
            "screenshareCaptureMode",
            "Capture Pipeline Mode",
            "Linear Sanitizer prevents stride tearing; SHM-Only disables DMA-BUF renderer completely (restart for SHM-Only).",
            [
                { value: "auto", label: "Auto" },
                { value: "linear-sanitizer", label: "Sanitizer" },
                { value: "shm-only", label: "SHM-Only" },
                { value: "off", label: "Off" }
            ],
            s.screenshareCaptureMode || "auto"
        );
        addSwitchRow(
            streamCard,
            "screenshareAlignDimensions",
            "16px Stride Dimension Alignment",
            "Rounds window & screen capture sizes to 16-pixel multiples so YUV420/NV12 video encoders never misalign strides.",
            true
        );
        addSwitchRow(
            streamCard,
            "screenshareSafeEncoder",
            "Safe Software Encoder Fallback",
            "Avoids buggy VA-API/NVENC DMA-BUF zero-copy paths when Hardware Video Encoding is off (requires restart).",
            true
        );

        // 3. Audio & Quiet Mic Fix
        const audioCard = addGroup("Microphone & Audio");
        const boostRow = document.createElement("div");
        boostRow.className = "tuffcord-row";
        const curBoost = Number(s.micBoost || 1.0);
        boostRow.innerHTML = `
            <div class="tuffcord-row-info">
                <div class="tuffcord-row-label">Microphone Gain Boost (<span id="tc-boost-val">${Math.round(curBoost * 100)}%</span>)</div>
                <div class="tuffcord-row-desc">Preserves Auto Gain Control and amplifies quiet microphones cleanly in real time.</div>
            </div>
            <input id="tc-boost-range" type="range" min="1.0" max="3.0" step="0.1" value="${curBoost}" style="width:140px;accent-color:var(--cos-accent,#2563eb);cursor:pointer" />
        `;
        boostRow.querySelector("#tc-boost-range").oninput = function () {
            const val = Number(this.value);
            boostRow.querySelector("#tc-boost-val").textContent = `${Math.round(val * 100)}%`;
            savePatch({ micBoost: val });
        };
        audioCard.appendChild(boostRow);

        // 4. General & System
        const sysCard = addGroup("System, Vencord & Behaviour");
        addSegmentedRow(
            sysCard,
            "discordBranch",
            "Discord Branch",
            "Select Discord release channel (requires restart).",
            [
                { value: "stable", label: "Stable" },
                { value: "ptb", label: "PTB" },
                { value: "canary", label: "Canary" }
            ],
            s.discordBranch || "stable"
        );
        addSwitchRow(sysCard, "arRPC", "Rich Presence & Proton/Wine Game Detection", "Detects Linux, Steam, Proton, Wine, and Gamescope games automatically.", true);
        addSwitchRow(sysCard, "tray", "System Tray Icon", "Show Tuffcord in the system tray.", true);
        addSwitchRow(sysCard, "minimizeToTray", "Minimize to Tray", "Hide window to tray instead of quitting when closing.", true);
        addSwitchRow(sysCard, "hardwareAcceleration", "GPU Hardware Acceleration", "Requires restart to apply.", true);

        const actionsRow = document.createElement("div");
        actionsRow.style.display = "flex";
        actionsRow.style.gap = "10px";
        actionsRow.style.flexWrap = "wrap";
        actionsRow.innerHTML = `
            <button type="button" id="tc-repair-vc" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:8px 14px">Repair Vencord</button>
            <button type="button" id="tc-relaunch" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:8px 14px">Relaunch Tuffcord</button>
            <button type="button" id="tc-about" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:8px 14px">About Tuffcord</button>
        `;
        actionsRow.querySelector("#tc-repair-vc").onclick = () => window.TuffcordNative.repairVencord();
        actionsRow.querySelector("#tc-relaunch").onclick = () => window.TuffcordNative.app.relaunch();
        actionsRow.querySelector("#tc-about").onclick = () => window.TuffcordNative.about.open();
        sysCard.appendChild(actionsRow);

        container.appendChild(root);
    }

    // Standalone Settings Modal (accessible via Tray -> Tuffcord Settings or Alt+T)
    window.__tuffcordOpenSettings = function () {
        const existing = document.getElementById("tuffcord-settings-backdrop");
        if (existing) {
            existing.remove();
            return;
        }
        const backdrop = document.createElement("div");
        backdrop.id = "tuffcord-settings-backdrop";
        backdrop.className = "tuffcord-drawer-backdrop";
        const panel = document.createElement("div");
        panel.className = "tuffcord-drawer-panel";
        backdrop.appendChild(panel);
        backdrop.onclick = (e) => {
            if (e.target === backdrop) backdrop.remove();
        };
        renderSettingsDom(panel, () => backdrop.remove());
        document.body.appendChild(backdrop);
    };

    window.addEventListener("keydown", (e) => {
        if (e.altKey && (e.key === "t" || e.key === "T")) {
            e.preventDefault();
            window.__tuffcordOpenSettings();
        }
    });

    // Register inside Vencord Settings tab once Vencord finishes booting
    function tryRegisterVencordTab() {
        const V = window.Vencord;
        if (!V || !V.Plugins || !V.Plugins.plugins || !V.Plugins.plugins.Settings) {
            return false;
        }
        const SettingsPlugin = V.Plugins.plugins.Settings;
        if (!Array.isArray(SettingsPlugin.customEntries)) return false;
        if (SettingsPlugin.customEntries.some(e => e.key === "tuffcord" || e.key === "vesktop")) {
            // Replace Vesktop entry with Tuffcord if present
            const idx = SettingsPlugin.customEntries.findIndex(e => e.key === "vesktop");
            if (idx !== -1) SettingsPlugin.customEntries.splice(idx, 1);
            if (SettingsPlugin.customEntries.some(e => e.key === "tuffcord")) return true;
        }

        const React = V.Webpack && V.Webpack.Common && V.Webpack.Common.React;
        if (!React) return false;

        function TuffcordIcon(props) {
            const w = (props && props.width) || 20;
            const h = (props && props.height) || 20;
            return React.createElement(
                "svg",
                {
                    width: w,
                    height: h,
                    viewBox: "0 0 24 24",
                    fill: "currentColor",
                    className: props && props.className
                },
                React.createElement("path", {
                    d: "M12 2L3.5 6.2V12C3.5 17.35 7.12 22.3 12 23.6C16.88 22.3 20.5 17.35 20.5 12V6.2L12 2ZM13.1 17H10.9V9.8H7.5V7.8H16.5V9.8H13.1V17Z"
                })
            );
        }

        function TuffcordSettingsReactWrapper() {
            const ref = React.useRef(null);
            React.useEffect(() => {
                if (ref.current) {
                    renderSettingsDom(ref.current, null);
                }
            }, []);
            return React.createElement("div", { ref });
        }

        SettingsPlugin.customEntries.push({
            key: "tuffcord",
            title: "Tuffcord",
            panelTitle: "Tuffcord Settings",
            Component: TuffcordSettingsReactWrapper,
            Icon: TuffcordIcon
        });
        return true;
    }

    let attempts = 0;
    const timer = setInterval(() => {
        attempts++;
        if (tryRegisterVencordTab() || attempts > 40) {
            clearInterval(timer);
        }
    }, 500);

    // Sync detected Linux/Wine/Proton games with Discord's FluxDispatcher so games show up for screenshare & status
    window.addEventListener("tuffcord-games-updated", (ev) => {
        const Flux = window.Vencord && window.Vencord.Webpack && window.Vencord.Webpack.Common && window.Vencord.Webpack.Common.FluxDispatcher;
        if (!Flux || !Flux.dispatch) return;
        const games = Array.isArray(ev.detail) ? ev.detail : [];
        try {
            Flux.dispatch({
                type: "RUNNING_GAMES_CHANGE",
                added: games.map(g => ({
                    id: g.id,
                    name: g.name,
                    exeName: g.exeName,
                    pid: g.pid,
                    processName: g.exeName,
                    start: Date.now()
                })),
                removed: [],
                games: games.map(g => ({
                    id: g.id,
                    name: g.name,
                    exeName: g.exeName,
                    pid: g.pid,
                    processName: g.exeName,
                    start: Date.now()
                }))
            });
        } catch (_) {}
    });
})();
