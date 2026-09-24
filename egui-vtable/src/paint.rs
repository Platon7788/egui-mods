//! Общие примитивы отрисовки: ячейки (чекбокс, стрелка, иконка-текстура,
//! badge, кнопка, текст с многоточием), инлайн-редактор, заголовок,
//! сетка, скроллбар.
//!
//! Живут здесь, а не в `widget.rs`, потому что их использует и
//! `egui-vtree`: у таблицы и дерева одинаковые ячейки, и раньше каждый
//! крейт рисовал их своей копией кода — визуальные правки расходились.
//! Помеченное `#[doc(hidden)]` — внутренняя кухня двух крейтов, а не
//! стабильный API: сигнатуры могут меняться без записи в CHANGELOG.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontId, Id, Key, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureId, Ui, Vec2, epaint::Galley,
};

use crate::api::{Align, Borders, CellKind, ColumnDef, Dir, RowStyle, TableTheme};
use crate::layout::{CELL_PAD_X, SORT_ARROW_W};
use egui_mods_core::text::ink_center_y;

/// Зазор между иконкой-текстурой и текстом ячейки.
pub const ICON_GAP: f32 = 4.0;

/// Наложить цвет `over` поверх `base` — оператор «over» для
/// **premultiplied** [`Color32`]: `over + base · (1 − αₒ)` покомпонентно,
/// включая альфу.
///
/// `Color32` в egui хранит каналы, уже умноженные на альфу
/// (`from_white_alpha(8)` — это `[8, 8, 8, 8]`), поэтому домножать `over`
/// на его альфу второй раз нельзя. Прежняя формула так и делала: зебра
/// `from_white_alpha(8)` на тёмном фоне пропадала, на светлом — *темнила*
/// подложку, а подсветка скроллбара темнела вместо того, чтобы светлеть.
/// Для непрозрачной `base` результат непрозрачен. По смыслу совпадает с
/// `Color32::blend` из egui (с точностью до округления).
#[must_use]
pub fn blend(base: Color32, over: Color32) -> Color32 {
    let keep = 255 - u16::from(over.a());
    // Округление к ближайшему: (x·k + 127) / 255 — целочисленно, без f32.
    // `min(255)` страхует от «невалидных» premultiplied-цветов (канал > α).
    let ch = |b: u8, o: u8| -> u8 {
        let v = u16::from(o) + (u16::from(b) * keep + 127) / 255;
        v.min(255) as u8
    };
    Color32::from_rgba_premultiplied(
        ch(base.r(), over.r()),
        ch(base.g(), over.g()),
        ch(base.b(), over.b()),
        ch(base.a(), over.a()),
    )
}

/// Чёрные или белые «чернила» — по максимальному контрасту WCAG с
/// подложкой (общая утилита `egui_mods_core::color`). Галочка на светлом
/// акценте темы не должна пропадать.
pub use egui_mods_core::color::contrast_ink;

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

/// Центр стрелки `CellKind::Arrow` по выравниванию колонки. `x0..x1` —
/// границы **ячейки** (отступ [`CELL_PAD_X`] функция добавит сама).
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

/// Центр чекбокса по выравниванию колонки. `x0..x1` — границы **ячейки**
/// (отступ [`CELL_PAD_X`] функция добавит сама).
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
    let gy_c = ink_center_y(&text_g);
    let text_x = rect.center().x - text_w * 0.5;
    if want_w <= cell_w {
        painter.galley(Pos2::new(text_x, rect.center().y - gy_c), text_g, fg);
    } else {
        let clip = painter.with_clip_rect(rect);
        clip.galley(Pos2::new(text_x, rect.center().y - gy_c), text_g, fg);
    }
}

// ─── Общие куски таблицы и дерева (внутреннее) ─────────────────────────

