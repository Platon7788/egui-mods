//! Виртуальное дерево — рендер плоского кэша строк за кадр.
//!
//! Архитектура совпадает с `egui-vtable`, и общий код не копируется, а
//! берётся оттуда (`egui_vtable::paint` / `egui_vtable::layout`): ширины
//! колонок, заголовок с сортировкой/меню/ресайзом, ячейки всех
//! [`CellKind`], инлайн-редактор, сетка, скроллбар. Разница — иерархия:
//! первая видимая колонка держит отступ по глубине и треугольник
//! expand/collapse. Кэш `state.flat` пересобирается только при смене
//! ключа `(экземпляр арены, версия структуры/раскрытия, фильтр, маска,
//! сортировка)`; версия данных входит в ключ только при активных фильтре или
//! внутренней сортировке. Перетаскивание
//! узлов (источник и цель) — общий код `egui_vtable::dnd`.

use crate::arena::{NodeId, TreeArena, TreeNode, TreeNodeCtx};
use crate::state::{DragOrigin, EditOrigin, FlatRow, OwnDrag, TreeState};
use egui::{Color32, CornerRadius, DragAndDrop, Id, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use egui_mods_core::{clipper::VisibleRange, sanitize::finite_or, visible_rows};
use egui_vtable::dnd::{
    self, DragItems, DragKeys, DropHover, DropMark, DropPosition, DropPositions, RowDragPayload,
};
use egui_vtable::layout::{accumulate_xs_into, compute_widths_into, sanitize_row_h};
use egui_vtable::paint::{self, EditOutcome};
use egui_vtable::{
    Borders, CELL_PAD_X, CellEditInterrupted, CellEditInterruptionReason, CellKind, ColumnDef,
    Selection, TableTheme,
};
use std::sync::Arc;

/// Ширина полосы прокрутки — как в `egui-vtable`.
pub const SCROLLBAR_W: f32 = egui_vtable::SCROLLBAR_W;
/// Отступ одного уровня вложенности.
const INDENT_PX: f32 = 16.0;
/// Место под треугольник раскрытия.
const TRIANGLE_W: f32 = 14.0;

/// События виджета за кадр. **Не** `Copy`, потому что `cell_edit_committed`
/// содержит `String`.
///
/// Поле может быть добавлено в minor-версии — деструктурируйте через
/// `..` или используйте методы, чтобы не ловить SemVer-ломающие правки.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct TreeEvents {
    pub clicked: Option<NodeId>,
    pub double_clicked: Option<NodeId>,
    pub activated: Option<NodeId>,
    pub context: Option<(NodeId, Pos2)>,
    /// Узел раскрыт/свёрнут в арене (клик по треугольнику, двойной клик,
    /// ←/→). В отфильтрованном виде сворачивание не трогает арену и
    /// события не даёт.
    pub toggled_expand: Option<NodeId>,
    /// Запрошена материализация lazy узла, отдельно от filtered collapse.
    pub load_requested: Option<NodeId>,
    /// В этом кадре сменился ключ сортировки (клик по заголовку).
    pub sort_changed: bool,
    pub selection_changed: bool,
    /// Клик по интерактивной ячейке (Button/Checkbox) — `(NodeId, col)`.
    pub cell_clicked: Option<(NodeId, usize)>,
    /// Клик по чекбоксу — `(NodeId, col)`.
    pub checkbox_toggled: Option<(NodeId, usize)>,
    /// Пользователь закоммитил редактирование ячейки (Enter или уход
    /// фокуса).
    pub cell_edit_committed: Option<(NodeId, usize, String)>,
    /// Правка прервана: draft публикуется один раз, восстановление явное.
    pub cell_edit_interrupted: Option<CellEditInterrupted<NodeId>>,
    /// TSV не опубликован, потому что исчерпан заданный бюджет.
    pub copy_rejected: Option<egui_vtable::CopyRejection>,
    /// Копия оборвана по лимиту при [`egui_vtable::CopyOverflow::Truncate`]:
    /// в буфере начало («скопировано N из M»). Не бывает вместе с
    /// `copy_rejected`.
    pub copy_truncated: Option<egui_vtable::CopyTruncated>,
    /// Ячейка под указателем `(NodeId, col)`.
    pub hovered: Option<(NodeId, usize)>,
    /// Сколько строк видно в плоском списке (после expand/collapse и
    /// фильтра).
    pub shown: usize,
    /// Началось перетаскивание узла: нажатие на строке и сдвиг дальше
    /// порога egui (`is_decidedly_dragging`). Только при
    /// [`TreeConfig::drag_rows`]; нажатие на полосе прокрутки, заголовке или
    /// ресайзере колонок drag не начинает.
    pub drag_started: Option<NodeId>,
    /// Идёт перетаскивание, начатое этим деревом (кнопка зажата, payload не
    /// сброшен Esc).
    pub dragging: bool,
    /// Узел-цель под указателем во время **любого** перетаскивания с payload
    /// `egui::DragAndDrop` (в том числе начатого в другом виджете) и
    /// прямоугольник его строки. Только при `TreeConfig::accept_drops` и
    /// только разрешённая цель: свои перетаскиваемые узлы с потомками и
    /// узлы с `accepts_drop == false` целью не бывают.
    pub drop_hover: Option<(NodeId, Rect)>,
    /// Сброс (кнопка отпущена) на разрешённый узел. Esc во время
    /// перетаскивания отменяет сброс.
    pub dropped_on: Option<NodeId>,
    /// Позиция сброса относительно `drop_hover` / `dropped_on`: перед
    /// узлом, внутрь, после.
    pub drop_position: Option<egui_vtable::DropPosition>,
    /// Payload идёт над телом дерева и сброс здесь возможен (разрешённый
    /// узел или пустое место под строками при `TreeNode::accepts_drop_empty`).
    pub drop_over: bool,
    /// Payload [`RowDragPayload`] сейчас над телом или шапкой дерева (только
    /// при [`TreeConfig::accept_drops`]): `Some(true)` — сброс здесь
    /// возможен, `Some(false)` — нельзя (запрещённый узел, шапка колонок).
    /// `drop_over` остаётся прежним: только «можно, над телом».
    pub drop_hovering: Option<bool>,
    /// Прямоугольник тела (ниже шапки, без полосы прокрутки) в этом кадре.
    pub body_rect: Option<Rect>,
    /// Сброс над телом дерева — на разрешённый узел (`dropped_on`) или в
    /// разрешённое пустое место (`dropped_on == None`).
    pub dropped: bool,
    /// Payload [`RowDragPayload`] во время `drop_over` / `dropped`.
    pub drop_payload: Option<Arc<RowDragPayload>>,
}

