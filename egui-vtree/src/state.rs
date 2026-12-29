//! Состояние дерева между кадрами и плоский кэш видимых строк.

use crate::arena::{Change, NodeId, TreeArena, TreeNode, TreeNodeCtx};
use crate::node_set::NodeSet;
use egui_mods_core::mask::{MaskIdentity, same_mask};
use egui_mods_core::sanitize::finite_or;
use egui_vtable::{CellEditInterrupted, CellEditInterruptionReason, ColumnDef};
use std::cmp::Ordering;
use std::sync::Arc;

/// Состояние дерева: выделение, курсор, прокрутка, сортировка, фильтр,
/// ширины/скрытие колонок, инлайн-редактор и плоский кэш видимых строк.
///
/// Выделение хранится как множество `NodeId` (упорядоченный обход для
/// `selected()`); удалённые из арены узлы виджет вычищает сам.
#[derive(Clone, Debug, Default)]
pub struct TreeState {
    pub(crate) bound_arena: Option<u64>,
    /// Кэш [`Self::matched_len`]; ключ — арена, версии, фильтр и маска.
    pub(crate) matched: Option<MatchedCache>,
    pub(crate) edit_session: u64,
    pub(crate) edit_origin: Option<EditOrigin>,
    pub(crate) pending_edit_reported: bool,
    pub(crate) pending_edit: Option<CellEditInterrupted<NodeId>>,
    /// Скрытие колонок, override-ширины, подпись меню и набор колонок
    /// копирования (общий код с таблицей).
    pub(crate) columns: egui_vtable::ColumnState,
    pub(crate) selection: NodeSet,
    pub(crate) anchor: Option<NodeId>,
    /// Кэш позиции якоря в плоском виде (как `cursor_disp`): Shift+click не
    /// ищет якорь заново, пока вид не пересобран.
    pub(crate) anchor_disp: Option<(NodeId, u64, usize)>,
    pub(crate) cursor: Option<NodeId>,
    /// Кэш позиции курсора в плоском виде: `(курсор, поколение кэша,
    /// позиция)` — поиск O(n) только на клавишах навигации.
    pub(crate) cursor_disp: Option<(NodeId, u64, usize)>,
    /// Верхняя видимая строка плоского вида (дробная — колесо). `f64`: у
    /// `f32` на миллионах узлов шаг значения — доли и целые строки.
    pub(crate) scroll_row: f64,
    pub(crate) scroll_to: Option<NodeId>,
    /// Ключ сортировки: `(колонка, по возрастанию)`. Сортируются братья
    /// внутри каждого родителя.
    pub(crate) sort: Option<(usize, bool)>,
    /// Фильтр [`TreeNode::matches`]: видны совпавшие узлы и их предки.
    pub(crate) filter: Arc<str>,
    /// Внешняя маска узлов по слотам ([`Self::set_node_mask`]).
    pub(crate) node_mask: Option<Arc<[bool]>>,
    /// Узлы, свёрнутые пользователем **в отфильтрованном виде**. Предки
    /// совпадений там раскрыты автоматически, флаг `expanded` арены не
    /// трогается; сворачивание в фильтре живёт здесь и сбрасывается со
    /// сменой фильтра.
    pub(crate) filter_collapsed: crate::flags::Flags,
    pub(crate) filter_collapsed_gen: u64,
    /// Плоский кэш видимых строк и ключ, на котором он собран.
    pub(crate) flat: FlatCache,
    pub(crate) prepared_visibility: bool,
    pub(crate) prepared_cache_valid: bool,
    pub(crate) prepared_actions_blocked: bool,
    pub(crate) prepared_key: Option<crate::prepared::RequestKey>,
    pub(crate) view_revision: u64,
    /// Редактируемая сейчас ячейка `(NodeId, col)`.
    pub(crate) editing: Option<(NodeId, usize)>,
    /// Буфер редактируемого текста.
    pub(crate) edit_buf: String,
    /// На следующем кадре потребовать фокус на TextEdit'е.
    pub(crate) edit_focus_pending: bool,
    /// Редактор нарисован в текущем кадре (служебный флаг виджета).
    pub(crate) edit_drawn: bool,
    /// Follow-newest (см. `TreeConfig::auto_scroll_on_append`).
    pub(crate) at_bottom: bool,
    /// Колесо вверх отпустило конец (`FrameGeom::follow_tail`).
    pub(crate) tail_released: bool,
    pub(crate) last_row_count: usize,
    pub(crate) last_rows_fitting: f32,
    /// `(арена, версия)` последней чистки выделения от мёртвых узлов.
    pub(crate) pruned_for: Option<(u64, u64)>,
    /// Что взято в перетаскивание этим деревом: для отбраковки своих узлов
    /// (и их потомков) как цели сброса без поиска по payload.
    pub(crate) drag_origin: Option<OwnDrag>,
    /// Число видимых строк, нарисованное прошлым кадром: его смена просит
    /// один кадр, чтобы счёт из [`Self::visible_len`] над деревом догнал.
    pub(crate) drawn_len: Option<usize>,
    /// Буфер сверки текста редактируемой ячейки (без `String` на кадр).
    pub(crate) edit_scratch: String,
    /// Буферы раскладки колонок и кэш ширин: кадр их переиспользует.
    pub(crate) layout_scratch: egui_vtable::layout::LayoutScratch,
    /// Ключи строк, уже нарисованных в этом кадре: повтор ключа (нарушение
    /// контракта уникальности) получает id арены, а не коллизию egui Id.
    pub(crate) frame_keys: std::collections::HashSet<u64, foldhash::fast::RandomState>,
}

/// Identity и исходный текст ячейки на момент допуска редактора.
#[derive(Clone, Debug)]
pub(crate) struct EditOrigin {
    pub arena: u64,
    pub node: NodeId,
    pub col: usize,
    pub original: String,
    pub key: Option<u64>,
}

/// Перетаскивание, начатое этим деревом.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OwnDrag {
    /// Откуда взяты узлы — верно, пока экземпляр арены тот же (`NodeId`
    /// генерационные: правки той же арены чужих узлов под ними не дают).
    pub(crate) origin: DragOrigin,
    pub(crate) nodes: Arc<[u64]>,
    /// `TreeArena::instance_id` на начало drag. Сменился — арену
    /// пересобрали, те же `NodeId` у других узлов; свои — по `keys`.
    pub(crate) arena: u64,
    /// Ключи (`TreeNode::key`) перетаскиваемых узлов; `None` — ключи есть
    /// не у всех.
    pub(crate) keys: Option<egui_vtable::dnd::DragKeys>,
}

/// Источник текущего перетаскивания дерева.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum DragOrigin {
    /// Один узел вне выделения.
    Single(NodeId),
    /// Выделение целиком.
    Selection,
}

/// Узел из [`TreeState::filtered_preorder_items`]: глубина и позиция среди
/// братьев в арене (как последний элемент [`TreeArena::path`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PreorderItem {
    /// Узел.
    pub node: NodeId,
    /// Глубина: корень — 0.
    pub depth: usize,
    /// Индекс среди братьев в арене (не в порядке показа).
    pub index: usize,
}

impl PreorderItem {
    /// Обновить путь «корень, ребёнок, …» для этого узла по предыдущему: путь
    /// обрезается до `depth` и получает `index`. Для узлов в порядке
    /// `filtered_preorder_items` даёт ровно [`TreeArena::path`] за O(1)
    /// амортизированно, без аллокаций на узел.
    pub fn apply(&self, path: &mut Vec<usize>) {
        path.truncate(self.depth);
        path.push(self.index);
    }
}

/// Отметка актуальности [`TreeExportView`]: из чего построен порядок. Сравнивается
/// с текущей через [`TreeState::export_stamp`] / [`TreeExportView::is_stale`].
///
/// Учитываются экземпляр арены, версии топологии и данных, явные
/// [`TreeState::invalidate_view`], фильтр, маска узлов, сортировка и набор
/// видимых колонок — как у `egui_vtable::ExportStamp` таблицы. Раскрытие узлов
/// не учитывается: экспорт включает потомков свёрнутых.
///
/// Две независимые части: **данные** (арена, её топология и данные, явные
/// `invalidate_view`) и **представление** (фильтр, маска, сортировка, колонки);
/// см. [`TreeExportView::data_stale`] и [`TreeExportView::view_changed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeExportStamp {
    data: TreeDataStamp,
    view: TreeViewStamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeDataStamp {
    arena: u64,
    /// `topology_version`, не `version`: раскрытие узла экспорт не меняет
    /// (`items` включают потомков свёрнутых).
    topology: u64,
    data_version: u64,
    view_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeViewStamp {
    filter: String,
    mask: Option<MaskIdentity>,
    sort: Option<(usize, bool)>,
    columns: Vec<usize>,
}

/// Снимок порядка показа дерева для экспорта в файл: хост обходит `items`
/// кадрами с бюджетом времени, пишет ячейки `columns` через канонический
/// `TreeNode::cell` и между кадрами проверяет [`Self::data_stale`] и
/// [`Self::columns_valid`] — сменились ли данные арены и остались ли
/// захваченные колонки в `cols`. Пара к `egui_vtable::ExportView`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeExportView {
    /// Узлы под фильтром и маской в порядке показа, включая потомков свёрнутых
    /// (см. [`TreeState::filtered_preorder_items`]).
    pub items: Vec<PreorderItem>,
    /// Видимые колонки (индексы `ColumnDef`) в порядке показа.
    pub columns: Vec<usize>,
    /// Из чего построено; см. [`Self::is_stale`].
    pub stamp: TreeExportStamp,
}

