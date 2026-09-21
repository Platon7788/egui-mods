//! Overview-полоса: карта всего источника — регионы и/или энтропия,
//! индикатор viewport, тики совпадений поиска и закладок.
//!
//! Один bucket = один пиксель высоты. Цвета регионов считаются проходом по
//! регионам (O(регионы + buckets)); энтропия — выборкой до 4 КиБ с начала
//! bucket'а, инкрементально по бюджету.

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
    patch_version: u64,
    theme: u64,
}

/// Кэш overview.
#[derive(Clone, Debug, Default)]
pub(crate) struct OverviewCache {
    key: Option<Key>,
    /// Цвет региона на bucket.
    pub colors: Vec<Color32>,
    /// Энтропия на bucket `0..=255`; `entropy_done` — сколько посчитано.
    pub entropy: Vec<u8>,
    pub entropy_done: usize,
    /// Байт на bucket «в среднем» (для выборки энтропии); точные границы —
    /// [`OverviewCache::offset_of_bucket`] / [`OverviewCache::bucket_end`].
    pub bytes_per_bucket: u64,
    buckets: usize,
    len: u64,
    sample: Vec<u8>,
    sample_valid: Vec<bool>,
    /// Пересборок цветов — для тестов.
    pub rebuilds: u64,
}

impl OverviewCache {
    /// Обновить по ключу. Возвращает `true` при пересборке.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure(
        &mut self,
        len: u64,
        base: u64,
        regions: &HexRegions,
        mode: OverviewMode,
        buckets: usize,
        source_version: u64,
        patch_version: u64,
        theme: &HexTheme,
    ) -> bool {
        let key = Key {
            len,
            base,
            regions_version: regions.version(),
            buckets,
            mode,
            source_version,
            patch_version,
            theme: theme.fingerprint(),
        };
        if self.key == Some(key) {
            return false;
        }
        let entropy_stale = self.key.is_none_or(|k| {
            k.len != len
                || k.buckets != buckets
                || k.source_version != source_version
                || k.patch_version != patch_version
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
            self.entropy_done = 0;
        }
        if buckets == 0 || len == 0 {
            // Нечего считать — энтропия «готова».
            self.entropy_done = self.entropy.len();
            return true;
        }
        if matches!(mode, OverviewMode::Regions | OverviewMode::Both) {
            let a0 = base;
            let a1 = base.wrapping_add(len);
            let range = if a1 > a0 { a0..a1 } else { a0..u64::MAX };
            regions.for_range_all(range, |id| {
                let Some(r) = regions.get(id) else { return };
                let s = r.start.wrapping_sub(base).min(len);
                let e = r.end.wrapping_sub(base).min(len);
                if e <= s {
                    return;
                }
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

    /// Нужен ли ещё расчёт энтропии.
    pub fn needs_work(&self, mode: OverviewMode) -> bool {
        matches!(mode, OverviewMode::Entropy | OverviewMode::Both)
            && self.entropy_done < self.entropy.len()
    }

    /// Посчитать энтропию bucket'ов до исчерпания бюджета. Возвращает `true`,
    /// если всё посчитано.
    pub fn step(&mut self, source: &dyn HexSource, patches: &Patches, budget: Duration) -> bool {
        let t0 = Instant::now();
        while self.entropy_done < self.entropy.len() {
            let b = self.entropy_done;
            let off = self.offset_of_bucket(b);
            let span = self.bucket_end(b).saturating_sub(off);
            let n = (span.min(SAMPLE as u64)) as usize;
            let n = n.min(self.len.saturating_sub(off) as usize);
            self.sample.resize(n, 0);
            self.sample_valid.resize(n, false);
            let e = if n == 0 {
                0.0
            } else {
                crate::source::read_with_holes(
                    source,
                    off,
                    &mut self.sample,
                    &mut self.sample_valid,
                );
                patches.apply_to(&mut self.sample, off);
                let valid_end = self.sample_valid.iter().position(|&v| !v).unwrap_or(n);
                shannon(&self.sample[..valid_end]) / 8.0
            };
            self.entropy[b] = (e.clamp(0.0, 1.0) * 255.0).round() as u8;
            self.entropy_done += 1;
            if t0.elapsed() >= budget {
                break;
            }
        }
        self.entropy_done >= self.entropy.len()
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
            let done = self.entropy_done;
            emit(r, &|i| {
                if i < done {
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
        let mut regions = HexRegions::new();
        regions.add(Region::new(0x1000..0x1400, Color32::RED, "a"));
        regions.add(Region::new(0x1400..0x1600, Color32::GREEN, "b").layer(1));
        let theme = HexTheme::dark();
        let mut ov = OverviewCache::default();
        // 0x800 байт, 8 bucket'ов по 0x100.
        assert!(ov.ensure(0x800, 0x1000, &regions, OverviewMode::Both, 8, 0, 0, &theme));
        assert!(!ov.ensure(0x800, 0x1000, &regions, OverviewMode::Both, 8, 0, 0, &theme));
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
        ov2.ensure(0x800, 0x1000, &r2, OverviewMode::Regions, 8, 0, 0, &theme);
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
        assert!(ov.ensure(0x800, 0x1000, &regions, OverviewMode::Both, 8, 0, 0, &theme));
        assert!(!ov.needs_work(OverviewMode::Both));
        assert_ne!(ov.colors[7], bg);
        // Смена версии источника — сбрасывает.
        assert!(ov.ensure(0x800, 0x1000, &regions, OverviewMode::Both, 8, 1, 0, &theme));
        assert!(ov.needs_work(OverviewMode::Both));
    }

    #[test]
    fn short_source_maps_over_whole_bar() {
        let theme = HexTheme::dark();
        let mut regions = HexRegions::new();
        regions.add(Region::new(5..10, Color32::RED, "r"));
        let mut ov = OverviewCache::default();
        // 10 байт на 100 bucket'ов: источник должен занимать всю полосу.
        assert!(ov.ensure(10, 0, &regions, OverviewMode::Regions, 100, 0, 0, &theme));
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
        let theme = HexTheme::dark();
        let regions = HexRegions::new();
        let mut ov = OverviewCache::default();
        assert!(ov.ensure(0, 0, &regions, OverviewMode::Regions, 10, 0, 0, &theme));
        assert!(!ov.needs_work(OverviewMode::Entropy));
        assert_eq!(ov.offset_at(0.7), 0);
        let mut ov = OverviewCache::default();
        assert!(ov.ensure(100, 0, &regions, OverviewMode::Entropy, 0, 0, 0, &theme));
        assert!(ov.step(&vec![0u8; 100], &Patches::new(), Duration::from_secs(1)));
        assert_eq!(ov.bucket_of(50), 0);
    }
}
