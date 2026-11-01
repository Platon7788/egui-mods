//! Раскладки видов (спека §5.1а): чистые функции без `Ui`.
//!
//! Раскладка по числу мест, диаметру и масштабированному стилю кладёт формы
//! узлов (`Shape`), якоря подписей и чипов, порядок обхода; отдаёт соседей для
//! стрелок и декор (хаб, трек). Движок одинаково работает с любой раскладкой:
//! попадание, фокус, страницы и чипы не знают, круг это или соты.
//!
//! Трейт `pub(crate)` до закрытия этапа 3 (потом — расширение). Этап 1 держит
//! две реализации: [`OrbitArrangement`] и тестовую `HexRing`, чтобы граница
//! абстракции проверялась с самого начала.

use std::f32::consts::PI;

use egui::{Align2, Pos2, Rect, Vec2, vec2};
use egui_mods_core::sanitize::positive_or;

use crate::geom::{self, Shape};
use crate::style::RadialStyle;

/// Диаметр, для которого заданы метрики стиля (спека §4.2).
pub(crate) const BASE_DIAMETER: f32 = 480.0;
/// Минимальная цель попадания, pt (спека §4.2).
pub(crate) const MIN_TARGET: f32 = 28.0;
/// Верхняя граница диаметра (защита от враждебных чисел).
const MAX_DIAMETER: f32 = 16384.0;
/// Отступ чипа от границы площади при прижиме, pt.
const CHIP_MARGIN: f32 = 2.0;
/// Зазор между узлом и подписью — доля размера узла.
const LABEL_GAP: f32 = 0.16;
/// Доля «полухорды», до которой ужимается узел, если мест больше, чем влезает.
const SHRINK: f32 = 0.96;
/// Наименьший значок, pt (половина наименьшего узла [`MIN_TARGET`]); стиль с
/// меньшим `icon_size` сохраняет свой.
const MIN_ICON: f32 = 14.0;
/// Наименьшая высота чипа, pt.
const MIN_CHIP_H: f32 = 20.0;
/// Наименьшее отношение ширины чипа к высоте.
const MIN_CHIP_ASPECT: f32 = 2.5;

/// Стиль для диаметра `diameter`: `normalized`, затем `scaled(d / 480)`, затем
/// нижние границы целей: узел и хаб не меньше [`MIN_TARGET`], чип не ниже
/// 20 pt и не уже `2,5 · chip_h`. Мусорный диаметр → 480.
#[must_use]
pub(crate) fn scaled_style(style: &RadialStyle, diameter: f32) -> RadialStyle {
    let d = positive_or(diameter, BASE_DIAMETER).min(MAX_DIAMETER);
    let base = style.normalized();
    let mut s = base.scaled(d / BASE_DIAMETER);
    s.node_size = s.node_size.max(MIN_TARGET);
    s.hub_size = s.hub_size.max(MIN_TARGET);
    // Значок не мельчит вместе с диаметром: узел-то зажат снизу 28 pt
    // (без этого в `Tiny`/`Hub` значок 5–8 pt в круге 28 pt — точка).
    s.icon_size = s.icon_size.max(base.icon_size.min(MIN_ICON));
    s.chip_h = s.chip_h.max(MIN_CHIP_H);
    s.chip_w = s.chip_w.max(MIN_CHIP_ASPECT * s.chip_h);
    s
}

/// Направление навигации с клавиатуры.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

/// Куда ведёт стрелка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nav {
    /// На место кольца.
    Slot(usize),
    /// Внутрь — к чипам раскрытого узла (колесо: ↑/↓ внутрь/наружу).
    #[expect(dead_code, reason = "колесо — этап 4")]
    IntoChips,
    /// Наружу — из чипов к узлу.
    #[expect(dead_code, reason = "колесо — этап 4")]
    OutOfChips,
    /// Некуда.
    None,
}

/// Якорь подписи: точка и выравнивание текста относительно неё (подпись
/// снаружи кольца «прилипает» к своей стороне).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub(crate) pos: Pos2,
    pub(crate) align: Align2,
}

/// Якорь чипов узла: чипы встают по дуге радиуса `radius` вокруг `center`,
/// веером вокруг угла `angle` (градусы, соглашение `geom`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChipAnchor {
    pub(crate) center: Pos2,
    pub(crate) radius: f32,
    pub(crate) angle: f32,
}

