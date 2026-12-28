//! Рисование строки: значок на оси, подпись с многоточием, бейдж и стрелка
//! раскрытия справа (в рейке — только значок или первая буква и точка
//! бейджа); состояния — сменой цвета внутри формы строки.
//!
//! Общая для видов: `Sidebar` (строки дерева и рейка `Mini`) и `Rail`
//! (разделы и кнопки закреплённого низа). `Switcher` рисует строки сам, но
//! берёт отсюда значок, подпись, бейдж и общие размеры формы.

use egui::text::TextFormat;
use egui::{
    Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use egui_mods_core::sanitize::clamp_or;
use egui_mods_core::text::{elided_job, ink_centered, line_centered};

use crate::axis::row_geom;
use crate::model::{Badge, BadgeKind, Glyph, NavId, NavNode, NodeRef};
use crate::reorder::Frame;
use crate::rows::{Row, RowKind};
use crate::style::{NavStyle, Side};

/// Отступ формы строки от краёв панели по горизонтали.
pub(crate) const INSET_X: f32 = 4.0;
/// Отступ формы строки сверху и снизу.
pub(crate) const INSET_Y: f32 = 1.0;
/// Ширина места под стрелку раскрытия.
const CHEVRON_W: f32 = 8.0;
/// Зазор между элементами справа (стрелка, бейдж, подпись).
pub(crate) const GAP: f32 = 6.0;
/// Правый отступ подписи заголовка панели.
pub(crate) const RIGHT_PAD: f32 = 8.0;
/// Радиус точки бейджа.
const DOT_R: f32 = 3.0;

/// Шрифты строки от основного `body`: заголовка (группы, подписи
/// `Switcher`) — на 2 pt меньше, числа бейджа — на 3 pt меньше.
pub(crate) fn fonts(body: &FontId) -> (FontId, FontId) {
    let step = |d: f32| FontId::new((body.size - d).max(1.0), body.family.clone());
    (step(2.0), step(3.0))
}

/// Метка выбора у внешнего края формы `shape` (`marker_width` стиля; `0` —
/// без метки).
pub(crate) fn paint_marker(painter: &Painter, shape: Rect, side: Side, st: &NavStyle) {
    let w = st.marker_width;
    if w <= 0.0 {
        return;
    }
    let x = match side {
        Side::Left => shape.left() + w / 2.0,
        Side::Right => shape.right() - w / 2.0,
    };
    let marker = Rect::from_center_size(pos2(x, shape.center().y), vec2(w, shape.height() * 0.55));
    painter.rect_filled(marker, CornerRadius::same(1), st.accent);
}

/// Всё, что одинаково для строк кадра.
pub(crate) struct Look<'a> {
    pub style: &'a NavStyle,
    /// Базовый id панели (id строки — `base.with(("row", id))`).
    pub base: Id,
    pub font: FontId,
    pub title_font: FontId,
    pub badge_font: FontId,
    pub has_icons: bool,
    pub side: Side,
    /// Выбранный пункт (для AccessKit).
    pub selected: Option<NavId>,
    /// Строка с подложкой и меткой выбора: выбранная, а в `Mini` — её
    /// предок верхнего уровня.
    pub marked: Option<NavId>,
    pub tab_stop: Option<NavId>,
    /// Режим рейки: только значки, бейдж-число → точка. В рейке у группы
    /// (раздел `Rail`) рисуется её значок `Group::icon`.
    pub mini: bool,
    /// Роль строки в AccessKit (`TreeItem` у `Sidebar` и панели `Rail`;
    /// `Tab`/`Button` у рейки `Rail`). `selected` ставится только у `Tab`
    /// и `TreeItem`.
    pub role: Role,
    /// Глубина строки без отступа подписи: 1 у `Sidebar` (0 — заголовок
    /// группы), 0 у панели `Rail` (её строки — с нуля, без заголовка).
    pub indent_base: u8,
    /// Перетаскивание порядка кадра; `None` — `reorder(false)`: строка
    /// рисуется и чувствует ввод как без этой возможности.
    pub dnd: Option<&'a Frame>,
}

