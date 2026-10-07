//! Прямоугольники символьного выделения без обхода невидимого хвоста галлеи.

use egui::{Galley, Pos2, Rect};
use std::{
    ops::Range,
    sync::{Arc, Weak},
};

/// Префиксы относятся к конкретной фактической галлее, включая её font/DPI.
/// Содержимое исходной строки не усекается. Память — usize на visual row.
#[derive(Clone, Debug, Default)]
pub(crate) struct GalleyRows {
    galley: Option<Weak<Galley>>,
    starts: Vec<usize>,
}

#[derive(Clone, Copy)]
pub(crate) struct SpanGeometry {
    pub pos: Pos2,
    pub row: Rect,
    pub row_h: f32,
    pub clip: Rect,
}

impl GalleyRows {
    fn refresh(&mut self, galley: &Arc<Galley>) {
        if self
            .galley
            .as_ref()
            .is_some_and(|old| Weak::ptr_eq(old, &Arc::downgrade(galley)))
        {
            return;
        }
        self.galley = Some(Arc::downgrade(galley));
        self.starts.clear();
        if galley.rows.len() > 1 {
            self.starts.reserve(galley.rows.len() + 1);
            let mut start = 0usize;
            self.starts.push(start);
            for row in &galley.rows {
                start = start.saturating_add(row.char_count_including_newline().0);
                self.starts.push(start);
            }
        }
    }

    /// Возвращает число рассмотренных visual rows, а не число эмитированных
    /// фигур. Первый multiline вызов строит префиксы; idle использует два
    /// бинарных поиска и пересечение selection/viewport. Caller хранит кеш
    /// рядом с галлеей и переносит его вместе со слотом.
    pub(crate) fn for_each_span_rect(
        &mut self,
        galley: &Arc<Galley>,
        geometry: SpanGeometry,
        range: Range<usize>,
        mut emit: impl FnMut(Rect),
    ) -> usize {
        let a = range.start.min(range.end);
        let b = range.start.max(range.end);
        self.refresh(galley);
        if galley.rows.len() <= 1 {
            // Прежний однострочный путь не требует индексирования.
            emit(crate::widget::span_rect(
                galley,
                geometry.pos,
                a,
                b,
                geometry.row,
            ));
            return 1;
        }
        if a == b
            || !geometry.clip.is_positive()
            || !geometry.row_h.is_finite()
            || geometry.row_h <= 0.0
        {
            return 0;
        }
        let n = galley.rows.len();
        let selected_first = self.starts[1..].partition_point(|&end| end <= a);
        let selected_last = self.starts[..n].partition_point(|&start| start < b);
        // Формулы совпадают с прежним полным обходом: не подменяем row_h
        // метриками glyph mesh и не сдвигаем highlight относительно строки.
        let visible_first = first_matching(n, |i| {
            geometry.row.top() + i as f32 * geometry.row_h + geometry.row_h - 1.0
                > geometry.clip.top()
        });
        let visible_last = first_matching(n, |i| {
            geometry.row.top() + i as f32 * geometry.row_h + 1.0 >= geometry.clip.bottom()
        });
        let first = selected_first.max(visible_first);
        let last = selected_last.min(visible_last);
        if first >= last {
            return 0;
        }
        for i in first..last {
            let placed = &galley.rows[i];
            let start = self.starts[i];
            let end = start.saturating_add(placed.char_count_excluding_newline().0);
            let lo = a.max(start);
            let hi = b.min(end);
            if lo >= hi {
                continue;
            }
            use egui::epaint::text::CharIndex;
            let x0 = geometry.pos.x + placed.pos.x + placed.x_offset(CharIndex(lo - start));
            let x1 = geometry.pos.x + placed.pos.x + placed.x_offset(CharIndex(hi - start));
            let top = geometry.row.top() + i as f32 * geometry.row_h;
            let rect = Rect::from_min_max(
                Pos2::new(x0, top + 1.0),
                Pos2::new(x1, top + geometry.row_h - 1.0),
            );
            if rect.intersect(geometry.clip).is_positive() {
                emit(rect);
            }
        }
        last - first
    }
}

