//! Камера: pan + zoom с плавностью и анимациями. Чистая структура без egui.
//!
//! `screen = canvas.min + offset + p × zoom`. `offset` — в экранных пикселях
//! относительно левого-верхнего угла холста, поэтому смещение самого холста
//! (окно переехало) на камеру не влияет.

use egui::{Pos2, Rect, Vec2};
use egui_mods_core::sanitize::clamp_or;

/// Допустимый zoom и согласованный порядок публичных границ.
pub(crate) fn zoom_limits(min: f32, max: f32) -> (f32, f32) {
    let min = clamp_or(min, 0.001, 64.0, 0.05);
    let max = clamp_or(max, 0.001, 64.0, 4.0).max(min);
    (min, max)
}

fn offset(v: Vec2) -> Vec2 {
    Vec2::new(
        clamp_or(v.x, -1e12, 1e12, 0.0),
        clamp_or(v.y, -1e12, 1e12, 0.0),
    )
}

/// Ease-out-cubic.
#[must_use]
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp_or(t, 0.0, 1.0, 0.0);
    1.0 - u * u * u
}

#[derive(Clone, Copy, Debug)]
struct CamAnim {
    from_offset: Vec2,
    from_zoom: f32,
    to_offset: Vec2,
    to_zoom: f32,
    t: f32,
    dur: f32,
}

/// Камера холста.
#[derive(Clone, Debug)]
pub struct Camera {
    pub offset: Vec2,
    pub zoom: f32,
    zoom_target: f32,
    /// Масштаб, который камера выставила сама: другое значение в публичном
    /// `zoom` записал потребитель, и ехать обратно к старой цели нельзя.
    zoom_own: f32,
    /// Точка, которая должна остаться на месте при плавном zoom:
    /// `(локальная экранная, графовая)`.
    pivot: Option<(Pos2, Pos2)>,
    anim: Option<CamAnim>,
    /// Инерция панорамы (экранные px/с); затухает в `tick`.
    velocity: Vec2,
    /// Пользователь двигал камеру (иначе первая раскладка делает `fit`).
    pub touched: bool,
}

/// Затухание инерции (1/с): за ~0,4 с скорость падает в e^2.4 раз.
const INERTIA_DECAY: f32 = 6.0;
/// Ниже этой скорости (px/с) инерция останавливается.
const INERTIA_STOP: f32 = 4.0;

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

impl Camera {
    /// Публичные поля нормализуются до арифметики; zoom 0.001..64,
    /// offset ±10¹² экранных пунктов. Повреждённое состояние отменяет анимацию.
    pub(crate) fn normalize(&mut self) {
        let z = clamp_or(self.zoom, 0.001, 64.0, 1.0);
        let o = offset(self.offset);
        if !self.offset.is_finite() || self.offset != o || !self.zoom.is_finite() || self.zoom != z
        {
            self.offset = o;
            self.zoom = z;
            self.zoom_target = z;
            self.anim = None;
            self.pivot = None;
            self.velocity = Vec2::ZERO;
        }
        if self.zoom != self.zoom_own {
            self.zoom_target = self.zoom;
            self.anim = None;
            self.pivot = None;
        }
        self.zoom_own = self.zoom;
    }

    #[must_use]
    pub fn new() -> Self {
        Self {
            offset: Vec2::ZERO,
            zoom: 1.0,
            zoom_target: 1.0,
            zoom_own: 1.0,
            pivot: None,
            anim: None,
            velocity: Vec2::ZERO,
            touched: false,
        }
    }

    /// Целевой zoom (куда едет плавный zoom).
    #[must_use]
    pub fn zoom_target(&self) -> f32 {
        self.zoom_target
    }

    #[inline]
    #[must_use]
    pub fn to_screen(&self, canvas: Rect, p: Pos2) -> Pos2 {
        canvas.min + self.offset + p.to_vec2() * self.zoom
    }

    #[inline]
    #[must_use]
    pub fn to_graph(&self, canvas: Rect, p: Pos2) -> Pos2 {
        let z = if self.zoom > 0.0 { self.zoom } else { 1.0 };
        Pos2::ZERO + ((p - canvas.min) - self.offset) / z
    }

    /// Локальная (относительно `canvas.min`) точка → графовая.
    #[inline]
    #[must_use]
    fn local_to_graph(&self, local: Pos2) -> Pos2 {
        let z = if self.zoom > 0.0 { self.zoom } else { 1.0 };
        Pos2::ZERO + (local.to_vec2() - self.offset) / z
    }

