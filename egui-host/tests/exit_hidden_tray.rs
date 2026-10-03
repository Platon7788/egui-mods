//! `exit()` из фоновой работы СКРЫТОГО окна обязан завершить `Host::run`
//! (winit 0.30 на Windows замечает `exit()` только после следующего
//! сообщения; без пробуждения цикл спит вечно). Окно сворачивается из
//! первого `ui`, выход запрашивается из `background`, вызванного по
//! `Waker::wake_after`. Сторожевой поток валит процесс, если хост завис.
//! Запуск: `cargo test -p egui-host --test exit_hidden_tray -- --ignored --test-threads=1`.
//! (Отдельный файл: `Host::new` допускается один раз на процесс.)

use egui_host::{Frame, Host, HostApp, HostConfig, TrayConfig, TrayMode, Waker, WindowCtl};
use std::time::{Duration, Instant};

struct HiddenExit {
    waker: Waker,
    armed: bool,
    backgrounds: u32,
    exit_at: Option<Instant>,
    on_exit_at: Option<Instant>,
}

impl HostApp for HiddenExit {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        ui.label("hide");
        if !self.armed {
            self.armed = true;
            frame.hide_to_tray();
            self.waker.wake_after(Duration::from_millis(300));
        }
    }

    fn background(&mut self, _ctx: &egui::Context, win: &mut WindowCtl) {
        self.backgrounds += 1;
        self.exit_at.get_or_insert_with(Instant::now);
        win.exit();
    }

    fn on_exit(&mut self) {
        self.on_exit_at = Some(Instant::now());
    }
}

#[test]
#[ignore = "открывает окно"]
fn exit_from_background_while_hidden_returns() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(10));
        eprintln!("СТОРОЖ: Host::run завис после exit() из фона скрытого окна");
        std::process::exit(2);
    });
    let host = Host::<()>::new().expect("Host::new");
    let waker = host.waker();
    let app = host
        .run(
            HostConfig::new("egui-host exit-tray")
                .tray(TrayConfig::new(TrayMode::OnHide, "exit-tray")),
            |_| HiddenExit {
                waker,
                armed: false,
                backgrounds: 0,
                exit_at: None,
                on_exit_at: None,
            },
        )
        .unwrap_or_else(|e| panic!("run: {e}"));
    let took = app
        .on_exit_at
        .expect("on_exit вызван")
        .duration_since(app.exit_at.expect("background вызван"));
    assert!(app.backgrounds >= 1, "выход пришёл из background");
    assert!(
        took < Duration::from_secs(3),
        "on_exit через {took:?} после запроса выхода"
    );
}