/// Первое true у монотонного предиката по индексам [0, n).
fn first_matching(n: usize, matches: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if matches(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, FontId};
    use egui_test_rig::Rig;

    fn layout(rig: &Rig, text: &str, size: f32) -> Arc<Galley> {
        let mut galley = None;
        rig.frame(vec![], |ui| {
            let mut job = egui::text::LayoutJob::simple(
                text.to_owned(),
                FontId::monospace(size),
                Color32::WHITE,
                f32::INFINITY,
            );
            job.sections[0].format.line_height = Some(20.0);
            galley = Some(ui.painter().layout_job(job));
        });
        galley.unwrap()
    }

    // Независимый прежний полный обход, с отсечением только после построения
    // прямоугольника. Намеренно не использует кеш или бинарные поиски.
    fn naive(galley: &Galley, g: SpanGeometry, range: Range<usize>) -> Vec<Rect> {
        let mut output = Vec::new();
        naive_into(galley, g, range, &mut output);
        output
    }

    fn naive_into(galley: &Galley, g: SpanGeometry, range: Range<usize>, output: &mut Vec<Rect>) {
        let (a, b) = (range.start.min(range.end), range.start.max(range.end));
        if galley.rows.len() <= 1 {
            output.push(crate::widget::span_rect(galley, g.pos, a, b, g.row));
            return;
        }
        let mut start = 0;
        for (i, row) in galley.rows.iter().enumerate() {
            let end = start + row.char_count_excluding_newline().0;
            let (lo, hi) = (a.max(start), b.min(end));
            if lo < hi {
                use egui::epaint::text::CharIndex;
                let x0 = g.pos.x + row.pos.x + row.x_offset(CharIndex(lo - start));
                let x1 = g.pos.x + row.pos.x + row.x_offset(CharIndex(hi - start));
                let top = g.row.top() + i as f32 * g.row_h;
                let rect = Rect::from_min_max(
                    Pos2::new(x0, top + 1.0),
                    Pos2::new(x1, top + g.row_h - 1.0),
                );
                if rect.intersect(g.clip).is_positive() {
                    output.push(rect);
                }
            }
            start += row.char_count_including_newline().0;
            if start >= b {
                break;
            }
        }
    }

    fn geometry(top: f32) -> SpanGeometry {
        SpanGeometry {
            pos: Pos2::new(10.0, top),
            row: Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(300.0, top + 200_000.0)),
            row_h: 20.0,
            clip: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(300.0, 100.0)),
        }
    }

    #[test]
    fn clipped_rows_equal_full_oracle_for_unicode_newlines_and_extreme_ranges() {
        let rig = Rig::new([320.0, 200.0]);
        let galley = layout(&rig, "α界😀\n\nsecond\nя\nlast\n", 13.0);
        let chars = galley.text().chars().count();
        let mut cache = GalleyRows::default();
        let ranges = [
            0..usize::MAX,
            Range {
                start: usize::MAX,
                end: 0,
            },
            1..chars - 1,
            2..3,
            3..4,
            4..5,
            0..0,
            chars..usize::MAX,
            usize::MAX..usize::MAX,
        ];
        for top in [0.0, -40.0, -80.0, -100.0, 100.0, -200.0] {
            for range in &ranges {
                let g = geometry(top);
                let expected = naive(&galley, g, range.clone());
                let mut actual = Vec::new();
                cache.for_each_span_rect(&galley, g, range.clone(), |rect| actual.push(rect));
                assert_eq!(actual, expected, "top={top}, range={range:?}");
            }
        }
    }

    #[test]
    fn actual_arc_replacement_refreshes_prefixes_and_single_line_matches_legacy() {
        let rig = Rig::new([320.0, 200.0]);
        let first = layout(&rig, "a\nbbbb\n界", 13.0);
        let second = layout(&rig, "long first\nя\n", 17.0);
        let single = layout(&rig, "one", 13.0);
        let mut cache = GalleyRows::default();
        for galley in [&first, &second, &first, &single] {
            let g = geometry(0.0);
            let range = 0..galley.text().chars().count();
            let mut actual = Vec::new();
            cache.for_each_span_rect(galley, g, range.clone(), |r| actual.push(r));
            assert_eq!(actual, naive(galley, g, range));
            assert!(Weak::ptr_eq(
                cache.galley.as_ref().unwrap(),
                &Arc::downgrade(galley)
            ));
        }
        assert!(
            cache.starts.is_empty(),
            "одна строка не удерживает прежние префиксы"
        );
    }

    #[test]
    fn tail_visit_count_is_bounded_by_viewport_and_same_arc_keeps_prefix_storage() {
        let rig = Rig::new([320.0, 200.0]);
        let galley = layout(&rig, &"я😀\n".repeat(10_000), 13.0);
        let mut cache = GalleyRows::default();
        cache.refresh(&galley);
        let pointer = cache.starts.as_ptr();
        for top in [0.0, -100_000.0, -199_900.0] {
            let mut actual = Vec::new();
            let visited =
                cache.for_each_span_rect(&galley, geometry(top), 0..usize::MAX, |r| actual.push(r));
            assert!(visited <= 6, "visits={visited}");
            assert_eq!(actual, naive(&galley, geometry(top), 0..usize::MAX));
            assert_eq!(cache.starts.as_ptr(), pointer);
        }
    }

    #[test]
    #[ignore = "ручной same-binary release pilot; без временных порогов в gate"]
    fn release_pilot_full_scan_versus_indexed_visible_rows() {
        use std::{hint::black_box, time::Instant};
        let rig = Rig::new([320.0, 200.0]);
        for rows in [1_000, 100_000] {
            let galley = layout(&rig, &"α界😀\n".repeat(rows), 13.0);
            let mut cache = GalleyRows::default();
            cache.refresh(&galley);
            for (name, top) in [
                ("top", 0.0),
                ("middle", -(rows as f32) * 10.0),
                ("tail", -(rows as f32) * 20.0 + 100.0),
            ] {
                let g = geometry(top);
                let expected = naive(&galley, g, 0..usize::MAX);
                let mut output = Vec::with_capacity(8);
                cache.for_each_span_rect(&galley, g, 0..usize::MAX, |r| output.push(r));
                assert_eq!(output, expected);
                let (mut full, mut indexed) = (Vec::new(), Vec::new());
                for round in 0..61 {
                    for mode in if round % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let start = Instant::now();
                        if mode {
                            output.clear();
                            let visits = cache.for_each_span_rect(
                                black_box(&galley),
                                g,
                                0..usize::MAX,
                                |r| output.push(r),
                            );
                            black_box(visits);
                            black_box(&output);
                            indexed.push(start.elapsed().as_nanos());
                        } else {
                            output.clear();
                            naive_into(black_box(&galley), g, 0..usize::MAX, &mut output);
                            black_box(&output);
                            full.push(start.elapsed().as_nanos());
                        }
                    }
                }
                full.sort_unstable();
                indexed.sort_unstable();
                println!(
                    "span_rows={rows} position={name} full_median_ns={} full_p95_ns={} indexed_median_ns={} indexed_p95_ns={}",
                    full[30], full[57], indexed[30], indexed[57]
                );
            }
        }
    }
}
