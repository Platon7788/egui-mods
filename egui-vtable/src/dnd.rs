//! Перетаскивание строк: payload `egui::DragAndDrop`, зоны сброса,
//! подсветка цели, автопрокрутка у краёв.
//!
//! Общий код таблицы и дерева (`egui-vtree` берёт его отсюда, как
//! [`crate::paint`]). Всё **opt-in**: источник — `drag_rows`, цель —
//! `accept_drops` в конфиге виджета; оба выключены по умолчанию, и тогда
//! виджет ведёт себя и стоит ровно как без этого модуля.
//!
//! Источник кладёт в `egui::DragAndDrop` типизированный [`RowDragPayload`]
//! — поэтому перенос дерево ↔ таблица и между любыми виджетами работает
//! без посредника: цель видит payload сама. Цель реагирует на payload
//! этого типа от **любого** источника (другая таблица/дерево или код
//! потребителя, положивший `RowDragPayload` со своим `source`).

use egui::{Color32, CornerRadius, DragAndDrop, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui};
use egui_mods_core::color::with_alpha;
use std::sync::Arc;

/// Позиция сброса относительно строки-цели.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DropPosition {
    /// Вставить перед строкой (линия по верхней кромке).
    Before,
    /// На строку / внутрь узла (рамка вокруг строки).
    Into,
    /// Вставить после строки (линия по нижней кромке).
    After,
}

/// Какие позиции сброса разрешены виджету-цели.
///
/// Зоны строки по вертикали: при `into` вместе с `before`/`after` —
/// верхняя четверть `Before`, нижняя четверть `After`, середина `Into`;
/// без `into` — верхняя половина `Before`, нижняя `After`; одна позиция —
/// вся строка. У дерева `into` дополнительно требует, чтобы узел мог
/// содержать детей — иначе зоны строятся как без `into`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DropPositions {
    pub before: bool,
    pub into: bool,
    pub after: bool,
}

impl DropPositions {
    /// Только «между строками» — умолчание таблицы (переупорядочивание).
    pub const BETWEEN: Self = Self {
        before: true,
        into: false,
        after: true,
    };
    /// Все три позиции — умолчание дерева.
    pub const ALL: Self = Self {
        before: true,
        into: true,
        after: true,
    };
    /// Только «на строку / внутрь».
    pub const INTO: Self = Self {
        before: false,
        into: true,
        after: false,
    };
    /// Ни одной позиции (строки не цели; сброс в пустое место — можно).
    pub const NONE: Self = Self {
        before: false,
        into: false,
        after: false,
    };

    /// Разрешена ли позиция `p`.
    #[must_use]
    pub fn allows(self, p: DropPosition) -> bool {
        match p {
            DropPosition::Before => self.before,
            DropPosition::Into => self.into,
            DropPosition::After => self.after,
        }
    }
}

impl Default for DropPositions {
    fn default() -> Self {
        Self::BETWEEN
    }
}

/// Что перетаскивается.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragItems {
    /// Строки таблицы — индексы в исходном `rows` (не в отображении), в
    /// порядке отображения.
    Rows(Vec<usize>),
    /// Узлы дерева — `NodeId::to_u64()` (обратно — `NodeId::from_u64` или
    /// `egui_vtree::dragged_nodes`), в порядке плоского вида.
    Nodes(Vec<u64>),
}

/// Payload `egui::DragAndDrop`, который кладут таблица и дерево при начале
/// перетаскивания строк (`drag_rows = true`); цели (`accept_drops = true`)
/// принимают payload именно этого типа.
///
/// Прочитать его может кто угодно: цель отдаёт его в `drop_payload`
/// события, потребитель — через
/// `egui::DragAndDrop::payload::<RowDragPayload>(ctx)`. Свой источник
/// (список файлов и т. п.) кладёт такой же payload со своим `source`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowDragPayload {
    /// `id` виджета-источника (тот, что передан в `virtual_table` /
    /// `virtual_tree`) — по нему цель фильтрует источники в
    /// `accepts_drop` строки.
    pub source: Id,
    /// Перетаскиваемые строки/узлы: выделение, если строку взяли из него,
    /// иначе одна эта строка.
    pub items: DragItems,
}

impl RowDragPayload {
    /// Индексы строк таблицы (`None` — payload дерева).
    #[must_use]
    pub fn rows(&self) -> Option<&[usize]> {
        match &self.items {
            DragItems::Rows(v) => Some(v),
            DragItems::Nodes(_) => None,
        }
    }

    /// Узлы дерева как `NodeId::to_u64()` (`None` — payload таблицы).
    #[must_use]
    pub fn node_bits(&self) -> Option<&[u64]> {
        match &self.items {
            DragItems::Nodes(v) => Some(v),
            DragItems::Rows(_) => None,
        }
    }

    /// Сколько элементов перетаскивается.
    #[must_use]
    pub fn len(&self) -> usize {
        match &self.items {
            DragItems::Rows(v) => v.len(),
            DragItems::Nodes(v) => v.len(),
        }
    }

