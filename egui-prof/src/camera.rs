//! Камера одной оси: видимое окно `[start, start + span)` в единицах
//! домена (нс таймлайна, номера кадров полосы кадров, индексы столбцов
//! гистограмм, логарифм длительности) — анимированный масштаб к курсору,
//! сдвиг, инерция после броска, анимированные переходы и мягкие границы.
//!
//! # Масштаб без дрейфа
//!
//! Масштаб к курсору держит инвариант — пару «момент под курсором, доля
//! окна» `(t, f)`: на **каждом** шаге анимации `start = t − f · span`, так
//! что момент под курсором стоит на месте в каждом кадре, а не только в
//! конце. Длина окна идёт к цели в логарифмическом пространстве с
//! экспоненциальным приближением `k = 1 − exp(−dt / τ)`; множители колеса
//! копятся в цели (`цель × множитель`), анимация лишь догоняет её —
//! итог не зависит ни от частоты кадров, ни от того, как прокрутка
//! разбилась по кадрам.
//!
//! Переход к другому окну (вписать зону, кадр, историю, «к живому»,
//! возврат в границы) идёт за фиксированное время
//! (`ProfConfig::fit_anim_ms`) с замедлением к концу — вокруг неподвижной
//! точки аффинного отображения «откуда → цель»: оба края приходят к цели
//! одновременно, без «пролёта» мимо, и переход кончается точно в срок
//! (экспоненциальный «хвост» на большом масштабе тянулся бы секундами).
//! Если длины почти равны (чистый сдвиг), начало идёт к цели линейно.
//!
//! # Бросок
//!
//! Скорость отпускания перетаскивания (`PointerState::velocity`) выше
//! порога — окно продолжает двигаться с затуханием `v · exp(−dt / τ)`;
//! сдвиг за шаг — точный интеграл `v · τ · (1 − exp(−dt / τ))`, поэтому
//! весь путь броска `v₀ · τ` от частоты кадров тоже не зависит. Остановка
//! — ниже [`FLING_STOP_PX`] px/с.
//!
//! # Мягкие границы
//!
//! Сдвиг пользователем (перетаскивание, колесо, клавиши, бросок) не
//! уводит окно дальше, чем на полокна за край данных ([`AxisCamera::bounds`]).
//! После отпускания или броска окно за краем анимированно возвращается к
//! краю данных (во время перетаскивания «пружины» нет — нет и рывков).
//!
//! # Событийность
//!
//! [`AxisCamera::tick`] возвращает «ещё движется»; вызывающий зовёт
//! `request_repaint` только тогда. Цель достигнута (оба края ближе
//! [`SNAP_PX`] px или время перехода вышло) — камера встаёт точно в цель
//! и больше кадров не просит; бросок кончается на пороге скорости.

use egui::{PointerButton, Rect, Response, Ui, Vec2};

use crate::config::ProfConfig;

/// Края ближе стольких пикселей к цели — анимация колеса закончена (снап).
pub(crate) const SNAP_PX: f64 = 0.5;
/// Скорость отпускания ниже этой (px/с) броска не даёт.
pub(crate) const FLING_MIN_PX: f32 = 300.0;
/// Бросок медленнее этого (px/с) останавливается.
pub(crate) const FLING_STOP_PX: f64 = 20.0;
/// Прокрутка колесом на столько пикселей и больше (щелчок колеса мыши)
/// сдвигает окно анимированно; меньше (тачпад) — сразу, без задержки.
const ANIMATED_PAN_PX: f32 = 8.0;
/// Наибольший шаг времени анимации, с (кадр после долгой паузы не
/// «перепрыгивает» анимацию).
pub(crate) const MAX_DT: f64 = 0.1;

/// Параметры анимации из конфига (копия на кадр).
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct CamParams {
    /// Анимировать масштаб, сдвиг колесом и переходы.
    pub animate: bool,
    /// Постоянная времени масштаба и сдвига колесом, с.
    pub zoom_tau: f64,
    /// Длительность переходов (вписать, к живому, возврат в границы), с.
    pub fit_secs: f64,
    /// Инерция после броска.
    pub fling: bool,
    /// Постоянная затухания броска, с.
    pub fling_tau: f64,
}

