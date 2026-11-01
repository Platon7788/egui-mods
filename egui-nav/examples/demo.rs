//! Демо egui-nav: `Sidebar` слева (или справа) и рабочая область с
//! настройками панели и состоянием. Ширина левой `Panel` каждый кадр берётся
//! из `NavOutput::width` — так панель плавно переходит между режимами.
//!
//! ```text
//! cargo run --release -p egui-nav --example nav-demo
//! ```
//!
//! Переменные окружения (для воспроизводимых скриншотов):
//! `NAV_DEMO_PACK=<id пака>` (например `day-rider`), `NAV_DEMO_MODE=mini|hidden`,
//! `NAV_DEMO_LONG=1` (длинная подпись в первом пункте), `NAV_DEMO_TOOLTIPS=1`.

use egui::{
    Context, FontId, Frame, Key, KeyboardShortcut, Modifiers, Panel, RichText, ScrollArea, Ui,
};
use egui_icons::Icon;
use egui_icons::icons::{
    ICON_ACCOUNT_CIRCLE, ICON_ANALYTICS, ICON_BOOKMARK, ICON_BUG_REPORT, ICON_CODE, ICON_DOWNLOAD,
    ICON_FOLDER, ICON_HOME, ICON_LAYERS, ICON_LOCAL_FIRE_DEPARTMENT, ICON_LOCK, ICON_MEMORY,
    ICON_SETTINGS, ICON_SPEED, ICON_STACKS,
};
use egui_nav::{
    Badge, Glyph, Group, Header, Item, Nav, NavMode, NavState, NavStyle, Side, Sidebar,
};

