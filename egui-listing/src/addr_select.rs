//! Выделение строк по адресам: чтение (`selected_address_ranges`) и запись
//! (`select_addresses`) для хоста, который говорит с листингом адресами, а не
//! индексами строк (агент в GUI, синхронизация с другими панелями).
//!
//! Чтение работает по построенным строкам: адрес есть только у строк с
//! адресом, а у заглушек несобранных чанков его нет. Источник сообщает о них
//! через [`ListingSource::lines_built`]; пока такие строки есть в выделении,
//! чтение возвращает [`SelectionUnresolved`] (с адресами остальных отрезков),
//! и хост отдаёт, например, адрес курсора.
//!
//! Запись не требует построенных строк: диапазон, чьи концы источник ещё не
//! находит по адресу, ждёт и применяется, когда источник сменит версию
//! (пришёл чанк) — как `goto_address` ждёт строки. Ожидание событийное:
//! повторная попытка только при новой версии источника, не каждый кадр.
//! Ждут только пока в источнике есть несобранные строки
//! ([`ListingSource::lines_built`] `false`); у полностью собранного источника
//! диапазон, к которому нет ни одной адресной строки, отбрасывается.
//!
//! Допущение обоих направлений: внутри отрезка адреса строк растут вместе с
//! порядком строк. Псевдокод `LineKind::Text` (C и т. п.) может нарушать его;
//! тогда чтение берёт минимум/максимум по первой и последней адресной строке
//! отрезка, а запись (двоичный поиск строк по адресу, O(log n) построений)
//! даёт приблизительный результат. Выходные диапазоны чтения отсортированы и
//! слиты: пересекающиеся и соседние объединяются в один.

use crate::builder::LineBuilder;
use crate::config::{ListingConfig, Selection};
use crate::events::ListingEvents;
use crate::source::ListingSource;
use crate::state::ListingState;
use crate::types::Line;
use std::ops::Range;

/// Сколько строк внутри отрезка просматривается в поисках ближайшей строки с
/// адресом (с каждого конца).
const SCAN_LINES: usize = 4096;
/// Сколько строк за пределами отрезка просматривается, если внутри адресов нет.
const OUTSIDE_LINES: usize = 256;
/// На сколько адресов от конца диапазона допускается «дыра» (выравнивание,
/// середина данных) при поиске строки по адресу.
const GAP_PROBES: u64 = 16;
/// Окно поиска ближайшей адресной строки при двоичном поиске по адресу и при
/// определении следующей строки для конца диапазона.
const NEAR_LINES: usize = 64;

/// Выделение уходит в строки, чьи адреса ещё не известны (несобранные чанки).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionUnresolved {
    /// Отрезки выделения (индексы строк), для которых источник ответил
    /// [`ListingSource::lines_built`] `false`.
    pub lines: Vec<Range<usize>>,
    /// Адреса остальных (построенных) отрезков — их можно использовать как есть.
    pub resolved: Vec<Range<u64>>,
}

impl std::fmt::Display for SelectionUnresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "выделение затрагивает несобранные строки ({} отрезков)",
            self.lines.len()
        )
    }
}

impl std::error::Error for SelectionUnresolved {}

/// Запрос `select_addresses`, ожидающий строк источника.
#[derive(Clone, Debug)]
pub(crate) struct PendingSelect {
    ranges: Vec<Range<u64>>,
    scroll: bool,
    /// Хотя бы часть уже применена: поздние отрезки добавляются к выделению.
    applied: bool,
    scrolled: bool,
    /// Поколение выделения после нашей записи: чужая правка отменяет ожидание.
    /// Собственный перенос выделения при смене версии поколение двигает, но
    /// запрос идёт следом ([`resync_pending`]).
    generation: u64,
    tried_version: Option<u64>,
}

