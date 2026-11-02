//! Перехват чипов (A2, спека §7.5, §7.9): переход каждого чипа — по своему
//! ключу. Уходящий чип гаснет на месте с той позы, что была показана в
//! момент перехвата; вернувшийся ключ — та же запись (без копии-призрака);
//! уходящие чипы, пока видны, поглощают ввод без действия.
//!
//! Стенд: часы по 1/60 с, `Orbit::show_in` 480 × 480 с центром `C`, у узла
//! `X` три ребёнка с подписями `X1`, `X2`, `X3` (по подписи чип находится в
//! кадре однозначно). Те же сценарии — у `HexOrbit` (волна 5: скошенные
//! чипы сот — меш, а не `RectShape`).

use std::cell::RefCell;
use std::time::Duration;

use egui::{Id, Pos2, Rect, Sense, Ui, Vec2, Visuals};
use egui_radial::{
    Child, HexOrbit, Node, Orbit, Radial, RadialEvent, RadialId, RadialState, RadialStyle, Size,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const C: Pos2 = Pos2::new(300.0, 300.0);
const DT: f64 = 1.0 / 60.0;
const PARENTS: [&str; 4] = ["A", "B", "C", "D"];

fn style() -> RadialStyle {
    RadialStyle::from_visuals(&Visuals::dark())
}

fn radial() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for (i, p) in PARENTS.iter().enumerate() {
        let mut n = Node::new(*p, i as u32).id(*p);
        for k in 1..=3 {
            let l = format!("{p}{k}");
            n = n.child(Child::new(l.clone(), 10 * i as u32 + k).id(l));
        }
        r.push(n);
    }
    r
}

struct Scene {
    rig: Rig,
    state: RefCell<RadialState>,
    animate: bool,
    /// Вид `HexOrbit` (скошенные чипы) вместо `Orbit`.
    hex: bool,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world: RefCell<bool>,
}

/// Оба вида: `Orbit` (овальные чипы) и `HexOrbit` (скошенные).
const VIEWS: [bool; 2] = [false, true];

impl Scene {
    fn new(hex: bool) -> Self {
        Self::with(true, hex)
    }
    fn with(animate: bool, hex: bool) -> Self {
        Self {
            rig: Rig::new([600.0, 600.0]).dt(DT).warmed_up(),
            state: RefCell::default(),
            animate,
            hex,
            events: RefCell::default(),
            world: RefCell::new(false),
        }
    }
    fn frame_with(&self, events: Vec<egui::Event>) -> FrameOutput {
        self.rig.frame(events, |ui: &mut Ui| {
            let world = ui.interact(ui.max_rect(), Id::unique("world"), Sense::click());
            let rect = Rect::from_center_size(C, Vec2::splat(480.0));
            let st = &mut self.state.borrow_mut();
            let out = if self.hex {
                HexOrbit::new("exit")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .animate(self.animate)
                    .show_in(ui, rect, &radial(), st)
            } else {
                Orbit::new("exit")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .animate(self.animate)
                    .show_in(ui, rect, &radial(), st)
            };
            self.events.borrow_mut().extend(out.events);
            *self.world.borrow_mut() |= world.clicked();
        })
    }
    fn frame(&self) -> FrameOutput {
        self.frame_with(vec![])
    }
    fn open(&self, p: Option<&str>) {
        self.state.borrow_mut().set_open(p.map(RadialId::new));
    }
    /// Кадры до простоя.
    fn settle(&self) -> usize {
        for n in 0..400 {
            if self.frame().repaint_delay() == Duration::MAX {
                return n;
            }
        }
        panic!("анимация не кончается");
    }
}

