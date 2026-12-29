//! Публичный API виджета: трейты данных ([`TableRow`], [`TableRowCtx`]), описания
//! колонок, конфиг, тема, подписи AccessKit, события. Базовые сигнатуры
//! (`cell`, `compare`, `matches`) стабильны — потребители (VectRE, E-NxT)
//! на них рассчитывают; новые возможности добавляются методами по умолчанию,
//! поля конфигурации — через `..Default::default()`.

use crate::dnd::{DropHover, DropPosition, DropPositions, RowDragPayload};
use crate::{
    CellEditInterrupted, CellTextLayout, CellTextSpan, CopyLimits, CopyRejection, MeterColors,
    MeterValue,
};
use egui::{Color32, FontId, Pos2, Rect};
use std::sync::Arc;

/// Одна строка в источнике данных.
///
/// Виджет не требует заранее хранить готовый текст ячеек: отображение
/// запрашивается только для строк в видимой области. Consumer может кэшировать
/// ограниченный immutable preview, учитывая его память и актуальность.
/// `out.clear(); write!(out, "…")` — простой способ отдать ячейку без
/// аллокаций на кадр.
pub trait TableRow {
    /// Записать текст ячейки `col` в буфер. Реализация обязана начать с
    /// `out.clear()` перед записью — виджет переиспользует буфер между
    /// вызовами, чтобы не аллоцировать на каждую ячейку.
    fn cell(&self, col: usize, out: &mut String);

    /// Записать отображаемый текст с учётом доступной геометрии. По умолчанию
    /// сохраняет `cell`; переопределение не меняет канонический copy/edit.
    /// Реализация начинает с `out.clear()`, как и [`Self::cell`].
    fn cell_display(&self, col: usize, _layout: &CellTextLayout<'_>, out: &mut String) {
        self.cell(col, out);
    }

    /// Диапазоны именно текста `cell_display`. По умолчанию — `cell_spans`.
    /// При изменении preview необходимо переопределить этот метод, чтобы
    /// UTF-8 byte ranges соответствовали отображаемой строке, а не `cell`.
    fn cell_display_spans(
        &self,
        col: usize,
        _layout: &CellTextLayout<'_>,
        out: &mut Vec<CellTextSpan>,
    ) {
        self.cell_spans(col, out);
    }

    /// Дешёвый opt-in для богатой подсказки. Не строить её содержимое здесь:
    /// `hover_ui` вызывается лишь когда egui фактически показывает tooltip.
    /// `false` сохраняет существующий fallback `hover_text`.
    fn has_hover_ui(&self, _col: usize) -> bool {
        false
    }

    /// Содержимое ленивой подсказки для `has_hover_ui == true`.
    /// Ограничения объёма/времени пользовательского callback задаёт потребитель.
    fn hover_ui(&self, _col: usize, _ui: &mut egui::Ui) {}

    /// Цветовые диапазоны канонического текста `cell`: UTF-8 byte ranges.
    /// Буфер переиспользуется; неверные или пересекающиеся диапазоны игнорируются.
    /// Пустой результат сохраняет обычный цвет ячейки. Copy/edit используют `cell`.
    fn cell_spans(&self, _col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
    }

    /// Стиль строки целиком (фон/цвет/жирность). `None` — тема без правок.
    fn row_style(&self) -> Option<RowStyle> {
        None
    }

    /// Стиль одной ячейки — приоритетнее [`RowStyle`].
    fn cell_style(&self, _col: usize) -> Option<CellStyle> {
        None
    }

    /// Тип содержимого ячейки. По умолчанию — обычный текст, чтобы старые
    /// реализации не ломались. Смотрите [`CellKind`].
    fn cell_kind(&self, _col: usize) -> CellKind {
        CellKind::Text
    }

    /// Доступность интерактивного контрола ячейки; геометрия не меняется.
    /// Отключённый контрол не получает ввод/фокус и рисуется приглушённым.
    fn cell_enabled(&self, _col: usize) -> bool {
        true
    }

    /// Есть ли в колонке ячейки с [`Self::cell_ui`]. `false` избавляет таблицу
    /// от лишнего `Ui` на каждую видимую ячейку колонки. По умолчанию `true`.
    fn has_cell_ui(&self, _col: usize) -> bool {
        true
    }

    /// Пользовательский egui-контрол в видимой ячейке. `true` заменяет штатные
    /// рисование, hit-test, подсказку и редактор ячейки; `false` оставляет их.
    /// При `false` нельзя создавать виджеты или менять состояние UI.
    /// `ui` ограничен полным content-rect с отступами колонки и обрезан по
    /// видимой части ячейки; id привязан к ключу строки и номеру колонки.
    /// Доступность наследует `cell_enabled`. Канонический `cell` остаётся
    /// источником copy/filter. Изменения модели передавайте наружу через
    /// контекст или interior mutability и применяйте после вызова таблицы.
    fn cell_ui(&self, _col: usize, _ui: &mut egui::Ui) -> bool {
        false
    }