impl TreeExportView {
    /// Изменились ли **данные**: экземпляр арены, её топология
    /// ([`TreeArena::topology_version`]) или данные
    /// ([`TreeArena::data_version`]) либо явный `invalidate_view()`. Прерывать
    /// идущий экспорт нужно по `data_stale || !columns_valid(cols)`
    /// ([`Self::columns_valid`]): фильтр, сортировка, маска и колонки на запись
    /// по захваченным `items` / `columns` не влияют ([`Self::view_changed`]).
    /// Раскрытие и сворачивание узлов — тоже нет: `items` включают потомков
    /// свёрнутых. Не обходит арену и не аллоцирует: O(1).
    ///
    /// Консервативно, в отличие от таблицы: версия топологии растёт при
    /// любой правке структуры (добавление, удаление, перенос, ленивая
    /// раскрываемость), а дописывание узлов от удаления или переноса уже
    /// захваченных по ней не отличить, поэтому «чистого роста» здесь нет.
    /// `invalidate_view()` тоже считается сменой данных (как в таблице:
    /// «данные могли поменяться молча»).
    #[must_use]
    pub fn data_stale<T>(&self, state: &TreeState, arena: &TreeArena<T>) -> bool {
        self.stamp.data != state.data_stamp(arena)
    }

    /// Все ли захваченные `columns` есть в текущих определениях `cols`
    /// (`max < cols.len()`). `false` — набор колонок хоста сократился, и запись
    /// по захваченным индексам вышла бы за `cols`: экспорт надо прервать.
    /// O(числа захваченных колонок), без аллокаций.
    #[must_use]
    pub fn columns_valid(&self, cols: &[ColumnDef]) -> bool {
        self.columns.iter().all(|&c| c < cols.len())
    }

    /// Изменилось ли представление (фильтр, маска, сортировка, видимые
    /// колонки). На идущий экспорт не влияет. Не аллоцирует.
    #[must_use]
    pub fn view_changed(&self, state: &TreeState, cols: &[ColumnDef]) -> bool {
        let v = &self.stamp.view;
        v.filter.as_str() != &*state.filter
            || v.mask != state.node_mask.as_ref().map(MaskIdentity::new)
            || v.sort != state.sort.filter(|&(c, _)| c < cols.len())
            || !v
                .columns
                .iter()
                .copied()
                .eq((0..cols.len()).filter(|&c| !state.is_column_hidden(c)))
    }

    /// Устарел ли снимок целиком: `data_stale || view_changed` (`arena`,
    /// `cols` — те же, что уходят в виджет). Для прерывания идущего экспорта
    /// нужны [`Self::data_stale`] и [`Self::columns_valid`]. Не обходит арену.
    #[must_use]
    pub fn is_stale<T>(&self, state: &TreeState, arena: &TreeArena<T>, cols: &[ColumnDef]) -> bool {
        self.data_stale(state, arena) || self.view_changed(state, cols)
    }
}

/// Строка плоского вида ([`TreeState::view_rows`]): узел, глубина и
/// **эффективные** флаги раскрытия — в отфильтрованном виде предки
/// совпадений раскрыты автоматически, и флаги не совпадают с флагами арены.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ViewRow {
    /// Узел.
    pub node: NodeId,
    /// Глубина в виде: корень — 0.
    pub depth: usize,
    /// Показывать треугольник.
    pub expandable: bool,
    /// Треугольник «раскрыт».
    pub expanded: bool,
}

/// Ключ плоского кэша: всё, от чего зависит состав и порядок строк.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FlatKey {
    arena: u64,
    version: u64,
    data_version: u64,
    filter: String,
    /// Маска узлов (сравнивается по указателю `Arc`).
    mask: Option<Arc<[bool]>>,
    sort: Option<(usize, bool)>,
    external: bool,
    collapse_gen: u64,
}

/// Для чего посчитан [`FlatCache::keep`]. Раскрытие, сортировка и сворачивание
/// под фильтром набор оставленных узлов не меняют.
#[derive(Clone, Debug)]
pub(crate) struct KeepKey {
    arena: u64,
    topology: u64,
    data_version: u64,
    filter: String,
    mask: Option<Arc<[bool]>>,
}

/// Кэш счёта совпавших узлов ([`TreeState::matched_len`]).
#[derive(Clone, Debug)]
pub(crate) struct MatchedCache {
    arena: u64,
    topology: u64,
    data_version: u64,
    filter: String,
    mask: Option<Arc<[bool]>>,
    len: usize,
}

/// Счётчики работы плоского кэша.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FlatStats {
    /// Полных пересборок (обычных и отфильтрованных).
    pub(crate) full_rebuilds: u64,
    /// Правок без полной пересборки.
    pub(crate) incremental: u64,
    /// Узлов, обойдённых обходом (полным или инкрементальным).
    pub(crate) visited: u64,
}

/// Плоский кэш + рабочие буферы пересборки (переиспользуются — без
/// аллокаций в установившемся режиме).
#[derive(Clone, Debug, Default)]
pub(crate) struct FlatCache {
    pub(crate) rows: Vec<ViewRow>,
    key: Option<FlatKey>,
    /// Растёт при каждой пересборке — ключ кэша позиции курсора.
    pub(crate) generation: u64,
    /// Строки вынуты виджетом на кадр; не вернулись — пересобрать.
    pub(crate) taken: bool,
    /// Счётчики пересборок (тесты сложности и диагностика).
    pub(crate) stats: FlatStats,
    /// Сколько корней арены уже отражено в `rows` (обычный вид).
    covered_roots: usize,
    /// `TreeArena::birth_mark` на момент последней сборки/правки: узел с
    /// большей `birth` в строках не мог быть.
    built_birth: u64,
    /// Буфер склейки поддеревьев при инкрементальной правке.
    splice: Vec<ViewRow>,
    stack: Vec<(NodeId, usize)>,
    siblings: Vec<NodeId>,
    order: Vec<NodeId>,
    keep: Vec<bool>,
    pub(crate) keep_key: Option<KeepKey>,
    /// Позиции братьев при вставке под сортировкой.
    heads: Vec<usize>,
}

