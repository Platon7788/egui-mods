//! Borrowed lookup: кольцо и срез используют один движок без материализации строк.

/// Последовательное окно FIFO. Границы не wrap; источник меняет identity
/// перед повторным использованием sequence либо явно отказывает в append.
/// Snapshot неизменен на время одного вызова виджета.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FifoWindow {
    pub source_id: u64,
    pub content_revision: u64,
    pub first_sequence: u64,
    pub next_sequence: u64,
}

impl FifoWindow {
    /// Проверить направление последовательностей и представимость длины.
    #[must_use]
    pub fn checked_len(self) -> Option<usize> {
        usize::try_from(self.next_sequence.checked_sub(self.first_sequence)?).ok()
    }
}

/// Плотный индексный источник строк. Для каждого `index < len()` метод
/// `get` обязан вернуть строку того же неизменного snapshot. Обновления
/// выполняются между вызовами UI; источник не удерживает producer mutex.
pub trait TableSource {
    type Row;
    fn len(&self) -> usize;
    fn get(&self, index: usize) -> Option<&Self::Row>;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Ключ самого источника имеет приоритет над `TableRowCtx::key`.
    /// При валидном FIFO-сертификате UI использует first_sequence + index,
    /// независимо от custom key: sequence задаёт каноническую identity.
    fn key(&self, _index: usize) -> Option<u64> {
        None
    }
    /// Identity экземпляра; `None` сохраняет legacy rows_version contract.
    fn source_id(&self) -> Option<u64> {
        None
    }
    /// Сертификат FIFO: тот же source_id/content_revision гарантирует, что
    /// сохранившиеся sequence обозначают те же неизменные строки. first/next
    /// монотонны; изменение существующих строк повышает content_revision.
    /// Длина окна обязана совпадать с len. Контекстные matches/compare меняются
    /// через caller rows_version или явную invalidation TableState.
    fn fifo_window(&self) -> Option<FifoWindow> {
        None
    }
    /// Последовательный borrowed обход без Vec, clones и make_contiguous.
    fn iter(&self) -> impl ExactSizeIterator<Item = &Self::Row> + DoubleEndedIterator {
        (0..self.len()).map(|i| self.get(i).expect("TableSource: dense snapshot"))
    }
}
impl<R> TableSource for [R] {
    type Row = R;
    fn len(&self) -> usize {
        <[R]>::len(self)
    }
    fn get(&self, index: usize) -> Option<&R> {
        <[R]>::get(self, index)
    }
}
impl<R> TableSource for Vec<R> {
    type Row = R;
    fn len(&self) -> usize {
        Vec::len(self)
    }
    fn get(&self, index: usize) -> Option<&R> {
        self.as_slice().get(index)
    }
}
impl<R, const N: usize> TableSource for [R; N] {
    type Row = R;
    fn len(&self) -> usize {
        N
    }
    fn get(&self, index: usize) -> Option<&R> {
        self.as_slice().get(index)
    }
}
impl<R> TableSource for egui_mods_core::RingBuffer<R> {
    type Row = R;
    fn len(&self) -> usize {
        egui_mods_core::RingBuffer::len(self)
    }
    fn get(&self, index: usize) -> Option<&R> {
        egui_mods_core::RingBuffer::get(self, index)
    }
}
impl<S: TableSource + ?Sized> TableSource for &S {
    type Row = S::Row;
    fn len(&self) -> usize {
        (**self).len()
    }
    fn get(&self, index: usize) -> Option<&Self::Row> {
        (**self).get(index)
    }
    fn key(&self, index: usize) -> Option<u64> {
        (**self).key(index)
    }
    fn source_id(&self) -> Option<u64> {
        (**self).source_id()
    }
    fn fifo_window(&self) -> Option<FifoWindow> {
        (**self).fifo_window()
    }
}

pub(crate) fn row_key<C: ?Sized, R: crate::TableRowCtx<C>, S: TableSource<Row = R> + ?Sized>(
    rows: &S,
    index: usize,
    ctx: &C,
) -> Option<u64> {
    if let Some(window) = rows.fifo_window()
        && rows.source_id() == Some(window.source_id)
        && window.checked_len() == Some(rows.len())
    {
        return (index < rows.len()).then(|| window.first_sequence + index as u64);
    }
    rows.key(index)
        .or_else(|| rows.get(index).and_then(|row| row.key(ctx)))
}