    /// Разрешено ли инлайн-редактирование этой ячейки. Работает только для
    /// [`CellKind::Text`] **и** при `TableConfig::text_editable = true`.
    /// Двойной клик или F2 запускает `TextEdit`; Enter коммитит через
    /// [`TableEvents::cell_edit_committed`], Esc отменяет.
    fn cell_editable(&self, _col: usize) -> bool {
        false
    }

    /// Порядок для сортировки по колонке `col`. Виджет никогда не вызывает
    /// этот метод в горячем цикле — только при пересборке индекса на смену
    /// ключа сортировки.
    ///
    /// **Контракт — полный порядок** (как у [`Ord`]): рефлексивность,
    /// антисимметричность, транзитивность. Для `f64` —
    /// `a.total_cmp(&b)` (NaN — в конце), а не
    /// `a.partial_cmp(&b).unwrap()` (паника на NaN). Несогласованный
    /// компаратор может уронить сортировку: `sort_by` в Rust ≥ 1.81 вправе
    /// паниковать при нарушении порядка. Пример — колонка `Ratio` в
    /// `examples/demo.rs`.
    ///
    /// Метод **обязателен**, в отличие от `TreeNode::compare` (там все
    /// равны): таблица сортирует плоский список, и молчаливое «все равны»
    /// выглядело бы как сломанная сортировка.
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering;

    /// Направленное сравнение. По умолчанию — [`Self::compare`] с
    /// разворотом при `asc == false`. Переопределите, если направление
    /// должно менять не всё: «`None` (неизвестное значение) всегда
    /// последними» независимо от порядка.
    fn compare_dir(&self, other: &Self, col: usize, asc: bool) -> std::cmp::Ordering {
        let o = self.compare(other, col);
        crate::hooks::directed(o, asc)
    }

    /// Совпадение с фильтром (регистронезависимо — забота реализации).
    /// Аналогично `compare`, зовётся только при пересборке индекса.
    ///
    /// Метод **обязателен**, в отличие от `TreeNode::matches` (там по
    /// умолчанию `false`): строка без правила фильтра спрятала бы всю
    /// таблицу при любом непустом запросе. Расхождение умышленное и
    /// закреплено тестом `tests/trait_surface.rs` дерева.
    fn matches(&self, needle: &str) -> bool;

    /// Устойчивый ключ строки (id объекта, адрес). Если задан, при смене
    /// `rows_version` виджет переносит выделение и курсор по ключам, а не по
    /// номерам строк — сворачивание группы или внешний фильтр не уводят
    /// выделение на чужую строку. Тот же ключ узнаёт свои перетаскиваемые
    /// строки, если `rows_version` сменился посреди drag (см. README,
    /// «Drag & drop»).
    fn key(&self) -> Option<u64> {
        None
    }

    /// Текст подсказки при наведении на ячейку `col` (виджет покажет
    /// tooltip). `None` — без подсказки.
    fn hover_text(&self, _col: usize) -> Option<String> {
        None
    }

    /// Иконка-текстура ячейки: значок exe, миниатюра, аватар процесса.
    ///
    /// В [`CellKind::Text`] рисуется слева от текста (текст сдвигается),
    /// в [`CellKind::Icon`] — вместо глифа. Текстура квадратная, сторона —
    /// по высоте строки (12…18 px), тонирования нет. Если колонка уже
    /// иконки, она не рисуется, а не вылезает к соседям.
    ///
    /// Загрузку и время жизни текстуры держит потребитель
    /// (`ctx.load_texture(..)` / `TextureHandle::id()`).
    fn cell_texture(&self, _col: usize) -> Option<egui::TextureId> {
        None
    }

    /// Можно ли начать перетаскивание с этой строки (при
    /// [`TableConfig::drag_rows`]). По умолчанию — да. Строка, которую не
    /// тащат, ведёт себя как без drag: нажатие и сдвиг ничего не начинают.
    fn draggable(&self) -> bool {
        true
    }

    /// Принимает ли строка сброс `payload` в позицию `pos` (при
    /// [`TableConfig::accept_drops`]). `false` — строка подсвечивается как
    /// «нельзя», курсор `NoDrop`, `dropped_on` не приходит.
    ///
    /// Здесь же — фильтр источников: `payload.source` — `id` виджета, из
    /// которого тащат (например, «только из дерева проектов»).
    fn accepts_drop(&self, _payload: &RowDragPayload, _pos: DropPosition) -> bool {
        true
    }

    /// Принимает ли таблица сброс `payload` в **пустое место под строками**
    /// (при [`TableConfig::accept_drops`]; строки там нет — решает тип
    /// строки). `true` — подсветка пустой зоны цветом
    /// [`TableTheme::drop_target`], курсор `Grabbing`, `drop_allowed()` и
    /// `dropped` с `dropped_on == None`; `false` — отметка «нельзя»
    /// ([`TableTheme::drop_denied`]), курсор `NoDrop`, ни `drop_allowed()`, ни
    /// `dropped`.
    ///
    /// По умолчанию — `true`: так было до появления метода, и сброс «в
    /// конец списка» у существующих потребителей не ломается.
    fn accepts_drop_empty(_payload: &RowDragPayload) -> bool
    where
        Self: Sized,
    {
        true
    }

