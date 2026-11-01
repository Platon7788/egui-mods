//! Рисование панели (спека §7.1, §7.2, §7.5, §7.10, §9.1): подложка, трек и
//! прорисовывающееся кольцо, комета, узлы (значок, бейдж, кольцо прогресса),
//! подписи, хаб, чипы, строка состояния.
//!
//! Правила проекта: состояния — сменой цвета внутри формы (наведение светлит
//! фон и значок, выбор — акцентный контур и значок), заливки акцентом нет;
//! совпадение с фильтром — мягкое кольцо-ореол; приглушённое — 26 %
//! непрозрачности; `fill_opacity` — только фоны (подложка, узлы, хаб, чипы),
//! не значки, текст, контуры и бейджи.
//!
//! Анимация — на `animate_*` контекста (кадры просит сам egui и только пока
//! значение не дошло до цели):
//! - раскрытие — один `animate_bool_with_time` на `!collapsed`; кольцо, узлы
//!   (`anim::stagger` + пружина `anim::spring_overshoot`) и хаб берут свою
//!   долю из него;
//! - чипы — один `animate_value_with_time` на «фазу» 0/1, которая
//!   переключается при каждой смене раскрытого узла (открытие и закрытие
//!   играют одну и ту же анимацию в разные стороны);
//! - комета — `animate_value_with_time` на накопленный угол
//!   (`anim::accumulate_angle`): кратчайшая дуга без скачка через 0/360;
//!   когда комета стоит, угол приводится `anim::normalize_accumulated` с
//!   нулевым временем (без кадра).
//!
//! `.animate(false)` и нулевой `anim_secs` передают нулевое время — итоговое
//! состояние рисуется в том же кадре.

use egui::emath::easing;
use egui::epaint::PathShape;
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::anim;
use crate::arrange::BASE_DIAMETER;
use crate::engine::Engine;
use crate::engine::frame::{Flags, ItemKind, StatusLive, StatusTitle, TargetKey, status};
use crate::geom::{self, Class, Shape};
use crate::model::{Badge, Glyph, Hub, Labels, NodeData, NodeKind, Radial, RadialId, Selection};
use crate::style::RadialStyle;

/// Доли длительностей от `anim_secs` (макет: узлы 0,55 с, кольцо 0,9 с,
/// комета 0,8 с, чипы 0,45 с; задержка чипов 45 мс при 40 мс у узлов).
const RING_K: f32 = 0.9 / 0.55;
const COMET_K: f32 = 0.8 / 0.55;
const CHIP_K: f32 = 0.45 / 0.55;
const CHIP_STAGGER_K: f32 = 45.0 / 40.0;
/// Непрозрачность приглушённого фильтром узла.
const DIM: f32 = 0.26;
/// Множитель цветов выключенной панели.
const PANEL_DISABLED: f32 = 0.5;
/// Множитель фона выключенного узла.
const NODE_DISABLED_BG: f32 = 0.6;
/// Увеличение наведённого узла.
const HOVER_SCALE: f32 = 1.1;
/// Начальный масштаб вылетающего узла / чипа.
const NODE_SCALE0: f32 = 0.2;
const CHIP_SCALE0: f32 = 0.4;
/// Трек — тонкое кольцо снаружи кольца узлов, pt при 480.
const TRACK_GAP: f32 = 18.0;
/// Подложка выступает за узлы на столько, pt при 480.
const BACKDROP_PAD: f32 = 12.0;
/// Поворот плюса хаба в раскрытом состоянии (плюс → ×), градусы.
const HUB_TURN: f32 = 135.0;
/// Отступ текста от края квадрата, pt при 480.
const EDGE: f32 = 6.0;
/// Наибольшая ширина подписи узла, pt при 480.
const LABEL_MAX_W: f32 = 140.0;

/// Тексты панели. Локализация — дело следующих этапов (Task 16 документирует).
const TEXT_MORE: &str = "Ещё";
const TEXT_BACK: &str = "К началу";
const TEXT_PICK: &str = "Выберите пункт";
const TEXT_PICK_HINT: &str = "наведите или нажмите";
const TEXT_ON: &str = "Вкл";
const TEXT_OFF: &str = "Выкл";
const TEXT_NOTHING: &str = "Ничего не найдено";
const TEXT_NO_VALUE: &str = "—";

