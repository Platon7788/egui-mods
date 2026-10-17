//! Просьбы PROF-1 (VectRE): слот приложения в карточке источника, кнопка
//! «Включить учёт памяти», итог фоновых операций в карточке, подпись
//! живого источника. Встроенная команда IDE — юнит-тесты в `ide.rs` и
//! `panel.rs`.

mod common;

use std::time::Duration;

use common::{Slots, manual, zone};
use egui::Id;
use egui_prof::{
    InvestigationQuestion, ProfConfig, ProfEvents, ProfPanel, ProfState, ProfTheme, ProfWorkspace,
    SourceInfo, SourceKind, prof_workspace,
};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::{Capture, LiveCollector};

fn english_panel(name: &'static str) -> ProfPanel {
    let p = manual();
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    let mut s = Slots::default();
    zone(&p, &mut s, "work", 1_000_000);
    live.flush();
    ProfPanel::new(Id::unique(name))
        .with_live(live)
        .with_theme(ProfTheme::dark().english())
}

fn hit(out: &FrameOutput, text: &str) -> egui_test_rig::TextHit {
    out.text_hits()
        .into_iter()
        .find(|h| h.text == text)
        .unwrap_or_else(|| panic!("нет надписи {text:?}: {:?}", out.texts()))
}

/// Цвет текста секции (`RichText::color`), а не запасной цвет галлеи.
fn ink(h: &egui_test_rig::TextHit) -> egui::Color32 {
    h.galley.job.sections[0].format.color
}

fn center(h: &egui_test_rig::TextHit) -> egui::Pos2 {
    h.pos + h.galley.mesh_bounds.center().to_vec2()
}

#[test]
fn app_slot_sits_in_the_source_card_row_of_pause() {
    let rig = Rig::new([1100.0, 800.0]);
    let mut panel = english_panel("slot");
    let mut calls = 0;
    let out = rig.frame(vec![], |ui| {
        let _ = panel.show_with(ui, |ui| {
            calls += 1;
            ui.label("app-owned");
        });
    });
    assert_eq!(calls, 1);
    let pause = hit(&out, "Pause receiving");
    let slot = hit(&out, "app-owned");
    assert!(
        (pause.pos.y - slot.pos.y).abs() < 4.0,
        "слот в одной строке с «Пауза»: {pause:?} vs {slot:?}"
    );
    // `show` — без слота, ничего лишнего.
    let out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    assert!(!out.has_text("app-owned"));
}

fn memory_workspace(caps: bool) -> (ProfWorkspace, ProfState) {
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    let mut source = SourceInfo::new("live", "test", SourceKind::Live);
    source.capabilities.memory_accounting = caps;
    workspace.set_source(source);
    workspace.set_question(InvestigationQuestion::Memory, &mut state);
    (workspace, state)
}

fn frame_ws(
    rig: &Rig,
    input: Vec<egui::Event>,
    cap: &Capture,
    ws: &mut ProfWorkspace,
    st: &mut ProfState,
) -> (FrameOutput, ProfEvents) {
    let theme = ProfTheme::dark().english();
    let mut events = None;
    let out = rig.frame(input, |ui| {
        events = Some(prof_workspace(
            ui,
            Id::unique("ws"),
            cap,
            &ProfConfig::default(),
            &theme,
            st,
            ws,
            None,
        ));
    });
    (out, events.unwrap())
}

#[test]
fn enable_memory_button_needs_capability_and_empty_memory() {
    let rig = Rig::new([1100.0, 800.0]);
    let empty = Capture::new();
    // Без полномочия (по умолчанию) кнопки нет.
    let (mut ws, mut st) = memory_workspace(false);
    let (out, ev) = frame_ws(&rig, vec![], &empty, &mut ws, &mut st);
    assert!(!out.has_text("Enable memory accounting"));
    assert!(!ev.memory_accounting_requested);
    // С событиями памяти кнопки нет, даже с полномочием.
    let with_mem = synth_capture(&SynthConfig {
        frames: 5,
        memory: true,
        ..SynthConfig::default()
    });
    let (mut ws, mut st) = memory_workspace(true);
    let (out, _) = frame_ws(&rig, vec![], &with_mem, &mut ws, &mut st);
    assert!(!out.has_text("Enable memory accounting"));
    // Без событий памяти и с полномочием — кнопка; клик — событие.
    let (out, ev) = frame_ws(&rig, vec![], &empty, &mut ws, &mut st);
    assert!(!ev.memory_accounting_requested);
    let at = center(&hit(&out, "Enable memory accounting"));
    let (_, ev) = frame_ws(
        &rig,
        ev::click(at, egui::Modifiers::NONE),
        &empty,
        &mut ws,
        &mut st,
    );
    assert!(ev.memory_accounting_requested);
    // Русская строка.
    let theme = ProfTheme::dark();
    assert_eq!(
        theme.strings.workspace_enable_memory,
        "Включить учёт памяти"
    );
}

