//! Регионы потребителя: секции, функции, строки, поля структур, импорты —
//! цветные диапазоны адресов со слоями.
//!
//! Слои: больший `layer` рисуется поверх (секция 0 ⊃ функция 1 ⊃ строка 2).
//! Внутри слоя регионы не пересекаются; при пересечении побеждает раньший
//! по `start` (решение спеки). Индекс строится лениво при первом запросе
//! после изменения: на слой — отсортированные начала/концы и
//! `partition_point`. Ленивость — через `OnceLock`, поэтому набор
//! `Send + Sync`: его можно держать в `Arc` и строить на фоновом потоке.

use std::ops::Range;
use std::sync::OnceLock;

use egui::Color32;
use smallvec::SmallVec;
use smol_str::SmolStr;

/// Идентификатор региона — индекс в списке (стабилен до `clear`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct RegionId(pub(crate) u32);

impl RegionId {
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Смысл региона — для подсказок и легенды; на отрисовку не влияет.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum RegionKind {
    Section,
    Function,
    String,
    Struct,
    Field,
    Import,
    Export,
    #[default]
    Data,
    Custom(u8),
}

impl RegionKind {
    /// Подпись вида по подписям интерфейса (`HexConfig::texts`).
    #[must_use]
    pub fn label_in(self, t: &crate::config::HexLabels) -> &str {
        t.region_kind(self)
    }

    /// Подпись вида для подсказки — всегда русская; свой язык: [`Self::label_in`].
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Section => "секция",
            Self::Function => "функция",
            Self::String => "строка",
            Self::Struct => "структура",
            Self::Field => "поле",
            Self::Import => "импорт",
            Self::Export => "экспорт",
            Self::Data => "данные",
            Self::Custom(_) => "регион",
        }
    }
}

/// Один регион — диапазон **адресов** `[start, end)`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Region {
    pub start: u64,
    pub end: u64,
    pub color: Color32,
    pub label: SmolStr,
    pub layer: u8,
    pub kind: RegionKind,
}

impl Region {
    #[must_use]
    pub fn new(range: Range<u64>, color: Color32, label: impl Into<SmolStr>) -> Self {
        Self {
            start: range.start,
            end: range.end.max(range.start),
            color,
            label: label.into(),
            layer: 0,
            kind: RegionKind::Data,
        }
    }

    #[must_use]
    pub fn layer(mut self, layer: u8) -> Self {
        self.layer = layer;
        self
    }

    #[must_use]
    pub fn kind(mut self, kind: RegionKind) -> Self {
        self.kind = kind;
        self
    }

    #[inline]
    #[must_use]
    pub fn range(&self) -> Range<u64> {
        self.start..self.end
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    #[inline]
    #[must_use]
    pub fn contains(&self, addr: u64) -> bool {
        addr >= self.start && addr < self.end
    }

    /// Пересечение региона с источником `[base, base + len)` в смещениях.
    /// Регион, начинающийся ниже `base` или кончающийся за источником,
    /// обрезается, а не «заворачивается» через `wrapping_sub`.
    #[inline]
    #[must_use]
    pub fn offsets_in(&self, base: u64, len: u64) -> Option<Range<u64>> {
        let s = self.start.saturating_sub(base).min(len);
        let e = self.end.saturating_sub(base).min(len);
        (s < e).then_some(s..e)
    }
}

/// Индекс одного слоя: регионы, отсортированные по `start`, без
/// пересечений (пересекающиеся отброшены при построении).
#[derive(Clone, Debug, Default)]
struct LayerIndex {
    layer: u8,
    starts: Vec<u64>,
    ends: Vec<u64>,
    ids: Vec<u32>,
}

impl LayerIndex {
    /// Регион, содержащий адрес.
    fn at(&self, addr: u64) -> Option<u32> {
        let i = self.starts.partition_point(|&s| s <= addr);
        if i == 0 {
            return None;
        }
        (self.ends[i - 1] > addr).then_some(self.ids[i - 1])
    }

    /// Индексы регионов, пересекающих `[range.start, range.end)`.
    fn for_range(&self, range: Range<u64>, mut f: impl FnMut(u32)) {
        if range.end <= range.start || self.starts.is_empty() {
            return;
        }
        // Первый регион с `end > range.start`: концы отсортированы (нет
        // пересечений), можно искать бинарно.
        let mut i = self.ends.partition_point(|&e| e <= range.start);
        while i < self.starts.len() && self.starts[i] < range.end {
            f(self.ids[i]);
            i += 1;
        }
    }
}

/// Набор регионов с ленивым индексом по слоям.
#[derive(Clone, Debug, Default)]
pub struct HexRegions {
    regions: Vec<Region>,
    index: OnceLock<Vec<LayerIndex>>,
    version: u64,
}

impl HexRegions {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавить регион. Пустые диапазоны допускаются, но никогда не
    /// попадают в индекс. Идентификатор нужен, только если регион потом
    /// меняют или ищут — «добавить и забыть» тоже нормально.
    pub fn add(&mut self, region: Region) -> RegionId {
        let id = RegionId(self.regions.len() as u32);
        self.regions.push(region);
        self.touch();
        id
    }

