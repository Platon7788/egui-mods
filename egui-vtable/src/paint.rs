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

use crate::api::{AccessLabels, Align, Borders, CellKind, Dir, RowStyle, TableTheme};
pub use crate::cell_paint::{
    draw_cell_spans_with_tooltip, draw_meter, meter_widget_info, meter_widget_info_with,
};
pub use crate::header_paint::{draw_header_rounded, draw_sort_arrow};
use crate::layout::{CELL_PAD_X, normalized_font};
use egui_mods_core::text::ink_center_y;

/// Зазор между иконкой-текстурой и текстом ячейки.
pub const ICON_GAP: f32 = 4.0;

/// Видимая ширина текста после иконки и clip; не рисует и не измеряет шрифты.
/// `x0..x1` уже исключают padding и, для дерева, отступ глубины/треугольника.
#[doc(hidden)]
#[must_use]
pub fn cell_text_width(
    clip: Rect,
    cell_rect: Rect,
    x0: f32,
    x1: f32,
    row_h: f32,
    leading_texture: bool,
) -> f32 {
    let advance = if leading_texture {
        cell_icon_size(row_h, x1 - x0).map_or(0.0, |size| size + ICON_GAP)
    } else {
        0.0
    };
    let clip = clip.intersect(cell_rect);
    (x1.min(clip.right()) - (x0 + advance).max(clip.left())).max(0.0)
}

/// Временно сузить clip без отдельного Ui; прежний clip восстановится и при panic.
#[doc(hidden)]
pub fn with_clip_rect<R>(ui: &mut Ui, clip: Rect, contents: impl FnOnce(&mut Ui) -> R) -> R {
    struct Restore<'a> {
        ui: &'a mut Ui,
        previous: Rect,
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            self.ui.set_clip_rect(self.previous);
        }
    }
    let previous = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(previous));
    let guard = Restore { ui, previous };
    contents(guard.ui)
}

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
    let s = (crate::layout::sanitize_row_h(row_h) - 6.0)
        .clamp(12.0, 18.0)
        .min(avail_w);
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
    (crate::layout::sanitize_row_h(row_h) * 0.38).clamp(6.5, 11.0)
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
    // Полный акцент 1 px — только клавиатурный фокус (`checkbox_focus_color`):
    // наведение — акцент 60 %, у отмеченного рамка в цвет заливки.
    let fill_color = if checked {
        checkbox_fill(theme)
    } else if hover {
        blend(theme.bg, Color32::from_white_alpha(28))
    } else {
        blend(theme.bg, Color32::from_white_alpha(14))
    };
    let stroke_color = if checked {
        fill_color
    } else if hover {
        theme.accent.gamma_multiply(0.6)
    } else {
        theme.fg_dim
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
        let stroke = Stroke::new(2.0, checkbox_mark(theme));
        painter.line_segment([p1, p2], stroke);
        painter.line_segment([p2, p3], stroke);
    }
}

/// Заливка отмеченного чекбокса.
fn checkbox_fill(theme: &TableTheme) -> Color32 {
    theme.check_fill.unwrap_or(theme.accent)
}

/// Галочка: явный `check_mark` или автоконтраст к заливке.
fn checkbox_mark(theme: &TableTheme) -> Color32 {
    theme
        .check_mark
        .unwrap_or_else(|| contrast_ink(checkbox_fill(theme)))
}

/// Цвет кольца клавиатурного фокуса чекбокса: акцент, а на отмеченном
/// (залитом акцентом) — цвет галочки, иначе кольцо сливается с заливкой.
#[must_use]
pub fn checkbox_focus_color(checked: bool, theme: &TableTheme) -> Color32 {
    if checked {
        checkbox_mark(theme)
    } else {
        theme.accent
    }
}

/// Внутренний горизонтальный отступ badge (текст → край pill'а).
pub const BADGE_PAD_X: f32 = 6.0;

