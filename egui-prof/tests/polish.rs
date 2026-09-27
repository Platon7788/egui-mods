//! Полировка (аудит UI, этап 4): графики на огибающей ядра (пик виден при
//! любом сдвиге и масштабе, линия — одна `PathShape`, значение под
//! курсором), длительность в подписи зоны, плотность строк, скругление
//! зон, анимация высоты дорожек (событийно), порядок дорожек (API, меню,
//! перетаскивание заголовка), колесо над заголовком, Shift+Z, Ctrl+F,
//! «Найти зону в выделении», оси гистограмм, ручки окна на полосе кадров.

mod common;

use std::time::Duration;

use common::{Live, Slots, collect, finish, frame, hover, manual, nest, settle, zone};
use egui::epaint::Shape;
use egui::{Color32, Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_prof::{
    Density, PlotScale, ProfConfig, ProfEvents, ProfState, ProfTheme, ProfView, ViewScope,
    prof_view,
};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::{Capture, TimeRange};

const MS: u64 = 1_000_000;
const US: u64 = 1_000;

fn file_cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

/// Кадр панели с заданной темой.
fn frame_themed(
    rig: &Rig,
    events: Vec<Event>,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
) -> (FrameOutput, ProfEvents) {
    let mut ev = ProfEvents::default();
    let out = rig.frame(events, |ui| {
        ev = prof_view(ui, Id::new("prof"), cap, cfg, theme, st);
    });
    (out, ev)
}

fn key(k: Key, m: Modifiers) -> Vec<Event> {
    let mut v = vec![Event::ModifiersChanged(m)];
    v.extend(ev::key(k, m));
    v.push(Event::ModifiersChanged(Modifiers::NONE));
    v
}

/// Перетаскивание основной кнопкой (20 шагов).
fn drag(rig: &Rig, from: Pos2, to: Pos2, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) {
    let _ = frame(
        rig,
        vec![
            Event::PointerMoved(from),
            ev::pointer_button(from, PointerButton::Primary, true, Modifiers::NONE),
        ],
        cap,
        cfg,
        st,
    );
    for i in 1..=20 {
        let p = from + (to - from) * (i as f32 / 20.0);
        let _ = frame(rig, vec![Event::PointerMoved(p)], cap, cfg, st);
    }
    let _ = frame(
        rig,
        vec![ev::pointer_button(
            to,
            PointerButton::Primary,
            false,
            Modifiers::NONE,
        )],
        cap,
        cfg,
        st,
    );
}

// ── Графики на огибающей ────────────────────────────────────────────────

/// Пила 0…99 с шагом 1 мкс и одиночным пиком 1e6 (одна точка).
fn saw_capture(n: u64, spike: u64) -> (Capture, u64) {
    let p = manual();
    let mut s = Slots::default();
    let id = s.id("saw");
    let mut c = prof_core::Collector::new(p.clone());
    for i in 0..n {
        p.plot(id, if i == spike { 1e6 } else { (i % 100) as f64 });
        p.advance(US);
        // Кольцо потока не переполняется: слив по ходу.
        if i % 2048 == 0 {
            let _ = c.update();
        }
    }
    let _ = c.update();
    let cap = c.capture().clone();
    assert_eq!(cap.series()[0].points().len() as u64, n, "все точки");
    let t = cap.series()[0].points()[spike as usize].0;
    (cap, t)
}

/// Прямоугольник дорожки графика по его заголовку.
fn plot_rect(out: &FrameOutput, name: &str, cfg: &ProfConfig, st: &ProfState) -> Rect {
    let h = out
        .text_hits()
        .into_iter()
        .find(|h| h.text == name && st.timeline_rect().contains(h.pos))
        .expect("заголовок графика");
    let body = st.timeline_rect();
    Rect::from_min_size(
        pos2(body.left(), h.pos.y - 2.0),
        vec2(body.width(), cfg.plot_h),
    )
}

/// Геометрия цвета линии в прямоугольнике: верх (наименьший y) вершин
/// сеток и точек путей и число путей этого цвета.
fn line_geometry(out: &FrameOutput, color: Color32, r: Rect) -> (f32, usize) {
    let mut top = f32::INFINITY;
    let mut paths = 0;
    for s in out.flat() {
        match s {
            Shape::Mesh(m) => {
                for v in &m.vertices {
                    if v.color == color && r.contains(v.pos) {
                        top = top.min(v.pos.y);
                    }
                }
            }
            Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(color) => {
                paths += 1;
                for q in &p.points {
                    if r.contains(*q) {
                        top = top.min(q.y);
                    }
                }
            }
            _ => {}
        }
    }
    (top, paths)
}

/// Пик в одну точку на плотном графике виден при любом сдвиге окна на
/// долю корзины и при любом масштабе (верх геометрии линии — у верха
/// шкалы ± 0.75 px), положение пика по y не мерцает между сдвигами; линия
/// — одна `PathShape`; корзин — `O(пикселей)`, не число точек.
#[test]
fn plot_peak_is_visible_at_any_shift_and_scale_and_the_line_is_one_path() {
    let (cap, spike_t) = saw_capture(200_000, 123_457);
    let cfg = ProfConfig {
        plot_scale: PlotScale::Fixed(0.0, 1e6),
        ..file_cfg()
    };
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    for span in [300 * US, 20 * MS, 190 * MS] {
        let mut tops = Vec::new();
        for k in 0..24u64 {
            // Сдвиги на доли корзины (корзина ≥ окно / ширина).
            let start = spike_t - span / 2 + k * span / 997;
            st.set_window(TimeRange::new(start, start + span));
            let (out, _) = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
            let r = plot_rect(&out, "saw", &cfg, &st);
            let (top, paths) = line_geometry(&out, theme.plot_line, r);
            assert_eq!(paths, 1, "линия — одна PathShape");
            let peak_y = r.top() + 3.0;
            assert!(
                (top - peak_y).abs() <= 0.76,
                "окно {span} сдвиг {k}: пик нарисован на {top}, ждём {peak_y}"
            );
            tops.push(top);
            let width = st.timeline_rect().width().ceil() as usize;
            assert!(st.debug().plot_buckets <= width + 3);
        }
        assert!(
            tops.windows(2).all(|w| w[0] == w[1]),
            "окно {span}: пик по y не мерцает: {tops:?}"
        );
    }
}

/// Значение под курсором: точка на линии; шкала дорожки — из меню
/// (`set_plot_scale`), прежняя «по всей истории» — одним полем.
#[test]
fn plot_hover_marks_the_value_and_scale_is_per_lane() {
    let (cap, spike_t) = saw_capture(20_000, 10_000);
    let cfg = file_cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(spike_t + 100 * US, spike_t + 900 * US));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let r = plot_rect(&out, "saw", &cfg, &st);
    // По окну: пик вне окна — шкала до 100.
    assert!(!out.has_text("1000000"));
    let (out, _) = frame(&rig, hover(r.center()), &cap, &cfg, &mut st);
    let dots = out
        .flat()
        .into_iter()
        .filter(
            |s| matches!(s, Shape::Circle(c) if c.fill == theme.plot_line && r.contains(c.center)),
        )
        .count();
    assert_eq!(dots, 1, "точка значения под курсором");
    // Шкала этой дорожки — по всей истории.
    st.set_plot_scale(0, Some(PlotScale::History));
    assert_eq!(st.plot_scale_of(0, &cfg), PlotScale::History);
    let (out, _) = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
    assert!(out.has_text("1000000"), "{:?}", out.texts());
    st.set_plot_scale(0, None);
    assert_eq!(st.plot_scale_of(0, &cfg), PlotScale::Window);
}