    /// Пустой ли payload.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Позиция сброса по вертикали `y` внутри строки `row` при разрешённых
/// позициях `allowed` (зоны — см. [`DropPositions`]). `None` — ни одной
/// позиции или `y` вне строки.
#[must_use]
pub fn drop_position(allowed: DropPositions, row: Rect, y: f32) -> Option<DropPosition> {
    if !(row.top()..=row.bottom()).contains(&y) || row.height() <= 0.0 {
        return None;
    }
    let f = (y - row.top()) / row.height();
    let DropPositions {
        before,
        into,
        after,
    } = allowed;
    Some(if into {
        if before && f < 0.25 {
            DropPosition::Before
        } else if after && f >= 0.75 {
            DropPosition::After
        } else {
            DropPosition::Into
        }
    } else {
        match (before, after) {
            (true, true) if f < 0.5 => DropPosition::Before,
            (true, true) | (false, true) => DropPosition::After,
            (true, false) => DropPosition::Before,
            (false, false) => return None,
        }
    })
}

/// Строка под указателем для сброса: позиция в отображении, прямоугольник
/// строки на экране, `y` указателя.
#[doc(hidden)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DropProbe {
    pub display: usize,
    pub rect: Rect,
    pub y: f32,
}

/// Состояние сброса над телом виджета в этом кадре.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct DropFrame {
    /// В этом кадре отпущена кнопка (сброс).
    pub released: bool,
    /// Строка под указателем (`None` — пустое место под строками).
    pub probe: Option<DropProbe>,
    /// Payload.
    pub payload: Arc<RowDragPayload>,
}

/// Снять состояние сброса над `body`: payload [`RowDragPayload`] есть,
/// указатель над телом; строка под указателем — с учётом прокрутки
/// `origin`/`scroll_y`, как в цикле строк. `None` — сброса над телом нет.
#[doc(hidden)]
#[must_use]
pub fn probe_drop(
    ui: &Ui,
    body: Rect,
    row_h: f32,
    origin: usize,
    scroll_y: f32,
    n: usize,
) -> Option<DropFrame> {
    let payload = DragAndDrop::payload::<RowDragPayload>(ui.ctx())?;
    let p = ui
        .rect_contains_pointer(body)
        .then(|| ui.input(|i| i.pointer.hover_pos()))
        .flatten()?;
    let released = ui.input(|i| i.pointer.any_released());
    let mut probe = None;
    if row_h > 0.0 {
        // От `origin` — малые f32 при любом числе строк (как в цикле строк).
        let k = ((p.y - body.top() + scroll_y) / row_h).floor();
        if k >= 0.0 {
            let display = origin + k as usize;
            if display < n {
                let y0 = body.top() + k * row_h - scroll_y;
                let rect = Rect::from_min_max(
                    Pos2::new(body.left(), y0),
                    Pos2::new(body.right(), y0 + row_h),
                );
                probe = Some(DropProbe {
                    display,
                    rect,
                    y: p.y,
                });
            }
        }
    }
    Some(DropFrame {
        released,
        probe,
        payload,
    })
}

/// Альфа заливки строки-цели `Into` (рамка — непрозрачная).
pub const DROP_FILL_ALPHA: u8 = 48;
/// Толщина рамки/засечки подсветки цели.
pub const DROP_STROKE_W: f32 = 1.5;
/// Толщина линии «вставить между».
pub const DROP_LINE_W: f32 = 2.0;
/// Радиус засечки в начале линии «вставить между».
pub const DROP_KNOB_R: f32 = 3.0;

/// Нарисовать подсветку цели: `Into` — полупрозрачная заливка + рамка
/// цвета `color`; `Before`/`After` — линия по кромке строки от `line_x0`
/// (у дерева — от отступа узла) с кружком-засечкой в начале.
pub fn paint_drop_highlight(
    painter: &Painter,
    row: Rect,
    position: DropPosition,
    color: Color32,
    line_x0: f32,
) {
    match position {
        DropPosition::Into => {
            painter.rect(
                row.shrink(1.0),
                CornerRadius::same(2),
                with_alpha(color, DROP_FILL_ALPHA),
                Stroke::new(DROP_STROKE_W, color),
                StrokeKind::Inside,
            );
        }
        DropPosition::Before | DropPosition::After => {
            let y = if position == DropPosition::Before {
                row.top()
            } else {
                row.bottom()
            };
            let x0 = line_x0.clamp(row.left(), row.right());
            let line = Rect::from_min_max(
                Pos2::new(x0, y - DROP_LINE_W * 0.5),
                Pos2::new(row.right(), y + DROP_LINE_W * 0.5),
            );
            painter.rect_filled(line, CornerRadius::ZERO, color);
            painter.circle_stroke(
                Pos2::new(x0 + DROP_KNOB_R, y),
                DROP_KNOB_R,
                Stroke::new(DROP_STROKE_W, color),
            );
        }
    }
}