/// Раскладка текста «до многоточия», если целиком он не влезает в `max_w`.
///
/// Возвращает galley и флаг «обрезано». Первая попытка — целиком; если
/// влезло, второй раскладки нет. При обрезке — бинарный поиск по байтовым
/// позициям с подтяжкой к границе символа: O(log n) вызовов
/// `layout_no_wrap` и ни одного вспомогательного `Vec` (раньше на каждую
/// обрезанную ячейку строился `Vec` границ символов).
///
/// Не то же, что `egui_mods_core::text::elided_job` (обрезка средствами
/// egui через `TextWrapping`): здесь «…» входит в текст галлеи, а флаг
/// обрезки возвращается явно — по нему ячейка решает, нужен ли tooltip.
#[doc(hidden)]
#[must_use]
pub fn truncated_galley(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> (Arc<Galley>, bool) {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.rect.width() <= max_w || text.is_empty() {
        return (full, false);
    }
    // Инвариант: префикс `text[..lo]` + «…» влезает (для lo = 0 — не
    // проверено, это запасной вариант), `text[..hi]` + «…» — нет.
    let floor_boundary = |mut i: usize| {
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let mut lo = 0usize;
    let mut hi = text.len();
    let mut best: Option<Arc<Galley>> = None;
    let mut buf = String::with_capacity(text.len() + '…'.len_utf8());
    while lo < hi {
        // Середина, подтянутая вниз к границе символа; если подтяжка
        // упёрлась в `lo`, берём следующую границу после `lo`. Итог строго
        // внутри `(lo, hi)` — иначе выходим: каждый шаг сужает интервал.
        let mut mid = floor_boundary(lo + (hi - lo) / 2);
        if mid <= lo {
            mid = lo + text[lo..].chars().next().map_or(1, char::len_utf8);
            if mid >= hi {
                break;
            }
        }
        buf.clear();
        buf.push_str(&text[..mid]);
        buf.push('…');
        let g = painter.layout_no_wrap(buf.clone(), font.clone(), color);
        if g.rect.width() <= max_w {
            lo = mid;
            best = Some(g);
        } else {
            hi = mid;
        }
    }
    if let Some(g) = best {
        return (g, true);
    }
    // Ни один символ + «…» не влезает — вернём хотя бы «…».
    buf.clear();
    buf.push('…');
    (painter.layout_no_wrap(buf, font, color), true)
}

/// Текст ячейки в границах **контента** `x0..x1` (отступы уже вычтены).
/// Возвращает `true`, если текст обрезан, — вызывающий по нему решает,
/// нужен ли tooltip, без повторной раскладки.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_text_cell(
    painter: &Painter,
    text: &str,
    x0: f32,
    x1: f32,
    cy: f32,
    align: Align,
    font: FontId,
    color: Color32,
) -> bool {
    let (galley, truncated) = truncated_galley(painter, text, font, color, (x1 - x0).max(4.0));
    let tw = galley.rect.width();
    // Вертикаль — по mesh_bounds центру видимых глифов, а не по bounding box
    // с leading/descender: иначе cap-only текст («27923», «Type») зрительно
    // «уползает» к верхнему краю ячейки.
    let y = cy - ink_center_y(&galley);
    let x = match align {
        Align::Left => x0,
        Align::Right => x1 - tw,
        Align::Center => (x0 + x1 - tw) * 0.5,
    };
    painter.galley(Pos2::new(x, y), galley, color);
    truncated
}

/// Прямоугольник кнопки `CellKind::Button` в границах контента `x0..x1`:
/// ширина по тексту + 16 px, не уже 24 px и не шире контента.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn button_rect(
    painter: &Painter,
    label: &str,
    x0: f32,
    x1: f32,
    cy: f32,
    btn_h: f32,
    align: Align,
    font: &FontId,
) -> Rect {
    let text_w = painter
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .rect
        .width();
    let cell_w = (x1 - x0).max(0.0);
    let btn_w = (text_w + 16.0).min(cell_w).max(24.0);
    let bx0 = match align {
        Align::Left => x0,
        Align::Right => x1 - btn_w,
        Align::Center => (x0 + x1 - btn_w) * 0.5,
    };
    Rect::from_min_size(Pos2::new(bx0, cy - btn_h * 0.5), Vec2::new(btn_w, btn_h))
}

