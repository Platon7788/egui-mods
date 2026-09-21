//! Состояние таблицы, живущее между кадрами.
//!
//! Потребитель хранит один `TableState` на таблицу и передаёт `&mut` в
//! [`crate::virtual_table`]. Индексы выделения — **всегда** в исходном
//! `rows`, а не в отображаемом порядке.

use crate::index::IndexCache;
use egui_mods_core::{EvictionReport, MultiSelection};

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
    /// Верхняя видимая строка как float — так `scroll_to_row` даёт точный
    /// «прыжок», а inertia-скролл (не реализован) впишется без переделок.
    pub(crate) scroll_row: f32,
    /// Одна отложенная команда «прокрутить к строке» — обрабатывается на
    /// ближайшем кадре и очищается.
    pub(crate) scroll_to: Option<usize>,
    /// Кэш индекса; переиспользуется, пока ключ не сменится.
    pub(crate) index: IndexCache,
    /// Индекс исходной строки, куда указывает клавиатурный курсор.
    /// Двигается вместе с выделением; хранится, чтобы Shift-навигация имела
    /// собственную точку старта, независимую от `selection.anchor()`.
    pub(crate) cursor: Option<usize>,
    /// Редактируемая сейчас ячейка `(source_row, col)` — либо `None`.
    pub(crate) editing: Option<(usize, usize)>,
    /// Буфер редактируемого текста. Пустой, когда не в режиме редактирования.
    pub(crate) edit_buf: String,
    /// На следующем кадре потребовать фокус на TextEdit'е редактирования.
    pub(crate) edit_focus_pending: bool,
    /// «Auto-scroll follow newest»: если в конце прошлого кадра пользователь
    /// был на последней видимой строке, при следующем росте `rows.len()`
    /// сдвинуть scroll_row так, чтобы новые строки автоматически въезжали.
    /// Сам виджет проставит `true`, потребитель — гейтит через
    /// [`TableConfig::auto_scroll_on_append`].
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
    pub fn scroll_row_debug(&self) -> f32 {
        self.scroll_row
    }

    /// Прокрутить к строке `source_index` (индекс в исходном `rows`, а не в
    /// отфильтрованном виде). Применяется на следующем кадре.
    ///
    /// `source_index` вне диапазона (или отфильтрованный из view) молча
    /// игнорируется на кадре применения — виджет ищет позицию через
    /// `view.iter().position(...)`. Не паникует.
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
    /// текст. Требует `TableConfig::text_editable = true` и
    /// `TableRow::cell_editable(col) = true` — виджет сам это проверит.
    ///
    /// # Panics
    ///
    /// Не паникует. Если `source_index >= rows.len()` на кадре открытия,
    /// виджет сбрасывает `state.editing` — правка не открывается, но
    /// падения нет (см. sanity check в начале `virtual_table`).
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
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.index.len()
    }

    /// Индексы `display → source` как нарисовано на последнем кадре
    /// (после фильтра и сортировки).
    #[must_use]
    pub fn view(&self) -> &[usize] {
        self.index.view()
    }

    /// Курсор клавиатуры (индекс в исходном `rows`).
    #[must_use]
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Перенести выделение и курсор через отображение `старый индекс →
    /// новый` (потребитель пересобрал список: свернул группу, применил
    /// внешний фильтр). `None` — строка исчезла. Возвращает `true`, если
    /// состав изменился.
    pub fn remap_selection(&mut self, mut f: impl FnMut(usize) -> Option<usize>) -> bool {
        let before: Vec<usize> = self.selection.iter().collect();
        let after: Vec<usize> = before.iter().filter_map(|&i| f(i)).collect();
        self.cursor = self.cursor.and_then(&mut f);
        // Раньше `remap_selection` мигрировал только selection/cursor;
        // `apply_eviction` уже двигал editing/scroll_to. Теперь оба
        // симметричны — иначе TextEdit после переупорядочивания рисовался
        // поверх чужой строки и коммитил правку в чужие данные.
        if let Some(t) = self.scroll_to.and_then(&mut f) {
            self.scroll_to = Some(t);
        } else {
            self.scroll_to = None;
        }
        if let Some((row, col)) = self.editing {
            match f(row) {
                Some(new_row) => self.editing = Some((new_row, col)),
                None => {
                    // Строка исчезла — отменяем правку без коммита. Событие
                    // не поставим (нет источника). Пользовательские данные
                    // потеряются, но альтернатива — писать в чужую строку.
                    self.editing = None;
                    self.edit_buf.clear();
                    self.edit_focus_pending = false;
                }
            }
        }
        let changed = before != after;
        if changed {
            self.selection.replace(after);
        }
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
    /// индексов (selection, cursor, editing, scroll_to) через
    /// [`EvictionReport::remap_index`]. Выкинутые привязки удаляются, остальные
    /// сдвигаются на число выкинутых-до-них жертв.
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
                None => {
                    self.editing = None;
                    self.edit_buf.clear();
                    self.edit_focus_pending = false;
                }
            }
        }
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
    /// - `last_row_count` (чтобы auto-scroll не путался).
    ///
    /// Есть fast-path: если ни один индекс не отслеживается — no-op.
    /// Смотреть [`egui_mods_core::RingBuffer::push`], возвращающий флаг
    /// eviction.
    pub fn shift_indices_for_eviction(&mut self) {
        // Fast-path: если ничего не отслеживается, ничего и не двигаем.
        if self.selection.is_empty()
            && self.cursor.is_none()
            && self.editing.is_none()
            && self.scroll_to.is_none()
        {
            self.last_row_count = self.last_row_count.saturating_sub(1);
            return;
        }
        // Selection: убираем row 0, всё остальное −1.
        self.selection.retain_below_shift();
        // Курсор.
        self.cursor = match self.cursor {
            Some(0) | None => None,
            Some(a) => Some(a - 1),
        };
        // Редактируемая ячейка.
        if let Some((row, col)) = self.editing {
            if row == 0 {
                self.editing = None;
                self.edit_buf.clear();
                self.edit_focus_pending = false;
            } else {
                self.editing = Some((row - 1, col));
            }
        }
        // scroll_to → отложенный переход.
        self.scroll_to = match self.scroll_to {
            Some(0) | None => None,
            Some(a) => Some(a - 1),
        };
        self.last_row_count = self.last_row_count.saturating_sub(1);
    }
}
