//! Рисование колеса (спека §9.4, утверждённый вид v7): сектора-четырёхугольники
//! одним мешем пула, значки по чернилам и подписи-сокращения по ширине
//! сектора, бейджи у внешней вершины, прогресс по периметру, центр-
//! восьмиугольник с названием и подсказкой (`Decor::card`), линия-указатель
//! выносок. Плитки и выноски детей рисует `chip`.
//!
//! Правила проекта: состояния — только цветом внутри формы (`compose`, B1),
//! контур и фокус — 1 px внутри, акцентных заливок нет, только прямые линии;
//! растушёвка — внутри контура (`poly`).

use std::sync::Arc;

use egui::epaint::Mesh;
use egui::epaint::tessellator::Path;
use egui::{Align2, FontId, Pos2, Rect, Stroke, Vec2, vec2};
use smallvec::SmallVec;

use super::fan::{badge_size, outer_edge, rect_badge, stack_fits, text_w};
use super::hex::{flush_mesh, pool_mesh};
use super::status::status_texts;
use super::text::{font_size, icon_galley, icon_ink_galley, stepper_face, text};
use super::{
    BUMP_AMP, DIM, Marks, Scene, TEXT_BACK, TEXT_MORE, Timing, compose, disabled_bg, hold_of,
    more_squares, mul, poly, toggle_mark_sq,
};
use crate::arrange::wheel::{WHEEL_BASE, WheelDims};
use crate::engine::Engine;
use crate::engine::frame::{Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Class, Poly, Shape};
use crate::model::{Badge, Labels, NodeData, NodeKind};

/// Значок сектора и ребёнка, pt при `k = 1` (макет v3: 22 и 14).
pub(crate) const WHEEL_ICON: f32 = 22.0;
pub(crate) const WHEEL_KID_ICON: f32 = 14.0;
/// Подпись сектора, pt при `k = 1`.
const LABEL_FONT: f32 = 10.5;
/// Значок выше центра сектора на столько pt при подписи, подпись — ниже
/// (как у веера, макет `fitsStack`).
const ICON_DY: f32 = 7.0;
const LABEL_DY: f32 = 11.0;
/// Подпись и значок — не ближе к краю формы, pt.
const LABEL_INSET: f32 = 2.0;
/// Наименьшая подпись — столько знаков с многоточием (R-W4).
const MIN_CHARS: usize = 3;
/// Сдвиг столбца сектора наружу, когда полная подпись не помещается у
/// центроида: шаг, pt при `k = 1`, и число шагов.
const COLUMN_STEP: f32 = 3.0;
const COLUMN_STEPS: usize = 5;
/// Вершины для бейджа сектора с разницей «ближе к верхнему правому углу»
/// меньше этого, pt, — равные (выбирается верхняя).
const BADGE_TIE: f32 = 0.5;
/// Центр: название 12,5 и подсказка 10, pt при `k = 1`, зазор строк 1.
const CARD_TITLE: f32 = 12.5;
const CARD_HINT: f32 = 10.0;
const CARD_GAP: f32 = 1.0;
/// Поле текста карточки по горизонтали, pt.
const CARD_PAD: f32 = 4.0;
/// Полудлина луча знака «×», «+» и «–» в центре, pt.
const HUB_ARM: f32 = 7.0;
/// Контур центра чуть светлее контура секторов (как у хаба веера).
const HUB_LINE_MIX: f32 = 0.25;

/// Меши пула колеса.
const MESH_SECTORS: usize = 0;
const MESH_HUB: usize = 1;

/// Память рисования колеса: путь тесселятора (прогресс) и пул мешей.
#[derive(Clone, Debug, Default)]
pub(crate) struct WheelPaint {
    path: Path,
    meshes: Vec<Arc<Mesh>>,
}

/// Масштаб колеса `k` по стороне его квадрата (`WHEEL_BASE·k`).
#[must_use]
pub(crate) fn wheel_k(side: f32) -> f32 {
    if side.is_finite() && side > 0.0 {
        (side / WHEEL_BASE).clamp(0.01, 1.0)
    } else {
        1.0
    }
}

