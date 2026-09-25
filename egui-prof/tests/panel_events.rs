//! Событийная перерисовка [`ProfPanel`]: с `Collector` и с
//! `LiveCollector` в простое нет ни одного запланированного кадра, запись
//! другого потока заказывает кадр, а приложение, профилирующее собственный
//! кадр UI (как `examples/demo.rs`), не крутит кадры само себе.

mod common;

use std::time::{Duration, Instant};

use common::{Slots, manual, zone};
use egui::Id;
use egui_prof::ProfPanel;
use egui_test_rig::{FrameOutput, Rig};
use prof_core::{Collector, LiveCollector, Profiler};

const MS: u64 = 1_000_000;

fn show(rig: &Rig, panel: &mut ProfPanel) -> FrameOutput {
    rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    })
}

/// Зона в другом потоке (рабочий поток приложения).
fn zone_elsewhere(p: &Profiler) {
    let p = p.clone();
    std::thread::spawn(move || {
        let mut s = Slots::default();
        zone(&p, &mut s, "worker", 1_000);
    })
    .join()
    .unwrap();
}

/// Цикл событий, как у eframe: следующий кадр — только если его заказали,
/// через заказанную задержку; каждый кадр пишет зоны потока UI (как
/// `profile_frame!` и зона «ui» в демо). Панель обязана затихнуть: кадры,
/// заказанные отложенными перестройками видов, кончаются, а свои зоны
/// кадра новых не заказывают.
fn run_event_loop(
    rig: &Rig,
    panel: &mut ProfPanel,
    mut out: FrameOutput,
    mut ui_frame: impl FnMut(),
) {
    let mut frames = 0;
    while out.repaint_delay() != Duration::MAX {
        frames += 1;
        assert!(
            frames < 30,
            "панель крутит кадры сама себе: {:?}",
            out.repaint_delay()
        );
        let dt = out.repaint_delay().as_secs_f64().max(1.0 / 60.0);
        ui_frame();
        out = rig.frame_dt(dt, vec![], |ui| {
            let _ = panel.show(ui);
        });
    }
}

/// Ждать `cond` не дольше 5 с.
fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !cond() {
        assert!(Instant::now() < deadline, "не дождались: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn collector_panel_is_idle_without_data_and_repaints_on_data_events() {
    let p = manual();
    let mut s = Slots::default();
    zone(&p, &mut s, "work", MS);
    let mut panel =
        ProfPanel::new(Id::new("sync-events")).with_collector(Collector::new(p.clone()));
    let rig = Rig::new([1000.0, 600.0]);
    let mut out = show(&rig, &mut panel);
    for _ in 0..30 {
        out = show(&rig, &mut panel);
    }
    assert!(!panel.config.poll_repaint, "с коллектором — без опроса");
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "запись включена, данных нет — ни одного запланированного кадра"
    );
    assert!(!rig.ctx().has_requested_repaint());

    // Первая запись другого потока после сна — событие, кадр заказан.
    zone_elsewhere(&p);
    assert!(
        rig.ctx().has_requested_repaint(),
        "данные пришли — кадр заказан событием, без таймера"
    );
    let _ = show(&rig, &mut panel);
    assert_eq!(panel.collector().unwrap().capture().zone_count(), 2);

    // Хвост после выключения записи — тоже событием.
    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let (close_tx, close_rx) = std::sync::mpsc::channel::<()>();
    let worker = {
        let p = p.clone();
        std::thread::spawn(move || {
            let mut s = Slots::default();
            let id = s.id("tail");
            let g = p.zone_id(id);
            opened_tx.send(()).unwrap();
            close_rx.recv().unwrap();
            p.advance(10);
            drop(g);
        })
    };
    opened_rx.recv().unwrap();
    for _ in 0..30 {
        out = show(&rig, &mut panel);
    }
    p.set_enabled(false);
    for _ in 0..30 {
        out = show(&rig, &mut panel);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "выключено, тихо");
    close_tx.send(()).unwrap();
    worker.join().unwrap();
    assert!(rig.ctx().has_requested_repaint(), "конец зоны — событие");
    let _ = show(&rig, &mut panel);
    assert_eq!(
        panel.collector().unwrap().capture().open_zones().count(),
        0,
        "хвост принят"
    );

    // Включение записи из кода: первая запись после него — событие.
    for _ in 0..30 {
        let _ = show(&rig, &mut panel);
    }
    p.set_enabled(true);
    zone_elsewhere(&p);
    assert!(rig.ctx().has_requested_repaint());
}

#[test]
fn self_profiling_ui_does_not_spin_the_collector_panel() {
    let p = manual();
    let mut s = Slots::default();
    let mut panel = ProfPanel::new(Id::new("sync-self")).with_collector(Collector::new(p.clone()));
    let rig = Rig::new([1000.0, 600.0]);
    // Кадр как в демо: зоны потока UI в каждом кадре.
    let mut out = show(&rig, &mut panel);
    // Кадры по вводу (движение мыши): зоны UI в каждом.
    for _ in 0..40 {
        zone(&p, &mut s, "ui", 1_000);
        out = show(&rig, &mut panel);
    }
    // Ввод кончился: кадры — только заказанные.
    run_event_loop(&rig, &mut panel, out, || zone(&p, &mut s, "ui", 1_000));
    assert!(
        !rig.ctx().has_requested_repaint(),
        "свои зоны кадра новый кадр не заказывают"
    );
    zone_elsewhere(&p);
    assert!(
        rig.ctx().has_requested_repaint(),
        "чужой поток — заказывает"
    );
}

#[test]
fn self_profiling_ui_does_not_spin_the_live_panel() {
    let p = manual();
    let mut s = Slots::default();
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    let mut panel = ProfPanel::new(Id::new("live-self")).with_live(live);
    let rig = Rig::new([1000.0, 600.0]);
    let _ = show(&rig, &mut panel);
    for n in 1..=20u64 {
        zone(&p, &mut s, "ui", 1_000);
        // Приём и публикация идут сами (фоновый коллектор, поток приёма).
        wait_for("зона кадра принята", || {
            panel.live().unwrap().read().zone_count() as u64 == n
        });
        let _ = show(&rig, &mut panel);
    }
    let out = show(&rig, &mut panel);
    run_event_loop(&rig, &mut panel, out, || {
        zone(&p, &mut s, "ui", 1_000);
        // Приём и публикация (≤ 16 мс) успевают до кадра.
        std::thread::sleep(Duration::from_millis(30));
    });
    // Поздние публикации дорожек UI тоже кадр не заказывают.
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !rig.ctx().has_requested_repaint(),
        "публикации только дорожек UI кадр не заказывают — панель затихла"
    );
    zone_elsewhere(&p);
    wait_for("чужая зона заказала кадр", || {
        rig.ctx().has_requested_repaint()
    });
}
