//! Рисование сот (спека §9.2, R2, R10, R15): вид `HexOrbit` — трек через
//! центры клеток, соты, заглушки свободных позиций, карточка хаба.
//!
//! Соты — плоские шестигранники «острием вверх» на 93 % клетки (зазор между
//! сотами одинаковый; попадание — вся клетка). Состояния — только цветом
//! внутри формы: наведение — `node_bg_hover` и `fg_hover`, выбор и
//! совпадение — контур `accent`, фокус — контур `focus_ring`; контур — 1 pt
//! внутри, внешний край растушёвки — край нарисованной соты. Заливок акцентом
//! и свечений нет.
//!
//! Заливки и контуры всех сот кадра — один `epaint::Mesh` через
//! переиспользуемый `epaint::tessellator::Path` (R15, спайк этапа 2 (д)):
//! выделений за кадр не больше от числа сот. Пунктир заглушек — отрезками
//! `Painter::line_segment` (тоже без выделений).

use egui::emath::easing;
use egui::epaint::tessellator::Path;
use egui::epaint::{ColorMode, Mesh, PathShape, PathStroke};
use egui::{Align2, Color32, FontId, Painter, Pos2, Stroke, StrokeKind, vec2};

use super::status::status_texts;
use super::text::{self, badge, font_size, icon_ink, stepper_face};
use super::{
    BUMP_AMP, DIM, Labels, NODE_DISABLED_BG, NODE_SCALE0, Scene, TEXT_BACK, TEXT_MORE, Timing,
    focus_outline, hold_of, mul, toggle_mark,
};
use crate::anim;
use crate::arrange::{HEX_DRAW, HEX_ORBIT_CELLS, HUB_HEX_K};
use crate::engine::Engine;
use crate::engine::frame::{Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{Class, Shape};
use crate::model::{Badge, NodeData, NodeKind};
use smallvec::SmallVec;

/// `cos 30°`: апофема шестигранника — `s · COS30`.
const COS30: f32 = 0.866_025_4;
/// `√3`: ширина шестигранника — `√3 · s`.
const SQRT_3: f32 = 1.732_050_8;
/// Толщина контура соты, pt (целиком внутри формы).
const STROKE: f32 = 1.0;
/// Подпись соты (R2, `lb2` макета): 10 pt при 480, не уже 8 pt; ширина —
/// до 0,85 клетки.
const LABEL_SIZE: f32 = 10.0;
const LABEL_MIN: f32 = 8.0;
const LABEL_W: f32 = 0.85;
/// Поле подписи от внутреннего края полосы прогресса, pt.
const LABEL_PAD: f32 = 1.5;
/// Подпись — ниже центра клетки на долю стороны; значок над ней — выше
/// центра (макет: столбец «значок 20 + 2 + подпись 10» по центру клетки 34).
const LABEL_DY: f32 = 11.0 / 34.0;
const ICON_UP: f32 = 6.0 / 34.0;
/// Прогресс — по контуру соты: полоса 2 pt, средняя линия — внутри формы на
/// контур (1 pt) + зазор 0,75 pt + полполосы: контур соты и фокуса (1 pt у
/// края) с прогрессом не сливаются и не перекрываются.
const PROGRESS_W: f32 = 2.0;
const PROGRESS_INSET: f32 = STROKE + PROGRESS_GAP + 0.5 * PROGRESS_W;
/// Зазор между контуром соты (фокуса) и полосой прогресса, pt.
const PROGRESS_GAP: f32 = 0.75;
/// Дорожка прогресса — слабый тон `line` (видна и при 0 %).
const PROGRESS_TRACK: f32 = 0.45;
/// Подписи — только у сот не меньше этой стороны, pt: в мелкой соте значок
/// и подпись не помещаются друг под другом (название есть в карточке).
const LABEL_MIN_SIDE: f32 = 26.0;
/// Отметка переключателя — ниже центра на долю стороны соты.
const TOGGLE_DY: f32 = 0.63;
/// Пунктир заглушки: штрих 3 и промежуток 4 pt при 480.
const DASH: f32 = 3.0;
const GAP: f32 = 4.0;
/// «+» свободного слота: полудлина луча, pt при 480.
const PLUS_ARM: f32 = 6.5;
/// Заливка наведённого слота — доля `node_bg_hover`.
const SLOT_HOVER_FILL: f32 = 0.5;
/// Карточка хаба: название 12,5 pt и подсказка 10 pt при 480, ширина текста
/// до 84 pt, зазор между строками 2 pt (макет `.hubcard`).
const CARD_TITLE: f32 = 12.5;
const CARD_HINT: f32 = 10.0;
const CARD_W: f32 = 84.0;
const CARD_GAP: f32 = 2.0;
/// Карточка хаба: поля текста от вертикальных рёбер, pt при 480.
const CARD_PAD: f32 = 6.0;
/// Плюс свёрнутой карточки без значка: полудлина луча, pt при 480.
const CARD_PLUS: f32 = 9.0;
/// Вершин и треугольников меша на соту (заливка, контур, растушёвка) — запас
/// для `Mesh::reserve_*`.
const MESH_VERTS: usize = 24;
const MESH_TRIS: usize = 42;

/// Память рисования сот экземпляра: путь тесселятора переиспользуется.
#[derive(Clone, Debug, Default)]
pub(crate) struct HexPaint {
    path: Path,
}

/// Вершины шестигранника «острием вверх» с радиусом `s` (без выделений).
fn hex_pts(c: Pos2, s: f32) -> [Pos2; 6] {
    let h = s * COS30;
    [
        Pos2::new(c.x, c.y - s),
        Pos2::new(c.x + h, c.y - 0.5 * s),
        Pos2::new(c.x + h, c.y + 0.5 * s),
        Pos2::new(c.x, c.y + s),
        Pos2::new(c.x - h, c.y + 0.5 * s),
        Pos2::new(c.x - h, c.y - 0.5 * s),
    ]
}

/// Добавить в меш шестигранник `c, s` с заливкой `fill` и контуром `line`
/// 1 pt внутри. Вершины сдвинуты внутрь на полрастушёвки: внешний край
/// сглаживания — ровно край формы (за форму ничего не выходит).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn add_hex(
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    c: Pos2,
    s: f32,
    fill: Color32,
    line: Color32,
    width: f32,
) {
    let s = s - 0.5 * feather / COS30;
    if !(c.is_finite() && s.is_finite() && s > 1.0) {
        return;
    }
    path.clear();
    path.add_line_loop(&hex_pts(c, s));
    let stroke = PathStroke {
        width: width.min(s * 0.5),
        color: ColorMode::Solid(line),
        kind: StrokeKind::Inside,
    };
    path.fill_and_stroke(feather, fill, &stroke, mesh);
}

