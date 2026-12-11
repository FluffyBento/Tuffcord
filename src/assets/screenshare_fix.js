/*
 * Tuffcord ScreenShare Engine, Pre-Stream Configurator, Live Source Switcher & Black-Line Fixes
 * Fixes:
 *   1. Exposes Resolution, FPS, Audio Isolation (Mute / Per-App Virtmic / System), and Pre-Stream Setup
 *   2. Allows switching between Whole Screen <-> Single App mid-stream via Switch Source
 *   3. Even / 16-aligned dimensions + Linear Canvas Frame Sanitizer (eliminates black lines)
 *   4. Linux PipeWire virtual mic audio injection (prevents sharing every audio unintentionally)
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
(function () {
    const BOOT = window.__TUFFCORD_BOOTSTRAP__ || {};
    const activeVideoSenders = new Set();
    const activeAudioSenders = new Set();

    function getSettings() {
        return (window.TuffcordNative && window.TuffcordNative.settings.get()) || BOOT.settings || {};
    }

    function savePatch(patch) {
        if (!window.TuffcordNative || !window.TuffcordNative.settings) return;
        const next = Object.assign({}, getSettings(), patch);
        return window.TuffcordNative.settings.set(next);
    }

    function alignEven(n, step) {
        const s = step || 2;
        return Math.max(s, Math.floor(Number(n) / s) * s);
    }

    // Track WebRTC senders so Switch Source & live Audio switching work even when Sanitizer is off
    if (typeof RTCPeerConnection !== "undefined" && RTCPeerConnection.prototype) {
        const origAddTrack = RTCPeerConnection.prototype.addTrack;
        RTCPeerConnection.prototype.addTrack = function (track, ...streams) {
            const sender = origAddTrack.apply(this, [track, ...streams]);
            if (track && sender) {
                if (track.kind === "video") activeVideoSenders.add(sender);
                if (track.kind === "audio") activeAudioSenders.add(sender);
            }
            return sender;
        };
    }

    function buildConstraints(resHeight, fps, step, includeAudio) {
        const maxH = resHeight > 0 ? alignEven(resHeight, step) : 0;
        const maxW = maxH > 0 ? alignEven(Math.round((maxH * 16) / 9), step) : 0;
        return {
            video: {
                frameRate: { ideal: fps, max: fps },
                ...(maxW && maxH ? { width: { ideal: maxW, max: maxW }, height: { ideal: maxH, max: maxH } } : {})
            },
            audio: includeAudio
                ? {
                    echoCancellation: false,
                    noiseSuppression: false,
                    autoGainControl: false
                }
                : false
        };
    }

    function createSanitizedController(rawStream, targetFps, alignTo16) {
        let srcTrack = rawStream.getVideoTracks()[0];
        if (!srcTrack) return null;

        const video = document.createElement("video");
        video.muted = true;
        video.playsInline = true;
        video.srcObject = new MediaStream([srcTrack]);
        video.play().catch(() => {});

        const ts = srcTrack.getSettings ? srcTrack.getSettings() : {};
        let step = alignTo16 ? 16 : 2;
        let width = alignEven(video.videoWidth || ts.width || 1280, step);
        let height = alignEven(video.videoHeight || ts.height || 720, step);

        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d", { alpha: false, desynchronized: true });
        if (!ctx) return null;

        let stopped = false;
        let fps = Math.min(Math.max(Number(targetFps) || 30, 10), 60);
        let frameIntervalMs = 1000 / fps;
        let lastDraw = 0;

        function tick(now) {
            if (stopped) return;
            if (srcTrack && srcTrack.readyState !== "ended" && now - lastDraw >= frameIntervalMs * 0.85) {
                lastDraw = now;
                const vw = video.videoWidth;
                const vh = video.videoHeight;
                if (vw > 0 && vh > 0) {
                    const nextW = alignEven(vw, step);
                    const nextH = alignEven(vh, step);
                    if (canvas.width !== nextW || canvas.height !== nextH) {
                        canvas.width = nextW;
                        canvas.height = nextH;
                    }
                    ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
                }
            }
            requestAnimationFrame(tick);
        }
        requestAnimationFrame(tick);

        const cleanStream = canvas.captureStream(fps);
        const cleanTrack = cleanStream.getVideoTracks()[0];
        if (!cleanTrack) return null;

        if (srcTrack.contentHint) {
            cleanTrack.contentHint = srcTrack.contentHint;
        }

        const outStream = new MediaStream([cleanTrack]);
        rawStream.getAudioTracks().forEach(t => outStream.addTrack(t));

        const origStop = cleanTrack.stop.bind(cleanTrack);
        cleanTrack.stop = function () {
            stopped = true;
            try { if (srcTrack) srcTrack.stop(); } catch (_) {}
            try { video.srcObject = null; } catch (_) {}
            hideLiveStreamBar();
            return origStop();
        };
        srcTrack.addEventListener("ended", () => {
            if (!stopped && srcTrack && srcTrack.readyState === "ended") {
                stopped = true;
                try { origStop(); } catch (_) {}
                hideLiveStreamBar();
            }
        }, { once: true });

        return {
            stream: outStream,
            async switchSource(newRawStream) {
                const nextTrack = newRawStream.getVideoTracks()[0];
                if (!nextTrack) return;
                const oldTrack = srcTrack;
                srcTrack = nextTrack;
                video.srcObject = new MediaStream([nextTrack]);
                await video.play().catch(() => {});
                if (oldTrack && oldTrack !== nextTrack) {
                    try { oldTrack.stop(); } catch (_) {}
                }
                nextTrack.addEventListener("ended", () => {
                    if (!stopped && srcTrack === nextTrack) {
                        stopped = true;
                        try { origStop(); } catch (_) {}
                        hideLiveStreamBar();
                    }
                }, { once: true });
            },
            updateConfig(nextFps, nextAlign16) {
                fps = Math.min(Math.max(Number(nextFps) || 30, 10), 60);
                frameIntervalMs = 1000 / fps;
                step = nextAlign16 ? 16 : 2;
            },
            stop() {
                cleanTrack.stop();
            }
        };
    }

    async function fetchAudioTargets() {
        if (!window.TuffcordNative || !window.TuffcordNative.virtmic) {
            return { ok: false, targets: [] };
        }
        try {
            const res = await window.TuffcordNative.virtmic.list();
            if (!res || !res.ok || !Array.isArray(res.targets)) return { ok: false, targets: [] };
            const seen = new Map();
            res.targets.forEach(t => {
                const appName = t["application.name"] || t["node.description"] || t["node.name"] || "Audio App";
                if (/^(tuffcord|vencord-screen-share|Discord)$/i.test(appName)) return;
                if (!seen.has(appName)) {
                    seen.set(appName, { label: appName, matcher: t });
                }
            });
            return { ok: true, targets: Array.from(seen.values()), hasPipewire: Boolean(res.hasPipewirePulse) };
        } catch (_) {
            return { ok: false, targets: [] };
        }
    }

    async function applyAudioRouting(audioMode, selectedMatchers, targetStream) {
        // First clear existing captured stream audio tracks unless browser mode
        if (targetStream) {
            targetStream.getAudioTracks().forEach(t => {
                if (audioMode !== "browser") {
                    try { t.stop(); } catch (_) {}
                    targetStream.removeTrack(t);
                }
            });
        }

        if (audioMode === "none") {
            if (window.TuffcordNative && window.TuffcordNative.virtmic) {
                try { await window.TuffcordNative.virtmic.stop(); } catch (_) {}
            }
            return null;
        }

        if ((audioMode === "app" || audioMode === "system") &&
            BOOT.platform === "linux" &&
            window.TuffcordNative &&
            window.TuffcordNative.virtmic &&
            navigator.mediaDevices.enumerateDevices
        ) {
            try {
                if (audioMode === "app") {
                    await window.TuffcordNative.virtmic.start(selectedMatchers || []);
                } else {
                    await window.TuffcordNative.virtmic.startSystem([]);
                }
                await new Promise(r => setTimeout(r, 150));
                const devices = await navigator.mediaDevices.enumerateDevices();
                const virt = devices.find(d => d.label === "vencord-screen-share" || d.label === "tuffcord-screen-share");
                if (virt && virt.deviceId) {
                    const audioStream = await navigator.mediaDevices.getUserMedia({
                        audio: {
                            deviceId: { exact: virt.deviceId },
                            autoGainControl: false,
                            echoCancellation: false,
                            noiseSuppression: false,
                            channelCount: 2,
                            sampleRate: 48000
                        }
                    });
                    const track = audioStream.getAudioTracks()[0] || null;
                    if (track && targetStream) {
                        targetStream.addTrack(track);
                    }
                    return track;
                }
            } catch (err) {
                console.warn("[Tuffcord] Virtmic routing failed:", err);
            }
        }
        return targetStream ? (targetStream.getAudioTracks()[0] || null) : null;
    }

    function showStreamConfigModal({ isLive }) {
        return new Promise(async (resolve) => {
            const old = document.getElementById("tuffcord-stream-modal-backdrop");
            if (old) old.remove();

            const s = getSettings();
            let chosenRes = Number(s.screenshareResolution !== undefined ? s.screenshareResolution : 1080);
            let chosenFps = Number(s.screenshareFps || 60);
            let chosenAudio = s.screenshareAudioMode || "none";
            let chosenBlackLineFix = s.screenshareFixBlackLines !== false;
            const audioInfo = await fetchAudioTargets();
            const selectedAppMatchers = new Set();

            const backdrop = document.createElement("div");
            backdrop.id = "tuffcord-stream-modal-backdrop";
            backdrop.className = "tuffcord-drawer-backdrop";

            const card = document.createElement("div");
            card.className = "tuffcord-drawer-panel";
            card.style.width = "min(520px, 94vw)";

            function render() {
                const isLinux = BOOT.platform === "linux";
                card.innerHTML = `
                    <div class="tuffcord-hero-card" style="margin-bottom:14px;padding:16px 18px">
                        <div class="tuffcord-hero-title">
                            <span>${isLive ? "Live Screen Share Settings" : "Screen Share Setup"}</span>
                            <span class="tuffcord-badge">Liquid Glass</span>
                        </div>
                        <div class="tuffcord-row-desc">
                            ${isLive
                                ? "Change quality or audio isolation live, or click Switch Screen / App in the control pill."
                                : "Pick resolution, FPS, and which audio to share. In the next window you can choose either 1 App window or your Entire Screen."}
                        </div>
                    </div>

                    <div class="tuffcord-card-group" style="margin-bottom:14px">
                        <div class="tuffcord-row">
                            <div class="tuffcord-row-info">
                                <div class="tuffcord-row-label">Resolution</div>
                            </div>
                            <div class="tuffcord-segmented" id="tc-ss-res">
                                ${[720, 1080, 1440, 0].map(r =>
                                    `<button type="button" class="tuffcord-seg-btn" data-val="${r}" data-active="${chosenRes === r}">${r === 0 ? "Source" : r + "p"}</button>`
                                ).join("")}
                            </div>
                        </div>

                        <div class="tuffcord-row">
                            <div class="tuffcord-row-info">
                                <div class="tuffcord-row-label">Frame Rate</div>
                            </div>
                            <div class="tuffcord-segmented" id="tc-ss-fps">
                                ${[15, 30, 60].map(f =>
                                    `<button type="button" class="tuffcord-seg-btn" data-val="${f}" data-active="${chosenFps === f}">${f} FPS</button>`
                                ).join("")}
                            </div>
                        </div>

                        <div class="tuffcord-row">
                            <div class="tuffcord-row-info">
                                <div class="tuffcord-row-label">Stream Audio</div>
                                <div class="tuffcord-row-desc">Prevents leaking background apps when sharing your screen.</div>
                            </div>
                            <div class="tuffcord-segmented" id="tc-ss-audio">
                                <button type="button" class="tuffcord-seg-btn" data-val="none" data-active="${chosenAudio === "none"}">Mute</button>
                                ${isLinux ? `<button type="button" class="tuffcord-seg-btn" data-val="app" data-active="${chosenAudio === "app"}">App Only</button>` : ""}
                                <button type="button" class="tuffcord-seg-btn" data-val="system" data-active="${chosenAudio === "system"}">System</button>
                                <button type="button" class="tuffcord-seg-btn" data-val="browser" data-active="${chosenAudio === "browser"}">Source</button>
                            </div>
                        </div>

                        ${chosenAudio === "app" && isLinux ? `
                        <div class="tc-ss-applist">
                            <div class="tuffcord-row-desc" style="margin-bottom:6px">
                                ${audioInfo.targets.length
                                    ? "Select apps whose audio to stream:"
                                    : "No active audio-playing apps detected right now (start playing audio in the app first)."}
                            </div>
                            <div class="tc-ss-apps" id="tc-ss-apps"></div>
                        </div>
                        ` : ""}

                        <div class="tuffcord-row">
                            <div class="tuffcord-row-info">
                                <div class="tuffcord-row-label">Black-Line & Stride Fix</div>
                                <div class="tuffcord-row-desc">Sanitizes DMA-BUF frames and aligns strides cleanly.</div>
                            </div>
                            <button type="button" id="tc-ss-blackline" class="tuffcord-switch" data-checked="${chosenBlackLineFix}"></button>
                        </div>
                    </div>

                    <div style="display:flex;justify-content:flex-end;gap:10px">
                        <button type="button" id="tc-ss-cancel" class="tuffcord-seg-btn" style="background:rgba(255,255,255,0.1);padding:9px 16px">Cancel</button>
                        <button type="button" id="tc-ss-go" class="tuffcord-seg-btn" data-active="true" style="padding:9px 18px">${isLive ? "Apply Changes" : "Choose Screen / App & Start"}</button>
                    </div>
                `;

                card.querySelectorAll("#tc-ss-res button").forEach(b => {
                    b.onclick = () => { chosenRes = Number(b.getAttribute("data-val")); render(); };
                });
                card.querySelectorAll("#tc-ss-fps button").forEach(b => {
                    b.onclick = () => { chosenFps = Number(b.getAttribute("data-val")); render(); };
                });
                card.querySelectorAll("#tc-ss-audio button").forEach(b => {
                    b.onclick = () => { chosenAudio = b.getAttribute("data-val"); render(); };
                });
                card.querySelector("#tc-ss-blackline").onclick = () => {
                    chosenBlackLineFix = !chosenBlackLineFix;
                    render();
                };

                const appsWrap = card.querySelector("#tc-ss-apps");
                if (appsWrap) {
                    audioInfo.targets.forEach((item, idx) => {
                        const chip = document.createElement("button");
                        chip.type = "button";
                        chip.className = "tuffcord-seg-btn";
                        chip.textContent = item.label;
                        chip.setAttribute("data-active", String(selectedAppMatchers.has(idx)));
                        chip.style.border = "1px solid rgba(255,255,255,0.14)";
                        chip.onclick = () => {
                            if (selectedAppMatchers.has(idx)) selectedAppMatchers.delete(idx);
                            else selectedAppMatchers.add(idx);
                            render();
                        };
                        appsWrap.appendChild(chip);
                    });
                }

                card.querySelector("#tc-ss-cancel").onclick = () => {
                    backdrop.remove();
                    resolve(null);
                };
                card.querySelector("#tc-ss-go").onclick = () => {
                    const matchers = Array.from(selectedAppMatchers).map(i => audioInfo.targets[i].matcher);
                    savePatch({
                        screenshareResolution: chosenRes,
                        screenshareFps: chosenFps,
                        screenshareAudioMode: chosenAudio,
                        screenshareFixBlackLines: chosenBlackLineFix
                    });
                    backdrop.remove();
                    resolve({
                        resolution: chosenRes,
                        fps: chosenFps,
                        audioMode: chosenAudio,
                        fixBlackLines: chosenBlackLineFix,
                        matchers
                    });
                };
            }

            backdrop.onclick = (e) => {
                if (e.target === backdrop) {
                    backdrop.remove();
                    resolve(null);
                }
            };
            backdrop.appendChild(card);
            document.body.appendChild(backdrop);
            render();
        });
    }

    let liveController = null;

    function hideLiveStreamBar() {
        const bar = document.getElementById("tuffcord-live-stream-bar");
        if (bar) bar.remove();
        liveController = null;
        if (window.TuffcordNative && window.TuffcordNative.virtmic) {
            try { window.TuffcordNative.virtmic.stop(); } catch (_) {}
        }
    }

    function showLiveStreamBar(ctrl) {
        liveController = ctrl;
        if (document.getElementById("tuffcord-live-stream-bar") || !document.body) return;
        const bar = document.createElement("div");
        bar.id = "tuffcord-live-stream-bar";
        bar.innerHTML = `
            <span class="tc-live-dot"></span>
            <span class="tc-live-txt">Streaming</span>
            <button type="button" id="tc-live-switch" class="tc-live-btn">Switch Screen / App</button>
            <button type="button" id="tc-live-cfg" class="tc-live-btn">Audio & Quality</button>
            <button type="button" id="tc-live-stop" class="tc-live-btn tc-live-danger">Stop</button>
        `;
        bar.querySelector("#tc-live-switch").onclick = async () => {
            if (liveController) await liveController.pickNewSource();
        };
        bar.querySelector("#tc-live-cfg").onclick = async () => {
            if (liveController) await liveController.reconfigureLive();
        };
        bar.querySelector("#tc-live-stop").onclick = () => {
            if (liveController) liveController.stopAll();
        };
        document.body.appendChild(bar);
    }

    if (navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia) {
        const origGetDisplayMedia = navigator.mediaDevices.getDisplayMedia.bind(navigator.mediaDevices);

        navigator.mediaDevices.getDisplayMedia = async function (_opts) {
            const settings = getSettings();
            let chosen = {
                resolution: Number(settings.screenshareResolution !== undefined ? settings.screenshareResolution : 1080),
                fps: Number(settings.screenshareFps || 60),
                audioMode: settings.screenshareAudioMode || "none",
                fixBlackLines: settings.screenshareFixBlackLines !== false,
                matchers: []
            };

            if (settings.screenshareAskBeforeShare !== false) {
                const res = await showStreamConfigModal({ isLive: false });
                if (!res) {
                    throw new DOMException("Screen share cancelled by user", "AbortError");
                }
                chosen = res;
            }

            const step = settings.screenshareAlignDimensions !== false ? 16 : 2;
            const wantsBrowserAudio = chosen.audioMode === "browser" ||
                (chosen.audioMode === "system" && BOOT.platform !== "linux");
            const constraints = buildConstraints(chosen.resolution, chosen.fps, step, wantsBrowserAudio);

            let rawStream = await origGetDisplayMedia(constraints);
            let activeRawTrack = rawStream.getVideoTracks()[0];

            const shouldSanitize =
                chosen.fixBlackLines &&
                settings.screenshareCaptureMode !== "off" &&
                (settings.screenshareCaptureMode === "linear-sanitizer" ||
                    (settings.screenshareCaptureMode !== "shm-only" &&
                        BOOT.platform === "linux" &&
                        BOOT.gpu &&
                        (BOOT.gpu.sessionType === "wayland" || BOOT.gpu.isHybridGpu)));

            let sanitizer = null;
            let outStream = rawStream;
            if (shouldSanitize) {
                try {
                    sanitizer = createSanitizedController(
                        rawStream,
                        chosen.fps,
                        settings.screenshareAlignDimensions !== false
                    );
                    if (sanitizer) outStream = sanitizer.stream;
                } catch (err) {
                    console.warn("[Tuffcord] Linear frame sanitizer skipped:", err);
                }
            }

            await applyAudioRouting(chosen.audioMode, chosen.matchers, outStream);

            const ctrl = {
                async pickNewSource() {
                    const sNow = getSettings();
                    const stepNow = sNow.screenshareAlignDimensions !== false ? 16 : 2;
                    const nextConstraints = buildConstraints(chosen.resolution, chosen.fps, stepNow, false);
                    try {
                        const nextRaw = await origGetDisplayMedia(nextConstraints);
                        const nextTrack = nextRaw.getVideoTracks()[0];
                        if (!nextTrack) return;
                        nextRaw.getAudioTracks().forEach(t => { try { t.stop(); } catch (_) {} });
                        if (sanitizer) {
                            await sanitizer.switchSource(nextRaw);
                        } else {
                            const oldTrack = activeRawTrack;
                            activeRawTrack = nextTrack;
                            activeVideoSenders.forEach(sender => {
                                try { sender.replaceTrack(nextTrack); } catch (_) {}
                            });
                            if (oldTrack && oldTrack !== nextTrack) {
                                try { oldTrack.stop(); } catch (_) {}
                            }
                        }
                    } catch (_) {}
                },
                async reconfigureLive() {
                    const nextCfg = await showStreamConfigModal({ isLive: true });
                    if (!nextCfg) return;
                    chosen = nextCfg;
                    if (sanitizer) {
                        sanitizer.updateConfig(chosen.fps, getSettings().screenshareAlignDimensions !== false);
                    }
                    const newAudioTrack = await applyAudioRouting(chosen.audioMode, chosen.matchers, outStream);
                    activeAudioSenders.forEach(sender => {
                        try { sender.replaceTrack(newAudioTrack || null); } catch (_) {}
                    });
                },
                stopAll() {
                    outStream.getTracks().forEach(t => { try { t.stop(); } catch (_) {} });
                    if (sanitizer) sanitizer.stop();
                    hideLiveStreamBar();
                }
            };

            const primaryOutVideo = outStream.getVideoTracks()[0];
            if (primaryOutVideo) {
                primaryOutVideo.addEventListener("ended", hideLiveStreamBar, { once: true });
            }
            showLiveStreamBar(ctrl);
            return outStream;
        };
    }

    // Expose detected games helper for Discord RPC / Screenshare UI
    window.__tuffcordDetectedGames = [];
    window.__tuffcordOnGamesDetected = function (games) {
        window.__tuffcordDetectedGames = Array.isArray(games) ? games : [];
        window.dispatchEvent(new CustomEvent("tuffcord-games-updated", { detail: window.__tuffcordDetectedGames }));
    };

    window.__tuffcordOnRpcActivity = function (activityPayload) {
        window.dispatchEvent(new CustomEvent("tuffcord-rpc-activity", { detail: activityPayload }));
    };
})();
