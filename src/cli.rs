/*
 * Tuffcord, a pure-Rust Discord desktop client built on Vesktop & Vencord
 * Copyright (c) 2025 Vendicated, Vesktop & Tuffcord contributors
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

use clap::{Parser, ValueEnum};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum UserAgentOs {
    Windows,
    Linux,
    Darwin,
}

impl UserAgentOs {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Darwin => "darwin",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OzonePlatform {
    Wayland,
    X11,
}

#[derive(Debug, Clone, Default, Parser)]
#[command(
    name = "tuffcord",
    version,
    about = "Tuffcord - Fast pure-Rust Discord client with Vencord, Liquid Glass theming, and Linux screenshare fixes"
)]
pub struct CliArgs {
    /// Start the application minimized to the system tray
    #[arg(short = 'm', long = "start-minimized")]
    pub start_minimized: bool,

    /// Set a custom User-Agent
    #[arg(long = "user-agent", value_name = "UA")]
    pub user_agent: Option<String>,

    /// Set User-Agent to a specific operating system
    #[arg(long = "user-agent-os", value_enum)]
    pub user_agent_os: Option<UserAgentOs>,

    /// Trigger a keybind action in the running instance (toggleMute, toggleDeafen, pushToTalk[:down|:up])
    #[arg(long = "run-shortcut", value_name = "ACTION[:down|:up]")]
    pub run_shortcut: Option<String>,

    /// Repair the application by re-downloading the latest Vencord files
    #[arg(long = "repair")]
    pub repair: bool,

    /// Disable GPU hardware acceleration
    #[arg(long = "disable-gpu")]
    pub disable_gpu: bool,

    /// Force-enable screenshare DMA-BUF / black-line workarounds on Linux
    #[arg(long = "fix-screenshare")]
    pub fix_screenshare: bool,

    /// Preferred Linux display backend (wayland or x11)
    #[arg(long = "ozone-platform", value_enum)]
    pub ozone_platform: Option<OzonePlatform>,

    /// Start directly in Liquid Glass theme or default theme
    #[arg(long = "theme")]
    pub theme: Option<String>,

    /// Optional Discord deep link URL (discord://...)
    pub url: Option<String>,
}

impl CliArgs {
    pub fn default_for_renderer() -> Self {
        Self::default()
    }
}
