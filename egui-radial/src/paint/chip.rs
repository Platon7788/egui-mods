//! Чипы раскрытого узла (спека §7.5): вылет от родителя с перелётом и
//! гашение уходящих на месте (A2); содержимое — данные ребёнка в форме
//! пилюли. Список детей класса `Tiny` — пункты меню на одной подложке.

use std::cell::RefCell;
use std::sync::Arc;

use egui::epaint::tessellator::Path;
use egui::epaint::{ColorMode, Mesh, PathStroke};
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::arrange::{LIST_ROW_H, LIST_ROW_R, ListLayout};

use super::text::{
    TEXT_NO_VALUE, TextCell, badge_inline, icon, sign_mark, text, text_fmt, value_text,
    value_text_at,
};
use super::{
    ArcMeshes, DIM, Marks, NODE_DISABLED_BG, Scene, Timing, badge_of, compose, fill_shape,
    focus_outline, hold_of, mul, toggle_mark,
};
use crate::engine::Engine;
use crate::engine::frame::{ChipKind, Flags};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Shape};
use crate::model::{NodeData, NodeKind};
use crate::present::{self, Pose};
use crate::style::RadialStyle;

/// Чипы раскрытого узла (вылет от родителя) и уходящие (A2: гаснут на
/// месте с показанной в момент перехвата позы, поверх текущих — смена
/// раскрытого узла посреди анимации не дёргает ни те, ни другие).
pub(super) fn paint_chips<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    lt: LiveTimes,
) {
    let frame = sc.frame;
    let nodes = sc.radial.nodes_slice();
    let (hub, row_shift) = fan_row(sc, engine);
    // Позы — общие с регистрацией (A1, `Engine::present`).
    for (pose, ch) in engine.presentation().chips.iter().zip(&frame.chips) {
        let data = nodes
            .get(ch.node_index)
            .and_then(|nd| nd.children().get(ch.child_index))
            .map(|c| c.data());
        let key = ch.key();
        // Живые значения ребёнка — как у узла: развёртка кольца и
        // «подпрыгивание» бейджа только при смене данных.
        let live = data.map_or(
            Live {
                ring: None,
                bump: 0.0,
            },
            |d| lm.see(ctx, LiveKey::Node(d.id()), ring_of(d), d.badge(), lt),
        );
        let cs = ChipState {
            hot: sc.inp.enabled && sc.inp.hovered == Some(key),
            focused: sc.inp.focus == Some(key),
            hold: hold_of(sc.inp, key),
            live,
            label: more_label(ch.kind),
            stack: row_shift,
            hub,
        };
        chip(sc, *pose, ch.flags, cs, data);
    }
    for &(id, flags, pose) in &engine.presentation().exits {
        let data = sc.radial.find(id).map(|v| v.data);
        // Уходящий чип — последние данные без анимации; ребёнка, ушедшего из
        // модели, — пустая пилюля.
        let cs = ChipState {
            hot: false,
            focused: false,
            hold: None,
            live: Live {
                ring: data.and_then(ring_of).filter(|v| v.is_finite()),
                bump: 0.0,
            },
            // Ушедший «ещё…» — служебный id, данных нет.
            label: data.is_none().then_some(TEXT_KIDS_MORE),
            stack: None,
            hub,
        };
        chip(sc, pose, flags, cs, data);
    }
}

/// Подпись чипа «ещё…» страниц детей (R-C4).
const TEXT_KIDS_MORE: &str = "Ещё…";

/// Своя подпись чипа: у «ещё…» детей — [`TEXT_KIDS_MORE`].
fn more_label(kind: ChipKind) -> Option<&'static str> {
    matches!(kind, ChipKind::More { .. }).then_some(TEXT_KIDS_MORE)
}

/// Скругление подложки списка, pt.
const LIST_RADIUS: f32 = 8.0;
/// Отступ содержимого строки от её левого и правого края, pt.
const ROW_PAD_X: f32 = 8.0;
/// Ширина колонки значка (отметки переключателя, «−» шага), pt: подписи всех
/// строк начинаются с одного места.
const ICON_COL: f32 = 16.0;
/// Зазор между колонкой значка и подписью, подписью и значением, pt.
const ROW_GAP_X: f32 = 8.0;
/// Шрифт строки, pt (полупункты — кэш текстов).
const ROW_FONT: f32 = 12.5;
/// Шкала доли (прогресс, индикатор) справа в строке перед «NN %»: ширина и
/// толщина, pt.
const METER_W: f32 = 44.0;
const METER_H: f32 = 4.0;
/// Самое широкое значение доли: под него — место «NN %» (шкала не ездит при
/// смене значения).
const PCT_WIDEST: &str = "100 %";
/// Сторона отметки переключателя, pt.
const CHECK: f32 = 12.0;
/// Скругление отметки переключателя строки, pt (кроме веера и колеса).
const CHECK_R: f32 = 3.0;
/// Ползунок прокрутки поверх строк у правого края подложки: толщина и отступ
/// от края, pt; непрозрачность тона `fg_dim` в покое и под указателем.
const SCROLL_W: f32 = 3.0;
const SCROLL_INSET: f32 = 2.5;
const SCROLL_ALPHA: f32 = 0.3;
const SCROLL_ALPHA_HOT: f32 = 0.6;
/// Затухание у края со скрытыми строками: высота, pt (не больше четверти
/// видимой части), и непрозрачность у самого края — градиент
/// `α(y) = 0,92·(1 − y/h)` одним четырёхугольником на край (B3).
const FADE_H: f32 = 20.0;
const FADE_ALPHA: f32 = 0.92;
/// Слабый тон заполнения удержания (доля непрозрачности `fg`).
const HOLD_TONE: f32 = 0.14;

/// Нужна ли строке колонка значка слева.
fn needs_icon_col<A>(d: &NodeData<'_, A>) -> bool {
    matches!(d.kind(), NodeKind::Toggle { .. } | NodeKind::Stepper { .. }) || d.glyph().is_some()
}