/// Высота badge, ограниченная строкой. Совпадает с чекбоксом/кнопкой,
/// но всегда «сажается» в строку с зазором 2 px сверху и снизу.
#[must_use]
pub fn badge_height(row_h: f32) -> f32 {
    14.0_f32.min((crate::layout::sanitize_row_h(row_h) - 2.0).max(6.0))
}

/// Badge (`CellKind::Badge`): pill с явными `fg`/`bg`.
///
/// Возвращает `true`, если метка обрезана с «…» (не влезла в pill) —
/// вызывающий по нему решает, нужна ли подсказка с полным текстом.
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
) -> bool {
    let cell_w = (content_x1 - content_x0).max(0.0);
    if cell_w < 4.0 {
        return false;
    }
    let h = badge_height(row_h);
    let (font, mut text_g) = pill_galley(painter, label, font, h);
    let want_w = text_g.rect.width() + BADGE_PAD_X * 2.0;
    let w = want_w.min(cell_w);
    // Метка шире внутренней области pill'а — обрезаем с «…» (как `Text`),
    // полный текст остаётся в galley и в подсказке ячейки. Влезающая метка
    // не перекладывается: раскладка та же, что и раньше.
    let mut elided = false;
    if want_w > cell_w {
        (text_g, elided) =
            truncated_galley(painter, label, font, fg, inner_label_width(w, BADGE_PAD_X));
    }
    let text_w = text_g.rect.width();
    let bx0 = match align {
        Align::Left => content_x0,
        Align::Right => content_x1 - w,
        Align::Center => (content_x0 + content_x1 - w) * 0.5,
    };
    let rect = Rect::from_min_size(Pos2::new(bx0, cy - h * 0.5), Vec2::new(w, h));
    let r = egui_mods_core::sanitize::finite_or(corner_radius.unwrap_or(h * 0.5), h * 0.5)
        .clamp(0.0, h * 0.5);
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
    // (want_w > cell_w) — страховочный клип по бордюру: `Painter::galley`
    // сам не клипит, поэтому клип через локальный painter.
    let gy_c = ink_center_y(&text_g);
    let text_x = rect.center().x - text_w * 0.5;
    if want_w <= cell_w {
        painter.galley(Pos2::new(text_x, rect.center().y - gy_c), text_g, fg);
    } else {
        let clip = painter.with_clip_rect(rect);
        clip.galley(Pos2::new(text_x, rect.center().y - gy_c), text_g, fg);
    }
    elided
}

/// Шрифт подписи в пилюле высотой `h` и раскладка подписи им.
///
/// Подпись на шаг (1 pt) мельче шрифта ячейки; если чернила галлеи всё же не
/// помещаются в `h` с зазором 1 px сверху и снизу — шрифт уменьшается
/// пропорционально (шаг 0.5 pt, не мельче 5 pt). Раскладка идёт с
/// `PLACEHOLDER`: измерение (`button_rect`) и отрисовка (`draw_button`)
/// получают одну и ту же запись кэша, смена цвета раскладку не меняет.
fn pill_galley(painter: &Painter, label: &str, font: &FontId, h: f32) -> (FontId, Arc<Galley>) {
    let mut font = normalized_font(font);
    font.size = (font.size - 1.0).max(5.0);
    let mut g = painter.layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let ink = g.mesh_bounds;
    let avail = (h - 2.0).max(1.0);
    if ink.is_positive() && ink.height() > avail {
        let size = ((font.size * avail / ink.height()) * 2.0).floor() / 2.0;
        font.size = size.clamp(5.0, font.size);
        g = painter.layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER);
    }
    (font, g)
}

/// Ширина под подпись внутри формы шириной `shape_w` с отступом `pad` с
/// каждой стороны. Допуск 0.25 px гасит ошибку округления `(w + 2·pad) − 2·pad`:
/// без него подпись, ровно влезающая в «hug»-форму, получила бы лишнее «…».
fn inner_label_width(shape_w: f32, pad: f32) -> f32 {
    (shape_w - pad * 2.0).max(0.0) + 0.25
}

