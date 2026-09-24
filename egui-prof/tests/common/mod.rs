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