impl CamParams {
    /// Из санитизированного конфига.
    pub fn of(cfg: &ProfConfig) -> Self {
        Self {
            animate: cfg.animate,
            zoom_tau: f64::from(cfg.zoom_anim_ms) / 1000.0,
            fit_secs: f64::from(cfg.fit_anim_ms) / 1000.0,
            fling: cfg.animate,
            fling_tau: f64::from(cfg.fling_decay_ms) / 1000.0,
        }
    }

    fn zoom_animated(&self) -> bool {
        self.animate && self.zoom_tau > 0.0
    }

    fn fit_animated(&self) -> bool {
        self.animate && self.fit_secs > 0.0
    }
}

impl Default for CamParams {
    fn default() -> Self {
        Self::of(&ProfConfig::default())
    }
}

/// Переход за фиксированное время: откуда, сколько прошло, длительность.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Transition {
    from: (f64, f64),
    elapsed: f64,
    duration: f64,
}

/// Камера одной оси (см. модуль).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AxisCamera {
    /// Начало видимого окна (рисуется).
    pub start: f64,
    /// Длина видимого окна (рисуется).
    pub span: f64,
    /// Цель анимации `(start, span)`.
    target: Option<(f64, f64)>,
    /// Инвариант анимации: `(момент, доля окна)` — `start = t − f · span`.
    anchor: Option<(f64, f64)>,
    /// Постоянная времени экспоненциального приближения (колесо), с.
    tau: f64,
    /// Переход за фиксированное время (`None` — экспоненциальное
    /// приближение к цели).
    transition: Option<Transition>,
    /// Скорость броска, единиц домена в секунду.
    fling_v: f64,
    /// Постоянная затухания броска, с.
    fling_tau: f64,
    /// Проверить мягкие границы, когда бросок кончится.
    settle_pending: bool,
    /// Домен данных (мягкие границы); `None` — без границ.
    pub bounds: Option<(f64, f64)>,
    /// Пределы длины окна.
    pub min_span: f64,
    pub max_span: f64,
}

impl Default for AxisCamera {
    fn default() -> Self {
        Self::new(0.0, 1.0)
    }
}

/// Неподвижная точка аффинного отображения окна `a → b`: `(момент, доля)`
/// (`None` — длины почти равны, чистый сдвиг).
fn fixed_point(a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
    let r = b.1 / a.1;
    (r.is_finite() && r > 0.0 && r.ln().abs() > 1e-3).then(|| {
        let t = (a.0 * b.1 - b.0 * a.1) / (b.1 - a.1);
        (t, (t - a.0) / a.1)
    })
}

/// Замедление к концу (кубическое): `0 → 0`, `1 → 1`.
pub(crate) fn ease_out(s: f64) -> f64 {
    let s = s.clamp(0.0, 1.0);
    1.0 - (1.0 - s).powi(3)
}

impl AxisCamera {
    pub fn new(start: f64, span: f64) -> Self {
        Self {
            start,
            span,
            target: None,
            anchor: None,
            tau: 0.0,
            transition: None,
            fling_v: 0.0,
            fling_tau: 0.25,
            settle_pending: false,
            bounds: None,
            min_span: 1e-12,
            max_span: f64::MAX,
        }
    }

    /// Пределы длины окна (`min ≤ max`, оба > 0).
    pub fn set_limits(&mut self, min: f64, max: f64) {
        if min.is_finite() && max.is_finite() && min > 0.0 && min <= max {
            self.min_span = min;
            self.max_span = max;
        }
    }

    /// Длина окна в пределах камеры.
    pub fn clamp_span(&self, span: f64) -> f64 {
        span.clamp(self.min_span, self.max_span)
    }

    /// Починить нечисловые значения (публичные поля состояния).
    pub fn sanitize(&mut self, default_span: f64) {
        if !self.span.is_finite() || self.span <= 0.0 {
            self.span = default_span;
        }
        if !self.start.is_finite() {
            self.start = 0.0;
        }
        if self
            .target
            .is_some_and(|(s, l)| !s.is_finite() || !l.is_finite() || l <= 0.0)
        {
            self.target = None;
            self.anchor = None;
            self.transition = None;
        }
        if !self.fling_v.is_finite() {
            self.fling_v = 0.0;
        }
    }

    /// Идёт анимация или бросок.
    pub fn is_animating(&self) -> bool {
        self.target.is_some() || self.fling_v != 0.0
    }

    /// Куда камера придёт: цель анимации или текущее окно (бросок цели не
    /// имеет — текущее).
    pub fn goal(&self) -> (f64, f64) {
        self.target.unwrap_or((self.start, self.span))
    }