/// Запрос ещё в ногу с выделением (никто, кроме виджета, его не менял).
pub(crate) fn pending_in_sync(state: &ListingState) -> bool {
    state
        .pending_select
        .as_ref()
        .is_some_and(|p| p.generation == state.selection.generation())
}

/// Виджет сам переписал выделение (перенос по адресам при новой версии,
/// отбраковка за границей): запрос не считает это правкой пользователя.
pub(crate) fn resync_pending(state: &mut ListingState) {
    let generation = state.selection.generation();
    if let Some(p) = state.pending_select.as_mut() {
        p.generation = generation;
    }
}

/// Адрес строки и, если строку пришлось строить, число её байт.
#[derive(Clone, Copy)]
struct Probe {
    addr: u64,
    bytes: Option<usize>,
}

/// Адрес строки: дешёвый путь источника, иначе построение в `scratch`.
fn probe(source: &dyn ListingSource, index: usize, scratch: &mut Line) -> Option<Probe> {
    match source.mark_address(index) {
        crate::types::MarkAddress::At(addr) => return Some(Probe { addr, bytes: None }),
        crate::types::MarkAddress::NoAddress => return None,
        crate::types::MarkAddress::Unknown => {}
    }
    let mut b = LineBuilder::new(scratch);
    source.build_line(index, &mut b);
    drop(b);
    scratch.address.map(|addr| Probe {
        addr,
        bytes: Some(scratch.bytes.len()),
    })
}

/// Размер строки в адресах и признак «точный» (`line_size` источника).
fn size_of(source: &dyn ListingSource, index: usize, p: Probe, scratch: &mut Line) -> (u64, bool) {
    if let Some(size) = source.line_size(index) {
        return (size.max(1), true);
    }
    let len = p.bytes.unwrap_or_else(|| {
        let mut b = LineBuilder::new(scratch);
        source.build_line(index, &mut b);
        drop(b);
        scratch.bytes.len()
    });
    ((len as u64).max(1), false)
}

/// Конец строки: `адрес + размер`; при неизвестном размере (`line_size`
/// `None`) режется адресом ближайшей следующей адресной строки.
fn end_of(source: &dyn ListingSource, index: usize, p: Probe, n: usize, scratch: &mut Line) -> u64 {
    let (size, exact) = size_of(source, index, p, scratch);
    let mut end = p.addr.saturating_add(size);
    if !exact {
        let next = (index + 1..n.min(index + 1 + NEAR_LINES))
            .find_map(|j| probe(source, j, scratch).filter(|q| q.addr > p.addr));
        if let Some(q) = next {
            end = end.min(q.addr);
        }
    }
    end
}

/// Первая адресная строка из `from..to` (не дальше [`NEAR_LINES`]).
fn next_addressed(
    source: &dyn ListingSource,
    from: usize,
    to: usize,
    scratch: &mut Line,
) -> Option<(usize, Probe)> {
    (from..to.min(from.saturating_add(NEAR_LINES)))
        .find_map(|i| probe(source, i, scratch).map(|p| (i, p)))
}

/// Последняя адресная строка из `..before` (не дальше [`NEAR_LINES`]).
fn prev_addressed(
    source: &dyn ListingSource,
    before: usize,
    scratch: &mut Line,
) -> Option<(usize, Probe)> {
    (before.saturating_sub(NEAR_LINES)..before)
        .rev()
        .find_map(|i| probe(source, i, scratch).map(|p| (i, p)))
}

