//! Состояние таблицы, живущее между кадрами.
//!
//! Потребитель хранит один `TableState` на таблицу и передаёт `&mut` в
//! [`crate::virtual_table`]. Индексы выделения — **всегда** в исходном
//! `rows`, а не в отображаемом порядке.

use crate::api::{ColumnDef, TableRow, TableRowCtx};
use crate::column_state::ColumnState;
use crate::index::{IndexCache, ViewRef, ViewRepr};
use crate::{CellEditInterrupted, CellEditInterruptionReason};
use egui_mods_core::mask::MaskIdentity;
use egui_mods_core::sanitize::finite_or;
use egui_mods_core::{EvictionReport, MultiSelection};
use std::sync::Arc;

/// Данные, на которых построен порядок: индексы `order` ссылаются на строки
/// именно этого источника.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DataStamp {
    source_id: Option<u64>,
    /// `(source_id, content_revision, first_sequence)` скользящего FIFO-окна;
    /// `next_sequence` сознательно не входит — см. [`ExportView::data_stale`].
    fifo: Option<(u64, u64, u64)>,
    rows_version: u64,
    rows_len: usize,
    /// Счётчик явных `invalidate_view()`.
    view_epoch: u64,
    /// Счётчик замеченных кадрами усечений источника
    /// ([`TableState::shrink_epoch`]).
    shrink_epoch: u64,
}

impl DataStamp {
    /// Остаются ли индексы снимка `self` верными для текущих данных `now`.
    /// Единственное допустимое изменение — рост длины при тех же источнике,
    /// FIFO-окне (голова не сдвинулась), версии и эпохах.
    fn is_stale_against(&self, now: &Self) -> bool {
        self.source_id != now.source_id
            || self.fifo != now.fifo
            || self.rows_version != now.rows_version
            || self.view_epoch != now.view_epoch
            || self.shrink_epoch != now.shrink_epoch
            || now.rows_len < self.rows_len
    }
}

/// Представление, по которому записан порядок: влияет на то, что видел
/// пользователь, но не на верность индексов `order`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ViewStamp {
    filter: String,
    sort: Option<(usize, bool)>,
    sort_external: bool,
    mask: Option<MaskIdentity>,
    columns: Vec<usize>,
}

/// Отметка актуальности [`ExportView`]: из чего построен порядок. Сравнивается
/// с текущей через [`TableState::export_stamp`] / [`ExportView::is_stale`].
///
/// Внутри две независимые части. **Данные** — `source_id`, `rows_version`,
/// эпоха `invalidate_view()`, длина, счётчик замеченных усечений и, для
/// скользящего FIFO-окна,
/// `(source_id, content_revision, first_sequence)`: выселение с головы при
/// неизменных `rows_version` и длине тоже меняет данные. **Представление** —
/// фильтр, сортировка, внешний порядок, маска и видимые колонки. Смысл
/// разделения — в [`ExportView::data_stale`] и [`ExportView::view_changed`].
/// Равенство отметок строгое: сравнивает обе части целиком, так что рост длины
/// тоже «не равен» — в отличие от [`ExportView::is_stale`]. Для решений об
/// экспорте сравнивайте не `stamp`, а через [`ExportView::data_stale`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportStamp {
    data: DataStamp,
    view: ViewStamp,
}

/// Снимок порядка показа для экспорта в файл: хост обходит `order` кадрами с
/// бюджетом времени, пишет ячейки `columns` через канонический
/// `TableRow::cell` и между кадрами прерывается по
/// `data_stale(..) || !columns_valid(cols)` ([`Self::data_stale`],
/// [`Self::columns_valid`]) — сменились ли **данные** и остались ли захваченные
/// колонки в определениях. Смена фильтра, сортировки, маски или видимости
/// колонок посреди экспорта его не портит: пишутся захваченные `order` и
/// `columns`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportView {
    /// Индексы исходных строк в порядке показа (после фильтра и сортировки).
    pub order: Vec<usize>,
    /// Видимые колонки (индексы `ColumnDef`) в порядке показа.
    pub columns: Vec<usize>,
    /// Из чего построено; см. [`Self::is_stale`].
    pub stamp: ExportStamp,
}

impl ExportView {
    /// Изменились ли **данные**, так что захваченный `order` больше не
    /// указывает на те же строки (или за пределы источника). Вместе с
    /// [`Self::columns_valid`] — единственное, что должно прерывать идущий
    /// экспорт: фильтр, сортировка, маска и видимость колонок на запись по
    /// захваченным `order` / `columns` не влияют ([`Self::view_changed`]). Не
    /// пересобирает индекс и не аллоцирует: O(1).
    ///
    /// `true`, если изменилось любое из:
    /// - `source_id` источника (в том числе `clear()` у `StreamSource`);
    /// - `rows_version` — по контракту крейта это перестройка списка или
    ///   правка строк на месте;
    /// - эпоха `invalidate_view()` — **консервативно**: вызов означает «данные
    ///   той же длины могли поменяться молча» (а также зовётся при
    ///   `remap_selection` / ручном выселении), поэтому считается сменой
    ///   данных, а не только представления;
    /// - FIFO-окно: сдвиг головы (`first_sequence`) или `content_revision`
    ///   (захваченные индексы сдвинулись, строки могли быть изменены);
    /// - длина **уменьшилась** — захваченные индексы могут выйти за источник;
    /// - источник **был короче** хотя бы на одном кадре виджета (или вызове
    ///   `filtered_len` / `export_order`) после снимка, даже если потом дорос
    ///   до прежней длины или больше: усечение без смены `rows_version`
    ///   законно, но строки на захваченных индексах после него уже другие.
    ///
    /// **Рост длины данные не меняют** (`false`), если при этом источник,
    /// `rows_version`, эпоха и голова FIFO-окна те же. Основание — контракт
    /// крейта: дописывание в хвост не требует смены `rows_version` и не
    /// сдвигает индексы существующих строк (README «Streaming», индекс
    /// дописывает хвост инкрементально; `StreamSource` при выселении двигает
    /// `first_sequence`, при правке — `content_revision`). Старые индексы
    /// остаются верными, экспорт продолжает захваченный снимок: строки,
    /// пришедшие после `export_order`, в файл не попадут. Чтобы заметить
    /// рост (например, предложить повторить экспорт), сравните
    /// [`Self::source_len`] с `rows.len()`.
    ///
    /// Оговорка legacy-источников без `source_id` / FIFO-сертификата:
    /// усечение и дорастание **между двумя проверками без единого кадра** (или
    /// `clear()` + заполнение в одном обработчике) обнаружить нечем — длина
    /// не уменьшилась ни в одном наблюдении. Контракт `rows_version`: замена
    /// содержимого (в том числе `clear()` + заполнение) требует новой версии;
    /// без неё обходятся только дописывание в хвост и усечение хвоста.
    #[must_use]
    pub fn data_stale<S: crate::TableSource + ?Sized>(
        &self,
        state: &TableState,
        rows: &S,
        rows_version: u64,
    ) -> bool {
        self.stamp
            .data
            .is_stale_against(&state.data_stamp(rows, rows_version))
    }