/// Память рисования экземпляра (внутри записи экземпляра в `Memory`).
#[derive(Clone, Debug, Default)]
pub(crate) struct PaintMemory {
    /// Цель анимации чипов: 0 или 1, переключается при смене раскрытого узла.
    chip_phase: f32,
    /// Раскрытый узел, для которого переключалась фаза.
    chip_parent: Option<RadialId>,
    /// Накопленный угол кометы (цель анимации), градусы.
    comet: Option<f32>,
}

/// Вход рисования.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PaintInput<'s, 'h> {
    pub(crate) instance: Id,
    /// Стиль, уже приведённый `arrange::scaled_style` к диаметру.
    pub(crate) style: &'s RadialStyle,
    pub(crate) square: Rect,
    pub(crate) class: Class,
    pub(crate) labels: Labels,
    pub(crate) selection: Selection,
    pub(crate) enabled: bool,
    pub(crate) animate: bool,
    pub(crate) hub: &'s Hub<'h>,
    pub(crate) hovered: Option<TargetKey>,
}

/// Цвет с множителем непрозрачности (`1` — без изменений).
fn mul(c: Color32, f: f32) -> Color32 {
    if f >= 1.0 {
        c
    } else {
        c.gamma_multiply(f.max(0.0))
    }
}

/// Тёмные или светлые «чернила» для текста на цветном бейдже.
fn ink(bg: Color32) -> Color32 {
    if bg.intensity() > 0.55 {
        Color32::from_rgb(42, 28, 3)
    } else {
        Color32::WHITE
    }
}

/// Центр и радиус формы узла (у Orbit — круг).
fn circle_of(shape: Shape) -> (Pos2, f32) {
    match shape {
        Shape::Circle { c, r } => (c, r),
        other => {
            let b = other.bounds();
            (b.center(), b.width().min(b.height()) * 0.5)
        }
    }
}

/// Однострочный текст `s` с якорем `align` в `pos`, обрезанный многоточием по
/// `max_w`. Галлея раскладывается цветом-заглушкой: смена цвета (наведение,
/// анимация прозрачности) не плодит новых галлей в кэше egui.
#[expect(clippy::too_many_arguments, reason = "плоские параметры текста")]
fn text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    s: &str,
    size: f32,
    font: Option<&FontId>,
    color: Color32,
    max_w: f32,
) -> Rect {
    if s.is_empty() || color.a() == 0 {
        return Rect::NOTHING;
    }
    let font = font.cloned().unwrap_or_else(|| FontId::proportional(size));
    let mut job = LayoutJob::simple_singleline(s.to_owned(), font, Color32::PLACEHOLDER);
    if max_w.is_finite() {
        job.wrap = TextWrapping::truncate_at_width(max_w.max(1.0));
    }
    let g = painter.layout_job(job);
    let rect = align.anchor_size(pos, g.size());
    painter.galley(rect.min, g, color);
    rect
}

/// Дуга радиуса `r` от `from` (градусы, −90 — верх) на `sweep` по часовой.
fn arc(painter: &Painter, c: Pos2, r: f32, from: f32, sweep: f32, stroke: Stroke) {
    if sweep.is_nan() || sweep <= 0.0 || stroke.color.a() == 0 || r.is_nan() || r <= 0.0 {
        return;
    }
    if sweep >= 359.9 {
        painter.circle_stroke(c, r, stroke);
        return;
    }
    let n = ((sweep / 360.0 * 64.0).ceil() as usize).max(2);
    let pts = (0..=n)
        .map(|i| geom::polar(c.x, c.y, r, from + sweep * i as f32 / n as f32))
        .collect();
    painter.add(PathShape::line(pts, stroke));
}

/// Значок: глиф узла (размер не больше `icon_size`) или первая буква подписи.
fn icon(
    painter: &Painter,
    c: Pos2,
    glyph: Option<&Glyph<'_>>,
    label: &str,
    size: f32,
    color: Color32,
) {
    // Полшага pt: анимация масштаба не плодит галлеи на каждый кадр.
    let size = ((size * 2.0).round() * 0.5).max(1.0);
    match glyph {
        Some(g) => {
            let font = g.font.clone().map(|mut f| {
                f.size = f.size.min(size);
                f
            });
            text(
                painter,
                c,
                Align2::CENTER_CENTER,
                &g.text,
                size,
                font.as_ref(),
                color,
                f32::INFINITY,
            );
        }
        None => {
            let mut buf = [0u8; 16];
            let first: &str = match label.chars().next() {
                Some(ch) => {
                    let mut up = ch.to_uppercase();
                    match (up.next(), up.next()) {
                        (Some(u), None) => u.encode_utf8(&mut buf),
                        _ => ch.encode_utf8(&mut buf),
                    }
                }
                None => "",
            };
            text(
                painter,
                c,
                Align2::CENTER_CENTER,
                first,
                size,
                None,
                color,
                f32::INFINITY,
            );
        }
    }
}

