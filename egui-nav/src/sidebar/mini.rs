//! Рейка (`Mini`): всплывающий список детей пункта и подсказки.
//!
//! Список — штатный `egui::Popup` вида `Menu` (как в `egui-menu`) справа от
//! строки; открытым состоянием управляет панель: клик по строке
//! переключает, `Right`/`Enter` открывают и уводят фокус в первый пункт,
//! `Left` и переход фокуса на другую строку закрывают. Esc закрывает сам
//! `Popup`; фокус возвращается на строку рейки. В кадре Esc egui уже снял
//! фокус до начала прохода, поэтому «список был открыт» и «фокус был в
//! списке» берутся из прошлого кадра (`Mem`).

use egui::containers::menu::SubMenuButton;
use egui::{Button, Context, Id, Popup, RectAlign, Response, Ui};

use crate::common::row::Look;
use crate::common::tip;
use crate::model::{NavId, NavNode, NodeRef};
use crate::style::Side;

pub(super) use crate::common::lookup::has_children;

use super::Mem;

/// Команда списку строки, решённая до рисования.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PopupCmd {
    /// Открыть список строки и перевести фокус в первый пункт.
    Open(NavId),
    /// Закрыть открытый список.
    Close,
}

/// Что дали списки за кадр.
#[derive(Default)]
pub(super) struct PopupOut {
    /// Выбранный в списке пункт.
    pub picked: Option<NavId>,
    /// Строка, чей список открыт после рисования.
    pub open_row: Option<NavId>,
    /// Идентификаторы пунктов всех списков кадра.
    pub entries: Vec<Id>,
    /// Курсор над одной из строк рейки (для отсчёта подсказки).
    pub hovered: bool,
}

/// Список детей строки `row` (отклик `resp`). `toggle` — по строке кликнули.
pub(super) fn popup<A>(
    resp: &Response,
    row: &NavId,
    subtree: &[NavNode<'_, A>],
    depth: usize,
    toggle: bool,
    cmd: Option<&PopupCmd>,
    side: Side,
    mem: &mut Mem,
    out: &mut PopupOut,
) {
    let ctx = &resp.ctx;
    let id = Popup::default_response_id(resp);
    if toggle {
        Popup::toggle_id(ctx, id);
    }
    match cmd {
        Some(PopupCmd::Open(r)) if r == row => {
            Popup::open_id(ctx, id);
            mem.enter = Some(row.clone());
        }
        Some(PopupCmd::Close) => Popup::close_id(ctx, id),
        _ => {}
    }
    let enter = mem.enter.as_ref() == Some(row);
    let mut first = None;
    let mut picked = None;
    // Со стороны контента; не влезает — с другой.
    let (align, other) = match side {
        Side::Left => (RectAlign::RIGHT_START, [RectAlign::LEFT_START]),
        Side::Right => (RectAlign::LEFT_START, [RectAlign::RIGHT_START]),
    };
    let shown = Popup::menu(resp)
        .open_memory(None)
        .align(align)
        .align_alternatives(&other)
        .show(|ui| {
            entries(
                ui,
                subtree,
                depth + 1,
                &mut picked,
                &mut first,
                &mut out.entries,
            );
        });
    if enter && let (Some(_), Some(f)) = (&shown, first) {
        ctx.memory_mut(|m| m.request_focus(f));
        mem.enter = None;
    }
    if picked.is_some() {
        Popup::close_id(ctx, id);
        out.picked = picked;
    }
    if Popup::is_id_open(ctx, id) {
        out.open_row = Some(row.clone());
    } else if mem.enter.as_ref() == Some(row) && shown.is_none() {
        mem.enter = None;
    }
}

/// Пункты списка на глубине `depth` из `nodes` (потомки в порядке обхода).
/// Пункт с детьми — штатный `SubMenuButton`; если у него есть действие,
/// первым в подменю идёт он сам.
fn entries<A>(
    ui: &mut Ui,
    nodes: &[NavNode<'_, A>],
    depth: usize,
    picked: &mut Option<NavId>,
    first: &mut Option<Id>,
    all: &mut Vec<Id>,
) {
    let mut i = 0;
    while i < nodes.len() {
        let n = &nodes[i];
        let end = i
            + 1
            + nodes[i + 1..]
                .iter()
                .take_while(|m| m.depth > n.depth)
                .count();
        if n.depth == depth
            && !n.hidden
            && let NodeRef::Item(item) = n.node
        {
            let kids = &nodes[i + 1..end];
            if has_children(kids, depth) {
                // Первый пункт ищется только на этом уровне: подменю
                // рисуется раньше, чем известен id его кнопки.
                let r = ui
                    .add_enabled_ui(item.enabled, |ui| {
                        SubMenuButton::new(item.label.as_str())
                            .ui(ui, |ui| {
                                if item.action.is_some() {
                                    leaf(ui, n, true, picked, &mut None, all);
                                    ui.separator();
                                }
                                entries(ui, kids, depth + 1, picked, &mut None, all);
                            })
                            .0
                    })
                    .inner;
                if item.enabled {
                    first.get_or_insert(r.id);
                }
                all.push(r.id);
            } else {
                leaf(
                    ui,
                    n,
                    item.enabled && item.action.is_some(),
                    picked,
                    first,
                    all,
                );
            }
        }
        i = end;
    }
}

/// Кнопка пункта без детей.
fn leaf<A>(
    ui: &mut Ui,
    n: &NavNode<'_, A>,
    enabled: bool,
    picked: &mut Option<NavId>,
    first: &mut Option<Id>,
    all: &mut Vec<Id>,
) -> Response {
    let NodeRef::Item(item) = n.node else {
        unreachable!("в списке только пункты");
    };
    let r = ui.add_enabled(enabled, Button::new(item.label.as_str()));
    if r.clicked() {
        *picked = Some(n.id.clone());
    }
    if enabled {
        first.get_or_insert(r.id);
    }
    all.push(r.id);
    r
}

/// Подсказка с названием у строки рейки (общий слой `common::tip`, без
/// запросов кадров); при открытом списке детей подсказок нет.
pub(super) fn tooltip(
    resp: &Response,
    row: &NavId,
    label: &str,
    look: &Look<'_>,
    mem: &mut Mem,
    out: &mut PopupOut,
) {
    if mem.popup_row.is_some() {
        return;
    }
    out.hovered |= tip::show(resp, row, label, look, &mut mem.tip);
}

/// Конец кадра: список закрылся по Esc или выбором с клавиатуры — фокус
/// возвращается на его строку (`row_id`). Если пользователь кликнул
/// куда-то ещё, фокус остаётся там. Список строки, которая пропала или
/// стала недоступной, закрывается и в памяти egui.
pub(super) fn finish(
    ctx: &Context,
    mem: &mut Mem,
    out: &PopupOut,
    esc: bool,
    row_id: impl Fn(&NavId) -> Id,
) {
    if out.open_row.is_none()
        && let Some(prev) = mem.popup_row.take()
    {
        let id = row_id(&prev);
        Popup::close_id(ctx, id.with("popup"));
        if esc || mem.focus_in_popup {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
    if !out.hovered {
        mem.tip = None;
    }
    let focused = ctx.memory(|m| m.focused());
    mem.focus_in_popup = focused.is_some_and(|f| out.entries.contains(&f));
    mem.popup_row.clone_from(&out.open_row);
}