    /// Прямоугольник холста в графовых координатах.
    #[must_use]
    pub fn visible_graph_rect(&self, canvas: Rect) -> Rect {
        Rect::from_min_max(
            self.to_graph(canvas, canvas.min),
            self.to_graph(canvas, canvas.max),
        )
    }

    /// Прервать анимацию перелёта, оставшись на месте: цель zoom — текущий
    /// zoom, иначе `tick` продолжил бы тянуть zoom к цели прерванной
    /// анимации без pivot (масштабирование вокруг угла холста).
    fn interrupt(&mut self) {
        if self.anim.take().is_some() {
            self.zoom_target = self.zoom;
            self.pivot = None;
        }
        self.velocity = Vec2::ZERO;
    }

    /// Сдвинуть картинку. Опорная точка плавного масштаба едет вместе с ней:
    /// иначе следующий `tick` пересчитал бы `offset` от старой и стёр сдвиг.
    fn shift(&mut self, delta: Vec2) {
        self.offset = offset(self.offset + delta);
        if let Some((local, _)) = &mut self.pivot {
            *local += delta;
        }
    }

    /// Сдвиг на `delta` экранных пикселей. Отменяет анимацию и инерцию.
    ///
    /// `NaN`/`inf` игнорируются — иначе одна плохая дельта отравляла бы
    /// `offset` и вся дальнейшая работа камеры давала бы `NaN`.
    pub fn pan(&mut self, delta: Vec2) {
        // Порядок важен: `delta == Vec2::ZERO` c NaN-компонентой в debug
        // паникует внутри `PartialEq` epaint. Сначала — is_finite.
        if !delta.is_finite() || delta == Vec2::ZERO {
            return;
        }
        self.interrupt();
        self.normalize();
        self.shift(delta);
        self.touched = true;
    }

    /// Запустить инерцию панорамы со скоростью `velocity` (px/с).
    pub fn fling(&mut self, velocity: Vec2) {
        if !velocity.is_finite() || velocity.length() < INERTIA_STOP {
            return;
        }
        self.interrupt();
        self.normalize();
        self.velocity = offset(velocity);
        self.touched = true;
    }

    /// Плавный zoom на `factor` вокруг локальной точки `pivot_local`.
    /// Прерванная анимация перелёта не влияет: цель считается от текущего zoom.
    pub fn zoom_by(&mut self, factor: f32, pivot_local: Pos2, min: f32, max: f32) {
        if !(factor.is_finite()) || factor <= 0.0 || (factor - 1.0).abs() < 1e-6 {
            return;
        }
        if !pivot_local.is_finite() {
            return;
        }
        self.interrupt();
        self.normalize();
        let (min, max) = zoom_limits(min, max);
        let graph = self.local_to_graph(pivot_local);
        self.zoom_target = (self.zoom_target * factor).clamp(min, max);
        self.pivot = Some((pivot_local, graph));
        self.touched = true;
    }

    /// Мгновенный zoom вокруг локальной точки.
    ///
    /// Некорректные аргументы (`NaN`, `zoom <= 0`) игнорируются.
    pub fn set_zoom_immediate(&mut self, zoom: f32, pivot_local: Pos2, min: f32, max: f32) {
        if !zoom.is_finite() || zoom <= 0.0 || !pivot_local.to_vec2().is_finite() {
            return;
        }
        self.normalize();
        let (min, max) = zoom_limits(min, max);
        let graph = self.local_to_graph(pivot_local);
        let z = zoom.clamp(min.max(1e-4), max.max(1e-4));
        self.zoom = z;
        self.zoom_own = z;
        self.zoom_target = z;
        self.offset = offset(pivot_local.to_vec2() - graph.to_vec2() * z);
        self.pivot = None;
        self.anim = None;
        self.touched = true;
    }

    /// Задать состояние напрямую (без анимации). Считается действием
    /// пользователя: авто-fit при смене графа больше не срабатывает.
    ///
    /// `NaN`/`inf`/`zoom <= 0` игнорируются: одна плохая передача из
    /// пользовательского кода не должна отравлять камеру насовсем.
    pub fn set(&mut self, offset: Vec2, zoom: f32) {
        if !offset.is_finite() || !zoom.is_finite() || zoom <= 0.0 {
            return;
        }
        self.offset = self::offset(offset);
        self.zoom = zoom.clamp(0.001, 64.0);
        self.zoom_own = self.zoom;
        self.zoom_target = self.zoom;
        self.pivot = None;
        self.anim = None;
        self.velocity = Vec2::ZERO;
        self.touched = true;
    }

