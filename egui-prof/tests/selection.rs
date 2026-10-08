//! Выделение и навигация (аудит UI, этап 3): выделение диапазона с
//! измерением, масштаб рамкой, двойные клики, виды по выделению (в фоне),
//! общий курсор времени (событийно), абсолютная линейка, обход
//! совпадений поиска, история окон со слиянием шагов, кадры `[`/`]`,
//! Home/End, флажки, справка «?».

mod common;

use std::time::Duration;

use common::{Live, finish, frame, hover, settle};
use egui::epaint::Shape;
use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_prof::{
    LiveView, ProfConfig, ProfState, ProfTheme, ProfView, RulerMode, ViewScope, fmt, prof_view,
};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::{Capture, TimeRange};

const MS: u64 = 1_000_000;

fn file_cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

/// Живая запись `n` кадров (16 мс: frame { work 10 ms }) и её снимок.
fn recorded(n: usize) -> Capture {
    let mut live = Live::new();
    live.frames(n);
    live.cap().clone()
}

/// Перетаскивание кнопкой `button` с модификаторами `m` (30 кадров).
fn drag_with(
    rig: &Rig,
    from: Pos2,
    to: Pos2,
    button: PointerButton,
    m: Modifiers,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
) -> egui_prof::ProfEvents {
    let mut last = egui_prof::ProfEvents::default();
    let mut push = |events: Vec<Event>, st: &mut ProfState| {
        let (_, e) = frame(rig, events, cap, cfg, st);
        if e.selection_changed.is_some() {
            last.selection_changed = e.selection_changed;
        }
        if e.window_changed.is_some() {
            last.window_changed = e.window_changed;
        }
    };
    push(
        vec![
            Event::ModifiersChanged(m),
            Event::PointerMoved(from),
            ev::pointer_button(from, button, true, m),
        ],
        st,
    );
    for i in 1..=30 {
        let p = from + (to - from) * (i as f32 / 30.0);
        push(vec![Event::ModifiersChanged(m), Event::PointerMoved(p)], st);
    }
    push(
        vec![
            Event::ModifiersChanged(m),
            Event::PointerMoved(to),
            ev::pointer_button(to, button, false, m),
            Event::ModifiersChanged(Modifiers::NONE),
        ],
        st,
    );
    last
}

fn key(k: Key, m: Modifiers) -> Vec<Event> {
    let mut v = vec![Event::ModifiersChanged(m)];
    v.extend(ev::key(k, m));
    v.push(Event::ModifiersChanged(Modifiers::NONE));
    v
}

/// Отрезки цвета `color`, вертикальные, внутри `r`.
fn vlines_in(out: &FrameOutput, color: egui::Color32, r: Rect) -> usize {
    out.flat()
        .into_iter()
        .filter(|s| match s {
            Shape::LineSegment { points, stroke } => {
                stroke.color == color
                    && (points[0].x - points[1].x).abs() < 0.01
                    && r.x_range().contains(points[0].x)
                    && points[0].y >= r.top() - 0.5
                    && points[1].y <= r.bottom() + 0.5
            }
            _ => false,
        })
        .count()
}

fn ruler_rect(st: &ProfState, cfg: &ProfConfig) -> Rect {
    let body = st.timeline_rect();
    Rect::from_min_max(
        pos2(body.left(), body.top() - cfg.ruler_h),
        body.right_top(),
    )
}

// ── Выделение и измерение ───────────────────────────────────────────────

