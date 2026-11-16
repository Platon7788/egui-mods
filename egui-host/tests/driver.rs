#![cfg(feature = "testing")]
use egui_host::{
    CloseDecision, Drives, Frame, GpuInfo, HostApp, Presence, Published, VolumeChange, VolumeKind,
    Waker, WindowCtl, testing::Harness,
};
use std::time::Duration;

const S: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Probe {
    anim: Option<Duration>,
    msgs: Vec<u32>,
    bg: u32,
    value: Option<Published<u32>>,
    shown: u32,
    panic: bool,
    ui_calls: u32,
    rearm: Option<Waker>,
    ctx: Option<egui::Context>,
    /// Звать `ctx.request_repaint()` из `on_message` (поток цикла, вне прохода).
    repaint_in_message: bool,
    /// Звать `ctx.request_repaint()` из `ui` (поток цикла).
    repaint_in_ui: bool,
    /// Слать `RequestPaintWhileHidden` из каждого `ui` (как советует eframe).
    paint_hidden_in_ui: bool,
    /// Журнал `on_presence`: (новое присутствие, присутствие по `ctl`, число
    /// `ui` и `background` к этому моменту).
    presences: Vec<(Presence, Presence, u32, u32)>,
    panic_in_presence: bool,
    /// Журнал `on_volume`: (изменение, присутствие по `ctl`, число `ui`,
    /// `background` и сообщений к этому моменту).
    volumes: Vec<(VolumeChange, Presence, u32, u32, usize)>,
    panic_in_volume: bool,
}

impl HostApp for Probe {
    type Msg = u32;
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.ui_calls += 1;
        if std::mem::take(&mut self.panic) {
            panic!("boom");
        }
        if let Some(p) = &self.value {
            self.shown = p.read(frame, |v| *v);
        }
        if self.repaint_in_ui {
            ui.ctx().request_repaint();
        }
        if self.paint_hidden_in_ui {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
        ui.label("probe");
    }
    fn on_message(&mut self, msg: u32, _w: &mut WindowCtl) {
        self.msgs.push(msg);
        if self.repaint_in_message {
            if let Some(c) = &self.ctx {
                c.request_repaint();
            }
        }
    }
    fn background(&mut self, _c: &egui::Context, _w: &mut WindowCtl) {
        self.bg += 1;
        if let Some(w) = &self.rearm {
            w.wake_after(Duration::from_millis(250));
        }
    }
    fn animation(&self) -> Option<Duration> {
        self.anim
    }
    fn on_volume(&mut self, change: VolumeChange, ctl: &mut WindowCtl) {
        self.volumes.push((
            change,
            ctl.presence(),
            self.ui_calls,
            self.bg,
            self.msgs.len(),
        ));
        if self.panic_in_volume {
            panic!("volume-boom");
        }
    }
    fn on_presence(&mut self, presence: Presence, ctl: &mut WindowCtl) {
        self.presences
            .push((presence, ctl.presence(), self.ui_calls, self.bg));
        if self.panic_in_presence {
            panic!("presence-boom");
        }
    }
}

fn idle() -> Harness<Probe> {
    let mut h = Harness::new(|_, _, _| Probe::default());
    h.advance(S); // прогрев: egui сам рисует несколько первых кадров
    h
}

#[test] // K1
fn idle_focused_and_background_paint_nothing() {
    let mut h = idle();
    assert!(h.frames() > 0, "прогрев нарисовал кадры");
    let f = h.frames();
    h.advance(10 * S);
    assert_eq!(h.frames(), f);
    h.set_focused(false);
    let f = h.frames();
    h.advance(10 * S);
    assert!(h.frames() <= f + 1, "смена фокуса — не больше одного кадра");
    assert_eq!(h.stats().timer_wakes, 0);
}

#[test] // K2
fn minimized_paints_nothing_but_handles_messages() {
    let mut h = idle();
    h.minimize(true);
    let f = h.frames();
    h.sender().send(7).unwrap();
    h.waker().wake();
    h.advance(5 * S);
    assert_eq!(h.frames(), f);
    assert_eq!(h.app().msgs, vec![7]);
    assert_eq!(h.app().bg, 1, "background() один раз на пачку пробуждений");
}

