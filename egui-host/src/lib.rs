//! Общий Windows-хост egui. См. README и
//! `docs/superpowers/specs/2026-10-02-egui-host-design.md`.
#![cfg(windows)]

mod app;
pub mod chrome;
mod config;
mod ctl;
mod driver;
mod host;
mod info;
mod pacing;
mod platform;
mod render;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "tray")]
mod tray;
mod wake;

pub use app::{CloseDecision, HostApp};
pub use config::{
    ChromeConfig, GpuConfig, GpuPower, HostConfig, Icon, IconError, PacingConfig, TrayConfig,
    TrayMode,
};
pub use ctl::{Frame, ResizeDir, WindowCtl};
pub use host::{CreationContext, Host, HostError};
pub use info::{FrameCauses, GpuInfo, GpuTier, HostStats, Presence};
pub use wake::{Closed, Interest, Published, Sender, Waker};
