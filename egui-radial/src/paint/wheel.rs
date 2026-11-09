//! Рисование колеса (спека §9.4, утверждённый вид v7): подложка (общая с
//! веером, `fan::paint_plate`), сектора-четырёхугольники
//! одним мешем пула, значки по чернилам и подписи-сокращения по ширине
//! сектора, отметка переключателя слева от подписи, значение индикатора
//! строкой под ней, бейджи у внешней вершины, прогресс по периметру, центр-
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
use super::text::{
    TEXT_NO_VALUE, font_size, icon_galley, icon_ink_galley, stepper_face, text, text_fmt,
};
use super::{
    BUMP_AMP, DIM, Scene, Timing, disabled_bg, hold_of, label_mode, label_of, more_squares, mul,
    poly, toggle_mark_sq,
};
use crate::arrange::wheel::{WHEEL_BASE, WheelDims};
use crate::engine::Engine;
use crate::engine::frame::{Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Class, Poly, Shape};
use crate::model::{Badge, Labels, NodeKind};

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
/// Строка значения индикатора: кегль, центр ниже основания столбца и высота
/// рамки проверки, pt при `k = 1` (под полосой подписи `+3..+16`).
const VALUE_FONT: f32 = 9.5;
const VALUE_DY: f32 = 24.0;
const VALUE_BAND: f32 = 11.0;
/// Половина стороны отметки переключателя, pt при `k = 1`.
const MARK_R: f32 = 2.5;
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
const MESH_PLATE: usize = 2;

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
    let wd = WheelDims::of(wheel_k(sc.inp.square.width()), sc.inp.wheel);
    if !hub_class && t.expand > 0.0 {
        let center = sc.inp.square.center();
        super::fan::paint_plate(
            sc,
            engine,
            (&mut wp.meshes, MESH_PLATE),
            feather,
            t,
            Some((center, plate_grow(sc, center, t.expand))),
        );
        paint_sectors(ctx, sc, lm, wp, &wd, feather, lt);
        super::fan::paint_leader(sc, engine);
    }
    paint_hub(ctx, sc, engine, lm, wp, &wd, feather, lt, t);
}

/// Масштаб подложки вокруг центра колеса `center` в кадре раскрытия и
/// закрытия: наименьшая по секторам доля выноса (дальняя вершина позы
/// вылета, с перелётом пружины, к дальней вершине в покое; ещё не показанный
/// сектор — `0`). Подложка идёт за самым отстающим сектором и нигде не
/// выступает за вылетевшие формы дальше своего отступа; ведущие сектора
/// (ступенька 22 мс) в начале раскрытия идут без подложки, она догоняет.
/// Прежде она росла от 0,55 по общей доле раскрытия (макет v7 `.wplate`
/// `scale(.55)`) и в первых кадрах была заметно больше секторов, которые
/// стартуют из центра с масштабом 0,2; доля самого дальнего сектора давала
/// подложку шире отстающих (снимки окна, 09.11.2026). В покое и при полном
/// раскрытии `expand = 1` — ровно `1` (смена страницы, когда сектора новой
/// страницы вылетают заново, подложку не «качает»).
fn plate_grow<A>(sc: &Scene<'_, '_, '_, '_, A>, center: Pos2, expand: f32) -> f32 {
    if expand >= 1.0 {
        return 1.0;
    }
    let far = |s: Shape| match s {
        Shape::Poly(p) => p
            .points()
            .iter()
            .map(|&v| (v - center).length())
            .fold(0.0_f32, f32::max),
        other => {
            let b = other.bounds();
            [
                b.left_top(),
                b.right_top(),
                b.left_bottom(),
                b.right_bottom(),
            ]
            .iter()
            .map(|&v| (v - center).length())
            .fold(0.0_f32, f32::max)
        }
    };
    let mut g = f32::INFINITY;
    let mut settled = true;
    for (i, (slot, item)) in sc.slots.iter().zip(&sc.frame.items).enumerate() {
        if matches!(item.kind, ItemKind::Free { .. }) {
            continue;
        }
        let rest = far(slot.shape);
        if !(rest > 0.0 && rest.is_finite()) {
            continue;
        }
        let r = match sc.poses.get(i) {
            Some(p) if p.shown() => {
                settled &= p.p >= 1.0;
                far(p.shape) / rest
            }
            _ => {
                settled = false;
                0.0
            }
        };
        g = g.min(r);
    }
    if settled || !g.is_finite() {
        return 1.0;
    }
    g.max(0.0)
}

/// Цвета сектора (B1).
fn sector_ink<A>(sc: &Scene<'_, '_, '_, '_, A>, item: &Item, sv: &SectorView) -> super::Ink {
    let state = (sv.focused, sv.hot, sv.on);
    super::item_ink(sc.st, item.flags, state, sv.live.ring)
}

/// Что ещё должно поместиться у столбца «значок над подписью» сектора:
/// место отметки переключателя по бокам строки (`pad`, [`super::mark_pad`])
/// и строка значения индикатора под подписью шириной `value_w` (`0` — нет).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Extra {
    pub(super) pad: f32,
    pub(super) value_w: f32,
}

