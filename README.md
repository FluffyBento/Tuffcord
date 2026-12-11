# Tuffcord

Tuffcord is a fast, standalone pure-Rust Discord desktop client with Vencord plugin & cloud sync support, an optional ColorOS 17 Aquamorphic theme, low RAM usage, full WebRTC voice & screen sharing, and reliable Linux Wayland/PipeWire screenshare fixes.

> Looking for Android? Check out the dedicated mobile repository: **[FluffyBento/Tuffcord-Mobile](https://github.com/FluffyBento/Tuffcord-Mobile)** (built like the Discord Mobile app with sliding panes, swipe gestures, ColorOS 17 Glass, and Vencord Plugins/Cloud).

## Features

- **Pure Rust Native Runtime**: Desktop built directly on Rust + CEF (`cef`, `tokio`, `zbus`, `tray-icon`), eliminating Electron and Node.js memory bloat while keeping full Chromium WebRTC support.
- **Vencord Plugins & Cloud Integration**: Keeps Vencord's full plugin system, QuickCSS, themes, and Vencord Cloud settings sync.
- **ColorOS 17 Theme Option**: Live-toggleable Aquamorphic glass interface in Settings (`Default` vs `ColorOS 17`) with 5 luminous accent presets and 3 glass blur levels.
- **Screen Share Black-Line Fixes**:
  - Configures Chromium/CEF Wayland PipeWire flags (`WebRTCPipeWireCapturer`, disabling `WaylandWpColorManagerV1` / `AcceleratedVideoDecodeLinuxZeroCopyGL` / zero-copy GPU memory buffer video frames on hybrid GPUs).
  - Enforces 16px/even dimension alignment and a Linear Canvas Frame Sanitizer in `getDisplayMedia`.
- **Reliable Game Detection**: Native Rust `/proc` scanner unwraps Steam, Proton, Wine, Lutris, and Gamescope wrappers for Discord game detection & Rich Presence.
- **Quiet Mic Fix**: Preserves `autoGainControl` and adds a real-time WebAudio microphone gain boost slider (`100%`–`300%`) in Tuffcord Settings.
- **Android Companion Repo**: Standalone mobile app moved to [FluffyBento/Tuffcord-Mobile](https://github.com/FluffyBento/Tuffcord-Mobile).

## Building from Source

### System Dependencies (Linux / Fedora)
```sh
sudo dnf install rust cargo cmake ninja-build clang libayatana-appindicator-gtk3-devel gtk3-devel
```

### Build & Run Desktop
```sh
cargo build --release
cargo run --release
```

### Tests
```sh
cargo test
```

## Opening Tuffcord Settings

- Inside Discord Settings -> **Vencord -> Tuffcord**
- Or press **`Alt+T`** anywhere in Tuffcord, or click **Tuffcord Settings** in the system tray menu.
