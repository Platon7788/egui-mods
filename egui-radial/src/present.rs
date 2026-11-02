//! Показанная геометрия (A1, спека §7.9): **один** вычислитель анимации
//! раскрытия, вылета страницы и вылета/закрытия чипов — для рисования,
//! регистрации виджетов, разрешения нажатия, удержания и AccessKit.
//!
//! - [`timing`] — доли анимаций кадра из `animate_*` контекста (раскрытие —
//!   `animate_bool`, страница и чипы — свои значения с перезапуском при
//!   смене страницы или раскрытого узла). Кадр размещения зовёт её дважды:
//!   до регистрации (кадр движка до команд указателя) и в рисовании (после
//!   них); перезапуск, уже сделанный в этом проходе, второй вызов не
//!   повторяет и значение не перечитывает — оба вызова видят одно время.
//! - [`slot_pose`] / [`chip_pose`] — чистые функции позы цели: форма
//!   попадания в полёте (центр по пружине `q(u) = 1 + 3(u−1)³ + 2(u−1)²`,
//!   масштаб `0,2 + 0,8·q` у узла), доля появления `p`. Цель **показана**,
//!   пока `p > 0` (полупрозрачная видимая — тоже: она поглощает ввод);
//!   нулевая — не видна и указателю не цель.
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
use crate::engine::frame::{Frame, TargetKey};
use crate::geom::{self, Class, Shape};
use crate::style::RadialStyle;
use crate::view::ViewKind;

/// Доли длительностей от `anim_secs` (макет: узлы 0,55 с, кольцо 0,9 с,
/// чипы 0,45 с; задержка чипов 45 мс при 40 мс у узлов).
const RING_K: f32 = 0.9 / 0.55;
const CHIP_K: f32 = 0.45 / 0.55;
const CHIP_STAGGER_K: f32 = 45.0 / 40.0;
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
    /// Закрытие прошлых чипов (1 → 0) и доля одного чипа.
    pub(crate) closing: f32,
    pub(crate) closing_per: f32,
    /// Сила пружины чипов.
    pub(crate) chip_spring: f32,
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
            closing: 0.0,
            closing_per: 1.0,
            chip_spring: 1.0,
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
    chip_parent: Option<crate::model::RadialId>,
    /// Узел, чьи чипы закрываются (повторное раскрытие продолжает с их доли).
    closing_parent: Option<crate::model::RadialId>,
    /// Доля открытия чипов, показанная в прошлом вызове.
    chip_shown: f32,
    /// Страница, для которой запущен вылет узлов.
    page: Option<usize>,
    /// Значения, уже прочитанные (или перезапущенные) в этом проходе.
    /// Повторный вызов в том же проходе берёт их, а не перечитывает анимацию:
    /// `animate_value` сразу после перезапуска дал бы долю на полкадра
    /// дальше — раскладка регистрации и рисования разошлись бы; перезапуск
    /// по смене страницы или раскрытого узла делается и поверх них.
    restarts: Restarts,
}

#[derive(Clone, Copy, Debug, Default)]
struct Restarts {
    pass: u64,
    /// Цель и доля раскрытия, прочитанные в этом проходе.
    expand: Option<(bool, f32)>,
    page: Option<f32>,
    chips: Option<f32>,
    closing: Option<f32>,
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

/// Доли анимаций кадра: раскрытие (одно значение), смена страницы, чипы
/// (открытие и закрытие — свои значения). `slots` — число мест раскладки,
/// `list` — список детей класса `Tiny`, `closing` — число закрывающихся
/// чипов.
pub(crate) fn timing(
    ctx: &egui::Context,
    inp: &TimingInput<'_>,
    frame: &Frame,
    slots: usize,
    list: Option<&ListLayout>,
    closing_chips: usize,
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
    let close_span = span(closing_chips);
    let open_id = inp.instance.with("egui-radial.chips");
    let close_id = inp.instance.with("egui-radial.chips.close");
    let mut closing = match mem.restarts.closing {
        Some(v) => v,
        None => {
            let v = ctx.animate_value_with_time(close_id, 0.0, secs(close_span));
            mem.restarts.closing = Some(v);
            v
        }
    };
    let chips = if frame.open == mem.chip_parent {
        match mem.restarts.chips {
            Some(v) => v,
            None => {
                // Ничего не раскрыто — значение стоит в нуле (кадров не просит).
                let to = if frame.open.is_some() { 1.0 } else { 0.0 };
                let v = ctx.animate_value_with_time(open_id, to, secs(open_span));
                mem.restarts.chips = Some(v);
                v
            }
        }
    } else {
        // Повторное раскрытие закрывающегося узла продолжает с его доли;
        // иначе новые чипы — с нуля (не с «зеркала» прошлых).
        let reopen = frame.open.is_some() && frame.open == mem.closing_parent;
        let start = if reopen { closing } else { 0.0 };
        // Прошлые чипы закрываются с той доли, что успели показать; список
        // класса `Tiny` закрывается сразу (закрывающихся нет) — без пустой
        // анимации и её кадров.
        let from = if mem.chip_parent.is_some() && closing_chips > 0 {
            mem.chip_shown
        } else {
            0.0
        };
        closing = restart(ctx, close_id, from, 0.0, secs(close_span));
        mem.restarts.closing = Some(closing);
        mem.closing_parent = mem.chip_parent;
        mem.chip_parent = frame.open;
        let v = if frame.open.is_some() {
            restart(ctx, open_id, start, 1.0, secs(open_span))
        } else {
            // Раскрывать нечего — без анимации (и её кадров).
            restart(ctx, open_id, 0.0, 0.0, 0.0)
        };
        mem.restarts.chips = Some(v);
        v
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
}

impl Pose {
    /// Показана (рисуется и поглощает ввод).
    #[must_use]
    pub(crate) fn shown(&self) -> bool {
        self.p > 0.0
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
    }
}

/// Строка списка детей класса `Tiny` видна в видимой части: строго
/// пересекает её (строка, лишь касающаяся края, — нет).
#[must_use]
pub(crate) fn row_visible(row: Rect, viewport: Rect) -> bool {
    row.bottom() > viewport.top() && row.top() < viewport.bottom()
}

/// Позы целей кадра (`slots[i]` ↔ места, `chips[j]` ↔ формы чипов или
/// строки списка) и показан ли хаб и подложка списка.
#[derive(Clone, Debug, Default)]
pub(crate) struct Presentation {
    pub(crate) slots: Vec<Pose>,
    pub(crate) chips: Vec<Pose>,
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
