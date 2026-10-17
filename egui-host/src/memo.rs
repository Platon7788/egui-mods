//! Память о последнем показанном кадре: решение «кадр совпадает с тем, что
//! уже на экране, GPU можно не трогать».
//!
//! Чистая логика без GPU, целиком покрыта модульными тестами. Правило
//! корректности одно: **сомнение — рисовать**. Ложный пропуск оставляет на
//! экране устаревшие пиксели, а лишний кадр стоит только процессора.
//!
//! # Ключ тождественности
//!
//! Кадр совпадает с показанным, только если совпадает всё, от чего зависят
//! пиксели:
//!
//! * `FullOutput::shapes` — `Vec<ClippedShape>`. `ClippedShape`, `Shape`,
//!   `TextShape`, `Galley`, `Mesh` реализуют `PartialEq` (epaint-0.37.0,
//!   `lib.rs:127`, `shapes/shape.rs:26`, `shapes/text_shape.rs:10`,
//!   `text/text_layout_types.rs:745`, `mesh.rs:58`), поэтому сравнение идёт на
//!   уровне фигур и тесселяция тоже пропускается. Сравнение — собственное
//!   ([`shape_eq`]): `Arc<Galley>` и `Arc<Mesh>` сперва сверяются по указателю
//!   (неизменяемые данные за одним `Arc` совпадают заведомо), и только потом
//!   глубоко. Разный указатель при равном содержимом даёт `true` глубоким
//!   сравнением; `NaN` даёт `false` (рисуем).
//! * `ClippedShape::transform_after_tessellation` (epaint 0.37) сравнивается
//!   вместе с `clip_rect`: та же фигура с другим преобразованием — другой кадр.
//! * `Shape::Callback` — кадр с обратным вызовом не совпадает никогда: обратный
//!   вызов рисует сам и может менять картинку при тех же фигурах
//!   (`PaintCallback::eq` сверяет лишь `Arc::ptr_eq`).
//! * `pixels_per_point`, размер поверхности, цвет очистки.
//! * Любая непустая `TexturesDelta` (`set` или `free`) — кадр не совпадает и
//!   дельта применяется как обычно.
//! * Валидность памяти: [`PaintMemo::invalidate`] зовут первый кадр, показ окна,
//!   ресайз, переконфигурация, пересоздание поверхности и устройства, неудачный
//!   захват или показ, `Occluded`, смена темы и масштаба.
//!
//! Неучтённое: собственные нативные текстуры `egui_wgpu` (`register_native_texture`)
//! меняют содержимое без `TexturesDelta`; `HostApp` доступа к рендереру не
//! имеет, так что хост такие текстуры не создаёт.

use std::time::{Duration, Instant};

use egui::Color32;
use egui::epaint::{ClippedShape, Shape, TessellationOptions, TextShape};

use crate::info::FrameCause;

/// Причины кадра, после которых показанному ранее кадру верить нельзя: окно
/// показали или восстановили, изменили размер или масштаб, ОС просит
/// перерисовать (`WM_PAINT`), повтор после сбоя, первый кадр и неопознанное.
/// Остальные (ввод, пробуждение, продолжение egui, анимация, фокус) пиксели
/// окна сами по себе не портят: их разницу видно по фигурам.
pub(crate) fn cause_invalidates(c: FrameCause) -> bool {
    matches!(
        c,
        FrameCause::Show
            | FrameCause::Resize
            | FrameCause::OsRedraw
            | FrameCause::Retry
            | FrameCause::Other
    )
}

/// Всё, что определяет пиксели кадра, кроме самих фигур.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FrameKey {
    pub pixels_per_point: f32,
    pub size: [u32; 2],
    pub clear: Color32,
    /// Параметры тесселяции (`Context::tessellate` читает их из настроек egui):
    /// сглаживание, округление текста, отладочная раскраска, грубая отсечка.
    /// Те же фигуры с другими параметрами дают другие пиксели.
    pub tessellation: TessellationOptions,
}

/// Сколько кадров подряд должны оказаться изменёнными, чтобы перестать их
/// сравнивать (и копировать фигуры): постоянно меняющийся UI платит за
/// сравнение зря.
pub(crate) const BACKOFF_AFTER: u32 = 8;

