//! Рисование панели (спека §7.1, §7.2, §7.5, §7.10, §9.1): подложка (по
//! выбору), трек и прорисовывающееся кольцо, комета, узлы (значок, бейдж,
//! кольцо прогресса; у шага — значение со знаками «−»/«+» по половинам, у
//! переключателя — отметка внутри формы, у удерживаемого — кольцо удержания
//! внутри кольца прогресса), подписи, хаб, чипы, строка состояния.
//!
//! Правила проекта: состояния — только сменой цвета внутри формы (наведение
//! светлит фон и значок, выбор — акцентный контур и значок), форма не
//! растёт и совпадает с областью попадания; контур и фокус — 1 px внутри
//! формы; заливки акцентом нет; совпадение с фильтром — мягкое кольцо-ореол;
//! приглушённое — 26 % непрозрачности; `fill_opacity` — только фоны
//! (подложка, узлы, хаб, чипы), не значки, текст, контуры и бейджи.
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
//! - живые значения (`engine::live`) — кольцо прогресса/индикатора и статус
//!   хаба развёртываются `animate_value_with_time` к новому значению, бейдж
//!   «подпрыгивает» одним затухающим значением; только при смене данных.
//!
//! `.animate(false)` и нулевой `anim_secs` передают нулевое время — итоговое
//! состояние рисуется в том же кадре.

use egui::emath::easing;
use egui::epaint::{CircleShape, PathShape};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::anim;
use crate::arrange::{BASE_DIAMETER, Slot};
use crate::engine::Engine;
use crate::engine::controls;
use crate::engine::frame::{
    Flags, Frame, Item, ItemKind, StatusLive, StatusTitle, TargetKey, status,
};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Class, Shape};
use crate::model::{Badge, Glyph, Hub, Labels, NodeData, NodeKind, Radial, RadialId, Selection};
use crate::style::RadialStyle;

/// Доли длительностей от `anim_secs` (макет: узлы 0,55 с, кольцо 0,9 с,
/// комета 0,8 с, чипы 0,45 с; задержка чипов 45 мс при 40 мс у узлов).
const RING_K: f32 = 0.9 / 0.55;
const COMET_K: f32 = 0.8 / 0.55;
const CHIP_K: f32 = 0.45 / 0.55;
const CHIP_STAGGER_K: f32 = 45.0 / 40.0;
/// Живые значения: развёртка кольца 0,45 с и «подпрыгивание» бейджа 0,35 с
/// при 0,55 с у узлов.
const LIVE_RING_K: f32 = 0.45 / 0.55;
const LIVE_BUMP_K: f32 = 0.35 / 0.55;
/// Наибольший прирост размера бейджа при «подпрыгивании».
const BUMP_AMP: f32 = 0.3;
/// Непрозрачность приглушённого фильтром узла.
const DIM: f32 = 0.26;
/// Множитель цветов выключенной панели.
const PANEL_DISABLED: f32 = 0.5;
/// Множитель фона выключенного узла.
const NODE_DISABLED_BG: f32 = 0.6;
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
/// Знаки половин шага.
const TEXT_MINUS: &str = "−";
const TEXT_PLUS: &str = "+";
/// Префикс числа совпадений на других страницах (циклический узел).
const TEXT_MATCHES_ELSEWHERE: &str = "совпадений на других страницах: ";

/// Память рисования экземпляра (внутри записи экземпляра в `Memory`).
#[derive(Clone, Debug, Default)]
pub(crate) struct PaintMemory {
    /// Цель анимации чипов: 0 или 1, переключается при смене раскрытого узла.
    chip_phase: f32,
    /// Раскрытый узел, для которого переключалась фаза.
    chip_parent: Option<RadialId>,
    /// Накопленный угол кометы (цель анимации), градусы.
    comet: Option<f32>,
    /// Живые значения: последнее увиденное у узлов и хаба.
    live: LiveMemory,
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
    /// Панель и родительский `Ui` включены.
    pub(crate) enabled: bool,
    pub(crate) animate: bool,
    /// Рисовать подложку площади (`Orbit::backdrop`).
    pub(crate) backdrop: bool,
    pub(crate) hub: &'s Hub<'h>,
    pub(crate) hovered: Option<TargetKey>,
    /// Цель фокуса, пока панель держит фокус клавиатуры (roving или хаб):
    /// контур 1 px внутри формы, подпись по `Labels::Auto`, строка состояния.
    pub(crate) focus: Option<TargetKey>,
    /// Цель анимации раскрытия вместо `!collapsed` (popup: параметр `open`).
    pub(crate) expand: Option<bool>,
    /// Идущее удержание: цель и доля `0..=1` (кольцо внутри формы).
    pub(crate) hold: Option<(TargetKey, f32)>,
}

/// Радиус подложки площади: вписанный круг квадрата (под ним кольцо, подписи
/// и строка состояния — popup над пёстрым миром читается целиком), но не
/// меньше кольца с узлами.
#[must_use]
pub(crate) fn backdrop_radius(st: &RadialStyle, diameter: f32) -> f32 {
    let ring = st.ring_radius + st.node_size * 0.5 + BACKDROP_PAD * scale_of(diameter);
    let inscribed = diameter * 0.5 - 1.0;
    if inscribed.is_finite() {
        ring.max(inscribed)
    } else {
        ring
    }
}

