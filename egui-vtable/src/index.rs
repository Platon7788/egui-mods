//! Кэш индекса `view_indices`: `display_order → row_in_source`.
//!
//! Пересобирается **только** при смене ключа `(len, rows_version, filter,
//! sort)`. За кадр — ноль сортировок и ноль клонов строк, как требует §4.2
//! плана.
//!
//! ## Fast-path для стриминга (100k+ pkt/sec)
//!
//! Когда `filter.is_empty()` и `sort.is_none()` — это identity-режим,
//! `view[i] = i`. В таком режиме мы:
//!
//! - при первом заполнении делаем `view.extend(0..n)` (один раз);
//! - при последующих кадрах, если `len` вырос — `extend(old_len..new_len)`
//!   (incremental append, O(delta), обычно O(1));
//! - если `len` уменьшился — `truncate(new_len)` (O(1)).
//!
//! Полный rebuild нужен только при смене filter/sort/rows_version.

use crate::api::TableRowCtx;
use std::cmp::Ordering;

/// Ключ кэша индекса. `sort` — `(col, ascending)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IndexKey {
    pub(crate) len: usize,
    pub(crate) rows_version: u64,
    pub(crate) filter: String,
    pub(crate) sort: Option<(usize, bool)>,
}

/// Кэш переупорядоченных/отфильтрованных индексов.
#[derive(Clone, Debug, Default)]
pub struct IndexCache {
    pub(crate) key: IndexKey,
    pub(crate) view: Vec<usize>,
    /// Счётчик пересборок — только для тестов, стабилизирует поведение под
    /// проверкой «индекс не пересчитан без смены ключа».
    #[cfg(test)]
    pub(crate) rebuilds: std::cell::Cell<u64>,
}

impl IndexCache {
    /// Пересобрать при необходимости; вернуть срез актуальных индексов.
    /// `sort_external` — сортировка по этой колонке «внешняя»: индекс
    /// остаётся в порядке источника.
    pub(crate) fn ensure<C: ?Sized, R: TableRowCtx<C>>(
        &mut self,
        rows: &[R],
        ctx: &C,
        rows_version: u64,
        filter: &str,
        sort: Option<(usize, bool)>,
        sort_external: bool,
    ) -> &[usize] {
        let effective_sort = if sort_external { None } else { sort };
        let is_identity = filter.is_empty() && effective_sort.is_none();
        let key_matches = self.key.rows_version == rows_version
            && self.key.filter == filter
            && self.key.sort == sort;

        if is_identity && key_matches {
            // Streaming fast-path: только длина сменилась в identity-режиме.
            // Не делаем полный rebuild, а инкрементально дотягиваем/обрезаем
            // view. При 100k pkt/sec стриминге через `RingBuffer` (len ≡ cap)
            // это вообще no-op.
            let new_len = rows.len();
            let cur_len = self.view.len();
            if new_len != cur_len {
                if new_len > cur_len {
                    self.view.extend(cur_len..new_len);
                } else {
                    self.view.truncate(new_len);
                }
                self.key.len = new_len;
                #[cfg(test)]
                self.rebuilds.set(self.rebuilds.get() + 1);
            }
            return &self.view;
        }

        let need_rebuild = !key_matches || self.key.len != rows.len();
        if need_rebuild {
            self.rebuild(rows, ctx, filter, effective_sort);
            self.key = IndexKey {
                len: rows.len(),
                rows_version,
                filter: filter.to_owned(),
                sort,
            };
            #[cfg(test)]
            self.rebuilds.set(self.rebuilds.get() + 1);
        }
        &self.view
    }

    fn rebuild<C: ?Sized, R: TableRowCtx<C>>(
        &mut self,
        rows: &[R],
        ctx: &C,
        filter: &str,
        sort: Option<(usize, bool)>,
    ) {
        self.view.clear();
        self.view.reserve(rows.len());
        if filter.is_empty() {
            self.view.extend(0..rows.len());
        } else {
            for (i, r) in rows.iter().enumerate() {
                if r.matches(ctx, filter) {
                    self.view.push(i);
                }
            }
        }
        if let Some((col, asc)) = sort {
            // Одна сортировка: направление — через `compare_dir` (строка
            // сама решает, что делать с «неизвестными» при убывании),
            // ничья — по исходному индексу (стабильность).
            self.view.sort_by(|&a, &b| {
                let ord = rows[a].compare_dir(ctx, &rows[b], col, asc);
                if ord == Ordering::Equal {
                    a.cmp(&b)
                } else {
                    ord
                }
            });
        }
    }

    /// Срез индексов `display → source` (как нарисовано).
    #[must_use]
    pub fn view(&self) -> &[usize] {
        &self.view
    }

