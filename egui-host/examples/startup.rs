//! Холодный старт: время от `main` до `create` и до первого кадра `ui`.
//!
//! Печатает `STARTUP phase=create ms=..`, `STARTUP phase=first_frame ms=..`,
//! `STARTUP tier=.. gpu_init_ms=..` и выходит из первого же кадра: окно при
//! этом не показывается, кадров ровно один (`STARTUP ui_calls=1`).
//!
//! Опция `--shown` измеряет и показ окна: первый кадр просит второй
//! (`Waker::wake`), и `STARTUP phase=shown ms=..` печатается уже когда окно
//! видно, после чего выход.
//! Запуск: `cargo run -p egui-host --release --example startup [-- --shown]`.

use std::time::Instant;

use egui_host::{Frame, GpuInfo, Host, HostApp, HostConfig, Waker};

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
                "STARTUP tier={:?} gpu_init_ms={}",
                self.gpu.tier,
                self.gpu.init.as_millis()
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
    let host = Host::<()>::new().expect("Host::new");
    let waker = host.waker();
    let result = host.run(HostConfig::new("egui-host startup"), |cc| {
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
