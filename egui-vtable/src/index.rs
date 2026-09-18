//! Кэш индекса `view_indices`: `display_order → row_in_source`.
//!
//! Пересобирается **только** при смене ключа `(len, rows_version, filter,
//! sort)`. За кадр — ноль сортировок и ноль клонов строк, как требует §4.2
//! плана.

use crate::api::TableRow;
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
    pub(crate) fn ensure<R: TableRow>(
        &mut self,
        rows: &[R],
        rows_version: u64,
        filter: &str,
        sort: Option<(usize, bool)>,
    ) -> &[usize] {
        let need_rebuild = self.key.len != rows.len()
            || self.key.rows_version != rows_version
            || self.key.filter != filter
            || self.key.sort != sort;
        if need_rebuild {
            self.rebuild(rows, filter, sort);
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

    fn rebuild<R: TableRow>(&mut self, rows: &[R], filter: &str, sort: Option<(usize, bool)>) {
        self.view.clear();
        self.view.reserve(rows.len());
        if filter.is_empty() {
            self.view.extend(0..rows.len());
        } else {
            for (i, r) in rows.iter().enumerate() {
                if r.matches(filter) {
                    self.view.push(i);
                }
            }
        }
        if let Some((col, asc)) = sort {
            self.view.sort_by(|&a, &b| {
                let ord = rows[a].compare(&rows[b], col);
                if asc { ord } else { ord.reverse() }
            });
            // Ties → стабильный порядок по исходному индексу.
            debug_assert!(!self.view.is_empty() || rows.is_empty());
            self.view.sort_by(|&a, &b| {
                let ord = rows[a].compare(&rows[b], col);
                let ord = if asc { ord } else { ord.reverse() };
                if ord == Ordering::Equal {
                    a.cmp(&b)
                } else {
                    ord
                }
            });
        }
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
        assert_eq!(c.ensure(&rows, 0, "", None), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn ascending_sort_by_int() {
        let rows = data();
        let mut c = IndexCache::default();
        let view = c.ensure(&rows, 0, "", Some((0, true))).to_vec();
        let ints: Vec<i32> = view.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn descending_sort_by_int() {
        let rows = data();
        let mut c = IndexCache::default();
        let view = c.ensure(&rows, 0, "", Some((0, false))).to_vec();
        let ints: Vec<i32> = view.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn filter_narrows_and_preserves_order_without_sort() {
        let rows = data();
        let mut c = IndexCache::default();
        // Ищем 'a' — попадают alpha, Bravo, Charlie, delta.
        let view = c.ensure(&rows, 0, "a", None).to_vec();
        assert_eq!(view, vec![0, 1, 2, 3]);
    }

    #[test]
    fn no_rebuild_on_same_key() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, 0, "", Some((0, true)));
        let n1 = c.rebuilds.get();
        c.ensure(&rows, 0, "", Some((0, true)));
        let n2 = c.rebuilds.get();
        assert_eq!(n1, n2, "тот же ключ — тот же кэш");
    }

    #[test]
    fn rebuild_on_version_bump() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, 0, "", None);
        let n1 = c.rebuilds.get();
        c.ensure(&rows, 1, "", None);
        assert_eq!(c.rebuilds.get(), n1 + 1);
    }
}