/// Список детей класса `Tiny` в своём слое (`lp`, обрезка по подложке) —
/// как контекстное меню: одна подложка (скругление, 1 px рамка тоном
/// `line`, фон `bg`), внутри плоские строки без рамок и разделителей
/// (видимые; проявляются ступенькой без вылета). При переполнении —
/// затухание у края со скрытыми строками и тонкий ползунок у правого края.
pub(super) fn paint_list<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    lp: &Painter,
    l: &ListLayout,
    engine: &Engine,
    lm: &mut LiveMemory,
    lt: LiveTimes,
    t: Timing,
    fade: &mut Vec<Arc<Mesh>>,
) {
    let st = sc.inp.list_style.unwrap_or(sc.st);
    // Подложка — сразу целиком (меню появляется в кадре открытия, без
    // мигания), строки проявляются ступенькой поверх неё.
    let a = sc.fade * t.expand.min(1.0);
    if a <= 0.0 {
        return;
    }
    // Веер и колесо — только прямые: подложка, строки, отметки и шкалы без
    // скруглений.
    let straight = super::straight(sc.inp.view);
    let rad = |r: f32| if straight { 0.0 } else { r };
    lp.rect(
        l.card,
        rad(LIST_RADIUS),
        mul(st.bg, st.fill_opacity * a),
        Stroke::new(1.0, mul(st.line, a)),
        StrokeKind::Inside,
    );
    let rows = lp.with_clip_rect(l.viewport.intersect(lp.clip_rect()));
    let lsc = Scene {
        painter: &rows,
        st,
        k: 1.0,
        ..*sc
    };
    let frame = sc.frame;
    let nodes = sc.radial.nodes_slice();
    let data_of = |node: usize, child: usize| {
        nodes
            .get(node)
            .and_then(|nd| nd.children().get(child))
            .map(|c| c.data())
    };
    // Колонка значка — у всех строк, если она нужна хоть одной (подписи
    // выровнены по одному краю, как в меню).
    let col = frame
        .chips
        .iter()
        .any(|ch| data_of(ch.node_index, ch.child_index).is_some_and(|d| needs_icon_col(d)));
    // Указатель — в координатах слоя списка (A8).
    let ptr = ctx
        .input(|i| i.pointer.hover_pos())
        .and_then(|g| crate::engine::input::to_layer(ctx, lp.layer_id(), g));
    // Доля строки — поза движка (A1): видимые строки проявляются ступенькой.
    for (pose, ch) in engine.presentation().chips.iter().zip(&frame.chips) {
        let rect = pose.shape.bounds();
        // Строго пересекающие видимую часть: строка, лишь касающаяся её края
        // (строки идут вплотную), не видна.
        if !present::row_visible(rect, l.viewport) {
            continue;
        }
        let p = pose.p;
        let data = data_of(ch.node_index, ch.child_index);
        let key = ch.key();
        let live = data.map_or(
            Live {
                ring: None,
                bump: 0.0,
            },
            |d| lm.see(ctx, LiveKey::Node(d.id()), ring_of(d), d.badge(), lt),
        );
        let cs = ChipState {
            hot: sc.inp.enabled && sc.inp.hovered == Some(key),
            focused: sc.inp.focus == Some(key),
            hold: hold_of(sc.inp, key),
            live,
            label: more_label(ch.kind),
            stack: None,
            hub: Pos2::ZERO,
        };
        let row = RowPaint {
            rect,
            p: p.min(a),
            col,
            ptr,
        };
        list_row(&lsc, row, ch.flags, cs, data);
    }
    if l.max_scroll > 0.0 {
        let v = l.viewport;
        // Затухание: у верхнего края — когда выше есть строки, у нижнего —
        // когда ниже; проявляется по мере прокрутки (первые `FADE_H` pt).
        let top = (l.scroll / FADE_H).clamp(0.0, 1.0);
        let bottom = ((l.max_scroll - l.scroll) / FADE_H).clamp(0.0, 1.0);
        let fill = st.fill_opacity * a;
        if let Some(mesh) = super::hex::pool_mesh(fade, 0) {
            fade_edge(mesh, v, true, mul(st.bg, fill * top));
            fade_edge(mesh, v, false, mul(st.bg, fill * bottom));
        }
        super::hex::flush_mesh(&rows, fade, 0);
        // Ползунок — поверх строк у правого края, ярче под указателем.
        let content = v.height() + l.max_scroll;
        let len = (v.height() * v.height() / content)
            .max(LIST_ROW_H * 0.75)
            .min(v.height());
        let y0 = v.top() + (v.height() - len) * (l.scroll / l.max_scroll);
        let x1 = l.card.right() - SCROLL_INSET;
        let thumb = Rect::from_min_max(egui::pos2(x1 - SCROLL_W, y0), egui::pos2(x1, y0 + len));
        let hot = ptr.is_some_and(|q| l.card.contains(q));
        let alpha = if hot { SCROLL_ALPHA_HOT } else { SCROLL_ALPHA };
        lp.rect_filled(thumb, rad(SCROLL_W * 0.5), mul(st.fg_dim, alpha * a));
    }
}

/// Затухание у края `v` (верхнего при `top`) в меш: четырёхугольник с
/// градиентом цвета `color` от непрозрачности [`FADE_ALPHA`] у края к нулю
/// на высоте `h = min(20, H/4)` (`color` — с уже учтённой долей проявления).
/// Вершинные цвета интерполирует растеризатор — плавно, без полос; меш —
/// из пула, без выделений.
fn fade_edge(mesh: &mut Mesh, v: Rect, top: bool, color: Color32) {
    let h = FADE_H.min(v.height() * 0.25);
    if color.a() == 0 || !(h > 0.0 && v.is_finite()) {
        return;
    }
    let (edge, inner) = if top {
        (v.top(), v.top() + h)
    } else {
        (v.bottom(), v.bottom() - h)
    };
    let solid = mul(color, FADE_ALPHA);
    let i = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
    mesh.colored_vertex(egui::pos2(v.left(), edge), solid);
    mesh.colored_vertex(egui::pos2(v.right(), edge), solid);
    mesh.colored_vertex(egui::pos2(v.right(), inner), Color32::TRANSPARENT);
    mesh.colored_vertex(egui::pos2(v.left(), inner), Color32::TRANSPARENT);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

/// Строка списка в кадре.
#[derive(Clone, Copy, Debug)]
struct RowPaint {
    /// Прямоугольник строки (со сдвигом прокрутки).
    rect: Rect,
    /// Доля проявления.
    p: f32,
    /// Колонка значка есть у списка.
    col: bool,
    /// Указатель (половина шага под ним светлее).
    ptr: Option<Pos2>,
}

/// Строка списка — пункт меню: плоская, без рамки; состояния — только фоном
/// внутри строки (наведение — тон наведения, выбор и фокус — тон узла,
/// фокус — ещё 1 px контур внутри), без заливки акцентом; выключенная —
/// приглушённый текст.
///
/// Слева колонка значка (глиф, отметка переключателя, «−» шага), подпись
/// влево после неё, справа значение: у шага «значение +» (половины строки —
/// уменьшить/увеличить, как у чипа), бейдж — пилюлей
/// внутри строки, у доли (индикатор, прогресс) — шкала и «NN %» справа;
/// удержание заполняет строку слева направо слабым тоном.
fn list_row<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    row: RowPaint,
    f: Flags,
    cs: ChipState,
    data: Option<&NodeData<'_, A>>,
) {
    let (st, tc, painter) = (sc.st, sc.tc, sc.painter);
    let rect = row.rect;
    if row.p <= 0.0 {
        return;
    }
    let a = row.p * if f.dimmed { DIM } else { 1.0 };
    let hot = cs.hot && f.enabled;
    let focused = cs.focused;
    let straight = super::straight(sc.inp.view);
    let row_r = if straight { 0.0 } else { LIST_ROW_R };
    let shape = Shape::Pill { rect, r: row_r };
    let fill = if hot {
        Some(st.node_bg_hover)
    } else if focused || f.selected {
        Some(st.node_bg)
    } else {
        None
    };
    if let Some(c) = fill {
        painter.rect_filled(rect, row_r, mul(c, st.fill_opacity * a));
    }
    if let Some(h) = cs.hold
        && h > 0.0
    {
        // Удержание — заполнение строки слева направо слабым тоном.
        let w = rect.width() * h.clamp(0.0, 1.0);
        let clip = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
        painter
            .with_clip_rect(clip.intersect(painter.clip_rect()))
            .rect_filled(rect, row_r, mul(st.fg, HOLD_TONE * a));
    }
    if focused {
        focus_outline(painter, shape, mul(st.focus_ring, a));
    }
    let fg = if !f.enabled {
        st.fg_disabled
    } else if hot || focused || (f.matched && !f.dimmed) {
        st.fg_hover
    } else {
        st.fg
    };
    let dim = if f.enabled { st.fg_dim } else { st.fg_disabled };
    let kind = data.map(|d| d.kind());
    let ring = cs.live.ring.filter(|v| v.is_finite());
    let cy = rect.center().y;
    let col_c = egui::pos2(rect.left() + ROW_PAD_X + ICON_COL * 0.5, cy);
    let label_x = rect.left() + ROW_PAD_X + if row.col { ICON_COL + ROW_GAP_X } else { 0.0 };
    let mut right = rect.right() - ROW_PAD_X;
    let inf = f32::INFINITY;
    let right_c = Align2::RIGHT_CENTER;
    match kind {
        Some(&NodeKind::Toggle { on }) => {
            let r = if straight { 0.0 } else { CHECK_R };
            check_box(painter, col_c, (on, r), st, a, f.enabled);
        }
        Some(&NodeKind::Stepper { value, step, .. }) => {
            // «−» в колонке значка (левая половина строки), «+» у правого
            // края; половина под указателем светлее.
            let left = row.ptr.filter(|_| hot).map(|q| q.x < rect.center().x);
            let sign = |is_left: bool| {
                let c = if left == Some(is_left) {
                    st.fg_hover
                } else {
                    dim
                };
                mul(c, a)
            };
            let s = ROW_FONT;
            // Знаки — отрезками (B3), строка списка — в масштабе 1.
            sign_mark(painter, col_c, 1.0, false, sign(true));
            let plus = egui::pos2(right - ICON_COL * 0.5, cy);
            sign_mark(painter, plus, 1.0, true, sign(false));
            right -= ICON_COL + ROW_GAP_X * 0.5;
            let at = egui::pos2(right, cy);
            let max_w = rect.width() * 0.4;
            let r = value_text_at(
                tc,
                painter,
                at,
                right_c,
                (value, step),
                s,
                mul(fg, a),
                max_w,
            );
            if r.is_positive() {
                right = r.left() - ROW_GAP_X;
            }
        }
        _ => {
            if let Some(g) = data.and_then(|d| d.glyph()) {
                let isz = st.icon_size.min(ICON_COL);
                icon(tc, painter, col_c, Some(g), "", isz, mul(fg, a));
            }
        }
    }
    if let Some(b) = data.and_then(|d| d.badge()) {
        let bump = live::bump_scale(cs.live.bump, super::BUMP_AMP);
        let r = if straight {
            // Бейдж веера и колеса — прямоугольник (точка — квадрат).
            let size = super::fan::badge_size(tc, painter, b, 1.0);
            let slot = Align2::RIGHT_CENTER.anchor_size(egui::pos2(right, cy), size);
            let shown = Rect::from_center_size(slot.center(), size * bump);
            super::fan::rect_badge(tc, painter, st, shown, b, 1.0, a);
            slot
        } else {
            badge_inline(tc, painter, egui::pos2(right, cy), b, st, bump, a)
        };
        right = r.left() - ROW_GAP_X;
    }
    if let Some(v) = ring {
        // Доля (индикатор или прогресс) — «NN %» в месте под самое широкое
        // значение и шкала перед ним.
        let col = mul(dim, a);
        let font = egui::FontId::proportional(ROW_FONT);
        let slot = tc
            .borrow_mut()
            .galley(painter, PCT_WIDEST, &font, inf)
            .size()
            .x;
        let at = egui::pos2(right, cy);
        let pct = v.clamp(0.0, 1.0) * 100.0;
        let args = format_args!("{pct:.0} %");
        text_fmt(tc, painter, at, right_c, args, ROW_FONT, col, inf);
        right -= slot + ROW_GAP_X * 0.75;
        let x0 = right - METER_W;
        if x0 > label_x + ROW_GAP_X {
            let track = Rect::from_min_max(
                egui::pos2(x0, cy - METER_H * 0.5),
                egui::pos2(right, cy + METER_H * 0.5),
            );
            let r = if straight { 0.0 } else { METER_H * 0.5 };
            painter.rect_filled(track, r, mul(st.line, a));
            let mut done = track;
            done.max.x = x0 + METER_W * v.clamp(0.0, 1.0);
            if done.width() > 0.5 {
                painter.rect_filled(done, r, mul(st.accent, a));
            }
            right = x0 - ROW_GAP_X;
        }
    } else if let Some(&NodeKind::Gauge { .. }) = kind {
        let col = mul(dim, a);
        let at = egui::pos2(right, cy);
        let s = TEXT_NO_VALUE;
        let r = text(tc, painter, at, right_c, s, ROW_FONT, None, col, inf);
        if r.is_positive() {
            right = r.left() - ROW_GAP_X;
        }
    }
    let label = cs.label.or(data.map(|d| d.label())).unwrap_or("");
    let at = egui::pos2(label_x, cy);
    let max_w = (right - label_x).max(0.0);
    let left_c = Align2::LEFT_CENTER;
    text(
        tc,
        painter,
        at,
        left_c,
        label,
        ROW_FONT,
        None,
        mul(fg, a),
        max_w,
    );
}

