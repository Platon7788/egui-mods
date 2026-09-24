//! Overview-полоса: карта всего источника — регионы и/или энтропия,
//! индикатор viewport, тики совпадений поиска и закладок.
//!
//! Один bucket = один пиксель высоты. Цвета регионов считаются проходом по
//! регионам (O(регионы + buckets)) и от патчей не зависят. Энтропия —
//! выборкой до 4 КиБ с начала bucket'а, инкрементально по бюджету; правка
//! пересчитывает только bucket'ы, задетые изменёнными диапазонами
//! ([`Patches::changes_since`]), а до пересчёта полоса показывает прежнее
//! значение — без мигания.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use egui::epaint::Mesh;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use egui_mods_core::bookmarks::Bookmarks;

use crate::config::OverviewMode;
use crate::detect::shannon;
use crate::patches::Patches;
use crate::regions::HexRegions;
use crate::source::HexSource;
use crate::theme::{HexTheme, lerp};

/// Выборка на bucket для энтропии.
const SAMPLE: usize = 4096;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct Key {
    len: u64,
    base: u64,
    regions_version: u64,
    buckets: usize,
    mode: OverviewMode,
    source_version: u64,
    theme: u64,
}

/// Кэш overview.
#[derive(Clone, Debug, Default)]
pub(crate) struct OverviewCache {
    key: Option<Key>,
    /// Цвет региона на bucket.
    pub colors: Vec<Color32>,
    /// Энтропия на bucket `0..=255`; `has[b]` — значение посчитано хоть раз
    /// (рисуется), `fresh[b]` — актуально.
    pub entropy: Vec<u8>,
    has: Vec<bool>,
    fresh: Vec<bool>,
    /// Очередь bucket'ов на (пере)счёт.
    queue: VecDeque<usize>,
    /// Версия патчей, под которую сверена энтропия.
    patch_version: Option<u64>,
    /// Байт на bucket «в среднем» (для выборки энтропии); точные границы —
    /// [`OverviewCache::offset_of_bucket`] / [`OverviewCache::bucket_end`].
    pub bytes_per_bucket: u64,
    buckets: usize,
    len: u64,
    sample: Vec<u8>,
    sample_valid: Vec<bool>,
    /// Пересборок цветов — для тестов.
    pub rebuilds: u64,
    /// Пересчитанных bucket'ов энтропии за всё время — для тестов.
    pub entropy_runs: u64,
}

