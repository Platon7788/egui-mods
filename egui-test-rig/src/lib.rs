//! # egui-test-rig
//!
//! Headless-стенд для тестов виджетов workspace: один
//! [`egui::Context`], управляемые часы, кадры с синтетическим вводом и
//! разбор вывода кадра. Только для `[dev-dependencies]`.
//!
//! ```
//! use egui_test_rig::{Rig, ev};
//! use egui::Modifiers;
//!
//! let rig = Rig::new([400.0, 300.0]);
//! // egui считает hover по прямоугольникам прошлого кадра: сначала кадр
//! // раскладки, потом кадр с кликом.
//! let mut rect = egui::Rect::NOTHING;
//! rig.frame(vec![], |ui| rect = ui.button("Ок").rect);
//! let mut clicked = false;
//! let out = rig.frame(ev::click(rect.center(), Modifiers::NONE), |ui| {
//!     clicked = ui.button("Ок").clicked();
//! });
//! assert!(clicked);
//! assert!(out.has_text("Ок"));
//! ```
//!
//! # Гарантии
//!
//! - **Дельты текстур сброшены до возврата.** `TexturesDelta` в
//!   `FullOutput` паникует в `Drop`, если его не применили; упавший
//!   `assert!` в тесте ронял бы вместо понятного сообщения весь бинарь
//!   паникой внутри паники. [`run_frame`] очищает дельты сразу, а
//!   [`FrameOutput`] их не содержит вовсе.
//! - **Часы детерминированы.** Время кадра — не системное: каждый
//!   [`Rig::frame`] прибавляет шаг [`Rig::dt`] (по умолчанию 1/60 с).
//!   Длинный шаг (1 с) дотягивает задержки egui (tooltip, fade-in `Area`)
//!   за кадр; короткий (≤ 0.3 с) нужен, чтобы два клика распознались как
//!   двойной. Шаг меняется и на лету — [`Rig::set_dt`], [`Rig::frame_dt`].
//! - **Прогноз кадра независим от часов.** [`Rig::set_predicted_dt`]
//!   меняет `RawInput::predicted_dt`, не меняя шаг или время стенда.
//!
//! # Как egui видит ввод
//!
//! - hover и клики считаются по прямоугольникам **прошлого** кадра:
//!   виджет, впервые нарисованный в этом кадре, ещё не кликабелен;
//! - `PointerMoved` + нажатие + отпускание в одном кадре — полноценный
//!   клик; нажатие и движение в разных кадрах — перетаскивание;
//! - `InputState::modifiers` обновляется только событием
//!   `ModifiersChanged` — модификаторы внутри `Event::Key` /
//!   `Event::PointerButton` его не меняют. Бэкенд шлёт `ModifiersChanged`
//!   вместе с клавишами; [`ModifierSync`] повторяет это.

#![deny(unsafe_code)]

pub mod ev;
mod output;

use std::cell::Cell;

use egui::{Context, Event, Modifiers, Pos2, RawInput, Rect, Ui, Vec2};

pub use output::{FrameOutput, TextHit};

/// Шаг часов по умолчанию — один кадр при 60 Гц.
pub const DEFAULT_DT: f64 = 1.0 / 60.0;

/// Как стенд синхронизирует `InputState::modifiers` с событиями кадра.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ModifierSync {
    /// События уходят как есть.
    #[default]
    Off,
    /// Перед событиями кадра — `ModifiersChanged` с модификаторами первого
    /// `Event::Key` (нет клавиш — `Modifiers::NONE`), как у настоящего
    /// бэкенда.
    FromKeys,
    /// То же, но источник — первое `Event::Key` **или**
    /// `Event::PointerButton` (Ctrl/Shift+клик).
    FromKeysAndPointer,
}

impl ModifierSync {
    /// Модификаторы, которые надо выставить перед `events`; `None` —
    /// синхронизация выключена.
    fn modifiers_for(self, events: &[Event]) -> Option<Modifiers> {
        let pointer = match self {
            Self::Off => return None,
            Self::FromKeys => false,
            Self::FromKeysAndPointer => true,
        };
        let found = events.iter().find_map(|e| match e {
            Event::Key { modifiers, .. } => Some(*modifiers),
            Event::PointerButton { modifiers, .. } if pointer => Some(*modifiers),
            _ => None,
        });
        Some(found.unwrap_or_default())
    }
}