/// Отметка переключателя в колонке значка: включён — квадратик цветом
/// акцента с галочкой, выключен — пустой квадратик тоном `fg_dim`;
/// скругление `rad` (у веера и колеса — 0).
fn check_box(
    painter: &Painter,
    c: Pos2,
    (on, rad): (bool, f32),
    st: &RadialStyle,
    a: f32,
    enabled: bool,
) {
    let r = Rect::from_center_size(c, Vec2::splat(CHECK));
    let a = if enabled { a } else { a * 0.5 };
    if on {
        painter.rect_filled(r, rad, mul(st.accent, a));
        let s = Stroke::new(1.5, mul(super::ink(st.accent), a));
        let (p0, p1, p2) = (
            c + egui::vec2(-3.2, 0.1),
            c + egui::vec2(-0.9, 2.5),
            c + egui::vec2(3.3, -2.4),
        );
        painter.line_segment([p0, p1], s);
        painter.line_segment([p1, p2], s);
    } else {
        let s = Stroke::new(1.0, mul(st.fg_dim, a));
        painter.rect_stroke(r, rad, s, StrokeKind::Inside);
    }
}

/// Состояние чипа в кадре.
#[derive(Clone, Copy, Debug)]
struct ChipState {
    hot: bool,
    focused: bool,
    /// Доля идущего удержания.
    hold: Option<f32>,
    /// Живые значения ребёнка (прогресс/индикатор, «подпрыгивание» бейджа).
    live: Live,
    /// Своя подпись вместо данных ребёнка (чип «ещё…» детей, R-C4).
    label: Option<&'static str>,
    /// Ряд детей веера: сдвиг столбца «значок над подписью» вдоль оси
    /// (`None` — только значки) и хаб (начало осей).
    stack: Option<f32>,
    hub: Pos2,
}

/// Значение кольца данных: индикатор — его доля, иначе прогресс.
pub(super) fn ring_of<A>(d: &NodeData<'_, A>) -> Option<f32> {
    match *d.kind() {
        NodeKind::Gauge { value } => value,
        _ => d.progress(),
    }
}

/// Полоса доли `t` по нижнему краю внутри пилюли `rect` (скругление `rad`).
fn bottom_bar(painter: &Painter, rect: Rect, rad: f32, t: f32, w: f32, color: Color32) {
    let y = rect.bottom() - 0.5 - w * 0.5 - 1.0;
    let (x0, x1) = (rect.left() + rad, rect.right() - rad);
    if x1 > x0 && t > 0.0 && y.is_finite() {
        let xe = x0 + (x1 - x0) * t.clamp(0.0, 1.0);
        painter.line_segment(
            [egui::pos2(x0, y), egui::pos2(xe, y)],
            Stroke::new(w, color),
        );
    }
}