/// «Пилюля» кнопки: база чуть светлее фона, hover — акцент, нажатие —
/// акцент темнее.
#[doc(hidden)]
pub fn draw_button(
    painter: &Painter,
    rect: Rect,
    label: &str,
    resp: &Response,
    theme: &TableTheme,
    font: FontId,
    text_color: Color32,
) {
    let bg = if resp.is_pointer_button_down_on() {
        blend(theme.accent, Color32::from_black_alpha(60))
    } else if resp.hovered() {
        theme.accent
    } else {
        blend(theme.bg, Color32::from_white_alpha(28))
    };
    painter.rect_filled(rect, CornerRadius::same(4), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, blend(bg, Color32::from_black_alpha(40))),
        StrokeKind::Inside,
    );
    // Текст — вертикально по mesh_bounds, чтобы cap-only «Open» стоял
    // ровно по центру кнопки, а не над ним.
    let g = painter.layout_no_wrap(label.to_owned(), font, text_color);
    let gy_c = ink_center_y(&g);
    let gw = g.rect.width();
    painter.galley(
        Pos2::new(rect.center().x - gw * 0.5, rect.center().y - gy_c),
        g,
        text_color,
    );
}

/// Высота чекбокса/кнопки в строке `row_h`: 14 px, но не выше строки.
#[doc(hidden)]
#[must_use]
pub fn control_height(row_h: f32) -> f32 {
    14.0_f32.min(row_h - 2.0).max(2.0)
}

/// Базовый фон строки: `RowStyle::bg` > зебра (`row_bg`, нечётные строки,
/// чуть светлее фона) > прозрачный.
#[doc(hidden)]
#[must_use]
pub fn row_base_bg(
    display_i: usize,
    custom: Option<Color32>,
    zebra: bool,
    theme: &TableTheme,
) -> Color32 {
    if let Some(c) = custom {
        return c;
    }
    if zebra && display_i % 2 == 1 {
        blend(theme.bg, Color32::from_white_alpha(8))
    } else {
        Color32::TRANSPARENT
    }
}

/// Цвет текста строки: `RowStyle::fg` или тема; `weak` приглушает до
/// `fg_dim`.
#[doc(hidden)]
#[must_use]
pub fn row_fg(style: &RowStyle, theme: &TableTheme) -> Color32 {
    let fg = style.fg.unwrap_or(theme.fg);
    if style.weak {
        blend(fg, theme.fg_dim)
    } else {
        fg
    }
}

/// Что произошло с интерактивной ячейкой за кадр.
#[doc(hidden)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CellHit {
    /// Клик по `Button`/`Checkbox`.
    pub clicked: bool,
    /// Клик именно по `Checkbox`.
    pub toggled: bool,
}