impl TreeState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Прокрутить к узлу на ближайшем кадре (если он в плоском виде). Как
    /// `TableState::scroll_to_row` у таблицы; узел вне вида (свёрнут предок,
    /// отфильтрован) молча игнорируется на кадре применения.
    pub fn scroll_to_node(&mut self, id: NodeId) {
        self.scroll_to = Some(id);
    }

    /// Показать узел: раскрыть предков в арене (и снять их сворачивание в
    /// отфильтрованном виде) и прокрутить к нему на ближайшем кадре.
    /// Узел, скрытый фильтром или маской, остаётся скрытым — `scroll_to`
    /// для него молча игнорируется, как у [`Self::scroll_to_node`].
    /// `false` — id устарел; ничего не изменено.
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn reveal_node<T>(&mut self, arena: &mut TreeArena<T>, id: NodeId) -> bool {
        if !arena.expand_ancestors(id) {
            return false;
        }
        let mut uncollapsed = false;
        for a in arena.ancestors(id) {
            uncollapsed |= self.filter_collapsed.remove(&a);
        }
        if uncollapsed {
            self.filter_collapsed_gen = self
                .filter_collapsed_gen
                .checked_add(1)
                .expect("исчерпана версия сворачивания");
        }
        self.scroll_to = Some(id);
        true
    }

    /// Перенести состояние на **пересобранную** арену по [`TreeNode::key`]:
    /// выделение, якорь, курсор, отложенный `scroll_to_node`, редактируемая
    /// ячейка, раскрытие узлов и их сворачивание в отфильтрованном виде.
    /// Прокрутка сохраняется. Узел без ключа или с ключом, которого нет в
    /// `new`, выпадает (правка прерывается). Раскрытие копируется только для
    /// узлов с ключом в обеих аренах, и узел без детей в `new` не
    /// раскрывается. Ключи должны быть уникальны в дереве: при повторе
    /// берётся первый узел в прямом порядке.
    ///
    /// Вызывать **до первого кадра** с `new`: кадр с другой ареной без
    /// переноса сбрасывает выделение (см. [`Self::bind_arena`]). Один `ctx`
    /// служит ключам обеих арен. O(узлов `old` + `new`). Возвращает `true`,
    /// если изменились id выделения — при переносе в другую арену почти
    /// всегда. Ручное отображение id — [`Self::remap_selection`].
    #[must_use = "true — состав выделения изменился"]
    pub fn remap_by_key<T: TreeNode>(
        &mut self,
        old: &TreeArena<T>,
        new: &mut TreeArena<T>,
    ) -> bool {
        self.remap_by_key_with(old, new, &())
    }

    /// [`Self::remap_by_key`] для узлов с контекстом ([`TreeNodeCtx`]).
    #[must_use = "true — состав выделения изменился"]
    pub fn remap_by_key_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        old: &TreeArena<T>,
        new: &mut TreeArena<T>,
        ctx: &C,
    ) -> bool {
        self.remap_keyed(old, new, ctx, true)
    }

    /// Как [`Self::remap_by_key`], но раскрытие узлов и их сворачивание в
    /// отфильтрованном виде не трогает: дереву, которое строит раскрытие само
    /// (множество раскрытых узлов модели, правило фильтра), прежняя арена его
    /// не перезапишет. Переносятся выделение, якорь, курсор, отложенный
    /// `scroll_to_node` и редактируемая ячейка; прокрутка сохраняется.
    #[must_use = "true — состав выделения изменился"]
    pub fn remap_selection_by_key<T: TreeNode>(
        &mut self,
        old: &TreeArena<T>,
        new: &mut TreeArena<T>,
    ) -> bool {
        self.remap_selection_by_key_with(old, new, &())
    }

    /// [`Self::remap_selection_by_key`] для узлов с контекстом ([`TreeNodeCtx`]).
    #[must_use = "true — состав выделения изменился"]
    pub fn remap_selection_by_key_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        old: &TreeArena<T>,
        new: &mut TreeArena<T>,
        ctx: &C,
    ) -> bool {
        self.remap_keyed(old, new, ctx, false)
    }

    /// Перенос по ключам; `expansion` — копировать ли раскрытие и
    /// сворачивание под фильтром из `old`.
    fn remap_keyed<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        old: &TreeArena<T>,
        new: &mut TreeArena<T>,
        ctx: &C,
        expansion: bool,
    ) -> bool {
        let mut by_key: std::collections::HashMap<u64, NodeId, foldhash::fast::RandomState> =
            std::collections::HashMap::default();
        for id in new.preorder() {
            if let Some(k) = new.get(id).and_then(|n| n.data().key(ctx)) {
                by_key.entry(k).or_insert(id);
            }
        }
        let map = |id: NodeId| {
            old.get(id)
                .and_then(|n| n.data().key(ctx))
                .and_then(|k| by_key.get(&k).copied())
        };
        let (mut expand, mut collapse) = (Vec::new(), Vec::new());
        // Сворачивание под фильтром хранит id прежней арены: снять до
        // remap_selection (он его чистит при смене экземпляра) и вернуть.
        let mut filtered_collapsed = Vec::new();
        if expansion {
            for id in old.preorder() {
                if let (Some(n), Some(to)) = (old.get(id), map(id)) {
                    if n.expanded() {
                        expand.push(to);
                    } else {
                        collapse.push(to);
                    }
                }
            }
            filtered_collapsed.extend(
                old.preorder()
                    .filter(|id| self.filter_collapsed.contains(id))
                    .filter_map(map),
            );
        }
        let changed = self.remap_selection(&*new, map);
        if !filtered_collapsed.is_empty() {
            for id in filtered_collapsed {
                self.filter_collapsed.insert(id);
            }
            self.filter_collapsed_gen = self
                .filter_collapsed_gen
                .checked_add(1)
                .expect("исчерпана версия сворачивания");
        }
        new.set_expanded_many(expand, true);
        new.set_expanded_many(collapse, false);
        changed
    }

    /// Текущая позиция прокрутки: верхняя видимая строка плоского вида (дробная
    /// — колесо копится). Хост сохраняет её вместе с остальной раскладкой и
    /// возвращает через [`Self::set_scroll_row`].
    #[must_use]
    pub fn scroll_row(&self) -> f64 {
        self.scroll_row
    }

    /// На последнем нарисованном кадре viewport находился у конца дерева.
    #[must_use]
    pub fn is_at_bottom(&self) -> bool {
        self.at_bottom
    }

    /// Задать позицию прокрутки напрямую (в строках плоского вида); виджет
    /// зажмёт значение в допустимый диапазон на ближайшем кадре. Для перехода
    /// к узлу — [`Self::scroll_to_node`]. Нефинитное значение отбрасывается
    /// (прокрутка сбрасывается в 0).
    pub fn set_scroll_row(&mut self, row: f64) {
        self.scroll_row = finite_or(row, 0.0);
    }

    /// Выделить один узел.
    pub fn select(&mut self, id: NodeId) {
        self.selection.clear();
        self.selection.insert(id);
        self.anchor = Some(id);
        self.cursor = Some(id);
    }

    /// Переключить (Ctrl+click).
    #[must_use = "true — состав выделения изменился"]
    pub fn toggle_selection(&mut self, id: NodeId) -> bool {
        let changed = if self.selection.contains(id) {
            self.selection.remove(id)
        } else {
            self.selection.insert(id)
        };
        self.anchor = Some(id);
        self.cursor = Some(id);
        changed
    }

    /// Заменить выделение произвольным набором узлов (Ctrl+A и т. п.). Как у
    /// `TableState::replace_selection`: якорь Shift-диапазона — прежний якорь,
    /// если он входит в новый набор, иначе **первый** из набора; курсор
    /// клавиатуры — **последний**; пустой набор снимает и якорь, и курсор.
    pub fn replace_selection<I: IntoIterator<Item = NodeId>>(&mut self, ids: I) {
        let mut first = None;
        let mut last = None;
        self.selection.clear();
        for id in ids {
            first = first.or(Some(id));
            last = Some(id);
            self.selection.insert(id);
        }
        // Якорь пользователя переживает замену, если входит в новый набор
        // (Shift+click продолжает от него); иначе — первый элемент набора.
        self.anchor = self
            .anchor
            .filter(|&a| self.selection.contains(a))
            .or(first);
        self.cursor = last;
        // Хост мог передать уже удалённые id: следующий кадр подрежет их.
        self.pruned_for = None;
    }

    /// Диапазон между якорем и `id` в плоском виде **последнего кадра**
    /// (Shift+click-эквивалент; у таблицы `range_select_to` берёт индексы
    /// источника, у дерева порядок показа — единственный осмысленный).
    /// Выделение заменяется диапазоном, якорь остаётся прежним, курсор — `id`.
    /// Якорь вне вида (свёрнут предок, отфильтрован) или не задан — диапазон
    /// начинается с `id`. `false` — `id` вне вида либо состав не изменился.
    pub fn range_select_to(&mut self, id: NodeId) -> bool {
        let flat = std::mem::take(&mut self.flat.rows);
        let changed = match flat.iter().position(|r| r.node == id) {
            Some(to) => {
                let from = self
                    .anchor
                    .and_then(|a| self.anchor_position(&flat, a))
                    .unwrap_or(to);
                self.range_select_positions(&flat, from, to, false)
            }
            None => false,
        };
        self.flat.rows = flat;
        changed
    }

    /// Позиция узла в плоском виде через кэш якоря (поиск O(n) — только на
    /// промахе: вид пересобран или якорь сменился).
    pub(crate) fn anchor_position(&mut self, flat: &[ViewRow], node: NodeId) -> Option<usize> {
        egui_mods_core::nav::cached_position(
            &mut self.anchor_disp,
            node,
            self.flat.generation,
            |d| flat.get(d).is_some_and(|r| r.node == node),
            || flat.iter().position(|r| r.node == node),
        )
    }

    /// Запомнить известную позицию якоря (клик по строке её знает).
    pub(crate) fn remember_anchor_position(&mut self, node: NodeId, pos: usize) {
        self.anchor_disp = Some((node, self.flat.generation, pos));
    }

    /// Ctrl+A: выделить весь плоский вид. Уже выделенный целиком вид
    /// состав не меняет (`false`), якорь тогда — первая строка.
    pub(crate) fn select_all_in(&mut self, flat: &[ViewRow]) -> bool {
        let changed = self.selection.len() != flat.len()
            || flat.iter().any(|r| !self.selection.contains(r.node));
        if changed {
            self.replace_selection(flat.iter().map(|r| r.node));
        }
        // Ctrl+A: якорь — первая строка вида всегда (в отличие от
        // `replace_selection`, где якорь пользователя может пережить замену).
        self.anchor = flat.first().map(|r| r.node);
        changed
    }

    /// Есть ли выделение вообще.
    #[must_use]
    pub fn has_selection(&self) -> bool {
        !self.selection.is_empty()
    }

    /// Диапазон между позициями `from` и `to` плоского вида (Shift+click /
    /// Shift+↓). Якорь становится узлом `from`, курсор — `to`. O(длина
    /// диапазона + прежнее выделение), без поиска узлов по виду.
    pub(crate) fn range_select_positions(
        &mut self,
        flat: &[ViewRow],
        from: usize,
        to: usize,
        additive: bool,
    ) -> bool {
        let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
        let range = &flat[lo..=hi];
        let changed = if additive {
            let mut changed = false;
            for row in range {
                changed |= self.selection.insert(row.node);
            }
            changed
        } else {
            let changed = self.selection.len() != range.len()
                || range.iter().any(|r| !self.selection.contains(r.node));
            if changed {
                self.selection.clear();
                self.selection.extend(range.iter().map(|r| r.node));
            }
            changed
        };
        let (a, c) = (flat[from].node, flat[to].node);
        self.anchor = Some(a);
        self.cursor = Some(c);
        let generation = self.flat.generation;
        self.anchor_disp = Some((a, generation, from));
        self.cursor_disp = Some((c, generation, to));
        changed
    }

    #[must_use]
    pub fn is_selected(&self, id: NodeId) -> bool {
        self.selection.contains(id)
    }

    pub fn selected(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.selection.iter()
    }

    /// Число выделенных узлов.
    #[must_use]
    pub fn selection_len(&self) -> usize {
        self.selection.len()
    }

    /// Якорь Shift-диапазона.
    #[must_use]
    pub fn selection_anchor(&self) -> Option<NodeId> {
        self.anchor
    }

    /// Курсор клавиатуры.
    #[must_use]
    pub fn cursor(&self) -> Option<NodeId> {
        self.cursor
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
        self.cursor = None;
    }

    /// Перенос `старый id → новый` в арену `arena` (ту же или новую):
    /// выделение, якорь, курсор, отложенный `scroll_to_node` и редактируемая
    /// ячейка переезжают, а состояние привязывается к `arena` без сброса.
    /// `None` — узел исчез; исчезнувший редактируемый узел — отмена правки.
    /// Возвращает `true`, если состав выделения изменился.
    ///
    /// Если `arena` — другой экземпляр, сворачивание под фильтром
    /// сбрасывается (его id принадлежали прежней арене). Как у
    /// `TableState::remap_selection`, версии данных не нужно; плоский кэш
    /// дерева следит за экземпляром и версией арены сам. Новый документ без
    /// переноса — [`Self::bind_arena`].
    #[must_use = "true — состав выделения изменился"]
    pub fn remap_selection<T>(
        &mut self,
        arena: &TreeArena<T>,
        mut f: impl FnMut(NodeId) -> Option<NodeId>,
    ) -> bool {
        self.cursor_disp = None;
        let mut after = NodeSet::default();
        after.extend(self.selection.iter().filter_map(&mut f));
        let changed = !after.iter().eq(self.selection.iter());
        self.selection = after;
        self.anchor = self.anchor.and_then(&mut f);
        self.cursor = self.cursor.and_then(&mut f);
        self.scroll_to = self.scroll_to.and_then(&mut f);
        if let Some((node, col)) = self.editing {
            match f(node) {
                Some(n) => {
                    self.editing = Some((n, col));
                    if let Some(origin) = &mut self.edit_origin {
                        origin.node = n;
                    }
                }
                None => self.interrupt_edit(CellEditInterruptionReason::IdentityChanged),
            }
        }
        if self.anchor.is_none() {
            self.anchor = self.cursor.or_else(|| self.selection.first());
        }
        // Отображение могло дать уже удалённые id: следующий кадр подрежет их.
        self.pruned_for = None;
        let instance = arena.instance_id();
        if self.bound_arena.is_some_and(|old| old != instance) {
            self.filter_collapsed.clear();
            self.filter_collapsed_gen = self
                .filter_collapsed_gen
                .checked_add(1)
                .expect("исчерпана версия сворачивания");
        }
        self.bound_arena = Some(instance);
        if let Some(origin) = &mut self.edit_origin {
            origin.arena = instance;
        }
        changed
    }

    /// Скрыта ли колонка.
    #[must_use]
    pub fn is_column_hidden(&self, col: usize) -> bool {
        self.columns.is_hidden(col)
    }

    /// Показать/скрыть колонку. `false` — индекс за пределом хранилища
    /// состояния колонок; ничего не изменено.
    #[must_use = "false означает, что индекс колонки за пределом хранилища и ничего не изменено"]
    pub fn set_column_hidden(&mut self, col: usize, hidden: bool) -> bool {
        self.columns.set_hidden(col, hidden)
    }

    /// Ширина колонки (override после ресайза).
    #[must_use]
    pub fn column_width_override(&self, col: usize) -> Option<f32> {
        self.columns.width_override(col)
    }

    /// Программно задать ширину колонки. `false` — индекс за пределом
    /// хранилища состояния колонок; ничего не изменено.
    #[must_use = "false означает, что индекс колонки за пределом хранилища и ничего не изменено"]
    pub fn set_column_width(&mut self, col: usize, w: f32) -> bool {
        self.columns.set_width(col, w)
    }

    /// Подпись меню скрытия колонок без `Box::leak`: перекрывает
    /// `TreeConfig::columns_menu_title` (`&'static str`), пока задана. `None`
    /// возвращает подпись конфига.
    pub fn set_columns_menu_title(&mut self, title: Option<Arc<str>>) {
        self.columns.set_menu_title(title);
    }

    /// Набор колонок копирования без `Box::leak`: перекрывает
    /// `TreeConfig::copy_columns` (в том числе `CopyColumns::Set(&'static
    /// [usize])`), пока задан; семантика та же, что у `CopyColumns::Set`.
    /// `None` возвращает выбор из конфига.
    pub fn set_copy_columns(&mut self, columns: Option<Arc<[usize]>>) {
        self.columns.set_copy_columns(columns);
    }

    /// Инвалидировать представление после изменения семантического контекста.
    /// Сам адрес контекста не является версией; вызывает владелец данных.
    pub fn invalidate_view(&mut self) {
        self.flat.key = None;
        self.flat.keep_key = None;
        self.matched = None;
        self.view_revision = self
            .view_revision
            .checked_add(1)
            .expect("исчерпана версия контекста дерева");
        self.cursor_disp = None;
    }

    /// Освободить рабочие буферы на явном cold path. Сохраняет документ,
    /// selection, editor/draft и настройки; следующий кадр пересоберёт вид.
    /// visible_len/view до следующего кадра отражают пустой освобождённый кэш.
    pub fn release_cached_memory(&mut self) {
        self.flat = FlatCache::default();
        self.matched = None;
        self.cursor_disp = None;
        self.anchor_disp = None;
        self.selection.shrink();
        self.frame_keys = Default::default();
    }

    /// Применить отчёт retention этой арены до следующего кадра. false означает
    /// чужой scope; такая операция ничего не меняет. Frozen drag остаётся
    /// снимком исходного payload. Исчезнувший editor сохраняется losslessly.
    #[must_use = "false — чужой scope: отчёт не применён"]
    pub fn apply_retention(&mut self, report: &crate::TreeRetentionReport) -> bool {
        if self
            .bound_arena
            .is_some_and(|arena| arena != report.arena_instance())
        {
            return false;
        }
        if report.is_empty() {
            return true;
        }
        let removed: std::collections::HashSet<_, foldhash::fast::RandomState> =
            report.removed().iter().copied().collect();
        self.bound_arena = Some(report.arena_instance());
        let top = self.scroll_row.max(0.0).floor() as usize;
        // Считаем по старым позициям: один проход сохраняет scroll
        // compensation и делает повторный отчёт идемпотентным по этому кэшу.
        let retired: std::collections::HashSet<_, foldhash::fast::RandomState> =
            report.removed_roots().iter().copied().collect();
        let plain = self.filter.is_empty() && self.node_mask.is_none();
        let (visible_removed, above) = self
            .flat
            .drop_roots(retired.len(), plain, top, |id| retired.contains(&id));
        self.scroll_row = (self.scroll_row - above as f64).max(0.0);
        self.selection.retain(|id| !removed.contains(&id));
        self.anchor = self.anchor.filter(|id| !removed.contains(id));
        self.cursor = self.cursor.filter(|id| !removed.contains(id));
        self.scroll_to = self.scroll_to.filter(|id| !removed.contains(id));
        self.filter_collapsed.retain(|id| !removed.contains(id));
        if self.editing.is_some_and(|(id, _)| removed.contains(&id)) {
            self.interrupt_edit(CellEditInterruptionReason::MissingCell);
        }
        self.last_row_count = self.last_row_count.saturating_sub(visible_removed);
        // Повторный отчёт не компенсирует scroll второй раз по старому кэшу.
        self.pruned_for = None;
        // Строки уже без ушедших корней: обычный вид доберёт остальное по
        // журналу арены, полная пересборка не нужна.
        let key = self.flat.key.take().filter(|_| plain);
        self.invalidate_view();
        self.flat.key = key;
        self.flat.generation = self.flat.generation.wrapping_add(1);
        true
    }

    /// Текущий ключ сортировки `(колонка, по возрастанию)`.
    #[must_use]
    pub fn sort(&self) -> Option<(usize, bool)> {
        self.sort
    }

    /// Программно установить сортировку (братья внутри каждого родителя,
    /// устойчиво, по [`TreeNode::compare_dir`]). Структура арены не
    /// меняется.
    pub fn set_sort(&mut self, sort: Option<(usize, bool)>) {
        self.sort = sort;
    }

    /// Текущий фильтр.
    #[must_use]
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Заменить фильтр. Пустой — обычный вид по флагам раскрытия арены;
    /// иначе видны узлы с [`TreeNode::matches`] и все их предки (раскрытые
    /// автоматически, без изменения `expanded` в арене).
    pub fn set_filter(&mut self, s: &str) {
        if self.filter.as_ref() != s {
            self.filter = Arc::from(s);
            self.filter_collapsed.clear();
            self.filter_collapsed_gen = self
                .filter_collapsed_gen
                .checked_add(1)
                .expect("исчерпана версия сворачивания");
        }
    }

    /// Внешняя маска узлов: узел совпал, только если `mask[id.slot()]`
    /// ([`NodeId::slot`]); слоты за концом маски не совпадают. Как и со
    /// строковым фильтром ([`Self::set_filter`], сочетание — по «и»),
    /// видны совпавшие узлы и все их предки, раскрытые автоматически.
    /// `None` — маски нет.
    ///
    /// Маска неизменяема, смена узнаётся по указателю `Arc`: тот же `Arc`
    /// — без пересборки плоского вида, новый — пересборка и сброс
    /// сворачиваний в отфильтрованном виде. Слоты переиспользуются после
    /// удаления узлов — пересобирайте маску вместе со структурой арены
    /// (удобно через [`TreeArena::mask_where`]).
    pub fn set_node_mask(&mut self, mask: Option<Arc<[bool]>>) {
        if !same_mask(self.node_mask.as_ref(), mask.as_ref()) {
            self.filter_collapsed.clear();
            self.filter_collapsed_gen = self
                .filter_collapsed_gen
                .checked_add(1)
                .expect("исчерпана версия сворачивания");
        }
        self.node_mask = mask;
    }

    /// Текущая маска узлов ([`Self::set_node_mask`]).
    #[must_use]
    pub fn node_mask(&self) -> Option<&Arc<[bool]>> {
        self.node_mask.as_ref()
    }

    /// Программно запустить редактирование ячейки.
    ///
    /// Виджет на ближайшем кадре проверит условия (`text_editable`, узел
    /// жив, колонка в пределах, `CellKind::Text`, `cell_editable`) — иначе
    /// interruption с сохранением draft. Просто
    /// за экраном — дерево докрутит до него.
    ///
    /// Открытый редактор: Enter или уход фокуса — коммит
    /// (`TreeEvents::cell_edit_committed`), Esc — отмена. Ячейка перестала
    /// рисоваться (прокрутка, свёрнут родитель, скрыта колонка, фильтр) —
    /// коммит после проверки identity; удалённый или изменённый узел — interruption.
    ///
    /// Возвращает `false`, если активная или ещё не забранная правка заняла
    /// слот (для явной замены сначала заберите её через `take_edit_draft`)
    /// либо исчерпан счётчик сессий редактора; не паникует.
    #[must_use = "false — правка не начата: слот занят или исчерпан счётчик сессий"]
    pub fn start_editing(&mut self, node: NodeId, col: usize, initial: String) -> bool {
        if self.editing.is_some() || self.pending_edit.is_some() {
            return false;
        }
        let Some(session) = self.edit_session.checked_add(1) else {
            return false;
        };
        self.edit_session = session;
        self.edit_origin = None;
        self.editing = Some((node, col));
        self.edit_buf = initial;
        self.edit_focus_pending = true;
        true
    }

    /// Забрать активную либо прерванную правку перед закрытием документа.
    /// До первой проверки original неизвестен; initial остаётся draft.
    pub fn take_edit_draft(&mut self) -> Option<CellEditInterrupted<NodeId>> {
        if self.editing.is_some() {
            self.interrupt_edit(CellEditInterruptionReason::ExplicitReset);
        }
        self.pending_edit_reported = false;
        self.pending_edit.take()
    }

    /// Событие выдаётся один раз, recovery-слот остаётся до `take_edit_draft`.
    pub(crate) fn report_edit(&mut self) -> Option<CellEditInterrupted<NodeId>> {
        if self.pending_edit_reported {
            return None;
        }
        let draft = self.pending_edit.as_ref()?.clone();
        self.pending_edit_reported = true;
        Some(draft)
    }

    pub(crate) fn interrupt_edit(&mut self, reason: CellEditInterruptionReason) {
        let Some((row, col)) = self.editing.take() else {
            return;
        };
        let origin = self.edit_origin.take();
        self.pending_edit_reported = false;
        self.pending_edit = Some(CellEditInterrupted {
            row,
            col,
            key: origin.as_ref().and_then(|o| o.key),
            original: origin.map_or_else(String::new, |o| o.original),
            draft: std::mem::take(&mut self.edit_buf),
            reason,
        });
        self.edit_focus_pending = false;
    }

    /// Явно привязать состояние к документу, сохранив настройки колонок.
    /// Прерванная правка остаётся доступна через take_edit_draft.
    pub fn bind_arena<T>(&mut self, arena: &TreeArena<T>) {
        self.bind_instance(arena.instance_id());
    }

    pub(crate) fn bind_instance(&mut self, instance: u64) -> bool {
        let changed = self.bound_arena.is_some_and(|old| old != instance);
        if changed {
            self.interrupt_edit(CellEditInterruptionReason::IdentityChanged);
            self.selection.clear();
            self.anchor = None;
            self.cursor = None;
            self.scroll_to = None;
            self.scroll_row = 0.0;
            self.at_bottom = false;
            self.last_row_count = 0;
            self.cursor_disp = None;
            self.filter_collapsed.clear();
            self.filter_collapsed_gen = self
                .filter_collapsed_gen
                .checked_add(1)
                .expect("исчерпана версия сворачивания");
        }
        self.bound_arena = Some(instance);
        changed
    }

    /// Прекратить редактирование, отбросив изменения.
    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.edit_origin = None;
        self.edit_buf.clear();
        self.edit_focus_pending = false;
    }

    /// В режиме ли редактирования сейчас.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Текущая редактируемая ячейка.
    #[must_use]
    pub fn editing_cell(&self) -> Option<(NodeId, usize)> {
        self.editing
    }

    /// Число строк плоского вида на последнем кадре. Для текущего кадра
    /// (после смены фильтра/раскрытия) — [`Self::filtered_len`].
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.flat.rows.len()
    }

    /// Узлы плоского вида в порядке отрисовки (как на последнем кадре).
    pub fn view(&self) -> impl ExactSizeIterator<Item = NodeId> + '_ {
        self.flat.rows.iter().map(|r| r.node)
    }

    /// Строки плоского вида с глубиной и эффективными флагами раскрытия, в
    /// порядке отрисовки (как на последнем кадре): статус-бар «уровень N»,
    /// своя навигация, экспорт с отступами. Индекс — позиция отображения.
    #[must_use]
    pub fn view_rows(&self) -> &[ViewRow] {
        &self.flat.rows
    }

    /// Число **строк вида** (не совпадений) **для текущего кадра**, до
    /// [`crate::virtual_tree`]: пересобирает тот же кэш, что и виджет, так
    /// что следующий кадр второго прохода не делает; при неизменном ключе —
    /// O(1).
    ///
    /// Без фильтра и маски это видимые строки (узлы под раскрытыми
    /// предками), с фильтром — совпавшие узлы **вместе с их предками**
    /// (предки раскрыты автоматически, кроме свёрнутых в фильтре
    /// пользователем). Для счёта «N из M» по совпадениям, независимо от
    /// раскрытия, — [`Self::matched_len`].
    pub fn filtered_len<T: TreeNode>(&mut self, arena: &TreeArena<T>, cols: &[ColumnDef]) -> usize {
        self.filtered_len_with(arena, &(), cols)
    }

    /// [`Self::filtered_len`] для узлов с контекстом ([`TreeNodeCtx`],
    /// пара к [`crate::virtual_tree_with`]).
    pub fn filtered_len_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        cols: &[ColumnDef],
    ) -> usize {
        self.ensure_flat(arena, ctx, cols);
        self.flat.rows.len()
    }

    /// Сколько узлов **совпало** с фильтром и маской — независимо от
    /// раскрытия и без предков, которые показаны ради совпавших потомков.
    /// Без фильтра и маски совпадают все живые узлы арены. Для «N из M»:
    /// `matched_len` из [`TreeArena::len`].
    ///
    /// Без фильтра и маски — O(1) (`arena.len()`). Иначе один обход O(узлов) при
    /// смене арены (версии), фильтра или маски, дальше O(1) из кэша; сортировка
    /// и раскрытие на счёт не влияют. У стримингового дерева под фильтром
    /// каждое изменение арены даёт один такой обход на кадр, где счёт читают —
    /// вызывайте его раз в кадр и не чаще, чем нужно показать «N из M».
    pub fn matched_len<T: TreeNode>(&mut self, arena: &TreeArena<T>) -> usize {
        self.matched_len_with(arena, &())
    }

    /// [`Self::matched_len`] для узлов с контекстом ([`TreeNodeCtx`]).
    pub fn matched_len_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
    ) -> usize {
        // Без фильтра и маски совпадают все живые узлы: обхода и кэша не нужно.
        if self.filter.is_empty() && self.node_mask.is_none() {
            return arena.len();
        }
        if let Some(c) = &self.matched
            && c.arena == arena.instance_id()
            && c.topology == arena.topology_version()
            && c.data_version == arena.data_version()
            && c.filter == self.filter.as_ref()
            && same_mask(c.mask.as_ref(), self.node_mask.as_ref())
        {
            return c.len;
        }
        let mask = self.node_mask.as_deref();
        let filter: &str = self.filter.as_ref();
        let mut len = 0usize;
        let mut stack: Vec<NodeId> = arena.roots().to_vec();
        while let Some(id) = stack.pop() {
            let Some(n) = arena.get(id) else { continue };
            stack.extend_from_slice(n.children());
            if mask.is_none_or(|m| m.get(id.index as usize).copied().unwrap_or(false))
                && (filter.is_empty() || n.data().matches(ctx, filter))
            {
                len += 1;
            }
        }
        self.matched = Some(MatchedCache {
            arena: arena.instance_id(),
            topology: arena.topology_version(),
            data_version: arena.data_version(),
            filter: filter.to_owned(),
            mask: self.node_mask.clone(),
            len,
        });
        len
    }

    /// Все узлы под текущим фильтром и маской **в порядке показа**,
    /// включая потомков свёрнутых узлов: совпавшие и их предки (предки
    /// нужны, чтобы иерархия не рвалась; число совпавших без предков —
    /// [`Self::matched_len`]). Без фильтра и маски — все узлы. Сортировка
    /// братьев — текущая `sort` (внешняя `sort_external` порядок не
    /// меняет, как и в виде). Для экспорта в файл вместе с
    /// [`TreeArena::path`].
    ///
    /// Не меняет кэш вида и состояние; O(узлов) на вызов — вызывайте один раз
    /// на экспорт и обходите результат кадрами с бюджетом.
    pub fn filtered_preorder<T: TreeNode>(
        &self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
    ) -> impl ExactSizeIterator<Item = NodeId> + use<T> {
        self.filtered_preorder_with(arena, &(), cols)
    }

    /// [`Self::filtered_preorder`] для узлов с контекстом ([`TreeNodeCtx`]).
    pub fn filtered_preorder_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &self,
        arena: &TreeArena<T>,
        ctx: &C,
        cols: &[ColumnDef],
    ) -> impl ExactSizeIterator<Item = NodeId> + use<C, T> {
        self.filtered_preorder_items_with(arena, ctx, cols)
            .map(|item| item.node)
    }

    /// [`Self::filtered_preorder`] с глубиной и индексом среди братьев в арене:
    /// позиция каждого узла за O(1), без квадратичных `TreeArena::path`.
    /// Путь узла в смысле [`TreeArena::path`] ведёт [`PreorderItem::apply`].
    ///
    /// Один проход O(узлов) плюс O(детей каждого встреченного родителя) на
    /// индексы братьев; память — два вектора по числу слотов арены.
    pub fn filtered_preorder_items<T: TreeNode>(
        &self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
    ) -> impl ExactSizeIterator<Item = PreorderItem> + use<T> {
        self.filtered_preorder_items_with(arena, &(), cols)
    }

    /// [`Self::filtered_preorder_items`] для узлов с контекстом.
    pub fn filtered_preorder_items_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &self,
        arena: &TreeArena<T>,
        ctx: &C,
        cols: &[ColumnDef],
    ) -> impl ExactSizeIterator<Item = PreorderItem> + use<C, T> {
        let sort = self.sort.filter(|&(c, _)| c < cols.len());
        let sort = sort.filter(|&(c, _)| !cols.get(c).is_some_and(|d| d.sort_external));
        // Свежий кэш без свёрнутых узлов: полный прямой обход оставленных.
        let mut scratch = FlatCache::default();
        scratch.rebuild_filtered(
            arena,
            ctx,
            &self.filter,
            self.node_mask.as_deref(),
            sort,
            &crate::flags::Flags::default(),
            false,
            &mut || true,
        );
        // Индекс среди братьев в арене: список детей родителя размечается один
        // раз при первой встрече (корни — «виртуальный родитель» с индексом
        // `slot_count`).
        let slots = arena.slot_count();
        let mut index = vec![0usize; slots];
        let mut filled = vec![false; slots + 1];
        let fill = |index: &mut [usize],
                    filled: &mut [bool],
                    parent: Option<NodeId>,
                    siblings: &[NodeId]| {
            let key = parent.map_or(slots, |p| p.index as usize);
            if !std::mem::replace(&mut filled[key], true) {
                for (i, s) in siblings.iter().enumerate() {
                    index[s.index as usize] = i;
                }
            }
        };
        let mut items = Vec::with_capacity(scratch.rows.len());
        for row in &scratch.rows {
            let Some(node) = arena.get(row.node) else {
                continue;
            };
            match node.parent().and_then(|p| arena.get(p).map(|n| (p, n))) {
                Some((p, parent)) => fill(&mut index, &mut filled, Some(p), parent.children()),
                None => fill(&mut index, &mut filled, None, arena.roots()),
            }
            items.push(PreorderItem {
                node: row.node,
                depth: row.depth,
                index: index[row.node.index as usize],
            });
        }
        items.into_iter()
    }

    /// Порядок показа для экспорта «как в дереве» со штампом актуальности:
    /// [`Self::filtered_preorder_items`] плюс видимые колонки. Не меняет кэш
    /// вида; O(узлов) на вызов.
    pub fn export_view<T: TreeNode>(
        &self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
    ) -> TreeExportView {
        self.export_view_with(arena, &(), cols)
    }

    /// [`Self::export_view`] для узлов с контекстом ([`TreeNodeCtx`]).
    pub fn export_view_with<C: ?Sized, T: TreeNodeCtx<C>>(
        &self,
        arena: &TreeArena<T>,
        ctx: &C,
        cols: &[ColumnDef],
    ) -> TreeExportView {
        let stamp = self.export_stamp(arena, cols);
        TreeExportView {
            items: self
                .filtered_preorder_items_with(arena, ctx, cols)
                .collect(),
            columns: stamp.view.columns.clone(),
            stamp,
        }
    }

    /// Текущая отметка экспорта без обхода арены (для сравнения с
    /// [`TreeExportView::stamp`]). Сортировка, не попавшая в `cols`,
    /// отбрасывается так же, как при построении вида.
    #[must_use]
    pub fn export_stamp<T>(&self, arena: &TreeArena<T>, cols: &[ColumnDef]) -> TreeExportStamp {
        TreeExportStamp {
            data: self.data_stamp(arena),
            view: TreeViewStamp {
                filter: self.filter.to_string(),
                mask: self.node_mask.as_ref().map(MaskIdentity::new),
                sort: self.sort.filter(|&(c, _)| c < cols.len()),
                columns: (0..cols.len())
                    .filter(|&c| !self.is_column_hidden(c))
                    .collect(),
            },
        }
    }

    /// Часть отметки про данные: O(1), без аллокаций.
    fn data_stamp<T>(&self, arena: &TreeArena<T>) -> TreeDataStamp {
        TreeDataStamp {
            arena: arena.instance_id(),
            topology: arena.topology_version(),
            data_version: arena.data_version(),
            view_revision: self.view_revision,
        }
    }

    /// Пересобрать плоский кэш, если сменился ключ `(экземпляр арены,
    /// версия, фильтр, сортировка, сворачивания в фильтре)`.
    pub(crate) fn ensure_flat<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        cols: &[ColumnDef],
    ) {
        self.sort = self.sort.filter(|&(col, _)| col < cols.len());
        if self.prepared_visibility {
            return;
        }
        self.prepared_cache_valid = false;
        let external = self
            .sort
            .is_some_and(|(c, _)| cols.get(c).is_some_and(|d| d.sort_external));
        // Данные узлов читают только фильтр и сортировка: без них правка
        // данных не меняет плоский вид и не должна его пересобирать.
        let data_version = if self.filter.is_empty() && (external || self.sort.is_none()) {
            0
        } else {
            arena.data_version()
        };
        let fresh = !self.flat.taken
            && self.flat.key.as_ref().is_some_and(|k| {
                k.arena == arena.instance_id()
                    && k.version == arena.version()
                    && k.data_version == data_version
                    && k.filter.as_str() == self.filter.as_ref()
                    && same_mask(k.mask.as_ref(), self.node_mask.as_ref())
                    && k.sort == self.sort
                    && k.external == external
                    && k.collapse_gen == self.filter_collapsed_gen
            });
        if fresh {
            return;
        }
        let sort = if external {
            None
        } else {
            self.sort.filter(|&(c, _)| c < cols.len())
        };
        // Обычный вид и та же настройка: правки арены с версии кэша
        // применяются на месте (раскрытие, дописывание в конец).
        let plain = self.filter.is_empty() && self.node_mask.is_none() && !self.flat.taken;
        let base_version = self
            .flat
            .key
            .as_ref()
            .filter(|k| {
                plain
                    && k.arena == arena.instance_id()
                    && k.data_version == data_version
                    && k.filter.is_empty()
                    && k.mask.is_none()
                    && k.sort == self.sort
                    && k.external == external
                    && k.collapse_gen == self.filter_collapsed_gen
            })
            .map(|k| k.version);
        let incremental = base_version
            .and_then(|v| arena.changes_since(v))
            .is_some_and(|changes| self.flat.apply_changes(arena, ctx, changes, sort));
        if incremental {
            if let Some(k) = &mut self.flat.key {
                k.version = arena.version();
            }
            self.flat.generation = self.flat.generation.wrapping_add(1);
            return;
        }
        if self.filter.is_empty() && self.node_mask.is_none() {
            let _ = self
                .flat
                .rebuild_plain(arena, ctx, sort, None, &mut || true);
        } else {
            // Данные читает только строковый фильтр.
            let data_version = if self.filter.is_empty() {
                0
            } else {
                arena.data_version()
            };
            let reuse = self.flat.keep_key.as_ref().is_some_and(|k| {
                k.arena == arena.instance_id()
                    && k.topology == arena.topology_version()
                    && k.data_version == data_version
                    && k.filter.as_str() == self.filter.as_ref()
                    && same_mask(k.mask.as_ref(), self.node_mask.as_ref())
            });
            self.flat.rebuild_filtered(
                arena,
                ctx,
                &self.filter,
                self.node_mask.as_deref(),
                sort,
                &self.filter_collapsed,
                reuse,
                &mut || true,
            );
            if !reuse {
                self.flat.keep_key = Some(KeepKey {
                    arena: arena.instance_id(),
                    topology: arena.topology_version(),
                    data_version,
                    filter: self.filter.to_string(),
                    mask: self.node_mask.clone(),
                });
            }
        }
        self.flat.key = Some(FlatKey {
            arena: arena.instance_id(),
            version: arena.version(),
            data_version,
            filter: self.filter.to_string(),
            mask: self.node_mask.clone(),
            sort: self.sort,
            external,
            collapse_gen: self.filter_collapsed_gen,
        });
        self.flat.generation = self.flat.generation.wrapping_add(1);
        self.flat.taken = false;
    }

    /// Свернуть/раскрыть узел в отфильтрованном виде (флаг арены не
    /// меняется). Возвращает новое состояние «раскрыт».
    pub(crate) fn toggle_filter_collapse(&mut self, id: NodeId) -> bool {
        let expanded = if self.filter_collapsed.remove(&id) {
            true
        } else {
            self.filter_collapsed.insert(id);
            false
        };
        self.filter_collapsed_gen = self
            .filter_collapsed_gen
            .checked_add(1)
            .expect("исчерпана версия сворачивания");
        expanded
    }
}

