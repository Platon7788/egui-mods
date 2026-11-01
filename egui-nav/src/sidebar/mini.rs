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
use egui::{
    Button, Context, CornerRadius, Id, LayerId, Order, Popup, Rect, RectAlign, Response, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use egui_mods_core::sanitize::non_negative_or;

use crate::model::{NavId, NavNode, NodeRef};
use crate::style::Side;

use super::Mem;
use super::row::Look;

/// Внутренний отступ подсказки.
const TIP_PAD: egui::Vec2 = vec2(8.0, 4.0);
/// Зазор между строкой и подсказкой.
const TIP_GAP: f32 = 6.0;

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

/// Есть ли у узла видимые дети. `subtree` — потомки узла в порядке обхода.
pub(super) fn has_children<A>(subtree: &[NavNode<'_, A>], depth: usize) -> bool {
    subtree.iter().any(|n| !n.hidden && n.depth == depth + 1)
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

/// Подсказка с названием у строки рейки (со стороны контента), после
/// `interaction.tooltip_delay` неподвижного наведения.
///
/// Своя фигура на слое `Order::Tooltip`, а не штатный `Tooltip`: тот, пока
/// показан, просит перерисовку каждый кадр (проверено на egui 0.37), а
/// простой панели должен стоить 0 кадров. Ожидание задержки — один
/// отложенный кадр (`request_repaint_after_secs`). Нажатие кнопки мыши
/// прячет подсказку и начинает отсчёт заново; при открытом списке детей
/// подсказок нет.
pub(super) fn tooltip(
    resp: &Response,
    row: &NavId,
    label: &str,
    look: &Look<'_>,
    mem: &mut Mem,
    out: &mut PopupOut,
) {
    if !resp.hovered() || mem.popup_row.is_some() || label.is_empty() {
        return;
    }
    out.hovered = true;
    let ctx = &resp.ctx;
    let (now, pressed) = ctx.input(|i| (i.time, i.pointer.any_down() || i.pointer.any_released()));
    let since = match &mem.tip {
        Some((r, t)) if r == row && !pressed => *t,
        _ => {
            mem.tip = Some((row.clone(), now));
            now
        }
    };
    let delay = f64::from(non_negative_or(
        ctx.global_style().interaction.tooltip_delay,
        0.5,
    ));
    let wait = since + delay - now;
    if wait > 0.0 {
        ctx.request_repaint_after_secs(wait as f32);
        return;
    }
    let st = look.style;
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, resp.id.with("tip")));
    let galley = painter.layout_no_wrap(label.to_owned(), look.font.clone(), st.fg_hover);
    let size = galley.size() + 2.0 * TIP_PAD;
    let x = match look.side {
        Side::Left => resp.rect.right() + TIP_GAP,
        Side::Right => resp.rect.left() - TIP_GAP - size.x,
    };
    let rect = Rect::from_min_size(pos2(x, resp.rect.center().y - size.y / 2.0), size);
    painter.rect(
        rect,
        CornerRadius::same(4),
        st.bg,
        Stroke::new(1.0, st.line),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + TIP_PAD, galley, st.fg_hover);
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
