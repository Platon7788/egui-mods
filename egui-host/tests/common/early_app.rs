#![allow(dead_code)] // общий модуль: каждый тест берёт своё подмножество
//! Общая часть тестов раннего пробуждения (`early_wake*.rs`): анимированное
//! приложение в духе E-NxT (анимация каждый кадр, после первых кадров
//! `resize_to` с центрированием) и проверка, что кадры идут ~2 с.

use egui_host::{Frame, HostApp};
use std::time::{Duration, Instant};

pub const RUN_FOR: Duration = Duration::from_secs(2);
pub const MIN_FRAMES: u64 = 60;

pub struct Animating {
    start: Option<Instant>,
    pub frames: u64,
    pub finished: bool,
    pub exited: bool,
}

impl Animating {
    pub fn new() -> Self {
        Self {
            start: None,
            frames: 0,
            finished: false,
            exited: false,
        }
    }
}

impl HostApp for Animating {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        if self.frames == 0 {
            std::thread::sleep(Duration::from_millis(env_u64(
                "EARLY_WAKE_SLOW_FIRST_MS",
                0,
            )));
        }
        let start = *self.start.get_or_insert_with(Instant::now);
        self.frames += 1;
        ui.label(format!("кадр {}", self.frames));
        // Как E-NxT: после заставки приложение меняет размер окна само.
        if self.frames == env_u64("EARLY_WAKE_RESIZE_AT", 3) {
            frame.resize_to(egui::vec2(640.0, 400.0), true);
        }
        if env_u64("EARLY_WAKE_REPAINT", 1) == 1 {
            ui.ctx().request_repaint();
        }
        if start.elapsed() >= RUN_FOR {
            self.finished = true;
            frame.exit();
        }
    }

    fn animation(&self) -> Option<Duration> {
        Some(Duration::ZERO)
    }

    fn on_exit(&mut self) {
        self.exited = true;
    }
}

/// Сторож: зависший хост валит процесс кодом 2.
pub fn watchdog(what: &'static str) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        eprintln!("СТОРОЖ: хост завис ({what}): кадры не идут");
        std::process::exit(2);
    });
}

pub fn assert_ran(app: &Animating) {
    assert!(app.finished && app.exited, "приложение дошло до выхода");
    assert!(
        app.frames > MIN_FRAMES,
        "за {RUN_FOR:?} нарисовано {} кадров (нужно > {MIN_FRAMES})",
        app.frames
    );
}

/// Параметр сценария из окружения (подгонка под условия E-NxT).
fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Конфигурация: `EARLY_WAKE_FULL=1` — как у E-NxT (заставка 480x360,
/// тень без скруглений, дискретный GPU, трей `OnHide`).
pub fn config(title: &str) -> egui_host::HostConfig {
    use egui_host::{ChromeConfig, GpuConfig, GpuPower, HostConfig, TrayConfig, TrayMode};
    let cfg = HostConfig::new(title);
    if env_u64("EARLY_WAKE_FULL", 0) == 0 {
        return cfg;
    }
    cfg.size(egui::vec2(480.0, 360.0))
        .resizable(true)
        .chrome(ChromeConfig {
            shadow: true,
            dark_mode: true,
            round_corners: false,
        })
        .gpu(GpuConfig {
            power: GpuPower::HighPerformance,
            allow_warp: true,
        })
        .tray(TrayConfig::new(TrayMode::OnHide, "early-wake").quit_confirms(false))
}

/// Прокачивает очередь сообщений потока (как COM/WMI или иной код до `run`).
#[allow(unsafe_code)]
pub fn pump_pending() -> u32 {
    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PeekMessageW(m: *mut Msg, hwnd: isize, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(m: *const Msg) -> i32;
        fn DispatchMessageW(m: *const Msg) -> isize;
    }
    let mut n = 0;
    let mut m = Msg {
        hwnd: 0,
        message: 0,
        wparam: 0,
        lparam: 0,
        time: 0,
        pt: [0; 2],
    };
    // SAFETY: `m` — корректная MSG, вызовы в потоке-владельце окон.
    while unsafe { PeekMessageW(&mut m, 0, 0, 0, 1) } != 0 {
        unsafe {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        n += 1;
    }
    n
}

pub fn maybe_pump() {
    if env_u64("EARLY_WAKE_PUMP", 0) == 1 {
        eprintln!("pumped {} messages", pump_pending());
    }
}