/// Чип в позе `pose` (`present::chip_pose`: вылет из родителя с перелётом,
/// прижим к квадрату).
///
/// Содержимое по данным ребёнка (то же, что у узла, в форме пилюли): значок
/// (`glyph`) слева, отметка переключателя слева, у шага — значение с «−» и
/// «+» у краёв, у индикатора — значение «NN %» вместо подписи и полоса доли
/// по нижнему краю, у прогресса — такая же полоса (удержание её
/// перекрывает), бейдж — в правом верхнем углу пилюли.
fn chip<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    pose: Pose,
    f: Flags,
    cs: ChipState,
    data: Option<&NodeData<'_, A>>,
) {
    let (st, k, tc) = (sc.st, sc.k, sc.tc);
    let (hot, focused) = (cs.hot, cs.focused);
    // Дети веера: плашки (скошенный прямоугольник, 8 вершин) — художник
    // скошенных чипов сот; ряд (четырёхугольник) — свой.
    if let Shape::Poly(p) = pose.shape {
        if p.points().len() == 8 {
            let r = p.bounds();
            chamfer_chip(sc, pose, (r, Vec2::splat(plate_cut(&p))), true, f, cs, data);
        } else {
            kid_quad(sc, pose, &p, f, cs, data);
        }
        return;
    }
    if let Shape::Chamfer { rect, cut } = pose.shape {
        chamfer_chip(sc, pose, (rect, cut), false, f, cs, data);
        return;
    }
    let Shape::Pill { rect, r: rad } = pose.shape else {
        return;
    };
    if !pose.shown() {
        return;
    }
    let scale = pose.scale;
    let bg_a = pose.chip_alpha() * sc.fade;
    let a = bg_a * if f.dimmed { DIM } else { 1.0 };
    let bg = if hot { st.node_bg } else { st.node_bg_hover };
    // Фон приглушённого чипа сплошной (как у узла): приглушается содержимое.
    let bg = mul(
        bg,
        st.fill_opacity * bg_a * if f.enabled { 1.0 } else { NODE_DISABLED_BG },
    );
    let matched = f.matched && !f.dimmed;
    let ink = compose(
        st,
        Marks {
            selected: f.selected,
            matched,
            focused,
            hovered: hot,
            enabled: f.enabled,
            checked: f.checked == Some(true),
            progress: cs.live.ring,
        },
    );
    if matched {
        let halo = Stroke::new(3.0 * k, mul(st.accent, 0.16 * a));
        sc.painter.rect_stroke(
            rect.expand(2.5 * k),
            rad + 2.5 * k,
            halo,
            StrokeKind::Middle,
        );
    }
    fill_shape(
        sc.painter,
        Shape::Pill { rect, r: rad },
        bg,
        mul(ink.border, a),
    );
    if let Some(fc) = ink.focus {
        focus_outline(sc.painter, Shape::Pill { rect, r: rad }, mul(fc, a));
    }
    let fg = ink.icon;
    let size_pt = ((11.5 * k).max(8.0) * scale * 2.0).round() * 0.5;
    let u = k * scale;
    let kind = data.map(|d| d.kind());
    let mut max_w = rect.width() - 16.0 * k;
    let mut label_c = rect.center();
    let left = egui::pos2(rect.left() + rect.height() * 0.5, rect.center().y);
    if let Some(&NodeKind::Toggle { on }) = kind {
        // Отметка слева внутри пилюли; подпись — правее неё.
        toggle_mark(sc.painter, left, (3.0 * u).max(1.5), on, st, a);
        max_w -= rect.height() * 0.5;
        label_c.x += rect.height() * 0.25;
    } else if let Some(d) = data
        && let Some(g) = d.glyph()
        && !matches!(kind, Some(NodeKind::Stepper { .. }))
    {
        // Значок слева внутри пилюли (не больше её высоты); подпись правее.
        let isz = (st.icon_size * scale).min(rect.height() * 0.7);
        icon(tc, sc.painter, left, Some(g), "", isz, mul(fg, a));
        max_w -= rect.height() * 0.5;
        label_c.x += rect.height() * 0.25;
    }
    let center = Align2::CENTER_CENTER;
    if let Some(&NodeKind::Stepper { value, step, .. }) = kind {
        // Шаг-чип: значение, «−» и «+» у краёв (половины пилюли).
        let inset = rect.height() * 0.5;
        value_text(
            tc,
            sc.painter,
            rect.center(),
            (value, step),
            size_pt,
            mul(fg, a),
            rect.width() - 4.0 * inset,
        );
        // Знаки — отрезками (B3).
        let dim = mul(st.fg_dim, a);
        for (x, plus) in [(rect.left() + inset, false), (rect.right() - inset, true)] {
            sign_mark(sc.painter, egui::pos2(x, rect.center().y), u, plus, dim);
        }
    } else if let Some(&NodeKind::Gauge { .. }) = kind {
        // Индикатор-чип: значение вместо подписи (подпись — в строке
        // состояния при наведении).
        let col = mul(fg, a);
        match cs.live.ring {
            Some(v) => {
                let pct = v.clamp(0.0, 1.0) * 100.0;
                let args = format_args!("{pct:.0} %");
                text_fmt(tc, sc.painter, label_c, center, args, size_pt, col, max_w);
            }
            None => {
                let s = TEXT_NO_VALUE;
                text(
                    tc, sc.painter, label_c, center, s, size_pt, None, col, max_w,
                );
            }
        }
    } else {
        let label = cs.label.or(data.map(|d| d.label())).unwrap_or("");
        let col = mul(fg, a);
        text(
            tc, sc.painter, label_c, center, label, size_pt, None, col, max_w,
        );
    }
    let w = 2.0 * u.max(0.5);
    if let Some(t) = cs.hold {
        // Удержание — полоса по нижнему краю внутри пилюли.
        bottom_bar(sc.painter, rect, rad, t, w, mul(st.fg_hover, a));
    } else if let Some(v) = cs.live.ring {
        // Прогресс или доля индикатора — та же полоса цветом акцента.
        bottom_bar(sc.painter, rect, rad, v, w, mul(ink.progress, a));
    }
    if let Some(b) = data.and_then(|d| d.badge()) {
        // Бейдж — на правом торце пилюли (угол «правый верх», как у узла).
        let ub = u * live::bump_scale(cs.live.bump, super::BUMP_AMP);
        let end = egui::pos2(rect.right() - rad, rect.center().y);
        badge_of(sc, end, rad, b, ub, a);
    }
}

// ---------------------------------------------------------------------------
// Скошенные чипы сот (волна 5)
// ---------------------------------------------------------------------------

/// Подпись (значение) — от контура по горизонтали на высоте своих чернил,
/// pt при 480: как поля подписи прежней пилюли (контур 1 pt, полоса
/// прогресса до 3,75 pt внутри и ещё не меньше 1,5 pt воздуха).
const CH_PAD: f32 = 6.0;
/// Значок, отметка и знаки шага — от контура на высоте своих чернил, pt.
const CH_LEAD_PAD: f32 = 5.0;
/// Зазор между значком и подписью, pt.
const CH_GAP: f32 = 5.0;
/// Бейдж: от верхней стороны (и среза у неё), pt, и зазор до подписи, pt.
const CH_BADGE_PAD: f32 = 1.0;
const CH_BADGE_GAP: f32 = 3.0;
/// Полувысота чернил подписи — доля кегля (строчные с выносными).
const CH_TEXT_E: f32 = 0.5;
/// Полувысота чернил значка — доля его кегля (глифы Material — 0,75 кегля).
const CH_ICON_E: f32 = 0.375;
/// Кегль подписи чипа при масштабе `u` (полупункты; как у прежней пилюли).
fn chip_font(u: f32) -> f32 {
    super::text::font_size((11.5 * u).max(8.0))
}

/// Насколько контур скошенной пилюли высоты `h` со срезом `cut` отступает
/// внутрь от вертикальной стороны на высоте `e` от средней линии, pt: 0 на
/// прямом участке стороны, `cut.x` у верхней и нижней сторон.
fn chamfer_side(h: f32, cut: Vec2, e: f32) -> f32 {
    if cut.y <= 0.0 || !e.is_finite() {
        return 0.0;
    }
    cut.x * ((e - (h * 0.5 - cut.y)) / cut.y).clamp(0.0, 1.0)
}

/// Что слева от подписи.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lead {
    None,
    /// Отметка переключателя радиуса `r`.
    Mark(f32),
    /// Значок кегля `size`.
    Icon(f32),
}

impl Lead {
    /// Ширина и полувысота чернил.
    fn extent(self) -> (f32, f32) {
        match self {
            Self::None => (0.0, 0.0),
            Self::Mark(r) => (2.0 * r, r),
            Self::Icon(s) => (s, s * CH_ICON_E),
        }
    }
}

/// Части содержимого скошенного чипа при масштабе `u`: слева (значок,
/// отметка), ширина подписи (у индикатора — самого широкого значения), бейдж
/// (полуразмеры с кольцом-вырезом, [`super::text::badge_half`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Parts {
    lead: Lead,
    text_w: f32,
    badge: Option<Vec2>,
    /// Шаг: ширина постоянная (`chip_w`), «−» и «+» у краёв.
    stepper: bool,
}

/// Места содержимого в прямоугольнике `rect` со срезом `cut` (зажатым):
/// центр слева, центр и наибольшая ширина подписи, центр бейджа. Лишняя
/// ширина делится поровну — значок с подписью стоят группой по центру
/// между левым краем и бейджем (правым краем); нехватка — подпись короче
/// (многоточие). Всё — внутри срезов: не ближе [`CH_PAD`] / [`CH_LEAD_PAD`]
/// к контуру на высоте чернил.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    lead: Pos2,
    text: Pos2,
    text_max: f32,
    badge: Option<Pos2>,
}

