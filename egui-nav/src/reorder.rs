//! Перетаскивание порядка пунктов и групп (opt-in): `Sidebar::reorder` и
//! `Rail::reorder`.
//!
//! Вид порядок не меняет: брошенная перестановка один раз приходит в
//! `NavOutput::reorder`, применяет её приложение. Без `reorder(true)` этого
//! модуля в кадре нет: у строк нет чувствительности к перетаскиванию, нет
//! состояния, рисования и разбора целей.
//!
//! Жест: нажатие на перетаскиваемой строке и сдвиг дальше штатного порога
//! egui (до порога это клик — выбор и раскрытие как обычно). Перетаскиваемый
//! узел живёт в `egui::DragAndDrop` (payload [`NavDrag`] с id вида): штатный
//! плагин egui снимает его по Esc (отмена) и по отпусканию. Пока кнопка
//! зажата — перетаскиваемая строка приглушена, место вставки отмечено
//! (линия 2 px цвета `accent` внутри полосы цели для `Before`/`After`, рамка
//! 1 px внутри строки для `Into`, без заливки), курсор `Grabbing`, у края
//! прокрутки список прокручивается. В кадре отпускания над допустимой целью
//! — `Reorder`; мимо цели, правой кнопкой, при потере фокуса окна или
//! исчезновении узла из `Nav` — ничего.
//!
//! Чистая часть — разбор цели по строкам кадра — в `resolve`.

mod resolve;

use std::cell::RefCell;

use egui::style::ScrollAnimation;
use egui::{
    Context, CornerRadius, CursorIcon, DragAndDrop, Id, PointerButton, Response, Stroke,
    StrokeKind, Ui, vec2,
};
use egui_mods_core::sanitize::finite_or;

use crate::common::lookup::Lookup;
use crate::common::row::{INSET_X, INSET_Y};
use crate::model::{Nav, NavId, NavNode, NodeRef};
use crate::rows::Row;
use crate::style::NavStyle;

use resolve::{Hit, Moved, Slot, resolve};

/// Куда бросили перетаскиваемый узел относительно цели.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DropPosition {
    /// Перед целью — соседом в её родителе (группе, контейнере).
    Before,
    /// После цели — соседом в её родителе (после цели вместе с её
    /// поддеревом).
    After,
    /// Внутрь цели: контейнера (`Item::container` или пункт с детьми) или
    /// группы. Куда именно среди детей — решает приложение (обычно в конец).
    Into,
}

/// Перестановка, о которой сообщил вид (`NavOutput::reorder`). Приложение
/// переносит узел `moved` в своём `Nav` само; выбор (`NavState::selected`)
/// и раскрытие вид не трогает.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reorder {
    /// Что перетащили: пункт или группа.
    pub moved: NavId,
    /// Куда: пункт или группа.
    pub target: NavId,
    /// Как относительно цели.
    pub position: DropPosition,
}

/// Наименьшая скорость автопрокрутки, строк в секунду (указатель на
/// внутренней границе зоны у края).
const SCROLL_MIN_RPS: f32 = 4.0;
/// Наибольшая скорость автопрокрутки, строк в секунду (указатель у самого
/// края).
const SCROLL_MAX_RPS: f32 = 30.0;

/// Payload `egui::DragAndDrop`: какой вид и какой узел тащат.
struct NavDrag {
    source: Id,
    moved: NavId,
}

/// Перетаскивание в одном кадре вида с `reorder(true)`.
pub(crate) struct Frame {
    /// Id вида (источник payload).
    base: Id,
    /// Идёт перетаскивание этого узла (начато в прошлых кадрах).
    moved: Option<Moved>,
    /// В этом кадре отпущена основная кнопка: кадр сброса.
    released: bool,
    /// Закреплённая группа с `Group::draggable`: её пункты участвуют.
    pinned_open: bool,
    /// Строки кадра — только пока идёт перетаскивание.
    slots: RefCell<Vec<Slot>>,
}