/// Пауза без кадров, после которой сравнение возобновляется.
pub(crate) const BACKOFF_IDLE: Duration = Duration::from_secs(1);
/// Пока сравнение отключено, каждый N-й нарисованный кадр всё же снимается, и
/// следующий проход его сравнивает («зонд»): совпал — пропуски возобновляются
/// (UI замер, а egui всё ещё перерисовывает), не совпал — отказ остаётся, а цена
/// ограничена примерно 1/N полного сравнения.
pub(crate) const BACKOFF_PROBE_EVERY: u32 = 8;

/// Память о последнем показанном кадре.
#[derive(Debug, Default)]
pub(crate) struct PaintMemo {
    /// Фигуры последнего показанного кадра; буфер переиспользуется.
    shapes: Vec<ClippedShape>,
    key: Option<FrameKey>,
    /// Ключ кадра, который сейчас рисуется (становится `key` после показа).
    pending: Option<FrameKey>,
    /// Подряд нарисованных (изменённых) кадров.
    streak: u32,
    /// Нарисованных кадров с последнего зонда (пока сравнение отключено).
    probe: u32,
    /// Когда был последний проход (для паузы).
    last_pass: Option<Instant>,
}

impl PaintMemo {
    /// Забыть показанный кадр: следующий обязательно рисуется. Сбрасывает и
    /// отказ от сравнения.
    pub fn invalidate(&mut self) {
        self.key = None;
        self.pending = None;
        self.streak = 0;
        self.probe = 0;
    }

    /// Отмечает проход в момент `now`; пауза дольше [`BACKOFF_IDLE`] снимает
    /// отказ от сравнения.
    pub fn tick(&mut self, now: Instant) {
        if self
            .last_pass
            .is_some_and(|t| now.saturating_duration_since(t) > BACKOFF_IDLE)
        {
            self.streak = 0;
        }
        self.last_pass = Some(now);
    }

    /// Сравнивать ли кадры. Нет — слишком долго всё менялось и зонд не
    /// снят; с зондом в памяти сравнивать нужно, даже если отказ включён.
    pub fn comparing(&self) -> bool {
        self.streak < BACKOFF_AFTER || self.key.is_some()
    }

    /// Кадр пропущен как неизменный: отказ от сравнения снимается.
    pub fn note_skip(&mut self) {
        self.streak = 0;
        self.probe = 0;
    }

    /// Начало отрисовки кадра: прежнее содержимое больше не соответствует
    /// экрану, снимок нового запоминается (если можно и если сравнение не
    /// отключено). Показ подтверждается [`Self::presented`].
    pub fn begin_draw(&mut self, shapes: &[ClippedShape], key: FrameKey) {
        self.key = None;
        self.pending = None;
        self.streak = self.streak.saturating_add(1);
        if self.streak >= BACKOFF_AFTER {
            // Отказ от сравнения: снимок лишь у каждого N-го кадра (зонд).
            self.probe += 1;
            if self.probe < BACKOFF_PROBE_EVERY {
                return;
            }
            self.probe = 0;
        }
        if shapes.iter().any(|c| has_callback(&c.shape)) {
            return;
        }
        // Клонирование дёшево (галеи и меши за `Arc`); буфер не пересоздаётся.
        self.shapes.clear();
        self.shapes.extend_from_slice(shapes);
        self.pending = Some(key);
    }

    /// Кадр показан (`true`) либо нет: запоминается только показанный.
    pub fn presented(&mut self, ok: bool) {
        self.key = if ok { self.pending.take() } else { None };
        self.pending = None;
    }

    /// Помнит ли память показанный кадр.
    #[cfg(test)]
    pub fn is_valid(&self) -> bool {
        self.key.is_some()
    }

    /// `true` — кадр совпадает с показанным, рисовать не нужно.
    ///
    /// `textures_changed` — `TexturesDelta` не пуста.
    pub fn unchanged(
        &self,
        shapes: &[ClippedShape],
        key: FrameKey,
        textures_changed: bool,
    ) -> bool {
        let Some(shown) = &self.key else {
            return false;
        };
        if textures_changed || *shown != key {
            return false;
        }
        shapes_eq(&self.shapes, shapes)
    }
}