    /// Вписать `bounds` в холст размера `canvas_size` с отступом `padding`.
    pub fn fit(
        &mut self,
        bounds: Rect,
        canvas_size: Vec2,
        padding: f32,
        min: f32,
        max: f32,
        animate: bool,
        dur: f32,
    ) {
        self.fit_around(
            bounds,
            bounds.center(),
            canvas_size,
            padding,
            min,
            max,
            animate,
            dur,
        );
    }

    /// [`Self::fit`], но если `bounds` не помещается даже при наименьшем
    /// масштабе, виден участок с `anchor`, а не середина.
    pub(crate) fn fit_around(
        &mut self,
        bounds: Rect,
        anchor: Pos2,
        canvas_size: Vec2,
        padding: f32,
        min: f32,
        max: f32,
        animate: bool,
        dur: f32,
    ) {
        if !bounds.is_finite() || !canvas_size.is_finite() {
            return;
        }
        self.normalize();
        let (min, max) = zoom_limits(min, max);
        let padding = clamp_or(padding, 0.0, 65536.0, 24.0);
        let w = bounds.width().max(1.0);
        let h = bounds.height().max(1.0);
        let avail_w = (canvas_size.x - padding * 2.0).max(1.0);
        let avail_h = (canvas_size.y - padding * 2.0).max(1.0);
        let z = (avail_w / w).min(avail_h / h).clamp(min, max);
        let axis = |lo: f32, hi: f32, avail: f32, anchor: f32| {
            let half = avail * 0.5 / z;
            if hi - lo <= half * 2.0 || !anchor.is_finite() {
                (lo + hi) * 0.5
            } else {
                anchor.max(lo + half).min(hi - half)
            }
        };
        let center = Vec2::new(
            axis(bounds.min.x, bounds.max.x, avail_w, anchor.x),
            axis(bounds.min.y, bounds.max.y, avail_h, anchor.y),
        );
        let offset = canvas_size * 0.5 - center * z;
        self.go_to(offset, z, animate, dur);
    }

    /// Центрировать графовую точку; `zoom == None` — оставить текущий (целевой).
    pub fn center_on(
        &mut self,
        graph_p: Pos2,
        canvas_size: Vec2,
        zoom: Option<f32>,
        animate: bool,
        dur: f32,
    ) {
        if !graph_p.is_finite() || !canvas_size.is_finite() {
            return;
        }
        self.normalize();
        let z = clamp_or(zoom.unwrap_or(self.zoom_target), 0.001, 64.0, self.zoom);
        let offset = canvas_size * 0.5 - graph_p.to_vec2() * z;
        self.go_to(offset, z, animate, dur);
    }

    fn go_to(&mut self, offset: Vec2, zoom: f32, animate: bool, dur: f32) {
        let offset = self::offset(offset);
        let dur = clamp_or(dur, 0.0, 60.0, 0.0);
        self.pivot = None;
        self.velocity = Vec2::ZERO;
        if animate && dur > 0.0 {
            self.anim = Some(CamAnim {
                from_offset: self.offset,
                from_zoom: self.zoom,
                to_offset: offset,
                to_zoom: zoom,
                t: 0.0,
                dur,
            });
            self.zoom_target = zoom;
        } else {
            self.anim = None;
            self.offset = offset;
            self.zoom = zoom;
            self.zoom_target = zoom;
        }
        self.zoom_own = self.zoom;
    }

    /// Отменить анимацию и инерцию (остаться где есть).
    pub fn cancel_animation(&mut self) {
        self.interrupt();
        self.pivot = None;
        self.zoom_target = self.zoom;
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.anim.is_some()
            || (self.zoom_target - self.zoom).abs() > 1e-6
            || self.velocity != Vec2::ZERO
    }

    /// Продвинуть анимации на `dt` секунд. `smoothing` — постоянная времени
    /// плавного zoom (0 — мгновенно). Возвращает `true`, если что-то ещё
    /// движется (нужен repaint).
    pub fn tick(&mut self, dt: f32, smoothing: f32) -> bool {
        self.normalize();
        let moving = self.advance(dt, smoothing);
        self.zoom_own = self.zoom;
        moving
    }