/// Стенд: контекст egui + экран + часы + политика модификаторов.
///
/// Методы берут `&self` (часы — в `Cell`), поэтому стенд можно держать
/// неизменяемым и вызывать из замыканий теста.
pub struct Rig {
    ctx: Context,
    size: Cell<Vec2>,
    focused: Cell<bool>,
    time: Cell<f64>,
    dt: Cell<f64>,
    predicted_dt: Cell<f32>,
    timed: bool,
    sync: ModifierSync,
}

impl Rig {
    /// Новый контекст с экраном `size` (логические точки, начало в `0,0`).
    ///
    /// По умолчанию: часы идут с шагом [`DEFAULT_DT`] от нуля (первый кадр —
    /// `t = dt`), без прогревочного кадра, [`ModifierSync::Off`].
    #[must_use]
    pub fn new(size: impl Into<Vec2>) -> Self {
        Self::with_context(Context::default(), size)
    }

    /// Стенд над готовым контекстом (например, общим с другим стендом).
    #[must_use]
    pub fn with_context(ctx: Context, size: impl Into<Vec2>) -> Self {
        Self {
            ctx,
            size: Cell::new(size.into()),
            focused: Cell::new(true),
            time: Cell::new(0.0),
            dt: Cell::new(DEFAULT_DT),
            predicted_dt: Cell::new(RawInput::default().predicted_dt),
            timed: true,
            sync: ModifierSync::Off,
        }
    }

    /// Шаг часов на кадр, секунды.
    #[must_use]
    pub fn dt(self, secs: f64) -> Self {
        self.dt.set(secs);
        self
    }

    /// Кадры без времени (`RawInput::time = None`): egui сам продвигает
    /// часы на `predicted_dt`. Так вели себя стенды, которым время не
    /// важно; [`Rig::time`] при этом остаётся нулём.
    #[must_use]
    pub fn untimed(mut self) -> Self {
        self.timed = false;
        self
    }

    /// Политика синхронизации модификаторов (см. [`ModifierSync`]).
    #[must_use]
    pub fn sync_modifiers(mut self, sync: ModifierSync) -> Self {
        self.sync = sync;
        self
    }

    /// Прогнать один пустой кадр без времени — контекст узнаёт размер
    /// экрана и стиль до первого «настоящего» кадра. Часы не двигаются.
    #[must_use]
    pub fn warmed_up(self) -> Self {
        let input = RawInput {
            screen_rect: Some(self.screen_rect()),
            predicted_dt: self.predicted_dt.get(),
            focused: self.focused.get(),
            ..Default::default()
        };
        let _ = run_frame(&self.ctx, input, |_| {});
        self
    }

    /// Мгновенные стоковые анимации egui: `Style::animation_time = 0` во всех
    /// темах контекста (см. [`Rig::set_instant_animations`]).
    #[must_use]
    pub fn instant_animations(self) -> Self {
        self.set_instant_animations();
        self
    }

    /// Обнулить `Style::animation_time` во всех темах контекста.
    ///
    /// Для стендов, которые проверяют «панель затихла» при **стоящих** часах
    /// (ожидание рабочего потока) или за пару кадров. С egui 0.38 наведение на
    /// `ScrollArea` и линии изменения размера зажигает подсветку по часам ввода
    /// (`Ui::delayed_highlight`, нарастание за `animation_time`): при стоящих
    /// часах она не кончается никогда, а за пару кадров — не успевает. При
    /// нулевом `animation_time` подсветка появляется сразу и перерисовок не
    /// просит. Сами виджеты, анимирующие по своему времени, это не затрагивает;
    /// что стоковая подсветка в реальном окне затихает, проверяйте отдельным
    /// тестом со стилем по умолчанию.
    pub fn set_instant_animations(&self) {
        self.ctx.all_styles_mut(|s| s.animation_time = 0.0);
    }

