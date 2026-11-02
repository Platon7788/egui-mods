//! Рисование панели (спека §7.1, §7.2, §7.5, §7.10, §9.1): подложка (по
//! выбору), трек и прорисовывающееся кольцо, комета, узлы (значок, бейдж,
//! кольцо прогресса; у шага — значение со знаками «−»/«+» по половинам, у
//! переключателя — отметка внутри формы, у удерживаемого — кольцо удержания
//! внутри кольца прогресса), подписи, хаб; чипы — [`chip`], строка
//! состояния — [`status`], тексты и их кэш — [`text`].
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
//!   (`anim::stagger` + пружина `anim::spring_overshoot_with`) и хаб берут
//!   свою долю из него;
//! - смена страницы — свой прогресс 0 → 1 (сброс с нулевым временем при
//!   смене `page`): узлы новой страницы вылетают той же ступенькой, кольцо и
//!   хаб не трогаются;
//! - чипы — два значения: открытие раскрытого (0 → 1, с нуля при каждой
//!   смене раскрытого узла) и закрытие прошлого (с той доли, что успели
//!   показать, → 0). Смена посреди анимации не дёргает ни те, ни другие;
//! - комета — параметр 0 → 1 с `cubic_in_out` между углами «откуда» и
//!   «куда» (кратчайшая дуга, `anim::accumulate_angle`); смена цели посреди
//!   пути продолжает с текущего положения; когда выбранного нет на
//!   странице — гаснет на месте и появляется снова;
//! - живые значения (`engine::live`) — кольцо прогресса/индикатора и статус
//!   хаба развёртываются к новому значению с постоянной скоростью
//!   (длительность — по величине изменения, `live::fill_secs`), бейдж
//!   «подпрыгивает» одним затухающим значением; только при смене данных.
//!
//! Пружина ослабевает на коротких анимациях (скорость ×5): перелёт за 1–2
//! кадра читается как рывок (`anim::spring_strength`).
//!
//! `.animate(false)` и нулевой `anim_secs` передают нулевое время — итоговое
//! состояние рисуется в том же кадре.

mod chip;
mod hex;
mod status;
mod text;

use egui::emath::easing;
use egui::epaint::{CircleShape, PathShape};
use egui::{Color32, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};

use crate::anim;
use crate::arrange::{BASE_DIAMETER, Slot};
use crate::engine::Engine;
use crate::engine::frame::{Flags, Frame, Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Class, Shape};
use crate::model::{Badge, Hub, Labels, NodeData, NodeKind, Radial, RadialId, Selection};
use crate::style::RadialStyle;
use crate::view::ViewKind;

use text::{TextCache, TextCell, icon, stepper_face};

/// Доли длительностей от `anim_secs` (макет: узлы 0,55 с, кольцо 0,9 с,
/// комета 0,8 с, чипы 0,45 с; задержка чипов 45 мс при 40 мс у узлов).
const RING_K: f32 = 0.9 / 0.55;
const COMET_K: f32 = 0.8 / 0.55;
const CHIP_K: f32 = 0.45 / 0.55;
const CHIP_STAGGER_K: f32 = 45.0 / 40.0;
/// Ступенька вылета сот поля — доля ступеньки узлов (макет `V.field`: 14 мс
/// на клетку при 40 мс у орбиты).
const FIELD_STAGGER_K: f32 = 14.0 / 40.0;
/// Живые значения: «подпрыгивание» бейджа 0,35 с при 0,55 с у узлов;
/// развёртка кольца — по величине изменения (`live::fill_secs`, полный круг
/// `live::FILL_FULL_K · anim_secs`).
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
/// Свободный слот сот (R10): строка состояния и подпись AccessKit.
pub(crate) const TEXT_FREE_SLOT: &str = "Свободный слот";

/// Комета: угол «откуда» и «куда» (накопленные, градусы) текущего перелёта.
#[derive(Clone, Copy, Debug)]
struct Comet {
    from: f32,
    to: f32,
}

impl Comet {
    /// Угол при доле перелёта `k` (одна функция времени — `cubic_in_out`).
    fn at(self, k: f32) -> f32 {
        self.from + (self.to - self.from) * easing::cubic_in_out(k.clamp(0.0, 1.0))
    }
}

