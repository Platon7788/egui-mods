//! Приложение демо: выбор вида, панель, рабочая область с переключателями.

use egui::{Context, Frame, Panel, RichText, ScrollArea, Ui};
use egui_icons::icons::ICON_ANALYTICS;
use egui_nav::{
    Header, Nav, NavMode, NavOutput, NavState, NavStyle, Rail, Side, Sidebar, Switcher,
};

use crate::model::{Act, Model, default_sections, glyph};

/// Ключ вида в `NavState`: общий у `Sidebar`, `Rail` и `Switcher` (режим и ширина панели
/// остаются при смене вида).
const VIEW: &str = "main";
/// Шаг привязки ширины, pt.
const SNAP_STEP: f32 = 16.0;
/// Ширина панели до первого кадра, pt.
const START_WIDTH: f32 = 224.0;
/// Ширина панели с `Switcher`, pt (он занимает всю ширину `Ui`).
const SWITCHER_WIDTH: f32 = 320.0;

/// Какой вид показан.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Sidebar,
    Rail,
    Switcher,
}

pub struct App {
    model: Model,
    state: NavState,
    pack: &'static egui_theme_kit::ThemePack,
    style: NavStyle,
    view: View,
    // Общие у обоих видов.
    reorder: bool,
    resizable: bool,
    snap: bool,
    auto_hide: bool,
    shortcuts: bool,
    side: Side,
    // Только `Sidebar`.
    collapsible: bool,
    tooltips_in_mini: bool,
    // Только `Rail`.
    panel: bool,
    panel_collapsible: bool,
    tooltips: bool,
    // Только `Switcher`.
    hint_bar: bool,
    recent: bool,
    last_action: Option<Act>,
    last_reorder: Option<String>,
    /// Ширина, которую вид запросил в прошлом кадре.
    panel_width: f32,
}

impl App {
    pub fn new(ctx: &Context) -> Self {
        egui_icons::install(ctx);
        let pack = egui_theme_kit::by_id_or_default(std::env::var("NAV_DEMO_PACK").ok().as_deref());
        pack.apply(ctx);
        let env = |name: &str| std::env::var(name).ok();
        let flag = |name: &str| env(name).is_some_and(|v| v == "1");
        let mut state = NavState::default();
        match env("NAV_DEMO_MODE").as_deref() {
            Some("mini") => state.set_mode(VIEW, NavMode::Mini),
            Some("hidden") => state.set_mode(VIEW, NavMode::Hidden),
            _ => {}
        }
        Self {
            model: Model::new(flag("NAV_DEMO_LONG")),
            state,
            pack,
            style: egui_theme_kit::widgets::nav_theme(&pack.palette),
            view: match env("NAV_DEMO_VIEW").as_deref() {
                Some("rail") => View::Rail,
                Some("switcher") => View::Switcher,
                _ => View::Sidebar,
            },
            reorder: flag("NAV_DEMO_REORDER"),
            resizable: true,
            snap: false,
            auto_hide: false,
            shortcuts: true,
            side: if env("NAV_DEMO_SIDE").as_deref() == Some("right") {
                Side::Right
            } else {
                Side::Left
            },
            collapsible: true,
            tooltips_in_mini: flag("NAV_DEMO_TOOLTIPS"),
            panel: true,
            panel_collapsible: flag("NAV_DEMO_COLLAPSIBLE"),
            tooltips: flag("NAV_DEMO_TOOLTIPS"),
            hint_bar: true,
            recent: true,
            last_action: None,
            last_reorder: None,
            panel_width: START_WIDTH,
        }
    }

    fn set_pack(&mut self, ctx: &Context, pack: &'static egui_theme_kit::ThemePack) {
        self.pack = pack;
        pack.apply(ctx);
        let opacity = self.style.bg_opacity;
        self.style = egui_theme_kit::widgets::nav_theme(&pack.palette);
        self.style.bg_opacity = opacity;
    }

    /// Один кадр: панель вида и рабочая область.
    pub fn frame(&mut self, ui: &mut Ui) {
        let nav = self.model.nav();
        self.nav_panel(ui, &nav);
        egui::CentralPanel::default().show(ui, |ui| self.content(ui, &nav));
    }