#[test]
fn io_result_is_shown_in_the_card_until_dismissed_without_timers() {
    let rig = Rig::new([1100.0, 800.0]);
    let mut panel = english_panel("notice");
    let show = |panel: &mut ProfPanel| rig.frame(vec![], |ui| drop(panel.show(ui)));
    let _ = show(&mut panel);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("egui-prof-notice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prof = dir.join("n.prof");
    let wait_io = |panel: &mut ProfPanel| {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while !rig.ctx().has_requested_repaint() {
            assert!(std::time::Instant::now() < deadline, "итог не пришёл");
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut got = 0;
        let mut out = None;
        while got == 0 {
            let mut n = 0;
            out = Some(rig.frame(vec![], |ui| n = panel.show(ui).io.len()));
            got += n;
        }
        out.unwrap()
    };

    panel.save_to(&prof).unwrap();
    let out = wait_io(&mut panel);
    // Кадр, съевший итог, заказывает следующий сам (карточка видна без
    // движения мыши); дальше простой — без заказов.
    assert_eq!(out.repaint_delay(), Duration::ZERO);
    let notice = panel.workspace.notice().expect("итог сохранён");
    assert!(!notice.error);
    assert!(notice.text.starts_with("Saved: "), "{}", notice.text);
    assert!(notice.text.contains("n.prof"));
    let out = show(&mut panel);
    let muted = out
        .text_hits()
        .into_iter()
        .find(|h| h.text.starts_with("Saved: "))
        .map(|h| ink(&h))
        .expect("итог в карточке");
    // Событийность: без таймера, итог не гаснет сам и кадров не заказывает.
    let mut out = out;
    for n in 0.. {
        assert!(n < 30, "итог крутит кадры: {:?}", out.repaint_delay());
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        out = show(&mut panel);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX);
    assert!(out.texts().iter().any(|t| t.starts_with("Saved: ")));

    // Ошибка — акцентом, с путём; следующая операция заменяет итог.
    panel.load_baseline(dir.join("missing.prof")).unwrap();
    let _ = wait_io(&mut panel);
    let notice = panel.workspace.notice().unwrap();
    assert!(notice.error);
    assert!(notice.text.starts_with("Error: "));
    assert!(notice.text.contains("missing.prof"));
    let out = show(&mut panel);
    let err = out
        .text_hits()
        .into_iter()
        .find(|h| h.text.starts_with("Error: "))
        .unwrap();
    assert_ne!(ink(&err), muted, "ошибка — акцентом, успех — приглушённо");

    // «Скрыть» убирает итог.
    let at = center(&hit(&out, "Dismiss"));
    let _ = rig.frame(ev::click(at, egui::Modifiers::NONE), |ui| {
        drop(panel.show(ui));
    });
    assert!(panel.workspace.notice().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn source_label_survives_with_live_in_either_order_and_keeps_session() {
    let mk = || manual();
    let id = Id::unique("label");
    let live = || LiveCollector::new(mk()).expect("поток приёма");
    let a = ProfPanel::new(id).with_live(live());
    let session = a.workspace.source().id;
    let a = a.with_source_label("VectRE 1.0");
    assert_eq!(a.workspace.source().id, session, "тот же id сессии");
    assert_eq!(a.workspace.source().label, "VectRE 1.0");
    // Подпись раньше источника — не теряется.
    let b = ProfPanel::new(id)
        .with_source_label("early")
        .with_live(live());
    assert_eq!(b.workspace.source().label, "early");
    // Видна в карточке.
    let rig = Rig::new([1100.0, 800.0]);
    let mut a = a.with_theme(ProfTheme::dark().english());
    let out = rig.frame(vec![], |ui| drop(a.show(ui)));
    assert!(out.texts().iter().any(|t| t.contains("VectRE 1.0")));
    // Панель без источника тоже держит подпись.
    let mut c = ProfPanel::new(id).with_source_label("none-src");
    let _ = rig.frame(vec![], |ui| drop(c.show(ui)));
    assert_eq!(c.workspace.source().label, "none-src");
}

/// Ждёт итог(и) фоновых операций панели: событийно, без опроса кадров.
fn wait_io_n(rig: &Rig, panel: &mut ProfPanel, want: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut got = 0;
    while got < want {
        while !rig.ctx().has_requested_repaint() {
            assert!(std::time::Instant::now() < deadline, "итог не пришёл");
            std::thread::sleep(Duration::from_millis(2));
        }
        rig.frame(vec![], |ui| got += panel.show(ui).io.len());
    }
}

#[test]
fn notice_lifecycle_keeps_results_and_shows_loaded_only_when_applied() {
    let rig = Rig::new([1100.0, 800.0]);
    let mut panel = english_panel("lifecycle");
    let _ = rig.frame(vec![], |ui| drop(panel.show(ui)));
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("egui-prof-lifecycle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.prof"), dir.join("b.prof"));
    panel.save_to(&a).unwrap();
    panel.save_to(&b).unwrap();
    wait_io_n(&rig, &mut panel, 2);
    assert!(
        panel
            .workspace
            .notice()
            .unwrap()
            .text
            .starts_with("Saved: ")
    );

    // Вытесненная новой загрузка итога не даёт и чужой итог не стирает:
    // «База загружена» — только про применённую базу (b).
    panel.load_baseline(&a).unwrap();
    panel.load_baseline(&b).unwrap();
    wait_io_n(&rig, &mut panel, 2);
    let n = panel.workspace.notice().unwrap();
    assert!(!n.error);
    assert!(n.text.starts_with("Baseline loaded: "), "{}", n.text);
    assert!(n.text.contains("b.prof"), "{}", n.text);

    // Загрузка из прошлой сессии: карточка новой сессии пуста и остаётся.
    panel.load_baseline(&a).unwrap();
    panel
        .workspace
        .set_source(SourceInfo::new("other", "other", SourceKind::Live));
    wait_io_n(&rig, &mut panel, 1);
    assert!(panel.workspace.notice().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