/// Режим подписей с учётом класса.
fn label_mode<A>(sc: &Scene<'_, '_, '_, '_, A>) -> Labels {
    match sc.inp.class {
        Class::Full => sc.inp.labels,
        Class::Compact if sc.inp.labels == Labels::Always => Labels::Auto,
        Class::Compact => sc.inp.labels,
        Class::Tiny | Class::Hub => Labels::None,
    }
}

/// Подпись места: узел — его подпись, циклический — «Ещё» / «К началу».
fn label_of<'d, A>(item: &Item, data: Option<&'d NodeData<'_, A>>) -> &'d str {
    match (item.kind, data) {
        (ItemKind::Nav { back_to_start, .. }, _) => {
            if back_to_start {
                TEXT_BACK
            } else {
                TEXT_MORE
            }
        }
        (_, Some(d)) => d.label(),
        _ => "",
    }
}

/// Сектор кадра: нарисованная форма и доли состояния.
#[derive(Clone, Copy, Debug)]
struct SectorView {
    drawn: Poly,
    alpha: f32,
    bg_alpha: f32,
    on: bool,
    hot: bool,
    focused: bool,
    live: Live,
}

/// Колесо: сектора, центр, линия-указатель выносок. Дети и список — общий
/// код (`chip`).
pub(super) fn paint_wheel<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    wp: &mut WheelPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let hub_class = sc.inp.class == Class::Hub;
    let feather = 1.0 / sc.painter.pixels_per_point().max(0.1);
    let wd = WheelDims::new(wheel_k(sc.inp.square.width()));
    if !hub_class && t.expand > 0.0 {
        paint_sectors(ctx, sc, lm, wp, &wd, feather, lt);
        super::fan::paint_leader(sc, engine);
    }
    paint_hub(ctx, sc, engine, lm, wp, &wd, feather, lt, t);
}

/// Цвета сектора (B1).
fn sector_ink<A>(sc: &Scene<'_, '_, '_, '_, A>, item: &Item, sv: &SectorView) -> super::Ink {
    let f = item.flags;
    compose(
        sc.st,
        Marks {
            selected: f.selected || f.child_selected,
            matched: f.matched && !f.dimmed,
            focused: sv.focused,
            hovered: sv.hot,
            enabled: sv.on,
            checked: f.checked == Some(true),
            progress: sv.live.ring,
        },
    )
}

/// Подпись сектора: наибольшая ширина `lw ≤ полной`, при которой столбец
/// «значок над подписью» лежит в форме; не короче `MIN_CHARS` знаков с
/// многоточием (иначе — `None`, только значок).
pub(super) fn fit_label<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    inner: &Poly,
    c: Pos2,
    label: &str,
    size: f32,
    ich: f32,
    s: f32,
) -> Option<f32> {
    let full = text_w(sc.tc, sc.painter, label, size);
    if full <= 0.0 {
        return None;
    }
    // Сокращение — в буфере на стеке: `String` на каждую плитку и сектор
    // каждый кадр растил бы выделения с числом форм.
    let mut buf = [0_u8; 4 * MIN_CHARS + 3];
    let mut len = 0;
    for ch in label.chars().take(MIN_CHARS).chain(['…']) {
        len += ch.encode_utf8(&mut buf[len..]).len();
    }
    let short = std::str::from_utf8(&buf[..len]).unwrap_or("");
    let least = text_w(sc.tc, sc.painter, short, size).min(full);
    let mut lw = full;
    for _ in 0..24 {
        if stack_fits(inner, c, lw, ich, s) {
            return Some(lw);
        }
        if lw <= least {
            break;
        }
        lw = (lw - 2.0 * s).max(least);
    }
    stack_fits(inner, c, lw, ich, s).then_some(lw)
}