/// Место узла в раскладке.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    /// Форма попадания (и ограничивающий прямоугольник для регистрации).
    pub(crate) shape: Shape,
    /// Направление от центра панели, градусы (комета, подпись).
    pub(crate) angle: f32,
    pub(crate) label: Anchor,
    pub(crate) chip: ChipAnchor,
    /// Позиция в порядке обхода (перестановка `0..n`).
    pub(crate) order: usize,
    /// Осевые координаты клетки у сотовых раскладок (`None` у круга).
    pub(crate) cell: Option<(i32, i32)>,
}

/// Трек (подложка под узлами).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Track {
    /// Нет (панель свёрнута).
    None,
    /// Окружность.
    Circle { c: Pos2, r: f32 },
    /// Ломаная по кольцу сот радиуса `n` (строит рисование по `geom::ring`).
    #[cfg_attr(not(test), expect(dead_code, reason = "HexOrbit — этап 2"))]
    HexRing { c: Pos2, s: f32, n: u32 },
}

/// Декор раскладки: хаб и трек.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Decor {
    pub(crate) hub: Shape,
    pub(crate) track: Track,
}

/// Вход раскладки.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Params<'s> {
    /// Центр панели.
    pub(crate) center: Pos2,
    /// Диаметр квадрата панели.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "раскладки этапов 2–4 (HexField, Fan, Wheel)")
    )]
    pub(crate) diameter: f32,
    /// Стиль, уже приведённый [`scaled_style`] к `diameter`.
    pub(crate) style: &'s RadialStyle,
    /// Панель свёрнута: места всё равно раскладываются (анимация закрытия
    /// рисуется по ним), но трек пропадает. Регистрировать узлы свёрнутой
    /// панели — не дело раскладки (движок их пропускает).
    pub(crate) collapsed: bool,
    /// Площадь, к которой прижимаются чипы (обычно квадрат панели; у HUD —
    /// `content_rect`).
    pub(crate) chip_bounds: Rect,
    /// Сдвиг поля (`HexField`; `Orbit` и `HexRing` не используют).
    #[expect(dead_code, reason = "HexField — этап 2")]
    pub(crate) pan: Vec2,
}

impl Params<'_> {
    /// Квадрат панели (тесты раскладок; размещения знают квадрат сами).
    #[must_use]
    #[cfg(test)]
    pub(crate) fn bounds(&self) -> Rect {
        Rect::from_center_size(self.center, Vec2::splat(self.diameter))
    }
}

/// Раскладка вида.
pub(crate) trait Arrangement {
    /// Сколько мест помещается без перекрытия (движок берёт
    /// `min(capacity, fit_capacity)` для страниц; не меньше 1).
    fn fit_capacity(&self, p: &Params<'_>) -> usize;

    /// Разложить `n` мест в `out` (вектор очищается, память переиспользуется).
    /// Мест может оказаться меньше `n`, если раскладка конечна (`HexRing`);
    /// при `n > fit_capacity` раскладка обязана не перекрывать узлы (ужимает).
    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>);

