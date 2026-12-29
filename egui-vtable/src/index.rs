//! Кэш индекса `display_order → row_in_source`.
//!
//! Пересобирается **только** при смене ключа `(len, rows_version, filter,
//! sort, mask)`. За кадр — ноль сортировок и ноль клонов строк, как требует §4.2
//! плана.
//!
//! ## Представление
//!
//! - **Identity** (фильтр пуст, сортировки нет): `view[i] = i` — хранится
//!   одно число `n`, массив `0..n` не материализуется вовсе. Рост/усечение
//!   источника — O(1).
//! - **Mapped**: явный `Vec<usize>`. Если сортировки нет (только фильтр),
//!   индексы возрастают — позиция строки ищется бинарным поиском, а
//!   дописанный хвост источника фильтруется инкрементально (стриминг с
//!   активным фильтром — O(Δ), не O(n) на каждое добавление).
//!
//! Полный rebuild нужен только при смене filter/sort/rows_version, при
//! изменении длины под сортировкой, при смене внешней маски не
//! «дописыванием» и после `take_view` без `restore_view`.
//!
//! ## Внешняя маска строк
//!
//! Строка видна, если `mask[i] == true` (строки за концом маски скрыты) и
//! она прошла строковый фильтр. Маска — неизменяемый `Arc<[bool]>`: пока
//! кэш держит клон `Arc`, содержимое поменяться не может, поэтому смена
//! маски узнаётся по указателю. Новая маска, продолжающая старую (старая —
//! её префикс, типичный стриминг), без сортировки дописывает только
//! открывшийся хвост — O(Δ) вызовов фильтра.

use crate::api::TableRowCtx;
use egui_mods_core::mask::same_mask;
use std::sync::{Arc, OnceLock};

#[cfg(test)]
#[path = "index_fifo_tests.rs"]
mod fifo_tests;

/// Ключ кэша индекса. `sort` — `(col, ascending)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IndexKey {
    pub(crate) len: usize,
    pub(crate) rows_version: u64,
    pub(crate) filter: String,
    pub(crate) sort: Option<(usize, bool)>,
    /// Сортировка «внешняя» (`ColumnDef::sort_external`) — порядок
    /// источника. Часть ключа: смена флага колонки меняет представление.
    pub(crate) external: bool,
    /// Внешняя маска строк (сравнивается по указателю `Arc`).
    pub(crate) mask: Option<Arc<[bool]>>,
    pub(crate) fifo_window: Option<crate::FifoWindow>,
}

fn valid_fifo<S: crate::TableSource + ?Sized>(rows: &S) -> Option<crate::FifoWindow> {
    rows.fifo_window().filter(|window| {
        rows.source_id() == Some(window.source_id) && window.checked_len() == Some(rows.len())
    })
}

/// Строка `i` проходит маску (за концом маски — скрыта) и фильтр (пустой
/// фильтр `matches` не зовёт).
fn passes<C: ?Sized, R: TableRowCtx<C>>(
    mask: Option<&[bool]>,
    i: usize,
    row: &R,
    ctx: &C,
    filter: &str,
) -> bool {
    mask.is_none_or(|m| m.get(i).copied().unwrap_or(false))
        && (filter.is_empty() || row.matches(ctx, filter))
}

/// Порядок индексов `a`, `b` под сортировкой: `compare_dir`, ничья — по индексу.
fn sorted_order<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    rows: &S,
    ctx: &C,
    col: usize,
    asc: bool,
    a: usize,
    b: usize,
) -> std::cmp::Ordering {
    rows.get(a)
        .expect("dense source")
        .compare_dir(ctx, rows.get(b).expect("dense source"), col, asc)
        .then_with(|| a.cmp(&b))
}

/// Влить `fresh` (строки, которых в `idx` нет) в
/// отсортированный `idx`: `fresh` сортируется отдельно, место каждой строки
/// ищется бинарным поиском, сдвиги — `copy_within`. Compare: O(Δ log Δ +
/// Δ log n), перенос памяти O(n) в худшем случае.
fn merge_sorted_tail<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    idx: &mut Vec<usize>,
    mut fresh: Vec<usize>,
    rows: &S,
    ctx: &C,
    col: usize,
    asc: bool,
) {
    if fresh.is_empty() {
        return;
    }
    fresh.sort_unstable_by(|&a, &b| sorted_order(rows, ctx, col, asc, a, b));
    let old_len = idx.len();
    idx.resize(old_len + fresh.len(), 0);
    let mut hi = old_len;
    for (j, &b) in fresh.iter().enumerate().rev() {
        // Порядок полный (ничья — по индексу), место единственное.
        let pos = idx[..hi].partition_point(|&a| sorted_order(rows, ctx, col, asc, a, b).is_le());
        idx.copy_within(pos..hi, pos + j + 1);
        idx[pos + j] = b;
        hi = pos;
    }
}

/// Досортировать почти упорядоченный `idx`: строки, нарушающие порядок,
/// вынимаются (вместе с соседом — виноват мог быть он), сортируются отдельно и
/// вливаются обратно. Сравнений O(n + k log n) при `k` сдвинутых строк; много
/// сдвинутых — обычная сортировка.
fn repair_order<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    idx: &mut Vec<usize>,
    rows: &S,
    ctx: &C,
    col: usize,
    asc: bool,
) {
    let order = |a: usize, b: usize| sorted_order(rows, ctx, col, asc, a, b);
    let limit = idx.len() / 8;
    let mut moved = Vec::new();
    let mut kept = 0;
    for at in 0..idx.len() {
        let row = idx[at];
        if kept == 0 || order(idx[kept - 1], row).is_le() {
            idx[kept] = row;
            kept += 1;
            continue;
        }
        kept -= 1;
        moved.extend([idx[kept], row]);
        if moved.len() > limit {
            // Непрочитанный хвост и вынутые — обратно, набор строк прежний.
            idx.copy_within(at + 1.., kept);
            let end = idx.len() - moved.len();
            idx[end..].copy_from_slice(&moved);
            idx.sort_unstable_by(|&a, &b| order(a, b));
            return;
        }
    }
    idx.truncate(kept);
    merge_sorted_tail(idx, moved, rows, ctx, col, asc);
}

