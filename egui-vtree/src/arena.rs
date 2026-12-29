//! Арена узлов дерева с генерационными идентификаторами.
//!
//! `NodeId` — пара `(index, generation)`. Удаление узла помечает слот
//! свободным; при повторном занятии `generation` растёт, поэтому старый
//! `NodeId` уже *не найдёт* новый узел — это защищает от «висячих» ссылок в
//! UI-состоянии (выделение, курсор), когда структура меняется под ногами.
//! Слот, дошедший до `u32::MAX` поколений, выводится из оборота навсегда
//! (как в `slotmap`): переполнение счётчика вернуло бы старые `NodeId` к
//! жизни (ABA). Аналогично `slotmap`, но без внешней зависимости и с
//! минимально нужным API.

use egui_vtable::{DropHover, DropPosition, RowDragPayload};
use std::cmp::Ordering;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

/// Данные пользователя в узле дерева.
///
/// Трейт не требует ни `Send`, ни `'static`, ни `Clone` — арена хранит
/// любой тип; виджет лишь вызывает эти методы для видимых строк (и для
/// всех узлов — при пересборке отфильтрованного/отсортированного вида).
pub trait TreeNode {
    /// Записать текст ячейки в буфер (`out.clear()` в начале — обязательное).
    fn cell(&self, col: usize, out: &mut String);
    /// Текст для paint/accessibility; полный cell остаётся для copy/editor.
    /// Layout уже учитывает clipping, отступ дерева и ведущую текстуру.
    fn cell_display(
        &self,
        col: usize,
        _layout: &egui_vtable::CellTextLayout<'_>,
        out: &mut String,
    ) {
        self.cell(col, out);
    }
    /// Диапазоны относятся к результату cell_display, не к полному cell.
    /// При переопределении preview нужно согласовать и эти диапазоны.
    fn cell_display_spans(
        &self,
        col: usize,
        _layout: &egui_vtable::CellTextLayout<'_>,
        out: &mut Vec<egui_vtable::CellTextSpan>,
    ) {
        self.cell_spans(col, out);
    }

    /// Цветовые spans UTF-8 текста; буфер обязательно очищается.
    fn cell_spans(&self, _col: usize, out: &mut Vec<egui_vtable::CellTextSpan>) {
        out.clear();
    }
    /// Стиль строки (`bg`, `fg`, `weak`). `None` — оставляем настройки темы.
    fn row_style(&self) -> Option<egui_vtable::RowStyle> {
        None
    }
    /// Стиль отдельной ячейки — приоритетнее `row_style`.
    fn cell_style(&self, _col: usize) -> Option<egui_vtable::CellStyle> {
        None
    }
    /// Тип содержимого ячейки ([`egui_vtable::CellKind`]): Text, Icon, Checkbox,
    /// Button, Meter, Badge. По умолчанию текст.
    fn cell_kind(&self, _col: usize) -> egui_vtable::CellKind {
        egui_vtable::CellKind::Text
    }
    /// Разрешено ли редактирование этой ячейки. Требует
    /// `TreeConfig::text_editable = true` для включения UI.
    fn cell_editable(&self, _col: usize) -> bool {
        false
    }
    /// Порядок братьев при сортировке по колонке `col` (клик по заголовку
    /// или [`crate::TreeState::set_sort`]). Сортируются дети каждого
    /// родителя по отдельности, устойчиво; иерархия не ломается.
    ///
    /// **Контракт** — полный порядок (как у [`Ord`]): для `f64` —
    /// `total_cmp`, а не `partial_cmp().unwrap()`. Несогласованный
    /// компаратор может уронить `sort_by` (Rust ≥ 1.81 вправе
    /// паниковать). По умолчанию все равны — сортировка оставляет порядок
    /// структуры. У `TableRow::compare` метод обязателен; расхождение
    /// умышленное (у дерева порядок задаёт структура).
    fn compare(&self, _other: &Self, _col: usize) -> Ordering {
        Ordering::Equal
    }
    /// Направленное сравнение; по умолчанию — [`Self::compare`] с
    /// разворотом при `asc == false`.
    fn compare_dir(&self, other: &Self, col: usize, asc: bool) -> Ordering {
        let o = self.compare(other, col);
        egui_vtable::hooks::directed(o, asc)
    }
    /// Совпадение с фильтром [`crate::TreeState::set_filter`]
    /// (регистронезависимость — забота реализации). В отфильтрованном виде
    /// видны совпавшие узлы и их предки. По умолчанию — не совпадает
    /// (у `TableRow::matches` метод обязателен; расхождение умышленное).
    fn matches(&self, _needle: &str) -> bool {
        false
    }
    /// Текст подсказки при наведении на ячейку `col` (виджет покажет
    /// tooltip).
    fn hover_text(&self, _col: usize) -> Option<String> {
        None
    }
    /// Дешёвый признак rich tooltip; не форматирует полный payload.
    fn has_hover_ui(&self, _col: usize) -> bool {
        false
    }
    /// Вызывается лишь внутри реально показанного tooltip, вне Context lock.
    /// Payload/число элементов ограничивает реализация потребителя.
    fn hover_ui(&self, _col: usize, _ui: &mut egui::Ui) {}

    /// Иконка-текстура ячейки — значок exe, миниатюра, аватар процесса.
    ///
    /// В [`egui_vtable::CellKind::Text`] рисуется слева от текста, в
    /// [`egui_vtable::CellKind::Icon`] — вместо глифа. Полный контракт —
    /// [`egui_vtable::TableRow::cell_texture`].
    fn cell_texture(&self, _col: usize) -> Option<egui::TextureId> {
        None
    }

    /// Можно ли начать перетаскивание с этого узла (при
    /// `TreeConfig::drag_rows`). По умолчанию — да.
    fn draggable(&self) -> bool {
        true
    }

    /// Может ли узел принять детей сбросом «внутрь»
    /// ([`DropPosition::Into`]), даже если он не раскрываемый. Раскрываемые
    /// узлы (есть дети или [`TreeArena::set_expandable`]) принимают всегда;
    /// лист по умолчанию — нет: его середина делится между «перед» и
    /// «после». Верните `true` у контейнеров без детей (пустой проект).
    fn accepts_children(&self) -> bool {
        false
    }

    /// Принимает ли узел сброс `payload` в позицию `pos` (при
    /// `TreeConfig::accept_drops`). `false` — отметка «нельзя», курсор
    /// `NoDrop`, `dropped_on` не приходит. Фильтр источников — по
    /// `payload.source` (`id` виджета, из которого тащат). Сброс узла в
    /// себя или своего потомка отсекается виджетом сам.
    fn accepts_drop(&self, _payload: &RowDragPayload, _pos: DropPosition) -> bool {
        true
    }

    /// Устойчивый ключ узла (id объекта модели), **уникальный в дереве**;
    /// замена сущности обязана менять ключ. Переживает **пересборку арены**
    /// (новый экземпляр — те же `NodeId` у других узлов):
    /// - identity строки: нажатие до пересборки завершается кликом или
    ///   двойным кликом по узлу с тем же ключом;
    /// - прерванная правка несёт ключ (`CellEditInterrupted::key`): по нему
    ///   хост находит объект после пересборки;
    /// - [`crate::TreeState::remap_by_key`] переносит выделение и раскрытие
    ///   ([`crate::TreeState::remap_selection_by_key`] — без раскрытия);
    /// - drag: дерево-источник узнаёт свои перетаскиваемые узлы и их
    ///   потомков по ключам, снятым при начале drag (без ключа отбраковку
    ///   решает [`Self::accepts_drop`]).
    ///
    /// По умолчанию — `None`: identity — generational `NodeId` в своей арене.
    fn key(&self) -> Option<u64> {
        None
    }

    /// Принимает ли дерево сброс `payload` в **пустое место под строками**
    /// (при `TreeConfig::accept_drops`). `true` — подсветка пустой зоны,
    /// курсор `Grabbing`, `drop_allowed()` и `dropped` с `dropped_on == None`;
    /// `false` — отметка «нельзя», курсор `NoDrop`, ни `drop_allowed()`, ни
    /// `dropped`. По умолчанию `true` — как до появления метода.
    fn accepts_drop_empty(_payload: &RowDragPayload) -> bool
    where
        Self: Sized,
    {
        true
    }