/// Адреса отрезка строк `run`: от первой до последней строки с адресом
/// (у строк без адреса — ближайшие адресные), конец — после последнего байта.
///
/// Если в окне с одного конца адресных строк нет, берётся находка с другого;
/// за пределы отрезка смотрим, только когда в нём адресов нет совсем (тогда —
/// строка сразу после отрезка, иначе перед ним).
fn run_addresses(
    source: &dyn ListingSource,
    run: &Range<usize>,
    n: usize,
    scratch: &mut Line,
) -> Option<Range<u64>> {
    let inside_end = run.end.min(run.start.saturating_add(SCAN_LINES));
    let head = (run.start..inside_end).find_map(|i| probe(source, i, scratch).map(|p| (i, p)));
    let inside_start = run.end.saturating_sub(SCAN_LINES).max(run.start);
    // Совпавшую с первой строку не строим второй раз.
    let tail = (inside_start..run.end).rev().find_map(|i| match head {
        Some((h, p)) if h == i => Some((i, p)),
        _ => probe(source, i, scratch).map(|p| (i, p)),
    });
    let (f, l) = match (head, tail) {
        (Some(f), Some(l)) => (f, l),
        (Some(x), None) | (None, Some(x)) => (x, x),
        (None, None) => {
            let mut after = run.end..run.end.saturating_add(OUTSIDE_LINES).min(n);
            let before = run.start.saturating_sub(OUTSIDE_LINES)..run.start;
            let x = after
                .find_map(|i| probe(source, i, scratch).map(|p| (i, p)))
                .or_else(|| {
                    before
                        .rev()
                        .find_map(|i| probe(source, i, scratch).map(|p| (i, p)))
                })?;
            (x, x)
        }
    };
    let start = f.1.addr.min(l.1.addr);
    let mut end = end_of(source, l.0, l.1, n, scratch);
    if f.0 != l.0 {
        end = end.max(end_of(source, f.0, f.1, n, scratch));
    }
    (start < end).then_some(start..end)
}

