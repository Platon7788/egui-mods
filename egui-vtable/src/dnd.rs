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

use crate::api::TableTheme;
use egui::{
    Color32, CornerRadius, DragAndDrop, FontId, Id, LayerId, Order, Painter, Pos2, Rect, Stroke,
    StrokeKind, Ui, Vec2,
};
use egui_mods_core::color::with_alpha;
use egui_mods_core::pointer::{PrimaryRelease, first_release};
use std::ops::Range;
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
    /// Ни одной позиции (строки не цели; сброс в пустое место под
    /// строками — по `accepts_drop_empty`, по умолчанию можно).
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
    /// Строки таблицы сплошными отрезками исходных индексов: так таблица
    /// несёт **большое** выделение (от [`RowRanges::MIN_SELECTION`] строк
    /// при порядке отображения, совпадающем с исходным и без фильтра) без
    /// вектора на миллион индексов. Порядок — возрастающий, как в
    /// [`Self::Rows`]; читать удобнее через [`RowDragPayload::contains_row`],
    /// [`RowDragPayload::rows_iter`] и [`RowDragPayload::row_ranges`].
    RowRanges(RowRanges),
}

/// Строки таблицы отрезками: полуоткрытые диапазоны исходных индексов по
/// возрастанию, без пересечений и касаний. Память — O(число отрезков).
/// Отрезки общие (`Arc`): клон дешёвый.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowRanges {
    ranges: Arc<[Range<usize>]>,
    len: usize,
}

impl RowRanges {
    /// От скольких выделенных строк таблица кладёт в payload отрезки, а не
    /// вектор (меньшие выделения остаются [`DragItems::Rows`] — поведение
    /// не меняется).
    pub const MIN_SELECTION: usize = 4096;

    /// Нормализует вход: пустые отрезки отбрасываются, остальные
    /// сортируются и склеиваются.
    pub fn new(ranges: impl IntoIterator<Item = Range<usize>>) -> Self {
        let mut v: Vec<Range<usize>> = ranges.into_iter().filter(|r| r.start < r.end).collect();
        v.sort_unstable_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(v.len());
        for r in v {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        let len = merged.iter().map(|r| r.end - r.start).sum();
        Self {
            ranges: merged.into(),
            len,
        }
    }

    /// Отрезки по возрастанию.
    #[must_use]
    pub fn ranges(&self) -> &[Range<usize>] {
        &self.ranges
    }

    /// Сколько строк во всех отрезках.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Нет ни одной строки.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Входит ли строка. O(log отрезков).
    #[must_use]
    pub fn contains(&self, row: usize) -> bool {
        let i = self.ranges.partition_point(|r| r.end <= row);
        self.ranges.get(i).is_some_and(|r| r.start <= row)
    }

    /// Индексы по возрастанию (без вектора и без аллокаций).
    pub fn iter(&self) -> RowIndices<'_> {
        RowIndices {
            inner: RowIndicesInner::Ranges {
                ranges: self.ranges.iter(),
                current: 0..0,
            },
            remaining: self.len,
        }
    }
}

/// Индексы строк таблицы из payload ([`RowDragPayload::rows_iter`],
/// [`RowRanges::iter`]): без аллокаций, точная длина
/// ([`ExactSizeIterator`]), дешёвый `Clone`.
#[derive(Clone, Debug)]
pub struct RowIndices<'a> {
    inner: RowIndicesInner<'a>,
    remaining: usize,
}

#[derive(Clone, Debug)]
enum RowIndicesInner<'a> {
    Rows(std::slice::Iter<'a, usize>),
    Ranges {
        ranges: std::slice::Iter<'a, Range<usize>>,
        current: Range<usize>,
    },
}

impl Iterator for RowIndices<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        let next = match &mut self.inner {
            RowIndicesInner::Rows(it) => it.next().copied(),
            RowIndicesInner::Ranges { ranges, current } => loop {
                if let Some(i) = current.next() {
                    break Some(i);
                }
                match ranges.next() {
                    Some(r) => *current = r.clone(),
                    None => break None,
                }
            },
        };
        if next.is_some() {
            self.remaining -= 1;
        }
        next
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for RowIndices<'_> {}