/// Shift+перетаскивание на 300 px — выделение ровно под курсором, бирка
/// длительности, окно не сдвинулось; Esc снимает выделение.
#[test]
fn shift_drag_selects_and_measures_and_esc_clears() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let from = pos2(body.left() + 200.0, body.bottom() - 10.0);
    let to = from + vec2(300.0, 0.0);
    let (t0, t1) = (st.time_at_x(from.x).unwrap(), st.time_at_x(to.x).unwrap());
    let w0 = st.window_f64();
    let e = drag_with(
        &rig,
        from,
        to,
        PointerButton::Primary,
        Modifiers::SHIFT,
        &cap,
        &cfg,
        &mut st,
    );
    assert_eq!(st.window_f64(), w0, "Shift+перетаскивание не сдвигает окно");
    let sel = st.selection().expect("диапазон выделен");
    assert!((sel.start_ns as f64 - t0).abs() <= 1.0, "{sel:?} vs {t0}");
    assert!((sel.end_ns as f64 - t1).abs() <= 1.0, "{sel:?} vs {t1}");
    assert_eq!(e.selection_changed, Some(Some(sel)));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let dur = fmt::duration(sel.len());
    assert!(
        out.has_text(&dur),
        "бирка длительности {dur}: {:?}",
        out.texts()
    );
    // Зоны и кадры диапазона — в той же плашке.
    assert!(
        out.texts()
            .iter()
            .any(|t| t.contains(ProfTheme::dark().strings.frames_suffix.as_ref())),
        "{:?}",
        out.texts()
    );
    // Esc (курсор над таймлайном) — снять.
    let _ = frame(&rig, hover(body.center()), &cap, &cfg, &mut st);
    let (_, e) = frame(&rig, key(Key::Escape, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(st.selection().is_none(), "Esc снимает выделение");
    assert_eq!(e.selection_changed, Some(None));

    // Прежнее поведение одним полем: Shift+перетаскивание — сдвиг.
    let old = ProfConfig {
        range_select: false,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(
        cap.start_ns() + 200 * MS,
        cap.start_ns() + 400 * MS,
    ));
    let _ = frame(&rig, vec![], &cap, &old, &mut st);
    let w0 = st.window_f64();
    let _ = drag_with(
        &rig,
        from,
        to,
        PointerButton::Primary,
        Modifiers::SHIFT,
        &cap,
        &old,
        &mut st,
    );
    let _ = finish(&rig, &cap, &old, &mut st);
    assert!(st.selection().is_none());
    assert!(st.window_f64().0 < w0.0, "range_select: false — сдвиг");
}

/// Перетаскивание по линейке без модификаторов — выделение, а не сдвиг;
/// в живом виде выделение отцепляет окно от хвоста.
#[test]
fn ruler_drag_selects_instead_of_panning_and_detaches_live_view() {
    let mut live = Live::new();
    live.frames(40);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let ruler = ruler_rect(&st, &cfg);
    let from = pos2(ruler.left() + 300.0, ruler.center().y);
    let to = from + vec2(-150.0, 0.0);
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    let _ = drag_with(
        &rig,
        from,
        to,
        PointerButton::Primary,
        Modifiers::NONE,
        live.cap(),
        &cfg,
        &mut st,
    );
    let sel = st.selection().expect("выделение по линейке");
    assert!(!sel.is_empty());
    assert_eq!(st.live_view(), LiveView::Detached, "выделение отцепляет");
    let w = st.window_f64();
    live.frames(5);
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    assert_eq!(st.window_f64(), w, "окно стоит");
}

// ── Масштаб рамкой ──────────────────────────────────────────────────────

/// Средняя кнопка и Ctrl+перетаскивание — окно = рамка (± округление),
/// прежнее окно — в истории (Alt+← возвращает); `zoom_box: false` —
/// прежний сдвиг средней кнопкой.
#[test]
fn zoom_box_with_middle_button_or_ctrl_drag() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 800.0]);
    for (button, m) in [
        (PointerButton::Middle, Modifiers::NONE),
        (PointerButton::Primary, common::ctrl()),
    ] {
        let mut st = ProfState::new();
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let w0 = st.window_target();
        let body = st.timeline_rect();
        let from = pos2(body.left() + 400.0, body.center().y);
        let to = from + vec2(200.0, 40.0);
        let (t0, t1) = (st.time_at_x(from.x).unwrap(), st.time_at_x(to.x).unwrap());
        let e = drag_with(&rig, from, to, button, m, &cap, &cfg, &mut st);
        assert!(e.window_changed.is_some());
        let _ = finish(&rig, &cap, &cfg, &mut st);
        let (s, l) = st.window_f64();
        assert!(
            (s - t0).abs() <= 2.0 && (s + l - t1).abs() <= 2.0,
            "окно = рамка"
        );
        assert!(st.selection().is_none(), "рамка — не выделение");
        assert!(st.can_navigate(true), "запись в истории");
        let _ = frame(&rig, hover(body.center()), &cap, &cfg, &mut st);
        let _ = frame(
            &rig,
            key(Key::ArrowLeft, Modifiers::ALT),
            &cap,
            &cfg,
            &mut st,
        );
        let _ = finish(&rig, &cap, &cfg, &mut st);
        assert_eq!(st.window(), w0, "Alt+← — к окну до рамки");
    }
    // Прежнее поведение: средняя кнопка сдвигает.
    let old = ProfConfig {
        zoom_box: false,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(
        cap.start_ns() + 200 * MS,
        cap.start_ns() + 400 * MS,
    ));
    let _ = frame(&rig, vec![], &cap, &old, &mut st);
    let (s0, l0) = st.window_f64();
    let body = st.timeline_rect();
    let from = pos2(body.left() + 400.0, body.center().y);
    let _ = drag_with(
        &rig,
        from,
        from + vec2(100.0, 0.0),
        PointerButton::Middle,
        Modifiers::NONE,
        &cap,
        &old,
        &mut st,
    );
    let _ = finish(&rig, &cap, &old, &mut st);
    let (s1, l1) = st.window_f64();
    assert_eq!(l1, l0, "zoom_box: false — длина та же");
    assert!(s1 < s0, "и окно сдвинуто");
}

