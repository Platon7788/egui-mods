//! Холодный старт: время от `main` до `create` и до первого кадра `ui`.
//!
//! Печатает `STARTUP phase=create ms=..`, `STARTUP phase=first_frame ms=..`,
//! `STARTUP tier=.. gpu_init_ms=..` и выходит из первого же кадра: окно при
//! этом не показывается, кадров ровно один (`STARTUP ui_calls=1`).
//!
//! Опция `--shown` измеряет и показ окна: первый кадр просит второй
//! (`Waker::wake`), и `STARTUP phase=shown ms=..` печатается уже когда окно
//! видно, после чего выход.
//! Опция `--pre-delay-ms=N` имитирует подготовку приложения между
//! `Host::new` и `Host::run` (GPU поднимается уже с `new`, поэтому задержка
//! не должна добавляться к показу окна). Опция `--transparent` включает
//! прозрачное окно (прогрев перестраивает instance).
//! Опция `--with-gpu` строит хост через `Host::with_gpu` (устройство и
//! рендерер поднимаются сразу, а не после `run`) с теми же настройками, что
//! будут в `run`.
//! Принудительный WARP для замера пути отката: `EGUI_HOST_FORCE_WARP=1`.
//! Запуск: `cargo run -p egui-host --release --example startup [-- --shown]`.

use std::time::Instant;

use egui_host::{Frame, GpuConfig, GpuInfo, Host, HostApp, HostConfig, Waker};

struct Startup {
    start: Instant,
    gpu: GpuInfo,
    waker: Waker,
    shown: bool,
    ui_calls: u32,
}

impl HostApp for Startup {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.ui_calls += 1;
        let ms = self.start.elapsed().as_secs_f64() * 1000.0;
        ui.label("startup");
        if self.ui_calls == 1 {
            println!("STARTUP phase=first_frame ms={ms:.1}");
            println!(
                "STARTUP tier={:?} gpu_init_ms={} prewarm_ms={}",
                self.gpu.tier,
                self.gpu.init.as_millis(),
                self.gpu.prewarm_ms
            );
            if self.shown {
                // Второй кадр придёт уже после показа окна.
                self.waker.wake();
                return;
            }
        } else {
            println!("STARTUP phase=shown ms={ms:.1}");
        }
        frame.exit();
    }
}

fn main() {
    let start = Instant::now();
    let shown = std::env::args().any(|a| a == "--shown");
    let pre_delay = std::env::args()
        .find_map(|a| a.strip_prefix("--pre-delay-ms=")?.parse::<u64>().ok())
        .unwrap_or(0);
    let transparent = std::env::args().any(|a| a == "--transparent");
    let host = if std::env::args().any(|a| a == "--with-gpu") {
        Host::<()>::with_gpu(GpuConfig::default(), transparent).expect("Host::with_gpu")
    } else {
        Host::<()>::new().expect("Host::new")
    };
    let waker = host.waker();
    if pre_delay > 0 {
        std::thread::sleep(std::time::Duration::from_millis(pre_delay));
    }
    let config = HostConfig::new("egui-host startup").transparent(transparent);
    let result = host.run(config, |cc| {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("STARTUP phase=create ms={ms:.1}");
        Startup {
            start,
            gpu: cc.gpu.clone(),
            waker,
            shown,
            ui_calls: 0,
        }
    });
    match result {
        Ok(app) => println!("STARTUP ui_calls={}", app.ui_calls),
        Err(_) => {
            eprintln!("startup: хост завершился с ошибкой");
            std::process::exit(1);
        }
    }
}
