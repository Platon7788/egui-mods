//! Заголовок панели: логотип на оси значков, название и кнопка
//! сворачивания (`collapsible`).
//!
//! В `Expanded` кнопка — квадрат у правого края заголовка; в `Mini`
//! кнопкой «развернуть» служит весь заголовок (логотип остаётся на оси, как
//! в развёрнутой панели). Идентификатор кнопки в обоих режимах один, поэтому
//! фокус клавиатуры переживает переключение.

use egui::{
    CornerRadius, Id, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use crate::axis::row_geom;
use crate::style::Side;

use super::Header;
use crate::common::row::{self, Look, paint_glyph};

/// Доступное имя кнопки в развёрнутой панели (по умолчанию).
pub(super) const COLLAPSE_LABEL: &str = "Свернуть панель";
/// Доступное имя кнопки в рейке (по умолчанию).
pub(super) const EXPAND_LABEL: &str = "Развернуть панель";

/// Кнопка сворачивания: id и доступные имена «свернуть» / «развернуть».
pub(super) struct Toggle<'a> {
    pub id: Id,
    pub collapse: &'a str,
    pub expand: &'a str,
}

/// Наибольшая сторона кнопки сворачивания.
const BUTTON: f32 = 24.0;
/// Отступ кнопки и формы фокуса от краёв заголовка.
const INSET: f32 = 4.0;
/// Зазор между названием и кнопкой.
const GAP: f32 = 6.0;
/// Скругление формы кнопки.
const RADIUS: u8 = 4;

/// Рисует заголовок в `rect`. `toggle` — кнопка сворачивания (`None` —
/// панель не сворачивается). Возвращает отклик кнопки.
pub(super) fn paint(
    ui: &Ui,
    rect: Rect,
    header: Option<&Header>,
    look: &Look<'_>,
    toggle: Option<Toggle<'_>>,
) -> Option<Response> {
    let st = look.style;
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let g = row_geom(rect, 0, st, look.has_icons);
    let cy = rect.center().y;

    let button = toggle.map(|t| {
        let r = if look.mini {
            rect.shrink2(vec2(INSET, 1.0))
        } else {
            let side = BUTTON.min(rect.height()).max(0.0);
            Rect::from_center_size(
                pos2(rect.right() - INSET - side / 2.0, cy),
                vec2(side, side),
            )
        };
        let resp = ui.interact(r, t.id, Sense::click());
        let label = if look.mini { t.expand } else { t.collapse };
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        resp
    });
    let hovered = button.as_ref().is_some_and(Response::hovered);

    if let Some(logo) = header.and_then(|h| h.logo.as_ref()) {
        let color = if look.mini && hovered {
            st.fg_hover
        } else {
            st.fg
        };
        paint_glyph(&painter, logo, g.icon_center_x, cy, color, st);
    } else if look.mini && button.is_some() {
        // Без логотипа в рейке видна стрелка «развернуть» на оси.
        let color = if hovered { st.fg_hover } else { st.fg_dim };
        row::paint_arrow(
            &painter,
            pos2(g.icon_center_x, cy),
            outward(look.side),
            color,
        );
    }

    if !look.mini {
        let mut right = rect.right() - row::RIGHT_PAD;
        if let Some(b) = &button {
            let color = if hovered { st.fg_hover } else { st.fg_dim };
            row::paint_arrow(&painter, b.rect.center(), inward(look.side), color);
            right = b.rect.left() - GAP;
        }
        if let Some(h) = header {
            row::paint_label(
                &painter,
                &h.title,
                look.font.clone(),
                g.label_x,
                right,
                cy,
                st.fg,
            );
        }
    }

    if let Some(b) = &button
        && b.has_focus()
    {
        painter.rect_stroke(
            b.rect,
            CornerRadius::same(RADIUS),
            Stroke::new(1.0, st.accent),
            StrokeKind::Inside,
        );
    }
    button
}

/// Направление «свернуть»: к внешнему краю окна.
fn inward(side: Side) -> bool {
    side == Side::Right
}

/// Направление «развернуть»: от внешнего края.
fn outward(side: Side) -> bool {
    side == Side::Left
}
