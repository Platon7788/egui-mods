//! Демо `egui-tabs`: трапециевидные вкладки, per-tab цвет, градиенты, темы
//! workspace, клавиатура (Ctrl+Tab / Ctrl+PgUp/PgDn / Ctrl+1…9 / Ctrl+W /
//! Ctrl+T), живой drag, кнопки прокрутки, анимации и **превью содержимого**
//! при наведении (Live / Throttled / Snapshot).

use eframe::egui;
use egui_tabs::{
    Badge, ContentCtx, GradientStyle, PreviewConfig, PreviewMode, TabAction, TabControl,
    TabControlConfig, TabItem, TabStatus,
};

/// Что внутри вкладки.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Kind {
    /// Текст.
    Text,
    /// Длинный список в ScrollArea — превью показывает настоящий скролл.
    Scroll,
    /// Анимированный график — видно разницу Live / Throttled / Snapshot.
    Plot,
    /// «Секретная» вкладка: `show_preview() == false`.
    Secret,
}

struct DocTab {
    name: String,
    status: TabStatus,
    badge: Option<Badge>,
    pinned: bool,
    tooltip: String,
    color: Option<egui::Color32>,
    kind: Kind,
    clicks: u32,
}

impl DocTab {
    fn new(name: impl Into<String>, kind: Kind) -> Self {
        Self {
            name: name.into(),
            status: TabStatus::None,
            badge: None,
            pinned: false,
            tooltip: String::new(),
            color: None,
            kind,
            clicks: 0,
        }
    }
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
        (!self.tooltip.is_empty()).then_some(self.tooltip.as_str())
    }
    fn tab_color(&self) -> Option<egui::Color32> {
        self.color
    }
    fn show_preview(&self) -> bool {
        self.kind != Kind::Secret
    }
}

/// Пак темы workspace + фабрика темы `TabTheme` из палитры.
#[derive(Copy, Clone, PartialEq, Eq)]
struct ThemeChoice {
    pack: &'static egui_theme_kit::ThemePack,
}

impl ThemeChoice {
    fn apply(self, ctx: &egui::Context, cfg: &TabControlConfig) -> egui_tabs::TabTheme {
        self.pack.apply(ctx);
        egui_theme_kit::widgets::tab_theme_for(&self.pack.palette, cfg)
    }
}

struct App {
    tabs: TabControl<DocTab>,
    log: Vec<String>,
    counter: u32,
    theme_choice: ThemeChoice,
    theme_pending: bool,
    preview_mode: Option<PreviewMode>,
    preview: PreviewConfig,
}

