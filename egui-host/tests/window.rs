//! Настоящее окно. Запуск:
//! `cargo test -p egui-host --test window -- --ignored --test-threads=1`.
//!
//! `Host::new` допускается один раз на процесс, поэтому в файле один тест, а
//! сценарий собирает несколько проверок: сообщение, отправленное до `run`,
//! `HWND` в `CreationContext`, простой без кадров (K1), выход и `on_exit`.

use egui_host::{Frame, FrameCauses, Host, HostApp, HostConfig, Waker, WindowCtl};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::{Duration, Instant};

const FIRST_WAKE: Duration = Duration::from_secs(2);
const SECOND_WAKE: Duration = Duration::from_secs(10);

struct Idle {
    waker: Waker,
    start: Option<Instant>,
    frames_at_first_wake: Option<u64>,
    /// `Some(true)` — за время простоя кадров не больше, чем пробуждений.
    ok: Option<bool>,
    idle_frames: u64,
    timer_wakes: u64,
    causes_at_first_wake: FrameCauses,
    causes_at_end: FrameCauses,
    events_at_first_wake: u64,
    events_at_end: u64,
    got_early_message: bool,
    /// Причины repaint egui по кадрам простоя: (мс от старта, причины).
    log: Vec<(u128, String)>,
    exited: bool,
}

impl HostApp for Idle {
    type Msg = u32;

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        ui.label("idle");
        let start = *self.start.get_or_insert_with(|| {
            // Срок отсчитывается от первого кадра, а не от запуска теста.
            self.waker.wake_after(FIRST_WAKE);
            Instant::now()
        });
        let el = start.elapsed();
        if el >= FIRST_WAKE {
            let why: Vec<String> = ui
                .ctx()
                .repaint_causes()
                .iter()
                .map(|c| c.to_string())
                .collect();
            self.log.push((el.as_millis(), why.join(" | ")));
        }
        let frames = frame.stats().frames;
        if el >= FIRST_WAKE && self.frames_at_first_wake.is_none() {
            self.frames_at_first_wake = Some(frames);
            self.causes_at_first_wake = frame.stats().frames_by_cause;
            self.events_at_first_wake = frame.stats().events;
            self.waker.wake_after(SECOND_WAKE);
        } else if el >= FIRST_WAKE + SECOND_WAKE {
            let at_first = self.frames_at_first_wake.unwrap_or(frames);
            // Кадры между пробуждениями: сам кадр первого пробуждения плюс
            // не больше одного лишнего (два пробуждения = два кадра).
            self.idle_frames = frames - at_first;
            self.timer_wakes = frame.stats().timer_wakes;
            self.causes_at_end = frame.stats().frames_by_cause;
            self.events_at_end = frame.stats().events;
            self.ok = Some(self.idle_frames <= 2);
            frame.exit();
        }
    }

    fn on_message(&mut self, msg: u32, _win: &mut WindowCtl) {
        self.got_early_message = msg == 7;
    }

    fn on_exit(&mut self) {
        self.exited = true;
    }
}

#[test]
#[ignore = "открывает окно, идёт около 13 с"]
fn idle_window_paints_nothing() {
    let host = Host::<u32>::new().expect("Host::new");
    // Второй Host в процессе — ошибка.
    assert!(matches!(
        Host::<u32>::new(),
        Err(egui_host::HostError::AlreadyRan)
    ));
    host.sender().send(7).expect("send до run");
    let waker = host.waker();
    let app = host
        .run(HostConfig::new("egui-host idle"), |cc| {
            let window = cc.native_window();
            let handle = window.window_handle().expect("ручка окна");
            assert!(
                matches!(handle.as_raw(), RawWindowHandle::Win32(_)),
                "HWND окна"
            );
            assert_ne!(cc.gpu.backend, "none", "GPU выбран");
            Idle {
                waker,
                start: None,
                frames_at_first_wake: None,
                ok: None,
                idle_frames: 0,
                timer_wakes: 0,
                causes_at_first_wake: FrameCauses::default(),
                causes_at_end: FrameCauses::default(),
                events_at_first_wake: 0,
                events_at_end: 0,
                got_early_message: false,
                log: Vec::new(),
                exited: false,
            }
        })
        .unwrap_or_else(|e| panic!("run: {e}"));
    println!(
        "кадров за простой: {}, холостых пробуждений по сроку: {}",
        app.idle_frames, app.timer_wakes
    );
    let disturbed = app.events_at_end - app.events_at_first_wake;
    println!(
        "причины кадров (до/после простоя): {:?} -> {:?}; событий окна за простой: {}",
        app.causes_at_first_wake,
        app.causes_at_end,
        app.events_at_end - app.events_at_first_wake
    );
    if app.idle_frames > 2 {
        for (ms, why) in &app.log {
            println!("  кадр на {ms} мс: {why}");
        }
    }
    let (a, b) = (app.causes_at_first_wake, app.causes_at_end);
    // Эти причины недопустимы в простое ни при каких условиях.
    assert_eq!(b.retry - a.retry, 0, "повторы после сбоев поверхности");
    assert_eq!(b.animation - a.animation, 0, "анимация в простое");
    assert_eq!(app.timer_wakes, 0, "холостые пробуждения по сроку");
    assert!(app.got_early_message, "сообщение до run доставлено");
    assert!(app.exited, "on_exit вызван");
    if disturbed > 0 {
        // Указатель над окном (или любое другое событие) законно рисует кадры
        // с анимациями egui; такой прогон простой не измеряет.
        println!(
            "ПРОГОН НЕ ЧИСТЫЙ: {disturbed} событий окна за простой (мышь над окном?);              проверка числа кадров пропущена"
        );
        return;
    }
    // Чистый простой: единственный кадр за окно измерения — кадр срока
    // `wake_after` (первое пробуждение), и ничего больше.
    assert_eq!(b.wake - a.wake, 1, "кадр срока записан как wake: {b:?}");
    assert_eq!(b.os_redraw - a.os_redraw, 0, "перерисовка по требованию ОС");
    assert_eq!(b.focus - a.focus, 0, "смена фокуса");
    assert_eq!(b.input - a.input, 0, "ввод");
    assert_eq!(b.other - a.other, 0, "нераспознанная причина");
    assert_eq!(b.egui_repaint - a.egui_repaint, 0, "продолжения egui");
    assert_eq!(app.ok, Some(true), "простой рисует не больше двух кадров");
}