    /// Изменилось ли представление (фильтр, сортировка, внешний порядок,
    /// маска, видимые колонки) относительно захваченного. На идущий экспорт не
    /// влияет — он пишет по захваченным `order` / `columns`; полезно хосту,
    /// чтобы предложить переэкспорт «как сейчас на экране». Не аллоцирует:
    /// O(число колонок + длина фильтра).
    #[must_use]
    pub fn view_changed(&self, state: &TableState, cols: &[ColumnDef]) -> bool {
        let v = &self.stamp.view;
        let sort = state.sort.filter(|&(col, _)| col < cols.len());
        v.filter != state.filter
            || v.sort != sort
            || v.sort_external != sort.is_some_and(|(c, _)| cols[c].sort_external)
            || v.mask != state.row_mask.as_ref().map(MaskIdentity::new)
            || !v
                .columns
                .iter()
                .copied()
                .eq((0..cols.len()).filter(|&c| !state.is_column_hidden(c)))
    }

    /// Устарел ли снимок целиком: `data_stale || view_changed` (`rows`,
    /// `rows_version`, `cols` — те же, что уходят в виджет). Строгая проверка
    /// «снимок соответствует тому, что на экране»; **для прерывания идущего
    /// экспорта нужны [`Self::data_stale`] и [`Self::columns_valid`]**. Чистый
    /// рост длины устареванием не считается (см. `data_stale`). Не
    /// пересобирает индекс.
    #[must_use]
    pub fn is_stale<S: crate::TableSource + ?Sized>(
        &self,
        state: &TableState,
        rows: &S,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> bool {
        self.data_stale(state, rows, rows_version) || self.view_changed(state, cols)
    }

    /// Длина источника на момент построения снимка (для сравнения с текущей
    /// `rows.len()` при росте).
    #[must_use]
    pub fn source_len(&self) -> usize {
        self.stamp.data.rows_len
    }

    /// Все ли захваченные `columns` есть в текущих определениях `cols`
    /// (`max < cols.len()`). `false` — набор колонок хоста сократился, и запись
    /// по захваченным индексам (`TableRow::cell(c)`, заголовок `cols[c]`)
    /// вышла бы за `cols`: экспорт надо прервать. O(числа захваченных
    /// колонок), без аллокаций.
    #[must_use]
    pub fn columns_valid(&self, cols: &[ColumnDef]) -> bool {
        self.columns.iter().all(|&c| c < cols.len())
    }
}

/// Пользовательское состояние таблицы.
#[derive(Clone, Debug, Default)]
pub struct TableState {
    pub(crate) source_bound: bool,
    pub(crate) source_identity: Option<u64>,
    pub(crate) fifo_window: Option<crate::FifoWindow>,
    pub(crate) pending_source_sync: Option<crate::SourceSync>,
    /// Ключ сортировки: `(колонка, по возрастанию)`.
    pub(crate) sort: Option<(usize, bool)>,
    /// None — legacy; Some(None) — принятый внешний порядок без сортировки.
    pub(crate) accepted_external_sort: Option<Option<(usize, bool)>>,
    pub(crate) prepared_actions_blocked: bool,
    /// Скрытие колонок, override-ширины после ресайза, подпись меню и набор
    /// колонок копирования, заданные в состоянии (общий код с деревом).
    pub(crate) columns: ColumnState,
    /// Выделенные строки (индексы в исходном `rows`).
    pub(crate) selection: MultiSelection,
    /// Фильтр (регистр не важен — забота `TableRow::matches`).
    pub(crate) filter: String,
    /// Внешняя маска строк ([`Self::set_row_mask`]).
    pub(crate) row_mask: Option<Arc<[bool]>>,
    /// Верхняя видимая строка (в позициях отображения) как float — так
    /// `scroll_to_row` даёт точный «прыжок», а колесо копится дробно.
    /// `f64`: у `f32` на десятках миллионов строк шаг значения — несколько
    /// строк, и малые шаги колеса и прыжки терялись.
    pub(crate) scroll_row: f64,
    /// Одна отложенная команда «прокрутить к строке» — обрабатывается на
    /// ближайшем кадре и очищается.
    pub(crate) scroll_to: Option<usize>,
    /// Строка источника, которая должна остаться верхней видимой после
    /// выселения строк под фильтром/сортировкой (позиция находится на
    /// следующем кадре, по свежему индексу). См. [`Self::apply_eviction`].
    pub(crate) scroll_anchor: Option<usize>,
    /// Кэш индекса; переиспользуется, пока ключ не сменится.
    pub(crate) index: IndexCache,
    /// Счётчик явных `invalidate_view()`: отметка экспорта видит смену контекста
    /// matches/compare, который ключ индекса не содержит.
    pub(crate) view_epoch: u64,
    /// Длина источника, которую видел последний [`Self::ensure_index`]
    /// (кадр виджета, `filtered_len`, `export_order`).
    pub(crate) seen_rows_len: usize,
    /// Сколько раз [`Self::ensure_index`] видел, что источник стал короче
    /// прошлого: отметка экспорта ловит усечение с последующим дорастанием,
    /// если между ними был хоть один кадр.
    pub(crate) shrink_epoch: u64,
    /// Индекс исходной строки, куда указывает клавиатурный курсор.
    /// Двигается вместе с выделением; хранится, чтобы Shift-навигация имела
    /// собственную точку старта, независимую от `selection.anchor()`.
    pub(crate) cursor: Option<usize>,
    /// Кэш позиции курсора в отображении: `(cursor, поколение индекса,
    /// позиция)`. Поиск позиции под сортировкой — O(n), поэтому он делается
    /// только на клавишах навигации и запоминается.
    pub(crate) cursor_disp: Option<(usize, u64, usize)>,
    /// Редактируемая сейчас ячейка `(source_row, col)` — либо `None`.
    pub(crate) editing: Option<(usize, usize)>,
    /// Буфер редактируемого текста. Пустой, когда не в режиме редактирования.
    pub(crate) edit_buf: String,
    /// На следующем кадре потребовать фокус на TextEdit'е редактирования.
    pub(crate) edit_focus_pending: bool,
    /// Редактор нарисован в текущем кадре (служебный флаг виджета): не
    /// нарисованный редактор закрывается, а не висит вечно.
    pub(crate) edit_drawn: bool,
    /// Неизменяемое исходное содержимое и ожидаемая identity активной правки.
    pub(crate) edit_origin: Option<crate::editor::Origin>,
    /// Стабильный id TextEdit не зависит от перестановки строки.
    pub(crate) edit_session: u64,
    /// Один прерванный draft удерживается до события или явного take.
    pub(crate) pending_edit: Option<CellEditInterrupted<usize>>,
    pub(crate) pending_edit_reported: bool,
    /// Переиспользуемый буфер цветовых диапазонов видимой ячейки.
    pub(crate) cell_spans: Vec<crate::CellTextSpan>,
    /// «Auto-scroll follow newest»: если в конце прошлого кадра пользователь
    /// был на последней видимой строке, при следующем росте `rows.len()`
    /// сдвинуть scroll_row так, чтобы новые строки автоматически въезжали.
    /// Сам виджет проставит `true`, потребитель — гейтит через
    /// [`crate::TableConfig::auto_scroll_on_append`].
    pub(crate) at_bottom: bool,
    /// Число строк на прошлом кадре — база для auto-scroll follow.
    pub(crate) last_row_count: usize,
    /// Снимок ключей (`TableRow::key`) выделенных строк и курсора — для
    /// переноса при смене `rows_version`. Обновляется по
    /// `selection.generation()`.
    pub(crate) sel_keys: Vec<(usize, u64)>,
    pub(crate) cursor_key: Option<(usize, u64)>,
    pub(crate) sel_keys_gen: Option<u64>,
    pub(crate) seen_version: Option<u64>,
    /// Число видимых строк, нарисованное прошлым кадром: его смена просит
    /// один кадр, чтобы счёт из [`Self::visible_len`] над таблицей догнал.
    pub(crate) drawn_len: Option<usize>,
    /// `(поколение выделения, rows.len())` последней проверки выделения на
    /// выход за границу источника.
    pub(crate) sel_checked: Option<(u64, usize)>,
    /// Что взято в перетаскивание этой таблицей: для отбраковки своих строк
    /// как цели сброса без поиска по payload (O(1) вместо O(k)).
    pub(crate) drag_origin: Option<OwnDrag>,
    /// Выселение строк сделало индексы payload чужими: виджет сбросит его
    /// на ближайшем кадре (как при FIFO-сдвиге источника).
    pub(crate) drag_cancel_pending: bool,
    /// Буфер сверки текста редактируемой ячейки (без `String` на кадр).
    pub(crate) edit_scratch: String,
    /// Буферы раскладки колонок и кэш ширин: кадр их переиспользует.
    pub(crate) layout_scratch: crate::layout::LayoutScratch,
}

/// Перетаскивание, начатое этой таблицей.
#[derive(Clone, Debug)]
pub(crate) struct OwnDrag {
    pub(crate) source_identity: Option<u64>,
    pub(crate) fifo_window: Option<crate::FifoWindow>,
    /// Откуда взяты строки — верно, пока `rows_version` тот же.
    pub(crate) origin: DragOrigin,
    /// `rows_version` на начало drag. Сменился — индексы `origin` и
    /// payload указывают на другие строки; свои узнаются по `keys`.
    pub(crate) version: u64,
    /// Ключи ([`crate::TableRow::key`]) перетаскиваемых строк; `None` —
    /// ключи есть не у всех: после смены версии своих строк не узнать, и
    /// отбраковку решает `accepts_drop` потребителя.
    pub(crate) keys: Option<crate::dnd::DragKeys>,
}

/// Источник текущего перетаскивания таблицы.
#[derive(Clone, Debug)]
pub(crate) enum DragOrigin {
    /// Одна строка вне выделения.
    Single(usize),
    /// Выделение целиком.
    Selection(MultiSelection),
}

impl TableState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Текущая позиция прокрутки: верхняя видимая строка **в позициях
    /// отображения** (дробная — колесо копится). Хост сохраняет её вместе с
    /// остальной раскладкой и возвращает через [`Self::set_scroll_row`].
    #[must_use]
    pub fn scroll_row(&self) -> f64 {
        self.scroll_row
    }