/// Содержимое ячейки любого [`CellKind`] (кроме открытого редактора).
///
/// `x0..x1` — границы **контента** (отступы и, у дерева, отступ глубины с
/// треугольником уже вычтены); `cell_rect` — вся ячейка (зона tooltip'а);
/// `hovered` — указатель над этой ячейкой. Интерактивные id выводятся из
/// `id`, поэтому он должен быть уникален для пары (строка, колонка).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_cell(
    ui: &Ui,
    painter: &Painter,
    id: Id,
    kind: CellKind,
    text: &str,
    texture: Option<TextureId>,
    x0: f32,
    x1: f32,
    cell_rect: Rect,
    row_h: f32,
    align: Align,
    font: &FontId,
    fg: Color32,
    theme: &TableTheme,
    hovered: bool,
) -> CellHit {
    let cy = cell_rect.center().y;
    let mut hit = CellHit::default();
    match kind {
        CellKind::Text => {
            // Иконка занимает место слева, текст сдвигается.
            let icon_adv = texture.map_or(0.0, |tid| {
                draw_leading_texture(painter, tid, x0, x1, cy, row_h)
            });
            let truncated = draw_text_cell(
                painter,
                text,
                x0 + icon_adv,
                x1,
                cy,
                align,
                font.clone(),
                fg,
            );
            // Tooltip для обрезанной ячейки — только при hover и реальной
            // обрезке; строка копируется лишь в этом случае.
            if hovered && truncated && !text.is_empty() {
                ui.interact(cell_rect, id.with("trunc"), Sense::hover())
                    .on_hover_text(text.to_owned());
            }
        }
        CellKind::Icon => {
            if let Some(tid) = texture {
                draw_icon_texture(painter, tid, x0, x1, cy, row_h, align);
            } else {
                // Единичный глиф центрируется по mesh_bounds, а не по
                // bounding box: иначе одиночный «τ» / «ƒ» уползает вверх.
                let g = painter.layout_no_wrap(text.to_owned(), font.clone(), fg);
                let gw = g.rect.width();
                let gy_c = ink_center_y(&g);
                let ax = match align {
                    Align::Left => x0,
                    Align::Right => x1 - gw,
                    Align::Center => (x0 + x1 - gw) * 0.5,
                };
                painter.galley(Pos2::new(ax, cy - gy_c), g, fg);
            }
        }
        CellKind::Arrow(dir) => {
            let size = arrow_size(row_h);
            // Та же геометрия, что `arrow_center`, но от границ контента.
            let center = arrow_center(x0 - CELL_PAD_X, x1 + CELL_PAD_X, cy, size, align);
            draw_arrow(painter, center, dir, fg, size);
        }
        CellKind::Checkbox(checked) => {
            let size = control_height(row_h);
            let c = checkbox_center(x0 - CELL_PAD_X, x1 + CELL_PAD_X, cy, size, align);
            let box_rect = Rect::from_center_size(c, Vec2::splat(size));
            let resp = ui.interact(box_rect.expand(3.0), id.with("chk"), Sense::click());
            draw_checkbox(painter, box_rect, checked, resp.hovered(), theme);
            if resp.clicked() {
                hit.clicked = true;
                hit.toggled = true;
            }
        }
        CellKind::Button => {
            let rect = button_rect(
                painter,
                text,
                x0,
                x1,
                cy,
                control_height(row_h),
                align,
                font,
            );
            let resp = ui.interact(rect, id.with("btn"), Sense::click());
            draw_button(painter, rect, text, &resp, theme, font.clone(), fg);
            hit.clicked = resp.clicked();
        }
        CellKind::Badge {
            fg: bfg,
            bg,
            corner_radius,
        } => {
            // Некликабельный «pill» со статусом, ширина по тексту.
            draw_badge(
                painter,
                text,
                x0,
                x1,
                cy,
                row_h,
                align,
                font,
                bfg,
                bg,
                corner_radius,
            );
        }
    }
    hit
}

/// Итог кадра инлайн-редактора.
#[doc(hidden)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EditOutcome {
    /// Редактирование продолжается.
    Open,
    /// Enter или потеря фокуса (клик по другой строке, Tab) — применить.
    Commit,
    /// Esc — отменить без применения.
    Cancel,
}

/// Инлайн-редактор ячейки: `TextEdit` без рамки на подложке `theme.bg`.
///
/// Enter и уход фокуса — [`EditOutcome::Commit`] (набранный текст не
/// теряется от клика по соседней строке), Esc — [`EditOutcome::Cancel`].
/// `focus_pending` — фокус запрошен на открытии, сбрасывается здесь.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn cell_editor(
    ui: &mut Ui,
    painter: &Painter,
    edit_id: Id,
    bg_rect: Rect,
    edit_rect: Rect,
    buf: &mut String,
    focus_pending: &mut bool,
    font: FontId,
    color: Color32,
    theme: &TableTheme,
) -> EditOutcome {
    painter.rect_filled(bg_rect.shrink(1.0), CornerRadius::same(2), theme.bg);
    let te = egui::TextEdit::singleline(buf)
        .id(edit_id)
        .frame(egui::Frame::NONE)
        .desired_width(edit_rect.width())
        .font(font)
        .text_color(color);
    let resp = ui.put(edit_rect, te);
    if std::mem::take(focus_pending) {
        resp.request_focus();
        return EditOutcome::Open;
    }
    // Однострочный TextEdit на Enter/Esc сам снимает фокус в том же кадре.
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        EditOutcome::Cancel
    } else if resp.lost_focus() {
        EditOutcome::Commit
    } else {
        EditOutcome::Open
    }
}

