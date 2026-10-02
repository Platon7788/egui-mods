//! `exit()` из первого кадра: больше ни одного кадра и окно не показывается.
//! Запуск: `cargo test -p egui-host --test exit_first -- --ignored`.
//! (Отдельный файл: `Host::new` допускается один раз на процесс.)

use egui_host::{Frame, Host, HostApp, HostConfig};

#[derive(Debug)]
struct ExitFirst {
    ui_calls: u32,
}

impl HostApp for ExitFirst {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.ui_calls += 1;
        ui.label("exit");
        frame.exit();
    }
}

#[test]
#[ignore = "открывает окно"]
fn exit_from_first_ui_draws_one_frame() {
    let host = Host::<()>::new().expect("Host::new");
    let app = host
        .run(HostConfig::new("egui-host exit-first"), |_| ExitFirst {
            ui_calls: 0,
        })
        .unwrap_or_else(|e| panic!("run: {e}"));
    assert_eq!(app.ui_calls, 1, "после exit() кадров быть не должно");
}
