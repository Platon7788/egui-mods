//! Карта строк режима `HexConfig::collapse_holes`: какие строки сетки
//! `адрес / bpr` показываются и где между ними стоят строки-разделители.
//!
//! Работа в два слоя.
//!
//! 1. [`RegionScan`] — читаемые отрезки источника (`next_readable` и
//!    `readable_end` у [`HexSource`]). Обход касается источника (для
//!    `VirtualQueryEx`-источников это системные вызовы), поэтому он идёт
//!    **порциями** по бюджету вызовов и времени на кадр, а результат живёт
//!    под ключом `(len, base, holes_version)`: смена `version()` данных и
//!    смена `bpr` источник заново не обходят.
//! 2. [`RowMap::from_ranges`] — серии подряд идущих строк сетки по готовым
//!    отрезкам; чистый CPU, O(отрезков). Пересобирается при смене `bpr`.
//!
//! Между сериями — по одной строке-разделителю с размером пропуска. Адреса
//! остаются настоящими: сетка строк не сдвигается, пропадают только строки,
//! не содержащие ни одного читаемого байта. Все пересчёты строка ↔
//! дисплейная строка — бинарный поиск по сериям, O(log серий).

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::source::HexSource;

/// Предел числа читаемых отрезков: дальше сжатие отключается (источник,
/// нарезанный на миллионы кусков, не выигрывает от разделителей).
const MAX_RANGES: usize = 1 << 20;
/// Предел вызовов источника на один обход: больше — сжатие отключается.
const MAX_CALLS: u64 = 1 << 21;
/// Вызовов источника за кадр.
pub(crate) const STEP_CALLS: usize = 4096;
/// Время обхода за кадр.
pub(crate) const STEP_TIME: Duration = Duration::from_millis(3);
/// Сколько раз источник может дать бессмысленный ответ
/// (`readable_end <= offset`, `next_readable <= offset` при нечитаемом
/// байте), прежде чем сжатие отключится.
const MAX_BAD_ANSWERS: u32 = 1024;
/// Шаг при бессмысленном ответе — страница.
const PAGE: u64 = 4096;

/// Ключ обхода: что обязано поменяться, чтобы читаемые отрезки считались
/// устаревшими.
pub(crate) type ScanKey = (u64, u64, u64);

/// Состояние обхода.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum ScanState {
    /// Идёт, продолжается в следующем кадре.
    Building,
    /// Готов: `ranges` полны.
    Done,
    /// Сдались (слишком много отрезков/вызовов, источник отвечает
    /// бессмыслицей): сжатия не будет.
    GaveUp,
}

/// Читаемые отрезки источника, собираемые порциями.
#[derive(Clone, Debug)]
pub(crate) struct RegionScan {
    pub key: ScanKey,
    ranges: Vec<Range<u64>>,
    off: u64,
    calls: u64,
    bad: u32,
    state: ScanState,
    /// О `GaveUp` уже сообщили событием.
    pub reported: bool,
}

impl RegionScan {
    pub(crate) fn new(key: ScanKey) -> Self {
        Self {
            key,
            ranges: Vec::new(),
            off: 0,
            calls: 0,
            bad: 0,
            state: ScanState::Building,
            reported: false,
        }
    }

    pub(crate) fn state(&self) -> ScanState {
        self.state
    }

    pub(crate) fn ranges(&self) -> &[Range<u64>] {
        &self.ranges
    }

    fn push(&mut self, r: Range<u64>) {
        match self.ranges.last_mut() {
            // Смежные/перекрывающиеся склеиваем: так 1-байтовые ответы
            // `readable_end` не раздувают список.
            Some(last) if last.end >= r.start => last.end = last.end.max(r.end),
            _ => {
                if self.ranges.len() >= MAX_RANGES {
                    self.state = ScanState::GaveUp;
                } else {
                    self.ranges.push(r);
                }
            }
        }
    }