/// Итог кадра заголовка: клик для сортировки и ресайз колонки.
#[doc(hidden)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HeaderOutcome {
    /// Клик по сортируемой колонке (номер в `cols`).
    pub sort_clicked: Option<usize>,
    /// Новая ширина колонки после перетаскивания разделителя.
    pub resized: Option<(usize, f32)>,
}

/// Следующий ключ сортировки после клика по колонке `c`: та же колонка —
/// смена направления, другая — по возрастанию.
#[doc(hidden)]
#[must_use]
pub fn next_sort(cur: Option<(usize, bool)>, c: usize) -> (usize, bool) {
    match cur {
        Some((cc, asc)) if cc == c => (c, !asc),
        _ => (c, true),
    }
}

/// Шапка: подписи, стрелка сортировки, контекстное меню скрытия колонок,
/// ресайз-хэндлы (регистрируются вторым проходом — побеждают клик).
///
/// `hidden` — флаги скрытия из состояния (меню правит их на месте).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_header(
    ui: &mut Ui,
    id: Id,
    painter: &Painter,
    rect: Rect,
    vis_cols: &[usize],
    widths: &[f32],
    col_xs: &[f32],
    cols: &[ColumnDef],
    resizable: bool,
    menu_title: &str,
    theme: &TableTheme,
    sort: Option<(usize, bool)>,
    hidden: &mut Vec<bool>,
) -> HeaderOutcome {
    let mut out = HeaderOutcome::default();
    painter.rect_filled(rect, CornerRadius::ZERO, theme.header_bg);
    // Один раз до цикла — иначе `iter().any()` в цикле давал O(cols²)/кадр.
    let any_hideable = cols.iter().any(|c| c.hideable);
    let cy = rect.center().y;

    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        let x0 = col_xs[slot];
        let x1 = col_xs[slot + 1];
        let click_rect =
            Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom()));
        let resp = ui.interact(click_rect, id.with(("hdr", c)), Sense::click());
        if resp.clicked() && col.sortable {
            out.sort_clicked = Some(c);
        }
        if any_hideable {
            resp.context_menu(|ui| columns_menu(ui, menu_title, cols, hidden));
        }
        // Шрифт заголовка — всегда UI: mono-колонка с кириллической
        // подписью иначе шла fallback-глифами.
        let text_max_w = (widths[slot] - HEADER_PAD_X * 2.0 - SORT_ARROW_W).max(4.0);
        let (galley, _) = truncated_galley(
            painter,
            &col.name,
            theme.font_ui.clone(),
            theme.fg_dim,
            text_max_w,
        );
        let tw = galley.rect.width();
        let y = cy - ink_center_y(&galley);
        let x = match col.align {
            Align::Left => x0 + HEADER_PAD_X,
            Align::Right => x1 - HEADER_PAD_X - SORT_ARROW_W - tw,
            Align::Center => (x0 + x1 - tw) * 0.5,
        };
        painter.galley(Pos2::new(x, y), galley, theme.fg_dim);
        if let Some((sc, asc)) = sort
            && sc == c
        {
            let ax = x1 - HEADER_PAD_X - SORT_ARROW_W * 0.5;
            draw_sort_arrow(painter, Pos2::new(ax, cy), asc, theme.accent);
        }
        if slot + 1 < vis_cols.len() {
            painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.hair));
        }
    }

    if resizable {
        for slot in 0..vis_cols.len().saturating_sub(1) {
            let c = vis_cols[slot];
            let x1 = col_xs[slot + 1];
            let grab = Rect::from_min_max(
                Pos2::new(x1 - RESIZE_GRAB_W * 0.5, rect.top()),
                Pos2::new(x1 + RESIZE_GRAB_W * 0.5, rect.bottom()),
            );
            let resp = ui.interact(grab, id.with(("resize", c)), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.accent));
            }
            if resp.dragged() {
                let dx = resp.drag_delta().x;
                if dx.abs() > 0.0 {
                    out.resized = Some((c, (widths[slot] + dx).max(cols[c].min)));
                }
            }
        }
    }
    out
}