impl App {
    fn new() -> Self {
        let cfg = TabControlConfig {
            show_add_button: true,
            // Перетаскивание вкладок — opt-in.
            drag_reorder: true,
            // Демо — единственный потребитель клавиатуры, можно глобально.
            keyboard_shortcuts: true,
            ..Default::default()
        };
        let mut tabs: TabControl<DocTab> = TabControl::with_config("main", cfg);
        tabs.add(DocTab {
            pinned: true,
            tooltip: "Прикреплённая вкладка".into(),
            status: TabStatus::Active,
            ..DocTab::new("sample.exe", Kind::Text)
        });
        tabs.add(DocTab {
            status: TabStatus::Warning,
            badge: Some(Badge::count(3, egui::Color32::from_rgb(230, 170, 40))),
            tooltip: "3 предупреждения анализа".into(),
            color: Some(egui::Color32::from_rgb(32, 168, 232)),
            ..DocTab::new("loader.dll", Kind::Scroll)
        });
        tabs.add(DocTab {
            status: TabStatus::Error,
            badge: Some(Badge::label("ERR", egui::Color32::from_rgb(220, 60, 70))),
            color: Some(egui::Color32::from_rgb(232, 32, 128)),
            ..DocTab::new("live_plot", Kind::Plot)
        });
        tabs.add(DocTab {
            status: TabStatus::Dirty,
            tooltip: "Несохранённые изменения".into(),
            color: Some(egui::Color32::from_rgb(210, 30, 60)),
            ..DocTab::new("notes.md", Kind::Text)
        });
        tabs.add(DocTab {
            badge: Some(Badge::styled(
                "PE",
                egui::Color32::from_black_alpha(80),
                egui::Color32::from_rgb(120, 220, 140),
            )),
            color: Some(egui::Color32::from_rgb(40, 120, 90)),
            ..DocTab::new("secret.key", Kind::Secret)
        });
        for i in 0..8 {
            tabs.add(DocTab::new(format!("module_{i:02}.o"), Kind::Text));
        }
        let preview = PreviewConfig::default();
        tabs.config.preview = Some(preview);
        Self {
            tabs,
            log: Vec::new(),
            counter: 100,
            theme_choice: ThemeChoice {
                pack: egui_theme_kit::default_pack(),
            },
            theme_pending: true,
            preview_mode: Some(preview.mode),
            preview,
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Тема:");
            for pack in egui_theme_kit::packs() {
                let ch = ThemeChoice { pack };
                if ui
                    .selectable_label(self.theme_choice == ch, pack.name)
                    .clicked()
                {
                    self.theme_choice = ch;
                    self.tabs.theme = ch.apply(ui.ctx(), &self.tabs.config);
                }
            }
            ui.separator();
            ui.label("Градиент:");
            for (label, g) in [
                ("Flat", GradientStyle::Flat),
                ("Vertical", GradientStyle::Vertical),
                ("Diagonal", GradientStyle::Diagonal),
            ] {
                if ui
                    .selectable_label(self.tabs.config.gradient == g, label)
                    .clicked()
                {
                    self.tabs.config.gradient = g;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Превью:");
            for (label, m) in [
                ("выкл", None),
                ("Live", Some(PreviewMode::Live)),
                ("Throttled", Some(PreviewMode::Throttled)),
                ("Snapshot", Some(PreviewMode::Snapshot)),
            ] {
                if ui.selectable_label(self.preview_mode == m, label).clicked() {
                    self.preview_mode = m;
                }
            }
            ui.add(egui::Slider::new(&mut self.preview.delay_secs, 0.0..=2.0).text("задержка, с"));
            ui.add(egui::Slider::new(&mut self.preview.max_scale, 0.2..=1.0).text("масштаб"));
            ui.checkbox(&mut self.tabs.config.scroll_buttons, "кнопки ‹ ›");
            ui.checkbox(&mut self.tabs.config.animate_close, "анимация закрытия");
        });
        if let Some(m) = self.preview_mode {
            self.preview.mode = m;
        }
        self.tabs.config.preview = self.preview_mode.map(|_| self.preview);
    }
}

/// Содержимое вкладки — один колбэк для тела и превью.
fn content(ui: &mut egui::Ui, item: &mut DocTab, cx: ContentCtx) {
    ui.heading(&item.name);
    match item.kind {
        Kind::Text | Kind::Secret => {
            ui.label("Обычный документ. Наведите курсор на неактивную вкладку.");
            if ui.button(format!("Кликов: {}", item.clicks)).clicked() {
                item.clicks += 1;
            }
        }
        Kind::Scroll => {
            egui::ScrollArea::vertical()
                .id_salt("list")
                .max_height(ui.available_height())
                .show(ui, |ui| {
                    for i in 0..200 {
                        ui.label(format!("{:08X}  строка {i}", 0x0040_1000 + i * 16));
                    }
                });
        }
        Kind::Plot => {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), ui.available_height().min(300.0)),
                egui::Sense::hover(),
            );
            let t = ui.input(|i| i.time) as f32;
            let pts: Vec<egui::Pos2> = (0..=200)
                .map(|i| {
                    let x = i as f32 / 200.0;
                    let y = (x * 12.0 + t * 3.0).sin() * 0.4;
                    egui::pos2(
                        rect.left() + x * rect.width(),
                        rect.center().y + y * rect.height(),
                    )
                })
                .collect();
            ui.painter().add(egui::Shape::line(
                pts,
                egui::Stroke::new(2.0, egui::Color32::from_rgb(88, 156, 240)),
            ));
            // Тело анимируется каждый кадр; превью — по режиму.
            if !cx.preview {
                ui.ctx().request_repaint();
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.theme_pending {
            self.tabs.theme = self.theme_choice.apply(ui.ctx(), &self.tabs.config);
            self.theme_pending = false;
        }
        egui::Panel::bottom("log").show(ui, |ui| {
            ui.label("Журнал событий:");
            for m in self.log.iter().rev().take(6) {
                ui.monospace(m);
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.controls(ui);
            ui.add_space(8.0);
            let resp = self
                .tabs
                .show_with_content(ui, |ui, _id, item, cx| content(ui, item, cx));
            for &action in resp.actions() {
                let msg = match action {
                    TabAction::Activated(id) => format!("activate #{id}"),
                    TabAction::Closed(id) => format!("closed #{id}"),
                    TabAction::CloseRequested(id) => format!("close-requested #{id}"),
                    TabAction::DoubleClicked(id) => format!("dblclick #{id}"),
                    TabAction::Reordered(id) => format!("reorder #{id}"),
                    TabAction::AddRequested => {
                        self.counter += 1;
                        let id = self
                            .tabs
                            .add(DocTab::new(format!("new_{}.txt", self.counter), Kind::Text));
                        self.tabs.set_active(id);
                        "add".into()
                    }
                };
                self.log.push(msg);
            }
            if let Some(id) = resp.context_menu_requested() {
                // Помощники порядка: ПКМ закрывает вкладки правее.
                let n = self.tabs.close_to_right(id).len();
                self.log.push(format!("ПКМ #{id}: закрыто правее — {n}"));
            }
            if self.log.len() > 30 {
                let extra = self.log.len() - 30;
                self.log.drain(..extra);
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 700.0]),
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