    fn bad_answer(&mut self) {
        self.bad += 1;
        if self.bad > MAX_BAD_ANSWERS {
            self.state = ScanState::GaveUp;
        }
    }

    /// Продвинуть обход: не больше `max_calls` вызовов источника и до
    /// `deadline` (проверяется каждые 32 вызова; один шаг делается всегда,
    /// иначе нулевой бюджет не двигал бы обход).
    pub(crate) fn step(
        &mut self,
        source: &dyn HexSource,
        max_calls: usize,
        deadline: Option<Instant>,
    ) {
        if self.state != ScanState::Building {
            return;
        }
        let len = source.len();
        let mut probe = [0u8; 1];
        let mut n = 0usize;
        while self.off < len && self.state == ScanState::Building {
            if n >= max_calls
                || (n > 0 && n.is_multiple_of(32) && deadline.is_some_and(|d| Instant::now() >= d))
            {
                return;
            }
            if self.calls >= MAX_CALLS {
                self.state = ScanState::GaveUp;
                return;
            }
            let off = self.off;
            n += 1;
            self.calls += 1;
            if source.read(off, &mut probe) == 0 {
                // Дырка: до следующего читаемого.
                n += 1;
                self.calls += 1;
                match source.next_readable(off) {
                    Some(next) if next > off => self.off = next.min(len),
                    // «Не дальше текущего» при нечитаемом байте: источник не
                    // знает границ дырок (или читаемое вдруг не читается).
                    // Продолжаем по концу отрезка/странице, байты — дырка.
                    Some(_) => {
                        self.bad_answer();
                        n += 1;
                        self.calls += 1;
                        let step = source
                            .readable_end(off)
                            .filter(|&e| e > off)
                            .unwrap_or_else(|| next_page(off));
                        self.off = step.min(len);
                    }
                    None => self.off = len,
                }
                continue;
            }
            n += 1;
            self.calls += 1;
            let end = match source.readable_end(off) {
                Some(e) if e > off => e.min(len),
                // Конец отрезка не дальше начала — противоречие самому
                // чтению: считаем отрезок до границы страницы, а не
                // 1 байт (иначе обход — по вызову на байт).
                Some(_) => {
                    self.bad_answer();
                    next_page(off).min(len)
                }
                None => len,
            };
            self.push(off..end);
            self.off = end;
        }
        if self.state == ScanState::Building {
            self.state = ScanState::Done;
        }
    }
}

/// Следующая граница страницы строго после `off`.
fn next_page(off: u64) -> u64 {
    (off / PAGE).saturating_add(1).saturating_mul(PAGE)
}

/// Серия подряд идущих строк сетки.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Run {
    /// Первая строка сетки.
    pub g0: u64,
    /// Число строк.
    pub rows: u64,
    /// Дисплейная строка первой строки серии.
    pub d0: u64,
    /// Первый читаемый байт серии.
    pub lo: u64,
    /// Конец последнего читаемого отрезка серии (исключительно).
    pub hi: u64,
    /// Пропуск перед серией (смещения `[конец прошлого отрезка, начало
    /// этого)`); у первой серии — `None`.
    pub gap: Option<Range<u64>>,
}

/// Что лежит на дисплейной строке.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum RowKind {
    /// Строка данных (номер строки сетки).
    Data(u64),
    /// Разделитель перед серией с этим индексом.
    Gap(usize),
}

/// Видимый кусок: строки данных одной серии или разделитель.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Piece {
    /// Строки сетки `[g0, g1)`; дисплейная строка `g0` — `d0`.
    Rows { g0: u64, g1: u64, d0: u64 },
    /// Разделитель на дисплейной строке `row` перед серией `run`.
    Gap { row: u64, run: usize },
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct RowMap {
    pub bpr: u64,
    pub runs: Vec<Run>,
    total: u64,
}

