//! Перетаскивание порядка (opt-in) в `Sidebar` и `Rail`: выключено по
//! умолчанию и ничего не меняет; жест (порог, Esc, отпускание), цели и
//! позиции, отметка места вставки, простой после сброса. Стенд — здесь,
//! тесты — в `sidebar` и `rail`.

#[path = "../common/mod.rs"]
mod common;
mod rail;
mod sidebar;

use std::time::Duration;

use common::style;
use egui::accesskit::Role;
use egui::{Color32, CursorIcon, Event, Key, Modifiers, Pos2, Rect, Shape, pos2};
use egui_nav::{DropPosition, Nav, NavId, NavOutput, NavState, Rail, Reorder, Sidebar};
use egui_test_rig::{FrameOutput, Rig, ev};

#[derive(Clone, Debug, PartialEq)]
enum Act {
    A,
    B,
    C,
    Leaf,
    E,
    Off,
    No,
    Settings,
    Many(u8),
}

fn id(s: &str) -> NavId {
    NavId::new(s)
}

fn reorder(moved: &str, target: &str, position: DropPosition) -> Reorder {
    Reorder {
        moved: id(moved),
        target: id(target),
        position,
    }
}

/// Вид под тестом.
enum View {
    Sidebar(Sidebar),
    Rail(Rail),
}

impl View {
    fn show(&self, ui: &mut egui::Ui, nav: &Nav<Act>, state: &mut NavState) -> NavOutput<Act> {
        match self {
            Self::Sidebar(s) => s.show(ui, nav, state),
            Self::Rail(r) => r.show(ui, nav, state),
        }
    }
}

struct Stand {
    rig: Rig,
    nav: Nav<Act>,
    state: NavState,
    view: View,
    last: Option<NavOutput<Act>>,
    /// Перестановки всех кадров по порядку.
    reorders: Vec<Reorder>,
    /// Действия всех кадров по порядку.
    actions: Vec<Act>,
    /// Сколько кадров сообщили `selected_changed`.
    changed: usize,
}

impl Stand {
    fn new(nav: Nav<Act>, size: [f32; 2], view: View) -> Self {
        // Без синхронизации модификаторов: она шлёт ввод каждый кадр.
        // Затишье меряется за пару кадров: стоковая подсветка `ScrollArea` egui 0.38
        // (`delayed_highlight`) — мгновенно, её затухание проверяет `stock_scroll_hover_fade_settles`.
        let rig = Rig::new(size)
            .warmed_up()
            .with_accesskit()
            .instant_animations();
        let mut s = Self {
            rig,
            nav,
            state: NavState::default(),
            view,
            last: None,
            reorders: Vec::new(),
            actions: Vec::new(),
            changed: 0,
        };
        for _ in 0..30 {
            s.frame(vec![]);
        }
        s
    }

    fn sidebar(nav: Nav<Act>, sidebar: Sidebar) -> Self {
        Self::new(nav, [320.0, 520.0], View::Sidebar(sidebar.style(style())))
    }

    fn rail(nav: Nav<Act>, rail: Rail) -> Self {
        Self::new(nav, [600.0, 420.0], View::Rail(rail.style(style())))
    }

    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        let (nav, state, view) = (&self.nav, &mut self.state, &self.view);
        let mut out = None;
        let f = self.rig.frame(events, |ui| {
            out = Some(view.show(ui, nav, state));
        });
        let out = out.expect("кадр отработал");
        self.reorders.extend(out.reorder.clone());
        self.actions.extend(out.action.clone());
        self.changed += usize::from(out.selected_changed);
        self.last = Some(out);
        f
    }

    /// Два пустых кадра; вывод второго. egui сам просит один кадр после
    /// любого ввода — простой виден только во втором.
    fn quiet(&mut self) -> FrameOutput {
        let _ = self.frame(vec![]);
        self.frame(vec![])
    }

    fn last(&self) -> &NavOutput<Act> {
        self.last.as_ref().expect("был кадр")
    }

    /// Нажать в `from` и довести указатель до `to` за три кадра движения
    /// (кнопка остаётся зажатой). Вывод последнего кадра.
    fn hold(&mut self, from: Pos2, to: Pos2) -> FrameOutput {
        let _ = self.frame(ev::press(from, Modifiers::NONE));
        let mut out = None;
        for t in [0.34_f32, 0.67, 1.0] {
            out = Some(self.frame(vec![Event::PointerMoved(from + (to - from) * t)]));
        }
        out.expect("кадры движения")
    }

    /// Перетащить из `from` в `to` и отпустить. Вывод кадра отпускания.
    fn drag(&mut self, from: Pos2, to: Pos2) -> FrameOutput {
        let _ = self.hold(from, to);
        self.frame(ev::release(to, Modifiers::NONE))
    }

    /// Полный жест перетаскивания строки `from` на долю `f` высоты строки
    /// `to` (по AccessKit текущего кадра); вывод кадра отпускания.
    fn drag_rows(
        &mut self,
        role: Role,
        from: &str,
        to_role: Role,
        to: &str,
        f: f32,
    ) -> FrameOutput {
        let out = self.frame(vec![]);
        let (a, b) = (rect(&out, role, from), rect(&out, to_role, to));
        self.drag(a.center(), at(b, f))
    }
}

/// Прямоугольник строки (`TreeItem` — строки дерева, `Tab` — разделы
/// рейки) по AccessKit.
fn rect(out: &FrameOutput, role: Role, label: &str) -> Rect {
    common::rect_of(out, role, label)
}

/// Точка в строке `r` на доле `f` её высоты.
fn at(r: Rect, f: f32) -> Pos2 {
    pos2(r.center().x, r.top() + r.height() * f)
}

/// Отрезки, нарисованные цветом `color` (линии отметки).
fn lines(out: &FrameOutput, color: Color32) -> Vec<(Pos2, Pos2, f32)> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, stroke } if stroke.color == color => {
                Some((points[0], points[1], stroke.width))
            }
            _ => None,
        })
        .collect()
}

/// Обводки прямоугольников цветом `color` (рамка `Into`, фокус).
fn outlines(out: &FrameOutput, color: Color32) -> Vec<egui::epaint::RectShape> {
    out.rects()
        .into_iter()
        .filter(|r| r.stroke.color == color && r.stroke.width > 0.0)
        .collect()
}

fn no_payload(s: &Stand) -> bool {
    !egui::DragAndDrop::has_any_payload(s.rig.ctx())
}

fn esc() -> Vec<Event> {
    ev::key(Key::Escape, Modifiers::NONE)
}

fn is_idle(out: &FrameOutput) -> bool {
    out.repaint_delay() == Duration::MAX
}

fn grabbing(out: &FrameOutput) -> bool {
    out.cursor_icon() == CursorIcon::Grabbing
}