    /// Панель навигации: ширина `Panel` — из `NavOutput::width` прошлого
    /// кадра, рамка без отступов (иначе `Hidden` с `auto_hide` не оставит
    /// зоне места).
    fn nav_panel(&mut self, ui: &mut Ui, nav: &Nav<Act>) {
        let panel = match self.side {
            Side::Left => Panel::left("nav_left"),
            Side::Right => Panel::right("nav_right"),
        }
        .resizable(false)
        .exact_size(match self.view {
            View::Switcher => SWITCHER_WIDTH,
            _ => self.panel_width,
        })
        .show_separator_line(false)
        .frame(Frame::NONE.fill(self.style.bg.gamma_multiply(self.style.bg_opacity)));
        let out = match self.view {
            View::Sidebar => {
                let view = self.sidebar();
                let state = &mut self.state;
                panel.show(ui, |ui| view.show(ui, nav, state)).inner
            }
            View::Rail => {
                let view = self.rail();
                let state = &mut self.state;
                panel.show(ui, |ui| view.show(ui, nav, state)).inner
            }
            View::Switcher => {
                let view = self.switcher();
                let state = &mut self.state;
                panel.show(ui, |ui| view.show(ui, nav, state)).inner
            }
        };
        self.accept(out);
    }

    fn sidebar(&self) -> Sidebar {
        Sidebar::new(VIEW)
            .style(self.style)
            .header(Header::new("Сессия 14").logo(glyph(ICON_ANALYTICS)))
            .collapsible(self.collapsible)
            .resizable(self.resizable)
            .snap(self.snap.then_some(SNAP_STEP))
            .auto_hide(self.auto_hide)
            .tooltips_in_mini(self.tooltips_in_mini)
            .shortcuts(self.shortcuts)
            .reorder(self.reorder)
            .side(self.side)
    }

    fn rail(&self) -> Rail {
        Rail::new(VIEW)
            .style(self.style)
            .panel(self.panel)
            .panel_collapsible(self.panel_collapsible)
            .resizable(self.resizable)
            .snap(self.snap.then_some(SNAP_STEP))
            .auto_hide(self.auto_hide)
            .tooltips(self.tooltips)
            .shortcuts(self.shortcuts)
            .reorder(self.reorder)
            .side(self.side)
    }

    fn switcher(&self) -> Switcher {
        Switcher::new(VIEW)
            .style(self.style)
            .shortcuts(self.shortcuts)
            .hint_bar(self.hint_bar)
            .recent_limit(if self.recent { 5 } else { 0 })
    }

    /// Результат кадра: ширина обратно в `Panel` (кроме `Switcher`: его
    /// ширина — ширина самой панели, ширину `Sidebar`/`Rail` он не
    /// трогает), действие и перестановка.
    fn accept(&mut self, out: NavOutput<Act>) {
        if self.view != View::Switcher {
            self.panel_width = out.width;
        }
        if let Some(action) = out.action {
            self.last_action = Some(action);
        }
        if let Some(r) = out.reorder {
            self.last_reorder = Some(format!("{} -> {:?} {}", r.moved, r.position, r.target));
            // Порядок меняет приложение: `Nav` крейт сам не трогает.
            self.model.apply(&r);
        }
    }

    fn content(&mut self, ui: &mut Ui, nav: &Nav<Act>) {
        let ctx = ui.ctx().clone();
        let selected = self.state.selected().cloned();
        let label = selected
            .as_ref()
            .and_then(|id| {
                nav.flatten()
                    .into_iter()
                    .find(|f| &f.id == id)
                    .map(|f| f.path[1..].join(" / "))
            })
            .unwrap_or_else(|| "ничего не выбрано".to_owned());
        ui.heading(label);
        ui.label(format!("Действие: {:?}", self.last_action));
        ui.label(format!(
            "Режим: {:?}   раздел Rail: {:?}",
            self.state.mode(VIEW),
            self.state.section(VIEW).map(|id| id.as_str())
        ));
        let recent: Vec<&str> = self.state.recent().iter().map(|id| id.as_str()).collect();
        ui.label(format!("Недавние (NavState::recent): {recent:?}"));
        ui.label(format!(
            "Последняя перестановка: {}",
            self.last_reorder.as_deref().unwrap_or("—")
        ));
        ui.separator();
        self.view_controls(ui, &ctx);
        ui.separator();
        ui.label("Состояние (NavState, serde):");
        ScrollArea::vertical().show(ui, |ui| match serde_json::to_string_pretty(&self.state) {
            Ok(json) => {
                ui.monospace(json);
            }
            Err(e) => {
                ui.label(format!("ошибка: {e}"));
            }
        });
    }