/// Бейдж в правом верхнем углу круга `c, r`.
fn badge(painter: &Painter, c: Pos2, r: f32, b: Badge, st: &RadialStyle, k: f32, a: f32) {
    let at = geom::polar(c.x, c.y, r, -45.0);
    let ring = Stroke::new(2.0 * k, mul(st.node_bg.to_opaque(), a));
    match b {
        Badge::Count(n) => {
            let label = if n > 99 {
                "99+".to_owned()
            } else {
                n.to_string()
            };
            let h = (16.0 * k).max(12.0);
            let fill = mul(st.warn, a);
            let font = FontId::proportional((10.5 * k).max(8.0));
            let g = painter.layout_job(LayoutJob::simple_singleline(
                label,
                font,
                Color32::PLACEHOLDER,
            ));
            let w = (g.size().x + 8.0 * k).max(h);
            let rect = Rect::from_center_size(at, vec2(w, h));
            painter.rect(rect, h * 0.5, fill, ring, StrokeKind::Outside);
            let pos = Align2::CENTER_CENTER
                .anchor_size(rect.center(), g.size())
                .min;
            painter.galley(pos, g, mul(ink(st.warn), a));
        }
        Badge::Dot => {
            painter.circle(at, (4.5 * k).max(3.0), mul(st.accent, a), ring);
        }
        Badge::Warning | Badge::Critical => {
            let col = if b == Badge::Warning {
                st.warn
            } else {
                st.critical
            };
            let rr = (7.0 * k).max(5.0);
            painter.circle(at, rr, mul(col, a), ring);
            text(
                painter,
                at,
                Align2::CENTER_CENTER,
                "!",
                rr * 1.5,
                None,
                mul(ink(col), a),
                f32::INFINITY,
            );
        }
    }
}

/// Нарисовать кадр панели. Зовётся после ввода и команд (кадр движка уже
/// итоговый); заканчивает анимацию закрытия чипов (`Engine::end_closing`).
pub(crate) fn paint<A>(
    ui: &Ui,
    engine: &mut Engine,
    mem: &mut PaintMemory,
    radial: &Radial<'_, A>,
    inp: &PaintInput<'_, '_>,
) {
    let closing_done = draw(ui, engine, mem, radial, inp);
    if closing_done {
        engine.end_closing();
    }
}

