//! Оверлей патчей: правки поверх источника только для чтения.
//!
//! Хранение — непрерывными отрезками (`начало → (оригиналы, новые)`), а не
//! по байту: вставка 16 МиБ — один отрезок, а не 16 млн узлов дерева.
//! Инварианты: отрезки не пересекаются и не соприкасаются (смежные
//! сливаются), в каждом байте `новое != оригинал` — запись с
//! `new == orig` удаляется, байт снова «непатчен». Оригинал хранится —
//! диф «изменённые байты» и откат не требуют перечитывать источник.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;

/// Непрерывный отрезок патчей — для применения потребителем.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PatchRun {
    /// Смещение в источнике.
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// Отрезок: `orig.len() == new.len() >= 1`, `orig[i] != new[i]`.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Run {
    orig: Vec<u8>,
    new: Vec<u8>,
}

impl Run {
    #[inline]
    fn len(&self) -> u64 {
        self.new.len() as u64
    }
}

/// Сколько последних изменений помнит журнал [`Patches::changes_since`].
const LOG_CAP: usize = 64;

/// Оверлей патчей по смещениям.
#[derive(Clone, Debug, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(into = "PatchesRepr", try_from = "PatchesRepr")
)]
pub struct Patches {
    runs: BTreeMap<u64, Run>,
    /// Патченных байт.
    count: u64,
    version: u64,
    /// `(версия после изменения, затронутый диапазон)` — последние
    /// [`LOG_CAP`] изменений для инкрементальных кэшей.
    log: VecDeque<(u64, Range<u64>)>,
    /// Версия, начиная с которой журнал полон.
    log_floor: u64,
}

/// Байты `[start, end)` отрезков, пересекающих диапазон: `(смещение,
/// оригиналы, новые)`.
type Segment<'a> = (u64, &'a [u8], &'a [u8]);

impl Patches {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Отрезок, содержащий смещение.
    #[inline]
    fn run_at(&self, offset: u64) -> Option<(u64, &Run)> {
        self.runs
            .range(..=offset)
            .next_back()
            .filter(|(s, r)| offset - **s < r.len())
            .map(|(s, r)| (*s, r))
    }

    /// Новое значение байта, если он патчен.
    #[inline]
    #[must_use]
    pub fn get(&self, offset: u64) -> Option<u8> {
        self.run_at(offset)
            .map(|(s, r)| r.new[(offset - s) as usize])
    }

    /// Оригинал байта, если он патчен.
    #[inline]
    #[must_use]
    pub fn original(&self, offset: u64) -> Option<u8> {
        self.run_at(offset)
            .map(|(s, r)| r.orig[(offset - s) as usize])
    }

    #[inline]
    #[must_use]
    pub fn is_patched(&self, offset: u64) -> bool {
        self.run_at(offset).is_some()
    }

    /// Записать байт. `orig` — значение в источнике (для первого патча
    /// байта; для уже патченного байта сохраняется прежний оригинал).
    /// Возвращает `true`, если оверлей изменился.
    #[must_use = "результат говорит, изменился ли оверлей"]
    pub fn set(&mut self, offset: u64, orig: u8, new: u8) -> bool {
        // Быстрые пути набора: правка внутри отрезка и дописывание в хвост.
        if let Some((s, _)) = self.run_at(offset) {
            let run = self.runs.get_mut(&s).expect("отрезок найден");
            let i = (offset - s) as usize;
            if new != run.orig[i] {
                if run.new[i] == new {
                    return false;
                }
                run.new[i] = new;
                self.bump(offset..offset.saturating_add(1));
                return true;
            }
        } else {
            if new == orig {
                return false;
            }
            let right_adjacent =
                offset < u64::MAX && self.runs.contains_key(&(offset.saturating_add(1)));
            if !right_adjacent {
                let left = self
                    .runs
                    .range_mut(..offset)
                    .next_back()
                    .filter(|(s, r)| **s + r.len() == offset);
                if let Some((_, run)) = left {
                    run.orig.push(orig);
                    run.new.push(new);
                } else {
                    self.runs.insert(
                        offset,
                        Run {
                            orig: vec![orig],
                            new: vec![new],
                        },
                    );
                }
                self.count += 1;
                self.bump(offset..offset.saturating_add(1));
                return true;
            }
        }
        self.splice(offset, &[orig], &[new])
    }