/// Середина правого верхнего ребра шестигранника `c, s` — место бейджа.
fn badge_at(c: Pos2, s: f32) -> Pos2 {
    c + vec2(0.5 * s * COS30, -0.75 * s)
}

/// Точка на контуре шестигранника `c, s` на доле `u` периметра: от верхней
/// вершины по часовой стрелке (углы экрана: 0 — вправо, 90 — вниз). Рёбра
/// равны, так что доля периметра — доля рёбер. `u` зажата в `0..=1`, NaN —
/// 0.
pub(super) fn hex_perimeter_point(c: Pos2, s: f32, u: f32) -> Pos2 {
    let pts = hex_pts(c, s);
    let u = if u.is_nan() { 0.0 } else { u.clamp(0.0, 1.0) };
    let x = u * 6.0;
    let i = (x.floor() as usize).min(5);
    let f = x - i as f32;
    pts[i] + (pts[(i + 1) % 6] - pts[i]) * f
}

/// Ломаная дуги контура `0..u` (от верхней вершины по часовой) в `out`:
/// верхняя вершина, пройденные вершины, точка конца. Возвращает число точек
/// (не больше 7; при `u = 0` — 1). Без выделений.
fn hex_arc(c: Pos2, s: f32, u: f32, out: &mut [Pos2; 8]) -> usize {
    let pts = hex_pts(c, s);
    let u = if u.is_nan() { 0.0 } else { u.clamp(0.0, 1.0) };
    let x = u * 6.0;
    let whole = (x.floor() as usize).min(6);
    let mut n = 0;
    for i in 0..=whole {
        out[n] = pts[i % 6];
        n += 1;
    }
    if whole < 6 && x - whole as f32 > 1e-4 {
        out[n] = hex_perimeter_point(c, s, u);
        n += 1;
    }
    n
}