    /// Встать в окно сразу (без анимации; анимация и бросок снимаются).
    pub fn set(&mut self, start: f64, span: f64) {
        self.start = start;
        self.span = self.clamp_span(span.max(1e-12));
        self.stop();
    }

    /// Остановить анимацию и бросок (окно остаётся, где есть).
    pub fn stop(&mut self) {
        self.target = None;
        self.anchor = None;
        self.transition = None;
        self.fling_v = 0.0;
        self.settle_pending = false;
    }

    /// Остановить только бросок (нажатие на ось).
    pub fn stop_fling(&mut self) {
        self.fling_v = 0.0;
    }

    /// Масштаб `factor` (< 1 — приблизить) вокруг момента `anchor_t`,
    /// стоящего на доле `frac` окна. Множители копятся в цели.
    pub fn zoom_at(&mut self, factor: f64, anchor_t: f64, frac: f64, p: &CamParams) {
        if !factor.is_finite() || factor <= 0.0 || !anchor_t.is_finite() || !frac.is_finite() {
            return;
        }
        self.fling_v = 0.0;
        self.transition = None;
        let span = self.clamp_span(self.goal().1 * factor);
        let start = anchor_t - frac * span;
        if p.zoom_animated() {
            self.target = Some((start, span));
            self.anchor = Some((anchor_t, frac));
            self.tau = p.zoom_tau;
        } else {
            self.start = start;
            self.span = span;
            self.target = None;
            self.anchor = None;
        }
    }

    /// Масштаб вокруг момента под долей `frac` текущего окна.
    pub fn zoom_at_frac(&mut self, factor: f64, frac: f64, p: &CamParams) {
        let t = self.start + frac * self.span;
        self.zoom_at(factor, t, frac, p);
    }

    /// Сдвиг на `d` единиц домена: сразу (перетаскивание, тачпад,
    /// клавиши) или анимированно (щелчок колеса). Мягкие границы — полокна
    /// за край данных.
    pub fn pan(&mut self, d: f64, animate: bool, p: &CamParams) {
        if !d.is_finite() || d == 0.0 {
            return;
        }
        self.fling_v = 0.0;
        if animate && p.zoom_animated() {
            let (gs, gl) = self.goal();
            let to = self.limit_start(gs + d, gl);
            self.target = Some((to, gl));
            // Сдвиг ломает инвариант масштаба: начало — к цели линейно.
            self.anchor = None;
            self.transition = None;
            self.tau = p.zoom_tau;
        } else {
            let to = self.limit_start(self.start + d, self.span);
            let d = to - self.start;
            self.start = to;
            if let Some((s, _)) = &mut self.target {
                *s += d;
            }
            if let Some((t, _)) = &mut self.anchor {
                *t += d;
            }
            if let Some(tr) = &mut self.transition {
                tr.from.0 += d;
            }
        }
    }

    /// Сдвиг на `dx` пикселей оси шириной `width` (содержимое едет за
    /// курсором: `dx > 0` — окно влево).
    pub fn pan_px(&mut self, dx: f32, width: f32, animate: bool, p: &CamParams) {
        let d = -f64::from(dx) / f64::from(width.max(1.0)) * self.span;
        self.pan(d, animate, p);
    }

    /// Показать `[a, b)` (анимированно, если разрешено в `p` и `animate`).
    #[cfg(test)]
    pub fn fit(&mut self, a: f64, b: f64, animate: bool, p: &CamParams) {
        let len = (b - a).max(1e-12);
        let span = self.clamp_span(len);
        let start = a + len / 2.0 - span / 2.0;
        self.fit_exact(start, span, animate, p);
    }

    /// Показать окно `(start, span)` как есть (длина — в пределах):
    /// переход за [`CamParams::fit_secs`]. Переход, уже идущий, меняет
    /// цель, не начинаясь заново (цель, которая едет — хвост записи, —
    /// догоняется за то же время).
    pub fn fit_exact(&mut self, start: f64, span: f64, animate: bool, p: &CamParams) {
        if !start.is_finite() || !span.is_finite() || span <= 0.0 {
            return;
        }
        let span = self.clamp_span(span);
        self.fling_v = 0.0;
        self.settle_pending = false;
        if !(animate && p.fit_animated()) {
            self.set(start, span);
            return;
        }
        // Новый переход — от текущего окна.
        self.transition = None;
        self.transition_to(start, span, p.fit_secs);
    }

