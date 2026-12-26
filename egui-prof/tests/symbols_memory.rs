//! Символы в виде «Память» (фаза 5b, этап C) и «тишина» символизации:
//! утечка, записанная `prof_alloc::ProfAlloc` со стеком, показывается
//! именем функции утечки со строкой — в копии стека группы утечек и в
//! дереве стеков; при этом символизация (поток `prof-symbols`, запросы
//! кадра панели) не пишет событий памяти программы.
//!
//! Отдельный бинарь: глобальный аллокатор и `install` — один на процесс.

// Стеки prof-stack пишет только на x86-64 и AArch64.
#![cfg(all(
    windows,
    target_env = "msvc",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

mod common;

use std::alloc::System;
use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Id, Modifiers};
use egui_prof::prof_symbols::SymbolConfig;
use egui_prof::{MemoryTab, ProfConfig, ProfState, ProfSymbols, ProfTheme, ProfView};
use egui_test_rig::{Rig, ev};
use prof_alloc::{Config, ProfAlloc};
use prof_core::{Collector, LocationId, Profiler, install, profile_scope};

#[global_allocator]
static ALLOC: ProfAlloc<System> = ProfAlloc::new(
    System,
    Config {
        callstack_depth: 16,
        sample_bytes: 0,
    },
);

#[inline(never)]
fn leak_here(n: usize) -> &'static mut [u8] {
    Box::leak(vec![7u8; 1000 + n].into_boxed_slice())
}

fn location(c: &prof_core::Capture, name: &str) -> Option<LocationId> {
    let i = c.locations().iter().position(|l| l.name == name)?;
    Some(LocationId::from_raw(u32::try_from(i + 1).ok()?))
}

#[test]
fn leak_stack_is_named_and_symbolization_is_quiet() {
    let p = Profiler::new();
    p.set_enabled(true);
    let p = install(p).expect("install");
    // Сценарий — на потоке, созданном после установки (см. `quiet.rs`).
    std::thread::Builder::new()
        .name("symbols-memory".into())
        .spawn(move || scenario(&p))
        .expect("поток")
        .join()
        .expect("без паники");
}

fn scenario(p: &Profiler) {
    let mut coll = Collector::new(p.clone());
    let _ = coll.update();
    {
        let _z = profile_scope!("leaky");
        for n in 0..4 {
            black_box(leak_here(n));
        }
    }
    let _ = coll.update();
    let _ = coll.update();
    let shown = coll.capture().clone();
    let leaky = location(&shown, "leaky").expect("зона leaky");
    let stack = shown
        .mem()
        .events()
        .iter()
        .find(|e| e.callsite == leaky && e.is_alloc() && e.size >= 1000)
        .map(|e| e.stack)
        .expect("выделение утечки");
    assert_ne!(stack, 0, "стек выделения записан");

    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let theme = ProfTheme::dark();
    let rig = Rig::new([1600.0, 1000.0]);
    let sym = Arc::new(ProfSymbols::new(SymbolConfig::new()).expect("символы"));
    let mut st = ProfState::new();
    st.set_symbols(Some(Arc::clone(&sym)));
    st.set_view(ProfView::Memory);
    // Группа утечек этого стека (как переход из «Выводов»).
    st.show_memory_stack(stack);
    let id = Id::unique("prof");

    // Описание источника стенда создаётся первым кадром — вне зоны `panel`:
    // это выделения теста, а не панели.
    let _ = rig.frame(vec![], |ui| {
        let _ = common::show_id(ui, id, &shown, &cfg, &theme, &mut st);
    });
    let frame = |st: &mut ProfState, events: Vec<egui::Event>| {
        rig.frame(events, |ui| {
            let _z = profile_scope!("panel");
            let _ = common::show_id(ui, id, &shown, &cfg, &theme, st);
        })
    };
    // Прогрев: счётчики — после первых кадров (см. `quiet.rs`).
    let _ = frame(&mut st, vec![]);
    let _ = coll.update();
    let before = coll.capture().mem().integrity();
    // Кадры, пока символы и фоновые расчёты не досчитаны и панель не
    // затихла.
    let settle = |st: &mut ProfState| {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            sym.wait_idle();
            let out = frame(st, vec![]);
            let idle = !st.analysis_busy() && st.analysis_quiescent() && sym.pending() == 0;
            if idle && out.repaint_delay() != Duration::ZERO {
                return out;
            }
            assert!(Instant::now() < deadline, "панель не затихает");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let out = settle(&mut st);
    assert_eq!(st.memory_tab(), MemoryTab::Leaks);
    assert_eq!(st.selected_memory_leak_stack(), Some(stack));

    // Копия стека группы — с именами функций и файлами.
    let copy = out
        .text_hits()
        .into_iter()
        .rfind(|h| h.text == theme.strings.copy_stack.as_ref())
        .expect("кнопка копирования");
    let at = copy.pos + copy.galley.rect.center().to_vec2();
    let _ = frame(&mut st, common::hover(at));
    let out = frame(&mut st, ev::click(at, Modifiers::NONE));
    let copied = out.copied_text().expect("стек скопирован");
    assert!(
        copied.contains("::leak_here (") && copied.contains("symbols_memory.rs:"),
        "копия стека: {copied}"
    );

    // Дерево стеков: путь стека раскрыт, кадр утечки — именем.
    st.show_memory_stack_in_tree(stack);
    let out = settle(&mut st);
    assert!(
        out.texts()
            .iter()
            .any(|t| t.contains("::leak_here (symbols_memory.rs:")),
        "дерево стеков: {:?}",
        out.texts()
    );

    // Служебные кадры в дереве снизу вверх (корни — место выделения)
    // спрятаны; переключатель — без пересимволизации. (Стек `prof_alloc`
    // здесь начинается уже с `alloc::alloc`: захват пропускает свои кадры
    // и шимы аллокатора, — срез дерева проверяет модульный тест.)
    let internal = |t: &str| {
        let t = t.trim_start_matches('<');
        t.starts_with("prof_alloc::") || t.starts_with("prof_core::") || t.starts_with("__rust_")
    };
    st.set_memory_stacks_bottom_up(true);
    let out = settle(&mut st);
    assert!(
        !out.texts().iter().any(|t| internal(t)),
        "служебные кадры в дереве: {:?}",
        out.texts()
    );
    let generation = sym.generation();
    st.set_show_internal_frames(true);
    let _ = frame(&mut st, vec![]);
    st.set_show_internal_frames(false);
    let _ = frame(&mut st, vec![]);
    assert_eq!(sym.generation(), generation, "без пересимволизации");

    // Тишина: символизация и кадры панели не пишут выделений программы.
    let _ = coll.update();
    let _ = coll.update();
    let c = coll.capture();
    let panel = location(c, "panel").expect("зона panel");
    let m = c.mem();
    let in_panel = m
        .events()
        .iter()
        .filter(|e| e.callsite == panel && e.is_alloc())
        .count();
    assert_eq!(in_panel, 0, "кадр панели с символами пишет выделения");
    for lane in c.lanes() {
        assert_ne!(lane.name(), "prof-symbols", "поток символов записан");
    }
    assert!(m.events().iter().all(|e| {
        c.lane(e.thread)
            .is_none_or(|l| l.name() != "prof-symbols" && l.name() != "egui-prof-jobs")
    }));
    let after = m.integrity();
    assert_eq!(
        (after.unknown_frees - before.unknown_frees)
            + (after.pre_start_frees - before.pre_start_frees),
        0,
        "освобождения без выделения: {after:?}"
    );
}
