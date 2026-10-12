//! Метрики и рисование заголовка окна (title bar) — единый источник для
//! `egui-window` и `egui-modal` (режим `ModalHeader::Window`): окно и
//! модалка одной темы совпадают по высоте, полям, положению иконки и
//! крестика и по виду крестика.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

/// Высота заголовка, points.
pub const TITLE_H: f32 = 26.0;
/// Горизонтальное поле заголовка (слева от иконки/текста и справа от кнопок).
pub const TITLE_PAD_X: f32 = 10.0;
/// Зазор между иконкой и текстом заголовка.
pub const ICON_GAP: f32 = 8.0;
/// Click-таргет кнопки заголовка; визуальный глиф внутри меньше.
pub const BTN_HIT: f32 = 18.0;
/// Зазор между кнопками заголовка.
pub const BTN_GAP: f32 = 6.0;
/// Базовый визуальный размер крестика, points.
pub const CLOSE_BASE: f32 = 6.8;
/// Масштаб глифа кнопки заголовка под курсором.
pub const BTN_HOVER_SCALE: f32 = 1.22;
/// Размер шрифта заголовка по умолчанию, points.
pub const TITLE_FONT_SIZE: f32 = 13.5;
/// Радиус скругления окна по умолчанию, points.
pub const CORNER_RADIUS: u8 = 6;
/// Потолок радиуса: половина высоты заголовка.
pub const MAX_CORNER_RADIUS: u8 = (TITLE_H / 2.0) as u8;

/// Размер глифа кнопки заголовка (с учётом hover).
#[must_use]
pub fn glyph_size(base: f32, hover: bool) -> f32 {
    if hover { base * BTN_HOVER_SCALE } else { base }
}

/// Click-прямоугольник крестика в заголовке `title`: у правого края, с полем
/// [`TITLE_PAD_X`], по центру высоты.
#[must_use]
pub fn close_rect(title: Rect) -> Rect {
    Rect::from_center_size(
        Pos2::new(
            title.right() - TITLE_PAD_X - BTN_HIT * 0.5,
            title.center().y,
        ),
        Vec2::splat(BTN_HIT),
    )
}

/// Левый край иконки/текста заголовка `title`.
#[must_use]
pub fn text_left(title: Rect) -> f32 {
    title.left() + TITLE_PAD_X
}

/// Крестик заголовка: без подложки, на hover — масштаб [`BTN_HOVER_SCALE`].
pub fn close_btn(painter: &Painter, center: Pos2, hover: bool, color: Color32) {
    let size = glyph_size(CLOSE_BASE, hover);
    let stroke = Stroke::new((size * 0.22).clamp(1.3, 2.0), color);
    crate::paint::cross(painter, center, size * 0.5, stroke);
}

/// Рамка клавиатурного фокуса кнопки: 1 px внутри её собственного
/// прямоугольника, ничего за ним.
pub fn focus_ring(painter: &Painter, btn: Rect, color: Color32) {
    painter.rect_stroke(btn, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
}

/// Подложка заголовка `rect`: заливка `bg` со скруглёнными верхними углами
/// (`radius`, не больше [`MAX_CORNER_RADIUS`]). С `separator = Some(c)` —
/// линия по нижнему краю и прямые нижние углы; без неё (свёрнутое окно) нижние
/// углы скруглены тоже.
pub fn paint_title_bar(
    painter: &Painter,
    rect: Rect,
    radius: u8,
    bg: Color32,
    separator: Option<Color32>,
) {
    let r = radius.min(MAX_CORNER_RADIUS);
    let corners = if separator.is_some() {
        CornerRadius {
            nw: r,
            ne: r,
            sw: 0,
            se: 0,
        }
    } else {
        CornerRadius::same(r)
    };
    painter.rect_filled(rect, corners, bg);
    if let Some(c) = separator {
        painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, c));
    }
}