impl std::iter::FusedIterator for RowIndices<'_> {}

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
    /// Индексы строк таблицы в порядке показа (`None` — payload дерева).
    /// Без вектора и без аллокаций; длина точная (`len()`), нужен вектор —
    /// `.collect::<Vec<_>>()`.
    #[must_use]
    pub fn rows_iter(&self) -> Option<RowIndices<'_>> {
        match &self.items {
            DragItems::Rows(v) => Some(RowIndices {
                inner: RowIndicesInner::Rows(v.iter()),
                remaining: v.len(),
            }),
            DragItems::RowRanges(r) => Some(r.iter()),
            DragItems::Nodes(_) => None,
        }
    }

    /// Отрезки индексов, если таблица положила [`DragItems::RowRanges`].
    #[must_use]
    pub fn row_ranges(&self) -> Option<&[Range<usize>]> {
        match &self.items {
            DragItems::RowRanges(r) => Some(r.ranges()),
            _ => None,
        }
    }

    /// Перетаскивается ли строка таблицы `row` (индекс в исходном `rows`).
    /// O(log отрезков) для отрезков, O(строк) для вектора.
    #[must_use]
    pub fn contains_row(&self, row: usize) -> bool {
        match &self.items {
            DragItems::Rows(v) => v.contains(&row),
            DragItems::RowRanges(r) => r.contains(row),
            DragItems::Nodes(_) => false,
        }
    }

    /// Узлы дерева как `NodeId::to_u64()` (`None` — payload таблицы).
    #[must_use]
    pub fn node_bits(&self) -> Option<&[u64]> {
        match &self.items {
            DragItems::Nodes(v) => Some(v),
            DragItems::Rows(_) | DragItems::RowRanges(_) => None,
        }
    }

    /// Сколько элементов перетаскивается.
    #[must_use]
    pub fn len(&self) -> usize {
        match &self.items {
            DragItems::Rows(v) => v.len(),
            DragItems::RowRanges(r) => r.len(),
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
    /// Авторитетная координата release либо текущая координата preview.
    pub pointer: Pos2,
    /// В этом кадре отпущена кнопка (сброс).
    pub released: bool,
    /// Строка под указателем (`None` — пустое место под строками).
    pub probe: Option<DropProbe>,
    /// Пустая зона тела под последней строкой (до низа тела; нулевой
    /// высоты, если строки заполняют тело).
    pub empty: Rect,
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
    // Release Event.pos авторитетен: более поздний hover не меняет адрес drop.
    let (release, other_release, hover, focused) = ui.input(|i| {
        let first = PrimaryRelease::of(i);
        (first.primary, first.other, i.pointer.hover_pos(), i.focused)
    });
    // egui убирает payload на любой release в end_pass; secondary — отмена,
    // а не ложный primary drop или обещание продолжения следующего кадра.
    if !focused || other_release {
        return None;
    }
    let p = release.or(hover)?;
    if !body.contains(p)
        || !ui.clip_rect().contains(p)
        || ui.ctx().layer_id_at(p) != Some(ui.layer_id())
    {
        return None;
    }
    let released = release.is_some();
    let mut probe = None;
    if row_h > 0.0 {
        // От `origin` — малые f32 при любом числе строк (как в цикле строк).
        let k = ((p.y - body.top() + scroll_y) / row_h).floor();
        if k >= 0.0 {
            let display = origin.saturating_add(k as usize);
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
    // Низ последней строки: от `origin` — малые f32 (как в цикле строк).
    let rows_bottom = body.top() + n.saturating_sub(origin) as f32 * row_h - scroll_y;
    let empty = Rect::from_min_max(
        Pos2::new(body.left(), rows_bottom.clamp(body.top(), body.bottom())),
        body.right_bottom(),
    );
    Some(DropFrame {
        pointer: p,
        released,
        probe,
        empty,
        payload,
    })
}

/// [`probe_drop`] над телом внутри скруглённой внешней рамки `outer`/`radius`:
/// указатель в срезанном углу цели не даёт (общее правило таблицы и дерева).
#[doc(hidden)]
#[must_use]
pub fn probe_drop_rounded(
    ui: &Ui,
    body: Rect,
    outer: Rect,
    radius: f32,
    row_h: f32,
    origin: usize,
    scroll_y: f32,
    n: usize,
) -> Option<DropFrame> {
    let frame = probe_drop(ui, body, row_h, origin, scroll_y, n)?;
    crate::layout::rounded_contains(outer, radius, frame.pointer).then_some(frame)
}

/// Итог разбора цели под указателем: что сообщить событиями и что нарисовать.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct DropResolution {
    /// Сброс сюда разрешён (`drop_hovering == Some(allowed)`).
    pub allowed: bool,
    /// В этом кадре отпущена кнопка.
    pub released: bool,
    /// Payload — только при `allowed` (`drop_payload`).
    pub payload: Option<Arc<RowDragPayload>>,
    /// Позиция для события; на пустом месте — `Into`.
    pub position: DropPosition,
    /// Подсветка поверх строк (`None` — выключена `drop_highlight`).
    pub mark: Option<DropMark>,
}

/// Общий хвост разбора цели сброса таблицы и дерева. Виджет сам определяет,
/// какая строка/узел под указателем и разрешена ли `position` (это зависит
/// от модели данных), а здесь — то, что у обоих одинаково: подпись у
/// указателя (`label`, пока кнопка зажата), курсор, подсветка. `line_x0` —
/// начало линии «между». События (`drop_allowed()`, `dropped`, …) выставляет
/// вызывающий по [`DropResolution`], потому что их типы у виджетов свои.
#[doc(hidden)]
pub fn resolve_drop(
    ui: &Ui,
    id: Id,
    theme: &TableTheme,
    highlight: bool,
    frame: &DropFrame,
    position: Option<DropPosition>,
    rect: Rect,
    allowed: bool,
    line_x0: f32,
    label: impl FnOnce() -> Option<String>,
) -> DropResolution {
    // Подпись у указателя — пока кнопка зажата (в кадре сброса не нужна).
    if !frame.released
        && let Some(text) = label()
        && let Some(p) = ui.input(|i| i.pointer.hover_pos())
    {
        theme.paint_drag_label(ui.ctx(), id, p, text, allowed);
    }
    set_drop_cursor(ui, allowed);
    if !allowed {
        return DropResolution {
            allowed,
            released: frame.released,
            payload: None,
            position: position.unwrap_or(DropPosition::Into),
            mark: highlight.then_some(DropMark::Denied(rect)),
        };
    }
    // Пустое место — рамка с заливкой по всей пустой зоне (как «внутрь»).
    let position = position.unwrap_or(DropPosition::Into);
    DropResolution {
        allowed,
        released: frame.released,
        payload: Some(frame.payload.clone()),
        position,
        mark: (highlight && rect.height() > 0.0).then_some(DropMark::Target {
            rect,
            position,
            line_x0,
        }),
    }
}

/// Шапка колонок во время перетаскивания — зона «сюда нельзя»: подпись
/// `label` (пока кнопка зажата; хост-подпись с `row: None, allowed: false`),
/// курсор `NoDrop`. `true` — payload над шапкой, виджет выставляет
/// `drop_hovering = Some(false)`. Сброса над шапкой нет.
#[doc(hidden)]
pub fn header_drop_zone(
    ui: &Ui,
    id: Id,
    theme: &TableTheme,
    header_rect: Rect,
    outer_rect: Rect,
    radius: f32,
    label: impl FnOnce(&RowDragPayload) -> Option<String>,
) -> bool {
    let Some(frame) = header_probe(ui, header_rect, outer_rect, radius) else {
        return false;
    };
    if !frame.released
        && let Some(text) = label(&frame.payload)
    {
        theme.paint_drag_label(ui.ctx(), id, frame.pointer, text, false);
    }
    set_drop_cursor(ui, false);
    true
}

/// Что под указателем во время перетаскивания над виджетом-целью —
/// аргумент подписи у указателя (`TableRowCtx::drag_label` /
/// `TreeNodeCtx::drag_label`).
///
/// `R` — тип строки/узла, `I` — её идентификатор: индекс в исходном `rows`
/// у таблицы, `NodeId` у дерева.
pub struct DropHover<'a, R, I> {
    /// Строка под указателем и её идентификатор; `None` — пустое место
    /// тела под строками.
    pub row: Option<(&'a R, I)>,
    /// Позиция сброса на строку (`None` — пустое место или строка не дала
    /// разрешённой позиции).
    pub position: Option<DropPosition>,
    /// Сброс сюда разрешён — то же, что `drop_allowed()` события.
    pub allowed: bool,
}

impl<R, I: Copy> Clone for DropHover<'_, R, I> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R, I: Copy> Copy for DropHover<'_, R, I> {}

impl<R, I: std::fmt::Debug> std::fmt::Debug for DropHover<'_, R, I> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DropHover")
            .field("row", &self.row.as_ref().map(|(_, i)| i))
            .field("position", &self.position)
            .field("allowed", &self.allowed)
            .finish()
    }
}