/// Узлы из payload дерева (`None` — payload таблицы). Id имеют смысл только
/// для арены дерева-источника (`payload.source`).
#[must_use]
pub fn dragged_nodes(payload: &RowDragPayload) -> Option<Vec<NodeId>> {
    payload
        .node_bits()
        .map(|v| v.iter().filter_map(|&b| NodeId::from_u64(b)).collect())
}

/// Конфиг дерева. Флаги совпадают с `TableConfig`.
#[derive(Copy, Clone, Debug)]
pub struct TreeConfig {
    /// Высота строки в пикселях (0/NaN санитизируются).
    pub row_h: f32,
    /// Радиус внешней рамки, 0 сохраняет прямоугольный вид.
    pub corner_radius: f32,
    /// Шапка с подписями, сортировкой, меню скрытия и ресайзом.
    pub header: bool,
    /// Линии сетки (как `TableConfig::borders`). По умолчанию — только
    /// внешняя рамка.
    pub borders: Borders,
    /// Зебра.
    pub row_bg: bool,
    pub selection: Selection,
    pub resizable: bool,
    pub hover: bool,
    /// ↑ ↓ PgUp PgDn Home End ← → Enter F2.
    pub keyboard_nav: bool,
    /// Ctrl+C → выделенные узлы в TSV (работает и без `keyboard_nav`).
    pub copy_to_clipboard: bool,
    /// Бюджеты синхронного TSV, включая отступ дерева и обход невыделенных строк.
    pub copy_limits: egui_vtable::CopyLimits,
    /// Структура с отступами либо плоский список, один выбранный узел на строку.
    pub copy_format: crate::TreeCopyFormat,
    /// Все видимые колонки либо только первая подпись.
    pub copy_columns: egui_vtable::CopyColumns,
    /// Что делать, если TSV не влезает в `copy_limits`: отказ целиком (по
    /// умолчанию) либо начало буфера и [`TreeEvents::copy_truncated`].
    pub copy_overflow: egui_vtable::CopyOverflow,
    pub text_editable: bool,
    /// Follow-newest: если на прошлом кадре были на дне, при росте числа
    /// строк прокрутка догоняет новое дно (см. `TableConfig`).
    pub auto_scroll_on_append: bool,
    /// Прокрутка целыми строками (см. `TableConfig::snap_scroll`).
    pub snap_scroll: bool,
    /// Подпись контекстного меню заголовка; меню только при наличии
    /// скрываемых колонок.
    pub columns_menu_title: &'static str,
    /// Двойной клик по раскрываемому узлу раскрывает/сворачивает его. При
    /// `false` — только событие `double_clicked` (двойной клик = «открыть»).
    /// По умолчанию `true`.
    pub double_click_toggles: bool,
    /// Узлы — источник перетаскивания (opt-in, как `text_editable`):
    /// [`TreeEvents::drag_started`] + [`RowDragPayload`] с
    /// [`DragItems::Nodes`]. Отдельные узлы запрещает
    /// `TreeNode::draggable`. По умолчанию `false` — поведение и стоимость
    /// кадра прежние.
    pub drag_rows: bool,
    /// Дерево — цель сброса [`RowDragPayload`] (из любого виджета):
    /// `drop_hover`/`dropped_on`, подсветка, курсор, автопрокрутка у краёв.
    /// Узлы/источники отсекает `TreeNode::accepts_drop`. По умолчанию
    /// `false`.
    pub accept_drops: bool,
    /// Разрешённые позиции сброса и их зоны (см. [`DropPositions`]);
    /// «внутрь» — только у узлов, которые могут содержать детей. По
    /// умолчанию [`DropPositions::ALL`].
    pub drop_positions: DropPositions,
    /// Подсвечивать цель цветом `TableTheme::drop_target` (рамка строки или
    /// линия «между» от отступа узла) и запрещённый узел —
    /// `TableTheme::drop_denied`. По умолчанию `true`.
    pub drop_highlight: bool,
}

impl Default for TreeConfig {
    fn default() -> Self {
        Self {
            row_h: 20.0,
            corner_radius: 0.0,
            header: true,
            borders: Borders {
                outer: true,
                inner_h: false,
                inner_v: false,
            },
            row_bg: false,
            selection: Selection::Multi,
            resizable: true,
            hover: true,
            keyboard_nav: true,
            copy_to_clipboard: true,
            copy_limits: egui_vtable::CopyLimits::default(),
            copy_format: crate::TreeCopyFormat::default(),
            copy_columns: egui_vtable::CopyColumns::default(),
            copy_overflow: egui_vtable::CopyOverflow::default(),
            text_editable: false,
            auto_scroll_on_append: false,
            snap_scroll: true,
            columns_menu_title: "Колонки",
            double_click_toggles: true,
            drag_rows: false,
            accept_drops: false,
            drop_positions: DropPositions::ALL,
            drop_highlight: true,
        }
    }
}

/// Отрисовать дерево и обработать ввод.
pub fn virtual_tree<T: TreeNode>(
    ui: &mut Ui,
    id: Id,
    arena: &mut TreeArena<T>,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &mut TreeState,
) -> TreeEvents {
    virtual_tree_with(ui, id, arena, &(), cols, cfg, theme, state)
}

/// То же, что [`virtual_tree`], но узлы реализуют [`TreeNodeCtx<C>`] и
/// получают `ctx` в каждый метод (пара к `egui_vtable::virtual_table_with`).
#[allow(clippy::too_many_arguments)]
pub fn virtual_tree_with<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &mut Ui,
    id: Id,
    arena: &mut TreeArena<T>,
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &mut TreeState,
) -> TreeEvents {
    let mut events = TreeEvents::default();

    let row_h = sanitize_row_h(cfg.row_h);
    state.scroll_row = finite_or(state.scroll_row, 0.0);
    prune_dead(arena, state, &mut events);
    if state.prepared_actions_ready(arena, cols) {
        validate_editor(arena, ctx, cols, cfg, state);
    }
    if state.edit_draft.is_some() && !state.edit_draft_reported {
        events.cell_edit_interrupted = state.edit_draft.clone();
        state.edit_draft_reported = true;
    }
    // Источник перетаскивания помним, только пока наш payload жив. Без
    // drag — ни одного запроса.
    if state.drag_origin.is_some() && dnd::own_payload(ui, id).is_none() {
        state.drag_origin = None;
    }

    let outer_size = ui
        .available_size_before_wrap()
        .max(Vec2::new(60.0, row_h.max(20.0)));
    let (_, outer_rect) = ui.allocate_space(outer_size);
    if outer_rect.width() < 2.0 || outer_rect.height() < 2.0 {
        return events;
    }
    // Interact под НАШИМ `id` (см. egui-vtable): иначе egui снимает фокус
    // на следующем кадре и клавиатура работает на одну клавишу.
    let _base_resp = ui.interact(outer_rect, id, Sense::click_and_drag());

    // Плоский кэш: пересборка только на смену ключа; на кадр строки
    // вынимаются (`take`, не `clone`) и возвращаются в конце.
    state.ensure_flat(arena, ctx, cols);
    // Счёт «N из M» над деревом хост берёт из `visible_len()` прошлого кадра:
    // число изменилось — ещё один кадр, чтобы счёт догнал (в покое — ничего).
    let len = state.visible_len();
    if state.drawn_len.replace(len) != Some(len) {
        ui.ctx().request_repaint();
    }
    let renderable = state.prepared_rows_renderable(arena);
    let flat = std::mem::take(&mut state.flat.rows);
    state.flat.taken = true;
    draw_tree(
        ui,
        id,
        outer_rect,
        if renderable { &flat } else { &[] },
        arena,
        ctx,
        cols,
        cfg,
        theme,
        state,
        row_h,
        &mut events,
    );
    if state.edit_draft.is_some() && !state.edit_draft_reported {
        events.cell_edit_interrupted = state.edit_draft.clone();
        state.edit_draft_reported = true;
    }
    state.flat.rows = flat;
    state.flat.taken = false;
    events
}