    /// Число видимых строк.
    #[must_use]
    pub fn len(&self) -> usize {
        self.view.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.view.is_empty()
    }

    /// Итератор view→source.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.view.iter().copied()
    }

    /// Индекс строки в исходных данных по позиции в отображении.
    #[must_use]
    pub fn source_at(&self, display: usize) -> Option<usize> {
        self.view.get(display).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::TableRow;

    struct R(i32, String);
    impl TableRow for R {
        fn cell(&self, _c: usize, _o: &mut String) {}
        fn compare(&self, o: &Self, col: usize) -> Ordering {
            if col == 0 {
                self.0.cmp(&o.0)
            } else {
                self.1.cmp(&o.1)
            }
        }
        fn matches(&self, s: &str) -> bool {
            self.1.to_lowercase().contains(&s.to_lowercase())
        }
    }

    fn data() -> Vec<R> {
        vec![
            R(3, "alpha".into()),
            R(1, "Bravo".into()),
            R(2, "Charlie".into()),
            R(5, "delta".into()),
            R(4, "echo".into()),
        ]
    }

    #[test]
    fn identity_when_no_filter_no_sort() {
        let rows = data();
        let mut c = IndexCache::default();
        assert_eq!(c.ensure(&rows, &(), 0, "", None, false), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn ascending_sort_by_int() {
        let rows = data();
        let mut c = IndexCache::default();
        let view = c.ensure(&rows, &(), 0, "", Some((0, true)), false).to_vec();
        let ints: Vec<i32> = view.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn descending_sort_by_int() {
        let rows = data();
        let mut c = IndexCache::default();
        let view = c
            .ensure(&rows, &(), 0, "", Some((0, false)), false)
            .to_vec();
        let ints: Vec<i32> = view.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn filter_narrows_and_preserves_order_without_sort() {
        let rows = data();
        let mut c = IndexCache::default();
        // Ищем 'a' — попадают alpha, Bravo, Charlie, delta.
        let view = c.ensure(&rows, &(), 0, "a", None, false).to_vec();
        assert_eq!(view, vec![0, 1, 2, 3]);
    }

    #[test]
    fn no_rebuild_on_same_key() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false);
        let n1 = c.rebuilds.get();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false);
        let n2 = c.rebuilds.get();
        assert_eq!(n1, n2, "тот же ключ — тот же кэш");
    }

    #[test]
    fn rebuild_on_version_bump() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false);
        let n1 = c.rebuilds.get();
        c.ensure(&rows, &(), 1, "", None, false);
        assert_eq!(c.rebuilds.get(), n1 + 1);
    }

    // ─── Streaming fast-path тесты ──────────────────────────────────

    #[test]
    fn streaming_identity_grows_incrementally() {
        // 100k pkt/sec: len растёт, filter/sort пустые, rows_version НЕ
        // бампится (правильный streaming паттерн). Индексы должны
        // расширяться инкрементально, `view.len()` следовать `rows.len()`.
        let mut rows: Vec<R> = Vec::new();
        let mut c = IndexCache::default();
        for i in 0..1000_i32 {
            rows.push(R(i, format!("s{i}")));
            let v = c.ensure(&rows, &(), 0, "", None, false);
            assert_eq!(v.len(), rows.len());
            // Проверяем «view[k] == k» для последнего добавленного.
            assert_eq!(v[rows.len() - 1], rows.len() - 1);
        }
    }

    #[test]
    fn streaming_identity_shrinks_on_truncate() {
        let mut rows: Vec<R> = (0..500_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false);
        rows.truncate(200);
        let v = c.ensure(&rows, &(), 0, "", None, false);
        assert_eq!(v.len(), 200);
    }

    #[test]
    fn streaming_identity_no_extra_rebuild_when_len_same() {
        let rows: Vec<R> = (0..100_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false);
        let n1 = c.rebuilds.get();
        // 100k раз проверяем тот же самый снапшот — ни одного rebuild.
        for _ in 0..1000 {
            c.ensure(&rows, &(), 0, "", None, false);
        }
        assert_eq!(
            n1,
            c.rebuilds.get(),
            "identity + фиксированная len = ноль rebuild'ов"
        );
    }

    #[test]
    fn sort_forces_full_rebuild_on_len_change() {
        // В non-identity режиме fast-path НЕ работает: смена len должна
        // триггерить полный rebuild.
        let mut rows: Vec<R> = (0..10_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false);
        let n1 = c.rebuilds.get();
        rows.push(R(100, "s100".into()));
        c.ensure(&rows, &(), 0, "", Some((0, true)), false);
        assert_eq!(c.rebuilds.get(), n1 + 1, "sort — rebuild обязателен");
    }
}
