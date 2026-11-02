//! Показанная геометрия (A1, спека §7.9): **один** вычислитель анимации
//! раскрытия, вылета страницы и вылета/закрытия чипов — для рисования,
//! регистрации виджетов, разрешения нажатия, удержания и AccessKit.
//!
//! - [`timing`] — доли анимаций кадра из `animate_*` контекста (раскрытие —
//!   `animate_bool`, страница — своё значение с перезапуском при смене
//!   страницы; открытие чипов — локальный переход `anim::Tween`, A2).
//!   Кадр размещения зовёт её дважды:
//!   до регистрации (кадр движка до команд указателя) и в рисовании (после
//!   них); перезапуск, уже сделанный в этом проходе, второй вызов не
//!   повторяет и значение не перечитывает — оба вызова видят одно время.
//! - [`slot_pose`] / [`chip_pose`] — чистые функции позы цели: форма
//!   попадания в полёте (центр по пружине `q(u) = 1 + 3(u−1)³ + 2(u−1)²`,
//!   масштаб `0,2 + 0,8·q` у узла), доля появления `p`. Цель **показана**,
//!   пока `p > 0` (полупрозрачная видимая — тоже: она поглощает ввод);
//!   нулевая — не видна и указателю не цель.
//! - [`ChipFx`] — переходы чипов по ключу (A2): уходящий гаснет на месте с
//!   показанной в момент перехвата позы, вернувшийся ключ — та же запись,
//!   не больше [`MAX_EXITS`] уходящих.
//! - [`Presentation`] — позы целей кадра (буфер движка, без выделений в
//!   простое); [`Seen`] — снимок показанного изображения прошлого прохода
//!   (ключ цели и форма): по нему разрешаются нажатие, наведение и удержание
//!   — по тому, что пользователь видел, когда нажимал (egui тоже решает
//!   попадание по прямоугольникам прошлого прохода). Исчезнувшая цель не
//!   становится соседом: снимок хранит ключи, а модель принимает ключ
//!   отдельно (`Frame::resolve_key`).

use egui::emath::easing;
use egui::{Id, Pos2, Rect, Vec2};

use crate::anim;
use crate::arrange::{LIST_ROW_GAP, LIST_ROW_H, ListLayout};
use crate::engine::frame::{Flags, Frame, TargetKey};
use crate::geom::{self, Class, Shape};
use crate::model::RadialId;
use crate::style::RadialStyle;
use crate::view::ViewKind;

/// Доли длительностей от `anim_secs` (макет: узлы 0,55 с, кольцо 0,9 с,
/// чипы 0,45 с; задержка чипов 45 мс при 40 мс у узлов).
const RING_K: f32 = 0.9 / 0.55;
const CHIP_K: f32 = 0.45 / 0.55;
const CHIP_STAGGER_K: f32 = 45.0 / 40.0;
/// Гашение уходящего (и возврат вернувшегося) чипа — 0,18 с при 0,55 с у
/// узлов (A2; параметр вида, не измеренный оптимум).
const EXIT_K: f32 = 0.18 / 0.55;
/// Непрозрачность чипа по доле появления: `min(1, 2,5·p)`.
pub(crate) const CHIP_ALPHA_K: f32 = 2.5;
/// Наибольшее число одновременно уходящих чипов экземпляра (A2): при
/// переполнении старейшие уходы завершаются досрочно.
pub(crate) const MAX_EXITS: usize = 64;
/// Ступенька вылета сот поля — доля ступеньки узлов (макет `V.field`: 14 мс
/// на клетку при 40 мс у орбиты).
const FIELD_STAGGER_K: f32 = 14.0 / 40.0;
/// Начальный масштаб вылетающего узла / чипа.
pub(crate) const NODE_SCALE0: f32 = 0.2;
pub(crate) const CHIP_SCALE0: f32 = 0.4;
/// Отступ чипа от края квадрата при прижиме в полёте, pt.
const CHIP_CLAMP_MARGIN: f32 = 2.0;