impl FlatCache {
    /// Обычный вид: DFS от корней по флагам раскрытия арены. O(видимых +
    /// сортировка братьев раскрытых узлов).
    pub(crate) fn rebuild_plain<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        sort: Option<(usize, bool)>,
        expanded_flags: Option<&crate::flags::Flags>,
        current: &mut dyn FnMut() -> bool,
    ) -> bool {
        if !current() {
            return false;
        }
        self.rows.clear();
        self.stats.full_rebuilds += 1;
        self.covered_roots = arena.roots().len();
        self.built_birth = arena.birth_mark();
        dfs_plain(
            &mut self.stack,
            &mut self.siblings,
            &mut self.rows,
            &mut self.stats.visited,
            arena,
            ctx,
            arena.roots(),
            0,
            sort,
            expanded_flags,
            current,
        )
    }

    /// Применить правки арены с версии кэша без полного обхода (только
    /// обычный вид — без фильтра и маски). Раскрытие/сворачивание — склейка
    /// поддерева видимых потомков узла, дописывание корней и детей —
    /// вставка в конец; цена — O(затронутое поддерево) плюс сдвиг хвоста
    /// вектора и по одному поиску строки на правку. `false` — правки не из
    /// этого словаря (или слишком много): кэш в неопределённом состоянии,
    /// вызывающий пересобирает его целиком.
    pub(crate) fn apply_changes<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        changes: &[Change],
        sort: Option<(usize, bool)>,
    ) -> bool {
        // Поиск строки — линейный: больше этого числа проще пересобрать.
        const MAX_SEARCHES: usize = 8;
        let mut searches = 0usize;
        // Дети одного родителя ищутся одним поиском (ниже они группируются по
        // родителю): ленивая подгрузка 100 детей — один поиск, не сто. Узлы
        // новее вида не ищутся вовсе: их собирает обход нового корня.
        let mut parents: Vec<NodeId> = Vec::new();
        for c in changes {
            match c {
                Change::AppendRoot | Change::RetireRoots => {}
                Change::Expansion(id) => searches += usize::from(self.may_have_row(arena, *id)),
                Change::AppendChild(parent, _) => {
                    if self.may_have_row(arena, *parent) && !parents.contains(parent) {
                        parents.push(*parent);
                        searches += 1;
                    }
                }
            }
            if searches > MAX_SEARCHES {
                return false;
            }
        }
        let mut tmp = std::mem::take(&mut self.splice);
        tmp.clear();
        let ok = self.apply_changes_inner(arena, ctx, changes, sort, &mut tmp);
        self.splice = tmp;
        if ok {
            self.built_birth = arena.birth_mark();
            self.stats.incremental += 1;
        }
        ok
    }

    /// Мог ли узел стоять в строках кэша: жив и не новее последней сборки.
    fn may_have_row<T>(&self, arena: &TreeArena<T>, id: NodeId) -> bool {
        arena.get(id).is_some_and(|n| n.birth <= self.built_birth)
    }

    fn apply_changes_inner<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        changes: &[Change],
        sort: Option<(usize, bool)>,
        tmp: &mut Vec<ViewRow>,
    ) -> bool {
        let roots = arena.roots();
        // 1. Старые корни стоят раньше новых (перестановка сбрасывает журнал).
        //    Ушедшие убираются, новые — хвост списка (с поддеревьями по текущим
        //    флагам раскрытия).
        let old =
            roots.partition_point(|&id| arena.get(id).is_some_and(|n| n.birth <= self.built_birth));
        if self.covered_roots > old {
            let gone = self.covered_roots - old;
            self.drop_roots(gone, true, 0, |id| arena.get(id).is_none());
        }
        if self.covered_roots != old {
            return false;
        }
        let fresh = &roots[old..];
        let ok = match sort {
            Some(sort) if !fresh.is_empty() => {
                self.insert_sorted(arena, ctx, 0..self.rows.len(), 0, fresh, sort, tmp)
            }
            _ => dfs_plain(
                &mut self.stack,
                &mut self.siblings,
                &mut self.rows,
                &mut self.stats.visited,
                arena,
                ctx,
                fresh,
                0,
                None,
                None,
                &mut || true,
            ),
        };
        if !ok {
            return false;
        }
        self.covered_roots = roots.len();
        // 2. Раскрытие/сворачивание: строка приводится к текущему флагу
        //    узла; повторные и взаимно отменяющиеся правки — без работы.
        for change in changes {
            let Change::Expansion(id) = *change else {
                continue;
            };
            // Ушёл вместе с корнем или новее вида (уже собран с текущими
            // флагами).
            let Some(node) = arena.get(id).filter(|_| self.may_have_row(arena, id)) else {
                continue;
            };
            let Some(pos) = self.rows.iter().position(|r| r.node == id) else {
                continue; // скрыт свёрнутым предком: вид не меняется
            };
            self.rows[pos].expandable = node.expandable();
            let want = node.expanded();
            let row = self.rows[pos];
            if row.expanded == want {
                continue;
            }
            self.rows[pos].expanded = want;
            if want {
                tmp.clear();
                if !dfs_plain(
                    &mut self.stack,
                    &mut self.siblings,
                    tmp,
                    &mut self.stats.visited,
                    arena,
                    ctx,
                    node.children(),
                    row.depth.saturating_add(1),
                    sort,
                    None,
                    &mut || true,
                ) {
                    return false;
                }
                self.rows.splice(pos + 1..pos + 1, tmp.drain(..));
            } else {
                let end = block_end(&self.rows, pos);
                self.rows.drain(pos + 1..end);
            }
        }
        // 3. Дети, дописанные в конец списка старого узла: строка родителя
        //    уточняется, а в раскрытом родителе дети встают в конец блока.
        //    Дети новых узлов уже учтены их собственным обходом выше.
        let mut seen: Vec<NodeId> = Vec::new();
        for change in changes {
            let Change::AppendChild(parent, _) = *change else {
                continue;
            };
            let Some(pnode) = arena
                .get(parent)
                .filter(|_| self.may_have_row(arena, parent))
            else {
                continue;
            };
            if seen.contains(&parent) {
                continue;
            }
            seen.push(parent);
            let Some(pos) = self.rows.iter().position(|r| r.node == parent) else {
                continue;
            };
            self.rows[pos].expandable = pnode.expandable();
            if !(self.rows[pos].expanded && pnode.expanded()) {
                continue;
            }
            let depth = self.rows[pos].depth.saturating_add(1);
            let end = block_end(&self.rows, pos);
            let added: Vec<NodeId> = changes
                .iter()
                .filter_map(|c| match *c {
                    Change::AppendChild(p, c) if p == parent => Some(c),
                    _ => None,
                })
                .collect();
            // Блок уже собран обходом всех текущих детей (родитель раскрыт
            // в этом же пакете): первый дописанный ребёнок на месте.
            if let Some(&first) = added.first()
                && self.rows[pos + 1..end]
                    .iter()
                    .any(|r| r.node == first && r.depth == depth)
            {
                continue;
            }
            if let Some(sort) = sort {
                if !self.insert_sorted(arena, ctx, pos + 1..end, depth, &added, sort, tmp) {
                    return false;
                }
                continue;
            }
            tmp.clear();
            if !dfs_plain(
                &mut self.stack,
                &mut self.siblings,
                tmp,
                &mut self.stats.visited,
                arena,
                ctx,
                &added,
                depth,
                None,
                None,
                &mut || true,
            ) {
                return false;
            }
            self.rows.splice(end..end, tmp.drain(..));
        }
        true
    }

    /// Какие узлы оставляет фильтр ([`Self::keep`]): O(всех узлов).
    fn fill_keep<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        filter: &str,
        mask: Option<&[bool]>,
        current: &mut dyn FnMut() -> bool,
    ) -> bool {
        // 1. Прямой обход всех узлов (без учёта раскрытия).
        self.order.clear();
        self.stack.clear();
        self.stack.extend(arena.roots().iter().map(|&r| (r, 0)));
        while let Some((id, _)) = self.stack.pop() {
            if !current() {
                return false;
            }
            if let Some(n) = arena.get(id) {
                self.stats.visited += 1;
                self.order.push(id);
                self.stack.extend(n.children().iter().map(|&c| (c, 0)));
            }
        }
        // 2. Снизу вверх (обратный прямой обход — дети раньше родителей):
        //    keep = совпал сам ∨ есть оставленный потомок.
        self.keep.clear();
        self.keep.resize(arena.slot_count(), false);
        for &id in self.order.iter().rev() {
            if !current() {
                return false;
            }
            let i = id.index as usize;
            let Some(n) = arena.get(id) else {
                continue;
            };
            if !self.keep[i]
                && mask.is_none_or(|m| m.get(i).copied().unwrap_or(false))
                && (filter.is_empty() || n.data().matches(ctx, filter))
            {
                self.keep[i] = true;
            }
            if self.keep[i]
                && let Some(p) = n.parent()
            {
                self.keep[p.index as usize] = true;
            }
        }
        true
    }

    /// Убрать строки ушедших корней вместе с их поддеревьями: `gone` зовётся
    /// только для корней. `count` — сколько корней ушло; в обычном виде (`plain`)
    /// все они показаны, и если стоят в начале, остальные строки не читаются.
    /// Возвращает число убранных строк и сколько из них было выше `top`.
    fn drop_roots(
        &mut self,
        count: usize,
        plain: bool,
        top: usize,
        gone: impl Fn(NodeId) -> bool,
    ) -> (usize, usize) {
        let mut found = 0;
        let end = self
            .rows
            .iter()
            .position(|r| {
                if r.depth > 0 {
                    return false;
                }
                let live = !gone(r.node);
                found += usize::from(!live);
                live
            })
            .unwrap_or(self.rows.len());
        let mut above = end.min(top);
        let before = self.rows.len();
        self.rows.drain(..end);
        if !(plain && found == count) {
            let (mut at, mut dead) = (end, false);
            self.rows.retain(|r| {
                if r.depth == 0 {
                    dead = gone(r.node);
                    found += usize::from(dead);
                }
                above += usize::from(dead && at < top);
                at += 1;
                !dead
            });
        }
        if plain {
            self.covered_roots = self.covered_roots.saturating_sub(found);
        }
        (before - self.rows.len(), above)
    }

    /// Вставить новых братьев `fresh` на их места под сортировкой: строки
    /// `range` содержат уже упорядоченных братьев на глубине `depth`. Равные
    /// встают после старых, как при устойчивой сортировке с нуля. Сравнений —
    /// O(Δ log n), остальное — один проход по строкам без вызова `compare`.
    fn insert_sorted<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        range: std::ops::Range<usize>,
        depth: usize,
        fresh: &[NodeId],
        (col, asc): (usize, bool),
        tmp: &mut Vec<ViewRow>,
    ) -> bool {
        let cmp = |a: NodeId, b: NodeId| compare_nodes(arena, ctx, a, b, col, asc);
        let mut fresh = fresh.to_vec();
        fresh.sort_by(|&a, &b| cmp(a, b));
        let mut heads = std::mem::take(&mut self.heads);
        heads.clear();
        heads.extend(range.clone().filter(|&i| self.rows[i].depth == depth));
        tmp.clear();
        // Место в `rows` и конец куска в `tmp` для каждого нового узла.
        let mut at: Vec<(usize, usize)> = Vec::with_capacity(fresh.len());
        let mut lo = 0;
        for id in fresh {
            lo += heads[lo..].partition_point(|&i| cmp(self.rows[i].node, id) != Ordering::Greater);
            if !dfs_plain(
                &mut self.stack,
                &mut self.siblings,
                tmp,
                &mut self.stats.visited,
                arena,
                ctx,
                &[id],
                depth,
                Some((col, asc)),
                None,
                &mut || true,
            ) {
                return false;
            }
            at.push((heads.get(lo).copied().unwrap_or(range.end), tmp.len()));
        }
        self.heads = heads;
        let Some(&filler) = tmp.first() else {
            return true;
        };
        // С конца: каждая старая строка сдвигается один раз.
        let mut src = self.rows.len();
        self.rows.resize(src + tmp.len(), filler);
        let mut dst = self.rows.len();
        for (i, &(pos, end)) in at.iter().enumerate().rev() {
            self.rows.copy_within(pos..src, dst - (src - pos));
            dst -= src - pos;
            src = pos;
            let start = i.checked_sub(1).map_or(0, |p| at[p].1);
            dst -= end - start;
            self.rows[dst..dst + (end - start)].copy_from_slice(&tmp[start..end]);
        }
        true
    }

    /// Отфильтрованный вид: узел виден, если совпал сам или совпал кто-то
    /// из потомков. Совпал — прошёл маску (если она есть; слот за концом
    /// маски — нет) и строковый фильтр (если он не пуст). Предки совпадений
    /// раскрыты автоматически (кроме свёрнутых пользователем в фильтре).
    /// O(всех узлов) на пересборку.
    pub(crate) fn rebuild_filtered<C: ?Sized, T: TreeNodeCtx<C>>(
        &mut self,
        arena: &TreeArena<T>,
        ctx: &C,
        filter: &str,
        mask: Option<&[bool]>,
        sort: Option<(usize, bool)>,
        collapsed: &crate::flags::Flags,
        reuse_keep: bool,
        current: &mut dyn FnMut() -> bool,
    ) -> bool {
        if !current() {
            return false;
        }
        self.stats.full_rebuilds += 1;
        if !reuse_keep && !self.fill_keep(arena, ctx, filter, mask, current) {
            return false;
        }
        // Плоский вид по оставленным узлам.
        self.rows.clear();
        self.stack.clear();
        let keep = &self.keep;
        if !push_siblings(
            &mut self.stack,
            &mut self.siblings,
            arena,
            ctx,
            arena.roots(),
            0,
            sort,
            Some(keep),
            current,
        ) {
            return false;
        }
        while let Some((id, depth)) = self.stack.pop() {
            if !current() {
                return false;
            }
            let Some(n) = arena.get(id) else {
                continue;
            };
            let expandable = n.expandable || n.children().iter().any(|c| keep[c.index as usize]);
            let expanded = expandable && !n.children().is_empty() && !collapsed.contains(&id);
            self.rows.push(ViewRow {
                node: id,
                depth,
                expandable,
                expanded,
            });
            if expanded {
                let d = depth.saturating_add(1);
                if !push_siblings(
                    &mut self.stack,
                    &mut self.siblings,
                    arena,
                    ctx,
                    n.children(),
                    d,
                    sort,
                    Some(keep),
                    current,
                ) {
                    return false;
                }
            }
        }
        current()
    }
}