/// Внутреннее представление отображения.
#[derive(Clone, Debug)]
pub(crate) enum ViewRepr {
    /// `display == source`, `0..n`.
    Identity(usize),
    /// Явный список; `ascending` — индексы строго возрастают (нет
    /// сортировки), позиция ищется бинарным поиском.
    Mapped { idx: Vec<usize>, ascending: bool },
    /// Абсолютные FIFO sequence; ушедший префикс убирается амортизированно.
    Fifo {
        sequences: Vec<u64>,
        head: usize,
        first: u64,
    },
}

impl Default for ViewRepr {
    fn default() -> Self {
        Self::Identity(0)
    }
}

impl ViewRepr {
    pub(crate) fn as_ref(&self) -> ViewRef<'_> {
        match self {
            Self::Identity(n) => ViewRef::Identity(*n),
            Self::Mapped { idx, ascending } => ViewRef::Mapped(idx, *ascending),
            Self::Fifo {
                sequences,
                head,
                first,
            } => ViewRef::Fifo(&sequences[*head..], *first),
        }
    }
}

/// Заимствованный взгляд на отображение — то, с чем работает виджет за
/// кадр. `Copy`: передаётся по значению, без клонов массива.
#[derive(Copy, Clone, Debug)]
pub(crate) enum ViewRef<'a> {
    Identity(usize),
    Mapped(&'a [usize], bool),
    Fifo(&'a [u64], u64),
}

impl ViewRef<'_> {
    pub(crate) fn len(self) -> usize {
        match self {
            Self::Identity(n) => n,
            Self::Mapped(v, _) => v.len(),
            Self::Fifo(v, _) => v.len(),
        }
    }

    /// Индекс источника на позиции `display`.
    pub(crate) fn get(self, display: usize) -> Option<usize> {
        match self {
            Self::Identity(n) => (display < n).then_some(display),
            Self::Mapped(v, _) => v.get(display).copied(),
            Self::Fifo(v, first) => usize::try_from(v.get(display)?.checked_sub(first)?).ok(),
        }
    }

    /// Позиция строки источника в отображении: O(1) для identity,
    /// O(log n) для фильтра без сортировки, O(n) под сортировкой (зовётся
    /// разово — `scroll_to`, открытие редактора, навигация).
    pub(crate) fn position(self, src: usize) -> Option<usize> {
        match self {
            Self::Identity(n) => (src < n).then_some(src),
            Self::Mapped(v, true) => v.binary_search(&src).ok(),
            Self::Mapped(v, false) => v.iter().position(|&s| s == src),
            Self::Fifo(v, first) => v
                .binary_search(&first.checked_add(u64::try_from(src).ok()?)?)
                .ok(),
        }
    }

    /// Порядок отображения совпадает с порядком источника.
    pub(crate) fn is_ascending(self) -> bool {
        matches!(
            self,
            Self::Identity(_) | Self::Mapped(_, true) | Self::Fifo(..)
        )
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = usize> {
        (0..self.len()).map(move |d| match self {
            Self::Identity(_) => d,
            Self::Mapped(v, _) => v[d],
            Self::Fifo(v, first) => usize::try_from(v[d] - first).expect("validated FIFO window"),
        })
    }
}

/// Кэш переупорядоченных/отфильтрованных индексов.
#[derive(Clone, Debug, Default)]
pub struct IndexCache {
    pub(crate) key: IndexKey,
    pub(crate) repr: ViewRepr,
    /// Запасной буфер: `Mapped` → `Identity` не выбрасывает аллокацию.
    spare: Vec<usize>,
    /// Растёт при любом изменении отображения (rebuild, дописывание,
    /// усечение). Ключ кэша позиции курсора в виджете.
    generation: u64,
    /// Отображение вынуто виджетом на кадр (`take_view`). Если кадр не
    /// вернул его (паника в `TableRow::cell` у потребителя), следующий
    /// `ensure` обязан пересобрать, а не отдать пустоту.
    taken: bool,
    /// Явная invalidation отличается от append-only изменения длины.
    invalidated: bool,
    /// Лениво материализованный `0..n` — только для [`Self::view`] в
    /// identity-режиме. Виджет его не трогает. Однажды созданный,
    /// поддерживается инкрементально.
    identity_slice: OnceLock<Vec<usize>>,
    /// Счётчик пересборок — только для тестов, стабилизирует поведение под
    /// проверкой «индекс не пересчитан без смены ключа».
    #[cfg(test)]
    pub(crate) rebuilds: std::cell::Cell<u64>,
}

impl IndexCache {
    /// Пересобрать при необходимости и вернуть актуальное отображение.
    /// `sort_external` — сортировка по этой колонке «внешняя»: индекс
    /// остаётся в порядке источника.
    pub(crate) fn ensure<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
        &mut self,
        rows: &S,
        ctx: &C,
        rows_version: u64,
        filter: &str,
        sort: Option<(usize, bool)>,
        sort_external: bool,
        mask: Option<&Arc<[bool]>>,
    ) -> ViewRef<'_> {
        let n = rows.len();
        let fifo = valid_fifo(rows);
        let eff_sort = if sort_external { None } else { sort };
        let key_matches = !self.invalidated
            && !self.taken
            && self.key.rows_version == rows_version
            && self.key.filter == filter
            && self.key.sort == sort
            && self.key.external == sort_external;
        // Callback может panic после частичного дописывания. Повторный
        // ensure обязан rebuild; dirty снимается лишь после успешного кадра.
        self.invalidated = true;
        let mask_same = same_mask(self.key.mask.as_ref(), mask);
        if key_matches
            && mask_same
            && mask.is_none()
            && eff_sort.is_none()
            && let (Some(old), Some(new)) = (self.key.fifo_window, fifo)
            && old.source_id == new.source_id
            && old.content_revision == new.content_revision
            && old.first_sequence <= new.first_sequence
            && old.next_sequence <= new.next_sequence
            && old != new
        {
            self.advance_fifo(rows, ctx, filter, old, new);
            self.key.len = n;
            self.key.fifo_window = fifo;
            self.invalidated = false;
            return self.repr.as_ref();
        }
        if key_matches
            && mask_same
            && mask.is_none()
            && let Some(sort) = eff_sort
            && let (Some(old), Some(new)) = (self.key.fifo_window, fifo)
            && old.source_id == new.source_id
            && old.content_revision == new.content_revision
            && old.first_sequence <= new.first_sequence
            && old.next_sequence <= new.next_sequence
            && old != new
            && matches!(
                self.repr,
                ViewRepr::Mapped {
                    ascending: false,
                    ..
                }
            )
        {
            self.advance_sorted_fifo(rows, ctx, filter, sort, old, new);
            self.key.len = n;
            self.key.fifo_window = fifo;
            self.invalidated = false;
            return self.repr.as_ref();
        }
        let key_matches = key_matches && self.key.fifo_window == fifo;

        if key_matches && (mask_same || self.extend_mask(rows, ctx, filter, mask)) {
            if self.key.len != n && !self.adjust_len(rows, ctx, filter, eff_sort, n) {
                self.rebuild(rows, ctx, filter, eff_sort, mask.map(|m| &m[..]), fifo);
            }
        } else {
            self.rebuild(rows, ctx, filter, eff_sort, mask.map(|m| &m[..]), fifo);
            self.key.rows_version = rows_version;
            if self.key.filter != filter {
                self.key.filter.clear();
                self.key.filter.push_str(filter);
            }
            self.key.sort = sort;
            self.key.external = sort_external;
            self.key.mask = mask.cloned();
        }
        self.key.len = n;
        self.key.fifo_window = fifo;
        self.invalidated = false;
        self.repr.as_ref()
    }

    /// Сохранившиеся строки не rebase: sequence хранится абсолютно.
    fn advance_fifo<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
        &mut self,
        rows: &S,
        ctx: &C,
        filter: &str,
        old: crate::FifoWindow,
        new: crate::FifoWindow,
    ) {
        self.identity_slice.take();
        if filter.is_empty() {
            self.set_identity(rows.len());
        } else if let ViewRepr::Fifo {
            sequences,
            head,
            first,
        } = &mut self.repr
        {
            *head += sequences[*head..].partition_point(|&seq| seq < new.first_sequence);
            *first = new.first_sequence;
            // Только новый retained хвост: burst может вытеснить новые же строки.
            let start = old.next_sequence.max(new.first_sequence);
            for seq in start..new.next_sequence {
                let index =
                    usize::try_from(seq - new.first_sequence).expect("validated FIFO window");
                if rows.get(index).expect("dense source").matches(ctx, filter) {
                    sequences.push(seq);
                }
            }
            if *head >= 1024 && *head >= sequences.len() / 2 {
                let len = sequences.len() - *head;
                sequences.copy_within(*head.., 0);
                sequences.truncate(len);
                *head = 0;
            }
        } else {
            self.rebuild(rows, ctx, filter, None, None, Some(new));
            return;
        }
        self.bump();
    }

    /// Маска сменилась «дописыванием»: старая — префикс новой, отображение
    /// в порядке источника. Тогда видимые строки старой маски не меняются,
    /// а строки `[старая длина маски, длина источника)` (раньше скрытые
    /// как «за концом маски») проверяются заново — O(Δ). Иначе `false` —
    /// нужен rebuild. При успехе ключ маски обновлён.
    fn extend_mask<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
        &mut self,
        rows: &S,
        ctx: &C,
        filter: &str,
        mask: Option<&Arc<[bool]>>,
    ) -> bool {
        let (Some(old), Some(new)) = (self.key.mask.as_ref(), mask) else {
            return false;
        };
        let ViewRepr::Mapped {
            idx,
            ascending: true,
        } = &mut self.repr
        else {
            return false;
        };
        if new.len() < old.len() || new[..old.len()] != old[..] {
            return false;
        }
        // Строки, которые уже были в источнике на момент прошлой сборки;
        // более новые добавит `adjust_len` по новой маске.
        let from = old.len().min(self.key.len).min(rows.len());
        let to = new.len().min(self.key.len).min(rows.len());
        // `get` по диапазону, а не `iter().skip()`: тот прошёл бы и префикс.
        for k in from..to {
            if let Some(r) = rows.get(k)
                && passes(Some(new), k, r, ctx, filter)
            {
                idx.push(k);
            }
        }
        self.key.mask = Some(Arc::clone(new));
        self.bump();
        true
    }

    /// Streaming fast-path: сменилась только длина источника. Identity —
    /// O(1); фильтр/маска без сортировки — проверяем лишь дописанный хвост
    /// (или отрезаем ушедший). Под сортировкой новые строки вливаются в готовый
    /// порядок. `false` — нужен rebuild.
    fn adjust_len<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
        &mut self,
        rows: &S,
        ctx: &C,
        filter: &str,
        sort: Option<(usize, bool)>,
        n: usize,
    ) -> bool {
        let old = self.key.len;
        if let ViewRepr::Identity(_) = self.repr {
            self.set_identity(n);
            self.bump();
            return true;
        }
        match &mut self.repr {
            ViewRepr::Identity(_) => {}
            ViewRepr::Mapped {
                idx,
                ascending: true,
            } => {
                if n > old {
                    let mask = self.key.mask.as_deref();
                    // `get` по хвосту: `iter().skip(old)` зовёт `get` и для префикса.
                    for k in old..n {
                        if let Some(r) = rows.get(k)
                            && passes(mask, k, r, ctx, filter)
                        {
                            idx.push(k);
                        }
                    }
                } else {
                    let cut = idx.partition_point(|&i| i < n);
                    idx.truncate(cut);
                }
            }
            ViewRepr::Mapped {
                idx,
                ascending: false,
            } => {
                // Под сортировкой растёт только хвост источника: сортируем Δ
                // новых строк и вставляем их в уже упорядоченный индекс.
                if n < old {
                    // Ушёл хвост источника: порядок остальных тот же.
                    idx.retain(|&i| i < n);
                    self.bump();
                    return true;
                }
                let Some((col, asc)) = sort else {
                    return false;
                };
                let mask = self.key.mask.as_deref();
                let fresh: Vec<usize> = (old..n)
                    .filter(|&k| rows.get(k).is_some_and(|r| passes(mask, k, r, ctx, filter)))
                    .collect();
                merge_sorted_tail(idx, fresh, rows, ctx, col, asc);
            }
            ViewRepr::Fifo { .. } => return false,
        }
        self.bump();
        true
    }

    /// FIFO под сортировкой: вытесненные индексы выбрасываются одним проходом
    /// (`retain`, без сравнений) с общим сдвигом, новые строки сортируются
    /// отдельно и вливаются. O(n) без вызовов `compare` + O(Δ log n).
    fn advance_sorted_fifo<
        C: ?Sized,
        R: TableRowCtx<C>,
        S: crate::TableSource<Row = R> + ?Sized,
    >(
        &mut self,
        rows: &S,
        ctx: &C,
        filter: &str,
        (col, asc): (usize, bool),
        old: crate::FifoWindow,
        new: crate::FifoWindow,
    ) {
        let ViewRepr::Mapped { idx, .. } = &mut self.repr else {
            return;
        };
        let shift = usize::try_from(new.first_sequence - old.first_sequence).unwrap_or(usize::MAX);
        if shift > 0 {
            idx.retain_mut(|i| {
                if *i >= shift {
                    *i -= shift;
                    true
                } else {
                    false
                }
            });
        }
        // Только новый retained хвост: burst может вытеснить новые же строки.
        let start = old.next_sequence.max(new.first_sequence);
        let from = usize::try_from(start - new.first_sequence).expect("validated FIFO window");
        let fresh: Vec<usize> = (from..rows.len())
            .filter(|&k| rows.get(k).is_some_and(|r| passes(None, k, r, ctx, filter)))
            .collect();
        merge_sorted_tail(idx, fresh, rows, ctx, col, asc);
        self.identity_slice.take();
        self.bump();
    }

    fn rebuild<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
        &mut self,
        rows: &S,
        ctx: &C,
        filter: &str,
        sort: Option<(usize, bool)>,
        mask: Option<&[bool]>,
        fifo: Option<crate::FifoWindow>,
    ) {
        self.taken = false;
        self.identity_slice.take();
        if !filter.is_empty()
            && sort.is_none()
            && mask.is_none()
            && let Some(window) = fifo
        {
            let mut sequences = match std::mem::take(&mut self.repr) {
                ViewRepr::Fifo { sequences, .. } => sequences,
                other => {
                    self.repr = other;
                    Vec::new()
                }
            };
            sequences.clear();
            for (i, row) in rows.iter().enumerate() {
                if row.matches(ctx, filter) {
                    sequences.push(window.first_sequence + i as u64);
                }
            }
            self.repr = ViewRepr::Fifo {
                sequences,
                head: 0,
                first: window.first_sequence,
            };
            self.bump();
            return;
        }
        if filter.is_empty() && sort.is_none() && mask.is_none() {
            self.set_identity(rows.len());
            self.bump();
            return;
        }
        // Сортировка по той же колонке: прошлый порядок обычно почти верен
        // (правка нескольких строк на миллион) — начинаем с него.
        let seeded = matches!((sort, self.key.sort), (Some((a, _)), Some((b, _))) if a == b)
            && matches!(
                self.repr,
                ViewRepr::Mapped {
                    ascending: false,
                    ..
                }
            );
        let mut idx = match std::mem::take(&mut self.repr) {
            ViewRepr::Mapped { idx, .. } => idx,
            ViewRepr::Identity(_) | ViewRepr::Fifo { .. } => std::mem::take(&mut self.spare),
        };
        if seeded {
            let n = rows.len();
            // Каждая строка проверяется один раз: прошедшие из старого порядка,
            // затем остальные в порядке источника.
            let mut seen = vec![false; n];
            let mut keep = |i: usize| {
                if i >= n || std::mem::replace(&mut seen[i], true) {
                    return false;
                }
                rows.get(i).is_some_and(|r| passes(mask, i, r, ctx, filter))
            };
            idx.retain(|&i| keep(i));
            if idx.len() < n {
                idx.extend((0..n).filter(|&i| keep(i)));
            }
        } else {
            idx.clear();
            if filter.is_empty() && mask.is_none() {
                idx.extend(0..rows.len());
            } else {
                idx.extend(
                    rows.iter()
                        .enumerate()
                        .filter(|&(i, r)| passes(mask, i, r, ctx, filter))
                        .map(|(i, _)| i),
                );
            }
        }
        if let Some((col, asc)) = sort {
            // Одна сортировка: направление — через `compare_dir` (строка
            // сама решает, что делать с «неизвестными» при убывании),
            // ничья — по исходному индексу, поэтому порядок полный и
            // `sort_unstable_by` даёт тот же результат, что стабильная.
            // Контракт `TableRow::compare` — полный порядок: иначе сортировка
            // (Rust ≥ 1.81) вправе паниковать.
            let order = |&a: &usize, &b: &usize| sorted_order(rows, ctx, col, asc, a, b);
            if seeded {
                repair_order(&mut idx, rows, ctx, col, asc);
            } else {
                idx.sort_unstable_by(order);
            }
        }
        self.repr = ViewRepr::Mapped {
            idx,
            ascending: sort.is_none(),
        };
        self.bump();
    }

    /// Перейти в identity `0..n`, сохранив буфер `Mapped` про запас и
    /// поддержав материализованный срез [`Self::view`], если он есть.
    fn set_identity(&mut self, n: usize) {
        if let ViewRepr::Mapped { idx, .. } =
            std::mem::replace(&mut self.repr, ViewRepr::Identity(n))
        {
            self.spare = idx;
        }
        if let Some(v) = self.identity_slice.get_mut() {
            let m = v.len();
            if n > m {
                v.extend(m..n);
            } else {
                v.truncate(n);
            }
        }
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        #[cfg(test)]
        self.rebuilds.set(self.rebuilds.get() + 1);
    }

    /// Сохранить старый snapshot для якоря, но запретить его повторное использование.
    pub(crate) fn invalidate(&mut self) {
        self.invalidated = true;
    }
    pub(crate) fn is_invalidated(&self) -> bool {
        self.invalidated
    }

    /// Вынуть отображение на кадр: виджету нужен `&mut TableState` рядом
    /// с заимствованием индекса — вместо `to_vec()` (O(n) копия каждый
    /// кадр) массив перемещается и возвращается [`Self::restore_view`].
    pub(crate) fn take_view(&mut self) -> ViewRepr {
        self.taken = true;
        std::mem::take(&mut self.repr)
    }

    pub(crate) fn restore_view(&mut self, repr: ViewRepr) {
        self.repr = repr;
        self.taken = false;
    }

    pub(crate) fn view_ref(&self) -> ViewRef<'_> {
        self.repr.as_ref()
    }

    /// Поколение отображения — меняется вместе с его содержимым.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Срез индексов `display → source` (как нарисовано).
    ///
    /// В identity-режиме (без фильтра и сортировки) виджет массив не
    /// держит; первый вызов материализует `0..n` (O(n) один раз), дальше
    /// он поддерживается инкрементально. Если нужна только длина или
    /// отдельные позиции — [`Self::len`] / [`Self::source_at`] /
    /// [`Self::iter`] обходятся без этого.
    #[must_use]
    pub fn view(&self) -> &[usize] {
        match &self.repr {
            ViewRepr::Identity(n) => {
                let v = self.identity_slice.get_or_init(|| (0..*n).collect());
                // Инвариант `set_identity`: длина среза == n. `min` — страховка.
                &v[..(*n).min(v.len())]
            }
            ViewRepr::Mapped { idx, .. } => idx,
            ViewRepr::Fifo { .. } => self
                .identity_slice
                .get_or_init(|| self.repr.as_ref().iter().collect()),
        }
    }

    /// Число видимых строк.
    #[must_use]
    pub fn len(&self) -> usize {
        self.repr.as_ref().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::TableRow;
    use std::cmp::Ordering;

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

    fn collect(v: ViewRef<'_>) -> Vec<usize> {
        v.iter().collect()
    }

    #[test]
    fn identity_when_no_filter_no_sort() {
        let rows = data();
        let mut c = IndexCache::default();
        let v = c.ensure(&rows, &(), 0, "", None, false, None);
        assert!(
            matches!(v, ViewRef::Identity(5)),
            "identity не материализуется"
        );
        assert_eq!(collect(v), vec![0, 1, 2, 3, 4]);
        assert_eq!(c.view(), &[0, 1, 2, 3, 4], "view() материализует лениво");
    }

    #[test]
    fn ascending_sort_by_int() {
        let rows = data();
        let mut c = IndexCache::default();
        let view = collect(c.ensure(&rows, &(), 0, "", Some((0, true)), false, None));
        let ints: Vec<i32> = view.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn descending_sort_by_int() {
        let rows = data();
        let mut c = IndexCache::default();
        let view = collect(c.ensure(&rows, &(), 0, "", Some((0, false)), false, None));
        let ints: Vec<i32> = view.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn filter_narrows_and_preserves_order_without_sort() {
        let rows = data();
        let mut c = IndexCache::default();
        // Ищем 'a' — попадают alpha, Bravo, Charlie, delta.
        let view = collect(c.ensure(&rows, &(), 0, "a", None, false, None));
        assert_eq!(view, vec![0, 1, 2, 3]);
        assert_eq!(c.view(), &[0, 1, 2, 3]);
    }

    #[test]
    fn no_rebuild_on_same_key() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        let n1 = c.rebuilds.get();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        let n2 = c.rebuilds.get();
        assert_eq!(n1, n2, "тот же ключ — тот же кэш");
    }

    #[test]
    fn rebuild_on_version_bump() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false, None);
        let n1 = c.rebuilds.get();
        c.ensure(&rows, &(), 1, "", None, false, None);
        assert_eq!(c.rebuilds.get(), n1 + 1);
    }

    #[test]
    fn position_is_consistent_with_get_in_every_mode() {
        let rows = data();
        for (filter, sort) in [
            ("", None),
            ("a", None),
            ("", Some((0, true))),
            ("e", Some((1, false))),
        ] {
            let mut c = IndexCache::default();
            let v = c.ensure(&rows, &(), 0, filter, sort, false, None);
            for d in 0..v.len() {
                let s = v.get(d).unwrap();
                assert_eq!(v.position(s), Some(d), "{filter:?} {sort:?}");
            }
            assert_eq!(v.get(v.len()), None);
        }
    }

    // ─── Streaming fast-path тесты ──────────────────────────────────

    #[test]
    fn streaming_identity_grows_incrementally() {
        // 100k pkt/sec: len растёт, filter/sort пустые, rows_version НЕ
        // бампится (правильный streaming паттерн). Отображение следует
        // за `rows.len()`, не материализуя массив.
        let mut rows: Vec<R> = Vec::new();
        let mut c = IndexCache::default();
        for i in 0..1000_i32 {
            rows.push(R(i, format!("s{i}")));
            let v = c.ensure(&rows, &(), 0, "", None, false, None);
            assert_eq!(v.len(), rows.len());
            assert_eq!(v.get(rows.len() - 1), Some(rows.len() - 1));
        }
    }

    #[test]
    fn materialized_identity_slice_follows_length() {
        let mut rows: Vec<R> = (0..10_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false, None);
        assert_eq!(c.view().len(), 10);
        rows.push(R(10, "s10".into()));
        c.ensure(&rows, &(), 0, "", None, false, None);
        assert_eq!(c.view(), (0..11).collect::<Vec<_>>().as_slice());
        rows.truncate(3);
        c.ensure(&rows, &(), 0, "", None, false, None);
        assert_eq!(c.view(), &[0, 1, 2]);
        // Через Mapped и обратно — срез снова совпадает с длиной.
        c.ensure(&rows, &(), 0, "s", None, false, None);
        rows.push(R(3, "s3".into()));
        c.ensure(&rows, &(), 0, "", None, false, None);
        assert_eq!(c.view(), &[0, 1, 2, 3]);
    }

    #[test]
    fn streaming_identity_shrinks_on_truncate() {
        let mut rows: Vec<R> = (0..500_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false, None);
        rows.truncate(200);
        let v = c.ensure(&rows, &(), 0, "", None, false, None);
        assert_eq!(v.len(), 200);
    }

    #[test]
    fn streaming_identity_no_extra_rebuild_when_len_same() {
        let rows: Vec<R> = (0..100_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", None, false, None);
        let n1 = c.rebuilds.get();
        for _ in 0..1000 {
            c.ensure(&rows, &(), 0, "", None, false, None);
        }
        assert_eq!(
            n1,
            c.rebuilds.get(),
            "identity + фиксированная len = ноль rebuild'ов"
        );
    }

    #[test]
    fn streaming_with_filter_filters_only_the_tail() {
        // Активный фильтр + дописывание: проверяем только новые строки —
        // `matches` зовётся Δ раз, а не n.
        use std::cell::Cell;
        thread_local!(static CALLS: Cell<usize> = const { Cell::new(0) });
        struct C(usize);
        impl TableRow for C {
            fn cell(&self, _c: usize, _o: &mut String) {}
            fn compare(&self, o: &Self, _c: usize) -> Ordering {
                self.0.cmp(&o.0)
            }
            fn matches(&self, _s: &str) -> bool {
                CALLS.with(|c| c.set(c.get() + 1));
                self.0.is_multiple_of(2)
            }
        }
        let mut rows: Vec<C> = (0..1000).map(C).collect();
        let mut c = IndexCache::default();
        assert_eq!(c.ensure(&rows, &(), 0, "x", None, false, None).len(), 500);
        CALLS.with(|c| c.set(0));
        rows.extend((1000..1010).map(C));
        let v = c.ensure(&rows, &(), 0, "x", None, false, None);
        assert_eq!(v.len(), 505);
        assert_eq!(v.get(504), Some(1008));
        assert_eq!(CALLS.with(Cell::get), 10, "фильтруется только хвост");
        // Усечение источника отрезает хвост отображения без прохода.
        rows.truncate(10);
        let v = c.ensure(&rows, &(), 0, "x", None, false, None);
        assert_eq!(collect(v), vec![0, 2, 4, 6, 8]);
        assert_eq!(CALLS.with(Cell::get), 10);
    }

    /// Источник-обёртка: считает `get`, чтобы доказать O(Δ), а не O(n).
    struct CountingSource<'a, S> {
        inner: &'a S,
        gets: std::cell::Cell<usize>,
    }
    impl<'a, S: crate::TableSource> CountingSource<'a, S> {
        fn new(inner: &'a S) -> Self {
            Self {
                inner,
                gets: std::cell::Cell::new(0),
            }
        }
    }
    impl<S: crate::TableSource> crate::TableSource for CountingSource<'_, S> {
        type Row = S::Row;
        fn len(&self) -> usize {
            self.inner.len()
        }
        fn get(&self, index: usize) -> Option<&S::Row> {
            self.gets.set(self.gets.get() + 1);
            self.inner.get(index)
        }
    }

    fn even_rows(n: i32) -> impl Iterator<Item = R> {
        (0..n).map(|i| R(i, if i % 2 == 0 { "even" } else { "odd" }.into()))
    }

    #[test]
    fn filtered_append_reads_only_the_tail() {
        // P4: раньше `rows.iter().enumerate().skip(old)` звал `get` old раз.
        let mut rows: Vec<R> = even_rows(2000).collect();
        let mut cache = IndexCache::default();
        cache.ensure(&rows, &(), 0, "even", None, false, None);
        rows.extend(even_rows(10));
        let counted = CountingSource::new(&rows);
        let v = cache.ensure(&counted, &(), 0, "even", None, false, None);
        assert_eq!(v.len(), 1005);
        assert_eq!(counted.gets.get(), 10, "append: get только по хвосту");
    }

    #[test]
    fn extended_mask_reads_only_the_opened_tail() {
        let rows: Vec<R> = even_rows(1000).collect();
        let m1: Vec<bool> = vec![true; 900];
        let m2: Vec<bool> = vec![true; 1000];
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "even", None, false, Some(&mask(&m1)));
        let counted = CountingSource::new(&rows);
        c.ensure(&counted, &(), 0, "even", None, false, Some(&mask(&m2)));
        assert_eq!(counted.gets.get(), 100);
    }

    thread_local!(static COMPARES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
    struct W(u64);
    impl TableRow for W {
        fn cell(&self, _c: usize, _o: &mut String) {}
        fn compare(&self, o: &Self, _c: usize) -> Ordering {
            COMPARES.with(|c| c.set(c.get() + 1));
            self.0.cmp(&o.0)
        }
        fn matches(&self, _s: &str) -> bool {
            true
        }
    }
    fn weight(i: u64) -> u64 {
        i.wrapping_mul(2_654_435_761) % 997
    }
    fn oracle(rows: &[W], asc: bool) -> Vec<usize> {
        let mut v: Vec<usize> = (0..rows.len()).collect();
        v.sort_by(|&a, &b| {
            let o = rows[a].0.cmp(&rows[b].0);
            (if asc { o } else { o.reverse() }).then(a.cmp(&b))
        });
        v
    }

    #[test]
    fn sorted_append_sorts_only_new_rows_and_merges() {
        // P1: раньше каждое дописывание под сортировкой — полный sort.
        for asc in [true, false] {
            let mut rows: Vec<W> = (0..3000).map(|i| W(weight(i))).collect();
            let mut c = IndexCache::default();
            c.ensure(&rows, &(), 0, "", Some((0, asc)), false, None);
            let before = c.rebuilds.get();
            for step in 0..20_u64 {
                let start = rows.len() as u64;
                rows.extend((start..start + 7).map(|i| W(weight(i))));
                COMPARES.with(|c| c.set(0));
                let v: Vec<usize> = c
                    .ensure(&rows, &(), 0, "", Some((0, asc)), false, None)
                    .iter()
                    .collect();
                let used = COMPARES.with(std::cell::Cell::get);
                assert!(used < 400, "step {step}: {used} compare для Δ=7 при n=3000");
                assert_eq!(v, oracle(&rows, asc), "asc={asc} step={step}");
            }
            assert_eq!(c.rebuilds.get(), before + 20, "по одному поколению");
        }
    }

    #[test]
    fn sorted_shrink_and_equal_keys_stay_stable() {
        let mut rows: Vec<W> = (0..50).map(|i| W(i % 3)).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        rows.extend((0..9).map(|i| W(i % 3)));
        let v: Vec<usize> = c
            .ensure(&rows, &(), 0, "", Some((0, true)), false, None)
            .iter()
            .collect();
        assert_eq!(v, oracle(&rows, true), "равные ключи — по индексу");
        rows.truncate(20);
        let v: Vec<usize> = c
            .ensure(&rows, &(), 0, "", Some((0, true)), false, None)
            .iter()
            .collect();
        assert_eq!(v, oracle(&rows, true), "усечение сохраняет порядок");
    }

    struct Counted<'a>(u64, &'a std::cell::Cell<usize>);
    impl TableRow for Counted<'_> {
        fn cell(&self, _: usize, _: &mut String) {}
        fn matches(&self, _: &str) -> bool {
            !self.0.is_multiple_of(5)
        }
        fn compare(&self, o: &Self, _: usize) -> std::cmp::Ordering {
            self.1.set(self.1.get() + 1);
            self.0.cmp(&o.0)
        }
    }

    /// Правка строк под сортировкой: сравнений порядка числа строк, результат —
    /// как у сборки с нуля при любых фильтре, направлении и длине.
    #[test]
    fn resort_starts_from_the_previous_order() {
        let calls = std::cell::Cell::new(0);
        let make = |i: u64| Counted(weight(i), &calls);
        let mut rows: Vec<_> = (0..4000).map(make).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        let from_scratch = calls.replace(0);
        rows[7] = make(90_001);
        rows[3000] = make(90_002);
        c.ensure(&rows, &(), 1, "", Some((0, true)), false, None);
        let again = calls.get();
        assert!(
            again < rows.len() * 3 && again * 3 < from_scratch,
            "{again} против {from_scratch}"
        );
        let steps: [(&str, bool, usize); 7] = [
            ("", false, 4000),
            ("x", false, 4000),
            ("x", true, 3500),
            ("", true, 3500),
            ("", false, 3900),
            ("x", true, 10),
            ("", true, 0),
        ];
        for (v, (filter, asc, n)) in steps.into_iter().enumerate() {
            rows.resize_with(n, || make(n as u64 + v as u64));
            let got: Vec<usize> = c
                .ensure(
                    &rows,
                    &(),
                    2 + v as u64,
                    filter,
                    Some((0, asc)),
                    false,
                    None,
                )
                .iter()
                .collect();
            let want: Vec<usize> = IndexCache::default()
                .ensure(&rows, &(), 0, filter, Some((0, asc)), false, None)
                .iter()
                .collect();
            assert_eq!(got, want, "{filter:?} {asc} {n}");
        }
    }

    /// Любая доля сдвинутых строк (и досортировка, и отказ от неё), повторы
    /// ключей, вставки и удаления: порядок — как у сборки с нуля.
    #[test]
    fn resort_after_random_edits_equals_a_fresh_build() {
        let calls = std::cell::Cell::new(0);
        let mut seed = 7_u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 33) as usize % n
        };
        for round in 0..60 {
            let asc = round % 2 == 0;
            let keys = [3, 50, 100_000][round % 3];
            let n = 1 + rnd(400);
            let mut rows: Vec<_> = (0..n).map(|_| Counted(rnd(keys) as u64, &calls)).collect();
            let mut c = IndexCache::default();
            c.ensure(&rows, &(), 0, "", Some((0, asc)), false, None);
            for version in 1..6 {
                let edits = [1, 5, n / 10, n / 3, n][rnd(5)];
                for _ in 0..edits {
                    let at = rnd(rows.len());
                    rows[at] = Counted(rnd(keys) as u64, &calls);
                }
                let len = (rows.len() + rnd(7)).saturating_sub(3).max(1);
                rows.resize_with(len, || Counted(rnd(keys) as u64, &calls));
                let got: Vec<usize> = c
                    .ensure(&rows, &(), version, "", Some((0, asc)), false, None)
                    .iter()
                    .collect();
                let want: Vec<usize> = IndexCache::default()
                    .ensure(&rows, &(), 0, "", Some((0, asc)), false, None)
                    .iter()
                    .collect();
                assert_eq!(got, want, "круг {round}, версия {version}");
            }
        }
    }

    // ─── Внешняя маска ───────────────────────────────────────────────

    fn mask(bits: &[bool]) -> Arc<[bool]> {
        Arc::from(bits)
    }

    #[test]
    fn mask_hides_rows_and_combines_with_filter_and_sort() {
        let rows = data();
        let mut c = IndexCache::default();
        let m = mask(&[true, false, true, true]); // строка 4 — за концом
        let v = collect(c.ensure(&rows, &(), 0, "", None, false, Some(&m)));
        assert_eq!(v, vec![0, 2, 3], "за концом маски — скрыта");
        // Фильтр «a»: alpha, Bravo, Charlie, delta → ∩ маска.
        let v = collect(c.ensure(&rows, &(), 0, "a", None, false, Some(&m)));
        assert_eq!(v, vec![0, 2, 3]);
        let v = collect(c.ensure(&rows, &(), 0, "", Some((0, false)), false, Some(&m)));
        let ints: Vec<i32> = v.iter().map(|&i| rows[i].0).collect();
        assert_eq!(ints, vec![5, 3, 2], "сортировка по видимым");
        // Маску сняли — снова identity.
        let v = c.ensure(&rows, &(), 0, "", None, false, None);
        assert!(matches!(v, ViewRef::Identity(5)));
    }

    #[test]
    fn same_mask_arc_is_a_cache_hit_and_new_arc_rebuilds() {
        let rows = data();
        let mut c = IndexCache::default();
        let m = mask(&[true, true, false, true, true]);
        c.ensure(&rows, &(), 0, "", None, false, Some(&m));
        let n = c.rebuilds.get();
        c.ensure(&rows, &(), 0, "", None, false, Some(&m));
        assert_eq!(c.rebuilds.get(), n, "тот же Arc — без пересборки");
        let other = mask(&[false, true, false, true, true]);
        let v = collect(c.ensure(&rows, &(), 0, "", None, false, Some(&other)));
        assert_eq!(v, vec![1, 3, 4]);
        assert_eq!(c.rebuilds.get(), n + 1, "другая маска — одна пересборка");
    }

    #[test]
    fn extended_mask_and_streaming_tail_are_incremental() {
        use std::cell::Cell;
        thread_local!(static CALLS: Cell<usize> = const { Cell::new(0) });
        struct C(usize);
        impl TableRow for C {
            fn cell(&self, _c: usize, _o: &mut String) {}
            fn compare(&self, o: &Self, _c: usize) -> Ordering {
                self.0.cmp(&o.0)
            }
            fn matches(&self, _s: &str) -> bool {
                CALLS.with(|c| c.set(c.get() + 1));
                true
            }
        }
        let mut rows: Vec<C> = (0..100).map(C).collect();
        let even: Vec<bool> = (0..100).map(|i| i % 2 == 0).collect();
        let mut c = IndexCache::default();
        assert_eq!(
            c.ensure(&rows, &(), 0, "x", None, false, Some(&mask(&even[..50])))
                .len(),
            25,
            "строки 50.. — за концом маски"
        );
        CALLS.with(|c| c.set(0));
        // Маска дописана до 100: проверяются только строки 50..100.
        let v = collect(c.ensure(&rows, &(), 0, "x", None, false, Some(&mask(&even))));
        assert_eq!(v.len(), 50);
        assert_eq!(v, (0..100).step_by(2).collect::<Vec<_>>());
        assert_eq!(
            CALLS.with(Cell::get),
            25,
            "фильтр — только по открывшемуся хвосту"
        );
        // Источник дописан, маска та же — новые строки за её концом скрыты.
        let full = mask(&even);
        c.ensure(&rows, &(), 0, "x", None, false, Some(&full));
        rows.extend((100..110).map(C));
        assert_eq!(
            c.ensure(&rows, &(), 0, "x", None, false, Some(&full)).len(),
            50
        );
        // Маска догнала источник — снова дописывание без полного прохода.
        let longer: Vec<bool> = (0..110).map(|i| i % 2 == 0).collect();
        let n = c.rebuilds.get();
        CALLS.with(|c| c.set(0));
        let v = c.ensure(&rows, &(), 0, "x", None, false, Some(&mask(&longer)));
        assert_eq!(v.len(), 55);
        assert_eq!(v.get(54), Some(108));
        assert_eq!(CALLS.with(Cell::get), 5);
        assert_eq!(c.rebuilds.get(), n + 1, "одно поколение, не полный rebuild");
        // Префикс не совпал — честная пересборка.
        let mut changed = longer.clone();
        changed[0] = false;
        let v = c.ensure(&rows, &(), 0, "x", None, false, Some(&mask(&changed)));
        assert_eq!(v.len(), 54);
        assert_eq!(v.get(0), Some(2));
    }

    #[test]
    fn sort_len_growth_inserts_new_row_in_order() {
        // Под сортировкой рост длины вливает хвост (одно поколение, не
        // полная пересортировка); порядок обязан остаться верным.
        let mut rows: Vec<R> = (0..10_i32).map(|i| R(i, format!("s{i}"))).collect();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        let n1 = c.rebuilds.get();
        rows.push(R(-1, "s100".into()));
        let v = c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        assert_eq!(v.get(0), Some(10), "новая строка встала по порядку");
        assert_eq!(c.rebuilds.get(), n1 + 1, "одно поколение индекса");
    }

    #[test]
    fn taken_view_forces_rebuild_if_not_restored() {
        let rows = data();
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "a", None, false, None);
        let _lost = c.take_view(); // «паника» между take и restore
        assert_eq!(c.ensure(&rows, &(), 0, "a", None, false, None).len(), 4);
    }

    #[test]
    fn external_flag_is_part_of_key() {
        let rows = data();
        let mut c = IndexCache::default();
        let v = collect(c.ensure(&rows, &(), 0, "", Some((0, true)), true, None));
        assert_eq!(v, vec![0, 1, 2, 3, 4], "внешняя — порядок источника");
        let v = collect(c.ensure(&rows, &(), 0, "", Some((0, true)), false, None));
        assert_eq!(v, vec![1, 2, 0, 4, 3], "стала внутренней — пересобрали");
    }

    #[test]
    fn total_cmp_float_sort_with_nan_does_not_panic() {
        // Контракт `compare` — полный порядок. Для f64 это `total_cmp`
        // (NaN — в конце), а не `partial_cmp().unwrap()`.
        struct F(f64);
        impl TableRow for F {
            fn cell(&self, _c: usize, _o: &mut String) {}
            fn compare(&self, o: &Self, _c: usize) -> Ordering {
                self.0.total_cmp(&o.0)
            }
            fn matches(&self, _s: &str) -> bool {
                true
            }
        }
        let rows: Vec<F> = (0..200)
            .map(|i| {
                F(if i % 7 == 0 {
                    f64::NAN
                } else {
                    f64::from(100 - i)
                })
            })
            .collect();
        let mut c = IndexCache::default();
        let v = collect(c.ensure(&rows, &(), 0, "", Some((0, true)), false, None));
        let vals: Vec<f64> = v.iter().map(|&i| rows[i].0).collect();
        let first_nan = vals.iter().position(|x| x.is_nan()).unwrap();
        assert!(vals[first_nan..].iter().all(|x| x.is_nan()), "NaN в хвосте");
        assert!(vals[..first_nan].windows(2).all(|w| w[0] <= w[1]));
    }
}