/// Ключи перетаскиваемых строк/узлов (`TableRow::key` / `TreeNode::key`),
/// снятые при начале drag: по ним виджет-источник узнаёт «свои» строки
/// после пересборки данных посреди перетаскивания, когда индексы и
/// `NodeId` уже указывают на другие строки. Отсортированы, без повторов.
#[doc(hidden)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DragKeys(Vec<u64>);

impl DragKeys {
    /// Собрать ключи; `None`, если хоть у одного элемента ключа нет —
    /// тогда своих после пересборки не распознать.
    #[must_use]
    pub fn collect(keys: impl IntoIterator<Item = Option<u64>>) -> Option<Self> {
        let mut v = keys.into_iter().collect::<Option<Vec<u64>>>()?;
        v.sort_unstable();
        v.dedup();
        Some(Self(v))
    }

    /// Есть ли ключ `k` среди перетаскиваемых.
    #[must_use]
    pub fn contains(&self, k: u64) -> bool {
        self.0.binary_search(&k).is_ok()
    }
}

/// Сдвиг подписи от указателя (вправо-вниз, мимо курсора).
pub(crate) const DRAG_LABEL_OFFSET: Vec2 = Vec2::new(14.0, 18.0);
/// Внутренние поля подписи у указателя.
pub(crate) const DRAG_LABEL_PAD: Vec2 = Vec2::new(6.0, 3.0);