    /// Подпись у указателя во время перетаскивания над таблицей-целью
    /// (слой `Tooltip`, фон `TableTheme::bg`, текст
    /// `TableTheme::fg`, рамка `drop_target` / `drop_denied` по
    /// `hover.allowed`). `hover` — строка под указателем (или пустое место)
    /// и разрешён ли сброс. `None` — подписи нет; по умолчанию — `None`
    /// (выключено).
    fn drag_label(_payload: &RowDragPayload, _hover: DropHover<'_, Self, usize>) -> Option<String>
    where
        Self: Sized,
    {
        None
    }
}

/// Строка с **контекстом таблицы** — то же, что [`TableRow`], но каждый
/// метод получает `ctx: &C` (разрядность образа, локаль, тема значений…),
/// чтобы per-table данные не хранились в каждой строке. Используется с
/// [`crate::virtual_table_with`]. Любой [`TableRow`] автоматически
/// реализует `TableRowCtx<()>`.
pub trait TableRowCtx<C: ?Sized> {
    /// См. [`TableRow::cell`].
    fn cell(&self, ctx: &C, col: usize, out: &mut String);
    /// См. [`TableRow::cell_display`].
    fn cell_display(&self, ctx: &C, col: usize, _layout: &CellTextLayout<'_>, out: &mut String) {
        self.cell(ctx, col, out);
    }
    /// См. [`TableRow::cell_display_spans`].
    fn cell_display_spans(
        &self,
        ctx: &C,
        col: usize,
        _layout: &CellTextLayout<'_>,
        out: &mut Vec<CellTextSpan>,
    ) {
        self.cell_spans(ctx, col, out);
    }
    /// См. [`TableRow::has_hover_ui`].
    fn has_hover_ui(&self, _ctx: &C, _col: usize) -> bool {
        false
    }
    /// См. [`TableRow::hover_ui`].
    fn hover_ui(&self, _ctx: &C, _col: usize, _ui: &mut egui::Ui) {}
    /// См. [`TableRow::cell_spans`].
    fn cell_spans(&self, _ctx: &C, _col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
    }
    /// См. [`TableRow::row_style`].
    fn row_style(&self, _ctx: &C) -> Option<RowStyle> {
        None
    }
    /// См. [`TableRow::cell_style`].
    fn cell_style(&self, _ctx: &C, _col: usize) -> Option<CellStyle> {
        None
    }
    /// См. [`TableRow::cell_kind`].
    fn cell_kind(&self, _ctx: &C, _col: usize) -> CellKind {
        CellKind::Text
    }
    /// См. [`TableRow::cell_enabled`].
    fn cell_enabled(&self, _ctx: &C, _col: usize) -> bool {
        true
    }
    /// См. [`TableRow::has_cell_ui`].
    fn has_cell_ui(&self, _ctx: &C, _col: usize) -> bool {
        true
    }
    /// См. [`TableRow::cell_ui`].
    fn cell_ui(&self, _ctx: &C, _col: usize, _ui: &mut egui::Ui) -> bool {
        false
    }
    /// См. [`TableRow::cell_editable`].
    fn cell_editable(&self, _ctx: &C, _col: usize) -> bool {
        false
    }
    /// См. [`TableRow::compare`].
    fn compare(&self, ctx: &C, other: &Self, col: usize) -> std::cmp::Ordering;
    /// См. [`TableRow::compare_dir`].
    fn compare_dir(&self, ctx: &C, other: &Self, col: usize, asc: bool) -> std::cmp::Ordering {
        let o = self.compare(ctx, other, col);
        crate::hooks::directed(o, asc)
    }
    /// См. [`TableRow::matches`].
    fn matches(&self, ctx: &C, needle: &str) -> bool;
    /// См. [`TableRow::key`].
    fn key(&self, _ctx: &C) -> Option<u64> {
        None
    }
    /// См. [`TableRow::hover_text`].
    fn hover_text(&self, _ctx: &C, _col: usize) -> Option<String> {
        None
    }
    /// См. [`TableRow::cell_texture`].
    fn cell_texture(&self, _ctx: &C, _col: usize) -> Option<egui::TextureId> {
        None
    }
    /// См. [`TableRow::draggable`].
    fn draggable(&self, _ctx: &C) -> bool {
        true
    }
    /// См. [`TableRow::accepts_drop`].
    fn accepts_drop(&self, _ctx: &C, _payload: &RowDragPayload, _pos: DropPosition) -> bool {
        true
    }
    /// См. [`TableRow::accepts_drop_empty`].
    fn accepts_drop_empty(_ctx: &C, _payload: &RowDragPayload) -> bool
    where
        Self: Sized,
    {
        true
    }
    /// См. [`TableRow::drag_label`].
    fn drag_label(
        _ctx: &C,
        _payload: &RowDragPayload,
        _hover: DropHover<'_, Self, usize>,
    ) -> Option<String>
    where
        Self: Sized,
    {
        None
    }
}

impl<R: TableRow> TableRowCtx<()> for R {
    fn cell_enabled(&self, _: &(), col: usize) -> bool {
        TableRow::cell_enabled(self, col)
    }
    fn has_cell_ui(&self, _: &(), col: usize) -> bool {
        TableRow::has_cell_ui(self, col)
    }
    fn cell_ui(&self, _: &(), col: usize, ui: &mut egui::Ui) -> bool {
        TableRow::cell_ui(self, col, ui)
    }
    crate::forward_unit_ctx_hooks!(TableRow, usize);
}

// Политика ширины колонки.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Sizing {
    /// Фиксированная ширина в пикселях.
    Fixed(f32),
    /// Растягивается пропорционально весу.
    Stretch(f32),
    /// «Столько, сколько нужно заголовку» + рабочий отступ; остаток —
    /// поверх `Stretch`.
    Auto,
    /// Ширина под `n` символов моноширинного шрифта темы (+ отступы +
    /// стрелка сортировки, если колонка сортируемая): VA на 16 hex-цифр,
    /// PID на 6 и т.п. — без подгона констант на стороне потребителя.
    Chars(u16),
}

