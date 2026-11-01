//! Rail — панель дерева активного раздела: дерево без заголовка группы,
//! раскрытие, метка выбора на рейке, сворачивание панели, две точки Tab,
//! сочетания, ширина для `Panel`, `Hidden`/`auto_hide`, AccessKit, враждебные
//! входы. Стенд и помощники — здесь, тесты — в `tree` и `modes`.

#[path = "../common/mod.rs"]
mod common;
mod modes;
mod tree;

use std::time::Duration;

use common::{
    bounds, button_rect, descends, find_node, focused_label, glyph_center_x, inside, nodes,
    rect_of, roles, selected_tabs, style, tab_rect,
};
use egui::accesskit::Role;
use egui::{Event, Key, KeyboardShortcut, Modifiers, Pos2, Rect};
use egui_nav::{Glyph, Group, Item, Nav, NavId, NavMode, NavOutput, NavState, Rail, Side, Sidebar};
use egui_test_rig::{FrameOutput, Rig, ev};

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Overview,
    Branch,
    Leaf,
    Deep,
    Nested,
    Log,
    Old,
    Reports,
    Settings,
}

/// `Ctrl`, как его отдаёт настоящий бэкенд на Windows/Linux.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

fn sc(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, k)
}

/// Разделы: «Анализ» (Обзор; Ветка › Лист › Глубже; контейнер Папка ›
/// Вложенный), «Сервис» (Журнал; контейнер Архив › Старое), «Отчёты»
/// (только действие раздела); закреплённый низ — «Настройки».
fn sample() -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Анализ")
                .icon(Glyph::new("A"))
                .item(
                    Item::new("Обзор", Act::Overview)
                        .icon(Glyph::new("O"))
                        .shortcut(sc(Key::Num1)),
                )
                .item(
                    Item::new("Ветка", Act::Branch)
                        .icon(Glyph::new("B"))
                        .child(Item::new("Лист", Act::Leaf).child(Item::new("Глубже", Act::Deep))),
                )
                .item(Item::container("Папка").child(Item::new("Вложенный", Act::Nested))),
        )
        .group(
            Group::new("Сервис")
                .icon(Glyph::new("S"))
                .item(Item::new("Журнал", Act::Log).shortcut(sc(Key::L)))
                .item(
                    Item::container("Архив")
                        .child(Item::new("Старое", Act::Old).shortcut(sc(Key::O))),
                ),
        )
        .group(Group::new("Отчёты").action(Act::Reports))
        .pinned_bottom(
            Group::new("").item(Item::new("Настройки", Act::Settings).icon(Glyph::new("G"))),
        )
}

/// Значки рейки: три раздела (у «Отчёты» — первая буква) и закреплённый.
const RAIL_GLYPHS: [&str; 4] = ["A", "S", "О", "G"];

fn id(s: &str) -> NavId {
    NavId::new(s)
}

fn other() -> egui::Id {
    egui::Id::unique("other")
}

fn rail() -> Rail {
    Rail::new("t").style(style())
}

fn collapsible() -> Rail {
    rail().panel_collapsible(true)
}

const SIZE: [f32; 2] = [600.0, 420.0];

struct Stand {
    rig: Rig,
    nav: Nav<Act>,
    state: NavState,
    rail: Rail,
    last: Option<NavOutput<Act>>,
    /// Действия всех кадров по порядку.
    actions: Vec<Act>,
    /// Сколько кадров сообщили `selected_changed`.
    changed: usize,
    /// Сколько кадров сообщили `mode_changed`.
    mode_changes: usize,
}

impl Stand {
    fn new() -> Self {
        Self::with(sample(), SIZE, rail())
    }