/// Столбец «значок над подписью» сектора: от центроида `c0`; если полная
/// подпись там не помещается, — ближайший к центроиду сдвиг по сетке с шагом
/// `COLUMN_STEP·s` в пределах `COLUMN_STEPS` шагов по оси сектора (от центра
/// колеса `center`) и поперёк неё, где она помещается целиком. У
/// диагональных секторов горизонтальная строка у центроида упирается в
/// боковой луч («Профай…», приёмка Task 20), а место для неё есть ближе к
/// одной из сторон. Нигде — центроид и сокращение `fit_label`.
fn column_fit<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    inner: &Poly,
    (center, c0): (Pos2, Pos2),
    label: &str,
    (size, ich, s): (f32, f32, f32),
) -> (Pos2, Option<f32>) {
    let at_c0 = fit_label(sc, inner, c0, label, size, ich, s);
    let full = text_w(sc.tc, sc.painter, label, size);
    if at_c0.is_none_or(|w| w >= full - 0.5) {
        return (c0, at_c0);
    }
    let along = (c0 - center).normalized();
    let across = along.rot90();
    let n = COLUMN_STEPS as i32;
    let mut best: Option<(i32, Pos2)> = None;
    for i in -n..=n {
        for j in -n..=n {
            let d2 = i * i + j * j;
            if d2 == 0 || best.is_some_and(|(b, _)| b <= d2) {
                continue;
            }
            let c = c0 + (along * i as f32 + across * j as f32) * (COLUMN_STEP * s);
            if stack_fits(inner, c, full, ich, s) {
                best = Some((d2, c));
            }
        }
    }
    best.map_or((c0, at_c0), |(_, c)| (c, Some(full)))
}