    /// Подпись у указателя во время перетаскивания над деревом-целью
    /// (слой `Tooltip`, стиль — `TableTheme`: фон `bg`, текст `fg`,
    /// рамка `drop_target` / `drop_denied`). `None` — подписи нет; по
    /// умолчанию выключено. Контракт — `egui_vtable::TableRow::drag_label`.
    fn drag_label(_payload: &RowDragPayload, _hover: DropHover<'_, Self, NodeId>) -> Option<String>
    where
        Self: Sized,
    {
        None
    }
}

/// Узел с **контекстом дерева** — то же, что [`TreeNode`], но каждый метод
/// получает `ctx: &C` (разрядность образа, локаль…), чтобы per-tree данные
/// не хранились в каждом узле. Используется с
/// [`crate::virtual_tree_with`]; любой [`TreeNode`] автоматически
/// реализует `TreeNodeCtx<()>`. Пара к `egui_vtable::TableRowCtx`.
pub trait TreeNodeCtx<C: ?Sized> {
    /// См. [`TreeNode::cell`].
    fn cell(&self, ctx: &C, col: usize, out: &mut String);
    /// См. TreeNode::cell_display.
    fn cell_display(
        &self,
        ctx: &C,
        col: usize,
        _layout: &egui_vtable::CellTextLayout<'_>,
        out: &mut String,
    ) {
        self.cell(ctx, col, out);
    }
    /// См. TreeNode::cell_display_spans.
    fn cell_display_spans(
        &self,
        ctx: &C,
        col: usize,
        _layout: &egui_vtable::CellTextLayout<'_>,
        out: &mut Vec<egui_vtable::CellTextSpan>,
    ) {
        self.cell_spans(ctx, col, out);
    }

    /// Цветовые spans ячейки с контекстом.
    fn cell_spans(&self, _ctx: &C, _col: usize, out: &mut Vec<egui_vtable::CellTextSpan>) {
        out.clear();
    }
    /// См. [`TreeNode::row_style`].
    fn row_style(&self, _ctx: &C) -> Option<egui_vtable::RowStyle> {
        None
    }
    /// См. [`TreeNode::cell_style`].
    fn cell_style(&self, _ctx: &C, _col: usize) -> Option<egui_vtable::CellStyle> {
        None
    }
    /// См. [`TreeNode::cell_kind`].
    fn cell_kind(&self, _ctx: &C, _col: usize) -> egui_vtable::CellKind {
        egui_vtable::CellKind::Text
    }
    /// См. [`TreeNode::cell_editable`].
    fn cell_editable(&self, _ctx: &C, _col: usize) -> bool {
        false
    }
    /// См. [`TreeNode::compare`].
    fn compare(&self, _ctx: &C, _other: &Self, _col: usize) -> Ordering {
        Ordering::Equal
    }
    /// См. [`TreeNode::compare_dir`].
    fn compare_dir(&self, ctx: &C, other: &Self, col: usize, asc: bool) -> Ordering {
        let o = self.compare(ctx, other, col);
        egui_vtable::hooks::directed(o, asc)
    }
    /// См. [`TreeNode::matches`].
    fn matches(&self, _ctx: &C, _needle: &str) -> bool {
        false
    }
    /// См. [`TreeNode::hover_text`].
    fn hover_text(&self, _ctx: &C, _col: usize) -> Option<String> {
        None
    }
    /// См. TreeNode::has_hover_ui.
    fn has_hover_ui(&self, _ctx: &C, _col: usize) -> bool {
        false
    }
    /// См. TreeNode::hover_ui.
    fn hover_ui(&self, _ctx: &C, _col: usize, _ui: &mut egui::Ui) {}

    /// См. [`TreeNode::cell_texture`].
    fn cell_texture(&self, _ctx: &C, _col: usize) -> Option<egui::TextureId> {
        None
    }
    /// См. [`TreeNode::draggable`].
    fn draggable(&self, _ctx: &C) -> bool {
        true
    }
    /// См. [`TreeNode::accepts_children`].
    fn accepts_children(&self, _ctx: &C) -> bool {
        false
    }
    /// См. [`TreeNode::accepts_drop`].
    fn accepts_drop(&self, _ctx: &C, _payload: &RowDragPayload, _pos: DropPosition) -> bool {
        true
    }
    /// См. [`TreeNode::key`].
    fn key(&self, _ctx: &C) -> Option<u64> {
        None
    }
    /// См. [`TreeNode::accepts_drop_empty`].
    fn accepts_drop_empty(_ctx: &C, _payload: &RowDragPayload) -> bool
    where
        Self: Sized,
    {
        true
    }
    /// См. [`TreeNode::drag_label`].
    fn drag_label(
        _ctx: &C,
        _payload: &RowDragPayload,
        _hover: DropHover<'_, Self, NodeId>,
    ) -> Option<String>
    where
        Self: Sized,
    {
        None
    }
}

impl<T: TreeNode> TreeNodeCtx<()> for T {
    egui_vtable::forward_unit_ctx_hooks!(TreeNode, NodeId);
    fn accepts_children(&self, _ctx: &()) -> bool {
        TreeNode::accepts_children(self)
    }
}

// Идентификатор узла в арене. Копируемый, стабильный до удаления самого узла.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId {
    pub(crate) index: u32,
    pub(crate) generation: NonZeroU32,
}

impl NodeId {
    /// Упаковка в `u64`: полезная нагрузка перетаскивания
    /// ([`egui_vtable::DragItems::Nodes`]), ключи сохранения и т. п. Обратно —
    /// [`Self::from_u64`].
    #[must_use]
    pub fn to_u64(self) -> u64 {
        (u64::from(self.index) << 32) | u64::from(self.generation.get())
    }
    /// Слот узла в арене — индекс в маске узлов
    /// ([`crate::TreeState::set_node_mask`], [`TreeArena::mask_where`]).
    /// Слот живого узла уникален; после удаления узла слот может занять
    /// новый (с другим поколением).
    #[must_use]
    pub fn slot(self) -> usize {
        self.index as usize
    }
    /// Обратная упаковка. `None`, если generation = 0.
    #[must_use]
    pub fn from_u64(v: u64) -> Option<Self> {
        let generation = NonZeroU32::new(v as u32)?;
        Some(Self {
            index: (v >> 32) as u32,
            generation,
        })
    }
}

/// Узел арены: данные пользователя + связи + флаги раскрытия.
#[derive(Clone, Debug)]
pub struct Node<T> {
    pub(crate) birth: u64,
    pub(crate) data: T,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    pub(crate) expanded: bool,
    /// Узел раскрываемый, даже если детей ещё нет: ленивое дерево
    /// материализует их только после первого раскрытия.
    pub(crate) expandable: bool,
}

impl<T> Node<T> {
    #[must_use]
    pub fn data(&self) -> &T {
        &self.data
    }
    pub fn data_mut(&mut self) -> &mut T {
        &mut self.data
    }
    #[must_use]
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }
    #[must_use]
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
    #[must_use]
    pub fn expanded(&self) -> bool {
        self.expanded
    }
    /// Показывать ли треугольник раскрытия (учитывает ленивых родителей).
    #[must_use]
    pub fn expandable(&self) -> bool {
        self.expandable || !self.children.is_empty()
    }

    fn new(data: T, parent: Option<NodeId>) -> Self {
        Self {
            birth: 0,
            data,
            parent,
            children: Vec::new(),
            expanded: false,
            expandable: false,
        }
    }
}

/// Обход в прямом порядке ([`TreeArena::descendants`], [`TreeArena::preorder`]):
/// явный стек срезов детей, без рекурсии и без копирования списков.
pub struct Descendants<'a, T> {
    arena: &'a TreeArena<T>,
    stack: Vec<std::slice::Iter<'a, NodeId>>,
}

impl<T> Iterator for Descendants<'_, T> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        loop {
            let top = self.stack.last_mut()?;
            let Some(&id) = top.next() else {
                self.stack.pop();
                continue;
            };
            if let Some(n) = self.arena.get(id)
                && !n.children.is_empty()
            {
                self.stack.push(n.children.iter());
            }
            return Some(id);
        }
    }
}

impl<T> std::iter::FusedIterator for Descendants<'_, T> {}