/// Доли анимаций кадра.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    /// Раскрытие 0..=1 (линейно).
    pub(crate) expand: f32,
    /// Прорисовка кольца (`cubic_out`).
    pub(crate) ring: f32,
    /// Общий прогресс узлов для `stagger`, доля одного узла.
    pub(crate) nodes: f32,
    pub(crate) per: f32,
    /// Вылет узлов после смены страницы (тот же масштаб, что `nodes`).
    pub(crate) page: f32,
    /// Сила пружины узлов (`anim::spring_strength`).
    pub(crate) spring: f32,
    /// Открытие чипов 0..=1 и доля одного чипа.
    pub(crate) chips: f32,
    pub(crate) chip_per: f32,
    /// Сила пружины чипов.
    pub(crate) chip_spring: f32,
    /// Значение перехода чипов, действовавшего до этого вызова, в момент
    /// [`Self::now`] (по его длительности): поза уходящих чипов в момент
    /// перехвата (A2). Без смены раскрытого — то же, что `chips`.
    pub(crate) depart: f32,
    /// Время кадра (`InputState::time`).
    pub(crate) now: f64,
    /// Гашение уходящего и возврат вернувшегося чипа, с (`0` — без
    /// анимации: сразу).
    pub(crate) exit_secs: f32,
}

impl Timing {
    /// Все анимации у цели (раскрыто, страница и чипы показаны) — тесты
    /// регистрации без рисования.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn settled() -> Self {
        Self {
            expand: 1.0,
            ring: 1.0,
            nodes: 1.0,
            per: 1.0,
            page: 1.0,
            spring: 1.0,
            chips: 1.0,
            chip_per: 1.0,
            chip_spring: 1.0,
            depart: 1.0,
            now: 0.0,
            exit_secs: 0.0,
        }
    }
}

/// Вход [`timing`] (то, что известно до регистрации).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TimingInput<'s> {
    pub(crate) instance: Id,
    /// Стиль под диаметр, времена уже поделены на скорость.
    pub(crate) style: &'s RadialStyle,
    pub(crate) view: ViewKind,
    pub(crate) class: Class,
    pub(crate) animate: bool,
    /// Цель раскрытия вместо `!collapsed` (popup: `open`).
    pub(crate) expand: Option<bool>,
}

/// Память анимаций экземпляра (в памяти рисования).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TimingMemory {
    /// Раскрытый узел, для которого запущено открытие чипов.
    chip_parent: Option<RadialId>,
    /// Открытие чипов раскрытого узла (A2: локальный переход — значение
    /// прежнего перехода нужно в момент перехвата) и его длительность в
    /// прошлом вызове.
    chips: anim::Tween,
    chips_secs: f32,
    /// Страница, для которой запущен вылет узлов.
    page: Option<usize>,
    /// Значения, уже прочитанные (или перезапущенные) в этом проходе.
    /// Повторный вызов в том же проходе берёт их, а не перечитывает анимацию:
    /// `animate_value` сразу после перезапуска дал бы долю на полкадра
    /// дальше — раскладка регистрации и рисования разошлись бы; перезапуск
    /// по смене страницы делается и поверх них.
    restarts: Restarts,
}

#[derive(Clone, Copy, Debug, Default)]
struct Restarts {
    pass: u64,
    /// Цель и доля раскрытия, прочитанные в этом проходе.
    expand: Option<(bool, f32)>,
    page: Option<f32>,
}

/// `Id` анимации раскрытия экземпляра (popup сбрасывает её при открытии).
#[must_use]
pub(crate) fn expand_id(instance: Id) -> Id {
    instance.with("egui-radial.expand")
}

/// Начать значение анимации `id` с `from` (нулевое время — без кадра) и
/// вести к `to` за `secs`. Возвращает текущее значение.
fn restart(ctx: &egui::Context, id: Id, from: f32, to: f32, secs: f32) -> f32 {
    let _ = ctx.animate_value_with_time(id, from, 0.0);
    ctx.animate_value_with_time(id, to, secs)
}

