//! Паника в `create` — `HostError::Panicked { app: None }`, не `Boot`.
//! Запуск: `cargo test -p egui-host --test create_panic -- --ignored`.
//! (Отдельный файл: `Host::new` допускается один раз на процесс; окно при этом
//! так и не показывается.)

use egui_host::{Frame, Host, HostApp, HostConfig, HostError};

struct Never;

impl HostApp for Never {
    type Msg = ();

    fn ui(&mut self, _ui: &mut egui::Ui, _frame: &mut Frame) {}
}

#[test]
#[ignore = "создаёт (скрытое) окно"]
fn create_panic_is_panicked_with_no_app() {
    let host = Host::<()>::new().expect("Host::new");
    let r = host.run(HostConfig::new("egui-host create-panic"), |_| -> Never {
        panic!("create-boom")
    });
    match r {
        Err(HostError::Panicked { message, app }) => {
            assert!(message.contains("create-boom"), "{message}");
            assert!(app.is_none());
        }
        Err(e) => panic!("ожидалась Panicked, получено: {e}"),
        Ok(_) => panic!("ожидалась ошибка"),
    }
}
