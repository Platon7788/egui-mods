//! Живые значения (Task 13, спека §7.6): бейдж, кольцо прогресса,
//! индикатор и статус хаба меняются только при смене данных приложения —
//! развёртка кольца и «подпрыгивание» бейджа, потом ни одного кадра.
//!
//! Сцена: экран 600 × 600, `Orbit::show_in` в квадрате 480 с центром
//! (300, 300) — стиль не масштабируется (кольцо 124, узел 25, хаб 30).
//! Бейдж-число — скруглённый прямоугольник цвета `warn` высотой 16 (в покое);
//! кольцо прогресса — дуга цвета `accent` от верха узла по часовой.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::{Color32, Pos2, Rect, Shape, Ui, Vec2, Visuals, vec2};
use egui_radial::{Badge, Hub, Node, Orbit, Radial, RadialState, RadialStyle, Size};
use egui_test_rig::{FrameOutput, Rig};

const C: Pos2 = Pos2::new(300.0, 300.0);
const RING: f32 = 124.0;
/// Радиус оси кольца прогресса узла: 25 − 1,75 (контур 1 px и зазор 0,75,
/// B1) − половина штриха 2.
const NODE_ARC: f32 = 22.25;
/// То же у хаба (30 − 1,75 − 1).
const HUB_ARC: f32 = 27.25;
const WARN: Color32 = Color32::from_rgb(250, 200, 5);
const ACCENT: Color32 = Color32::from_rgb(250, 3, 4);
/// Высота бейджа-числа в покое при 480 pt.
const BADGE_H: f32 = 16.0;

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.warn = WARN;
    s.accent = ACCENT;
    s
}

fn node(i: usize, n: usize) -> Pos2 {
    let a = (-90.0 + 360.0 * i as f32 / n as f32).to_radians();
    C + RING * vec2(a.cos(), a.sin())
}

fn rig() -> Rig {
    Rig::new([600.0, 600.0]).warmed_up()
}

/// Данные «приложения».
struct Vals {
    /// Бейдж узла «A».
    count: Cell<Option<u32>>,
    /// Прогресс узла «B» (NaN — нет).
    progress: Cell<f32>,
    /// Индикатор «C».
    gauge: Cell<f32>,
    /// Добавить узел «E» (прогресс 0,7, бейдж 4).
    extra: Cell<bool>,
    hub_progress: Cell<f32>,
    hub_badge: Cell<Option<u32>>,
}

impl Default for Vals {
    fn default() -> Self {
        Self {
            count: Cell::new(Some(3)),
            progress: Cell::new(0.3),
            gauge: Cell::new(0.5),
            extra: Cell::new(false),
            hub_progress: Cell::new(f32::NAN),
            hub_badge: Cell::new(None),
        }
    }
}

fn radial(v: &Vals) -> Radial<'static, u32> {
    let mut a = Node::new("A", 1).id("a");
    if let Some(n) = v.count.get() {
        a = a.badge(Badge::count(n));
    }
    let mut r = Radial::new()
        .node(a)
        .node(Node::new("B", 2).id("b").progress(v.progress.get()))
        .node(Node::gauge("C", v.gauge.get()).id("c"))
        .node(Node::new("D", 4).id("d"));
    if v.extra.get() {
        r.push(
            Node::new("E", 5)
                .id("e")
                .progress(0.7)
                .badge(Badge::count(4)),
        );
    }
    r
}

struct Scene {
    rig: Rig,
    v: Vals,
    state: RefCell<RadialState>,
    capacity: Cell<usize>,
    animate: Cell<bool>,
}

impl Scene {
    fn new() -> Self {
        Self::with(rig(), RadialState::default())
    }

