//! Рисование рейки `Rail`: верхняя ячейка (над разделами при включённой
//! панели; в режиме «только рейка» с `panel_collapsible` — кнопка
//! «развернуть»), разделы в прокрутке без полосы, закреплённый низ.

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Id, Layout, Rect, Response, Role, ScrollArea, Stroke, Ui, UiBuilder, pos2, vec2,
};

use crate::common::header::{self, Toggle};
use crate::common::row::{self, Look};
use crate::common::{PINNED_GAP, label_of, tip};
use crate::model::NavId;
use crate::rows::Row;

use super::strip::Strip;

/// Что дала рейка за кадр рисования.
pub(super) struct Painted {
    /// Строка, по которой кликнули.
    pub clicked: Option<NavId>,
    /// Курсор над строкой (отсчёт подсказки идёт или она показана).
    pub hovered: bool,
    /// Отклик кнопки «развернуть» в верхней ячейке.
    pub toggle: Option<Response>,
}

/// Входы рисования рейки.
pub(super) struct Rail<'a> {
    pub id: Id,
    /// Прямоугольник рейки (ширина `mini_width`).
    pub rect: Rect,
    pub clip: Rect,
    /// Высота верхней ячейки (0 — её нет).
    pub top_h: f32,
    pub tooltips: bool,
    /// Кнопка «развернуть» в верхней ячейке.
    pub toggle: Option<Toggle<'a>>,
}

/// Рисует рейку; `look` — общий вид строк рейки (`mini`, роль `Tab`), у
/// кнопок низа роль меняется на `Button`. `tip_mem` — память подсказки.
pub(super) fn paint<A>(
    ui: &mut Ui,
    r: Rail<'_>,
    s: &Strip<'_, '_, A>,
    look: &mut Look<'_>,
    tip_mem: &mut Option<(NavId, f64)>,
) -> Painted {
    let st = look.style;
    let row_h = st.row_height;
    let h = r.rect.height();
    let pinned_h = if s.pinned.is_empty() {
        0.0
    } else {
        PINNED_GAP + row_h * s.pinned.len() as f32
    };
    // Закреплённый низ важнее верхней ячейки, она — разделов.
    let pinned_h = pinned_h.min(h);
    let top_h = r.top_h.min(h - pinned_h).max(0.0);
    let rect = r.rect;
    let top_rect = Rect::from_min_size(rect.min, vec2(rect.width(), top_h));
    let pinned_rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - pinned_h), rect.max);
    let sections_rect = Rect::from_min_max(
        pos2(rect.left(), top_rect.bottom()),
        pos2(rect.right(), pinned_rect.top()),
    );

    let toggle = r.toggle.filter(|_| top_h > 0.0).and_then(|t| {
        let mut top_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(r.id.with("rail-top"))
                .max_rect(top_rect),
        );
        top_ui.set_clip_rect(top_rect.intersect(r.clip));
        header::paint(&top_ui, top_rect, None, look, Some(t))
    });

    let mut clicked: Option<NavId> = None;
    let mut hovered = false;
    let lookup = &s.lookup;
    let mut draw = |ui: &mut Ui, rows: &[Row], look: &Look<'_>| {
        for row in rows {
            let (_, rr) = ui.allocate_space(vec2(ui.available_width(), row_h));
            let Some(node) = lookup.get(&row.id) else {
                continue;
            };
            let resp = row::paint(ui, rr, row, node, look);
            if resp.clicked() {
                clicked = Some(row.id.clone());
            }
            if r.tooltips {
                hovered |= tip::show(&resp, &row.id, label_of(node), look, tip_mem);
            }
        }
    };
    // Разделы — `TabList`; область строится и при нулевой высоте, чтобы
    // разделы оставались в AccessKit и держали фокус.
    {
        let mut list_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(r.id.with("sections"))
                .max_rect(sections_rect)
                .layout(Layout::top_down(Align::Min))
                .accessibility_role(Role::TabList),
        );
        list_ui.set_clip_rect(sections_rect.intersect(r.clip));
        ScrollArea::vertical()
            .id_salt(r.id.with("scroll"))
            .auto_shrink([false, false])
            .max_height(sections_rect.height())
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(&mut list_ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                draw(ui, &s.sections, look);
                if let Some(d) = look.dnd {
                    d.autoscroll(ui);
                }
            });
    }
    if pinned_h > 0.0 {
        let mut pinned_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(r.id.with("pinned"))
                .max_rect(pinned_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        pinned_ui.set_clip_rect(pinned_rect.intersect(r.clip));
        pinned_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let y = pinned_rect.top() + PINNED_GAP / 2.0;
        pinned_ui
            .painter()
            .hline(pinned_rect.x_range(), y, Stroke::new(1.0, st.line));
        pinned_ui.add_space(PINNED_GAP);
        // Кнопки — без `selected` в AccessKit (его ставит только `Tab`).
        look.role = Role::Button;
        draw(&mut pinned_ui, &s.pinned, look);
    }
    Painted {
        clicked,
        hovered,
        toggle,
    }
}