#[test] // K3
fn restore_paints_exactly_once() {
    let mut h = idle();
    h.minimize_like_windows();
    h.waker().wake();
    h.advance(S);
    let f = h.frames();
    h.restore_same_size();
    h.advance(S);
    assert_eq!(h.frames(), f + 1);
}

#[test] // K5
fn background_animation_is_capped() {
    let mut h = Harness::new(|_, _, _| Probe {
        anim: Some(Duration::ZERO),
        ..Default::default()
    });
    h.set_focused(false);
    let f = h.frames();
    h.advance(S);
    let n = h.frames() - f;
    assert!((25..=31).contains(&n), "≈30 к/с в фоне, получили {n}");
}

#[test] // K6
fn publisher_at_1khz_costs_at_most_one_frame_per_interval() {
    let mut h = Harness::new(|_, w, _| Probe {
        value: Some(Published::new(0, w)),
        ..Default::default()
    });
    h.advance(S);
    let p = h.app().value.clone().unwrap();
    let f = h.frames();
    for i in 1..=1000u32 {
        p.set(i);
        h.advance(Duration::from_millis(1));
    }
    h.advance(S);
    let n = h.frames() - f;
    // Окно ~2 с (1000 × 1 мс + 1 с); пол Focused — ¾ интервала обновления.
    let floor = h.floor();
    let max = (Duration::from_secs(2).as_nanos() / floor.as_nanos()) as u64 + 2;
    assert!(n <= max, "≤ 1 кадр на пол {floor:?}: {n} > {max}");
    assert_eq!(h.app().shown, 1000, "последнее значение на экране");
    assert!(h.stats().posted <= n + 2);
}

#[test] // Review Focus 3
fn hidden_wake_after_runs_background_on_time() {
    let mut h = idle();
    h.minimize(true);
    h.waker().wake_after(Duration::from_millis(250));
    h.advance(Duration::from_millis(249));
    assert_eq!(h.app().bg, 0);
    h.advance(Duration::from_millis(2));
    assert_eq!(h.app().bg, 1);
}

#[test] // Review Focus 4
fn messages_before_create_are_delivered() {
    let h = Harness::<Probe>::early(|_, tx| {
        tx.send(1).unwrap();
        tx.send(2).unwrap();
    })
    .create(|_, _, _| Probe::default());
    assert_eq!(h.app().msgs, vec![1, 2]);
}