// ── Подписи зон, плотность, скругление ─────────────────────────────────

/// Один поток: зона `name` 1 мс.
fn one_zone(name: &'static str) -> Capture {
    let p = manual();
    let mut s = Slots::default();
    p.advance(MS);
    zone(&p, &mut s, name, MS);
    p.advance(MS);
    collect(&p).capture().clone()
}

/// Окно, в котором единственная зона (1 мс) шириной `px`.
fn window_for(cap: &Capture, st: &ProfState, px: f32) -> TimeRange {
    let a = cap
        .lanes()
        .next()
        .unwrap()
        .zones(0)
        .get(0)
        .unwrap()
        .start_ns;
    let span = (MS as f64 * f64::from(st.timeline_rect().width()) / f64::from(px)) as u64;
    let s = a.saturating_sub(span / 10);
    TimeRange::new(s, s + span)
}

/// Подпись зоны шириной ≥ 120 px — имя и длительность (короткое имя);
/// уже — только имя (в 60 px — с многоточием); граница — ровно «имя +
/// зазор + длительность»; `zone_duration_labels: false` — прежнее.
#[test]
fn zone_label_shows_duration_when_it_fits() {
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 600.0]);
    let render = |cap: &Capture, st: &mut ProfState, px: f32, cfg: &ProfConfig| {
        st.set_window(window_for(cap, st, px));
        frame(&rig, vec![Event::PointerGone], cap, cfg, st).0
    };
    // Приёмка аудита: короткое имя.
    let cap = one_zone("physics");
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let out = render(&cap, &mut st, 120.0, &cfg);
    assert!(
        out.has_text("physics") && out.has_text("1.00 ms"),
        "{:?}",
        out.texts()
    );
    assert_eq!(st.debug().duration_labels, 1);
    // Длинное имя: граница по ширинам галлей.
    let cap = one_zone("update_world_physics");
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let out = render(&cap, &mut st, 600.0, &cfg);
    let name_w = out
        .find_text("update_world_physics")
        .unwrap()
        .galley
        .size()
        .x;
    let dur_w = out
        .find_text("1.00 ms")
        .expect("длительность")
        .galley
        .size()
        .x;
    // Ширина зоны минус волосяной зазор и поля подписи.
    let need = name_w + 6.0 + dur_w + 2.0 * 3.0 + 1.0;
    let out = render(&cap, &mut st, need + 3.0, &cfg);
    assert!(out.has_text("1.00 ms"), "{need} px: {:?}", out.texts());
    let out = render(&cap, &mut st, need - 8.0, &cfg);
    assert!(!out.has_text("1.00 ms"), "уже — без длительности");
    assert!(!out.find_text("update_world_physics").unwrap().galley.elided);
    let out = render(&cap, &mut st, 60.0, &cfg);
    assert!(!out.has_text("1.00 ms"));
    let name = out.find_text("update_world_physics").expect("имя");
    assert!(name.galley.elided, "60 px — имя с многоточием");
    let old = ProfConfig {
        zone_duration_labels: false,
        ..file_cfg()
    };
    let out = render(&cap, &mut st, 600.0, &old);
    assert!(out.has_text("update_world_physics") && !out.has_text("1.00 ms"));
}