/// Прогресс `v` по контуру соты `c, sd` (нарисованная сторона) в меш:
/// дорожка `track` — замкнутый контур, заполнение `fill` — дуга от верхней
/// вершины по часовой, концы скруглены; 100 % — замкнутый контур без шва.
/// Средняя линия — на [`PROGRESS_INSET`] внутри края (по апофеме).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn add_progress(
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    c: Pos2,
    sd: f32,
    v: f32,
    track: Color32,
    fill: Color32,
) {
    let s = sd - PROGRESS_INSET / COS30;
    if !(c.is_finite() && s.is_finite() && s > PROGRESS_W) {
        return;
    }
    let stroke = |col: Color32| PathStroke {
        width: PROGRESS_W,
        color: ColorMode::Solid(col),
        kind: StrokeKind::Middle,
    };
    let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    let full = v >= 1.0 - 1e-4;
    if track.a() > 0 && !(full && fill.a() == 255) {
        path.clear();
        path.add_line_loop(&hex_pts(c, s));
        path.stroke_closed(feather, &stroke(track), mesh);
    }
    if fill.a() == 0 || v <= 0.0 {
        return;
    }
    if full {
        path.clear();
        path.add_line_loop(&hex_pts(c, s));
        path.stroke_closed(feather, &stroke(fill), mesh);
        return;
    }
    let mut buf = [Pos2::ZERO; 8];
    let n = hex_arc(c, s, v, &mut buf);
    if n < 2 {
        return;
    }
    path.clear();
    path.add_open_points(&buf[..n]);
    path.stroke_open(feather, &stroke(fill), mesh);
    // Скруглённые концы. У полупрозрачного цвета круг поверх конца полосы
    // дал бы более плотное пятно — там концы остаются прямыми.
    if fill.a() == 255 {
        for p in [buf[0], buf[n - 1]] {
            path.clear();
            path.add_circle(p, 0.5 * PROGRESS_W);
            path.fill(feather, fill, mesh);
        }
    }
}

/// Пунктир по контуру шестигранника `c, s` (1 pt внутри): на каждом ребре
/// целое число периодов «штрих 3 + промежуток 4», штрихи центрованы на
/// вершинах — углы сплошные, без «каши» обрезков.
fn dashed_hex(painter: &Painter, c: Pos2, s: f32, k: f32, color: Color32) {
    let s = s - 0.5 / COS30;
    if !(c.is_finite() && s.is_finite() && s > 2.0) || color.a() == 0 {
        return;
    }
    let pts = hex_pts(c, s);
    let period = (DASH + GAP) * k.max(0.5);
    let n = (s / period).round().max(1.0);
    let step = s / n;
    let half = 0.5 * step * DASH / (DASH + GAP);
    let stroke = Stroke::new(STROKE, color);
    for i in 0..6 {
        let (a, b) = (pts[i], pts[(i + 1) % 6]);
        let dir = (b - a) / s;
        for j in 0..=(n as usize) {
            let mid = j as f32 * step;
            let (t0, t1) = ((mid - half).max(0.0), (mid + half).min(s));
            if t1 > t0 {
                painter.line_segment([a + dir * t0, a + dir * t1], stroke);
            }
        }
    }
}

/// Режим подписей с учётом класса размера (как у орбиты).
fn label_mode<A>(sc: &Scene<'_, '_, '_, '_, A>) -> Labels {
    match sc.inp.class {
        Class::Full => sc.inp.labels,
        Class::Compact if sc.inp.labels == Labels::Always => Labels::Auto,
        Class::Compact => sc.inp.labels,
        Class::Tiny | Class::Hub => Labels::None,
    }
}

/// Сота кадра: где и как рисовать.
#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Центр в анимированном положении.
    c: Pos2,
    /// Сторона клетки (с масштабом вылета).
    s: f32,
    /// Масштаб вылета.
    scale: f32,
    /// Прозрачность содержимого и контура (вылет, приглушение, выключение).
    alpha: f32,
    /// Прозрачность фона (без приглушения фильтром).
    bg_alpha: f32,
    on: bool,
    hot: bool,
    focused: bool,
}

/// Состояние соты места `i` (`None` — ещё не вылетела или свободный слот).
fn cell_of<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    t: Timing,
    i: usize,
    n: usize,
    item: &Item,
) -> Option<Cell> {
    if matches!(item.kind, ItemKind::Free { .. }) {
        return None;
    }
    let slot = sc.slots.get(i)?;
    let Shape::Hex { c, s } = slot.shape else {
        return None;
    };
    let p_open = anim::stagger(t.nodes, i, n, t.per);
    let p = p_open.min(anim::stagger(t.page, i, n, t.per));
    if p <= 0.0 {
        return None;
    }
    let f = item.flags;
    let key = item.key();
    let on = matches!(item.kind, ItemKind::Nav { .. }) || f.enabled;
    let q = anim::spring_overshoot_with(p, t.spring);
    let scale = NODE_SCALE0 + (1.0 - NODE_SCALE0) * anim::spring_overshoot_with(p_open, t.spring);
    let show = (p * 2.2).min(1.0) * sc.fade;
    Some(Cell {
        c: sc.center + (c - sc.center) * q,
        s: s * scale,
        scale,
        alpha: show * if f.dimmed { DIM } else { 1.0 },
        bg_alpha: show,
        on,
        hot: sc.inp.enabled && on && sc.inp.hovered == Some(key),
        focused: sc.inp.focus == Some(key),
    })
}