    /// Включить AccessKit: с этого кадра [`FrameOutput::accesskit_update`]
    /// заполнен.
    #[must_use]
    pub fn with_accesskit(self) -> Self {
        self.ctx.enable_accesskit();
        self
    }

    /// Стенд над тем же контекстом, с копией часов и опций, но другим
    /// экраном. Часы дальше идут независимо.
    #[must_use]
    pub fn resized(&self, size: impl Into<Vec2>) -> Self {
        Self {
            ctx: self.ctx.clone(),
            size: Cell::new(size.into()),
            focused: Cell::new(self.focused.get()),
            time: Cell::new(self.time.get()),
            dt: Cell::new(self.dt.get()),
            predicted_dt: Cell::new(self.predicted_dt.get()),
            timed: self.timed,
            sync: self.sync,
        }
    }

    /// Контекст egui (память, фокус, слои, `Popup::is_any_open`, …).
    #[must_use]
    pub fn ctx(&self) -> &Context {
        &self.ctx
    }

    /// Размер экрана.
    #[must_use]
    pub fn size(&self) -> Vec2 {
        self.size.get()
    }

    /// Сменить размер экрана со следующего кадра.
    pub fn set_size(&self, size: impl Into<Vec2>) {
        self.size.set(size.into());
    }

    /// Фокус native поверхности, устойчивый между кадрами без синтетических events.
    pub fn set_focused(&self, focused: bool) {
        self.focused.set(focused);
    }

