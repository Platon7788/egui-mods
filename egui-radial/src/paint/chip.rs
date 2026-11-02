//! Чипы раскрытого узла (спека §7.5): вылет от родителя с перелётом и
//! гашение уходящих на месте (A2); содержимое — данные ребёнка в форме
//! пилюли. Список детей класса `Tiny` — пункты меню на одной подложке.

use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::arrange::{LIST_ROW_H, LIST_ROW_R, ListLayout};

use super::text::{
    TEXT_NO_VALUE, badge_inline, icon, sign_mark, text, text_fmt, value_text, value_text_at,
};
use super::{
    DIM, Marks, NODE_DISABLED_BG, Scene, Timing, badge_of, compose, fill_shape, focus_outline,
    hold_of, mul, toggle_mark,
};
use crate::engine::Engine;
use crate::engine::frame::{Flags, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::Shape;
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
    // Позы — общие с регистрацией (A1, `Engine::present`).
    for (pose, ch) in engine.presentation().chips.iter().zip(&frame.chips) {
        let data = nodes
            .get(ch.node_index)
            .and_then(|nd| nd.children().get(ch.child_index))
            .map(|c| c.data());
        let key = TargetKey::Chip(ch.id);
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
        };
        chip(sc, pose, flags, cs, data);
    }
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
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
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
    lp.rect(
        l.card,
        LIST_RADIUS,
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
        let key = TargetKey::Chip(ch.id);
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
        lp.rect_filled(thumb, SCROLL_W * 0.5, mul(st.fg_dim, alpha * a));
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
    let shape = Shape::Pill {
        rect,
        r: LIST_ROW_R,
    };
    let fill = if hot {
        Some(st.node_bg_hover)
    } else if focused || f.selected {
        Some(st.node_bg)
    } else {
        None
    };
    if let Some(c) = fill {
        painter.rect_filled(rect, LIST_ROW_R, mul(c, st.fill_opacity * a));
    }
    if let Some(h) = cs.hold
        && h > 0.0
    {
        // Удержание — заполнение строки слева направо слабым тоном.
        let w = rect.width() * h.clamp(0.0, 1.0);
        let clip = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
        painter
            .with_clip_rect(clip.intersect(painter.clip_rect()))
            .rect_filled(rect, LIST_ROW_R, mul(st.fg, HOLD_TONE * a));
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
        Some(&NodeKind::Toggle { on }) => check_box(painter, col_c, on, st, a, f.enabled),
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
        let r = badge_inline(tc, painter, egui::pos2(right, cy), b, st, bump, a);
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
            let r = METER_H * 0.5;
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
    let label = data.map_or("", |d| d.label());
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
/// акцента с галочкой, выключен — пустой квадратик тоном `fg_dim`.
fn check_box(painter: &Painter, c: Pos2, on: bool, st: &RadialStyle, a: f32, enabled: bool) {
    let r = Rect::from_center_size(c, Vec2::splat(CHECK));
    let a = if enabled { a } else { a * 0.5 };
    if on {
        painter.rect_filled(r, 3.0, mul(st.accent, a));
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
        painter.rect_stroke(r, 3.0, s, StrokeKind::Inside);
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
        let label = data.map_or("", |d| d.label());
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
