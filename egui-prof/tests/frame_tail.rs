//! Хвост кадра egui в учёте памяти (`FrameTailPlugin`): тесселяция после
//! прохода — работа интерфейса. Встроенная панель (`own_viewport = false`)
//! пишет её в пул `egui-frame`, видимый и отфильтровываемый в «Памяти»;
//! панель в своём вьюпорте — не пишет вовсе. Код приложения следующего
//! прохода пишется в общий пул, как обычно.
//!
//! Отдельный бинарь: глобальный аллокатор и `install` — один на процесс.

mod common;

use std::alloc::System;

use egui::{Context, Id, RawInput, Rect, pos2, vec2};
use egui_prof::{EGUI_FRAME_POOL, ProfConfig, ProfState, ProfTheme, open_frame_tail_guards};
use prof_alloc::{Config, ProfAlloc};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::{Capture, Collector, LocationId, Profiler, install, profile_scope};

#[global_allocator]
static ALLOC: ProfAlloc<System> = ProfAlloc::new(
    System,
    Config {
        callstack_depth: 0,
        sample_bytes: 0,
    },
);

fn location(c: &Capture, name: &str) -> Option<LocationId> {
    let i = c.locations().iter().position(|l| l.name == name)?;
    Some(LocationId::from_raw(u32::try_from(i + 1).ok()?))
}

fn input() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))),
        ..RawInput::default()
    }
}

/// Кадры «приложения»: зона `app` в проходе (до панели), панель, затем
/// тесселяция бэкенда в зоне `tail`.
fn frames(
    ctx: &Context,
    shown: &Capture,
    own_viewport: bool,
    app: &'static str,
    tail: &'static str,
) {
    let cfg = ProfConfig {
        live: false,
        own_viewport,
        ..ProfConfig::default()
    };
    let theme = ProfTheme::dark();
    let mut st = ProfState::new();
    st.set_paused(true);
    let id = Id::unique("prof");
    for i in 0..4 {
        let mut out = ctx.run_ui(input(), |ui| {
            {
                let _z = match app {
                    "app-embedded" => profile_scope!("app-embedded"),
                    _ => profile_scope!("app-own"),
                };
                std::hint::black_box(vec![3u8; 777]);
            }
            let _ = common::show_id(ui, id, shown, &cfg, &theme, &mut st);
        });
        let guards = open_frame_tail_guards();
        {
            let _z = match tail {
                "tail-embedded" => profile_scope!("tail-embedded"),
                _ => profile_scope!("tail-own"),
            };
            let shapes = std::mem::take(&mut out.shapes);
            let prims = ctx.tessellate(shapes, out.pixels_per_point);
            std::hint::black_box(&prims);
            // Проверки — после сброса текстур: паника с непримененными
            // дельтами уронила бы процесс во второй панике.
            let n = prims.len();
            out.drop_without_applying_deltas();
            assert!(n > 0, "панель что-то нарисовала");
        }
        assert_eq!(guards, 1, "гард хвоста открыт до тесселяции, кадр {i}");
    }
    // Хвост последнего кадра: следующего прохода не будет.
    egui_prof::close_frame_tail();
    assert_eq!(open_frame_tail_guards(), 0);
}

#[test]
fn tessellation_of_the_panel_goes_to_the_egui_frame_pool_or_nowhere() {
    let p = Profiler::new();
    p.set_enabled(true);
    let p = install(p).expect("install");
    std::thread::Builder::new()
        .name("frame-tail-test".into())
        .spawn(move || scenario(&p))
        .expect("поток")
        .join()
        .expect("без паники");
}

fn scenario(p: &Profiler) {
    let mut coll = Collector::new(p.clone());
    let _ = coll.update();
    let shown = synth_capture(&SynthConfig {
        frames: 60,
        ..SynthConfig::default()
    });
    // Встроенная панель и панель в своём вьюпорте — разные контексты.
    frames(
        &Context::default(),
        &shown,
        false,
        "app-embedded",
        "tail-embedded",
    );
    frames(&Context::default(), &shown, true, "app-own", "tail-own");
    let _ = coll.update();
    let _ = coll.update();
    let c = coll.capture();
    let m = c.mem();
    let pool = EGUI_FRAME_POOL.id().raw();
    let allocs_in = |zone: &str| -> Vec<prof_core::MemEvent> {
        let loc = location(c, zone).unwrap_or_else(|| panic!("зона {zone}"));
        m.events()
            .iter()
            .filter(|e| e.callsite == loc && e.is_alloc())
            .copied()
            .collect()
    };

    // Встроенная панель: тесселяция — пул `egui-frame`, и только он.
    let tail = allocs_in("tail-embedded");
    assert!(!tail.is_empty(), "тесселяция встроенной панели записана");
    assert!(
        tail.iter().all(|e| e.pool == pool),
        "тесселяция — в пуле egui-frame: {:?}",
        tail.iter().map(|e| e.pool).collect::<Vec<_>>()
    );
    assert_eq!(
        prof_core::analysis::pool_name(c, pool),
        "egui-frame",
        "пул виден в записи по имени"
    );
    // Код приложения следующего прохода — общий пул (гард закрыт).
    let app = allocs_in("app-embedded");
    assert!(
        app.len() >= 4,
        "выделения приложения записаны: {}",
        app.len()
    );
    assert!(app.iter().all(|e| e.pool == 0), "приложение — в общем пуле");

    // Панель в своём вьюпорте: хвост кадра не пишется вовсе.
    let tail = location(c, "tail-own").map_or_else(Vec::new, |_| allocs_in("tail-own"));
    assert!(
        tail.is_empty(),
        "хвост своего вьюпорта записан: {} событий",
        tail.len()
    );
    let app = allocs_in("app-own");
    assert!(app.len() >= 4 && app.iter().all(|e| e.pool == 0));
}

/// Без панели в проходе гард не открывается: тесселяция приложения без
/// профайлера пишется как обычно.
#[test]
fn pass_without_panel_opens_no_guard() {
    let ctx = Context::default();
    ctx.add_plugin(egui_prof::FrameTailPlugin);
    let out = ctx.run_ui(input(), |ui| {
        ui.label("app");
    });
    assert_eq!(open_frame_tail_guards(), 0);
    out.drop_without_applying_deltas();
}