    /// Переключатели вида и свойств.
    fn view_controls(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Вид:");
            ui.radio_value(&mut self.view, View::Sidebar, "Sidebar");
            ui.radio_value(&mut self.view, View::Rail, "Rail");
            ui.radio_value(&mut self.view, View::Switcher, "Switcher (Ctrl+K)");
            ui.separator();
            ui.label("Режим:");
            for (mode, name) in [
                (NavMode::Expanded, "Развёрнут"),
                (NavMode::Mini, "Рейка"),
                (NavMode::Hidden, "Скрыт"),
            ] {
                let mut current = self.state.mode(VIEW);
                if ui.radio_value(&mut current, mode, name).clicked() {
                    self.state.set_mode(VIEW, mode);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.reorder, "reorder (перетаскивание)");
            ui.checkbox(&mut self.resizable, "resizable");
            ui.checkbox(&mut self.snap, "snap 16");
            ui.checkbox(&mut self.auto_hide, "auto_hide");
            ui.checkbox(&mut self.shortcuts, "shortcuts");
            ui.add(egui::Slider::new(&mut self.style.bg_opacity, 0.3..=1.0).text("bg_opacity"));
        });
        ui.horizontal_wrapped(|ui| match self.view {
            View::Sidebar => {
                ui.checkbox(&mut self.collapsible, "collapsible");
                ui.checkbox(&mut self.tooltips_in_mini, "tooltips_in_mini");
            }
            View::Rail => {
                ui.checkbox(&mut self.panel, "panel");
                ui.checkbox(&mut self.panel_collapsible, "panel_collapsible");
                ui.checkbox(&mut self.tooltips, "tooltips");
            }
            View::Switcher => {
                ui.checkbox(&mut self.hint_bar, "hint_bar");
                ui.checkbox(&mut self.recent, "недавние (recent_limit 5)");
                if ui.button("Очистить недавние").clicked() {
                    self.state.clear_recent();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Сторона:");
            ui.radio_value(&mut self.side, Side::Left, "слева");
            ui.radio_value(&mut self.side, Side::Right, "справа");
            ui.separator();
            let mut choice = self.pack.id;
            egui::ComboBox::from_label("Тема")
                .selected_text(self.pack.name)
                .show_ui(ui, |ui| {
                    for p in egui_theme_kit::packs() {
                        ui.selectable_value(&mut choice, p.id, p.name);
                    }
                });
            if choice != self.pack.id
                && let Some(p) = egui_theme_kit::by_id(choice)
            {
                self.set_pack(ctx, p);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.model.symbols_enabled, "«Символы» доступны");
            ui.checkbox(&mut self.model.overview_badge, "бейдж у «Обзора»");
            ui.checkbox(&mut self.model.long_label, "длинная подпись");
            let mut inserted = self.model.inserted();
            if ui
                .checkbox(&mut inserted, "вставить пункт перед «Кадрами»")
                .changed()
            {
                self.model.set_inserted(inserted);
            }
            if ui.button("Сбросить состояние").clicked() {
                self.state = NavState::default();
                self.last_action = None;
                self.last_reorder = None;
            }
            if ui.button("Сбросить порядок").clicked() {
                // Только порядок: переключатели (доступность, бейдж, длинная
                // подпись, вставленный пункт) остаются как есть.
                let inserted = self.model.inserted();
                self.model.sections = default_sections();
                self.model.set_inserted(inserted);
            }
        });
        ui.label(
            RichText::new(
                "Id пунктов явные: выбор и раскрытие переживают и вставку, и перестановку, и \
                 смену вида. Перетаскиваются «Кадры», «Горячие стеки», «Память», «Утечки», \
                 файлы и разделы «Анализ»/«Источники»; «Обзор», «Закладки» и раздел «Данные» \
                 закреплены; внутрь принимают пункты с детьми — «Файлы» и контейнер «Архив».",
            )
            .weak(),
        );
    }
}