/// Отступ текста в заголовке слева/справа.
pub const HEADER_PAD_X: f32 = 6.0;
/// Ширина «горячей» зоны разделителя колонок для ресайза.
const RESIZE_GRAB_W: f32 = 7.0;
/// Ширина полосы прокрутки (правая полоска, не поверх текста).
pub const SCROLLBAR_W: f32 = 10.0;

/// Меню показа/скрытия колонок (правый клик по заголовку).
fn columns_menu(ui: &mut Ui, title: &str, cols: &[ColumnDef], hidden: &mut Vec<bool>) {
    ui.label(title);
    ui.separator();
    for (i, col) in cols.iter().enumerate() {
        if !col.hideable {
            continue;
        }
        let mut visible = !hidden.get(i).copied().unwrap_or(false);
        if ui.checkbox(&mut visible, &col.name).changed() {
            if hidden.len() <= i {
                hidden.resize(i + 1, false);
            }
            hidden[i] = !visible;
        }
    }
}

/// Треугольник сортировки в заголовке (~8×4 px).
#[doc(hidden)]
pub fn draw_sort_arrow(painter: &Painter, center: Pos2, asc: bool, color: Color32) {
    let (h, w) = (4.0, 4.0);
    let (base_y, tip_y) = if asc {
        (center.y + h * 0.5, center.y - h * 0.5)
    } else {
        (center.y - h * 0.5, center.y + h * 0.5)
    };
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(center.x - w, base_y),
            Pos2::new(center.x + w, base_y),
            Pos2::new(center.x, tip_y),
        ],
        color,
        Stroke::NONE,
    ));
}

/// Внутренние линии сетки. Горизонтальные идут с учётом `scroll_y` —
/// совпадают с нижним краем нарисованной строки и «плывут» вместе с
/// текстом при дробной прокрутке.
#[doc(hidden)]
pub fn draw_grid(
    painter: &Painter,
    body_rect: Rect,
    col_xs: &[f32],
    borders: &Borders,
    hair: Color32,
    row_h: f32,
    scroll_y: f32,
) {
    let stroke = Stroke::new(1.0, hair);
    if borders.inner_v {
        for &x in col_xs.iter().skip(1).take(col_xs.len().saturating_sub(2)) {
            painter.vline(x, body_rect.y_range(), stroke);
        }
    }
    if borders.inner_h && row_h >= 1.0 {
        let mut y = body_rect.top() + row_h - scroll_y.rem_euclid(row_h);
        while y <= body_rect.bottom() {
            painter.hline(body_rect.x_range(), y, stroke);
            y += row_h;
        }
    }
}