// ── Двойные клики ───────────────────────────────────────────────────────

/// Двойной клик по пустому месту — отдалить в 4 раза (к курсору), по
/// выделению — вписать выделение.
#[test]
fn double_click_on_empty_space_zooms_out_and_on_selection_fits_it() {
    let cap = recorded(120);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 800.0]).dt(0.05);
    let mut st = ProfState::new();
    let (a, b) = (cap.start_ns() + 500 * MS, cap.start_ns() + 600 * MS);
    st.set_window(TimeRange::new(a, b));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    // Пусто — ниже всех строк.
    let empty = pos2(body.left() + body.width() * 0.25, body.bottom() - 4.0);
    let t = st.time_at_x(empty.x).unwrap();
    let _ = frame(&rig, hover(empty), &cap, &cfg, &mut st);
    let (_, e) = frame(
        &rig,
        ev::double_click(empty, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    assert!(e.window_changed.is_some());
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (_, l) = st.window_f64();
    assert!(((l / (b - a) as f64) - 4.0).abs() < 1e-6, "×4: {l}");
    assert!(
        (st.time_at_x(empty.x).unwrap() - t).abs() < 1.0,
        "к курсору"
    );
    // Выделение — вписать.
    let sel = TimeRange::new(cap.start_ns() + 520 * MS, cap.start_ns() + 540 * MS);
    st.set_selection(Some(sel));
    let x = st.x_at_time((sel.start_ns + sel.len() / 2) as f64).unwrap();
    let p = pos2(x, body.bottom() - 4.0);
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        ev::double_click(p, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), sel, "вписано выделение");
    assert_eq!(st.selection(), Some(sel), "выделение осталось");
}

// ── Виды по выделению ───────────────────────────────────────────────────