/// Отсортировать и слить пересекающиеся и соседние диапазоны.
fn merge_ranges(mut v: Vec<Range<u64>>) -> Vec<Range<u64>> {
    v.retain(|r| !r.is_empty());
    v.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<u64>> = Vec::with_capacity(v.len());
    for r in v {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// Результат поиска строк по адресам.
#[derive(Debug, PartialEq, Eq)]
enum Resolved {
    Rows(Range<usize>),
    /// Строк ещё нет: ждать новой версии источника.
    Wait,
    /// Источник собран целиком, адресных строк в диапазоне нет: отбросить.
    Never,
}

/// Индекс первой строки, адрес которой не меньше `target` (двоичный поиск
/// по адресным строкам; строки без адреса пропускаются ближайшей адресной).
fn lower_bound(source: &dyn ListingSource, n: usize, target: u64, scratch: &mut Line) -> usize {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match next_addressed(source, mid, hi, scratch) {
            Some((j, p)) if p.addr < target => lo = j + 1,
            Some(_) => hi = mid,
            None => lo = (mid + NEAR_LINES).min(hi).max(mid + 1),
        }
    }
    lo
}

/// Строки, покрывающие адреса `r`. Быстрый путь — `find_by_address` с допуском
/// [`GAP_PROBES`] адресов от края. Не нашлось: пока в источнике есть
/// несобранные строки — ждать; иначе двоичный поиск по адресным строкам
/// (O(log n) построений): конец внутри длинной строки данных и «дыры» шире
/// допуска разрешаются, диапазон без строк отбрасывается.
fn resolve_range(
    source: &dyn ListingSource,
    r: &Range<u64>,
    n: usize,
    scratch: &mut Line,
) -> Resolved {
    if r.is_empty() || n == 0 {
        return Resolved::Never;
    }
    let lo = (0..GAP_PROBES).find_map(|d| {
        let a = r.start.checked_add(d).filter(|&a| a < r.end)?;
        source.find_by_address(a).filter(|&l| l < n)
    });
    let hi = (0..GAP_PROBES).find_map(|d| {
        let a = (r.end - 1).checked_sub(d).filter(|&a| a >= r.start)?;
        source.find_by_address(a).filter(|&l| l < n)
    });
    if let (Some(lo), Some(hi)) = (lo, hi) {
        return Resolved::Rows(lo.min(hi)..lo.max(hi) + 1);
    }
    if !source.lines_built(0..n) {
        return Resolved::Wait;
    }
    // Последняя адресная строка с адресом < r.end.
    let upper = lower_bound(source, n, r.end, scratch);
    let Some((h, hp)) = prev_addressed(source, upper, scratch) else {
        return Resolved::Never;
    };
    if hp.addr < r.start {
        // Только строка до диапазона: годится, если её байты доходят до него.
        let (size, _) = size_of(source, h, hp, scratch);
        return if hp.addr.saturating_add(size) > r.start {
            Resolved::Rows(h..h + 1)
        } else {
            Resolved::Never
        };
    }
    // Первая адресная строка с адресом >= r.start (она не правее `h`).
    let from = lower_bound(source, n, r.start, scratch);
    let (mut first, fp) = next_addressed(source, from, n, scratch)
        .filter(|&(i, _)| i <= h)
        .unwrap_or((h, hp));
    // Начало диапазона внутри предыдущей (длинной) строки.
    if fp.addr > r.start
        && let Some((pi, pp)) = prev_addressed(source, first, scratch)
    {
        let (size, _) = size_of(source, pi, pp, scratch);
        if pp.addr < r.start && pp.addr.saturating_add(size) > r.start {
            first = pi;
        }
    }
    Resolved::Rows(first..h + 1)
}

impl ListingState {
    /// Выделение строк в адресах: по отрезку на каждый сплошной отрезок
    /// выделения (от первой до последней строки с адресом, конец — после
    /// последнего байта). Строки без адреса (заголовки, пустые) берут
    /// ближайшие адресные. Не меняет состояние.
    ///
    /// `Err`, если источник сообщает ([`ListingSource::lines_built`]) о
    /// несобранных строках в выделении: границы неизвестны, хост отдаёт
    /// курсор ([`Self::cursor_address`]); адреса остальных отрезков — в
    /// [`SelectionUnresolved::resolved`]. Строится O(1) строк на отрезок
    /// (поиск ближайшей адресной ограничен), независимо от размера выделения.
    pub fn selected_address_ranges(
        &self,
        source: &dyn ListingSource,
    ) -> Result<Vec<Range<u64>>, SelectionUnresolved> {
        let n = source.line_count();
        let mut scratch = Line::default();
        let mut resolved = Vec::new();
        let mut lines = Vec::new();
        for run in self.selection.ranges() {
            let run = run.start.min(n)..run.end.min(n);
            if run.is_empty() {
                continue;
            }
            if !source.lines_built(run.clone()) {
                lines.push(run);
            } else if let Some(r) = run_addresses(source, &run, n, &mut scratch) {
                resolved.push(r);
            }
        }
        let resolved = merge_ranges(resolved);
        if lines.is_empty() {
            Ok(resolved)
        } else {
            Err(SelectionUnresolved { lines, resolved })
        }
    }

    /// Выделить строки, покрывающие адреса `ranges` (полуоткрытые), на
    /// следующем кадре. Заменяет текущее выделение, когда хоть один отрезок
    /// найден; отрезки, строк которых ещё нет (несобранный чанк), добавляются,
    /// когда источник сменит версию. `scroll` — показать первую выделенную
    /// строку, если она вне окна (курсор не меняется). Пустой список очищает
    /// выделение. Правка выделения пользователем отменяет ожидание
    /// ([`Self::cancel_select_addresses`]). При `Selection::None` ничего не
    /// делает, при `Selection::Single` выделяется первая строка.
    pub fn select_addresses(&mut self, ranges: impl IntoIterator<Item = Range<u64>>, scroll: bool) {
        self.pending_select = Some(PendingSelect {
            ranges: ranges.into_iter().filter(|r| !r.is_empty()).collect(),
            scroll,
            applied: false,
            scrolled: false,
            generation: self.selection.generation(),
            tried_version: None,
        });
    }

    /// Есть ли отрезки `select_addresses`, ещё ждущие строк источника.
    #[must_use]
    pub fn has_pending_address_selection(&self) -> bool {
        self.pending_select.is_some()
    }

    /// Отменить ожидающие отрезки `select_addresses` (уже выделенное остаётся).
    pub fn cancel_select_addresses(&mut self) {
        self.pending_select = None;
    }
}

/// Исполнить `select_addresses` в `listing()`: на первом кадре и затем только
/// при смене версии источника.
pub(crate) fn apply_pending(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let Some(mut p) = state.pending_select.take() else {
        return;
    };
    // Пользователь (или хост) сам поменял выделение — запрос устарел. Проверка
    // раньше «версия не менялась»: ожидание гаснет сразу после правки.
    if cfg.selection == Selection::None || state.selection.generation() != p.generation {
        return;
    }
    let version = source.version();
    if p.tried_version == Some(version) {
        state.pending_select = Some(p);
        return;
    }
    p.tried_version = Some(version);
    let n = source.line_count();
    let mut scratch = Line::default();
    let had_ranges = !p.ranges.is_empty();
    let mut runs = Vec::new();
    let mut rest = Vec::new();
    for r in std::mem::take(&mut p.ranges) {
        match resolve_range(source, &r, n, &mut scratch) {
            Resolved::Rows(run) => runs.push(run),
            Resolved::Wait => rest.push(r),
            Resolved::Never => {}
        }
    }
    if runs.is_empty() && had_ranges {
        // Ничего не нашли: выделение не трогаем; ждём, если есть чего.
        if !rest.is_empty() {
            p.ranges = rest;
            state.pending_select = Some(p);
        }
        return;
    }
    if cfg.selection == Selection::Single {
        runs.truncate(1);
        if let Some(run) = runs.first_mut() {
            run.end = run.start + 1;
        }
        rest.clear();
    }
    let first_line = runs.iter().map(|r| r.start).min();
    let mut all: Vec<Range<usize>> = if p.applied {
        state.selection.ranges().collect()
    } else {
        Vec::new()
    };
    all.extend(runs);
    let changed = state.selection.replace_ranges(all);
    if changed {
        events.selection_changed = true;
        state.char_selection_origin = None;
        state.char_sel = None;
    }
    p.applied = true;
    p.generation = state.selection.generation();
    if p.scroll
        && !p.scrolled
        && let Some(line) = first_line
    {
        p.scrolled = true;
        state.pending_reveal = Some(line);
    }
    if !rest.is_empty() {
        p.ranges = rest;
        state.pending_select = Some(p);
    }
}

#[cfg(test)]
#[allow(
    clippy::single_range_in_vec_init,
    reason = "ожидаемые значения — массивы `Range`"
)]
mod tests {
    use super::*;
    use crate::types::LineKind;
    use std::cell::Cell;