// ─── Общие куски таблицы и дерева (внутреннее) ─────────────────────────

/// Одна раскладка однострочного текста средствами egui, без копий префиксов.
/// Канонический текст сохраняется в galley; видимая обрезка отмечена `elided`.
#[doc(hidden)]
#[must_use]
pub fn truncated_galley(
    painter: &Painter,
    text: &str,
    font: FontId,
    _color: Color32,
    max_w: f32,
) -> (Arc<Galley>, bool) {
    // Раскладка с `PLACEHOLDER`: кэш галлей не зависит от цвета, который
    // подставляет `Painter::galley(pos, g, color)` при отрисовке.
    let job = egui_mods_core::text::elided_job(
        text,
        egui::text::TextFormat {
            font_id: normalized_font(&font),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        },
        crate::layout::dimension(max_w, 0.0),
    );
    let galley = painter.layout_job(job);
    let truncated = galley.elided;
    (galley, truncated)
}

/// Текст ячейки в границах **контента** `x0..x1` (отступы уже вычтены).
/// Возвращает `true`, если текст обрезан, — вызывающий по нему решает,
/// нужен ли tooltip, без повторной раскладки.
#[doc(hidden)]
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

/// Горизонтальный отступ подписи кнопки от края пилюли.
const BUTTON_PAD_X: f32 = 8.0;

/// Прямоугольник кнопки `CellKind::Button` в границах контента `x0..x1`:
/// ширина по тексту + 16 px, не уже 24 px и не шире контента.
#[doc(hidden)]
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
    let text_w = pill_galley(painter, label, font, btn_h).1.rect.width();
    let cell_w = (x1 - x0).max(0.0);
    let btn_w = (text_w + BUTTON_PAD_X * 2.0).max(24.0).min(cell_w);
    let bx0 = match align {
        Align::Left => x0,
        Align::Right => x1 - btn_w,
        Align::Center => (x0 + x1 - btn_w) * 0.5,
    };
    Rect::from_min_size(Pos2::new(bx0, cy - btn_h * 0.5), Vec2::new(btn_w, btn_h))
}

/// Контур пилюли в покое: тон `fg_dim`, подмешанный к фону ровно настолько,
/// чтобы контраст с фоном строки был не ниже 3:1 (нетекстовый элемент WCAG).
#[doc(hidden)]
#[must_use]
pub fn idle_outline(theme: &TableTheme) -> Color32 {
    let mut t = 0.25_f32;
    loop {
        let c = egui_mods_core::color::mix_toward(theme.bg, theme.fg_dim, t);
        if t >= 1.0 || egui_mods_core::color::contrast_ratio(c, theme.bg) >= 3.0 {
            return c;
        }
        t += 0.05;
    }
}

