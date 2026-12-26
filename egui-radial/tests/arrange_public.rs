//! Публичное расширение `egui_radial::arrange` (Task 12, R-A1, решение Q1):
//! внешний код реализует `Arrangement` целиком (все методы с умолчанием
//! переопределены — в сигнатурах нет закрытых типов), раскладывает места и
//! спрашивает соседей; встроенные виды после публикации рисуют то же, что до.
//! Рисовать свою раскладку пока нельзя (`CustomView` не публикуется).

use egui::{Pos2, Ui, Visuals, pos2};
use egui_radial::{
    Child, Fan, FanChildren, HexField, HexOrbit, Labels, Node, Orbit, Radial, RadialId,
    RadialState, RadialStyle, Size,
};
use egui_test_rig::{Rig, ev};

fn style() -> RadialStyle {
    RadialStyle::from_visuals(&Visuals::dark())
}

/// Пять действий, у узла 2 — три ребёнка (раскрывается).
fn nodes() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..5u32 {
        let mut node = Node::new(format!("Узел {i}"), i).id(("b", i));
        if i == 2 {
            for j in 0..3u32 {
                node = node.child(Child::new(format!("Ребёнок {j}"), 100 + j).id(("k", j)));
            }
        }
        r.push(node);
    }
    r
}

/// FNV-1a 64 по тексту.
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0001_0000_01b3)
    })
}

/// Отпечаток кадров встроенного вида: фигуры (с обрезкой) при раскрытом узле 2,
/// после клика в центр и кадр после; детерминирован (часы стенда управляемы).
fn fingerprint(kind: u8) -> (u64, usize) {
    let rig = Rig::new([1000.0, 640.0]).warmed_up();
    let r = nodes();
    let mut state = RadialState::default();
    state.set_open(Some(RadialId::new(("b", 2u32))));
    let rect = egui::Rect::from_center_size(pos2(300.0, 320.0), egui::Vec2::splat(480.0));
    let mut draw = |ui: &mut Ui| {
        match kind {
            0 => Orbit::new("v")
                .style(style())
                .size(Size::Fixed(480.0))
                .labels(Labels::Always)
                .animate(false)
                .show_in(ui, rect, &r, &mut state),
            1 => HexOrbit::new("v")
                .style(style())
                .size(Size::Fixed(480.0))
                .labels(Labels::Always)
                .animate(false)
                .show_in(ui, rect, &r, &mut state),
            2 => HexField::new("v")
                .style(style())
                .size(Size::Fixed(480.0))
                .labels(Labels::Always)
                .animate(false)
                .show_in(ui, rect, &r, &mut state),
            _ => Fan::new("v")
                .style(style())
                .size(Size::Fixed(480.0))
                .labels(Labels::Always)
                .children(FanChildren::Row)
                .animate(false)
                .show_in(ui, rect, &r, &mut state),
        };
    };
    rig.frame(vec![], &mut draw);
    let open = rig.frame(
        vec![egui::Event::PointerMoved(Pos2::new(300.0, 320.0))],
        &mut draw,
    );
    let out = rig.frame(
        ev::click(pos2(300.0, 320.0), egui::Modifiers::NONE),
        &mut draw,
    );
    let out2 = rig.frame(vec![], &mut draw);
    let text = format!(
        "{:?}|{:?}|{:?}",
        open.flat_clipped(),
        out.flat_clipped(),
        out2.flat_clipped()
    );
    // `max_rows` без ограничения — `usize::MAX`: эталон снят там, где usize — 64 бита.
    let text = text.replace(
        &format!("max_rows: {}", usize::MAX),
        &format!("max_rows: {}", u64::MAX),
    );
    (fnv(&text), text.len())
}