/// Орбита из сот: трек, заглушки, соты, подписи, карточка хаба. Чипы и
/// список детей рисует общий код (`paint`).
pub(super) fn paint_hexorbit<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    hp: &mut HexPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let hub_class = sc.inp.class == Class::Hub;
    if !hub_class && t.expand > 0.0 {
        paint_track(sc, engine, t);
        paint_placeholders(sc, engine, t);
        paint_cells(ctx, sc, lm, hp, lt, t);
    }
    let Shape::Hex { c, s } = engine.decor().hub else {
        return;
    };
    let hub = sc.inp.hub;
    let hl = lm.see(
        ctx,
        sc.inp.instance,
        LiveKey::Hub,
        hub.progress,
        hub.badge,
        lt,
    );
    let e = if hub_class { 0.0 } else { t.expand };
    if sc.inp.expand.is_some() && !hub_class && t.expand < 1.0 {
        // Popup появляется и исчезает целиком: карточка — вместе с раскрытием.
        let mut p = sc.painter.clone();
        p.multiply_opacity(t.expand);
        paint_card(&Scene { painter: &p, ..*sc }, hp, c, s, e, hl);
    } else {
        paint_card(sc, hp, c, s, e, hl);
    }
}

/// Трек — замкнутая ломаная через центры 12 клеток, видимая только в
/// зазорах между занятыми сотами — «звенья» цепочки (внутри сот её нет, у
/// заглушек — тоже: пустой слот не перечёркнут и пунктир не путается со
/// звеньями). Прорисовка — длиной пути по доле кольца, как кольцо орбиты;
/// отрезки — `line_segment`, без выделений.
fn paint_track<A>(sc: &Scene<'_, '_, '_, '_, A>, engine: &Engine, t: Timing) {
    let (st, k) = (sc.st, sc.k);
    // Сторона клетки — из карточки хаба (1,75·S): места могут быть пусты.
    let Shape::Hex { s: hub_s, .. } = engine.decor().hub else {
        return;
    };
    let s = hub_s / HUB_HEX_K;
    let pt = |i: usize| {
        let (q, r) = HEX_ORBIT_CELLS[i % 12];
        sc.center + crate::geom::axial_to_px(i32::from(q), i32::from(r), s)
    };
    let total = 12.0 * t.ring.clamp(0.0, 1.0);
    let stroke = Stroke::new(1.2 * k.max(0.85), mul(st.fg_dim, 0.45 * sc.fade));
    if total <= 0.0 || stroke.color.a() == 0 || !(s.is_finite() && s > 0.0) {
        return;
    }
    // Занятые позиции страницы (узлы и циклический узел).
    let mut used = [false; 12];
    for it in &sc.frame.items {
        if !matches!(it.kind, ItemKind::Free { .. })
            && let Some(u) = used.get_mut(usize::from(it.pos))
        {
            *u = true;
        }
    }
    // Часть ребра вне нарисованных сот: апофема 0,93·S от каждого центра.
    let ad = s * HEX_DRAW * COS30;
    for i in 0..12 {
        let done = (total - i as f32).clamp(0.0, 1.0);
        if done <= 0.0 {
            break;
        }
        if !(used[i] && used[(i + 1) % 12]) {
            continue;
        }
        let (a, b) = (pt(i), pt(i + 1));
        let len = (b - a).length();
        if !(len.is_finite() && len > 2.0 * ad) {
            continue;
        }
        let dir = (b - a) / len;
        let (t0, t1) = (ad, ad + (len - 2.0 * ad) * done);
        sc.painter
            .line_segment([a + dir * t0, a + dir * t1], stroke);
    }
}

