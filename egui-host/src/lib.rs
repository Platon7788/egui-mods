//! Общий Windows-хост egui. См. README и
//! `docs/superpowers/specs/2026-10-02-egui-host-design.md`.
#![cfg(windows)]

mod config;
mod ctl;
mod info;
mod pacing;
mod wake;

pub use config::{
    ChromeConfig, GpuConfig, GpuPower, HostConfig, Icon, IconError, PacingConfig, TrayConfig,
    TrayMode,
};
pub use ctl::{Frame, ResizeDir, WindowCtl};
pub use info::{GpuInfo, GpuTier, HostStats, Presence};
pub use wake::{Closed, Interest, Published, Sender, Waker};