/// Отбраковка UI-state, ссылающегося на удалённые узлы (generational
/// `NodeId` даёт `arena.get(id) → None`). Выделение чистится только при
/// смене структуры арены, остальное — O(1) каждый кадр.
fn prune_dead<T>(arena: &TreeArena<T>, state: &mut TreeState, events: &mut TreeEvents) {
    let had_selection = !state.selection.is_empty();
    if state.bind_instance(arena.instance_id()) && had_selection && state.selection.is_empty() {
        events.selection_changed = true;
    }
    let key = (arena.instance_id(), arena.topology_version());
    if state.pruned_for != Some(key) {
        let before = state.selection.len();
        state.selection.retain(|id| arena.contains(*id));
        if before != state.selection.len() {
            events.selection_changed = true;
        }
        state.filter_collapsed.retain(|id| arena.contains(*id));
        state.pruned_for = Some(key);
    }
    let dead = |x: Option<NodeId>| x.filter(|&i| arena.contains(i));
    state.cursor = dead(state.cursor);
    // Без чистки якоря следующий Shift+click делал range-select от
    // несуществующего узла и молча ничего не выделял.
    state.anchor = dead(state.anchor);
    state.scroll_to = dead(state.scroll_to);
}

/// Отмена редактора, который не может быть нарисован (см. vtable).
fn validate_editor<C: ?Sized, T: TreeNodeCtx<C>>(
    arena: &TreeArena<T>,
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    state: &mut TreeState,
) {
    let Some((node, col)) = state.editing else {
        return;
    };
    let ok = cfg.text_editable
        && col < cols.len()
        && arena.get(node).is_some_and(|n| {
            matches!(n.data().cell_kind(ctx, col), CellKind::Text)
                && n.data().cell_editable(ctx, col)
        });
    if !ok {
        let reason = if !arena.contains(node) || col >= cols.len() {
            CellEditInterruptionReason::MissingCell
        } else {
            CellEditInterruptionReason::PermissionChanged
        };
        state.interrupt_edit(reason);
        return;
    }
    // Буфер из состояния: `String` на кадр не аллоцируется (только при открытии).
    let mut current = std::mem::take(&mut state.edit_scratch);
    current.clear();
    let data = arena.get(node).expect("проверен живой узел").data();
    data.cell(ctx, col, &mut current);
    if let Some(origin) = &state.edit_origin {
        let verdict =
            if origin.arena != arena.instance_id() || origin.node != node || origin.col != col {
                Some(CellEditInterruptionReason::IdentityChanged)
            } else if origin.original != current {
                Some(CellEditInterruptionReason::SourceChanged)
            } else {
                None
            };
        if let Some(reason) = verdict {
            state.interrupt_edit(reason);
        }
    } else {
        state.edit_origin = Some(EditOrigin {
            arena: arena.instance_id(),
            node,
            col,
            original: current.clone(),
            key: data.key(ctx),
        });
    }
    state.edit_scratch = current;
}