/// Конец блока строки `pos` (исключительно): строка и все следующие за ней
/// более глубокие — её видимое поддерево.
fn block_end(rows: &[ViewRow], pos: usize) -> usize {
    let depth = rows[pos].depth;
    rows[pos + 1..]
        .iter()
        .position(|r| r.depth <= depth)
        .map_or(rows.len(), |k| pos + 1 + k)
}

/// Итеративный обход обычного вида: узлы `ids` (и раскрытые потомки) на
/// глубине `depth` дописываются в `out`. Рекурсия падала на реальных
/// данных — цепочках PE-импортов, глубоких иерархиях ФС. `visited` —
/// счётчик обойдённых узлов (для тестов сложности).
fn dfs_plain<C: ?Sized, T: TreeNodeCtx<C>>(
    stack: &mut Vec<(NodeId, usize)>,
    siblings: &mut Vec<NodeId>,
    out: &mut Vec<ViewRow>,
    visited: &mut u64,
    arena: &TreeArena<T>,
    ctx: &C,
    ids: &[NodeId],
    depth: usize,
    sort: Option<(usize, bool)>,
    expanded_flags: Option<&crate::flags::Flags>,
    current: &mut dyn FnMut() -> bool,
) -> bool {
    stack.clear();
    if !push_siblings(stack, siblings, arena, ctx, ids, depth, sort, None, current) {
        return false;
    }
    while let Some((id, depth)) = stack.pop() {
        let Some(n) = arena.get(id) else {
            continue;
        };
        if !current() {
            return false;
        }
        *visited += 1;
        let expanded = expanded_flags.map_or_else(|| n.expanded(), |f| f.contains(&id));
        out.push(ViewRow {
            node: id,
            depth,
            expandable: n.expandable(),
            expanded,
        });
        if expanded {
            let d = depth.saturating_add(1);
            if !push_siblings(
                stack,
                siblings,
                arena,
                ctx,
                n.children(),
                d,
                sort,
                None,
                current,
            ) {
                return false;
            }
        }
    }
    current()
}