#[test] // K8 / Review Focus 5
fn panic_in_ui_stops_painting() {
    let mut h = Harness::new(|_, _, _| Probe {
        panic: true,
        ..Default::default()
    });
    h.advance(S);
    assert!(h.poisoned().unwrap().contains("boom"));
    let f = h.frames();
    let calls = h.app().ui_calls;
    assert_eq!(calls, 1);
    h.input(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
    h.advance(S);
    assert_eq!(h.frames(), f);
    assert_eq!(h.app().ui_calls, calls, "ui после отравления не зовётся");
}

#[test] // I1
fn wake_posted_by_background_is_not_lost() {
    let mut h = Harness::<Probe>::new(|_, w, _| Probe {
        rearm: Some(w),
        ..Default::default()
    });
    h.advance(S);
    h.minimize(true);
    h.waker().wake_after(Duration::from_millis(250));
    h.advance(S);
    assert_eq!(h.app().bg, 4);
}

#[test] // I2
fn visible_wake_after_survives_hide() {
    let mut h = idle();
    h.waker().wake_after(Duration::from_millis(500));
    h.advance(Duration::from_millis(100));
    h.minimize(true);
    h.advance(S);
    assert_eq!(h.app().bg, 1);
}

#[test]
fn close_returns_app_decision() {
    struct Ask;
    impl HostApp for Ask {
        type Msg = ();
        fn ui(&mut self, _: &mut egui::Ui, _: &mut Frame) {}
        fn on_close_requested(&mut self, _: &mut WindowCtl) -> CloseDecision {
            CloseDecision::Pending
        }
    }
    let mut h = Harness::new(|_, _, _| Ask);
    assert_eq!(h.close(), CloseDecision::Pending);
}

#[test] // Pacer: wake_after в каждом кадре не обходит пол
fn wake_after_every_frame_respects_the_floor() {
    struct Spam(Option<Waker>);
    impl HostApp for Spam {
        type Msg = ();
        fn ui(&mut self, _: &mut egui::Ui, _: &mut Frame) {
            if let Some(w) = &self.0 {
                w.wake_after(Duration::from_millis(1));
            }
        }
    }
    let mut h = Harness::new(|_, w, _| Spam(Some(w)));
    h.advance(S);
    let f = h.frames();
    h.advance(S);
    let n = h.frames() - f;
    let max = (S.as_nanos() / h.floor().as_nanos()) as u64 + 2;
    assert!(n <= max, "{n} > {max}");
    assert!(n > 10, "кадры идут: {n}");
}

#[test]
fn frames_are_attributed_to_causes_and_idle_adds_none() {
    let mut h = idle();
    h.advance(S);
    let base = h.stats().frames_by_cause;
    let sum = |c: egui_host::FrameCauses| {
        c.input
            + c.wake
            + c.egui_repaint
            + c.animation
            + c.os_redraw
            + c.resize
            + c.focus
            + c.show
            + c.retry
            + c.other
    };
    assert_eq!(sum(base), h.stats().frames, "каждый кадр имеет причину");
    // Простой без ввода и пробуждений: ни одного кадра, ни одной причины.
    h.advance(Duration::from_secs(10));
    assert_eq!(h.stats().frames_by_cause, base);
    // Ввод, пробуждение и фокус попадают в свои счётчики.
    h.input(vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))]);
    h.advance(S);
    h.waker().wake();
    h.advance(S);
    h.set_focused(false);
    h.advance(S);
    let c = h.stats().frames_by_cause;
    assert!(c.input > base.input, "ввод: {c:?}");
    assert!(c.wake > base.wake, "пробуждение: {c:?}");
    assert!(c.focus > base.focus, "фокус: {c:?}");
    assert_eq!(sum(c), h.stats().frames);
}

/// Приложение для проверки причин кадров: по сообщению просит продолжение
/// egui через 500 мс и срок `wake_after` через 100 мс.
struct Causes {
    waker: Waker,
    arm: bool,
}

impl HostApp for Causes {
    type Msg = u32;
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        ui.label("causes");
        if std::mem::take(&mut self.arm) {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            self.waker.wake_after(Duration::from_millis(100));
        }
    }
    fn on_message(&mut self, _msg: u32, _w: &mut WindowCtl) {
        self.arm = true;
    }
}

#[test]
fn deadline_frame_counts_as_wake_even_with_an_egui_continuation_pending() {
    let mut h = Harness::new(|_, w, _| Causes {
        waker: w,
        arm: false,
    });
    h.advance(S);
    h.sender().send(1).unwrap();
    h.advance(Duration::from_millis(20));
    let before = h.stats().frames_by_cause;
    h.advance(Duration::from_millis(200));
    let after = h.stats().frames_by_cause;
    assert_eq!(after.wake, before.wake + 1, "кадр срока: {after:?}");
    assert_eq!(after.egui_repaint, before.egui_repaint, "{after:?}");
    assert_eq!(after.other, before.other, "{after:?}");
}

#[test]
fn hidden_period_leaves_no_stale_cause() {
    let mut h = idle();
    let base = h.stats().frames_by_cause;
    h.minimize(true);
    // Ввод скрытому окну кадра не даёт и причины не оставляет.
    h.input(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]);
    h.advance(S);
    assert_eq!(h.stats().frames_by_cause, base);
    h.restore_same_size();
    h.advance(S);
    let c = h.stats().frames_by_cause;
    assert_eq!(
        c.input, base.input,
        "ввод не просочился в кадр показа: {c:?}"
    );
    assert_eq!(c.show, base.show + 1, "{c:?}");
}