use crate::{ColumnDef, TableConfig, TableEvents, TableRow, TableRowCtx, TableState, TableTheme};
use egui::{Id, Ui};

/// Отрисовать виджет и обработать ввод. Возвращает события за кадр.
///
/// `rows_version` — по контракту README («`rows_version` contract»): менять при
/// замене или перестановке содержимого; дописывание и усечение хвоста — без
/// смены версии.
///
/// # Панические ситуации
///
/// Не паникует сам. Пустой массив строк, пустые колонки, нулевые размеры,
/// `row_h` = 0/NaN, устаревшие индексы в состоянии — покрыты тестами.
/// Паника возможна только из кода потребителя — например, `sort_by` с
/// [`TableRow::compare`], не задающим полный порядок (см. его контракт).
pub fn virtual_table<R: TableRow>(
    ui: &mut Ui,
    id: Id,
    rows: &[R],
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    virtual_table_with(ui, id, rows, &(), rows_version, cols, cfg, theme, state)
}

/// То же, что [`virtual_table`], но строки реализуют [`TableRowCtx<C>`] и
/// получают `ctx` в каждый метод — разрядность образа, локаль и прочие
/// per-table данные не надо хранить в каждой строке.
#[allow(clippy::too_many_arguments)]
pub fn virtual_table_with<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    id: Id,
    rows: &[R],
    ctx: &C,
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    virtual_table_source_with(ui, id, rows, ctx, rows_version, cols, cfg, theme, state)
}

/// Таблица над borrowed источником; snapshot неизменен на время вызова.
#[allow(clippy::too_many_arguments)]
pub fn virtual_table_source<R: TableRow, S: crate::TableSource<Row = R> + ?Sized>(
    ui: &mut Ui,
    id: Id,
    rows: &S,
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    virtual_table_source_with(ui, id, rows, &(), rows_version, cols, cfg, theme, state)
}

/// Borrowed источник со строками с общим контекстом.
#[allow(clippy::too_many_arguments)]
pub fn virtual_table_source_with<C: ?Sized, R: TableRowCtx<C>, S: TableSource<Row = R> + ?Sized>(
    ui: &mut Ui,
    id: Id,
    rows: &S,
    ctx: &C,
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    crate::widget::virtual_table_source_with(
        ui,
        id,
        rows,
        ctx,
        rows_version,
        cols,
        cfg,
        theme,
        state,
    )
}

#[cfg(test)]
mod fifo_identity_tests {
    use super::*;
    struct Row;
    impl crate::TableRow for Row {
        fn cell(&self, _: usize, _: &mut String) {}
        fn matches(&self, _: &str) -> bool {
            true
        }
        fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
            std::cmp::Ordering::Equal
        }
        fn key(&self) -> Option<u64> {
            Some(7)
        }
    }
    struct Source([Row; 2]);
    impl TableSource for Source {
        type Row = Row;
        fn len(&self) -> usize {
            2
        }
        fn get(&self, i: usize) -> Option<&Row> {
            self.0.get(i)
        }
        fn key(&self, _: usize) -> Option<u64> {
            Some(7)
        }
        fn source_id(&self) -> Option<u64> {
            Some(1)
        }
        fn fifo_window(&self) -> Option<FifoWindow> {
            Some(FifoWindow {
                source_id: 1,
                content_revision: 0,
                first_sequence: u64::MAX - 2,
                next_sequence: u64::MAX,
            })
        }
    }
    #[test]
    fn certified_sequence_overrides_ambiguous_custom_keys_without_a_scan() {
        let source = Source([Row, Row]);
        assert_eq!(row_key(&source, 0, &()), Some(u64::MAX - 2));
        assert_eq!(row_key(&source, 1, &()), Some(u64::MAX - 1));
        assert_eq!(row_key(&source, 2, &()), None);
    }
}