/// Сектора: тела одним мешем (заливка, контур или фокус 1 px внутри,
/// прогресс по периметру), затем лица — значок, подпись, бейдж.
fn paint_sectors<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    lm: &mut LiveMemory,
    wp: &mut WheelPaint,
    wd: &WheelDims,
    feather: f32,
    lt: LiveTimes,
) {
    let st = sc.st;
    let s = wd.k.max(0.6);
    let center = sc.inp.square.center();
    let nodes = sc.radial.nodes_slice();
    let data_of = |item: &Item| match item.kind {
        ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
        ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
    };
    let n = sc.frame.items.len().min(sc.slots.len());
    let mut cells: SmallVec<[Option<SectorView>; 8]> = SmallVec::new();
    for (i, item) in sc.frame.items.iter().enumerate().take(n) {
        let pose = sc.poses.get(i).filter(|p| p.shown());
        let hit = match pose.map(|p| p.shape) {
            Some(Shape::Poly(h)) => Some(h),
            _ => None,
        };
        let (Some(pose), Some(hit)) = (pose, hit) else {
            cells.push(None);
            continue;
        };
        if matches!(item.kind, ItemKind::Free { .. }) {
            cells.push(None);
            continue;
        }
        // Зазор с соседом — сдвиг боковых сторон внутрь на `gap/2`.
        let drawn = poly::inset_sides(&hit, 0.5 * wd.gap * pose.scale).unwrap_or(hit);
        let f = item.flags;
        let key = item.key();
        let on = matches!(item.kind, ItemKind::Nav { .. }) || f.enabled;
        let show = (pose.p * 2.2).min(1.0) * sc.fade;
        let live = match data_of(item) {
            Some(d) => lm.see(
                ctx,
                LiveKey::Node(d.id()),
                super::chip::ring_of(d),
                d.badge(),
                lt,
            ),
            None => Live {
                ring: None,
                bump: 0.0,
            },
        };
        cells.push(Some(SectorView {
            drawn,
            alpha: show * if f.dimmed { DIM } else { 1.0 },
            bg_alpha: show,
            on,
            hot: sc.inp.enabled && on && sc.inp.hovered == Some(key),
            focused: sc.inp.focus == Some(key),
            live,
        }));
    }

    // Тела — один меш.
    if let Some(mesh) = pool_mesh(&mut wp.meshes, MESH_SECTORS) {
        for (item, sv) in sc.frame.items.iter().zip(&cells) {
            let Some(sv) = sv else { continue };
            let ink = sector_ink(sc, item, sv);
            let bg = if sv.hot { st.node_bg_hover } else { st.node_bg };
            let (bg, off) = disabled_bg(st, bg, sv.on, sc.inp.view);
            let bg = mul(bg, st.fill_opacity * sv.bg_alpha * off);
            let pts = sv.drawn.points();
            poly::fill_convex(mesh, pts, bg, feather, u32::MAX);
            let line = match ink.focus {
                Some(fc) => mul(fc, sv.bg_alpha),
                None => mul(ink.border, sv.alpha),
            };
            poly::outline_inside(mesh, pts, 1.0, line, feather);
            let (v, col) = match (hold_of(sc.inp, item.key()), sv.live.ring) {
                (Some(h), _) => (h, mul(st.fg_hover, sv.alpha)),
                (None, Some(v)) => (v, mul(ink.progress, sv.alpha)),
                (None, None) => continue,
            };
            let start = outer_edge(&sv.drawn, center);
            poly::perimeter_progress(
                &mut wp.path,
                mesh,
                &sv.drawn,
                start,
                v,
                poly::PROGRESS_W,
                col,
                feather,
            );
        }
    }
    flush_mesh(sc.painter, &wp.meshes, MESH_SECTORS);

    let mode = label_mode(sc);
    let ich = WHEEL_ICON * s;
    let lsize = LABEL_FONT * s;
    for (item, sv) in sc.frame.items.iter().zip(&cells) {
        let Some(sv) = sv else { continue };
        let data = data_of(item);
        let ink = sector_ink(sc, item, sv);
        let fg = mul(ink.icon, sv.alpha);
        // Столбец «значок над подписью» — по форме сектора в покое сдвинут к
        // нарисованной: центр — центр нарисованной формы по оси.
        let c0 = sv.drawn.centroid();
        let label = label_of(item, data);
        let (c, lw) = if mode != Labels::None && !sc.frame.collapsed && !label.is_empty() {
            geom::poly_inset(&sv.drawn, LABEL_INSET).map_or((c0, None), |inner| {
                column_fit(sc, &inner, (center, c0), label, (lsize, ich, s))
            })
        } else {
            (c0, None)
        };
        let (ic, lc) = match lw {
            Some(_) => {
                let (ic, lc) = stack_points_k(c, s);
                (ic, Some(lc))
            }
            None => (c, None),
        };
        let glyph = match (item.kind, data) {
            (ItemKind::Node { .. }, Some(d)) if !matches!(d.kind(), NodeKind::Stepper { .. }) => {
                icon_galley(sc.tc, sc.painter, d.glyph(), d.label(), ich)
            }
            _ => None,
        };
        match item.kind {
            ItemKind::Nav { back_to_start, .. } => {
                if back_to_start {
                    let stroke = Stroke::new(1.6 * s, fg);
                    let tip = ic + vec2(-4.0 * s, 0.0);
                    sc.painter
                        .line_segment([ic + vec2(2.0 * s, -5.0 * s), tip], stroke);
                    sc.painter
                        .line_segment([tip, ic + vec2(2.0 * s, 5.0 * s)], stroke);
                } else {
                    more_squares(sc.painter, ic, 1.6 * s, 6.0 * s, fg);
                }
            }
            ItemKind::Free { .. } => {}
            ItemKind::Node { .. } => {
                if let Some(d) = data {
                    match (d.kind(), glyph) {
                        (&NodeKind::Stepper { value, step, .. }, _) => {
                            let dim = mul(st.fg_dim, sv.alpha);
                            let rr = 0.3 * (wd.r1 - wd.r0);
                            stepper_face(
                                sc.tc,
                                sc.painter,
                                ic,
                                rr,
                                (value, step),
                                s,
                                (fg, dim),
                                1.0,
                            );
                        }
                        (_, Some(g)) => icon_ink_galley(sc.painter, ic, g, fg),
                        (_, None) => {}
                    }
                    if let NodeKind::Toggle { on } = *d.kind() {
                        let at = ic + vec2(0.0, 0.5 * ich + 4.0 * s);
                        toggle_mark_sq(sc.painter, at, 2.5 * s, on, st, sv.alpha);
                    }
                }
            }
        }
        if let (Some(lc), Some(w), true) = (lc, lw, sv.alpha > 0.0) {
            let col = mul(if sv.on { st.fg } else { st.fg_disabled }, sv.alpha);
            text(
                sc.tc,
                sc.painter,
                lc,
                Align2::CENTER_CENTER,
                label,
                lsize,
                None,
                col,
                w + 1.0,
            );
        }
        let badge = match (item.kind, data) {
            (
                ItemKind::Nav {
                    matches_elsewhere, ..
                },
                _,
            ) if matches_elsewhere > 0 => Some(Badge::Count(
                u32::try_from(matches_elsewhere).unwrap_or(u32::MAX),
            )),
            (ItemKind::Node { .. }, Some(d)) => d.badge(),
            _ => None,
        };
        if let Some(b) = badge {
            let k = live::bump_scale(sv.live.bump, BUMP_AMP);
            let size = badge_size(sc.tc, sc.painter, b, s);
            // У внешней вершины, ближней к верхнему правому углу экрана.
            let pts = sv.drawn.points();
            let outer: SmallVec<[usize; 4]> = {
                let mut v: SmallVec<[usize; 4]> = (0..pts.len()).collect();
                v.sort_by(|&a, &b| {
                    (pts[b] - center)
                        .length_sq()
                        .total_cmp(&(pts[a] - center).length_sq())
                });
                v.truncate(2);
                v
            };
            // От центра колеса, а не по экранным координатам; равные (у
            // диагональных секторов обе внешние вершины одинаково близки к
            // углу) — выше на экране. Иначе выбор решал шум округления, и
            // бейдж прыгал между вершинами от точки открытия.
            let corner = outer
                .iter()
                .copied()
                .max_by(|&a, &b| {
                    // Сравниваются две вершины (`outer`), допуск без потери
                    // транзитивности не страшен.
                    let key = |i: usize| (pts[i] - center).x - (pts[i] - center).y;
                    if (key(a) - key(b)).abs() < BADGE_TIE {
                        pts[b].y.total_cmp(&pts[a].y)
                    } else {
                        key(a).total_cmp(&key(b))
                    }
                })
                .unwrap_or(0);
            let avoid = Rect::from_center_size(ic, Vec2::splat(ich)).union(match lc {
                Some(l) => Rect::from_center_size(l, vec2(lw.unwrap_or(0.0), 12.0 * s)),
                None => Rect::NOTHING,
            });
            if let Some(r) = crate::arrange::badge_box(&sv.drawn, corner, size, avoid) {
                let r = if k > 1.0 {
                    Rect::from_center_size(r.center(), r.size() * k.min(1.15))
                } else {
                    r
                };
                rect_badge(sc.tc, sc.painter, st, r, b, s, sv.alpha);
            }
        }
    }
}