    fn advance(&mut self, dt: f32, smoothing: f32) -> bool {
        let dt = clamp_or(dt, 0.0, 0.25, 0.0);
        let smoothing = clamp_or(smoothing, 0.0, 60.0, 0.08);
        if self.velocity != Vec2::ZERO {
            self.shift(self.velocity * dt);
            self.velocity *= (-INERTIA_DECAY * dt).exp();
            if self.velocity.length() < INERTIA_STOP {
                self.velocity = Vec2::ZERO;
            }
        }
        if let Some(a) = &mut self.anim {
            a.t = if a.dur > 0.0 { a.t + dt / a.dur } else { 1.0 };
            let e = ease_out_cubic(a.t);
            self.offset = a.from_offset + (a.to_offset - a.from_offset) * e;
            self.zoom = a.from_zoom + (a.to_zoom - a.from_zoom) * e;
            if a.t >= 1.0 {
                self.offset = a.to_offset;
                self.zoom = a.to_zoom;
                self.zoom_target = a.to_zoom;
                self.anim = None;
                return false;
            }
            return true;
        }
        if (self.zoom_target - self.zoom).abs() > 1e-6 {
            if smoothing <= 0.0 {
                self.zoom = self.zoom_target;
            } else {
                let k = 1.0 - (-dt / smoothing).exp();
                self.zoom += (self.zoom_target - self.zoom) * k;
                if (self.zoom_target - self.zoom).abs() < self.zoom_target * 1e-3 {
                    self.zoom = self.zoom_target;
                }
            }
            if let Some((local, graph)) = self.pivot {
                self.offset = local.to_vec2() - graph.to_vec2() * self.zoom;
            }
            if (self.zoom_target - self.zoom).abs() <= 1e-6 {
                self.pivot = None;
                return self.velocity != Vec2::ZERO;
            }
            return true;
        }
        self.velocity != Vec2::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(800.0, 600.0))
    }

    #[test]
    fn roundtrip() {
        let mut c = Camera::new();
        c.set(Vec2::new(30.0, -40.0), 1.5);
        let p = Pos2::new(123.0, -45.0);
        let s = c.to_screen(canvas(), p);
        let back = c.to_graph(canvas(), s);
        assert!((back - p).length() < 1e-3);
    }

    /// Сдвиг и инерция во время плавного масштаба складываются с ним, а не
    /// теряются: точка под курсором уезжает ровно на сдвиг.
    #[test]
    fn pan_during_smooth_zoom_is_kept() {
        let pivot = Pos2::new(300.0, 200.0);
        let shift = Vec2::new(100.0, -30.0);
        let mut c = Camera::new();
        c.set(Vec2::new(50.0, 50.0), 1.0);
        let anchor = c.local_to_graph(pivot);
        c.zoom_by(2.0, pivot, 0.05, 4.0);
        c.tick(1.0 / 60.0, 0.08);
        c.pan(shift);
        while c.tick(1.0 / 60.0, 0.08) {}
        let now = c.offset + anchor.to_vec2() * c.zoom;
        assert!((now - (pivot.to_vec2() + shift)).length() < 0.1, "{now:?}");
    }

    #[test]
    fn zoom_keeps_pivot_fixed_after_settling() {
        let mut c = Camera::new();
        c.set(Vec2::new(50.0, 50.0), 1.0);
        let pivot = Pos2::new(300.0, 200.0);
        let before = c.local_to_graph(pivot);
        c.zoom_by(2.0, pivot, 0.05, 4.0);
        let mut ticks = 0;
        while c.tick(1.0 / 60.0, 0.08) {
            ticks += 1;
            assert!(ticks < 200, "плавный zoom не сходится");
            let now = c.local_to_graph(pivot);
            assert!((now - before).length() < 1e-2, "точка под курсором уехала");
        }
        assert!((c.zoom - 2.0).abs() < 1e-5);
        assert!((c.local_to_graph(pivot) - before).length() < 1e-2);
        assert!(!c.is_animating());
    }

    #[test]
    fn fit_places_bounds_inside_canvas() {
        let mut c = Camera::new();
        let b = Rect::from_min_max(Pos2::new(-100.0, -50.0), Pos2::new(900.0, 350.0));
        let cv = canvas();
        c.fit(b, cv.size(), 24.0, 0.05, 4.0, false, 0.0);
        let vis = c.visible_graph_rect(cv);
        assert!(vis.contains_rect(b), "{vis:?} не содержит {b:?}");
        assert!((vis.center() - b.center()).length() < 1.0);
    }

    /// Высокий граф: виден верх, а не середина; короткая ось — по центру.
    #[test]
    fn fit_of_a_huge_graph_shows_the_anchor() {
        let mut c = Camera::new();
        let cv = canvas();
        let b = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 1_000_000.0));
        let top = Pos2::new(500.0, 0.0);
        c.fit_around(b, top, cv.size(), 24.0, 0.05, 4.0, false, 0.0);
        let s = c.to_screen(cv, top);
        assert!((s.y - (cv.min.y + 24.0)).abs() < 0.1, "{s:?}");
        assert!((s.x - cv.center().x).abs() < 0.1, "{s:?}");
    }

    /// Запись в публичное поле — новая цель, а не помеха старой.
    #[test]
    fn writing_zoom_directly_sticks() {
        let mut c = Camera::new();
        c.zoom_by(3.0, Pos2::new(10.0, 10.0), 0.05, 4.0);
        c.tick(1.0 / 60.0, 0.08);
        c.zoom = 0.5;
        assert!(!c.tick(1.0 / 60.0, 0.08));
        assert_eq!((c.zoom, c.zoom_target()), (0.5, 0.5));
    }

    #[test]
    fn center_on_animates_and_arrives() {
        let mut c = Camera::new();
        let cv = canvas();
        c.center_on(Pos2::new(500.0, 500.0), cv.size(), Some(2.0), true, 0.25);
        assert!(c.is_animating());
        for _ in 0..30 {
            c.tick(1.0 / 60.0, 0.08);
        }
        assert!(!c.is_animating());
        let center = c.to_graph(cv, cv.center());
        assert!((center - Pos2::new(500.0, 500.0)).length() < 1e-2);
        assert!((c.zoom - 2.0).abs() < 1e-5);
    }

    #[test]
    fn pan_during_flight_keeps_zoom_and_wheel_zooms_in() {
        let mut c = Camera::new();
        let cv = Vec2::new(800.0, 600.0);
        c.center_on(Pos2::new(500.0, 500.0), cv, Some(0.3), true, 0.25);
        for _ in 0..5 {
            c.tick(1.0 / 60.0, 0.08);
        }
        let z = c.zoom;
        c.pan(Vec2::new(10.0, 0.0));
        for _ in 0..60 {
            c.tick(1.0 / 60.0, 0.08);
        }
        assert!(
            (c.zoom - z).abs() < 1e-5,
            "pan не продолжает zoom прерванного перелёта"
        );
        // Колесо «приблизить» во время перелёта 1→0.3 действительно приближает.
        let mut c = Camera::new();
        c.center_on(Pos2::new(500.0, 500.0), cv, Some(0.3), true, 0.25);
        for _ in 0..5 {
            c.tick(1.0 / 60.0, 0.08);
        }
        let z = c.zoom;
        c.zoom_by(1.2, Pos2::new(400.0, 300.0), 0.05, 4.0);
        for _ in 0..60 {
            c.tick(1.0 / 60.0, 0.08);
        }
        assert!(c.zoom > z, "{} > {z}", c.zoom);
    }

    #[test]
    fn fling_decays_and_moves() {
        let mut c = Camera::new();
        c.fling(Vec2::new(600.0, 0.0));
        assert!(c.is_animating());
        let mut ticks = 0;
        while c.tick(1.0 / 60.0, 0.0) {
            ticks += 1;
            assert!(ticks < 600);
        }
        let moved = c.offset.x;
        assert!(moved > 50.0 && moved < 200.0, "{moved}");
        assert!(!c.is_animating());
        c.fling(Vec2::new(1.0, 0.0));
        assert!(!c.is_animating(), "слишком медленно — без инерции");
    }

    #[test]
    fn pan_cancels_animation() {
        let mut c = Camera::new();
        c.center_on(
            Pos2::new(500.0, 500.0),
            Vec2::new(800.0, 600.0),
            None,
            true,
            0.25,
        );
        c.pan(Vec2::new(5.0, 0.0));
        assert!(!c.is_animating());
        assert!(c.touched);
    }
}