/// Левая и правая части скошенного чипа вокруг подписи (pt): поля, значок и
/// зазор слева; поля или бейдж с зазором справа.
fn chamfer_margins(h: f32, cut: Vec2, u: f32, parts: &Parts, size_pt: f32) -> (f32, f32) {
    let e_t = CH_TEXT_E * size_pt;
    let left = match parts.lead {
        Lead::None => chamfer_side(h, cut, e_t) + CH_PAD * u,
        lead => {
            let (w, e) = lead.extent();
            chamfer_side(h, cut, e) + CH_LEAD_PAD * u + w + CH_GAP * u
        }
    };
    let right = match parts.badge {
        None => chamfer_side(h, cut, e_t) + CH_PAD * u,
        Some(half) => {
            let e_b = h * 0.5 - CH_BADGE_PAD * u;
            chamfer_side(h, cut, e_b) + CH_BADGE_PAD * u + 2.0 * half.x + CH_BADGE_GAP * u
        }
    };
    (left, right)
}

fn chamfer_place(rect: Rect, cut: Vec2, u: f32, parts: &Parts, size_pt: f32) -> Placed {
    let h = rect.height();
    let cut = geom::chamfer_fit(rect, cut);
    let (ml, mr) = chamfer_margins(h, cut, u, parts, size_pt);
    let slack = rect.width() - (ml + parts.text_w + mr);
    let shift = slack.max(0.0) * 0.5;
    let cy = rect.center().y;
    let (lw, le) = parts.lead.extent();
    let lead = egui::pos2(
        rect.left() + chamfer_side(h, cut, le) + CH_LEAD_PAD * u + lw * 0.5 + shift,
        cy,
    );
    let text_w = (parts.text_w + slack.min(0.0)).max(0.0);
    // Помещается — без обрезки: та же галлея, что у измерения ширины.
    let text_max = if slack >= 0.0 { f32::INFINITY } else { text_w };
    let x0 = rect.left() + ml + shift;
    let badge = parts.badge.map(|half| {
        let e_b = h * 0.5 - CH_BADGE_PAD * u;
        egui::pos2(
            rect.right() - chamfer_side(h, cut, e_b) - CH_BADGE_PAD * u - half.x,
            rect.top() + CH_BADGE_PAD * u + half.y,
        )
    });
    Placed {
        lead,
        text: egui::pos2(x0 + text_w * 0.5, cy),
        text_max,
        badge,
    }
}

/// Части содержимого ребёнка `d` при масштабе панели `k` и позы `scale`
/// (кегль `size_pt`, высота чипа `h`).
fn chamfer_parts<A>(
    tc: &TextCell,
    painter: &Painter,
    st: &RadialStyle,
    (k, scale): (f32, f32),
    h: f32,
    d: Option<&NodeData<'_, A>>,
    size_pt: f32,
    fan: bool,
) -> Parts {
    let u = k * scale;
    let kind = d.map(|d| d.kind());
    let font = egui::FontId::proportional(size_pt);
    let inf = f32::INFINITY;
    let width = |s: &str| tc.borrow_mut().galley(painter, s, &font, inf).size().x;
    let stepper = matches!(kind, Some(NodeKind::Stepper { .. }));
    let lead = match kind {
        Some(&NodeKind::Toggle { .. }) => Lead::Mark((3.0 * u).max(1.5)),
        _ if stepper => Lead::None,
        _ => match d.and_then(|d| d.glyph()) {
            // Значок стиля уже в масштабе панели; не выше 0,7 чипа.
            Some(_) => Lead::Icon((st.icon_size * scale).min(h * 0.7)),
            None => Lead::None,
        },
    };
    let text_w = match kind {
        Some(NodeKind::Gauge { .. }) => width(PCT_WIDEST),
        _ if stepper => 0.0,
        _ => width(d.map_or("", |d| d.label())),
    };
    let badge = d.and_then(|d| d.badge()).map(|b| {
        if fan {
            // Веер: прямоугольный бейдж (макет v7) с полем 1.
            super::fan::badge_size(tc, painter, b, u) * 0.5 + Vec2::splat(u)
        } else {
            super::text::badge_half(tc, painter, b, u)
        }
    });
    Parts {
        lead,
        text_w,
        badge,
        stepper,
    }
}

/// Ширина скошенного чипа ребёнка `d` по содержимому при масштабе панели `k`
/// (волна 5): поля и срезы, значок или отметка, подпись (у индикатора — под
/// «100 %»), бейдж. Шаг — `chip_w` стиля (значение меняется на каждом шаге:
/// чип не должен ездить под указателем). Раскладка зажимает результат
/// (`arrange::chamfer_width`).
pub(super) fn chamfer_chip_width<A>(
    tc: &TextCell,
    painter: &Painter,
    st: &RadialStyle,
    k: f32,
    d: &NodeData<'_, A>,
) -> f32 {
    if matches!(d.kind(), NodeKind::Stepper { .. }) {
        return st.chip_w;
    }
    let h = st.chip_h;
    let cut = geom::chamfer_cut(h);
    let size_pt = chip_font(k);
    let parts = chamfer_parts(tc, painter, st, (k, 1.0), h, Some(d), size_pt, false);
    let (ml, mr) = chamfer_margins(h, cut, k, &parts, size_pt);
    (ml + parts.text_w + mr).ceil()
}

/// Замкнутый контур скошенной пилюли без совпавших вершин (вырожденный
/// срез) в `out`; число точек.
fn chamfer_loop(rect: Rect, cut: Vec2, out: &mut [Pos2; 8]) -> usize {
    let pts = geom::chamfer_pts(rect, cut);
    let mut n = 0;
    for p in pts {
        if n == 0 || (p - out[n - 1]).length_sq() > 1e-8 {
            out[n] = p;
            n += 1;
        }
    }
    if n > 1 && (out[n - 1] - out[0]).length_sq() <= 1e-8 {
        n -= 1;
    }
    n
}

/// Цвета тела скошенного чипа.
#[derive(Clone, Copy, Debug)]
struct BodyInk {
    bg: Color32,
    border: Color32,
    focus: Option<Color32>,
    /// Прогресс (или удержание): доля, дорожка и заполнение.
    progress: Option<(f32, Color32, Color32)>,
    /// Концы прогресса скруглены (соты); у веера и колеса — прямые.
    round_caps: bool,
}

/// Тело скошенного чипа одним мешем пула (B4: без выделений): заливка и
/// контур 1 px внутри (растушёвка — внутрь формы), контур фокуса 1 px внутри
/// поверх контура, прогресс по периметру — средняя линия на
/// `PROGRESS_INSET` внутри края, от середины верхней стороны по часовой,
/// дорожка слабым тоном `line`.
fn chamfer_body(painter: &Painter, arcs: &RefCell<ArcMeshes>, rect: Rect, cut: Vec2, ink: BodyInk) {
    if !(rect.is_finite() && rect.width() > 1.0 && rect.height() > 1.0) {
        return;
    }
    let feather = 1.0 / painter.pixels_per_point().max(0.1);
    let mut am = arcs.borrow_mut();
    let ArcMeshes {
        path, meshes, next, ..
    } = &mut *am;
    let i = *next;
    *next += 1;
    let Some(mesh) = super::hex::pool_mesh(meshes, i) else {
        return;
    };
    let mut buf = [Pos2::ZERO; 8];
    let (r0, c0) = geom::chamfer_inset(rect, cut, 0.5 * feather);
    let n = chamfer_loop(r0, c0, &mut buf);
    if n >= 3 {
        let stroke = |c: Color32| PathStroke {
            width: 1.0,
            color: ColorMode::Solid(c),
            kind: StrokeKind::Inside,
        };
        path.clear();
        path.add_line_loop(&buf[..n]);
        path.fill_and_stroke(feather, ink.bg, &stroke(ink.border), mesh);
        if let Some(fc) = ink.focus {
            path.clear();
            path.add_line_loop(&buf[..n]);
            path.stroke_closed(feather, &stroke(fc), mesh);
        }
    }
    if let Some((v, track, fill)) = ink.progress {
        let colors = (track, fill);
        chamfer_progress(path, mesh, feather, (rect, cut), v, colors, ink.round_caps);
    }
    super::hex::flush_mesh(painter, meshes, i);
}

