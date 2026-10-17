#![doc = include_str!("../README.md")]
#![cfg(windows)]

mod app;
pub mod chrome;
mod config;
mod ctl;
mod damage;
mod driver;
#[cfg(feature = "system-fonts")]
pub mod fonts;
mod host;
mod info;
mod memo;
mod pacing;
mod platform;
mod render;
mod session;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "tray")]
mod tray;
mod volume;
mod wake;

pub use app::{CloseDecision, HostApp};
pub use config::{
    ChromeConfig, GpuConfig, GpuPower, HostConfig, Icon, IconError, PacingConfig, TrayConfig,
    TrayMode,
};
pub use ctl::{Command, Frame, ResizeDir, WindowCtl};
pub use host::{CreationContext, Host, HostError};
pub use info::{FrameCauses, GpuInfo, GpuTier, HostStats, PhaseTimes, Presence};
pub use volume::{Drives, VolumeChange, VolumeKind};
pub use wake::{Closed, Interest, Published, Sender, Waker};