/// Память рисования экземпляра (внутри записи экземпляра в `Memory`).
#[derive(Clone, Debug, Default)]
pub(crate) struct PaintMemory {
    /// Раскрытый узел, для которого запущено открытие чипов.
    chip_parent: Option<RadialId>,
    /// Узел, чьи чипы закрываются (повторное раскрытие продолжает с их доли).
    closing_parent: Option<RadialId>,
    /// Доля открытия чипов, показанная в прошлом кадре.
    chip_shown: f32,
    /// Страница, для которой запущен вылет узлов.
    page: Option<usize>,
    /// Перелёт кометы.
    comet: Option<Comet>,
    /// Комета полностью погасла в прошлом кадре (выбранного нет на странице).
    comet_hidden: bool,
    /// Живые значения: последнее увиденное у узлов и хаба.
    live: LiveMemory,
    /// Кэш галлей текстов.
    texts: TextCache,
    /// Сотовые виды: переиспользуемый путь тесселятора (R15).
    hex: hex::HexPaint,
    /// Строка состояния поля сот — вверху (гистерезис, `paint::status`).
    status_top: bool,
}

/// Вход рисования.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PaintInput<'s, 'h> {
    pub(crate) instance: Id,
    /// Стиль, уже приведённый `arrange::scaled_style` к диаметру.
    pub(crate) style: &'s RadialStyle,
    /// Стиль списка детей класса `Tiny` (масштаб 1); `None` — списка нет.
    pub(crate) list_style: Option<&'s RadialStyle>,
    pub(crate) square: Rect,
    pub(crate) class: Class,
    /// Какой вид рисуется.
    pub(crate) view: ViewKind,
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
    /// Центр лупы поля сот — указатель в координатах слоя, пока наведена
    /// клетка поля (`place::lens_pointer`); `None` — лупа гаснет.
    pub(crate) lens: Option<Pos2>,
    /// Указатель в координатах слоя, пока идёт тяга поля (`HexField::pan`):
    /// лупа на тяге гаснет (R6), а параллакс держится — поле идёт за рукой
    /// 1 : 1, без проскальзывания в начале тяги и отката после неё.
    pub(crate) pan_hold: Option<Pos2>,
    /// `HexField::lens` и `HexField::parallax` (R3, R4).
    pub(crate) lens_on: bool,
    pub(crate) parallax_on: bool,
    /// Скорость анимаций (времена стиля уже поделены на неё; время лупы —
    /// константа `LENS_SECS`, делится здесь).
    pub(crate) speed: f32,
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
// Дуги, отметки
// ---------------------------------------------------------------------------

/// Дуга радиуса `r` от `from` (градусы, −90 — верх) на `sweep` по часовой.
/// Точек — по длине дуги (не больше 65): `PathShape` владеет вектором, так
/// что одно выделение на дугу неизбежно.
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

/// Бейдж сцены (кэш текстов и стиль — из неё).
fn badge_of<A>(sc: &Scene<'_, '_, '_, '_, A>, c: Pos2, r: f32, b: Badge, k: f32, a: f32) {
    text::badge(sc.tc, sc.painter, c, r, b, sc.st, k, a);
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
    /// Кэш галлей кадра.
    tc: &'p TextCell,
    center: Pos2,
    k: f32,
    /// Множитель выключенной панели.
    fade: f32,
    /// Лупа и параллакс поля сот кадра (у других видов — нет).
    lens: hex::FieldLens,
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
    /// Вылет узлов после смены страницы (тот же масштаб, что `nodes`).
    page: f32,
    /// Сила пружины узлов (`anim::spring_strength`).
    spring: f32,
    /// Открытие чипов 0..=1 и доля одного чипа.
    chips: f32,
    chip_per: f32,
    /// Закрытие прошлых чипов (1 → 0) и доля одного чипа.
    closing: f32,
    closing_per: f32,
    /// Сила пружины чипов.
    chip_spring: f32,
}