fn scale_of(diameter: f32) -> f32 {
    (diameter / BASE_DIAMETER).clamp(0.1, 64.0)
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

// ---------------------------------------------------------------------------
// Формы (общие для видов)
// ---------------------------------------------------------------------------

/// Центр и радиус вписанного круга формы.
fn circle_of(shape: Shape) -> (Pos2, f32) {
    match shape {
        Shape::Circle { c, r } => (c, r),
        other => {
            let b = other.bounds();
            (b.center(), b.width().min(b.height()) * 0.5)
        }
    }
}

/// Форма, перенесённая центром в `pos` и масштабированная на `scale`
/// (анимация вылета). Сектор не переносится (колесо — этап 4).
fn placed(shape: Shape, pos: Pos2, scale: f32) -> Shape {
    match shape {
        Shape::Circle { r, .. } => Shape::Circle {
            c: pos,
            r: r * scale,
        },
        Shape::Hex { s, .. } => Shape::Hex {
            c: pos,
            s: s * scale,
        },
        Shape::Pill { rect, r } => Shape::Pill {
            rect: Rect::from_center_size(pos, rect.size() * scale),
            r: r * scale,
        },
        sector @ Shape::Sector { .. } => sector,
    }
}

/// Вершины шестигранника «острием вверх» с радиусом `s`.
fn hex_points(c: Pos2, s: f32) -> Vec<Pos2> {
    (0..6)
        .map(|i| geom::polar(c.x, c.y, s, -90.0 + 60.0 * i as f32))
        .collect()
}

/// Залить форму и обвести её 1 px **внутри** (внешний край контура = край
/// формы = край области попадания).
fn fill_shape(painter: &Painter, shape: Shape, fill: Color32, line: Color32) {
    let stroke = Stroke::new(1.0, line);
    match shape {
        Shape::Circle { c, r } => {
            painter.add(CircleShape {
                center: c,
                radius: (r - 0.5).max(0.0),
                fill,
                stroke,
            });
        }
        Shape::Pill { rect, r } => {
            painter.rect(rect, r, fill, stroke, StrokeKind::Inside);
        }
        Shape::Hex { c, s } => {
            // Сдвиг вершины на 0,5 / cos 30° — контур целиком внутри.
            let inset = 0.5 / (30.0_f32).to_radians().cos();
            let pts = hex_points(c, (s - inset).max(0.0));
            painter.add(PathShape::convex_polygon(pts, fill, stroke));
        }
        // TODO(этап 4): кольцевой сектор колеса; пока — ограничивающий
        // прямоугольник.
        Shape::Sector { .. } => {
            painter.rect(shape.bounds(), 0.0, fill, stroke, StrokeKind::Inside);
        }
    }
}

/// Контур фокуса: 1 px по контуру внутри формы (внешний край — край формы).
pub(crate) fn focus_outline(painter: &Painter, shape: Shape, color: Color32) {
    fill_shape(painter, shape, Color32::TRANSPARENT, color);
}

// ---------------------------------------------------------------------------
// Текст, дуги, значки, бейджи
// ---------------------------------------------------------------------------

/// Размер шрифта, приведённый к полупунктам (не меньше 1 pt, мусор — 1 pt).
///
/// Каждый новый размер шрифта egui растеризует заново и хранит в атласе
/// глифов навсегда: непрерывный размер (анимация масштаба, «подпрыгивание»
/// бейджа) растил бы атлас без предела (нашёл стресс-тест `tests/stress.rs`).
/// Полупункты ограничивают набор размеров при любой анимации. Сверху —
/// [`MAX_FONT`]: глифы огромной панели (диаметр до 16384) заполняли бы атлас
/// за кадр, а egui чистит заполненный больше чем на 80 % атлас в начале
/// каждого прохода — растеризация заново каждый кадр.
fn font_size(size: f32) -> f32 {
    let s = (size * 2.0).round() * 0.5;
    if s.is_finite() {
        s.clamp(1.0, MAX_FONT)
    } else {
        1.0
    }
}

/// Наибольший размер шрифта панели, pt.
const MAX_FONT: f32 = 96.0;

/// Однострочный текст `s` с якорем `align` в `pos`, обрезанный многоточием по
/// `max_w`. Галлея раскладывается цветом-заглушкой: смена цвета (наведение,
/// анимация прозрачности) не плодит новых галлей в кэше egui. Размер шрифта —
/// в полупунктах ([`font_size`]).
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
    let font = font.cloned().map_or_else(
        || FontId::proportional(font_size(size)),
        |mut f| {
            f.size = font_size(f.size);
            f
        },
    );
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

/// Кольцо прогресса внутри края круга `c, r` (штрих 2·k целиком внутри).
fn progress_ring(painter: &Painter, c: Pos2, r: f32, v: f32, k: f32, color: Color32) {
    let w = 2.0 * k;
    arc(
        painter,
        c,
        r - w * 0.5,
        -90.0,
        360.0 * v,
        Stroke::new(w, color),
    );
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
    let inf = f32::INFINITY;
    match glyph {
        Some(g) => {
            // Размер шрифта глифа — из приложения: мусор (NaN, ±∞, 0,
            // отрицательный) → размер значка, затем 1..=размер значка.
            let font = g.font.clone().map(|mut f| {
                f.size = egui_mods_core::sanitize::finite_or(f.size, size).clamp(1.0, size);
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
                inf,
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
                inf,
            );
        }
    }
}

/// Бейдж в правом верхнем углу круга `c, r`.
///
/// Бейдж сидит на краю круга: его часть вне круга лежит в ограничивающем
/// квадрате узла (виджет узла её поглощает без действия, как угол квадрата);
/// за квадрат выходит только полоса до ~1 pt сверху и длинное число справа —
/// там ввод проходит насквозь (тест `badge_is_absorbed_without_action`).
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
            let font = FontId::proportional(font_size((10.5 * k).max(8.0)));
            let job = LayoutJob::simple_singleline(label, font, Color32::PLACEHOLDER);
            let g = painter.layout_job(job);
            let w = (g.size().x + 8.0 * k).max(h);
            let rect = Rect::from_center_size(at, vec2(w, h));
            painter.rect(rect, h * 0.5, mul(st.warn, a), ring, StrokeKind::Outside);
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
            let inf = f32::INFINITY;
            text(
                painter,
                at,
                Align2::CENTER_CENTER,
                "!",
                rr * 1.5,
                None,
                mul(ink(col), a),
                inf,
            );
        }
    }
}