/// Отпечатки кадров встроенных видов, снятые до публикации (коммит
/// `2eaaf7d`): `(хеш, длина текста)` для `Orbit`, `HexOrbit`, `HexField`, `Fan`. Отпечаток `Fan` обновлён при
/// привязке осевых рёбер к сетке пикселей (вершины сдвинуты ≤ 0,5 px; длина
/// текста прежняя). Все четыре пересняты 01.12.2026 при переходе на egui 0.38:
/// `Debug` фигур получил новые поля epaint (`LayoutSection::wrap_indent`,
/// `TextFormat::background_margin`/`background_corner_radius`/`background_stroke`);
/// без них текст совпал с egui 0.37 символ в символ — кадры не изменились.
const BASELINE: [(u64, usize); 4] = [
    (11_620_587_442_245_920_567, 86_688),
    (15_259_717_159_680_353_342, 93_693),
    (12_113_459_168_851_952_740, 605_789),
    (15_112_896_523_692_055_662, 193_334),
];

#[test]
fn builtins_unchanged() {
    for (kind, want) in BASELINE.iter().enumerate() {
        let got = fingerprint(kind as u8);
        assert_eq!(&got, want, "вид {kind}: кадр изменился после публикации");
    }
}

mod external {
    use egui::{Align2, Rect, Vec2, pos2, vec2};
    use egui_radial::RadialStyle;
    use egui_radial::arrange::{
        Arrangement, Backdrop, ChildDeco, ChildIn, ChildMode, Decor, Dir, Fold, HubKind, Nav,
        NavHint, Params, Plate, Poly, Quadrant, Shape, Slot, layout_chips, ring_neighbor,
        scaled_style,
    };

    /// Квадратная сетка 3 × 3 из `Poly`. Переопределены **все** методы трейта.
    struct Grid3;

    const CELL: f32 = 60.0;

    fn cell(p: &Params<'_>, i: usize) -> Rect {
        let (col, row) = ((i % 3) as f32, (i / 3) as f32);
        let o = p.center - Vec2::splat(1.5 * CELL);
        Rect::from_min_size(o + vec2(col, row) * CELL, Vec2::splat(CELL - 4.0))
    }

    fn quad(r: Rect) -> [egui::Pos2; 4] {
        [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
    }

    impl Arrangement for Grid3 {
        fn fit_capacity(&self, _p: &Params<'_>) -> usize {
            9
        }

        fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
            out.clear();
            for i in 0..n.min(9) {
                let r = cell(p, i);
                let poly = Poly::new(&quad(r)).expect("квадрат");
                let angle = (r.center() - p.center).angle().to_degrees();
                out.push(
                    Slot::new(Shape::Poly(poly), angle)
                        .label(r.center_bottom(), Align2::CENTER_TOP)
                        .chip(r.center(), CELL, angle)
                        .order(i),
                );
            }
        }

        fn decor(&self, p: &Params<'_>) -> Decor {
            let hub = Shape::Circle {
                c: p.center,
                r: 10.0,
            };
            Decor::new(hub, HubKind::Button)
                .card(Rect::from_center_size(p.center, vec2(40.0, 20.0)))
        }

        fn positions(&self, _p: &Params<'_>) -> usize {
            9
        }

        fn placeholders(
            &self,
            used: &[u16],
            capacity: usize,
            p: &Params<'_>,
            out: &mut Vec<Shape>,
        ) {
            out.clear();
            for i in 0..capacity.min(9) {
                if !used.contains(&(i as u16)) {
                    out.push(Shape::Pill {
                        rect: cell(p, i),
                        r: 4.0,
                    });
                }
            }
        }

        fn neighbor(&self, slots: &[Slot], i: usize, dir: Dir, _hint: NavHint) -> Nav {
            let step = match dir {
                Dir::Left => -1_i32,
                Dir::Right => 1,
                Dir::Up => -3,
                Dir::Down => 3,
                Dir::Home | Dir::End => {
                    return ring_neighbor(slots, i, dir).map_or(Nav::None, Nav::Slot);
                }
                _ => return Nav::None,
            };
            let to = i as i32 + step;
            if (0..slots.len() as i32).contains(&to) {
                Nav::Slot(to as usize)
            } else {
                Nav::None
            }
        }

        fn clip(&self, p: &Params<'_>) -> Option<Rect> {
            Some(Rect::from_center_size(p.center, Vec2::splat(3.0 * CELL)))
        }

        fn chamfer_chips(&self) -> bool {
            false
        }

        fn base_side(&self) -> f32 {
            3.0 * CELL
        }

        fn hub_offset(&self, _p: &Params<'_>) -> Vec2 {
            Vec2::ZERO
        }

        fn backdrop(&self, p: &Params<'_>, out: &mut Backdrop) {
            out.parts.clear();
            let pts = quad(Rect::from_center_size(
                p.center,
                Vec2::splat(3.0 * CELL + 8.0),
            ));
            out.outline = Plate::new(&pts);
            out.parts.extend(Poly::new(&pts));
        }

        fn children(
            &self,
            c: &ChildIn<'_>,
            _p: &Params<'_>,
            out: &mut Vec<Shape>,
            deco: &mut ChildDeco,
        ) {
            deco.plate = None;
            deco.plate_parts.clear();
            deco.leader = None;
            deco.mode = ChildMode::Chips;
            layout_chips(c.slot.chip, c.count, c.style, c.bounds, out);
        }

        fn kids_page(&self) -> Option<usize> {
            Some(6)
        }

        fn fold(&self, i: usize, p: &Params<'_>) -> Fold {
            if i == 0 {
                Fold::Rotate {
                    pivot: p.center,
                    deg: 30.0,
                }
            } else {
                Fold::Fly
            }
        }
    }