// Ручной Clone: derive потребовал бы `T: Clone`, а копируются только ссылки.
impl<T> Clone for Descendants<'_, T> {
    fn clone(&self) -> Self {
        Self {
            arena: self.arena,
            stack: self.stack.clone(),
        }
    }
}

#[derive(Clone)]
enum Slot<T> {
    Occupied {
        generation: NonZeroU32,
        node: Node<T>,
    },
    /// Свободный слот. Выведенный из оборота (поколение `u32::MAX`) в
    /// free-list не входит и больше не занимается.
    Free {
        generation: NonZeroU32,
        next_free: Option<u32>,
    },
}

/// Источник уникальных идентификаторов экземпляров арены.
static NEXT_ARENA_ID: AtomicU64 = AtomicU64::new(1);

fn allocate_arena_id(counter: &AtomicU64) -> Option<u64> {
    counter
        .try_update(AtomicOrdering::Relaxed, AtomicOrdering::Relaxed, |next| {
            next.checked_add(1)
        })
        .ok()
}
fn fresh_arena_id() -> u64 {
    allocate_arena_id(&NEXT_ARENA_ID).expect("исчерпаны identity экземпляров дерева")
}

/// Запись журнала правок арены ([`TreeArena::changes_since`]): только то,
/// что плоский вид умеет применить без полной пересборки.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// Сменился флаг раскрытия или раскрываемости узла (берутся текущие).
    Expansion(NodeId),
    /// Новый корень дописан в конец списка корней.
    AppendRoot,
    /// Новый ребёнок `.1` дописан в конец детей узла `.0`.
    AppendChild(NodeId, NodeId),
    /// Корни ушли целиком вместе с потомками (вытеснение по лимиту).
    RetireRoots,
}

/// Предел журнала: дальше отстающий пересобирает вид целиком (журнал без
/// читателя не растёт бесконечно).
const JOURNAL_CAP: usize = 4096;

/// Арена узлов + корень.
pub struct TreeArena<T> {
    slots: Vec<Slot<T>>,
    free_head: Option<u32>,
    roots: Vec<NodeId>,
    /// Растёт при каждой структурной правке: добавление, удаление,
    /// перенос, сортировка, смена раскрытия. Ключ кэша плоских строк.
    version: u64,
    topology_version: u64,
    /// Журнал структурных правок для инкрементального плоского вида: запись
    /// `journal[i]` — переход версии `journal_base + i` → `journal_base + i + 1`.
    /// Правка вне словаря [`Change`] или переполнение журнала сбрасывают его
    /// (`journal_base = version`): отставший дальше пересобирает вид целиком.
    journal: Vec<Change>,
    journal_base: u64,
    /// Растёт при каждом освобождении слота: пока не менялась, мёртвых
    /// узлов в выделении не прибавилось (чистка по ней, а не по версии
    /// топологии — дописывание узлов выделение не трогает).
    removal_epoch: u64,
    pub(crate) expanded_flags: crate::flags::Flags,
    pub(crate) expansion_revision: u64,
    /// Версия данных для фильтра/сортировки, отдельно от структуры.
    data_version: u64,
    next_birth: u64,
    /// Число живых узлов — `len()` за O(1).
    live: usize,
    /// Уникальный идентификатор экземпляра (новый у `new`/`default` **и** у
    /// `clone`). Входит в ключ кэша виджета: подмена арены на другую с
    /// совпавшей `version` иначе показывала бы чужую структуру.
    instance: u64,
}

impl<T> Default for TreeArena<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free_head: None,
            roots: Vec::new(),
            version: 0,
            topology_version: 0,
            journal: Vec::new(),
            journal_base: 0,
            removal_epoch: 0,
            expanded_flags: crate::flags::Flags::default(),
            expansion_revision: 0,
            data_version: 0,
            next_birth: 0,
            live: 0,
            instance: fresh_arena_id(),
        }
    }
}

impl<T: Clone> Clone for TreeArena<T> {
    /// Копия получает **новый** идентификатор экземпляра: кэш виджета,
    /// собранный по оригиналу, к копии не применяется.
    fn clone(&self) -> Self {
        Self {
            slots: self.slots.clone(),
            free_head: self.free_head,
            roots: self.roots.clone(),
            version: self.version,
            topology_version: self.topology_version,
            journal: self.journal.clone(),
            journal_base: self.journal_base,
            removal_epoch: self.removal_epoch,
            expanded_flags: self.expanded_flags.clone(),
            expansion_revision: self.expansion_revision,
            data_version: self.data_version,
            next_birth: self.next_birth,
            live: self.live,
            instance: fresh_arena_id(),
        }
    }
}

impl<T> std::fmt::Debug for TreeArena<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeArena")
            .field("len", &self.live)
            .field("roots", &self.roots.len())
            .field("version", &self.version)
            .field("instance", &self.instance)
            .finish_non_exhaustive()
    }
}

