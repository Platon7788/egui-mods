//! Общие помощники тестов: запись синтетических захватов ручными часами
//! и кадр панели на стенде `egui-test-rig`.

#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;

use egui::{Event, Id, Modifiers, Pos2, Ui};
use egui_prof::{
    ProfConfig, ProfEvents, ProfState, ProfTheme, ProfWorkspace, SourceInfo, SourceKind,
    prof_workspace,
};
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

thread_local! {
    /// Организация исследования теста: живая (`cfg.live`) и файловая —
    /// отдельные источники (`prof_workspace` для не-живого источника
    /// принудительно снимает `live`).
    static WORKSPACES: RefCell<[Option<ProfWorkspace>; 2]> = const { RefCell::new([None, None]) };
}

/// Кадр панели (`prof_workspace`) с источником по `cfg.live`: живой
/// (`SourceKind::Live`, в процессе) или файл. Один `ProfWorkspace` на поток
/// теста и вид источника.
pub fn show(ui: &mut Ui, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> ProfEvents {
    show_themed(ui, cap, cfg, &ProfTheme::dark(), st)
}

/// [`show`] с темой теста.
pub fn show_themed(
    ui: &mut Ui,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
) -> ProfEvents {
    show_id(ui, Id::unique("prof"), cap, cfg, theme, st)
}

/// [`show_themed`] с явным `id` панели (несколько панелей на экране).
pub fn show_id(
    ui: &mut Ui,
    id: Id,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
) -> ProfEvents {
    WORKSPACES.with(|cell| {
        let mut all = cell.borrow_mut();
        let slot = usize::from(cfg.live);
        let ws = all[slot].get_or_insert_with(|| {
            let kind = if cfg.live {
                SourceKind::Live
            } else {
                SourceKind::File
            };
            let mut info = SourceInfo::new(("test", slot), "test", kind);
            info.capabilities.in_process = cfg.live;
            let mut ws = ProfWorkspace::default();
            ws.set_source(info);
            ws
        });
        prof_workspace(ui, id, cap, cfg, theme, st, ws, None)
    })
}

/// Кадр панели во весь экран стенда.
pub fn frame(
    rig: &Rig,
    events: Vec<Event>,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
) -> (FrameOutput, ProfEvents) {
    // Стенд ждёт затишья при стоящих часах (`settle`): стоковая подсветка
    // egui 0.38 по часам ввода иначе не затихла бы (см. `Rig::set_instant_animations`).
    rig.set_instant_animations();
    let theme = ProfTheme::dark();
    let mut ev = ProfEvents::default();
    let out = rig.frame(events, |ui: &mut Ui| {
        ev = show_themed(ui, cap, cfg, &theme, st);
    });
    (out, ev)
}

/// Раскрыть блок навигации карточки (камера `−` `+`, поиск, потоки,
/// флажки): в свёрнутом виде его элементов нет. Клик по заголовку блока —
/// фокус остаётся у вида (Ctrl+F увёл бы его в поле поиска).
pub fn open_navigation(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) {
    let title = ProfTheme::dark().strings.workspace_navigation.to_string();
    let (out, _) = frame(rig, vec![], cap, cfg, st);
    let hit = out
        .find_text(&title)
        .unwrap_or_else(|| panic!("заголовок блока навигации: {:?}", out.texts()));
    let at = hit.pos + hit.galley.size() / 2.0;
    let _ = frame(rig, hover(at), cap, cfg, st);
    let _ = frame(
        rig,
        egui_test_rig::ev::click(at, Modifiers::NONE),
        cap,
        cfg,
        st,
    );
    // Раскрытие анимировано по часам стенда: дать ему закончиться (иначе
    // ожидание фона при замороженных часах видело бы вечную анимацию).
    for _ in 0..30 {
        let _ = frame(rig, vec![Event::PointerGone], cap, cfg, st);
    }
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
    let mut out = finish(rig, cap, cfg, st);
    while st.analysis_busy()
        || !st.analysis_quiescent()
        || out.repaint_delay() == std::time::Duration::ZERO
    {
        if st.is_animating() {
            // Анимация камеры идёт по часам стенда (кадры с шагом).
            out = finish(rig, cap, cfg, st);
            continue;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "фоновый расчёт завис или панель не затихает: delay={:?}, causes={:?}, view={:?}, busy={}, quiescent={}, error={:?}, result={:?}",
            out.repaint_delay(),
            rig.ctx().repaint_causes(),
            st.view(),
            st.analysis_busy(),
            st.analysis_quiescent(),
            st.analysis_error(st.view()),
            st.analysis_result_context(st.view())
        );
        if st.analysis_busy() || !st.analysis_quiescent() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        out = still_frame(rig, cap, cfg, st);
    }
    out
}

/// Затишье панели после принятия фоновых результатов, а не только отсутствие
/// немедленной перерисовки до завершения worker. После quiescent потребляем
/// отложенные события по часам стенда, до полного idle (Duration::MAX).
/// Пока worker работает, часы стоят. Collector проходит panel.show.
pub fn settle_panel(rig: &Rig, panel: &mut egui_prof::ProfPanel) -> FrameOutput {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut out = rig.frame_dt(0.0, vec![], |ui| {
        let _ = panel.show(ui);
    });
    while panel.state.analysis_busy()
        || !panel.state.analysis_quiescent()
        || panel.state.is_animating()
        || out.repaint_delay() != std::time::Duration::MAX
    {
        assert!(
            std::time::Instant::now() < deadline,
            "панель не приняла фоновые данные: delay={:?}, busy={}, quiescent={}, error={:?}, result={:?}",
            out.repaint_delay(),
            panel.state.analysis_busy(),
            panel.state.analysis_quiescent(),
            panel.state.analysis_error(panel.state.view()),
            panel.state.analysis_result_context(panel.state.view())
        );
        let working = panel.state.analysis_busy() || !panel.state.analysis_quiescent();
        if working {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let dt = if working {
            0.0
        } else if panel.state.is_animating() {
            1.0 / 60.0
        } else if out.repaint_delay() != std::time::Duration::MAX {
            out.repaint_delay().as_secs_f64().max(1.0 / 60.0)
        } else {
            0.0
        };
        out = rig.frame_dt(dt, vec![], |ui| {
            let _ = panel.show(ui);
        });
    }
    out
}

/// Кадры с шагом часов, пока камера окна или полосы кадров анимируется
/// (переход, масштаб, бросок); вывод последнего. Анимация конечна —
/// иначе тест падает.
pub fn finish(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    let mut out = frame(rig, vec![], cap, cfg, st).0;
    for _ in 0..240 {
        if !st.is_animating() {
            return out;
        }
        out = frame(rig, vec![], cap, cfg, st).0;
    }
    panic!("анимация камеры не кончилась за 240 кадров");
}

/// Кадр без шага часов (ожидание рабочего потока — не время панели).
pub fn still_frame(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    rig.set_instant_animations();
    let theme = ProfTheme::dark();
    rig.frame_dt(0.0, vec![], |ui: &mut Ui| {
        let _ = show_themed(ui, cap, cfg, &theme, st);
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

/// Живая запись на ручных часах: кадр 16 мс = frame { work 10 ms }
/// (`frames` — записать и слить в коллектор).
pub struct Live {
    pub p: Profiler,
    pub c: Collector,
    pub s: Slots,
}

impl Default for Live {
    fn default() -> Self {
        Self::new()
    }
}

impl Live {
    pub fn new() -> Self {
        let p = manual();
        let c = Collector::new(p.clone());
        Self {
            p,
            c,
            s: Slots::default(),
        }
    }

    /// `n` кадров по 16 мс.
    pub fn frames(&mut self, n: usize) {
        let ms = 1_000_000;
        for _ in 0..n {
            let f = self.s.id("frame");
            let w = self.s.id("work");
            self.p.frame(f);
            {
                let _g = self.p.zone_id(f);
                self.p.advance(ms);
                {
                    let _w = self.p.zone_id(w);
                    self.p.advance(10 * ms);
                }
                self.p.advance(5 * ms);
            }
        }
        self.p.frame(self.s.id("frame"));
        let _ = self.c.update();
    }

    pub fn cap(&self) -> &Capture {
        self.c.capture()
    }
}
