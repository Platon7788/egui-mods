//! Рисование веера (спека §9.3, утверждённый вид v7): подложка выпуклыми
//! частями без швов (R-C2), ячейки-четырёхугольники одним мешем пула,
//! значки по чернилам, подписи под значком (если помещаются у всех ячеек),
//! бейджи у внешнего угла, прогресс по периметру, хаб-восьмиугольник со
//! значком «+»/«×», карточка названия в выемке подложки (R-F8), линия-
//! указатель плашек детей. Дети (ряд и плашки) рисует `chip`.
//!
//! Правила проекта: состояния — только цветом внутри формы (`compose`, B1),
//! контур и фокус — 1 px внутри, акцентных заливок нет, ничего не выходит за
//! форму: растушёвка — внутри контура (`poly`).

use std::sync::Arc;

use egui::emath::easing;
use egui::epaint::Mesh;
use egui::epaint::tessellator::Path;
use egui::{Align2, FontId, Pos2, Rect, Stroke, Vec2, vec2};
use smallvec::SmallVec;

use super::hex::{flush_mesh, pool_mesh};
use super::status::status_texts;
use super::text::{font_size, icon_galley, icon_ink_galley, stepper_face, text, text_fmt};
use super::{
    BUMP_AMP, DIM, NODE_DISABLED_BG, Scene, Timing, hold_of, label_mode, label_of, more_squares,
    mul, poly, toggle_mark_sq,
};
use crate::arrange::{ChildMode, FanFrame, Fold, cell_badge, cell_drawn};
use crate::engine::Engine;
use crate::engine::frame::{Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Class, Poly, Shape};
use crate::model::{Badge, Labels, NodeKind};
use crate::present::{rotate_point, rotated};
use crate::texts::Shown;

/// Значок ячейки и ребёнка, pt (макет v7: 18 и 14; × `s`).
pub(crate) const FAN_ICON: f32 = 18.0;
pub(crate) const FAN_KID_ICON: f32 = 14.0;
/// Подпись ячейки и ребёнка ряда, pt (макет: 10,5).
pub(crate) const FAN_LABEL_FONT: f32 = 10.5;
/// Подпись под значком: значок выше центра на 6, полоса подписи — `+3..+16`
/// от центра (макет `fitsStack`), pt.
const STACK_ICON_DY: f32 = 6.0;
const STACK_LABEL_DY: f32 = 10.0;
const STACK_BAND: (f32, f32) = (3.0, 16.0);
/// Половина стороны отметки переключателя ячейки, pt (× `s`).
const CELL_MARK_R: f32 = 3.0;
/// Подпись и значок — не ближе к краю формы, pt (контур 1 и воздух).
const LABEL_INSET: f32 = 2.0;
/// Сдвиги всего столбца вдоль оси ячейки, пока подписи не поместятся у всех
/// (макет `rowStack`), pt.
const STACK_SHIFTS: [f32; 8] = [0.0, 4.0, -4.0, 8.0, -8.0, 12.0, 16.0, 20.0];
/// Бейдж: высота, наименьшая ширина, поле текста, кегль (макет: 12, 14, 6,
/// 9); точка — квадрат 6.
const BADGE_H: f32 = 12.0;
const BADGE_MIN_W: f32 = 14.0;
const BADGE_PAD_X: f32 = 6.0;
const BADGE_FONT: f32 = 9.0;
const BADGE_DOT: f32 = 6.0;
/// Подложка — непрозрачность заливки (макет: `.fanbg` 0,78).
const PLATE_ALPHA: f32 = 0.78;
/// Тон подложки — `bg`, сдвинутый к тону ячеек `node_bg` на эту долю (макет
/// v7: `--panel` между фоном `--bg` и ячейками `--panel2`). Чистый `bg` на
/// фоне того же тона (вкладка, светлая тема, popup над окном) не читался
/// (приёмка Task 9).
const PLATE_MIX: f32 = 0.45;
/// Контур подложки 1 px внутри формы — `line` с этой непрозрачностью (макет:
/// `.fanbg { stroke: var(--line) }`; тише контура ячеек).
const PLATE_LINE_ALPHA: f32 = 0.55;
/// Карточка: название 12,5 и подсказка 11 (макет `.fcb`/`.fci`), поля 6,
/// зазор строк 1, pt.
const CARD_TITLE: f32 = 12.5;
const CARD_HINT: f32 = 11.0;
const CARD_PAD: f32 = 6.0;
const CARD_GAP: f32 = 1.0;
/// Хаб: полудлина луча «+» (макет: значок 22 / 19), толщина, pt.
const HUB_ARM: f32 = 7.0;
const HUB_TURN: f32 = 135.0;
/// Контур хаба чуть светлее контура ячеек (макет: `line2` у хаба).
const HUB_LINE_MIX: f32 = 0.25;
/// Строка состояния без карточки: поле от угла квадрата, pt.
const STATUS_EDGE: f32 = 6.0;