#[allow(clippy::too_many_arguments)]
fn draw_tree<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &mut Ui,
    id: Id,
    outer_rect: Rect,
    flat: &[FlatRow],
    arena: &mut TreeArena<T>,
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &mut TreeState,
    row_h: f32,
    events: &mut TreeEvents,
) {
    let painter = ui.painter_at(outer_rect);
    let radius = egui_vtable::layout::normalized_corner_radius(outer_rect, cfg.corner_radius);
    painter.rect_filled(outer_rect, CornerRadius::same(radius as u8), theme.bg);
    let n = flat.len();
    events.shown = n;
    let filtering = !state.filter.is_empty() || state.node_mask.is_some();

    let header_h = if cfg.header { row_h.max(18.0) } else { 0.0 };
    let content_h = n as f32 * row_h;
    let body_h = (outer_rect.height() - header_h).max(0.0);
    let need_bar = content_h > body_h + 0.5;
    let bar_w = if need_bar { SCROLLBAR_W } else { 0.0 };
    let inner_w = (outer_rect.width() - bar_w).max(0.0);
    let header_rect = Rect::from_min_max(
        outer_rect.left_top(),
        Pos2::new(outer_rect.left() + inner_w, outer_rect.top() + header_h),
    );
    let body_rect = Rect::from_min_max(
        Pos2::new(outer_rect.left(), outer_rect.top() + header_h),
        Pos2::new(outer_rect.left() + inner_w, outer_rect.bottom()),
    );
    let scroll_rect = Rect::from_min_max(
        Pos2::new(outer_rect.left() + inner_w, outer_rect.top() + header_h),
        outer_rect.right_bottom(),
    );

    // Буферы берутся из состояния и возвращаются в конце кадра.
    let mut scratch = std::mem::take(&mut state.layout_scratch);
    scratch.vis_cols.clear();
    scratch
        .vis_cols
        .extend((0..cols.len()).filter(|&c| !state.is_column_hidden(c)));
    compute_widths_into(&mut scratch, cols, &state.widths, inner_w, theme, ui);
    accumulate_xs_into(outer_rect.left(), &scratch.widths, &mut scratch.col_xs);
    let (vis_cols, widths, col_xs) = (&scratch.vis_cols, &scratch.widths, &scratch.col_xs);
    paint::view_semantics(ui, id, n, vis_cols.len(), true);

    // Follow задаёт исходную позицию нового окна; ручной scroll_to/колесо
    // ниже имеют приоритет. Навигация и scrollbar также применяются позже.
    let rows_fitting = (body_h / row_h).floor().max(0.0);
    let max_scroll_row = (n as f64 - f64::from(rows_fitting)).max(0.0);
    if cfg.auto_scroll_on_append && state.at_bottom && n > state.last_row_count {
        state.scroll_row = max_scroll_row;
    }

    if let Some(target) = state.scroll_to.take()
        && let Some(pos) = flat.iter().position(|r| r.node == target)
    {
        let rows_fitting = (body_h / row_h).floor().max(1.0);
        state.scroll_row = (pos as f64 - f64::from((rows_fitting / 2.0).floor())).max(0.0);
    }

    if ui.rect_contains_pointer(body_rect) {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.0 {
            // Как вложенный `ScrollArea`: берём из дельты ровно сколько
            // удалось прокрутить, остаток у края уходит родителю.
            let before = state.scroll_row.clamp(0.0, max_scroll_row);
            let after = (state.scroll_row - f64::from(dy / row_h)).clamp(0.0, max_scroll_row);
            state.scroll_row = after;
            if before != after {
                let rest =
                    egui_vtable::layout::wheel_leftover(dy, before, after, max_scroll_row, row_h);
                ui.input_mut(|i| i.smooth_scroll_delta.y = rest);
            }
        }
    }
    state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);
    // Автопрокрутка у краёв тела во время перетаскивания над деревом-целью.
    if cfg.accept_drops {
        dnd::autoscroll(ui, body_rect, row_h, &mut state.scroll_row, max_scroll_row);
    }
    let draw_row = if cfg.snap_scroll {
        state.scroll_row.round()
    } else {
        state.scroll_row
    };
    // Целая верхняя строка `origin` + доля строки в px: Y на экране
    // считается от `origin` малыми f32, а не `i * row_h` всего плоского
    // вида — у f32 на миллионах узлов шаг значения доходит до десятков px,
    // и строки съезжали и слипались (VECTRE-FEEDBACK 2026-09-24).
    let origin = draw_row.floor() as usize;
    let scroll_y = ((draw_row - origin as f64) * f64::from(row_h)) as f32;
    let range = {
        let r = visible_rows(scroll_y, body_h, row_h, n.saturating_sub(origin));
        VisibleRange {
            first: origin + r.first,
            last: origin + r.last,
        }
    };
    state.last_row_count = n;

    let pointer_inside = ui
        .input(|i| i.pointer.hover_pos())
        .is_none_or(|p| egui_vtable::layout::rounded_contains(outer_rect, radius, p));
    let has_focus = if pointer_inside {
        paint::claim_focus(ui, id, outer_rect)
    } else {
        ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.focused)
    };

    // Один зонд AccessKit на кадр (он берёт write-lock контекста).
    let accessibility = ui.ctx().accesskit_node_builder(id, |_| {}).is_some();
    if cfg.header {
        let header_clip = egui_vtable::layout::rounded_clip_rect(header_rect, outer_rect, radius)
            .intersect(ui.clip_rect());
        let mut header_ui = if accessibility {
            Some(
                ui.new_child(
                    egui::UiBuilder::new()
                        .id(id.with("header-ui"))
                        .max_rect(header_rect),
                ),
            )
        } else {
            // Пропуск child не меняет auto-ID последующих виджетов хоста.
            ui.skip_ahead_auto_ids(1);
            None
        };
        let h = paint::with_clip_rect(header_ui.as_mut().unwrap_or(ui), header_clip, |ui| {
            paint::draw_header_rounded(
                ui,
                id,
                &painter,
                header_rect,
                vis_cols,
                widths,
                col_xs,
                cols,
                cfg.resizable,
                cfg.columns_menu_title,
                theme,
                state.sort,
                &mut state.hidden,
                outer_rect,
                radius,
            )
        });
        if let Some(c) = h.sort_clicked {
            state.sort = Some(paint::next_sort(state.sort, c));
            events.sort_changed = true;
        }
        if let Some((c, w)) = h.resized {
            state.set_column_width(c, w);
        }
    }

    // Header мог изменить sort в этом же кадре: повторно проверяем перед действиями.
    let actions = state.prepared_actions_ready(arena, cols);
    let mut guarded_cfg = *cfg;
    if !actions {
        guarded_cfg.text_editable = false;
        guarded_cfg.keyboard_nav = false;
        guarded_cfg.copy_to_clipboard = false;
        guarded_cfg.double_click_toggles = false;
        guarded_cfg.drag_rows = false;
        guarded_cfg.accept_drops = false;
        guarded_cfg.selection = Selection::None;
    }
    let cfg = &guarded_cfg;
    state.edit_drawn = false;
    let body_clip = body_rect.intersect(ui.clip_rect());
    // При editable конфигурации редактор может открыться внутри draw_body;
    // его scope/put не должен менять layout внешнего родителя.
    let mut body_ui = if accessibility || cfg.text_editable || state.editing.is_some() {
        Some(
            ui.new_child(
                egui::UiBuilder::new()
                    .id(id.with("body"))
                    .max_rect(body_rect),
            ),
        )
    } else {
        ui.skip_ahead_auto_ids(1);
        None
    };
    let (toggled, drag_from) =
        paint::with_clip_rect(body_ui.as_mut().unwrap_or(ui), body_clip, |ui| {
            draw_body(
                ui,
                id,
                &painter,
                body_rect,
                flat,
                arena,
                ctx,
                vis_cols,
                col_xs,
                cols,
                cfg,
                theme,
                state,
                row_h,
                range,
                scroll_y,
                origin,
                outer_rect,
                radius,
                actions,
                accessibility,
                events,
            )
        });
    if let Some(nid) = toggled {
        set_expanded(arena, state, filtering, flat, nid, None, events);
    }
    if actions {
        finish_undrawn_editor(flat, arena, cols, state, range, ui.ctx(), events);
    }
    if let Some(node) = drag_from {
        start_node_drag(ui, id, flat, arena, ctx, state, node);
        events.drag_started = Some(node);
    }
    events.dragging = cfg.drag_rows && dnd::own_drag_active(ui, id);
    // Gate обязан использовать ту же первую release-позицию, что и probe_drop:
    // последующий hover в этом кадре не меняет адрес завершённого сброса.
    let drop_inside = ui.input(|i| {
        let release = i.events.iter().find_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                ..
            } => Some((*button, *pos)),
            _ => None,
        });
        match release {
            Some((egui::PointerButton::Primary, pos)) => Some(pos),
            Some(_) => None,
            None => i.pointer.hover_pos(),
        }
        .is_some_and(|p| egui_vtable::layout::rounded_contains(outer_rect, radius, p))
    });
    let mark = if cfg.accept_drops && drop_inside {
        let indent_x0 = col_xs.first().copied().unwrap_or(body_rect.left()) + CELL_PAD_X;
        paint::with_clip_rect(body_ui.as_mut().unwrap_or(ui), body_clip, |ui| {
            drop_target(
                ui, id, flat, arena, ctx, cfg, theme, state, body_rect, row_h, origin, scroll_y,
                indent_x0, events,
            )
        })
    } else {
        None
    };
    events.body_rect = Some(body_rect);
    if cfg.accept_drops && cfg.header && events.drop_hovering.is_none() {
        header_drop_zone::<C, T>(ui, id, ctx, theme, header_rect, outer_rect, radius, events);
    }

    paint::draw_grid_rounded(
        &painter,
        body_rect,
        col_xs,
        &cfg.borders,
        theme.hair,
        row_h,
        scroll_y,
        outer_rect,
        radius,
    );
    paint::draw_frame_rounded(
        &painter,
        outer_rect,
        cfg.header.then_some(header_rect.bottom()),
        &cfg.borders,
        theme.hair,
        radius,
    );
    // Подсветка цели сброса — поверх строк и сетки.
    if let Some(mark) = mark {
        let mark_rect = match mark {
            DropMark::Target { rect, .. } | DropMark::Denied(rect) => rect,
        };
        dnd::paint_drop_mark(
            &painter.with_clip_rect(egui_vtable::layout::rounded_clip_rect(
                mark_rect.intersect(body_rect),
                outer_rect,
                radius,
            )),
            mark,
            theme.drop_target,
            theme.drop_denied,
        );
    }

    if bar_w > 0.0 {
        paint::draw_scrollbar_rounded(
            ui,
            id,
            &painter,
            scroll_rect,
            n,
            rows_fitting,
            theme,
            &mut state.scroll_row,
            max_scroll_row,
            outer_rect,
            radius,
        );
    }

    if has_focus && n > 0 && cfg.keyboard_nav && state.prepared_actions_ready(arena, cols) {
        crate::navigation::handle_keys(
            ui,
            arena,
            ctx,
            vis_cols,
            cols,
            cfg,
            state,
            flat,
            rows_fitting.max(1.0) as usize,
            max_scroll_row,
            filtering,
            events,
        );
    }
    // Ctrl+A / Ctrl+C — независимо от `keyboard_nav` (как в vtable).
    if state.prepared_actions_ready(arena, cols)
        && has_focus
        && state.editing.is_none()
        && ui.memory(|m| m.has_focus(id))
    {
        let command = ui.input(|i| !i.modifiers.alt && (i.modifiers.command || i.modifiers.ctrl));
        if cfg.selection == Selection::Multi && command && ui.input(|i| i.key_pressed(Key::A)) {
            let changed = state.selection.len() != flat.len()
                || flat.iter().any(|r| !state.selection.contains(&r.node));
            if changed {
                state.replace_selection(flat.iter().map(|r| r.node));
                events.selection_changed = true;
            } else {
                state.anchor = flat.first().map(|r| r.node);
            }
        }
        if cfg.copy_to_clipboard
            && !state.selection.is_empty()
            && egui_mods_core::input::take_copy_request(ui)
        {
            match crate::copy::copy_tsv(ui, arena, ctx, flat, vis_cols, cols.len(), state, cfg) {
                Ok(truncated) => events.copy_truncated = truncated,
                Err(error) => events.copy_rejected = Some(error),
            }
        }
    }
    state.at_bottom = state.scroll_row >= max_scroll_row - 0.5;
    state.layout_scratch = scratch;
}