    fn with(rig: Rig, state: RadialState) -> Self {
        Self {
            rig,
            v: Vals::default(),
            state: RefCell::new(state),
            capacity: Cell::new(8),
            animate: Cell::new(true),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let mut hub = Hub::new();
        if let Some(n) = self.v.hub_badge.get() {
            hub = hub.badge(Badge::count(n));
        }
        hub = hub.progress(self.v.hub_progress.get());
        let _ = Orbit::new("live")
            .style(style())
            .size(Size::Fixed(480.0))
            .capacity(self.capacity.get())
            .animate(self.animate.get())
            .hub(hub)
            .show_in(
                ui,
                Rect::from_center_size(C, Vec2::splat(480.0)),
                &radial(&self.v),
                &mut self.state.borrow_mut(),
            );
    }

    fn frame(&self) -> FrameOutput {
        self.rig.frame(vec![], |ui| self.draw(ui))
    }

    fn settle(&self) -> FrameOutput {
        let out = self.rig.settle(3, |ui| self.draw(ui));
        assert_eq!(out.repaint_delay(), Duration::MAX, "сцена успокоилась");
        out
    }

    /// Кадры до простоя: (число кадров с запросом, все кадры).
    fn run_until_idle(&self) -> (usize, Vec<FrameOutput>) {
        let mut busy = 0;
        let mut outs = Vec::new();
        loop {
            let out = self.frame();
            let idle = out.repaint_delay() == Duration::MAX;
            outs.push(out);
            if idle {
                return (busy, outs);
            }
            busy += 1;
            assert!(busy < 300, "анимация не кончается");
        }
    }
}

/// Высоты бейджей-чисел кадра (прямоугольники цвета `warn`).
fn badge_heights(out: &FrameOutput) -> Vec<f32> {
    out.rects_with_fill(WARN)
        .iter()
        .map(|r| r.rect.height())
        .collect()
}

/// Наибольшая высота бейджа (0 — бейджей нет).
fn badge_h(out: &FrameOutput) -> f32 {
    badge_heights(out).into_iter().fold(0.0, f32::max)
}

/// Развёртка кольца прогресса вокруг `c` радиусом `r`, градусы: дуги —
/// меши (B4), развёртка — по углам сплошных вершин цвета `ACCENT` у оси
/// (от верха по часовой); без разрыва больше 12° — полный круг.
fn sweep(out: &FrameOutput, c: Pos2, r: f32) -> Option<f32> {
    let mut angs: Vec<f32> = Vec::new();
    for s in out.flat() {
        if let Shape::Mesh(m) = s {
            for v in &m.vertices {
                let d = v.pos - c;
                if v.color == ACCENT && (d.length() - r).abs() < 1.6 {
                    angs.push((d.y.atan2(d.x).to_degrees() + 90.0).rem_euclid(360.0));
                }
            }
        }
    }
    if angs.is_empty() {
        return None;
    }
    angs.sort_by(f32::total_cmp);
    let wrap = angs[0] + 360.0 - angs[angs.len() - 1];
    let gap = angs.windows(2).map(|w| w[1] - w[0]).fold(wrap, f32::max);
    if gap < 12.0 {
        return Some(360.0);
    }
    // Начало — у верха (угол чуть меньше 360 — это 0).
    Some(
        angs.iter()
            .map(|&a| if a > 359.0 { a - 360.0 } else { a })
            .fold(0.0, f32::max),
    )
}

fn approx(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| (a - b).abs() < 0.6)
}

#[test]
fn badge_change_animates_then_stops() {
    let s = Scene::new();
    let out = s.settle();
    assert_eq!(badge_heights(&out), vec![BADGE_H], "бейдж в покое");

    s.v.count.set(Some(4));
    let first = s.frame();
    assert_eq!(
        first.repaint_delay(),
        Duration::ZERO,
        "смена числа — анимация началась"
    );
    let (busy, outs) = s.run_until_idle();
    let peak = outs.iter().map(badge_h).fold(badge_h(&first), f32::max);
    assert!(peak > BADGE_H + 2.0, "бейдж подпрыгнул: {peak}");
    assert!(busy >= 3, "подпрыгивание длится несколько кадров: {busy}");
    assert!(busy < 60, "и кончается: {busy}");
    for _ in 0..3 {
        let out = s.frame();
        assert_eq!(out.repaint_delay(), Duration::MAX, "после — простой");
        assert_eq!(badge_heights(&out), vec![BADGE_H]);
    }

    // Без анимации — число сразу, без кадров.
    s.animate.set(false);
    let _ = s.settle();
    s.v.count.set(Some(5));
    let out = s.frame();
    assert_eq!(
        badge_heights(&out),
        vec![BADGE_H],
        "animate(false): без подпрыгивания"
    );
    let out = s.frame();
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "animate(false): простой"
    );
}

