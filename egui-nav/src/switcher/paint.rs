//! Рисование `Switcher`: рамка поля со значком лупы, строки списка
//! (значок на общей оси, подпись с подсветкой совпадения цветом текста,
//! путь, бейдж), приглушённые подписи групп и контейнеров, сообщение
//! пустого результата, строка подсказок клавиш.
//!
//! Состояния — сменой цвета внутри формы: наведение — текст ярче и значок в
//! цвет акцента; выбранный пункт — подложка `selected_bg` и метка 2 px у
//! левого края; клавиатурный курсор — рамка 1 px `accent` внутри строки
//! (только пока фокус в поле); совпадение — **цвет текста** `accent`, без
//! заливки; выключенный пункт — `fg_disabled` целиком, без подсветки.

use std::ops::Range;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, CornerRadius, FontId, Id, Painter, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};
use egui_mods_core::text::line_centered;

use crate::axis::row_geom;
use crate::common::row::{
    GAP, INSET_X, INSET_Y, MARKER_W, RADIUS, paint_badge, paint_glyph, paint_label,
};
use crate::model::{FlatItem, Item, NavId};
use crate::style::NavStyle;

/// Разделитель подписей в пути (ASCII: есть в любом шрифте).
const PATH_SEP: &str = " / ";
/// Наименьшее место под путь: меньше — путь не рисуется.
const PATH_MIN_W: f32 = 24.0;

/// Всё, что одинаково для строк кадра.
pub(super) struct Look<'a> {
    pub style: &'a NavStyle,
    /// Базовый id вида (id строки — `base.with(("row", id))`).
    pub base: Id,
    pub font: FontId,
    /// Шрифт подписей групп, пути, сообщения и подсказок (на шаг меньше).
    pub small_font: FontId,
    pub badge_font: FontId,
    /// Есть ли значок хоть у одного пункта источника.
    pub has_icons: bool,
    pub selected: Option<&'a NavId>,
    /// Показывать путь пункта (только при запросе: без него контекст дают
    /// подписи групп).
    pub show_path: bool,
}

/// Id строки пункта `id` вида `base`.
pub(super) fn row_id(base: Id, id: &NavId) -> Id {
    base.with(("row", id.as_str()))
}

/// Id строки пункта `id` в блоке «Недавние» (тот же пункт есть и в полном
/// списке — откликам нужны разные id).
pub(super) fn recent_row_id(base: Id, id: &NavId) -> Id {
    base.with(("recent", id.as_str()))
}

/// Строка пункта: отклик, рисунок, узел AccessKit `ListBoxOption`.
/// `recent` — строка блока «Недавние» (другой id отклика).
#[allow(clippy::too_many_arguments)]
pub(super) fn item_row<A>(
    ui: &Ui,
    rect: Rect,
    flat: &FlatItem<'_, A>,
    item: &Item<A>,
    ranges: &[Range<usize>],
    highlighted: bool,
    recent: bool,
    look: &Look<'_>,
) -> Response {
    let st = look.style;
    let enabled = flat.enabled && flat.action.is_some();
    // Строки — не точки остановки Tab: список — один курсор поля.
    let sense = if enabled {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let id = if recent {
        recent_row_id(look.base, &flat.id)
    } else {
        row_id(look.base, &flat.id)
    };
    let resp = ui.interact(rect, id, sense);
    let label = item.label.as_str();
    // Выбор помечается только в полном списке: строка «Недавних» — ярлык,
    // и в списке не бывает двух выбранных строк (в том числе для AccessKit).
    let selected = !recent && look.selected == Some(&flat.id);
    resp.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, enabled, label));
    ui.ctx()
        .accesskit_node_builder(resp.id, |n| n.set_selected(selected));
    if !ui.is_rect_visible(rect) {
        return resp;
    }

    let painter = ui.painter();
    let shape = rect.shrink2(vec2(INSET_X, INSET_Y));
    let hovered = enabled && resp.hovered();
    let (text, glyph) = if !enabled {
        (st.fg_disabled, st.fg_disabled)
    } else if hovered {
        (st.fg_hover, st.accent)
    } else if selected || highlighted {
        (st.fg_hover, st.fg_hover)
    } else {
        (st.fg, st.fg)
    };
    if selected {
        painter.rect_filled(shape, CornerRadius::same(RADIUS), st.selected_bg);
        let marker = Rect::from_center_size(
            pos2(shape.left() + MARKER_W / 2.0, shape.center().y),
            vec2(MARKER_W, shape.height() * 0.55),
        );
        painter.rect_filled(marker, CornerRadius::same(1), st.accent);
    }
    if highlighted {
        painter.rect_stroke(
            shape,
            CornerRadius::same(RADIUS),
            Stroke::new(1.0, st.accent),
            StrokeKind::Inside,
        );
    }

    let cy = rect.center().y;
    let g = row_geom(rect, 0, st, look.has_icons);
    if let Some(icon) = &item.icon {
        paint_glyph(painter, icon, g.icon_center_x, cy, glyph, st);
    }
    let mut right = g.badge_right_x - INSET_X;
    if let Some(b) = item.badge {
        right = paint_badge(painter, b, right, cy, &look.badge_font, st) - GAP;
    }
    let accent = if enabled { Some(st.accent) } else { None };
    let job = label_job(
        label,
        ranges,
        look.font.clone(),
        accent,
        (right - g.label_x).max(0.0),
    );
    let galley = painter.layout_job(job);
    let w = galley.size().x;
    let pos = line_centered(
        pos2(g.label_x + w / 2.0, cy),
        &galley,
        painter.pixels_per_point(),
    );
    painter.galley(pos, galley, text);

    let parents = flat.path.split_last().map_or(&[][..], |(_, p)| p);
    let x = g.label_x + w + GAP;
    if look.show_path && right - x >= PATH_MIN_W {
        let path = parents
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(PATH_SEP);
        if !path.is_empty() {
            paint_label(
                painter,
                &path,
                look.small_font.clone(),
                x,
                right,
                cy,
                st.fg_dim,
            );
        }
    }
    resp
}