/// Меши пула веера.
const MESH_PLATE: usize = 0;
const MESH_CELLS: usize = 1;
const MESH_HUB: usize = 2;
const MESH_CARD: usize = 3;

/// Память рисования веера: путь тесселятора (прогресс) и пул мешей (R15).
#[derive(Clone, Debug, Default)]
pub(crate) struct FanPaint {
    path: Path,
    meshes: Vec<Arc<Mesh>>,
}

/// Прямоугольник целиком в выпуклой форме.
pub(crate) fn box_in(poly: &Poly, r: Rect) -> bool {
    r.is_finite()
        && [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
        .iter()
        .all(|&p| poly.contains(p))
}

/// Подпись шириной `lw` помещается под значком `ich` в форме `inner`
/// (уже сжатой на [`LABEL_INSET`]) при центре столбца `c` (макет
/// `fitsStack`), масштаб `s`.
pub(crate) fn stack_fits(inner: &Poly, c: Pos2, lw: f32, ich: f32, s: f32) -> bool {
    let label = Rect::from_min_max(
        Pos2::new(c.x - 0.5 * lw - s, c.y + STACK_BAND.0 * s),
        Pos2::new(c.x + 0.5 * lw + s, c.y + STACK_BAND.1 * s),
    );
    let icon = Rect::from_center_size(c - vec2(0.0, STACK_ICON_DY * s), Vec2::splat(ich + 2.0 * s));
    box_in(inner, label) && box_in(inner, icon)
}

/// Общий для ряда сдвиг столбца вдоль оси каждой формы (`dirs` — единичные
/// оси), при котором подпись помещается у всех; `None` — только значки.
pub(crate) fn stack_shift(forms: &[(Poly, Pos2, Vec2, f32)], ich: f32, s: f32) -> Option<f32> {
    stack_shift_by(forms, ich, s, |_, _| true)
}

/// [`stack_shift`] с добавочным условием `extra(i, d)` для формы `i` при
/// сдвиге `d` (ряд детей: бейдж помещается рядом со столбцом).
pub(crate) fn stack_shift_by(
    forms: &[(Poly, Pos2, Vec2, f32)],
    ich: f32,
    s: f32,
    extra: impl Fn(usize, f32) -> bool,
) -> Option<f32> {
    if forms.is_empty() {
        return None;
    }
    STACK_SHIFTS.iter().map(|d| d * s).find(|&d| {
        forms.iter().enumerate().all(|(i, (inner, c, dir, lw))| {
            stack_fits(inner, *c + *dir * d, *lw, ich, s) && extra(i, d)
        })
    })
}

/// Столбец «значок над подписью» веера с основанием `base` (макет
/// `fitsStack`): центр значка и центр подписи.
pub(crate) fn stack_points(base: Pos2, s: f32) -> (Pos2, Pos2) {
    super::stack_points(base, s, (STACK_ICON_DY, STACK_LABEL_DY))
}

/// Полоса строки подписи по вертикали у подписи с центром `lc` (макет:
/// `y + 3 … y + 16` от основания столбца).
pub(crate) fn stack_label_band(lc: Pos2, s: f32) -> (f32, f32) {
    (
        lc.y + (STACK_BAND.0 - STACK_LABEL_DY) * s,
        lc.y + (STACK_BAND.1 - STACK_LABEL_DY) * s,
    )
}

/// Ширина текста `s` кеглем `size` (кэш галлей).
pub(crate) fn text_w(tc: &super::TextCell, p: &egui::Painter, s: &str, size: f32) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    let font = FontId::proportional(font_size(size));
    tc.borrow_mut().galley(p, s, &font, f32::INFINITY).size().x
}

