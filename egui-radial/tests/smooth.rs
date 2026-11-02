//! Плавность анимаций (Task 18, ревью T17 п. 18–21): чипы при быстрой смене
//! раскрытого узла не прыгают, комета разгоняется и тормозит (одна функция
//! времени), смена страницы — вылет узлов новой страницы и простой после.
//!
//! Стенд: часы по 1/60 с, панель `show_in` 480 × 480 с центром `C`, у
//! каждого узла по два ребёнка (чипы — пилюли, единственные `RectShape`
//! сцены; комета — круг радиуса 5 цветом акцента).

use std::cell::RefCell;
use std::time::Duration;

use egui::epaint::Shape as EShape;
use egui::{Color32, Pos2, Rect, Ui, Vec2, Visuals};
use egui_radial::{Child, Node, Orbit, Radial, RadialId, RadialState, RadialStyle, Size};
use egui_test_rig::{FrameOutput, Rig};

const C: Pos2 = Pos2::new(300.0, 300.0);
const DT: f64 = 1.0 / 60.0;
const ACCENT: Color32 = Color32::from_rgb(1, 200, 90);

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.accent = ACCENT;
    s
}

fn radial(n: usize) -> Radial<'static, u32> {
    const L: [&str; 10] = [
        "Альфа",
        "Бета",
        "Гамма",
        "Дельта",
        "Эпсилон",
        "Дзета",
        "Эта",
        "Тета",
        "Йота",
        "Каппа",
    ];
    let mut r = Radial::new();
    for (i, l) in L.iter().take(n).enumerate() {
        r.push(
            Node::new(*l, i as u32)
                .id(("n", i))
                .child(Child::new("Раз", 1).id(("c1", i)))
                .child(Child::new("Два", 2).id(("c2", i))),
        );
    }
    r
}

struct Scene {
    rig: Rig,
    state: RefCell<RadialState>,
    nodes: usize,
    capacity: usize,
}

impl Scene {
    fn new(nodes: usize, capacity: usize) -> Self {
        Self {
            rig: Rig::new([600.0, 600.0]).dt(DT).warmed_up(),
            state: RefCell::default(),
            nodes,
            capacity,
        }
    }
    fn frame(&self) -> FrameOutput {
        self.rig.frame(vec![], |ui: &mut Ui| {
            let _ = Orbit::new("smooth")
                .style(style())
                .size(Size::Fixed(480.0))
                .capacity(self.capacity)
                .show_in(
                    ui,
                    Rect::from_center_size(C, Vec2::splat(480.0)),
                    &radial(self.nodes),
                    &mut self.state.borrow_mut(),
                );
        })
    }
    /// Кадры до простоя (с запасом на два кадра egui).
    fn settle(&self) -> usize {
        for n in 0..300 {
            if self.frame().repaint_delay() == Duration::MAX {
                return n;
            }
        }
        panic!("анимация не кончается");
    }
}

/// Наибольшая ширина пилюли-чипа кадра (0 — чипов нет).
fn max_chip_w(out: &FrameOutput) -> f32 {
    out.rects()
        .iter()
        .map(|r| r.rect.width())
        .fold(0.0, f32::max)
}

#[test]
fn fast_switch_of_open_node_does_not_jump_chips() {
    let s = Scene::new(4, 8);
    s.settle();
    s.state
        .borrow_mut()
        .set_open(Some(RadialId::new(("n", 0usize))));
    // Чипы A — на трети пути.
    let (mut prev, mut step) = (0.0, 0.0_f32);
    for _ in 0..8 {
        let w = max_chip_w(&s.frame());
        step = step.max(w - prev);
        prev = w;
    }
    assert!(prev > 0.0, "чипы A видны");
    // Смена на B посреди анимации: B — с нуля, A гаснут на месте с позы
    // момента смены (A2: та, что была бы без смены, — на шаг кадра дальше);
    // ни один чип не прыгает больше шага анимации.
    s.state
        .borrow_mut()
        .set_open(Some(RadialId::new(("n", 2usize))));
    let w = max_chip_w(&s.frame());
    assert!(
        w <= prev + step + 0.5,
        "чип не прыгает при смене раскрытого: было {prev}, стало {w} (шаг {step})"
    );
    // Дальше уходящие стоят на месте.
    assert!(max_chip_w(&s.frame()) <= w + 0.5);
    // И всё кончается простоем; чипы B — полного размера.
    s.settle();
    let full = max_chip_w(&s.frame());
    assert!(full > prev, "чипы B раскрылись: {full}");
}