/// Акцент как цвет текста на заливке `fill`: сам акцент, если контраст ≥ 4.5:1,
/// иначе сдвиг к белому (на тёмной заливке) или чёрному (на светлой) до 4.5:1.
#[doc(hidden)]
#[must_use]
pub fn readable_accent(accent: Color32, fill: Color32) -> Color32 {
    use egui_mods_core::color::{contrast_ratio, mix_toward, relative_luminance};
    if contrast_ratio(accent, fill) >= 4.5 {
        return accent;
    }
    let toward = if relative_luminance(fill) < 0.5 {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    let mut t = 0.0_f32;
    while t < 1.0 {
        t += 0.05;
        let c = mix_toward(accent, toward, t);
        if contrast_ratio(c, fill) >= 4.5 {
            return c;
        }
    }
    toward
}

/// «Пилюля» кнопки. Покой: база чуть светлее фона. Hover: база светлее,
/// подпись и обводка (60 %) — акцентные. Нажатие: база темнее покоя, подпись
/// акцентная. Клавиатурный фокус: обводка 1 px акцентом. Акцентной заливки
/// нет, всё строго внутри пилюли.
#[doc(hidden)]
pub fn draw_button(
    painter: &Painter,
    rect: Rect,
    label: &str,
    resp: &Response,
    theme: &TableTheme,
    font: FontId,
    text_color: Color32,
) -> bool {
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered();
    let bg = if pressed {
        blend(theme.bg, Color32::from_white_alpha(14))
    } else if hovered {
        blend(theme.bg, Color32::from_white_alpha(40))
    } else {
        blend(theme.bg, Color32::from_white_alpha(28))
    };
    let accent_text = readable_accent(theme.accent, bg);
    let (stroke_color, text_color) = if resp.has_focus() {
        (
            theme.accent,
            if pressed || hovered {
                accent_text
            } else {
                text_color
            },
        )
    } else if pressed || hovered {
        (theme.accent.gamma_multiply(0.6), accent_text)
    } else {
        (idle_outline(theme), text_color)
    };
    painter.rect_filled(rect, CornerRadius::same(4), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, stroke_color),
        StrokeKind::Inside,
    );
    // Текст — вертикально по mesh_bounds, чтобы cap-only «Open» стоял
    // ровно по центру кнопки, а не над ним.
    // Подпись шире `rect − 2·pad` обрезается с «…» (как `Text`); влезающая
    // рисуется той же раскладкой, что мерил `button_rect` (запись кэша общая).
    let inner_w = inner_label_width(rect.width(), BUTTON_PAD_X);
    let (font, mut g) = pill_galley(&painter, label, &font, rect.height());
    let mut elided = false;
    if g.rect.width() > inner_w {
        (g, elided) = truncated_galley(&painter, label, font, text_color, inner_w);
    }
    let gy_c = ink_center_y(&g);
    let gw = g.rect.width();
    painter.galley(
        Pos2::new(rect.center().x - gw * 0.5, rect.center().y - gy_c),
        g,
        text_color,
    );
    elided
}

