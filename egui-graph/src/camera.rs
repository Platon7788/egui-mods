//! Камера: pan + zoom с плавностью и анимациями. Чистая структура без egui.
//!
//! `screen = canvas.min + offset + p × zoom`. `offset` — в экранных пикселях
//! относительно левого-верхнего угла холста, поэтому смещение самого холста
//! (окно переехало) на камеру не влияет.

use egui::{Pos2, Rect, Vec2};

/// Ease-out-cubic.
#[must_use]
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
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
    /// Точка, которая должна остаться на месте при плавном zoom:
    /// `(локальная экранная, графовая)`.
    pivot: Option<(Pos2, Pos2)>,
    anim: Option<CamAnim>,
    /// Пользователь двигал камеру (иначе первая раскладка делает `fit`).
    pub touched: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

impl Camera {
    #[must_use]
    pub fn new() -> Self {
        Self {
            offset: Vec2::ZERO,
            zoom: 1.0,
            zoom_target: 1.0,
            pivot: None,
            anim: None,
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

    /// Сдвиг на `delta` экранных пикселей. Отменяет анимацию.
    pub fn pan(&mut self, delta: Vec2) {
        if delta == Vec2::ZERO {
            return;
        }
        self.offset += delta;
        self.anim = None;
        self.pivot = None;
        self.touched = true;
    }

    /// Плавный zoom на `factor` вокруг локальной точки `pivot_local`.
    pub fn zoom_by(&mut self, factor: f32, pivot_local: Pos2, min: f32, max: f32) {
        if !(factor.is_finite()) || factor <= 0.0 || (factor - 1.0).abs() < 1e-6 {
            return;
        }
        self.anim = None;
        let graph = self.local_to_graph(pivot_local);
        self.zoom_target = (self.zoom_target * factor).clamp(min, max);
        self.pivot = Some((pivot_local, graph));
        self.touched = true;
    }

    /// Мгновенный zoom вокруг локальной точки.
    pub fn set_zoom_immediate(&mut self, zoom: f32, pivot_local: Pos2, min: f32, max: f32) {
        let graph = self.local_to_graph(pivot_local);
        let z = zoom.clamp(min, max);
        self.zoom = z;
        self.zoom_target = z;
        self.offset = pivot_local.to_vec2() - graph.to_vec2() * z;
        self.pivot = None;
        self.anim = None;
        self.touched = true;
    }

    /// Задать состояние напрямую (без анимации).
    pub fn set(&mut self, offset: Vec2, zoom: f32) {
        self.offset = offset;
        self.zoom = zoom;
        self.zoom_target = zoom;
        self.pivot = None;
        self.anim = None;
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
        let w = bounds.width().max(1.0);
        let h = bounds.height().max(1.0);
        let avail_w = (canvas_size.x - padding * 2.0).max(1.0);
        let avail_h = (canvas_size.y - padding * 2.0).max(1.0);
        let z = (avail_w / w).min(avail_h / h).clamp(min, max);
        let center = bounds.center();
        let offset = canvas_size * 0.5 - center.to_vec2() * z;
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
        let z = zoom.unwrap_or(self.zoom_target);
        let offset = canvas_size * 0.5 - graph_p.to_vec2() * z;
        self.go_to(offset, z, animate, dur);
    }

    fn go_to(&mut self, offset: Vec2, zoom: f32, animate: bool, dur: f32) {
        self.pivot = None;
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
    }

    /// Отменить анимацию (остаться где есть).
    pub fn cancel_animation(&mut self) {
        self.anim = None;
        self.pivot = None;
        self.zoom_target = self.zoom;
    }

    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.anim.is_some() || (self.zoom_target - self.zoom).abs() > 1e-6
    }

    /// Продвинуть анимации на `dt` секунд. `smoothing` — постоянная времени
    /// плавного zoom (0 — мгновенно). Возвращает `true`, если что-то ещё
    /// движется (нужен repaint).
    pub fn tick(&mut self, dt: f32, smoothing: f32) -> bool {
        let dt = dt.clamp(0.0, 0.25);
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
            if smoothing <= 0.0 || dt <= 0.0 && smoothing <= 0.0 {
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
                return false;
            }
            return true;
        }
        false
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