/// Заглушки незанятых позиций: пунктир `line`. Со свободными слотами
/// (`slots(true)`) — ещё «+»; наведённый слот — цветом внутри формы
/// (контур `fg_dim`, «+» `fg_hover`, заливка `node_bg_hover × 0,5`).
fn paint_placeholders<A>(sc: &Scene<'_, '_, '_, '_, A>, engine: &Engine, t: Timing) {
    let (p, st, k) = (sc.painter, sc.st, sc.k);
    let a = t.ring * sc.fade;
    if a <= 0.0 {
        return;
    }
    for &shape in engine.placeholders() {
        let Shape::Hex { c, s } = shape else {
            continue;
        };
        // Свободный слот кадра на этой клетке (цель при `slots(true)`).
        let key = sc
            .frame
            .items
            .iter()
            .zip(sc.slots)
            .find(|(it, sl)| {
                matches!(it.kind, ItemKind::Free { .. })
                    && (sl.shape.bounds().center() - c).length_sq() < 0.25
            })
            .map(|(it, _)| it.key());
        let hot = key.is_some() && sc.inp.enabled && sc.inp.hovered == key;
        let focused = key.is_some() && sc.inp.focus == key;
        let sd = s * HEX_DRAW;
        if hot {
            let fill = mul(st.node_bg_hover, SLOT_HOVER_FILL * st.fill_opacity * a);
            let inset = sd - STROKE / COS30;
            if inset > 1.0 {
                p.add(PathShape::convex_polygon(
                    hex_pts(c, inset).to_vec(),
                    fill,
                    Stroke::NONE,
                ));
            }
        }
        let line = if hot { st.fg_dim } else { st.line };
        dashed_hex(p, c, sd, k, mul(line, a));
        if key.is_some() {
            let col = if hot {
                st.fg_hover
            } else {
                mul(st.fg_dim, 0.6)
            };
            let arm = PLUS_ARM * k;
            let s = Stroke::new((1.4 * k).max(1.0), mul(col, a));
            p.line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], s);
            p.line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], s);
        }
        if focused {
            focus_outline(p, Shape::Hex { c, s: sd }, mul(st.focus_ring, a));
        }
    }
}

/// Цвет контура соты: фокус, выбор или совпадение, наведение, покой.
fn cell_line<A>(sc: &Scene<'_, '_, '_, '_, A>, item: &Item, cell: &Cell) -> Color32 {
    let (st, f) = (sc.st, item.flags);
    let line = if cell.focused {
        st.focus_ring
    } else if f.selected || f.child_selected || (f.matched && !f.dimmed) {
        st.accent
    } else if cell.hot {
        st.fg_dim
    } else {
        st.line
    };
    mul(
        line,
        if cell.focused {
            cell.bg_alpha
        } else {
            cell.alpha
        },
    )
}