#[test]
fn progress_ring_changes_only_on_data_change() {
    let s = Scene::new();
    let b = node(1, 4);
    let g = node(2, 4);
    let out = s.settle();
    assert!(
        approx(sweep(&out, b, NODE_ARC), 0.3 * 360.0),
        "{:?}",
        sweep(&out, b, NODE_ARC)
    );
    assert!(approx(sweep(&out, g, NODE_ARC), 180.0));

    // Те же данные — ни кадра, та же дуга.
    for _ in 0..5 {
        let out = s.frame();
        assert_eq!(out.repaint_delay(), Duration::MAX);
        assert!(approx(sweep(&out, b, NODE_ARC), 108.0));
    }
    // Шум пересчёта (меньше 1/1000) кадров не будит.
    s.v.progress.set(0.300_01);
    let out = s.frame();
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "шум данных — без кадров"
    );
    assert!(approx(sweep(&out, b, NODE_ARC), 108.0));

    // Смена данных — развёртка к новому значению и простой.
    s.v.progress.set(0.8);
    s.v.gauge.set(0.2);
    let first = s.frame();
    assert_eq!(first.repaint_delay(), Duration::ZERO, "развёртка началась");
    let (busy, outs) = s.run_until_idle();
    assert!(busy >= 3, "развёртка длится: {busy}");
    let bs: Vec<f32> = outs
        .iter()
        .map(|o| sweep(o, b, NODE_ARC).expect("дуга B"))
        .collect();
    assert!(
        bs.windows(2).all(|w| w[1] >= w[0] - 1e-3),
        "растёт монотонно: {bs:?}"
    );
    assert!(
        bs.iter().any(|&x| x > 120.0 && x < 280.0),
        "промежуточные значения: {bs:?}"
    );
    assert!(approx(bs.last().copied(), 288.0), "{bs:?}");
    let gs: Vec<f32> = outs
        .iter()
        .map(|o| sweep(o, g, NODE_ARC).expect("дуга C"))
        .collect();
    assert!(
        gs.windows(2).all(|w| w[1] <= w[0] + 1e-3),
        "убывает: {gs:?}"
    );
    assert!(approx(gs.last().copied(), 72.0), "{gs:?}");
    for _ in 0..3 {
        assert_eq!(s.frame().repaint_delay(), Duration::MAX);
    }
}

#[test]
fn unchanged_data_zero_repaints() {
    let s = Scene::new();
    s.v.hub_badge.set(Some(7));
    s.v.hub_progress.set(0.4);
    s.v.extra.set(true);
    let _ = s.settle();
    // Модель пересобирается каждый кадр с теми же значениями.
    for i in 0..20 {
        let out = s.frame();
        assert_eq!(out.repaint_delay(), Duration::MAX, "кадр {i}");
    }
    // Свёрнутая со статусом хаба — тоже.
    s.state.borrow_mut().collapsed = true;
    let _ = s.run_until_idle();
    for i in 0..10 {
        assert_eq!(
            s.frame().repaint_delay(),
            Duration::MAX,
            "свёрнутая, кадр {i}"
        );
    }
}

#[test]
fn live_state_survives_page_change() {
    let s = Scene::new();
    // 4 узла при вместимости 3: страница 0 — A, B, «Ещё»; 1 — C, D, «К началу».
    s.capacity.set(3);
    let out = s.settle();
    assert_eq!(
        badge_heights(&out),
        vec![BADGE_H],
        "A с бейджем на странице 0"
    );

    // Смена страницы анимирована (вылет узлов новой страницы): ждём покоя.
    s.state.borrow_mut().page = 1;
    let _ = s.run_until_idle();
    let _ = s.settle();
    // Смена данных невидимого узла кадров не просит.
    s.v.count.set(Some(9));
    let out = s.frame();
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "A не на экране — без кадров"
    );
    assert!(badge_heights(&out).is_empty());

    // Возврат: изменение, случившееся без пользователя, показывается от
    // увиденного им числа — подпрыгиванием.
    s.state.borrow_mut().page = 0;
    let (busy, outs) = s.run_until_idle();
    let peak = outs.iter().map(badge_h).fold(0.0, f32::max);
    assert!(peak > BADGE_H + 2.0, "подпрыгнул при возврате: {peak}");
    assert!(busy >= 3);

    // Туда и обратно без смены данных — без подпрыгивания.
    s.state.borrow_mut().page = 1;
    let _ = s.run_until_idle();
    let _ = s.settle();
    s.state.borrow_mut().page = 0;
    let (_, outs) = s.run_until_idle();
    let peak = outs.iter().map(badge_h).fold(0.0, f32::max);
    assert!(
        (peak - BADGE_H).abs() < 0.01,
        "без смены — без анимации: {peak}"
    );
    assert_eq!(s.frame().repaint_delay(), Duration::MAX);
}

