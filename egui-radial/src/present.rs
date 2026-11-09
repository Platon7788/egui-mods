//! Показанная геометрия (A1, спека §7.9): **один** вычислитель анимации
//! раскрытия, вылета страницы и вылета/закрытия чипов — для рисования,
//! регистрации виджетов, разрешения нажатия, удержания и AccessKit.
//!
//! - [`timing`] — доли анимаций кадра из локальных переходов экземпляра
//!   (A3: записи `animate_*` контекста egui не освобождает): раскрытие —
//!   флаг `anim::Flip` (закон `animate_bool`), страница и открытие чипов —
//!   `anim::Tween` (закон `animate_value`) с перезапуском при смене
//!   страницы или раскрытого узла. Кадр размещения зовёт её дважды: до
//!   регистрации (кадр движка до команд указателя) и в рисовании (после
//!   них); значение — функция времени прохода, оба вызова видят одно, а
//!   смена цели раскрытия командой этого прохода идёт с этого же кадра.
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
use egui::{Pos2, Rect, Vec2};

use crate::anim;
use crate::arrange::{Fold, LIST_ROW_GAP, LIST_ROW_H, ListLayout};
use crate::engine::frame::{Flags, Frame, TargetKey};
use crate::geom::{self, Class, Poly, Shape};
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
/// Колесо — восемь секторов, ступенька короче (макет v3: 22 мс против 40, спека §5.2).
const WHEEL_STAGGER_K: f32 = 22.0 / 40.0;
/// Колесо — длительность сектора: 0,45 с при 0,55 с у узлов (макет v3, спека
/// §5.2, `WHEEL_SECS_K`).
const WHEEL_SECS_K: f32 = 0.45 / 0.55;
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
    /// Страница детей, для которой запущено открытие чипов (R-C4).
    chip_page: Option<usize>,
    /// Открытие чипов раскрытого узла (A2: локальный переход — значение
    /// прежнего перехода нужно в момент перехвата) и его длительность в
    /// прошлом вызове.
    chips: anim::Tween,
    chips_secs: f32,
    /// Раскрытие (A3).
    expand: anim::Flip,
    /// Страница, для которой запущен вылет узлов, и сам вылет.
    page: Option<usize>,
    page_fly: anim::Tween,
    /// Ближайший кадр — в покое (смена сессии): чипы, уже раскрытые в
    /// `RadialState`, стоят на месте, а не вылетают.
    settle: bool,
}

impl TimingMemory {
    /// Память «с нуля», но ближайший кадр — сразу в покое (смена сессии).
    pub(crate) fn settled() -> Self {
        Self {
            settle: true,
            ..Self::default()
        }
    }

    /// Раскрытие — сразу в ноль без хода (popup: каждое открытие проигрывает
    /// анимацию заново).
    pub(crate) fn reset_expand(&mut self, now: f64) {
        self.expand.set(false, now);
    }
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
    let (now, pdt, sdt) = ctx.input(|i| (i.time, i.predicted_dt, i.stable_dt));
    let secs = |s: f32| if inp.animate { s } else { 0.0 };
    let n = frame.items.len().min(slots);
    let a = st.anim_secs;
    // Поле сот — до 37 сот: ступенька короче (макет: 14 мс против 35–40).
    let stagger = st.stagger_ms
        * match inp.view {
            ViewKind::HexField => FIELD_STAGGER_K,
            ViewKind::Wheel => WHEEL_STAGGER_K,
            _ => 1.0,
        };
    // Колесо: сектор короче узла (`WHEEL_SECS_K`), кольца нет — раскрытие
    // не ждёт его 0,9 с.
    let wheel = inp.view == ViewKind::Wheel;
    let node_a = if wheel { a * WHEEL_SECS_K } else { a };
    let node_span = node_a + stagger * 0.001 * n.saturating_sub(1) as f32;
    let ring_secs = a * RING_K;
    let total = if wheel {
        node_span
    } else {
        node_span.max(ring_secs)
    };
    let target = inp.expand.unwrap_or(!frame.collapsed);
    // Цель сменила команда указателя этого прохода — шаг этого же прохода
    // уже в новую сторону (`anim::Flip`); без анимации — сразу цель.
    let expand = if inp.class == Class::Hub {
        0.0
    } else {
        let v = mem.expand.get(target, now, sdt, secs(total));
        if 0.0 < v && v < 1.0 {
            ctx.request_repaint();
        }
        anim::linear(v, target)
    };
    let tt = expand * total;