/// Центры значка и подписи столбца с основанием `base` при масштабе `s`
/// (общая формула с веером, сдвиги ICON_DY/LABEL_DY колеса).
fn stack_points_k(base: Pos2, s: f32) -> (Pos2, Pos2) {
    (
        base - vec2(0.0, ICON_DY * s),
        base + vec2(0.0, LABEL_DY * s),
    )
}

/// Хаб-восьмиугольник: заливка, контур (фокус) 1 px внутри, прогресс по
/// периметру; в нём — название и подсказка цели под указателем или в фокусе
/// (карточка), иначе знак: «×» у popup, «+» у свёрнутой и класса `Hub`
/// панели, «–» у раскрытой (сворачивание); значок `Hub` у свёрнутой.
#[expect(clippy::too_many_arguments, reason = "кадр рисования — плоские данные")]
fn paint_hub<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    wp: &mut WheelPaint,
    wd: &WheelDims,
    feather: f32,
    lt: LiveTimes,
    t: Timing,
) {
    let Shape::Poly(hp) = engine.decor().hub else {
        return;
    };
    let hub_class = sc.inp.class == Class::Hub;
    let st = sc.st;
    let s = wd.k.max(0.6);
    let hub = sc.inp.hub;
    let live = lm.see(ctx, LiveKey::Hub, hub.progress, hub.badge, lt);
    let popup = sc.inp.expand.is_some();
    // Popup появляется и исчезает целиком: центр — вместе с раскрытием.
    let fade = sc.fade * if popup && !hub_class { t.expand } else { 1.0 };
    if fade <= 0.0 {
        return;
    }
    let hot = sc.inp.enabled && sc.inp.hovered == Some(TargetKey::Hub);
    let focused = sc.inp.focus == Some(TargetKey::Hub);
    let bg = mul(
        if hot { st.node_bg_hover } else { st.node_bg },
        st.fill_opacity * fade,
    );
    let line = if focused {
        st.focus_ring
    } else if hot {
        st.fg_dim
    } else {
        st.line.lerp_to_gamma(st.fg_dim, HUB_LINE_MIX)
    };
    if let Some(mesh) = pool_mesh(&mut wp.meshes, MESH_HUB) {
        poly::fill_convex(mesh, hp.points(), bg, feather, u32::MAX);
        poly::outline_inside(mesh, hp.points(), 1.0, mul(line, fade), feather);
        if let Some(v) = live.ring {
            poly::perimeter_progress(
                &mut wp.path,
                mesh,
                &hp,
                0,
                v,
                poly::PROGRESS_W,
                mul(st.accent, fade),
                feather,
            );
        }
    }
    flush_mesh(sc.painter, &wp.meshes, MESH_HUB);
    let c = hp.centroid();
    let fg = mul(if hot { st.fg_hover } else { st.fg }, fade);
    let collapsed = hub_class || sc.frame.collapsed;
    // Цель под указателем или в фокусе (не сам центр) — название в карточке.
    let named = !collapsed
        && sc
            .inp
            .hovered
            .or(sc.inp.focus)
            .is_some_and(|k| k != TargetKey::Hub);
    if named && let Some(r) = engine.decor().card {
        paint_card(sc, r, s, fade);
    } else if collapsed && let Some(g) = &hub.glyph {
        if let Some(gl) = icon_galley(sc.tc, sc.painter, Some(g), "", WHEEL_ICON * s) {
            icon_ink_galley(sc.painter, c, gl, fg);
        }
    } else {
        let arm = HUB_ARM * s;
        let stroke = Stroke::new((1.6 * s).max(1.0), fg);
        if collapsed {
            sc.painter
                .line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], stroke);
            sc.painter
                .line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], stroke);
        } else if popup {
            for v in [vec2(arm, arm), vec2(arm, -arm)] {
                sc.painter.line_segment([c - v, c + v], stroke);
            }
        } else {
            sc.painter
                .line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], stroke);
        }
    }
    if let Some(b) = hub.badge {
        let size = badge_size(sc.tc, sc.painter, b, s);
        let corner = hp
            .points()
            .iter()
            .enumerate()
            .max_by(|a, b| (a.1.x - a.1.y).total_cmp(&(b.1.x - b.1.y)))
            .map_or(0, |(i, _)| i);
        if let Some(r) = crate::arrange::badge_box(&hp, corner, size, Rect::NOTHING) {
            rect_badge(sc.tc, sc.painter, st, r, b, s, fade);
        }
    }
}