/// Нарисовать подпись `text` у указателя `pointer` на слое `Tooltip`
/// (поверх всех окон): фон `bg`, текст `fg`, рамка `border`. Подпись не
/// выходит за край окна. `id` — любой стабильный `Id` (слой подписи —
/// `id.with("drag_label")`; подпись хоста и виджета на одном `id` заменяют
/// друг друга в кадре).
///
/// Низкоуровневый вариант; цвета и шрифт темы таблицы подставляет
/// [`TableTheme::paint_drag_label`].
pub fn paint_drag_label(
    ctx: &egui::Context,
    id: Id,
    pointer: Pos2,
    text: String,
    font: FontId,
    fg: Color32,
    bg: Color32,
    border: Color32,
) {
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, id.with("drag_label")));
    let galley = painter.layout_no_wrap(text, font, fg);
    let size = galley.size() + DRAG_LABEL_PAD * 2.0;
    let screen = ctx.content_rect();
    let mut min = pointer + DRAG_LABEL_OFFSET;
    // У правого/нижнего края — прижать внутрь окна.
    min.x = min.x.min(screen.right() - size.x).max(screen.left());
    min.y = min.y.min(screen.bottom() - size.y).max(screen.top());
    let rect = Rect::from_min_size(min, size);
    painter.rect(
        rect,
        CornerRadius::same(3),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + DRAG_LABEL_PAD, galley, fg);
}

impl TableTheme {
    /// Нарисовать подпись `text` у указателя `pointer` тем же видом, что у
    /// подписи самого виджета (`TableRowCtx::drag_label`): шрифт
    /// [`Self::font_ui`], текст и фон темы, рамка [`Self::drop_target`] при
    /// `allowed` и [`Self::drop_denied`] иначе. Хост зовёт это, когда
    /// указатель вне таблицы/дерева («N — сюда нельзя»), чтобы подсказка не
    /// отличалась от виджетной. Слой — `Tooltip`; вызывать раз в кадр.
    pub fn paint_drag_label(
        &self,
        ctx: &egui::Context,
        id: Id,
        pointer: Pos2,
        text: impl Into<String>,
        allowed: bool,
    ) {
        paint_drag_label(
            ctx,
            id,
            pointer,
            text.into(),
            self.font_ui.clone(),
            self.fg,
            self.bg,
            if allowed {
                self.drop_target
            } else {
                self.drop_denied
            },
        );
    }
}