/// Высота чекбокса/кнопки в строке `row_h`: 14 px, но не выше строки.
#[doc(hidden)]
#[must_use]
pub fn control_height(row_h: f32) -> f32 {
    14.0_f32
        .min(crate::layout::sanitize_row_h(row_h) - 2.0)
        .max(2.0)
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
/// `allow_auto_tooltip` — автоматическая подсказка обрезанного текста;
/// пользовательская hover UI заменяет её, но сохраняет hover кнопок и прочий
/// ввод.
#[doc(hidden)]
pub fn draw_cell_with_tooltip(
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
    allow_auto_tooltip: bool,
    access: &AccessLabels,
) -> CellHit {
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(cell_rect));
    let painter = &painter;
    let font = normalized_font(font);
    let font = &font;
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
            if allow_auto_tooltip && hovered && truncated && !text.is_empty() {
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
                let mut g =
                    painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
                if g.rect.width() > (x1 - x0).max(4.0) {
                    (g, _) = truncated_galley(painter, text, font.clone(), fg, (x1 - x0).max(4.0));
                }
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
            let resp = ui.interact(
                box_rect
                    .expand(3.0)
                    .intersect(cell_rect)
                    .intersect(ui.clip_rect()),
                id.with("chk"),
                Sense::click(),
            );
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), checked, text)
            });
            draw_checkbox(painter, box_rect, checked, resp.hovered(), theme);
            if resp.has_focus() {
                // Клавиатурный фокус: 1 px строго по форме бокса.
                painter.rect_stroke(
                    box_rect,
                    CornerRadius::same(3),
                    Stroke::new(1.0, checkbox_focus_color(checked, theme)),
                    StrokeKind::Inside,
                );
            }
            if resp.clicked() {
                hit.clicked = true;
                hit.toggled = true;
            }
        }
        CellKind::Button | CellKind::ActionLink => {
            let height = theme.button_height.map_or_else(
                || control_height(row_h),
                |height| {
                    egui_mods_core::sanitize::finite_or(height, control_height(row_h))
                        .clamp(2.0, (crate::layout::sanitize_row_h(row_h) - 2.0).max(2.0))
                },
            );
            let rect = button_rect(painter, text, x0, x1, cy, height, align, font);
            let resp = ui
                .interact(
                    rect.intersect(cell_rect).intersect(ui.clip_rect()),
                    id.with("btn"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
            });
            let truncated = if kind == CellKind::ActionLink {
                let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
                if resp.hovered() {
                    painter.rect_filled(rect, CornerRadius::same(4), theme.hover);
                }
                if resp.has_focus() {
                    painter.rect_stroke(
                        rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0, theme.accent),
                        StrokeKind::Inside,
                    );
                }
                let (font, _) = pill_galley(&painter, text, font, rect.height());
                let (galley, truncated) = truncated_galley(
                    &painter,
                    text,
                    font,
                    fg,
                    inner_label_width(rect.width(), BUTTON_PAD_X),
                );
                let ink_y = egui_mods_core::text::ink_center_y(&galley);
                painter.galley(
                    Pos2::new(rect.left() + BUTTON_PAD_X, rect.center().y - ink_y),
                    galley,
                    if resp.hovered() {
                        readable_accent(theme.accent, blend(theme.bg, theme.hover))
                    } else {
                        fg
                    },
                );
                truncated
            } else {
                draw_button(painter, rect, text, &resp, theme, font.clone(), fg)
            };
            hit.clicked = resp.clicked();
            // Обрезанная подпись: полный текст — в подсказке (AccessKit-имя
            // выше уже полное).
            if allow_auto_tooltip && truncated && !text.is_empty() {
                resp.on_hover_text(text.to_owned());
            }
        }
        CellKind::Meter {
            value,
            glyph,
            colors,
        } => {
            let resp = ui.interact(
                cell_rect.intersect(ui.clip_rect()),
                id.with("meter"),
                Sense::hover(),
            );
            resp.widget_info(|| {
                crate::cell_paint::meter_widget_info_with(value, text, ui.is_enabled(), access)
            });
            draw_meter(
                painter, cell_rect, text, value, glyph, colors, font, fg, theme,
            );
        }
        CellKind::Badge {
            fg: bfg,
            bg,
            corner_radius,
        } => {
            // Некликабельный «pill» со статусом, ширина по тексту.
            let truncated = draw_badge(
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
            if allow_auto_tooltip && hovered && truncated && !text.is_empty() {
                ui.interact(cell_rect, id.with("trunc"), Sense::hover())
                    .on_hover_text(text.to_owned());
            }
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
    let owned = ui.ctx().memory(|m| m.has_focus(edit_id));
    let cancel = owned && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let font = normalized_font(&font);
    let clip = ui.clip_rect().intersect(bg_rect).intersect(edit_rect);
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(clip));
    painter.rect_filled(bg_rect.shrink(1.0), CornerRadius::same(2), theme.bg);
    let resp = ui
        .scope_builder(
            egui::UiBuilder::new()
                .id_salt(edit_id.with("cell-clip"))
                .max_rect(edit_rect),
            |ui| {
                ui.set_clip_rect(clip);
                ui.put(
                    edit_rect,
                    egui::TextEdit::singleline(buf)
                        .event_filter(egui::EventFilter {
                            tab: false,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                        })
                        .id(edit_id)
                        .frame(egui::Frame::NONE)
                        .desired_width(edit_rect.width())
                        .font(font)
                        .text_color(color),
                )
            },
        )
        .inner;
    if cancel {
        return EditOutcome::Cancel;
    }
    if std::mem::take(focus_pending) {
        resp.request_focus();
        return EditOutcome::Open;
    }
    if resp.lost_focus() {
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
    /// Видимость колонки изменена в меню шапки.
    pub hidden_changed: bool,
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

/// Отступ текста в заголовке слева/справа.
pub const HEADER_PAD_X: f32 = 6.0;
/// Ширина «горячей» зоны разделителя колонок для ресайза.
pub(crate) const RESIZE_GRAB_W: f32 = 7.0;
/// Ширина полосы прокрутки (правая полоска, не поверх текста).
pub const SCROLLBAR_W: f32 = 10.0;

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

/// Сетка с вписанной геометрией каждого отдельного примитива.
#[doc(hidden)]
pub fn draw_grid_rounded(
    painter: &Painter,
    body_rect: Rect,
    col_xs: &[f32],
    borders: &Borders,
    hair: Color32,
    row_h: f32,
    scroll_y: f32,
    outer: Rect,
    radius: f32,
) {
    if radius == 0.0 {
        draw_grid(painter, body_rect, col_xs, borders, hair, row_h, scroll_y);
        return;
    }
    let stroke = Stroke::new(1.0, hair);
    if borders.inner_v {
        for &x in col_xs.iter().skip(1).take(col_xs.len().saturating_sub(2)) {
            let segment = Rect::from_min_max(
                Pos2::new(x, body_rect.top()),
                Pos2::new(x, body_rect.bottom()),
            );
            let clip = crate::layout::rounded_vertical_clip_rect(segment, outer, radius);
            painter.vline(x, clip.y_range(), stroke);
        }
    }
    if borders.inner_h && row_h >= 1.0 {
        let mut y = body_rect.top() + row_h - scroll_y.rem_euclid(row_h);
        while y <= body_rect.bottom() {
            let segment = Rect::from_min_max(
                Pos2::new(body_rect.left(), y),
                Pos2::new(body_rect.right(), y),
            );
            let clip = crate::layout::rounded_clip_rect(segment, outer, radius);
            painter.hline(clip.x_range(), y, stroke);
            y += row_h;
        }
    }
}

/// Rounded вариант рамки; радиус совпадает с background и hit geometry.
#[doc(hidden)]
pub fn draw_frame_rounded(
    painter: &Painter,
    outer_rect: Rect,
    header_bottom: Option<f32>,
    borders: &Borders,
    hair: Color32,
    radius: f32,
) {
    if !borders.outer {
        return;
    }
    let radius = crate::layout::normalized_corner_radius(outer_rect, radius);
    let stroke = Stroke::new(1.0, hair);
    painter.rect_stroke(
        outer_rect,
        CornerRadius::same(radius as u8),
        stroke,
        StrokeKind::Inside,
    );
    if let Some(y) = header_bottom {
        let segment = Rect::from_min_max(
            Pos2::new(outer_rect.left(), y),
            Pos2::new(outer_rect.right(), y),
        );
        let clip = crate::layout::rounded_clip_rect(segment, outer_rect, radius);
        painter.hline(clip.x_range(), y, stroke);
    }
}

/// Собственный скроллбар в правой полосе: дорожка, ползунок с
/// hover-эффектом, drag ползунка и постраничный прыжок по клику в дорожку.
#[doc(hidden)]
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

    let dy = crate::pointer_gesture::delta(ui, id.with("scrollthumb"), &thumb_resp).y;
    if dy != 0.0 {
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

/// Rounded track с отдельной вписанной полосой для thumb/input.
#[doc(hidden)]
pub fn draw_scrollbar_rounded(
    ui: &mut Ui,
    id: Id,
    painter: &Painter,
    rect: Rect,
    total_rows: usize,
    rows_fitting: f32,
    theme: &TableTheme,
    scroll_row: &mut f64,
    max_scroll_row: f64,
    outer: Rect,
    radius: f32,
) {
    if radius == 0.0 {
        draw_scrollbar(
            ui,
            id,
            painter,
            rect,
            total_rows,
            rows_fitting,
            theme,
            scroll_row,
            max_scroll_row,
        );
        return;
    }
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    painter.rect_filled(
        outer,
        CornerRadius::same(crate::layout::normalized_corner_radius(outer, radius) as u8),
        blend(theme.bg, Color32::from_black_alpha(30)),
    );
    let inner = crate::layout::rounded_vertical_clip_rect(rect, outer, radius);
    if !inner.is_positive() {
        return;
    }
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(inner));
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(id.with("rounded-scrollbar"))
            .max_rect(inner),
        |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(inner));
            draw_scrollbar(
                ui,
                id,
                &painter,
                inner,
                total_rows,
                rows_fitting,
                theme,
                scroll_row,
                max_scroll_row,
            );
        },
    );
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
    has_focus && ui.input(|i| i.focused)
}