/// Подпись `label` с многоточием по `max_w`: символы из `ranges` (индексы
/// символов) — цветом `accent`, остальное — плейсхолдером (цвет строки
/// подставит `Painter::galley`). `accent == None` — без подсветки.
pub(super) fn label_job(
    label: &str,
    ranges: &[Range<usize>],
    font: FontId,
    accent: Option<Color32>,
    max_w: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let plain = TextFormat::simple(font.clone(), Color32::PLACEHOLDER);
    match accent {
        Some(accent) if !ranges.is_empty() => {
            let hit = TextFormat::simple(font, accent);
            // Индекс символа → байт (за концом — длина строки).
            let byte = |ci: usize| label.char_indices().nth(ci).map_or(label.len(), |(b, _)| b);
            let mut at = 0;
            for r in ranges {
                let (s, e) = (byte(r.start).max(at), byte(r.end));
                if s >= e {
                    continue;
                }
                if at < s {
                    job.append(&label[at..s], 0.0, plain.clone());
                }
                job.append(&label[s..e], 0.0, hit.clone());
                at = e;
            }
            if at < label.len() {
                job.append(&label[at..], 0.0, plain);
            }
        }
        _ => job.append(label, 0.0, plain),
    }
    job.wrap = TextWrapping {
        max_width: max_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    job.break_on_newline = false;
    job
}

/// Приглушённая подпись группы или контейнера: от левого края значка (как
/// заголовок группы `Sidebar`), без значков — от отступа подписи.
pub(super) fn caption(painter: &Painter, rect: Rect, text: &str, look: &Look<'_>) {
    dim_text(painter, rect, text, look, look.has_icons);
}

/// Приглушённый текст строки `rect`: от левого края значка (`at_icon`) или
/// от отступа подписи строки без значка.
fn dim_text(painter: &Painter, rect: Rect, text: &str, look: &Look<'_>, at_icon: bool) {
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    let st = look.style;
    let g = row_geom(rect, 0, st, at_icon);
    let x = if at_icon {
        g.icon_rect.left()
    } else {
        g.label_x
    };
    let right = g.badge_right_x - INSET_X;
    paint_label(
        painter,
        text,
        look.small_font.clone(),
        x,
        right,
        rect.center().y,
        st.fg_dim,
    );
}

/// Строка-сообщение (пустой результат): приглушённый текст и узел
/// AccessKit `Label`.
pub(super) fn message(ui: &Ui, rect: Rect, id: Id, text: &str, look: &Look<'_>) {
    let resp = ui.interact(rect, id, Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    dim_text(ui.painter(), rect, text, look, false);
}

/// Рамка поля фильтра: 1 px внутри формы (`accent` при фокусе, иначе
/// `line`), без заливки; лупа на оси значков.
pub(super) fn field_frame(painter: &Painter, rect: Rect, focused: bool, st: &NavStyle) {
    let shape = rect.shrink2(vec2(INSET_X, INSET_Y));
    let border = if focused { st.accent } else { st.line };
    painter.rect_stroke(
        shape,
        CornerRadius::same(RADIUS),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    // Лупа рисуется линиями: не зависит от шрифтов.
    let g = row_geom(rect, 0, st, true);
    let s = (st.icon_size * 0.75).min(rect.height() * 0.6).max(0.0);
    let r = s * 0.36;
    let c = pos2(g.icon_center_x - s * 0.12, rect.center().y - s * 0.12);
    let color = if focused { st.fg } else { st.fg_dim };
    let stroke = Stroke::new(1.3, color);
    painter.circle_stroke(c, r, stroke);
    let d = std::f32::consts::FRAC_1_SQRT_2;
    painter.line_segment(
        [
            pos2(c.x + r * d, c.y + r * d),
            pos2(c.x + s * 0.5, c.y + s * 0.5),
        ],
        stroke,
    );
}

/// Строка подсказок клавиш: линия сверху и приглушённый текст.
pub(super) fn hint_bar(painter: &Painter, rect: Rect, text: &str, look: &Look<'_>) {
    let st = look.style;
    painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, st.line));
    let g = row_geom(rect, 0, st, false);
    let right = g.badge_right_x;
    paint_label(
        painter,
        text,
        look.small_font.clone(),
        g.label_x,
        right,
        rect.center().y,
        st.fg_dim,
    );
}