/// Строк списка, видимых одновременно (с частично видимыми по краям).
#[must_use]
pub(crate) fn visible_rows(l: &ListLayout) -> usize {
    // Допуск: видимая часть ровно в N строк (строки вплотную) не должна
    // давать N + 1 от погрешности деления.
    let v = (l.viewport.height().max(0.0) / (LIST_ROW_H + LIST_ROW_GAP) - 1e-3).ceil();
    (v as usize).saturating_add(1).max(1)
}

/// Доли анимаций кадра: раскрытие (одно значение), смена страницы,
/// открытие чипов. `slots` — число мест раскладки, `list` — список детей
/// класса `Tiny`.
pub(crate) fn timing(
    ctx: &egui::Context,
    inp: &TimingInput<'_>,
    frame: &Frame,
    slots: usize,
    list: Option<&ListLayout>,
    mem: &mut TimingMemory,
) -> Timing {
    let st = inp.style;
    let pass = ctx.cumulative_pass_nr();
    if mem.restarts.pass != pass {
        mem.restarts = Restarts {
            pass,
            ..Restarts::default()
        };
    }
    let secs = |s: f32| if inp.animate { s } else { 0.0 };
    let n = frame.items.len().min(slots);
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
    let target = inp.expand.unwrap_or(!frame.collapsed);
    let expand = match mem.restarts.expand {
        _ if inp.class == Class::Hub => 0.0,
        // Уже прочитано в этом проходе с той же целью: `animate_bool` второй
        // раз не зовётся — в первом проходе экземпляра повторный вызов просит
        // лишний кадр (измерено: `idle_after_expand_animation_finishes`), а
        // значение за нулевое время то же.
        Some((t, v)) if t == target => v,
        // Цель сменила команда указателя этого прохода: при анимации значение
        // за нулевое время то же (ход начнётся со следующего прохода), без
        // анимации — сразу цель (итог в том же кадре).
        _ => {
            let v = ctx.animate_bool_with_time(expand_id(inp.instance), target, secs(total));
            mem.restarts.expand = Some((target, v));
            v
        }
    };
    let tt = expand * total;

    // Смена страницы: узлы новой страницы вылетают заново той же ступенькой.
    let page_id = inp.instance.with("egui-radial.page");
    let page = if mem.page.is_some_and(|p| p != frame.page) {
        let v = restart(ctx, page_id, 0.0, 1.0, secs(node_span));
        mem.restarts.page = Some(v);
        v
    } else if let Some(v) = mem.restarts.page {
        v
    } else {
        let v = ctx.animate_value_with_time(page_id, 1.0, secs(node_span));
        mem.restarts.page = Some(v);
        v
    };
    mem.page = Some(frame.page);

    // Чипы: открытие раскрытого и закрытие прошлого — свои значения.
    let chip_secs = a * CHIP_K;
    let span =
        |m: usize| chip_secs + st.stagger_ms * 0.001 * CHIP_STAGGER_K * m.saturating_sub(1) as f32;
    // У списка анимируются только видимые строки (длинный список не тянет
    // открытие на секунды).
    let open_span = span(list.map_or(frame.chips.len(), |l| {
        frame.chips.len().min(visible_rows(l))
    }));
    let open_secs = secs(open_span);
    let (now, pdt) = ctx.input(|i| (i.time, i.predicted_dt));
    // Значение прежнего перехода в момент `now` — до перезапуска (A2).
    let depart = mem.chips.get(now, pdt, mem.chips_secs);
    if frame.open != mem.chip_parent {
        // Новый раскрытый узел — чипы с нуля; уходящие прошлые и
        // вернувшиеся ключи ведёт `ChipFx` (A2), не это значение.
        mem.chip_parent = frame.open;
        let to = if frame.open.is_some() { 1.0 } else { 0.0 };
        mem.chips.restart(0.0, to, now);
    }
    // Ничего не раскрыто — значение стоит в нуле (кадров не просит).
    let chips = mem.chips.get(now, pdt, open_secs);
    mem.chips_secs = open_secs;
    if chips != mem.chips.target() {
        ctx.request_repaint();
    }

    Timing {
        expand,
        ring: easing::cubic_out((tt / ring_secs).clamp(0.0, 1.0)),
        nodes: (tt / node_span).clamp(0.0, 1.0),
        per: a / node_span,
        page,
        spring: anim::spring_strength(a),
        chips,
        chip_per: chip_secs / open_span,
        chip_spring: anim::spring_strength(chip_secs),
        depart,
        now,
        exit_secs: secs(a * EXIT_K),
    }
}