    /// Прямоугольник экрана `0,0 .. size`.
    #[must_use]
    pub fn screen_rect(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.size.get())
    }

    /// Время последнего кадра, секунды (`0` до первого кадра).
    #[must_use]
    pub fn time(&self) -> f64 {
        self.time.get()
    }

    /// Текущий шаг часов, секунды.
    #[must_use]
    pub fn dt_secs(&self) -> f64 {
        self.dt.get()
    }

    /// Сменить шаг часов для следующих кадров.
    pub fn set_dt(&self, secs: f64) {
        self.dt.set(secs);
    }

    /// Прогноз длительности кадра, передаваемый в RawInput, секунды.
    /// Независим от шага часов; по умолчанию как у RawInput (1/60 с).
    #[must_use]
    pub fn predicted_dt(&self) -> f32 {
        self.predicted_dt.get()
    }

    /// Сменить RawInput::predicted_dt для следующих кадров, не меняя часы.
    /// Значение намеренно не нормализуется: NaN, бесконечность и отрицательные
    /// числа допустимы для проверки поведения при некорректном сыром вводе.
    pub fn set_predicted_dt(&self, secs: f32) {
        self.predicted_dt.set(secs);
    }

    /// Кадр: часы + шаг, модификаторы по [`ModifierSync`], `events`,
    /// `ui_fn` над корневым `Ui`.
    pub fn frame(&self, events: Vec<Event>, ui_fn: impl FnMut(&mut Ui)) -> FrameOutput {
        self.frame_dt(self.dt.get(), events, ui_fn)
    }

    /// Кадр с разовым шагом часов `dt` (шаг по умолчанию не меняется).
    pub fn frame_dt(&self, dt: f64, events: Vec<Event>, ui_fn: impl FnMut(&mut Ui)) -> FrameOutput {
        let time = if self.timed {
            self.time.set(self.time.get() + dt);
            Some(self.time.get())
        } else {
            None
        };
        self.run(self.input_at(time, events), ui_fn)
    }

    /// Кадр без времени (`RawInput::time = None`), часы стенда стоят.
    pub fn frame_untimed(&self, events: Vec<Event>, ui_fn: impl FnMut(&mut Ui)) -> FrameOutput {
        self.run(self.input_at(None, events), ui_fn)
    }

    /// `n` пустых кадров подряд; вывод последнего. `n = 0` — один кадр.
    pub fn settle(&self, n: usize, mut ui_fn: impl FnMut(&mut Ui)) -> FrameOutput {
        for _ in 1..n {
            let _ = self.frame(Vec::new(), &mut ui_fn);
        }
        self.frame(Vec::new(), ui_fn)
    }

    /// Перетаскивание основной кнопкой: кадр [`ev::press`] в `from`,
    /// `steps` кадров движения (`ModifiersChanged(m)` + `PointerMoved`
    /// равными шагами до `to`), кадр [`ev::release`] в `to`. Вывод кадра
    /// отпускания.
    pub fn drag(
        &self,
        from: Pos2,
        to: Pos2,
        steps: usize,
        m: Modifiers,
        mut ui_fn: impl FnMut(&mut Ui),
    ) -> FrameOutput {
        let _ = self.frame(ev::press(from, m), &mut ui_fn);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = from + (to - from) * t;
            let _ = self.frame(
                vec![Event::ModifiersChanged(m), Event::PointerMoved(p)],
                &mut ui_fn,
            );
        }
        self.frame(ev::release(to, m), ui_fn)
    }

    /// Бросок основной кнопкой: кадр [`ev::press`] в `from`, `steps` кадров
    /// движения с постоянной скоростью `velocity` (точек в секунду, по
    /// шагу часов [`Rig::dt`]) и кадр отпускания **в движении** — ещё один
    /// шаг `PointerMoved` и отпускание в том же кадре, так что
    /// `PointerState::velocity` при отпускании равна `velocity` (у
    /// [`Rig::drag`] последний кадр стоит на месте и скорость ниже).
    /// Модификаторы `m` — в каждом кадре. Вывод кадра отпускания.
    pub fn fling(
        &self,
        from: Pos2,
        velocity: Vec2,
        steps: usize,
        m: Modifiers,
        mut ui_fn: impl FnMut(&mut Ui),
    ) -> FrameOutput {
        let _ = self.frame(
            vec![
                Event::ModifiersChanged(m),
                Event::PointerMoved(from),
                ev::pointer_button(from, egui::PointerButton::Primary, true, m),
            ],
            &mut ui_fn,
        );
        let step = velocity * self.dt.get() as f32;
        let mut p = from;
        for _ in 0..steps {
            p += step;
            let _ = self.frame(
                vec![Event::ModifiersChanged(m), Event::PointerMoved(p)],
                &mut ui_fn,
            );
        }
        p += step;
        self.frame(
            vec![
                Event::ModifiersChanged(m),
                Event::PointerMoved(p),
                ev::pointer_button(p, egui::PointerButton::Primary, false, m),
            ],
            ui_fn,
        )
    }

    /// `RawInput` кадра: экран стенда, время `time`, модификаторы по
    /// [`ModifierSync`] и `events`. Часы не трогает.
    #[must_use]
    pub fn input_at(&self, time: Option<f64>, events: Vec<Event>) -> RawInput {
        let events = match self.sync.modifiers_for(&events) {
            Some(m) => {
                let mut all = Vec::with_capacity(events.len() + 1);
                all.push(Event::ModifiersChanged(m));
                all.extend(events);
                all
            }
            None => events,
        };
        RawInput {
            screen_rect: Some(self.screen_rect()),
            time,
            predicted_dt: self.predicted_dt.get(),
            focused: self.focused.get(),
            events,
            ..Default::default()
        }
    }

    /// Кадр с готовым `RawInput` как есть (без часов и синхронизации
    /// модификаторов стенда).
    pub fn run(&self, input: RawInput, ui_fn: impl FnMut(&mut Ui)) -> FrameOutput {
        run_frame(&self.ctx, input, ui_fn)
    }
}

