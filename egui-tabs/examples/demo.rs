//! Демо `egui-tabs`: drag-reorder, overflow, badges, статусы, подтверждение
//! закрытия. Клик — активирует; двойной клик — событие; ПКМ — контекст.

use eframe::egui;
use egui_tabs::{Badge, TabAction, TabControl, TabControlConfig, TabItem, TabStatus};

struct DocTab {
    name: String,
    status: TabStatus,
    badge: Option<Badge>,
    pinned: bool,
    tooltip: String,
}

impl TabItem for DocTab {
    fn title(&self) -> &str {
        &self.name
    }
    fn status(&self) -> TabStatus {
        self.status
    }
    fn badge(&self) -> Option<Badge> {
        self.badge.clone()
    }
    fn is_pinned(&self) -> bool {
        self.pinned
    }
    fn tooltip(&self) -> Option<&str> {
        Some(&self.tooltip)
    }
}

struct App {
    tabs: TabControl<DocTab>,
    log: Vec<String>,
    counter: u32,
}

impl App {
    fn new() -> Self {
        let mut cfg = TabControlConfig::default();
        cfg.confirm_close = true;
        cfg.show_add_button = true;
        let mut tabs: TabControl<DocTab> = TabControl::with_config("main", cfg);
        tabs.add(DocTab {
            name: "sample.exe".into(),
            status: TabStatus::Active,
            badge: None,
            pinned: true,
            tooltip: "Прикреплённая вкладка".into(),
        });
        tabs.add(DocTab {
            name: "loader.dll".into(),
            status: TabStatus::Warning,
            badge: Some(Badge::count(3, [230, 170, 40])),
            pinned: false,
            tooltip: "3 предупреждения анализа".into(),
        });
        tabs.add(DocTab {
            name: "crashing_binary.exe".into(),
            status: TabStatus::Error,
            badge: Some(Badge::label("ERR", [220, 60, 70])),
            pinned: false,
            tooltip: "Ошибка при загрузке PE-заголовка".into(),
        });
        tabs.add(DocTab {
            name: "notes.md".into(),
            status: TabStatus::Dirty,
            badge: None,
            pinned: false,
            tooltip: "Несохранённые изменения".into(),
        });
        for i in 0..12 {
            tabs.add(DocTab {
                name: format!("module_{i:02}.o"),
                status: if i % 3 == 0 {
                    TabStatus::Active
                } else {
                    TabStatus::Inactive
                },
                badge: None,
                pinned: false,
                tooltip: format!("module_{i:02}.o (обычный документ)"),
            });
        }
        Self {
            tabs,
            log: Vec::new(),
            counter: 100,
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(action) = self.tabs.render(ui) {
                let msg = match action {
                    TabAction::Activated(id) => format!("activate #{id}"),
                    TabAction::Closed(id) => format!("closed #{id}"),
                    TabAction::DoubleClicked(id) => format!("dblclick #{id}"),
                    TabAction::Reordered(id) => format!("reorder #{id}"),
                    TabAction::AddRequested => {
                        self.counter += 1;
                        self.tabs.add(DocTab {
                            name: format!("new_{}.txt", self.counter),
                            status: TabStatus::Active,
                            badge: None,
                            pinned: false,
                            tooltip: "Новый документ".into(),
                        });
                        "add".into()
                    }
                };
                self.log.push(msg);
                if self.log.len() > 30 {
                    self.log.remove(0);
                }
            }
            ui.add_space(4.0);
            if let Some(active) = self.tabs.active() {
                if let Some(item) = self.tabs.get(active) {
                    ui.heading(format!("Активна: {}", item.title()));
                    ui.label(item.tooltip.clone());
                }
            }
            ui.add_space(8.0);
            ui.label("Журнал событий:");
            for m in self.log.iter().rev().take(10) {
                ui.monospace(m);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([980.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-tabs demo",
        opts,
        Box::new(|cc| {
            install_system_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

/// Загрузить Segoe UI / Consolas, чтобы вкладки не рендерились в штатном
/// Ubuntu-Light — на скриншотах это очень заметно.
fn install_system_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    let proportional: &[(&str, &str)] = &[
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
        ("tahoma", "C:/Windows/Fonts/tahoma.ttf"),
    ];
    let monospace: &[(&str, &str)] = &[
        ("consolas", "C:/Windows/Fonts/consola.ttf"),
        ("cascadia", "C:/Windows/Fonts/CascadiaCode.ttf"),
    ];
    if let Some((name, data)) = load_first(proportional) {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(data)));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }
    if let Some((name, data)) = load_first(monospace) {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(data)));
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }
    ctx.set_fonts(fonts);
}

fn load_first(candidates: &[(&str, &str)]) -> Option<(String, Vec<u8>)> {
    for &(name, path) in candidates {
        if let Ok(data) = std::fs::read(path) {
            return Some((name.to_owned(), data));
        }
    }
    None
}
