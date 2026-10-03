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
use prof_core::{Capture, Collector, LiveCollector, Profiler};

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
    mut ui_frame: impl FnMut(&ProfPanel),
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
        ui_frame(panel);
        out = rig.frame_dt(dt, vec![], |ui| {
            let _ = panel.show(ui);
        });
    }
}

/// Ждать `cond`; срок — только страховка от зависания, а не ожидание
/// «успеет за N мс»: под нагрузкой (параллельные сборки) поток фона может
/// не получать процессор секундами, тест от этого не должен краснеть.
fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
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
    run_event_loop(&rig, &mut panel, out, |_| zone(&p, &mut s, "ui", 1_000));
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
    let mut n = 20u64;
    run_event_loop(&rig, &mut panel, out, |panel| {
        zone(&p, &mut s, "ui", 1_000);
        n += 1;
        // Приём и публикация идут сами; кадр — после того, как зона
        // принята (по событию приёма, а не по таймеру).
        wait_for("зона кадра принята", || {
            panel.live().unwrap().read().zone_count() as u64 == n
        });
    });
    // Поздние публикации дорожек UI тоже кадр не заказывают: принять и
    // опубликовать всё, что осталось, синхронно (а не «подождать 100 мс»).
    panel.live().unwrap().flush();
    assert!(
        !rig.ctx().has_requested_repaint(),
        "публикации только дорожек UI кадр не заказывают — панель затихла"
    );
    zone_elsewhere(&p);
    wait_for("чужая зона заказала кадр", || {
        rig.ctx().has_requested_repaint()
    });
}

/// Пройти кадры, пока панель не затихнет (без записи новых данных).
fn quiet(rig: &Rig, panel: &mut ProfPanel) {
    let out = show(rig, panel);
    run_event_loop(rig, panel, out, |_| {});
}

#[test]
fn hidden_live_panel_detaches_history_and_stays_asleep() {
    let p = manual();
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    let sinks = p.sink_count();
    let mut panel = ProfPanel::new(Id::new("live-hidden")).with_live(live);
    let rig = Rig::new([1000.0, 600.0]);
    let _ = show(&rig, &mut panel);
    zone_elsewhere(&p);
    wait_for("зона принята", || {
        panel.live().unwrap().read().zone_count() == 1
    });
    // Приём публикует с задержкой (≤ 16 мс): поздняя публикация зоны могла
    // бы заказать кадр уже после «затишья» и сойти за пробуждение скрытой
    // панели. Принять и опубликовать всё синхронно, затем затихнуть.
    panel.live().unwrap().flush();
    quiet(&rig, &mut panel);
    assert!(panel.is_visible());

    assert!(panel.set_visible(false), "живой коллектор скрывается");
    assert!(!panel.is_visible());
    assert_eq!(p.sink_count(), sinks - 1, "история отсоединена");
    let version = panel.live().unwrap().version();
    zone_elsewhere(&p);
    // Скрытая история ничего не получает: синхронный приём (вместо
    // «подождать 100 мс») принял бы запись, будь синк ещё подключён.
    panel.live().unwrap().flush();
    assert!(
        !rig.ctx().has_requested_repaint(),
        "скрытая панель не просыпается"
    );
    assert_eq!(panel.live().unwrap().version(), version, "и не принимает");
    assert_eq!(panel.live().unwrap().read().zone_count(), 1, "история цела");
    // Скрытую всё же нарисовали — замершая история с пометкой.
    let out = show(&rig, &mut panel);
    assert!(
        out.has_text(panel.theme.strings.panel_hidden.as_ref()),
        "{:?}",
        out.texts()
    );

    assert!(panel.set_visible(true));
    assert!(panel.is_visible());
    assert_eq!(p.sink_count(), sinks);
    zone_elsewhere(&p);
    wait_for("приём продолжился", || {
        panel.live().unwrap().read().zone_count() == 2
    });
    wait_for("показанная — просыпается", || {
        rig.ctx().has_requested_repaint()
    });
    let out = show(&rig, &mut panel);
    assert!(!out.has_text(panel.theme.strings.panel_hidden.as_ref()));
    let c = panel.live().unwrap().read();
    assert_eq!(c.integrity().lost_blocks, 0, "разрыв — не потеря");
    assert!(
        c.annotations()
            .iter()
            .any(|a| a.text == LiveCollector::DETACHED_ANNOTATION),
        "разрыв отмечен"
    );

    // Без живого коллектора скрывать нечего.
    let mut sync = ProfPanel::new(Id::new("sync-hidden")).with_collector(Collector::new(p));
    assert!(!sync.set_visible(false));
    assert!(sync.is_visible());
}

#[test]
fn panel_saves_exports_and_loads_a_baseline_in_background() {
    let p = manual();
    let mut s = Slots::default();
    for _ in 0..3 {
        zone(&p, &mut s, "work", MS);
    }
    let mut panel = ProfPanel::new(Id::new("io")).with_collector(Collector::new(p));
    let rig = Rig::new([1000.0, 600.0]);
    let _ = show(&rig, &mut panel);
    quiet(&rig, &mut panel);
    // Каталог цели сборки, а не системный temp: тест не зависит от
    // свободного места на системном диске (падал при переполненном C:).
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("egui-prof-panel-io-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (prof, json) = (dir.join("c.prof"), dir.join("c.json"));

    // Итог — событием: кадр заказан потоком операции, без опроса.
    let run = |panel: &mut ProfPanel, n: usize| {
        let mut got = Vec::new();
        while got.len() < n {
            wait_for("итог операции заказал кадр", || {
                rig.ctx().has_requested_repaint()
            });
            let mut ev = None;
            let _ = rig.frame(vec![], |ui| ev = Some(panel.show(ui)));
            got.extend(ev.unwrap().io);
        }
        got
    };
    let t1 = panel.save_to(&prof).unwrap();
    let t2 = panel.export_chrome_trace(&json).unwrap();
    assert_eq!(panel.io_busy(), 2);
    let done = run(&mut panel, 2);
    assert_eq!(panel.io_busy(), 0);
    assert!(done.iter().all(|d| d.error().is_none()), "{done:?}");
    let mut tickets: Vec<_> = done.iter().map(|d| d.ticket).collect();
    tickets.sort();
    assert_eq!(tickets, vec![t1, t2]);
    assert!(std::fs::read_to_string(&json).unwrap().contains("work"));

    assert!(panel.state.baseline().is_none());
    let t3 = panel.load_baseline(&prof).unwrap();
    let done = run(&mut panel, 1);
    assert_eq!(done[0].ticket, t3);
    let base = panel.state.baseline().expect("база применена панелью");
    assert_eq!(base.zone_count(), 3);

    // Ошибка — итогом.
    let _ = panel.load_baseline(dir.join("missing.prof")).unwrap();
    let done = run(&mut panel, 1);
    assert!(done[0].error().is_some());
    assert_eq!(panel.state.baseline().map(Capture::zone_count), Some(3));
    let _ = std::fs::remove_dir_all(&dir);

    // Панели без своей истории сохранять нечего.
    let mut empty = ProfPanel::new(Id::new("io-empty"));
    assert!(empty.save_to(dir.join("x.prof")).is_err());
}