/// Поза цели в кадре.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    /// Форма попадания в полёте (лупа и параллакс поля — только картинка,
    /// сюда не входят).
    pub(crate) shape: Shape,
    /// Доля появления `0..=1`: `0` — не показана (не рисуется и указателю не
    /// цель), иначе показана.
    pub(crate) p: f32,
    /// Пружинная доля положения (якорь подписи).
    pub(crate) q: f32,
    /// Масштаб вылета (значок, бейдж).
    pub(crate) scale: f32,
    /// Множитель непрозрачности поверх доли появления: гашение уходящего
    /// и возврат вернувшегося чипа (A2); у остальных `1`.
    pub(crate) fade: f32,
}

impl Pose {
    /// Показана (рисуется и поглощает ввод).
    #[must_use]
    pub(crate) fn shown(&self) -> bool {
        self.p > 0.0 && self.fade > 0.0
    }

    /// Непрозрачность чипа: `min(1, 2,5·p)·fade`.
    #[must_use]
    pub(crate) fn chip_alpha(&self) -> f32 {
        (self.p.max(0.0) * CHIP_ALPHA_K).min(1.0) * self.fade.max(0.0)
    }
}

/// Центр формы: у круга и соты — их центр, иначе центр ограничивающего
/// прямоугольника.
#[must_use]
pub(crate) fn center_of(shape: Shape) -> Pos2 {
    match shape {
        Shape::Circle { c, .. } | Shape::Hex { c, .. } => c,
        other => other.bounds().center(),
    }
}

/// Форма, перенесённая центром в `pos` и масштабированная на `scale`
/// (анимация вылета). Сектор не переносится (колесо — этап 4).
#[must_use]
pub(crate) fn placed(shape: Shape, pos: Pos2, scale: f32) -> Shape {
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

/// Поза места `i` из `n` с конечной формой `shape` (центр вылета —
/// `center`): раскрытие и вылет после смены страницы — одна ступенька, место
/// берёт меньшую из двух долей; смена страницы двигает узел от центра и
/// проявляет его, но не масштабирует.
#[must_use]
pub(crate) fn slot_pose(t: &Timing, i: usize, n: usize, center: Pos2, shape: Shape) -> Pose {
    let p_open = anim::stagger(t.nodes, i, n, t.per);
    let p = p_open.min(anim::stagger(t.page, i, n, t.per));
    let q = anim::spring_overshoot_with(p, t.spring);
    let scale = NODE_SCALE0 + (1.0 - NODE_SCALE0) * anim::spring_overshoot_with(p_open, t.spring);
    let c = center_of(shape);
    Pose {
        shape: placed(shape, center + (c - center) * q, scale),
        p,
        q,
        scale,
        fade: 1.0,
    }
}

/// Поза чипа: пилюля `shape` вылетает из `from` к своему месту с перелётом
/// (сила `spring`) при доле `p`; прижата к квадрату `square` на каждом кадре
/// (перелёт не выносит чип за край).
#[must_use]
pub(crate) fn chip_pose(p: f32, from: Pos2, shape: Shape, square: Rect, spring: f32) -> Pose {
    let q = anim::spring_overshoot_with(p, spring);
    let scale = CHIP_SCALE0 + (1.0 - CHIP_SCALE0) * q;
    let shape = match shape {
        Shape::Pill { rect, r } => {
            let size: Vec2 = rect.size() * scale;
            let c = from + (rect.center() - from) * q;
            let c = geom::clamp_chip(c, size, square, CHIP_CLAMP_MARGIN);
            Shape::Pill {
                rect: Rect::from_center_size(c, size),
                r: (r * scale).min(size.y * 0.5),
            }
        }
        other => other,
    };
    Pose {
        shape,
        p: p.max(0.0),
        q,
        scale,
        fade: 1.0,
    }
}

/// Строка списка детей класса `Tiny` видна в видимой части: строго
/// пересекает её (строка, лишь касающаяся края, — нет).
#[must_use]
pub(crate) fn row_visible(row: Rect, viewport: Rect) -> bool {
    row.bottom() > viewport.top() && row.top() < viewport.bottom()
}

/// Чип кадра для [`ChipFx`]: ключ, признаки, конечная форма.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChipKey {
    pub(crate) id: RadialId,
    pub(crate) flags: Flags,
    pub(crate) shape: Shape,
}