    /// Строка тестового источника.
    #[derive(Clone)]
    struct Row {
        addr: Option<u64>,
        bytes: usize,
        size: Option<u64>,
    }

    fn row(addr: u64, bytes: usize) -> Row {
        Row {
            addr: Some(addr),
            bytes,
            size: None,
        }
    }

    fn header() -> Row {
        Row {
            addr: None,
            bytes: 0,
            size: None,
        }
    }

    struct Rows {
        rows: Vec<Row>,
        built: Cell<bool>,
        builds: Cell<usize>,
        sizes: bool,
    }

    impl Rows {
        fn new(rows: Vec<Row>) -> Self {
            Self {
                rows,
                built: Cell::new(true),
                builds: Cell::new(0),
                sizes: false,
            }
        }
    }

    impl ListingSource for Rows {
        fn line_count(&self) -> usize {
            self.rows.len()
        }
        fn version(&self) -> u64 {
            1
        }
        fn lines_built(&self, _: Range<usize>) -> bool {
            self.built.get()
        }
        fn line_size(&self, i: usize) -> Option<u64> {
            self.sizes.then(|| self.rows[i].size).flatten()
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            self.builds.set(self.builds.get() + 1);
            let r = &self.rows[i];
            match r.addr {
                Some(a) => {
                    out.address(a).bytes(&vec![0x90; r.bytes]);
                }
                None => {
                    out.kind(LineKind::Comment).comment("h");
                }
            }
        }
        // Строгое совпадение с адресом начала строки (хрупкий источник).
        fn find_by_address(&self, a: u64) -> Option<usize> {
            self.rows.iter().position(|r| r.addr == Some(a))
        }
    }