/// Два потока: глубина 2 у первого.
fn two_lanes() -> (Capture, u32, u32) {
    let p = manual();
    let p1 = p.clone();
    let t1 = std::thread::spawn(move || {
        let mut s = Slots::default();
        nest(&p1, &mut s, "outer", &[("inner", MS)], 1000);
        prof_core::current_thread_id()
    })
    .join()
    .unwrap();
    let p2 = p.clone();
    let t2 = std::thread::spawn(move || {
        let mut s = Slots::default();
        zone(&p2, &mut s, "other", MS);
        prof_core::current_thread_id()
    })
    .join()
    .unwrap();
    (collect(&p).capture().clone(), t1, t2)
}

/// Плотность строк: `Compact` / `Comfortable` — пресеты высот и шрифта
/// подписей; меню панели (`set_density`) перекрывает конфиг; `Normal` —
/// поля конфига как заданы.
#[test]
fn density_presets_change_row_metrics_and_the_panel_overrides_config() {
    let (cap, t1, t2) = two_lanes();
    let rig = Rig::new([1000.0, 600.0]);
    let gap = |cfg: &ProfConfig, st: &mut ProfState| {
        st.set_window(cap.time_range());
        let _ = finish(&rig, &cap, cfg, st);
        st.lane_top(t2).unwrap() - st.lane_top(t1).unwrap()
    };
    let normal = file_cfg();
    let mut st = ProfState::new();
    assert_eq!(gap(&normal, &mut st), 20.0 + 2.0 * 18.0 + 4.0);
    let compact = ProfConfig {
        density: Density::Compact,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    assert_eq!(gap(&compact, &mut st), 16.0 + 2.0 * 14.0 + 2.0);
    // Шрифт подписей — на 1 px мельче шрифта темы.
    let (out, _) = frame(&rig, vec![], &cap, &compact, &mut st);
    let label = out.find_text("inner").expect("подпись зоны");
    let size = label.galley.job.sections[0].format.font_id.size;
    assert_eq!(size, ProfTheme::dark().font_label.size - 1.0);
    // Меню панели: просторно поверх конфига.
    st.set_density(Some(Density::Comfortable));
    assert_eq!(gap(&compact, &mut st), 24.0 + 2.0 * 22.0 + 6.0);
    st.set_density(None);
    assert_eq!(gap(&compact, &mut st), 16.0 + 2.0 * 14.0 + 2.0);
}

/// Скругление зон (`ProfTheme::bar_rounding`): широкая зона — фаской
/// (8 вершин вместо 4), `bar_rounding: 0` — прямоугольник (прежнее).
#[test]
fn wide_zones_are_rounded_by_theme() {
    let cap = one_zone("physics");
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 600.0]);
    let count = |theme: &ProfTheme| {
        let mut st = ProfState::new();
        let _ = frame_themed(&rig, vec![], &cap, &cfg, theme, &mut st);
        st.set_window(window_for(&cap, &st, 300.0));
        let (out, _) = frame_themed(&rig, vec![Event::PointerGone], &cap, &cfg, theme, &mut st);
        let body = st.timeline_rect();
        out.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Mesh(m) => Some(
                    m.vertices
                        .iter()
                        .filter(|v| body.contains(v.pos) && v.color.a() == 255)
                        .count(),
                ),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    };
    let rounded = count(&ProfTheme::dark());
    let square = count(&ProfTheme {
        bar_rounding: 0,
        ..ProfTheme::dark()
    });
    assert!(
        rounded > square,
        "скругление: {rounded} вершин, без — {square}"
    );
}

// ── Анимация высоты дорожек ─────────────────────────────────────────────