fn idle_with_ctx() -> (Harness<Probe>, egui::Context) {
    let mut h = Harness::new(|ctx, _, _| Probe {
        ctx: Some(ctx.clone()),
        ..Probe::default()
    });
    h.advance(S);
    let ctx = h.app().ctx.clone().expect("ctx сохранён в create");
    (h, ctx)
}

#[test] // C1
fn request_repaint_from_a_thread_wakes_the_host_once() {
    let (mut h, ctx) = idle_with_ctx();
    let before = h.stats().clone();
    std::thread::spawn(move || {
        for _ in 0..10_000 {
            ctx.request_repaint();
        }
    })
    .join()
    .unwrap();
    h.advance(S);
    let after = h.stats();
    assert_eq!(
        after.posted,
        before.posted + 1,
        "пачка слита в одно сообщение"
    );
    assert_eq!(after.wakes, before.wakes + 1);
    assert_eq!(
        after.frames_by_cause.wake,
        before.frames_by_cause.wake + 1,
        "один кадр по пробуждению: {:?}",
        after.frames_by_cause
    );
    // Дальше снова тишина.
    let f = after.frames;
    h.advance(10 * S);
    assert_eq!(h.frames(), f);
}

#[test] // C1
fn delayed_request_repaint_from_a_thread_gives_a_frame() {
    let (mut h, ctx) = idle_with_ctx();
    let before = h.stats().clone();
    std::thread::spawn(move || ctx.request_repaint_after(Duration::from_millis(200)))
        .join()
        .unwrap();
    h.advance(S);
    let after = h.stats();
    assert_eq!(after.posted, before.posted + 1);
    assert!(after.frames > before.frames, "кадр по сроку egui");
    let f = after.frames;
    h.advance(10 * S);
    assert_eq!(h.frames(), f);
}

#[test] // C1
fn request_repaint_on_the_loop_thread_posts_nothing() {
    let mut h = Harness::new(|_, _, _| Probe {
        repaint_in_ui: true,
        ..Probe::default()
    });
    h.advance(Duration::from_millis(500));
    assert!(h.frames() > 3, "ui просит перерисовку каждый кадр");
    assert_eq!(h.stats().posted, 0, "запросы из потока цикла не будят");
    assert_eq!(h.stats().wakes, 0);
}

fn kick(ctx: &egui::Context) {
    let c = ctx.clone();
    std::thread::spawn(move || c.request_repaint())
        .join()
        .unwrap();
}

#[test] // C1 round 2
fn hidden_window_does_not_swallow_spaced_worker_repaints() {
    let (mut h, ctx) = idle_with_ctx();
    h.minimize(true);
    h.advance(S);
    let bg0 = h.app().bg;
    for i in 1..=3 {
        kick(&ctx);
        h.advance(S);
        assert_eq!(h.app().bg, bg0 + i, "вызов {i} дал запуск background");
    }
    // Пустые проходы не считаются ни кадрами, ни запусками.
    assert_eq!(h.stats().background_runs, u64::from(bg0 + 3));
    let f = h.frames();
    h.advance(10 * S);
    assert_eq!(h.frames(), f);
    assert_eq!(h.app().bg, bg0 + 3, "тишина после");
}

#[test] // C1 round 3
fn window_hidden_right_after_input_does_not_swallow_the_first_worker_repaint() {
    let (mut h, ctx) = idle_with_ctx();
    // Кадр с вводом оставляет шлюз egui закрытым; сразу после него — скрытие.
    h.input(vec![egui::Event::PointerMoved(egui::pos2(10.0, 10.0))]);
    let f = h.frames();
    h.advance(Duration::from_millis(1)); // ровно кадр с вводом, без «успокаивающих»
    assert_eq!(h.frames(), f + 1);
    h.minimize(true);
    h.advance(S);
    let (bg0, f0) = (h.app().bg, h.frames());
    kick(&ctx);
    h.advance(S);
    assert_eq!(h.app().bg, bg0 + 1, "ровно один запуск background");
    // Нет зацикливания: тишина, `advance` завершается, ничего не растёт.
    let (runs, wakes) = (h.stats().background_runs, h.stats().wakes);
    h.advance(10 * S);
    assert_eq!(h.stats().background_runs, runs);
    assert_eq!(h.stats().wakes, wakes);
    assert_eq!(h.frames(), f0);
    // И следующий запрос тоже доходит.
    kick(&ctx);
    h.advance(S);
    assert_eq!(h.app().bg, bg0 + 2);
}