/// Соты: заливки, контуры и прогресс по контуру — один меш, затем значки,
/// бейджи и подписи (бейдж на ребре — поверх контура прогресса).
fn paint_cells<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    lm: &mut LiveMemory,
    hp: &mut HexPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let st = sc.st;
    let n = sc.frame.items.len().min(sc.slots.len());
    let feather = 1.0 / sc.painter.pixels_per_point().max(0.1);
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(n * MESH_VERTS);
    mesh.reserve_triangles(n * MESH_TRIS);
    for (i, item) in sc.frame.items.iter().enumerate().take(n) {
        let Some(cell) = cell_of(sc, t, i, n, item) else {
            continue;
        };
        let bg = if cell.hot {
            st.node_bg_hover
        } else {
            st.node_bg
        };
        let bg = mul(
            bg,
            st.fill_opacity * cell.bg_alpha * if cell.on { 1.0 } else { NODE_DISABLED_BG },
        );
        let line = cell_line(sc, item, &cell);
        add_hex(
            &mut hp.path,
            &mut mesh,
            feather,
            cell.c,
            cell.s * HEX_DRAW,
            bg,
            line,
            STROKE,
        );
    }
    // Живые значения мест (на стеке: мест у сот не больше 12 + слоты).
    let nodes = sc.radial.nodes_slice();
    let data_of = |item: &Item| match item.kind {
        ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
        ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
    };
    let mut lives: SmallVec<[Option<Live>; 16]> = SmallVec::new();
    for (i, item) in sc.frame.items.iter().enumerate().take(n) {
        if cell_of(sc, t, i, n, item).is_none() {
            lives.push(None);
            continue;
        }
        let live = match data_of(item) {
            Some(d) => lm.see(
                ctx,
                sc.inp.instance,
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
        lives.push(Some(live));
    }
    // Прогресс и индикатор — по контуру; удержание заменяет их на время
    // удержания (своим тоном).
    for (i, item) in sc.frame.items.iter().enumerate().take(n) {
        let (Some(cell), Some(Some(live))) = (cell_of(sc, t, i, n, item), lives.get(i)) else {
            continue;
        };
        let a = cell.alpha;
        let track = mul(st.line, PROGRESS_TRACK * a);
        let (v, fill) = match (hold_of(sc.inp, item.key()), live.ring) {
            (Some(h), _) => (h, mul(st.fg_hover, a)),
            (None, Some(v)) => (v, mul(st.accent, a)),
            (None, None) => continue,
        };
        let sd = cell.s * HEX_DRAW;
        add_progress(&mut hp.path, &mut mesh, feather, cell.c, sd, v, track, fill);
    }
    if !mesh.is_empty() {
        sc.painter.add(egui::Shape::mesh(mesh));
    }
    for (i, item) in sc.frame.items.iter().enumerate().take(n) {
        let (Some(cell), Some(Some(live))) = (cell_of(sc, t, i, n, item), lives.get(i)) else {
            continue;
        };
        paint_cell_face(sc, item, &cell, data_of(item), *live);
    }
}

/// Содержимое соты: значок (или лицо шага, точки «Ещё»), отметка
/// переключателя, бейдж, подпись (прогресс — по контуру, в меше сот).
fn paint_cell_face<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    item: &Item,
    cell: &Cell,
    data: Option<&NodeData<'_, A>>,
    live: Live,
) {
    let (p, st, k, a, f) = (sc.painter, sc.st, sc.k, cell.alpha, item.flags);
    let sd = cell.s * HEX_DRAW;
    let u = k * cell.scale;
    let marked = f.selected || f.child_selected;
    let fg = if !cell.on {
        st.fg_disabled
    } else if marked || f.checked == Some(true) {
        st.accent
    } else if cell.hot {
        st.fg_hover
    } else {
        st.fg
    };
    let fg = mul(fg, a);

    // Подпись (R2): внутри клетки под значком; значок тогда выше центра.
    let frame = sc.frame;
    let reason = cell.hot || cell.focused || marked || (frame.filter_active && f.matched);
    let show_label = !frame.collapsed
        && !f.open
        && cell.s >= LABEL_MIN_SIDE
        && match label_mode(sc) {
            Labels::Always => frame.open.is_none() || reason,
            Labels::Auto => reason,
            Labels::None => false,
        };
    let ic = if show_label {
        cell.c - vec2(0.0, ICON_UP * cell.s)
    } else {
        cell.c
    };

    match item.kind {
        ItemKind::Nav {
            back_to_start,
            matches_elsewhere,
            ..
        } => {
            if back_to_start {
                let s = Stroke::new(1.6 * u.max(0.7), fg);
                let tip = ic + vec2(-4.0 * u, 0.0);
                p.line_segment([ic + vec2(2.0 * u, -5.0 * u), tip], s);
                p.line_segment([tip, ic + vec2(2.0 * u, 5.0 * u)], s);
            } else {
                for dx in [-6.0, 0.0, 6.0] {
                    p.circle_filled(ic + vec2(dx * u, 0.0), 1.8 * u, fg);
                }
            }
            if matches_elsewhere > 0 {
                let count = u32::try_from(matches_elsewhere).unwrap_or(u32::MAX);
                badge(
                    sc.tc,
                    p,
                    badge_at(cell.c, sd),
                    0.0,
                    Badge::Count(count),
                    st,
                    u,
                    a,
                );
            }
        }
        ItemKind::Free { .. } => {}
        ItemKind::Node { .. } => {
            let Some(d) = data else {
                return;
            };
            match *d.kind() {
                NodeKind::Stepper { value, step, .. } => {
                    let dim = mul(st.fg_dim, a);
                    stepper_face(sc.tc, p, ic, sd * COS30, (value, step), u, (fg, dim));
                }
                _ => icon_ink(
                    sc.tc,
                    p,
                    ic,
                    d.glyph(),
                    d.label(),
                    st.icon_size * cell.scale,
                    fg,
                ),
            }
            if let NodeKind::Toggle { on } = *d.kind() {
                let at = cell.c + vec2(0.0, TOGGLE_DY * sd);
                toggle_mark(p, at, (3.0 * u).max(1.5), on, st, a);
            }
            if let Some(b) = d.badge() {
                let u = u * live::bump_scale(live.bump, BUMP_AMP);
                badge(sc.tc, p, badge_at(cell.c, sd), 0.0, b, st, u, a);
            }
        }
    }

    if show_label {
        let s = match (item.kind, data) {
            (ItemKind::Nav { back_to_start, .. }, _) => {
                if back_to_start {
                    TEXT_BACK
                } else {
                    TEXT_MORE
                }
            }
            (_, Some(d)) => d.label(),
            _ => "",
        };
        let col = mul(if cell.on { st.fg } else { st.fg_disabled }, a);
        let at = cell.c + vec2(0.0, LABEL_DY * cell.s);
        // Не шире клетки и не до полосы прогресса по контуру (зазор 1,5 pt).
        let inner = 2.0 * (sd * COS30 - PROGRESS_INSET - 0.5 * PROGRESS_W - LABEL_PAD);
        let max_w = (LABEL_W * SQRT_3 * cell.s).min(inner);
        text::text(
            sc.tc,
            p,
            at,
            Align2::CENTER_CENTER,
            s,
            (LABEL_SIZE * u).max(LABEL_MIN),
            None,
            col,
            max_w,
        );
    }
}