/// Строка `row` в прямоугольнике `rect`: отклик, рисунок, узел AccessKit.
pub(crate) fn paint<A>(
    ui: &Ui,
    rect: Rect,
    row: &Row,
    node: &NavNode<'_, A>,
    look: &Look<'_>,
) -> Response {
    let st = look.style;
    let id = look.base.with(("row", row.id.as_str()));
    // Roving focus: фокусируется (и попадает в обход Tab) только одна строка.
    let mut sense = if !row.enabled {
        Sense::hover()
    } else if look.tab_stop.as_ref() == Some(&row.id) {
        Sense::click()
    } else {
        Sense::CLICK
    };
    // Чувствительность к перетаскиванию — только у перетаскиваемой строки
    // вида с `reorder(true)`; без фокусируемости сверх той, что уже есть.
    let draggable = look.dnd.is_some_and(|d| d.draggable(row, node));
    if draggable {
        sense |= Sense::DRAG;
    }
    let resp = ui.interact(rect, id, sense);
    if let Some(d) = look.dnd {
        d.track(ui, &resp, row, node, draggable);
    }
    let dragged = look.dnd.and_then(Frame::dragged) == Some(&row.id);
    // egui 0.37 сам к фокусу не прокручивает. Фокус приходит стрелками,
    // Tab/Shift+Tab и запросом AccessKit — во всех случаях строка в кадре
    // получения фокуса прокручивается в видимую часть.
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }

    let (label, icon, badge) = match node.node {
        // Значок группы — только в рейке (раздел `Rail`): у заголовка группы
        // в развёрнутой панели место значка занимает подпись.
        NodeRef::Group(g) => (
            g.title.as_str(),
            g.icon.as_ref().filter(|_| look.mini),
            g.badge,
        ),
        NodeRef::Item(i) => (i.label.as_str(), i.icon.as_ref(), i.badge),
    };
    let header = row.kind == RowKind::GroupHeader;
    let selected = look.marked.as_ref() == Some(&row.id);

    resp.widget_info(|| WidgetInfo::labeled(look.role, row.enabled, label));
    let selectable = matches!(look.role, Role::Tab | Role::TreeItem);
    ui.ctx().accesskit_node_builder(resp.id, |n| {
        if selectable {
            n.set_selected(look.selected.as_ref() == Some(&row.id));
        }
        if row.expandable {
            n.set_expanded(row.expanded);
        }
    });

    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let painter = ui.painter();
    let shape = rect.shrink2(vec2(INSET_X, INSET_Y));
    let hovered = row.enabled && resp.hovered();
    let (text, glyph) = if !row.enabled {
        (st.fg_disabled, st.fg_disabled)
    } else if dragged {
        // Перетаскиваемая строка приглушена (цветом внутри формы).
        (st.fg_dim, st.fg_dim)
    } else if hovered {
        (st.fg_hover, st.accent)
    } else if selected {
        (st.fg_hover, st.fg_hover)
    } else if header {
        (st.fg_dim, st.fg_dim)
    } else {
        (st.fg, st.fg)
    };
    let glyph = icon
        .and_then(|i| i.color)
        .filter(|_| row.enabled && !dragged && !hovered)
        .unwrap_or(glyph);

    if selected {
        painter.rect_filled(shape, CornerRadius::same(st.corner_radius), st.selected_bg);
        paint_marker(painter, shape, look.side, st);
    }
    // Пока идёт перетаскивание, кольцо фокуса не рисуется: рамка `Into`
    // той же формы иначе на нём не видна. Без `reorder(true)` — как прежде.
    if resp.has_focus() && look.dnd.and_then(Frame::dragged).is_none() {
        painter.rect_stroke(
            shape,
            CornerRadius::same(st.corner_radius),
            Stroke::new(1.0, st.accent),
            StrokeKind::Inside,
        );
    }

    let cy = rect.center().y;
    // Подпись заголовка группы — у левого края значка (та же ось), подписи
    // пунктов — после места под значок со сдвигом на глубину.
    let depth = row.depth.saturating_sub(look.indent_base);
    let g = row_geom(rect, depth, st, look.has_icons);
    let label_x = if header && look.has_icons {
        g.icon_rect.left()
    } else {
        g.label_x
    };
    if look.mini {
        // Рейка: значок (без него — первая буква подписи) на той же оси,
        // бейдж любого вида — точкой у правого верхнего угла значка.
        let letter;
        let icon = match icon {
            Some(i) => Some(i),
            None => {
                letter = label
                    .chars()
                    .next()
                    .map(|c| Glyph::new(c.to_uppercase().collect::<String>()));
                letter.as_ref()
            }
        };
        if let Some(icon) = icon {
            paint_glyph(painter, icon, g.icon_center_x, cy, glyph, st);
        }
        if let Some(b) = badge {
            let r = DOT_R;
            let c = pos2(g.icon_rect.right() + 1.0, g.icon_rect.top() + r - 1.0);
            painter.circle_filled(c, r, badge_color(b, st));
        }
        return resp;
    }
    if let Some(icon) = icon {
        paint_glyph(painter, icon, g.icon_center_x, cy, glyph, st);
    }

    let mut right = g.badge_right_x - INSET_X;
    if row.expandable {
        let c = pos2(right - CHEVRON_W / 2.0, cy);
        paint_chevron(
            painter,
            c,
            row.expanded,
            if header { text } else { st.fg_dim },
        );
        right -= CHEVRON_W + GAP;
    }
    if let Some(b) = badge {
        right = paint_badge(painter, b, right, cy, &look.badge_font, st) - GAP;
    }
    let font = if header {
        look.title_font.clone()
    } else {
        look.font.clone()
    };
    paint_label(painter, label, font, label_x, right, cy, text);
    resp
}