/// Выравнивание содержимого ячейки.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Right,
    Center,
}

/// Описание колонки.
///
/// Тонкая структура — `TableConfig`/`TableTheme` держат всё, что относится к
/// таблице целиком, а сюда идут только per-column настройки.
#[derive(Clone, Debug)]
pub struct ColumnDef {
    /// Подпись в заголовке.
    pub name: String,
    /// Политика ширины.
    pub sizing: Sizing,
    /// Выравнивание содержимого.
    pub align: Align,
    /// Выравнивание шапки независимо от ячеек; `None` наследует `align`.
    pub header_align: Option<Align>,
    /// Минимальная ширина при ресайзе (защита от «схлопывания в точку»).
    pub min: f32,
    /// Верхняя граница ширины (включая resize и override); по умолчанию без ограничения.
    pub max: f32,
    /// Разрешён ли resize этой колонки, когда включён `TableConfig::resizable`.
    pub resizable: bool,
    /// Горизонтальный отступ текста шапки и ячеек; по умолчанию 6 pt.
    pub padding_x: f32,
    /// Разрешена ли сортировка кликом по заголовку.
    pub sortable: bool,
    /// Использовать моноширинный шрифт из темы (числа, hex, адреса).
    pub mono: bool,
    /// Можно ли скрыть колонку через контекстное меню заголовка.
    pub hideable: bool,
    /// Сортировка «внешняя»: клик по заголовку меняет `state.sort` и даёт
    /// `sort_changed`, но виджет **не** переупорядочивает строки — порядок
    /// задаёт потребитель (группы, серверная сортировка).
    pub sort_external: bool,
}

impl ColumnDef {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            sizing: Sizing::Auto,
            align: Align::Left,
            header_align: None,
            min: 40.0,
            max: f32::MAX,
            resizable: true,
            padding_x: crate::layout::CELL_PAD_X,
            sortable: true,
            mono: false,
            hideable: true,
            sort_external: false,
        }
    }

    /// Ширина под `n` символов моноширинного шрифта.
    #[must_use]
    pub fn chars(mut self, n: u16) -> Self {
        self.sizing = Sizing::Chars(n);
        self
    }

    /// Порядок строк задаёт потребитель (см. поле `sort_external`).
    #[must_use]
    pub fn sort_external(mut self, on: bool) -> Self {
        self.sort_external = on;
        self
    }

    #[must_use]
    pub fn fixed(mut self, w: f32) -> Self {
        self.sizing = Sizing::Fixed(w);
        self
    }

    #[must_use]
    pub fn stretch(mut self, weight: f32) -> Self {
        self.sizing = Sizing::Stretch(weight);
        self
    }

    #[must_use]
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }

    /// Выравнивание только заголовка; содержимое сохраняет `align`.
    #[must_use]
    pub fn header_align(mut self, a: Align) -> Self {
        self.header_align = Some(a);
        self
    }

    /// Ограничить максимальную ширину; конфликт `max < min` разрешается в пользу min.
    #[must_use]
    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }

    /// Включить resize этой колонки независимо от остальных.
    #[must_use]
    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }

    /// Отступ текста с каждой стороны для плотных колонок.
    #[must_use]
    pub fn padding_x(mut self, padding: f32) -> Self {
        self.padding_x = padding;
        self
    }

    /// Санитизированные границы для общего layout таблицы и дерева.
    #[doc(hidden)]
    #[must_use]
    pub fn width_bounds(&self) -> (f32, f32) {
        let min = crate::layout::dimension(self.min, 0.0);
        let max = crate::layout::dimension(self.max, crate::layout::MAX_LAYOUT_EXTENT).max(min);
        (min, max)
    }

    /// Отступ не выходит за половину конечной ширины ячейки.
    #[doc(hidden)]
    #[must_use]
    pub fn content_padding(&self, width: f32) -> f32 {
        crate::layout::dimension(self.padding_x, crate::layout::CELL_PAD_X)
            .min(crate::layout::dimension(width, 0.0) * 0.5)
    }

    #[must_use]
    pub fn min(mut self, m: f32) -> Self {
        self.min = m;
        self
    }

    #[must_use]
    pub fn mono(mut self, on: bool) -> Self {
        self.mono = on;
        self
    }

    #[must_use]
    pub fn sortable(mut self, on: bool) -> Self {
        self.sortable = on;
        self
    }

    #[must_use]
    pub fn hideable(mut self, on: bool) -> Self {
        self.hideable = on;
        self
    }
}