impl<T> TreeArena<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Число живых узлов (без слотов в free-list). O(1).
    #[must_use]
    pub fn len(&self) -> usize {
        self.live
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Текущий номер версии — растёт при любом структурном изменении.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Версия топологии; раскрытие узла её не меняет.
    #[must_use]
    pub fn topology_version(&self) -> u64 {
        self.topology_version
    }

    /// Неизменяемая копия для worker; O(узлов + связей + Clone данных).
    /// Создавать один раз на смену topology/data, затем повторно использовать Arc.
    /// Interior mutability данных требует собственной неизменяемости и invalidate_data.
    pub fn prepared_snapshot(&self) -> crate::PreparedTree<T>
    where
        T: Clone,
    {
        let mut copy = self.clone();
        copy.instance = self.instance;
        crate::PreparedTree::from_arena(copy)
    }

    /// Уникальный идентификатор экземпляра арены (новый у каждой
    /// созданной и у каждой клонированной). Вместе с [`Self::version`]
    /// однозначно задаёт структуру для кэшей.
    #[must_use]
    pub fn instance_id(&self) -> u64 {
        self.instance
    }

    /// Версия семантики данных (фильтр/сортировка).
    #[must_use]
    pub fn data_version(&self) -> u64 {
        self.data_version
    }

    /// Сообщить об изменении данных через interior mutability.
    pub fn invalidate_data(&mut self) {
        self.data_version = self
            .data_version
            .checked_add(1)
            .expect("исчерпана версия данных дерева");
    }

    /// Изменить данные живого узла, инвалидировав представление до callback.
    pub fn update_data<R>(&mut self, id: NodeId, update: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.get_mut(id).map(|node| update(node.data_mut()))
    }

    /// Корневые узлы (в порядке добавления).
    #[must_use]
    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    /// Данные узла (или `None`, если id устарел).
    #[must_use]
    pub fn get(&self, id: NodeId) -> Option<&Node<T>> {
        match self.slots.get(id.index as usize) {
            Some(Slot::Occupied { generation, node }) if *generation == id.generation => Some(node),
            _ => None,
        }
    }

    /// Мутабельный доступ к данным узла.
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node<T>> {
        if !self.contains(id) {
            return None;
        }
        self.invalidate_data();
        self.raw_get_mut(id)
    }

    // Структурные операции сами изменяют version; не инвалидируем данные дважды.
    fn raw_get_mut(&mut self, id: NodeId) -> Option<&mut Node<T>> {
        match self.slots.get_mut(id.index as usize) {
            Some(Slot::Occupied { generation, node }) if *generation == id.generation => Some(node),
            _ => None,
        }
    }

    /// Устойчивая позиция узла: индексы «корень, ребёнок, ребёнок, …» от
    /// корней арены до узла (`[2, 0, 5]` — третий корень, его первый
    /// ребёнок, у него шестой). В отличие от [`NodeId::slot`] не
    /// переиспользуется после удаления узла; меняется при вставке/удалении
    /// братьев и перестановке (`sort_children`, `move_node`), поэтому
    /// годится для снимка структуры, а не для долгого хранения. `None` —
    /// id устарел. O(глубина × число братьев): для единичного поиска. Позиции
    /// всех узлов обхода (экспорт) берите из
    /// [`crate::TreeState::filtered_preorder_items`] — O(1) на узел.
    #[must_use]
    pub fn path(&self, id: NodeId) -> Option<Vec<usize>> {
        let mut cur = id;
        let mut out = Vec::new();
        loop {
            let node = self.get(cur)?;
            let (siblings, parent) = match node.parent() {
                Some(p) => (self.get(p)?.children(), Some(p)),
                None => (self.roots(), None),
            };
            out.push(siblings.iter().position(|&c| c == cur)?);
            match parent {
                Some(p) => cur = p,
                None => break,
            }
        }
        out.reverse();
        Some(out)
    }

    /// Обратное к [`Self::path`]: узел по позиции «корень/ребёнок/…».
    /// `None` — пустой путь или индекс вне диапазона.
    #[must_use]
    pub fn node_at_path(&self, path: &[usize]) -> Option<NodeId> {
        let (&first, rest) = path.split_first()?;
        let mut id = *self.roots().get(first)?;
        for &i in rest {
            id = *self.get(id)?.children().get(i)?;
        }
        Some(id)
    }

    /// Жив ли узел.
    #[must_use]
    pub fn contains(&self, id: NodeId) -> bool {
        self.get(id).is_some()
    }

    /// Добавить корневой узел.
    pub fn add_root(&mut self, data: T) -> NodeId {
        self.check_structure_revision();
        let id = self.alloc(Node::new(data, None));
        self.roots.push(id);
        self.bump_logged(Change::AppendRoot);
        id
    }

    /// Добавить ребёнка к существующему узлу.
    ///
    /// Возвращает `None`, если `parent` мёртв (был удалён или его слот
    /// пересоздан — поколение не совпадает). В этом случае ни узел не
    /// создаётся, ни `version` не бампится. Игнорирование `None` — тихая
    /// ошибка «узел пропал», отсюда `#[must_use]`.
    #[must_use = "None — parent мёртв; узел не добавлен"]
    pub fn add_child(&mut self, parent: NodeId, data: T) -> Option<NodeId> {
        let at = self.get(parent)?.children.len();
        self.insert_at(Some(parent), at, data)
    }

    /// Вставить узел на позицию `index` среди детей `parent` (`None` —
    /// среди корней). `index` больше числа детей — в конец.
    ///
    /// `None` — `parent` мёртв; ничего не создано.
    #[must_use = "None — parent мёртв; узел не добавлен"]
    pub fn insert_at(&mut self, parent: Option<NodeId>, index: usize, data: T) -> Option<NodeId> {
        if let Some(p) = parent {
            self.get(p)?;
        }
        self.check_structure_revision();
        let id = self.alloc(Node::new(data, parent));
        let list = match parent {
            Some(p) => &mut self.raw_get_mut(p)?.children,
            None => &mut self.roots,
        };
        let append = index >= list.len();
        list.insert(index.min(list.len()), id);
        match (append, parent) {
            (true, Some(p)) => self.bump_logged(Change::AppendChild(p, id)),
            (true, None) => self.bump_logged(Change::AppendRoot),
            (false, _) => self.bump(),
        }
        Some(id)
    }

    /// Удалить узел и всех потомков.
    ///
    /// Отвязка от родителя — поиск с конца: снятие последних детей (самый
    /// частый случай) — O(1). Для массового удаления детей одного родителя
    /// берите [`Self::remove_many`] — один проход по родителю вместо
    /// O(k²).
    #[must_use = "false — id уже мёртв; ничего не удалено"]
    pub fn remove(&mut self, id: NodeId) -> bool {
        let Some(node) = self.get(id) else {
            return false;
        };
        self.check_structure_revision();
        // Сначала — отвязать от родителя, ПОКА узел жив.
        let list = match node.parent {
            Some(p) => self.raw_get_mut(p).map(|n| &mut n.children),
            None => Some(&mut self.roots),
        };
        if let Some(list) = list
            && let Some(pos) = list.iter().rposition(|&c| c == id)
        {
            list.remove(pos);
        }
        self.free_subtree(id);
        self.bump();
        true
    }

    /// Удалить пачку узлов (с потомками). Каждый затронутый список детей
    /// чистится **одним** проходом: O(удалённых + детей затронутых
    /// родителей), а не O(k²), как k вызовов [`Self::remove`] подряд.
    /// Мёртвые и повторные id пропускаются. Возвращает число удалённых
    /// корней пачки (без учёта потомков).
    pub fn remove_many<I: IntoIterator<Item = NodeId>>(&mut self, ids: I) -> usize {
        let mut parents: Vec<Option<NodeId>> = Vec::new();
        let mut removed = 0usize;
        for id in ids {
            let Some(node) = self.get(id) else {
                continue; // мёртв или уже снесён как потомок
            };
            if removed == 0 {
                self.check_structure_revision();
            }
            parents.push(node.parent);
            self.free_subtree(id);
            removed += 1;
        }
        if removed == 0 {
            return 0;
        }
        parents.sort_unstable();
        parents.dedup();
        for p in parents {
            let mut list = match p {
                Some(pid) => match self.raw_get_mut(pid) {
                    Some(n) => std::mem::take(&mut n.children),
                    None => continue, // родитель сам удалён в этой пачке
                },
                None => std::mem::take(&mut self.roots),
            };
            list.retain(|&c| self.get(c).is_some());
            match p {
                Some(pid) => {
                    if let Some(n) = self.raw_get_mut(pid) {
                        n.children = list;
                    }
                }
                None => self.roots = list,
            }
        }
        self.bump();
        removed
    }

    /// Удалить все узлы. Слоты остаются в арене свободными с прежними
    /// поколениями — старые `NodeId` не оживут на новых узлах. O(слотов).
    pub fn clear(&mut self) {
        self.check_structure_revision();
        for i in 0..self.slots.len() {
            if let Slot::Occupied { generation, .. } = self.slots[i] {
                self.free_slot(NodeId {
                    index: i as u32,
                    generation,
                });
            }
        }
        self.roots.clear();
        self.bump();
    }

    /// Перенести узел (с поддеревом) в конец детей `new_parent` (`None` —
    /// в корни).
    ///
    /// `false` — узел или новый родитель мёртв, либо перенос создал бы
    /// цикл (`new_parent` — сам узел или его потомок); ничего не меняется.
    #[must_use = "false — перенос отклонён; структура не изменилась"]
    pub fn reparent(&mut self, id: NodeId, new_parent: Option<NodeId>) -> bool {
        self.reparent_at(id, new_parent, usize::MAX)
    }

    /// Перенести узел (с поддеревом) на позицию `index` среди детей
    /// `new_parent` (`None` — среди корней); `index` считается **после**
    /// снятия узла со старого места, больше числа детей — в конец.
    ///
    /// `false` — как у [`Self::reparent`]: мёртвый узел/родитель или цикл.
    #[must_use = "false — перенос отклонён; структура не изменилась"]
    pub fn reparent_at(&mut self, id: NodeId, new_parent: Option<NodeId>, index: usize) -> bool {
        if !self.can_move_under(id, new_parent) {
            return false;
        }
        self.check_structure_revision();
        self.stamp_promoted_root(id, new_parent);
        self.detach(id);
        self.attach(id, new_parent, index);
        true
    }

    /// Перенести узел (с поддеревом) относительно `target` — ровно то, что
    /// просит сброс перетаскивания (`TreeEvents::dropped_on` +
    /// `drop_position`): `Before`/`After` — соседом перед/после `target`,
    /// `Into` — последним ребёнком `target`.
    ///
    /// `false` — узел или цель мертвы, `id == target`, либо перенос создал
    /// бы цикл (цель — в поддереве узла); ничего не меняется.
    #[must_use = "false — перенос отклонён; структура не изменилась"]
    pub fn move_node(&mut self, id: NodeId, target: NodeId, pos: DropPosition) -> bool {
        if id == target {
            return false;
        }
        let Some(parent) = self.get(target).map(|n| n.parent) else {
            return false;
        };
        let parent = match pos {
            DropPosition::Into => Some(target),
            DropPosition::Before | DropPosition::After => parent,
        };
        if !self.can_move_under(id, parent) {
            return false;
        }
        self.check_structure_revision();
        self.stamp_promoted_root(id, parent);
        self.detach(id);
        let index = match pos {
            DropPosition::Into => usize::MAX,
            DropPosition::Before | DropPosition::After => {
                let list = match parent {
                    Some(p) => self.get(p).map_or(&[][..], |n| &n.children),
                    None => &self.roots,
                };
                let at = list.iter().position(|&c| c == target).unwrap_or(list.len());
                at + usize::from(pos == DropPosition::After)
            }
        };
        self.attach(id, parent, index);
        true
    }

    /// Можно ли повесить живой `id` под `new_parent`: родитель жив и не
    /// лежит в поддереве `id` (подъём от родителя к корню не встречает
    /// `id`).
    fn can_move_under(&self, id: NodeId, new_parent: Option<NodeId>) -> bool {
        if !self.contains(id) {
            return false;
        }
        let mut cur = new_parent;
        while let Some(c) = cur {
            if c == id {
                return false;
            }
            let Some(n) = self.get(c) else {
                return false; // мёртвый новый родитель
            };
            cur = n.parent;
        }
        true
    }

    /// Снять живой `id` со списка детей его родителя (или корней).
    fn detach(&mut self, id: NodeId) {
        let Some(old_parent) = self.get(id).map(|n| n.parent) else {
            return;
        };
        let old_list = match old_parent {
            Some(p) => self.raw_get_mut(p).map(|n| &mut n.children),
            None => Some(&mut self.roots),
        };
        if let Some(list) = old_list
            && let Some(pos) = list.iter().rposition(|&c| c == id)
        {
            list.remove(pos);
        }
    }

    /// Вставить снятый `id` на позицию `index` среди детей `parent` (или
    /// корней) и сменить ему родителя; бамп версии.
    fn attach(&mut self, id: NodeId, parent: Option<NodeId>, index: usize) {
        let list = match parent {
            Some(np) => self.raw_get_mut(np).map(|n| &mut n.children),
            None => Some(&mut self.roots),
        };
        if let Some(list) = list {
            list.insert(index.min(list.len()), id);
        }
        if let Some(n) = self.raw_get_mut(id) {
            n.parent = parent;
        }
        self.bump();
    }

    /// Устойчиво отсортировать детей `parent` (`None` — корни) по данным
    /// узлов. Меняет **структуру** (порядок хранения), а не вид —
    /// для сортировки на экране по колонке см. [`crate::TreeState::set_sort`].
    ///
    /// `false` — `parent` мёртв.
    pub fn sort_children(
        &mut self,
        parent: Option<NodeId>,
        mut cmp: impl FnMut(&T, &T) -> Ordering,
    ) -> bool {
        let mut list = match parent {
            Some(p) => match self.get(p) {
                Some(n) => n.children.clone(),
                None => return false,
            },
            None => self.roots.clone(),
        };
        self.check_structure_revision();
        // Публикация только после успешного comparator: unwind сохраняет
        // достижимость, порядок и версию исходной арены.
        list.sort_by(|&a, &b| match (self.get(a), self.get(b)) {
            (Some(x), Some(y)) => cmp(&x.data, &y.data),
            _ => Ordering::Equal,
        });
        match parent {
            Some(p) => {
                if let Some(n) = self.raw_get_mut(p) {
                    n.children = list;
                }
            }
            None => self.roots = list,
        }
        self.bump();
        true
    }

    /// Переключить развёрнутость узла. Возвращает новое значение.
    #[must_use = "None — id мёртв; ничего не переключено"]
    pub fn toggle_expand(&mut self, id: NodeId) -> Option<bool> {
        self.get(id)?;
        self.check_structure_revision();
        let n = self.raw_get_mut(id).expect("живой узел");
        n.expanded = !n.expanded;
        let v = n.expanded;
        if v {
            self.expanded_flags.insert(id);
        } else {
            self.expanded_flags.remove(&id);
        }
        self.bump_expansion(id);
        Some(v)
    }

    /// Программно задать флаг развёрнутости.
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn set_expanded(&mut self, id: NodeId, expanded: bool) -> bool {
        let Some(n) = self.get(id) else {
            return false;
        };
        if n.expanded != expanded {
            self.check_structure_revision();
            self.raw_get_mut(id).expect("живой узел").expanded = expanded;
            if expanded {
                self.expanded_flags.insert(id);
            } else {
                self.expanded_flags.remove(&id);
            }
            self.bump_expansion(id);
        }
        true
    }

    /// Пометить узел раскрываемым, не создавая детей, — для ленивых
    /// деревьев (children приедут в обработчике `expanded`).
    ///
    /// Треугольник рисуется при `expandable || !children.is_empty()`.
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn set_expandable(&mut self, id: NodeId, expandable: bool) -> bool {
        let Some(n) = self.get(id) else {
            return false;
        };
        if n.expandable != expandable {
            self.check_structure_revision();
            self.raw_get_mut(id).expect("живой узел").expandable = expandable;
            self.bump_logged(Change::Expansion(id));
        }
        true
    }

    /// Предки узла от родителя к корню; сам узел не входит. Пусто — корень
    /// или id устарел. O(глубина).
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.get(id).and_then(Node::parent), |&p| {
            self.get(p).and_then(Node::parent)
        })
    }

    /// Глубина узла: корень — 0. `None` — id устарел. O(глубина).
    #[must_use]
    pub fn depth(&self, id: NodeId) -> Option<usize> {
        self.get(id)?;
        Some(self.ancestors(id).count())
    }

    /// Потомки узла в прямом порядке (как в полностью раскрытом виде), без
    /// самого узла; раскрытие не учитывается. Без рекурсии — глубина дерева
    /// не ограничена стеком. Пусто — лист или id устарел.
    #[must_use]
    pub fn descendants(&self, id: NodeId) -> Descendants<'_, T> {
        Descendants {
            arena: self,
            stack: self
                .get(id)
                .map(|n| vec![n.children.iter()])
                .unwrap_or_default(),
        }
    }

    /// Все узлы в прямом порядке от корней (структурный порядок, раскрытие
    /// не учитывается). Для порядка на экране с фильтром и сортировкой —
    /// [`crate::TreeState::filtered_preorder`].
    #[must_use]
    pub fn preorder(&self) -> Descendants<'_, T> {
        Descendants {
            arena: self,
            stack: vec![self.roots.iter()],
        }
    }

    /// Раскрыть всех предков узла, чтобы он попал в развёрнутый вид; сам
    /// узел не трогается. `false` — id устарел. Прокрутка к узлу вместе с
    /// раскрытием — [`crate::TreeState::reveal_node`].
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn expand_ancestors(&mut self, id: NodeId) -> bool {
        if !self.contains(id) {
            return false;
        }
        let ids: Vec<NodeId> = self.ancestors(id).collect();
        self.set_expanded_many(ids, true);
        true
    }

    /// Раскрыть или свернуть узел вместе со всем поддеревом. Раскрываются
    /// только узлы с детьми: ленивый узел ([`Self::set_expandable`]) без
    /// детей остаётся свёрнутым — подгрузку запускает раскрытие
    /// пользователем (`TreeEvents::load_requested`). `false` — id устарел.
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn set_subtree_expanded(&mut self, id: NodeId, expanded: bool) -> bool {
        if !self.contains(id) {
            return false;
        }
        let ids: Vec<NodeId> = std::iter::once(id).chain(self.descendants(id)).collect();
        self.set_expanded_many(ids, expanded);
        true
    }

    /// Раскрыть все узлы с детьми (ленивые без детей — нет, как у
    /// [`Self::set_subtree_expanded`]). Крупная правка — одна версия и одна
    /// пересборка вида (до 64 узлов — инкрементально, по записи журнала).
    /// Возвращает число изменённых узлов.
    pub fn expand_all(&mut self) -> usize {
        let ids: Vec<NodeId> = self.preorder().collect();
        self.set_expanded_many(ids, true)
    }

    /// Свернуть все узлы. Возвращает число изменённых узлов.
    pub fn collapse_all(&mut self) -> usize {
        let ids: Vec<NodeId> = self.preorder().collect();
        self.set_expanded_many(ids, false)
    }

    /// Массовая смена раскрытия. Раскрываются только узлы с детьми; мёртвые
    /// id пропускаются. Немного правок (`reveal_node`, путь к узлу) идут в
    /// журнал по узлу — плоский вид правится инкрементально; крупная — одна
    /// правка версии со сбросом журнала (вид пересобирается один раз).
    pub(crate) fn set_expanded_many(&mut self, mut ids: Vec<NodeId>, expanded: bool) -> usize {
        /// Предел инкрементального пути: дальше одна полная пересборка дешевле.
        const JOURNALED: usize = 64;
        ids.retain(|&id| {
            self.get(id)
                .is_some_and(|n| n.expanded != expanded && !(expanded && n.children.is_empty()))
        });
        if ids.len() <= JOURNALED {
            for &id in &ids {
                let _ = self.set_expanded(id, expanded);
            }
            return ids.len();
        }
        self.check_structure_revision();
        let mut changed = 0;
        for id in ids {
            let Some(n) = self.raw_get_mut(id) else {
                continue;
            };
            if n.expanded == expanded {
                continue;
            }
            n.expanded = expanded;
            if expanded {
                self.expanded_flags.insert(id);
            } else {
                self.expanded_flags.remove(&id);
            }
            changed += 1;
        }
        if changed > 0 {
            self.version = self
                .version
                .checked_add(1)
                .expect("исчерпана структурная версия дерева");
            self.expansion_revision = self
                .expansion_revision
                .checked_add(1)
                .expect("исчерпана версия раскрытия дерева");
            self.reset_journal();
        }
        changed
    }

    /// Число слотов (живых и свободных) — длина маски узлов
    /// ([`crate::TreeState::set_node_mask`]), индекс в ней — [`NodeId::slot`].
    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Маска узлов для [`crate::TreeState::set_node_mask`]: `pred` зовётся
    /// для каждого живого узла, свободные слоты — `false`. O(слотов), одна
    /// аллокация. Слоты переиспользуются после удаления узлов, поэтому маску
    /// пересобирают вместе со структурой арены ([`Self::version`]).
    pub fn mask_where(&self, mut pred: impl FnMut(NodeId, &T) -> bool) -> Arc<[bool]> {
        self.slots
            .iter()
            .enumerate()
            .map(|(i, s)| match s {
                Slot::Occupied { generation, node } => pred(
                    NodeId {
                        index: i as u32,
                        generation: *generation,
                    },
                    &node.data,
                ),
                Slot::Free { .. } => false,
            })
            .collect()
    }

    // ─── Внутренние ─────────────────────────────────────────────────

    /// Retention передаёт предварительно проверенные целые roots. Данные
    /// отделяются без пользовательского Drop до публикации новой структуры.
    pub(crate) fn detach_retention(&mut self, roots: &[NodeId], removed: &[NodeId]) -> Vec<T> {
        if removed.is_empty() {
            return Vec::new();
        }
        self.check_structure_revision();
        self.removal_epoch = self.removal_epoch.wrapping_add(1);
        let mut retired = Vec::with_capacity(removed.len());
        let roots: std::collections::HashSet<_, foldhash::fast::RandomState> =
            roots.iter().copied().collect();
        // Обычно уходят самые старые корни — начало списка: без поиска в наборе
        // для каждого оставшегося.
        let n = roots.len();
        if self
            .roots
            .iter()
            .take_while(|&id| roots.contains(id))
            .count()
            == n
        {
            self.roots.drain(..n);
        } else {
            self.roots.retain(|id| !roots.contains(id));
        }
        for &id in removed {
            let slot = &mut self.slots[id.index as usize];
            let generation = match slot {
                Slot::Occupied { generation, .. } => *generation,
                Slot::Free { .. } => unreachable!("validated retention subtree"),
            };
            let reusable = generation != NonZeroU32::MAX;
            let old = std::mem::replace(
                slot,
                Slot::Free {
                    generation,
                    next_free: if reusable { self.free_head } else { None },
                },
            );
            if let Slot::Occupied { node, .. } = old {
                retired.push(node.data);
            }
            if reusable {
                self.free_head = Some(id.index);
            }
            self.live -= 1;
        }
        self.bump_logged(Change::RetireRoots);
        retired
    }

    pub(crate) fn birth_room(&self, incoming: usize) -> bool {
        u64::try_from(incoming)
            .ok()
            .and_then(|n| self.next_birth.checked_add(n))
            .is_some()
    }

    // Новое появление ребёнка среди roots — новое FIFO admission. Перестановка
    // уже существующих roots и сортировка не меняют их возраст.
    fn stamp_promoted_root(&mut self, id: NodeId, parent: Option<NodeId>) {
        if parent.is_none() && self.get(id).is_some_and(|node| node.parent.is_some()) {
            let birth = self
                .next_birth
                .checked_add(1)
                .expect("исчерпана последовательность узлов");
            self.next_birth = birth;
            self.raw_get_mut(id).expect("validated move").birth = birth;
        }
    }

    pub(crate) fn revision_room(&self, required: usize) -> bool {
        u64::try_from(required)
            .ok()
            .and_then(|n| self.version.checked_add(n))
            .is_some()
    }
    fn check_structure_revision(&self) {
        assert!(self.revision_room(1), "исчерпана структурная версия дерева");
    }
    fn bump_expansion(&mut self, id: NodeId) {
        self.version = self
            .version
            .checked_add(1)
            .expect("исчерпана структурная версия дерева");
        self.expansion_revision = self
            .expansion_revision
            .checked_add(1)
            .expect("исчерпана версия раскрытия дерева");
        self.log(Change::Expansion(id));
    }
    /// Структурная правка вне словаря [`Change`]: журнал сбрасывается.
    fn bump(&mut self) {
        self.bump_topology();
        self.reset_journal();
    }
    fn bump_logged(&mut self, change: Change) {
        self.bump_topology();
        self.log(change);
    }
    fn bump_topology(&mut self) {
        self.topology_version = self
            .topology_version
            .checked_add(1)
            .expect("исчерпана версия топологии дерева");
        self.version = self
            .version
            .checked_add(1)
            .expect("исчерпана структурная версия дерева");
    }
    fn reset_journal(&mut self) {
        self.journal.clear();
        self.journal_base = self.version;
    }
    /// Записать переход к текущей `version` (она уже увеличена на 1).
    fn log(&mut self, change: Change) {
        let aligned =
            self.journal_base.checked_add(self.journal.len() as u64) == self.version.checked_sub(1);
        if aligned {
            // Полный журнал забывает старую половину, а не всё: вид, который
            // читает его каждый кадр, не пересобирается раз в JOURNAL_CAP правок.
            if self.journal.len() >= JOURNAL_CAP {
                self.journal.drain(..JOURNAL_CAP / 2);
                self.journal_base += (JOURNAL_CAP / 2) as u64;
            }
            self.journal.push(change);
        } else {
            self.reset_journal();
        }
    }

    /// Правки с версии `version` до текущей, если журнал их помнит целиком
    /// и все они из словаря [`Change`]; иначе `None` — вид пересобирают.
    pub(crate) fn changes_since(&self, version: u64) -> Option<&[Change]> {
        let aligned =
            self.journal_base.checked_add(self.journal.len() as u64) == Some(self.version);
        if !aligned || version < self.journal_base || version > self.version {
            return None;
        }
        self.journal
            .get(usize::try_from(version - self.journal_base).ok()?..)
    }

    /// Эпоха освобождений слотов (см. поле).
    pub(crate) fn removal_epoch(&self) -> u64 {
        self.removal_epoch
    }

    /// Метка рождения последнего узла: узлы с большей `birth` созданы позже.
    pub(crate) fn birth_mark(&self) -> u64 {
        self.next_birth
    }

    fn alloc(&mut self, mut node: Node<T>) -> NodeId {
        self.next_birth = self
            .next_birth
            .checked_add(1)
            .expect("исчерпана последовательность узлов");
        node.birth = self.next_birth;
        self.live += 1;
        if let Some(idx) = self.free_head
            && let Some(Slot::Free {
                generation,
                next_free,
            }) = self.slots.get(idx as usize)
        {
            // Переиспользуем свободный слот, поднимая generation. В
            // free-list нет слотов с `u32::MAX` (они выведены из оборота),
            // поэтому `checked_add` здесь не переполняется.
            let next_free = *next_free;
            let generation = generation.checked_add(1).unwrap_or(NonZeroU32::MAX);
            self.slots[idx as usize] = Slot::Occupied { generation, node };
            self.free_head = next_free;
            return NodeId {
                index: idx,
                generation,
            };
        }
        let idx = self.slots.len() as u32;
        let generation = NonZeroU32::MIN;
        self.slots.push(Slot::Occupied { generation, node });
        NodeId {
            index: idx,
            generation,
        }
    }

    /// Освободить узел и всё поддерево (итеративно — без рекурсии).
    fn free_subtree(&mut self, id: NodeId) {
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(n) = self.get(cur) {
                stack.extend(n.children.iter().copied());
            }
            self.free_slot(cur);
        }
    }

    fn free_slot(&mut self, id: NodeId) {
        let Some(slot) = self.slots.get_mut(id.index as usize) else {
            return;
        };
        let generation = match slot {
            Slot::Occupied { generation, .. } if *generation == id.generation => *generation,
            _ => return,
        };
        self.removal_epoch = self.removal_epoch.wrapping_add(1);
        // Слот на последнем поколении выводится из оборота: следующее
        // занятие переполнило бы счётчик и вернуло к жизни старые id.
        let retire = generation == NonZeroU32::MAX;
        *slot = Slot::Free {
            generation,
            next_free: if retire { None } else { self.free_head },
        };
        if !retire {
            self.free_head = Some(id.index);
        }
        self.live -= 1;
    }

    /// Тестовый крючок: выставить поколение живого узла (имитация 2³²
    /// циклов удаления/вставки на одном слоте).
    #[cfg(test)]
    fn force_generation(&mut self, id: NodeId, generation: NonZeroU32) -> NodeId {
        assert!(
            self.get(id)
                .is_some_and(|n| n.parent.is_none() && n.children.is_empty()),
            "крючок — только для живого корня без детей"
        );
        if let Some(Slot::Occupied { generation: g, .. }) = self.slots.get_mut(id.index as usize) {
            *g = generation;
        }
        let new_id = NodeId {
            index: id.index,
            generation,
        };
        for r in &mut self.roots {
            if *r == id {
                *r = new_id;
            }
        }
        new_id
    }
}

