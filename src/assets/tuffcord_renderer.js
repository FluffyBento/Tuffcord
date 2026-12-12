/*
 * Tuffcord Renderer Integration
 * - Applies Liquid Glass Theme live when enabled in Settings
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

        // Always inject base CSS (contains both Liquid Glass scoped rules and Tuffcord Settings card classes)
        ensureStyleTag("tuffcord-glass-style", BOOT.glassCss || "");
        if (BOOT.vencordCss) {
            ensureStyleTag("tuffcord-vencord-style", BOOT.vencordCss);
        }

        const isGlass = s.themeStyle !== "default";
        if (isGlass) {
            if (!root.classList.contains("tuffcord-glass")) {
                root.classList.add("tuffcord-glass");
            }
            root.setAttribute("data-tuffcord-theme", "glass");
        } else {
            root.classList.remove("tuffcord-glass");
            root.removeAttribute("data-tuffcord-theme");
        }
        if (BOOT.platform) {
            root.setAttribute("data-tuffcord-platform", BOOT.platform);
        }
        root.setAttribute("data-tuff-accent", s.glassAccent || "aurora-blue");
        root.setAttribute("data-tuff-glass", s.glassIntensity || "balanced");
        root.setAttribute("data-tuff-bg", s.glassBackground === false ? "native" : "glass");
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
            if (s.themeStyle !== "default" && !root.classList.contains("tuffcord-glass")) {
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
    function mountAndroidPullDrawer() {
        if (BOOT.platform !== "android" || !document.body) return;
        if (document.getElementById("tuffcord-pull-tab")) return;

        const tab = document.createElement("button");
        tab.id = "tuffcord-pull-tab";
        tab.type = "button";
        tab.setAttribute("aria-label", "Pull down Tuffcord quick actions");
        tab.innerHTML = '<span class="tc-pull-bar"></span><span class="tc-pull-arrow">&#9662;</span>';

        const backdrop = document.createElement("div");
        backdrop.id = "tuffcord-quick-backdrop";

        const drawer = document.createElement("div");
        drawer.id = "tuffcord-quick-drawer";

        function renderQuickDrawer() {
            const s = getSettings();
            const curBoost = Number(s.micBoost || 1.0);
            const statusHidden = window.tuffcordAndroid && window.tuffcordAndroid.isStatusBarHidden
                ? window.tuffcordAndroid.isStatusBarHidden()
                : true;
            drawer.innerHTML = `
                <div class="tc-qd-header">
                    <span class="tc-qd-title">Tuffcord Quick Actions</span>
                    <span class="tuffcord-badge">Android · v${BOOT.version || "1.8.2"}</span>
                    <button type="button" id="tc-qd-close" class="tc-qd-pill">▲</button>
                </div>
                <div class="tc-qd-section">
                    <div class="tc-qd-label">Theme Style</div>
                    <div class="tuffcord-segmented">
                        <button type="button" class="tuffcord-seg-btn" data-theme="glass" data-active="${s.themeStyle !== "default"}">Liquid Glass</button>
                        <button type="button" class="tuffcord-seg-btn" data-theme="default" data-active="${s.themeStyle === "default"}">Default</button>
                    </div>
                </div>
                <div class="tc-qd-section">
                    <div class="tc-qd-label">Glass Accent</div>
                    <div class="tuffcord-swatches" id="tc-qd-swatches"></div>
                </div>
                <div class="tc-qd-section">
                    <div class="tc-qd-label">Mic Boost (<span id="tc-qd-boost-lbl">${Math.round(curBoost * 100)}%</span>)</div>
                    <input id="tc-qd-boost" type="range" min="1.0" max="3.0" step="0.1" value="${curBoost}" style="width:150px;accent-color:var(--cos-accent,#2563eb)" />
                </div>
                <div class="tc-qd-actions">
                    <button type="button" id="tc-qd-bg" class="tc-qd-tile">${s.glassBackground === false ? "Default BG" : "Glass BG"}</button>
                    <button type="button" id="tc-qd-settings" class="tc-qd-tile">All Settings</button>
                    <button type="button" id="tc-qd-update" class="tc-qd-tile">Check Updates</button>
                    <button type="button" id="tc-qd-statusbar" class="tc-qd-tile">${statusHidden ? "Show Status Bar" : "Hide Status Bar"}</button>
                    <button type="button" id="tc-qd-repair" class="tc-qd-tile">Repair Vencord</button>
                    <button type="button" id="tc-qd-reload" class="tc-qd-tile">Reload Discord</button>
                </div>
            `;

            drawer.querySelectorAll("[data-theme]").forEach(btn => {
                btn.onclick = () => {
                    savePatch({ themeStyle: btn.getAttribute("data-theme") });
                    renderQuickDrawer();
                };
            });

            const swWrap = drawer.querySelector("#tc-qd-swatches");
            ACCENTS.forEach(acc => {
                const sw = document.createElement("button");
                sw.type = "button";
                sw.className = "tuffcord-swatch";
                sw.style.background = acc.color;
                sw.setAttribute("data-active", String((s.glassAccent || "aurora-blue") === acc.id));
                sw.onclick = () => {
                    savePatch({ glassAccent: acc.id, themeStyle: "glass" });
                    renderQuickDrawer();
                };
                swWrap.appendChild(sw);
            });

            const boostInput = drawer.querySelector("#tc-qd-boost");
            boostInput.oninput = () => {
                const val = Number(boostInput.value);
                drawer.querySelector("#tc-qd-boost-lbl").textContent = `${Math.round(val * 100)}%`;
                savePatch({ micBoost: val });
            };

            drawer.querySelector("#tc-qd-close").onclick = closeDrawer;
            drawer.querySelector("#tc-qd-bg").onclick = () => {
                savePatch({ glassBackground: s.glassBackground === false });
                renderQuickDrawer();
            };
            drawer.querySelector("#tc-qd-settings").onclick = () => {
                closeDrawer();
                window.__tuffcordOpenSettings && window.__tuffcordOpenSettings();
            };
            drawer.querySelector("#tc-qd-update").onclick = () => {
                closeDrawer();
                window.__tuffcordCheckUpdates && window.__tuffcordCheckUpdates(true);
            };
            drawer.querySelector("#tc-qd-statusbar").onclick = () => {
                if (window.tuffcordAndroid && window.tuffcordAndroid.toggleStatusBar) {
                    window.tuffcordAndroid.toggleStatusBar();
                    renderQuickDrawer();
                }
            };
            drawer.querySelector("#tc-qd-repair").onclick = () => {
                closeDrawer();
                window.TuffcordNative && window.TuffcordNative.repairVencord();
            };
            drawer.querySelector("#tc-qd-reload").onclick = () => {
                closeDrawer();
                window.TuffcordNative && window.TuffcordNative.app.relaunch();
            };
        }

        function openDrawer() {
            renderQuickDrawer();
            backdrop.classList.add("open");
            drawer.classList.add("open");
        }
        function closeDrawer() {
            backdrop.classList.remove("open");
            drawer.classList.remove("open");
        }

        let startY = 0;
        let dragged = false;
        tab.addEventListener("touchstart", (e) => {
            if (e.touches && e.touches[0]) {
                startY = e.touches[0].clientY;
                dragged = false;
            }
        }, { passive: true });
        tab.addEventListener("touchmove", (e) => {
            if (e.touches && e.touches[0] && e.touches[0].clientY - startY > 24) {
                dragged = true;
                openDrawer();
            }
        }, { passive: true });
        tab.addEventListener("click", () => {
            if (!dragged) openDrawer();
        });

        let drawerStartY = 0;
        drawer.addEventListener("touchstart", (e) => {
            if (e.touches && e.touches[0]) drawerStartY = e.touches[0].clientY;
        }, { passive: true });
        drawer.addEventListener("touchmove", (e) => {
            if (e.touches && e.touches[0] && drawerStartY - e.touches[0].clientY > 40) {
                closeDrawer();
            }
        }, { passive: true });

        backdrop.onclick = closeDrawer;
        document.body.appendChild(tab);
        document.body.appendChild(backdrop);
        document.body.appendChild(drawer);
    }

    window.addEventListener("DOMContentLoaded", () => {
        applyTheme(getSettings());
        try { localStorage.setItem("hideNag", "true"); } catch (_) {}
        mountAndroidPullDrawer();
        setTimeout(() => {
            try {
                console.log("[Tuffcord] Status:", JSON.stringify({
                    href: location.href,
                    platform: BOOT.platform,
                    hasVencord: Boolean(window.Vencord),
                    hasWebRTC: typeof RTCRtpSender !== "undefined",
                    hasGlassTheme: document.documentElement.classList.contains("tuffcord-glass"),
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
                <span class="tuffcord-badge">Pure Rust${BOOT.platform === "android" ? " · Android" : ""} · v${BOOT.version || "1.8.2"}</span>
                ${onClose ? '<button id="tuffcord-close-drawer" style="margin-left:auto;border:none;background:rgba(255,255,255,0.12);color:#fff;border-radius:999px;padding:4px 12px;cursor:pointer;font-weight:600">Close</button>' : ""}
            </div>
            <div class="tuffcord-row-desc">${BOOT.description || "Fast pure-Rust Discord client with Vencord plugins, Cloud sync, Liquid Glass styling, and Linux screenshare fixes."}</div>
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

        // 1. Design & Liquid Glass Theme
        const themeCard = addGroup("Appearance & Liquid Glass Design");
        addSegmentedRow(
            themeCard,
            "themeStyle",
            "Interface Theme",
            "Switch live between standard Discord and the Liquid Glass interface.",
            [
                { value: "default", label: "Default" },
                { value: "glass", label: "Liquid Glass" }
            ],
            s.themeStyle === "default" ? "default" : "glass"
        );

        const accentRow = document.createElement("div");
        accentRow.className = "tuffcord-row";
        accentRow.innerHTML = `
            <div class="tuffcord-row-info">
                <div class="tuffcord-row-label">Glass Accent</div>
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
            sw.setAttribute("data-active", String((s.glassAccent || "aurora-blue") === a.id));
            sw.onclick = () => {
                swatches.querySelectorAll("button").forEach(x => x.setAttribute("data-active", "false"));
                sw.setAttribute("data-active", "true");
                savePatch({ glassAccent: a.id });
            };
            swatches.appendChild(sw);
        });
        accentRow.appendChild(swatches);
        themeCard.appendChild(accentRow);

        addSegmentedRow(
            themeCard,
            "glassIntensity",
            "Glass Blur Intensity",
            "Adjusts backdrop translucency of floating Liquid Glass panels.",
            [
                { value: "subtle", label: "Subtle" },
                { value: "balanced", label: "Balanced" },
                { value: "vivid", label: "Vivid" }
            ],
            s.glassIntensity || "balanced"
        );
        addSwitchRow(
            themeCard,
            "glassBackground",
            "Use Liquid Glass Background",
            "Disable to keep your normal Discord or custom theme background while retaining the Liquid Glass panels and styling.",
            s.glassBackground !== false
        );

        // 2. Screenshare Settings & Black-Line Fixes
        const streamCard = addGroup("Screen Share Settings & Black-Line Fixes");
        addSegmentedRow(
            streamCard,
            "screenshareResolution",
            "Stream Resolution",
            "Target vertical capture resolution (0 = Source native).",
            [
                { value: 720, label: "720p" },
                { value: 1080, label: "1080p" },
                { value: 1440, label: "1440p" },
                { value: 0, label: "Source" }
            ],
            s.screenshareResolution !== undefined ? Number(s.screenshareResolution) : 1080
        );
        addSegmentedRow(
            streamCard,
            "screenshareFps",
            "Stream Frame Rate",
            "Preferred frames per second during screen sharing.",
            [
                { value: 15, label: "15 FPS" },
                { value: 30, label: "30 FPS" },
                { value: 60, label: "60 FPS" }
            ],
            Number(s.screenshareFps || 60)
        );
        addSegmentedRow(
            streamCard,
            "screenshareAudioMode",
            "Default Stream Audio",
            "Mute avoids sharing unwanted background audio; App Only uses PipeWire isolation on Linux.",
            [
                { value: "none", label: "Mute" },
                { value: "app", label: "App Only" },
                { value: "system", label: "System" },
                { value: "browser", label: "Source" }
            ],
            s.screenshareAudioMode || "none"
        );
        addSwitchRow(
            streamCard,
            "screenshareAskBeforeShare",
            "Show Screen Share Setup Popup",
            "Ask for resolution, FPS, and per-app audio before starting a stream (plus live Switch Screen / App bar).",
            true
        );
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
            <button type="button" id="tc-check-update" class="tuffcord-seg-btn" style="background:linear-gradient(135deg,var(--cos-accent,#2563eb),var(--cos-accent-2,#38bdf8));color:#fff;padding:8px 14px">Check for Updates</button>
            <button type="button" id="tc-repair-vc" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:8px 14px">Repair Vencord</button>
            <button type="button" id="tc-relaunch" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:8px 14px">Relaunch Tuffcord</button>
            <button type="button" id="tc-about" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:8px 14px">About Tuffcord</button>
        `;
        actionsRow.querySelector("#tc-check-update").onclick = () => window.__tuffcordCheckUpdates && window.__tuffcordCheckUpdates(true);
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

    function escapeHtml(str) {
        return String(str || "")
            .replace(/&/g, "&amp;")
            .replace(/</g, "&lt;")
            .replace(/>/g, "&gt;")
            .replace(/"/g, "&quot;");
    }

    function showUpdateModal(info) {
        const prev = document.getElementById("tuffcord-update-backdrop");
        if (prev) prev.remove();

        const backdrop = document.createElement("div");
        backdrop.id = "tuffcord-update-backdrop";
        backdrop.className = "tuffcord-drawer-backdrop";

        const panel = document.createElement("div");
        panel.className = "tuffcord-drawer-panel";
        panel.style.maxWidth = "460px";

        const canDirectInstall = Boolean(info && info.downloadUrl && info.assetName);
        const sizeMb = info && info.assetSize ? ` (${(info.assetSize / (1024 * 1024)).toFixed(1)} MB)` : "";
        const notesHtml = info && info.notes
            ? `<div class="tuffcord-card-group" style="margin-top:10px;max-height:170px;overflow:auto"><div class="tuffcord-group-title">What's New</div><pre style="margin:0;white-space:pre-wrap;font-family:inherit;font-size:12.5px;line-height:1.45;color:#cbd5e1">${escapeHtml(info.notes)}</pre></div>`
            : "";

        panel.innerHTML = `
            <div class="tuffcord-hero-card">
                <div class="tuffcord-hero-title">
                    <span>Update Available</span>
                    <span class="tuffcord-badge">v${escapeHtml(info.latestVersion)}</span>
                </div>
                <div class="tuffcord-row-desc">
                    Installed: v${escapeHtml(info.currentVersion)} &rarr; Latest: v${escapeHtml(info.latestVersion)}${sizeMb}
                </div>
            </div>
            ${notesHtml}
            <div id="tc-upd-status" class="tuffcord-row-desc" style="margin-top:10px;min-height:18px;color:#93c5fd"></div>
            <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px">
                ${canDirectInstall ? `<button type="button" id="tc-upd-now" class="tuffcord-seg-btn" style="background:linear-gradient(135deg,var(--cos-accent,#2563eb),var(--cos-accent-2,#38bdf8));color:#fff;padding:9px 16px;font-weight:700">Update Now</button>` : ""}
                <button type="button" id="tc-upd-open" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.12);padding:9px 14px">Release Page</button>
                <button type="button" id="tc-upd-later" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.08);padding:9px 14px">Later</button>
                <button type="button" id="tc-upd-skip" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.06);padding:9px 14px;color:#94a3b8">Skip</button>
            </div>
        `;

        const statusEl = panel.querySelector("#tc-upd-status");
        const nowBtn = panel.querySelector("#tc-upd-now");
        if (nowBtn) {
            nowBtn.onclick = async () => {
                nowBtn.disabled = true;
                nowBtn.textContent = "Downloading...";
                statusEl.textContent = "Downloading update package...";
                try {
                    const res = await window.TuffcordNative.updater.install({
                        downloadUrl: info.downloadUrl,
                        assetName: info.assetName,
                        htmlUrl: info.htmlUrl
                    });
                    statusEl.textContent = (res && res.message) || "Installer started.";
                    nowBtn.textContent = "Installer Ready";
                } catch (err) {
                    statusEl.textContent = (err && err.message) || "Update failed.";
                    nowBtn.disabled = false;
                    nowBtn.textContent = "Retry Update";
                }
            };
        }

        panel.querySelector("#tc-upd-open").onclick = () => {
            if (info && info.htmlUrl) {
                window.VencordNative.native.openExternal(info.htmlUrl);
            }
            backdrop.remove();
        };
        panel.querySelector("#tc-upd-later").onclick = () => {
            window.TuffcordNative.updater.dismiss("snooze", info.latestVersion).catch(() => {});
            backdrop.remove();
        };
        panel.querySelector("#tc-upd-skip").onclick = () => {
            window.TuffcordNative.updater.dismiss("ignore", info.latestVersion).catch(() => {});
            backdrop.remove();
        };

        backdrop.onclick = (e) => {
            if (e.target === backdrop) backdrop.remove();
        };
        backdrop.appendChild(panel);
        document.body.appendChild(backdrop);
    }

    function showUpToDateToast(msg) {
        const prev = document.getElementById("tc-upd-toast");
        if (prev) prev.remove();
        const toast = document.createElement("div");
        toast.id = "tc-upd-toast";
        toast.textContent = msg;
        toast.style.cssText = "position:fixed;bottom:20px;right:20px;z-index:100000;padding:10px 16px;border-radius:14px;background:rgba(14,21,38,0.94);border:1px solid rgba(56,189,248,0.38);color:#e2e8f0;font-size:13px;font-weight:600;box-shadow:0 12px 32px rgba(0,0,0,0.45);";
        document.body.appendChild(toast);
        setTimeout(() => toast.remove(), 3500);
    }

    window.__tuffcordCheckUpdates = async function (manual) {
        if (!window.TuffcordNative || !window.TuffcordNative.updater) return;
        try {
            const info = await window.TuffcordNative.updater.check(Boolean(manual));
            if (info && info.hasUpdate && (!info.suppressed || manual)) {
                showUpdateModal(info);
            } else if (manual) {
                const ver = (info && info.currentVersion) || BOOT.version || "";
                showUpToDateToast(`Tuffcord v${ver} is up to date.`);
            }
        } catch (err) {
            if (manual) {
                showUpToDateToast(`Update check failed: ${(err && err.message) || err}`);
            }
        }
    };

    setTimeout(() => {
        window.__tuffcordCheckUpdates(false);
    }, 3500);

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