/// Доля удержания цели `key`, если удерживают её.
fn hold_of(inp: &PaintInput<'_, '_>, key: TargetKey) -> Option<f32> {
    inp.hold.filter(|&(k, _)| k == key).map(|(_, t)| t)
}

/// Отметка переключателя внутри формы: включён — точка цветом акцента,
/// выключен — пустой кружок (только цвет; форма узла не меняется).
fn toggle_mark(painter: &Painter, at: Pos2, r: f32, on: bool, st: &RadialStyle, a: f32) {
    if on {
        painter.circle_filled(at, r, mul(st.accent, a));
    } else {
        let s = Stroke::new(1.0, mul(st.fg_dim, a));
        painter.circle_stroke(at, (r - 0.5).max(0.5), s);
    }
}

/// Лицо шага в круге `c, rr`: значение по центру, «−» слева и «+» справа
/// (половины формы — уменьшить/увеличить). Неизвестное значение — «—».
fn stepper_face(
    painter: &Painter,
    c: Pos2,
    rr: f32,
    (value, step): (Option<f32>, f32),
    u: f32,
    (fg, dim): (Color32, Color32),
) {
    let s = value.map_or_else(
        || TEXT_NO_VALUE.to_owned(),
        |v| controls::format_value(v, step),
    );
    let size = ((11.0 * u).max(6.0) * 2.0).round() * 0.5;
    text(
        painter,
        c,
        Align2::CENTER_CENTER,
        &s,
        size,
        None,
        fg,
        rr * 1.1,
    );
    let inf = f32::INFINITY;
    let side = rr * 0.72;
    for (dx, sign) in [(-side, TEXT_MINUS), (side, TEXT_PLUS)] {
        text(
            painter,
            c + vec2(dx, 0.0),
            Align2::CENTER_CENTER,
            sign,
            size,
            None,
            dim,
            inf,
        );
    }
}

// ---------------------------------------------------------------------------
// Кадр
// ---------------------------------------------------------------------------

/// Общее для всех слоёв кадра.
struct Scene<'p, 'f, 'r, 'a, A> {
    painter: &'p Painter,
    st: &'p RadialStyle,
    inp: &'p PaintInput<'p, 'p>,
    frame: &'f Frame,
    slots: &'f [Slot],
    radial: &'r Radial<'a, A>,
    center: Pos2,
    k: f32,
    /// Множитель выключенной панели.
    fade: f32,
}

/// Доли анимаций кадра.
#[derive(Clone, Copy, Debug)]
struct Timing {
    /// Раскрытие 0..=1 (линейно).
    expand: f32,
    /// Прорисовка кольца (`cubic_out`).
    ring: f32,
    /// Общий прогресс узлов для `stagger`, доля одного узла.
    nodes: f32,
    per: f32,
    /// Открытие чипов 0..=1 и доля одного чипа.
    chips: f32,
    chip_per: f32,
}

/// Нарисовать кадр панели. Зовётся после ввода и команд (кадр движка уже
/// итоговый); заканчивает анимацию закрытия чипов (`Engine::end_closing`).
/// Возвращает долю раскрытия `0..=1` (popup по нулю перестаёт рисоваться).
pub(crate) fn paint<A>(
    ui: &Ui,
    engine: &mut Engine,
    mem: &mut PaintMemory,
    radial: &Radial<'_, A>,
    inp: &PaintInput<'_, '_>,
) -> f32 {
    let inp = *inp;
    let painter = ui.painter();
    let sc = Scene {
        painter,
        st: inp.style,
        inp: &inp,
        frame: engine.frame(),
        slots: engine.slots(),
        radial,
        center: inp.square.center(),
        k: scale_of(inp.square.width()),
        fade: if inp.enabled { 1.0 } else { PANEL_DISABLED },
    };
    let ctx = ui.ctx();
    let t = timing(ctx, &sc, engine, mem);
    let lt = live_times(&sc);
    let hub_class = inp.class == Class::Hub;
    if !hub_class && t.expand > 0.0 {
        paint_ring(&sc, t);
        paint_comet(ctx, &sc, mem, t);
        paint_nodes(ctx, &sc, &mut mem.live, lt, t);
    }
    if let Shape::Circle { c, r } = engine.decor().hub {
        let turn = if hub_class { 0.0 } else { t.expand };
        let hub = inp.hub;
        let hl = mem
            .live
            .see(ctx, inp.instance, LiveKey::Hub, hub.progress, hub.badge, lt);
        if inp.expand.is_some() && !hub_class && t.expand < 1.0 {
            // Popup появляется и исчезает целиком: хаб — вместе с раскрытием.
            let mut hp = painter.clone();
            hp.multiply_opacity(t.expand);
            paint_hub(&Scene { painter: &hp, ..sc }, c, r, turn, hl);
        } else {
            paint_hub(&sc, c, r, turn, hl);
        }
    }
    mem.live.prune(radial);
    if !hub_class {
        paint_chips(ctx, &sc, engine, &mut mem.live, lt, t);
        if !sc.frame.collapsed && t.expand > 0.0 {
            paint_status(&sc, engine.chip_shapes(), t.expand);
        }
    }
    let closing_done = t.chips >= 1.0 && !engine.closing_chips().is_empty();
    if closing_done {
        engine.end_closing();
    }
    t.expand
}