impl RowMap {
    /// Построить карту по готовым отрезкам; `None` — сжимать нечего
    /// (читаемое — одна серия строк, начинающаяся с нуля, либо нет ни одного
    /// отрезка). Чистый CPU: источник не трогается.
    pub(crate) fn from_ranges(ranges: &[Range<u64>], bpr: usize) -> Option<Self> {
        let bpr = bpr.max(1) as u64;
        let first = ranges.first()?;
        let mut runs: Vec<Run> = Vec::new();
        let mut prev_end = first.start;
        for r in ranges {
            if r.end <= r.start {
                continue;
            }
            let r0 = r.start / bpr;
            let r1 = (r.end - 1) / bpr;
            match runs.last_mut() {
                // Тот же ряд сетки или соседний — разделитель не нужен.
                Some(last) if r0 <= last.g0 + last.rows => {
                    last.rows = last.rows.max(r1 + 1 - last.g0);
                    last.hi = last.hi.max(r.end);
                }
                _ => {
                    let d0 = runs.last().map_or(0, |l| l.d0 + l.rows + 1);
                    runs.push(Run {
                        g0: r0,
                        rows: r1 + 1 - r0,
                        d0,
                        lo: r.start,
                        hi: r.end,
                        gap: (!runs.is_empty()).then_some(prev_end..r.start),
                    });
                }
            }
            prev_end = r.end;
        }
        let last = runs.last()?;
        let total = last.d0 + last.rows;
        // Одна серия с нуля и без дыр — обычный вид.
        if runs.len() == 1 && runs[0].g0 == 0 {
            return None;
        }
        Some(Self { bpr, runs, total })
    }

    /// Обход источника до конца без бюджета + карта (тесты).
    #[cfg(test)]
    pub(crate) fn build(source: &dyn HexSource, bpr: usize) -> Option<Self> {
        let mut scan = RegionScan::new((source.len(), source.base(), 0));
        scan.step(source, usize::MAX, None);
        if scan.state() != ScanState::Done {
            return None;
        }
        Self::from_ranges(scan.ranges(), bpr)
    }

    /// Число дисплейных строк.
    pub(crate) fn total(&self) -> u64 {
        self.total
    }

    /// Дисплейная строка для строки сетки. Строка в пропуске даёт строку
    /// ближайшего разделителя (за последней серией — её последнюю строку).
    pub(crate) fn display_of(&self, grow: u64) -> u64 {
        let idx = self.runs.partition_point(|r| r.g0 <= grow);
        if idx == 0 {
            return 0;
        }
        let r = &self.runs[idx - 1];
        if grow - r.g0 < r.rows {
            r.d0 + (grow - r.g0)
        } else if let Some(next) = self.runs.get(idx) {
            next.d0 - 1
        } else {
            r.d0 + r.rows - 1
        }
    }

    /// Что показывает дисплейная строка `drow`.
    pub(crate) fn kind(&self, drow: u64) -> Option<RowKind> {
        let idx = self.runs.partition_point(|r| r.d0 <= drow);
        let r = self.runs.get(idx.checked_sub(1)?)?;
        if drow - r.d0 < r.rows {
            Some(RowKind::Data(r.g0 + (drow - r.d0)))
        } else if self.runs.get(idx).is_some_and(|n| n.d0 - 1 == drow) {
            Some(RowKind::Gap(idx))
        } else {
            None
        }
    }

    /// Строка сетки содержит данные?
    pub(crate) fn has_row(&self, grow: u64) -> bool {
        let idx = self.runs.partition_point(|r| r.g0 <= grow);
        idx > 0 && grow - self.runs[idx - 1].g0 < self.runs[idx - 1].rows
    }