/// Подсветка «сюда нельзя»: рамка строки цветом `color` без заливки.
pub fn paint_drop_denied(painter: &Painter, row: Rect, color: Color32) {
    painter.rect_stroke(
        row.shrink(1.0),
        CornerRadius::same(2),
        Stroke::new(DROP_STROKE_W, color),
        StrokeKind::Inside,
    );
}

/// Что нарисовать поверх строк после разбора цели сброса.
#[doc(hidden)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum DropMark {
    /// Разрешённая цель: строка, позиция, начало линии «между».
    Target {
        rect: Rect,
        position: DropPosition,
        line_x0: f32,
    },
    /// Строка, на которую сбросить нельзя.
    Denied(Rect),
}

/// Нарисовать [`DropMark`] цветами `target` / `denied`.
#[doc(hidden)]
pub fn paint_drop_mark(painter: &Painter, mark: DropMark, target: Color32, denied: Color32) {
    match mark {
        DropMark::Target {
            rect,
            position,
            line_x0,
        } => paint_drop_highlight(painter, rect, position, target, line_x0),
        DropMark::Denied(rect) => paint_drop_denied(painter, rect, denied),
    }
}

/// Минимальная скорость автопрокрутки у края (строк/с) — указатель на
/// внутренней границе зоны.
pub const AUTOSCROLL_MIN_RPS: f64 = 4.0;
/// Максимальная скорость автопрокрутки (строк/с) — указатель у самой
/// кромки тела.
pub const AUTOSCROLL_MAX_RPS: f64 = 30.0;

/// Автопрокрутка у верхнего/нижнего края `body` во время перетаскивания с
/// payload [`RowDragPayload`] (кнопка зажата). Зона — полторы строки (не
/// больше четверти тела); скорость растёт к кромке. Возвращает `true`,
/// если прокрутили — тогда уже запрошена перерисовка (указатель может
/// стоять на месте). У предела прокрутки и вне зоны перерисовка **не**
/// просится.
#[doc(hidden)]
pub fn autoscroll(
    ui: &Ui,
    body: Rect,
    row_h: f32,
    scroll_row: &mut f64,
    max_scroll_row: f64,
) -> bool {
    if !ui.input(|i| i.pointer.any_down())
        || !ui.rect_contains_pointer(body)
        || !DragAndDrop::has_payload_of_type::<RowDragPayload>(ui.ctx())
    {
        return false;
    }
    let Some(p) = ui.input(|i| i.pointer.hover_pos()) else {
        return false;
    };
    let zone = (row_h * 1.5).min(body.height() * 0.25);
    if zone <= 0.0 {
        return false;
    }
    let (dir, depth) = if p.y < body.top() + zone {
        (-1.0, (body.top() + zone - p.y) / zone)
    } else if p.y > body.bottom() - zone {
        (1.0, (p.y - (body.bottom() - zone)) / zone)
    } else {
        return false;
    };
    let at_limit = if dir < 0.0 {
        *scroll_row <= 0.0
    } else {
        *scroll_row >= max_scroll_row
    };
    if at_limit {
        return false;
    }
    let dt = f64::from(ui.input(|i| i.stable_dt)).clamp(0.0, 0.1);
    let t = f64::from(depth.clamp(0.0, 1.0));
    let speed = AUTOSCROLL_MIN_RPS + (AUTOSCROLL_MAX_RPS - AUTOSCROLL_MIN_RPS) * t;
    *scroll_row = (*scroll_row + dir * speed * dt).clamp(0.0, max_scroll_row);
    ui.ctx().request_repaint();
    true
}

/// Payload, положенный виджетом `id` (перетаскивание, начатое им).
#[doc(hidden)]
#[must_use]
pub fn own_payload(ui: &Ui, id: Id) -> Option<Arc<RowDragPayload>> {
    DragAndDrop::payload::<RowDragPayload>(ui.ctx()).filter(|p| p.source == id)
}

/// Идёт ли перетаскивание, начатое виджетом `id`: его payload и зажатая
/// кнопка.
#[doc(hidden)]
#[must_use]
pub fn own_drag_active(ui: &Ui, id: Id) -> bool {
    ui.input(|i| i.pointer.any_down()) && own_payload(ui, id).is_some()
}

/// Началось ли перетаскивание строки `row_rect`: egui перевёл ответ в
/// drag (порог `is_decidedly_dragging`), и нажатие было **внутри строки**
/// — не на полосе прокрутки, заголовке или ресайзере рядом (у egui есть
/// радиус захвата около виджетов).
#[doc(hidden)]
#[must_use]
pub fn row_drag_started(ui: &Ui, resp: &egui::Response, row_rect: Rect) -> bool {
    resp.drag_started()
        && ui.input(|i| {
            i.pointer.primary_down()
                && i.pointer
                    .press_origin()
                    .is_some_and(|o| row_rect.contains(o))
        })
}

/// Курсор над целью: `Grabbing` — сброс возможен, `NoDrop` — нет.
#[doc(hidden)]
pub fn set_drop_cursor(ui: &Ui, allowed: bool) {
    ui.ctx().set_cursor_icon(if allowed {
        egui::CursorIcon::Grabbing
    } else {
        egui::CursorIcon::NoDrop
    });
}