/// Действие пункта: имя раздела, которое демо показывает справа.
#[derive(Clone, Debug, PartialEq)]
struct Act(&'static str);

/// Ключ вида панели в `NavState`.
const VIEW: &str = "main";

/// Значок: глиф шрифта `egui-icons` размером 16 pt (`Glyph::MAX_SIZE`).
fn glyph(icon: Icon) -> Glyph {
    Glyph::new(icon.codepoint).font(FontId::new(Glyph::MAX_SIZE, Icon::family()))
}

/// Изменяемые части дерева: кнопки демо правят их, дерево строится заново.
struct Model {
    /// «Символы» доступны для выбора.
    symbols_enabled: bool,
    /// У «Обзора» есть бейдж.
    overview_badge: bool,
    /// Перед «Кадрами» вставлен новый пункт.
    inserted: bool,
    /// Длинная подпись у первого пункта.
    long_label: bool,
}

impl Model {
    fn nav(&self) -> Nav<Act> {
        let ctrl = |key| KeyboardShortcut::new(Modifiers::CTRL, key);
        let overview_label = if self.long_label {
            "Обзор сессии отладки: все потоки, кадры, горячие стеки и утечки памяти за прошедшую неделю"
        } else {
            "Обзор"
        };
        let mut overview = Item::new(overview_label, Act("Обзор")).icon(glyph(ICON_HOME));
        if self.overview_badge {
            overview = overview.badge(Badge::count(5));
        }
        let mut analysis = Group::new("Анализ").item(overview);
        if self.inserted {
            analysis = analysis.item(
                Item::new("Новый пункт", Act("Новый пункт"))
                    .icon(glyph(ICON_STACKS))
                    .badge(Badge::dot()),
            );
        }
        let analysis = analysis
            .item(
                Item::new("Кадры", Act("Кадры"))
                    .icon(glyph(ICON_SPEED))
                    .badge(Badge::count(1377)),
            )
            .item(
                Item::new("Горячие стеки", Act("Горячие стеки"))
                    .icon(glyph(ICON_LOCAL_FIRE_DEPARTMENT))
                    .shortcut(ctrl(Key::Num1)),
            )
            .item(
                Item::new("Память", Act("Память"))
                    .icon(glyph(ICON_MEMORY))
                    .badge(Badge::dot())
                    .shortcut(ctrl(Key::Num2)),
            )
            .item(
                Item::new("Утечки", Act("Утечки"))
                    .icon(glyph(ICON_BUG_REPORT))
                    .badge(Badge::count(3).critical()),
            );
        let sources = Group::new("Источники")
            .item(
                Item::new("Файлы", Act("Файлы"))
                    .icon(glyph(ICON_FOLDER))
                    .child(Item::new("Исходники", Act("Исходники")).icon(glyph(ICON_CODE)))
                    .child(Item::new("Дампы", Act("Дампы")))
                    .child(
                        Item::container("Архив")
                            .child(Item::new("Прошлая неделя", Act("Прошлая неделя")))
                            .child(Item::new("Прошлый месяц", Act("Прошлый месяц"))),
                    ),
            )
            .item(
                Item::new("Символы", Act("Символы"))
                    .icon(glyph(ICON_LAYERS))
                    .badge(Badge::count(12).warning())
                    .enabled(self.symbols_enabled),
            )
            .item(Item::new("Закладки", Act("Закладки")).icon(glyph(ICON_BOOKMARK)));
        let data = Group::new("Данные")
            .item(Item::new("Экспорт", Act("Экспорт")).icon(glyph(ICON_DOWNLOAD)))
            .item(
                Item::new("Защищённые сессии", Act("Защищённые сессии"))
                    .icon(glyph(ICON_LOCK))
                    .enabled(false),
            );
        let bottom = Group::new("")
            .item(Item::new("Настройки", Act("Настройки")).icon(glyph(ICON_SETTINGS)))
            .item(Item::new("Аккаунт", Act("Аккаунт")).icon(glyph(ICON_ACCOUNT_CIRCLE)));
        Nav::new()
            .group(analysis)
            .group(sources)
            .group(data)
            .pinned_bottom(bottom)
    }
}

struct App {
    model: Model,
    state: NavState,
    pack: &'static egui_theme_kit::ThemePack,
    style: NavStyle,
    collapsible: bool,
    resizable: bool,
    snap: bool,
    auto_hide: bool,
    tooltips_in_mini: bool,
    shortcuts: bool,
    side: Side,
    last_action: Option<Act>,
    /// Ширина панели, которую `Sidebar` запросил в прошлом кадре.
    panel_width: f32,
}

impl App {
    fn new(ctx: &Context) -> Self {
        egui_icons::install(ctx);
        let pack = egui_theme_kit::by_id_or_default(std::env::var("NAV_DEMO_PACK").ok().as_deref());
        pack.apply(ctx);
        let flag = |name: &str| std::env::var(name).is_ok_and(|v| v == "1");
        let mut state = NavState::default();
        match std::env::var("NAV_DEMO_MODE").as_deref() {
            Ok("mini") => state.set_mode(VIEW, NavMode::Mini),
            Ok("hidden") => state.set_mode(VIEW, NavMode::Hidden),
            _ => {}
        }
        Self {
            model: Model {
                symbols_enabled: true,
                overview_badge: false,
                inserted: false,
                long_label: flag("NAV_DEMO_LONG"),
            },
            state,
            pack,
            style: egui_theme_kit::widgets::nav_theme(&pack.palette),
            collapsible: true,
            resizable: true,
            snap: false,
            auto_hide: false,
            tooltips_in_mini: flag("NAV_DEMO_TOOLTIPS"),
            shortcuts: true,
            side: Side::Left,
            last_action: None,
            panel_width: 224.0,
        }
    }

    fn set_pack(&mut self, ctx: &Context, pack: &'static egui_theme_kit::ThemePack) {
        self.pack = pack;
        pack.apply(ctx);
        self.style = egui_theme_kit::widgets::nav_theme(&pack.palette);
    }

    /// Панель навигации: ширина `Panel` — из `NavOutput::width` прошлого
    /// кадра, рамка без отступов (иначе `Hidden` с `auto_hide` не оставит
    /// зоне места).
    fn sidebar(&mut self, ui: &mut Ui, nav: &Nav<Act>) {
        let width = self.panel_width;
        let panel = match self.side {
            Side::Left => Panel::left("nav_left"),
            Side::Right => Panel::right("nav_right"),
        };
        let sidebar = Sidebar::new(VIEW)
            .style(self.style)
            .header(Header::new("Сессия 14").logo(glyph(ICON_ANALYTICS)))
            .collapsible(self.collapsible)
            .resizable(self.resizable)
            .snap(self.snap.then_some(16.0))
            .auto_hide(self.auto_hide)
            .tooltips_in_mini(self.tooltips_in_mini)
            .shortcuts(self.shortcuts)
            .side(self.side);
        let state = &mut self.state;
        let out = panel
            .resizable(false)
            .exact_size(width)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(self.style.bg))
            .show(ui, |ui| sidebar.show(ui, nav, state))
            .inner;
        self.panel_width = out.width;
        if let Some(action) = out.action {
            self.last_action = Some(action);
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
        ui.label(format!("Режим: {:?}", self.state.mode(VIEW)));
        ui.separator();

        ui.horizontal_wrapped(|ui| {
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
            ui.checkbox(&mut self.collapsible, "collapsible");
            ui.checkbox(&mut self.resizable, "resizable");
            ui.checkbox(&mut self.snap, "snap 16");
            ui.checkbox(&mut self.auto_hide, "auto_hide");
            ui.checkbox(&mut self.tooltips_in_mini, "tooltips_in_mini");
            ui.checkbox(&mut self.shortcuts, "shortcuts");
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
                self.set_pack(&ctx, p);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.model.symbols_enabled, "«Символы» доступны");
            ui.checkbox(&mut self.model.overview_badge, "бейдж у «Обзора»");
            ui.checkbox(&mut self.model.inserted, "вставить пункт перед «Кадрами»");
            ui.checkbox(&mut self.model.long_label, "длинная подпись");
            if ui.button("Сбросить состояние").clicked() {
                self.state = NavState::default();
                self.last_action = None;
            }
        });
        ui.label(
            RichText::new(
                "Идентификаторы пунктов — пути подписей: вставка пункта не сбивает \
                 выбор и раскрытие соседей.",
            )
            .weak(),
        );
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
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let nav = self.model.nav();
        self.sidebar(ui, &nav);
        egui::CentralPanel::default().show(ui, |ui| self.content(ui, &nav));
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
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