    /// Задать позицию прокрутки напрямую (в позициях отображения); виджет
    /// зажмёт значение в допустимый диапазон на ближайшем кадре. Для перехода
    /// к строке источника — [`Self::scroll_to_row`]. Нефинитное значение
    /// отбрасывается (прокрутка сбрасывается в 0).
    pub fn set_scroll_row(&mut self, row: f64) {
        self.scroll_row = finite_or(row, 0.0);
    }

    /// Текущая позиция прокрутки.
    #[must_use]
    #[doc(hidden)]
    #[deprecated(note = "переименовано в `scroll_row`")]
    pub fn scroll_row_debug(&self) -> f64 {
        self.scroll_row()
    }

    /// Задать позицию прокрутки.
    #[doc(hidden)]
    #[deprecated(note = "переименовано в `set_scroll_row`")]
    pub fn set_scroll_row_debug(&mut self, row: f64) {
        self.set_scroll_row(row);
    }

    /// Прокрутить к строке `source_index` (индекс в исходном `rows`, а не в
    /// отфильтрованном виде). Применяется на следующем кадре.
    ///
    /// `source_index` вне диапазона (или отфильтрованный из view) молча
    /// игнорируется на кадре применения. Не паникует.
    pub fn scroll_to_row(&mut self, source_index: usize) {
        self.scroll_to = Some(source_index);
    }

    /// Заменить фильтр. Виджет сам заметит и пересоберёт индекс — вручную
    /// ничего очищать не нужно.
    pub fn set_filter(&mut self, s: &str) {
        if self.filter != s {
            self.filter.clear();
            self.filter.push_str(s);
        }
    }