/// Прямоугольник пилюли чипа с подписью `label` (пилюля — `RectShape`,
/// содержащий подпись; скошенный чип сот — ограничивающий прямоугольник
/// меша тела) и непрозрачность подписи.
fn chip(out: &FrameOutput, label: &str) -> Option<(Rect, u8)> {
    let hits: Vec<_> = out
        .text_hits()
        .into_iter()
        .filter(|t| t.text == label)
        .collect();
    assert!(
        hits.len() <= 1,
        "{label}: одна запись на ключ, без копии: {}",
        hits.len()
    );
    let t = hits.into_iter().next()?;
    let c = t.pos + t.galley.size() * 0.5;
    let meshes = out.flat().into_iter().filter_map(|s| match s {
        egui::Shape::Mesh(m) => {
            let b = m.calc_bounds();
            b.is_positive().then_some(b)
        }
        _ => None,
    });
    let rect = out
        .rects()
        .into_iter()
        .map(|r| r.rect)
        .chain(meshes)
        .filter(|r| r.contains(c) && r.height() < 60.0)
        // Подпись — по центру своего чипа: соседний чип, вылетающий поверх
        // и накрывший точку, — дальше центром.
        .min_by(|a, b| {
            let d = |r: &Rect| (r.center() - c).length();
            d(a).total_cmp(&d(b)).then(a.area().total_cmp(&b.area()))
        })?;
    Some((rect, t.color.a()))
}

fn labels(p: &str) -> [String; 3] {
    [1, 2, 3].map(|k| format!("{p}{k}"))
}

/// Обрыв (красный тест до A2): A → B → C. Чипы A, уже гаснущие после смены
/// на B, не исчезают в кадре смены на C — каждый доигрывает свой уход.
#[test]
fn abc_switch_keeps_exiting_chips_of_a() {
    for hex in VIEWS {
        let s = Scene::new(hex);
        s.settle();
        s.open(Some("A"));
        s.settle();
        s.open(Some("B"));
        for _ in 0..3 {
            let out = s.frame();
            assert!(chip(&out, "A1").is_some(), "A уходит");
        }
        s.open(Some("C"));
        let out = s.frame();
        for l in labels("A") {
            assert!(chip(&out, &l).is_some(), "{l} обрывается при смене B → C");
        }
        s.settle();
    }
}

/// Поза в момент перехвата — ровно та, что была бы без перехвата (двойник
/// без смены), дальше чип стоит на месте и гаснет по `smoothstep`; через
/// `T_exit` его нет; затем простой.
#[test]
fn interrupt_snapshots_shown_pose_and_fades_in_place() {
    for hex in VIEWS {
        for k in [2usize, 5, 9, 14, 30] {
            let (a, b) = (Scene::new(hex), Scene::new(hex));
            for s in [&a, &b] {
                s.settle();
                s.open(Some("A"));
                for _ in 0..k {
                    let _ = s.frame();
                }
            }
            a.open(Some("B"));
            let (oa, ob) = (a.frame(), b.frame());
            let mut tracked = Vec::new();
            for l in labels("A") {
                let (got, want) = (chip(&oa, &l), chip(&ob, &l));
                assert_eq!(got, want, "k {k} {l}: поза в момент перехвата");
                if let Some(g) = got {
                    tracked.push((l, g));
                }
            }
            assert!(k < 5 || !tracked.is_empty(), "k {k}: чипы A видны");
            // Гаснут на месте: прямоугольник тот же, непрозрачность убывает.
            let mut prev: Vec<u8> = tracked.iter().map(|(_, (_, a))| *a).collect();
            let mut gone_at = None;
            for f in 1..40 {
                let out = a.frame();
                let mut any = false;
                for (i, (l, (rect, _))) in tracked.iter().enumerate() {
                    if let Some((r, al)) = chip(&out, l) {
                        any = true;
                        assert_eq!(r, *rect, "k {k} {l}: на месте");
                        assert!(al <= prev[i], "k {k} {l}: гаснет монотонно");
                        prev[i] = al;
                    }
                }
                if !any {
                    gone_at = Some(f);
                    break;
                }
            }
            if !tracked.is_empty() {
                // T_exit = 0,18 с при скорости 1 — 11 кадров по 1/60 с.
                let f = gone_at.expect("уход кончается");
                assert!((10..=12).contains(&f), "k {k}: ушли за {f} кадров");
            }
            let n = a.settle();
            assert!(n < 60, "k {k}: простой через {n} кадров");
        }
    }
}

