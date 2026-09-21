//! Общие примитивы отрисовки ячеек: чекбокс, стрелка направления,
//! иконка-текстура.
//!
//! Живут здесь, а не в `widget.rs`, потому что их использует и
//! `egui-vtree`: у таблицы и дерева одинаковые ячейки, и раньше каждый
//! крейт рисовал их своей копией кода — визуальные правки расходились.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, TextureId, Vec2};

use crate::api::{Align, Dir, TableTheme};
use crate::layout::CELL_PAD_X;

/// Зазор между иконкой-текстурой и текстом ячейки.
pub const ICON_GAP: f32 = 4.0;

/// Наложить полупрозрачный цвет на непрозрачную основу.
#[must_use]
pub fn blend(base: Color32, over: Color32) -> Color32 {
    let a = f32::from(over.a()) / 255.0;
    let mix = |b: u8, o: u8| (f32::from(b) * (1.0 - a) + f32::from(o) * a).round() as u8;
    Color32::from_rgb(
        mix(base.r(), over.r()),
        mix(base.g(), over.g()),
        mix(base.b(), over.b()),
    )
}

/// Чёрные или белые «чернила» — по яркости подложки (ITU-R BT.601).
/// Галочка на светлом акценте темы не должна пропадать.
#[must_use]
pub fn contrast_ink(bg: Color32) -> Color32 {
    let l = 0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b());
    if l > 150.0 {
        Color32::from_rgb(20, 20, 20)
    } else {
        Color32::WHITE
    }
}

/// Сторона квадратной иконки в строке высотой `row_h`, ограниченная
/// доступной шириной. `None` — места нет, рисовать нечего.
#[must_use]
pub fn cell_icon_size(row_h: f32, avail_w: f32) -> Option<f32> {
    let s = (row_h - 6.0).clamp(12.0, 18.0).min(avail_w);
    (s >= 6.0).then_some(s)
}

/// Полная UV-развёртка текстуры.
fn full_uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

/// Иконка у левого края содержимого ячейки (перед текстом).
///
/// Возвращает, на сколько сдвинуть текст: ширина иконки плюс зазор, либо
/// `0.0`, если иконка не поместилась.
pub fn draw_leading_texture(
    painter: &Painter,
    texture: TextureId,
    content_x0: f32,
    content_x1: f32,
    cy: f32,
    row_h: f32,
) -> f32 {
    let Some(sz) = cell_icon_size(row_h, content_x1 - content_x0) else {
        return 0.0;
    };
    let rect = Rect::from_center_size(Pos2::new(content_x0 + sz * 0.5, cy), Vec2::splat(sz));
    painter.image(texture, rect, full_uv(), Color32::WHITE);
    sz + ICON_GAP
}

/// Иконка-текстура вместо глифа в `CellKind::Icon` — по выравниванию колонки.
pub fn draw_icon_texture(
    painter: &Painter,
    texture: TextureId,
    content_x0: f32,
    content_x1: f32,
    cy: f32,
    row_h: f32,
    align: Align,
) {
    let Some(sz) = cell_icon_size(row_h, content_x1 - content_x0) else {
        return;
    };
    let cx = match align {
        Align::Left => content_x0 + sz * 0.5,
        Align::Right => content_x1 - sz * 0.5,
        Align::Center => (content_x0 + content_x1) * 0.5,
    };
    let rect = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(sz));
    painter.image(texture, rect, full_uv(), Color32::WHITE);
}

/// Центр стрелки `CellKind::Arrow` по выравниванию колонки.
#[must_use]
pub fn arrow_center(x0: f32, x1: f32, cy: f32, size: f32, align: Align) -> Pos2 {
    let cx = match align {
        Align::Left => x0 + CELL_PAD_X + size,
        Align::Right => x1 - CELL_PAD_X - size,
        Align::Center => (x0 + x1) * 0.5,
    };
    Pos2::new(cx, cy)
}

/// Высота стрелки для строки `row_h`.
#[must_use]
pub fn arrow_size(row_h: f32) -> f32 {
    (row_h * 0.38).clamp(6.5, 11.0)
}