/// Решение: первая встреча узла (и «значения не было» → значение) рисует
/// итоговое значение сразу — без развёртки от нуля и без подпрыгивания.
#[test]
fn new_node_value_appears_without_sweep_from_zero_surprise() {
    let s = Scene::new();
    let out = s.settle();
    assert!(approx(sweep(&out, node(1, 4), NODE_ARC), 108.0), "B на 0,3");
    // Значение пропало (NaN): кольца нет, кадров нет.
    s.v.progress.set(f32::NAN);
    let out = s.frame();
    assert_eq!(sweep(&out, node(1, 4), NODE_ARC), None, "у B прогресса нет");
    assert_eq!(out.repaint_delay(), Duration::MAX);

    // Новый узел «E» с прогрессом и бейджем.
    s.v.extra.set(true);
    let out = s.frame();
    let e = node(4, 5);
    assert!(
        approx(sweep(&out, e, NODE_ARC), 0.7 * 360.0),
        "E сразу на 0,7: {:?}",
        sweep(&out, e, NODE_ARC)
    );
    assert!(
        badge_heights(&out)
            .iter()
            .all(|&h| (h - BADGE_H).abs() < 0.01),
        "новый бейдж — без подпрыгивания"
    );
    let out = s.rig.settle(2, |ui| s.draw(ui));
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "появление узла — без кадров"
    );

    // NaN → значение у виденного узла: сразу итоговое.
    s.v.progress.set(0.6);
    let out = s.frame();
    assert!(approx(sweep(&out, node(1, 5), NODE_ARC), 216.0));
    let out = s.rig.settle(2, |ui| s.draw(ui));
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "None → Some — без развёртки"
    );

    // Исчезновение узла — без кадров.
    s.v.extra.set(false);
    let out = s.rig.settle(2, |ui| s.draw(ui));
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "исчезновение — без кадров"
    );
}

#[test]
fn hub_status_value_change_animates_when_collapsed() {
    let mut st = RadialState::default();
    st.collapsed = true;
    let s = Scene::with(rig(), st);
    s.v.hub_progress.set(0.2);
    s.v.hub_badge.set(Some(1));
    let out = s.settle();
    assert!(
        approx(sweep(&out, C, HUB_ARC), 72.0),
        "{:?}",
        sweep(&out, C, HUB_ARC)
    );
    assert_eq!(badge_heights(&out), vec![BADGE_H], "только бейдж хаба");

    s.v.hub_progress.set(0.9);
    let first = s.frame();
    assert_eq!(first.repaint_delay(), Duration::ZERO);
    let (busy, outs) = s.run_until_idle();
    assert!(busy >= 3);
    let hs: Vec<f32> = outs
        .iter()
        .map(|o| sweep(o, C, HUB_ARC).expect("дуга хаба"))
        .collect();
    assert!(hs.iter().any(|&x| x > 80.0 && x < 320.0), "{hs:?}");
    assert!(approx(hs.last().copied(), 324.0), "{hs:?}");

    s.v.hub_badge.set(Some(2));
    let (_, outs) = s.run_until_idle();
    let peak = outs.iter().map(badge_h).fold(0.0, f32::max);
    assert!(peak > BADGE_H + 2.0, "бейдж хаба подпрыгнул: {peak}");
    assert_eq!(s.frame().repaint_delay(), Duration::MAX);
}

/// Большое число: на экране «99+», в AccessKit — полное значение.
#[test]
fn huge_badge_count_capped_on_screen_full_in_accesskit() {
    let s = Scene::with(rig().with_accesskit(), RadialState::default());
    s.v.count.set(Some(123_456));
    let out = s.rig.settle(3, |ui| s.draw(ui));
    assert!(out.has_text("99+"));
    assert!(!out.texts().iter().any(|t| t.contains("123456")));
    let update = out.accesskit_update().expect("AccessKit включён");
    let a = update
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("A"))
        .map(|(_, n)| n.clone())
        .expect("узел A");
    assert_eq!(a.value(), Some("123456"));
}