    /// Разбить дисплейные строки `[first, last)` на куски.
    pub(crate) fn pieces(&self, first: u64, last: u64) -> Vec<Piece> {
        let mut out = Vec::new();
        let mut d = first;
        while d < last {
            match self.kind(d) {
                Some(RowKind::Data(g)) => {
                    let idx = self.runs.partition_point(|r| r.d0 <= d) - 1;
                    let r = &self.runs[idx];
                    let n = (last - d).min(r.d0 + r.rows - d);
                    out.push(Piece::Rows {
                        g0: g,
                        g1: g + n,
                        d0: d,
                    });
                    d += n;
                }
                Some(RowKind::Gap(run)) => {
                    out.push(Piece::Gap { row: d, run });
                    d += 1;
                }
                None => break,
            }
        }
        out
    }

    /// Ближайшие читаемые байты по сторонам строки `row` вне серий:
    /// `(последний байт предыдущей серии, первый байт следующей)` — по
    /// настоящим границам отрезков, а не по краям строк сетки.
    fn neighbours(&self, row: u64) -> (Option<u64>, Option<u64>) {
        let idx = self.runs.partition_point(|r| r.g0 <= row);
        let next = self.runs.get(idx).map(|r| r.lo);
        let prev = idx.checked_sub(1).map(|i| self.runs[i].hi - 1);
        (prev, next)
    }

    /// Конец читаемых байт серии, содержащей строку смещения `off`
    /// (`None` — строки нет в карте).
    pub(crate) fn run_end(&self, off: u64) -> Option<u64> {
        let row = off / self.bpr;
        let idx = self.runs.partition_point(|r| r.g0 <= row);
        let r = self.runs.get(idx.checked_sub(1)?)?;
        (row - r.g0 < r.rows).then_some(r.hi)
    }

    /// Привести смещение к строке с данными: в пропуске — к ближайшему
    /// читаемому байту в сторону `forward` (начало следующей серии или
    /// последний байт предыдущей), а если дальше его нет — в
    /// противоположную.
    pub(crate) fn snap_dir(&self, off: u64, forward: bool) -> u64 {
        let row = off / self.bpr;
        if self.has_row(row) {
            return off;
        }
        let (prev, next) = self.neighbours(row);
        let target = if forward {
            next.or(prev)
        } else {
            prev.or(next)
        };
        target.unwrap_or(off)
    }