/// Редактор, не нарисованный в кадре, не висит вечно: только что открытый
/// за экраном — докрутка (или отмена, если узла нет в плоском виде или
/// колонка скрыта); уже открытый ушёл с экрана (прокрутка, свёрнут
/// родитель, фильтр) — коммит.
fn finish_undrawn_editor<T>(
    flat: &[FlatRow],
    arena: &TreeArena<T>,
    cols: &[ColumnDef],
    state: &mut TreeState,
    range: VisibleRange,
    repaint: &egui::Context,
    events: &mut TreeEvents,
) {
    let Some((node, col)) = state.editing else {
        return;
    };
    if state.edit_drawn {
        return;
    }
    if !arena.contains(node) || col >= cols.len() {
        state.interrupt_edit(CellEditInterruptionReason::MissingCell);
        return;
    }
    if state.edit_focus_pending {
        let pos = flat.iter().position(|r| r.node == node);
        if !state.is_column_hidden(col) && !range.is_empty() && pos.is_some() {
            state.scroll_to = Some(node);
            // Прокрутка применится на следующем кадре: без запроса кадр не придёт.
            // Строка уже в диапазоне, но не нарисована (её срезал родитель) —
            // прокрутка ничего не сдвинет: кадр не просим, иначе цикл в простое.
            if pos.is_some_and(|p| p < range.first || p >= range.last) {
                repaint.request_repaint();
            }
        } else {
            state.interrupt_edit(CellEditInterruptionReason::MissingCell);
        }
        return;
    }
    let value = std::mem::take(&mut state.edit_buf);
    events.cell_edit_committed = Some((node, col, value));
    state.stop_editing();
}