/// Переход одного чипа: снимок показанной позы и момент перехвата.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Snap {
    id: RadialId,
    flags: Flags,
    pose: Pose,
    t0: f64,
}

/// Переходы чипов по устойчивому ключу (`RadialId`, A2, спека §7.5).
///
/// - Уходящий чип (ключа нет в новом составе) — снимок **фактически
///   показанной** позы в момент перехвата (центр, размер, масштаб,
///   непрозрачность — тем же вычислителем и тем же временем, что дал бы
///   кадр без перехвата: `x_new(τ) = x_old(τ)`), затем гашение на месте
///   `α(t) = α_τ·(1 − E(v))`, `E(v) = 3v² − 2v³`, `v = (t − τ)/T_exit`.
///   Невидимый в момент перехвата (`α_τ = 0`) не заводится.
/// - Вернувшийся ключ — та же запись (без копии-призрака): от показанной
///   сейчас позы к конечной за `T_exit` по `E`; easing к уже смягчённой
///   доле повторно не применяется (поза — функция времени записи).
/// - Одновременно уходящих — не больше [`MAX_EXITS`]: при переполнении
///   старейшие уходы завершаются досрочно (предел качества анимации, не
///   точное решение: `N ≈ λ·m·T_exit`).
/// - Список детей класса `Tiny` закрывается сразу (как меню): ни уходов,
///   ни возвратов; `T_exit = 0` (`animate(false)`) — то же.
///
/// Кадры просят, пока есть хоть один переход ([`Self::active`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct ChipFx {
    /// Состав и параметры позы прошлого [`Self::update`].
    prev: Vec<ChipKey>,
    prev_from: Pos2,
    prev_per: f32,
    prev_spring: f32,
    prev_square: Option<Rect>,
    prev_list: bool,
    exits: Vec<Snap>,
    returns: Vec<Snap>,
}

/// Поза уходящего в момент `now`: на месте, непрозрачность гаснет.
fn exit_pose(e: &Snap, now: f64, secs: f32) -> Pose {
    let v = ((now - e.t0) as f32 / secs).clamp(0.0, 1.0);
    Pose {
        fade: e.pose.fade * (1.0 - anim::smoothstep(v)),
        ..e.pose
    }
}

/// Конечная поза чипа с формой `shape`.
fn settled(shape: Shape) -> Pose {
    Pose {
        shape,
        p: 1.0,
        q: 1.0,
        scale: 1.0,
        fade: 1.0,
    }
}

/// Поза между `a` и `b` при доле `e` (уже смягчённой): форма, масштаб и
/// непрозрачность — линейно.
fn blend(a: Pose, b: Pose, e: f32) -> Pose {
    let lerp = |x: f32, y: f32| x + (y - x) * e;
    let shape = match (a.shape, b.shape) {
        (Shape::Pill { rect: ra, r: rra }, Shape::Pill { rect: rb, r: rrb }) => Shape::Pill {
            rect: Rect::from_center_size(
                ra.center().lerp(rb.center(), e),
                ra.size() + (rb.size() - ra.size()) * e,
            ),
            r: lerp(rra, rrb),
        },
        (_, s) => s,
    };
    Pose {
        shape,
        p: 1.0,
        q: lerp(a.q, b.q),
        scale: lerp(a.scale, b.scale),
        fade: lerp(a.chip_alpha(), b.chip_alpha()),
    }
}