/// Стиль строки — перекрывает поля темы.
#[derive(Copy, Clone, Debug, Default)]
pub struct RowStyle {
    pub bg: Option<Color32>,
    pub fg: Option<Color32>,
    /// Приглушённый (weak) — часто нужен для «служебных» строк.
    pub weak: bool,
}

/// Стиль ячейки — приоритетнее [`RowStyle`].
#[derive(Copy, Clone, Debug, Default)]
pub struct CellStyle {
    pub bg: Option<Color32>,
    pub fg: Option<Color32>,
}

/// Режим выделения строк (общий для таблицы и дерева, живёт в `egui-mods-core`).
pub use egui_mods_core::Selection;

/// Что рисовать из линий сетки.
#[derive(Copy, Clone, Debug)]
pub struct Borders {
    /// Внешняя рамка вокруг таблицы.
    pub outer: bool,
    /// Горизонтальная линия под каждой строкой.
    pub inner_h: bool,
    /// Вертикальные линии между колонками.
    pub inner_v: bool,
}

impl Default for Borders {
    fn default() -> Self {
        Self {
            outer: true,
            inner_h: true,
            inner_v: false,
        }
    }
}

/// Подписи для скринридера (AccessKit), которые виджеты формируют сами.
///
/// Как [`FilterBarLabels`](crate::FilterBarLabels): готовые константы
/// [`Self::EN`] (умолчание — как было до появления структуры) и [`Self::RU`];
/// хост может собрать свои. Подписи зависят от языка интерфейса, поэтому
/// живут в конфиге виджета рядом с `columns_menu_title`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AccessLabels {
    /// Кнопка-треугольник свёрнутого узла дерева («раскрыть»).
    pub expand: &'static str,
    /// Кнопка-треугольник раскрытого узла дерева («свернуть»).
    pub collapse: &'static str,
    /// Суффикс подписи шкалы с неизвестным значением, вместе с ведущим
    /// пробелом (до 64 символов).
    pub meter_unknown: &'static str,
    /// Суффикс подписи шкалы с некорректным значением (до 64 символов).
    pub meter_invalid: &'static str,
}

impl AccessLabels {
    /// Английские подписи: `Expand`, `Collapse`, ` (unknown)`, ` (invalid)`.
    pub const EN: Self = Self {
        expand: "Expand",
        collapse: "Collapse",
        meter_unknown: " (unknown)",
        meter_invalid: " (invalid)",
    };
    /// Русские подписи: `Раскрыть`, `Свернуть`, ` (неизвестно)`, ` (некорректно)`.
    pub const RU: Self = Self {
        expand: "Раскрыть",
        collapse: "Свернуть",
        meter_unknown: " (неизвестно)",
        meter_invalid: " (некорректно)",
    };
}

impl Default for AccessLabels {
    /// Английские — прежнее поведение виджетов.
    fn default() -> Self {
        Self::EN
    }
}

