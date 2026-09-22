//! Общие примитивы отрисовки ячеек: чекбокс, стрелка направления,
//! иконка-текстура.
//!
//! Живут здесь, а не в `widget.rs`, потому что их использует и
//! `egui-vtree`: у таблицы и дерева одинаковые ячейки, и раньше каждый
//! крейт рисовал их своей копией кода — визуальные правки расходились.

use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureId, Vec2};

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

/// Внутренний горизонтальный отступ badge (текст → край pill'а).
pub const BADGE_PAD_X: f32 = 6.0;

/// Высота badge, ограниченная строкой. Совпадает с чекбоксом/кнопкой,
/// но всегда «сажается» в строку с зазором 2 px сверху и снизу.
#[must_use]
pub fn badge_height(row_h: f32) -> f32 {
    14.0_f32.min((row_h - 2.0).max(6.0))
}

/// Badge (`CellKind::Badge`): pill с явными `fg`/`bg`.
///
/// `content_x0..content_x1` — уже готовые границы **контента ячейки**
/// (без внешнего `CELL_PAD_X`); вызывающий сам решает, откуда их
/// брать. У таблицы это `x0 + CELL_PAD_X .. x1 - CELL_PAD_X`, у дерева
/// — `inner_x0..inner_x1` (там chevron + tree-lines сами вычтены).
///
/// - **hug-ширина**: `text + 2 · BADGE_PAD_X`, зажата под ширину
///   контента. В отличие от `Button` минимума нет — короткая метка
///   `OK` не «плавает» в широком поле.
/// - **Выравнивание** — по `align` колонки (`Left`/`Right`/`Center`).
/// - **Radius**: `corner_radius = None` — pill (`height / 2`), иначе —
///   заданный радиус (клампится в `0..=height/2`).
/// - **Не рисуется**, если места нет (< 4 px) — badge с 0 px виден
///   плохо и путает пустоту с состоянием.
#[allow(clippy::too_many_arguments)]
pub fn draw_badge(
    painter: &Painter,
    label: &str,
    content_x0: f32,
    content_x1: f32,
    cy: f32,
    row_h: f32,
    align: Align,
    font: &FontId,
    fg: Color32,
    bg: Color32,
    corner_radius: Option<f32>,
) {
    let cell_w = (content_x1 - content_x0).max(0.0);
    if cell_w < 4.0 {
        return;
    }
    let h = badge_height(row_h);
    let text_g = painter.layout_no_wrap(label.to_owned(), font.clone(), fg);
    let text_w = text_g.rect.width();
    let want_w = text_w + BADGE_PAD_X * 2.0;
    let w = want_w.min(cell_w);
    let bx0 = match align {
        Align::Left => content_x0,
        Align::Right => content_x1 - w,
        Align::Center => (content_x0 + content_x1 - w) * 0.5,
    };
    let rect = Rect::from_min_size(Pos2::new(bx0, cy - h * 0.5), Vec2::new(w, h));
    let r = corner_radius.unwrap_or(h * 0.5).clamp(0.0, h * 0.5);
    let cr = CornerRadius::same(r.round() as u8);
    painter.rect_filled(rect, cr, bg);
    // Обводка того же тона (немного темнее) — не даёт badge «плыть» на
    // фонах, близких по яркости; на тёмных темах она малозаметна, на
    // светлых — держит форму pill'а.
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0, blend(bg, Color32::from_black_alpha(40))),
        StrokeKind::Inside,
    );
    // Текст: вертикаль — по mesh_bounds (как в `draw_button`), чтобы
    // `INFO` стояла ровно, а не над центром pill'а. Если ужали ширину
    // (want_w > cell_w) — обрезаем текст по бордюру: `Painter::galley`
    // сам не клипит, поэтому клип через локальный painter.
    let gy_c = text_g.mesh_bounds.center().y;
    let text_x = rect.center().x - text_w * 0.5;
    if want_w <= cell_w {
        painter.galley(Pos2::new(text_x, rect.center().y - gy_c), text_g, fg);
    } else {
        let clip = painter.with_clip_rect(rect);
        clip.galley(Pos2::new(text_x, rect.center().y - gy_c), text_g, fg);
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

    #[test]
    fn badge_height_clamps_to_row_h_with_padding() {
        assert_eq!(badge_height(20.0), 14.0);
        assert_eq!(badge_height(12.0), 10.0, "row_h 12 → 10 px (2 px паддинг сверху/снизу)");
        // Кламп снизу 6 px — pill остаётся видимым даже в очень тонких
        // строках; выше min(row_h - 2, 14).
        assert_eq!(badge_height(6.0), 6.0);
        assert!(badge_height(1.0) >= 6.0, "нижний кламп 6 px");
    }
}