    /// Записать блок: байт `i` — `new[i]` при оригинале `orig[i]` (для уже
    /// патченных байт сохраняется прежний оригинал). Длина — меньшая из
    /// двух. Возвращает `true`, если оверлей изменился.
    ///
    /// Стоимость — O(длина + длина задетых отрезков), не O(длина · log n).
    #[must_use = "результат говорит, изменился ли оверлей"]
    pub fn splice(&mut self, offset: u64, orig: &[u8], new: &[u8]) -> bool {
        let max_len = usize::try_from(u64::MAX - offset).unwrap_or(usize::MAX);
        let n = new.len().min(orig.len()).min(max_len);
        if n == 0 {
            return false;
        }
        let end = offset + n as u64;
        // Задетые отрезки: пересекающие `[offset, end)` и смежные с ним.
        let mut keys: Vec<u64> = Vec::new();
        if let Some((s, r)) = self.runs.range(..offset).next_back()
            && *s + r.len() >= offset
        {
            keys.push(*s);
        }
        keys.extend(self.runs.range(offset..=end).map(|(s, _)| *s));
        let lo = keys.first().map_or(offset, |&s| s.min(offset));
        let hi = keys
            .last()
            .map_or(end, |&s| (s + self.runs[&s].len()).max(end));
        let span = (hi - lo) as usize;
        let mut o = vec![0u8; span];
        let mut w = vec![0u8; span];
        let mut pat = vec![false; span];
        let mut removed = 0u64;
        for s in keys {
            let r = self.runs.remove(&s).expect("ключ из карты");
            let i = (s - lo) as usize;
            o[i..i + r.orig.len()].copy_from_slice(&r.orig);
            w[i..i + r.new.len()].copy_from_slice(&r.new);
            pat[i..i + r.new.len()].fill(true);
            removed += r.len();
        }
        let mut changed = false;
        let base = (offset - lo) as usize;
        for k in 0..n {
            let i = base + k;
            let before = pat[i].then_some(w[i]);
            if !pat[i] {
                o[i] = orig[k];
            }
            w[i] = new[k];
            pat[i] = new[k] != o[i];
            changed |= before != pat[i].then_some(w[i]);
        }
        // Максимальные отрезки обратно в карту.
        let mut added = 0u64;
        let mut i = 0usize;
        while i < span {
            if !pat[i] {
                i += 1;
                continue;
            }
            let j = pat[i..].iter().position(|&p| !p).map_or(span, |p| i + p);
            self.runs.insert(
                lo + i as u64,
                Run {
                    orig: o[i..j].to_vec(),
                    new: w[i..j].to_vec(),
                },
            );
            added += (j - i) as u64;
            i = j;
        }
        self.count = self.count - removed + added;
        if changed {
            self.bump(offset..end);
        }
        changed
    }

    /// Откатить байт к оригиналу. Возвращает оригинал, если байт был патчен.
    #[must_use = "возвращается оригинал байта"]
    pub fn revert(&mut self, offset: u64) -> Option<u8> {
        let o = self.original(offset)?;
        self.revert_range(offset..offset.saturating_add(1));
        Some(o)
    }