#[test] // C1 round 2
fn visible_window_gets_a_frame_for_each_spaced_worker_repaint() {
    let (mut h, ctx) = idle_with_ctx();
    for _ in 0..3 {
        let f = h.frames();
        kick(&ctx);
        h.advance(S);
        assert!(h.frames() > f, "кадр на вызов потока");
    }
}

#[test] // C1 round 2, minor 1
fn request_repaint_in_on_message_gives_a_frame() {
    let mut h = Harness::new(|ctx, _, _| Probe {
        ctx: Some(ctx.clone()),
        repaint_in_message: true,
        ..Probe::default()
    });
    h.advance(S);
    let f = h.frames();
    // Сообщение само будит цикл; кадр даёт и запрос из `on_message`.
    h.sender().send(1).unwrap();
    h.advance(S);
    assert!(h.frames() > f);
    let f = h.frames();
    h.advance(10 * S);
    assert_eq!(h.frames(), f);
}

#[test] // C1 round 2, minor 1
fn loop_thread_request_after_a_message_does_not_block_later_worker_calls() {
    let mut h = Harness::new(|ctx, _, _| Probe {
        ctx: Some(ctx.clone()),
        repaint_in_message: true,
        ..Probe::default()
    });
    h.advance(S);
    h.sender().send(1).unwrap();
    h.advance(S);
    let ctx = h.app().ctx.clone().unwrap();
    let f = h.frames();
    kick(&ctx);
    h.advance(S);
    assert!(h.frames() > f, "вызов потока после запроса из on_message");
}

/// По сообщению просит продолжение egui через 500 мс (без `wake_after`).
struct EguiLater {
    arm: bool,
}

impl HostApp for EguiLater {
    type Msg = u32;
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        ui.label("egui later");
        if std::mem::take(&mut self.arm) {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
    fn on_message(&mut self, _msg: u32, _w: &mut WindowCtl) {
        self.arm = true;
    }
}

#[test] // D2: сильнейшая причина, а не первая
fn input_after_a_pending_egui_repaint_counts_as_input() {
    let mut h = Harness::new(|_, _, _| EguiLater { arm: false });
    h.advance(S);
    h.sender().send(1).unwrap();
    h.advance(Duration::from_millis(50));
    // Продолжение egui (через 500 мс) уже ждёт; приходит ввод.
    let before = h.stats().frames_by_cause;
    h.input(vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))]);
    h.advance(Duration::from_millis(100));
    let after = h.stats().frames_by_cause;
    assert_eq!(after.input, before.input + 1, "кадр ввода: {after:?}");
}

#[test] // 12d: пробуждение до создания приложения не глушит кадры
fn early_wake_before_create_keeps_the_animation_running() {
    let mut h = Harness::<Probe>::early(|w, _| {
        w.wake();
        w.wake_after(Duration::from_millis(100));
    })
    .create(|_, _, _| Probe {
        anim: Some(Duration::ZERO),
        ..Probe::default()
    });
    h.advance(S);
    let f = h.frames();
    assert!(f > 30, "анимация идёт после раннего пробуждения: {f}");
    h.advance(S);
    assert!(h.frames() > f + 30, "и дальше: {} -> {}", f, h.frames());
    // Поздние пробуждения по-прежнему доходят.
    let w = h.waker();
    w.wake();
    h.advance(Duration::from_millis(50));
    assert!(h.stats().wakes >= 2, "wakes = {}", h.stats().wakes);
}

