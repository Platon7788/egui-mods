//! Нативная вставка. Отдельный процесс: Host создаёт event loop один раз.
//! Запуск: `cargo test -p egui-host --test clipboard -- --ignored`.
use egui_host::{Frame, Host, HostApp, HostConfig};
use std::time::{Duration, Instant};

struct ClipboardProbe {
    expected: String,
    text: String,
    requested: bool,
    received: bool,
    start: Instant,
}

impl HostApp for ClipboardProbe {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let response = ui.add(egui::TextEdit::multiline(&mut self.text));
        if !self.requested {
            self.requested = true;
            response.request_focus();
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            // Только страховка от зависания теста; содержимое буфера не меняем.
            ui.ctx().request_repaint_after(Duration::from_secs(3));
        } else if self.text == self.expected {
            self.received = true;
            frame.exit();
        } else if self.start.elapsed() >= Duration::from_secs(3) {
            frame.exit();
        }
    }
}

#[test]
#[ignore = "настоящее окно; в системном буфере должен быть непустой текст, буфер не изменяется"]
fn request_paste_reaches_native_text_editor() {
    let host = Host::<()>::new().expect("Host::new");
    let app = host
        .run(HostConfig::new("egui-host clipboard check"), |cc| {
            let window = cc.native_window();
            let mut state = egui_winit::State::new(
                cc.egui_ctx.clone(),
                egui::ViewportId::ROOT,
                &window,
                None,
                None,
                None,
            );
            let expected = state
                .clipboard_text()
                .filter(|text| !text.is_empty())
                .expect("для теста необходим непустой текст системного буфера")
                .replace("\r\n", "\n");
            ClipboardProbe {
                expected,
                text: String::new(),
                requested: false,
                received: false,
                start: Instant::now(),
            }
        })
        .unwrap_or_else(|_| panic!("ошибка нативного хоста"));
    // Содержимое буфера (в том числе при ошибке) в журнал не выводим.
    assert!(
        app.received,
        "RequestPaste не дошёл из системного буфера до TextEdit"
    );
}