/// `Id` анимации раскрытия экземпляра (popup сбрасывает её при открытии).
#[must_use]
pub(crate) fn expand_id(instance: Id) -> Id {
    instance.with("egui-radial.expand")
}

/// Доли анимаций: раскрытие (одно значение), чипы (фаза на смену раскрытия).
fn timing<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    mem: &mut PaintMemory,
) -> Timing {
    let (st, inp, frame) = (sc.st, sc.inp, sc.frame);
    let secs = |s: f32| if inp.animate { s } else { 0.0 };
    let n = frame.items.len().min(sc.slots.len());
    let a = st.anim_secs;
    let node_span = a + st.stagger_ms * 0.001 * n.saturating_sub(1) as f32;
    let ring_secs = a * RING_K;
    let total = node_span.max(ring_secs);
    let expand = if inp.class == Class::Hub {
        0.0
    } else {
        ctx.animate_bool_with_time(
            expand_id(inp.instance),
            inp.expand.unwrap_or(!frame.collapsed),
            secs(total),
        )
    };
    let tt = expand * total;

    let m = frame.chips.len().max(engine.closing_chips().len());
    let chip_secs = a * CHIP_K;
    let chip_span = chip_secs + st.stagger_ms * 0.001 * CHIP_STAGGER_K * m.saturating_sub(1) as f32;
    if frame.open != mem.chip_parent {
        mem.chip_parent = frame.open;
        mem.chip_phase = 1.0 - mem.chip_phase;
    }
    let v = ctx.animate_value_with_time(
        inp.instance.with("egui-radial.chips"),
        mem.chip_phase,
        secs(chip_span),
    );
    Timing {
        expand,
        ring: easing::cubic_out((tt / ring_secs).clamp(0.0, 1.0)),
        nodes: (tt / node_span).clamp(0.0, 1.0),
        per: a / node_span,
        chips: (1.0 - (mem.chip_phase - v).abs()).clamp(0.0, 1.0),
        chip_per: chip_secs / chip_span,
    }
}

/// Длительности живых значений (нулевые без анимации).
fn live_times<A>(sc: &Scene<'_, '_, '_, '_, A>) -> LiveTimes {
    let a = if sc.inp.animate { sc.st.anim_secs } else { 0.0 };
    LiveTimes {
        ring: a * LIVE_RING_K,
        bump: a * LIVE_BUMP_K,
    }
}

/// Подложка (по выбору), трек и прорисовывающееся кольцо.
fn paint_ring<A>(sc: &Scene<'_, '_, '_, '_, A>, t: Timing) {
    let (p, st, k) = (sc.painter, sc.st, sc.k);
    let ring = st.ring_radius;
    if sc.inp.backdrop {
        let r = backdrop_radius(st, sc.inp.square.width()) * (0.6 + 0.4 * t.ring);
        p.circle_filled(sc.center, r, mul(st.bg, st.fill_opacity * t.ring * sc.fade));
    }
    // Внешний трек — глубина: свой тон и полупрозрачность (`track_*`).
    let track = Stroke::new(
        1.0,
        mul(st.track_color, st.track_opacity * t.ring * sc.fade),
    );
    p.circle_stroke(sc.center, ring + TRACK_GAP * k, track);
    let draw = Stroke::new(1.2 * k.max(0.85), mul(st.fg_dim, 0.45 * sc.fade));
    arc(p, sc.center, ring, -90.0, 360.0 * t.ring, draw);
}

