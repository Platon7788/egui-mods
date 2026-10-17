//! Демо `egui-docking`: IDE-подобная раскладка, переключатель докинга,
//! сохранение / восстановление раскладки, светлая / тёмная тема.
//!
//! `cargo run -p egui-docking --example dock-demo --release`

use eframe::egui;
use egui_docking::{
    DockConfig, DockLayout, DockPanel, DockState, DockTheme, DockViewer, DropZone, PanelCtx,
    PanelId, TabMenuAction, dock_area_with,
};
use egui_tabs::{Badge, TabItem, TabStatus};

struct View {
    title: String,
    icon: &'static str,
    clicks: u32,
    text: String,
}

impl View {
    fn new(title: &str, icon: &'static str) -> Self {
        Self {
            title: title.to_owned(),
            icon,
            clicks: 0,
            text: String::new(),
        }
    }
}

impl TabItem for View {
    fn title(&self) -> &str {
        &self.title
    }
    fn icon(&self) -> Option<&str> {
        Some(self.icon)
    }
    fn badge(&self) -> Option<Badge> {
        (self.clicks > 0).then(|| Badge::count(self.clicks, egui::Color32::from_rgb(70, 130, 200)))
    }
    fn status(&self) -> TabStatus {
        if self.text.is_empty() {
            TabStatus::None
        } else {
            TabStatus::Dirty
        }
    }
}

/// Тело панелей и свои пункты контекстного меню вкладки.
struct DemoViewer;

impl DockViewer<View> for DemoViewer {
    fn ui(&mut self, ui: &mut egui::Ui, v: &mut View, ctx: &PanelCtx) {
        egui::Frame::new().inner_margin(8).show(ui, |ui| {
            ui.heading(&v.title);
            ui.label(format!(
                "группа {} · {}{}",
                ctx.group.get(),
                if ctx.floating { "окно" } else { "док" },
                if ctx.focused { " · фокус" } else { "" }
            ));
            if ui.button("Клик").clicked() {
                v.clicks += 1;
            }
            ui.text_edit_singleline(&mut v.text);
        });
    }

    fn context_menu(
        &mut self,
        ui: &mut egui::Ui,
        v: &mut View,
        _ctx: &PanelCtx,
    ) -> Option<TabMenuAction> {
        // Свой пункт: сбросить счётчик и текст панели.
        if ui
            .add_enabled(
                v.clicks > 0 || !v.text.is_empty(),
                egui::Button::new("Сбросить панель"),
            )
            .clicked()
        {
            v.clicks = 0;
            v.text.clear();
            ui.close();
        }
        // Второй: запросить встроенное «Закрыть» (учитывает closable).
        ui.button("Закрыть (через вьюер)")
            .clicked()
            .then_some(TabMenuAction::Close)
    }
}

/// Все панели демо: id → данные.
use egui_icons::icons::{
    ICON_BAR_CHART, ICON_CHAT, ICON_INFO, ICON_LOCAL_FIRE_DEPARTMENT, ICON_MEMORY, ICON_SETTINGS,
    ICON_TIMER,
};

/// Значки вкладок — из `egui-icons` (вкладки ставят шрифт значков сами).
const PANELS: [(&str, &str, &str); 7] = [
    ("timeline", "Timeline", ICON_TIMER.codepoint),
    ("flame", "Flamegraph", ICON_LOCAL_FIRE_DEPARTMENT.codepoint),
    ("stats", "Stats", ICON_BAR_CHART.codepoint),
    ("messages", "Messages", ICON_CHAT.codepoint),
    ("memory", "Memory", ICON_MEMORY.codepoint),
    ("info", "Info", ICON_INFO.codepoint),
    ("params", "Params", ICON_SETTINGS.codepoint),
];

fn make(id: PanelId) -> Option<DockPanel<View>> {
    PANELS
        .iter()
        .find(|(k, ..)| PanelId::named(k) == id)
        .map(|(k, t, i)| {
            let p = DockPanel::new(*k, View::new(t, i));
            // «Info» закреплена: не переносится и не закрывается.
            if *k == "info" {
                p.allow_dock(false).allow_close(false)
            } else {
                p
            }
        })
}

fn initial() -> DockState<View> {
    let p = |k: &str| make(PanelId::named(k)).expect("панель демо");
    let mut dock = DockState::new([p("timeline"), p("flame")]);
    let main = dock.root_group().expect("корень");
    let right = dock
        .split(main, DropZone::Right, 0.3, [p("stats"), p("memory")])
        .expect("сплит");
    dock.split(main, DropZone::Bottom, 0.3, [p("messages")])
        .expect("сплит");
    dock.split(right, DropZone::Bottom, 0.4, [p("info"), p("params")])
        .expect("сплит");
    dock
}

struct App {
    dock: DockState<View>,
    config: DockConfig,
    dark: bool,
    saved: Option<DockLayout>,
    log: Vec<String>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_visuals(if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.config.docking_enabled, "Докинг");
                ui.checkbox(&mut self.config.resizable_splits, "Ресайз сплитов");
                // Опция доступности: Tab на разделитель, стрелки, Home / End.
                ui.checkbox(&mut self.config.keyboard_splitters, "Сплиты с клавиатуры");
                ui.checkbox(&mut self.dark, "Тёмная тема");
                ui.separator();
                if ui.button("Сохранить раскладку").clicked() {
                    self.saved = Some(self.dock.layout());
                }
                if ui
                    .add_enabled(self.saved.is_some(), egui::Button::new("Восстановить"))
                    .clicked()
                    && let Some(l) = &self.saved
                {
                    // Ошибка (версия / бюджет) оставляет док нетронутым.
                    if let Err(e) = self.dock.apply_layout(l) {
                        self.log.push(format!("раскладка отклонена: {e}"));
                    }
                }
                if ui.button("Сброс").clicked() {
                    self.dock = initial();
                }
                ui.separator();
                let missing: Vec<_> = PANELS
                    .iter()
                    .filter(|(k, ..)| !self.dock.contains(PanelId::named(k)))
                    .collect();
                ui.menu_button(format!("Открыть ({})", missing.len()), |ui| {
                    for (k, t, _) in missing {
                        if ui.button(*t).clicked()
                            && let Some(p) = make(PanelId::named(k))
                        {
                            self.dock.push(p);
                        }
                    }
                });
            });
        });
        egui::Panel::bottom("log").show(ui, |ui| {
            let last = self.log.last().map_or("—", String::as_str);
            ui.label(format!("Событие: {last}"));
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let theme = if self.dark {
                    DockTheme::dark()
                } else {
                    DockTheme::light()
                };
                let events = dock_area_with(
                    ui,
                    "demo-dock",
                    &mut self.dock,
                    &self.config,
                    &theme,
                    &mut DemoViewer,
                );
                for e in events.events() {
                    self.log.push(format!("{e:?}"));
                }
            });
    }
}

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "egui-docking demo",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1200.0, 760.0]),
            ..Default::default()
        },
        Box::new(|_| {
            Ok(Box::new(App {
                dock: initial(),
                config: DockConfig {
                    context_menu: true,
                    maximize_on_double_click: true,
                    ..DockConfig::default()
                },
                dark: true,
                saved: None,
                log: Vec::new(),
            }))
        }),
    )
}
