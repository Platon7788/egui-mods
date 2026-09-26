//! Общие помощники тестов: запись синтетических захватов ручными часами
//! и кадр панели на стенде `egui-test-rig`.

#![allow(dead_code)]

use std::collections::HashMap;

use egui::{Event, Id, Modifiers, Pos2, Ui};
use egui_prof::{ProfConfig, ProfEvents, ProfState, ProfTheme, prof_view};
use egui_test_rig::{FrameOutput, Rig};
use prof_core::{Capture, Collector, Location, LocationId, LocationSlot, Profiler};

/// Профайлер с ручными часами, запись включена.
pub fn manual() -> Profiler {
    let p = Profiler::manual();
    p.set_enabled(true);
    p
}

/// Колсайты по имени (один слот на имя — один `LocationId`).
#[derive(Default)]
pub struct Slots {
    map: HashMap<&'static str, Box<LocationSlot>>,
}

impl Slots {
    pub fn slot(&mut self, name: &'static str) -> &LocationSlot {
        self.map
            .entry(name)
            .or_insert_with(|| Box::new(LocationSlot::new()))
    }

    /// Id колсайта (интернирует при первом обращении).
    pub fn id(&mut self, name: &'static str) -> LocationId {
        self.slot(name)
            .get_or_intern(|| Location::new(name, "tests/view.rs", 1, "tests"))
    }
}

/// Закрытая зона длиной `ns`.
pub fn zone(p: &Profiler, slots: &mut Slots, name: &'static str, ns: u64) {
    let id = slots.id(name);
    let _g = p.zone_id(id);
    p.advance(ns);
}

/// Зона с вложенными детьми: `children` — `(имя, длительность)`, между
/// ними по `gap` нс.
pub fn nest(
    p: &Profiler,
    slots: &mut Slots,
    name: &'static str,
    children: &[(&'static str, u64)],
    gap: u64,
) {
    let id = slots.id(name);
    let _g = p.zone_id(id);
    p.advance(gap);
    for &(c, ns) in children {
        zone(p, slots, c, ns);
        p.advance(gap);
    }
}

/// Кадр панели во весь экран стенда.
pub fn frame(
    rig: &Rig,
    events: Vec<Event>,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
) -> (FrameOutput, ProfEvents) {
    let theme = ProfTheme::dark();
    let mut ev = ProfEvents::default();
    let out = rig.frame(events, |ui: &mut Ui| {
        ev = prof_view(ui, Id::new("prof"), cap, cfg, &theme, st);
    });
    (out, ev)
}

/// Кадры, пока фоновые расчёты не досчитаны и их пробуждения не
/// поглощены: результат принят, и кадр больше не просит немедленной
/// перерисовки. `request_repaint` egui отдаёт **два** кадра (второй — на
/// случай запоздалого ответа), поэтому одного «поглощающего» кадра после
/// `analysis_quiescent` мало: пробуждение рабочего потока, пришедшее
/// между кадрами, оставляло следующему кадру задержку 0 (флак «будильник
/// 0ns»). Часы стенда на время ожидания стоят: сколько кадров уйдёт на
/// ожидание рабочего потока, зависит от загрузки машины, и шаг часов на
/// каждом из них уводил бы «сейчас» к концу троттлинга (остаток ≈ 0 —
/// будильник 0 нс или внезапный пересчёт). Возвращает последний кадр —
/// в простое или с будильником троттлинга (задержка > 0).
pub fn settle(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut out = frame(rig, vec![], cap, cfg, st).0;
    while st.analysis_busy()
        || !st.analysis_quiescent()
        || out.repaint_delay() == std::time::Duration::ZERO
    {
        assert!(
            std::time::Instant::now() < deadline,
            "фоновый расчёт завис или панель не затихает: {:?}",
            out.repaint_delay()
        );
        if st.analysis_busy() || !st.analysis_quiescent() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        out = still_frame(rig, cap, cfg, st);
    }
    out
}

/// Кадр без шага часов (ожидание рабочего потока — не время панели).
pub fn still_frame(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    let theme = ProfTheme::dark();
    rig.frame_dt(0.0, vec![], |ui: &mut Ui| {
        let _ = prof_view(ui, Id::new("prof"), cap, cfg, &theme, st);
    })
}

/// Слить профайлер в новый коллектор.
pub fn collect(p: &Profiler) -> Collector {
    let mut c = Collector::new(p.clone());
    let _ = c.update();
    c
}

/// Наведение мыши.
pub fn hover(p: Pos2) -> Vec<Event> {
    vec![Event::PointerMoved(p)]
}

/// Ctrl (Command) — модификатор масштаба egui.
pub fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    }
}