/// Настройки таблицы целиком.
///
/// Все поля публичны — можно свободно перекраивать между кадрами. Ни одно
/// не «фиксирует» состояние на уровне widget'а: при смене флага таблица
/// перерисуется по-новому со следующего вызова.
#[derive(Copy, Clone, Debug)]
pub struct TableConfig {
    /// Высота одной строки в пикселях (единый шаг для клиппера).
    /// Рекомендация: 18-22, при шрифте 14 — 20.
    pub row_h: f32,
    /// Радиус внешних углов; 0 сохраняет прямоугольную форму.
    /// Нормализуется по половине rect и целому u8 радиусу egui.
    pub corner_radius: f32,
    /// Рисовать ли шапку с названиями колонок. `false` — колонки без заголовка,
    /// сортировка и меню скрытия недоступны.
    pub header: bool,
    /// Какие линии сетки рисовать (внешняя рамка, горизонтальные, вертикальные).
    pub borders: Borders,
    /// Чередовать ли фон строк для «зебры».
    pub row_bg: bool,
    /// Режим выделения — `None` / `Single` / `Multi`.
    pub selection: Selection,
    /// Можно ли ресайзить колонки перетаскиванием разделителя.
    pub resizable: bool,
    /// Мягкая подсветка строки под курсором.
    pub hover: bool,
    /// Разрешить клавиатурную навигацию (↑↓ Home End PgUp PgDn Enter).
    pub keyboard_nav: bool,
    /// Ctrl+C → выделенные строки в буфер как TSV.
    pub copy_to_clipboard: bool,
    /// Ограничения атомарного TSV copy; отказ не заменяет старый clipboard.
    pub copy_limits: CopyLimits,
    /// Все видимые колонки либо только первая, без неявного раскрытия скрытых.
    pub copy_columns: crate::CopyColumns,
    /// Что делать, если TSV не влезает в [`Self::copy_limits`]: отказать
    /// целиком (по умолчанию) либо скопировать начало и сообщить
    /// [`TableEvents::copy_truncated`].
    pub copy_overflow: crate::CopyOverflow,
    /// Разрешить инлайн-редактирование текста в ячейках, где
    /// [`TableRow::cell_editable`] возвращает `true`. По умолчанию `false` —
    /// таблица «read-only».
    pub text_editable: bool,
    /// **Follow-newest** для стриминга: если пользователь на прошлом кадре
    /// был на последней видимой строке, при росте `rows.len()` scroll_row
    /// автоматически сдвинется на новое дно. При изменении высоты viewport
    /// дно также сохраняется; ручной ввод имеет приоритет. Если пользователь
    /// прокрутит вверх — follow-режим временно отключается. По умолчанию
    /// `false` (потребитель должен явно opt-in для лог-подобных таблиц).
    pub auto_scroll_on_append: bool,
    /// Прокрутка целыми строками (как в IDA): колесо накапливается дробно,
    /// но рисуется по целой строке — текст не мылится на дробных пикселях.
    pub snap_scroll: bool,
    /// Подпись контекстного меню заголовка (список скрываемых колонок).
    /// Меню не показывается, если ни одна колонка не `hideable`.
    pub columns_menu_title: &'static str,
    /// Подписи AccessKit, которые виджет формирует сам (состояния шкалы);
    /// по умолчанию английские, см. [`AccessLabels`].
    pub access_labels: AccessLabels,
    /// Строки — источник перетаскивания (opt-in, как `text_editable`):
    /// нажатие на строке и сдвиг дальше порога egui дают
    /// [`TableEvents::drag_started`] и кладут [`RowDragPayload`] в
    /// `egui::DragAndDrop` (выделение, если строку взяли из него, иначе одна
    /// строка). Отдельные строки запрещает [`TableRow::draggable`].
    /// По умолчанию `false` — поведение и стоимость кадра прежние.
    pub drag_rows: bool,
    /// Таблица — цель сброса [`RowDragPayload`] (из любого виджета):
    /// `drop_hover`/`dropped_on`, подсветка, курсор, автопрокрутка у краёв.
    /// Отдельные строки/источники отсекает [`TableRow::accepts_drop`].
    /// По умолчанию `false`.
    pub accept_drops: bool,
    /// Разрешённые позиции сброса на строку и их зоны (см.
    /// [`DropPositions`]). По умолчанию [`DropPositions::BETWEEN`] — только
    /// «перед»/«после».
    pub drop_positions: DropPositions,
    /// Подсвечивать цель цветом [`TableTheme::drop_target`] (рамка с
    /// заливкой для `Into`, линия для `Before`/`After`) и запрещённую
    /// строку — [`TableTheme::drop_denied`]. По умолчанию `true`.
    pub drop_highlight: bool,
}

impl Default for TableConfig {
    fn default() -> Self {
        Self {
            // 20 px — компактно, но с запасом под шрифт 14 без обрезки
            // descender'ов; хорошо совпадает с высотой checkbox/button (16-18).
            row_h: 20.0,
            corner_radius: 0.0,
            header: true,
            borders: Borders::default(),
            row_bg: false,
            selection: Selection::Multi,
            resizable: true,
            hover: true,
            keyboard_nav: true,
            copy_to_clipboard: true,
            copy_limits: CopyLimits::default(),
            copy_columns: crate::CopyColumns::default(),
            copy_overflow: crate::CopyOverflow::default(),
            text_editable: false,
            auto_scroll_on_append: false,
            snap_scroll: true,
            columns_menu_title: "Колонки",
            access_labels: AccessLabels::EN,
            drag_rows: false,
            accept_drops: false,
            drop_positions: DropPositions::BETWEEN,
            drop_highlight: true,
        }
    }
}

/// Тема — то, что таблица не изобретает сама, а получает от потребителя.
#[derive(Clone, Debug)]
pub struct TableTheme {
    pub bg: Color32,
    pub fg: Color32,
    /// Приглушённый цвет текста (заголовки, «weak» строки).
    pub fg_dim: Color32,
    /// Цвет линий сетки — обычно очень тонкий (альфа ~40).
    pub hair: Color32,
    /// Заливка выделенной строки.
    pub selection: Color32,
    /// Заливка hover-строки.
    pub hover: Color32,
    /// Фон полосы заголовка.
    pub header_bg: Color32,
    /// Вертикальные разделители шапки; по умолчанию сохранены.
    pub header_separators: bool,
    /// Высота кнопок ячеек; `None` сохраняет компактные 14 px.
    /// Значение ограничивается высотой строки и санитизируется renderer'ом.
    pub button_height: Option<f32>,
    /// Акцентный цвет (стрелки сортировки, drag-handle).
    pub accent: Color32,
    /// Подсветка цели сброса при перетаскивании строк: рамка и линия —
    /// этим цветом, заливка строки `Into` — им же с малой альфой.
    pub drop_target: Color32,
    /// Рамка строки, на которую сбросить нельзя (`accepts_drop == false`,
    /// своя перетаскиваемая строка).
    pub drop_denied: Color32,
    /// Цвета статичных шкал; optional MeterColors перекрывает первые четыре.
    pub meter_fill: Color32,
    pub meter_track: Color32,
    pub meter_filled_text: Color32,
    pub meter_unfilled_text: Color32,
    pub meter_unknown: Color32,
    pub meter_invalid: Color32,
    /// Заливка отмеченного чекбокса. `None` — `accent` (как раньше); на
    /// светлых акцентах (SlateRider) задайте тёмную заливку под белую галочку.
    pub check_fill: Option<Color32>,
    /// Цвет галочки чекбокса на его заливке. `None` — автоконтраст
    /// (`contrast_ink`); на светлых акцентах (SlateRider) задайте явно.
    pub check_mark: Option<Color32>,
    pub font_mono: FontId,
    pub font_ui: FontId,
}