#[cfg(test)]
mod retention_sequence_tests {
    #[test]
    fn local_arena_identity_counter_never_wraps_or_duplicates() {
        let counter = std::sync::atomic::AtomicU64::new(u64::MAX - 1);
        assert_eq!(super::allocate_arena_id(&counter), Some(u64::MAX - 1));
        assert_eq!(super::allocate_arena_id(&counter), None);
        assert_eq!(super::allocate_arena_id(&counter), None);
        assert_eq!(counter.load(std::sync::atomic::Ordering::Relaxed), u64::MAX);
    }

    #[test]
    fn structural_exhaustion_is_checked_before_every_mutation() {
        type Operation = fn(&mut super::TreeArena<u32>, super::NodeId, super::NodeId);
        let operations: &[Operation] = &[
            |a, _, _| {
                a.add_root(3);
            },
            |a, x, _| {
                let _ = a.add_child(x, 3);
            },
            |a, x, _| {
                let _ = a.remove(x);
            },
            |a, x, _| {
                a.remove_many([x]);
            },
            |a, _, _| {
                a.clear();
            },
            |a, _, y| {
                let _ = a.reparent(y, None);
            },
            |a, x, y| {
                let _ = a.move_node(y, x, egui_vtable::DropPosition::After);
            },
            |a, _, _| {
                a.sort_children(None, Ord::cmp);
            },
            |a, x, _| {
                let _ = a.toggle_expand(x);
            },
            |a, x, _| {
                let _ = a.set_expanded(x, true);
            },
            |a, x, _| {
                let _ = a.set_expandable(x, true);
            },
        ];
        for operation in operations {
            let mut arena = super::TreeArena::new();
            let root = arena.add_root(1);
            let child = arena.add_child(root, 2).unwrap();
            arena.version = u64::MAX;
            let birth = arena.next_birth;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                operation(&mut arena, root, child)
            }));
            assert!(result.is_err());
            assert_eq!(arena.version(), u64::MAX);
            assert_eq!(arena.next_birth, birth);
            assert_eq!(arena.len(), 2);
            assert_eq!(arena.roots(), [root]);
            assert_eq!(arena.get(root).unwrap().children(), [child]);
            assert!(!arena.get(root).unwrap().expanded());
            assert!(!arena.get(child).unwrap().expandable());
        }
    }

    #[test]
    fn batch_revision_preflight_retains_incoming_and_existing_roots() {
        let mut arena = super::TreeArena::new();
        let root = arena.add_root(1u32);
        arena.version = u64::MAX - 1;
        let error = crate::TreeRetention::with_capacity(1)
            .admit_root(&mut arena, crate::TreeSubtree::new(2), &[])
            .unwrap_err();
        assert_eq!(error.reason, crate::TreeRetentionError::RevisionExhausted);
        assert_eq!(error.incoming.len(), 1);
        assert_eq!(arena.roots(), [root]);
        assert_eq!(arena.version(), u64::MAX - 1);
        arena.version = u64::MAX;
        assert_eq!(
            crate::TreeRetention::with_capacity(0)
                .enforce_capacity(&mut arena, &[])
                .unwrap_err(),
            crate::TreeRetentionError::RevisionExhausted
        );
        assert!(arena.contains(root));
    }

    #[test]
    fn admission_exhaustion_refuses_before_victims_or_source_change() {
        let mut arena = super::TreeArena::new();
        let root = arena.add_root(1u32);
        arena.next_birth = u64::MAX;
        let version = arena.version();
        let error = crate::TreeRetention::with_capacity(1)
            .admit_root(&mut arena, crate::TreeSubtree::new(2u32), &[])
            .unwrap_err();
        assert_eq!(error.reason, crate::TreeRetentionError::SequenceExhausted);
        assert_eq!(error.incoming.len(), 1);
        assert_eq!(arena.roots(), [root]);
        assert_eq!(arena.version(), version);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct S(String);
    impl TreeNode for S {
        fn cell(&self, _c: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.0);
        }
    }

    fn s(v: &str) -> S {
        S(v.to_owned())
    }

    fn names(a: &TreeArena<S>, ids: &[NodeId]) -> Vec<String> {
        ids.iter()
            .map(|&i| a.get(i).unwrap().data.0.clone())
            .collect()
    }

    #[test]
    fn generation_prevents_stale_ids() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("root"));
        assert!(a.get(r).is_some());
        let _ = a.remove(r);
        assert!(a.get(r).is_none(), "старый id не находит узел");
        // Новый узел получает тот же index, но другой generation.
        let r2 = a.add_root(s("root2"));
        assert_eq!(r2.index, r.index);
        assert_ne!(r2.generation, r.generation);
        assert!(a.get(r).is_none(), "старый id по-прежнему промахивается");
        assert!(a.get(r2).is_some());
    }

    #[test]
    fn slot_at_max_generation_is_retired_not_wrapped() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        let near = NonZeroU32::new(u32::MAX - 1).unwrap();
        let r = a.force_generation(r, near);
        // MAX-1 → удаление → повторное занятие даёт MAX.
        assert!(a.remove(r));
        let r_max = a.add_root(s("max"));
        assert_eq!(r_max.index, r.index);
        assert_eq!(r_max.generation, NonZeroU32::MAX);
        // MAX → удаление → слот выведен: новый узел — в другом слоте, а
        // поколение 1 на старом слоте не появится (ABA с id поколения 1).
        assert!(a.remove(r_max));
        let fresh = a.add_root(s("fresh"));
        assert_ne!(fresh.index, r.index, "слот на u32::MAX не переиспользуется");
        let ghost = NodeId {
            index: r.index,
            generation: NonZeroU32::MIN,
        };
        assert!(a.get(ghost).is_none());
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn children_and_removal() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        let c1 = a.add_child(r, s("c1")).unwrap();
        let _c11 = a.add_child(c1, s("c11")).unwrap();
        let c2 = a.add_child(r, s("c2")).unwrap();
        assert_eq!(a.get(r).unwrap().children.len(), 2);
        assert_eq!(a.len(), 4);
        assert!(a.remove(c1));
        assert_eq!(a.get(r).unwrap().children, vec![c2]);
        assert_eq!(a.len(), 2, "c1 и c11 ушли, счётчик O(1) точен");
    }

    #[test]
    fn remove_many_cleans_each_parent_once() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        let kids: Vec<NodeId> = (0..1000)
            .map(|i| a.add_child(r, s(&format!("k{i}"))).unwrap())
            .collect();
        let _grand = a.add_child(kids[1], s("g")).unwrap();
        let other = a.add_root(s("other"));
        // Удаляем чётных детей + корень `other` + повтор + мёртвый id.
        let mut batch: Vec<NodeId> = kids.iter().copied().step_by(2).collect();
        batch.push(other);
        batch.push(kids[0]);
        let removed = a.remove_many(batch);
        assert_eq!(removed, 501);
        assert_eq!(a.get(r).unwrap().children.len(), 500);
        assert_eq!(a.roots(), &[r]);
        assert_eq!(a.len(), 1 + 500 + 1);
        assert_eq!(a.remove_many([other]), 0, "мёртвый — пропуск");
    }

    #[test]
    fn insert_at_positions_and_clamps() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        let b = a.add_child(r, s("b")).unwrap();
        let _ = b;
        let _ = a.insert_at(Some(r), 0, s("a")).unwrap();
        let _ = a.insert_at(Some(r), 99, s("z")).unwrap();
        let _ = a.insert_at(None, 0, s("root0")).unwrap();
        assert_eq!(names(&a, a.get(r).unwrap().children()), ["a", "b", "z"]);
        assert_eq!(names(&a, a.roots()), ["root0", "r"]);
        let dead = a.add_root(s("dead"));
        assert!(a.remove(dead));
        assert!(a.insert_at(Some(dead), 0, s("x")).is_none());
    }

    #[test]
    fn reparent_moves_subtree_and_rejects_cycles() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r1 = a.add_root(s("r1"));
        let r2 = a.add_root(s("r2"));
        let c = a.add_child(r1, s("c")).unwrap();
        let g = a.add_child(c, s("g")).unwrap();
        assert!(!a.reparent(c, Some(g)), "в собственного потомка — цикл");
        assert!(!a.reparent(c, Some(c)), "в себя — цикл");
        let v = a.version();
        assert!(a.reparent(c, Some(r2)));
        assert!(a.version() > v);
        assert!(a.get(r1).unwrap().children().is_empty());
        assert_eq!(a.get(r2).unwrap().children(), &[c]);
        assert_eq!(a.get(c).unwrap().parent(), Some(r2));
        assert_eq!(
            a.get(g).unwrap().parent(),
            Some(c),
            "поддерево едет целиком"
        );
        assert!(a.reparent(c, None));
        assert_eq!(a.roots(), &[r1, r2, c]);
        assert_eq!(a.get(c).unwrap().parent(), None);
    }

    #[test]
    fn reparent_at_and_move_node() {
        use egui_vtable::DropPosition::{After, Before, Into};
        let mut a: TreeArena<S> = TreeArena::new();
        let p = a.add_root(S("p".into()));
        let x = a.add_child(p, S("x".into())).unwrap();
        let y = a.add_child(p, S("y".into())).unwrap();
        let z = a.add_child(p, S("z".into())).unwrap();
        let q = a.add_root(S("q".into()));
        // Индекс — после снятия со старого места.
        assert!(a.reparent_at(z, Some(p), 0));
        assert_eq!(a.get(p).unwrap().children(), &[z, x, y]);
        assert!(a.move_node(z, y, After));
        assert_eq!(a.get(p).unwrap().children(), &[x, y, z]);
        assert!(a.move_node(z, x, Before));
        assert_eq!(a.get(p).unwrap().children(), &[z, x, y]);
        let v = a.version();
        assert!(a.move_node(x, q, Into));
        assert!(a.version() > v);
        assert_eq!(a.get(q).unwrap().children(), &[x]);
        assert_eq!(a.get(x).unwrap().parent(), Some(q));
        // Соседом корня — в корни.
        assert!(a.move_node(y, q, Before));
        assert_eq!(a.roots(), &[p, y, q]);
        assert_eq!(a.get(y).unwrap().parent(), None);
        // Отказы: в себя, в своё поддерево, мёртвые id.
        assert!(!a.move_node(q, q, Into));
        assert!(!a.move_node(q, x, Into), "в своего ребёнка — цикл");
        assert!(!a.move_node(q, x, After), "соседом своего ребёнка — цикл");
        assert!(!a.reparent_at(p, Some(z), 0), "в своего ребёнка — цикл");
        assert!(a.remove(z));
        assert!(!a.move_node(z, q, Into), "мёртвый узел");
        assert!(!a.move_node(q, z, Before), "мёртвая цель");
        assert_eq!(a.roots(), &[p, y, q], "отказы структуру не меняют");
    }

    #[test]
    fn sort_children_is_stable_and_bumps_version() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        for n in ["b2", "a", "b1", "c"] {
            let _ = a.add_child(r, s(n)).unwrap();
        }
        let v = a.version();
        // По первой букве: b2 и b1 равны — порядок сохраняется.
        assert!(a.sort_children(Some(r), |x, y| x.0[..1].cmp(&y.0[..1])));
        assert!(a.version() > v);
        assert_eq!(
            names(&a, a.get(r).unwrap().children()),
            ["a", "b2", "b1", "c"]
        );
    }

    #[test]
    fn clear_keeps_generations() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        let c = a.add_child(r, s("c")).unwrap();
        a.clear();
        assert!(a.is_empty());
        assert!(a.roots().is_empty());
        let n1 = a.add_root(s("n1"));
        let n2 = a.add_root(s("n2"));
        assert!(a.get(r).is_none() && a.get(c).is_none(), "старые id мертвы");
        assert!(a.get(n1).is_some() && a.get(n2).is_some());
    }

    #[test]
    fn clone_gets_fresh_instance_id() {
        let mut a: TreeArena<S> = TreeArena::new();
        let _ = a.add_root(s("r"));
        let b = a.clone();
        assert_ne!(a.instance_id(), b.instance_id());
        assert_eq!(a.version(), b.version());
        assert_ne!(TreeArena::<S>::new().instance_id(), a.instance_id());
    }

    #[test]
    fn version_bumps() {
        let mut a: TreeArena<S> = TreeArena::new();
        let v0 = a.version();
        let r = a.add_root(s("r"));
        assert!(a.version() > v0);
        let v1 = a.version();
        let _ = a.toggle_expand(r);
        assert!(a.version() > v1);
    }

    #[test]
    fn set_expandable_marks_empty_parent() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(s("r"));
        assert!(!a.get(r).unwrap().expandable());
        assert!(a.set_expandable(r, true));
        assert!(a.get(r).unwrap().expandable());
        let _ = a.add_child(r, s("c")).unwrap();
        assert!(a.get(r).unwrap().expandable());
    }
}