/// Вернувшийся ключ: A → B → A посреди ухода — те же записи, без копий;
/// чипы A возвращаются к своим местам плавно, с показанной позы.
#[test]
fn returning_key_retargets_same_record() {
    for hex in VIEWS {
        let s = Scene::new(hex);
        s.settle();
        s.open(Some("A"));
        s.settle();
        let full: Vec<_> = labels("A")
            .map(|l| chip(&s.frame(), &l).expect("A"))
            .to_vec();
        s.open(Some("B"));
        for _ in 0..4 {
            let _ = s.frame();
        }
        let before: Vec<_> = labels("A")
            .map(|l| chip(&s.frame(), &l).expect("уходит"))
            .to_vec();
        s.open(Some("A"));
        let out = s.frame();
        let mut last: Vec<_> = Vec::new();
        for (i, l) in labels("A").iter().enumerate() {
            let (r, al) = chip(&out, l).expect("вернулся");
            // В кадре возврата — поза ухода в этот момент (на месте, тусклее
            // прошлого кадра ровно на шаг гашения), дальше — только ярче.
            assert_eq!(r, before[i].0, "{l}: с показанной позы");
            assert!(al <= before[i].1 && al > 0, "{l}: непрерывно");
            last.push(al);
        }
        for _ in 0..12 {
            let out = s.frame();
            for (i, l) in labels("A").iter().enumerate() {
                let (_, al) = chip(&out, l).expect("виден");
                assert!(al >= last[i], "{l}: не тускнеет при возврате");
                last[i] = al;
            }
        }
        s.settle();
        let out = s.frame();
        for (i, l) in labels("A").iter().enumerate() {
            assert_eq!(chip(&out, l), Some(full[i]), "{l}: на месте полностью");
        }
    }
}

/// Уходящий видимый чип поглощает нажатие без действия; погасший — нет
/// (клик уходит миру).
#[test]
fn exiting_chips_absorb_while_visible() {
    for hex in VIEWS {
        let s = Scene::new(hex);
        s.settle();
        s.open(Some("A"));
        s.settle();
        let (rect, _) = chip(&s.frame(), "A2").expect("A2");
        let at = rect.center();
        s.open(Some("D"));
        let _ = s.frame();
        let _ = s.frame_with(vec![egui::Event::PointerMoved(at)]);
        s.events.borrow_mut().clear();
        *s.world.borrow_mut() = false;
        let _ = s.frame_with(ev::click(at, egui::Modifiers::NONE));
        let _ = s.frame();
        assert!(!*s.world.borrow(), "видимый уходящий чип поглощает");
        assert!(
            !s.events
                .borrow()
                .iter()
                .any(|e| matches!(e, RadialEvent::Action(_) | RadialEvent::Opened(_))),
            "без действия: {:?}",
            s.events.borrow()
        );
        s.settle();
        s.state.borrow_mut().set_open(None);
        s.settle();
        *s.world.borrow_mut() = false;
        let _ = s.frame_with(vec![egui::Event::PointerMoved(at)]);
        let _ = s.frame_with(ev::click(at, egui::Modifiers::NONE));
        let _ = s.frame();
        assert!(*s.world.borrow(), "погасший — миру");
    }
}

/// `animate(false)`: смена раскрытого — уходящих нет в том же кадре.
#[test]
fn no_animation_means_instant_exit() {
    for hex in VIEWS {
        let s = Scene::with(false, hex);
        let _ = s.frame();
        s.open(Some("A"));
        let out = s.frame();
        assert!(chip(&out, "A1").is_some());
        s.open(Some("B"));
        let out = s.frame();
        assert!(chip(&out, "A1").is_none(), "без анимации — сразу");
        assert!(chip(&out, "B1").is_some());
        assert_eq!(s.frame().repaint_delay(), Duration::MAX);
    }
}