    #[test]
    fn public_surface_has_no_private_types() {
        let style = scaled_style(&RadialStyle::from_visuals(&egui::Visuals::dark()), 480.0);
        let p = Params::new(pos2(300.0, 300.0), 480.0, &style);
        let arr = Grid3;
        assert_eq!(arr.fit_capacity(&p), 9);
        let mut slots = Vec::new();
        arr.layout(9, &p, &mut slots);
        assert_eq!(slots.len(), 9);
        for (i, s) in slots.iter().enumerate() {
            assert!(s.shape.contains(s.shape.bounds().center()), "клетка {i}");
            assert_eq!(s.order, i);
        }
        for a in 0..9 {
            for b in a + 1..9 {
                assert!(!slots[a].shape.bounds().intersects(slots[b].shape.bounds()));
            }
        }
        let hint = NavHint::default();
        assert_eq!(arr.neighbor(&slots, 4, Dir::Right, hint), Nav::Slot(5));
        assert_eq!(arr.neighbor(&slots, 4, Dir::Up, hint), Nav::Slot(1));
        assert_eq!(arr.neighbor(&slots, 0, Dir::Left, hint), Nav::None);
        assert_eq!(arr.neighbor(&slots, 3, Dir::End, hint), Nav::Slot(8));
        let d = arr.decor(&p);
        assert_eq!(d.kind, HubKind::Button);
        assert!(d.card.is_some());
        let mut back = Backdrop::default();
        arr.backdrop(&p, &mut back);
        assert!(back.outline.is_some() && back.parts.len() == 1);
        let mut ph = Vec::new();
        arr.placeholders(&[0, 1, 2], 9, &p, &mut ph);
        assert_eq!(ph.len(), 6);
        assert_eq!(arr.kids_page(), Some(6));
        assert!(matches!(arr.fold(0, &p), Fold::Rotate { .. }));
        assert!(matches!(arr.fold(1, &p), Fold::Fly));
        assert_eq!(arr.clip(&p).map(|r| r.width()), Some(180.0));
        assert_eq!(arr.base_side(), 180.0);
        assert_eq!(arr.hub_offset(&p), Vec2::ZERO);
        assert!(!arr.chamfer_chips());
        assert_eq!(arr.positions(&p), 9);
        assert_eq!(Quadrant::default(), Quadrant::BottomRight);
    }

    #[test]
    fn garbage_shapes_are_rejected_not_panicking() {
        let nan = pos2(f32::NAN, 0.0);
        assert!(Poly::new(&[nan, pos2(1.0, 0.0), pos2(0.0, 1.0)]).is_none());
        assert!(Plate::new(&[]).is_none());
        let s = Shape::Circle { c: nan, r: 5.0 };
        assert!(!s.contains(pos2(0.0, 0.0)));
    }
}
