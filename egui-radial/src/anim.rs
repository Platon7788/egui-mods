//! Чистые анимационные функции: ступенчатый прогресс, пружина с перелётом,
//! кратчайшая разность углов. Без `Ui` и контекста: время `t` в долях 0..=1
//! подаёт движок.

/// Наименьшая доля времени на один узел: при `per = 0` ступенька вырождалась бы.
const MIN_PER: f32 = 0.01;
/// Параметр пружины: перелёт около 13 % (< 15 %).
const SPRING_S: f32 = 2.0;

/// Прогресс узла `i` из `n` при общем прогрессе `t`.
///
/// `per` (0..1) - доля общего времени, занимаемая анимацией одного узла;
/// старты узлов равномерно разнесены так, что последний заканчивается ровно
/// в `t = 1`. `t` зажимается в 0..=1 (NaN -> 0). Результат 0..=1, монотонен
/// по `t`; `t = 0 -> 0`, `t = 1 -> 1` для любых `i`, `n` (включая `n = 0`).
#[must_use]
pub(crate) fn stagger(t: f32, i: usize, n: usize, per: f32) -> f32 {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let per = if per.is_nan() {
        1.0
    } else {
        per.clamp(MIN_PER, 1.0)
    };
    let frac = if n > 1 {
        i.min(n - 1) as f32 / (n - 1) as f32
    } else {
        0.0
    };
    let delay = (1.0 - per) * frac;
    ((t - delay) / per).clamp(0.0, 1.0)
}

/// Пружина (ease-out-back): `0` при `t <= 0`, ровно `1` при `t >= 1`,
/// по пути перелёт до ~13 %. NaN -> 0. Рисование зовёт
/// [`spring_overshoot_with`] с силой по длительности; эта — эталон тестов.
#[cfg(test)]
#[must_use]
pub(crate) fn spring_overshoot(t: f32) -> f32 {
    if t.is_nan() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let u = t - 1.0;
    1.0 + (SPRING_S + 1.0) * u * u * u + SPRING_S * u * u
}

/// Пружина силы `strength` (0..=1): `1` — [`spring_overshoot`] (перелёт
/// ~13 %), `0` — `cubic_out` без перелёта; между ними перелёт плавно
/// убывает. Концы те же: `0` при `t <= 0`, ровно `1` при `t >= 1`. NaN → 0.
#[must_use]
pub(crate) fn spring_overshoot_with(t: f32, strength: f32) -> f32 {
    if t.is_nan() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let s = SPRING_S
        * if strength.is_nan() {
            1.0
        } else {
            strength.clamp(0.0, 1.0)
        };
    let u = t - 1.0;
    1.0 + (s + 1.0) * u * u * u + s * u * u
}

/// Короче этого (с) перелёт не виден: укладывается в 1–2 кадра при 60 Гц.
const SPRING_FADE_LO: f32 = 0.08;
/// Длиннее этого (с) — полный перелёт.
const SPRING_FADE_HI: f32 = 0.25;

/// Сила пружины для анимации длительностью `secs`: на коротких (скорость
/// ×5 — узел 0,11 с, около 7 кадров) перелёт за 1–2 кадра читается как
/// рывок, поэтому он плавно убывает до нуля. Мусор → полная сила.
#[must_use]
pub(crate) fn spring_strength(secs: f32) -> f32 {
    if !secs.is_finite() {
        return 1.0;
    }
    ((secs - SPRING_FADE_LO) / (SPRING_FADE_HI - SPRING_FADE_LO)).clamp(0.0, 1.0)
}

/// `smoothstep` `3v² − 2v³` (зажата в `0..=1`, NaN → 1): гашение и возврат
/// чипов (A2) — нулевая скорость на обоих концах.
#[must_use]
pub(crate) fn smoothstep(v: f32) -> f32 {
    if v.is_nan() {
        return 1.0;
    }
    let v = v.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Скалярный переход в памяти экземпляра (A3) — тот же закон, что у
/// `Context::animate_value_with_time` egui 0.37, но без записи в
/// `AnimationManager` контекста (её egui не освобождает):
/// - значение линейно идёт от `from` к `to` за `secs` с момента `t0`, с
///   упреждением на полкадра (`predicted_dt / 2`, как у egui);
/// - в кадре (пе)резапуска значение — ровно `from` (в том числе при
///   повторном чтении в том же проходе: регистрация и рисование видят одно);
/// - нулевая длительность — сразу цель (и переход забывается).
///
/// Кадры просит вызывающий: пока [`Self::get`] не равно [`Self::target`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tween {
    from: f32,
    to: f32,
    t0: f64,
}