/// Кадр рисования; `true` — анимация закрытия чипов кончилась.
#[expect(clippy::too_many_lines, reason = "один проход по слоям панели")]
fn draw<A>(
    ui: &Ui,
    engine: &Engine,
    mem: &mut PaintMemory,
    radial: &Radial<'_, A>,
    inp: &PaintInput<'_, '_>,
) -> bool {
    let ctx = ui.ctx();
    let painter = ui.painter();
    let st = inp.style;
    let sq = inp.square;
    let center = sq.center();
    let k = (sq.width() / BASE_DIAMETER).clamp(0.1, 64.0);
    let fade = if inp.enabled { 1.0 } else { PANEL_DISABLED };
    let opacity = st.fill_opacity;
    let secs = |s: f32| if inp.animate { s } else { 0.0 };
    let hub_class = inp.class == Class::Hub;
    let frame = engine.frame();
    let slots = engine.slots();
    let nodes = radial.nodes_slice();
    let n = frame.items.len().min(slots.len());

    // --- Раскрытие: одно значение на всё ---
    let a_secs = st.anim_secs;
    let node_span = a_secs + st.stagger_ms * 0.001 * n.saturating_sub(1) as f32;
    let ring_secs = a_secs * RING_K;
    let total = node_span.max(ring_secs);
    let expand = if hub_class {
        0.0
    } else {
        ctx.animate_bool_with_time(
            inp.instance.with("egui-radial.expand"),
            !frame.collapsed,
            secs(total),
        )
    };
    let tt = expand * total;
    let ring_t = easing::cubic_out((tt / ring_secs).clamp(0.0, 1.0));
    let nodes_t = (tt / node_span).clamp(0.0, 1.0);
    let per = a_secs / node_span;

    // --- Чипы: фаза 0/1 на каждую смену раскрытого узла ---
    let closing = engine.closing_chips();
    let m_anim = frame.chips.len().max(closing.len());
    let chip_secs = a_secs * CHIP_K;
    let chip_stagger = st.stagger_ms * 0.001 * CHIP_STAGGER_K;
    let chip_span = chip_secs + chip_stagger * m_anim.saturating_sub(1) as f32;
    let chip_per = chip_secs / chip_span;
    if frame.open != mem.chip_parent {
        mem.chip_parent = frame.open;
        mem.chip_phase = 1.0 - mem.chip_phase;
    }
    let phase_v = ctx.animate_value_with_time(
        inp.instance.with("egui-radial.chips"),
        mem.chip_phase,
        secs(chip_span),
    );
    let open_t = (1.0 - (mem.chip_phase - phase_v).abs()).clamp(0.0, 1.0);
    let closing_done = open_t >= 1.0 && !closing.is_empty();

    if !hub_class && expand > 0.0 {
        // --- Подложка, трек, прорисовывающееся кольцо ---
        let ring = st.ring_radius;
        let backdrop_r = (ring + st.node_size * 0.5 + BACKDROP_PAD * k) * (0.6 + 0.4 * ring_t);
        painter.circle_filled(center, backdrop_r, mul(st.bg, opacity * ring_t * fade));
        painter.circle_stroke(
            center,
            ring + TRACK_GAP * k,
            Stroke::new(1.0, mul(st.line, ring_t * fade)),
        );
        arc(
            painter,
            center,
            ring,
            -90.0,
            360.0 * ring_t,
            Stroke::new(1.2 * k.max(0.85), mul(st.fg_dim, 0.45 * fade)),
        );

        // --- Комета к выбранному ---
        let selected_angle = (inp.selection == Selection::Persistent)
            .then(|| {
                frame
                    .items
                    .iter()
                    .zip(slots)
                    .find(|(it, _)| it.flags.selected || it.flags.child_selected)
                    .map(|(_, s)| s.angle)
            })
            .flatten();
        if let Some(target) = selected_angle {
            let cid = inp.instance.with("egui-radial.comet");
            let acc = match mem.comet {
                None => {
                    let _ = ctx.animate_value_with_time(cid, target, 0.0);
                    target
                }
                Some(acc) if anim::shortest_angle_delta(acc, target).abs() < 1e-3 => acc,
                Some(acc) => anim::accumulate_angle(acc, target),
            };
            mem.comet = Some(acc);
            let mut v = ctx.animate_value_with_time(cid, acc, secs(a_secs * COMET_K));
            if v == acc && !(0.0..360.0).contains(&acc) {
                // Комета стоит: вернуть угол в [0, 360) без анимации и кадра.
                let norm = anim::normalize_accumulated(acc);
                let _ = ctx.animate_value_with_time(cid, norm, 0.0);
                mem.comet = Some(norm);
                v = norm;
            }
            let p = geom::polar(center.x, center.y, ring, v);
            let a = ring_t * fade;
            for (rr, glow) in [(14.0, 0.06), (10.0, 0.12), (7.0, 0.22)] {
                painter.circle_filled(p, rr * k, mul(st.accent, glow * a));
            }
            painter.circle_filled(p, 5.0 * k, mul(st.accent, a));
        }

        // --- Узлы и подписи ---
        let drill = frame.open.is_some();
        let label_mode = match inp.class {
            Class::Full => inp.labels,
            Class::Compact if inp.labels == Labels::Always => Labels::Auto,
            Class::Compact => inp.labels,
            Class::Tiny | Class::Hub => Labels::None,
        };
        for (i, (slot, item)) in slots.iter().zip(&frame.items).enumerate() {
            let p = anim::stagger(nodes_t, i, n, per);
            if p <= 0.0 {
                continue;
            }
            let key = item.id.map_or(TargetKey::Nav, TargetKey::Node);
            let nav = matches!(item.kind, ItemKind::Nav { .. });
            let f = item.flags;
            let on = nav || f.enabled;
            let hot = inp.enabled && on && inp.hovered == Some(key);
            let (c, r) = circle_of(slot.shape);
            let q = anim::spring_overshoot(p);
            let pos = center + (c - center) * q;
            let scale =
                (NODE_SCALE0 + (1.0 - NODE_SCALE0) * q) * if hot { HOVER_SCALE } else { 1.0 };
            let rr = r * scale;
            let a = (p * 2.2).min(1.0) * fade * if f.dimmed { DIM } else { 1.0 };
            let data: Option<&NodeData<'_, A>> = match item.kind {
                ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
                ItemKind::Nav { .. } => None,
            };

            let bg = if hot { st.node_bg_hover } else { st.node_bg };
            let bg = mul(bg, opacity * a * if on { 1.0 } else { NODE_DISABLED_BG });
            let marked = f.selected || f.child_selected;
            let line = if marked || (f.matched && !f.dimmed) {
                st.accent
            } else if hot {
                st.fg_dim
            } else {
                st.line
            };
            if f.matched && !f.dimmed {
                painter.circle_stroke(
                    pos,
                    rr + 2.5 * k,
                    Stroke::new(3.0 * k, mul(st.accent, 0.16 * a)),
                );
            }
            painter.circle(pos, rr, bg, Stroke::new(1.0, mul(line, a)));

            let fg = if !on {
                st.fg_disabled
            } else if marked || f.checked == Some(true) {
                st.accent
            } else if hot {
                st.fg_hover
            } else {
                st.fg
            };
            let fg = mul(fg, a);
            match item.kind {
                ItemKind::Nav {
                    back_to_start,
                    matches_elsewhere,
                    ..
                } => {
                    let u = k * scale;
                    if back_to_start {
                        let s = Stroke::new(1.6 * u.max(0.7), fg);
                        let tip = pos + vec2(-4.0 * u, 0.0);
                        painter.line_segment([pos + vec2(2.0 * u, -5.0 * u), tip], s);
                        painter.line_segment([tip, pos + vec2(2.0 * u, 5.0 * u)], s);
                    } else {
                        for dx in [-6.0, 0.0, 6.0] {
                            painter.circle_filled(pos + vec2(dx * u, 0.0), 1.8 * u, fg);
                        }
                    }
                    if matches_elsewhere > 0 {
                        badge(
                            painter,
                            pos,
                            rr,
                            Badge::Count(matches_elsewhere as u32),
                            st,
                            k * scale,
                            a,
                        );
                    }
                }
                ItemKind::Node { .. } => {
                    if let Some(d) = data {
                        icon(painter, pos, d.glyph(), d.label(), st.icon_size * scale, fg);
                        let ring_value = match *d.kind() {
                            NodeKind::Gauge { value } => value,
                            _ => d.progress(),
                        };
                        if let Some(v) = ring_value {
                            arc(
                                painter,
                                pos,
                                rr,
                                -90.0,
                                360.0 * v,
                                Stroke::new(2.0 * k, mul(st.accent, a)),
                            );
                        }
                        if let Some(b) = d.badge() {
                            badge(painter, pos, rr, b, st, k * scale, a);
                        }
                    }
                }
            }

            // Подпись снаружи кольца, привязанная к своей стороне.
            let reason = hot || marked || (frame.filter_active && f.matched);
            let show = !frame.collapsed
                && !f.open
                && match label_mode {
                    Labels::Always => !drill || reason,
                    Labels::Auto => reason,
                    Labels::None => false,
                };
            if show {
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
                let anchor = slot.label;
                let room = match anchor.align.x() {
                    egui::Align::Min => sq.right() - anchor.pos.x,
                    egui::Align::Max => anchor.pos.x - sq.left(),
                    egui::Align::Center => {
                        2.0 * (anchor.pos.x - sq.left()).min(sq.right() - anchor.pos.x)
                    }
                };
                let max_w = (room - EDGE * k).min(LABEL_MAX_W * k);
                let lp = center + (anchor.pos - center) * q;
                let col = mul(if on { st.fg } else { st.fg_disabled }, a);
                text(
                    painter,
                    lp,
                    anchor.align,
                    s,
                    (12.0 * k).max(9.0),
                    None,
                    col,
                    max_w,
                );
            }
        }
    }

    // --- Хаб ---
    if let Shape::Circle { c: hc, r: hr } = engine.decor().hub {
        let hot = inp.enabled && inp.hovered == Some(TargetKey::Hub);
        let bg = mul(
            if hot { st.node_bg_hover } else { st.node_bg },
            opacity * fade,
        );
        painter.circle(hc, hr, bg, Stroke::new(1.0, mul(st.line, fade)));
        let e = easing::cubic_out(expand);
        let fg = mul(if hot { st.fg_hover } else { st.fg }, fade);
        let has_glyph = inp.hub.glyph.is_some();
        // Свёрнутая: значок-статус (если задан); раскрытая: плюс, повёрнутый в ×.
        if let Some(g) = &inp.hub.glyph {
            let ga = (1.0 - 2.0 * e).max(0.0);
            if ga > 0.0 {
                icon(painter, hc, Some(g), "", st.icon_size, mul(fg, ga));
            }
        }
        let pa = if has_glyph {
            (2.0 * e - 1.0).max(0.0)
        } else {
            1.0
        };
        if pa > 0.0 {
            let arm = hr * 0.3;
            let rot = egui::emath::Rot2::from_angle((HUB_TURN * e).to_radians());
            let s = Stroke::new((1.6 * k).max(1.0), mul(fg, pa));
            for v in [vec2(arm, 0.0), vec2(0.0, arm)] {
                let v = rot * v;
                painter.line_segment([hc - v, hc + v], s);
            }
        }
        if let Some(p) = inp.hub.progress {
            arc(
                painter,
                hc,
                hr,
                -90.0,
                360.0 * p,
                Stroke::new(2.0 * k, mul(st.accent, fade)),
            );
        }
        if let Some(b) = inp.hub.badge {
            badge(painter, hc, hr, b, st, k, fade);
        }
    }

    if !hub_class {
        // --- Чипы раскрытого узла (вылет от родителя с перелётом) ---
        let parent_c = frame
            .open_slot
            .and_then(|i| slots.get(i))
            .map_or(center, |s| circle_of(s.shape).0);
        let m = frame.chips.len();
        for (j, (shape, ch)) in engine.chip_shapes().iter().zip(&frame.chips).enumerate() {
            let p = anim::stagger(open_t, j, m, chip_per);
            let data = nodes
                .get(ch.node_index)
                .and_then(|nd| nd.children().get(ch.child_index))
                .map(|c| c.data().label());
            let hot = inp.enabled && inp.hovered == Some(TargetKey::Chip(ch.id));
            chip(
                painter,
                *shape,
                parent_c,
                p,
                ch.flags,
                hot,
                data.unwrap_or(""),
                st,
                k,
                sq,
                fade,
            );
        }
        // Закрывающиеся чипы: та же анимация в обратную сторону, на месте.
        let mc = closing.len();
        for (j, cc) in closing.iter().enumerate() {
            let p = anim::stagger(1.0 - open_t, j, mc, chip_per);
            let c = cc.shape.bounds().center();
            let label = radial.find(cc.id).map_or("", |v| v.data.label());
            chip(
                painter, cc.shape, c, p, cc.flags, false, label, st, k, sq, fade,
            );
        }

        // --- Строка состояния ---
        if !frame.collapsed && expand > 0.0 {
            let focus = inp.hovered.and_then(|key| frame.resolve_key(key));
            let s = status(radial, frame, focus);
            let title = match s.title {
                StatusTitle::Label(l) => l,
                StatusTitle::More { .. } => TEXT_MORE,
                StatusTitle::BackToStart { .. } => TEXT_BACK,
                StatusTitle::None => TEXT_PICK,
            };
            let live = live_text(&s.live, s.title, s.hint);
            let a = expand * fade;
            let max_w = sq.width() - 2.0 * EDGE * k;
            let small = (12.0 * k).max(9.0);
            let big = (14.0 * k).max(10.0);
            let bottom = pos_y(sq.bottom() - 12.0 * k);
            let base = egui::pos2(center.x, bottom);
            let title_bottom = if inp.class == Class::Tiny {
                bottom
            } else {
                let r = text(
                    painter,
                    base,
                    Align2::CENTER_BOTTOM,
                    &live,
                    small,
                    None,
                    mul(st.fg_dim, a),
                    max_w,
                );
                // Высота строки — по шрифту, даже если живой части нет.
                if r.is_positive() {
                    r.top() - 2.0 * k
                } else {
                    bottom - small * 1.3 - 2.0 * k
                }
            };
            text(
                painter,
                egui::pos2(center.x, title_bottom),
                Align2::CENTER_BOTTOM,
                title,
                big,
                None,
                mul(st.fg, a),
                max_w,
            );
        }
    }
    closing_done
}