    /// Откатить все патчи в диапазоне. Возвращает число откаченных байт.
    pub fn revert_range(&mut self, range: Range<u64>) -> u64 {
        if range.end <= range.start {
            return 0;
        }
        let mut keys: Vec<u64> = Vec::new();
        if let Some((s, r)) = self.runs.range(..range.start).next_back()
            && *s + r.len() > range.start
        {
            keys.push(*s);
        }
        keys.extend(self.runs.range(range.clone()).map(|(s, _)| *s));
        let mut removed = 0u64;
        for s in keys {
            let r = self.runs.remove(&s).expect("ключ из карты");
            let e = s + r.len();
            // Левый и правый остатки отрезка вне диапазона остаются.
            if s < range.start {
                let k = (range.start - s) as usize;
                self.runs.insert(
                    s,
                    Run {
                        orig: r.orig[..k].to_vec(),
                        new: r.new[..k].to_vec(),
                    },
                );
            }
            if e > range.end {
                let k = (range.end - s) as usize;
                self.runs.insert(
                    range.end,
                    Run {
                        orig: r.orig[k..].to_vec(),
                        new: r.new[k..].to_vec(),
                    },
                );
            }
            removed += e.min(range.end) - s.max(range.start);
        }
        if removed > 0 {
            self.count -= removed;
            self.bump(range);
        }
        removed
    }

    /// Число патченных байт.
    #[must_use]
    pub fn len(&self) -> usize {
        usize::try_from(self.count).unwrap_or(usize::MAX)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// Растёт при каждом изменении — ключ кэшей.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Диапазоны, изменённые после версии `since` (в порядке изменений);
    /// `None` — журнал столько не помнит (или версия чужая): считать
    /// изменённым всё.
    #[must_use]
    pub fn changes_since(&self, since: u64) -> Option<impl Iterator<Item = Range<u64>> + '_> {
        if since > self.version || since < self.log_floor {
            return None;
        }
        Some(
            self.log
                .iter()
                .filter(move |(v, _)| *v > since)
                .map(|(_, r)| r.clone()),
        )
    }