/// Комета к выбранному (`Selection::Persistent`; выбран ребёнок — к родителю).
fn paint_comet<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    mem: &mut PaintMemory,
    t: Timing,
) {
    if sc.inp.selection != Selection::Persistent {
        return;
    }
    let Some(target) = sc
        .frame
        .items
        .iter()
        .zip(sc.slots)
        .find(|(it, _)| it.flags.selected || it.flags.child_selected)
        .map(|(_, s)| s.angle)
    else {
        return;
    };
    let (st, k) = (sc.st, sc.k);
    let cid = sc.inp.instance.with("egui-radial.comet");
    let acc = match mem.comet {
        None => {
            let _ = ctx.animate_value_with_time(cid, target, 0.0);
            target
        }
        Some(acc) if anim::shortest_angle_delta(acc, target).abs() < 1e-3 => acc,
        Some(acc) => anim::accumulate_angle(acc, target),
    };
    mem.comet = Some(acc);
    let secs = if sc.inp.animate {
        st.anim_secs * COMET_K
    } else {
        0.0
    };
    let mut v = ctx.animate_value_with_time(cid, acc, secs);
    if v == acc && !(0.0..360.0).contains(&acc) {
        // Комета стоит: вернуть угол в [0, 360) без анимации и кадра.
        let norm = anim::normalize_accumulated(acc);
        let _ = ctx.animate_value_with_time(cid, norm, 0.0);
        mem.comet = Some(norm);
        v = norm;
    }
    let c = sc.center;
    let pos = geom::polar(c.x, c.y, st.ring_radius, v);
    let a = t.ring * sc.fade;
    for (rr, glow) in [(14.0, 0.06), (10.0, 0.12), (7.0, 0.22)] {
        sc.painter
            .circle_filled(pos, rr * k, mul(st.accent, glow * a));
    }
    sc.painter.circle_filled(pos, 5.0 * k, mul(st.accent, a));
}

/// Узел в кадре: где и как рисовать.
struct NodePaint<'d, 'a, A> {
    /// Форма в анимированном положении.
    shape: Shape,
    /// Масштаб вылета (бейдж, значок).
    scale: f32,
    /// Прозрачность (вылет, приглушение, выключенная панель).
    alpha: f32,
    /// Прозрачность фона: как `alpha`, но без приглушения фильтром —
    /// приглушённый узел остаётся сплошным диском (кольца не просвечивают).
    bg_alpha: f32,
    /// Пружинная доля положения (для якоря подписи).
    q: f32,
    flags: Flags,
    /// Включён (циклический узел — всегда).
    on: bool,
    hot: bool,
    /// Цель фокуса клавиатуры.
    focused: bool,
    /// Доля идущего удержания этого узла.
    hold: Option<f32>,
    /// Живые значения: кольцо (анимированное) и «подпрыгивание» бейджа.
    live: Live,
    data: Option<&'d NodeData<'a, A>>,
}

/// Узлы кольца и их подписи.
fn paint_nodes<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    lm: &mut LiveMemory,
    lt: LiveTimes,
    t: Timing,
) {
    let n = sc.frame.items.len().min(sc.slots.len());
    let nodes = sc.radial.nodes_slice();
    for (i, (slot, item)) in sc.slots.iter().zip(&sc.frame.items).enumerate() {
        let p = anim::stagger(t.nodes, i, n, t.per);
        if p <= 0.0 {
            continue;
        }
        let key = item.id.map_or(TargetKey::Nav, TargetKey::Node);
        let f = item.flags;
        let on = matches!(item.kind, ItemKind::Nav { .. }) || f.enabled;
        let q = anim::spring_overshoot(p);
        let scale = NODE_SCALE0 + (1.0 - NODE_SCALE0) * q;
        let (c, _) = circle_of(slot.shape);
        let data = match item.kind {
            ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
            ItemKind::Nav { .. } => None,
        };
        let live = match data {
            Some(d) => {
                let ring = match *d.kind() {
                    NodeKind::Gauge { value } => value,
                    _ => d.progress(),
                };
                lm.see(
                    ctx,
                    sc.inp.instance,
                    LiveKey::Node(d.id()),
                    ring,
                    d.badge(),
                    lt,
                )
            }
            None => Live {
                ring: None,
                bump: 0.0,
            },
        };
        let np = NodePaint {
            shape: placed(slot.shape, sc.center + (c - sc.center) * q, scale),
            scale,
            alpha: (p * 2.2).min(1.0) * sc.fade * if f.dimmed { DIM } else { 1.0 },
            bg_alpha: (p * 2.2).min(1.0) * sc.fade,
            q,
            flags: f,
            on,
            hot: sc.inp.enabled && on && sc.inp.hovered == Some(key),
            focused: sc.inp.focus == Some(key),
            hold: hold_of(sc.inp, key),
            live,
            data,
        };
        paint_node(sc, item, &np);
        paint_label(sc, slot, item, &np);
    }
}