impl Default for Tween {
    fn default() -> Self {
        Self::at(0.0)
    }
}

impl Tween {
    /// Стоит на `v` (первое чтение — без выдуманного прошлого).
    #[must_use]
    pub(crate) const fn at(v: f32) -> Self {
        Self {
            from: v,
            to: v,
            t0: f64::NEG_INFINITY,
        }
    }

    /// Цель перехода.
    #[must_use]
    pub(crate) fn target(&self) -> f32 {
        self.to
    }

    /// Начать заново: от `from` к `to` с момента `now`.
    pub(crate) fn restart(&mut self, from: f32, to: f32, now: f64) {
        *self = Self { from, to, t0: now };
    }

    /// Значение в момент `now` при длительности `secs` (`pdt` —
    /// `InputState::predicted_dt`).
    pub(crate) fn get(&mut self, now: f64, pdt: f32, secs: f32) -> f32 {
        if !(secs > 0.0 && secs.is_finite()) {
            self.from = self.to;
            self.t0 = now;
            return self.to;
        }
        if now == self.t0 {
            return self.from;
        }
        // Та же арифметика, что у egui (`remap_clamp` по `0..=secs`).
        let x = (now - self.t0) as f32 + pdt * 0.5;
        if x.is_nan() {
            return self.to;
        }
        egui::emath::remap_clamp(x, 0.0..=secs, self.from..=self.to)
    }
}

/// Флаг-переход `0 ↔ 1` в памяти экземпляра (A3) — закон
/// `Context::animate_bool_with_time` egui 0.37, но без записи в
/// `AnimationManager` контекста: значение интегрируется по проходам (шаг —
/// время с прошлого шага, не больше `stable_dt`; нулевая длительность —
/// сразу цель), первое чтение — сразу цель.
///
/// Отличие от egui (осознанное): смена цели посреди прохода (команда
/// указателя после первого чтения) применяется к шагу **этого же** прохода —
/// раскрытие, запущенное кликом, идёт с кадра клика, как запущенное
/// клавишей (у egui второй вызов в проходе видит нулевой шаг, и ход
/// начинался кадром позже). Повторное чтение в проходе с той же целью —
/// то же значение.
///
/// Кадры просит вызывающий: пока значение строго между 0 и 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Flip {
    /// Значение и момент шага.
    value: f32,
    tick: f64,
    /// Уже читали (иначе первое чтение — сразу цель).
    seen: bool,
    /// Время прохода прошлого чтения, значение до шага этого прохода, шаг
    /// и цель, с которой он сделан.
    pass_time: f64,
    before: f32,
    elapsed: f32,
    target: bool,
}

/// Шаг флага: как у egui — `v + (end − start)·elapsed/secs`, зажато в
/// `0..=1`, не конечное — цель.
fn flip_step(v: f32, target: bool, elapsed: f32, secs: f32) -> f32 {
    let (start, end) = if target { (0.0, 1.0) } else { (1.0, 0.0) };
    let nv = v + (end - start) * elapsed / secs;
    if nv.is_finite() {
        nv.clamp(0.0, 1.0)
    } else {
        end
    }
}

impl Flip {
    /// Значение в проходе с временем `now` при цели `target` (`stable_dt` —
    /// `InputState::stable_dt`, `secs` — длительность хода `0 → 1`).
    pub(crate) fn get(&mut self, target: bool, now: f64, stable_dt: f32, secs: f32) -> f32 {
        if !self.seen {
            let end = if target { 1.0 } else { 0.0 };
            *self = Self {
                value: end,
                tick: now - f64::from(stable_dt),
                seen: true,
                pass_time: now,
                before: end,
                elapsed: 0.0,
                target,
            };
            return end;
        }
        if now != self.pass_time {
            let elapsed = ((now - self.tick) as f32).min(stable_dt);
            self.before = self.value;
            self.elapsed = elapsed;
            self.value = flip_step(self.value, target, elapsed, secs);
            self.tick = now;
            self.pass_time = now;
            self.target = target;
        } else if target != self.target {
            self.value = flip_step(self.before, target, self.elapsed, secs);
            self.target = target;
        }
        self.value
    }

    /// Сразу на цели `target` без хода (popup: каждое открытие — с нуля;
    /// выключенная лупа — ноль).
    pub(crate) fn set(&mut self, target: bool, now: f64) {
        let end = if target { 1.0 } else { 0.0 };
        *self = Self {
            value: end,
            tick: now,
            seen: true,
            pass_time: now,
            before: end,
            elapsed: 0.0,
            target,
        };
    }
}

