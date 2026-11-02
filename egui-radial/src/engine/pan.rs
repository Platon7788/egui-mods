//! Сдвиг поля сот (R7, R8, спайк С2, С7): показанный сдвиг с анимацией
//! возврата, сдвиг фильтром к первому совпадению, «клетка в кадре» для
//! клавиатуры. Всё — в pt масштаба 480 (`RadialState::pan`), на экран
//! умножает раскладка (`arrange::pan_offset`).
//!
//! - Тяга (`engine::input`) пишет сдвиг сразу: поле идёт за рукой в том же
//!   кадре (`immediate`). Возвраты — двойной клик по площади, Home, фильтр,
//!   смена `RadialState::pan` приложением — идут за `arrange::PAN_SECS` по кривой
//!   макета `cubic-bezier(.2, .8, .2, 1)` (резкий старт, мягкий подход).
//! - Кадры анимация просит только пока идёт (`request_repaint`); дошла —
//!   простой.

use egui::{Context, Rect, Vec2};

use crate::arrange::{clamp_pan, filter_pan};
use crate::model::RadialId;

/// Сдвиг поля экземпляра между кадрами.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PanMemory {
    /// Показанный сдвиг прошлого кадра (pt при 480).
    pub(crate) shown: Vec2,
    /// Сдвиг, поставленный фильтром (R8): очистка фильтра возвращает поле к
    /// нулю, только если сдвиг с тех пор не трогали.
    pub(crate) filter_pan: Option<Vec2>,
    /// Первое совпадение фильтра, к которому уже сдвигали (или которое
    /// застала тяга): повторно и задним числом не сдвигает.
    pub(crate) last_match: Option<RadialId>,
    /// Показанный сдвиг в кадре нажатия: тяга ведёт поле от него (С2).
    pub(crate) at_press: Option<Vec2>,
    /// Идущий возврат: откуда, куда и момент начала (время egui).
    anim: Option<(Vec2, Vec2, f64)>,
    /// Память уже видела кадр (первый показ — без анимации).
    started: bool,
}

/// Кривая макета `cubic-bezier(.2, .8, .2, 1)`: доля пути при доле времени
/// `t` (`0..=1`, мусор → 1).
#[must_use]
pub(crate) fn ease(t: f32) -> f32 {
    const X1: f32 = 0.2;
    const Y1: f32 = 0.8;
    const X2: f32 = 0.2;
    const Y2: f32 = 1.0;
    if !t.is_finite() || t >= 1.0 {
        return 1.0;
    }
    if t <= 0.0 {
        return 0.0;
    }
    let bez = |a: f32, b: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    };
    // x(u) монотонна (X1, X2 в 0..1): делением пополам — 24 шага, точность
    // 1e-7 — без ветвей Ньютона у плоских участков.
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if bez(X1, X2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(Y1, Y2, 0.5 * (lo + hi))
}

/// Показанный сдвиг кадра: к цели `target` (уже зажатой) — сразу при
/// `immediate`, `secs <= 0` и в первом показе, иначе анимацией за `secs` от
/// текущего показанного. Смена цели посреди анимации начинает новую с места,
/// где поле сейчас (без скачка). Пока анимация идёт — `request_repaint`.
pub(crate) fn shown(
    ctx: &Context,
    mem: &mut PanMemory,
    target: Vec2,
    immediate: bool,
    secs: f32,
) -> Vec2 {
    let now = ctx.input(|i| i.time);
    let current = current(mem, now, secs);
    let first = !mem.started;
    mem.started = true;
    if immediate || first || !(secs.is_finite() && secs > 0.0) {
        mem.anim = None;
        mem.shown = target;
        return target;
    }
    match mem.anim {
        Some((_, to, _)) if to == target => {}
        _ if current == target => mem.anim = None,
        _ => mem.anim = Some((current, target, now)),
    }
    mem.shown = current;
    if mem.anim.is_some() {
        ctx.request_repaint();
    }
    current
}

/// Показанный сдвиг в момент `now` по идущей анимации (кончилась — цель).
fn current(mem: &mut PanMemory, now: f64, secs: f32) -> Vec2 {
    let Some((from, to, t0)) = mem.anim else {
        return mem.shown;
    };
    let t = if secs > 0.0 {
        ((now - t0) / f64::from(secs)) as f32
    } else {
        1.0
    };
    if t >= 1.0 || t.is_nan() {
        mem.anim = None;
        return to;
    }
    from + (to - from) * ease(t)
}

/// Сдвиг фильтром (R8). `first_match_cell` — первое совпадение и смещение
/// его клетки от центра поля (pt при 480), `None` — совпадения на поле нет.
/// При смене совпадения (не во время тяги) `pan` — к клетке, сдвиг
/// запоминается; фильтр очищен и `pan` с тех пор не трогали — назад к нулю.
/// Во время тяги совпадение только запоминается: после отпускания сдвиг
/// придёт со следующей сменой, не задним числом. `true` — `pan` изменён.
pub(crate) fn filter_shift(
    mem: &mut PanMemory,
    first_match_cell: Option<(RadialId, Vec2)>,
    filter_active: bool,
    dragging: bool,
    pan: &mut Vec2,
) -> bool {
    if !filter_active {
        mem.last_match = None;
        if let Some(fp) = mem.filter_pan.take()
            && (*pan - fp).length() <= 1e-3
            && *pan != Vec2::ZERO
        {
            *pan = Vec2::ZERO;
            return true;
        }
        return false;
    }
    let id = first_match_cell.map(|(id, _)| id);
    if id == mem.last_match {
        return false;
    }
    mem.last_match = id;
    let Some((_, c)) = first_match_cell.filter(|_| !dragging) else {
        return false;
    };
    let fp = filter_pan(c);
    mem.filter_pan = Some(fp);
    if (*pan - fp).length() <= 1e-3 {
        return false;
    }
    *pan = fp;
    true
}