/// Карточка хаба — шестигранник 1,75·S на 93 %: развёрнута — название и
/// подсказка (живая часть) строки состояния; свёрнута и в классе `Hub` —
/// значок `Hub` (или плюс). Бейдж и полоса статуса `Hub` — всегда; фокус —
/// контур 1 pt внутри.
fn paint_card<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    hp: &mut HexPaint,
    c: Pos2,
    s: f32,
    expand: f32,
    live: Live,
) {
    let (p, st, k, fade) = (sc.painter, sc.st, sc.k, sc.fade);
    let hub = sc.inp.hub;
    let sd = s * HEX_DRAW;
    let hot = sc.inp.enabled && sc.inp.hovered == Some(TargetKey::Hub);
    let focused = sc.inp.focus == Some(TargetKey::Hub);
    let bg = mul(
        if hot { st.node_bg_hover } else { st.node_bg },
        st.fill_opacity * fade,
    );
    let line = mul(if focused { st.focus_ring } else { st.line }, fade);
    let feather = 1.0 / p.pixels_per_point().max(0.1);
    let mut mesh = Mesh::default();
    add_hex(&mut hp.path, &mut mesh, feather, c, sd, bg, line, STROKE);
    if let Some(v) = live.ring {
        let track = mul(st.line, PROGRESS_TRACK * fade);
        add_progress(
            &mut hp.path,
            &mut mesh,
            feather,
            c,
            sd,
            v,
            track,
            mul(st.accent, fade),
        );
    }
    if !mesh.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }

    let e = easing::cubic_out(expand);
    let fg = mul(if hot { st.fg_hover } else { st.fg }, fade);
    // Свёрнута — значок (или плюс); развёрнута — тексты; посередине — смена.
    // Тексты — в классах `Full` (название и подсказка) и `Compact` (только
    // название); в `Tiny` и `Hub` карточка мала — значок.
    let class = sc.inp.class;
    let with_texts = matches!(class, Class::Full | Class::Compact);
    let (face, texts) = if with_texts {
        ((1.0 - 2.0 * e).max(0.0), (2.0 * e - 1.0).max(0.0))
    } else {
        (1.0, 0.0)
    };
    if face > 0.0 {
        match &hub.glyph {
            Some(g) => icon_ink(sc.tc, p, c, Some(g), "", st.icon_size, mul(fg, face)),
            None => {
                let arm = CARD_PLUS * k;
                let s = Stroke::new((1.6 * k).max(1.0), mul(fg, face));
                p.line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], s);
                p.line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], s);
            }
        }
    }
    if texts > 0.0 {
        let colors = (mul(st.fg, fade * texts), mul(st.fg_dim, fade * texts));
        paint_card_texts(sc, c, sd, class == Class::Full, colors);
    }
    if let Some(b) = hub.badge {
        let u = k * live::bump_scale(live.bump, BUMP_AMP);
        badge(sc.tc, p, badge_at(c, sd), 0.0, b, st, u, fade);
    }
}