    fn runs(src: &Rows, run: Range<usize>) -> Option<Range<u64>> {
        run_addresses(src, &run, src.rows.len(), &mut Line::default())
    }

    fn resolve(src: &Rows, r: Range<u64>) -> Resolved {
        resolve_range(src, &r, src.rows.len(), &mut Line::default())
    }

    #[test]
    fn merge_ranges_sorts_and_joins_overlapping_and_adjacent() {
        assert_eq!(
            merge_ranges(vec![10..20, 0..5, 5..8, 15..30, 40..41, 40..41, 50..50]),
            vec![0..8, 10..30, 40..41]
        );
    }

    #[test]
    fn selected_ranges_merge_overlap_from_non_monotone_rows() {
        // Строки 0 и 2 перекрываются по адресам (псевдокод): один диапазон.
        let src = Rows::new(vec![row(0x100, 8), row(0x500, 4), row(0x104, 8)]);
        let mut st = ListingState::new();
        st.selection.replace_ranges([0..1, 2..3]);
        assert_eq!(
            st.selected_address_ranges(&src).unwrap(),
            vec![0x100..0x10c]
        );
    }

    #[test]
    fn header_only_run_prefers_row_after_then_before() {
        let src = Rows::new(vec![row(0x100, 4), header(), row(0x104, 4)]);
        assert_eq!(runs(&src, 1..2), Some(0x104..0x108));
        let src = Rows::new(vec![row(0x100, 4), header()]);
        assert_eq!(runs(&src, 1..2), Some(0x100..0x104));
        let src = Rows::new(vec![header(), header()]);
        assert_eq!(runs(&src, 0..2), None);
    }

    #[test]
    fn run_with_empty_tail_window_falls_back_to_first_not_outside() {
        // Адрес только у первой строки; хвостовое окно (4096 строк) пусто.
        let mut rows = vec![row(0x500, 4)];
        rows.extend((0..9000).map(|_| header()));
        rows.push(row(0x9000, 4));
        let src = Rows::new(rows);
        // Отрезок 1..9001: адресов внутри нет — следующая за ним (0x9000).
        assert_eq!(runs(&src, 1..9001), Some(0x9000..0x9004));
        // Отрезок 0..9001: первая найдена, хвост пуст — остаёмся на первой,
        // а не уходим за отрезок.
        assert_eq!(runs(&src, 0..9001), Some(0x500..0x504));
    }

    #[test]
    fn unknown_size_end_is_capped_by_next_row_and_line_size_wins() {
        // Байтов 16 (окно), реально строка занимает 8.
        let mut src = Rows::new(vec![row(0x100, 16), row(0x108, 4)]);
        assert_eq!(runs(&src, 0..1), Some(0x100..0x108));
        // Последняя строка — по байтам.
        assert_eq!(runs(&src, 1..2), Some(0x108..0x10c));
        // Источник знает размер: он и берётся.
        src.sizes = true;
        src.rows[0].size = Some(64);
        assert_eq!(runs(&src, 0..1), Some(0x100..0x140));
    }

    #[test]
    fn single_row_run_is_built_once() {
        let src = Rows::new(vec![row(0x100, 4)]);
        assert_eq!(runs(&src, 0..1), Some(0x100..0x104));
        assert_eq!(src.builds.get(), 1);
    }

