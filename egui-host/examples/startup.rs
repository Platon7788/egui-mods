//! Холодный старт: время от `main` до `create` и до первого кадра `ui`.
//!
//! Печатает строки `STARTUP phase=create ms=..`, `STARTUP phase=first_frame
//! ms=..`, `STARTUP tier=.. gpu_init_ms=..` и выходит.
//! Запуск: `cargo run -p egui-host --release --example startup`.

use std::time::Instant;

use egui_host::{Frame, GpuInfo, Host, HostApp, HostConfig};

struct Startup {
    start: Instant,
    gpu: GpuInfo,
    done: bool,
}

impl HostApp for Startup {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        // Пишем только в первом кадре; хост может успеть дать ещё кадры до выхода.
        if self.done {
            return;
        }
        self.done = true;
        let ms = self.start.elapsed().as_secs_f64() * 1000.0;
        ui.label("startup");
        println!("STARTUP phase=first_frame ms={ms:.1}");
        println!(
            "STARTUP tier={:?} gpu_init_ms={}",
            self.gpu.tier,
            self.gpu.init.as_millis()
        );
        frame.exit();
    }
}

fn main() {
    let start = Instant::now();
    let host = Host::<()>::new().expect("Host::new");
    let result = host.run(HostConfig::new("egui-host startup"), |cc| {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("STARTUP phase=create ms={ms:.1}");
        Startup {
            start,
            gpu: cc.gpu.clone(),
            done: false,
        }
    });
    if result.is_err() {
        eprintln!("startup: хост завершился с ошибкой");
        std::process::exit(1);
    }
}
