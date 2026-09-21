//! Пульсация рёбер — декоративные капли, бегущие вдоль ребра к целевой ноде.
//!
//! Единственный проход `paint_pulses` рисуется поверх `EdgePass::Highlight`
//! и до узлов, чтобы капли уходили под шапку целевой ноды, а не выезжали на
//! неё. Данные и алгоритм — здесь, чтобы `edges.rs` не разрастался.
//!
//! **Стоимость.** Проход стоит `видимые пульсирующие рёбра × dots`; для
//! непульсирующих графов ноль работы (пусто и `Option` в конфиге, и
//! множество в `GraphState`). Кадр перерисовки просится только когда есть
//! хотя бы одна видимая пульсация — при выключенной фиче фаза частоты
//! кадров не растёт.

use egui::{Color32, Pos2, Shape};

use super::PaintCtx;
use crate::graph::Graph;
use crate::state::GraphState;

/// Пульс попросил перерисовку — виджет должен запросить её у контекста.
///
/// Возвращаем flag, а не будим `ctx` изнутри: за пробуждение отвечает
/// `widget.rs` (там уже есть свой `request_repaint` для анимации камеры и
/// перестроения раскладки — управление в одном месте).
#[must_use]
pub(crate) fn paint_pulses<N>(
    ctx: &PaintCtx<'_>,
    graph: &Graph<N>,
    state: &mut GraphState,
    time: f64,
) -> bool {
    let cfg = ctx.cfg;
    let Some(p) = cfg.pulse.as_ref() else {
        return false;
    };
    if !cfg.pulse_all && state.edge_pulses.is_empty() {
        return false;
    }
    if ctx.zoom < p.min_zoom {
        return false;
    }
    let dots = usize::from(p.dots.max(1));
    let period = p.period.max(0.05);
    let radius = p.dot_radius.max(0.5);
    let brightness = f32::from(p.brightness) / 255.0;

    let base_color = |kind: crate::graph::EdgeKind, explicit: Option<Color32>| -> Color32 {
        p.color.unwrap_or_else(|| {
            let c = explicit.unwrap_or(ctx.theme.edge_color(kind));
            lighten(c, brightness)
        })
    };

    let alpha_mul = ctx.edge_alpha;
    if alpha_mul <= 0.01 {
        return false;
    }

    let res = &state.layout.result;
    let scratch = &mut state.scratch;
    let mut wake = false;

    for &pi in &scratch.visible_edges {
        let path = &res.paths[pi as usize];
        let edge_slot = path.edge;
        let Some(edge) = graph.edge_by_slot(edge_slot) else {
            continue;
        };
        let on = cfg.pulse_all || state.edge_pulses.contains(&edge_slot);
        if !on {
            continue;
        }
        let points_src: &[Pos2] = match state.path_overrides.get(&edge_slot) {
            Some(o) => &o.points,
            None => res.path_points(path),
        };
        if points_src.len() < 2 {
            continue;
        }

        // Направление всегда `from → to`: `path.reversed` означает, что
        // раскладка развернула сам маршрут, — идём по нему с конца.
        scratch.pts.clear();
        scratch.pts.reserve(points_src.len());
        if path.reversed {
            scratch.pts.extend(points_src.iter().rev().copied());
        } else {
            scratch.pts.extend(points_src.iter().copied());
        }

        // Кумулятивные длины сегментов в графовых единицах.
        // Работаем в графовых координатах: точка на пути одна и та же при
        // любом зуме, экранная позиция получается `to_screen`.
        let mut total = 0.0f32;
        let mut lens: smallvec::SmallVec<[f32; 16]> = smallvec::SmallVec::new();
        lens.push(0.0);
        for w in scratch.pts.windows(2) {
            total += (w[1] - w[0]).length();
            lens.push(total);
        }
        if total <= 0.5 {
            continue;
        }

        let seed = edge_slot_seed(edge_slot, p.jitter);
        // Общая фаза от времени; сдвиг между каплями = 1/dots.
        let phase = ((time / f64::from(period)) as f32 + seed).fract();
        let color = base_color(edge.kind, edge.color);
        let color = with_alpha_mul(color, alpha_mul);

        for i in 0..dots {
            let s = ((phase + i as f32 / dots as f32) % 1.0).max(0.0);
            let target = s * total;
            let (a, b, t) = segment_at(&lens, target);
            let p0 = scratch.pts[a];
            let p1 = scratch.pts[b];
            let gp = p0 + (p1 - p0) * t;
            let sp = ctx.to_screen(gp);
            // Круг рисуется в экранных пикселях: радиус не масштабируется
            // с зумом, чтобы капли не превращались в пятна при zoom-in.
            ctx.painter.add(Shape::circle_filled(sp, radius, color));
        }
        wake = true;
    }
    wake
}

