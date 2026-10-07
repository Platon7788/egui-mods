//! Раскладка xref-стрелок по дорожкам (lane-packing).
//!
//! Классика IDA: короткие переходы ложатся ближе к тексту (дорожка 0),
//! длинные — дальше. Жадный алгоритм: стрелки сортируем по длине, каждой
//! даём первую дорожку, где её интервал `[lo, hi]` не пересекается с уже
//! лежащими. Переполнение `max_lanes` — в последнюю дорожку (наложение
//! лучше, чем пропажа стрелки).

use crate::types::JumpArrow;
use std::collections::BTreeMap;

/// Переиспользуемые буферы lane-packing. Векторы сохраняют ёмкость;
/// деревья используются только после исчерпания бюджета линейного поиска.
/// Их узлы освобождаются и выделяются заново при следующем таком переходе.
#[derive(Debug, Default)]
pub struct LaneScratch {
    order: Vec<usize>,
    linear: Vec<Vec<(usize, usize)>>,
    lanes: Vec<BTreeMap<usize, usize>>,
}

/// Дорожка для каждой стрелки (индекс совпадает с `arrows`).
#[must_use]
pub fn assign_lanes(arrows: &[JumpArrow], max_lanes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    assign_lanes_into(arrows, max_lanes, &mut LaneScratch::default(), &mut out);
    out
}

/// То же, в переиспользуемые буферы.
pub fn assign_lanes_into(
    arrows: &[JumpArrow],
    max_lanes: usize,
    scratch: &mut LaneScratch,
    out: &mut Vec<u8>,
) {
    // До измеренного порога 512 сохраняем прежний путь. В большом окне
    // первая проверка каждой дорожки ограничена L*N (L <= 255), хвосты
    // получают бюджет 32*N с превышением не больше N внутри последней
    // дорожки. После него переходим к деревьям: всего <= (L+33)*N
    // линейных сравнений, затем поиск в объединениях интервалов.
    let budget = (arrows.len() > 512).then(|| arrows.len().saturating_mul(32));
    assign_lanes_budgeted(arrows, max_lanes, scratch, out, budget);
}

fn assign_lanes_budgeted(
    arrows: &[JumpArrow],
    max_lanes: usize,
    scratch: &mut LaneScratch,
    out: &mut Vec<u8>,
    budget: Option<usize>,
) -> bool {
    out.clear();
    out.resize(arrows.len(), 0);
    if arrows.is_empty() {
        return false;
    }
    let max_lanes = max_lanes.clamp(1, u8::MAX as usize);
    let order = &mut scratch.order;
    order.clear();
    order.extend(0..arrows.len());
    // Стабильность равных (span, lo) эквивалентна ключу (span, lo, index).
    // Прежняя сортировка сохраняет быстрый путь упорядоченного входа;
    // её временные аллокации также входят в замер.
    order.sort_by_key(|&i| (arrows[i].span(), arrows[i].lo()));

    let lanes = &mut scratch.lanes;
    let linear = &mut scratch.linear;
    for l in linear.iter_mut() {
        l.clear();
    }
    let mut used = 0usize;
    let mut comparisons = 0usize;
    let mut promoted = false;
    for &i in order.iter() {
        let a = &arrows[i];
        let (lo, hi) = (a.lo(), a.hi());
        let mut placed = None;
        if !promoted {
            if let Some(budget) = budget {
                for (k, occupied) in linear.iter().enumerate().take(used) {
                    let Some((&(l, h), tail)) = occupied.split_first() else {
                        placed = Some(k);
                        break;
                    };
                    // Обычный плотный набор конфликтует сразу: этот
                    // ограниченный L*N путь не платит за учёт бюджета.
                    if hi >= l && h >= lo {
                        continue;
                    }
                    // Считаем только реально просмотренный хвост,
                    // без счётчика внутри предиката. Проверяем бюджет
                    // до выбора дорожки и повторяем стрелку при переходе.
                    let collision = tail.iter().position(|&(l, h)| hi >= l && h >= lo);
                    comparisons =
                        comparisons.saturating_add(collision.map_or(tail.len(), |index| index + 1));
                    if comparisons >= budget {
                        promoted = true;
                        break;
                    }
                    if collision.is_none() {
                        placed = Some(k);
                        break;
                    }
                }
                if promoted {
                    for lane in lanes.iter_mut() {
                        lane.clear();
                    }
                    for (k, occupied) in linear.iter_mut().enumerate().take(used) {
                        if lanes.len() <= k {
                            lanes.push(BTreeMap::new());
                        }
                        for (l, h) in occupied.drain(..) {
                            insert_union(&mut lanes[k], l, h);
                        }
                    }
                }
            } else {
                placed = linear
                    .iter()
                    .take(used)
                    .position(|occupied| occupied.iter().all(|&(l, h)| hi < l || h < lo));
            }
        }
        if promoted {
            // Повторяем текущую стрелку с первой дорожки: частичный
            // линейный поиск не должен менять точный first-fit результат.
            placed = lanes.iter().take(used).position(|occupied| {
                occupied
                    .range(..=hi)
                    .next_back()
                    .is_none_or(|(_, &h)| h < lo)
            });
        }
        let k = match placed {
            Some(k) => k,
            None if used < max_lanes => {
                if promoted {
                    if lanes.len() <= used {
                        lanes.push(BTreeMap::new());
                    }
                } else if linear.len() <= used {
                    linear.push(Vec::new());
                }
                used += 1;
                used - 1
            }
            None => max_lanes - 1,
        };
        if promoted {
            insert_union(&mut lanes[k], lo, hi);
        } else {
            linear[k].push((lo, hi));
        }
        out[i] = k as u8;
    }
    promoted
}