    #[test]
    fn resolve_waits_only_while_rows_are_unbuilt() {
        let src = Rows::new(vec![row(0x100, 4), row(0x200, 4)]);
        // Диапазон целиком в «дыре» шире допуска.
        assert_eq!(resolve(&src, 0x120..0x1f0), Resolved::Never);
        src.built.set(false);
        assert_eq!(resolve(&src, 0x120..0x1f0), Resolved::Wait);
    }

    #[test]
    fn resolve_handles_padding_ends_and_data_line_ends() {
        let src = Rows::new(vec![row(0x100, 4), row(0x200, 4), row(0x300, 4)]);
        // Концы в «дырах» шире допуска: ближайшие внутри диапазона строки.
        assert_eq!(resolve(&src, 0xe0..0x2f0), Resolved::Rows(0..2));
        // Конец внутри длинной строки данных (bytes — окно в 16).
        let data = Rows::new(vec![row(0x100, 16), row(0x140, 4)]);
        assert_eq!(resolve(&data, 0x100..0x130), Resolved::Rows(0..1));
        // Начало внутри длинной строки: без размера строка не покрывает.
        assert_eq!(resolve(&data, 0x120..0x144), Resolved::Rows(1..2));
        let mut sized = Rows::new(vec![row(0x100, 16), row(0x140, 4)]);
        sized.sizes = true;
        sized.rows[0].size = Some(64);
        assert_eq!(resolve(&sized, 0x120..0x144), Resolved::Rows(0..2));
    }

    #[test]
    fn resolve_binary_search_builds_log_rows() {
        let rows = (0..4096u64).map(|i| row(0x1000 + i * 0x20, 4)).collect();
        let src = Rows::new(rows);
        // Концы не на границах строк и дальше допуска.
        let r = 0x1000 + 1000 * 0x20 + 8..0x1000 + 3000 * 0x20 + 8;
        assert_eq!(resolve(&src, r), Resolved::Rows(1001..3001));
        assert!(src.builds.get() < 400, "построено {}", src.builds.get());
    }

    fn pending(src: &Rows, st: &mut ListingState, ranges: Vec<Range<u64>>) {
        st.select_addresses(ranges, false);
        let mut ev = ListingEvents::default();
        apply_pending(src, &ListingConfig::default(), st, &mut ev);
    }

    #[test]
    fn unresolvable_range_is_dropped_and_keeps_selection() {
        let src = Rows::new(vec![row(0x100, 4), row(0x200, 4)]);
        let mut st = ListingState::new();
        st.selection.single(1);
        pending(&src, &mut st, vec![0x120..0x1f0]);
        assert!(!st.has_pending_address_selection());
        assert_eq!(st.selection.ranges().collect::<Vec<_>>(), vec![1..2]);
        // Не собран — ждёт.
        src.built.set(false);
        pending(&src, &mut st, vec![0x120..0x1f0]);
        assert!(st.has_pending_address_selection());
    }

    #[test]
    fn dropped_range_next_to_found_one_does_not_wait() {
        let src = Rows::new(vec![row(0x100, 4), row(0x200, 4)]);
        let mut st = ListingState::new();
        pending(&src, &mut st, vec![0x200..0x204, 0x120..0x1f0]);
        assert!(!st.has_pending_address_selection());
        assert_eq!(st.selection.ranges().collect::<Vec<_>>(), vec![1..2]);
    }

    #[test]
    fn user_edit_clears_pending_even_on_same_version() {
        let src = Rows::new(vec![row(0x100, 4), row(0x200, 4)]);
        src.built.set(false);
        let mut st = ListingState::new();
        pending(&src, &mut st, vec![0x120..0x1f0]);
        assert!(st.has_pending_address_selection());
        st.selection.single(0);
        let mut ev = ListingEvents::default();
        apply_pending(&src, &ListingConfig::default(), &mut st, &mut ev);
        assert!(!st.has_pending_address_selection());
    }
}