/// Детерминированный генератор (xorshift64*).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Оракул — эталонная неограниченная коллекция переходов по ключам:
/// чип, видимый в кадре перехвата `τ`, стоит на месте, его непрозрачность —
/// `a_τ·(1 − E(v))`, `E(v) = 3v² − 2v³`, `v = (t − τ)/T_exit` (±2 единицы
/// округления; пока она не меньше 3 — виден), после `T_exit` его нет, если
/// ключ не вернулся; один ключ — одна запись; последовательности
/// A→B→C→A… со случайными интервалами 0–300 мс; конечный простой.
#[test]
fn random_switches_match_unbounded_reference() {
    for hex in VIEWS {
        const T_EXIT: f64 = 0.18;
        struct Ref {
            t0: f64,
            rect: Option<Rect>,
            a0: Option<f32>,
        }
        let ease = |v: f64| {
            let v = v.clamp(0.0, 1.0) as f32;
            v * v * (3.0 - 2.0 * v)
        };
        let mut checked = 0;
        for seed in 1..=12u64 {
            let s = Scene::new(hex);
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            s.settle();
            let mut exits: std::collections::HashMap<String, Ref> = Default::default();
            let mut current: Option<&str> = None;
            let mut prev_out = s.frame();
            for _ in 0..30 {
                let next = match rng.below(5) {
                    0 => None,
                    i => Some(PARENTS[(i - 1) as usize]),
                };
                if next != current {
                    // Уходят чипы прошлого раскрытого, видимые в прошлом кадре
                    // (видимость растёт — в кадре перехвата они тоже видны).
                    if let Some(p) = current {
                        for l in labels(p) {
                            if chip(&prev_out, &l).is_some() {
                                let t0 = s.rig.time() + DT;
                                exits.insert(
                                    l,
                                    Ref {
                                        t0,
                                        rect: None,
                                        a0: None,
                                    },
                                );
                            }
                        }
                    }
                    if let Some(p) = next {
                        for l in labels(p) {
                            exits.remove(&l);
                        }
                    }
                    current = next;
                    s.open(current);
                }
                let frames = rng.below(19); // 0–300 мс
                for _ in 0..=frames {
                    let out = s.frame();
                    let now = s.rig.time();
                    exits.retain(|l, e| {
                        let v = (now - e.t0) / T_EXIT;
                        let got = chip(&out, l);
                        if v >= 1.0 - 1e-9 {
                            assert!(got.is_none(), "seed {seed} {l}: ушёл за T_exit");
                            return false;
                        }
                        let Some(a0) = e.a0 else {
                            let (r, a) =
                                got.unwrap_or_else(|| panic!("seed {seed} {l}: виден в τ"));
                            e.rect = Some(r);
                            e.a0 = Some(f32::from(a));
                            return true;
                        };
                        let want = a0 * (1.0 - ease(v));
                        match got {
                            Some((r, a)) => {
                                assert_eq!(Some(r), e.rect, "seed {seed} {l}: на месте");
                                let d = (f32::from(a) - want).abs();
                                assert!(d <= 2.0, "seed {seed} {l}: v {v:.3} {a} ≠ {want:.1}");
                                checked += 1;
                            }
                            None => {
                                assert!(want < 3.0, "seed {seed} {l}: виден до T_exit ({want:.1})")
                            }
                        }
                        true
                    });
                    prev_out = out;
                }
            }
            let n = s.settle();
            assert!(n < 80, "seed {seed}: простой через {n} кадров");
        }
        assert!(checked > 200, "проверено кадров ухода: {checked}");
    }
}

/// Сворачивающиеся к хабу узлы, пока видны, поглощают нажатие без действия
/// (§7.9); после конца анимации — клик миру.
#[test]
fn collapsing_nodes_absorb_while_visible() {
    let s = Scene::new(false);
    s.settle();
    let top = Pos2::new(C.x, C.y - style().ring_radius);
    s.state.borrow_mut().collapsed = true;
    let _ = s.frame_with(vec![egui::Event::PointerMoved(top)]);
    s.events.borrow_mut().clear();
    *s.world.borrow_mut() = false;
    let _ = s.frame_with(ev::click(top, egui::Modifiers::NONE));
    let _ = s.frame();
    assert!(!*s.world.borrow(), "видимый сворачивающийся узел поглощает");
    assert!(
        !s.events
            .borrow()
            .iter()
            .any(|e| matches!(e, RadialEvent::Action(_) | RadialEvent::Selected(_))),
        "без действия: {:?}",
        s.events.borrow()
    );
    s.settle();
    *s.world.borrow_mut() = false;
    let _ = s.frame_with(ev::click(top, egui::Modifiers::NONE));
    let _ = s.frame();
    assert!(*s.world.borrow(), "свёрнутая — клик мимо хаба миру");
}