/// Подпись от `x` до `right` (длинная — с многоточием), по центру строки
/// по метрикам шрифта (общая базовая линия у соседних строк).
pub(crate) fn paint_label(
    painter: &Painter,
    text: &str,
    font: FontId,
    x: f32,
    right: f32,
    cy: f32,
    color: Color32,
) {
    let max_w = (right - x).max(0.0);
    let job = elided_job(text, TextFormat::simple(font, Color32::PLACEHOLDER), max_w);
    let galley = painter.layout_job(job);
    let center = pos2(x + galley.size().x / 2.0, cy);
    let pos = line_centered(center, &galley, painter.pixels_per_point());
    painter.galley(pos, galley, color);
}

/// Глиф значка с центром на оси `axis_x`, по чернилам. Размер шрифта
/// зажат в `1..=Glyph::MAX_SIZE`, без шрифта — `icon_size` стиля.
pub(crate) fn paint_glyph(
    painter: &Painter,
    glyph: &Glyph,
    axis_x: f32,
    cy: f32,
    color: Color32,
    st: &NavStyle,
) {
    let font = match &glyph.font {
        Some(f) => FontId::new(
            clamp_or(f.size, 1.0, Glyph::MAX_SIZE, st.icon_size),
            f.family.clone(),
        ),
        None => FontId::proportional(st.icon_size.min(Glyph::MAX_SIZE)),
    };
    let galley = painter.layout_no_wrap(glyph.text.clone(), font, Color32::PLACEHOLDER);
    let pos = ink_centered(pos2(axis_x, cy), &galley, painter.pixels_per_point());
    painter.galley(pos, galley, color);
}

/// Горизонтальная стрелка «›» (`right`) или «‹» с центром `c`.
pub(crate) fn paint_arrow(painter: &Painter, c: Pos2, right: bool, color: Color32) {
    let s = 3.0;
    let dx = if right { s / 2.0 } else { -s / 2.0 };
    let stroke = Stroke::new(1.5, color);
    let tip = pos2(c.x + dx, c.y);
    painter.line_segment([pos2(c.x - dx, c.y - s), tip], stroke);
    painter.line_segment([tip, pos2(c.x - dx, c.y + s)], stroke);
}

/// Стрелка раскрытия: «›» свёрнуто, «⌄» раскрыто.
fn paint_chevron(painter: &Painter, c: Pos2, open: bool, color: Color32) {
    let s = 3.0;
    let stroke = Stroke::new(1.5, color);
    let pts = if open {
        [
            pos2(c.x - s, c.y - s / 2.0),
            pos2(c.x, c.y + s / 2.0),
            pos2(c.x + s, c.y - s / 2.0),
        ]
    } else {
        [
            pos2(c.x - s / 2.0, c.y - s),
            pos2(c.x + s / 2.0, c.y),
            pos2(c.x - s / 2.0, c.y + s),
        ]
    };
    painter.line_segment([pts[0], pts[1]], stroke);
    painter.line_segment([pts[1], pts[2]], stroke);
}

/// Бейдж, прижатый правым краем к `right`; возвращает его левый край.
pub(crate) fn paint_badge(
    painter: &Painter,
    b: Badge,
    right: f32,
    cy: f32,
    font: &FontId,
    st: &NavStyle,
) -> f32 {
    let color = badge_color(b, st);
    match b.value {
        Some(v) => {
            let text = if v > 99 {
                "99+".to_owned()
            } else {
                v.to_string()
            };
            let galley = painter.layout_no_wrap(text, font.clone(), Color32::PLACEHOLDER);
            let w = galley.size().x;
            let pos = ink_centered(
                pos2(right - w / 2.0, cy),
                &galley,
                painter.pixels_per_point(),
            );
            painter.galley(pos, galley, color);
            right - w
        }
        None => {
            let r = DOT_R;
            painter.circle_filled(pos2(right - r, cy), r, color);
            right - 2.0 * r
        }
    }
}

/// Цвет бейджа по его виду.
fn badge_color(b: Badge, st: &NavStyle) -> Color32 {
    match b.kind {
        BadgeKind::Neutral => st.fg_dim,
        BadgeKind::Warning => st.warn,
        BadgeKind::Critical => st.critical,
    }
}