/// Статистика по выделению — строки совпадают с `Capture::stats`
/// диапазона; считается в фоне; флейм и дерево — тоже по выделению.
#[test]
fn stats_flame_and_tree_follow_the_selection_computed_in_background() {
    let cap = recorded(80);
    let cfg = ProfConfig {
        timeline_fraction: 0.4,
        ..file_cfg()
    };
    let rig = Rig::new([1300.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Stats);
    st.set_stats_scope(ViewScope::Selection);
    // Без выделения — подсказка.
    let out = settle(&rig, &cap, &cfg, &mut st);
    let theme = ProfTheme::dark();
    assert!(
        out.has_text(&theme.strings.no_selection),
        "{:?}",
        out.texts()
    );
    assert_eq!(st.stats_rows().len(), 0);
    let sel = TimeRange::new(cap.start_ns() + 100 * MS, cap.start_ns() + 180 * MS + 3);
    st.set_selection(Some(sel));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(st.analysis_busy(), "статистика выделения считается в фоне");
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let want = cap.stats(sel);
    let got: Vec<_> = st
        .stats_rows()
        .map(|s| (s.location, s.count, s.total_ns, s.self_ns))
        .collect();
    let want: Vec<_> = want
        .iter()
        .map(|s| (s.location, s.count, s.total_ns, s.self_ns))
        .collect();
    assert!(!want.is_empty());
    assert_eq!(got, want, "строки = cap.stats(выделение)");
    // Окно другое — статистика выделения та же.
    st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 10 * MS));
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let again: Vec<_> = st
        .stats_rows()
        .map(|s| (s.location, s.count, s.total_ns, s.self_ns))
        .collect();
    assert_eq!(again, want);

    // Флейм и дерево по выделению.
    for view in [ProfView::Flame, ProfView::CallTree] {
        st.set_view(view);
        st.set_flame_scope(ViewScope::Selection);
        st.set_tree_scope(ViewScope::Selection);
        let out = settle(&rig, &cap, &cfg, &mut st);
        let detail = st.detail_rect();
        assert!(
            out.text_hits()
                .iter()
                .any(|h| h.text == "work" && h.pos.y > detail.top()),
            "{view:?}: узлы выделения: {:?}",
            out.texts()
        );
    }
    let d = st.debug();
    assert!(d.flame_rebuilds >= 1 && d.tree_rebuilds >= 1);
}

// ── Общий курсор времени ────────────────────────────────────────────────

/// Курсор над таймлайном — вертикальная линия в полосе кадров и на
/// миникарте, подпись времени на линейке; курсор над полосой кадров —
/// линия на таймлайне. Движение указателя — единственная причина кадров:
/// после него панель затихает.
#[test]
fn shared_time_cursor_is_synced_and_quiet() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let p = pos2(body.left() + 333.0, body.bottom() - 4.0);
    let (out, _) = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let t = st.hover_time().expect("момент под курсором");
    assert!((t - st.time_at_x(p.x).unwrap()).abs() < 1.0);
    assert!(
        vlines_in(&out, theme.cursor_line, body) >= 1,
        "линия на таймлайне"
    );
    assert!(
        vlines_in(&out, theme.cursor_line, st.frame_bar_rect()) >= 1,
        "линия в полосе кадров"
    );
    assert!(
        vlines_in(&out, theme.cursor_line, st.minimap_rect()) >= 1,
        "линия на миникарте"
    );
    // Над полосой кадров — линия на таймлайне в тот же момент.
    let bar = st.frame_bar_rect();
    let q = pos2(bar.left() + 100.0, bar.center().y);
    let (out, _) = frame(&rig, hover(q), &cap, &cfg, &mut st);
    let tq = st.hover_time().expect("момент под полосой кадров");
    let x = st.x_at_time(tq).unwrap();
    assert!(
        vlines_in(
            &out,
            theme.cursor_line,
            Rect::from_x_y_ranges(x - 1.0..=x + 1.0, body.y_range())
        ) >= 1,
        "линия на таймлайне от полосы кадров"
    );
    // Тишина: после движения — ни одного кадра от панели.
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let mut out = frame(&rig, vec![], &cap, &cfg, &mut st).0;
    for _ in 0..30 {
        let causes = format!("{:?}", rig.ctx().repaint_causes());
        assert!(
            !causes.contains("egui-prof"),
            "панель просит кадры: {causes}"
        );
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        out = frame(&rig, vec![], &cap, &cfg, &mut st).0;
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "курсор стоит — тишина");
    assert!(st.hover_time().is_some(), "линия на месте");
    let _ = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
    assert!(st.hover_time().is_none());
}

// ── Линейка ─────────────────────────────────────────────────────────────