    // Смена страницы: узлы новой страницы вылетают заново той же ступенькой.
    // Первый показ — без вылета.
    if mem.page.is_none() {
        mem.page_fly = anim::Tween::at(1.0);
    }
    if mem.page.is_some_and(|p| p != frame.page) {
        mem.page_fly.restart(0.0, 1.0, now);
    }
    let page = mem.page_fly.get(now, pdt, secs(node_span));
    if page != mem.page_fly.target() {
        ctx.request_repaint();
    }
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
    // Значение прежнего перехода в момент `now` — до перезапуска (A2).
    let depart = mem.chips.get(now, pdt, mem.chips_secs);
    // Смена страницы детей (R-C4) — тоже новый состав: дети новой страницы
    // вылетают заново.
    let kid_page = frame.kid_page.map(|k| k.page);
    if frame.open != mem.chip_parent || kid_page != mem.chip_page {
        mem.chip_page = kid_page;
        // Новый раскрытый узел — чипы с нуля; уходящие прошлые и
        // вернувшиеся ключи ведёт `ChipFx` (A2), не это значение.
        mem.chip_parent = frame.open;
        let to = if frame.open.is_some() { 1.0 } else { 0.0 };
        if mem.settle {
            mem.chips = anim::Tween::at(to);
        } else {
            mem.chips.restart(0.0, to, now);
        }
    }
    // Покой — только для состава, застанного сменой сессии: раскрытие
    // командой позже в том же кадре анимируется как обычно.
    mem.settle = false;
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
        per: node_a / node_span,
        page,
        spring: anim::spring_strength(node_a),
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

/// Центр формы: у круга и соты — их центр, у многоугольника — центроид,
/// иначе центр ограничивающего прямоугольника.
#[must_use]
pub(crate) fn center_of(shape: Shape) -> Pos2 {
    match shape {
        Shape::Circle { c, .. } | Shape::Hex { c, .. } => c,
        Shape::Poly(poly) => poly.centroid(),
        other => other.bounds().center(),
    }
}

/// Форма, перенесённая центром в `pos` и масштабированная на `scale`
/// (анимация вылета). Многоугольник масштабируется вокруг центроида; если
/// образ вырожден (масштаб `0`, мусор) — только перенос, а при мусорном
/// `pos` — исходная форма.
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
        Shape::Chamfer { rect, cut } => Shape::Chamfer {
            rect: Rect::from_center_size(pos, rect.size() * scale),
            cut: cut * scale,
        },
        Shape::Poly(poly) => {
            let c = poly.centroid();
            let poly = poly
                .map(|v| pos + (v - c) * scale)
                .or_else(|| poly.map(|v| pos + (v - c)))
                .unwrap_or(poly);
            Shape::Poly(poly)
        }
    }
}

