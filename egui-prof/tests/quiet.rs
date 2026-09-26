//! Самопрофилирование: приложение с `prof_alloc::ProfAlloc` как
//! `#[global_allocator]` показывает свою же запись в панели — выделения
//! самой панели (кадр `prof_view` / `ProfPanel::show`, фоновые расчёты
//! видов) в учёт памяти программы не попадают: кадр идёт под
//! `prof_core::mem::quiet()`, поток `egui-prof-jobs` «тихий».
//!
//! Отдельный бинарь: глобальный аллокатор и `install` — один на процесс.

use std::alloc::System;
use std::time::{Duration, Instant};

use egui::Id;
use egui_prof::{ProfConfig, ProfPanel, ProfState, ProfTheme, ProfView, prof_view};
use egui_test_rig::Rig;
use prof_alloc::{Config, ProfAlloc};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::{Collector, LocationId, Profiler, install, profile_scope};

#[global_allocator]
static ALLOC: ProfAlloc<System> = ProfAlloc::new(
    System,
    Config {
        callstack_depth: 0,
        sample_bytes: 0,
    },
);

fn location(c: &prof_core::Capture, name: &str) -> Option<LocationId> {
    let i = c.locations().iter().position(|l| l.name == name)?;
    Some(LocationId::from_raw(u32::try_from(i + 1).ok()?))
}

#[test]
fn panel_frames_write_no_memory_events() {
    let p = Profiler::new();
    p.set_enabled(true);
    let p = install(p).expect("install");
    let mut coll = Collector::new(p.clone());
    let _ = coll.update();

    // Захват для панели — с памятью: вид «Память» считает отчёт в фоне,
    // таймлайн рисует дорожки памяти.
    let shown = synth_capture(&SynthConfig {
        frames: 60,
        memory: true,
        ..SynthConfig::default()
    });
    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Memory);
    let mut panel = ProfPanel::new(Id::new("panel")).with_collector(Collector::new(p.clone()));
    panel.state.set_view(ProfView::Memory);

    // Id — до зоны: `Id::new` в отладочной сборке egui хранит строку
    // (выделение программы, а не панели).
    let id = Id::new("prof");
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut frames = 0;
    loop {
        let _ = rig.frame(vec![], |ui| {
            {
                let _z = profile_scope!("panel");
                let _ = prof_view(ui, id, &shown, &cfg, &theme, &mut st);
            }
            {
                let _z = profile_scope!("panel");
                let _ = panel.show(ui);
            }
            // Контроль: выделение программы в своей зоне записывается.
            let _z = profile_scope!("control");
            std::hint::black_box(vec![7u8; 4096]);
        });
        frames += 1;
        if frames >= 5 && !st.analysis_busy() && st.analysis_quiescent() {
            break;
        }
        assert!(Instant::now() < deadline, "фоновый расчёт завис");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(st.memory_report().is_some(), "отчёт посчитан в фоне");

    let _ = coll.update();
    let c = coll.capture();
    let control = location(c, "control").expect("зона control");
    let panel_zone = location(c, "panel").expect("зона panel");
    let m = c.mem();
    let in_control = m.events().iter().filter(|e| e.callsite == control).count();
    assert!(
        in_control >= 2 * frames,
        "контроль записан: {in_control} событий за {frames} кадров"
    );
    let in_panel: Vec<_> = m
        .events()
        .iter()
        .filter(|e| e.callsite == panel_zone)
        .take(8)
        .copied()
        .collect();
    assert!(
        in_panel.is_empty(),
        "кадр панели пишет память: {in_panel:?}"
    );
    // Поток фоновых расчётов — «тихий»: его записей нет вовсе.
    for lane in c.lanes() {
        assert_ne!(lane.name(), "egui-prof-jobs", "поток анализа записан");
    }
    assert!(m.events().iter().all(|e| {
        c.lane(e.thread)
            .is_none_or(|l| l.name() != "egui-prof-jobs")
    }));
}