/// Бейдж веера (макет v7): прямоугольник без скруглений цвета `warn`
/// (`critical`) с числом или «!», точка — квадрат; размер `size` из
/// [`badge_size`].
pub(crate) fn rect_badge(
    tc: &super::TextCell,
    p: &egui::Painter,
    st: &crate::style::RadialStyle,
    r: Rect,
    b: Badge,
    s: f32,
    a: f32,
) {
    let col = match b {
        Badge::Critical => st.critical,
        _ => st.warn,
    };
    p.rect_filled(r, 0.0, mul(col, a));
    let ink = mul(super::ink(col), a);
    let size = BADGE_FONT * s;
    match b {
        Badge::Count(n) if n > 99 => {
            text(
                tc,
                p,
                r.center(),
                Align2::CENTER_CENTER,
                "99+",
                size,
                None,
                ink,
                f32::INFINITY,
            );
        }
        Badge::Count(n) => {
            let args = format_args!("{n}");
            text_fmt(
                tc,
                p,
                r.center(),
                Align2::CENTER_CENTER,
                args,
                size,
                ink,
                f32::INFINITY,
            );
        }
        Badge::Warning | Badge::Critical => {
            text(
                tc,
                p,
                r.center(),
                Align2::CENTER_CENTER,
                "!",
                size,
                None,
                ink,
                f32::INFINITY,
            );
        }
        Badge::Dot => {}
    }
}

/// Размер бейджа веера при масштабе `s`.
pub(crate) fn badge_size(tc: &super::TextCell, p: &egui::Painter, b: Badge, s: f32) -> Vec2 {
    let h = BADGE_H * s;
    match b {
        Badge::Count(n) => {
            let font = FontId::proportional(font_size(BADGE_FONT * s));
            let g = if n > 99 {
                tc.borrow_mut().galley(p, "99+", &font, f32::INFINITY)
            } else {
                tc.borrow_mut()
                    .galley_fmt(p, format_args!("{n}"), &font, f32::INFINITY)
            };
            vec2((g.size().x + BADGE_PAD_X * s).max(BADGE_MIN_W * s), h)
        }
        Badge::Dot => Vec2::splat(BADGE_DOT * s),
        Badge::Warning | Badge::Critical => Vec2::splat(h),
    }
}

/// Ребро формы, дальнее от `hub` (внешняя хорда): начало прогресса.
pub(crate) fn outer_edge(poly: &Poly, hub: Pos2) -> usize {
    let pts = poly.points();
    let n = pts.len();
    (0..n)
        .max_by(|&a, &b| {
            let m = |i: usize| (pts[i].lerp(pts[(i + 1) % n], 0.5) - hub).length_sq();
            m(a).total_cmp(&m(b))
        })
        .unwrap_or(0)
}

/// Ячейка кадра: где и как рисовать.
#[derive(Clone, Copy, Debug)]
struct CellView {
    /// Нарисованная форма в показанной позе (поворот раскрытия).
    drawn: Poly,
    /// Поворот раскрытия вокруг хаба, градусы.
    deg: f32,
    alpha: f32,
    bg_alpha: f32,
    on: bool,
    hot: bool,
    focused: bool,
    live: Live,
}

/// Веер: подложка, ячейки, хаб, карточка (или строка состояния),
/// линия-указатель плашек. Дети и список — общий код (`chip`).
pub(super) fn paint_fan<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    fp: &mut FanPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let Some(fr) = sc.inp.fan else {
        return;
    };
    let hub_class = sc.inp.class == Class::Hub;
    let feather = 1.0 / sc.painter.pixels_per_point().max(0.1);
    if !hub_class && t.expand > 0.0 {
        paint_plate(sc, engine, (&mut fp.meshes, MESH_PLATE), feather, t, None);
        paint_cells(ctx, sc, engine, lm, fp, &fr, feather, lt);
        paint_leader(sc, engine);
    }
    paint_hub(ctx, sc, engine, lm, fp, &fr, feather, lt, t);
    if !hub_class && !sc.frame.collapsed && t.expand > 0.0 {
        paint_names(sc, engine, fp, &fr, feather, t.expand);
    }
}