/// Один узел: фон и контур внутри формы, ореол совпадения, значок, кольцо
/// прогресса/индикатора, бейдж.
fn paint_node<A>(sc: &Scene<'_, '_, '_, '_, A>, item: &Item, np: &NodePaint<'_, '_, A>) {
    let (p, st, k, a, f) = (sc.painter, sc.st, sc.k, np.alpha, np.flags);
    let (pos, rr) = circle_of(np.shape);
    let bg = if np.hot { st.node_bg_hover } else { st.node_bg };
    let bg = mul(
        bg,
        st.fill_opacity * np.bg_alpha * if np.on { 1.0 } else { NODE_DISABLED_BG },
    );
    let marked = f.selected || f.child_selected;
    let matched = f.matched && !f.dimmed;
    let line = if marked || matched {
        st.accent
    } else if np.hot {
        st.fg_dim
    } else {
        st.line
    };
    if matched {
        p.circle_stroke(
            pos,
            rr + 2.5 * k,
            Stroke::new(3.0 * k, mul(st.accent, 0.16 * a)),
        );
    }
    fill_shape(p, np.shape, bg, mul(line, a));
    if np.focused {
        focus_outline(p, np.shape, mul(st.focus_ring, a));
    }

    let fg = if !np.on {
        st.fg_disabled
    } else if marked || f.checked == Some(true) {
        st.accent
    } else if np.hot {
        st.fg_hover
    } else {
        st.fg
    };
    let fg = mul(fg, a);
    let u = k * np.scale;
    match item.kind {
        ItemKind::Nav {
            back_to_start,
            matches_elsewhere,
            ..
        } => {
            if back_to_start {
                let s = Stroke::new(1.6 * u.max(0.7), fg);
                let tip = pos + vec2(-4.0 * u, 0.0);
                p.line_segment([pos + vec2(2.0 * u, -5.0 * u), tip], s);
                p.line_segment([tip, pos + vec2(2.0 * u, 5.0 * u)], s);
            } else {
                for dx in [-6.0, 0.0, 6.0] {
                    p.circle_filled(pos + vec2(dx * u, 0.0), 1.8 * u, fg);
                }
            }
            if matches_elsewhere > 0 {
                let count = u32::try_from(matches_elsewhere).unwrap_or(u32::MAX);
                badge(p, pos, rr, Badge::Count(count), st, u, a);
            }
        }
        ItemKind::Node { .. } => {
            let Some(d) = np.data else {
                return;
            };
            match *d.kind() {
                NodeKind::Stepper { value, step, .. } => {
                    let dim = mul(st.fg_dim, a);
                    stepper_face(p, pos, rr, (value, step), u, (fg, dim));
                }
                _ => icon(p, pos, d.glyph(), d.label(), st.icon_size * np.scale, fg),
            }
            if let NodeKind::Toggle { on } = *d.kind() {
                let at = pos + vec2(0.0, rr * 0.62);
                toggle_mark(p, at, (3.0 * u).max(1.5), on, st, a);
            }
            if let Some(v) = np.live.ring {
                progress_ring(p, pos, rr, v, k, mul(st.accent, a));
            }
            if let Some(t) = np.hold {
                // Удержание — кольцо внутри кольца прогресса, внутри формы.
                progress_ring(p, pos, rr - 3.0 * k, t, k, mul(st.fg_hover, a));
            }
            if let Some(b) = d.badge() {
                let u = u * live::bump_scale(np.live.bump, BUMP_AMP);
                badge(p, pos, rr, b, st, u, a);
            }
        }
    }
}

/// Подпись узла снаружи кольца, привязанная к своей стороне.
fn paint_label<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    slot: &Slot,
    item: &Item,
    np: &NodePaint<'_, '_, A>,
) {
    let (frame, f, k, sq) = (sc.frame, np.flags, sc.k, sc.inp.square);
    let mode = match sc.inp.class {
        Class::Full => sc.inp.labels,
        Class::Compact if sc.inp.labels == Labels::Always => Labels::Auto,
        Class::Compact => sc.inp.labels,
        Class::Tiny | Class::Hub => Labels::None,
    };
    let reason = np.hot
        || np.focused
        || f.selected
        || f.child_selected
        || (frame.filter_active && f.matched);
    let drill = frame.open.is_some();
    let show = !frame.collapsed
        && !f.open
        && match mode {
            Labels::Always => !drill || reason,
            Labels::Auto => reason,
            Labels::None => false,
        };
    if !show {
        return;
    }
    let s = match (item.kind, np.data) {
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
        egui::Align::Center => 2.0 * (anchor.pos.x - sq.left()).min(sq.right() - anchor.pos.x),
    };
    let max_w = (room - EDGE * k).min(LABEL_MAX_W * k);
    let lp = sc.center + (anchor.pos - sc.center) * np.q;
    let col = mul(if np.on { sc.st.fg } else { sc.st.fg_disabled }, np.alpha);
    text(
        sc.painter,
        lp,
        anchor.align,
        s,
        (12.0 * k).max(9.0),
        None,
        col,
        max_w,
    );
}

/// Хаб: плюс, повёрнутый в × по раскрытию; свёрнутая — значок-статус `Hub`;
/// бейдж и прогресс хаба — всегда (живые: `live` — анимированный прогресс и
/// «подпрыгивание» бейджа).
fn paint_hub<A>(sc: &Scene<'_, '_, '_, '_, A>, hc: Pos2, hr: f32, expand: f32, live: Live) {
    let (p, st, k, fade) = (sc.painter, sc.st, sc.k, sc.fade);
    let hub = sc.inp.hub;
    let hot = sc.inp.enabled && sc.inp.hovered == Some(TargetKey::Hub);
    let bg = mul(
        if hot { st.node_bg_hover } else { st.node_bg },
        st.fill_opacity * fade,
    );
    fill_shape(p, Shape::Circle { c: hc, r: hr }, bg, mul(st.line, fade));
    if sc.inp.focus == Some(TargetKey::Hub) {
        focus_outline(p, Shape::Circle { c: hc, r: hr }, mul(st.focus_ring, fade));
    }
    let e = easing::cubic_out(expand);
    let fg = mul(if hot { st.fg_hover } else { st.fg }, fade);
    if let Some(g) = &hub.glyph {
        let ga = (1.0 - 2.0 * e).max(0.0);
        if ga > 0.0 {
            icon(p, hc, Some(g), "", st.icon_size, mul(fg, ga));
        }
    }
    let pa = if hub.glyph.is_some() {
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
            p.line_segment([hc - v, hc + v], s);
        }
    }
    if let Some(v) = live.ring {
        progress_ring(p, hc, hr, v, k, mul(st.accent, fade));
    }
    if let Some(b) = hub.badge {
        let u = k * live::bump_scale(live.bump, BUMP_AMP);
        badge(p, hc, hr, b, st, u, fade);
    }
}