    /// Сменить цель идущего перехода, не начиная его заново (цель едет:
    /// «вся история» растёт); без перехода — [`Self::fit_exact`].
    pub fn retarget(&mut self, start: f64, span: f64, p: &CamParams) {
        match self.transition {
            Some(tr) if start.is_finite() && span.is_finite() && span > 0.0 => {
                let span = self.clamp_span(span);
                self.transition_to(start, span, tr.duration);
            }
            _ => self.fit_exact(start, span, true, p),
        }
    }

    /// Переход к `(start, span)` за `duration` с: вокруг неподвижной точки
    /// отображения «откуда → цель».
    fn transition_to(&mut self, start: f64, span: f64, duration: f64) {
        let tr = match self.transition {
            Some(tr) => Transition { duration, ..tr },
            None => Transition {
                from: (self.start, self.span),
                elapsed: 0.0,
                duration,
            },
        };
        self.transition = Some(tr);
        self.target = Some((start, span));
        self.anchor = fixed_point(tr.from, (start, span));
    }

    /// Бросок со скоростью `v_px` px/с оси шириной `width` (знак — как у
    /// движения курсора: содержимое едет за ним). Медленнее порога —
    /// броска нет, только возврат в границы.
    pub fn fling(&mut self, v_px: f32, width: f32, p: &CamParams) {
        self.settle_pending = true;
        if !p.fling || !v_px.is_finite() || v_px.abs() < FLING_MIN_PX || p.fling_tau <= 0.0 {
            return;
        }
        self.target = None;
        self.anchor = None;
        self.transition = None;
        self.fling_v = -f64::from(v_px) / f64::from(width.max(1.0)) * self.span;
        self.fling_tau = p.fling_tau;
    }

    /// Допустимое начало окна длины `span` при сдвиге пользователем: не
    /// дальше полокна за край данных.
    fn limit_start(&self, start: f64, span: f64) -> f64 {
        let Some((lo, hi)) = self.bounds else {
            return start;
        };
        let min = (lo - 0.5 * span).min(hi - span);
        let max = (hi - 0.5 * span).max(lo);
        start.clamp(min, max)
    }

    /// Начало «в покое»: данные занимают окно, насколько хватает (окно
    /// длиннее данных — данные целиком в окне).
    fn rest_start(&self, start: f64, span: f64) -> f64 {
        let Some((lo, hi)) = self.bounds else {
            return start;
        };
        let (a, b) = (lo.min(hi - span), lo.max(hi - span));
        start.clamp(a, b)
    }

    /// Шаг анимации и броска на `dt` с для оси шириной `width` px.
    /// `true` — камера ещё движется (нужен следующий кадр).
    pub fn tick(&mut self, dt: f64, width: f32, p: &CamParams) -> bool {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT)
        } else {
            0.0
        };
        let px_per_unit = |span: f64| f64::from(width.max(1.0)) / span.max(1e-300);
        if self.fling_v != 0.0 {
            let decay = (-dt / self.fling_tau).exp();
            let d = self.fling_v * self.fling_tau * (1.0 - decay);
            let to = self.limit_start(self.start + d, self.span);
            let hit_edge = to != self.start + d;
            self.start = to;
            self.fling_v *= decay;
            if hit_edge || self.fling_v.abs() * px_per_unit(self.span) < FLING_STOP_PX {
                self.fling_v = 0.0;
            }
        }
        if self.settle_pending && self.fling_v == 0.0 {
            self.settle_pending = false;
            let (gs, gl) = self.goal();
            let rest = self.rest_start(gs, gl);
            if (rest - gs).abs() * px_per_unit(gl) > SNAP_PX {
                if p.fit_animated() {
                    self.transition = None;
                    self.transition_to(rest, gl, p.fit_secs);
                } else {
                    self.set(rest, gl);
                }
            }
        }
        if let Some((ts, tl)) = self.target {
            if let Some(tr) = &mut self.transition {
                // Переход: по времени, с замедлением к концу.
                tr.elapsed += dt;
                let u = ease_out(tr.elapsed / tr.duration.max(1e-6));
                let (fs, fl) = tr.from;
                self.span = (fl.ln() + (tl.ln() - fl.ln()) * u).exp();
                self.start = match self.anchor {
                    Some((t, f)) => t - f * self.span,
                    None => fs + (ts - fs) * u,
                };
                if u >= 1.0 {
                    self.start = ts;
                    self.span = tl;
                    self.target = None;
                    self.anchor = None;
                    self.transition = None;
                }
            } else {
                // Колесо: экспоненциальное приближение к копящейся цели.
                let k = 1.0 - (-dt / self.tau.max(1e-6)).exp();
                self.span = (self.span.ln() + (tl.ln() - self.span.ln()) * k).exp();
                self.start = match self.anchor {
                    Some((t, f)) => t - f * self.span,
                    None => self.start + (ts - self.start) * k,
                };
                let px = px_per_unit(tl);
                if (self.start - ts).abs() * px < SNAP_PX
                    && ((self.start + self.span) - (ts + tl)).abs() * px < SNAP_PX
                {
                    self.start = ts;
                    self.span = tl;
                    self.target = None;
                    self.anchor = None;
                }
            }
        }
        self.is_animating()
    }

    /// Следование за правым краем `end` (живой вид): без анимации — окно
    /// сразу у края; во время анимации (переход «к живому», смена длины) —
    /// цель у края, анимация продолжается.
    pub fn follow_end(&mut self, end: f64) {
        let Some((_, gl)) = self.target else {
            self.fling_v = 0.0;
            self.start = end - self.span;
            return;
        };
        if let Some(tr) = self.transition {
            self.transition_to(end - gl, gl, tr.duration);
        } else {
            // Масштаб колесом / длина окна: правый край — у хвоста.
            self.target = Some((end - gl, gl));
            self.anchor = Some((end, 1.0));
            self.start = end - self.span;
        }
    }

    /// Анимированный переход к правому краю `end` с длиной `span`
    /// («к живому»).
    pub fn animate_to_end(&mut self, end: f64, span: f64, p: &CamParams) {
        let span = self.clamp_span(span);
        self.fit_exact(end - span, span, true, p);
    }
}