impl Frame {
    /// Начало кадра вида `base`: подхватить своё перетаскивание. Узел
    /// пропал из `Nav`, отпущена другая кнопка или окно без фокуса —
    /// перетаскивание молча снимается.
    pub(crate) fn begin<A>(ctx: &Context, base: Id, nav: &Nav<A>, lookup: &Lookup<'_, A>) -> Self {
        let mut frame = Self {
            base,
            moved: None,
            released: false,
            pinned_open: nav.pinned_bottom.as_ref().is_some_and(|g| g.draggable),
            slots: RefCell::default(),
        };
        let Some(drag) = DragAndDrop::payload::<NavDrag>(ctx).filter(|d| d.source == base) else {
            return frame;
        };
        let (focused, primary, any) = ctx.input(|i| {
            (
                i.focused,
                i.pointer.primary_released(),
                i.pointer.any_released(),
            )
        });
        let alive = focused && (primary || !any);
        let Some(node) = lookup.get(&drag.moved).filter(|_| alive) else {
            DragAndDrop::clear_payload(ctx);
            return frame;
        };
        let excluded = std::iter::once(drag.moved.clone())
            .chain(lookup.subtree(&drag.moved).iter().map(|n| n.id.clone()))
            .collect();
        frame.moved = Some(Moved {
            id: drag.moved.clone(),
            is_group: matches!(node.node, NodeRef::Group(_)),
            excluded,
        });
        frame.released = primary;
        frame
    }

    /// Строка, которую тащат сейчас (рисуется приглушённой). В кадре сброса
    /// — `None`: он рисуется уже без отметок.
    pub(crate) fn dragged(&self) -> Option<&NavId> {
        self.moved
            .as_ref()
            .filter(|_| !self.released)
            .map(|m| &m.id)
    }

    /// Можно ли тащить строку: включённый пункт с `Item::draggable`
    /// (закреплённый — только при `Group::draggable` закреплённой группы)
    /// или незакреплённая группа с `Group::draggable`.
    pub(crate) fn draggable<A>(&self, row: &Row, node: &NavNode<'_, A>) -> bool {
        row.enabled
            && match node.node {
                NodeRef::Item(i) => i.draggable && (!node.pinned || self.pinned_open),
                NodeRef::Group(g) => g.draggable && !node.pinned,
            }
    }

    /// После `ui.interact` строки: начать перетаскивание (порог egui
    /// пройден, нажатие было внутри строки) или запомнить строку как
    /// возможную цель.
    pub(crate) fn track<A>(
        &self,
        ui: &Ui,
        resp: &Response,
        row: &Row,
        node: &NavNode<'_, A>,
        draggable: bool,
    ) {
        if self.moved.is_some() {
            self.slots
                .borrow_mut()
                .push(slot(row, node, resp, ui, self.pinned_open));
            return;
        }
        let started = draggable
            && resp.drag_started_by(PointerButton::Primary)
            && ui
                .input(|i| i.pointer.press_origin())
                .is_some_and(|o| resp.rect.contains(o));
        if started {
            DragAndDrop::set_payload(
                ui.ctx(),
                NavDrag {
                    source: self.base,
                    moved: row.id.clone(),
                },
            );
        }
    }