/// Поза вернувшегося в момент `now`.
fn return_pose(r: &Snap, target: Pose, now: f64, secs: f32) -> Pose {
    let u = (now - r.t0) as f32 / secs;
    blend(r.pose, target, anim::smoothstep(u))
}

impl ChipFx {
    /// Позы чипов кадра. `cur` — состав (`poses[j]` — живая поза `cur[j]`;
    /// вернувшиеся ключи получают её здесь), `from` — центр вылета, `list`
    /// — чипы — строки списка `Tiny`. Уходящие с их позами — в `exits`
    /// (старые первыми: новые рисуются выше).
    #[expect(clippy::too_many_arguments, reason = "плоские данные кадра")]
    pub(crate) fn update(
        &mut self,
        t: &Timing,
        list: bool,
        from: Pos2,
        square: Rect,
        cur: &[ChipKey],
        poses: &mut [Pose],
        exits: &mut Vec<(RadialId, Flags, Pose)>,
    ) {
        let (now, secs) = (t.now, t.exit_secs);
        if list || self.prev_list || !(secs > 0.0 && secs.is_finite()) {
            self.exits.clear();
            self.returns.clear();
        } else {
            let m = self.prev.len();
            for (j, k) in self.prev.iter().enumerate() {
                if cur.iter().any(|c| c.id == k.id) {
                    continue;
                }
                // Поза, которую кадр показал бы сейчас без перехвата.
                let pose = match self.returns.iter().find(|r| r.id == k.id) {
                    Some(r) => return_pose(r, settled(k.shape), now, secs),
                    None => chip_pose(
                        anim::stagger(t.depart, j, m, self.prev_per),
                        self.prev_from,
                        k.shape,
                        self.prev_square.unwrap_or(square),
                        self.prev_spring,
                    ),
                };
                if pose.shown() && pose.chip_alpha() > 0.0 {
                    self.exits.push(Snap {
                        id: k.id,
                        flags: k.flags,
                        pose,
                        t0: now,
                    });
                }
            }
            self.returns.retain(|r| cur.iter().any(|c| c.id == r.id));
            for c in cur {
                if let Some(i) = self.exits.iter().position(|e| e.id == c.id) {
                    let e = self.exits.remove(i);
                    let pose = exit_pose(&e, now, secs);
                    if pose.shown() {
                        self.returns.push(Snap {
                            id: c.id,
                            flags: c.flags,
                            pose,
                            t0: now,
                        });
                    }
                }
            }
            self.exits.retain(|e| ((now - e.t0) as f32) < secs);
            if self.exits.len() > MAX_EXITS {
                let over = self.exits.len() - MAX_EXITS;
                self.exits.drain(..over);
            }
        }
        // Вернувшиеся: от снимка к конечной позе; запись живёт, пока живая
        // поза не дошла до конечной (иначе — скачок к ней).
        self.returns.retain(|r| {
            let Some(j) = cur.iter().position(|c| c.id == r.id) else {
                return false;
            };
            let Some(pose) = poses.get_mut(j) else {
                return false;
            };
            let done = (now - r.t0) as f32 >= secs;
            let keep = !done || pose.p < 1.0;
            *pose = return_pose(r, settled(cur[j].shape), now, secs);
            keep
        });
        exits.clear();
        exits.extend(
            self.exits
                .iter()
                .map(|e| (e.id, e.flags, exit_pose(e, now, secs))),
        );
        self.prev.clear();
        self.prev.extend_from_slice(cur);
        self.prev_from = from;
        self.prev_per = t.chip_per;
        self.prev_spring = t.chip_spring;
        self.prev_square = Some(square);
        self.prev_list = list;
    }