    pub fn extend(&mut self, regions: impl IntoIterator<Item = Region>) {
        self.regions.extend(regions);
        self.touch();
    }

    pub fn clear(&mut self) {
        self.regions.clear();
        self.touch();
    }

    /// Регион по id.
    #[must_use]
    pub fn get(&self, id: RegionId) -> Option<&Region> {
        self.regions.get(id.index())
    }

    /// Изменить регион (цвет/подпись/границы). Индекс перестроится.
    pub fn get_mut(&mut self, id: RegionId) -> Option<&mut Region> {
        self.touch();
        self.regions.get_mut(id.index())
    }

    pub fn iter(&self) -> impl Iterator<Item = (RegionId, &Region)> + '_ {
        self.regions
            .iter()
            .enumerate()
            .map(|(i, r)| (RegionId(i as u32), r))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.regions.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// Растёт при каждой мутации — ключ кэшей виджета.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Верхний (по слою) регион в адресе.
    #[must_use]
    pub fn at(&self, addr: u64) -> Option<RegionId> {
        let idx = self.index();
        idx.iter().rev().find_map(|l| l.at(addr)).map(RegionId)
    }

    /// Все регионы в адресе, от нижнего слоя к верхнему.
    pub fn stack_at(&self, addr: u64, out: &mut SmallVec<[RegionId; 4]>) {
        out.clear();
        let idx = self.index();
        for l in idx.iter() {
            if let Some(id) = l.at(addr) {
                out.push(RegionId(id));
            }
        }
    }

    /// Ближайшая граница региона (начало или конец) строго правее `addr`.
    #[must_use]
    pub fn next_boundary(&self, addr: u64) -> Option<u64> {
        let idx = self.index();
        let mut best: Option<u64> = None;
        for l in idx.iter() {
            let i = l.starts.partition_point(|&s| s <= addr);
            let mut cand = l.starts.get(i).copied();
            let j = l.ends.partition_point(|&e| e <= addr);
            if let Some(&e) = l.ends.get(j) {
                cand = Some(cand.map_or(e, |c| c.min(e)));
            }
            if let Some(c) = cand {
                best = Some(best.map_or(c, |b| b.min(c)));
            }
        }
        best
    }

    /// Ближайшая граница региона строго левее `addr`.
    #[must_use]
    pub fn prev_boundary(&self, addr: u64) -> Option<u64> {
        let idx = self.index();
        let mut best: Option<u64> = None;
        for l in idx.iter() {
            let i = l.starts.partition_point(|&s| s < addr);
            let mut cand = (i > 0).then(|| l.starts[i - 1]);
            let j = l.ends.partition_point(|&e| e < addr);
            if j > 0 {
                let e = l.ends[j - 1];
                cand = Some(cand.map_or(e, |c| c.max(e)));
            }
            if let Some(c) = cand {
                best = Some(best.map_or(c, |b| b.max(c)));
            }
        }
        best
    }

    /// Обойти регионы слоя `layer_pos` (позиция в индексе, снизу вверх),
    /// пересекающие диапазон адресов. `layers()` — число слоёв.
    pub(crate) fn for_range(
        &self,
        layer_pos: usize,
        range: Range<u64>,
        mut f: impl FnMut(RegionId),
    ) {
        let idx = self.index();
        if let Some(l) = idx.get(layer_pos) {
            l.for_range(range, |id| f(RegionId(id)));
        }
    }

    /// Число слоёв в индексе.
    pub(crate) fn layers(&self) -> usize {
        self.index().len()
    }

    /// Обойти все регионы, пересекающие диапазон, без учёта слоёв — для
    /// overview.
    pub(crate) fn for_range_all(&self, range: Range<u64>, mut f: impl FnMut(RegionId)) {
        let idx = self.index();
        for l in idx.iter() {
            l.for_range(range.clone(), |id| f(RegionId(id)));
        }
    }

    fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.index = OnceLock::new();
    }

    fn index(&self) -> &[LayerIndex] {
        self.index.get_or_init(|| self.build_index())
    }