#[test] // 12d: раннее пробуждение скрытого окна — фоновая работа, затем обычная жизнь
fn early_wake_then_hide_runs_background_and_later_wakes_work() {
    let mut h = Harness::<Probe>::early(|w, _| w.wake()).create(|_, _, _| Probe::default());
    h.advance(S);
    h.minimize(true);
    h.waker().wake();
    h.advance(Duration::from_millis(50));
    assert_eq!(h.app().bg, 1, "фон после раннего и позднего пробуждений");
    h.waker().wake();
    h.advance(Duration::from_millis(50));
    assert_eq!(h.app().bg, 2, "каждое новое пробуждение доходит");
}

#[test]
fn harness_frames_count_as_presents() {
    let mut h = Harness::new(|_, _, _| Probe {
        repaint_in_ui: true,
        ..Probe::default()
    });
    h.advance(S);
    let s = h.stats();
    assert!(s.frames > 0);
    assert_eq!(
        s.frames,
        s.presents + s.unchanged + s.skipped,
        "инвариант frames = presents + unchanged + skipped: {s:?}"
    );
    assert_eq!(s.presents, s.frames, "кадр стенда считается нарисованным");
}

fn presence_names(h: &Harness<Probe>) -> Vec<Presence> {
    h.app().presences.iter().map(|p| p.0).collect()
}

#[test] // 12g: on_presence — ровно по одному вызову на смену
fn on_presence_reports_each_change_once() {
    let mut h = idle();
    h.advance(10 * S);
    assert!(h.app().presences.is_empty(), "в простое хук молчит");
    h.set_focused(false);
    h.advance(S);
    assert_eq!(presence_names(&h), [Presence::Background]);
    h.minimize(true);
    h.advance(S);
    h.advance(S);
    assert_eq!(
        presence_names(&h),
        [Presence::Background, Presence::Hidden],
        "повторных вызовов нет"
    );
    h.restore_same_size();
    h.advance(S);
    assert_eq!(
        presence_names(&h),
        [Presence::Background, Presence::Hidden, Presence::Focused]
    );
    for (new, via_ctl, ..) in &h.app().presences {
        assert_eq!(new, via_ctl, "ctl.presence() уже новое");
    }
}

#[test] // 12g: хук раньше кадра показа и раньше фона
fn on_presence_runs_before_the_next_frame_or_background() {
    let mut h = idle();
    h.minimize(true);
    h.waker().wake();
    h.advance(S);
    let (p, _, _, bg_at_hook) = h.app().presences[0];
    assert_eq!(p, Presence::Hidden);
    assert_eq!(bg_at_hook, 0, "хук раньше первого фонового запуска");
    assert_eq!(h.app().bg, 1);
    let ui_before = h.app().ui_calls;
    h.restore_same_size();
    h.advance(S);
    assert!(h.app().ui_calls > ui_before);
    let (p, _, ui_at_hook, _) = h.app().presences[1];
    assert_eq!(p, Presence::Focused);
    assert_eq!(ui_at_hook, ui_before, "хук раньше кадра показа");
}

#[test] // 12g: смена туда и обратно между проходами не видна
fn on_presence_skips_a_net_zero_change() {
    let mut h = idle();
    h.minimize(true);
    h.minimize(false);
    h.advance(S);
    assert!(h.app().presences.is_empty());
}

#[test] // 12g: паника в on_presence отравляет хост
fn on_presence_panic_poisons() {
    let mut h = Harness::new(|_, _, _| Probe {
        panic_in_presence: true,
        ..Probe::default()
    });
    h.advance(S);
    h.set_focused(false);
    h.advance(S);
    assert_eq!(h.poisoned(), Some("presence-boom"));
}

fn volume(kind: VolumeKind, letter: char, network: bool) -> VolumeChange {
    VolumeChange::new(kind, Drives::from_letters([letter]), network)
}