/// Порядок братьев под сортировкой.
fn compare_nodes<C: ?Sized, T: TreeNodeCtx<C>>(
    arena: &TreeArena<T>,
    ctx: &C,
    a: NodeId,
    b: NodeId,
    col: usize,
    asc: bool,
) -> Ordering {
    match (arena.get(a), arena.get(b)) {
        (Some(x), Some(y)) => x.data().compare_dir(ctx, y.data(), col, asc),
        _ => Ordering::Equal,
    }
}

/// Положить братьев на стек обхода (в обратном порядке — `pop` идёт с
/// конца), отсортировав по `sort` устойчиво и отбросив не прошедших
/// `keep`. `scratch` — переиспользуемый буфер.
fn push_siblings<C: ?Sized, T: TreeNodeCtx<C>>(
    stack: &mut Vec<(NodeId, usize)>,
    scratch: &mut Vec<NodeId>,
    arena: &TreeArena<T>,
    ctx: &C,
    ids: &[NodeId],
    depth: usize,
    sort: Option<(usize, bool)>,
    keep: Option<&[bool]>,
    current: &mut dyn FnMut() -> bool,
) -> bool {
    if !current() {
        return false;
    }
    let kept =
        |id: &NodeId| keep.is_none_or(|k| k.get(id.index as usize).copied().unwrap_or(false));
    match sort {
        None => stack.extend(
            ids.iter()
                .rev()
                .filter(|id| kept(id))
                .map(|&id| (id, depth)),
        ),
        Some((col, asc)) => {
            scratch.clear();
            scratch.extend(ids.iter().copied().filter(|id| kept(id)));
            if !current() {
                return false;
            }
            // Устойчивая сортировка: равные остаются в порядке структуры.
            scratch.sort_by(|&a, &b| compare_nodes(arena, ctx, a, b, col, asc));
            if !current() {
                return false;
            }
            stack.extend(scratch.iter().rev().map(|&id| (id, depth)));
        }
    }
    current()
}

