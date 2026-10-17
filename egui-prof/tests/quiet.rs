//! Самопрофилирование: приложение с `prof_alloc::ProfAlloc` как
//! `#[global_allocator]` показывает свою же запись в панели — выделения
//! самой панели (кадр `prof_workspace` / `ProfPanel::show`, фоновые расчёты
//! видов) в учёт памяти программы не попадают: кадр идёт под
//! `prof_core::mem::quiet()`, поток `egui-prof-jobs` «тихий». И учёт
//! цел: освобождения пишутся всегда (и на «тихом» участке, и потоком
//! анализа), выделения панели — внутренние блоки, их освобождение молчит
//! — ни «освобождений без выделения», ни потерянных освобождений
//! (`MemIntegrity`, аудит фазы 6).
//!
//! Отдельный бинарь: глобальный аллокатор и `install` — один на процесс.

use std::alloc::System;
use std::time::{Duration, Instant};

use egui::Id;
use egui_prof::{
    ProfConfig, ProfPanel, ProfState, ProfTheme, ProfView, ProfWorkspace, SourceInfo, SourceKind,
    prof_workspace,
};
use egui_test_rig::Rig;
use prof_alloc::{Config, ProfAlloc};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::{Collector, LiveCollector, LocationId, Profiler, install, profile_scope};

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
    // Сценарий — на потоке, созданном после установки: блоки харнесса,
    // выделенные до неё, он освобождает только на старте (см. прогрев), и
    // счётчики целостности считают панель.
    std::thread::Builder::new()
        .name("quiet-test".into())
        .spawn(move || scenario(&p))
        .expect("поток")
        .join()
        .expect("без паники");
}

fn scenario(p: &Profiler) {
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
    // Описание источника — до зон кадра: это выделения теста, не панели.
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new("quiet", "quiet", SourceKind::File));
    st.set_paused(true);
    st.set_view(ProfView::Memory);
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    let mut panel = ProfPanel::new(Id::unique("panel")).with_live(live);
    panel.state.set_view(ProfView::Memory);
    // Счётчики целостности — после прогрева (первые кадры): блоки,
    // выделенные до установки профайлера (учёт ещё не писал), освобождаются
    // на старте потока и засчитываются «освобождениями до начала учёта»
    // с задержкой рубежа (два целых слива) — это не про панель.
    let mut before = None;

    // Id — до зоны: `Id::new` в отладочной сборке egui хранит строку
    // (выделение программы, а не панели).
    let id = Id::unique("prof");
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut frames = 0;
    loop {
        let _ = rig.frame(vec![], |ui| {
            {
                let _z = profile_scope!("panel");
                let _ = prof_workspace(ui, id, &shown, &cfg, &theme, &mut st, &mut workspace, None);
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
        // Живая история, как у приложения: слив на кадр (рубеж сирот
        // движется целыми сливами).
        let _ = coll.update();
        if frames == 3 {
            before = Some(coll.capture().mem().integrity());
        }
        if frames >= 8 && !st.analysis_busy() && st.analysis_quiescent() {
            break;
        }
        assert!(Instant::now() < deadline, "фоновый расчёт завис");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(st.memory_report().is_some(), "отчёт посчитан в фоне");

    // Приём панели (поток `prof-ingest`) сливает профайлер асинхронно:
    // синхронный слив — чтобы события последнего кадра дошли и до `coll`.
    panel.live().expect("живой коллектор").flush();
    let _ = coll.update();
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
    // Выделений в кадре панели нет (внутренние блоки). Освобождения там
    // быть могут и должны писаться: блоки программы (egui, контекст),
    // которые кадр панели освобождает, иначе остались бы ложными утечками.
    let in_panel: Vec<_> = m
        .events()
        .iter()
        .filter(|e| e.callsite == panel_zone && e.is_alloc())
        .take(8)
        .copied()
        .collect();
    assert!(
        in_panel.is_empty(),
        "кадр панели пишет выделения: {in_panel:?}"
    );
    // Поток фоновых расчётов — «тихий»: его выделения не пишутся. Его
    // освобождения блоков программы пишутся (контракт `mem::quiet_thread`),
    // поэтому дорожка у потока может появиться — под нагрузкой он бывает
    // последним владельцем блока программы.
    assert!(
        m.events().iter().all(|e| {
            !e.is_alloc()
                || c.lane(e.thread)
                    .is_none_or(|l| l.name() != "egui-prof-jobs")
        }),
        "поток анализа записал выделения"
    );
    // Целостность учёта: панель и поток анализа не дают ни освобождений
    // без выделения (их блоки — внутренние, освобождение молчит), ни
    // потерянных освобождений. Оба вида сирот: записанное освобождение
    // внутреннего блока по новому адресу выглядит как освобождение блока,
    // выделенного до начала учёта (`pre_start_frees`).
    let before = before.expect("прогрев");
    let after = m.integrity();
    assert_eq!(
        (after.unknown_frees - before.unknown_frees)
            + (after.pre_start_frees - before.pre_start_frees),
        0,
        "освобождения без выделения: {after:?}"
    );
    assert_eq!(
        after.missed_frees - before.missed_frees,
        0,
        "потерянные освобождения: {after:?}"
    );
}