/// Тело: строки видимого диапазона. Возвращает узел, у которого просили
/// переключить раскрытие (применяется после цикла — арена не меняется
/// посреди отрисовки), и узел, с которого началось перетаскивание.
#[allow(clippy::too_many_arguments)]
fn draw_body<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    body_rect: Rect,
    flat: &[FlatRow],
    arena: &TreeArena<T>,
    ctx: &C,
    vis_cols: &[usize],
    col_xs: &[f32],
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &mut TreeState,
    row_h: f32,
    range: VisibleRange,
    scroll_y: f32,
    origin: usize,
    outer_rect: Rect,
    radius: f32,
    actions: bool,
    accessibility: bool,
    events: &mut TreeEvents,
) -> (Option<NodeId>, Option<NodeId>) {
    let mut drag_from = None;
    let mut cell_buf = String::with_capacity(96);
    let mut cell_spans = Vec::new();
    let hover_pos = ui
        .rect_contains_pointer(body_rect)
        .then(|| ui.input(|i| i.pointer.hover_pos()))
        .flatten();
    let mods = ui.input(|i| i.modifiers);
    let widget_id = id;
    let body_clip = ui.clip_rect();
    let id = id.with(("arena", arena.instance_id()));
    let mut toggled: Option<NodeId> = None;
    // Клиппим body — как в vtable, чтобы плавный скролл не «уплывал» под шапку.
    let body_painter = painter.with_clip_rect(body_rect);

    for display_i in range.first..range.last {
        // Обычные строки переиспользуют локальный body Ui. AccessKit сохраняет
        // отдельный контейнер каждой строки; clip восстанавливается до continue.
        ui.set_clip_rect(body_clip);
        let Some(&row) = flat.get(display_i) else {
            continue;
        };
        // От `origin` — малые числа при любом числе узлов (display_i ≥ origin).
        let y0 = body_rect.top() + (display_i - origin) as f32 * row_h - scroll_y;
        let y1 = y0 + row_h;
        if y1 <= body_rect.top() || y0 >= body_rect.bottom() {
            continue;
        }
        let Some(node) = arena.get(row.node) else {
            continue;
        };
        let data = node.data();
        let row_rect = Rect::from_min_max(
            Pos2::new(body_rect.left(), y0),
            Pos2::new(body_rect.right(), y1),
        );
        let row_clip = egui_vtable::layout::rounded_clip_rect(row_rect, outer_rect, radius)
            .intersect(ui.clip_rect());
        let body_painter = body_painter.with_clip_rect(row_clip);
        let mut row_ui = accessibility.then(|| {
            ui.new_child(
                egui::UiBuilder::new()
                    .id(id.with(("row-ui", row.node.to_u64())))
                    .accessibility_parent(widget_id)
                    .max_rect(row_rect),
            )
        });
        let ui = row_ui.as_mut().unwrap_or(&mut *ui);
        ui.set_clip_rect(row_clip);
        let key = row.node.to_u64();
        let is_selected = state.is_selected(row.node);
        let is_hover = hover_pos.is_some_and(|p| row_rect.contains(p));

        // Фон: RowStyle::bg / зебра, затем hover, затем выделение.
        let row_style = data.row_style(ctx).unwrap_or_default();
        let base_bg = paint::row_base_bg(display_i, row_style.bg, cfg.row_bg, theme);
        if base_bg != Color32::TRANSPARENT {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, base_bg);
        }
        if is_hover && cfg.hover && !is_selected {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, theme.hover);
        }
        if is_selected {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, theme.selection);
        }

        let row_resp = ui.interact(
            row_rect,
            id.with(("row", key)),
            if actions {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        if actions && row_resp.clicked() {
            crate::navigation::handle_click(
                arena,
                state,
                cfg.selection,
                row.node,
                mods,
                flat,
                events,
            );
            events.clicked = Some(row.node);
        }
        // Drag узла: opt-in, узел разрешает, и он не редактируется (в
        // редакторе сдвиг мыши — выделение текста).
        if cfg.drag_rows
            && dnd::row_drag_started(ui, &row_resp, row_rect)
            && state.editing.is_none_or(|(n, _)| n != row.node)
            && data.draggable(ctx)
        {
            drag_from = Some(row.node);
        }
        if actions && row_resp.double_clicked() {
            events.double_clicked = Some(row.node);
            if cfg.text_editable
                && state.editing.is_none()
                && let Some(p) = row_resp.interact_pointer_pos()
                && let Some(slot) =
                    (0..vis_cols.len()).find(|&s| p.x >= col_xs[s] && p.x < col_xs[s + 1])
            {
                let c = vis_cols[slot];
                if matches!(data.cell_kind(ctx, c), CellKind::Text) && data.cell_editable(ctx, c) {
                    let mut initial = String::new();
                    data.cell(ctx, c, &mut initial);
                    if state.start_editing(row.node, c, initial.clone()) {
                        state.edit_origin = Some(EditOrigin {
                            arena: arena.instance_id(),
                            node: row.node,
                            col: c,
                            original: initial,
                            key: data.key(ctx),
                        });
                    }
                }
            }
            // Двойной клик вне редактора — раскрыть/свернуть (если не
            // выключено `double_click_toggles`). НЕ переключаем, если только
            // что открыли инлайн-редактор.
            if cfg.double_click_toggles && state.editing.is_none() && row.expandable {
                toggled = Some(row.node);
            }
        }
        if actions
            && row_resp.secondary_clicked()
            && let Some(p) = row_resp.interact_pointer_pos()
        {
            events.context = Some((row.node, p));
            if !is_selected && cfg.selection != Selection::None {
                state.select(row.node);
                events.selection_changed = true;
            }
        }

        let fg = paint::row_fg(&row_style, theme);
        let cy = (y0 + y1) * 0.5;
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let x0 = col_xs[slot];
            let x1 = col_xs[slot + 1];
            let cell_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
            let cell_style = data.cell_style(ctx, c).unwrap_or_default();
            if let Some(bg) = cell_style.bg {
                body_painter.rect_filled(cell_rect, CornerRadius::ZERO, bg);
            }
            let cell_fg = cell_style.fg.unwrap_or(fg);

            // Первая видимая колонка — «дерево»: отступ + треугольник.
            let (cx0, cx1) = if slot == 0 {
                let raw_start = x0 + CELL_PAD_X + row.depth as f32 * INDENT_PX;
                let start = raw_start.min((x1 - CELL_PAD_X - TRIANGLE_W).max(x0 + CELL_PAD_X));
                // Глубина модели не меняется; явный знак сообщает обрезку отступа.
                if start < raw_start && x1 - x0 >= CELL_PAD_X * 2.0 + TRIANGLE_W {
                    body_painter.with_clip_rect(cell_rect).text(
                        Pos2::new(x0 + 1.0, cy),
                        egui::Align2::LEFT_CENTER,
                        "…",
                        egui_vtable::layout::normalized_font(&theme.font_ui),
                        theme.fg_dim,
                    );
                }
                if row.expandable && x1 - x0 >= CELL_PAD_X * 2.0 + TRIANGLE_W {
                    let tri_center = Pos2::new(start + TRIANGLE_W * 0.5, cy);
                    let tri_rect = Rect::from_center_size(tri_center, Vec2::splat(TRIANGLE_W))
                        .intersect(cell_rect)
                        .intersect(body_rect);
                    let tri_resp = ui.interact(
                        tri_rect,
                        id.with(("tri", key)),
                        if actions {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    tri_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled() && actions,
                            if row.expanded { "Collapse" } else { "Expand" },
                        )
                    });
                    let color = if tri_resp.hovered() {
                        theme.accent
                    } else {
                        theme.fg_dim
                    };
                    draw_triangle(
                        &body_painter.with_clip_rect(cell_rect),
                        tri_center,
                        row.expanded,
                        color,
                    );
                    if tri_resp.has_focus() {
                        // Клавиатурный фокус: 1 px акцент строго по форме.
                        body_painter.with_clip_rect(cell_rect).rect_stroke(
                            tri_rect,
                            egui::CornerRadius::same(2),
                            egui::Stroke::new(1.0, theme.accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if actions && tri_resp.clicked() {
                        toggled = Some(row.node);
                    }
                }
                (start + TRIANGLE_W, x1 - CELL_PAD_X)
            } else {
                (x0 + CELL_PAD_X, x1 - CELL_PAD_X)
            };

            let cell_hovered = is_hover && hover_pos.is_some_and(|p| cell_rect.contains(p));
            let custom_tooltip = cell_hovered && data.has_hover_ui(ctx, c);
            if cell_hovered {
                events.hovered = Some((row.node, c));
                if custom_tooltip {
                    ui.interact(cell_rect, id.with(("hov", key, c)), Sense::hover())
                        .on_hover_ui(|ui| data.hover_ui(ctx, c, ui));
                } else if let Some(text) = data.hover_text(ctx, c) {
                    ui.interact(cell_rect, id.with(("hov", key, c)), Sense::hover())
                        .on_hover_text(text);
                }
            }

            let font = if col.mono {
                &theme.font_mono
            } else {
                &theme.font_ui
            };
            let kind = data.cell_kind(ctx, c);
            if actions && matches!(kind, CellKind::Text) && state.editing == Some((row.node, c)) {
                if slot == 0 {
                    let label = state
                        .edit_origin
                        .as_ref()
                        .map_or(state.edit_buf.as_str(), |origin| origin.original.as_str());
                    paint::row_semantics(
                        ui,
                        &row_resp,
                        label,
                        state.is_selected(row.node),
                        display_i,
                        flat.len(),
                        Some(row.depth),
                        row.expandable.then_some(row.expanded),
                        accessibility,
                    );
                }
                state.edit_drawn = true;
                let bg_rect =
                    Rect::from_min_max(Pos2::new(cx0 - 2.0, y0), Pos2::new(cx1 + 2.0, y1));
                let mut cell_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id(id.with(("cell-ui", key, c)))
                        .max_rect(cell_rect),
                );
                cell_ui.set_clip_rect(cell_rect.intersect(ui.clip_rect()));
                let outcome = paint::cell_editor(
                    &mut cell_ui,
                    &body_painter,
                    widget_id.with(("edit-session", state.edit_session)),
                    bg_rect,
                    bg_rect.shrink2(Vec2::new(0.0, 1.0)),
                    &mut state.edit_buf,
                    &mut state.edit_focus_pending,
                    font.clone(),
                    cell_fg,
                    theme,
                );
                match outcome {
                    EditOutcome::Open => {}
                    EditOutcome::Commit => {
                        let value = std::mem::take(&mut state.edit_buf);
                        events.cell_edit_committed = Some((row.node, c, value));
                        state.stop_editing();
                    }
                    EditOutcome::Cancel => state.stop_editing(),
                }
                continue;
            }

            let texture = if matches!(kind, CellKind::Text | CellKind::Icon) {
                data.cell_texture(ctx, c)
            } else {
                None
            };
            // Информация для preview не требует font lock: glyph_width opt-in.
            // Граница body/row clip исключает невидимую правую часть колонки.
            let layout = egui_vtable::CellTextLayout::new(
                ui,
                paint::cell_text_width(
                    row_clip.intersect(body_rect),
                    cell_rect,
                    cx0,
                    cx1,
                    row_h,
                    kind == CellKind::Text && texture.is_some(),
                ),
                font,
            );
            cell_buf.clear();
            data.cell_display(ctx, c, &layout, &mut cell_buf);
            if slot == 0 {
                paint::row_semantics(
                    ui,
                    &row_resp,
                    &cell_buf,
                    state.is_selected(row.node),
                    display_i,
                    flat.len(),
                    Some(row.depth),
                    row.expandable.then_some(row.expanded),
                    accessibility,
                );
            }
            // Renderer сам ограничивает painter и интерактивные области
            // границами ячейки; отдельный Ui нужен только открытому editor.
            cell_spans.clear();
            data.cell_display_spans(ctx, c, &layout, &mut cell_spans);
            let hit = paint::draw_cell_spans_with_tooltip(
                ui,
                &body_painter.with_clip_rect(cell_rect),
                id.with(("cell", key, c)),
                kind,
                &cell_buf,
                texture,
                cx0,
                cx1,
                cell_rect,
                row_h,
                col.align,
                font,
                cell_fg,
                theme,
                cell_hovered,
                &cell_spans,
                !custom_tooltip,
            );
            if actions && hit.toggled {
                events.checkbox_toggled = Some((row.node, c));
            }
            if actions && hit.clicked {
                events.cell_clicked = Some((row.node, c));
            }
        }
    }
    ui.set_clip_rect(body_clip);
    (toggled, drag_from)
}