/// Чипы раскрытого узла (вылет от родителя) и закрывающиеся (обратная
/// ступенька на месте).
fn paint_chips<A>(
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
        .map_or(sc.center, |s| circle_of(s.shape).0);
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
        chip(sc, *shape, parent_c, p, ch.flags, cs, data);
    }
    let closing = engine.closing_chips();
    let mc = closing.len();
    for (j, cc) in closing.iter().enumerate() {
        let p = anim::stagger(1.0 - t.chips, j, mc, t.chip_per);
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
fn ring_of<A>(d: &NodeData<'_, A>) -> Option<f32> {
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

/// Чип: пилюля, вылетающая из `from` к своей форме с перелётом; прижата к
/// квадрату на каждом кадре (перелёт не выносит чип за край).
///
/// Содержимое по данным ребёнка (то же, что у узла, в форме пилюли): значок
/// (`glyph`) слева, отметка переключателя слева, у шага — значение с «−» и
/// «+» у краёв, у индикатора — значение «NN %» вместо подписи и полоса доли
/// по нижнему краю, у прогресса — такая же полоса (удержание её
/// перекрывает), бейдж — в правом верхнем углу пилюли.
fn chip<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    shape: Shape,
    from: Pos2,
    p: f32,
    f: Flags,
    cs: ChipState,
    data: Option<&NodeData<'_, A>>,
) {
    let (st, k) = (sc.st, sc.k);
    let (hot, focused) = (cs.hot, cs.focused);
    let Shape::Pill { rect, r } = shape else {
        return;
    };
    if p <= 0.0 {
        return;
    }
    let q = anim::spring_overshoot(p);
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
        icon(sc.painter, left, Some(g), "", isz, mul(fg, a));
        max_w -= rect.height() * 0.5;
        label_c.x += rect.height() * 0.25;
    }
    if let Some(&NodeKind::Stepper { value, step, .. }) = kind {
        // Шаг-чип: значение, «−» и «+» у краёв (половины пилюли).
        let s = value.map_or_else(
            || TEXT_NO_VALUE.to_owned(),
            |v| controls::format_value(v, step),
        );
        let inset = rect.height() * 0.5;
        text(
            sc.painter,
            rect.center(),
            Align2::CENTER_CENTER,
            &s,
            size_pt,
            None,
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
            text(
                sc.painter,
                at,
                Align2::CENTER_CENTER,
                sign,
                size_pt,
                None,
                dim,
                inf,
            );
        }
    } else if let Some(&NodeKind::Gauge { .. }) = kind {
        // Индикатор-чип: значение вместо подписи (подпись — в строке
        // состояния при наведении).
        let s = cs.live.ring.map_or_else(
            || TEXT_NO_VALUE.to_owned(),
            |v| format!("{:.0} %", v.clamp(0.0, 1.0) * 100.0),
        );
        text(
            sc.painter,
            label_c,
            Align2::CENTER_CENTER,
            &s,
            size_pt,
            None,
            mul(fg, a),
            max_w,
        );
    } else {
        let label = data.map_or("", |d| d.label());
        text(
            sc.painter,
            label_c,
            Align2::CENTER_CENTER,
            label,
            size_pt,
            None,
            mul(fg, a),
            max_w,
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
        let ub = u * live::bump_scale(cs.live.bump, BUMP_AMP);
        let end = egui::pos2(rect.right() - rad, rect.center().y);
        badge(sc.painter, end, rad, b, st, ub, a);
    }
}

/// Полуширина полосы строки состояния для проверки столкновения с чипами
/// (pt при 480; типичная подпись, а не вся ширина квадрата).
const STATUS_HALF_W: f32 = 80.0;

/// Чипы (итоговые формы) заходят в полосу строки состояния внизу квадрата.
fn status_hits_chips<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    chips: &[Shape],
    small: f32,
    big: f32,
) -> bool {
    let (k, sq) = (sc.k, sc.inp.square);
    if sc.frame.chips.is_empty() || !sq.is_finite() {
        return false;
    }
    let bottom = sq.bottom() - 12.0 * k;
    let h = big * 1.3 + small * 1.3 + 2.0 * k;
    let half = STATUS_HALF_W * k;
    let band = Rect::from_min_max(
        egui::pos2(sc.center.x - half, bottom - h),
        egui::pos2(sc.center.x + half, bottom),
    );
    chips.iter().any(|s| s.bounds().intersects(band))
}