#[cfg(test)]
mod mutation_contract_tests {
    use super::*;
    #[test]
    fn mutable_data_revision_is_separate_and_dead_access_is_noop() {
        let mut a = TreeArena::new();
        let n = a.add_root(1);
        let structural = a.version();
        let semantic = a.data_version();
        assert_eq!(
            a.update_data(n, |v| {
                *v = 2;
                *v
            }),
            Some(2)
        );
        assert_eq!(a.get(n).unwrap().data(), &2);
        assert_eq!(a.version(), structural);
        assert!(a.data_version() > semantic);
        assert!(a.remove(n));
        let semantic = a.data_version();
        assert!(a.get_mut(n).is_none());
        assert_eq!(a.data_version(), semantic);
    }
    #[test]
    fn comparator_unwind_preserves_roots_and_children() {
        for children in [false, true] {
            let mut a = TreeArena::new();
            let p = a.add_root(0);
            let x = if children {
                a.add_child(p, 2).unwrap()
            } else {
                a.add_root(2)
            };
            let y = if children {
                a.add_child(p, 1).unwrap()
            } else {
                a.add_root(1)
            };
            let parent = children.then_some(p);
            let before = if children {
                a.get(p).unwrap().children().to_vec()
            } else {
                a.roots().to_vec()
            };
            let version = a.version();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                a.sort_children(parent, |_, _| panic!("comparator"));
            }));
            assert!(result.is_err());
            assert_eq!(a.version(), version);
            assert_eq!(
                if children {
                    a.get(p).unwrap().children()
                } else {
                    a.roots()
                },
                before
            );
            assert!(a.contains(x) && a.contains(y));
            assert_eq!(a.len(), 3);
        }
    }
}