/// Рамка строки значения индикатора у столбца с основанием `c`: под полосой
/// подписи, ширина текста `vw`, масштаб `s`.
fn value_box(c: Pos2, vw: f32, s: f32) -> Rect {
    Rect::from_center_size(
        c + vec2(0.0, VALUE_DY * s),
        vec2(vw + 2.0 * s, VALUE_BAND * s),
    )
}

impl Extra {
    /// Строка значения (если есть) лежит в форме `inner` у основания `c`.
    fn value_fits(self, inner: &Poly, c: Pos2, s: f32) -> bool {
        self.value_w <= 0.0 || super::fan::box_in(inner, value_box(c, self.value_w, s))
    }
}

/// Подпись сектора: наибольшая ширина `lw ≤ полной`, при которой столбец
/// «значок над подписью» (с местом `ex.pad` по бокам строки) лежит в форме;
/// не короче `MIN_CHARS` знаков с многоточием (иначе — `None`, только
/// значок).
pub(super) fn fit_label<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    inner: &Poly,
    c: Pos2,
    label: &str,
    size: f32,
    ich: f32,
    s: f32,
    pad: f32,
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
        if stack_fits(inner, c, lw + pad, ich, s) {
            return Some(lw);
        }
        if lw <= least {
            break;
        }
        lw = (lw - 2.0 * s).max(least);
    }
    stack_fits(inner, c, lw + pad, ich, s).then_some(lw)
}

/// Столбец «значок над подписью» сектора: от центроида `c0`; если полная
/// подпись там не помещается, — ближайший к центроиду сдвиг по сетке с шагом
/// `COLUMN_STEP·s` в пределах `COLUMN_STEPS` шагов по оси сектора (от центра
/// колеса `center`) и поперёк неё, где она помещается целиком. У
/// диагональных секторов горизонтальная строка у центроида упирается в
/// боковой луч («Профай…», приёмка Task 20), а место для неё есть ближе к
/// одной из сторон. Нигде — центроид и сокращение `fit_label`.
///
/// `ex` — что ещё должно поместиться (отметка, строка значения). Если строка
/// значения не помещается у центроида, сетка перебирается и без полной
/// подписи у него; нигде — `(c0, None)`, вызывающий решает без строки.
fn column_fit<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    inner: &Poly,
    (center, c0): (Pos2, Pos2),
    label: &str,
    (size, ich, s): (f32, f32, f32),
    ex: Extra,
) -> (Pos2, Option<f32>) {
    let value_c0 = ex.value_fits(inner, c0, s);
    let at_c0 = if value_c0 {
        fit_label(sc, inner, c0, label, size, ich, s, ex.pad)
    } else {
        None
    };
    let full = text_w(sc.tc, sc.painter, label, size);
    if value_c0 && at_c0.is_none_or(|w| w >= full - 0.5) {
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
            if stack_fits(inner, c, full + ex.pad, ich, s) && ex.value_fits(inner, c, s) {
                best = Some((d2, c));
            }
        }
    }
    best.map_or((c0, at_c0), |(_, c)| (c, Some(full)))
}

/// Значение индикатора для `Display` (без `String` на кадр): «42 %» или
/// прочерк, если значения нет.
#[derive(Clone, Copy, Debug)]
struct GaugeText(Option<f32>);

impl std::fmt::Display for GaugeText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(v) => write!(f, "{:.0} %", v.clamp(0.0, 1.0) * 100.0),
            None => f.write_str(TEXT_NO_VALUE),
        }
    }
}

/// Где строка значения индикатора сектора.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueAt {
    /// Не индикатор.
    None,
    /// Третьей строкой под подписью.
    Below,
    /// На месте подписи (подпись не поместилась вместе со значением или
    /// подписи выключены; название — в центре при наведении).
    Row,
    /// Вместо значка (места нет и для строки).
    Icon,
}

/// Раскладка лица сектора: основание столбца, ширина подписи (`None` — без
/// подписи), место значения индикатора.
#[derive(Clone, Copy, Debug)]
struct SectorLayout {
    c: Pos2,
    lw: Option<f32>,
    value: ValueAt,
}