// ── Столбцы по целочисленному домену ────────────────────────────────────

/// Раскладка столбцов оси с целочисленным доменом (номера кадров, индексы
/// корзин) под камерой: при элементе уже пикселя элементы группируются по
/// `2^k` на столбец (столбец `floor(элемент / на_столбец)`), так что
/// границы столбцов стоят при сдвиге окна и приходе новых элементов.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct Bins {
    /// Элементов на столбец (степень двойки).
    pub fpc: u64,
    /// Ширина элемента, px.
    pub bar_w: f32,
    /// Номер первого видимого столбца.
    pub c_first: i64,
    /// Видимых столбцов.
    pub n_cols: usize,
    /// Левый край оси, px.
    left: f32,
    /// Начало окна камеры (элемент).
    start: f64,
}

impl Bins {
    pub fn new(cam: &AxisCamera, rect: Rect) -> Self {
        let width = rect.width().max(1.0);
        let bar_w = (f64::from(width) / cam.span.max(1e-9)) as f32;
        let fpc = if bar_w >= 1.0 - 1e-4 {
            1
        } else {
            let need = (1.0 / f64::from(bar_w) - 1e-4).ceil().clamp(1.0, 1e18);
            (need as u64).next_power_of_two()
        };
        let c_first = (cam.start / fpc as f64).floor() as i64;
        let mut b = Self {
            fpc,
            bar_w,
            c_first,
            n_cols: 0,
            left: rect.left(),
            start: cam.start,
        };
        let col_w = b.col_w().max(1e-3);
        b.n_cols = ((rect.right() - b.x(c_first)) / col_w)
            .ceil()
            .clamp(1.0, width.ceil() + 2.0) as usize;
        b
    }

    /// Ширина столбца, px.
    pub fn col_w(&self) -> f32 {
        self.fpc as f32 * self.bar_w
    }

    /// Левый край столбца `c` (абсолютный номер), px.
    pub fn x(&self, c: i64) -> f32 {
        self.left + ((c as f64 * self.fpc as f64 - self.start) * f64::from(self.bar_w)) as f32
    }

    /// Абсолютный столбец под `x`.
    pub fn col_at(&self, x: f32) -> i64 {
        let n = self.start + f64::from(x - self.left) / f64::from(self.bar_w);
        (n / self.fpc as f64).floor() as i64
    }

    /// Элементы столбца `c`, обрезанные доменом `[0, len)`: `None` — пусто.
    pub fn items(&self, c: i64, len: u64) -> Option<(u64, u64)> {
        let c = u64::try_from(c).ok()?;
        let a = c.saturating_mul(self.fpc);
        let b = c.saturating_add(1).saturating_mul(self.fpc).min(len);
        (a < b).then_some((a, b))
    }
}