/// Стрелка направления — векторная, без шрифта.
///
/// `↑`/`↓`/`←`/`→` есть не в каждом UI-шрифте: там, где глифа нет, egui
/// рисует «тофу»-квадрат. Классическая форма (треугольная голова плюс
/// древко), а не сплошной `▲`, — она читается и в 7 px.
///
/// Аллоцирует один `Vec` на три точки (голова) — это `Shape::convex_polygon`
/// в epaint; на десятки видимых ячеек в кадре незаметно.
pub fn draw_arrow(painter: &Painter, center: Pos2, dir: Dir, color: Color32, size: f32) {
    let head_len = size * 0.55;
    let head_half = size * 0.62;
    let shaft_half = (size * 0.11).clamp(0.75, 1.75);
    let reach = size * 0.95;

    // Вектор «вперёд» (к острию) и «вбок» (полуширина головы).
    let (fx, fy) = match dir {
        Dir::Up => (0.0, -1.0),
        Dir::Down => (0.0, 1.0),
        Dir::Left => (-1.0, 0.0),
        Dir::Right => (1.0, 0.0),
    };
    let (sx, sy) = (-fy, fx);

    let at = |along: f32, side: f32| {
        Pos2::new(
            center.x + fx * along + sx * side,
            center.y + fy * along + sy * side,
        )
    };

    let tip = at(reach, 0.0);
    let base = reach - head_len;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, at(base, -head_half), at(base, head_half)],
        color,
        Stroke::NONE,
    ));

    // Древко: от середины головы до противоположного края. `from_two_pos`
    // сам упорядочивает углы — знак `at()` зависит от направления.
    let shaft = Rect::from_two_pos(
        at(base + head_len * 0.45, -shaft_half),
        at(-reach * 0.75, shaft_half),
    );
    painter.rect_filled(shaft, 0.0, color);
}

/// Центр чекбокса по выравниванию колонки.
#[must_use]
pub fn checkbox_center(x0: f32, x1: f32, cy: f32, size: f32, align: Align) -> Pos2 {
    let cx = match align {
        Align::Left => x0 + CELL_PAD_X + size * 0.5,
        Align::Right => x1 - CELL_PAD_X - size * 0.5,
        Align::Center => (x0 + x1) * 0.5,
    };
    Pos2::new(cx, cy)
}

/// Чекбокс ячейки.
///
/// Снятый бокс всегда с заливкой: на тёмной или «дырчатой» подложке
/// прозрачный квадрат сливался с фоном и контур терялся.
pub fn draw_checkbox(
    painter: &Painter,
    rect: Rect,
    checked: bool,
    hover: bool,
    theme: &TableTheme,
) {
    let stroke_color = if hover || checked {
        theme.accent
    } else {
        theme.fg_dim
    };
    let fill_color = if checked {
        theme.accent
    } else if hover {
        blend(theme.bg, Color32::from_white_alpha(28))
    } else {
        blend(theme.bg, Color32::from_white_alpha(14))
    };
    painter.rect_filled(rect, CornerRadius::same(3), fill_color);
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.5, stroke_color),
        StrokeKind::Inside,
    );
    if checked {
        // Галочка: две линии от нижнего-левого через середину-низ к верху-правому.
        let c = rect.center();
        let s = rect.width();
        let p1 = Pos2::new(c.x - s * 0.28, c.y);
        let p2 = Pos2::new(c.x - s * 0.05, c.y + s * 0.22);
        let p3 = Pos2::new(c.x + s * 0.28, c.y - s * 0.22);
        let stroke = Stroke::new(2.0, contrast_ink(fill_color));
        painter.line_segment([p1, p2], stroke);
        painter.line_segment([p2, p3], stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_size_shrinks_and_gives_up() {
        assert_eq!(cell_icon_size(20.0, 100.0), Some(14.0));
        assert_eq!(cell_icon_size(40.0, 100.0), Some(18.0), "потолок 18 px");
        assert_eq!(cell_icon_size(20.0, 9.0), Some(9.0), "ужимается по ширине");
        assert_eq!(cell_icon_size(20.0, 4.0), None, "в 4 px не рисуем");
    }

    #[test]
    fn contrast_ink_flips_on_light_fill() {
        assert_eq!(contrast_ink(Color32::from_rgb(20, 40, 80)), Color32::WHITE);
        assert_eq!(
            contrast_ink(Color32::from_rgb(240, 230, 140)),
            Color32::from_rgb(20, 20, 20)
        );
    }
}
