//! Демо egui-toast: стек из трёх уведомлений (инфо, предупреждение с кнопкой
//! действия, ошибка с пояснением) в правом нижнем углу. Кнопки сверху
//! добавляют новые, список справа выбирает тему: встроенную или пак
//! `Theme/` через `egui_theme_kit::widgets::toast_theme`.
//!
//! ```text
//! cargo run --release -p egui-toast --example toast-demo
//! ```
//!
//! Тема на старте: `TOAST_DEMO_PACK=<id пака>` (например `night-rider`).

use egui::Align2;
use egui_toast::{Toast, ToastActionEvent, Toasts};

const OPEN_HEAPS: u64 = 1;

struct App {
    toasts: Toasts,
    /// Выбранный пак; `None` — встроенная тема по `Visuals`.
    pack: Option<&'static egui_theme_kit::ThemePack>,
    status: String,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let pack = std::env::var("TOAST_DEMO_PACK")
            .ok()
            .and_then(|id| egui_theme_kit::by_id(&id));
        let mut app = Self {
            toasts: Toasts::new().anchor(Align2::RIGHT_BOTTOM),
            pack: None,
            status: String::new(),
        };
        app.set_pack(ctx, pack);
        app
    }

    /// Детерминированный стартовый стек: все «липкие», время не идёт.
    fn seed(&mut self) {
        self.toasts.clear();
        self.toasts
            .push(Toast::info("Сеанс отладки запущен").sticky());
        self.toasts.push(
            Toast::warning("Память почти исчерпана")
                .detail("Занято 92 % лимита")
                .action(OPEN_HEAPS, "Открыть в «Кучах»")
                .sticky(),
        );
        self.toasts.push(
            Toast::error("Не удалось сохранить снимок")
                .detail(r"Диск защищён от записи: C:\Snapshots\run-042.bin")
                .sticky(),
        );
    }

    fn set_pack(&mut self, ctx: &egui::Context, pack: Option<&'static egui_theme_kit::ThemePack>) {
        self.pack = pack;
        match pack {
            Some(p) => {
                p.apply(ctx);
                let theme = egui_theme_kit::widgets::toast_theme(&p.palette);
                self.toasts = Toasts::new().anchor(Align2::RIGHT_BOTTOM).theme(&theme);
            }
            None => {
                ctx.set_visuals(egui::Visuals::dark());
                self.toasts = Toasts::new().anchor(Align2::RIGHT_BOTTOM);
            }
        }
        self.seed();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("tb").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Инфо").clicked() {
                    self.toasts.push(Toast::info("Готово"));
                }
                if ui.button("Успех").clicked() {
                    self.toasts.push(Toast::success("Сохранено"));
                }
                if ui.button("Сначала").clicked() {
                    self.seed();
                }
                ui.separator();
                let mut choice = self.pack.map(|p| p.id);
                egui::ComboBox::from_label("Тема")
                    .selected_text(self.pack.map_or("Встроенная", |p| p.name))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut choice, None, "Встроенная");
                        for p in egui_theme_kit::packs() {
                            ui.selectable_value(&mut choice, Some(p.id), p.name);
                        }
                    });
                if choice != self.pack.map(|p| p.id) {
                    let pack = choice.and_then(egui_theme_kit::by_id);
                    self.set_pack(&ctx, pack);
                }
                ui.label(&self.status);
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label("Рабочая область приложения под стеком уведомлений.");
        });
        let events = self.toasts.show(&ctx);
        if let Some(ToastActionEvent { id: OPEN_HEAPS, .. }) = events.action {
            self.status = "действие: открыть «Кучи»".to_owned();
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-toast demo",
        opts,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