/// Внешняя рамка и линия под шапкой.
#[doc(hidden)]
pub fn draw_frame(
    painter: &Painter,
    outer_rect: Rect,
    header_bottom: Option<f32>,
    borders: &Borders,
    hair: Color32,
) {
    if !borders.outer {
        return;
    }
    let stroke = Stroke::new(1.0, hair);
    painter.rect_stroke(outer_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
    if let Some(y) = header_bottom {
        painter.hline(outer_rect.x_range(), y, stroke);
    }
}

/// Собственный скроллбар в правой полосе: дорожка, ползунок с
/// hover-эффектом, drag ползунка и постраничный прыжок по клику в дорожку.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_scrollbar(
    ui: &mut Ui,
    id: Id,
    painter: &Painter,
    rect: Rect,
    total_rows: usize,
    rows_fitting: f32,
    theme: &TableTheme,
    scroll_row: &mut f64,
    max_scroll_row: f64,
) {
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        blend(theme.bg, Color32::from_black_alpha(30)),
    );
    if total_rows == 0 || max_scroll_row <= 0.0 {
        return;
    }
    let track_h = rect.height();
    let thumb_ratio = (rows_fitting / total_rows as f32).clamp(0.05, 1.0);
    let thumb_h = (track_h * thumb_ratio).max(24.0).min(track_h);
    // Доля — в `f64` (строки), на экран — уже малое `f32`.
    let progress = (*scroll_row / max_scroll_row).clamp(0.0, 1.0) as f32;
    let thumb_top = rect.top() + progress * (track_h - thumb_h);

    // Дорожка регистрируется первой — ползунок поверх неё побеждает.
    let track_resp = ui.interact(rect, id.with("scrolltrack"), Sense::click());
    // «Хит-зона» — постоянная ширина (2 px inset), чтобы drag не терялся.
    let hit_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, thumb_top),
        Pos2::new(rect.right() - 2.0, thumb_top + thumb_h),
    );
    let thumb_resp = ui.interact(hit_rect, id.with("scrollthumb"), Sense::click_and_drag());
    // Focus-effect: на hover/drag ползунок «раздувается» (inset 2 → 0.5).
    let focused = thumb_resp.hovered() || thumb_resp.dragged();
    let inset = if focused { 0.5 } else { 2.0 };
    let thumb_rect = Rect::from_min_max(
        Pos2::new(rect.left() + inset, thumb_top),
        Pos2::new(rect.right() - inset, thumb_top + thumb_h),
    );
    let color = if thumb_resp.dragged() {
        theme.accent
    } else if thumb_resp.hovered() {
        blend(theme.fg_dim, Color32::from_white_alpha(60))
    } else {
        theme.fg_dim
    };
    painter.rect_filled(thumb_rect, CornerRadius::same(3), color);

    if thumb_resp.dragged() {
        let dy = thumb_resp.drag_delta().y;
        let pixels_per_row = f64::from(track_h - thumb_h) / max_scroll_row.max(1.0);
        if pixels_per_row > 0.0 && dy.abs() > 0.0 {
            *scroll_row = (*scroll_row + f64::from(dy) / pixels_per_row).clamp(0.0, max_scroll_row);
        }
    }
    // Клик по дорожке мимо ползунка — прыжок на страницу.
    if track_resp.clicked()
        && let Some(p) = track_resp.interact_pointer_pos()
        && !thumb_rect.contains(p)
    {
        let dir = if p.y < thumb_top { -1.0 } else { 1.0 };
        *scroll_row =
            (*scroll_row + dir * f64::from(rows_fitting.max(1.0))).clamp(0.0, max_scroll_row);
    }
}

/// Забрать фокус клавиатуры кликом внутри `rect` и держать стрелки у себя.
/// Возвращает, есть ли фокус у `id`.
///
/// Клики по строкам/заголовку перехватывают их собственные `interact`,
/// поэтому `clicked()` базового ответа срабатывает только на пустом месте;
/// фокус просим по любому клику внутри.
#[doc(hidden)]
pub fn claim_focus(ui: &Ui, id: Id, rect: Rect) -> bool {
    if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.any_click()) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let has_focus = ui.memory(|m| m.has_focus(id));
    if has_focus {
        // Иначе egui переводит фокус стрелками на соседние виджеты.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: false,
                },
            );
        });
    }
    has_focus
}

/// Нажата ли клавиша вертикальной навигации (↑ ↓ PgUp PgDn Home End).
/// Позицию курсора в отображении ищут только тогда — не каждый кадр.
#[doc(hidden)]
#[must_use]
pub fn nav_key_pressed(ui: &Ui) -> bool {
    ui.input(|i| {
        [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::PageDown,
            Key::PageUp,
            Key::Home,
            Key::End,
        ]
        .iter()
        .any(|&k| i.key_pressed(k))
    })
}