#[cfg(test)]
mod perf_harness {
    use super::*;
    use crate::api::TableRow;
    use std::time::Instant;

    struct W(u64);
    impl TableRow for W {
        fn cell(&self, _c: usize, _o: &mut String) {}
        fn compare(&self, o: &Self, _c: usize) -> std::cmp::Ordering {
            self.0.cmp(&o.0)
        }
        fn matches(&self, _s: &str) -> bool {
            self.0.is_multiple_of(2)
        }
    }

    /// `cargo test -p egui-vtable --release --lib perf_harness -- --ignored --nocapture`
    #[test]
    #[ignore = "замер, запускать вручную в release"]
    fn append_cost_at_one_million_rows() {
        const N: u64 = 1_000_000;
        const DELTA: u64 = 100;
        let weight = |i: u64| i.wrapping_mul(2_654_435_761) % 1_000_003;
        let mut rows: Vec<W> = (0..N).map(|i| W(weight(i))).collect();

        // Сортировка: Δ=100 в миллион — слияние против полной пересборки.
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        let t = Instant::now();
        for step in 0..20 {
            let base = N + step * DELTA;
            rows.extend((base..base + DELTA).map(|i| W(weight(i))));
            c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        }
        let merge = t.elapsed() / 20;
        let t = Instant::now();
        for _ in 0..3 {
            c.invalidate();
            c.ensure(&rows, &(), 0, "", Some((0, true)), false, None);
        }
        let full = t.elapsed() / 3;
        eprintln!("sorted append Δ={DELTA}: merge {merge:?} vs full re-sort {full:?}");

        // Новая версия строк: ничего, одна строка, 1 % строк.
        let mut version = 1;
        for changed in [0, 1, N as usize / 100] {
            let t = Instant::now();
            for _ in 0..5 {
                for k in 0..changed {
                    let i = (k * 97) % rows.len();
                    rows[i] = W(weight(rows[i].0 + 11));
                }
                version += 1;
                c.ensure(&rows, &(), version, "", Some((0, true)), false, None);
            }
            eprintln!("new version, {changed} rows changed: {:?}", t.elapsed() / 5);
        }

        // Фильтр: хвост по `get` против `iter().skip(old)`.
        let mut c = IndexCache::default();
        c.ensure(&rows, &(), 0, "x", None, false, None);
        let old = rows.len();
        rows.extend((0..DELTA).map(W));
        let t = Instant::now();
        c.ensure(&rows, &(), 0, "x", None, false, None);
        let tail = t.elapsed();
        let t = Instant::now();
        let mut kept = 0usize;
        for (k, r) in crate::TableSource::iter(&rows).enumerate().skip(old) {
            kept += usize::from(TableRow::matches(r, "x") && k > 0);
        }
        let skip = t.elapsed();
        eprintln!("filtered append Δ={DELTA}: get-tail {tail:?} vs iter().skip {skip:?} ({kept})");
    }
}
