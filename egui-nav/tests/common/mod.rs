//! Общие помощники тестов видов `egui-nav` (`tests/sidebar.rs`,
//! `tests/rail.rs`): стиль с различимыми цветами и разбор кадра — узлы
//! AccessKit, фигуры, текст.

// Каждый файл тестов — отдельный крейт и берёт только часть помощников.
#![allow(dead_code)]

use egui::accesskit::{Node, NodeId, Role};
use egui::{Color32, Pos2, Rect, Shape, Visuals};
use egui_nav::NavStyle;
use egui_test_rig::FrameOutput;

/// Стиль с различимыми цветами: тесты ищут фигуры по цвету.
pub fn style() -> NavStyle {
    let mut s = NavStyle::from_visuals(&Visuals::dark());
    s.fg = Color32::from_rgb(150, 150, 150);
    s.fg_hover = Color32::from_rgb(250, 250, 250);
    s.fg_dim = Color32::from_rgb(110, 110, 110);
    s.fg_disabled = Color32::from_rgb(70, 70, 70);
    s.bg = Color32::from_rgb(20, 21, 22);
    s.selected_bg = Color32::from_rgb(60, 61, 62);
    s.line = Color32::from_rgb(40, 41, 42);
    s.accent = Color32::from_rgb(255, 0, 128);
    s.warn = Color32::from_rgb(200, 160, 0);
    s.critical = Color32::from_rgb(220, 30, 30);
    s
}

/// Все узлы AccessKit кадра.
pub fn nodes(out: &FrameOutput) -> Vec<(NodeId, Node)> {
    out.accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .clone()
}

/// Узел с ролью `role` и именем `label`.
pub fn find_node(out: &FrameOutput, role: Role, label: &str) -> Option<Node> {
    nodes(out)
        .into_iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == role && n.label() == Some(label))
}

/// Границы узла AccessKit как `Rect`.
pub fn bounds(n: &Node) -> Option<Rect> {
    n.bounds().map(|b| {
        Rect::from_min_max(
            Pos2::new(b.x0 as f32, b.y0 as f32),
            Pos2::new(b.x1 as f32, b.y1 as f32),
        )
    })
}

/// Имя узла с фокусом AccessKit.
pub fn focused_label(out: &FrameOutput) -> Option<String> {
    let update = out.accesskit_update()?;
    let focus = update.focus;
    update
        .nodes
        .iter()
        .find(|(i, _)| *i == focus)
        .and_then(|(_, n)| n.label().map(str::to_owned))
}

/// Цвет нарисованного текста `text`.
pub fn text_color(out: &FrameOutput, text: &str) -> Color32 {
    out.find_text(text)
        .unwrap_or_else(|| panic!("нет текста {text}"))
        .color
}

/// `inner` внутри `outer` (с допуском на округление).
pub fn inside(outer: Rect, inner: Rect) -> bool {
    outer.expand(0.01).contains_rect(inner)
}

/// Горизонтальный центр галлеи с текстом `g`.
pub fn glyph_center_x(out: &FrameOutput, g: &str) -> f32 {
    let hit = out.find_text(g).unwrap_or_else(|| panic!("нет значка {g}"));
    hit.pos.x + hit.galley.size().x / 2.0
}

/// Круги кадра (точки бейджей).
pub fn circles(out: &FrameOutput) -> Vec<egui::epaint::CircleShape> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .collect()
}