/// Дописать ячейку TSV: `\t`, `\n`, `\r` → пробел (как
/// `egui_mods_core::tsv`), без промежуточных `String` на ячейку.
#[doc(hidden)]
pub fn push_tsv_cell(out: &mut String, cell: &str) {
    for ch in cell.chars() {
        out.push(match ch {
            '\t' | '\n' | '\r' => ' ',
            c => c,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_is_premultiplied_over() {
        let bg = Color32::from_gray(24);
        // Зебра на тёмном фоне заметно светлее: 24·247/255 + 8 = 31.
        assert_eq!(
            blend(bg, Color32::from_white_alpha(8)),
            Color32::from_gray(31)
        );
        // На светлом — тоже светлее, а не темнее: 230·247/255 + 8 = 231.
        assert_eq!(
            blend(Color32::from_gray(230), Color32::from_white_alpha(8)),
            Color32::from_gray(231)
        );
        // Чёрная вуаль 60/255 затемняет в 195/255.
        assert_eq!(
            blend(
                Color32::from_rgb(200, 100, 50),
                Color32::from_black_alpha(60)
            ),
            Color32::from_rgb(153, 76, 38)
        );
        // Кнопка отличается от фона.
        assert_ne!(blend(bg, Color32::from_white_alpha(28)), bg);
        // Подсветка ползунка светлеет: 170·195/255 + 60 = 190.
        assert_eq!(
            blend(Color32::from_gray(170), Color32::from_white_alpha(60)),
            Color32::from_gray(190)
        );
    }

    #[test]
    fn blend_edge_cases() {
        let base = Color32::from_rgb(10, 20, 30);
        assert_eq!(
            blend(base, Color32::TRANSPARENT),
            base,
            "прозрачное — no-op"
        );
        let top = Color32::from_rgb(200, 100, 0);
        assert_eq!(blend(base, top), top, "непрозрачное перекрывает");
        assert_eq!(
            blend(base, Color32::from_white_alpha(8)).a(),
            255,
            "база непрозрачна → итог тоже"
        );
        // Полупрозрачная база: альфа тоже по «over».
        let half = Color32::from_black_alpha(128);
        assert_eq!(blend(half, Color32::from_white_alpha(128)).a(), 128 + 64);
    }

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
        assert_eq!(
            badge_height(12.0),
            10.0,
            "row_h 12 → 10 px (2 px паддинг сверху/снизу)"
        );
        // Кламп снизу 6 px — pill остаётся видимым даже в очень тонких
        // строках; выше min(row_h - 2, 14).
        assert_eq!(badge_height(6.0), 6.0);
        assert!(badge_height(1.0) >= 6.0, "нижний кламп 6 px");
    }

    #[test]
    fn next_sort_toggles_same_column_and_resets_on_other() {
        assert_eq!(next_sort(None, 2), (2, true));
        assert_eq!(next_sort(Some((2, true)), 2), (2, false));
        assert_eq!(next_sort(Some((2, false)), 2), (2, true));
        assert_eq!(next_sort(Some((2, false)), 0), (0, true));
    }

    #[test]
    fn tsv_cell_sanitizes_separators() {
        let mut s = String::new();
        push_tsv_cell(&mut s, "a\tb\nc\rd");
        assert_eq!(s, "a b c d");
    }

    #[test]
    fn truncation_respects_char_boundaries() {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0)));
        let mut seen = Vec::new();
        let out = ctx.run_ui(raw, |ui| {
            let p = ui.painter();
            let font = FontId::proportional(13.0);
            let text = "Привет, мир — длинная строка ячейки";
            let full = p.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
            let (g, t) = truncated_galley(p, text, font.clone(), Color32::WHITE, full.rect.width());
            seen.push((g.text().to_owned(), t));
            for w in [4.0, 30.0, 80.0, 150.0] {
                let (g, t) = truncated_galley(p, text, font.clone(), Color32::WHITE, w);
                seen.push((g.text().to_owned(), t));
                if g.text() != "…" {
                    assert!(g.rect.width() <= w, "влезает в {w}: {:?}", g.text());
                }
            }
        });
        out.drop_without_applying_deltas();
        assert_eq!(
            seen[0],
            ("Привет, мир — длинная строка ячейки".to_owned(), false)
        );
        for (s, t) in &seen[1..] {
            assert!(*t, "обрезано");
            assert!(s.ends_with('…'), "{s:?}");
        }
        // Чем шире — тем длиннее (монотонность бинарного поиска).
        let lens: Vec<usize> = seen[1..].iter().map(|(s, _)| s.chars().count()).collect();
        assert!(lens.windows(2).all(|w| w[0] <= w[1]), "{lens:?}");
    }
}