    /// Текущий фильтр (для отрисовки поля ввода на стороне потребителя).
    #[must_use]
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Внешняя маска строк: строка `i` исходного `rows` видна, только если
    /// `mask[i] == true`; строки за концом маски скрыты. Сочетается со
    /// строковым фильтром ([`Self::set_filter`]) по «и» и с сортировкой.
    /// `None` — маски нет.
    ///
    /// Маска неизменяема, её смена узнаётся по указателю `Arc`: повторная
    /// передача того же `Arc` — не пересборка, новый `Arc` — новая маска.
    /// Если новая маска продолжает прежнюю (прежняя — её префикс) и
    /// сортировки нет, индекс не пересобирается целиком: проверяются лишь
    /// строки, открытые дописанным хвостом маски, — стриминг с маской
    /// вызывает фильтр только для хвоста; проверка общего префикса маски
    /// может требовать O(n). Ключ кэша, [`Self::filtered_len`] и выделение (в
    /// индексах источника) работают как со строковым фильтром.
    pub fn set_row_mask(&mut self, mask: Option<Arc<[bool]>>) {
        self.row_mask = mask;
    }

    /// Текущая внешняя маска строк ([`Self::set_row_mask`]).
    #[must_use]
    pub fn row_mask(&self) -> Option<&Arc<[bool]>> {
        self.row_mask.as_ref()
    }

    /// Выделить только эту строку (индекс — в исходном `rows`).
    pub fn select(&mut self, source_index: usize) {
        self.selection.single(source_index);
        self.cursor = Some(source_index);
    }