impl OverviewCache {
    /// Обновить по ключу. Возвращает `true` при пересборке цветов.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure(
        &mut self,
        len: u64,
        base: u64,
        regions: &HexRegions,
        mode: OverviewMode,
        buckets: usize,
        source_version: u64,
        patches: &Patches,
        theme: &HexTheme,
    ) -> bool {
        let key = Key {
            len,
            base,
            regions_version: regions.version(),
            buckets,
            mode,
            source_version,
            theme: theme.fingerprint(),
        };
        if self.key == Some(key) {
            self.sync_patches(patches);
            return false;
        }
        let entropy_stale = self.key.is_none_or(|k| {
            k.len != len || k.buckets != buckets || k.source_version != source_version
        });
        self.key = Some(key);
        self.rebuilds += 1;
        self.len = len;
        self.buckets = buckets;
        self.bytes_per_bucket = if buckets == 0 {
            1
        } else {
            len.div_ceil(buckets as u64).max(1)
        };
        self.colors.clear();
        self.colors.resize(buckets, theme.overview_bg);
        if entropy_stale {
            self.entropy.clear();
            self.entropy.resize(buckets, 0);
            self.has.clear();
            self.has.resize(buckets, false);
            self.fresh.clear();
            self.fresh.resize(buckets, false);
            self.queue.clear();
            if len > 0 {
                self.queue.extend(0..buckets);
            } else {
                self.fresh.fill(true);
            }
            self.patch_version = Some(patches.version());
        } else {
            self.sync_patches(patches);
        }
        if buckets == 0 || len == 0 {
            return true;
        }
        if matches!(mode, OverviewMode::Regions | OverviewMode::Both) {
            regions.for_range_all(base..base.saturating_add(len), |id| {
                let Some(r) = regions.get(id) else { return };
                // Регион, начинающийся ниже базы, обрезается, а не
                // «заворачивается» в конец источника.
                let Some(span) = r.offsets_in(base, len) else {
                    return;
                };
                let (s, e) = (span.start, span.end);
                let b0 = self.bucket_of(s);
                let b1 = self.last_bucket_before(e);
                for b in b0..=b1.min(buckets - 1) {
                    let bs = self.offset_of_bucket(b);
                    // Короткий источник: несколько bucket'ов на байт — у них
                    // нулевая ширина, считаем как один байт.
                    let be = self.bucket_end(b).max(bs + 1);
                    let span = (be - bs) as f64;
                    let cover = (e.min(be).saturating_sub(s.max(bs))) as f64 / span;
                    let t = (cover as f32).clamp(0.0, 1.0) * 0.9;
                    self.colors[b] = lerp(self.colors[b], r.color, t);
                }
            });
        }
        true
    }

    /// Поставить в очередь bucket'ы, задетые правками после прошлой сверки.
    fn sync_patches(&mut self, patches: &Patches) {
        let v = patches.version();
        let Some(seen) = self.patch_version else {
            self.patch_version = Some(v);
            return;
        };
        if seen == v {
            return;
        }
        self.patch_version = Some(v);
        if self.buckets == 0 || self.len == 0 {
            return;
        }
        match patches.changes_since(seen) {
            Some(ranges) => {
                let ranges: Vec<std::ops::Range<u64>> = ranges.collect();
                for r in ranges {
                    if r.start >= self.len || r.end <= r.start {
                        continue;
                    }
                    let b0 = self.bucket_of(r.start);
                    let b1 = self.last_bucket_before(r.end.min(self.len));
                    for b in b0..=b1 {
                        self.mark_stale(b);
                    }
                }
            }
            None => {
                for b in 0..self.buckets {
                    self.mark_stale(b);
                }
            }
        }
    }

    fn mark_stale(&mut self, b: usize) {
        if let Some(f) = self.fresh.get_mut(b)
            && *f
        {
            *f = false;
            self.queue.push_back(b);
        }
    }

    /// Нужен ли ещё расчёт энтропии.
    pub fn needs_work(&self, mode: OverviewMode) -> bool {
        matches!(mode, OverviewMode::Entropy | OverviewMode::Both) && !self.queue.is_empty()
    }

    /// Доля актуальных bucket'ов энтропии `0..=1`.
    pub fn progress(&self) -> f32 {
        let n = self.fresh.len();
        if n == 0 {
            1.0
        } else {
            (n - self.queue.len()) as f32 / n as f32
        }
    }

    /// Посчитать энтропию bucket'ов до исчерпания бюджета. Возвращает `true`,
    /// если всё посчитано. Дедлайн действует и внутри выборки: дырка без
    /// `next_readable` не растягивает кадр.
    pub fn step(&mut self, source: &dyn HexSource, patches: &Patches, budget: Duration) -> bool {
        let deadline = Instant::now() + budget;
        while let Some(b) = self.queue.pop_front() {
            let off = self.offset_of_bucket(b);
            let span = self.bucket_end(b).saturating_sub(off);
            // Минимум — в `u64`: каст до `min` усекал бы на 32 битах.
            let n = span.min(SAMPLE as u64).min(self.len.saturating_sub(off)) as usize;
            self.sample.resize(n, 0);
            self.sample_valid.resize(n, false);
            let e = if n == 0 {
                0.0
            } else {
                let r = crate::source::read_holes(
                    source,
                    off,
                    &mut self.sample,
                    Some(&mut self.sample_valid),
                    Some((deadline, 1)),
                );
                let got = r.covered;
                patches.apply_to(&mut self.sample[..got], off);
                for (p, _, new) in patches.segments(off..off + got as u64) {
                    let i = (p - off) as usize;
                    self.sample_valid[i..i + new.len()].fill(true);
                }
                // Энтропия всех прочитанных байт выборки (дырки пропущены).
                // Прочитанные байты сдвигаются к началу выборки на месте.
                let mut w = 0usize;
                for i in 0..got {
                    if self.sample_valid[i] {
                        self.sample[w] = self.sample[i];
                        w += 1;
                    }
                }
                shannon(&self.sample[..w]) / 8.0
            };
            if let Some(slot) = self.entropy.get_mut(b) {
                *slot = (e.clamp(0.0, 1.0) * 255.0).round() as u8;
                self.has[b] = true;
                self.fresh[b] = true;
            }
            self.entropy_runs += 1;
            if Instant::now() >= deadline {
                break;
            }
        }
        self.queue.is_empty()
    }

    pub fn invalidate(&mut self) {
        self.key = None;
    }

    /// Bucket смещения. Отображение пропорциональное — корректно и когда
    /// байт меньше, чем bucket'ов (короткий источник в высокой полосе).
    #[inline]
    pub fn bucket_of(&self, offset: u64) -> usize {
        if self.buckets == 0 || self.len == 0 {
            return 0;
        }
        let b =
            (u128::from(offset.min(self.len - 1)) * self.buckets as u128) / u128::from(self.len);
        (b as usize).min(self.buckets - 1)
    }

    /// Смещение начала bucket'а.
    #[inline]
    pub fn offset_of_bucket(&self, b: usize) -> u64 {
        if self.buckets == 0 || self.len == 0 {
            return 0;
        }
        let off = (b as u128 * u128::from(self.len)) / self.buckets as u128;
        (off as u64).min(self.len - 1)
    }

    /// Последний bucket, который покрывает байты до `end` (эксклюзивно).
    /// Для коротких источников один байт занимает несколько bucket'ов —
    /// [`OverviewCache::bucket_of`] даёт только первый из них.
    #[inline]
    pub fn last_bucket_before(&self, end: u64) -> usize {
        if self.buckets == 0 || self.len == 0 || end == 0 {
            return 0;
        }
        let end = end.min(self.len);
        let b = (u128::from(end) * self.buckets as u128 - 1) / u128::from(self.len);
        (b as usize).min(self.buckets - 1)
    }

    /// Смещение за последним байтом bucket'а (эксклюзивно).
    #[inline]
    pub fn bucket_end(&self, b: usize) -> u64 {
        if self.buckets == 0 || self.len == 0 {
            return 0;
        }
        if b + 1 >= self.buckets {
            return self.len;
        }
        let off = ((b as u128 + 1) * u128::from(self.len)) / self.buckets as u128;
        (off as u64).min(self.len)
    }

    /// Смещение по доле высоты `t ∈ [0, 1]`.
    pub fn offset_at(&self, t: f32) -> u64 {
        let n = self.buckets;
        if n == 0 {
            return 0;
        }
        let b = (f64::from(t.clamp(0.0, 1.0)) * n as f64) as usize;
        self.offset_of_bucket(b.min(n - 1))
    }

    /// Нарисовать полосу.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        painter: &Painter,
        rect: Rect,
        theme: &HexTheme,
        mode: OverviewMode,
        viewport: Option<(u64, u64)>,
        search: &[u64],
        bookmarks: &Bookmarks,
        base: u64,
    ) {
        painter.rect_filled(rect, 0.0, theme.overview_bg);
        let n = self.colors.len();
        if n == 0 || self.len == 0 {
            return;
        }
        let top = rect.top();
        let (regions_rect, entropy_rect) = match mode {
            OverviewMode::Both => {
                let mid = rect.left() + rect.width() * 0.5;
                (
                    Some(Rect::from_min_max(
                        rect.left_top(),
                        Pos2::new(mid, rect.bottom()),
                    )),
                    Some(Rect::from_min_max(
                        Pos2::new(mid, rect.top()),
                        rect.right_bottom(),
                    )),
                )
            }
            OverviewMode::Regions => (Some(rect), None),
            OverviewMode::Entropy => (None, Some(rect)),
            OverviewMode::Off => (None, None),
        };
        let mut mesh = Mesh::default();
        // Слитые прогоны одинакового цвета → меньше вершин.
        let mut emit = |r: Rect, colors: &dyn Fn(usize) -> Color32| {
            let mut i = 0usize;
            while i < n {
                let c = colors(i);
                let mut j = i + 1;
                while j < n && colors(j) == c {
                    j += 1;
                }
                if c != theme.overview_bg {
                    let y0 = top + i as f32;
                    let y1 = top + j as f32;
                    mesh.add_colored_rect(
                        Rect::from_min_max(Pos2::new(r.left(), y0), Pos2::new(r.right(), y1)),
                        c,
                    );
                }
                i = j;
            }
        };
        if let Some(r) = regions_rect {
            emit(r, &|i| self.colors[i]);
        }
        if let Some(r) = entropy_rect {
            emit(r, &|i| {
                if self.has.get(i).copied().unwrap_or(false) {
                    theme.entropy_color(f32::from(self.entropy[i]) / 255.0)
                } else {
                    theme.overview_bg
                }
            });
        }
        // Тики закладок (слева) и совпадений (справа).
        let tick_w = (rect.width() * 0.25).clamp(2.0, 4.0);
        for (addr, _) in bookmarks.iter() {
            let off = addr.wrapping_sub(base);
            if off < self.len {
                let y = top + self.bucket_of(off) as f32;
                mesh.add_colored_rect(
                    Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(tick_w, 1.0)),
                    theme.bookmark,
                );
            }
        }
        if !search.is_empty() {
            let stride = (search.len() / 4096).max(1);
            let mut last_b = usize::MAX;
            for &off in search.iter().step_by(stride) {
                let b = self.bucket_of(off);
                if b == last_b {
                    continue;
                }
                last_b = b;
                mesh.add_colored_rect(
                    Rect::from_min_size(
                        Pos2::new(rect.right() - tick_w, top + b as f32),
                        Vec2::new(tick_w, 1.0),
                    ),
                    theme.search_current,
                );
            }
        }
        if !mesh.is_empty() {
            painter.add(Shape::mesh(mesh));
        }
        // Индикатор viewport.
        if let Some((lo, hi)) = viewport {
            let b0 = self.bucket_of(lo) as f32;
            let b1 =
                (self.last_bucket_before(hi.max(lo.saturating_add(1))) as f32 + 1.0).max(b0 + 2.0);
            let r = Rect::from_min_max(
                Pos2::new(rect.left(), top + b0),
                Pos2::new(rect.right(), (top + b1).min(rect.bottom())),
            );
            painter.rect_filled(r, 0.0, theme.overview_viewport);
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme.accent), StrokeKind::Inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::Region;

    #[test]
    fn region_colors_by_coverage_and_entropy_steps() {
        let np = Patches::new();
        let mut regions = HexRegions::new();
        regions.add(Region::new(0x1000..0x1400, Color32::RED, "a"));
        regions.add(Region::new(0x1400..0x1600, Color32::GREEN, "b").layer(1));
        let theme = HexTheme::dark();
        let mut ov = OverviewCache::default();
        // 0x800 байт, 8 bucket'ов по 0x100.
        assert!(ov.ensure(
            0x800,
            0x1000,
            &regions,
            OverviewMode::Both,
            8,
            0,
            &np,
            &theme
        ));
        assert!(!ov.ensure(
            0x800,
            0x1000,
            &regions,
            OverviewMode::Both,
            8,
            0,
            &np,
            &theme
        ));
        assert_eq!(ov.bytes_per_bucket, 0x100);
        let bg = theme.overview_bg;
        assert_ne!(ov.colors[0], bg);
        assert_eq!(ov.colors[0], ov.colors[3], "полное покрытие — один цвет");
        assert_eq!(ov.colors[4], ov.colors[5]);
        assert_ne!(ov.colors[4], ov.colors[0], "другой регион");
        assert_eq!(ov.colors[6], bg);
        assert_eq!(ov.colors[7], bg);
        // Частичное покрытие светлее полного (ближе к фону).
        let mut r2 = HexRegions::new();
        r2.add(Region::new(0x1000..0x1080, Color32::RED, "half"));
        let mut ov2 = OverviewCache::default();
        ov2.ensure(0x800, 0x1000, &r2, OverviewMode::Regions, 8, 0, &np, &theme);
        assert_ne!(ov2.colors[0], ov.colors[0]);
        assert_ne!(ov2.colors[0], bg);
        // Энтропия: данные — половина нулей, половина случайных.
        let mut data = vec![0u8; 0x400];
        data.extend((0..0x400u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8));
        assert!(ov.needs_work(OverviewMode::Both));
        let mut steps = 0;
        while !ov.step(&data, &Patches::new(), Duration::from_nanos(1)) {
            steps += 1;
            assert!(steps < 100);
        }
        assert!(steps >= 1, "бюджет дробит работу");
        assert!(!ov.needs_work(OverviewMode::Both));
        assert_eq!(ov.entropy[0], 0);
        assert!(ov.entropy[7] > 150);
        assert_eq!(ov.bucket_of(0x2FF), 2);
        assert_eq!(ov.offset_of_bucket(3), 0x300);
        assert_eq!(ov.offset_at(0.0), 0);
        assert_eq!(ov.offset_at(1.0), 0x700);
        assert_eq!(ov.offset_at(0.5), 0x400);
        // Смена только версии регионов не сбрасывает энтропию.
        regions.add(Region::new(0x1700..0x1800, Color32::BLUE, "c"));
        assert!(ov.ensure(
            0x800,
            0x1000,
            &regions,
            OverviewMode::Both,
            8,
            0,
            &np,
            &theme
        ));
        assert!(!ov.needs_work(OverviewMode::Both));
        assert_ne!(ov.colors[7], bg);
        // Смена версии источника — сбрасывает.
        assert!(ov.ensure(
            0x800,
            0x1000,
            &regions,
            OverviewMode::Both,
            8,
            1,
            &np,
            &theme
        ));
        assert!(ov.needs_work(OverviewMode::Both));
    }

    #[test]
    fn short_source_maps_over_whole_bar() {
        let np = Patches::new();
        let theme = HexTheme::dark();
        let mut regions = HexRegions::new();
        regions.add(Region::new(5..10, Color32::RED, "r"));
        let mut ov = OverviewCache::default();
        // 10 байт на 100 bucket'ов: источник должен занимать всю полосу.
        assert!(ov.ensure(10, 0, &regions, OverviewMode::Regions, 100, 0, &np, &theme));
        assert_eq!(ov.bucket_of(0), 0);
        assert_eq!(ov.bucket_of(9), 90);
        assert_eq!(
            ov.last_bucket_before(10),
            99,
            "последний байт занимает хвост полосы"
        );
        assert_eq!(ov.offset_at(0.0), 0);
        assert_eq!(ov.offset_at(1.0), 9);
        assert_eq!(ov.offset_at(0.5), 5);
        // Половина полосы окрашена регионом [5, 10).
        let bg = theme.overview_bg;
        let colored = ov.colors.iter().filter(|&&c| c != bg).count();
        assert!((45..=55).contains(&colored), "{colored}");
        assert_eq!(ov.colors[0], bg);
        assert_ne!(ov.colors[99], bg);
        // Границы bucket'ов непрерывны.
        for b in 0..99 {
            assert_eq!(ov.bucket_end(b), ov.offset_of_bucket(b + 1));
        }
        assert_eq!(ov.bucket_end(99), 10);
    }

    #[test]
    fn empty_and_zero_buckets() {
        let np = Patches::new();
        let theme = HexTheme::dark();
        let regions = HexRegions::new();
        let mut ov = OverviewCache::default();
        assert!(ov.ensure(0, 0, &regions, OverviewMode::Regions, 10, 0, &np, &theme));
        assert!(!ov.needs_work(OverviewMode::Entropy));
        assert_eq!(ov.offset_at(0.7), 0);
        let mut ov = OverviewCache::default();
        assert!(ov.ensure(100, 0, &regions, OverviewMode::Entropy, 0, 0, &np, &theme));
        assert!(ov.step(&vec![0u8; 100], &Patches::new(), Duration::from_secs(1)));
        assert_eq!(ov.bucket_of(50), 0);
    }

    #[test]
    fn patch_recomputes_only_touched_buckets_without_flicker() {
        let theme = HexTheme::dark();
        let regions = HexRegions::new();
        let data = vec![0u8; 0x800];
        let mut p = Patches::new();
        let mut ov = OverviewCache::default();
        ov.ensure(0x800, 0, &regions, OverviewMode::Both, 8, 0, &p, &theme);
        while !ov.step(&data, &p, Duration::from_secs(1)) {}
        assert_eq!(ov.entropy_runs, 8);
        let rebuilds = ov.rebuilds;
        // Правка в bucket 2 (0x200..0x300).
        assert!(p.splice(0x250, &[0; 4], &[1, 2, 3, 4]));
        assert!(!ov.ensure(0x800, 0, &regions, OverviewMode::Both, 8, 0, &p, &theme));
        assert_eq!(ov.rebuilds, rebuilds, "цвета регионов от патчей не зависят");
        assert!(ov.needs_work(OverviewMode::Both));
        assert!(ov.progress() < 1.0);
        assert!(ov.has[2], "до пересчёта рисуется прежнее значение");
        while !ov.step(&data, &p, Duration::from_secs(1)) {}
        assert_eq!(ov.entropy_runs, 9, "пересчитан один bucket, не восемь");
        assert!(ov.entropy[2] > 0);
        assert_eq!(ov.entropy[3], 0);
        // Журнал переполнен — пересчёт всего, но тоже без сброса значений.
        for i in 0..200u64 {
            let _ = p.set(i * 8, 0, 1);
        }
        ov.ensure(0x800, 0, &regions, OverviewMode::Both, 8, 0, &p, &theme);
        assert!(ov.has.iter().all(|&h| h));
        while !ov.step(&data, &p, Duration::from_secs(1)) {}
        assert_eq!(ov.entropy_runs, 17);
    }

    #[test]
    fn region_below_base_is_clipped_not_wrapped() {
        let np = Patches::new();
        let theme = HexTheme::dark();
        let mut regions = HexRegions::new();
        // Регион заходит на источник слева: [base - 0x800, base + 0x80).
        regions.add(Region::new(0x800..0x1080, Color32::RED, "x"));
        let mut ov = OverviewCache::default();
        ov.ensure(
            0x800,
            0x1000,
            &regions,
            OverviewMode::Regions,
            16,
            0,
            &np,
            &theme,
        );
        let bg = theme.overview_bg;
        assert_ne!(
            ov.colors[0], bg,
            "начало источника окрашено (раньше регион терялся)"
        );
        assert_eq!(ov.colors[15], bg, "конец — нет");
    }
}