    /// `(смещение, оригинал, новое)` по возрастанию смещений.
    pub fn iter(&self) -> impl Iterator<Item = (u64, u8, u8)> + '_ {
        self.runs.iter().flat_map(|(&s, r)| {
            r.orig
                .iter()
                .zip(&r.new)
                .enumerate()
                .map(move |(i, (&o, &n))| (s + i as u64, o, n))
        })
    }

    /// Непрерывные куски патчей в диапазоне: `(смещение, оригиналы, новые)`.
    pub fn segments(&self, range: Range<u64>) -> impl Iterator<Item = Segment<'_>> + '_ {
        let first = self
            .runs
            .range(..range.start)
            .next_back()
            .filter(|(s, r)| **s + r.len() > range.start)
            .map(|(s, _)| *s)
            .unwrap_or(range.start);
        let end = range.end;
        let start = range.start;
        (range.end > range.start)
            .then(|| self.runs.range(first..end))
            .into_iter()
            .flatten()
            .filter_map(move |(&s, r)| {
                let a = s.max(start);
                let b = (s + r.len()).min(end);
                (a < b).then(|| {
                    let (i, j) = ((a - s) as usize, (b - s) as usize);
                    (a, &r.orig[i..j], &r.new[i..j])
                })
            })
    }

    /// Патчи, склеенные в непрерывные отрезки.
    #[must_use]
    pub fn runs(&self) -> Vec<PatchRun> {
        self.runs
            .iter()
            .map(|(&offset, r)| PatchRun {
                offset,
                bytes: r.new.clone(),
            })
            .collect()
    }

    /// Наложить патчи на буфер, начинающийся со смещения `buf_offset`.
    pub fn apply_to(&self, buf: &mut [u8], buf_offset: u64) {
        if self.runs.is_empty() || buf.is_empty() {
            return;
        }
        let end = buf_offset.saturating_add(buf.len() as u64);
        for (off, _, new) in self.segments(buf_offset..end) {
            let i = (off - buf_offset) as usize;
            buf[i..i + new.len()].copy_from_slice(new);
        }
    }

    /// Патчи в диапазоне смещений: `(смещение, оригинал, новое)`.
    pub fn range(&self, range: Range<u64>) -> impl Iterator<Item = (u64, u8, u8)> + '_ {
        self.segments(range).flat_map(|(s, o, n)| {
            o.iter()
                .zip(n)
                .enumerate()
                .map(move |(i, (&a, &b))| (s + i as u64, a, b))
        })
    }

    /// Есть ли патчи в диапазоне смещений.
    #[must_use]
    pub fn any_in(&self, range: Range<u64>) -> bool {
        self.segments(range).next().is_some()
    }

    /// Все байты диапазона патчены (пустой диапазон — `true`).
    #[must_use]
    pub fn covers(&self, range: Range<u64>) -> bool {
        let want = range.end.saturating_sub(range.start);
        let got: u64 = self.segments(range).map(|(_, _, n)| n.len() as u64).sum();
        got == want
    }

    /// Сбросить все патчи.
    pub fn clear(&mut self) {
        if !self.runs.is_empty() {
            self.runs.clear();
            self.count = 0;
            self.bump(0..u64::MAX);
        }
    }

    /// Обновить оригиналы по текущему содержимому источника (живая память
    /// поменялась). Байты, совпавшие с новым значением, перестают быть
    /// патчами; дырки сохраняют прежний оригинал. Возвращает `true`, если
    /// оверлей изменился.
    pub fn refresh_originals(&mut self, source: &dyn crate::source::HexSource) -> bool {
        let starts: Vec<(u64, u64)> = self.runs.iter().map(|(&s, r)| (s, r.len())).collect();
        let mut changed = false;
        let mut buf = Vec::new();
        let mut valid = Vec::new();
        for (s, n) in starts {
            let n = n as usize;
            buf.resize(n, 0);
            valid.resize(n, false);
            crate::source::read_holes(source, s, &mut buf, Some(&mut valid), None);
            let Some(run) = self.runs.get(&s) else {
                continue;
            };
            let mut orig = run.orig.clone();
            let new = run.new.clone();
            let mut differs = false;
            for i in 0..n {
                if valid[i] && orig[i] != buf[i] {
                    orig[i] = buf[i];
                    differs = true;
                }
            }
            if differs {
                // Снять отрезок и записать заново с новыми оригиналами.
                self.revert_range(s..s + n as u64);
                let _ = self.splice(s, &orig, &new);
                changed = true;
            }
        }
        changed
    }

    /// Продолжить нумерацию версий после чужого экземпляра (замена оверлея
    /// в состоянии): кэши, запомнившие старую версию, увидят новую и
    /// пустой журнал.
    pub(crate) fn continue_versions_after(&mut self, prev: u64) {
        self.version = self.version.max(prev).wrapping_add(1);
        self.log.clear();
        self.log_floor = self.version;
    }

    fn bump(&mut self, range: Range<u64>) {
        self.version = self.version.wrapping_add(1);
        self.log.push_back((self.version, range));
        if self.log.len() > LOG_CAP
            && let Some((v, _)) = self.log.pop_front()
        {
            self.log_floor = v;
        }
    }
}

/// Сериализуемое представление: список отрезков.
#[cfg(feature = "serde")]
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct PatchesRepr {
    runs: Vec<PatchRecord>,
}

/// Один отрезок в сериализованном виде.
#[cfg(feature = "serde")]
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct PatchRecord {
    offset: u64,
    orig: Vec<u8>,
    new: Vec<u8>,
}