/// Прогресс `v` по периметру скошенной пилюли (общий контур выпуклого
/// многоугольника `geom::arc_points`): дорожка — замкнутый контур, заполнение
/// — от середины верхней стороны по часовой, концы скруглены (у непрозрачного
/// цвета и `round`; у веера и колеса — прямые, без кругов); 100 % —
/// замкнутый контур без шва.
fn chamfer_progress(
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    (rect, cut): (Rect, Vec2),
    v: f32,
    (track, fill): (Color32, Color32),
    round: bool,
) {
    use super::hex::{PROGRESS_INSET, PROGRESS_W};
    let (rp, cp) = geom::chamfer_inset(rect, cut, PROGRESS_INSET);
    if !(rp.width() > PROGRESS_W && rp.height() > PROGRESS_W) {
        return;
    }
    let stroke = |col: Color32| PathStroke {
        width: PROGRESS_W,
        color: ColorMode::Solid(col),
        kind: StrokeKind::Middle,
    };
    let mut ring = [Pos2::ZERO; 8];
    let n = chamfer_loop(rp, cp, &mut ring);
    if n < 3 {
        return;
    }
    let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    let full = v >= 1.0 - 1e-4;
    if track.a() > 0 && !(full && fill.a() == 255) {
        path.clear();
        path.add_line_loop(&ring[..n]);
        path.stroke_closed(feather, &stroke(track), mesh);
    }
    if fill.a() == 0 || v <= 0.0 {
        return;
    }
    if full {
        path.clear();
        path.add_line_loop(&ring[..n]);
        path.stroke_closed(feather, &stroke(fill), mesh);
        return;
    }
    let pts = geom::chamfer_pts(rp, cp);
    // Старт — середина верхней стороны (`pts[0] → pts[1]`).
    let s0 = (pts[1].x - pts[0].x) * 0.5;
    let mut buf = [Pos2::ZERO; 12];
    let k = geom::arc_points(&pts, s0, v * geom::perimeter(&pts), &mut buf);
    if k < 2 {
        return;
    }
    path.clear();
    path.add_open_points(&buf[..k]);
    path.stroke_open(feather, &stroke(fill), mesh);
    if round && fill.a() == 255 {
        for p in [buf[0], buf[k - 1]] {
            path.clear();
            path.add_circle(p, 0.5 * PROGRESS_W);
            path.fill(feather, fill, mesh);
        }
    }
}

/// Скошенный чип сот (волна 5) в позе `pose`: тело ([`chamfer_body`]),
/// значок или отметка слева, подпись (у индикатора — «NN %», у шага —
/// значение между «−» и «+» у краёв), бейдж у верхнего правого угла внутри
/// формы; прогресс и доля индикатора — по периметру, удержание заменяет их
/// своим тоном (`fg_hover`). Состояния — только цветом внутри формы
/// (композиция B1 `compose`): ничего за контуром, свечения совпадения нет.
///
/// `cell_tone` — плашка веера: в покое тон ячеек (`node_bg`), под указателем
/// `node_bg_hover`, как ячейки и ряд детей (макет v7: плашки и ячейки — один
/// тон `panel2`). Чипы сот — наоборот (светлее клеток поля, чтобы читаться на
/// нём).
fn chamfer_chip<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    pose: Pose,
    (rect, cut): (Rect, Vec2),
    cell_tone: bool,
    f: Flags,
    cs: ChipState,
    data: Option<&NodeData<'_, A>>,
) {
    let (st, tc) = (sc.st, sc.tc);
    if !pose.shown() {
        return;
    }
    let u = sc.k * pose.scale;
    let bg_a = pose.chip_alpha() * sc.fade;
    let a = bg_a * if f.dimmed { DIM } else { 1.0 };
    let bg = if cs.hot != cell_tone {
        st.node_bg
    } else {
        st.node_bg_hover
    };
    let (bg, off) = super::disabled_bg(st, bg, f.enabled, sc.inp.view);
    let bg = mul(bg, st.fill_opacity * bg_a * off);
    let ink = compose(
        st,
        Marks {
            selected: f.selected,
            matched: f.matched && !f.dimmed,
            focused: cs.focused,
            hovered: cs.hot,
            enabled: f.enabled,
            checked: f.checked == Some(true),
            progress: cs.live.ring,
        },
    );
    let track = mul(st.line, super::hex::PROGRESS_TRACK * a);
    let progress = match (cs.hold, cs.live.ring) {
        (Some(h), _) => Some((h, track, mul(st.fg_hover, a))),
        (None, Some(v)) => Some((v, track, mul(ink.progress, a))),
        (None, None) => None,
    };
    chamfer_body(
        sc.painter,
        sc.arcs,
        rect,
        cut,
        BodyInk {
            bg,
            border: mul(ink.border, a),
            focus: ink.focus.map(|c| mul(c, bg_a)),
            progress,
            round_caps: !super::straight(sc.inp.view),
        },
    );
    let size_pt = (chip_font(sc.k) * pose.scale * 2.0).round() * 0.5;
    let ks = (sc.k, pose.scale);
    let fan = matches!(
        sc.inp.view,
        crate::view::ViewKind::Fan(_) | crate::view::ViewKind::Wheel
    );
    let parts = chamfer_parts(tc, sc.painter, st, ks, rect.height(), data, size_pt, fan);
    let pl = chamfer_place(rect, cut, u, &parts, size_pt);
    let fg = mul(ink.icon, a);
    let kind = data.map(|d| d.kind());
    let center = Align2::CENTER_CENTER;
    match parts.lead {
        Lead::Mark(r) => {
            let on = matches!(kind, Some(&NodeKind::Toggle { on: true }));
            if fan {
                super::toggle_mark_sq(sc.painter, pl.lead, r, on, st, a);
            } else {
                toggle_mark(sc.painter, pl.lead, r, on, st, a);
            }
        }
        Lead::Icon(isz) => {
            let g = data.and_then(|d| d.glyph());
            icon(tc, sc.painter, pl.lead, g, "", isz, fg);
        }
        Lead::None => {}
    }
    if let Some(&NodeKind::Stepper { value, step, .. }) = kind {
        // Шаг: «−» и «+» у краёв места (половины формы), значение между ними.
        let half = super::text::sign_half(u);
        let h = rect.height();
        let cutf = geom::chamfer_fit(rect, cut);
        let side = chamfer_side(h, cutf, half) + CH_LEAD_PAD * u + half;
        let minus = egui::pos2(rect.left() + side, rect.center().y);
        let plus_x = match pl.badge.zip(parts.badge) {
            Some((b, hb)) => b.x - hb.x - CH_BADGE_GAP * u - half,
            None => rect.right() - side,
        };
        let plus = egui::pos2(plus_x, rect.center().y);
        let dim = mul(st.fg_dim, a);
        sign_mark(sc.painter, minus, u, false, dim);
        sign_mark(sc.painter, plus, u, true, dim);
        let gap = 2.0 * CH_GAP * u;
        let mid = egui::pos2((minus.x + plus.x) * 0.5, rect.center().y);
        let max_w = (plus.x - minus.x - 2.0 * half - gap).max(0.0);
        value_text(tc, sc.painter, mid, (value, step), size_pt, fg, max_w);
    } else if let Some(&NodeKind::Gauge { .. }) = kind {
        match cs.live.ring {
            Some(v) => {
                let pct = v.clamp(0.0, 1.0) * 100.0;
                let args = format_args!("{pct:.0} %");
                text_fmt(
                    tc,
                    sc.painter,
                    pl.text,
                    center,
                    args,
                    size_pt,
                    fg,
                    pl.text_max,
                );
            }
            None => {
                let s = TEXT_NO_VALUE;
                text(
                    tc,
                    sc.painter,
                    pl.text,
                    center,
                    s,
                    size_pt,
                    None,
                    fg,
                    pl.text_max,
                );
            }
        }
    } else {
        let label = cs.label.or(data.map(|d| d.label())).unwrap_or("");
        text(
            tc,
            sc.painter,
            pl.text,
            center,
            label,
            size_pt,
            None,
            fg,
            pl.text_max,
        );
    }
    if let (Some(b), Some(at)) = (data.and_then(|d| d.badge()), pl.badge) {
        // Бейдж — внутри формы у верхнего правого угла (с учётом среза),
        // кольцо-вырез — цветом заливки чипа (на контур бейдж не садится).
        let ub = u * live::bump_scale(cs.live.bump, super::BUMP_AMP);
        if fan {
            let size = super::fan::badge_size(tc, sc.painter, b, u);
            let r = Rect::from_center_size(at, size);
            super::fan::rect_badge(tc, sc.painter, st, r, b, u, a);
        } else {
            super::text::badge_ringed(tc, sc.painter, at, b, st, ub, a, bg.to_opaque());
        }
    }
}