    /// Идёт хоть один переход (кадры нужны).
    #[must_use]
    pub(crate) fn active(&self) -> bool {
        !self.exits.is_empty() || !self.returns.is_empty()
    }

    /// Забыть переходы (повторный показ popup: прошлые не доигрываются).
    pub(crate) fn clear(&mut self) {
        self.exits.clear();
        self.returns.clear();
        self.prev.clear();
    }
}

/// Позы целей кадра (`slots[i]` ↔ места, `chips[j]` ↔ формы чипов или
/// строки списка) и показан ли хаб и подложка списка.
#[derive(Clone, Debug, Default)]
pub(crate) struct Presentation {
    pub(crate) slots: Vec<Pose>,
    pub(crate) chips: Vec<Pose>,
    /// Уходящие чипы (A2): ключ, признаки, поза; рисуются поверх чипов,
    /// пока видны поглощают ввод без действия (спека §7.9).
    pub(crate) exits: Vec<(RadialId, Flags, Pose)>,
    /// Хаб показан (popup в первом кадре открытия — ещё нет).
    pub(crate) hub: bool,
    /// Подложка списка показана.
    pub(crate) list_card: bool,
}

/// Снимок показанного изображения прохода `pass`: цели в порядке «верхняя —
/// первой» (как их перекрывает рисование) с формами попадания.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    pass: Option<u64>,
    hub_only: bool,
    hub: Option<Shape>,
    clip: Option<Rect>,
    slots: Vec<(TargetKey, Shape)>,
    chips: Vec<(TargetKey, Shape)>,
    /// Видимые заглушки поверх чипов — уходящие чипы (A2): не цели,
    /// закрывают то, что под ними.
    ghosts: Vec<Shape>,
    /// Подложка и видимая часть списка детей класса `Tiny`.
    list: Option<(Rect, Rect)>,
}

impl Seen {
    /// Начать снимок прохода `pass` (буферы переиспользуются).
    pub(crate) fn begin(
        &mut self,
        pass: u64,
        hub_only: bool,
        clip: Option<Rect>,
        hub: Option<Shape>,
        list: Option<(Rect, Rect)>,
    ) {
        self.pass = Some(pass);
        self.hub_only = hub_only;
        self.clip = clip;
        self.hub = hub;
        self.list = list;
        self.slots.clear();
        self.chips.clear();
        self.ghosts.clear();
    }

    pub(crate) fn push_ghost(&mut self, shape: Shape) {
        self.ghosts.push(shape);
    }

    /// Прямоугольник видимой заглушки под точкой `p` слоя панели: уходящий
    /// чип или (только хаб — цель) сворачивающийся к хабу узел, не
    /// закрытый хабом.
    #[must_use]
    pub(crate) fn absorber(&self, pass: u64, p: Pos2) -> Option<Rect> {
        if !self.current(pass) {
            return None;
        }
        if let Some(s) = self.ghosts.iter().find(|s| s.contains(p)) {
            return Some(s.bounds());
        }
        if !self.hub_only || self.hub.is_some_and(|h| h.contains(p)) {
            return None;
        }
        self.slots
            .iter()
            .find(|(_, s)| s.contains(p))
            .map(|(_, s)| s.bounds())
    }

    pub(crate) fn push_slot(&mut self, key: TargetKey, shape: Shape) {
        self.slots.push((key, shape));
    }

    pub(crate) fn push_chip(&mut self, key: TargetKey, shape: Shape) {
        self.chips.push((key, shape));
    }

    /// Снимок — изображение прохода, предшествующего `pass` (иначе панель в
    /// прошлом проходе не показывали: пользователь её не видел).
    #[must_use]
    fn current(&self, pass: u64) -> bool {
        pass.checked_sub(1).is_some_and(|p| self.pass == Some(p))
    }

