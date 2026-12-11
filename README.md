# Tuffcord

Tuffcord is a fast, standalone pure-Rust Discord desktop client with Vencord plugin & cloud sync support, an optional ColorOS 17 Aquamorphic theme, low RAM usage, and reliable Linux Wayland/PipeWire screen sharing.

## Features

- **Pure Rust Native Runtime**: Built with Rust (`tao`, `wry`, `webkit2gtk`, `zbus`, `tokio`), eliminating Electron and Node.js memory bloat.
- **Vencord Plugins & Cloud Integration**: Keeps Vencord's full plugin system, QuickCSS, themes, and Vencord Cloud settings sync.
- **ColorOS 17 Theme Option**: Live-toggleable Aquamorphic glass interface in Settings (`Default` vs `ColorOS 17`) with 5 luminous accent presets and 3 glass blur levels.
- **Screen Share Black-Line Fixes**:
  - Mitigates cross-GPU Wayland/PipeWire DMA-BUF tiling & stride artifacts (`WEBKIT_GST_DMABUF_SINK_DISABLED`, `WEBKIT_GST_USE_VIDEOCONVERT_SCALE`, safe software encoder fallback).
  - Enforces 16px/even dimension alignment and a Linear Canvas Frame Sanitizer in `getDisplayMedia`.
- **Reliable Game Detection**: Native Rust `/proc` scanner unwraps Steam, Proton, Wine, Lutris, and Gamescope wrappers for Discord game detection & Rich Presence.
- **Quiet Mic Fix**: Preserves `autoGainControl` and adds a real-time WebAudio microphone gain boost slider (`100%`–`300%`) in Tuffcord Settings.

## Building from Source

### System Dependencies (Linux / Fedora)
```sh
sudo dnf install rust cargo gtk3-devel webkit2gtk4.1-devel libayatana-appindicator-gtk3-devel clang
```

### Build & Run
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