/// Нарисовать кадр панели. Зовётся после ввода и команд (кадр движка уже
/// итоговый); заканчивает анимацию закрытия чипов (`Engine::end_closing`).
/// Возвращает долю раскрытия `0..=1` (popup по нулю перестаёт рисоваться).
/// `list` — рисовальщик слоя списка детей класса `Tiny` (`place::list`),
/// когда список показан.
pub(crate) fn paint<A>(
    ui: &Ui,
    list: Option<&Painter>,
    engine: &mut Engine,
    mem: &mut PaintMemory,
    radial: &Radial<'_, A>,
    inp: &PaintInput<'_, '_>,
) -> f32 {
    let inp = *inp;
    let painter = ui.painter();
    let tc = TextCell::new(std::mem::take(&mut mem.texts));
    tc.borrow_mut().begin(painter);
    let lens = if inp.view == ViewKind::HexField {
        hex::field_lens(ui.ctx(), &inp, &mut mem.hex, engine)
    } else {
        hex::FieldLens::NONE
    };
    let sc = Scene {
        lens,
        painter,
        st: inp.style,
        inp: &inp,
        frame: engine.frame(),
        slots: engine.slots(),
        radial,
        tc: &tc,
        center: inp.square.center(),
        k: scale_of(inp.square.width()),
        fade: if inp.enabled { 1.0 } else { PANEL_DISABLED },
    };
    let ctx = ui.ctx();
    let t = timing(ctx, &sc, engine, mem);
    let lt = live_times(&sc);
    let hub_class = inp.class == Class::Hub;
    let hexorbit = inp.view == ViewKind::HexOrbit;
    match inp.view {
        ViewKind::HexOrbit => {
            hex::paint_hexorbit(ctx, &sc, engine, &mut mem.live, &mut mem.hex, lt, t);
        }
        ViewKind::HexField => {
            hex::paint_hexfield(ctx, &sc, engine, &mut mem.live, &mut mem.hex, lt, t);
        }
        ViewKind::Orbit if !hub_class && t.expand > 0.0 => {
            paint_ring(&sc, t);
            paint_comet(ctx, &sc, mem, t);
            paint_nodes(ctx, &sc, &mut mem.live, lt, t);
        }
        ViewKind::Orbit => {}
    }
    if let Shape::Circle { c, r } = engine.decor().hub
        && inp.view == ViewKind::Orbit
    {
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
        match (engine.list(), list) {
            (Some(l), Some(lp)) if !sc.frame.collapsed => {
                chip::paint_list(ctx, &sc, lp, l, engine, &mut mem.live, lt, t);
            }
            // Список свёрнутой панели не рисуется.
            (Some(_), _) => {}
            (None, _) => chip::paint_chips(ctx, &sc, engine, &mut mem.live, lt, t),
        }
        // У `HexOrbit` строки состояния нет: название и подсказка — в
        // карточке хаба (R2).
        if !sc.frame.collapsed && t.expand > 0.0 && !hexorbit {
            // Список — в своём слое, строку состояния он не закрывает.
            let chips = if engine.list().is_some() {
                &[][..]
            } else {
                engine.chip_shapes()
            };
            status::paint_status(
                &sc,
                chips,
                engine.placeholders(),
                &mut mem.status_top,
                t.expand,
            );
        }
    }
    mem.texts = tc.into_inner();
    let closing_done = t.closing <= 0.0 && !engine.closing_chips().is_empty();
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

/// Начать значение анимации `id` с `from` (нулевое время — без кадра) и
/// вести к `to` за `secs`. Возвращает текущее значение (`from`).
fn restart(ctx: &egui::Context, id: Id, from: f32, to: f32, secs: f32) -> f32 {
    let _ = ctx.animate_value_with_time(id, from, 0.0);
    ctx.animate_value_with_time(id, to, secs)
}

/// Доли анимаций: раскрытие (одно значение), смена страницы, чипы
/// (открытие и закрытие — свои значения).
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
    // Поле сот — до 37 сот: ступенька короче (макет: 14 мс против 35–40).
    let stagger = st.stagger_ms
        * if inp.view == ViewKind::HexField {
            FIELD_STAGGER_K
        } else {
            1.0
        };
    let node_span = a + stagger * 0.001 * n.saturating_sub(1) as f32;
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

    // Смена страницы: узлы новой страницы вылетают заново той же ступенькой.
    let page_id = inp.instance.with("egui-radial.page");
    let page = if mem.page.is_some_and(|p| p != frame.page) {
        restart(ctx, page_id, 0.0, 1.0, secs(node_span))
    } else {
        ctx.animate_value_with_time(page_id, 1.0, secs(node_span))
    };
    mem.page = Some(frame.page);

    // Чипы: открытие раскрытого и закрытие прошлого — свои значения.
    let chip_secs = a * CHIP_K;
    let span =
        |m: usize| chip_secs + st.stagger_ms * 0.001 * CHIP_STAGGER_K * m.saturating_sub(1) as f32;
    // У списка анимируются только видимые строки (длинный список не тянет
    // открытие на секунды).
    let open_span = span(engine.list().map_or(frame.chips.len(), |l| {
        frame.chips.len().min(chip::visible_rows(l))
    }));
    let close_span = span(engine.closing_chips().len());
    let open_id = inp.instance.with("egui-radial.chips");
    let close_id = inp.instance.with("egui-radial.chips.close");
    let mut closing = ctx.animate_value_with_time(close_id, 0.0, secs(close_span));
    let chips = if frame.open == mem.chip_parent {
        // Ничего не раскрыто — значение стоит в нуле (кадров не просит).
        let to = if frame.open.is_some() { 1.0 } else { 0.0 };
        ctx.animate_value_with_time(open_id, to, secs(open_span))
    } else {
        // Повторное раскрытие закрывающегося узла продолжает с его доли;
        // иначе новые чипы — с нуля (не с «зеркала» прошлых).
        let reopen = frame.open.is_some() && frame.open == mem.closing_parent;
        let start = if reopen { closing } else { 0.0 };
        // Прошлые чипы закрываются с той доли, что успели показать; список
        // класса `Tiny` закрывается сразу (закрывающихся нет) — без пустой
        // анимации и её кадров.
        let from = if mem.chip_parent.is_some() && !engine.closing_chips().is_empty() {
            mem.chip_shown
        } else {
            0.0
        };
        closing = restart(ctx, close_id, from, 0.0, secs(close_span));
        mem.closing_parent = mem.chip_parent;
        mem.chip_parent = frame.open;
        if frame.open.is_some() {
            restart(ctx, open_id, start, 1.0, secs(open_span))
        } else {
            // Раскрывать нечего — без анимации (и её кадров).
            restart(ctx, open_id, 0.0, 0.0, 0.0)
        }
    };
    mem.chip_shown = if frame.open.is_some() { chips } else { 0.0 };

    Timing {
        expand,
        ring: easing::cubic_out((tt / ring_secs).clamp(0.0, 1.0)),
        nodes: (tt / node_span).clamp(0.0, 1.0),
        per: a / node_span,
        page,
        spring: anim::spring_strength(a),
        chips,
        chip_per: chip_secs / open_span,
        closing,
        closing_per: chip_secs / close_span,
        chip_spring: anim::spring_strength(chip_secs),
    }
}

