//! Панель дерева активного раздела `Rail`: заголовок с названием раздела
//! (и кнопкой сворачивания), дерево строк раздела в прокрутке.
//!
//! Строки, клик и клавиши дерева — общие с `Sidebar` (`common::session`,
//! `common::keyboard`, `common::row`); своё у панели только одно: `Left` на
//! строке верхнего уровня, которой нечего сворачивать, уводит фокус на
//! рейку.

use egui::{Align, Id, Layout, Rect, Response, Role, ScrollArea, Ui, UiBuilder, pos2, vec2};

use crate::common::header::{self, Header, Toggle};
use crate::common::keyboard;
use crate::common::row::{self, Look};
use crate::common::session::Session;
use crate::keys::NavKey;
use crate::model::{NavId, NodeRef};
use crate::rows::Row;

/// Что дала панель за кадр рисования.
pub(super) struct Painted {
    /// Строка, по которой кликнули.
    pub clicked: Option<NavId>,
    /// Отклик кнопки сворачивания в заголовке.
    pub toggle: Option<Response>,
}

/// Рисует панель в `lay` (раскладка по целевой ширине) с обрезкой `clip`:
/// заголовок с названием раздела `title`, ниже — строки `p.rows` в
/// прокрутке внутри узла AccessKit `Role::Tree` с тем же именем.
pub(super) fn paint<A>(
    ui: &mut Ui,
    id: Id,
    lay: Rect,
    clip: Rect,
    p: &Session<'_, '_, '_, A>,
    title: Option<&str>,
    look: &Look<'_>,
    toggle: Option<Toggle<'_>>,
) -> Painted {
    let st = look.style;
    let header_h = st.header_height.min(lay.height());
    let header_rect = Rect::from_min_size(lay.min, vec2(lay.width(), header_h));
    let tree_rect = Rect::from_min_max(pos2(lay.left(), header_rect.bottom()), lay.max);

    let mut header_ui = ui.new_child(
        UiBuilder::new()
            .id_salt(id.with("panel-header"))
            .max_rect(header_rect),
    );
    header_ui.set_clip_rect(header_rect.intersect(clip));
    let head = title.map(Header::new);
    let toggle = header::paint(&header_ui, header_rect, head.as_ref(), look, toggle);

    // Область строится и при нулевой высоте: строки остаются в дереве
    // AccessKit и держат фокус клавиатуры.
    let mut tree = UiBuilder::new()
        .id_salt(id.with("panel-tree"))
        .max_rect(tree_rect)
        .layout(Layout::top_down(Align::Min))
        .accessibility_role(Role::Tree);
    if let Some(t) = title {
        tree = tree.accessibility_label(t.to_owned());
    }
    let mut tree_ui = ui.new_child(tree);
    tree_ui.set_clip_rect(tree_rect.intersect(clip));
    let mut clicked = None;
    ScrollArea::vertical()
        .id_salt(id.with("panel-scroll"))
        .auto_shrink([false, false])
        .max_height(tree_rect.height())
        .show(&mut tree_ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for r in &p.rows {
                let (_, rr) = ui.allocate_space(vec2(ui.available_width(), st.row_height));
                let Some(node) = p.lookup.get(&r.id) else {
                    continue;
                };
                if row::paint(ui, rr, r, node, look).clicked() {
                    clicked = Some(r.id.clone());
                }
            }
            if let Some(d) = look.dnd {
                d.autoscroll(ui);
            }
        });
    Painted { clicked, toggle }
}

/// Клавиши дерева от строки `current`. Возвращает строку, на которую
/// перенести фокус (если она другая), и «вернуться на рейку»: `Left` на
/// строке верхнего уровня, которую нечего сворачивать; клавиши кадра после
/// него не применяются.
pub(super) fn keys<A: Clone>(
    keys: &[NavKey],
    current: NavId,
    p: &mut Session<'_, '_, '_, A>,
) -> (Option<NavId>, bool) {
    let start = current.clone();
    let mut cur = current;
    for &k in keys {
        if k == NavKey::Left && at_root(&p.rows, &cur) {
            return ((cur != start).then_some(cur), true);
        }
        if let Some(t) = keyboard::apply(&[k], cur.clone(), p) {
            cur = t;
        }
    }
    ((cur != start).then_some(cur), false)
}

/// Строка верхнего уровня, которую нечего сворачивать.
fn at_root(rows: &[Row], id: &NavId) -> bool {
    rows.iter()
        .find(|r| &r.id == id)
        .is_some_and(|r| r.depth == 0 && !(r.expandable && r.expanded))
}

/// Точка остановки Tab панели: строка с фокусом, иначе выбранная
/// включённая, иначе первая включённая.
pub(super) fn tab_stop<A>(
    p: &Session<'_, '_, '_, A>,
    is_focused: impl Fn(&NavId) -> bool,
) -> Option<NavId> {
    let sel = p.state.selected();
    p.rows
        .iter()
        .find(|r| is_focused(&r.id))
        .or_else(|| p.rows.iter().find(|r| r.enabled && Some(&r.id) == sel))
        .or_else(|| p.rows.iter().find(|r| r.enabled))
        .map(|r| r.id.clone())
}

/// Есть ли значок хоть у одного видимого пункта раздела `section`: тогда
/// подписи всех строк панели начинаются после места под значок.
pub(super) fn has_icons<A>(p: &Session<'_, '_, '_, A>, section: &NavId) -> bool {
    p.lookup
        .subtree(section)
        .iter()
        .any(|n| !n.hidden && matches!(n.node, NodeRef::Item(i) if i.icon.is_some()))
}