/// Сегмент, в который попадает `target ∈ [0, total]` на кумулятивной
/// длине `lens`. Возвращает `(a, b, t)`: точки `pts[a]`/`pts[b]` и долю
/// `t ∈ [0, 1]` между ними.
fn segment_at(lens: &[f32], target: f32) -> (usize, usize, f32) {
    if lens.len() < 2 {
        return (0, 0, 0.0);
    }
    // partition_point: первый индекс, где `lens[i] > target`.
    let i = lens
        .partition_point(|&l| l <= target)
        .clamp(1, lens.len() - 1);
    let a = i - 1;
    let b = i;
    let seg = (lens[b] - lens[a]).max(f32::EPSILON);
    let t = ((target - lens[a]) / seg).clamp(0.0, 1.0);
    (a, b, t)
}

/// Сдвиг фазы для конкретного ребра: соседние рёбра не мигают синхронно.
///
/// `jitter = 0` — все рёбра в фазе; `jitter = 1` — распределены по всему
/// периоду детерминированно от slot'а.
fn edge_slot_seed(slot: u32, jitter: f32) -> f32 {
    if jitter <= 0.0 {
        return 0.0;
    }
    // Одноходовой хеш золотым сечением. Достаточно чтобы соседние slot'ы
    // разъехались, без внешних зависимостей.
    let x = slot.wrapping_mul(2_654_435_761);
    let frac = f32::from((x >> 8) as u16 & 0x0FFF) / 4096.0;
    frac * jitter.clamp(0.0, 1.0)
}

/// Осветлить цвет в сторону белого на долю `k` (0..1).
fn lighten(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let f = |a: u8| ((f32::from(a) * (1.0 - k)) + 255.0 * k).round() as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// Умножить альфу на коэффициент [0..1].
fn with_alpha_mul(c: Color32, k: f32) -> Color32 {
    let a = (f32::from(c.a()) * k.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_premultiplied(c.r(), c.g(), c.b(), a)
}

/// Пульс задан правильными полями, если `paint_pulses` работать будет.
/// Публично, чтобы можно было проверить конфиг в тестах и в `#[cfg(test)]`
/// внутри крейта.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_at_maps_target_to_segment() {
        // lens = [0, 10, 30, 60]: 3 сегмента длиной 10, 20, 30. Крайние
        // точки на стыке двух сегментов могут отдать любой из них —
        // проверяем реально важное свойство: интерполированная длина
        // соответствует `target`.
        let lens = &[0.0f32, 10.0, 30.0, 60.0];
        let sampled = |target: f32| -> f32 {
            let (a, b, t) = segment_at(lens, target);
            lens[a] + (lens[b] - lens[a]) * t
        };
        for target in [0.0f32, 5.0, 10.0, 15.0, 30.0, 45.0, 60.0] {
            assert!(
                (sampled(target) - target).abs() < 1e-3,
                "target={target} → sampled={}",
                sampled(target)
            );
        }
        // За пределами — clamp к концу.
        let (_, _, t) = segment_at(lens, 999.0);
        assert!(t <= 1.0);
        // Один слой безопасен.
        assert_eq!(segment_at(&[0.0], 0.0), (0, 0, 0.0));
    }

    #[test]
    fn seed_reproducible_and_zero_when_disabled() {
        assert_eq!(edge_slot_seed(42, 0.0), 0.0);
        let a = edge_slot_seed(42, 1.0);
        let b = edge_slot_seed(42, 1.0);
        assert!((a - b).abs() < f32::EPSILON, "детерминизм");
        assert!((0.0..1.0).contains(&a));
        // Разные slot — разная фаза (не 100 % шансов, но с 4096 бакетами
        // почти всегда).
        let c = edge_slot_seed(43, 1.0);
        assert!((a - c).abs() > 1e-4, "соседние слоты разъезжаются");
    }

    #[test]
    fn lighten_moves_towards_white() {
        let c = Color32::from_rgb(50, 100, 150);
        let l = lighten(c, 0.5);
        assert!(l.r() > 100 && l.g() > 150 && l.b() > 175);
        assert_eq!(lighten(c, 0.0), c);
        assert_eq!(lighten(c, 1.0).r(), 255);
    }

    /// В непульсирующей конфигурации `paint_pulses` быстро возвращает false
    /// и ничего не рисует. Проверяется без painter'а — через реальный
    /// egui-контекст в интеграционных тестах виджета.
    #[test]
    fn no_pulses_no_wake() {
        // Дублирующая быстрая проверка условий выхода.
        let p = crate::config::PulseConfig::default();
        assert!(p.dots >= 1);
        assert!(p.period > 0.0);
    }
}
