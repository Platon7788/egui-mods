//! Устойчивая шкала Y: «красивые» границы 1-2-5, рост — сразу, сжатие —
//! с задержкой. Общая для дорожек памяти, графиков и полосы кадров
//! ([`crate::FrameBarScale::Auto`]): пан на пиксель, новый кадр живой
//! записи или выброс, мелькнувший в окне, шкалу не дёргают.
//!
//! Сжатие считается только на кадрах, которые и так рисуются: шкала не
//! заказывает кадр сама (в простое — ни одного кадра), и замершая
//! картинка сама по себе не меняется.

/// Наименьший шаг вида `{1, 2, 5} × 10^k`, не меньше `x` (`x > 0`).
pub(crate) fn nice_step(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return 1.0;
    }
    let p = 10f64.powf(x.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if p * m >= x * (1.0 - 1e-12) {
            return p * m;
        }
    }
    p * 10.0
}

/// «Красивый» диапазон, накрывающий `[lo, hi]`: границы кратны шагу
/// 1-2-5 (около четырёх шагов на диапазон). Вырожденный диапазон
/// расширяется; не конечный — `(0, 1)`.
pub(crate) fn nice_range(lo: f64, hi: f64) -> (f64, f64) {
    if !(lo.is_finite() && hi.is_finite()) {
        return (0.0, 1.0);
    }
    let (mut lo, mut hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    if hi - lo <= f64::EPSILON * hi.abs().max(lo.abs()).max(1.0) {
        let pad = (hi.abs() * 0.1).max(if lo == 0.0 { 1.0 } else { 1e-9 });
        if lo != 0.0 {
            lo -= pad;
        }
        hi += pad;
    }
    let step = nice_step((hi - lo) / 4.0);
    let a = (lo / step).floor() * step;
    let mut b = (hi / step).ceil() * step;
    if b <= a {
        b = a + step;
    }
    (a, b)
}

/// Шкала одной оси (см. модуль).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct YScale {
    range: Option<(f64, f64)>,
    /// С какого момента данные ниже порога сжатия.
    shrink_since: Option<f64>,
}

/// Доля шкалы, ниже которой данные дольше задержки сжимают её.
const SHRINK_BELOW: f64 = 0.4;

impl YScale {
    /// Наблюдённый диапазон видимых данных `[lo, hi]` в момент `now`, с;
    /// `hold_s` — задержка сжатия. Возвращает шкалу: если данные выходят
    /// за неё — сразу новая (накрывает и прежнюю, и данные), если данные
    /// занимают меньше 40 % шкалы дольше `hold_s` — сжатие к данным.
    pub fn update(&mut self, lo: f64, hi: f64, now: f64, hold_s: f64) -> (f64, f64) {
        if !(lo.is_finite() && hi.is_finite()) {
            return self.current();
        }
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let Some(cur) = self.range else {
            let r = nice_range(lo, hi);
            self.range = Some(r);
            return r;
        };
        if lo < cur.0 || hi > cur.1 {
            let r = nice_range(lo.min(cur.0), hi.max(cur.1));
            self.range = Some(r);
            self.shrink_since = None;
            return r;
        }
        let target = nice_range(lo, hi);
        if (hi - lo) < SHRINK_BELOW * (cur.1 - cur.0) && target != cur {
            let since = *self.shrink_since.get_or_insert(now);
            if now - since >= hold_s {
                self.range = Some(target);
                self.shrink_since = None;
            }
        } else {
            self.shrink_since = None;
        }
        self.current()
    }

    /// Текущая шкала (`(0, 1)` до первых данных).
    pub fn current(&self) -> (f64, f64) {
        self.range.unwrap_or((0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_ranges_are_1_2_5() {
        assert_eq!(nice_step(0.3), 0.5);
        assert_eq!(nice_step(3.0), 5.0);
        assert_eq!(nice_step(12.0), 20.0);
        assert_eq!(nice_range(0.0, 7.3), (0.0, 8.0));
        assert_eq!(nice_range(0.0, 0.0), (0.0, 1.0));
        let (a, b) = nice_range(-3.0, 9.0);
        assert!(a <= -3.0 && b >= 9.0);
        assert_eq!(nice_range(f64::NAN, 1.0), (0.0, 1.0));
    }

    #[test]
    fn grows_at_once_and_shrinks_after_hold() {
        let mut s = YScale::default();
        assert_eq!(s.update(0.0, 70.0, 0.0, 2.0), (0.0, 80.0));
        // Мелкие колебания шкалу не трогают.
        assert_eq!(s.update(0.0, 66.0, 0.1, 2.0), (0.0, 80.0));
        assert_eq!(s.update(0.0, 79.0, 0.2, 2.0), (0.0, 80.0));
        // Рост — в том же кадре.
        let r = s.update(0.0, 210.0, 0.3, 2.0);
        assert!(r.1 >= 210.0, "{r:?}");
        // Падение до 10 % — только после задержки.
        assert_eq!(s.update(0.0, 21.0, 0.4, 2.0), r);
        assert_eq!(s.update(0.0, 21.0, 2.0, 2.0), r);
        let shrunk = s.update(0.0, 21.0, 2.5, 2.0);
        assert!(shrunk.1 < r.1 && shrunk.1 >= 21.0, "{shrunk:?}");
        // Возврат выше порога сбрасывает отсчёт.
        let mut s = YScale::default();
        let r = s.update(0.0, 100.0, 0.0, 1.0);
        let _ = s.update(0.0, 10.0, 0.1, 1.0);
        let _ = s.update(0.0, 90.0, 0.5, 1.0);
        assert_eq!(s.update(0.0, 10.0, 1.2, 1.0), r);
    }
}