/// Положение кометы (центр круга радиуса 5 цветом акцента).
fn comet(out: &FrameOutput) -> Option<Pos2> {
    out.flat().iter().find_map(|s| match s {
        EShape::Circle(c) if (c.radius - 5.0).abs() < 1e-3 && c.fill == ACCENT => Some(c.center),
        _ => None,
    })
}

#[test]
fn comet_eases_in_and_out_along_the_ring() {
    let s = Scene::new(8, 8);
    s.state.borrow_mut().select(RadialId::new(("n", 0usize)));
    s.settle();
    let start = comet(&s.frame()).expect("комета у выбранного");
    s.state.borrow_mut().select(RadialId::new(("n", 3usize)));
    let mut pts = vec![start];
    for _ in 0..80 {
        let out = s.frame();
        pts.push(comet(&out).expect("комета видна"));
        if out.repaint_delay() == Duration::MAX {
            break;
        }
    }
    let steps: Vec<f32> = pts.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let moving: Vec<f32> = steps.iter().copied().filter(|d| *d > 1e-3).collect();
    assert!(moving.len() > 10, "перелёт идёт кадрами: {}", moving.len());
    let mean = moving.iter().sum::<f32>() / moving.len() as f32;
    let peak = moving.iter().copied().fold(0.0, f32::max);
    // Разгон и торможение: первый и последний шаги заметно меньше среднего,
    // пик — в середине пути, без скачков.
    assert!(
        moving[0] < 0.5 * mean,
        "разгон: {} при среднем {mean}",
        moving[0]
    );
    assert!(
        moving[moving.len() - 1] < 0.5 * mean,
        "торможение: {} при среднем {mean}",
        moving[moving.len() - 1]
    );
    // У `cubic_in_out` пиковая скорость втрое выше средней — больше значит
    // скачок; соседние шаги различаются плавно.
    assert!(
        peak < 3.3 * mean,
        "без скачка: пик {peak} при среднем {mean}"
    );
    for w in moving.windows(2) {
        assert!(
            (w[1] - w[0]).abs() < 0.35 * peak,
            "рывок между кадрами: {} → {}",
            w[0],
            w[1]
        );
    }
    // Пик — в середине пути, а не у краёв.
    let at = moving.iter().position(|&d| d == peak).unwrap_or(0);
    assert!(
        at > moving.len() / 5 && at < moving.len() * 4 / 5,
        "пик скорости в середине: {at} из {}",
        moving.len()
    );
}

#[test]
fn page_change_flies_new_nodes_and_ends_idle() {
    // 10 узлов при вместимости 4: по 3 узла и «Ещё».
    let s = Scene::new(10, 4);
    s.settle();
    s.state.borrow_mut().set_page(1);
    let first = s.frame();
    // Первый кадр новой страницы: узлы ещё у центра (вылет с нуля) —
    // ни одного круга узла на радиусе кольца.
    let ring = style().ring_radius;
    let on_ring = |out: &FrameOutput| {
        out.flat()
            .iter()
            .filter(|s| match s {
                EShape::Circle(c) => {
                    ((c.center - C).length() - ring).abs() < 2.0 && c.radius > 10.0
                }
                _ => false,
            })
            .count()
    };
    assert_eq!(on_ring(&first), 0, "узлы новой страницы вылетают от центра");
    let frames = s.settle();
    // Вылет — длительность ступеньки узлов (0,55 + 3·0,04 с) и два кадра egui.
    assert!(
        frames <= 46,
        "простой после смены страницы: {frames} кадров"
    );
    assert_eq!(on_ring(&s.frame()), 4, "все места страницы на кольце");
}