/// Значение флага без плавности — как у `animate_bool_with_time` egui (к
/// `false` — `1 − (1 − v)`, бит в бит).
#[must_use]
pub(crate) fn linear(v: f32, target: bool) -> f32 {
    eased(v, target, |x| x)
}

/// Значение флага с плавностью `ease`, как у
/// `animate_bool_with_time_and_easing` egui: к цели `true` — `ease(v)`, к
/// `false` — `1 − ease(1 − v)`.
#[must_use]
pub(crate) fn eased(v: f32, target: bool, ease: fn(f32) -> f32) -> f32 {
    if target { ease(v) } else { 1.0 - ease(1.0 - v) }
}

/// Кратчайшая разность углов `to - from` в градусах, в диапазоне `(-180, 180]`.
/// Нефинитный ввод -> 0.
#[must_use]
pub(crate) fn shortest_angle_delta(from_deg: f32, to_deg: f32) -> f32 {
    if !from_deg.is_finite() || !to_deg.is_finite() {
        return 0.0;
    }
    let d = (to_deg - from_deg).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// Накапливаемый угол: сдвигает `current` (не приведён к 0..360) к `target`
/// по кратчайшей дуге, без скачка на переходе через 0/360.
#[must_use]
pub(crate) fn accumulate_angle(current: f32, target: f32) -> f32 {
    current + shortest_angle_delta(current, target)
}

/// Возвращает накопленный угол в `[0, 360)` сдвигом на `k * 360` (видимый угол
/// тот же). Движок зовёт её, когда анимация кометы стоит, чтобы
/// [`accumulate_angle`] не терял точность f32 при бесконечном вращении в одну
/// сторону. Не конечный ввод → `0`.
#[must_use]
pub(crate) fn normalize_accumulated(angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    let a = angle.rem_euclid(360.0);
    // rem_euclid для крошечных отрицательных даёт ровно 360.
    if a >= 360.0 { 0.0 } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_strength_fades_overshoot_on_short_animations() {
        // Полная сила совпадает с прежней пружиной.
        for k in 0..=100 {
            let t = k as f32 / 100.0;
            assert!((spring_overshoot_with(t, 1.0) - spring_overshoot(t)).abs() < 1e-6);
            // Без силы — монотонно, без перелёта.
            assert!(spring_overshoot_with(t, 0.0) <= 1.0);
        }
        let peak = |s: f32| {
            (0..=1000)
                .map(|k| spring_overshoot_with(k as f32 / 1000.0, s))
                .fold(0.0_f32, f32::max)
        };
        assert!(peak(1.0) > 1.1 && peak(1.0) < 1.15);
        assert!(peak(0.5) < peak(1.0) && peak(0.5) > 1.0);
        assert_eq!(spring_overshoot_with(1.0, 0.3), 1.0);
        assert_eq!(spring_overshoot_with(0.0, 0.3), 0.0);
        assert_eq!(spring_overshoot_with(f32::NAN, 0.3), 0.0);
        // Скорость 1 (0,55 с) — полная сила; ×5 (0,11 с) — слабая; мусор — полная.
        assert_eq!(spring_strength(0.55), 1.0);
        assert!(spring_strength(0.11) < 0.25);
        assert_eq!(spring_strength(0.05), 0.0);
        assert_eq!(spring_strength(f32::NAN), 1.0);
    }

    #[test]
    fn stagger_is_monotone_and_bounded() {
        for n in [0usize, 1, 2, 5, 12] {
            for i in 0..n.max(1) + 2 {
                for per in [0.0_f32, 0.1, 0.35, 0.5, 1.0, 2.0, f32::NAN] {
                    let mut prev = 0.0;
                    for k in 0..=200 {
                        let v = stagger(k as f32 / 200.0, i, n, per);
                        assert!((0.0..=1.0).contains(&v), "v={v}");
                        assert!(v >= prev, "немонотонно i={i} n={n} per={per}");
                        prev = v;
                    }
                }
            }
        }
        // Задержки разнесены: первый узел стартует раньше последнего.
        assert!(stagger(0.3, 0, 5, 0.4) > stagger(0.3, 4, 5, 0.4));
        // Вне диапазона и NaN зажимаются.
        assert_eq!(stagger(-1.0, 0, 3, 0.5), 0.0);
        assert_eq!(stagger(2.0, 2, 3, 0.5), 1.0);
        assert_eq!(stagger(f32::NAN, 1, 3, 0.5), 0.0);
    }

    #[test]
    fn stagger_endpoints_exact_for_any_i_n() {
        for n in 0..=40usize {
            for i in 0..=n + 1 {
                for per in [0.0_f32, 0.01, 0.3, 0.77, 1.0] {
                    assert_eq!(stagger(0.0, i, n, per), 0.0);
                    assert_eq!(stagger(1.0, i, n, per), 1.0);
                }
            }
        }
    }

    #[test]
    fn spring_ends_at_one_and_never_nan() {
        assert_eq!(spring_overshoot(0.0), 0.0);
        assert_eq!(spring_overshoot(-3.0), 0.0);
        assert_eq!(spring_overshoot(1.0), 1.0);
        assert_eq!(spring_overshoot(7.0), 1.0);
        assert_eq!(spring_overshoot(f32::NAN), 0.0);
        assert_eq!(spring_overshoot(f32::INFINITY), 1.0);
        assert_eq!(spring_overshoot(f32::NEG_INFINITY), 0.0);
        let mut peak = 0.0_f32;
        for k in 0..=10_000 {
            let v = spring_overshoot(k as f32 / 10_000.0);
            assert!(v.is_finite());
            peak = peak.max(v);
        }
        assert!(peak > 1.0, "перелёта нет: {peak}");
        assert!(peak <= 1.15, "перелёт больше 15 %: {peak}");
    }

    #[test]
    fn shortest_angle_never_exceeds_180_and_accumulates_without_wrap_jump() {
        let mut worst = 0.0_f32;
        for from in (-720..=720).step_by(7) {
            for to in (-720..=720).step_by(11) {
                let d = shortest_angle_delta(from as f32, to as f32);
                assert!(d > -180.0 && d <= 180.0, "{from}->{to}: {d}");
                // Результат ведёт в ту же точку окружности.
                let end = (from as f32 + d).rem_euclid(360.0);
                let want = (to as f32).rem_euclid(360.0);
                let e = (end - want).abs();
                assert!(e.min(360.0 - e) < 1e-3, "{from}->{to}");
                worst = worst.max(d.abs());
            }
        }
        assert_eq!(worst, 180.0);
        assert_eq!(shortest_angle_delta(350.0, 10.0), 20.0);
        assert_eq!(shortest_angle_delta(10.0, 350.0), -20.0);
        assert_eq!(shortest_angle_delta(0.0, 180.0), 180.0);
        assert_eq!(shortest_angle_delta(0.0, -180.0), 180.0);
        assert_eq!(shortest_angle_delta(f32::NAN, 5.0), 0.0);

        // Цель делает три полных оборота по 5 градусов: накопленный угол
        // растёт плавно (каждый шаг +5), без скачков на границе 360 -> 0.
        let mut acc = 0.0_f32;
        for k in 1..=216 {
            let next = accumulate_angle(acc, (5 * k) as f32 % 360.0);
            assert!((next - acc - 5.0).abs() < 1e-3, "шаг {k}: {}", next - acc);
            acc = next;
        }
        assert!((acc - 1080.0).abs() < 1e-2);
        // Обратное вращение.
        let mut acc = 0.0_f32;
        for k in 1..=72_i32 {
            let next = accumulate_angle(acc, (-5 * k).rem_euclid(360) as f32);
            assert!((next - acc + 5.0).abs() < 1e-3);
            acc = next;
        }
    }

    #[test]
    fn normalize_accumulated_keeps_visual_angle_and_bounds_value() {
        let same_visual = |a: f32, b: f32| {
            let (ra, rb) = (a.to_radians(), b.to_radians());
            (ra.cos() - rb.cos()).abs() < 1e-3 && (ra.sin() - rb.sin()).abs() < 1e-3
        };
        for a in [
            0.0_f32, 10.0, 359.0, 360.0, 3610.0, -10.0, -730.0, 1e5, -1e-7,
        ] {
            let n = normalize_accumulated(a);
            assert!((0.0..360.0).contains(&n), "{a} -> {n}");
            assert!(same_visual(a, n), "{a} -> {n}");
        }
        assert_eq!(normalize_accumulated(3610.0), 10.0);
        assert_eq!(normalize_accumulated(-730.0), 350.0);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(normalize_accumulated(bad), 0.0);
        }
        // После нормализации накопление продолжается по кратчайшей дуге.
        let acc = normalize_accumulated(1080.0 + 355.0);
        assert_eq!(accumulate_angle(acc, 5.0), 365.0);
    }
}
