//! Общий Windows-хост egui. См. README и
//! `docs/superpowers/specs/2026-10-02-egui-host-design.md`.
#![cfg(windows)]
// До `Host` (задача 10) ядро цикла живёт только в тестах и в `Harness`.
#![cfg_attr(
    not(any(test, feature = "testing")),
    expect(dead_code, reason = "Host подключает ядро цикла в задаче 10")
)]

mod app;
pub mod chrome;
mod config;
mod ctl;
mod driver;
mod info;
mod pacing;
#[cfg_attr(
    any(test, feature = "testing"),
    expect(dead_code, reason = "Host подключает платформенный слой в задаче 10")
)]
mod platform;
#[cfg_attr(
    any(test, feature = "testing"),
    expect(dead_code, reason = "Host подключает отрисовку в задаче 10")
)]
mod render;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "tray")]
#[cfg_attr(
    any(test, feature = "testing"),
    expect(dead_code, reason = "Host подключает трей в задаче 10")
)]
mod tray;
mod wake;

pub use app::{CloseDecision, HostApp};
pub use config::{
    ChromeConfig, GpuConfig, GpuPower, HostConfig, Icon, IconError, PacingConfig, TrayConfig,
    TrayMode,
};
pub use ctl::{Frame, ResizeDir, WindowCtl};
pub use info::{GpuInfo, GpuTier, HostStats, Presence};
pub use wake::{Closed, Interest, Published, Sender, Waker};