/// Один кадр `ctx.run_ui(input, ui_fn)`; дельты текстур сброшены до
/// возврата — [`FrameOutput`] можно ронять и `assert!`-ить как угодно.
pub fn run_frame(ctx: &Context, input: RawInput, ui_fn: impl FnMut(&mut Ui)) -> FrameOutput {
    let mut full = ctx.run_ui(input, ui_fn);
    full.textures_delta.clear();
    FrameOutput::from_full(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicted_frame_duration_changes_independently_of_clock() {
        let rig = Rig::new([100.0, 100.0]).dt(0.25);
        assert_eq!(rig.predicted_dt(), RawInput::default().predicted_dt);
        for predicted in [1.0 / 60.0, 1.0 / 30.0, 0.5] {
            rig.set_predicted_dt(predicted);
            let before = rig.time();
            let mut observed = 0.0;
            rig.frame(vec![], |ui| observed = ui.input(|input| input.predicted_dt));
            assert_eq!(observed, predicted);
            assert_eq!(rig.time(), before + 0.25);
            assert_eq!(rig.dt_secs(), 0.25);
        }
        let resized = rig.resized([200.0, 100.0]);
        resized.set_predicted_dt(0.125);
        assert_eq!(rig.predicted_dt(), 0.5);
        assert_eq!(resized.input_at(None, vec![]).predicted_dt, 0.125);
    }

    #[test]
    fn hostile_predicted_duration_is_passed_to_raw_input_unchanged() {
        let rig = Rig::new([100.0, 100.0]);
        for predicted in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
            rig.set_predicted_dt(predicted);
            assert_eq!(
                rig.input_at(None, vec![]).predicted_dt.to_bits(),
                predicted.to_bits()
            );
        }
        assert_eq!(rig.time(), 0.0);
        assert_eq!(rig.dt_secs(), DEFAULT_DT);
    }

    #[test]
    fn fling_releases_with_the_requested_velocity() {
        let rig = Rig::new([400.0, 300.0]);
        let seen = std::cell::Cell::new(Vec2::ZERO);
        let stopped = std::cell::Cell::new(false);
        let show = |ui: &mut egui::Ui| {
            let r = ui.allocate_rect(ui.max_rect(), egui::Sense::drag());
            if r.drag_stopped() {
                stopped.set(true);
                seen.set(ui.input(|i| i.pointer.velocity()));
            }
        };
        // Кадр раскладки: hover и нажатие — по прямоугольникам прошлого кадра.
        let _ = rig.frame(vec![], show);
        let _ = rig.fling(
            Pos2::new(50.0, 100.0),
            Vec2::new(600.0, 0.0),
            8,
            Modifiers::NONE,
            show,
        );
        assert!(stopped.get(), "перетаскивание отпущено");
        let v = seen.get();
        assert!(
            (v.x - 600.0).abs() < 600.0 * 0.02,
            "скорость при отпускании: {v:?}"
        );
    }

    #[test]
    fn clock_steps_and_untimed() {
        let rig = Rig::new([100.0, 100.0]).dt(1.0);
        rig.frame(vec![], |_| {});
        rig.frame_dt(0.25, vec![], |_| {});
        assert_eq!(rig.time(), 1.25);
        rig.set_dt(0.5);
        let mut seen = 0.0;
        rig.frame(vec![], |ui| seen = ui.input(|i| i.time));
        assert_eq!(seen, 1.75);
        assert_eq!(rig.time(), 1.75);
        rig.frame_untimed(vec![], |_| {});
        assert_eq!(rig.time(), 1.75, "кадр без времени часы не двигает");

        let u = Rig::new([10.0, 10.0]).untimed();
        u.frame(vec![], |_| {});
        assert_eq!(u.time(), 0.0);
    }

    #[test]
    fn modifier_sync_prepends_modifiers_changed() {
        let key = ev::key_event(egui::Key::A, true, Modifiers::CTRL);
        let click = ev::click(Pos2::ZERO, Modifiers::SHIFT);
        let first = |rig: &Rig, e: Vec<Event>| rig.input_at(None, e).events.first().cloned();

        let off = Rig::new([10.0, 10.0]);
        assert_eq!(first(&off, vec![key.clone()]), Some(key.clone()));

        let keys = Rig::new([10.0, 10.0]).sync_modifiers(ModifierSync::FromKeys);
        assert_eq!(
            first(&keys, vec![key.clone()]),
            Some(Event::ModifiersChanged(Modifiers::CTRL))
        );
        assert_eq!(
            first(&keys, click.clone()),
            Some(Event::ModifiersChanged(Modifiers::NONE)),
            "FromKeys не смотрит на кнопки мыши"
        );
        assert_eq!(
            first(&keys, vec![]),
            Some(Event::ModifiersChanged(Modifiers::NONE))
        );

        let both = Rig::new([10.0, 10.0]).sync_modifiers(ModifierSync::FromKeysAndPointer);
        assert_eq!(
            first(&both, click),
            Some(Event::ModifiersChanged(Modifiers::SHIFT))
        );
    }

    #[test]
    fn button_click_and_ctx_modifiers() {
        let rig = Rig::new([200.0, 100.0])
            .warmed_up()
            .sync_modifiers(ModifierSync::FromKeysAndPointer);
        let mut clicked = false;
        let mut shift = false;
        let mut rect = Rect::NOTHING;
        rig.frame(vec![], |ui| rect = ui.button("Ок").rect);
        rig.frame(ev::click(rect.center(), Modifiers::SHIFT), |ui| {
            clicked |= ui.button("Ок").clicked();
            shift = ui.input(|i| i.modifiers.shift);
        });
        assert!(clicked);
        assert!(shift, "ModifiersChanged из PointerButton");
    }

    #[test]
    fn output_queries_and_failing_assert_does_not_abort() {
        let rig = Rig::new([200.0, 100.0]).with_accesskit();
        let out = rig.frame(vec![], |ui| {
            ui.label("привет");
            ui.painter().rect_filled(
                Rect::from_min_size(Pos2::ZERO, Vec2::splat(5.0)),
                0.0,
                egui::Color32::RED,
            );
            ui.ctx().copy_text("буфер".into());
        });
        assert!(out.has_text("привет"));
        assert_eq!(
            out.find_text("привет").map(|t| t.text),
            Some("привет".to_owned())
        );
        assert_eq!(out.rects_with_fill(egui::Color32::RED).len(), 1);
        assert_eq!(out.copied_text().as_deref(), Some("буфер"));
        assert!(out.accesskit_update().is_some());
        assert!(!out.clip_rects().is_empty());
        // Упавший assert после кадра — обычная паника теста, а не abort
        // из `TexturesDelta::drop`.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let out = rig.frame(vec![], |ui| {
                ui.label("x");
            });
            assert!(out.texts().is_empty(), "намеренно");
        }));
        assert!(r.is_err());
    }

    #[test]
    fn drag_and_settle() {
        let rig = Rig::new([300.0, 200.0]).warmed_up();
        let delta = Cell::new(Vec2::ZERO);
        let rect = Cell::new(Rect::NOTHING);
        let show = |ui: &mut Ui| {
            let r = ui.allocate_response(Vec2::splat(50.0), egui::Sense::drag());
            rect.set(r.rect);
            delta.set(delta.get() + r.drag_delta());
        };
        rig.settle(2, show);
        let from = rect.get().center();
        rig.drag(from, from + Vec2::new(30.0, 0.0), 6, Modifiers::NONE, show);
        let d = delta.get();
        assert!((d.x - 30.0).abs() < 1e-3, "{d:?}");
    }

    #[test]
    fn resized_shares_context_and_clock_copy() {
        let rig = Rig::new([100.0, 100.0]).dt(1.0);
        rig.frame(vec![], |_| {});
        let big = rig.resized([500.0, 400.0]);
        assert!(big.ctx().clone() == rig.ctx().clone(), "тот же контекст");
        assert_eq!(big.time(), 1.0);
        assert_eq!(big.size(), Vec2::new(500.0, 400.0));
        big.frame(vec![], |_| {});
        assert_eq!(rig.time(), 1.0, "часы независимы");
    }

    #[test]
    fn native_focus_persists_without_events_and_is_copied_on_resize() {
        let rig = Rig::new([100.0, 100.0]);
        rig.set_focused(false);
        for _ in 0..2 {
            rig.frame(vec![], |ui| assert!(!ui.input(|i| i.focused)));
        }
        let resized = rig.resized([200.0, 200.0]);
        resized.frame(vec![], |ui| assert!(!ui.input(|i| i.focused)));
        resized.set_focused(true);
        resized.frame(vec![], |ui| assert!(ui.input(|i| i.focused)));
        rig.frame(vec![], |ui| assert!(!ui.input(|i| i.focused)));
    }
}