// ─── Перетаскивание узлов ─────────────────────────────────────────────

/// Начать перетаскивание с узла `node`: payload — выделение (в порядке
/// плоского вида, только видимые узлы), если узел взяли из него, иначе
/// один этот узел. Запоминает происхождение, экземпляр арены и ключи
/// перетаскиваемых (для пересборки арены посреди drag).
fn start_node_drag<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &Ui,
    id: Id,
    flat: &[FlatRow],
    arena: &TreeArena<T>,
    ctx: &C,
    state: &mut TreeState,
    node: NodeId,
) {
    let (items, origin) = if state.is_selected(node) {
        let v: Vec<u64> = flat
            .iter()
            .filter(|r| state.is_selected(r.node))
            .map(|r| r.node.to_u64())
            .collect();
        (v, DragOrigin::Selection)
    } else {
        (vec![node.to_u64()], DragOrigin::Single(node))
    };
    // Первый узел без ключа обрывает сбор — у деревьев без `key` это O(1).
    let keys = DragKeys::collect(items.iter().map(|&b| {
        NodeId::from_u64(b)
            .and_then(|n| arena.get(n))
            .and_then(|n| n.data().key(ctx))
    }));
    let mut frozen = items.clone();
    frozen.sort_unstable();
    frozen.dedup();
    state.drag_origin = Some(OwnDrag {
        nodes: frozen.into(),
        origin,
        arena: arena.instance_id(),
        keys,
    });
    DragAndDrop::set_payload(
        ui.ctx(),
        RowDragPayload {
            source: id,
            items: DragItems::Nodes(items),
        },
    );
}

/// Узел перетаскивается этим деревом (payload `own` — наш).
///
/// Пока экземпляр арены тот же, что на начало drag, — по происхождению;
/// арену пересобрали (те же `NodeId` у других узлов) — по ключам
/// [`TreeNodeCtx::key`], без ключей своё не узнаётся. Payload, положенный
/// от имени дерева кодом потребителя, — поиском в payload.
fn is_dragged<C: ?Sized, T: TreeNodeCtx<C>>(
    state: &TreeState,
    arena: &TreeArena<T>,
    ctx: &C,
    own: &RowDragPayload,
    node: NodeId,
) -> bool {
    match &state.drag_origin {
        Some(d) if d.arena == arena.instance_id() => match d.origin {
            DragOrigin::Single(n) => n == node,
            DragOrigin::Selection => d.nodes.binary_search(&node.to_u64()).is_ok(),
        },
        Some(d) => d.keys.as_ref().is_some_and(|keys| {
            arena
                .get(node)
                .and_then(|n| n.data().key(ctx))
                .is_some_and(|k| keys.contains(k))
        }),
        None => own.node_bits().is_some_and(|v| v.contains(&node.to_u64())),
    }
}