/// Новая глубина в дорожке (и сворачивание): дорожки ниже доезжают
/// плавно за ≤ 10 кадров, после — ни одного кадра (`repaint_delay ==
/// MAX`, причины перерисовки — не панель); `animate: false` — сразу.
#[test]
fn lane_height_animates_and_goes_quiet() {
    let p = manual();
    let t1 = prof_core::current_thread_id();
    let mut s = Slots::default();
    zone(&p, &mut s, "flat", MS);
    let p2 = p.clone();
    let t2 = std::thread::spawn(move || {
        let mut s = Slots::default();
        zone(&p2, &mut s, "other", MS);
        prof_core::current_thread_id()
    })
    .join()
    .unwrap();
    let mut c = collect(&p);
    let cfg = file_cfg();
    let rig = Rig::new([1000.0, 600.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(0, 100 * MS));
    let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
    // Дорожка, которая станет глубже, — сверху.
    if st.lane_order()[0] != t1 {
        st.move_lane_to(t1, t2, false);
    }
    let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
    let (a, b) = (t1, t2);
    let gap = |st: &ProfState| st.lane_top(b).unwrap() - st.lane_top(a).unwrap();
    let before = gap(&st);
    // Новая глубина в верхней дорожке.
    nest(&p, &mut s, "outer", &[("inner", MS)], 1000);
    let _ = c.update();
    let target = before + cfg.row_h;
    let mut frames = 1;
    // Кадр данных начинает анимацию (высота прежняя), следующий — уже
    // промежуточная высота: дорожки ниже едут, а не прыгают.
    let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
    assert!(st.is_animating());
    let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
    let first = gap(&st);
    assert!(
        first > before && first < target,
        "промежуточная высота: {before} → {first} → {target}"
    );
    while st.is_animating() {
        let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
        frames += 1;
        assert!(frames <= 10, "анимация высоты конечна");
    }
    assert_eq!(gap(&st), target);
    // Кадр, заказанный последним кадром анимации (egui отдаёт запрос ещё
    // одним кадром), — дальше панель кадров не просит.
    let mut out = frame(&rig, vec![], c.capture(), &cfg, &mut st).0;
    for _ in 0..30 {
        let causes = format!("{:?}", rig.ctx().repaint_causes());
        assert!(
            !causes.contains("egui-prof"),
            "кадры после анимации: {causes}"
        );
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        out = frame(&rig, vec![], c.capture(), &cfg, &mut st).0;
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "тишина после анимации");
    // Сворачивание — тоже анимированно.
    st.set_lane_collapsed(a, true);
    let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
    let _ = frame(&rig, vec![], c.capture(), &cfg, &mut st);
    let mid = gap(&st);
    assert!(
        mid < target && mid > cfg.lane_header_h + cfg.lane_gap,
        "{mid}"
    );
    let _ = finish(&rig, c.capture(), &cfg, &mut st);
    assert_eq!(gap(&st), cfg.lane_header_h + cfg.lane_gap);
    // Без анимации — сразу.
    let instant = ProfConfig {
        animate: false,
        ..file_cfg()
    };
    st.set_lane_collapsed(a, false);
    let _ = frame(&rig, vec![], c.capture(), &instant, &mut st);
    assert!(!st.is_animating());
    assert_eq!(gap(&st), target);
}

// ── Порядок дорожек ─────────────────────────────────────────────────────

/// Порядок дорожек: `move_lane` (кнопки ▲ ▼ меню «Потоки» и меню
/// дорожки), «свернуть / развернуть все»; перетаскивание заголовка — только
/// с `lane_drag` (по умолчанию — сдвиг окна, как прежде).
#[test]
fn lanes_reorder_by_api_and_by_header_drag_when_enabled() {
    let (cap, _, _) = two_lanes();
    let rig = Rig::new([1000.0, 600.0]);
    let cfg = file_cfg();
    let mut st = ProfState::new();
    // Окно — середина истории: сдвигу есть куда идти.
    let r = cap.time_range();
    st.set_window(TimeRange::new(
        r.start_ns + r.len() / 4,
        r.end_ns - r.len() / 4,
    ));
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let order0: Vec<u32> = st.lane_order().to_vec();
    let (a, b) = (order0[0], order0[1]);
    assert!(st.move_lane(a, false));
    assert_eq!(st.lane_order(), &[b, a]);
    assert!(!st.move_lane(a, false), "ниже некуда");
    assert!(st.move_lane(a, true));
    assert_eq!(st.lane_order(), &[a, b]);
    st.set_all_lanes_collapsed(true);
    assert!(st.lane_prefs().iter().all(|p| p.collapsed));
    st.set_all_lanes_collapsed(false);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    // Перетаскивание заголовка верхней дорожки ниже второй.
    let from = pos2(st.timeline_rect().center().x, st.lane_top(a).unwrap() + 8.0);
    let to = pos2(from.x, st.lane_top(b).unwrap() + 40.0);
    let w0 = st.window_f64();
    drag(&rig, from, to - vec2(60.0, 0.0), &cap, &cfg, &mut st);
    assert_eq!(st.lane_order(), &[a, b], "по умолчанию — не перенос");
    assert_ne!(st.window_f64(), w0, "по умолчанию — сдвиг окна");
    let dnd = ProfConfig {
        lane_drag: true,
        ..file_cfg()
    };
    let _ = finish(&rig, &cap, &dnd, &mut st);
    let from = pos2(st.timeline_rect().center().x, st.lane_top(a).unwrap() + 8.0);
    let to = pos2(from.x, st.lane_top(b).unwrap() + 40.0);
    let w1 = st.window_f64();
    drag(&rig, from, to - vec2(200.0, 0.0), &cap, &dnd, &mut st);
    assert_eq!(
        st.lane_order(),
        &[b, a],
        "lane_drag: заголовок переносит дорожку"
    );
    assert_eq!(st.window_f64(), w1, "перенос не двигает окно");
}

/// Колесо над заголовком дорожки листает дорожки (окно стоит), над
/// дорожкой — масштаб; `header_wheel_scrolls: false` — прежнее.
#[test]
fn wheel_over_a_lane_header_scrolls_lanes() {
    let p = manual();
    for _ in 0..30 {
        let q = p.clone();
        std::thread::spawn(move || {
            let mut s = Slots::default();
            nest(&q, &mut s, "outer", &[("inner", MS), ("inner", MS)], 1000);
        })
        .join()
        .unwrap();
    }
    let cap = collect(&p).capture().clone();
    let rig = Rig::new([1000.0, 500.0]);
    let cfg = file_cfg();
    let mut st = ProfState::new();
    st.set_window(cap.time_range());
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let first = st.lane_order()[0];
    let header = pos2(
        st.timeline_rect().center().x,
        st.lane_top(first).unwrap() + 8.0,
    );
    let w0 = st.window_f64();
    let wheel = |p: Pos2| {
        vec![
            Event::PointerMoved(p),
            ev::wheel(vec2(0.0, -60.0), Modifiers::NONE),
        ]
    };
    let _ = frame(&rig, wheel(header), &cap, &cfg, &mut st);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.scroll_y() > 0.0, "дорожки пролистаны");
    assert_eq!(st.window_f64(), w0, "окно стоит");
    // Прежнее: над заголовком — масштаб.
    let old = ProfConfig {
        header_wheel_scrolls: false,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    st.set_window(cap.time_range());
    let _ = finish(&rig, &cap, &old, &mut st);
    let w0 = st.window_f64();
    let _ = frame(&rig, wheel(header), &cap, &old, &mut st);
    let _ = finish(&rig, &cap, &old, &mut st);
    assert_ne!(st.window_f64().1, w0.1, "масштаб");
    assert_eq!(st.scroll_y(), 0.0);
}

// ── Клавиши и мышь ──────────────────────────────────────────────────────

fn recorded(n: usize) -> Capture {
    let mut live = Live::new();
    live.frames(n);
    live.cap().clone()
}

/// Z — вся история, Shift+Z — прежнее окно (история назад); кнопки мыши
/// 4 / 5 — история назад / вперёд.
#[test]
fn z_shift_z_and_mouse_history_buttons() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(
        cap.start_ns() + 100 * MS,
        cap.start_ns() + 150 * MS,
    ));
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let w0 = st.window_target();
    let c = st.timeline_rect().center();
    let _ = frame(&rig, hover(c), &cap, &cfg, &mut st);
    let _ = frame(&rig, key(Key::Z, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window_target(), cap.time_range(), "Z — вся история");
    let _ = frame(&rig, key(Key::Z, Modifiers::SHIFT), &cap, &cfg, &mut st);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window_target(), w0, "Shift+Z — прежнее окно");
    // Кнопка мыши «вперёд» — снова вся история, «назад» — прежнее.
    let _ = frame(
        &rig,
        ev::click_button(c, PointerButton::Extra2, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window_target(), cap.time_range());
    let _ = frame(
        &rig,
        ev::click_button(c, PointerButton::Extra1, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window_target(), w0);
}

/// W / S с разгоном: за то же время удержания второе полсекунды масштаба
/// больше первого (×1 … ×4); A / D — сдвиг.
#[test]
fn wasd_accelerates_while_held() {
    let cap = recorded(200);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]).dt(1.0 / 60.0);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(
        cap.start_ns() + 1000 * MS,
        cap.start_ns() + 1100 * MS,
    ));
    let c = st.timeline_rect().center();
    let _ = frame(&rig, hover(pos2(600.0, 400.0)), &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let _ = c;
    let span = |st: &ProfState| st.window_f64().1;
    let s0 = span(&st);
    let _ = frame(
        &rig,
        vec![ev::key_event(Key::W, true, Modifiers::NONE)],
        &cap,
        &cfg,
        &mut st,
    );
    for _ in 0..30 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let s1 = span(&st);
    for _ in 0..30 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let s2 = span(&st);
    let _ = frame(
        &rig,
        vec![ev::key_event(Key::W, false, Modifiers::NONE)],
        &cap,
        &cfg,
        &mut st,
    );
    let first = (s0 / s1).ln();
    let second = (s1 / s2).ln();
    assert!(first > 0.0, "W приближает");
    assert!(second > first * 1.3, "разгон: {first:.3} → {second:.3}");
    // D — сдвиг вправо.
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let a0 = st.window_f64().0;
    let _ = frame(
        &rig,
        vec![ev::key_event(Key::D, true, Modifiers::NONE)],
        &cap,
        &cfg,
        &mut st,
    );
    for _ in 0..10 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let _ = frame(
        &rig,
        vec![ev::key_event(Key::D, false, Modifiers::NONE)],
        &cap,
        &cfg,
        &mut st,
    );
    assert!(st.window_f64().0 > a0);
}