/// Подписи линейки: абсолютные подписи рисуются галлеями символов (кэш по
/// символу) — соседние символы одной строки склеиваются обратно
/// (пробел не рисуется — зазор в его ширину).
fn ruler_texts(out: &FrameOutput, ruler: Rect) -> Vec<String> {
    let mut hits: Vec<_> = out
        .text_hits()
        .into_iter()
        .filter(|h| ruler.contains(h.pos + h.galley.rect.center().to_vec2()))
        .collect();
    hits.sort_by(|a, b| {
        a.pos
            .y
            .total_cmp(&b.pos.y)
            .then(a.pos.x.total_cmp(&b.pos.x))
    });
    let mut labels: Vec<(String, f32, f32)> = Vec::new();
    for h in hits {
        let (x0, x1) = (h.pos.x, h.pos.x + h.galley.size().x);
        match labels.last_mut() {
            Some((s, right, y)) if (*y - h.pos.y).abs() < 0.5 && x0 - *right < 5.0 => {
                if x0 - *right > 0.5 {
                    s.push(' ');
                }
                s.push_str(&h.text);
                *right = x1;
            }
            _ => labels.push((h.text.clone(), x1, h.pos.y)),
        }
    }
    labels.into_iter().map(|l| l.0).collect()
}

/// Абсолютная линейка: подписи — время от начала записи, сдвиг окна на
/// долю шага не меняет подпись отметки; `RulerMode::Offsets` — прежние
/// смещения; меню линейки переключает режим панели.
#[test]
fn ruler_labels_are_absolute_and_stable_when_panning() {
    let cap = recorded(80);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(1_000 * MS, 1_100 * MS));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let (out, _) = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
    let ruler = ruler_rect(&st, &cfg);
    let a = ruler_texts(&out, ruler);
    assert!(a.iter().any(|t| t == "1.02 s"), "{a:?}");
    assert!(a.iter().all(|t| !t.starts_with('+')), "{a:?}");
    st.set_window(TimeRange::new(1_003 * MS, 1_103 * MS));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let b = ruler_texts(&out, ruler);
    assert!(
        b.iter().any(|t| t == "1.02 s"),
        "та же отметка — та же подпись: {b:?}"
    );
    // Прежние смещения — одним полем.
    let old = ProfConfig {
        ruler_mode: RulerMode::Offsets,
        ..file_cfg()
    };
    let (out, _) = frame(&rig, vec![], &cap, &old, &mut st);
    assert!(ruler_texts(&out, ruler).iter().any(|t| t.starts_with('+')));
    // Режим панели из меню линейки перекрывает конфиг.
    st.set_ruler_mode(Some(RulerMode::FromStart));
    let (out, _) = frame(&rig, vec![], &cap, &old, &mut st);
    assert!(ruler_texts(&out, ruler).iter().all(|t| !t.starts_with('+')));
}

// ── Поиск ───────────────────────────────────────────────────────────────