    /// Хаб и трек.
    fn decor(&self, p: &Params<'_>) -> Decor;

    /// Куда ведёт стрелка `dir` от места `i`. По умолчанию — кольцо в порядке
    /// обхода: ←/↑ назад, →/↓ вперёд (по кругу), Home/End — края; чипов
    /// стрелки не касаются (`IntoChips`/`OutOfChips` — у колеса).
    fn neighbor(&self, slots: &[Slot], i: usize, dir: Dir) -> Nav {
        ring_neighbor(slots, i, dir).map_or(Nav::None, Nav::Slot)
    }
}

/// Сосед по кольцу в порядке `Slot::order` (см. [`Arrangement::neighbor`]).
#[must_use]
pub(crate) fn ring_neighbor(slots: &[Slot], i: usize, dir: Dir) -> Option<usize> {
    let n = slots.len();
    let cur = slots.get(i)?.order;
    let want = match dir {
        Dir::Left | Dir::Up => (cur + n - 1) % n,
        Dir::Right | Dir::Down => (cur + 1) % n,
        Dir::Home => 0,
        Dir::End => n - 1,
    };
    slots.iter().position(|s| s.order == want)
}

/// Выравнивание подписи снаружи кольца по направлению `angle`.
fn side_align(angle: f32) -> Align2 {
    let (s, c) = angle.to_radians().sin_cos();
    if c > 0.35 {
        Align2::LEFT_CENTER
    } else if c < -0.35 {
        Align2::RIGHT_CENTER
    } else if s < 0.0 {
        Align2::CENTER_BOTTOM
    } else {
        Align2::CENTER_TOP
    }
}

/// Формы `count` чипов по якорю: дуга радиуса `anchor.radius`, шаг
/// `chip_spread_deg`, веер симметрично вокруг угла узла; каждый чип прижат к
/// `bounds`. `out` очищается.
pub(crate) fn layout_chips(
    anchor: ChipAnchor,
    count: usize,
    style: &RadialStyle,
    bounds: Rect,
    out: &mut Vec<Shape>,
) {
    out.clear();
    let size = vec2(style.chip_w, style.chip_h);
    let mid = (count as f32 - 1.0) * 0.5;
    for j in 0..count {
        let a = anchor.angle + (j as f32 - mid) * style.chip_spread_deg;
        let c = geom::polar(anchor.center.x, anchor.center.y, anchor.radius, a);
        let c = geom::clamp_chip(c, size, bounds, CHIP_MARGIN);
        out.push(Shape::Pill {
            rect: Rect::from_center_size(c, size),
            r: style.chip_h * 0.5,
        });
    }
}

/// Орбита (спека §9.1): кольцо радиуса `ring_radius`, узлы — круги
/// `node_size` равными углами от верха по часовой стрелке.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OrbitArrangement;

impl Arrangement for OrbitArrangement {
    fn fit_capacity(&self, p: &Params<'_>) -> usize {
        let (r, node) = (p.style.ring_radius, p.style.node_size);
        if node >= 2.0 * r {
            return 1;
        }
        // Хорда соседей 2R·sin(π/n) не меньше размера узла.
        let k = (PI / (node / (2.0 * r)).asin()).floor();
        if k.is_finite() {
            k.max(1.0) as usize
        } else {
            1
        }
    }

    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let st = p.style;
        let ring = st.ring_radius;
        let mut node_r = st.node_size * 0.5;
        if n > 1 {
            // Полухорда соседей: больше — узлы перекрываются.
            let half_chord = ring * (PI / n as f32).sin();
            if node_r > half_chord {
                node_r = half_chord * SHRINK;
            }
        }
        let label_r = ring + node_r + st.node_size * LABEL_GAP;
        let c = p.center;
        for i in 0..n {
            let a = -90.0 + 360.0 * i as f32 / n as f32;
            out.push(Slot {
                shape: Shape::Circle {
                    c: geom::polar(c.x, c.y, ring, a),
                    r: node_r,
                },
                angle: a,
                label: Anchor {
                    pos: geom::polar(c.x, c.y, label_r, a),
                    align: side_align(a),
                },
                chip: ChipAnchor {
                    center: c,
                    radius: st.chip_radius,
                    angle: a,
                },
                order: i,
                cell: None,
            });
        }
    }

    fn decor(&self, p: &Params<'_>) -> Decor {
        Decor {
            hub: Shape::Circle {
                c: p.center,
                r: p.style.hub_size * 0.5,
            },
            track: if p.collapsed {
                Track::None
            } else {
                Track::Circle {
                    c: p.center,
                    r: p.style.ring_radius,
                }
            },
        }
    }
}

/// Тестовая раскладка: соты на кольце `ring(2)` (12 мест), хаб —
/// шестигранник `1.75·S`. Проверяет, что движок не завязан на круг.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct HexRing {
    cells: Vec<(i32, i32)>,
}

#[cfg(test)]
impl HexRing {
    pub(crate) fn new() -> Self {
        Self {
            cells: geom::ring(2),
        }
    }
}