/// Ctrl+F над панелью — фокус в поиск: набранный текст идёт в поиск.
#[test]
fn ctrl_f_focuses_the_search_field() {
    let cap = recorded(20);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let c = st.timeline_rect().center();
    let _ = frame(&rig, hover(c), &cap, &cfg, &mut st);
    let _ = frame(&rig, key(Key::F, Modifiers::COMMAND), &cap, &cfg, &mut st);
    let _ = frame(&rig, ev::text("work"), &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.search(), "work");
}

/// Живая запись идёт, вид заморожен кнопкой «● Живой»: зон в истории
/// больше, окно стоит (аудит D7).
#[test]
fn freezing_the_live_view_keeps_recording() {
    let mut live = Live::new();
    live.frames(10);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let theme = ProfTheme::dark();
    let (out, _) = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    let button = out
        .find_text(theme.strings.follow.as_ref())
        .expect("кнопка «Живой»");
    let at = button.pos + button.galley.rect.center().to_vec2();
    let _ = frame(
        &rig,
        ev::click(at, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    assert_eq!(st.live_view(), egui_prof::LiveView::Detached);
    let (w, n) = (st.window_target(), live.cap().zone_count());
    live.frames(10);
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    assert!(live.cap().zone_count() > n, "запись идёт");
    assert_eq!(st.window_target(), w, "окно стоит");
}

// ── «Найти зону» в выделении, оси гистограмм ───────────────────────────

/// Меню выделения — «Найти зону в выделении»: вид «Найти зону» по
/// выделенному диапазону (экземпляров — сколько зон в нём).
#[test]
fn find_zone_in_the_selection_from_the_menu() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 800.0]);
    let mut st = ProfState::new();
    st.set_window(cap.time_range());
    let _ = finish(&rig, &cap, &cfg, &mut st);
    // Выделение — ровно 10 кадров (по «work» на кадр).
    let f = cap.main_frames().unwrap();
    let sel = TimeRange::new(f.frame(10).unwrap().start_ns, f.frame(19).unwrap().end_ns);
    st.set_selection(Some(sel));
    let work = cap
        .lanes()
        .next()
        .unwrap()
        .zones(1)
        .get(0)
        .unwrap()
        .location;
    st.select_location(Some(work));
    // Правый клик по пустому месту под дорожками — меню выделения.
    let body = st.timeline_rect();
    let empty = pos2(body.center().x, body.bottom() - 10.0);
    let _ = frame(
        &rig,
        ev::right_click(empty, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let theme = ProfTheme::dark();
    let item = out
        .find_text(theme.strings.find_in_selection.as_ref())
        .expect("пункт меню");
    let at = item.pos + item.galley.rect.center().to_vec2();
    let (_, e) = frame(&rig, ev::click(at, Modifiers::NONE), &cap, &cfg, &mut st);
    assert_eq!(e.view_changed, Some(ProfView::FindZone));
    assert_eq!(st.find_scope(), ViewScope::Selection);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let r = st.find_result().expect("результат");
    assert_eq!(r.summary.count, 10, "зон «work» в выделении");
    // Ось Y гистограммы — «красивая» шкала не меньше столбиков; линейная
    // ось длительностей — переключателем (камера заново «всё»).
    let top = st.axis_scale("find").unwrap();
    assert!(top >= 1.0 && is_nice(top), "шкала {top}");
    st.set_find_hist_linear(true);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let ((_, span), r) = st.axis_view("find").unwrap();
    assert!(span > 1000.0, "линейная ось в нс: {span}");
    // Колесо приближает ось, двойной клик — снова весь результат.
    let c = r.center();
    let _ = frame(&rig, hover(c), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        vec![
            Event::PointerMoved(c),
            ev::wheel(vec2(0.0, 200.0), Modifiers::NONE),
        ],
        &cap,
        &cfg,
        &mut st,
    );
    for _ in 0..40 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let ((_, zoomed), _) = st.axis_view("find").unwrap();
    assert!(zoomed < span * 0.9, "колесо приблизило: {span} → {zoomed}");
    let _ = frame(
        &rig,
        ev::double_click(c, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    for _ in 0..40 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let ((_, back), _) = st.axis_view("find").unwrap();
    assert!(
        (back - span).abs() < span * 1e-6,
        "двойной клик — весь результат: {back}"
    );
}

/// «Красивая» граница шкалы: целое число (≤ 10) шагов 1-2-5 × 10^k.
fn is_nice(x: f64) -> bool {
    let k = x.log10().floor();
    [1.0, 2.0, 5.0].iter().any(|&m| {
        [k - 1.0, k].iter().any(|&e| {
            let step = m * 10f64.powf(e);
            let n = x / step;
            (n - n.round()).abs() < 1e-9 && n.round() <= 10.0
        })
    })
}

// ── Полоса кадров: ручки окна ───────────────────────────────────────────

/// Ушко ручки у верха полосы кадров: перетаскивание края рамки окна
/// меняет начало окна (конец стоит), прежнее окно — в истории;
/// `frame_bar_handles: false` — там же сдвиг полосы.
#[test]
fn frame_bar_handles_resize_the_window() {
    let cap = recorded(40);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let f = cap.main_frames().unwrap();
    let w = TimeRange::new(f.frame(10).unwrap().start_ns, f.frame(20).unwrap().end_ns);
    st.set_window(w);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let bar = st.frame_bar_rect();
    let left = st
        .axis_view("frames")
        .map(|((s, l), r)| {
            // Номер кадра 10 (от первого) → x.
            let first = f.frame_number(0) as f64;
            r.left() + ((first + 10.0 - s) / l) as f32 * r.width()
        })
        .unwrap();
    let from = pos2(left, bar.top() + 4.0);
    drag(&rig, from, from - vec2(60.0, 0.0), &cap, &cfg, &mut st);
    let w1 = st.window_target();
    assert!(
        w1.start_ns < w.start_ns,
        "начало окна раньше: {w:?} → {w1:?}"
    );
    assert!(w1.end_ns.abs_diff(w.end_ns) <= 1, "конец стоит");
    assert!(st.can_navigate(true), "прежнее окно — в истории");
}

// ── Оси графиков «Памяти» ───────────────────────────────────────────────

/// churn по кадрам и гистограмма размеров «Памяти»: шкала Y — «красивая»
/// (1-2-5), не ниже видимых столбиков, подписана; приближение к меньшим
/// столбикам её сразу не сжимает (сжатие — после `axis_shrink_ms`).
#[test]
fn memory_charts_have_stable_nice_y_axes() {
    use egui_prof::MemoryTab;
    use prof_core::analysis::synth::{SynthConfig, synth_capture};
    let cap = synth_capture(&SynthConfig {
        frames: 120,
        memory: true,
        ..SynthConfig::default()
    });
    let cfg = ProfConfig {
        timeline_fraction: 0.3,
        ..file_cfg()
    };
    for (axis, tab) in [("churn", MemoryTab::Frames), ("sizes", MemoryTab::Sizes)] {
        let rig = Rig::new([1500.0, 1000.0]);
        let mut st = ProfState::new();
        st.set_paused(true);
        st.set_view(ProfView::Memory);
        st.set_memory_tab(tab);
        let out = settle(&rig, &cap, &cfg, &mut st);
        let top = st.axis_scale(axis).unwrap();
        assert!(top >= 1.0 && is_nice(top), "{axis}: шкала {top}");
        let label = format!("{top:.0}");
        assert!(
            out.texts().iter().any(|t| t.starts_with(&label)),
            "{axis}: подпись верха {label}: {:?}",
            out.texts()
        );
        // Приближение колесом: шкала не прыгает вниз сразу.
        let ((_, _), r) = st.axis_view(axis).unwrap();
        let p = pos2(r.left() + r.width() * 0.5, r.center().y);
        let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
        let _ = frame(
            &rig,
            vec![
                Event::PointerMoved(p),
                ev::wheel(vec2(0.0, 400.0), Modifiers::NONE),
            ],
            &cap,
            &cfg,
            &mut st,
        );
        for _ in 0..5 {
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        }
        assert!(
            st.axis_scale(axis).unwrap() >= top,
            "{axis}: шкала не сжимается без задержки"
        );
    }
}

// ── Событийность миникарты (D31) ────────────────────────────────────────

/// Миникарта при живой записи пересобирается не чаще `stats_throttle_ms`;
/// её будильник троттлинга не добавляет кадров, пока данные идут (запрос
/// кадра egui пересматривается каждым кадром), а после конца данных — один
/// кадр досборки и тишина.
#[test]
fn minimap_throttle_adds_no_frames_while_data_flows_and_one_after() {
    let mut live = Live::new();
    live.frames(5);
    let cfg = ProfConfig {
        poll_repaint: false,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1200.0, 700.0]).dt(0.016);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    let r0 = st.debug().minimap_rebuilds;
    // ~1 с данных по кадру на событие.
    for _ in 0..60 {
        live.frames(1);
        let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    }
    let rebuilds = st.debug().minimap_rebuilds - r0;
    assert!(
        (5..=9).contains(&rebuilds),
        "пересборок за ~1 с при троттлинге 150 мс: {rebuilds}"
    );
    // Данные кончились: будильник досборки — не позже троттлинга, затем
    // не больше одной досборки и тишина.
    live.frames(1);
    let before = st.debug().minimap_rebuilds;
    let mut out = frame(&rig, vec![], live.cap(), &cfg, &mut st).0;
    let mut n = 0;
    while out.repaint_delay() != Duration::MAX {
        let wait = out.repaint_delay();
        assert!(wait <= Duration::from_millis(150), "будильник: {wait:?}");
        n += 1;
        assert!(n <= 3, "кадров после конца данных: {n}");
        rig.set_dt(wait.as_secs_f64().max(0.001));
        out = frame(&rig, vec![], live.cap(), &cfg, &mut st).0;
    }
    rig.set_dt(0.016);
    let after = st.debug().minimap_rebuilds - before;
    assert!(after <= 1, "досборок: {after}");
    assert_eq!(out.repaint_delay(), Duration::MAX, "дальше — тишина");
}

// ── Счётчик зон в заголовке (D33) ───────────────────────────────────────

/// Цифры шрифта панели — табличные (одной ширины): счётчик зон в
/// заголовке дорожки (обновляется не чаще `stats_throttle_ms`) меняет
/// ширину только с числом разрядов, соседние подписи не «дрожат».
#[test]
fn digits_are_tabular_so_the_zone_counter_does_not_jitter() {
    let rig = Rig::new([400.0, 300.0]);
    let theme = ProfTheme::dark();
    let mut widths = Vec::new();
    let _ = rig.frame(vec![], |ui| {
        for d in '0'..='9' {
            let g = ui.painter().layout_no_wrap(
                d.to_string().repeat(6),
                theme.font_small.clone(),
                Color32::WHITE,
            );
            widths.push(g.size().x);
        }
    });
    let (lo, hi) = widths
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &w| (a.min(w), b.max(w)));
    assert!(hi - lo < 0.01, "ширины цифр: {widths:?}");
}

// ── Сглаженное следование ───────────────────────────────────────────────

/// `follow_smooth_ms`: порция данных не сдвигает окно скачком — правый
/// край догоняет хвост за конечное число кадров, затем кадров нет; по
/// умолчанию (`0`) — край у хвоста в том же кадре.
#[test]
fn smooth_following_catches_up_and_goes_quiet() {
    let mut live = Live::new();
    live.frames(20);
    let rig = Rig::new([1200.0, 700.0]);
    let run = |cfg: &ProfConfig, live: &mut Live| {
        let mut st = ProfState::new();
        st.set_window_len(200.0 * MS as f64);
        let _ = frame(&rig, vec![Event::PointerGone], live.cap(), cfg, &mut st);
        let _ = finish(&rig, live.cap(), cfg, &mut st);
        live.frames(2);
        let _ = frame(&rig, vec![], live.cap(), cfg, &mut st);
        let tail = live.cap().end_ns() as f64;
        let (s, l) = st.window_f64();
        (st, tail - (s + l))
    };
    let (_, lag) = run(&ProfConfig::default(), &mut live);
    assert!(lag.abs() < 1.0, "по умолчанию край у хвоста: {lag}");
    let smooth = ProfConfig {
        follow_smooth_ms: 60.0,
        poll_repaint: false,
        ..ProfConfig::default()
    };
    let (mut st, lag) = run(&smooth, &mut live);
    assert!(lag > 1.0 * MS as f64, "окно отстаёт и догоняет: {lag}");
    assert!(st.is_animating());
    let mut n = 0;
    while st.is_animating() {
        let _ = frame(&rig, vec![], live.cap(), &smooth, &mut st);
        n += 1;
        assert!(n <= 60, "догоняет за конечное число кадров");
    }
    let (s, l) = st.window_f64();
    assert!(
        (live.cap().end_ns() as f64 - (s + l)).abs() < 1.0,
        "догнало"
    );
    let mut out = frame(&rig, vec![], live.cap(), &smooth, &mut st).0;
    for _ in 0..3 {
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        out = frame(&rig, vec![], live.cap(), &smooth, &mut st).0;
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "затем тишина");
}

/// Двойной клик по пачке слитых зон — вписать пачку (D25).
#[test]
fn double_click_on_a_merged_run_fits_it() {
    let p = manual();
    let mut s = Slots::default();
    {
        let root = s.id("root");
        let _g = p.zone_id(root);
        for _ in 0..20_000 {
            zone(&p, &mut s, "tiny", 50);
            p.advance(10);
        }
    }
    let cap = collect(&p).capture().clone();
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 600.0]);
    let mut st = ProfState::new();
    st.set_window(cap.time_range());
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let lane = st.lane_order()[0];
    let y = st.lane_top(lane).unwrap() + cfg.lane_header_h + cfg.row_h * 1.5;
    let at = pos2(st.timeline_rect().center().x, y);
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    assert!(
        st.hovered_run_len().is_some_and(|n| n > 1),
        "под курсором пачка"
    );
    let span0 = st.window_f64().1;
    let _ = frame(
        &rig,
        ev::double_click(at, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let span1 = st.window_f64().1;
    assert!(span1 < span0 / 20.0, "пачка вписана: {span0} → {span1}");
}