#[cfg(test)]
mod audit_tests {
    use super::*;
    use crate::arena::{TreeArena, TreeNode};

    struct Item(u32);
    impl TreeNode for Item {
        fn cell(&self, _col: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.0.to_string());
        }
        fn compare(&self, other: &Self, _col: usize) -> Ordering {
            self.0.cmp(&other.0)
        }
        fn matches(&self, _needle: &str) -> bool {
            self.0.is_multiple_of(2)
        }
    }

    fn setup() -> (TreeArena<Item>, Vec<NodeId>, Vec<ColumnDef>) {
        let mut arena = TreeArena::new();
        let ids = (0..50).map(|i| arena.add_root(Item(i))).collect();
        (arena, ids, vec![ColumnDef::new("n")])
    }

    #[test]
    fn data_edit_rebuilds_the_flat_view_only_when_sort_or_filter_reads_data() {
        // P2: data_version входил в ключ всегда, и правка одной ячейки
        // пересобирала весь плоский вид.
        let (mut arena, ids, cols) = setup();
        let mut st = TreeState::new();
        st.ensure_flat(&arena, &(), &cols);
        let g = st.flat.generation;
        arena.update_data(ids[3], |d| d.0 = 99);
        arena.invalidate_data();
        st.ensure_flat(&arena, &(), &cols);
        assert_eq!(st.flat.generation, g, "без sort/filter данные не читаются");
        st.sort = Some((0, true));
        st.ensure_flat(&arena, &(), &cols);
        let g = st.flat.generation;
        assert!(g > 0);
        arena.update_data(ids[3], |d| d.0 = 100);
        st.ensure_flat(&arena, &(), &cols);
        assert_eq!(st.flat.generation, g + 1, "под сортировкой — пересборка");
        assert_eq!(st.flat.rows.last().map(|r| r.node), Some(ids[3]));
        st.sort = None;
        st.filter = Arc::from("x");
        st.ensure_flat(&arena, &(), &cols);
        let g = st.flat.generation;
        arena.update_data(ids[4], |d| d.0 = 1);
        st.ensure_flat(&arena, &(), &cols);
        assert_eq!(st.flat.generation, g + 1, "под фильтром — пересборка");
        assert!(!st.flat.rows.iter().any(|r| r.node == ids[4]));
    }
}