/// Длительности живых значений (нулевые без анимации).
fn live_times<A>(sc: &Scene<'_, '_, '_, '_, A>) -> LiveTimes {
    let a = if sc.inp.animate { sc.st.anim_secs } else { 0.0 };
    LiveTimes {
        ring: a * live::FILL_FULL_K,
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

/// Комета к выбранному (`Selection::Persistent`; выбран ребёнок — к
/// родителю). Едет по кольцу одной функцией времени (`cubic_in_out`) от
/// текущего положения; выбранного нет на странице — гаснет на месте.
fn paint_comet<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    mem: &mut PaintMemory,
    t: Timing,
) {
    if sc.inp.selection != Selection::Persistent {
        return;
    }
    let target = sc
        .frame
        .items
        .iter()
        .zip(sc.slots)
        .find(|(it, _)| it.flags.selected || it.flags.child_selected)
        .map(|(_, s)| s.angle);
    let st = sc.st;
    let secs = |s: f32| if sc.inp.animate { s } else { 0.0 };
    let cid = sc.inp.instance.with("egui-radial.comet");
    // Гаснет и появляется плавно только при смене страницы (идёт её
    // вылет); первый выбор и снятие выбора — сразу, как раньше.
    let fade_secs = if t.page < 1.0 { st.anim_secs } else { 0.0 };
    let vis = ctx.animate_bool_with_time(cid.with("vis"), target.is_some(), secs(fade_secs));
    let move_secs = secs(st.anim_secs * COMET_K);
    if let Some(target) = target {
        match mem.comet {
            // Первое появление или возвращение погасшей — сразу на месте.
            None => {
                mem.comet = Some(Comet {
                    from: target,
                    to: target,
                });
                let _ = ctx.animate_value_with_time(cid, 1.0, 0.0);
            }
            Some(_) if mem.comet_hidden => {
                mem.comet = Some(Comet {
                    from: target,
                    to: target,
                });
                let _ = ctx.animate_value_with_time(cid, 1.0, 0.0);
            }
            Some(c) if anim::shortest_angle_delta(c.to, target).abs() >= 1e-3 => {
                // Новая цель: перелёт с текущего положения.
                let cur = c.at(ctx.animate_value_with_time(cid, 1.0, move_secs));
                mem.comet = Some(Comet {
                    from: cur,
                    to: anim::accumulate_angle(cur, target),
                });
                let _ = ctx.animate_value_with_time(cid, 0.0, 0.0);
            }
            Some(_) => {}
        }
    }
    mem.comet_hidden = vis <= 0.0;
    let Some(c) = mem.comet else {
        return;
    };
    if vis <= 0.0 {
        return;
    }
    let k_move = ctx.animate_value_with_time(cid, 1.0, move_secs);
    let mut v = c.at(k_move);
    if k_move >= 1.0 && !(0.0..360.0).contains(&c.to) {
        // Комета стоит: вернуть угол в [0, 360) (видимый тот же).
        let norm = anim::normalize_accumulated(c.to);
        mem.comet = Some(Comet {
            from: norm,
            to: norm,
        });
        v = norm;
    }
    let (center, k) = (sc.center, sc.k);
    let pos = geom::polar(center.x, center.y, st.ring_radius, v);
    let a = t.ring * sc.fade * vis;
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
        // Раскрытие и вылет после смены страницы — одна ступенька; узел
        // берёт меньшую из двух долей. Смена страницы двигает узел от центра
        // и проявляет его, но не масштабирует: значок и бейдж своего размера
        // («подпрыгивание» бейджа остаётся признаком смены данных).
        let p_open = anim::stagger(t.nodes, i, n, t.per);
        let p = p_open.min(anim::stagger(t.page, i, n, t.per));
        if p <= 0.0 {
            continue;
        }
        // Свободные слоты — заглушки сотовых видов, не узлы кольца.
        if matches!(item.kind, ItemKind::Free { .. }) {
            continue;
        }
        let key = item.key();
        let f = item.flags;
        let on = matches!(item.kind, ItemKind::Nav { .. }) || f.enabled;
        let q = anim::spring_overshoot_with(p, t.spring);
        let scale =
            NODE_SCALE0 + (1.0 - NODE_SCALE0) * anim::spring_overshoot_with(p_open, t.spring);
        let (c, _) = circle_of(slot.shape);
        let data = match item.kind {
            ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
            ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
        };
        let live = match data {
            Some(d) => lm.see(
                ctx,
                sc.inp.instance,
                LiveKey::Node(d.id()),
                chip::ring_of(d),
                d.badge(),
                lt,
            ),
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
                badge_of(sc, pos, rr, Badge::Count(count), u, a);
            }
        }
        // Не рисуется кольцом (см. `paint_nodes`).
        ItemKind::Free { .. } => {}
        ItemKind::Node { .. } => {
            let Some(d) = np.data else {
                return;
            };
            match *d.kind() {
                NodeKind::Stepper { value, step, .. } => {
                    let dim = mul(st.fg_dim, a);
                    stepper_face(sc.tc, p, pos, rr, (value, step), u, (fg, dim), 1.0);
                }
                _ => icon(
                    sc.tc,
                    p,
                    pos,
                    d.glyph(),
                    d.label(),
                    st.icon_size * np.scale,
                    fg,
                ),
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
                badge_of(sc, pos, rr, b, u, a);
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
        (ItemKind::Free { .. }, _) => TEXT_FREE_SLOT,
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
    text::text(
        sc.tc,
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
            icon(sc.tc, p, hc, Some(g), "", st.icon_size, mul(fg, ga));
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
        badge_of(sc, hc, hr, b, u, fade);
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