/// Enter в поле поиска трижды обходит совпадения по времени (зона
/// выделена, окно показывает её, вид отцеплён), счётчик «3/N»; Shift+Enter
/// — назад, F3 над таймлайном — вперёд.
#[test]
fn search_enter_walks_matches_in_time_with_a_counter() {
    let mut live = Live::new();
    live.frames(20);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let field = st.search_rect().center();
    let _ = frame(
        &rig,
        ev::click(field, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = frame(&rig, ev::text("work"), live.cap(), &cfg, &mut st);
    let _ = settle(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.search_counter(), Some((None, 20)), "всего совпадений");
    assert_eq!(st.live_view(), LiveView::Following);
    let mut starts = Vec::new();
    let mut first = None;
    for _ in 0..3 {
        let _ = frame(
            &rig,
            key(Key::Enter, Modifiers::NONE),
            live.cap(),
            &cfg,
            &mut st,
        );
        let _ = settle(&rig, live.cap(), &cfg, &mut st);
        let z = st.selected_zone().expect("совпадение выделено");
        let loc = live.cap().find(z).unwrap().1.location;
        assert_eq!(live.cap().location(loc).unwrap().name, "work");
        let w = st.window();
        assert!(w.start_ns <= z.start_ns && z.start_ns < w.end_ns, "в окне");
        starts.push(z.start_ns);
        // Номер первого — совпадений до окна (окно у хвоста) плюс один.
        first = first.or(st.search_counter().and_then(|c| c.0));
    }
    assert!(
        starts.windows(2).all(|w| w[0] < w[1]),
        "по времени: {starts:?}"
    );
    assert_eq!(st.live_view(), LiveView::Detached, "переход отцепляет");
    let out = settle(&rig, live.cap(), &cfg, &mut st);
    let k = first.expect("номер совпадения") + 2;
    assert_eq!(st.search_counter(), Some((Some(k), 20)));
    assert!(
        out.has_text(&format!("{k}/20")),
        "счётчик: {:?}",
        out.texts()
    );
    // Shift+Enter — назад.
    let _ = frame(
        &rig,
        key(Key::Enter, Modifiers::SHIFT),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = settle(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.selected_zone().unwrap().start_ns, starts[1]);
    // F3 над таймлайном — вперёд.
    let c = st.timeline_rect().center();
    let _ = frame(
        &rig,
        ev::click(c, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = frame(
        &rig,
        key(Key::F3, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = settle(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.selected_zone().unwrap().start_ns, starts[2]);
}

// ── История окон ────────────────────────────────────────────────────────

/// Десять шагов колеса за 200 мс — одна запись истории: Alt+← возвращает
/// к виду до масштаба; шаги с паузой — отдельные записи; кнопки ◀ ▶ есть.
#[test]
fn wheel_steps_coalesce_into_one_history_entry() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(
        out.has_text("\u{25C0}") && out.has_text("\u{25B6}"),
        "кнопки ◀ ▶"
    );
    let before = st.window_target();
    assert!(!st.can_navigate(true));
    let p = st.timeline_rect().center();
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    for _ in 0..10 {
        let _ = frame(
            &rig,
            vec![ev::wheel(vec2(0.0, 20.0), Modifiers::NONE)],
            &cap,
            &cfg,
            &mut st,
        );
    }
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.window_f64().1 < before.len() as f64 * 0.8, "приблизили");
    let _ = frame(
        &rig,
        key(Key::ArrowLeft, Modifiers::ALT),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), before, "Alt+← — к виду до серии шагов");
    assert!(!st.can_navigate(true), "одна запись");
    assert!(st.can_navigate(false), "и вперёд");
    // Два шага с паузой больше coalesce_history_ms — две записи.
    let mut st = ProfState::new();
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        vec![ev::wheel(vec2(0.0, 20.0), Modifiers::NONE)],
        &cap,
        &cfg,
        &mut st,
    );
    let _ = rig.frame_dt(1.0, vec![], |ui| {
        let _ = prof_view(ui, Id::new("prof"), &cap, &cfg, &ProfTheme::dark(), &mut st);
    });
    let _ = frame(
        &rig,
        vec![ev::wheel(vec2(0.0, 20.0), Modifiers::NONE)],
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.navigate(true) && st.navigate(true), "две записи");
    // Прежнее поведение: шаги колеса в историю не пишутся.
    let old = ProfConfig {
        coalesce_history_ms: 0.0,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    let _ = frame(&rig, hover(p), &cap, &old, &mut st);
    let _ = frame(
        &rig,
        vec![ev::wheel(vec2(0.0, 20.0), Modifiers::NONE)],
        &cap,
        &old,
        &mut st,
    );
    let _ = finish(&rig, &cap, &old, &mut st);
    assert!(!st.can_navigate(true));
}

// ── Кадры, Home/End ─────────────────────────────────────────────────────

/// `]` / `[` — следующий / предыдущий кадр (окно = кадр); Home / End —
/// начало / конец истории (файл).
#[test]
fn frame_keys_and_home_end_navigate() {
    let cap = recorded(30);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    let fs = cap.main_frames().expect("кадры");
    st.set_window(fs.frame(5).unwrap());
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let c = st.timeline_rect().center();
    let _ = frame(&rig, hover(c), &cap, &cfg, &mut st);
    let (_, e) = frame(
        &rig,
        key(Key::CloseBracket, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    assert_eq!(e.frame_selected, Some(fs.frame_number(6)));
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), fs.frame(6).unwrap(), "] — следующий кадр");
    let _ = frame(
        &rig,
        key(Key::OpenBracket, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = frame(
        &rig,
        key(Key::OpenBracket, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), fs.frame(4).unwrap(), "[ ×2 — два кадра назад");
    let span = st.window_f64().1;
    let _ = frame(&rig, key(Key::Home, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(
        (st.window_f64().0 - cap.start_ns() as f64).abs() < 1.0,
        "Home"
    );
    assert_eq!(st.window_f64().1, span);
    let _ = frame(&rig, key(Key::End, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (s, l) = st.window_f64();
    assert!((s + l - cap.end_ns() as f64).abs() < 1.0, "End");
}

// ── Флажки ──────────────────────────────────────────────────────────────

/// M — флажок в момент курсора (событие, меню «Флажки (1)»); клик по
/// флажку на линейке — окно с ним посередине.
#[test]
fn flags_drop_at_the_cursor_and_click_goes_to_them() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1300.0, 800.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(
        cap.start_ns() + 200 * MS,
        cap.start_ns() + 300 * MS,
    ));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let p = pos2(body.left() + body.width() * 0.8, body.bottom() - 4.0);
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let t = st.time_at_x(p.x).unwrap();
    let (out, e) = frame(&rig, key(Key::M, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = out;
    assert!(e.flags_changed, "событие флажков");
    assert_eq!(st.flags().len(), 1);
    assert!((st.flags()[0].time_ns as f64 - t).abs() <= 1.0);
    assert_eq!(st.flags()[0].label, "1");
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(
        out.has_text(&format!("{} (1)", theme.strings.flags)),
        "меню флажков"
    );
    assert!(out.has_text("1"), "подпись на линейке");
    // Клик по флажку на линейке.
    let ruler = ruler_rect(&st, &cfg);
    let x = st.x_at_time(st.flags()[0].time_ns as f64).unwrap();
    let q = pos2(x + 1.0, ruler.center().y);
    let _ = frame(&rig, hover(q), &cap, &cfg, &mut st);
    let _ = frame(&rig, ev::click(q, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (s, l) = st.window_f64();
    assert!(
        (s + l / 2.0 - st.flags()[0].time_ns as f64).abs() < 1.0,
        "флажок посередине"
    );
    assert!((l - 100.0 * MS as f64).abs() < 1.0, "длина та же");
    assert!(st.selection().is_none(), "клик по линейке — не выделение");
}

// ── Справка ─────────────────────────────────────────────────────────────

/// «?» над панелью открывает справку строками текущего языка; Esc
/// закрывает; английская тема — английский текст.
#[test]
fn question_mark_opens_help_in_the_current_language() {
    let cap = recorded(10);
    let cfg = file_cfg();
    let rig = Rig::new([1300.0, 900.0]);
    for theme in [ProfTheme::dark(), ProfTheme::dark().english()] {
        let mut st = ProfState::new();
        let draw = |events: Vec<Event>, st: &mut ProfState| {
            rig.frame(events, |ui| {
                let _ = prof_view(ui, Id::new("prof"), &cap, &cfg, &theme, st);
            })
        };
        let _ = draw(vec![], &mut st);
        let c = st.timeline_rect().center();
        let _ = draw(hover(c), &mut st);
        let _ = draw(ev::key(Key::Questionmark, Modifiers::NONE), &mut st);
        assert!(st.help_open());
        let out = draw(vec![], &mut st);
        let rows = theme.strings.help_rows();
        for row in rows {
            let action = row.split_once('\t').unwrap().1;
            assert!(
                out.has_text(action),
                "строка справки {action:?}: {:?}",
                out.texts()
            );
        }
        assert!(out.has_text(&theme.strings.help_title));
        let _ = draw(ev::key(Key::Escape, Modifiers::NONE), &mut st);
        assert!(!st.help_open(), "Esc закрывает");
    }
}