impl Default for TableTheme {
    fn default() -> Self {
        // Тёмная тема, приемлемая «сама по себе»: потребитель обычно
        // передаст свой набор цветов и шрифтов, но demo/тесты должны
        // выглядеть аккуратно с ходу.
        Self {
            bg: Color32::from_gray(24),
            // Чистый белый — максимальная читаемость. Потребитель может
            // переопределить любую ячейку через `RowStyle::fg` / `CellStyle::fg`.
            fg: Color32::WHITE,
            fg_dim: Color32::from_gray(170),
            hair: Color32::from_black_alpha(60),
            // Голубоватый с ~30 % альфы — сквозь него видно фон и линии.
            selection: Color32::from_rgba_unmultiplied(88, 156, 240, 76),
            // Не чёрный, а голубой — фокус, а не «затемнение».
            hover: Color32::from_rgba_unmultiplied(88, 156, 240, 38),
            header_bg: Color32::from_gray(36),
            header_separators: true,
            button_height: None,
            accent: Color32::from_rgb(120, 170, 255),
            drop_target: Color32::from_rgb(120, 170, 255),
            drop_denied: Color32::from_rgb(235, 90, 90),
            meter_fill: Color32::from_rgb(120, 170, 255),
            meter_track: Color32::from_gray(38),
            meter_filled_text: Color32::WHITE,
            meter_unfilled_text: Color32::WHITE,
            meter_unknown: Color32::from_gray(170),
            meter_invalid: Color32::from_rgb(235, 90, 90),
            check_fill: None,
            check_mark: None,
            font_mono: FontId::monospace(12.0),
            font_ui: FontId::proportional(13.0),
        }
    }
}

/// Событие «за кадр». Индексы — *в исходном порядке* массива `rows`, не в
/// отсортированном/отфильтрованном.
///
/// `Copy` не реализуем: `cell_edit_committed` содержит `String`. Клонирование
/// дешёвое, потому что большинство полей пустые в любом кадре.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct TableEvents {
    /// Применённая FIFO смена/сброс source, включая fail-closed positional mask.
    pub source_sync: Option<crate::SourceSync>,
    /// Одиночный клик по строке (номер в `rows`).
    pub clicked: Option<usize>,
    /// Двойной клик.
    pub double_clicked: Option<usize>,
    /// Enter при фокусе на таблице.
    pub activated: Option<usize>,
    /// Правый клик — строка + позиция для контекстного меню.
    pub context: Option<(usize, Pos2)>,
    /// В этом кадре сменился ключ сортировки.
    pub sort_changed: bool,
    /// Пользователь изменил вид колонок: показал/скрыл колонку в меню шапки
    /// или закончил менять ширину (одно событие по отпусканию кнопки).
    /// Повод сохранить раскладку; программные `set_column_*` события не дают.
    pub columns_changed: bool,
    /// В этом кадре сменился состав выделения.
    pub selection_changed: bool,
    /// Клик по интерактивной ячейке (Button/Checkbox) — `(source_row, col)`.
    pub cell_clicked: Option<(usize, usize)>,
    /// Клик по чекбоксу — `(source_row, col)`. Потребитель сам обновляет
    /// свой bool в модели данных: виджет состояние не хранит.
    pub checkbox_toggled: Option<(usize, usize)>,
    /// Пользователь закоммитил редактирование ячейки: Enter, потеря фокуса
    /// или уход ячейки из отрисовки.
    /// `(source_row, col, new_value)`. Потребитель применяет к своей модели.
    pub cell_edit_committed: Option<(usize, usize, String)>,
    /// Прерванная правка с исходным текстом и сохранённым черновиком.
    pub cell_edit_interrupted: Option<CellEditInterrupted<usize>>,
    /// Copy отклонён до публикации: clipboard остаётся прежним.
    pub copy_rejected: Option<CopyRejection>,
    /// Копия оборвана по лимиту при [`crate::CopyOverflow::Truncate`]: в
    /// буфере начало («скопировано N из M»). Взаимно исключает `copy_rejected`.
    pub copy_truncated: Option<crate::CopyTruncated>,
    /// Ячейка под указателем мыши `(source_row, col)` — для собственных
    /// подсказок/подсветки (сам виджет показывает `TableRow::hover_text`).
    pub hovered: Option<(usize, usize)>,
    /// Сколько строк прошло фильтр (для «показано N из M»).
    pub shown: usize,
    /// Началось перетаскивание строки (номер в `rows`): нажатие на строке и
    /// сдвиг дальше порога egui (`is_decidedly_dragging`). Только при
    /// [`TableConfig::drag_rows`]; нажатие на полосе прокрутки, заголовке
    /// или ресайзере колонок drag строки не начинает.
    pub drag_started: Option<usize>,
    /// Идёт перетаскивание, начатое этой таблицей (кнопка зажата, payload
    /// не сброшен Esc).
    pub dragging: bool,
    /// Строка-цель под указателем во время **любого** перетаскивания с
    /// payload `egui::DragAndDrop` (в том числе начатого в другом виджете) и
    /// её прямоугольник на экране. Только при `TableConfig::accept_drops`
    /// и только разрешённая цель: свои перетаскиваемые строки и строки с
    /// `accepts_drop == false` целью не бывают.
    pub drop_hover: Option<(usize, Rect)>,
    /// Сброс (кнопка отпущена) на разрешённую строку — номер в `rows`. Esc
    /// во время перетаскивания отменяет сброс.
    pub dropped_on: Option<usize>,
    /// Позиция сброса относительно `drop_hover` / `dropped_on`.
    pub drop_position: Option<DropPosition>,
    /// Payload [`RowDragPayload`] сейчас над телом или шапкой таблицы
    /// (только при [`TableConfig::accept_drops`]): `Some(true)` — сброс
    /// здесь возможен, `Some(false)` — нельзя (запрещённая строка, шапка
    /// колонок). Хост рисует вне виджета подсказку, когда указатель не над
    /// таблицей, и не гадает, где кончается шапка. Сброс над телом возможен
    /// ровно при `Some(true)` — см. [`Self::drop_allowed`].
    pub drop_hovering: Option<bool>,
    /// Прямоугольник тела (ниже шапки, без полосы прокрутки) в этом кадре.
    pub body_rect: Option<Rect>,
    /// Сброс над телом таблицы — на разрешённую строку (`dropped_on`) или в
    /// разрешённое пустое место под строками (`dropped_on == None`).
    pub dropped: bool,
    /// Payload [`RowDragPayload`] во время `drop_allowed()` / `dropped`.
    pub drop_payload: Option<Arc<RowDragPayload>>,
}