/// Шапка колонок под указателем во время перетаскивания [`RowDragPayload`]:
/// тот же кадр, что у [`probe_drop`] (`probe == None`), но по прямоугольнику
/// шапки и с учётом скруглённой рамки `outer`/`radius`.
#[doc(hidden)]
#[must_use]
pub fn header_probe(ui: &Ui, header: Rect, outer: Rect, radius: f32) -> Option<DropFrame> {
    if header.height() <= 0.0 {
        return None;
    }
    let frame = probe_drop(ui, header, header.height(), 0, 0.0, 0)?;
    crate::layout::rounded_contains(outer, radius, frame.pointer).then_some(frame)
}

/// Альфа заливки строки-цели `Into` (рамка — непрозрачная).
pub(crate) const DROP_FILL_ALPHA: u8 = 48;
/// Толщина рамки/засечки подсветки цели.
pub(crate) const DROP_STROKE_W: f32 = 1.5;
/// Толщина линии «вставить между».
pub(crate) const DROP_LINE_W: f32 = 2.0;
/// Радиус засечки в начале линии «вставить между».
pub(crate) const DROP_KNOB_R: f32 = 3.0;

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
pub(crate) const AUTOSCROLL_MIN_RPS: f64 = 4.0;
/// Максимальная скорость автопрокрутки (строк/с) — указатель у самой
/// кромки тела.
pub(crate) const AUTOSCROLL_MAX_RPS: f64 = 30.0;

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
    if !primary_hold(ui, None)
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
    let t = f64::from(depth.clamp(0.0, 1.0));
    let speed = AUTOSCROLL_MIN_RPS + (AUTOSCROLL_MAX_RPS - AUTOSCROLL_MIN_RPS) * t;
    let before = *scroll_row;
    *scroll_row = (*scroll_row + egui_mods_core::scroll::autoscroll_rows(ui, dir * speed))
        .clamp(0.0, max_scroll_row);
    if *scroll_row == before {
        return false;
    }
    ui.ctx().request_repaint();
    true
}

/// Payload, положенный виджетом `id` (перетаскивание, начатое им).
#[doc(hidden)]
#[must_use]
pub fn own_payload(ui: &Ui, id: Id) -> Option<Arc<RowDragPayload>> {
    DragAndDrop::payload::<RowDragPayload>(ui.ctx()).filter(|p| p.source == id)
}

/// Secondary release/focus loss отменяют общий primary payload до autoscroll.
///
/// Payload один на все окна, а `focused` — у каждого своё: пока в фокусе
/// другое окно приложения, таблица отменяет только перетаскивание, начатое
/// виджетом `own`.
fn primary_hold(ui: &Ui, own: Option<Id>) -> bool {
    let (focused, elsewhere, down, first) = ui.input(|i| {
        (
            i.focused,
            !i.focused
                && i.raw
                    .viewports
                    .values()
                    .any(|viewport| viewport.focused == Some(true)),
            i.pointer.primary_down(),
            first_release(i).map(|(button, _)| button),
        )
    });
    let blurred = !focused && (!elsewhere || own.is_some_and(|id| own_payload(ui, id).is_some()));
    let cancelled = blurred || first.is_some_and(|button| button != egui::PointerButton::Primary);
    if cancelled && DragAndDrop::has_payload_of_type::<RowDragPayload>(ui.ctx()) {
        DragAndDrop::clear_payload(ui.ctx());
    }
    focused && down && first.is_none()
}

/// Идёт ли перетаскивание, начатое виджетом `id`: его payload и зажатая
/// кнопка.
#[doc(hidden)]
#[must_use]
pub fn own_drag_active(ui: &Ui, id: Id) -> bool {
    primary_hold(ui, Some(id)) && own_payload(ui, id).is_some()
}

/// Началось ли перетаскивание строки `row_rect`: egui перевёл ответ в
/// drag (порог `is_decidedly_dragging`), и нажатие было **внутри строки**
/// — не на полосе прокрутки, заголовке или ресайзере рядом (у egui есть
/// радиус захвата около виджетов).
#[doc(hidden)]
#[must_use]
pub fn row_drag_started(ui: &Ui, resp: &egui::Response, row_rect: Rect) -> bool {
    resp.drag_started()
        && primary_hold(ui, None)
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