    fn build_index(&self) -> Vec<LayerIndex> {
        let mut layers: Vec<LayerIndex> = Vec::new();
        let mut order: Vec<u32> = (0..self.regions.len() as u32)
            .filter(|&i| !self.regions[i as usize].is_empty())
            .collect();
        order.sort_by_key(|&i| {
            let r = &self.regions[i as usize];
            (r.layer, r.start, i)
        });
        for i in order {
            let r = &self.regions[i as usize];
            if layers.last().is_none_or(|l| l.layer != r.layer) {
                layers.push(LayerIndex {
                    layer: r.layer,
                    ..LayerIndex::default()
                });
            }
            let l = layers.last_mut().expect("слой создан");
            // Пересечение с предыдущим в слое — отбрасываем (раньший
            // `start` побеждает).
            if l.ends.last().is_some_and(|&e| e > r.start) {
                continue;
            }
            l.starts.push(r.start);
            l.ends.push(r.end);
            l.ids.push(i);
        }
        layers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(range: Range<u64>, layer: u8) -> Region {
        Region::new(range, Color32::RED, "r").layer(layer)
    }

    #[test]
    fn topmost_by_layer() {
        let mut rs = HexRegions::new();
        let sec = rs.add(r(0..100, 0));
        let fun = rs.add(r(10..20, 1));
        let s = rs.add(r(12..14, 2));
        assert_eq!(rs.at(5), Some(sec));
        assert_eq!(rs.at(11), Some(fun));
        assert_eq!(rs.at(13), Some(s));
        assert_eq!(rs.at(100), None);
        let mut st = SmallVec::new();
        rs.stack_at(13, &mut st);
        assert_eq!(st.as_slice(), &[sec, fun, s]);
    }

    #[test]
    fn overlap_in_same_layer_first_start_wins() {
        let mut rs = HexRegions::new();
        let b = rs.add(r(10..30, 0));
        let a = rs.add(r(5..15, 0));
        let c = rs.add(r(30..40, 0));
        assert_eq!(rs.at(12), Some(a));
        assert_eq!(rs.at(20), None, "b пересекает a — отброшен");
        assert_eq!(rs.at(35), Some(c));
        let _ = b;
    }

    #[test]
    fn boundaries() {
        let mut rs = HexRegions::new();
        rs.add(r(10..20, 0));
        rs.add(r(15..18, 1));
        rs.add(r(40..50, 0));
        assert_eq!(rs.next_boundary(0), Some(10));
        assert_eq!(rs.next_boundary(10), Some(15));
        assert_eq!(rs.next_boundary(15), Some(18));
        assert_eq!(rs.next_boundary(18), Some(20));
        assert_eq!(rs.next_boundary(20), Some(40));
        assert_eq!(rs.next_boundary(50), None);
        assert_eq!(rs.prev_boundary(50), Some(40));
        assert_eq!(rs.prev_boundary(40), Some(20));
        assert_eq!(rs.prev_boundary(16), Some(15));
        assert_eq!(rs.prev_boundary(10), None);
    }

    #[test]
    fn for_range_walks_intersections() {
        let mut rs = HexRegions::new();
        let a = rs.add(r(0..10, 0));
        let b = rs.add(r(10..20, 0));
        let c = rs.add(r(30..40, 0));
        let mut got = Vec::new();
        rs.for_range(0, 5..31, |id| got.push(id));
        assert_eq!(got, vec![a, b, c]);
        got.clear();
        rs.for_range(0, 20..30, |id| got.push(id));
        assert!(got.is_empty());
        got.clear();
        rs.for_range_all(35..36, |id| got.push(id));
        assert_eq!(got, vec![c]);
    }

    #[test]
    fn regions_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<HexRegions>();
        // Ленивый индекс строится и из общего `&` с другого потока.
        let mut rs = HexRegions::new();
        let a = rs.add(r(0..10, 0));
        let shared = std::sync::Arc::new(rs);
        let s2 = shared.clone();
        let got = std::thread::spawn(move || s2.at(5)).join().unwrap();
        assert_eq!(got, Some(a));
    }

    #[test]
    fn offsets_in_clamps_regions_straddling_source_edges() {
        let reg = |s, e| Region::new(s..e, Color32::RED, "x");
        assert_eq!(reg(0x800, 0x1080).offsets_in(0x1000, 0x100), Some(0..0x80));
        assert_eq!(
            reg(0x10F0, 0x2000).offsets_in(0x1000, 0x100),
            Some(0xF0..0x100)
        );
        assert_eq!(reg(0x10, 0x20).offsets_in(0x1000, 0x100), None, "ниже базы");
        assert_eq!(
            reg(0x2000, 0x2100).offsets_in(0x1000, 0x100),
            None,
            "за концом"
        );
    }

    #[test]
    fn empty_regions_are_ignored_and_version_grows() {
        let mut rs = HexRegions::new();
        let v0 = rs.version();
        rs.add(r(5..5, 0));
        assert!(rs.version() > v0);
        assert_eq!(rs.at(5), None);
        assert_eq!(rs.len(), 1);
        rs.clear();
        assert!(rs.is_empty());
    }
}
