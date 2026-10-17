//! Демо `filter_bar`: поле фильтра в строке тулбара с виджетом после него,
//! со счётом «N из M», пустое и на узких ширинах (счёт прячется первым,
//! затем сжимается поле ввода).
//!
//! ```text
//! cargo run --release -p egui-mods-core --example filter-bar-demo
//! ```

use egui_mods_core::filter_bar::{FilterBarOptions, FilterCount, filter_bar};

struct App {
    /// Тексты полей: тулбар, пустое, скрытые строки, узкие ширины.
    toolbar: String,
    empty: String,
    always: String,
    hidden: String,
    tall: String,
    narrow: Vec<(f32, String)>,
}

impl App {
    fn new() -> Self {
        Self {
            toolbar: "alloc".into(),
            empty: String::new(),
            always: String::new(),
            hidden: String::new(),
            tall: "alloc".into(),
            narrow: [260.0, 160.0, 110.0, 80.0, 56.0]
                .into_iter()
                .map(|w| (w, "alloc".to_owned()))
                .collect(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label("Тулбар: поле фильтра и виджет после него");
            ui.horizontal(|ui| {
                ui.label("Кучи:");
                let o = FilterBarOptions {
                    width: Some(280.0),
                    ..FilterBarOptions::new("Фильтр…", 3, 120)
                };
                filter_bar(ui, &mut self.toolbar, o);
                let _ = ui.button("Применить");
            });
            ui.add_space(12.0);
            ui.label("Пустое поле, все строки видны (счёта нет)");
            ui.horizontal(|ui| {
                let o = FilterBarOptions {
                    width: Some(280.0),
                    ..FilterBarOptions::new("Фильтр…", 120, 120)
                };
                filter_bar(ui, &mut self.empty, o);
                let _ = ui.button("Применить");
            });
            ui.add_space(12.0);
            ui.label("FilterCount::Always: счёт виден и при пустом фильтре");
            ui.horizontal(|ui| {
                let o = FilterBarOptions {
                    width: Some(280.0),
                    count: FilterCount::Always,
                    id_salt: Some(egui::Id::unique("always")),
                    ..FilterBarOptions::new("Фильтр…", 120, 120)
                };
                filter_bar(ui, &mut self.always, o);
            });
            ui.add_space(12.0);
            ui.label("Пустое поле, часть строк скрыта извне (счёт без крестика)");
            ui.horizontal(|ui| {
                let o = FilterBarOptions {
                    width: Some(280.0),
                    ..FilterBarOptions::new("Фильтр…", 40, 120)
                };
                filter_bar(ui, &mut self.hidden, o);
                let _ = ui.button("Применить");
            });
            ui.add_space(12.0);
            ui.label("Высокое поле (interact_size.y = 22, как у E-NxT): текст по центру");
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 22.0;
                let o = FilterBarOptions {
                    width: Some(280.0),
                    id_salt: Some(egui::Id::unique("tall")),
                    ..FilterBarOptions::new("Фильтр…", 3, 120)
                };
                filter_bar(ui, &mut self.tall, o);
                let _ = ui.button("Применить");
            });
            ui.add_space(12.0);
            ui.label("Узкие ширины: 260 / 160 / 110 / 80 / 56 px");
            for (i, (w, text)) in self.narrow.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let o = FilterBarOptions {
                        width: Some(*w),
                        id_salt: Some(egui::Id::unique(("narrow", i))),
                        ..FilterBarOptions::new("Фильтр…", 3, 120)
                    };
                    filter_bar(ui, text, o);
                    let _ = ui.button("OK");
                });
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([520.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "filter_bar demo",
        opts,
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}