// ── Ввод оси графика ────────────────────────────────────────────────────

/// Как ось графика понимает перетаскивание основной кнопкой.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum DragMode {
    /// Сдвиг (с броском).
    Pan,
    /// Перетаскивание — дело графика (выбор диапазона); сдвиг — средней
    /// кнопкой, Shift+колесом, горизонтальной прокруткой.
    Custom,
}

/// Итог ввода оси за кадр.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AxisInput {
    /// Пользователь двигал камеру (масштаб, сдвиг, бросок).
    pub moved: bool,
    /// Двойной клик — «вписать всё».
    pub fit_all: bool,
}

/// Прокрутка колесом за кадр по сырым событиям: `(зум колесом, зум
/// Ctrl+колесом, сдвиг px, вертикаль для прокрутки)`. Сырые события — чтобы
/// сглаживала только камера (без двойного сглаживания egui) и сумма
/// множителей была точной.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct Wheel {
    /// Вертикальная прокрутка без модификаторов, точки (зум колесом или
    /// прокрутка дорожек — по схеме).
    pub plain_y: f32,
    /// Ctrl/Cmd+колесо (и щипок тачпада Windows, который приходит так же),
    /// точки.
    pub ctrl: f32,
    /// Горизонтальный сдвиг: Shift+колесо и горизонтальная прокрутка
    /// тачпада, точки.
    pub pan_x: f32,
    /// Щипок (`Event::Zoom`, мультитач): множитель масштаба egui (> 1 —
    /// приблизить).
    pub pinch: f32,
    /// Скорость масштаба Ctrl+колесом egui (`InputOptions::scroll_zoom_speed`).
    pub ctrl_speed: f32,
}

impl Wheel {
    /// Прочитать прокрутку кадра.
    pub fn read(ui: &Ui) -> Self {
        let opts = ui.ctx().options(|o| o.input_options);
        ui.input(|i| {
            let mut w = Self {
                pinch: 1.0,
                ctrl_speed: opts.scroll_zoom_speed,
                ..Self::default()
            };
            for e in &i.events {
                match e {
                    egui::Event::MouseWheel {
                        unit,
                        delta,
                        phase: egui::TouchPhase::Move,
                        modifiers,
                        ..
                    } => {
                        let d = match unit {
                            egui::MouseWheelUnit::Point => *delta,
                            egui::MouseWheelUnit::Line => *delta * opts.line_scroll_speed,
                            egui::MouseWheelUnit::Page => *delta * i.content_rect().height(),
                        };
                        if modifiers.command || modifiers.ctrl {
                            w.ctrl += d.x + d.y;
                        } else if modifiers.shift {
                            w.pan_x += d.x + d.y;
                        } else if !modifiers.alt {
                            w.pan_x += d.x;
                            w.plain_y += d.y;
                        }
                    }
                    egui::Event::Zoom(f) if f.is_finite() && *f > 0.0 => w.pinch *= *f,
                    _ => {}
                }
            }
            if let Some(t) = i.multi_touch() {
                w.pinch *= t.zoom_delta;
            }
            w
        })
    }

    /// Множитель длины окна от Ctrl+колеса и щипка (< 1 — приблизить).
    pub fn ctrl_factor(&self) -> f64 {
        let pinch = if self.pinch.is_finite() && self.pinch > 0.0 {
            f64::from(self.pinch)
        } else {
            1.0
        };
        (-f64::from(self.ctrl) * f64::from(self.ctrl_speed)).exp() / pinch
    }

    /// Горизонтальный сдвиг анимировать (щелчок колеса), а не сразу.
    pub fn pan_animated(&self) -> bool {
        self.pan_x.abs() >= ANIMATED_PAN_PX
    }

    /// Была ли прокрутка, которую ось должна поглотить.
    pub fn any(&self) -> bool {
        self.plain_y != 0.0 || self.ctrl != 0.0 || self.pan_x != 0.0 || self.pinch != 1.0
    }
}

/// Сдвиг перетаскивания за кадр, 1:1 с курсором: в кадре начала — весь
/// путь от нажатия (egui признаёт перетаскивание после нескольких
/// пикселей, и они иначе терялись бы), дальше — дельта кадра.
pub(crate) fn drag_step(ui: &Ui, resp: &Response) -> Vec2 {
    if resp.drag_started() {
        ui.input(|i| i.pointer.total_drag_delta())
            .unwrap_or_else(|| resp.drag_delta())
    } else {
        resp.drag_delta()
    }
}

