//! Настоящее окно. Запуск:
//! `cargo test -p egui-host --test window -- --ignored --test-threads=1`.
//!
//! `Host::new` допускается один раз на процесс, поэтому в файле один тест, а
//! сценарий собирает несколько проверок: сообщение, отправленное до `run`,
//! `HWND` в `CreationContext`, простой без кадров (K1), выход и `on_exit`.

use egui_host::{Frame, Host, HostApp, HostConfig, Waker, WindowCtl};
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
    got_early_message: bool,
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
        let frames = frame.stats().frames;
        if el >= FIRST_WAKE && self.frames_at_first_wake.is_none() {
            self.frames_at_first_wake = Some(frames);
            self.waker.wake_after(SECOND_WAKE);
        } else if el >= FIRST_WAKE + SECOND_WAKE {
            let at_first = self.frames_at_first_wake.unwrap_or(frames);
            // Кадры между пробуждениями: сам кадр первого пробуждения плюс
            // не больше одного лишнего (два пробуждения = два кадра).
            self.idle_frames = frames - at_first;
            self.timer_wakes = frame.stats().timer_wakes;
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
            assert_ne!(cc.hwnd(), 0, "HWND окна");
            assert_ne!(cc.gpu.backend, "none", "GPU выбран");
            Idle {
                waker,
                start: None,
                frames_at_first_wake: None,
                ok: None,
                idle_frames: 0,
                timer_wakes: 0,
                got_early_message: false,
                exited: false,
            }
        })
        .unwrap_or_else(|e| panic!("run: {e}"));
    println!(
        "кадров за простой: {}, холостых пробуждений по сроку: {}",
        app.idle_frames, app.timer_wakes
    );
    assert!(app.got_early_message, "сообщение до run доставлено");
    assert!(app.exited, "on_exit вызван");
    assert_eq!(app.ok, Some(true), "простой рисует не больше двух кадров");
}