    /// Ближайший к смещению читаемый байт (при равенстве — следующий).
    pub(crate) fn snap_nearest(&self, off: u64) -> u64 {
        let row = off / self.bpr;
        if self.has_row(row) {
            return off;
        }
        match self.neighbours(row) {
            (Some(p), Some(n)) => {
                if off.abs_diff(p) < off.abs_diff(n) {
                    p
                } else {
                    n
                }
            }
            (Some(p), None) => p,
            (None, Some(n)) => n,
            (None, None) => off,
        }
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // одноотрезковые источники — сами случаи тестов
mod tests {
    use super::*;

    /// Источник с набором читаемых отрезков.
    pub(crate) struct Sparse {
        pub len: u64,
        pub ranges: Vec<Range<u64>>,
    }

    impl Sparse {
        /// Отрезок, содержащий `offset` (бинарный поиск: отрезки упорядочены).
        fn at(&self, offset: u64) -> Option<&Range<u64>> {
            let i = self.ranges.partition_point(|r| r.start <= offset);
            self.ranges[..i].last().filter(|r| offset < r.end)
        }
    }

    impl HexSource for Sparse {
        fn len(&self) -> u64 {
            self.len
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            let Some(r) = self.at(offset) else { return 0 };
            let n = (r.end - offset).min(out.len() as u64) as usize;
            for (i, b) in out[..n].iter_mut().enumerate() {
                *b = (offset + i as u64) as u8;
            }
            n
        }
        fn next_readable(&self, offset: u64) -> Option<u64> {
            let i = self.ranges.partition_point(|r| r.start < offset);
            self.ranges.get(i).map(|r| r.start)
        }
        fn readable_end(&self, offset: u64) -> Option<u64> {
            self.at(offset).map(|r| r.end)
        }
    }

    fn map(ranges: Vec<Range<u64>>, len: u64, bpr: usize) -> RowMap {
        RowMap::build(&Sparse { len, ranges }, bpr).unwrap()
    }

    #[test]
    fn runs_merge_rows_and_insert_gap_rows() {
        // bpr = 16: отрезки в строках 0, 0..1 (слияние), 10, 100..101.
        let m = map(vec![0..4, 8..20, 160..170, 1600..1700], 4096, 16);
        assert_eq!(m.runs.len(), 3);
        assert_eq!((m.runs[0].g0, m.runs[0].rows, m.runs[0].d0), (0, 2, 0));
        assert_eq!((m.runs[1].g0, m.runs[1].rows, m.runs[1].d0), (10, 1, 3));
        assert_eq!((m.runs[2].g0, m.runs[2].rows, m.runs[2].d0), (100, 7, 5));
        assert_eq!(m.runs[1].gap, Some(20..160));
        assert_eq!(m.runs[2].gap, Some(170..1600));
        assert_eq!(m.total(), 12);
        assert_eq!(m.kind(2), Some(RowKind::Gap(1)));
        assert_eq!(m.kind(3), Some(RowKind::Data(10)));
        assert_eq!(m.kind(4), Some(RowKind::Gap(2)));
        assert_eq!(m.kind(5), Some(RowKind::Data(100)));
        assert_eq!(m.kind(12), None);
    }

    #[test]
    fn display_of_and_snap() {
        let m = map(vec![0..32, 160..176, 1600..1700], 4096, 16);
        assert_eq!(m.display_of(0), 0);
        assert_eq!(m.display_of(10), 3);
        // Строка 5 — в пропуске: разделитель перед серией 1.
        assert_eq!(m.display_of(5), 2);
        assert_eq!(m.display_of(1000), m.total() - 1);
        assert!(m.has_row(10) && !m.has_row(5));
        // Пропуск: вперёд — начало следующей серии, назад — конец прошлой.
        assert_eq!(m.snap_dir(5 * 16, true), 160);
        assert_eq!(m.snap_dir(5 * 16, false), 31);
        assert_eq!(m.snap_dir(170, true), 170);
        // Ближайшая: строка 3 ближе к концу первой серии, 8 — к началу второй.
        assert_eq!(m.snap_nearest(3 * 16), 31);
        assert_eq!(m.snap_nearest(8 * 16), 160);
    }

    #[test]
    fn pieces_split_at_gaps() {
        let m = map(vec![0..32, 160..176], 4096, 16);
        // Дисплей: 0,1 (данные), 2 (разделитель), 3 (данные).
        let p = m.pieces(1, 4);
        assert_eq!(
            p,
            vec![
                Piece::Rows {
                    g0: 1,
                    g1: 2,
                    d0: 1
                },
                Piece::Gap { row: 2, run: 1 },
                Piece::Rows {
                    g0: 10,
                    g1: 11,
                    d0: 3
                },
            ]
        );
        assert!(m.pieces(5, 9).is_empty());
    }

    #[test]
    fn degenerate_maps_are_none() {
        // Сплошной источник.
        assert!(
            RowMap::build(
                &Sparse {
                    len: 64,
                    ranges: vec![0..64]
                },
                16
            )
            .is_none()
        );
        // Ни одного читаемого отрезка.
        assert!(
            RowMap::build(
                &Sparse {
                    len: 64,
                    ranges: vec![]
                },
                16
            )
            .is_none()
        );
        // Источник по умолчанию: дыр не видно.
        let v: Vec<u8> = vec![1; 64];
        assert!(RowMap::build(&v, 16).is_none());
    }

    #[test]
    fn leading_hole_is_trimmed_without_separator() {
        let m = map(vec![320..340], 4096, 16);
        assert_eq!(m.runs.len(), 1);
        assert_eq!(m.total(), 2);
        assert_eq!(m.display_of(20), 0);
        assert_eq!(m.kind(0), Some(RowKind::Data(20)));
    }

    #[test]
    fn twenty_thousand_regions_build_is_linear_and_fast() {
        let ranges: Vec<Range<u64>> = (0..20_000u64)
            .map(|i| i * 0x10_0000..i * 0x10_0000 + 0x1000)
            .collect();
        let len = 20_000 * 0x10_0000;
        let t = std::time::Instant::now();
        let m = map(ranges, len, 16);
        assert!(t.elapsed().as_millis() < 2_000);
        assert_eq!(m.runs.len(), 20_000);
        assert_eq!(m.total(), 20_000 * 257 - 1);
        // Бинарный поиск.
        assert_eq!(m.display_of(12_345 * 0x10_0000 / 16), 12_345 * 257);
    }

    #[test]
    fn snap_lands_on_real_readable_bytes() {
        // Строка 16 содержит всего 5 читаемых байт (0x100..0x105); вторая
        // серия начинается не с начала строки.
        let m = map(vec![0..0x105, 0x10003..0x10100], 0x20000, 16);
        assert_eq!(m.snap_dir(0x500, false), 0x104, "не 0x10F");
        assert_eq!(m.snap_dir(0x500, true), 0x10003, "не 0x10000");
        assert_eq!(m.snap_nearest(0x600), 0x104);
        assert_eq!(m.snap_nearest(0xFF00), 0x10003);
        assert_eq!(m.run_end(0x100), Some(0x105));
        assert_eq!(m.run_end(0x10050), Some(0x10100));
        assert_eq!(m.run_end(0x500), None);
    }

    /// Источник со счётчиком вызовов; `end` задаёт ответ `readable_end`.
    struct Probe {
        len: u64,
        calls: std::cell::Cell<u64>,
        end: fn(u64) -> Option<u64>,
    }

    impl HexSource for Probe {
        fn len(&self) -> u64 {
            self.len
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            self.calls.set(self.calls.get() + 1);
            if offset >= self.len {
                return 0;
            }
            out.fill(1);
            out.len()
        }
        fn readable_end(&self, offset: u64) -> Option<u64> {
            self.calls.set(self.calls.get() + 1);
            (self.end)(offset)
        }
    }

    #[test]
    fn readable_end_not_past_offset_is_a_page_step_not_one_byte() {
        let src = Probe {
            len: 1 << 20,
            calls: std::cell::Cell::new(0),
            end: |o| Some(o),
        };
        let mut scan = RegionScan::new((src.len, 0, 0));
        scan.step(&src, usize::MAX, None);
        assert_eq!(scan.state(), ScanState::Done);
        assert_eq!(scan.ranges(), &[0..1 << 20], "смежные страницы склеены");
        // 256 страниц × (read + readable_end), а не 1 М итераций.
        assert!(src.calls.get() <= 3 * 256, "{}", src.calls.get());
    }

    #[test]
    fn endless_nonsense_gives_up_quickly() {
        let src = Probe {
            len: 1 << 40,
            calls: std::cell::Cell::new(0),
            end: |o| Some(o),
        };
        let mut scan = RegionScan::new((src.len, 0, 0));
        scan.step(&src, usize::MAX, None);
        assert_eq!(scan.state(), ScanState::GaveUp);
        assert!(src.calls.get() < 10_000, "{}", src.calls.get());
    }

    #[test]
    fn budgeted_steps_equal_a_full_walk() {
        let ranges: Vec<Range<u64>> = (0..500u64).map(|i| i * 0x1000..i * 0x1000 + 0x80).collect();
        let src = Sparse {
            len: 500 * 0x1000,
            ranges: ranges.clone(),
        };
        let mut scan = RegionScan::new((src.len, 0, 0));
        let mut steps = 0;
        while scan.state() == ScanState::Building {
            scan.step(&src, 10, None);
            steps += 1;
            assert!(steps < 10_000);
        }
        assert!(steps > 1, "обход растянут на несколько шагов");
        assert_eq!(scan.ranges(), ranges.as_slice());
    }
}
