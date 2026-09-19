//! Раскладка xref-стрелок по дорожкам (lane-packing).
//!
//! Классика IDA: короткие переходы ложатся ближе к тексту (дорожка 0),
//! длинные — дальше. Жадный алгоритм: стрелки сортируем по длине, каждой
//! даём первую дорожку, где её интервал `[lo, hi]` не пересекается с уже
//! лежащими. Переполнение `max_lanes` — в последнюю дорожку (наложение
//! лучше, чем пропажа стрелки).

use crate::types::JumpArrow;

/// Переиспользуемые буферы lane-packing — виджет зовёт раскладку каждый
/// кадр, аллоцировать нечего.
#[derive(Debug, Default)]
pub struct LaneScratch {
    order: Vec<usize>,
    lanes: Vec<Vec<(usize, usize)>>,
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
    out.clear();
    out.resize(arrows.len(), 0);
    if arrows.is_empty() {
        return;
    }
    let max_lanes = max_lanes.clamp(1, u8::MAX as usize);
    let order = &mut scratch.order;
    order.clear();
    order.extend(0..arrows.len());
    // Стабильная сортировка: при равной длине — порядок источника.
    order.sort_by_key(|&i| (arrows[i].span(), arrows[i].lo()));

    let lanes = &mut scratch.lanes;
    for l in lanes.iter_mut() {
        l.clear();
    }
    let mut used = 0usize;
    for &i in order.iter() {
        let a = &arrows[i];
        let (lo, hi) = (a.lo(), a.hi());
        let mut placed = None;
        for (k, occupied) in lanes.iter().enumerate().take(used) {
            if occupied.iter().all(|&(l, h)| hi < l || h < lo) {
                placed = Some(k);
                break;
            }
        }
        let k = match placed {
            Some(k) => k,
            None if used < max_lanes => {
                if lanes.len() <= used {
                    lanes.push(Vec::new());
                }
                used += 1;
                used - 1
            }
            None => max_lanes - 1,
        };
        if let Some(l) = lanes.get_mut(k) {
            l.push((lo, hi));
        }
        out[i] = k as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ArrowKind;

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
}