    /// Цель в точке `p` (координаты слоя) по показанному в прошлом проходе:
    /// список (подложка закрывает то, что под ней; строка — только в видимой
    /// части), чипы, хаб, места (обрезка раскладки, R12). Свёрнутая панель и
    /// класс `Hub` — только хаб.
    ///
    /// `p` — координаты слоя панели, `l` — та же точка в координатах слоя
    /// списка (A8: у списка своя система; без списка — `p`).
    #[must_use]
    pub(crate) fn resolve(&self, pass: u64, p: Pos2, l: Pos2) -> Option<TargetKey> {
        if !self.current(pass) {
            return None;
        }
        let find = |v: &[(TargetKey, Shape)], p: Pos2| {
            v.iter().find(|(_, s)| s.contains(p)).map(|&(k, _)| k)
        };
        // Уходящий чип (A2) лежит поверх всего: под ним цели нет.
        if self.ghosts.iter().any(|s| s.contains(p)) {
            return None;
        }
        if !self.hub_only {
            if let Some((card, viewport)) = self.list {
                if card.contains(l) {
                    return if viewport.contains(l) {
                        find(&self.chips, l)
                    } else {
                        None
                    };
                }
            } else if let Some(k) = find(&self.chips, p) {
                return Some(k);
            }
        }
        if self.hub.is_some_and(|h| h.contains(p)) {
            return Some(TargetKey::Hub);
        }
        if self.hub_only || self.clip.is_some_and(|c| !c.contains(p)) {
            return None;
        }
        find(&self.slots, p)
    }

    /// Показанная форма цели `key` в прошлом проходе.
    #[must_use]
    pub(crate) fn shape_of(&self, pass: u64, key: TargetKey) -> Option<Shape> {
        if !self.current(pass) {
            return None;
        }
        if key == TargetKey::Hub {
            return self.hub;
        }
        self.slots
            .iter()
            .chain(&self.chips)
            .find(|(k, _)| *k == key)
            .map(|&(_, s)| s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// Поза места: при `p = 0` — не показана; формула спеки — центр
    /// `c₀ + (c* − c₀)q`, масштаб `0,2 + 0,8q`; в конце — конечная форма.
    #[test]
    fn slot_pose_follows_spec_formula() {
        let c0 = pos2(0.0, 0.0);
        let shape = Shape::Circle {
            c: pos2(0.0, -124.0),
            r: 25.0,
        };
        let mut t = Timing::settled();
        t.per = 0.55 / 0.83;
        for k in 0..=100 {
            t.nodes = k as f32 / 100.0;
            let pose = slot_pose(&t, 3, 8, c0, shape);
            let u = ((t.nodes * 0.83 - 0.04 * 3.0) / 0.55).clamp(0.0, 1.0);
            let q = if u <= 0.0 {
                0.0
            } else if u >= 1.0 {
                1.0
            } else {
                let v = u - 1.0;
                1.0 + 3.0 * v * v * v + 2.0 * v * v
            };
            assert_eq!(pose.shown(), u > 0.0, "k {k}");
            let Shape::Circle { c, r } = pose.shape else {
                panic!("круг");
            };
            assert!((c.y + 124.0 * q).abs() < 1e-2, "k {k}: {c:?} q {q}");
            assert!((r - 25.0 * (0.2 + 0.8 * q)).abs() < 1e-3, "k {k}: {r}");
        }
    }

    /// Снимок другого прохода не отвечает: пользователь панель не видел.
    #[test]
    fn seen_answers_only_for_next_pass() {
        let mut s = Seen::default();
        let shape = Shape::Circle {
            c: pos2(10.0, 10.0),
            r: 5.0,
        };
        s.begin(7, false, None, None, None);
        s.push_slot(TargetKey::Nav, shape);
        let p = pos2(10.0, 10.0);
        assert_eq!(s.resolve(8, p, p), Some(TargetKey::Nav));
        assert_eq!(s.resolve(9, p, p), None);
        assert_eq!(s.resolve(7, p, p), None);
        assert_eq!(s.shape_of(8, TargetKey::Nav), Some(shape));
    }
}