/// Нажата ли клавиша вертикальной навигации (↑ ↓ PgUp PgDn Home End).
/// Позицию курсора в отображении ищут только тогда — не каждый кадр.
#[doc(hidden)]
#[must_use]
pub fn nav_key_pressed(ui: &Ui) -> bool {
    ui.input(|i| {
        egui_mods_core::nav::NAV_KEYS
            .iter()
            .any(|&k| i.key_pressed(k))
    })
}

#[cfg(test)]
#[path = "paint_tests.rs"]
mod tests;

/// Семантика только видимой строки; label использует уже полученный текст ячейки.
#[doc(hidden)]
pub fn row_semantics(
    ui: &Ui,
    response: &Response,
    label: &str,
    selected: bool,
    position: usize,
    count: usize,
    depth: Option<usize>,
    expanded: Option<bool>,
    accessibility: bool,
) {
    // AccessKit неизменен внутри pass: enable/disable действует со следующего
    // кадра. В release без него idle metadata не потребляется; события ввода
    // и debug-информация по-прежнему проходят через widget_info.
    if !accessibility
        && !cfg!(debug_assertions)
        && !response.clicked()
        && !response.double_clicked()
        && !response.triple_clicked()
        && !response.gained_focus()
        && !response.changed()
    {
        return;
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Row,
            ui.is_enabled(),
            selected,
            label.chars().take(1024).collect::<String>(),
        )
    });
    if !accessibility {
        return;
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Row);
        node.set_selected(selected);
        node.set_row_index(position);
        if depth.is_none() {
            node.set_position_in_set(position.saturating_add(1));
            node.set_size_of_set(count);
        }
        if let Some(depth) = depth {
            node.set_level(depth.saturating_add(1));
        }
        if let Some(expanded) = expanded {
            node.set_expanded(expanded);
        }
    });
}