    /// Итератор по выделенным строкам. Индексы — в исходном порядке.
    pub fn selected(&self) -> impl Iterator<Item = usize> + '_ {
        self.selection.iter()
    }

    /// Число выделенных.
    #[must_use]
    pub fn selection_len(&self) -> usize {
        self.selection.len()
    }

    /// Есть ли выделение вообще.
    #[must_use]
    pub fn has_selection(&self) -> bool {
        !self.selection.is_empty()
    }

    /// Проверка попадания в выделение.
    #[must_use]
    pub fn is_selected(&self, source_index: usize) -> bool {
        self.selection.contains(source_index)
    }

    /// Якорь Shift-диапазона (индекс в исходном `rows`).
    #[must_use]
    pub fn selection_anchor(&self) -> Option<usize> {
        self.selection.anchor()
    }

    /// Снять выделение полностью.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.cursor = None;
    }

    /// Переключить строку (Ctrl+click-эквивалент).
    pub fn toggle_selection(&mut self, source_index: usize) -> bool {
        let changed = self.selection.toggle(source_index);
        self.cursor = Some(source_index);
        changed
    }

    /// Расширить выделение от текущего якоря до строки (Shift+click-эквивалент).
    pub fn range_select_to(&mut self, source_index: usize) -> bool {
        let changed = self.selection.range_to(source_index);
        self.cursor = Some(source_index);
        changed
    }

    /// Заменить выделение произвольным множеством (Ctrl+A и т.п.). Как у
    /// `TreeState::replace_selection`: якорь Shift-диапазона — прежний якорь,
    /// если он входит в новый набор, иначе **первый** индекс набора; курсор
    /// клавиатуры — **последний**; пустой набор снимает и якорь, и курсор.
    pub fn replace_selection<I: IntoIterator<Item = usize>>(&mut self, indices: I) {
        let old_anchor = self.selection.anchor();
        let mut first = None;
        let mut last = None;
        self.selection.replace(indices.into_iter().inspect(|&i| {
            first = first.or(Some(i));
            last = Some(i);
        }));
        // Якорь пользователя переживает замену, если входит в новый набор
        // (Shift+click продолжает от него); иначе — первый элемент набора.
        let anchor = old_anchor.filter(|&a| self.selection.contains(a)).or(first);
        self.selection.set_anchor(anchor);
        self.cursor = last;
    }

    /// Программно запустить редактирование ячейки. `initial` — стартовый
    /// текст.
    ///
    /// Виджет на ближайшем кадре проверит условия: `TableConfig::text_editable`,
    /// строка в пределах `rows`, колонка в пределах `cols`,
    /// [`CellKind::Text`](crate::CellKind::Text) и
    /// [`TableRow::cell_editable`] — иначе редактирование молча отменяется.
    /// Если строка отфильтрована или колонка скрыта — тоже отмена; если
    /// строка просто за пределами экрана — таблица докрутит до неё.
    ///
    /// Жизненный цикл открытого редактора: Enter или уход фокуса (клик по
    /// другой строке, Tab) — коммит в [`crate::TableEvents::cell_edit_committed`];
    /// Esc — отмена. Если ячейка перестала рисоваться (прокрутили прочь,
    /// скрыли колонку, строку убрал фильтр) — коммит; если исчезла сама
    /// строка — lossless interruption. Событие приходит один раз, а recovery
    /// слот удерживает draft до take_edit_draft.
    ///
    /// Возвращает false, если активная или ещё не забранная правка заняла слот.
    /// Для явной замены сначала заберите её через take_edit_draft.
    ///
    /// # Panics
    ///
    /// Не паникует: невалидные индексы отбраковываются виджетом.
    #[must_use = "false — правка не начата: слот занят или исчерпан счётчик сессий"]
    pub fn start_editing(&mut self, source_index: usize, col: usize, initial: String) -> bool {
        if self.editing.is_some() || self.pending_edit.is_some() {
            return false;
        }
        let Some(session) = self.edit_session.checked_add(1) else {
            return false;
        };
        self.edit_session = session;
        self.editing = Some((source_index, col));
        self.edit_buf = initial;
        self.edit_origin = None;
        self.edit_focus_pending = true;
        true
    }

    /// Явно отказаться только от активной правки. Pending interruption сохраняется.
    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.edit_buf.clear();
        self.edit_origin = None;
        self.edit_focus_pending = false;
    }

    /// Забрать правку без потери текста перед заменой/закрытием документа.
    /// До проверки исходной ячейки original пуст (неизвестен), initial остаётся draft.
    pub fn take_edit_draft(&mut self) -> Option<CellEditInterrupted<usize>> {
        let draft = self
            .extract_edit(CellEditInterruptionReason::ExplicitReset)
            .or_else(|| self.pending_edit.take());
        if self.pending_edit.is_none() {
            self.pending_edit_reported = false;
        }
        draft
    }

    fn extract_edit(
        &mut self,
        reason: CellEditInterruptionReason,
    ) -> Option<CellEditInterrupted<usize>> {
        let (row, col) = self.editing.take()?;
        let origin = self.edit_origin.take();
        let draft = std::mem::take(&mut self.edit_buf);
        let (key, original) = origin.map_or_else(|| (None, String::new()), |o| (o.key, o.original));
        self.edit_focus_pending = false;
        Some(CellEditInterrupted {
            row,
            col,
            key,
            original,
            draft,
            reason,
        })
    }

    pub(crate) fn interrupt_edit(&mut self, reason: CellEditInterruptionReason) {
        if let Some(draft) = self.extract_edit(reason) {
            debug_assert!(self.pending_edit.is_none());
            self.pending_edit = Some(draft);
            self.pending_edit_reported = false;
        }
    }

    /// Событие выдаётся один раз, исходный recovery слот остаётся до take.
    pub(crate) fn report_edit(&mut self) -> Option<CellEditInterrupted<usize>> {
        if self.pending_edit_reported {
            return None;
        }
        let draft = self.pending_edit.as_ref()?.clone();
        self.pending_edit_reported = true;
        Some(draft)
    }

    pub(crate) fn remap_editor(&mut self, mut f: impl FnMut(usize) -> Option<usize>) {
        if let Some((row, col)) = self.editing {
            if let Some(new_row) = f(row) {
                self.editing = Some((new_row, col));
                if let Some(origin) = self.edit_origin.as_mut() {
                    origin.row = new_row;
                    origin.explicitly_remapped = true;
                }
            } else {
                self.interrupt_edit(CellEditInterruptionReason::MissingCell);
            }
        }
    }

    /// В режиме ли редактирования сейчас.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Текущая редактируемая ячейка (для внешней диагностики).
    #[must_use]
    pub fn editing_cell(&self) -> Option<(usize, usize)> {
        self.editing
    }

    /// Включить opt-in защиту действий для принятого внешнего порядка.
    /// Передавать фактическую сортировку принятого worker-результата; None
    /// означает принятый порядок без сортировки, а не отключение защиты.
    /// Для pending query/source/context также нужен caller guard ниже.
    pub fn set_accepted_external_sort(&mut self, sort: Option<(usize, bool)>) {
        self.accepted_external_sort = Some(sort);
    }

    /// Отключить opt-in защиту и вернуть прежний synchronous контракт.
    pub fn clear_accepted_external_sort(&mut self) {
        self.accepted_external_sort = None;
    }

    /// Готовность принятого внешнего query/source/context/mask.
    /// false блокирует действия по строкам; paint/header/wheel сохраняются.
    /// Имеет эффект только после set_accepted_external_sort.
    pub fn set_prepared_interactions_ready(&mut self, ready: bool) {
        self.prepared_actions_blocked = !ready;
    }

    pub(crate) fn prepared_actions_ready(&self) -> bool {
        self.accepted_external_sort
            .is_none_or(|accepted| !self.prepared_actions_blocked && accepted == self.sort)
    }

    /// Текущий ключ сортировки (для отладки/сохранения раскладки).
    #[must_use]
    pub fn sort(&self) -> Option<(usize, bool)> {
        self.sort
    }

    /// Сколько строк прошло фильтр на последнем кадре («показано N из M»).
    ///
    /// Значение — с **прошлого** кадра: при смене фильтра или строк оно
    /// отстаёт на кадр. Когда число меняется, виджет сам просит ещё один
    /// кадр, поэтому счёт над таблицей догоняет без участия хоста и без
    /// движения мыши. Чтобы счёт был точен в том же кадре, используйте
    /// [`Self::filtered_len`].
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.index.len()
    }

    /// Число строк, прошедших текущий фильтр, — **для текущего кадра**, до
    /// вызова [`crate::virtual_table`].
    ///
    /// Пересобирает тот же кэш индекса, что и виджет (тот же предикат
    /// [`TableRow::matches`], та же сортировка, те же аргументы). Поэтому
    /// последующий `virtual_table(…)` в этом кадре находит ключ
    /// `(len, rows_version, filter, sort, mask)` совпавшим и второго прохода по
    /// строкам не делает; при неизменном ключе метод — O(1).
    ///
    /// `rows`, `rows_version` и `cols` должны быть теми же, что уйдут в
    /// `virtual_table` этого кадра, — иначе виджет пересоберёт индекс сам
    /// (корректно, но вторым проходом).
    pub fn filtered_len<R: TableRow>(
        &mut self,
        rows: &[R],
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> usize {
        self.filtered_len_with(rows, &(), rows_version, cols)
    }

    /// [`Self::filtered_len`] для строк с общим контекстом
    /// ([`TableRowCtx`], пара к [`crate::virtual_table_with`]).
    pub fn filtered_len_with<C: ?Sized, R: TableRowCtx<C>>(
        &mut self,
        rows: &[R],
        ctx: &C,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> usize {
        self.ensure_index(rows, ctx, rows_version, cols).len()
    }

    /// Размер view для borrowed источника; использует тот же кэш, что UI.
    pub fn filtered_len_source<R: TableRow, S: crate::TableSource<Row = R> + ?Sized>(
        &mut self,
        rows: &S,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> usize {
        self.filtered_len_source_with(rows, &(), rows_version, cols)
    }
    /// Размер view для borrowed источника с общим контекстом.
    pub fn filtered_len_source_with<
        C: ?Sized,
        R: TableRowCtx<C>,
        S: crate::TableSource<Row = R> + ?Sized,
    >(
        &mut self,
        rows: &S,
        ctx: &C,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> usize {
        self.ensure_index(rows, ctx, rows_version, cols).len()
    }

    /// Порядок показа для экспорта «как в таблице»: фильтр, сортировка,
    /// маска и видимые колонки. Пересобирает тот же индекс, что виджет (при
    /// неизменном ключе — без прохода по строкам), поэтому согласован с
    /// `filtered_len`; O(число показанных строк) на копию порядка.
    ///
    /// Аргументы — те же, что уходят в `virtual_table` этого кадра.
    pub fn export_order<R: TableRow>(
        &mut self,
        rows: &[R],
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> ExportView {
        self.export_order_source_with(rows, &(), rows_version, cols)
    }

    /// [`Self::export_order`] для строк с общим контекстом ([`TableRowCtx`]).
    pub fn export_order_with<C: ?Sized, R: TableRowCtx<C>>(
        &mut self,
        rows: &[R],
        ctx: &C,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> ExportView {
        self.export_order_source_with(rows, ctx, rows_version, cols)
    }

    /// [`Self::export_order`] для borrowed источника с общим контекстом.
    pub fn export_order_source_with<
        C: ?Sized,
        R: TableRowCtx<C>,
        S: crate::TableSource<Row = R> + ?Sized,
    >(
        &mut self,
        rows: &S,
        ctx: &C,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> ExportView {
        let order: Vec<usize> = self
            .ensure_index(rows, ctx, rows_version, cols)
            .iter()
            .collect();
        let stamp = self.export_stamp(rows, rows_version, cols);
        ExportView {
            order,
            columns: stamp.view.columns.clone(),
            stamp,
        }
    }

    /// Текущая отметка экспорта без пересборки индекса (для сравнения с
    /// [`ExportView::stamp`]). Сортировка, не попавшая в `cols`, отбрасывается
    /// так же, как при построении индекса.
    #[must_use]
    pub fn export_stamp<S: crate::TableSource + ?Sized>(
        &self,
        rows: &S,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> ExportStamp {
        let sort = self.sort.filter(|&(col, _)| col < cols.len());
        ExportStamp {
            data: self.data_stamp(rows, rows_version),
            view: ViewStamp {
                filter: self.filter.clone(),
                sort,
                sort_external: sort.is_some_and(|(c, _)| cols[c].sort_external),
                mask: self.row_mask.as_ref().map(MaskIdentity::new),
                columns: (0..cols.len())
                    .filter(|&c| !self.is_column_hidden(c))
                    .collect(),
            },
        }
    }

    /// Часть отметки про данные: O(1), без аллокаций.
    fn data_stamp<S: crate::TableSource + ?Sized>(&self, rows: &S, rows_version: u64) -> DataStamp {
        DataStamp {
            source_id: rows.source_id(),
            fifo: rows
                .fifo_window()
                .map(|w| (w.source_id, w.content_revision, w.first_sequence)),
            rows_version,
            rows_len: rows.len(),
            view_epoch: self.view_epoch,
            shrink_epoch: self.shrink_epoch,
        }
    }

    /// Единая точка пересборки индекса — её зовут и виджет, и
    /// [`Self::filtered_len_with`], чтобы аргументы `ensure` не разошлись.
    pub(crate) fn ensure_index<
        C: ?Sized,
        R: TableRowCtx<C>,
        S: crate::TableSource<Row = R> + ?Sized,
    >(
        &mut self,
        rows: &S,
        ctx: &C,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> ViewRef<'_> {
        self.prepare_source(rows);
        // Одно сравнение на кадр: усечение без смены `rows_version` законно,
        // но захваченный экспортом порядок после него недействителен, даже
        // если источник потом дорастёт до прежней длины.
        let len = rows.len();
        if len < self.seen_rows_len {
            self.shrink_epoch = self.shrink_epoch.wrapping_add(1);
        }
        self.seen_rows_len = len;
        self.sort = self.sort.filter(|&(col, _)| col < cols.len());
        let sort_external = self
            .sort
            .is_some_and(|(c, _)| cols.get(c).is_some_and(|d| d.sort_external));
        self.index.ensure(
            rows,
            ctx,
            rows_version,
            &self.filter,
            self.sort,
            sort_external,
            self.row_mask.as_ref(),
        )
    }

    /// Индексы `display → source` как нарисовано на последнем кадре
    /// (после фильтра и сортировки).
    ///
    /// Без фильтра и сортировки виджет массив не держит (identity `0..n`
    /// хранится одним числом); первый вызов материализует его — O(n) один
    /// раз, дальше поддерживается инкрементально. Для длины —
    /// [`Self::visible_len`].
    #[must_use]
    pub fn view(&self) -> &[usize] {
        self.index.view()
    }

    /// Курсор клавиатуры (индекс в исходном `rows`).
    #[must_use]
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Перенести выделение, якорь Shift-диапазона и курсор через
    /// отображение `старый индекс → новый` (потребитель пересобрал список:
    /// свернул группу, применил внешний фильтр). `None` — строка исчезла.
    /// Возвращает `true`, если состав выделения изменился.
    ///
    /// Редактируемая ячейка и отложенный `scroll_to` переносятся тем же
    /// отображением; исчезнувшая редактируемая строка — отмена правки.
    pub fn remap_selection(&mut self, mut f: impl FnMut(usize) -> Option<usize>) -> bool {
        let before: Vec<usize> = self.selection.iter().collect();
        let mut after: Vec<usize> = before.iter().filter_map(|&i| f(i)).collect();
        // Отображение может переставить порядок и склеить индексы — сравниваем
        // как множества.
        after.sort_unstable();
        after.dedup();
        // Якорь переносим явно: `MultiSelection::replace` сохраняет старый
        // номер, если тот случайно попал в новый набор, — и Shift+click
        // тянул диапазон от чужой строки.
        let anchor = self.selection.anchor().and_then(&mut f);
        self.cursor = self.cursor.and_then(&mut f);
        self.scroll_to = self.scroll_to.and_then(&mut f);
        self.scroll_anchor = self.scroll_anchor.and_then(&mut f);
        self.remap_editor(&mut f);
        self.invalidate_view();
        let changed = before != after;
        if changed {
            self.selection.replace(after);
        }
        self.selection.set_anchor(
            anchor
                .or(self.cursor)
                .or_else(|| self.selection.iter().next()),
        );
        changed
    }

    /// Программно установить сортировку.
    pub fn set_sort(&mut self, sort: Option<(usize, bool)>) {
        self.sort = sort;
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
    /// `TableConfig::columns_menu_title` (`&'static str`), пока задана.
    /// `None` возвращает подпись конфига.
    pub fn set_columns_menu_title(&mut self, title: Option<Arc<str>>) {
        self.columns.set_menu_title(title);
    }

    /// Набор колонок копирования без `Box::leak`: перекрывает
    /// `TableConfig::copy_columns` (в том числе `CopyColumns::Set(&'static
    /// [usize])`), пока задан; семантика та же, что у `CopyColumns::Set`
    /// (порядок набора, индексы вне `cols` дают пустую ячейку, пустой набор
    /// ничего не копирует). `None` возвращает выбор из конфига.
    pub fn set_copy_columns(&mut self, columns: Option<Arc<[usize]>>) {
        self.columns.set_copy_columns(columns);
    }

    /// Применить произвольный [`EvictionReport`] — remap всех хранимых
    /// индексов (selection с якорем, cursor, editing, scroll_to) через
    /// [`EvictionReport::remap_index`]. Выкинутые привязки удаляются,
    /// остальные сдвигаются на число выкинутых-до-них жертв.
    ///
    /// Прокрутка тоже компенсируется: верхняя видимая строка остаётся на
    /// месте, а не «уезжает» на число выселенных над ней. Без фильтра и
    /// сортировки — сразу; иначе позиция находится на следующем кадре по
    /// пересобранному индексу.
    ///
    /// Используется, когда потребитель хранит данные в
    /// [`RetentionBuffer`](egui_mods_core::RetentionBuffer) и получил от
    /// `push()` отчёт о batch-drop'е (1–10k выкинутых за раз).
    ///
    /// Быстрый путь: если report пустой, метод возвращается сразу.
    #[deprecated(
        note = "ручной remap устарел: `StreamSource` с `virtual_table_source` синхронизирует выделение, курсор, редактор и прокрутку сам (README, раздел Streaming)"
    )]
    pub fn apply_eviction(&mut self, report: &EvictionReport) {
        if report.is_empty() {
            return;
        }
        self.selection.apply_eviction(report);
        self.cursor = self.cursor.and_then(|c| report.remap_index(c));
        self.scroll_to = self.scroll_to.and_then(|s| report.remap_index(s));
        self.remap_editor(|row| report.remap_index(row));
        self.after_legacy_eviction(|row| report.remap_index(row));
        let victims = report.victims();
        self.shift_scroll_for_eviction(
            |top| victims.partition_point(|&v| v < top),
            |src| report.remap_index(src),
        );
        self.last_row_count = self.last_row_count.saturating_sub(report.len());
        self.invalidate_view();
    }

    /// Сдвинуть все хранимые индексы вниз на 1 после **FIFO-eviction row 0**.
    ///
    /// Вызывается потребителем, когда его `RingBuffer` (или другой storage)
    /// вытеснил самый старый элемент. Двигаются:
    /// - все выделенные строки (row 0 удаляется);
    /// - якорь multi-selection;
    /// - клавиатурный курсор;
    /// - редактируемая ячейка (deactivate, если это была row 0);
    /// - отложенный `scroll_to`;
    /// - прокрутка (если row 0 была выше верхней видимой строки);
    /// - `last_row_count` (чтобы auto-scroll не путался).
    ///
    /// O(1) на вызов, если ничего не выделено. Смотреть
    /// [`egui_mods_core::RingBuffer::push`], возвращающий флаг eviction.
    #[deprecated(
        note = "ручной сдвиг устарел: используйте `StreamSource` с `virtual_table_source` — он синхронизирует состояние сам"
    )]
    pub fn shift_indices_for_eviction(&mut self) {
        self.shift_scroll_for_eviction(|top| usize::from(top > 0), |src| src.checked_sub(1));
        self.last_row_count = self.last_row_count.saturating_sub(1);
        self.invalidate_view();
        self.after_legacy_eviction(|row| row.checked_sub(1));
        // Fast-path: если ничего не отслеживается, ничего и не двигаем.
        if self.selection.is_empty()
            && self.cursor.is_none()
            && self.editing.is_none()
            && self.scroll_to.is_none()
        {
            return;
        }
        // Selection: убираем row 0, всё остальное −1 (с якорем).
        self.selection.retain_below_shift();
        self.cursor = self.cursor.and_then(|a| a.checked_sub(1));
        self.remap_editor(|row| row.checked_sub(1));
        self.scroll_to = self.scroll_to.and_then(|a| a.checked_sub(1));
    }

    /// Общее для «ручных» путей выселения: индексы начатого перетаскивания
    /// стали чужими (источник и payload сбросит виджет), а индекс строки в
    /// удерживаемом черновике правки сдвигается вместе со строками.
    fn after_legacy_eviction(&mut self, remap: impl Fn(usize) -> Option<usize>) {
        if self.drag_origin.take().is_some() {
            self.drag_cancel_pending = true;
        }
        if let Some(draft) = self.pending_edit.as_mut()
            && let Some(row) = remap(draft.row)
        {
            draft.row = row;
        }
    }

    /// Компенсировать прокрутку после выселения строк.
    ///
    /// `victims_before(top)` — сколько жертв с индексом `< top` (для
    /// identity-отображения, где позиция == индекс источника);
    /// `remap(src)` — новый индекс строки источника или `None`.
    ///
    /// Identity: вычитаем жертвы выше верхней строки сразу. Фильтр или
    /// сортировка: отображение с прошлого кадра уже не соответствует
    /// индексам — запоминаем строку источника наверху (`scroll_anchor`),
    /// виджет найдёт её позицию по свежему индексу. Повторные выселения до
    /// кадра двигают уже сохранённый якорь.
    pub(crate) fn shift_scroll_for_eviction(
        &mut self,
        victims_before: impl Fn(usize) -> usize,
        remap: impl Fn(usize) -> Option<usize>,
    ) {
        let top = self.scroll_row.max(0.0).floor();
        let top_i = top as usize;
        let anchor = match self.scroll_anchor {
            Some(a) => Some(a),
            None => match self.index.view_ref() {
                ViewRef::Identity(_) => {
                    let above = victims_before(top_i);
                    self.scroll_row = (self.scroll_row - above as f64).max(0.0);
                    return;
                }
                ViewRef::Mapped(..) | ViewRef::Fifo(..) if self.index.is_invalidated() => None,
                v @ (ViewRef::Mapped(..) | ViewRef::Fifo(..)) => v.get(top_i),
            },
        };
        // Верхняя строка выселена — якорь теряем, позиция остаётся (на её
        // место встанет следующая).
        self.scroll_anchor = anchor.and_then(remap);
    }

    /// Пересобрать view на следующем ensure/frame после изменения контекста
    /// matches/compare или данных той же длины без нового rows_version.
    /// Не переносит identity строк: reorder требует version/key или явный remap.
    pub fn invalidate_view(&mut self) {
        self.view_epoch = self.view_epoch.wrapping_add(1);
        self.index.invalidate();
        self.cursor_disp = None;
    }

    /// Освободить производные буферы на холодном пути (например, скрытие панели).
    /// Selection, фильтр, overrides, recovery draft и drag intent сохраняются;
    /// view будет построен заново при следующем кадре/filtered_len.
    pub fn release_cached_memory(&mut self) {
        self.index = IndexCache::default();
        self.cursor_disp = None;
        self.cell_spans = Vec::new();
    }

    /// Взять отображение на кадр (см. [`IndexCache`]).
    pub(crate) fn take_view(&mut self) -> ViewRepr {
        self.index.take_view()
    }

    pub(crate) fn restore_view(&mut self, repr: ViewRepr) {
        self.index.restore_view(repr);
    }
}

#[cfg(test)]
#[allow(deprecated)] // тесты прежнего ручного выселения
mod tests {
    use super::*;
    use std::cmp::Ordering;

    struct R(String);
    impl TableRow for R {
        fn cell(&self, _c: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.0);
        }
        fn compare(&self, o: &Self, _col: usize) -> Ordering {
            self.0.cmp(&o.0)
        }
        fn matches(&self, s: &str) -> bool {
            self.0.contains(s)
        }
    }

    fn started_drag() -> OwnDrag {
        OwnDrag {
            source_identity: None,
            fifo_window: None,
            origin: DragOrigin::Single(3),
            version: 0,
            keys: None,
        }
    }

    #[test]
    fn legacy_eviction_drops_stale_drag_origin_and_remaps_the_pending_draft() {
        // B8: индексы drag_origin и pending_edit.row после выселения чужие.
        for apply_report in [false, true] {
            let mut st = TableState::new();
            st.drag_origin = Some(started_drag());
            assert!(st.start_editing(5, 0, "draft".into()));
            st.interrupt_edit(CellEditInterruptionReason::SourceChanged);
            assert_eq!(st.pending_edit.as_ref().map(|d| d.row), Some(5));
            let expected = if apply_report {
                let mut buf = egui_mods_core::RetentionBuffer::with_capacity(8);
                for i in 0..8 {
                    let _ = buf.push(i);
                }
                let report = buf.push(8);
                assert!(!report.is_empty(), "переполнение что-то выселило");
                st.apply_eviction(&report);
                report.remap_index(5)
            } else {
                st.shift_indices_for_eviction();
                Some(4)
            };
            assert!(st.drag_origin.is_none(), "apply_report={apply_report}");
            assert!(st.drag_cancel_pending, "payload сбросит виджет");
            assert_eq!(
                st.pending_edit.as_ref().map(|d| d.row),
                expected.or(Some(5))
            );
            assert_ne!(expected, Some(5), "строка 5 сдвинулась");
        }
    }

    #[test]
    fn filtered_len_shares_index_cache_with_widget() {
        let rows: Vec<R> = (0..100).map(|i| R(format!("r{i}"))).collect();
        let cols = [ColumnDef::new("name")];
        let mut st = TableState::new();
        st.set_filter("r1");
        // r1, r10..r19 = 11.
        assert_eq!(st.filtered_len(&rows, 7, &cols), 11);
        let n = st.index.rebuilds.get();
        // Повтор с тем же ключом (как это сделает `virtual_table` в том же
        // кадре) — ни одного прохода по строкам.
        assert_eq!(st.filtered_len(&rows, 7, &cols), 11);
        assert_eq!(st.ensure_index(&rows, &(), 7, &cols).len(), 11);
        assert_eq!(st.index.rebuilds.get(), n, "ключ не менялся — без rebuild");
        // Смена версии — ровно одна пересборка.
        assert_eq!(st.filtered_len(&rows, 8, &cols), 11);
        assert_eq!(st.index.rebuilds.get(), n + 1);
    }

    #[test]
    fn row_mask_goes_through_the_shared_index_cache() {
        let rows: Vec<R> = (0..100).map(|i| R(format!("r{i}"))).collect();
        let cols = [ColumnDef::new("name")];
        let mut st = TableState::new();
        let mask: Arc<[bool]> = (0..100).map(|i| i < 30).collect();
        st.set_row_mask(Some(Arc::clone(&mask)));
        assert_eq!(st.filtered_len(&rows, 0, &cols), 30, "маска в том же кадре");
        st.set_filter("r1"); // r1, r10..r19 (все < 30)
        assert_eq!(st.filtered_len(&rows, 0, &cols), 11);
        let n = st.index.rebuilds.get();
        st.set_row_mask(Some(Arc::clone(&mask)));
        assert_eq!(st.filtered_len(&rows, 0, &cols), 11);
        assert_eq!(st.index.rebuilds.get(), n, "тот же Arc — без rebuild");
        assert!(st.row_mask().is_some_and(|m| Arc::ptr_eq(m, &mask)));
        st.set_row_mask(None);
        st.set_filter("");
        assert_eq!(st.filtered_len(&rows, 0, &cols), 100);
    }

    #[test]
    fn remap_selection_moves_anchor_even_when_old_number_survives() {
        let mut st = TableState::new();
        st.select(3); // якорь 3
        st.selection.toggle(5); // выделено {3, 5}, якорь 5
        assert_eq!(st.selection_anchor(), Some(5));
        // Список перевернули: 3 → 5, 5 → 3. Старый номер якоря (5) остался
        // в наборе — `replace` раньше оставлял его и якорь указывал на
        // бывшую строку 3.
        let changed = st.remap_selection(|i| match i {
            3 => Some(5),
            5 => Some(3),
            other => Some(other),
        });
        assert!(!changed, "состав {{3,5}} тот же");
        assert_eq!(st.selection_anchor(), Some(3), "якорь переехал со строкой");
        // Якорь исчез — берётся курсор.
        let _ = st.remap_selection(|i| (i != 3).then_some(i));
        assert_eq!(st.selection_anchor(), st.cursor());
    }

    #[test]
    fn eviction_keeps_top_row_in_identity_view() {
        let rows: Vec<R> = (0..100).map(|i| R(format!("r{i}"))).collect();
        let cols = [ColumnDef::new("name")];
        let mut st = TableState::new();
        let _ = st.filtered_len(&rows, 0, &cols); // identity
        st.scroll_row = 50.0;
        let mut buf =
            egui_mods_core::RetentionBuffer::<u32>::builder(90, 10, egui_mods_core::FifoOldest);
        let mut rep = EvictionReport::empty();
        for i in 0..1000 {
            rep = buf.push(i);
            if !rep.is_empty() {
                break;
            }
        }
        assert!(!rep.is_empty() && rep.victims().iter().all(|&v| v < 50));
        let k = rep.len() as f64;
        st.apply_eviction(&rep);
        assert_eq!(
            st.scroll_row,
            50.0 - k,
            "жертвы выше верхней строки — сдвиг на их число"
        );
        st.scroll_row = 40.0;
        st.shift_indices_for_eviction();
        assert_eq!(st.scroll_row, 39.0);
        st.scroll_row = 0.0;
        st.shift_indices_for_eviction();
        assert_eq!(
            st.scroll_row, 0.0,
            "верхняя строка выселена — позиция та же"
        );
    }

    #[test]
    fn eviction_under_filter_anchors_top_source_row() {
        let rows: Vec<R> = (0..100).map(|i| R(format!("r{i}"))).collect();
        let cols = [ColumnDef::new("name")];
        let mut st = TableState::new();
        st.set_filter("r"); // все строки, но отображение Mapped
        let _ = st.filtered_len(&rows, 0, &cols);
        st.scroll_row = 20.5;
        st.shift_indices_for_eviction();
        st.shift_indices_for_eviction();
        assert_eq!(st.scroll_anchor, Some(18), "строка 20 стала 18");
    }
}