/// Поза места `i` из `n` с конечной формой `shape` (центр вылета —
/// `center`): раскрытие и вылет после смены страницы — одна ступенька, место
/// берёт меньшую из двух долей; смена страницы двигает узел от центра и
/// проявляет его, но не масштабирует.
///
/// `Fold::Rotate { pivot, deg }` (веер, R-F10): вместо вылета из центра —
/// поворот формы вокруг `pivot` на `deg·(1 − q)` без масштаба (при `q = 0` —
/// «сложена» на `deg` назад, при `q = 1` — конечная); проявление — той же
/// долей `p`.
#[must_use]
pub(crate) fn slot_pose(
    t: &Timing,
    i: usize,
    n: usize,
    center: Pos2,
    shape: Shape,
    fold: Fold,
) -> Pose {
    let p_open = anim::stagger(t.nodes, i, n, t.per);
    let p = p_open.min(anim::stagger(t.page, i, n, t.per));
    let q = anim::spring_overshoot_with(p, t.spring);
    if let Fold::Rotate { pivot, deg } = fold {
        return Pose {
            shape: rotated(shape, pivot, deg * (1.0 - q)),
            p,
            q,
            scale: 1.0,
            fade: 1.0,
        };
    }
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

/// Точка `p`, повёрнутая вокруг `pivot` на `deg` градусов (по часовой на
/// экране при `deg > 0`); `deg = 0` и не конечный угол — сама точка.
#[must_use]
pub(crate) fn rotate_point(p: Pos2, pivot: Pos2, deg: f32) -> Pos2 {
    if deg == 0.0 || !deg.is_finite() {
        return p;
    }
    let (s, c) = deg.to_radians().sin_cos();
    let d = p - pivot;
    pivot + Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
}

/// Форма, повёрнутая вокруг `pivot` на `deg` градусов (по часовой на
/// экране при `deg > 0`, соглашение `geom::polar`). Многоугольник — повершинно,
/// остальные формы переносятся центром. Мусор (не конечные `pivot`, `deg`,
/// вырожденный образ) — исходная форма.
#[must_use]
pub(crate) fn rotated(shape: Shape, pivot: Pos2, deg: f32) -> Shape {
    if !(deg.is_finite() && pivot.x.is_finite() && pivot.y.is_finite()) || deg == 0.0 {
        return shape;
    }
    let rot = |v: Pos2| rotate_point(v, pivot, deg);
    match shape {
        Shape::Poly(poly) => poly.map(rot).map_or(shape, Shape::Poly),
        other => {
            let at = rot(center_of(other));
            if at.x.is_finite() && at.y.is_finite() {
                placed(other, at, 1.0)
            } else {
                other
            }
        }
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
        // Скошенная пилюля сот (волна 5) — так же, срез — с масштабом.
        Shape::Chamfer { rect, cut } => {
            let size: Vec2 = rect.size() * scale;
            let c = from + (rect.center() - from) * q;
            let c = geom::clamp_chip(c, size, square, CHIP_CLAMP_MARGIN);
            Shape::Chamfer {
                rect: Rect::from_center_size(c, size),
                cut: cut * scale,
            }
        }
        // Многоугольник (ряд и плашки веера, плитки колеса) — так же:
        // центроид летит из `from`, масштаб вокруг него, затем сдвиг
        // ограничивающего прямоугольника внутрь квадрата.
        Shape::Poly(poly) => {
            // У цели — сама форма (без погрешности переноса туда и обратно).
            let m = if q == 1.0 && scale == 1.0 {
                poly
            } else {
                let to = from + (poly.centroid() - from) * q;
                match placed(shape, to, scale) {
                    Shape::Poly(m) => m,
                    _ => poly,
                }
            };
            let b = m.bounds();
            let c = geom::clamp_chip(b.center(), b.size(), square, CHIP_CLAMP_MARGIN);
            let d = c - b.center();
            if d.x == 0.0 && d.y == 0.0 {
                Shape::Poly(m)
            } else {
                Shape::Poly(m.map(|v| v + d).unwrap_or(m))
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
        (Shape::Chamfer { rect: ra, cut: ca }, Shape::Chamfer { rect: rb, cut: cb }) => {
            Shape::Chamfer {
                rect: Rect::from_center_size(
                    ra.center().lerp(rb.center(), e),
                    ra.size() + (rb.size() - ra.size()) * e,
                ),
                cut: ca + (cb - ca) * e,
            }
        }
        // Многоугольник — повершинно при равном числе вершин и выпуклой
        // середине; иначе сразу целевая форма.
        (Shape::Poly(pa), Shape::Poly(pb)) => pa.lerp(&pb, e).map_or(b.shape, Shape::Poly),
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
    /// Подложка вида показана (R-C2).
    pub(crate) backdrop: bool,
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
    /// Выпуклые части показанной подложки вида и ленты ряда детей (R-C2):
    /// поглощают без действия.
    backdrop: Vec<Poly>,
    kid_plate: Vec<Poly>,
}

impl Seen {
    /// Начать снимок прохода `pass` (буферы переиспользуются): `backdrop` —
    /// части показанной подложки вида, `kid_plate` — части ленты ряда детей.
    pub(crate) fn begin(
        &mut self,
        pass: u64,
        hub_only: bool,
        clip: Option<Rect>,
        hub: Option<Shape>,
        list: Option<(Rect, Rect)>,
        backdrop: &[Poly],
        kid_plate: &[Poly],
    ) {
        self.pass = Some(pass);
        self.hub_only = hub_only;
        self.clip = clip;
        self.hub = hub;
        self.list = list;
        self.slots.clear();
        self.chips.clear();
        self.ghosts.clear();
        self.backdrop.clear();
        self.backdrop.extend_from_slice(backdrop);
        self.kid_plate.clear();
        self.kid_plate.extend_from_slice(kid_plate);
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
        // Лента ряда детей и подложка вида (R-C2) — частью под точкой.
        if let Some(part) = self
            .kid_plate
            .iter()
            .chain(&self.backdrop)
            .find(|q| q.contains(p))
        {
            return Some(part.bounds());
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
    /// части), чипы, хаб, места (обрезка раскладки, R12), затем подложка
    /// вида и лента ряда — целей нет (поглощение без действия, [`Self::absorber`]).
    /// Свёрнутая панель и класс `Hub` — только хаб.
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
            let pose = slot_pose(&t, 3, 8, c0, shape, Fold::Fly);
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

    /// Многоугольник: центр — центроид, `placed` масштабирует вокруг
    /// центроида и переносит его в `pos`; `blend` — повершинно только при
    /// равном числе вершин и выпуклом итоге, иначе — целевая форма.
    #[test]
    fn poly_placed_and_blend() {
        let sq = |x: f32, y: f32, w: f32, h: f32| {
            geom::Poly::new(&[
                pos2(x, y),
                pos2(x + w, y),
                pos2(x + w, y + h),
                pos2(x, y + h),
            ])
            .expect("прямоугольник")
        };
        let a = sq(0.0, 0.0, 10.0, 20.0);
        let shape = Shape::Poly(a);
        assert_eq!(center_of(shape), a.centroid());
        assert!((center_of(shape) - pos2(5.0, 10.0)).length() < 1e-5);
        let Shape::Poly(q) = placed(shape, pos2(100.0, 50.0), 0.5) else {
            panic!("многоугольник");
        };
        assert!((q.centroid() - pos2(100.0, 50.0)).length() < 1e-4);
        for (v, w) in a.points().iter().zip(q.points()) {
            let want = pos2(100.0, 50.0) + (*v - a.centroid()) * 0.5;
            assert!((*w - want).length() < 1e-4, "{w:?} vs {want:?}");
        }
        // Вырожденный масштаб — форма не теряется (перенос без масштаба).
        let Shape::Poly(z) = placed(shape, pos2(1.0, 2.0), 0.0) else {
            panic!("многоугольник");
        };
        assert!((z.centroid() - pos2(1.0, 2.0)).length() < 1e-4);

        let b = sq(20.0, 0.0, 30.0, 20.0);
        let mid = blend(settled(shape), settled(Shape::Poly(b)), 0.5);
        let Shape::Poly(m) = mid.shape else {
            panic!("многоугольник");
        };
        assert_eq!(m.points()[1], pos2(30.0, 0.0));
        // Разное число вершин — целевая форма.
        let oct = Shape::Poly(geom::octagon(pos2(5.0, 5.0), 8.0, 22.5));
        assert_eq!(blend(settled(shape), settled(oct), 0.5).shape, oct);
        // Вывернутая середина — целевая форма.
        let c = Shape::Poly(
            geom::Poly::new(&[
                pos2(0.0, 0.0),
                pos2(1.0, 0.0),
                pos2(1.0, 4.0),
                pos2(0.0, 4.0),
            ])
            .expect("c"),
        );
        let d = Shape::Poly(
            geom::Poly::new(&[
                pos2(4.0, 1.0),
                pos2(0.0, 1.0),
                pos2(0.0, 0.0),
                pos2(4.0, 0.0),
            ])
            .expect("d"),
        );
        assert_eq!(blend(settled(c), settled(d), 0.5).shape, d);
    }

    /// Снимок другого прохода не отвечает: пользователь панель не видел.
    #[test]
    fn seen_answers_only_for_next_pass() {
        let mut s = Seen::default();
        let shape = Shape::Circle {
            c: pos2(10.0, 10.0),
            r: 5.0,
        };
        s.begin(7, false, None, None, None, &[], &[]);
        s.push_slot(TargetKey::Nav, shape);
        let p = pos2(10.0, 10.0);
        assert_eq!(s.resolve(8, p, p), Some(TargetKey::Nav));
        assert_eq!(s.resolve(9, p, p), None);
        assert_eq!(s.resolve(7, p, p), None);
        assert_eq!(s.shape_of(8, TargetKey::Nav), Some(shape));
    }
}
