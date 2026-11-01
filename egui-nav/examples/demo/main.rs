//! Демо egui-nav: `Sidebar` или `Rail` (слева/справа) и рабочая область с
//! настройками вида и состоянием. Оба вида показывают один и тот же `Nav` и
//! один `NavState`: при смене вида выбор и раскрытие пунктов сохраняются.
//! Ширина `Panel` каждый кадр берётся из `NavOutput::width` — так панель
//! плавно переходит между режимами. Перестановки приходят в
//! `NavOutput::reorder`, порядок хранит приложение (`model::Model::apply`).
//!
//! ```text
//! cargo run --release -p egui-nav --example nav-demo
//! ```
//!
//! Переменные окружения (для воспроизводимых скриншотов):
//! `NAV_DEMO_PACK=<id пака>` (например `day-rider`), `NAV_DEMO_VIEW=rail|switcher`,
//! `NAV_DEMO_MODE=mini|hidden`, `NAV_DEMO_SIDE=right`, `NAV_DEMO_REORDER=1`,
//! `NAV_DEMO_LONG=1` (длинная подпись в первом пункте), `NAV_DEMO_TOOLTIPS=1`,
//! `NAV_DEMO_COLLAPSIBLE=1` (кнопка сворачивания панели у `Rail`).

mod app;
mod model;

use egui::Ui;

impl eframe::App for app::App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1000.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-nav demo",
        opts,
        Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx)))),
    )
}