/// Переполнение может принудительно положить пересекающуюся стрелку в
/// последнюю дорожку. Объединяем интервалы, чтобы predecessor-проверка
/// оставалась верной и для этой дорожки. Соседство без общей точки не
/// объединяется; арифметика hi + 1 не нужна даже на usize::MAX.
fn insert_union(lane: &mut BTreeMap<usize, usize>, mut lo: usize, mut hi: usize) {
    if let Some((&start, &end)) = lane.range(..=lo).next_back()
        && end >= lo
    {
        lo = start;
        hi = hi.max(end);
        lane.remove(&start);
    }
    while let Some((&start, &end)) = lane.range(lo..=hi).next() {
        hi = hi.max(end);
        lane.remove(&start);
    }
    lane.insert(lo, hi);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ArrowKind;

    /// Прежняя буквальная модель: хранит все интервалы и просматривает
    /// каждый из них. Не использует union и production-методы границ.
    #[derive(Default)]
    struct LinearScratch {
        order: Vec<usize>,
        lanes: Vec<Vec<(usize, usize)>>,
    }

    fn linear_oracle_into(
        arrows: &[JumpArrow],
        max_lanes: usize,
        scratch: &mut LinearScratch,
        out: &mut Vec<u8>,
    ) {
        out.clear();
        out.resize(arrows.len(), 0);
        if arrows.is_empty() {
            return;
        }
        let max_lanes = max_lanes.clamp(1, 255);
        scratch.order.clear();
        scratch.order.extend(0..arrows.len());
        scratch.order.sort_by_key(|&i| {
            let a = &arrows[i];
            let lo = a.from_line.min(a.to_line);
            let hi = a.from_line.max(a.to_line);
            (hi - lo, lo)
        });
        for lane in &mut scratch.lanes {
            lane.clear();
        }
        let mut used = 0;
        for &i in &scratch.order {
            let a = &arrows[i];
            let lo = a.from_line.min(a.to_line);
            let hi = a.from_line.max(a.to_line);
            let free =
                scratch.lanes.iter().take(used).position(|occupied| {
                    occupied.iter().all(|&(start, end)| hi < start || end < lo)
                });
            let lane = match free {
                Some(lane) => lane,
                None if used < max_lanes => {
                    if scratch.lanes.len() <= used {
                        scratch.lanes.push(Vec::new());
                    }
                    used += 1;
                    used - 1
                }
                None => max_lanes - 1,
            };
            scratch.lanes[lane].push((lo, hi));
            out[i] = lane as u8;
        }
    }

    fn random(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    fn assert_oracle(
        arrows: &[JumpArrow],
        limit: usize,
        scratch: &mut LaneScratch,
        linear: &mut LinearScratch,
        actual: &mut Vec<u8>,
        expected: &mut Vec<u8>,
    ) {
        linear_oracle_into(arrows, limit, linear, expected);
        assign_lanes_into(arrows, limit, scratch, actual);
        assert_eq!(actual, expected, "limit={limit}, arrows={arrows:?}");
        for lane in &scratch.lanes {
            let mut previous_end = None;
            for (&lo, &hi) in lane {
                assert!(lo <= hi);
                assert!(previous_end.is_none_or(|end| end < lo));
                previous_end = Some(hi);
            }
        }
    }

    fn j(from: usize, to: usize) -> JumpArrow {
        JumpArrow {
            from_line: from,
            to_line: to,
            kind: ArrowKind::Direct,
        }
    }

    #[test]
    fn empty_ok() {
        assert!(assign_lanes(&[], 4).is_empty());
    }

    #[test]
    fn disjoint_share_lane_zero() {
        let l = assign_lanes(&[j(0, 2), j(5, 9), j(20, 12)], 4);
        assert_eq!(l, vec![0, 0, 0]);
    }

    #[test]
    fn nested_short_inside_long_gets_inner_lane() {
        // Длинная 0..20 и короткая 5..7 внутри: короткая — дорожка 0.
        let l = assign_lanes(&[j(0, 20), j(5, 7)], 4);
        assert_eq!(l[1], 0);
        assert_eq!(l[0], 1);
    }

    #[test]
    fn touching_endpoints_conflict() {
        // Общая граница (hi == lo) — пересечение, разные дорожки.
        let l = assign_lanes(&[j(0, 5), j(5, 9)], 4);
        assert_ne!(l[0], l[1]);
    }

    #[test]
    fn overflow_clamps_to_last_lane() {
        // Пять вложенных стрелок при двух дорожках: третья и дальше — в 1.
        let arrows = [j(0, 50), j(1, 40), j(2, 30), j(3, 20), j(4, 10)];
        let l = assign_lanes(&arrows, 2);
        assert_eq!(l[4], 0);
        assert_eq!(l[3], 1);
        assert_eq!(l[2], 1);
        assert_eq!(l[0], 1);
        assert!(l.iter().all(|&k| k < 2));
    }

    #[test]
    fn exact_oracle_structured_limits_and_scratch_reuse() {
        let fixtures = [
            Vec::new(),
            vec![j(usize::MAX, usize::MAX), j(0, usize::MAX), j(0, 0)],
            vec![j(1, 5), j(5, 1), j(5, 9), j(9, 5), j(5, 5)],
            (0..320).map(|i| j(i, 640 - i)).collect(),
            (0..320).rev().map(|i| j(i * 4 + 2, i * 4)).collect(),
            (0..320).map(|_| j(7, 11)).collect(),
            vec![j(0, 30), j(4, 6), j(6, 12), j(15, 18), j(29, 31)],
        ];
        let mut scratch = LaneScratch::default();
        let mut linear = LinearScratch::default();
        let (mut actual, mut expected) = (Vec::new(), Vec::new());
        for arrows in fixtures.iter().chain(fixtures.iter().rev()) {
            for limit in [0, 1, 2, 4, 255, 256, usize::MAX] {
                assert_oracle(
                    arrows,
                    limit,
                    &mut scratch,
                    &mut linear,
                    &mut actual,
                    &mut expected,
                );
            }
        }
    }

    #[test]
    fn exact_oracle_random_inclusive_extremes_and_overflow() {
        let mut seed = 0x72C0_19AF_ACE1_u64;
        let mut scratch = LaneScratch::default();
        let mut linear = LinearScratch::default();
        let (mut actual, mut expected) = (Vec::new(), Vec::new());
        for case in 0..180 {
            let arrows: Vec<_> = (0..(case * 37 % 350))
                .map(|_| {
                    let from = (random(&mut seed) % 128) as usize;
                    let to = (random(&mut seed) % 128) as usize;
                    match case % 3 {
                        0 => j(from, to),
                        1 => j(usize::MAX - from, usize::MAX - to),
                        _ => j(from, usize::MAX - to),
                    }
                })
                .collect();
            for limit in [0, 1, 2, 4, 255, usize::MAX] {
                assert_oracle(
                    &arrows,
                    limit,
                    &mut scratch,
                    &mut linear,
                    &mut actual,
                    &mut expected,
                );
                assign_lanes_budgeted(&arrows, limit, &mut scratch, &mut actual, Some(case % 32));
                assert_eq!(actual, expected, "forced case={case}, limit={limit}");
            }
        }
    }

    #[test]
    fn overflow_union_keeps_hidden_long_predecessor() {
        let mut lane = BTreeMap::new();
        for (lo, hi) in [(0, 100), (10, 11), (40, 45), (100, usize::MAX)] {
            insert_union(&mut lane, lo, hi);
        }
        assert_eq!(lane.into_iter().collect::<Vec<_>>(), [(0, usize::MAX)]);
    }

    #[test]
    fn forced_promotion_restarts_current_arrow_and_preserves_exact_lanes() {
        let fixtures = [
            (0..350)
                .rev()
                .map(|i| j(i * 4, i * 4 + 1))
                .collect::<Vec<_>>(),
            (0..350).map(|i| j(i, usize::MAX - i)).collect(),
            (0..350).map(|i| j(i % 23, i % 23 + i % 17)).collect(),
        ];
        let mut scratch = LaneScratch::default();
        let mut linear = LinearScratch::default();
        let (mut actual, mut expected) = (Vec::new(), Vec::new());
        for (fixture, arrows) in fixtures.iter().enumerate() {
            for limit in [0, 1, 2, 4, 255, 256, usize::MAX] {
                linear_oracle_into(arrows, limit, &mut linear, &mut expected);
                for budget in [0, 1, 31, 127] {
                    let promoted = assign_lanes_budgeted(
                        arrows,
                        limit,
                        &mut scratch,
                        &mut actual,
                        Some(budget),
                    );
                    if fixture == 0 {
                        assert!(promoted, "disjoint budget={budget}");
                    } else if fixture == 1 {
                        assert!(!promoted, "dense prefix budget={budget}");
                    }
                    assert_eq!(actual, expected, "budget={budget}, limit={limit}");
                }
                assert_oracle(
                    arrows,
                    limit,
                    &mut scratch,
                    &mut linear,
                    &mut actual,
                    &mut expected,
                );
            }
        }
    }

    #[test]
    fn measured_small_threshold_preserves_exact_result_on_both_sides() {
        let mut scratch = LaneScratch::default();
        let mut linear = LinearScratch::default();
        let (mut actual, mut expected) = (Vec::new(), Vec::new());
        for n in [511, 512, 513] {
            for dense in [false, true] {
                let arrows: Vec<_> = (0..n)
                    .map(|i| {
                        if dense {
                            j(i, n * 2 - i)
                        } else {
                            j(i * 4, i * 4 + 1)
                        }
                    })
                    .collect();
                for limit in [0, 1, 4, 255, usize::MAX] {
                    assert_oracle(
                        &arrows,
                        limit,
                        &mut scratch,
                        &mut linear,
                        &mut actual,
                        &mut expected,
                    );
                }
            }
        }
    }

    /// Запускать отдельно в release с --ignored --nocapture --test-threads=1.
    /// Старый и новый пути находятся в одном бинарнике, прогреты и включают
    /// фактическую очистку/выделение map nodes. Генерация и oracle вне часов.
    #[test]
    #[ignore]
    fn benchmark_old_new_same_binary() {
        use std::hint::black_box;
        use std::time::{Duration, Instant};

        assert!(
            !std::hint::black_box(cfg!(debug_assertions)),
            "замер требует --release"
        );
        fn batch(calls: usize, mut call: impl FnMut()) -> f64 {
            let start = Instant::now();
            for _ in 0..calls {
                call();
            }
            start.elapsed().as_secs_f64() * 1e9 / calls as f64
        }
        fn samples(mut call: impl FnMut(), target: Duration) -> (usize, Vec<f64>) {
            call();
            call();
            let one = batch(1, &mut call).max(1.0);
            let calls = (target.as_secs_f64() * 1e9 / one).clamp(1.0, 100_000.0) as usize;
            (calls, Vec::with_capacity(7))
        }
        fn stats(label: &str, mut values: Vec<f64>) {
            values.sort_by(f64::total_cmp);
            println!(
                "{label}: median {:.0} ns/call, min {:.0}, max {:.0}",
                values[3], values[0], values[6]
            );
        }
        let mut fixtures = Vec::new();
        let mut seed = 0xBEEF_7231_u64;
        for n in [8, 16, 32, 64, 128, 256, 512, 1_024, 8_000] {
            let arrows = (0..n)
                .map(|_| {
                    let a = (random(&mut seed) % (n * 4) as u64) as usize;
                    let b = (random(&mut seed) % (n * 4) as u64) as usize;
                    j(a, b)
                })
                .collect::<Vec<_>>();
            fixtures.push((format!("mixed-{n}"), arrows, 4));
        }
        for n in [128, 256, 512, 1_000, 1_024, 2_000, 4_000, 8_000] {
            fixtures.push((
                format!("disjoint-{n}"),
                (0..n).map(|i| j(i * 4, i * 4 + 1)).collect(),
                4,
            ));
            // Разная длина задаёт немонотонный порядок вставки по lo.
            fixtures.push((
                format!("unordered-disjoint-{n}"),
                (0..n).map(|i| j(i * 16, i * 16 + (i * 73 % 13))).collect(),
                4,
            ));
        }
        fixtures.push((
            "dense-8000".to_owned(),
            (0..8_000).map(|i| j(i, 16_000 - i)).collect(),
            4,
        ));
        for (name, arrows, limit) in fixtures {
            let mut scratch = LaneScratch::default();
            let mut linear = LinearScratch::default();
            let (mut actual, mut expected) = (Vec::new(), Vec::new());
            assert_oracle(
                &arrows,
                limit,
                &mut scratch,
                &mut linear,
                &mut actual,
                &mut expected,
            );
            let mut old = || {
                linear_oracle_into(black_box(&arrows), limit, &mut linear, &mut expected);
                black_box(&expected);
            };
            let mut new = || {
                assign_lanes_into(black_box(&arrows), limit, &mut scratch, &mut actual);
                black_box(&actual);
            };
            let (old_calls, mut old_samples) = samples(&mut old, Duration::from_millis(25));
            let (new_calls, mut new_samples) = samples(&mut new, Duration::from_millis(25));
            // AB/BA убирает постоянное преимущество первого измеряемого пути.
            for round in 0..7 {
                if round % 2 == 0 {
                    old_samples.push(batch(old_calls, &mut old));
                    new_samples.push(batch(new_calls, &mut new));
                } else {
                    new_samples.push(batch(new_calls, &mut new));
                    old_samples.push(batch(old_calls, &mut old));
                }
            }
            stats(
                &format!("{name} old ({old_calls} calls/batch)"),
                old_samples,
            );
            stats(
                &format!("{name} new ({new_calls} calls/batch)"),
                new_samples,
            );
        }
    }
}