#[test] // 12h: порядок, без слияния, раньше кадра, фона и сообщений
fn on_volume_delivers_each_change_in_order_before_frame_background_and_messages() {
    let mut h = idle();
    let ui = h.app().ui_calls;
    let a = volume(VolumeKind::Arrived, 'E', false);
    let r = volume(VolumeKind::Removed, 'E', false);
    let n = volume(VolumeKind::Arrived, 'Z', true);
    h.volume_change(a);
    h.volume_change(r);
    h.volume_change(a);
    h.volume_change(n);
    h.sender().send(1).unwrap();
    h.waker().wake();
    h.advance(S);
    let got: Vec<_> = h.app().volumes.iter().map(|v| v.0).collect();
    assert_eq!(got, [a, r, a, n], "ни одно не слито");
    for (_, _, ui_at, bg_at, msgs_at) in &h.app().volumes {
        assert_eq!(*bg_at, 0, "раньше фона");
        assert_eq!(*msgs_at, 0, "раньше сообщений");
        assert_eq!(*ui_at, ui, "раньше кадра");
    }
    assert_eq!(h.app().msgs, [1]);
}

#[test] // 12h: скрытое окно получает том без кадра и без таймеров
fn on_volume_reaches_a_hidden_window_without_frames_or_timers() {
    let mut h = idle();
    h.minimize(true);
    h.advance(S);
    let f = h.frames();
    h.volume_change(volume(VolumeKind::Removed, 'F', false));
    h.advance(60 * S);
    assert_eq!(h.app().volumes.len(), 1);
    assert_eq!(h.app().volumes[0].1, Presence::Hidden);
    assert_eq!(h.frames(), f, "кадр скрытому окну не нужен");
    assert_eq!(h.stats().timer_wakes, 0, "никакого опроса");
    h.advance(600 * S);
    assert_eq!(h.app().volumes.len(), 1, "повторов нет");
}

#[test] // 12h: событие не будит холостые проходы и не рисует кадры у видимого окна
fn on_volume_adds_no_frames_and_no_timer_wakes() {
    let mut h = idle();
    let f = h.frames();
    h.volume_change(volume(VolumeKind::Arrived, 'G', false));
    h.advance(60 * S);
    assert_eq!(h.app().volumes.len(), 1);
    assert_eq!(h.frames(), f);
    assert_eq!(h.stats().timer_wakes, 0);
}

#[test] // 12h: паника в on_volume отравляет хост, остаток не доставляется
fn on_volume_panic_poisons() {
    let mut h = Harness::new(|_, _, _| Probe {
        panic_in_volume: true,
        ..Probe::default()
    });
    h.advance(S);
    h.volume_change(volume(VolumeKind::Arrived, 'E', false));
    h.volume_change(volume(VolumeKind::Removed, 'E', false));
    h.advance(S);
    assert_eq!(h.poisoned(), Some("volume-boom"));
    assert_eq!(h.app().volumes.len(), 1);
    h.volume_change(volume(VolumeKind::Arrived, 'H', false));
    h.advance(S);
    assert_eq!(h.app().volumes.len(), 1, "отравленный хост молчит");
}

/// Приложение читает `GpuInfo` из кадра и из `background`.
#[derive(Default)]
struct GpuReader {
    ui_transparent: Vec<bool>,
    bg_transparent: Vec<bool>,
}

impl HostApp for GpuReader {
    type Msg = ();
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.ui_transparent.push(frame.gpu().transparent);
        ui.label("gpu");
    }
    fn background(&mut self, _c: &egui::Context, w: &mut WindowCtl) {
        self.bg_transparent.push(w.gpu().transparent);
    }
}

#[test] // 12l: тест кода, читающего GpuInfo
fn set_gpu_info_is_visible_to_ui_and_background() {
    let mut h = Harness::new(|_, _, _| GpuReader::default());
    h.advance(S);
    assert_eq!(h.app().ui_transparent.last(), Some(&false), "по умолчанию");
    h.set_gpu_info(GpuInfo::for_test(true));
    h.input(vec![egui::Event::PointerMoved(egui::pos2(2.0, 2.0))]);
    h.advance(S);
    assert_eq!(h.app().ui_transparent.last(), Some(&true));
    // Смена «на лету» (пересоздание устройства) читается следующим кадром.
    h.set_gpu_info(GpuInfo::for_test(false));
    h.input(vec![egui::Event::PointerMoved(egui::pos2(3.0, 3.0))]);
    h.advance(S);
    assert_eq!(h.app().ui_transparent.last(), Some(&false));
    h.set_gpu_info(GpuInfo::for_test(true));
    h.minimize(true);
    h.waker().wake();
    h.advance(S);
    assert_eq!(h.app().bg_transparent.last(), Some(&true));
}