/// Размер текущего логического view; скрытые строки не материализуются.
#[doc(hidden)]
pub fn view_semantics(
    ui: &Ui,
    id: Id,
    count: usize,
    columns: usize,
    tree: bool,
    multi_select: bool,
) {
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(if tree {
            egui::accesskit::Role::TreeGrid
        } else {
            egui::accesskit::Role::Table
        });
        node.set_row_count(count);
        node.set_column_count(columns);
        if multi_select {
            node.set_multiselectable();
        }
    });
}

/// Для программ чтения с экрана: строка читается целиком (`cells` — тексты
/// видимых колонок), а строка под курсором объявлена текущей — фокус остаётся
/// на виджете. Зовётся, только когда AccessKit включён.
#[doc(hidden)]
pub fn row_details<'a>(
    ui: &Ui,
    widget: Id,
    row: Id,
    cursor: bool,
    cells: impl IntoIterator<Item = &'a str>,
) {
    let mut label = String::new();
    for cell in cells {
        if !label.is_empty() && !cell.is_empty() {
            label.push_str(", ");
        }
        label.push_str(cell);
        if label.len() >= 1024 {
            label.truncate(label.floor_char_boundary(1024));
            break;
        }
    }
    ui.ctx()
        .accesskit_node_builder(row, |node| node.set_label(label));
    if cursor {
        ui.ctx().accesskit_node_builder(widget, |node| {
            node.set_active_descendant(row.accesskit_id());
        });
    }
}