    /// Автопрокрутка списка `ui` (содержимое `ScrollArea`, вызывать после
    /// строк): указатель в зоне у верхнего/нижнего края (строка, не больше
    /// четверти высоты), а за краем ещё есть строки — сдвиг со скоростью,
    /// растущей к краю, и запрос кадра. У предела прокрутки и вне зоны
    /// кадров не просит.
    pub(crate) fn autoscroll(&self, ui: &Ui) {
        if self.dragged().is_none() {
            return;
        }
        let view = ui.clip_rect();
        let Some(p) = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| view.contains(*p))
        else {
            return;
        };
        let (mut top, mut bottom, mut row_h) = (f32::INFINITY, f32::NEG_INFINITY, 0.0_f32);
        for s in self.slots.borrow().iter().filter(|s| s.clip == view) {
            top = top.min(s.rect.top());
            bottom = bottom.max(s.rect.bottom());
            row_h = row_h.max(s.rect.height());
        }
        let zone = row_h.min(view.height() / 4.0);
        if !(zone > 0.0 && top.is_finite() && bottom.is_finite()) {
            return;
        }
        // Остаток прокрутки в сторону края: сколько строк скрыто за ним.
        let (dir, depth, left) = if p.y < view.top() + zone {
            (1.0, (view.top() + zone - p.y) / zone, view.top() - top)
        } else if p.y > view.bottom() - zone {
            (
                -1.0,
                (p.y - (view.bottom() - zone)) / zone,
                bottom - view.bottom(),
            )
        } else {
            return;
        };
        if left < 0.5 {
            return;
        }
        let dt = finite_or(ui.input(|i| i.stable_dt), 0.0).clamp(0.0, 0.1);
        let speed = SCROLL_MIN_RPS + (SCROLL_MAX_RPS - SCROLL_MIN_RPS) * depth.clamp(0.0, 1.0);
        let step = (row_h * speed * dt).min(left);
        if step <= 0.0 {
            return;
        }
        ui.scroll_with_delta_animation(vec2(0.0, dir * step), ScrollAnimation::none());
        ui.ctx().request_repaint();
    }

    /// Конец кадра (после всех строк вида): в кадре отпускания — итог
    /// сброса (и payload снимается), пока кнопка зажата — отметка места
    /// вставки и курсор.
    pub(crate) fn finish<A>(
        &self,
        ui: &Ui,
        lookup: &Lookup<'_, A>,
        style: &NavStyle,
    ) -> Option<Reorder> {
        let moved = self.moved.as_ref()?;
        let mut slots = self.slots.take();
        for s in &mut slots {
            s.group = lookup.group_node(&s.id).map(|g| g.id.clone());
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let hit = pointer.and_then(|p| resolve(&slots, p, moved));
        if self.released {
            DragAndDrop::clear_payload(ui.ctx());
            return hit.map(|h| Reorder {
                moved: moved.id.clone(),
                target: h.target,
                position: h.position,
            });
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(h) = hit {
            paint_mark(ui, &h, style);
        }
        None
    }
}

/// Строка кадра как возможная цель.
fn slot<A>(row: &Row, node: &NavNode<'_, A>, resp: &Response, ui: &Ui, pinned_open: bool) -> Slot {
    let (is_group, accepts, container) = match node.node {
        NodeRef::Group(_) => (true, true, false),
        NodeRef::Item(i) => (
            false,
            i.accepts_drop,
            i.action.is_none() || !i.children.is_empty(),
        ),
    };
    Slot {
        id: row.id.clone(),
        group: None,
        is_group,
        pinned: node.pinned,
        open: !node.pinned || pinned_open,
        enabled: row.enabled,
        accepts,
        container,
        rect: resp.rect,
        clip: ui.clip_rect(),
    }
}

/// Отметка места вставки внутри полосы `hit.mark` (с отступами формы
/// строки): линия 2 px у верхнего (`Before`) или нижнего (`After`) края,
/// рамка 1 px внутри (`Into`); цвет `accent`, без заливки.
fn paint_mark(ui: &Ui, hit: &Hit, style: &NavStyle) {
    const LINE_W: f32 = 2.0;
    let painter = ui.painter().with_clip_rect(hit.clip);
    let shape = hit.mark.shrink2(vec2(INSET_X, INSET_Y));
    let x = shape.left()..=shape.right().max(shape.left());
    match hit.position {
        DropPosition::Before => {
            painter.hline(
                x,
                shape.top() + LINE_W / 2.0,
                Stroke::new(LINE_W, style.accent),
            );
        }
        DropPosition::After => {
            painter.hline(
                x,
                shape.bottom() - LINE_W / 2.0,
                Stroke::new(LINE_W, style.accent),
            );
        }
        DropPosition::Into => {
            painter.rect_stroke(
                shape,
                CornerRadius::same(style.corner_radius),
                Stroke::new(1.0, style.accent),
                StrokeKind::Inside,
            );
        }
    }
}
