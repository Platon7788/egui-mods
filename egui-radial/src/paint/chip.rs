//! Чипы раскрытого узла (спека §7.5): вылет от родителя с перелётом и
//! обратная ступенька закрывающихся; содержимое — данные ребёнка в форме
//! пилюли.

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::text::{TEXT_MINUS, TEXT_NO_VALUE, TEXT_PLUS, icon, text, text_fmt, value_text};
use super::{
    CHIP_SCALE0, DIM, NODE_DISABLED_BG, Scene, Timing, badge_of, fill_shape, focus_outline,
    hold_of, mul, toggle_mark,
};
use crate::anim;
use crate::engine::Engine;
use crate::engine::frame::{Flags, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Shape};
use crate::model::{NodeData, NodeKind};

/// Чипы раскрытого узла (вылет от родителя) и закрывающиеся (обратная
/// ступенька на месте, со своей долей — смена раскрытого узла посреди
/// анимации не дёргает ни те, ни другие).
pub(super) fn paint_chips<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    lt: LiveTimes,
    t: Timing,
) {
    let frame = sc.frame;
    let nodes = sc.radial.nodes_slice();
    let parent_c = frame
        .open_slot
        .and_then(|i| sc.slots.get(i))
        .map_or(sc.center, |s| super::circle_of(s.shape).0);
    let m = frame.chips.len();
    for (j, (shape, ch)) in engine.chip_shapes().iter().zip(&frame.chips).enumerate() {
        let p = anim::stagger(t.chips, j, m, t.chip_per);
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
            |d| {
                lm.see(
                    ctx,
                    sc.inp.instance,
                    LiveKey::Node(d.id()),
                    ring_of(d),
                    d.badge(),
                    lt,
                )
            },
        );
        let cs = ChipState {
            hot: sc.inp.enabled && sc.inp.hovered == Some(key),
            focused: sc.inp.focus == Some(key),
            hold: hold_of(sc.inp, key),
            live,
        };
        chip(sc, *shape, parent_c, p, ch.flags, cs, data, t.chip_spring);
    }
    let closing = engine.closing_chips();
    let mc = closing.len();
    for (j, cc) in closing.iter().enumerate() {
        let p = anim::stagger(t.closing, j, mc, t.closing_per);
        let data = sc.radial.find(cc.id).map(|v| v.data);
        // Закрывающийся чип — последние данные без анимации.
        let cs = ChipState {
            hot: false,
            focused: false,
            hold: None,
            live: Live {
                ring: data.and_then(ring_of).filter(|v| v.is_finite()),
                bump: 0.0,
            },
        };
        chip(
            sc,
            cc.shape,
            cc.shape.bounds().center(),
            p,
            cc.flags,
            cs,
            data,
            t.chip_spring,
        );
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

/// Чип: пилюля, вылетающая из `from` к своей форме с перелётом (сила
/// пружины `spring`); прижата к квадрату на каждом кадре (перелёт не
/// выносит чип за край).
///
/// Содержимое по данным ребёнка (то же, что у узла, в форме пилюли): значок
/// (`glyph`) слева, отметка переключателя слева, у шага — значение с «−» и
/// «+» у краёв, у индикатора — значение «NN %» вместо подписи и полоса доли
/// по нижнему краю, у прогресса — такая же полоса (удержание её
/// перекрывает), бейдж — в правом верхнем углу пилюли.
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn chip<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    shape: Shape,
    from: Pos2,
    p: f32,
    f: Flags,
    cs: ChipState,
    data: Option<&NodeData<'_, A>>,
    spring: f32,
) {
    let (st, k, tc) = (sc.st, sc.k, sc.tc);
    let (hot, focused) = (cs.hot, cs.focused);
    let Shape::Pill { rect, r } = shape else {
        return;
    };
    if p <= 0.0 {
        return;
    }
    let q = anim::spring_overshoot_with(p, spring);
    let scale = CHIP_SCALE0 + (1.0 - CHIP_SCALE0) * q;
    let size: Vec2 = rect.size() * scale;
    let c = geom::clamp_chip(from + (rect.center() - from) * q, size, sc.inp.square, 2.0);
    let rect = Rect::from_center_size(c, size);
    let rad = (r * scale).min(size.y * 0.5);
    let bg_a = (p * 2.5).min(1.0) * sc.fade;
    let a = bg_a * if f.dimmed { DIM } else { 1.0 };
    let bg = if hot { st.node_bg } else { st.node_bg_hover };
    // Фон приглушённого чипа сплошной (как у узла): приглушается содержимое.
    let bg = mul(
        bg,
        st.fill_opacity * bg_a * if f.enabled { 1.0 } else { NODE_DISABLED_BG },
    );
    let matched = f.matched && !f.dimmed;
    let line = if f.selected || matched {
        st.accent
    } else if hot {
        st.fg_dim
    } else {
        st.line
    };
    if matched {
        let halo = Stroke::new(3.0 * k, mul(st.accent, 0.16 * a));
        sc.painter.rect_stroke(
            rect.expand(2.5 * k),
            rad + 2.5 * k,
            halo,
            StrokeKind::Middle,
        );
    }
    fill_shape(sc.painter, Shape::Pill { rect, r: rad }, bg, mul(line, a));
    if focused {
        focus_outline(
            sc.painter,
            Shape::Pill { rect, r: rad },
            mul(st.focus_ring, a),
        );
    }
    let fg = if !f.enabled {
        st.fg_disabled
    } else if f.selected || f.checked == Some(true) {
        st.accent
    } else if hot {
        st.fg_hover
    } else {
        st.fg
    };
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
        let inf = f32::INFINITY;
        for (x, sign) in [
            (rect.left() + inset, TEXT_MINUS),
            (rect.right() - inset, TEXT_PLUS),
        ] {
            let at = egui::pos2(x, rect.center().y);
            let dim = mul(st.fg_dim, a);
            text(tc, sc.painter, at, center, sign, size_pt, None, dim, inf);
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
        bottom_bar(sc.painter, rect, rad, v, w, mul(st.accent, a));
    }
    if let Some(b) = data.and_then(|d| d.badge()) {
        // Бейдж — на правом торце пилюли (угол «правый верх», как у узла).
        let ub = u * live::bump_scale(cs.live.bump, super::BUMP_AMP);
        let end = egui::pos2(rect.right() - rad, rect.center().y);
        badge_of(sc, end, rad, b, ub, a);
    }
}
