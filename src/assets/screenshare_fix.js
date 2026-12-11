/*
 * Tuffcord ScreenShare Engine & Black-Line / Game-Detection Fixes
 * Fixes:
 *   1. Even / 16-aligned dimensions so YUV420/NV12 encoders never misalign row strides
 *   2. Linear Canvas Frame Sanitizer eliminating DMA-BUF / PipeWire black horizontal/diagonal lines
 *   3. Linux PipeWire virtual mic audio injection (via TuffcordNative.virtmic)
 *   4. Game detection & FluxDispatcher synchronization for Steam/Proton/Wine/Native games
 * SPDX-License-Identifier: GPL-3.0-or-later
 */
(function () {
    const BOOT = window.__TUFFCORD_BOOTSTRAP__ || {};

    function getSettings() {
        return (window.TuffcordNative && window.TuffcordNative.settings.get()) || BOOT.settings || {};
    }

    function alignEven(n, step) {
        const s = step || 2;
        return Math.max(s, Math.floor(Number(n) / s) * s);
    }

    function getDesiredQuality() {
        try {
            const raw = localStorage.getItem("TuffcordScreenQuality") || localStorage.getItem("VesktopState");
            if (raw) {
                const parsed = JSON.parse(raw);
                const q = parsed.screenshareQuality || parsed;
                return {
                    resolution: Number(q.resolution || 720),
                    frameRate: Number(q.frameRate || 30)
                };
            }
        } catch (_) {}
        return { resolution: 720, frameRate: 30 };
    }

    /**
     * Re-blits a PipeWire/DMA-BUF MediaStreamTrack onto an even-aligned linear 2D canvas
     * and returns a clean MediaStreamTrack via captureStream(fps). This strips malformed
     * GPU DMA-BUF tiling modifiers & row stride padding that cause weird black lines.
     */
    async function sanitizeVideoStream(rawStream, targetFps, alignTo16) {
        const srcTrack = rawStream.getVideoTracks()[0];
        if (!srcTrack) return rawStream;

        const video = document.createElement("video");
        video.muted = true;
        video.playsInline = true;
        video.srcObject = new MediaStream([srcTrack]);

        await new Promise((resolve) => {
            const done = () => resolve();
            if (video.readyState >= 2) return done();
            video.addEventListener("loadeddata", done, { once: true });
            setTimeout(done, 1500);
        });
        await video.play().catch(() => {});

        const trackSettings = srcTrack.getSettings ? srcTrack.getSettings() : {};
        const rawW = video.videoWidth || trackSettings.width || 1280;
        const rawH = video.videoHeight || trackSettings.height || 720;
        const step = alignTo16 ? 16 : 2;
        const width = alignEven(rawW, step);
        const height = alignEven(rawH, step);

        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d", { alpha: false, desynchronized: true });
        if (!ctx) return rawStream;

        let stopped = false;
        const fps = Math.min(Math.max(Number(targetFps) || 30, 10), 60);
        const frameIntervalMs = 1000 / fps;
        let lastDraw = 0;

        function tick(now) {
            if (stopped || srcTrack.readyState === "ended") return;
            if (now - lastDraw >= frameIntervalMs * 0.85) {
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
        if (!cleanTrack) return rawStream;

        if (srcTrack.contentHint) {
            cleanTrack.contentHint = srcTrack.contentHint;
        }

        const origStop = cleanTrack.stop.bind(cleanTrack);
        cleanTrack.stop = function () {
            stopped = true;
            try { srcTrack.stop(); } catch (_) {}
            try { video.srcObject = null; } catch (_) {}
            return origStop();
        };
        srcTrack.addEventListener("ended", () => {
            stopped = true;
            try { origStop(); } catch (_) {}
        }, { once: true });

        const outStream = new MediaStream([cleanTrack]);
        rawStream.getAudioTracks().forEach(t => outStream.addTrack(t));
        console.info("[Tuffcord] Linear frame sanitizer active:", { width, height, fps, step });
        return outStream;
    }

    if (navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia) {
        const origGetDisplayMedia = navigator.mediaDevices.getDisplayMedia.bind(navigator.mediaDevices);

        navigator.mediaDevices.getDisplayMedia = async function (opts) {
            const settings = getSettings();
            const quality = getDesiredQuality();
            const step = settings.screenshareAlignDimensions !== false ? 16 : 2;

            let normalizedOpts = opts ? Object.assign({}, opts) : { video: true };
            if (normalizedOpts.video === true || !normalizedOpts.video) {
                normalizedOpts.video = {};
            }
            if (typeof normalizedOpts.video === "object") {
                const maxH = quality.resolution > 0 ? alignEven(quality.resolution, step) : undefined;
                const maxW = maxH ? alignEven(Math.round((maxH * 16) / 9), step) : undefined;
                normalizedOpts.video = Object.assign({}, normalizedOpts.video, {
                    frameRate: { ideal: quality.frameRate, max: quality.frameRate },
                    ...(maxW && maxH ? { width: { ideal: maxW, max: maxW }, height: { ideal: maxH, max: maxH } } : {})
                });
            }

            let stream = await origGetDisplayMedia(normalizedOpts);
            const videoTrack = stream.getVideoTracks()[0];

            if (videoTrack && videoTrack.applyConstraints) {
                const ts = videoTrack.getSettings ? videoTrack.getSettings() : {};
                const w = ts.width ? alignEven(ts.width, step) : undefined;
                const h = ts.height ? alignEven(ts.height, step) : undefined;
                try {
                    await videoTrack.applyConstraints({
                        frameRate: { ideal: quality.frameRate, max: quality.frameRate },
                        ...(w && h ? { width: { max: w }, height: { max: h } } : {})
                    });
                } catch (_) {}
            }

            const shouldSanitize =
                settings.screenshareFixBlackLines !== false &&
                settings.screenshareCaptureMode !== "off" &&
                (settings.screenshareCaptureMode === "linear-sanitizer" ||
                    (settings.screenshareCaptureMode !== "shm-only" &&
                        BOOT.platform === "linux" &&
                        BOOT.gpu &&
                        (BOOT.gpu.sessionType === "wayland" || BOOT.gpu.isHybridGpu)));

            if (shouldSanitize) {
                try {
                    stream = await sanitizeVideoStream(
                        stream,
                        quality.frameRate,
                        settings.screenshareAlignDimensions !== false
                    );
                } catch (err) {
                    console.warn("[Tuffcord] Linear frame sanitizer skipped:", err);
                }
            }

            // Attach Linux PipeWire virtmic if active
            if (BOOT.platform === "linux" && navigator.mediaDevices.enumerateDevices) {
                try {
                    const devices = await navigator.mediaDevices.enumerateDevices();
                    const virt = devices.find(d => d.label === "vencord-screen-share" || d.label === "tuffcord-screen-share");
                    if (virt && virt.deviceId) {
                        const audio = await navigator.mediaDevices.getUserMedia({
                            audio: {
                                deviceId: { exact: virt.deviceId },
                                autoGainControl: false,
                                echoCancellation: false,
                                noiseSuppression: false,
                                channelCount: 2,
                                sampleRate: 48000
                            }
                        });
                        stream.getAudioTracks().forEach(t => stream.removeTrack(t));
                        if (audio.getAudioTracks()[0]) {
                            stream.addTrack(audio.getAudioTracks()[0]);
                        }
                    }
                } catch (_) {}
            }

            return stream;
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