// ---------------------------------------------------------------------------
// Дети веера (ряд и плашки)
// ---------------------------------------------------------------------------

/// Срез плашки веера (скошенный прямоугольник из 8 вершин): половина
/// разницы ширины формы и её верхней стороны.
fn plate_cut(p: &geom::Poly) -> f32 {
    let r = p.bounds();
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for q in p.points().iter().filter(|q| (q.y - r.top()).abs() < 1e-3) {
        lo = lo.min(q.x);
        hi = hi.max(q.x);
    }
    let c = 0.5 * (r.width() - (hi - lo));
    if c.is_finite() { c.max(0.0) } else { 0.0 }
}

/// Ряд детей веера: хаб (начало осей) и общий для ряда сдвиг столбца
/// «значок над подписью» (подписи помещаются у всех детей ряда; `None` —
/// только значки, R-F7). Не ряд — `None`.
fn fan_row<A>(sc: &Scene<'_, '_, '_, '_, A>, engine: &Engine) -> (Pos2, Option<f32>) {
    let hub = match engine.decor().hub {
        Shape::Poly(p) => p.centroid(),
        s => s.bounds().center(),
    };
    if engine.child_deco().mode != crate::arrange::ChildMode::Row {
        return (hub, None);
    }
    let nodes = sc.radial.nodes_slice();
    let (k, ich) = (sc.k, sc.st.icon_size);
    let size = super::FAN_KID_FONT * k;
    let mut forms: smallvec::SmallVec<[(geom::Poly, Pos2, Vec2, f32); 8]> =
        smallvec::SmallVec::new();
    // Бейдж ребёнка (размер) и его форма — для проверки «бейдж помещается
    // рядом со столбцом» при каждом сдвиге.
    let mut badges: smallvec::SmallVec<[(geom::Poly, Option<Vec2>); 8]> = smallvec::SmallVec::new();
    for (shape, ch) in engine.chip_shapes().iter().zip(&sc.frame.chips) {
        let Shape::Poly(p) = *shape else {
            return (hub, None);
        };
        let Some(inner) = geom::poly_inset(&p, 2.0) else {
            return (hub, None);
        };
        let data = nodes
            .get(ch.node_index)
            .and_then(|nd| nd.children().get(ch.child_index))
            .map(|c| c.data());
        let label = more_label(ch.kind).unwrap_or_else(|| data.map_or("", |d| d.label()));
        let badge = more_label(ch.kind)
            .is_none()
            .then(|| data.and_then(|d| d.badge()))
            .flatten()
            .map(|b| super::fan::badge_size(sc.tc, sc.painter, b, k));
        let c = p.centroid();
        let w = super::fan::text_w(sc.tc, sc.painter, label, size);
        forms.push((inner, c, (c - hub).normalized(), w));
        badges.push((p, badge));
    }
    // Подпись под значком — у всего ряда или ни у кого (макет `rowStack`), и
    // только если у каждого ребёнка с бейджем он помещается в форме не на
    // строке подписи (иначе бейдж налезал на подпись или пропадал — приёмка
    // Task 9): лучше значки без подписей (имя — в карточке), чем потерянный
    // бейдж.
    let shift = super::fan::stack_shift_by(&forms, ich, k, |i, d| {
        let (Some((p, Some(bs))), Some((_, c, dir, lw))) = (badges.get(i), forms.get(i)) else {
            return true;
        };
        let (ic, lc) = super::fan::stack_points(*c + *dir * d, k);
        kid_badge_box(p, hub, ic, ich, Some((lc, *lw)), *bs, k).is_some_and(|(_, line)| !line)
    });
    (hub, shift)
}

/// Зазор бейджа ребёнка ряда до столбца «значок + подпись» по горизонтали,
/// pt (сверх поля бейджа 1,5): бейдж не читается продолжением подписи.
const KID_BADGE_GAP: f32 = 3.0;

/// Место бейджа размера `size` в ребёнке ряда `p` (хаб `hub`, значок `ic`
/// кеглем `ich`, подпись — центр и ширина): у одной из двух внешних вершин
/// (дальних от хаба, как `orig[2]`/`orig[1]` макета), не задевая столбца;
/// из найденных — не на строке подписи, ближе к вершине. Второе значение —
/// «бейдж на строке подписи» (запасной вариант).
fn kid_badge_box(
    p: &geom::Poly,
    hub: Pos2,
    ic: Pos2,
    ich: f32,
    label: Option<(Pos2, f32)>,
    size: Vec2,
    k: f32,
) -> Option<(Rect, bool)> {
    let pts = p.points();
    let mut order: smallvec::SmallVec<[usize; 8]> = (0..pts.len()).collect();
    order.sort_by(|&a, &b| {
        (pts[b] - hub)
            .length_sq()
            .total_cmp(&(pts[a] - hub).length_sq())
    });
    let icon = Rect::from_center_size(ic, Vec2::splat(ich));
    let (avoid, band) = match label {
        Some((lc, lw)) => {
            let band = super::fan::stack_label_band(lc, k);
            let hw = 0.5 * lw.max(ich) + KID_BADGE_GAP * k;
            let col = Rect::from_min_max(
                Pos2::new(lc.x - hw, icon.top()),
                Pos2::new(lc.x + hw, band.1),
            );
            (col, Some(band))
        }
        None => (icon, None),
    };
    let mut fallback = None;
    for &v in order.iter().take(2) {
        let Some(r) = crate::arrange::badge_box(p, v, size, avoid) else {
            continue;
        };
        let line = band.is_some_and(|(y0, y1)| r.bottom() > y0 && r.top() < y1);
        if !line {
            return Some((r, false));
        }
        fallback.get_or_insert((r, true));
    }
    fallback
}

/// Половина стороны отметки переключателя ребёнка-четырёхугольника, pt при
/// `k = 1`.
const KID_MARK_R: f32 = 2.5;

/// Центр отметки переключателя ребёнка-четырёхугольника `p` со значком в
/// `ic` (высота `ich`) и подписью с центром `lc` (`None` — без подписи):
/// слева от строки ([`super::mark_at`]; у плитки колеса место под неё
/// оставил `fit_label`), а если в ряду веера там тесно — справа от значка;
/// без подписи — под значком. Ни подпись, ни значок отметка не задевает.
fn kid_mark_at<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    p: &geom::Poly,
    (ic, ich): (Pos2, f32),
    lc: Option<Pos2>,
    (own, label, max_w): (Option<&str>, &str, f32),
    r: f32,
) -> Pos2 {
    let k = sc.k;
    let Some(lc) = lc else {
        return super::mark_at(ic, ich, None, r, k);
    };
    let text = own.unwrap_or(label);
    let tw = super::fan::text_w(sc.tc, sc.painter, text, super::FAN_KID_FONT * k).min(max_w);
    let left = super::mark_at(ic, ich, Some((lc, tw)), r, k);
    let fits = |c: Pos2| {
        geom::poly_inset(p, 1.0).is_some_and(|inner| {
            super::fan::box_in(&inner, Rect::from_center_size(c, Vec2::splat(2.0 * r)))
        })
    };
    if fits(left) {
        return left;
    }
    let right = ic + Vec2::new(0.5 * ich + super::MARK_GAP * k + r, 0.0);
    if fits(right) { right } else { left }
}