/// Сдвиг (pt при 480), при котором прямоугольник `cell` (экран, при текущем
/// сдвиге `pan`) целиком внутри `view`: ближайший к `pan` по пути к нулю
/// (`pan · t`, наибольшее `t ∈ [0, 1]`). Клетка и так видна — `pan`; не
/// помещается и при нуле — ноль. `k` — масштаб `d / 480`.
#[must_use]
pub(crate) fn reveal(pan: Vec2, cell: Rect, view: Rect, k: f32) -> Vec2 {
    let pan = clamp_pan(pan);
    if !(k.is_finite() && k > 0.0 && cell.is_finite() && view.is_finite()) {
        return pan;
    }
    if view.contains_rect(cell) {
        return pan;
    }
    // Прямоугольник при нулевом сдвиге и его ход за единицу `t`.
    let off = pan * k;
    let base = cell.translate(-off);
    let mut t = 1.0_f32;
    for (lo, hi, vlo, vhi, d) in [
        (base.min.x, base.max.x, view.min.x, view.max.x, off.x),
        (base.min.y, base.max.y, view.min.y, view.max.y, off.y),
    ] {
        // lo + d·t ≥ vlo и hi + d·t ≤ vhi.
        if d > 0.0 && hi + d > vhi {
            t = t.min(((vhi - hi) / d).max(0.0));
        } else if d < 0.0 && lo + d < vlo {
            t = t.min(((vlo - lo) / d).max(0.0));
        }
    }
    pan * t
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2};

    use super::*;

    #[test]
    fn ease_matches_mockup_curve() {
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(ease(f32::NAN), 1.0);
        let mut prev = 0.0;
        for i in 1..100 {
            let v = ease(i as f32 / 100.0);
            assert!(v >= prev, "монотонна");
            prev = v;
        }
        // Резкий старт: к четверти времени пройдено больше половины пути.
        assert!(ease(0.25) > 0.6, "{}", ease(0.25));
        assert!(ease(0.5) > 0.9, "{}", ease(0.5));
    }

    #[test]
    fn filter_shift_moves_once_and_returns_only_if_untouched() {
        let a = RadialId::new("a");
        let b = RadialId::new("b");
        let c = vec2(100.0, 0.0);
        let mut m = PanMemory::default();
        let mut pan = Vec2::ZERO;
        assert!(filter_shift(&mut m, Some((a, c)), true, false, &mut pan));
        assert_eq!(pan, filter_pan(c));
        // То же совпадение — второй раз не сдвигает (пользователь сдвинул).
        pan = vec2(5.0, 5.0);
        assert!(!filter_shift(&mut m, Some((a, c)), true, false, &mut pan));
        assert_eq!(pan, vec2(5.0, 5.0));
        // Очистка: сдвинутое пользователем не трогается.
        assert!(!filter_shift(&mut m, None, false, false, &mut pan));
        assert_eq!(pan, vec2(5.0, 5.0));
        // Совпадение в тяге — запоминается, не сдвигает и потом.
        assert!(!filter_shift(&mut m, Some((b, c)), true, true, &mut pan));
        assert!(!filter_shift(&mut m, Some((b, c)), true, false, &mut pan));
        assert_eq!(pan, vec2(5.0, 5.0));
        // Новая смена — сдвиг; очистка нетронутого — к нулю.
        assert!(filter_shift(&mut m, Some((a, c)), true, false, &mut pan));
        assert!(filter_shift(&mut m, None, false, false, &mut pan));
        assert_eq!(pan, Vec2::ZERO);
    }

    #[test]
    fn reveal_moves_toward_zero_minimally() {
        let view = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        // Клетка видна — сдвиг тот же.
        let cell = Rect::from_min_max(pos2(10.0, 10.0), pos2(20.0, 20.0));
        assert_eq!(reveal(vec2(30.0, 0.0), cell, view, 1.0), vec2(30.0, 0.0));
        // Ушла за правый край на 10 при сдвиге 40 — сдвиг 30.
        let cell = Rect::from_min_max(pos2(90.0, 40.0), pos2(110.0, 60.0));
        let p = reveal(vec2(40.0, 0.0), cell, view, 1.0);
        assert!((p - vec2(30.0, 0.0)).length() < 1e-4, "{p:?}");
        // Масштаб 0,5: экранный ход вдвое меньше.
        let p = reveal(vec2(40.0, 0.0), cell, view, 0.5);
        assert!((p - vec2(20.0, 0.0)).length() < 1e-4, "{p:?}");
        // Мусор — без паники.
        let _ = reveal(vec2(f32::NAN, 0.0), cell, view, 1.0);
        let _ = reveal(vec2(10.0, 0.0), cell, view, f32::NAN);
    }
}