/// Подложка вида (веер, колесо): контур со ступенью (ряд детей веера,
/// плитки колеса), пока дети показаны, иначе — подложка вида; выпуклые
/// части с растушёвкой только по контуру. Меш — `slot` пула `meshes`.
/// `grow` — масштаб рисунка вокруг точки (раскрытие колеса: подложка идёт
/// за выносом секторов, `paint::wheel::plate_grow`); попадание — по форме в
/// покое.
pub(super) fn paint_plate<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    (meshes, slot): (&mut Vec<Arc<Mesh>>, usize),
    feather: f32,
    t: Timing,
    grow: Option<(Pos2, f32)>,
) {
    let sh = engine.presentation();
    // Масштаб `0` (ни одной показанной формы) — рисовать нечего.
    if !sh.backdrop || grow.is_some_and(|(_, k)| k.is_nan() || k <= 0.0) {
        return;
    }
    let deco = engine.child_deco();
    let kids = sh.chips.iter().any(crate::present::Pose::shown);
    let stepped = matches!(deco.mode, ChildMode::Row | ChildMode::Tiles);
    let (outline, parts) = match deco.plate {
        Some(o) if stepped && kids && engine.list().is_none() => (o, &deco.plate_parts[..]),
        _ => match engine.backdrop().outline {
            Some(o) => (o, &engine.backdrop().parts[..]),
            None => return,
        },
    };
    let st = sc.st;
    let a = t.expand * sc.fade;
    let color = mul(
        st.bg.lerp_to_gamma(st.node_bg, PLATE_MIX),
        st.fill_opacity * PLATE_ALPHA * a,
    );
    // Масштаб вокруг точки — одной функцией для контура и частей: вершины
    // частей на контуре остаются побитово равными вершинам контура.
    let at = |p: Pos2| match grow {
        Some((c, k)) if k != 1.0 && k.is_finite() => c + (p - c) * k,
        _ => p,
    };
    let mut cb = [Pos2::ZERO; geom::PLATE_MAX];
    let src = outline.points();
    let cn = src.len().min(cb.len());
    for (o, &p) in cb.iter_mut().zip(src) {
        *o = at(p);
    }
    // Осевые рёбра контура — на сетку пикселей (как у линии контура); вершина
    // части, совпадающая с вершиной контура, берёт её привязанной: заливка и
    // линия не расходятся на полпикселя, швы частей остаются общими.
    let mut sb = [Pos2::ZERO; 32];
    let contour = poly::snap_contour(&cb[..cn], feather, &mut sb);
    if let Some(mesh) = pool_mesh(meshes, slot) {
        for part in parts {
            let mut pb = [Pos2::ZERO; geom::POLY_MAX];
            let pn = part.points().len().min(pb.len());
            for (o, &p) in pb.iter_mut().zip(part.points()) {
                let q = at(p);
                *o = cb[..cn]
                    .iter()
                    .position(|&w| w == q)
                    .and_then(|j| contour.get(j).copied())
                    .unwrap_or(q);
            }
            poly::fill_part(mesh, &pb[..pn], contour, color, feather);
        }
        let line = mul(st.line, st.fill_opacity * PLATE_LINE_ALPHA * a);
        poly::outline_inside(mesh, contour, 1.0, line, feather);
    }
    flush_mesh(sc.painter, meshes, slot);
}

/// Цвета ячейки (B1).
fn cell_ink<A>(sc: &Scene<'_, '_, '_, '_, A>, item: &Item, cv: &CellView) -> super::Ink {
    let state = (cv.focused, cv.hot, cv.on);
    super::item_ink(sc.st, item.flags, state, cv.live.ring)
}