/// Поглотить прокрутку кадра: родительская `ScrollArea` её не получит.
pub(crate) fn consume_scroll(ui: &Ui) {
    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
}

/// Стандартный ввод оси графика в `rect` (отклик `resp` —
/// `Sense::click_and_drag`): колесо и Ctrl+колесо / щипок — масштаб к
/// курсору, Shift+колесо и горизонтальная прокрутка — сдвиг,
/// перетаскивание (по [`DragMode`]) и средняя кнопка — сдвиг с броском,
/// двойной клик — «вписать всё» ([`AxisInput::fit_all`]).
pub(crate) fn axis_input(
    ui: &Ui,
    resp: &Response,
    rect: Rect,
    cam: &mut AxisCamera,
    drag: DragMode,
    zoom_speed: f32,
    p: &CamParams,
) -> AxisInput {
    let mut out = AxisInput::default();
    let width = rect.width().max(1.0);
    if resp.contains_pointer() {
        let w = Wheel::read(ui);
        if w.any() {
            consume_scroll(ui);
            let frac = ui.input(|i| i.pointer.hover_pos()).map_or(0.5, |q| {
                f64::from(((q.x - rect.left()) / width).clamp(0.0, 1.0))
            });
            let factor = (-f64::from(w.plain_y) * f64::from(zoom_speed)).exp() * w.ctrl_factor();
            if (factor - 1.0).abs() > 1e-9 {
                cam.zoom_at_frac(factor, frac, p);
                out.moved = true;
            }
            if w.pan_x != 0.0 {
                cam.pan_px(w.pan_x, width, w.pan_animated(), p);
                out.moved = true;
            }
        }
        if ui.input(|i| i.pointer.any_pressed()) {
            cam.stop_fling();
        }
    }
    let panning = match drag {
        DragMode::Pan => resp.dragged_by(PointerButton::Primary),
        DragMode::Custom => false,
    } || resp.dragged_by(PointerButton::Middle);
    if panning {
        let d = drag_step(ui, resp).x;
        if d != 0.0 {
            cam.pan_px(d, width, false, p);
            out.moved = true;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let released = resp.drag_stopped_by(PointerButton::Middle)
        || (drag == DragMode::Pan && resp.drag_stopped_by(PointerButton::Primary));
    if released {
        let v = ui.input(|i| i.pointer.velocity()).x;
        cam.fling(v, width, p);
        out.moved = true;
    }
    if resp.double_clicked() {
        out.fit_all = true;
    }
    out
}

/// Шаг анимации осей графиков кадра: параметры и `dt`.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Anim {
    pub p: CamParams,
    pub dt: f64,
}

impl Anim {
    pub fn of(st: &crate::state::ProfState) -> Self {
        Self {
            p: st.cam_params,
            dt: st.frame_dt,
        }
    }
}

/// Ось графика: домен данных, окно «всё», пределы и ввод.
#[derive(Copy, Clone, Debug)]
pub(crate) struct ChartAxis {
    /// Домен данных (мягкие границы).
    pub bounds: (f64, f64),
    /// Окно «всё» `(start, span)` — пока пользователь ось не трогал.
    pub auto: (f64, f64),
    /// Наименьшая длина окна.
    pub min_span: f64,
    /// Перетаскивание основной кнопкой.
    pub drag: DragMode,
    /// Скорость масштаба колесом (`ProfConfig::wheel_zoom_speed`).
    pub zoom_speed: f32,
}

/// Ось графика под камерой: шаг анимации, «всё» (пока пользователь не
/// трогал; данные пришли — окно «всё» новое, без анимации), ввод (колесо,
/// сдвиг, бросок, двойной клик — снова «всё», анимированно). Кадр по
/// анимации заказан.
pub(crate) fn chart_axis(
    ui: &Ui,
    resp: &Response,
    rect: Rect,
    cam: &mut AxisCamera,
    manual: &mut bool,
    axis: ChartAxis,
    anim: Anim,
) {
    let width = rect.width().max(1.0);
    let (lo, hi) = axis.bounds;
    let max = axis.auto.1.max((hi - lo) * 1.25);
    cam.set_limits(axis.min_span.clamp(1e-12, max), max);
    cam.bounds = Some(axis.bounds);
    cam.tick(anim.dt, width, &anim.p);
    if !*manual {
        if cam.is_animating() {
            cam.retarget(axis.auto.0, axis.auto.1, &anim.p);
        } else {
            cam.set(axis.auto.0, axis.auto.1);
        }
    }
    let input = axis_input(ui, resp, rect, cam, axis.drag, axis.zoom_speed, &anim.p);
    if input.moved {
        *manual = true;
    }
    if input.fit_all {
        *manual = false;
        cam.fit_exact(axis.auto.0, axis.auto.1, true, &anim.p);
    }
    if cam.is_animating() {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> CamParams {
        CamParams {
            animate: true,
            zoom_tau: 0.07,
            fit_secs: 0.25,
            fling: true,
            fling_tau: 0.25,
        }
    }

    #[test]
    fn zoom_keeps_the_anchor_on_every_step_and_finishes() {
        let p = params();
        let mut c = AxisCamera::new(1000.0, 500.0);
        c.set_limits(1e-6, 1e9);
        let (t, f) = (1000.0 + 0.3 * 500.0, 0.3);
        c.zoom_at(0.25, t, f, &p);
        let mut frames = 0;
        while c.tick(1.0 / 60.0, 800.0, &p) {
            frames += 1;
            assert!(frames < 100, "анимация конечна");
            assert!((c.start + f * c.span - t).abs() <= c.span * 1e-9);
        }
        assert!((c.span - 125.0).abs() < 1e-9);
        assert!((c.start + f * c.span - t).abs() <= 1e-9);
    }

    #[test]
    fn accumulated_factors_do_not_depend_on_frame_rate() {
        let p = params();
        let run = |dt: f64, steps: &[f64]| {
            let mut c = AxisCamera::new(0.0, 1000.0);
            for &s in steps {
                c.zoom_at_frac(s, 0.5, &p);
                c.tick(dt, 1000.0, &p);
            }
            while c.tick(dt, 1000.0, &p) {}
            c.span
        };
        let a = run(1.0 / 30.0, &[0.25]);
        let b = run(1.0 / 144.0, &[0.5, 0.5]);
        assert!((a / b - 1.0).abs() < 1e-12, "{a} vs {b}");
    }

    #[test]
    fn fit_converges_both_edges_without_overshoot() {
        let p = params();
        let mut c = AxisCamera::new(0.0, 1000.0);
        c.fit(5000.0, 5100.0, true, &p);
        let mut prev = (c.start - 5000.0).abs();
        while c.tick(1.0 / 60.0, 1000.0, &p) {
            let d = (c.start - 5000.0).abs();
            assert!(d <= prev + 1e-6, "монотонно");
            prev = d;
        }
        assert_eq!((c.start, c.span), (5000.0, 100.0));
    }

    #[test]
    fn fling_travels_v_tau_and_stops() {
        let p = params();
        let mut c = AxisCamera::new(0.0, 1000.0);
        // 2000 px/с на оси в 1000 px и окне 1000 единиц = 2000 ед./с.
        c.fling(-2000.0, 1000.0, &p);
        let mut frames = 0;
        while c.tick(1.0 / 60.0, 1000.0, &p) {
            frames += 1;
            assert!(frames < 600);
        }
        let expect = 2000.0 * 0.25;
        assert!((c.start - expect).abs() < expect * 0.1, "{}", c.start);
    }

    #[test]
    fn soft_bounds_limit_pan_and_return_after_release() {
        let p = params();
        let mut c = AxisCamera::new(0.0, 100.0);
        c.bounds = Some((0.0, 1000.0));
        c.pan(-10_000.0, false, &p);
        assert_eq!(c.start, -50.0, "не дальше полокна");
        // Отпускание без скорости — только возврат в границы.
        c.fling(0.0, 500.0, &p);
        while c.tick(1.0 / 60.0, 500.0, &p) {}
        assert_eq!(c.start, 0.0, "вернулось к краю данных");
    }

    #[test]
    fn no_animation_means_instant_and_idle() {
        let p = CamParams {
            animate: false,
            ..params()
        };
        let mut c = AxisCamera::new(0.0, 100.0);
        c.zoom_at_frac(0.5, 0.5, &p);
        assert!(!c.is_animating());
        assert_eq!((c.start, c.span), (25.0, 50.0));
        c.fit(10.0, 20.0, true, &p);
        assert!(!c.is_animating());
    }
}