    fn with(nav: Nav<Act>, size: [f32; 2], rail: Rail) -> Self {
        // Без синхронизации модификаторов: она шлёт `ModifiersChanged` каждый
        // кадр, а это ввод — egui просит перерисовку.
        let rig = Rig::new(size).warmed_up().with_accesskit();
        let mut s = Self {
            rig,
            nav,
            state: NavState::default(),
            rail,
            last: None,
            actions: Vec::new(),
            changed: 0,
            mode_changes: 0,
        };
        s.settle_anim();
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        let (nav, state, rail) = (&self.nav, &mut self.state, &self.rail);
        let mut out = None;
        let f = self.rig.frame(events, |ui| {
            out = Some(rail.show(ui, nav, state));
            // Посторонний виджет, который может держать фокус (Tab из вида).
            ui.interact(
                Rect::from_min_size(Pos2::new(300.0, 0.0), egui::vec2(10.0, 10.0)),
                other(),
                egui::Sense::click(),
            );
        });
        let out = out.expect("кадр отработал");
        self.actions.extend(out.action.clone());
        self.changed += usize::from(out.selected_changed);
        self.mode_changes += usize::from(out.mode_changed);
        self.last = Some(out);
        f
    }

    /// Кадр с событиями и ещё три пустых: фокус egui отдаёт с запозданием.
    fn settle(&mut self, events: Vec<Event>) -> FrameOutput {
        self.frame(events);
        self.frame(vec![]);
        self.frame(vec![]);
        self.frame(vec![])
    }

    /// Полсекунды пустых кадров: анимация ширины доигрывается.
    fn settle_anim(&mut self) -> FrameOutput {
        let mut out = self.frame(vec![]);
        for _ in 0..40 {
            out = self.frame(vec![]);
        }
        out
    }

    fn set_mode(&mut self, mode: NavMode) -> FrameOutput {
        self.state.set_mode("t", mode);
        self.settle_anim()
    }

    fn click_at(&mut self, p: Pos2) -> FrameOutput {
        self.settle(ev::click(p, Modifiers::NONE));
        self.settle_anim()
    }

    fn click_tab(&mut self, label: &str) -> FrameOutput {
        let out = self.frame(vec![]);
        let p = tab_rect(&out, label).center();
        self.click_at(p)
    }

    fn click_row(&mut self, label: &str) -> FrameOutput {
        let out = self.frame(vec![]);
        let p = row_rect(&out, label).center();
        self.click_at(p)
    }

    fn click_button(&mut self, label: &str) -> FrameOutput {
        let out = self.frame(vec![]);
        let p = button_rect(&out, label).center();
        self.click_at(p)
    }

    fn key(&mut self, key: Key) -> FrameOutput {
        self.settle(ev::key(key, Modifiers::NONE))
    }

    fn last(&self) -> &NavOutput<Act> {
        self.last.as_ref().expect("был кадр")
    }

    /// Задержка перерисовки после доигравшей анимации.
    fn repaint_after_settle(&mut self) -> Duration {
        self.settle_anim().repaint_delay()
    }

    /// Перетаскивание основной кнопкой: нажатие, шаги движения, отпускание.
    fn drag(&mut self, from: Pos2, to: Pos2) -> FrameOutput {
        self.frame(ev::press(from, Modifiers::NONE));
        for i in 1..=4 {
            let p = from + (to - from) * (i as f32 / 4.0);
            self.frame(vec![Event::PointerMoved(p)]);
        }
        self.frame(ev::release(to, Modifiers::NONE));
        self.settle_anim()
    }
}

/// Прямоугольник строки панели (`Role::TreeItem`) по AccessKit.
fn row_rect(out: &FrameOutput, label: &str) -> Rect {
    rect_of(out, Role::TreeItem, label)
}

/// Имена строк панели (`Role::TreeItem`) сверху вниз (порядок узлов
/// AccessKit не позиционный).
fn tree_items(out: &FrameOutput) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = nodes(out)
        .into_iter()
        .filter(|(_, n)| n.role() == Role::TreeItem)
        .map(|(_, n)| {
            let top = bounds(&n).map_or(f32::MAX, |b| b.top());
            (top, n.label().unwrap_or_default().to_owned())
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

/// Есть ли акцентная заливка (метка выбора) внутри `r`.
fn marked(out: &FrameOutput, r: Rect) -> bool {
    out.rects_with_fill(style().accent)
        .iter()
        .any(|m| inside(r, m.rect))
}

/// Ось значков рейки: у `Side::Left` — от левого края вида, у
/// `Side::Right` рейка стоит у правого края.
fn rail_axis(used: Rect, side: Side) -> f32 {
    let w = style().mini_width;
    match side {
        Side::Left => used.left() + w / 2.0,
        Side::Right => used.right() - w / 2.0,
    }
}