/// Ячейки: тела одним мешем (заливка, контур или фокус 1 px внутри,
/// прогресс по периметру), затем лица — значок, подпись, бейдж.
fn paint_cells<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    fp: &mut FanPaint,
    fr: &FanFrame,
    feather: f32,
    lt: LiveTimes,
) {
    let st = sc.st;
    let s = fr.d.s;
    let hub = fr.hub();
    let nodes = sc.radial.nodes_slice();
    let data_of = |item: &Item| match item.kind {
        ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
        ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
    };
    let n = sc.frame.items.len().min(sc.slots.len());
    let mut cells: SmallVec<[Option<CellView>; 16]> = SmallVec::new();
    for (i, item) in sc.frame.items.iter().enumerate().take(n) {
        let pose = sc.poses.get(i).filter(|p| p.shown());
        let rest = cell_drawn(i, fr.n, &fr.d, &fr.f);
        let (Some(pose), Some(rest)) = (pose, rest) else {
            cells.push(None);
            continue;
        };
        if matches!(item.kind, ItemKind::Free { .. }) {
            cells.push(None);
            continue;
        }
        let deg = match engine.folds().get(i) {
            Some(&Fold::Rotate { deg, .. }) => deg * (1.0 - pose.q),
            _ => 0.0,
        };
        let drawn = match rotated(Shape::Poly(rest), hub, deg) {
            Shape::Poly(p) => p,
            _ => rest,
        };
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
        cells.push(Some(CellView {
            drawn,
            deg,
            alpha: show * if f.dimmed { DIM } else { 1.0 },
            bg_alpha: show,
            on,
            hot: sc.inp.enabled && on && sc.inp.hovered == Some(key),
            focused: sc.inp.focus == Some(key),
            live,
        }));
    }

    // Тела — один меш.
    if let Some(mesh) = pool_mesh(&mut fp.meshes, MESH_CELLS) {
        for (item, cv) in sc.frame.items.iter().zip(&cells) {
            let Some(cv) = cv else { continue };
            let ink = cell_ink(sc, item, cv);
            let bg = if cv.hot { st.node_bg_hover } else { st.node_bg };
            let bg = mul(
                bg,
                st.fill_opacity * cv.bg_alpha * if cv.on { 1.0 } else { NODE_DISABLED_BG },
            );
            let pts = cv.drawn.points();
            poly::fill_convex(mesh, pts, bg, feather, u32::MAX);
            let line = match ink.focus {
                Some(fc) => mul(fc, cv.bg_alpha),
                None => mul(ink.border, cv.alpha),
            };
            poly::outline_inside(mesh, pts, 1.0, line, feather);
            let (v, col) = match (hold_of(sc.inp, item.key()), cv.live.ring) {
                (Some(h), _) => (h, mul(st.fg_hover, cv.alpha)),
                (None, Some(v)) => (v, mul(ink.progress, cv.alpha)),
                (None, None) => continue,
            };
            let start = outer_edge(&cv.drawn, hub);
            poly::perimeter_progress(
                &mut fp.path,
                mesh,
                &cv.drawn,
                start,
                v,
                poly::PROGRESS_W,
                col,
                feather,
            );
        }
    }
    flush_mesh(sc.painter, &fp.meshes, MESH_CELLS);

    // Подписи под значком — если помещаются у всех ячеек (макет `rowStack`):
    // решение и сдвиг — по формам в покое.
    let mode = label_mode(sc);
    let ich = FAN_ICON * s;
    let lsize = FAN_LABEL_FONT * s;
    let mut forms: SmallVec<[(Poly, Pos2, Vec2, f32); 16]> = SmallVec::new();
    if mode != Labels::None && !sc.frame.collapsed {
        for (i, item) in sc.frame.items.iter().enumerate().take(n) {
            let (Some(rest), Some(slot)) = (cell_drawn(i, fr.n, &fr.d, &fr.f), sc.slots.get(i))
            else {
                forms.clear();
                break;
            };
            let Some(inner) = geom::poly_inset(&rest, LABEL_INSET) else {
                forms.clear();
                break;
            };
            let c = slot.label.pos;
            let dir = (c - hub).normalized();
            let lw = text_w(
                sc.tc,
                sc.painter,
                label_of(item, data_of(item), sc.inp.texts),
                lsize,
            );
            // Переключатель: место отметки слева от строки (по обе стороны —
            // подпись по центру столбца).
            let pad = match (item.kind, data_of(item).map(|d| d.kind())) {
                (ItemKind::Node { .. }, Some(NodeKind::Toggle { .. })) => {
                    super::mark_pad(CELL_MARK_R * s, s)
                }
                _ => 0.0,
            };
            forms.push((inner, c, dir, lw + pad));
        }
    }
    let shift = stack_shift(&forms, ich, s);

    let frame = sc.frame;
    for (i, (item, cv)) in sc.frame.items.iter().zip(&cells).enumerate() {
        let Some(cv) = cv else { continue };
        let Some(slot) = sc.slots.get(i) else {
            continue;
        };
        let data = data_of(item);
        let f = item.flags;
        let ink = cell_ink(sc, item, cv);
        let fg = mul(ink.icon, cv.alpha);
        let reason = cv.hot
            || cv.focused
            || f.selected
            || f.child_selected
            || (frame.filter_active && f.matched);
        let show_label = shift.is_some()
            && !f.open
            && match mode {
                Labels::Always => frame.open.is_none() || reason,
                Labels::Auto => reason,
                Labels::None => false,
            };
        let dir = (slot.label.pos - hub).normalized();
        let base = slot.label.pos + dir * shift.unwrap_or(0.0);
        // Значок: с подписью — выше центра, без — по центру (в покое).
        let (ic, lc) = if show_label {
            let (ic, lc) = stack_points(base, s);
            (ic, Some(lc))
        } else {
            (slot.label.pos, None)
        };
        let icon_box = if show_label {
            // Столбец «значок над подписью» целиком (макет: `hw = max(9, lw/2)`).
            let hw = (9.0 * s).max(0.5 * forms.get(i).map_or(0.0, |f| f.3));
            Rect::from_min_max(
                Pos2::new(base.x - hw, base.y - 15.0 * s),
                Pos2::new(base.x + hw, base.y + 16.0 * s),
            )
        } else {
            Rect::from_center_size(ic, Vec2::splat(ich))
        };
        let ic_s = rotate_point(ic, hub, cv.deg);
        let glyph = match (item.kind, data) {
            (ItemKind::Node { .. }, Some(d)) if !matches!(d.kind(), NodeKind::Stepper { .. }) => {
                icon_galley(sc.tc, sc.painter, d.glyph(), d.label(), ich)
            }
            _ => None,
        };
        let u = s;
        match item.kind {
            ItemKind::Nav { back_to_start, .. } => {
                if back_to_start {
                    let stroke = Stroke::new(1.6 * u, fg);
                    let tip = ic_s + vec2(-4.0 * u, 0.0);
                    sc.painter
                        .line_segment([ic_s + vec2(2.0 * u, -5.0 * u), tip], stroke);
                    sc.painter
                        .line_segment([tip, ic_s + vec2(2.0 * u, 5.0 * u)], stroke);
                } else {
                    more_squares(sc.painter, ic_s, 1.6 * u, 6.0 * u, fg);
                }
            }
            ItemKind::Free { .. } => {}
            ItemKind::Node { .. } => {
                if let Some(d) = data {
                    match (d.kind(), glyph) {
                        (&NodeKind::Stepper { value, step, .. }, _) => {
                            let dim = mul(st.fg_dim, cv.alpha);
                            let rr = 0.5 * (fr.d.a1 - fr.d.a0);
                            stepper_face(
                                sc.tc,
                                sc.painter,
                                ic_s,
                                rr,
                                Shown::step(d.value_text(), value, step),
                                u,
                                (fg, dim),
                                1.0,
                            );
                        }
                        (_, Some(g)) => icon_ink_galley(sc.painter, ic_s, g, fg),
                        (_, None) => {}
                    }
                    if let NodeKind::Toggle { on } = *d.kind() {
                        let r = CELL_MARK_R * u;
                        let row = lc.map(|lc| (lc, text_w(sc.tc, sc.painter, d.label(), lsize)));
                        let at = super::mark_at(ic, ich, row, r, s);
                        let at = rotate_point(at, hub, cv.deg);
                        toggle_mark_sq(sc.painter, at, r, on, st, cv.alpha);
                    }
                }
            }
        }
        if let (Some(lc), true) = (lc, cv.alpha > 0.0) {
            let col = mul(if cv.on { st.fg } else { st.fg_disabled }, cv.alpha);
            let w = forms.get(i).map_or(f32::INFINITY, |f| f.3 + 1.0);
            text(
                sc.tc,
                sc.painter,
                rotate_point(lc, hub, cv.deg),
                Align2::CENTER_CENTER,
                label_of(item, data, sc.inp.texts),
                lsize,
                None,
                col,
                w,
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
            let k = live::bump_scale(cv.live.bump, BUMP_AMP);
            let size = badge_size(sc.tc, sc.painter, b, s);
            if let Some(r) = cell_badge(fr, i, size, icon_box) {
                let c = rotate_point(r.center(), hub, cv.deg);
                let r = Rect::from_center_size(c, r.size());
                // «Подпрыгивание» — внутрь своего места (не за форму).
                let r = if k > 1.0 {
                    Rect::from_center_size(c, r.size() * k.min(1.15))
                } else {
                    r
                };
                rect_badge(sc.tc, sc.painter, st, r, b, s, cv.alpha);
            }
        }
    }
}

/// Линия-указатель плашек: два прямых отрезка от кромки ячейки к столбцу,
/// цвет `line`, у наведённой (сфокусированной) плашки — `fg_dim`; гаснет с
/// плашкой, к которой ведёт.
fn paint_leader<A>(sc: &Scene<'_, '_, '_, '_, A>, engine: &Engine) {
    let deco = engine.child_deco();
    if deco.mode != ChildMode::Plates || engine.list().is_some() {
        return;
    }
    let Some((pts, li)) = deco.leader else {
        return;
    };
    let Some(pose) = engine.presentation().chips.get(li).filter(|p| p.shown()) else {
        return;
    };
    let key = sc.frame.chips.get(li).map(|c| c.key());
    let hot = key.is_some() && (sc.inp.hovered == key || sc.inp.focus == key);
    let col = if hot { sc.st.fg_dim } else { sc.st.line };
    let stroke = Stroke::new(1.0, mul(col, pose.chip_alpha() * sc.fade));
    if pts.iter().all(|p| p.is_finite()) {
        sc.painter.line_segment([pts[0], pts[1]], stroke);
        sc.painter.line_segment([pts[1], pts[2]], stroke);
    }
}

/// Хаб-восьмиугольник: заливка, контур (фокус) 1 px внутри, «+», повёрнутый
/// в «×» раскрытием; свёрнутый со значком `Hub` — значок; прогресс по
/// периметру и бейдж `Hub`.
fn paint_hub<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    fp: &mut FanPaint,
    fr: &FanFrame,
    feather: f32,
    lt: LiveTimes,
    t: Timing,
) {
    let Shape::Poly(hp) = engine.decor().hub else {
        return;
    };
    let hub_class = sc.inp.class == Class::Hub;
    let st = sc.st;
    let s = fr.d.s;
    let hub = sc.inp.hub;
    let live = lm.see(ctx, LiveKey::Hub, hub.progress, hub.badge, lt);
    // Popup появляется и исчезает целиком: хаб — вместе с раскрытием.
    let fade = sc.fade
        * if sc.inp.expand.is_some() && !hub_class {
            t.expand
        } else {
            1.0
        };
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
    if let Some(mesh) = pool_mesh(&mut fp.meshes, MESH_HUB) {
        poly::fill_convex(mesh, hp.points(), bg, feather, u32::MAX);
        poly::outline_inside(mesh, hp.points(), 1.0, mul(line, fade), feather);
        if let Some(v) = live.ring {
            poly::perimeter_progress(
                &mut fp.path,
                mesh,
                &hp,
                outer_edge(&hp, fr.f.to_screen(Vec2::splat(1000.0))),
                v,
                poly::PROGRESS_W,
                mul(st.accent, fade),
                feather,
            );
        }
    }
    flush_mesh(sc.painter, &fp.meshes, MESH_HUB);
    let c = hp.centroid();
    let e = easing::cubic_out(if hub_class { 0.0 } else { t.expand });
    let fg = mul(if hot { st.fg_hover } else { st.fg }, fade);
    if let Some(g) = &hub.glyph {
        let ga = (1.0 - 2.0 * e).max(0.0);
        if ga > 0.0
            && let Some(gl) = icon_galley(sc.tc, sc.painter, Some(g), "", FAN_ICON * s)
        {
            icon_ink_galley(sc.painter, c, gl, mul(fg, ga));
        }
    }
    let pa = if hub.glyph.is_some() {
        (2.0 * e - 1.0).max(0.0)
    } else {
        1.0
    };
    if pa > 0.0 {
        let arm = HUB_ARM * s;
        let r = egui::emath::Rot2::from_angle((HUB_TURN * e).to_radians());
        let stroke = Stroke::new((1.6 * s).max(1.0), mul(fg, pa));
        for v in [vec2(arm, 0.0), vec2(0.0, arm)] {
            let v = r * v;
            sc.painter.line_segment([c - v, c + v], stroke);
        }
    }
    if let Some(b) = hub.badge {
        let size = badge_size(sc.tc, sc.painter, b, s);
        // У вершины хаба со стороны раскрытия, внутри формы.
        let corner = hp
            .points()
            .iter()
            .enumerate()
            .max_by(|a, b| {
                let to = fr.f.to_screen(vec2(1000.0, 1000.0));
                (*b.1 - to).length_sq().total_cmp(&(*a.1 - to).length_sq())
            })
            .map_or(0, |(i, _)| i);
        if let Some(r) = crate::arrange::badge_box(&hp, corner, size, Rect::NOTHING) {
            rect_badge(sc.tc, sc.painter, st, r, b, s, fade);
        }
    }
}