fn pos_y(y: f32) -> f32 {
    if y.is_finite() { y } else { 0.0 }
}

/// Живая часть строки состояния.
fn live_text(live: &StatusLive, title: StatusTitle<'_>, hint: Option<&str>) -> String {
    match *live {
        StatusLive::NothingFound => TEXT_NOTHING.to_owned(),
        StatusLive::Toggle(on) => (if on { TEXT_ON } else { TEXT_OFF }).to_owned(),
        StatusLive::Value(Some(v)) => format_value(v),
        StatusLive::Gauge(Some(v)) | StatusLive::Progress(v) => format!("{:.0} %", v * 100.0),
        StatusLive::Value(None) | StatusLive::Gauge(None) => TEXT_NO_VALUE.to_owned(),
        StatusLive::None => match (hint, title) {
            (Some(h), _) => h.to_owned(),
            (None, StatusTitle::None) => TEXT_PICK_HINT.to_owned(),
            (None, StatusTitle::More { matches } | StatusTitle::BackToStart { matches })
                if matches > 0 =>
            {
                format!("совпадений на других страницах: {matches}")
            }
            _ => String::new(),
        },
    }
}

/// Число шага без лишних нулей.
fn format_value(v: f32) -> String {
    if v.fract() == 0.0 && v.abs() < 1.0e7 {
        format!("{v:.0}")
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Чип: пилюля, вылетающая из `from` к своей форме с перелётом; прижата к
/// квадрату на каждом кадре (перелёт не выносит чип за край).
#[expect(clippy::too_many_arguments, reason = "плоские параметры чипа")]
fn chip(
    painter: &Painter,
    shape: Shape,
    from: Pos2,
    p: f32,
    f: Flags,
    hot: bool,
    label: &str,
    st: &RadialStyle,
    k: f32,
    bounds: Rect,
    fade: f32,
) {
    if p <= 0.0 {
        return;
    }
    let Shape::Pill { rect, r } = shape else {
        return;
    };
    let q = anim::spring_overshoot(p);
    let full_h = rect.height().max(1.0);
    let size: Vec2 = rect.size() * (CHIP_SCALE0 + (1.0 - CHIP_SCALE0) * q);
    let c = from + (rect.center() - from) * q;
    let c = geom::clamp_chip(c, size, bounds, 2.0);
    let rect = Rect::from_center_size(c, size);
    let a = (p * 2.5).min(1.0) * fade * if f.dimmed { DIM } else { 1.0 };
    let bg = if hot { st.node_bg } else { st.node_bg_hover };
    let bg = mul(
        bg,
        st.fill_opacity * a * if f.enabled { 1.0 } else { NODE_DISABLED_BG },
    );
    let marked = f.selected;
    let line = if marked || (f.matched && !f.dimmed) {
        st.accent
    } else if hot {
        st.fg_dim
    } else {
        st.line
    };
    let rad = (r * size.y / full_h).min(size.y * 0.5);
    if f.matched && !f.dimmed {
        painter.rect_stroke(
            rect.expand(2.5 * k),
            rad + 2.5 * k,
            Stroke::new(3.0 * k, mul(st.accent, 0.16 * a)),
            StrokeKind::Middle,
        );
    }
    painter.rect(
        rect,
        rad,
        bg,
        Stroke::new(1.0, mul(line, a)),
        StrokeKind::Inside,
    );
    let fg = if !f.enabled {
        st.fg_disabled
    } else if marked || f.checked == Some(true) {
        st.accent
    } else if hot {
        st.fg_hover
    } else {
        st.fg
    };
    let size_pt = (11.5 * k).max(8.0) * (CHIP_SCALE0 + (1.0 - CHIP_SCALE0) * q);
    let size_pt = (size_pt * 2.0).round() * 0.5;
    text(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        size_pt,
        None,
        mul(fg, a),
        rect.width() - 16.0 * k,
    );
}