/// Название и подсказка цели в карточке центра (по центру, многоточие).
fn paint_card<A>(sc: &Scene<'_, '_, '_, '_, A>, r: Rect, s: f32, a: f32) {
    let st = sc.st;
    let (title, live) = status_texts(sc);
    let max_w = (r.width() - 2.0 * CARD_PAD * s).max(1.0);
    let tf = FontId::proportional(font_size(CARD_TITLE * s));
    let hf = FontId::proportional(font_size(CARD_HINT * s));
    let tg = sc.tc.borrow_mut().galley(sc.painter, title, &tf, max_w);
    let hg = sc
        .tc
        .borrow_mut()
        .galley_fmt(sc.painter, format_args!("{live}"), &hf, max_w);
    let has_hint = !hg.job.text.is_empty();
    let gap = CARD_GAP * s;
    let h = tg.size().y + if has_hint { gap + hg.size().y } else { 0.0 };
    let top = r.center().y - 0.5 * h;
    let cx = r.center().x;
    sc.painter.galley(
        Pos2::new(cx - 0.5 * tg.size().x, top),
        tg.clone(),
        mul(st.fg, a),
    );
    if has_hint {
        sc.painter.galley(
            Pos2::new(cx - 0.5 * hg.size().x, top + tg.size().y + gap),
            hg.clone(),
            mul(st.fg_dim, a),
        );
    }
}