#[cfg(feature = "serde")]
impl From<Patches> for PatchesRepr {
    fn from(p: Patches) -> Self {
        Self {
            runs: p
                .runs
                .into_iter()
                .map(|(offset, r)| PatchRecord {
                    offset,
                    orig: r.orig,
                    new: r.new,
                })
                .collect(),
        }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<PatchesRepr> for Patches {
    type Error = String;

    fn try_from(r: PatchesRepr) -> Result<Self, Self::Error> {
        let mut p = Patches::new();
        for rec in r.runs {
            if rec.orig.len() != rec.new.len() {
                return Err(format!(
                    "отрезок 0x{:X}: {} оригиналов при {} новых байтах",
                    rec.offset,
                    rec.orig.len(),
                    rec.new.len()
                ));
            }
            if u64::MAX - rec.offset < rec.new.len() as u64 {
                return Err(format!("отрезок 0x{:X} выходит за 2⁶⁴", rec.offset));
            }
            let _ = p.splice(rec.offset, &rec.orig, &rec.new);
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_revert_and_noop_removal() {
        let mut p = Patches::new();
        assert!(p.set(10, 0xAA, 0xBB));
        assert_eq!(p.get(10), Some(0xBB));
        assert_eq!(p.original(10), Some(0xAA));
        // Повторная запись того же — без изменений.
        assert!(!p.set(10, 0x00, 0xBB));
        // Оригинал сохраняется первым, orig-аргумент игнорируется.
        assert!(p.set(10, 0x00, 0xCC));
        assert_eq!(p.original(10), Some(0xAA));
        // Возврат к оригиналу — байт больше не патчен.
        assert!(p.set(10, 0x00, 0xAA));
        assert!(!p.is_patched(10));
        assert!(p.is_empty());
        assert!(p.set(3, 1, 2));
        assert_eq!(p.revert(3), Some(1));
        assert_eq!(p.revert(3), None);
    }

    #[test]
    fn runs_and_apply() {
        let mut p = Patches::new();
        for (i, b) in [(5u64, 1u8), (6, 2), (7, 3), (9, 4), (20, 5)] {
            let _ = p.set(i, 0, b);
        }
        let runs = p.runs();
        assert_eq!(runs.len(), 3);
        assert_eq!(
            runs[0],
            PatchRun {
                offset: 5,
                bytes: vec![1, 2, 3]
            }
        );
        assert_eq!(runs[1].offset, 9);
        assert_eq!(runs[2].offset, 20);
        let mut buf = [0u8; 8];
        p.apply_to(&mut buf, 4);
        assert_eq!(buf, [0, 1, 2, 3, 0, 4, 0, 0]);
        assert!(p.any_in(19..21));
        assert!(!p.any_in(10..20));
        assert!(p.covers(5..8));
        assert!(!p.covers(5..10));
        let v = p.version();
        p.clear();
        assert!(p.version() > v);
        p.clear();
        assert_eq!(p.version(), v + 1, "пустой clear версию не двигает");
    }

    #[test]
    fn apply_at_edges_does_not_panic() {
        let mut p = Patches::new();
        let _ = p.set(u64::MAX - 1, 0, 7);
        let mut buf = [0u8; 4];
        p.apply_to(&mut buf, u64::MAX - 2);
        assert_eq!(buf, [0, 7, 0, 0]);
        p.apply_to(&mut [], 0);
        assert!(p.splice(u64::MAX - 2, &[0, 0, 0, 0], &[1, 1, 1, 1]));
        assert_eq!(p.len(), 2, "хвост за 2⁶⁴ отброшен");
    }

    #[test]
    fn filling_a_gap_merges_neighbour_runs() {
        let mut p = Patches::new();
        assert!(p.splice(0, &[0; 4], &[1; 4]));
        assert!(p.splice(5, &[0; 4], &[2; 4]));
        assert_eq!(p.runs().len(), 2);
        assert!(p.set(4, 0, 9));
        assert_eq!(p.runs().len(), 1, "смежные отрезки слиты");
        assert_eq!(p.runs()[0].bytes, vec![1, 1, 1, 1, 9, 2, 2, 2, 2]);
        // Откат середины режет отрезок на два.
        assert_eq!(p.revert_range(3..6), 3);
        let runs = p.runs();
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].offset, runs[0].bytes.len()), (0, 3));
        assert_eq!((runs[1].offset, runs[1].bytes.len()), (6, 3));
        assert_eq!(p.len(), 6);
    }

    #[test]
    fn change_log_reports_touched_ranges_or_gives_up() {
        let mut p = Patches::new();
        let v0 = p.version();
        let _ = p.set(10, 0, 1);
        assert!(p.splice(100, &[0; 3], &[5; 3]));
        let got: Vec<_> = p.changes_since(v0).unwrap().collect();
        assert_eq!(got, vec![10..11, 100..103]);
        let v1 = p.version();
        assert_eq!(p.changes_since(v1).unwrap().count(), 0);
        for i in 0..(LOG_CAP as u64 + 5) {
            let _ = p.set(1000 + i * 2, 0, 1);
        }
        assert!(p.changes_since(v1).is_none(), "журнал переполнен");
        assert!(p.changes_since(p.version() + 7).is_none(), "чужая версия");
        let mut q = Patches::new();
        q.continue_versions_after(p.version());
        assert!(q.version() > p.version());
        assert!(q.changes_since(p.version()).is_none());
    }

    /// Модель «байт → (оригинал, новое)» — эталон для отрезков.
    #[test]
    fn run_storage_matches_per_byte_model() {
        let mut rng = 0x1234_5678_9ABC_DEF0u64;
        let mut next = || {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            rng >> 33
        };
        let src = |off: u64| (off.wrapping_mul(31) >> 2) as u8;
        let mut p = Patches::new();
        let mut model: BTreeMap<u64, (u8, u8)> = BTreeMap::new();
        for step in 0..4000 {
            let off = next() % 96;
            match next() % 5 {
                0 | 1 => {
                    let v = src(off).wrapping_sub(1).wrapping_add((next() % 4) as u8);
                    let o = model.get(&off).map_or(src(off), |e| e.0);
                    let want = if v == o {
                        model.remove(&off).is_some()
                    } else {
                        model.insert(off, (o, v)) != Some((o, v))
                    };
                    assert_eq!(p.set(off, src(off), v), want, "шаг {step}");
                }
                2 => {
                    let n = (next() % 12) as usize + 1;
                    let orig: Vec<u8> = (0..n as u64).map(|i| src(off + i)).collect();
                    let new: Vec<u8> = (0..n as u64)
                        .map(|i| src(off + i).wrapping_add((next() % 3) as u8))
                        .collect();
                    let mut want = false;
                    for i in 0..n {
                        let k = off + i as u64;
                        let o = model.get(&k).map_or(orig[i], |e| e.0);
                        let before = model.get(&k).map(|e| e.1);
                        if new[i] == o {
                            model.remove(&k);
                        } else {
                            model.insert(k, (o, new[i]));
                        }
                        want |= before != model.get(&k).map(|e| e.1);
                    }
                    assert_eq!(p.splice(off, &orig, &new), want, "шаг {step}");
                }
                3 => {
                    let end = off + next() % 16;
                    let keys: Vec<u64> = model.range(off..end).map(|(k, _)| *k).collect();
                    for k in &keys {
                        model.remove(k);
                    }
                    assert_eq!(p.revert_range(off..end), keys.len() as u64);
                }
                _ => {
                    assert_eq!(p.revert(off), model.remove(&off).map(|e| e.0));
                }
            }
            let got: Vec<(u64, u8, u8)> = p.iter().collect();
            let want: Vec<(u64, u8, u8)> = model.iter().map(|(&k, &(o, n))| (k, o, n)).collect();
            assert_eq!(got, want, "шаг {step}");
            assert_eq!(p.len(), model.len());
            // Отрезки максимальны: соседние не соприкасаются.
            let runs = p.runs();
            for w in runs.windows(2) {
                assert!(w[0].offset + (w[0].bytes.len() as u64) < w[1].offset);
            }
            let probe = next() % 100;
            assert_eq!(p.get(probe), model.get(&probe).map(|e| e.1));
            assert_eq!(p.original(probe), model.get(&probe).map(|e| e.0));
        }
    }

    #[test]
    fn refresh_originals_drops_bytes_now_equal_in_source() {
        let mut p = Patches::new();
        assert!(p.splice(2, &[0, 0, 0], &[7, 8, 9]));
        // Живая память: байт 3 уже равен патчу, байт 4 поменялся.
        let src: Vec<u8> = vec![0, 0, 0, 8, 5, 0];
        assert!(p.refresh_originals(&src));
        assert_eq!(p.get(3), None, "совпал с источником — не патч");
        assert_eq!(p.original(4), Some(5));
        assert_eq!(p.original(2), Some(0));
        assert!(!p.refresh_originals(&src), "повтор — без изменений");
    }
}