#[test]
fn request_paint_while_hidden_runs_ui_once_per_command() {
    let (mut h, ctx) = idle_with_ctx();
    h.minimize(true);
    h.advance(S);
    let calls = h.app().ui_calls;
    // Инспектор шлёт команду с другого потока (как egui_inspection).
    let c = ctx.clone();
    std::thread::spawn(move || c.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden))
        .join()
        .unwrap();
    h.advance(S);
    assert_eq!(h.app().ui_calls, calls + 1, "один кадр скрытого окна");
    h.advance(S);
    assert_eq!(h.app().ui_calls, calls + 1, "команда держится один кадр");
    // Без команды скрытое окно по-прежнему не строит UI даже по запросу.
    ctx.request_repaint();
    h.advance(S);
    assert_eq!(h.app().ui_calls, calls + 1);
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
    h.advance(S);
    assert_eq!(h.app().ui_calls, calls + 2, "повторная команда — ещё кадр");
}

#[test]
fn screenshot_requested_while_hidden_runs_ui() {
    let (mut h, ctx) = idle_with_ctx();
    h.minimize(true);
    h.advance(S);
    let calls = h.app().ui_calls;
    ctx.request_screenshot(|_| {});
    h.advance(S);
    assert_eq!(
        h.app().ui_calls,
        calls + 1,
        "снимок скрытого окна требует кадра"
    );
    h.advance(S);
    assert_eq!(
        h.app().ui_calls,
        calls + 1,
        "запрос выполнен — кадров больше нет"
    );
}

#[test]
fn request_paint_while_hidden_from_inside_ui_repeats_at_the_background_pace() {
    let mut h = Harness::new(|ctx, _, _| Probe {
        ctx: Some(ctx.clone()),
        paint_hidden_in_ui: true,
        ..Probe::default()
    });
    h.advance(S);
    h.minimize(true);
    h.advance(S);
    let ctx = h.app().ctx.clone().unwrap();
    let calls = h.app().ui_calls;
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
    // Команда из самого скрытого кадра не должна ни заморозить цикл, ни
    // крутить его: следующий кадр — не раньше фонового интервала.
    h.advance(S);
    let hidden = h.app().ui_calls - calls;
    assert!(hidden > 1, "команда из ui повторяет кадр: {hidden}");
    // Фоновый интервал по умолчанию — 33 мс: не больше ~30 кадров в секунду.
    assert!(hidden <= 32, "не чаще фонового темпа: {hidden} за 1 с");
    let s = h.stats();
    assert_eq!(
        s.frames,
        s.presents + s.unchanged + s.skipped,
        "учёт кадров"
    );
}

/// `HostConfig::fonts` / `HarnessBuilder::fonts`: набор ставится до `create`,
/// пустой набор даёт кадры без ошибок и без холостых пробуждений.
#[cfg(feature = "fonts")]
#[test]
fn fonts_set_is_installed_before_create_and_idles() {
    use egui_fonts::FontSet;
    let set = FontSet::new();
    let check = set.clone();
    let mut h = Harness::<Probe>::early(|_, _| {})
        .fonts(set)
        .create(move |ctx, _, _| {
            let report = egui_fonts::install(ctx, &check).expect("повторная установка");
            assert!(report.already_installed, "хост поставил набор до create");
            Probe::default()
        });
    h.advance(S);
    assert!(h.frames() > 0);
    let f = h.frames();
    h.advance(10 * S);
    assert_eq!(h.frames(), f, "после установки шрифтов простой — 0 кадров");
    assert_eq!(h.stats().timer_wakes, 0);
}