/// Цель сброса над телом дерева: события `drop_*`, курсор, отметка для
/// подсветки. «Внутрь» — только у раскрываемых узлов и
/// `accepts_children`; нельзя сбросить на свой перетаскиваемый узел и его
/// потомков (цикл) и на узел с `accepts_drop == false`.
#[allow(clippy::too_many_arguments)]
fn drop_target<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &Ui,
    id: Id,
    flat: &[FlatRow],
    arena: &TreeArena<T>,
    ctx: &C,
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &TreeState,
    body_rect: Rect,
    row_h: f32,
    origin: usize,
    scroll_y: f32,
    indent_x0: f32,
    events: &mut TreeEvents,
) -> Option<DropMark> {
    let frame = dnd::probe_drop(ui, body_rect, row_h, origin, scroll_y, flat.len())?;
    let payload = &*frame.payload;
    let own = payload.source == id;
    // Сам узел или любой его предок перетаскивается этим деревом.
    let in_own_subtree = |node: NodeId| {
        if !own {
            return false;
        }
        let mut cur = Some(node);
        while let Some(n) = cur {
            if is_dragged(state, arena, ctx, payload, n) {
                return true;
            }
            cur = arena.get(n).and_then(|x| x.parent());
        }
        false
    };
    // Под указателем: узел (позиция по зонам, разрешение узлом) или пустое
    // место (разрешение типом узла).
    let (row, position, rect, allowed) = match frame.probe {
        None => (None, None, frame.empty, T::accepts_drop_empty(ctx, payload)),
        Some(probe) => {
            let row = *flat.get(probe.display)?;
            let node = arena.get(row.node)?;
            let mut zones = cfg.drop_positions;
            zones.into &= node.expandable() || node.data().accepts_children(ctx);
            let pos = dnd::drop_position(zones, probe.rect, probe.y);
            let ok = pos.filter(|&p| {
                !in_own_subtree(row.node) && node.data().accepts_drop(ctx, payload, p)
            });
            (Some(row), ok, probe.rect, ok.is_some())
        }
    };
    // Подпись у указателя — пока кнопка зажата (в кадре сброса не нужна).
    if !frame.released
        && let Some(text) = T::drag_label(
            ctx,
            payload,
            DropHover {
                row: row.and_then(|r| arena.get(r.node).map(|n| (n.data(), r.node))),
                position,
                allowed,
            },
        )
        && let Some(p) = ui.input(|i| i.pointer.hover_pos())
    {
        theme.paint_drag_label(ui.ctx(), id, p, text, allowed);
    }
    dnd::set_drop_cursor(ui, allowed);
    events.drop_hovering = Some(allowed);
    if !allowed {
        return cfg.drop_highlight.then_some(DropMark::Denied(rect));
    }
    events.drop_over = true;
    events.drop_payload = Some(frame.payload.clone());
    if frame.released {
        events.dropped = true;
        events.dropped_on = row.map(|r| r.node);
    }
    // Пустое место — рамка с заливкой по всей пустой зоне (как «внутрь»).
    let position = position.unwrap_or(DropPosition::Into);
    let line_x0 = match row {
        Some(r) => {
            events.drop_hover = Some((r.node, rect));
            events.drop_position = Some(position);
            indent_x0 + r.depth as f32 * INDENT_PX
        }
        None => rect.left(),
    };
    (cfg.drop_highlight && rect.height() > 0.0).then_some(DropMark::Target {
        rect,
        position,
        line_x0,
    })
}

/// Раскрыть/свернуть узел. `expanded: None` — переключить. Обычный вид —
/// флаг арены (+ событие `toggled_expand`); отфильтрованный — локальное
/// сворачивание в `TreeState`, арена не трогается.
pub(crate) fn set_expanded<T>(
    arena: &mut TreeArena<T>,
    state: &mut TreeState,
    filtering: bool,
    flat: &[FlatRow],
    nid: NodeId,
    expanded: Option<bool>,
    events: &mut TreeEvents,
) {
    if arena
        .get(nid)
        .is_some_and(|n| n.expandable && n.children().is_empty())
        && expanded != Some(false)
    {
        events.load_requested = Some(nid);
    }
    if filtering {
        let cur = flat
            .iter()
            .find(|r| r.node == nid)
            .is_some_and(|r| r.expanded);
        if expanded.is_none_or(|e| e != cur) {
            state.toggle_filter_collapse(nid);
        }
        return;
    }
    let changed = match expanded {
        None => arena.toggle_expand(nid).is_some(),
        Some(e) => arena.get(nid).is_some_and(|n| n.expanded() != e) && arena.set_expanded(nid, e),
    };
    if changed {
        events.toggled_expand = Some(nid);
    }
}

fn draw_triangle(painter: &egui::Painter, center: Pos2, expanded: bool, color: Color32) {
    let r = 4.0;
    let points = if expanded {
        vec![
            Pos2::new(center.x - r, center.y - r * 0.4),
            Pos2::new(center.x + r, center.y - r * 0.4),
            Pos2::new(center.x, center.y + r * 0.7),
        ]
    } else {
        vec![
            Pos2::new(center.x - r * 0.4, center.y - r),
            Pos2::new(center.x - r * 0.4, center.y + r),
            Pos2::new(center.x + r * 0.7, center.y),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// Шапка колонок во время перетаскивания — зона «сюда нельзя»: подпись
/// `drag_label` с `row: None, allowed: false`, курсор `NoDrop`,
/// `drop_hovering == Some(false)`. Сброса над шапкой нет.
#[allow(clippy::too_many_arguments)]
fn header_drop_zone<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &Ui,
    id: Id,
    ctx: &C,
    theme: &TableTheme,
    header_rect: Rect,
    outer_rect: Rect,
    radius: f32,
    events: &mut TreeEvents,
) {
    let Some(frame) = dnd::header_probe(ui, header_rect, outer_rect, radius) else {
        return;
    };
    if !frame.released
        && let Some(text) = T::drag_label(
            ctx,
            &frame.payload,
            DropHover {
                row: None,
                position: None,
                allowed: false,
            },
        )
    {
        theme.paint_drag_label(ui.ctx(), id, frame.pointer, text, false);
    }
    dnd::set_drop_cursor(ui, false);
    events.drop_hovering = Some(false);
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    struct N;
    impl TreeNode for N {
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
        }
    }
    #[test]
    fn drag_membership_is_frozen_even_when_live_selection_changes() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(N);
        let b = arena.add_root(N);
        let source = Id::new("frozen");
        let payload = RowDragPayload {
            source,
            items: DragItems::Nodes(vec![a.to_u64()]),
        };
        let mut state = TreeState::new();
        state.drag_origin = Some(OwnDrag {
            origin: DragOrigin::Selection,
            nodes: vec![a.to_u64()].into(),
            arena: arena.instance_id(),
            keys: None,
        });
        state.select(b);
        assert!(is_dragged(&state, &arena, &(), &payload, a));
        assert!(!is_dragged(&state, &arena, &(), &payload, b));
        state.clear_selection();
        assert!(is_dragged(&state, &arena, &(), &payload, a));
    }
}