/// Название и живая часть строки состояния по центру карточки `c` со
/// стороной `sd` (макет `.hubcard`): перенос по словам на 84 pt (не шире
/// карточки), название и подсказка — до двух строк каждая (лишнее —
/// многоточием); без `hint` — только название. Строки по центру, вертикаль —
/// по метрикам строк.
fn paint_card_texts<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    c: Pos2,
    sd: f32,
    hint: bool,
    (fg, dim): (Color32, Color32),
) {
    let (p, k, tc) = (sc.painter, sc.k, sc.tc);
    let (title, live) = status_texts(sc);
    let max_w = (2.0 * sd * COS30 - 2.0 * CARD_PAD * k).min(CARD_W * k);
    if !(max_w.is_finite() && max_w > 1.0) {
        return;
    }
    let tf = FontId::proportional(font_size((CARD_TITLE * k).max(9.0)));
    let hf = FontId::proportional(font_size((CARD_HINT * k).max(LABEL_MIN)));
    let tg = tc.borrow_mut().galley_wrapped(p, title, &tf, max_w, 2);
    let hg = hint.then(|| {
        tc.borrow_mut()
            .galley_fmt_wrapped(p, format_args!("{live}"), &hf, max_w, 2)
    });
    let hg = hg.filter(|g| !g.job.text.is_empty());
    let gap = CARD_GAP * k;
    let th = tg.rect.height();
    let h = th + hg.as_ref().map_or(0.0, |g| gap + g.rect.height());
    let top = c.y - 0.5 * h;
    if !(top.is_finite() && c.x.is_finite()) {
        return;
    }
    // Строки центрованы на x = 0 галлеи (`halign = Center`).
    let at = |g: &egui::Galley, y: f32| Pos2::new(c.x - g.rect.center().x, y - g.rect.min.y);
    p.galley(at(&tg, top), tg.clone(), fg);
    if let Some(hg) = hg {
        p.galley(at(&hg, top + th + gap), hg.clone(), dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Апофема-расстояние точки `p` до края шестигранника `c, s` (внутри —
    /// положительное): минимум по шести полуплоскостям.
    fn inset_of(c: Pos2, s: f32, p: Pos2) -> f32 {
        let a = s * COS30;
        (0..6)
            .map(|i| {
                let ang = (-60.0 + 60.0 * i as f32).to_radians();
                let n = vec2(ang.cos(), ang.sin());
                a - (p - c).dot(n)
            })
            .fold(f32::INFINITY, f32::min)
    }

    /// Точка по длине вдоль контура совпадает с оракулом-перебором (шаг по
    /// рёбрам с накоплением длины); контур замкнут; путь монотонен.
    #[test]
    fn perimeter_point_matches_walk_oracle() {
        let (c, s) = (Pos2::new(40.0, 50.0), 30.0);
        let pts = hex_pts(c, s);
        let per = 6.0 * s;
        for k in 0..=600 {
            let u = k as f32 / 600.0;
            // Оракул: пройти `u · периметр` по рёбрам.
            let mut left = u * per;
            let mut want = pts[0];
            for i in 0..6 {
                let (a, b) = (pts[i], pts[(i + 1) % 6]);
                let len = (b - a).length();
                if left <= len {
                    want = a + (b - a) * (left / len);
                    break;
                }
                left -= len;
                want = b;
            }
            let got = hex_perimeter_point(c, s, u);
            assert!((got - want).length() < 1e-3, "u={u}: {got:?} vs {want:?}");
            assert!(inset_of(c, s, got).abs() < 1e-3, "на контуре");
        }
        // Замыкание: 0 и 1 — верхняя вершина; старт — по часовой (вправо).
        assert!((hex_perimeter_point(c, s, 0.0) - pts[0]).length() < 1e-4);
        assert!((hex_perimeter_point(c, s, 1.0) - pts[0]).length() < 1e-3);
        assert!(hex_perimeter_point(c, s, 0.05).x > c.x, "по часовой");
        // Мусор не паникует и даёт точку контура.
        for u in [f32::NAN, -1.0, 2.0, f32::INFINITY] {
            assert!(hex_perimeter_point(c, s, u).is_finite());
        }
    }

    /// Длина ломаной дуги — ровно доля периметра и монотонна по `u`.
    #[test]
    fn arc_length_is_fraction_and_monotonic() {
        let (c, s) = (Pos2::new(0.0, 0.0), 20.0);
        let mut prev = -1.0;
        for k in 0..=240 {
            let u = k as f32 / 240.0;
            let mut buf = [Pos2::ZERO; 8];
            let n = hex_arc(c, s, u, &mut buf);
            assert!((1..=7).contains(&n));
            let len: f32 = buf[..n].windows(2).map(|w| (w[1] - w[0]).length()).sum();
            assert!((len - u * 6.0 * s).abs() < 1e-2, "u={u}: {len}");
            assert!(len >= prev - 1e-4, "монотонно");
            prev = len;
        }
    }

    /// Вершины меша прогресса — внутри формы и не ближе к краю, чем контур
    /// 1 pt (фокус и прогресс не перекрываются): 0, 35, 62, 100 %.
    #[test]
    fn progress_mesh_inside_and_clear_of_contour() {
        let (c, sd) = (Pos2::new(100.0, 100.0), 31.6);
        let col = Color32::from_rgb(10, 120, 250);
        for v in [0.0, 0.35, 0.62, 1.0] {
            let (mut path, mut mesh) = (Path::default(), Mesh::default());
            add_progress(&mut path, &mut mesh, 1.0, c, sd, v, Color32::GRAY, col);
            assert!(!mesh.is_empty(), "v={v}: хотя бы дорожка");
            for vert in &mesh.vertices {
                let d = inset_of(c, sd, vert.pos);
                // Край полосы с растушёвкой: средняя линия 2,75 − 1 − 0,5.
                assert!(
                    d >= STROKE - 1e-3,
                    "v={v}: вершина {:?} у края ({d})",
                    vert.pos
                );
            }
            let filled = mesh.vertices.iter().any(|x| x.color == col);
            assert_eq!(filled, v > 0.0, "v={v}");
        }
    }
}