/// Ребёнок ряда веера — четырёхугольник (макет v7): заливка `node_bg`
/// (наведение — `node_bg_hover`), контур или фокус 1 px внутри, прогресс и
/// удержание по периметру, доля индикатора — шкалой с дорожкой по внутренней
/// хорде (ребро, ближайшее к хабу); значок, подпись под ним (если
/// помещается у всего ряда), у шага — значение, у переключателя — отметка,
/// бейдж у внешнего угла. Состояния — только цветом внутри формы (B1).
fn kid_quad<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    pose: Pose,
    shape: &geom::Poly,
    f: Flags,
    mut cs: ChipState,
    data: Option<&NodeData<'_, A>>,
) {
    if !pose.shown() {
        return;
    }
    let (st, tc, k) = (sc.st, sc.tc, sc.k);
    // Плитка колеса: нарисованная — с зазором между соседями (боковые стороны
    // клетки сдвинуты внутрь); подпись — сокращение по ширине плитки или
    // только значок (R-W4). Ряд веера рисуется как есть.
    let mut label_w = f32::INFINITY;
    let drawn;
    let p = if sc.inp.view == crate::view::ViewKind::Wheel {
        let wd = crate::arrange::wheel::WheelDims::of(
            super::wheel::wheel_k(sc.inp.square.width()),
            sc.inp.wheel,
        );
        drawn = super::poly::inset_sides(shape, 0.5 * wd.tile_gap * pose.scale).unwrap_or(*shape);
        let label = cs.label.or(data.map(|d| d.label())).unwrap_or("");
        let fit = geom::poly_inset(&drawn, 2.0).and_then(|inner| {
            let ich = st.icon_size * pose.scale;
            let size = super::FAN_KID_FONT * k;
            // Переключатель: место отметки слева от строки (R-W4, приёмка демо).
            let pad = match data.map(|d| d.kind()) {
                Some(NodeKind::Toggle { .. }) => super::mark_pad(KID_MARK_R * k, k),
                _ => 0.0,
            };
            super::wheel::fit_label(sc, &inner, drawn.centroid(), label, size, ich, k, pad)
        });
        cs.stack = fit.map(|_| 0.0);
        if let Some(w) = fit {
            label_w = w + 1.0;
        }
        &drawn
    } else {
        shape
    };
    let bg_a = pose.chip_alpha() * sc.fade;
    let a = bg_a * if f.dimmed { DIM } else { 1.0 };
    let ink = compose(
        st,
        Marks {
            selected: f.selected,
            matched: f.matched && !f.dimmed,
            focused: cs.focused,
            hovered: cs.hot,
            enabled: f.enabled,
            checked: f.checked == Some(true),
            progress: cs.live.ring,
        },
    );
    let bg = if cs.hot { st.node_bg_hover } else { st.node_bg };
    let (bg, off) = super::disabled_bg(st, bg, f.enabled, sc.inp.view);
    let bg = mul(bg, st.fill_opacity * bg_a * off);
    let feather = 1.0 / sc.painter.pixels_per_point().max(0.1);
    {
        let mut am = sc.arcs.borrow_mut();
        let ArcMeshes {
            path, meshes, next, ..
        } = &mut *am;
        let i = *next;
        *next += 1;
        if let Some(mesh) = super::hex::pool_mesh(meshes, i) {
            let pts = p.points();
            super::poly::fill_convex(mesh, pts, bg, feather, u32::MAX);
            let line = ink.focus.map_or(mul(ink.border, a), |c| mul(c, bg_a));
            super::poly::outline_inside(mesh, pts, 1.0, line, feather);
            let gauge = matches!(data.map(|d| d.kind()), Some(NodeKind::Gauge { .. }));
            let prog = match (cs.hold, cs.live.ring) {
                (Some(h), _) => Some((h, mul(st.fg_hover, a))),
                // Индикатор — шкала по внутренней хорде с дорожкой (макет v7,
                // план R-W4: «индикатор — полоса по внутренней хорде»), а не
                // прогресс по периметру: иначе доля индикатора неотличима от
                // прогресса узла.
                (None, Some(v)) if gauge => {
                    let edge = super::poly::inner_edge(p, cs.hub);
                    let w = super::poly::PROGRESS_W;
                    let colors = (mul(st.line, a), mul(ink.progress, a));
                    super::poly::edge_gauge(path, mesh, p, edge, v, w, colors, feather);
                    None
                }
                (None, Some(v)) => Some((v, mul(ink.progress, a))),
                (None, None) => None,
            };
            if let Some((v, col)) = prog {
                let start = super::fan::outer_edge(p, cs.hub);
                let w = super::poly::PROGRESS_W;
                super::poly::perimeter_progress(path, mesh, p, start, v, w, col, feather);
            }
        }
        super::hex::flush_mesh(sc.painter, meshes, i);
    }
    let c = p.centroid();
    let dir = (c - cs.hub).normalized();
    let ich = st.icon_size * pose.scale;
    let (ic, lc) = match cs.stack {
        Some(d) => {
            let (ic, lc) = super::fan::stack_points(c + dir * d, k);
            (ic, Some(lc))
        }
        None => (c, None),
    };
    let fg = mul(ink.icon, a);
    let kind = data.map(|d| d.kind());
    match (kind, data) {
        (Some(&NodeKind::Stepper { value, step, .. }), _) => {
            let rr = 0.4 * p.bounds().size().min_elem();
            let dim = mul(st.fg_dim, a);
            super::text::stepper_face(tc, sc.painter, ic, rr, (value, step), k, (fg, dim), 1.0);
        }
        (_, Some(d)) => {
            if let Some(g) = super::text::icon_galley(tc, sc.painter, d.glyph(), d.label(), ich) {
                super::text::icon_ink_galley(sc.painter, ic, g, fg);
            }
            if let Some(&NodeKind::Toggle { on }) = kind {
                let r = KID_MARK_R * k;
                let at = kid_mark_at(sc, p, (ic, ich), lc, (cs.label, d.label(), label_w), r);
                super::toggle_mark_sq(sc.painter, at, r, on, st, a);
            }
        }
        (_, None) => {
            super::more_squares(sc.painter, ic, 1.4 * k, 5.0 * k, fg);
        }
    }
    if let Some(lc) = lc {
        let label = cs.label.or(data.map(|d| d.label())).unwrap_or("");
        let col = mul(if f.enabled { st.fg } else { st.fg_disabled }, a);
        let size = super::FAN_KID_FONT * k;
        text(
            tc,
            sc.painter,
            lc,
            Align2::CENTER_CENTER,
            label,
            size,
            None,
            col,
            label_w,
        );
    }
    if let Some(b) = data.and_then(|d| d.badge()) {
        let size = super::fan::badge_size(tc, sc.painter, b, k);
        let label = lc.map(|lc| {
            let label = cs.label.or(data.map(|d| d.label())).unwrap_or("");
            (
                lc,
                super::fan::text_w(tc, sc.painter, label, super::FAN_KID_FONT * k).min(label_w),
            )
        });
        if let Some((r, _)) = kid_badge_box(p, cs.hub, ic, ich, label, size, k) {
            super::fan::rect_badge(tc, sc.painter, st, r, b, k, a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Вершин меша прогресса скошенного чипа (доля 0,4, без дорожки).
    fn progress_vertices(round: bool, fill: Color32) -> usize {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 26.0));
        let cut = Vec2::splat(7.8);
        let (mut path, mut mesh) = (Path::default(), Mesh::default());
        let colors = (Color32::TRANSPARENT, fill);
        chamfer_progress(&mut path, &mut mesh, 1.0, (rect, cut), 0.4, colors, round);
        mesh.vertices.len()
    }

    /// Концы прогресса: у сот (`round`) непрозрачное заполнение получает
    /// круглые концы, у веера и колеса — нет (полоса та же, что у
    /// полупрозрачного заполнения без концов): только прямые линии.
    #[test]
    fn chamfer_progress_caps_square_for_straight_views() {
        let opaque = Color32::from_rgb(200, 10, 10);
        let translucent = opaque.gamma_multiply(0.5);
        assert!(progress_vertices(false, opaque) > 0, "полоса нарисована");
        assert_eq!(
            progress_vertices(false, opaque),
            progress_vertices(false, translucent),
            "веер и колесо: без кругов на концах"
        );
        assert!(
            progress_vertices(true, opaque) > progress_vertices(true, translucent),
            "соты: концы скруглены"
        );
    }
}