/// Название и подсказка наведённого: карточка в выемке подложки (R-F8) в
/// классах `Full`/`Compact`; иначе — строка состояния у угла квадрата,
/// противоположного вееру.
fn paint_names<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    fp: &mut FanPaint,
    fr: &FanFrame,
    feather: f32,
    expand: f32,
) {
    let st = sc.st;
    let s = fr.d.s;
    let a = expand * sc.fade;
    let card = engine
        .decor()
        .card
        .filter(|_| matches!(sc.inp.class, Class::Full | Class::Compact));
    if let Some(r) = card {
        if let Some(cp) = geom::chamfer_corners(
            &[
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            fr.d.cut,
        ) && let Some(mesh) = pool_mesh(&mut fp.meshes, MESH_CARD)
        {
            poly::fill_convex(
                mesh,
                cp.points(),
                mul(st.bg, st.fill_opacity * a),
                feather,
                u32::MAX,
            );
            poly::outline_inside(mesh, cp.points(), 1.0, mul(st.line, a), feather);
        }
        flush_mesh(sc.painter, &fp.meshes, MESH_CARD);
        let m = super::CardText {
            title: CARD_TITLE,
            hint: CARD_HINT,
            pad: CARD_PAD,
            gap: CARD_GAP,
        };
        super::card_texts(sc, r, s, a, m);
        return;
    }
    let (title, live) = status_texts(sc);
    // Строка состояния: у угла квадрата, противоположного вееру.
    let sq = sc.inp.square;
    let (sx, sy) = (fr.f.sx.signum(), fr.f.sy.signum());
    let corner = Pos2::new(
        if sx > 0.0 { sq.right() } else { sq.left() },
        if sy > 0.0 { sq.bottom() } else { sq.top() },
    );
    let align = Align2([
        if sx > 0.0 {
            egui::Align::Max
        } else {
            egui::Align::Min
        },
        if sy > 0.0 {
            egui::Align::Max
        } else {
            egui::Align::Min
        },
    ]);
    let e = STATUS_EDGE * s;
    let at = corner + vec2(-sx * e, -sy * e);
    let max_w = sq.width() * 0.6;
    let big = (12.5 * s).max(9.0);
    let small = (11.0 * s).max(8.0);
    let tiny = sc.inp.class == Class::Tiny;
    let (fg, dim) = (mul(st.fg, a), mul(st.fg_dim, a));
    if sy > 0.0 && !tiny {
        // Угол снизу: подсказка у края, название над ней.
        let args = format_args!("{live}");
        let r = text_fmt(sc.tc, sc.painter, at, align, args, small, dim, max_w);
        let y = if r.is_positive() { r.top() - s } else { at.y };
        text(
            sc.tc,
            sc.painter,
            Pos2::new(at.x, y),
            align,
            title,
            big,
            None,
            fg,
            max_w,
        );
        return;
    }
    let r = text(sc.tc, sc.painter, at, align, title, big, None, fg, max_w);
    if !tiny && r.is_positive() {
        let at2 = Pos2::new(at.x, r.bottom() + s);
        let args = format_args!("{live}");
        text_fmt(sc.tc, sc.painter, at2, align, args, small, dim, max_w);
    }
}