#[cfg(test)]
impl Arrangement for HexRing {
    fn fit_capacity(&self, _p: &Params<'_>) -> usize {
        self.cells.len()
    }

    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let s = p.style.hex_size;
        for (i, &(q, r)) in self.cells.iter().take(n).enumerate() {
            let off = geom::axial_to_px(q, r, s);
            let c = p.center + off;
            let angle = off.y.atan2(off.x).to_degrees();
            out.push(Slot {
                shape: Shape::Hex { c, s },
                angle,
                label: Anchor {
                    pos: c + vec2(0.0, s),
                    align: Align2::CENTER_TOP,
                },
                chip: ChipAnchor {
                    center: p.center,
                    radius: p.style.chip_radius,
                    angle,
                },
                order: i,
                cell: Some((q, r)),
            });
        }
    }

    fn decor(&self, p: &Params<'_>) -> Decor {
        let s = p.style.hex_size;
        Decor {
            hub: Shape::Hex {
                c: p.center,
                s: 1.75 * s,
            },
            track: if p.collapsed {
                Track::None
            } else {
                Track::HexRing {
                    c: p.center,
                    s,
                    n: 2,
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Visuals, pos2};

    const SQRT_3: f32 = 1.732_050_8;

    fn style(d: f32) -> RadialStyle {
        scaled_style(&RadialStyle::from_visuals(&Visuals::dark()), d)
    }

    fn params(st: &RadialStyle, d: f32) -> Params<'_> {
        Params {
            center: pos2(300.0, 200.0),
            diameter: d,
            style: st,
            collapsed: false,
            chip_bounds: Rect::from_center_size(pos2(300.0, 200.0), Vec2::splat(d)),
            pan: Vec2::ZERO,
        }
    }

    fn center(s: &Shape) -> Pos2 {
        s.bounds().center()
    }

    /// Радиус вписанной окружности формы (для проверки неперекрытия).
    fn inner_r(s: &Shape) -> f32 {
        match *s {
            Shape::Circle { r, .. } => r,
            Shape::Hex { s, .. } => s * SQRT_3 * 0.5,
            _ => unreachable!(),
        }
    }

    fn assert_no_overlap(slots: &[Slot], ctx: &str) {
        for (i, a) in slots.iter().enumerate() {
            for b in &slots[i + 1..] {
                let d = (center(&a.shape) - center(&b.shape)).length();
                let need = inner_r(&a.shape) + inner_r(&b.shape);
                assert!(d + 1e-3 >= need, "{ctx}: {d} < {need}");
            }
        }
    }

    #[test]
    fn scaled_style_keeps_min_target_and_survives_garbage() {
        let s = style(160.0);
        assert!((s.ring_radius - 124.0 / 3.0).abs() < 1e-3);
        for d in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            let s = style(d);
            assert!(s.ring_radius.is_finite() && s.ring_radius > 0.0, "{d}");
        }
    }

    #[test]
    fn scaled_style_floors_hub_chip_and_node_targets() {
        for d in [120.0, 160.0, 220.0, 480.0] {
            let s = style(d);
            assert!(s.node_size >= MIN_TARGET, "d={d}: {}", s.node_size);
            assert!(s.hub_size >= MIN_TARGET, "d={d}: {}", s.hub_size);
            assert!(s.icon_size >= MIN_ICON, "d={d}: {}", s.icon_size);
            assert!(
                s.icon_size <= s.node_size * 0.5 + 1e-3,
                "d={d}: {}",
                s.icon_size
            );
            assert!(s.chip_h >= MIN_CHIP_H, "d={d}: {}", s.chip_h);
            assert!(
                s.chip_w >= MIN_CHIP_ASPECT * s.chip_h,
                "d={d}: {}",
                s.chip_w
            );
        }
        // На макетном диаметре границы ничего не меняют.
        let s = style(480.0);
        assert_eq!((s.hub_size, s.chip_w, s.chip_h), (60.0, 78.0, 26.0));
        assert_eq!(s.icon_size, 20.0);
        // Свой мелкий значок стиля граница не раздувает.
        let mut small = RadialStyle::from_visuals(&egui::Visuals::dark());
        small.icon_size = 10.0;
        assert_eq!(scaled_style(&small, 120.0).icon_size, 10.0);
    }

    #[test]
    fn orbit_places_n_slots_without_overlap() {
        let o = OrbitArrangement;
        let mut out = Vec::new();
        for d in [480.0, 300.0, 200.0, 160.0] {
            let st = style(d);
            let p = params(&st, d);
            let fit = o.fit_capacity(&p);
            assert!(fit >= 1);
            if d >= 480.0 {
                assert!(fit >= 8, "макет: 8 узлов на орбите, fit={fit}");
            }
            for n in 1..=fit + 6 {
                o.layout(n, &p, &mut out);
                assert_eq!(out.len(), n);
                assert_no_overlap(&out, &format!("d={d} n={n}"));
                for (i, s) in out.iter().enumerate() {
                    assert_eq!(s.order, i);
                    if n <= fit {
                        let Shape::Circle { r, .. } = s.shape else {
                            unreachable!()
                        };
                        assert_eq!(r, st.node_size * 0.5, "в пределах fit узел не ужат");
                    }
                    // Подпись снаружи кольца.
                    let lr = (s.label.pos - p.center).length();
                    assert!(lr > st.ring_radius, "d={d} n={n}");
                }
            }
            // От верха по часовой стрелке (экран: y вниз).
            o.layout(4, &p, &mut out);
            let c: Vec<Pos2> = out.iter().map(|s| center(&s.shape)).collect();
            assert!((c[0].x - p.center.x).abs() < 1e-3 && c[0].y < p.center.y);
            assert!(c[1].x > p.center.x, "второй — справа");
            assert!(c[2].y > p.center.y, "третий — снизу");
            assert_eq!(out[0].label.align, Align2::CENTER_BOTTOM);
            assert_eq!(out[1].label.align, Align2::LEFT_CENTER);
        }
    }

    #[test]
    fn hexring_same_trait_different_geometry() {
        let st = style(480.0);
        let p = params(&st, 480.0);
        let arrs: [&dyn Arrangement; 2] = [&OrbitArrangement, &HexRing::new()];
        let mut outs: [Vec<Slot>; 2] = [Vec::new(), Vec::new()];
        for (a, out) in arrs.iter().zip(outs.iter_mut()) {
            a.layout(6, &p, out);
            assert_eq!(out.len(), 6);
            assert_no_overlap(out, "6");
            // Хаб не задевает узлы.
            let hub = a.decor(&p).hub;
            for s in out.iter() {
                assert!(!hub.contains(center(&s.shape)));
            }
        }
        assert!(matches!(outs[0][0].shape, Shape::Circle { .. }));
        assert!(matches!(outs[1][0].shape, Shape::Hex { .. }));
        assert!(matches!(arrs[0].decor(&p).track, Track::Circle { .. }));
        assert!(matches!(
            arrs[1].decor(&p).track,
            Track::HexRing { n: 2, .. }
        ));
        assert_ne!(center(&outs[0][1].shape), center(&outs[1][1].shape));

        // HexRing конечна: 12 мест, лишние не появляются.
        let h = HexRing::new();
        assert_eq!(h.fit_capacity(&p), 12);
        let mut out = Vec::new();
        h.layout(20, &p, &mut out);
        assert_eq!(out.len(), 12);
        assert_no_overlap(&out, "hex 12");

        // Свёрнутая панель: трека нет, места есть.
        let pc = Params {
            collapsed: true,
            ..p
        };
        for a in arrs {
            assert_eq!(a.decor(&pc).track, Track::None);
            a.layout(3, &pc, &mut out);
            assert_eq!(out.len(), 3);
        }
    }

    #[test]
    fn neighbors_for_arrow_keys_cover_all_slots_in_ring_order() {
        let st = style(480.0);
        let p = params(&st, 480.0);
        let arrs: [&dyn Arrangement; 2] = [&OrbitArrangement, &HexRing::new()];
        let mut out = Vec::new();
        for a in arrs {
            for n in 1..=8 {
                a.layout(n, &p, &mut out);
                let mut seen = vec![false; n];
                let mut i = 0;
                for _ in 0..n {
                    seen[i] = true;
                    let next = match a.neighbor(&out, i, Dir::Right) {
                        Nav::Slot(s) => s,
                        other => panic!("{other:?}"),
                    };
                    assert_eq!(a.neighbor(&out, next, Dir::Left), Nav::Slot(i));
                    assert_eq!(a.neighbor(&out, i, Dir::Down), Nav::Slot(next));
                    i = next;
                }
                assert_eq!(i, 0, "n={n}: круг замкнулся");
                assert!(seen.iter().all(|&s| s), "n={n}: обойдены все");
                assert_eq!(a.neighbor(&out, n / 2, Dir::Home), Nav::Slot(0));
                assert_eq!(a.neighbor(&out, 0, Dir::End), Nav::Slot(n - 1));
                assert_eq!(a.neighbor(&out, 0, Dir::Up), Nav::Slot(n - 1));
                assert_eq!(a.neighbor(&out, n, Dir::Right), Nav::None);
            }
            assert_eq!(a.neighbor(&[], 0, Dir::Home), Nav::None);
        }
    }

    #[test]
    fn chips_fan_around_node_angle_and_stay_inside() {
        let st = style(480.0);
        let p = params(&st, 480.0);
        let bounds = p.bounds();
        let mut out = Vec::new();
        for k in 0..36 {
            let a = k as f32 * 10.0;
            let anchor = ChipAnchor {
                center: p.center,
                radius: st.chip_radius,
                angle: a,
            };
            layout_chips(anchor, 3, &st, bounds, &mut out);
            assert_eq!(out.len(), 3);
            for s in &out {
                assert!(bounds.contains_rect(s.bounds()), "a={a}: {s:?}");
            }
        }
        layout_chips(
            ChipAnchor {
                center: p.center,
                radius: st.chip_radius,
                angle: -90.0,
            },
            1,
            &st,
            bounds,
            &mut out,
        );
        let c = out[0].bounds().center();
        assert!((c.x - p.center.x).abs() < 1e-3 && c.y < p.center.y);
    }
}