impl TableEvents {
    /// Payload над телом таблицы и сброс здесь возможен (разрешённая строка
    /// или пустое место под строками при [`TableRow::accepts_drop_empty`]) —
    /// например, чтобы подсветить панель целиком. То же, что
    /// `drop_hovering == Some(true)`.
    #[must_use]
    pub fn drop_allowed(&self) -> bool {
        self.drop_hovering == Some(true)
    }
}

/// Тип содержимого ячейки. Виджет диспатчит рендер по этому значению.
///
/// - `Text` — плоский текст, как сейчас.
/// - `Icon` — единичный глиф (emoji/символ) без обрезки; всегда влезает.
///   Если строка отдала [`TableRow::cell_texture`], вместо глифа рисуется
///   текстура.
/// - `Arrow(Dir)` — векторная стрелка направления, без шрифта.
/// - `Checkbox(bool)` — виджет рисует чекбокс, клик → `checkbox_toggled`.
/// - `Button` — виджет рисует «пилюлю» с текстом из `cell()`, клик →
///   `cell_clicked`.
/// - `Badge { fg, bg, corner_radius }` — «pill» с явными цветами для
///   статусных меток (уровень лога `INFO`/`WARN`/`ERROR`, статус
///   `OK`/`FAIL`, chip-полоски). `hug`-ширина по тексту (`text + 2·pad`,
///   в отличие от `Button` — без минимума 24 px), выравнивание — по
///   `col.align`. Некликабельный: события `cell_clicked` не эмиттит.
///   `corner_radius: None` — pill (`height / 2`); `Some(r)` — заданный
///   радиус. Цвета явные, чтобы источник задавал палитру статусов
///   независимо от темы.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum CellKind {
    #[default]
    Text,
    Icon,
    Arrow(Dir),
    Checkbox(bool),
    Button,
    /// Текстовое действие без постоянной рамки; hit target и события как у Button.
    ActionLink,
    /// Статичная шкала: значение, необязательный повторяемый глиф и цвета.
    /// Подпись берётся из `cell`; Unknown/Invalid не запускают анимацию.
    Meter {
        value: MeterValue,
        glyph: Option<char>,
        colors: Option<MeterColors>,
    },
    Badge {
        fg: Color32,
        bg: Color32,
        corner_radius: Option<f32>,
    },
}

/// Направление стрелки в [`CellKind::Arrow`].
///
/// Отдельный тип ячейки, а не текст `"↑"`: `↑`/`↓`/`←`/`→` есть не во всех
/// UI-шрифтах, и там, где глифа нет, вместо стрелки рисуется «тофу»-квадрат.
/// Виджет рисует стрелку вектором — она одинакова в любом шрифте и читается
/// в 7 px.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}