/// Раскладка лица сектора `drawn` (центроид `c0`, центр колеса `center`):
/// подпись `label` (`None` — подписи выключены) по [`column_fit`] с местом
/// `ex`. У индикатора (`ex.value_w > 0`) — по порядку: значок, подпись и
/// строка значения; значок и значение на месте подписи; значение вместо
/// значка. Ничто не ложится на соседнее (R-W4, приёмка демо).
fn sector_layout<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    drawn: &Poly,
    (center, c0): (Pos2, Pos2),
    label: Option<&str>,
    (size, ich, s): (f32, f32, f32),
    ex: Extra,
) -> SectorLayout {
    let gauge = ex.value_w > 0.0;
    let bare = SectorLayout {
        c: c0,
        lw: None,
        value: if gauge { ValueAt::Icon } else { ValueAt::None },
    };
    let Some(inner) = geom::poly_inset(drawn, LABEL_INSET) else {
        return bare;
    };
    if let Some(label) = label.filter(|l| !l.is_empty()) {
        let (c, lw) = column_fit(sc, &inner, (center, c0), label, (size, ich, s), ex);
        if !gauge {
            return SectorLayout {
                c,
                lw,
                value: ValueAt::None,
            };
        }
        if lw.is_some() && ex.value_fits(&inner, c, s) {
            return SectorLayout {
                c,
                lw,
                value: ValueAt::Below,
            };
        }
    }
    if gauge && stack_fits(&inner, c0, ex.value_w, ich, s) {
        return SectorLayout {
            c: c0,
            lw: None,
            value: ValueAt::Row,
        };
    }
    bare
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
        let kind = match item.kind {
            ItemKind::Node { .. } => data.map(|d| d.kind()),
            ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
        };
        let toggle = matches!(kind, Some(NodeKind::Toggle { .. }));
        let gauge = matches!(kind, Some(NodeKind::Gauge { .. })).then_some(GaugeText(sv.live.ring));
        let vfont = FontId::proportional(font_size(VALUE_FONT * s));
        let ex = Extra {
            pad: if toggle {
                super::mark_pad(MARK_R * s, s)
            } else {
                0.0
            },
            value_w: gauge.map_or(0.0, |g| {
                sc.tc
                    .borrow_mut()
                    .galley_fmt(sc.painter, format_args!("{g}"), &vfont, f32::INFINITY)
                    .size()
                    .x
            }),
        };
        let lay = sector_layout(
            sc,
            &sv.drawn,
            (center, c0),
            (mode != Labels::None && !sc.frame.collapsed).then_some(label),
            (lsize, ich, s),
            ex,
        );
        let (ic, lc) = match (lay.lw, lay.value) {
            (Some(_), _) | (None, ValueAt::Row) => {
                let (ic, lc) = super::stack_points(lay.c, s, (ICON_DY, LABEL_DY));
                (ic, Some(lc))
            }
            _ => (lay.c, None),
        };
        let value_at = match lay.value {
            ValueAt::None => None,
            ValueAt::Below => Some(value_box(lay.c, ex.value_w, s).center()),
            ValueAt::Row => lc,
            ValueAt::Icon => Some(ic),
        };
        let glyph = match (item.kind, data) {
            (ItemKind::Node { .. }, Some(d))
                if !matches!(d.kind(), NodeKind::Stepper { .. }) && lay.value != ValueAt::Icon =>
            {
                icon_galley(sc.tc, sc.painter, d.glyph(), d.label(), ich)
            }
            _ => None,
        };
        let mark = match kind {
            Some(&NodeKind::Toggle { on }) => {
                let label_row = lc.zip(lay.lw);
                Some((super::mark_at(ic, ich, label_row, MARK_R * s, s), on))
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
                    if let Some((at, on)) = mark {
                        toggle_mark_sq(sc.painter, at, MARK_R * s, on, st, sv.alpha);
                    }
                }
            }
        }
        if let (Some(lc), Some(w), true) = (lc, lay.lw, sv.alpha > 0.0) {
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
        if let (Some(at), Some(g)) = (value_at, gauge) {
            // Вместо значка — цветом значка; строкой — тише подписи.
            let col = if lay.value == ValueAt::Icon {
                fg
            } else {
                mul(st.fg_dim, sv.alpha)
            };
            let args = format_args!("{g}");
            let max_w = ex.value_w + 1.0;
            text_fmt(
                sc.tc,
                sc.painter,
                at,
                Align2::CENTER_CENTER,
                args,
                VALUE_FONT * s,
                col,
                max_w,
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
            let mut avoid = Rect::from_center_size(ic, Vec2::splat(ich));
            if let (Some(l), Some(w)) = (lc, lay.lw) {
                avoid = avoid.union(Rect::from_center_size(l, vec2(w + ex.pad, 12.0 * s)));
            }
            if let Some(v) = value_at {
                avoid = avoid.union(Rect::from_center_size(v, vec2(ex.value_w, 12.0 * s)));
            }
            if let Some((m, _)) = mark {
                avoid = avoid.union(Rect::from_center_size(m, Vec2::splat(2.0 * MARK_R * s)));
            }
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

/// Хаб-восьмиугольник: заливка, контур (фокус) 1 px внутри, прогресс по
/// периметру; в нём — название и подсказка цели под указателем или в фокусе
/// (карточка), иначе знак: «×» у popup, «+» у свёрнутой и класса `Hub`
/// панели, «–» у раскрытой (сворачивание); значок `Hub` у свёрнутой.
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
        let m = super::CardText {
            title: CARD_TITLE,
            hint: CARD_HINT,
            pad: CARD_PAD,
            gap: CARD_GAP,
        };
        super::card_texts(sc, r, s, fade, m);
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