/// Строка состояния внизу квадрата (название и живая часть); если её
/// закрывают чипы нижнего узла — вверху квадрата.
fn paint_status<A>(sc: &Scene<'_, '_, '_, '_, A>, chips: &[Shape], expand: f32) {
    let (p, st, k, sq) = (sc.painter, sc.st, sc.k, sc.inp.square);
    let focus = sc
        .inp
        .hovered
        .or(sc.inp.focus)
        .and_then(|key| sc.frame.resolve_key(key));
    let s = status(sc.radial, sc.frame, focus);
    let title = match s.title {
        StatusTitle::Label(l) => l,
        StatusTitle::More { .. } => TEXT_MORE,
        StatusTitle::BackToStart { .. } => TEXT_BACK,
        StatusTitle::None => TEXT_PICK,
    };
    let live = live_text(&s.live, s.title, s.hint);
    let a = expand * sc.fade;
    let max_w = sq.width() - 2.0 * EDGE * k;
    let small = (12.0 * k).max(9.0);
    let big = (14.0 * k).max(10.0);
    let tiny = sc.inp.class == Class::Tiny;
    if status_hits_chips(sc, chips, small, big) {
        // Чипы нижнего узла легли на строку состояния — она уходит наверх
        // квадрата (сверху в этот момент свободно: чипы — у одного узла).
        let top = sq.top() + 12.0 * k;
        let top = if top.is_finite() { top } else { 0.0 };
        let r = text(
            p,
            egui::pos2(sc.center.x, top),
            Align2::CENTER_TOP,
            title,
            big,
            None,
            mul(st.fg, a),
            max_w,
        );
        if !tiny {
            let y = if r.is_positive() {
                r.bottom() + 2.0 * k
            } else {
                top + big * 1.3 + 2.0 * k
            };
            text(
                p,
                egui::pos2(sc.center.x, y),
                Align2::CENTER_TOP,
                &live,
                small,
                None,
                mul(st.fg_dim, a),
                max_w,
            );
        }
        return;
    }
    let bottom = sq.bottom() - 12.0 * k;
    let bottom = if bottom.is_finite() { bottom } else { 0.0 };
    let base = egui::pos2(sc.center.x, bottom);
    let title_bottom = if tiny {
        bottom
    } else {
        let dim = mul(st.fg_dim, a);
        let r = text(
            p,
            base,
            Align2::CENTER_BOTTOM,
            &live,
            small,
            None,
            dim,
            max_w,
        );
        // Высота строки — по шрифту, даже если живой части нет.
        if r.is_positive() {
            r.top() - 2.0 * k
        } else {
            bottom - small * 1.3 - 2.0 * k
        }
    };
    let pos = egui::pos2(sc.center.x, title_bottom);
    text(
        p,
        pos,
        Align2::CENTER_BOTTOM,
        title,
        big,
        None,
        mul(st.fg, a),
        max_w,
    );
}

/// Живая часть строки состояния.
fn live_text(live: &StatusLive, title: StatusTitle<'_>, hint: Option<&str>) -> String {
    match *live {
        StatusLive::NothingFound => TEXT_NOTHING.to_owned(),
        StatusLive::Toggle(on) => (if on { TEXT_ON } else { TEXT_OFF }).to_owned(),
        StatusLive::Value {
            value: Some(v),
            step,
        } => controls::format_value(v, step),
        StatusLive::Gauge(Some(v)) | StatusLive::Progress(v) => format!("{:.0} %", v * 100.0),
        StatusLive::Value { value: None, .. } | StatusLive::Gauge(None) => TEXT_NO_VALUE.to_owned(),
        StatusLive::None => match (hint, title) {
            (Some(h), _) => h.to_owned(),
            (None, StatusTitle::None) => TEXT_PICK_HINT.to_owned(),
            (None, StatusTitle::More { matches } | StatusTitle::BackToStart { matches })
                if matches > 0 =>
            {
                format!("{TEXT_MATCHES_ELSEWHERE}{matches}")
            }
            _ => String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::Shape as EShape;
    use egui::pos2;
    use egui_test_rig::Rig;

    /// Контур фокуса — 1 px целиком внутри формы: круг, пилюля, шестигранник.
    #[test]
    fn focus_outline_is_inside_shape() {
        let c = pos2(50.0, 50.0);
        let pill = Rect::from_min_size(pos2(0.0, 0.0), vec2(78.0, 26.0));
        let out = Rig::new([200.0, 200.0]).frame(vec![], |ui| {
            let p = ui.painter();
            focus_outline(p, Shape::Circle { c, r: 20.0 }, Color32::RED);
            focus_outline(
                p,
                Shape::Pill {
                    rect: pill,
                    r: 13.0,
                },
                Color32::RED,
            );
            focus_outline(p, Shape::Hex { c, s: 20.0 }, Color32::RED);
        });
        let shapes = out.flat();
        let circle = shapes
            .iter()
            .find_map(|s| match s {
                EShape::Circle(cs) => Some(*cs),
                _ => None,
            })
            .expect("круг");
        assert!((circle.radius + circle.stroke.width * 0.5 - 20.0).abs() < 1e-4);
        assert_eq!(circle.fill, Color32::TRANSPARENT);
        let rect = out.rects().into_iter().next().expect("пилюля");
        assert_eq!(rect.stroke_kind, StrokeKind::Inside);
        assert_eq!(rect.rect, pill);
        let hex = out.paths().into_iter().next().expect("шестигранник");
        // Внешний край штриха у ребра = апофема вершин + 0,5 = апофема формы.
        let cos30 = 30.0_f32.to_radians().cos();
        let s_in = (hex.points[0] - c).length();
        assert!((s_in * cos30 + 0.5 - 20.0 * cos30).abs() < 1e-3);
    }
}
