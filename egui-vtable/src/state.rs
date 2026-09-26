//! Состояние таблицы, живущее между кадрами.
//!
//! Потребитель хранит один `TableState` на таблицу и передаёт `&mut` в
//! [`crate::virtual_table`]. Индексы выделения — **всегда** в исходном
//! `rows`, а не в отображаемом порядке.

use crate::api::{ColumnDef, TableRow, TableRowCtx};
use crate::index::{IndexCache, ViewRef, ViewRepr};
use egui_mods_core::{EvictionReport, MultiSelection};
use std::sync::Arc;

/// Пользовательское состояние таблицы.
#[derive(Clone, Debug, Default)]
pub struct TableState {
    /// Ключ сортировки: `(колонка, по возрастанию)`.
    pub(crate) sort: Option<(usize, bool)>,
    /// Override-ширины колонок после ресайза. `None` — политика по умолчанию.
    pub(crate) widths: Vec<Option<f32>>,
    /// Скрытые колонки (через контекстное меню заголовка).
    pub(crate) hidden: Vec<bool>,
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
    pub(crate) sel_keys: Vec<u64>,
    pub(crate) cursor_key: Option<u64>,
    pub(crate) sel_keys_gen: Option<u64>,
    pub(crate) seen_version: Option<u64>,
    /// `(поколение выделения, rows.len())` последней проверки выделения на
    /// выход за границу источника.
    pub(crate) sel_checked: Option<(u64, usize)>,
    /// Что взято в перетаскивание этой таблицей: для отбраковки своих строк
    /// как цели сброса без поиска по payload (O(1) вместо O(k)).
    pub(crate) drag_origin: Option<OwnDrag>,
}

/// Перетаскивание, начатое этой таблицей.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OwnDrag {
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
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum DragOrigin {
    /// Одна строка вне выделения.
    Single(usize),
    /// Выделение целиком.
    Selection,
}

impl TableState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Текущая позиция прокрутки (в строках). Для тестов на устойчивость
    /// состояния после `row_h == 0`.
    #[must_use]
    #[doc(hidden)]
    pub fn scroll_row_debug(&self) -> f64 {
        self.scroll_row
    }

    /// Задать позицию прокрутки напрямую (в позициях отображения). Для
    /// тестов; потребителю — [`Self::scroll_to_row`].
    #[doc(hidden)]
    pub fn set_scroll_row_debug(&mut self, row: f64) {
        self.scroll_row = row;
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
    /// остаётся O(Δ). Ключ кэша, [`Self::filtered_len`] и выделение (в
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

    /// Заменить выделение произвольным множеством (Ctrl+A и т.п.).
    pub fn replace_selection<I: IntoIterator<Item = usize>>(&mut self, indices: I) {
        self.selection.replace(indices);
        self.cursor = self.selection.iter().max();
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
    /// строка — отмена без события.
    ///
    /// # Panics
    ///
    /// Не паникует: невалидные индексы отбраковываются виджетом.
    pub fn start_editing(&mut self, source_index: usize, col: usize, initial: String) {
        self.editing = Some((source_index, col));
        self.edit_buf = initial;
        self.edit_focus_pending = true;
    }

    /// Прекратить редактирование, отбросив изменения.
    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.edit_buf.clear();
        self.edit_focus_pending = false;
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

    /// Текущий ключ сортировки (для отладки/сохранения раскладки).
    #[must_use]
    pub fn sort(&self) -> Option<(usize, bool)> {
        self.sort
    }

    /// Сколько строк прошло фильтр на последнем кадре («показано N из M»).
    ///
    /// Значение — с **прошлого** кадра: при смене фильтра оно отстаёт на
    /// кадр. Чтобы нарисовать счётчик/«ничего не найдено» над таблицей в
    /// том же кадре, используйте [`Self::filtered_len`].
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

    /// Единая точка пересборки индекса — её зовут и виджет, и
    /// [`Self::filtered_len_with`], чтобы аргументы `ensure` не разошлись.
    pub(crate) fn ensure_index<C: ?Sized, R: TableRowCtx<C>>(
        &mut self,
        rows: &[R],
        ctx: &C,
        rows_version: u64,
        cols: &[ColumnDef],
    ) -> ViewRef<'_> {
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
        if let Some((row, col)) = self.editing {
            match f(row) {
                Some(new_row) => self.editing = Some((new_row, col)),
                // Строка исчезла — отмена без коммита: иначе правка ушла бы
                // в чужую строку.
                None => self.stop_editing(),
            }
        }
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
        self.hidden.get(col).copied().unwrap_or(false)
    }

    /// Показать/скрыть колонку.
    pub fn set_column_hidden(&mut self, col: usize, hidden: bool) {
        if self.hidden.len() <= col {
            self.hidden.resize(col + 1, false);
        }
        self.hidden[col] = hidden;
    }

    /// Ширина колонки (override после ресайза).
    #[must_use]
    pub fn column_width_override(&self, col: usize) -> Option<f32> {
        self.widths.get(col).copied().flatten()
    }

    /// Программно задать ширину колонки.
    pub fn set_column_width(&mut self, col: usize, w: f32) {
        if self.widths.len() <= col {
            self.widths.resize(col + 1, None);
        }
        self.widths[col] = Some(w);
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
    pub fn apply_eviction(&mut self, report: &EvictionReport) {
        if report.is_empty() {
            return;
        }
        self.selection.apply_eviction(report);
        self.cursor = self.cursor.and_then(|c| report.remap_index(c));
        self.scroll_to = self.scroll_to.and_then(|s| report.remap_index(s));
        if let Some((row, col)) = self.editing {
            match report.remap_index(row) {
                Some(new_row) => self.editing = Some((new_row, col)),
                None => self.stop_editing(),
            }
        }
        let victims = report.victims();
        self.shift_scroll_for_eviction(
            |top| victims.partition_point(|&v| v < top),
            |src| report.remap_index(src),
        );
        self.last_row_count = self.last_row_count.saturating_sub(report.len());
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
    pub fn shift_indices_for_eviction(&mut self) {
        self.shift_scroll_for_eviction(|top| usize::from(top > 0), |src| src.checked_sub(1));
        self.last_row_count = self.last_row_count.saturating_sub(1);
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
        if let Some((row, col)) = self.editing {
            match row.checked_sub(1) {
                Some(r) => self.editing = Some((r, col)),
                None => self.stop_editing(),
            }
        }
        self.scroll_to = self.scroll_to.and_then(|a| a.checked_sub(1));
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
    fn shift_scroll_for_eviction(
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
                v @ ViewRef::Mapped(..) => v.get(top_i),
            },
        };
        // Верхняя строка выселена — якорь теряем, позиция остаётся (на её
        // место встанет следующая).
        self.scroll_anchor = anchor.and_then(remap);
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