fn shapes_eq(a: &[ClippedShape], b: &[ClippedShape]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.clip_rect == y.clip_rect
                && x.transform_after_tessellation == y.transform_after_tessellation
                && shape_eq(&x.shape, &y.shape)
        })
}

pub(crate) fn has_callback(s: &Shape) -> bool {
    match s {
        Shape::Callback(_) => true,
        Shape::Vec(v) => v.iter().any(has_callback),
        _ => false,
    }
}

/// Сравнение фигур. Обратный вызов никогда не равен; `Arc` с данными сперва
/// сверяется по указателю.
pub(crate) fn shape_eq(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Callback(_), _) | (_, Shape::Callback(_)) => false,
        (Shape::Vec(x), Shape::Vec(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| shape_eq(p, q))
        }
        (Shape::Mesh(x), Shape::Mesh(y)) => std::sync::Arc::ptr_eq(x, y) || x == y,
        (Shape::Text(x), Shape::Text(y)) => text_eq(x, y),
        _ => a == b,
    }
}

fn text_eq(a: &TextShape, b: &TextShape) -> bool {
    // Без `..`: новое поле `TextShape` не скомпилируется молча мимо сравнения.
    let TextShape {
        pos,
        galley,
        underline,
        fallback_color,
        override_text_color,
        opacity_factor,
        angle,
    } = a;
    *pos == b.pos
        && (std::sync::Arc::ptr_eq(galley, &b.galley) || *galley == b.galley)
        && *underline == b.underline
        && *fallback_color == b.fallback_color
        && *override_text_color == b.override_text_color
        && *opacity_factor == b.opacity_factor
        && *angle == b.angle
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::emath::TSTransform;
    use egui::epaint::{Mesh, PaintCallback, RectShape};
    use egui::{Rect, Stroke, pos2, vec2};

    use super::*;

    fn key() -> FrameKey {
        FrameKey {
            pixels_per_point: 1.0,
            size: [800, 600],
            clear: Color32::BLACK,
            tessellation: TessellationOptions::default(),
        }
    }

    fn rect(color: Color32, x: f32) -> ClippedShape {
        ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)),
            shape: Shape::Rect(RectShape::filled(
                Rect::from_min_size(pos2(x, 10.0), vec2(50.0, 20.0)),
                0,
                color,
            )),
        }
    }

    fn shown(shapes: &[ClippedShape]) -> PaintMemo {
        let mut m = PaintMemo::default();
        m.begin_draw(shapes, key());
        m.presented(true);
        m
    }

    /// Фигуры UI с одной подписью; несколько проходов, чтобы раскладка устоялась.
    fn ui_shapes(ctx: &egui::Context, text: &str) -> Vec<ClippedShape> {
        let mut out = Vec::new();
        for _ in 0..3 {
            let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.label(text);
            });
            o.textures_delta.clear();
            out = std::mem::take(&mut o.shapes);
        }
        out
    }

    #[test]
    fn causes_that_distrust_the_screen() {
        use FrameCause as C;
        for c in [C::Show, C::Resize, C::OsRedraw, C::Retry, C::Other] {
            assert!(cause_invalidates(c), "{c:?}");
        }
        for c in [C::Input, C::Wake, C::EguiRepaint, C::Animation, C::Focus] {
            assert!(!cause_invalidates(c), "{c:?}");
        }
    }

    #[test]
    fn toggled_tessellation_options_force_a_paint() {
        let s = vec![rect(Color32::RED, 0.0)];
        let m = shown(&s);
        let mut k = key();
        k.tessellation.feathering = !k.tessellation.feathering;
        assert!(!m.unchanged(&s, k, false), "feathering");
        let mut k = key();
        k.tessellation.round_text_to_pixels = !k.tessellation.round_text_to_pixels;
        assert!(!m.unchanged(&s, k, false), "round_text_to_pixels");
        assert!(m.unchanged(&s, key(), false));
    }

    #[test]
    fn real_context_tessellation_options_reach_the_key() {
        let ctx = egui::Context::default();
        let a = ctx.tessellation_options(|o| *o);
        ctx.tessellation_options_mut(|o| o.feathering = !o.feathering);
        let b = ctx.tessellation_options(|o| *o);
        assert_ne!(a, b);
    }

    /// Изменённые кадры подряд: после `BACKOFF_AFTER` сравнение отключается и
    /// фигуры больше не копируются.
    fn paint_changed(m: &mut PaintMemo, n: u32) {
        for i in 0..n {
            let s = [rect(Color32::RED, i as f32)];
            m.begin_draw(&s, key());
            m.presented(true);
        }
    }

    #[test]
    fn backoff_after_k_changed_frames_stops_comparing_and_copying() {
        let mut m = PaintMemo::default();
        assert!(m.comparing());
        paint_changed(&mut m, BACKOFF_AFTER - 1);
        assert!(m.comparing());
        paint_changed(&mut m, 1);
        assert!(!m.comparing(), "K кадров подряд изменились");
        // Дальше снимок не делается: память пуста, пропуск невозможен.
        paint_changed(&mut m, 1);
        assert!(!m.is_valid());
    }

    #[test]
    fn backoff_resumes_after_idle_invalidate_or_skip() {
        let t = Instant::now();
        // Пауза дольше секунды.
        let mut m = PaintMemo::default();
        m.tick(t);
        paint_changed(&mut m, BACKOFF_AFTER);
        assert!(!m.comparing());
        m.tick(t + BACKOFF_IDLE / 2);
        assert!(!m.comparing(), "короткая пауза не снимает отказ");
        m.tick(t + BACKOFF_IDLE / 2 + BACKOFF_IDLE + Duration::from_millis(1));
        assert!(m.comparing(), "после простоя сравнение возобновлено");
        // invalidate.
        let mut m = PaintMemo::default();
        paint_changed(&mut m, BACKOFF_AFTER);
        m.invalidate();
        assert!(m.comparing());
        // Пропуск.
        let mut m = PaintMemo::default();
        paint_changed(&mut m, BACKOFF_AFTER - 1);
        m.note_skip();
        paint_changed(&mut m, BACKOFF_AFTER - 1);
        assert!(m.comparing(), "пропуск обнулил счётчик");
    }

    /// Один проход хоста: сравнить (если можно) и пропустить либо нарисовать.
    /// `true` — кадр пропущен.
    fn pass(m: &mut PaintMemo, shapes: &[ClippedShape]) -> bool {
        if m.comparing() && m.unchanged(shapes, key(), false) {
            m.note_skip();
            return true;
        }
        m.begin_draw(shapes, key());
        m.presented(true);
        false
    }

    #[test]
    fn backoff_probes_and_resumes_skipping_when_ui_goes_static() {
        let mut m = PaintMemo::default();
        // UI менялся 10 кадров (плавное затухание наведения)...
        for i in 0..10 {
            assert!(!pass(&mut m, &[rect(Color32::RED, i as f32)]));
        }
        assert!(
            !m.comparing() || !m.is_valid(),
            "отказ от сравнения включён"
        );
        // ...и замер, а egui продолжает перерисовывать.
        let still = [rect(Color32::RED, 99.0)];
        let first_skip = (1..=40).find(|_| pass(&mut m, &still));
        let n = first_skip.expect("пропуск возобновился");
        assert!(
            n <= BACKOFF_PROBE_EVERY + 1,
            "возобновление за {n} кадров, предел {}",
            BACKOFF_PROBE_EVERY + 1
        );
        // Дальше идут сплошные пропуски.
        assert!((0..20).all(|_| pass(&mut m, &still)));
    }

    #[test]
    fn failed_probe_keeps_the_backoff_and_bounds_the_cost() {
        let mut m = PaintMemo::default();
        for i in 0..BACKOFF_AFTER {
            pass(&mut m, &[rect(Color32::RED, i as f32)]);
        }
        // UI меняется и дальше: зонд не совпадает, пропусков нет, а снимки
        // делаются лишь раз в BACKOFF_PROBE_EVERY кадров.
        let mut captures = 0;
        for i in 0..64 {
            let had = m.is_valid();
            assert!(!pass(&mut m, &[rect(Color32::BLUE, 100.0 + i as f32)]));
            captures += u32::from(m.is_valid() && !had);
        }
        assert!(
            captures <= 64 / BACKOFF_PROBE_EVERY + 1,
            "снимков {captures}"
        );
    }

    #[test]
    fn buffer_is_reused_between_painted_frames() {
        let mut m = PaintMemo::default();
        let s: Vec<_> = (0..50).map(|i| rect(Color32::RED, i as f32)).collect();
        m.begin_draw(&s, key());
        let cap = m.shapes.capacity();
        let ptr = m.shapes.as_ptr();
        m.begin_draw(&s, key());
        assert_eq!(m.shapes.capacity(), cap);
        assert_eq!(m.shapes.as_ptr(), ptr, "тот же буфер");
    }

    #[test]
    fn first_frame_paints() {
        let m = PaintMemo::default();
        assert!(!m.unchanged(&[rect(Color32::RED, 0.0)], key(), false));
    }

    #[test]
    fn identical_shapes_skip() {
        let s = vec![rect(Color32::RED, 0.0), rect(Color32::BLUE, 100.0)];
        let m = shown(&s);
        assert!(m.unchanged(&s.clone(), key(), false));
    }

    #[test]
    fn empty_frame_equals_empty_frame() {
        let m = shown(&[]);
        assert!(m.unchanged(&[], key(), false));
    }

    #[test]
    fn differing_color_paints() {
        let m = shown(&[rect(Color32::RED, 0.0)]);
        assert!(!m.unchanged(&[rect(Color32::GREEN, 0.0)], key(), false));
    }

    #[test]
    fn differing_position_paints() {
        let m = shown(&[rect(Color32::RED, 0.0)]);
        assert!(!m.unchanged(&[rect(Color32::RED, 1.0)], key(), false));
    }

    #[test]
    fn extra_or_missing_shape_paints() {
        let one = vec![rect(Color32::RED, 0.0)];
        let two = vec![rect(Color32::RED, 0.0), rect(Color32::RED, 60.0)];
        assert!(!shown(&one).unchanged(&two, key(), false));
        assert!(!shown(&two).unchanged(&one, key(), false));
    }

    #[test]
    fn differing_clip_rect_paints() {
        let a = rect(Color32::RED, 0.0);
        let mut b = a.clone();
        b.clip_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0));
        assert!(!shown(&[a]).unchanged(&[b], key(), false));
    }

    #[test]
    fn differing_transform_after_tessellation_paints() {
        let a = rect(Color32::RED, 0.0);
        let mut b = a.clone();
        b.transform_after_tessellation = TSTransform::from_scaling(0.9);
        assert!(!shown(&[a]).unchanged(&[b], key(), false));
    }

    #[test]
    fn differing_shape_order_paints() {
        let a = rect(Color32::RED, 0.0);
        let b = rect(Color32::BLUE, 0.0);
        let m = shown(&[a.clone(), b.clone()]);
        assert!(!m.unchanged(&[b, a], key(), false));
    }

    #[test]
    fn nested_vec_compares_deeply() {
        let mk = |c| ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::Vec(vec![rect(c, 0.0).shape, Shape::Noop]),
        };
        let m = shown(&[mk(Color32::RED)]);
        assert!(m.unchanged(&[mk(Color32::RED)], key(), false));
        assert!(!m.unchanged(&[mk(Color32::BLUE)], key(), false));
    }

    #[test]
    fn nan_geometry_paints() {
        let s = vec![ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::circle_filled(pos2(0.0, 0.0), f32::NAN, Color32::RED),
        }];
        let m = shown(&s);
        assert!(!m.unchanged(&s.clone(), key(), false), "NaN != NaN: рисуем");
    }

    #[test]
    fn mesh_by_pointer_or_by_value() {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(
            Rect::from_min_size(pos2(0.0, 0.0), vec2(5.0, 5.0)),
            Color32::RED,
        );
        let arc = Arc::new(mesh.clone());
        let mk = |m: Arc<Mesh>| ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::Mesh(m),
        };
        let m = shown(&[mk(arc.clone())]);
        assert!(m.unchanged(&[mk(arc)], key(), false), "тот же Arc");
        assert!(
            m.unchanged(&[mk(Arc::new(mesh.clone()))], key(), false),
            "равный меш"
        );
        let mut other = mesh;
        other.add_colored_rect(
            Rect::from_min_size(pos2(9.0, 9.0), vec2(5.0, 5.0)),
            Color32::RED,
        );
        assert!(!m.unchanged(&[mk(Arc::new(other))], key(), false));
    }

    #[test]
    fn differing_pixels_per_point_paints() {
        let s = vec![rect(Color32::RED, 0.0)];
        let m = shown(&s);
        let k = FrameKey {
            pixels_per_point: 1.5,
            ..key()
        };
        assert!(!m.unchanged(&s, k, false));
    }

    #[test]
    fn differing_size_paints() {
        let s = vec![rect(Color32::RED, 0.0)];
        let m = shown(&s);
        let k = FrameKey {
            size: [801, 600],
            ..key()
        };
        assert!(!m.unchanged(&s, k, false));
    }

    #[test]
    fn differing_clear_color_paints() {
        let s = vec![rect(Color32::RED, 0.0)];
        let m = shown(&s);
        let k = FrameKey {
            clear: Color32::WHITE,
            ..key()
        };
        assert!(!m.unchanged(&s, k, false));
    }

    #[test]
    fn texture_delta_paints() {
        let s = vec![rect(Color32::RED, 0.0)];
        let m = shown(&s);
        assert!(!m.unchanged(&s, key(), true));
    }

    #[test]
    fn callback_never_skips_and_is_never_remembered() {
        let cb = ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::Callback(PaintCallback {
                rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0)),
                callback: Arc::new(()),
            }),
        };
        let nested = ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::Vec(vec![cb.shape.clone()]),
        };
        // Снимок кадра с обратным вызовом не создаётся (прямой и вложенный).
        for s in [&cb, &nested] {
            let mut m = PaintMemo::default();
            m.begin_draw(std::slice::from_ref(s), key());
            m.presented(true);
            assert!(!m.is_valid());
        }
        // Даже если в памяти лежит обычный кадр, кадр с обратным вызовом рисуется.
        let m = shown(&[rect(Color32::RED, 0.0)]);
        assert!(!m.unchanged(std::slice::from_ref(&cb), key(), false));
        assert!(!m.unchanged(&[nested], key(), false));
        // И память после такого кадра пуста.
        let mut m = shown(&[rect(Color32::RED, 0.0)]);
        m.begin_draw(&[cb], key());
        m.presented(true);
        assert!(!m.is_valid());
    }

    #[test]
    fn invalidate_forces_paint() {
        // Показ окна, ресайз, пересоздание поверхности/устройства, `Occluded`,
        // неудачный захват или показ — всё это `invalidate`.
        let s = vec![rect(Color32::RED, 0.0)];
        let mut m = shown(&s);
        assert!(m.unchanged(&s, key(), false));
        m.invalidate();
        assert!(!m.is_valid());
        assert!(!m.unchanged(&s, key(), false));
    }

    #[test]
    fn not_presented_leaves_memory_empty() {
        let mut m = PaintMemo::default();
        m.begin_draw(&[rect(Color32::RED, 0.0)], key());
        m.presented(false);
        assert!(!m.unchanged(&[rect(Color32::RED, 0.0)], key(), false));
    }

    #[test]
    fn real_text_shapes_compare_by_content() {
        let ctx = egui::Context::default();
        let a = ui_shapes(&ctx, "привет");
        let m = shown(&a);
        assert!(!a.is_empty());
        assert!(m.unchanged(&ui_shapes(&ctx, "привет"), key(), false));
        assert!(!m.unchanged(&ui_shapes(&ctx, "пока"), key(), false));
    }

    #[test]
    fn text_with_other_color_paints() {
        let mk = |c: Color32| {
            let ctx = egui::Context::default();
            for _ in 0..3 {
                let mut o = ctx.run_ui(egui::RawInput::default(), |_| {});
                o.textures_delta.clear();
            }
            let galley = ctx.fonts_mut(|f| {
                f.layout_no_wrap("x".into(), egui::FontId::default(), Color32::WHITE)
            });
            ClippedShape {
                transform_after_tessellation: TSTransform::IDENTITY,
                clip_rect: Rect::EVERYTHING,
                shape: Shape::Text(TextShape::new(pos2(0.0, 0.0), galley, c)),
            }
        };
        let a = mk(Color32::RED);
        let mut b = a.clone();
        if let Shape::Text(t) = &mut b.shape {
            t.opacity_factor = 0.5;
        }
        let m = shown(std::slice::from_ref(&a));
        assert!(m.unchanged(&[a], key(), false));
        assert!(!m.unchanged(&[b], key(), false));
        let _ = Stroke::NONE;
    }
}
