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
//! Анимация — локальные переходы экземпляра (A3, `anim::Tween` — закон
//! `animate_value`, `anim::Flip` — закон `animate_bool` egui 0.37; записей в
//! `AnimationManager` контекста нет: их egui не освобождает). Кадры просит
//! переход и только пока значение не дошло до цели:
//! - раскрытие — один флаг на `!collapsed`; кольцо, узлы
//!   (`anim::stagger` + пружина `anim::spring_overshoot_with`) и хаб берут
//!   свою долю из него;
//! - смена страницы — свой прогресс 0 → 1 (сброс с нулевым временем при
//!   смене `page`): узлы новой страницы вылетают той же ступенькой, кольцо и
//!   хаб не трогаются;
//! - чипы — открытие раскрытого (0 → 1, с нуля при каждой смене раскрытого
//!   узла, локальный переход `anim::Tween`); уход и возврат — переходы по
//!   ключу чипа (`present::ChipFx`, A2): уходящий гаснет на месте с
//!   показанной позы за `T_exit`, вернувшийся ключ — та же запись. Смена
//!   посреди анимации не дёргает ни те, ни другие;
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
mod fan;
mod hex;
pub(crate) mod poly;
mod status;
mod text;
mod wheel;

pub(crate) use fan::FAN_LABEL_FONT as FAN_KID_FONT;

use egui::emath::easing;
use egui::epaint::{CircleShape, PathShape};
use std::cell::RefCell;

use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};

use crate::anim;
use crate::arrange::{BASE_DIAMETER, Slot};
use crate::engine::Engine;
use crate::engine::frame::{Flags, Frame, Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{self, Class, Shape};
use crate::model::{Badge, Hub, Labels, NodeData, NodeKind, Radial, Selection};
use crate::present::{self, Pose, Timing, TimingInput, TimingMemory};
use crate::style::RadialStyle;
use crate::view::ViewKind;

use text::{TextCache, TextCell, icon, stepper_face};

/// Комета — доля `anim_secs` (макет: узлы 0,55 с, комета 0,8 с). Остальные
/// доли (кольцо, чипы, ступеньки) — у вычислителя показанной геометрии
/// (`crate::present`).
const COMET_K: f32 = 0.8 / 0.55;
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

/// Фон формы `c` с учётом выключенности: тон и множитель альфы. У колеса
/// выключенная форма — непрозрачный тон `c`, сдвинутый к `bg` на ту же долю
/// (popup колеса лежит над чужим содержимым — при альфе 0,6 сквозь сектор
/// читался текст под ним, приёмка Task 20); у остальных видов — прежняя доля
/// альфы `NODE_DISABLED_BG`.
fn disabled_bg(st: &RadialStyle, c: Color32, on: bool, view: ViewKind) -> (Color32, f32) {
    match (on, view) {
        (true, _) => (c, 1.0),
        (false, ViewKind::Wheel) => (
            egui_mods_core::color::mix_toward(c, st.bg, 1.0 - NODE_DISABLED_BG),
            1.0,
        ),
        (false, _) => (c, NODE_DISABLED_BG),
    }
}

/// Вид рисуется только прямыми линиями (веер и колесо): ни кругов, ни дуг,
/// ни скруглённых прямоугольников — и у общих частей (список `Tiny`,
/// скошенные чипы), которые у остальных видов скруглены.
pub(super) const fn straight(view: ViewKind) -> bool {
    matches!(view, ViewKind::Fan(_) | ViewKind::Wheel)
}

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
    /// Анимации раскрытия, страницы и чипов (`crate::present`).
    pub(crate) timing: TimingMemory,
    /// Перелёт кометы: углы, доля перелёта и видимость (A3: локальные
    /// переходы).
    comet: Option<Comet>,
    comet_k: anim::Tween,
    comet_vis: anim::Flip,
    /// Комета полностью погасла в прошлом кадре (выбранного нет на странице).
    comet_hidden: bool,
    /// Живые значения: последнее увиденное у узлов и хаба.
    live: LiveMemory,
    /// Кэш галлей текстов.
    texts: TextCache,
    /// Сотовые виды: переиспользуемый путь тесселятора (R15).
    hex: hex::HexPaint,
    /// Строка состояния поля сот — вверху (триггер Шмитта, `paint::status`).
    status_top: bool,
    /// Меши дуг (кольца прогресса и удержания, прорисовка кольца, B4).
    arcs: ArcMeshes,
    /// Меш затухания краёв списка `Tiny` (пул на один меш, B3).
    fade: Vec<std::sync::Arc<egui::epaint::Mesh>>,
    /// Веер: путь тесселятора и пул мешей (R15).
    fan: fan::FanPaint,
    /// Колесо: путь тесселятора и пул мешей.
    wheel: wheel::WheelPaint,
}

/// Вход рисования.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PaintInput<'s, 'h> {
    /// Стиль, уже приведённый `arrange::scaled_style` к диаметру.
    pub(crate) style: &'s RadialStyle,
    /// Стиль списка детей класса `Tiny` (масштаб 1); `None` — списка нет.
    pub(crate) list_style: Option<&'s RadialStyle>,
    pub(crate) square: Rect,
    pub(crate) class: Class,
    /// Какой вид рисуется.
    pub(crate) view: ViewKind,
    /// Пропорции колеса (`Wheel::hub_radius`, `Wheel::tile_depth`; остальные
    /// виды не читают).
    pub(crate) wheel: crate::arrange::wheel::WheelGeom,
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
    /// Сдвиг поля сот (`RadialState::pan`, приведённый) — ноль: строка
    /// состояния без столкновения возвращается вниз (B3).
    pub(crate) pan_rest: bool,
    /// Веер кадра (`ViewKind::Fan`): размеры, ориентация, число ячеек —
    /// нарисованные ячейки и бейджи считаются по нему.
    pub(crate) fan: Option<crate::arrange::FanFrame>,
}

/// Кэш текстов кадра для измерения (волна 5): размещение берёт кэш
/// экземпляра на время раскладки и возвращает его до [`paint`].
pub(crate) type Texts = TextCell;

impl PaintMemory {
    /// Кадр без рисования (встроенная панель за краем обрезки, аудит A3):
    /// доли анимаций и позы — как у рисования ([`present_frame`]), а память
    /// «увиденного» рисованием забывается — при возврате в видимую область
    /// живые значения и комета показываются сразу итоговыми, как при первом
    /// показе (без «подпрыгивания» и перелёта за изменения, которых никто не
    /// видел). Возвращает долю раскрытия, как [`paint`].
    pub(crate) fn skip(
        &mut self,
        ctx: &egui::Context,
        engine: &mut Engine,
        inp: &PaintInput<'_, '_>,
    ) -> f32 {
        let t = present_frame(ctx, engine, &mut self.timing, inp);
        // `clear` сохраняет ёмкость: возврат выделений не добавляет.
        self.live.clear();
        self.comet_hidden = true;
        t.expand
    }

    /// Смена сессии экземпляра (`session(..)`): анимации, комета, живые
    /// значения и строка состояния — к началу, следующий кадр рисуется сразу
    /// в покое (чипы раскрытого узла не вылетают, `TimingMemory::settle`).
    /// Кэш галлей и пулы мешей остаются: их ключ — содержимое.
    pub(crate) fn settle(&mut self) {
        self.timing = TimingMemory::settled();
        self.comet = None;
        self.comet_k = anim::Tween::default();
        self.comet_vis = anim::Flip::default();
        self.comet_hidden = true;
        // `clear` сохраняет ёмкость.
        self.live.clear();
        self.status_top = false;
    }

    /// Забрать кэш галлей (измерение ширин скошенных чипов до рисования).
    pub(crate) fn take_texts(&mut self) -> Texts {
        TextCell::new(std::mem::take(&mut self.texts))
    }

    /// Вернуть кэш галлей, взятый [`Self::take_texts`].
    pub(crate) fn put_texts(&mut self, texts: &Texts) {
        self.texts = texts.take();
    }
}

/// Ширина скошенного чипа сот ребёнка `d` по содержимому (волна 5) при
/// диаметре панели `diameter` и стиле `st` (уже в масштабе диаметра) — для
/// раскладки (`arrange::Params::chip_width`); галлеи — из кэша `texts`, те
/// же, что нарисует чип.
#[must_use]
pub(crate) fn chamfer_chip_width<A>(
    texts: &Texts,
    painter: &Painter,
    st: &RadialStyle,
    diameter: f32,
    d: &NodeData<'_, A>,
) -> f32 {
    chip::chamfer_chip_width(texts, painter, st, scale_of(diameter), d)
}

/// Ширина текста `s` кеглем `size` (кэш галлей `texts`): имя ребёнка веера
/// для правила подписей ряда (R-F7).
#[must_use]
pub(crate) fn text_width(texts: &Texts, painter: &Painter, s: &str, size: f32) -> f32 {
    fan::text_w(texts, painter, s, size)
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
            // Штрих `CircleShape` в epaint 0.37 — снаружи радиуса (и ещё
            // полрастушёвки): радиус — край формы минус штрих и полпикселя,
            // так что внешний край сглаживания — ровно край формы.
            let half_px = 0.5 / painter.pixels_per_point().max(0.1);
            painter.add(CircleShape {
                center: c,
                radius: (r - stroke.width - half_px).max(0.0),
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
        Shape::Chamfer { rect, cut } => {
            // Средняя линия контура — на 0,5 внутри каждой стороны. Чипы сот
            // рисуются мешем пула (`chip::chamfer_body`); здесь — общий путь.
            let (r, c) = geom::chamfer_inset(rect, cut, 0.5);
            let pts = geom::chamfer_pts(r, c).to_vec();
            painter.add(PathShape::convex_polygon(pts, fill, stroke));
        }
        // Заглушка до Task 5 (`paint::poly`): средняя линия контура — на
        // 0,5 внутри каждой стороны, как у скошенной пилюли.
        Shape::Poly(poly) => {
            let inner = geom::poly_inset(&poly, 0.5).unwrap_or(poly);
            painter.add(PathShape::convex_polygon(
                inner.points().to_vec(),
                fill,
                stroke,
            ));
        }
    }
}

/// Контур фокуса: 1 px по контуру внутри формы (внешний край — край формы).
pub(crate) fn focus_outline(painter: &Painter, shape: Shape, color: Color32) {
    fill_shape(painter, shape, Color32::TRANSPARENT, color);
}

// ---------------------------------------------------------------------------
// Композиция состояний (B1)
// ---------------------------------------------------------------------------

/// Доля `fg` в спокойном контуре выбранного узла с прогрессом (B1):
/// `mix(line, fg, 0,35)` — заметнее покоя, но не акцент.
const CALM_MIX: f32 = 0.35;

/// Состояния цели для композиции цветов (B1): выбор (`selected` или выбран
/// ребёнок), совпадение фильтра (не приглушённое), фокус, наведение,
/// включённость, отметка переключателя, прогресс/индикатор (`None` — нет).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Marks {
    pub(crate) selected: bool,
    pub(crate) matched: bool,
    pub(crate) focused: bool,
    pub(crate) hovered: bool,
    pub(crate) enabled: bool,
    pub(crate) checked: bool,
    pub(crate) progress: Option<f32>,
}

/// Итоговые цвета цели (без множителей прозрачности): контур формы 1 px
/// внутри, значок, полоса прогресса и контур фокуса (тоже 1 px внутри, поверх
/// контура формы — у края, там, где нет полос). Толщины от состояния не
/// зависят: контур и фокус — 1 px, полоса прогресса — своя у вида.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink {
    pub(crate) border: Color32,
    pub(crate) icon: Color32,
    pub(crate) progress: Color32,
    pub(crate) focus: Option<Color32>,
}

/// Композиция цветов выбора, прогресса, фокуса, наведения, совпадения и
/// выключенности (B1) — одна для узла орбиты, соты и чипа:
/// - прогресс есть (`> 0`): полоса прогресса — единственная акцентная линия;
///   выбор (и совпадение) — цветом значка и спокойным контуром
///   `mix(line, fg, 0,35)`;
/// - прогресса нет (или 0): выбор и совпадение — акцентный контур, как
///   было;
/// - наведение — контур `fg_dim`, значок `fg_hover` (только цвет внутри
///   формы);
/// - фокус — всегда отдельный контур `focus_ring`;
/// - выключенный — значок `fg_disabled` (контур — по тем же правилам,
///   прозрачность — у вызывающего).
#[must_use]
pub(crate) fn compose(st: &RadialStyle, m: Marks) -> Ink {
    let progress = m.progress.is_some_and(|v| v > 0.0);
    let marked = m.selected || m.matched;
    let border = if marked && progress {
        st.line.lerp_to_gamma(st.fg, CALM_MIX)
    } else if marked {
        st.accent
    } else if m.hovered {
        st.fg_dim
    } else {
        st.line
    };
    let icon = if !m.enabled {
        st.fg_disabled
    } else if m.selected || m.checked {
        st.accent
    } else if m.hovered {
        st.fg_hover
    } else {
        st.fg
    };
    Ink {
        border,
        icon,
        progress: st.accent,
        focus: m.focused.then_some(st.focus_ring),
    }
}

/// Цвета места кадра (B1, [`compose`]) по флагам цели `f`: фокус,
/// наведение, включённость — состояние кадра, `progress` — прогресс или
/// индикатор (`None` — нет). Общие для ячейки веера, сектора колеса и соты.
#[must_use]
fn item_ink(
    st: &RadialStyle,
    f: Flags,
    (focused, hovered, enabled): (bool, bool, bool),
    progress: Option<f32>,
) -> Ink {
    compose(
        st,
        Marks {
            selected: f.selected || f.child_selected,
            matched: f.matched && !f.dimmed,
            focused,
            hovered,
            enabled,
            checked: f.checked == Some(true),
            progress,
        },
    )
}

// ---------------------------------------------------------------------------
// Подписи, столбец «значок над подписью», карточка (общие для видов)
// ---------------------------------------------------------------------------

/// Режим подписей с учётом класса размера: `Full` — как задано, `Compact` —
/// `Always` становится `Auto`, `Tiny` и `Hub` — без подписей.
#[must_use]
fn label_mode<A>(sc: &Scene<'_, '_, '_, '_, A>) -> Labels {
    match sc.inp.class {
        Class::Full => sc.inp.labels,
        Class::Compact if sc.inp.labels == Labels::Always => Labels::Auto,
        Class::Compact => sc.inp.labels,
        Class::Tiny | Class::Hub => Labels::None,
    }
}

/// Подпись места: узел — его подпись, циклический — «Ещё» / «К началу»,
/// свободное место — пусто.
#[must_use]
fn label_of<'d, A>(item: &Item, data: Option<&'d NodeData<'_, A>>) -> &'d str {
    match (item.kind, data) {
        (ItemKind::Nav { back_to_start, .. }, _) => {
            if back_to_start {
                TEXT_BACK
            } else {
                TEXT_MORE
            }
        }
        (_, Some(d)) => d.label(),
        _ => "",
    }
}

/// Столбец «значок над подписью» с основанием `base` при масштабе `s`:
/// центр значка выше основания на `icon_dy·s`, центр подписи ниже на
/// `label_dy·s` (сдвиги — константы вида).
#[must_use]
fn stack_points(base: Pos2, s: f32, (icon_dy, label_dy): (f32, f32)) -> (Pos2, Pos2) {
    (
        base - vec2(0.0, icon_dy * s),
        base + vec2(0.0, label_dy * s),
    )
}

/// Кегли и поля карточки названия (pt при масштабе 1).
#[derive(Clone, Copy, Debug)]
struct CardText {
    /// Кегль названия.
    title: f32,
    /// Кегль подсказки.
    hint: f32,
    /// Поле текста по горизонтали.
    pad: f32,
    /// Зазор строк.
    gap: f32,
}

/// Название (`fg`) и подсказка (`fg_dim`) цели в карточке `r` по центру, с
/// многоточием по ширине карточки без полей; масштаб `s`, доля `a`.
fn card_texts<A>(sc: &Scene<'_, '_, '_, '_, A>, r: Rect, s: f32, a: f32, m: CardText) {
    let st = sc.st;
    let (title, live) = status::status_texts(sc);
    let max_w = (r.width() - 2.0 * m.pad * s).max(1.0);
    let tf = egui::FontId::proportional(text::font_size(m.title * s));
    let hf = egui::FontId::proportional(text::font_size(m.hint * s));
    let tg = sc.tc.borrow_mut().galley(sc.painter, title, &tf, max_w);
    let hg = sc
        .tc
        .borrow_mut()
        .galley_fmt(sc.painter, format_args!("{live}"), &hf, max_w);
    let has_hint = !hg.job.text.is_empty();
    let gap = m.gap * s;
    let h = tg.size().y + if has_hint { gap + hg.size().y } else { 0.0 };
    let top = r.center().y - 0.5 * h;
    let cx = r.center().x;
    sc.painter.galley(
        Pos2::new(cx - 0.5 * tg.size().x, top),
        tg.clone(),
        mul(st.fg, a),
    );
    if has_hint {
        sc.painter.galley(
            Pos2::new(cx - 0.5 * hg.size().x, top + tg.size().y + gap),
            hg.clone(),
            mul(st.fg_dim, a),
        );
    }
}

/// Контур шестигранника «острием вверх» с центром `c` и радиусом `s`
/// полосой 1 px внутри формы (внешний край сглаживания — край формы) в меш
/// пула `arcs`: без выделений в установившемся режиме (контур фокуса соты).
fn hex_outline(painter: &Painter, arcs: &RefCell<ArcMeshes>, c: Pos2, s: f32, color: Color32) {
    if !(c.is_finite() && s.is_finite() && s > 1.0) || color.a() == 0 {
        return;
    }
    let feather = 1.0 / painter.pixels_per_point().max(0.1);
    let mut am = arcs.borrow_mut();
    let ArcMeshes { meshes, next, .. } = &mut *am;
    let i = *next;
    *next += 1;
    let Some(mesh) = hex::pool_mesh(meshes, i) else {
        return;
    };
    let pts: [Pos2; 6] = std::array::from_fn(|k| geom::polar(c.x, c.y, s, -90.0 + 60.0 * k as f32));
    poly::outline_inside(mesh, &pts, 1.0, color, feather);
    hex::flush_mesh(painter, meshes, i);
}

// ---------------------------------------------------------------------------
// Дуги, отметки
// ---------------------------------------------------------------------------

/// Меши дуг кадра (B4): путь тесселятора, буфер точек и пул мешей. Дуга —
/// своим мешем на своём месте в порядке рисования (значки и бейджи узла
/// ложатся поверх его кольца); к следующему проходу egui ссылки отпускает, и
/// `Arc::get_mut` отдаёт буферы без выделений (держит кто-то ещё — меш
/// заменяется новым, см. `hex::pool_mesh`).
#[derive(Clone, Debug, Default)]
pub(crate) struct ArcMeshes {
    path: egui::epaint::tessellator::Path,
    pts: Vec<Pos2>,
    meshes: Vec<std::sync::Arc<egui::epaint::Mesh>>,
    /// Следующий меш пула в этом кадре.
    next: usize,
}

/// Дуга меньшего радиуса, pt, не рисуется (её не видно).
const ARC_MIN_R: f32 = 0.05;
/// Соседние точки дуги ближе этого, pt, сливаются.
const ARC_MIN_STEP: f32 = 1e-3;

/// Дуга радиуса `r` от `from` (градусы, −90 — верх) на `sweep` по часовой —
/// одной связной полосой (`Path::stroke_open`, концы прямые; полный круг —
/// замкнутый путь без шва) в меш пула `arcs`: полупрозрачная дуга без
/// наложений (у отдельных сегментов стык давал бы `2α − α²`). Точек — по
/// длине дуги (не больше 65). Без выделений после прогрева.
fn arc(
    painter: &Painter,
    arcs: &RefCell<ArcMeshes>,
    c: Pos2,
    r: f32,
    (from, sweep): (f32, f32),
    stroke: Stroke,
) {
    if sweep.is_nan() || sweep <= 0.0 || stroke.color.a() == 0 || r.is_nan() || r <= 0.0 {
        return;
    }
    if !(c.is_finite() && r.is_finite() && from.is_finite() && stroke.width > 0.0) {
        return;
    }
    // Исчезающе малая дуга (узел в начале вылета) не видна, а точки её пути
    // совпадают в `f32` — у epaint нулевые нормали дают NaN (стресс 10⁶).
    if r < ARC_MIN_R {
        return;
    }
    let feather = 1.0 / painter.pixels_per_point().max(0.1);
    let ps = egui::epaint::PathStroke {
        width: stroke.width,
        color: egui::epaint::ColorMode::Solid(stroke.color),
        kind: StrokeKind::Middle,
    };
    let mut am = arcs.borrow_mut();
    let ArcMeshes {
        path,
        pts,
        meshes,
        next,
    } = &mut *am;
    let i = *next;
    *next += 1;
    let Some(mesh) = hex::pool_mesh(meshes, i) else {
        return;
    };
    path.clear();
    if sweep >= 359.9 {
        path.add_circle(c, r);
        path.stroke_closed(feather, &ps, mesh);
    } else {
        let n = ((sweep.min(360.0) / 360.0 * 64.0).ceil() as usize).max(2);
        pts.clear();
        pts.extend((0..=n).map(|i| geom::polar(c.x, c.y, r, from + sweep * i as f32 / n as f32)));
        // Совпавшие соседние точки (большие координаты, малый радиус) — одна.
        pts.dedup_by(|a, b| (*a - *b).length_sq() < ARC_MIN_STEP * ARC_MIN_STEP);
        if pts.len() < 2 {
            return;
        }
        path.add_open_points(pts);
        path.stroke_open(feather, &ps, mesh);
    }
    hex::flush_mesh(painter, meshes, i);
}

/// Кольцо прогресса внутри края круга `c, r`: штрих 2·k, внешний край — на
/// [`RING_INSET`] внутри формы (контур и фокус 1 px у края, зазор 0,75):
/// фокус — отдельный контур и с прогрессом (B1), за форму ничего не выходит.
fn progress_ring(
    painter: &Painter,
    arcs: &RefCell<ArcMeshes>,
    c: Pos2,
    r: f32,
    v: f32,
    k: f32,
    color: Color32,
) {
    let w = 2.0 * k;
    arc(
        painter,
        arcs,
        c,
        r - RING_INSET - w * 0.5,
        (-90.0, 360.0 * v),
        Stroke::new(w, color),
    );
}

/// Внешний край кольца прогресса орбиты — внутри края формы на контур 1 px
/// и зазор 0,75 pt (как у сот, B1).
const RING_INSET: f32 = 1.75;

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
        // Штрих `CircleShape` — снаружи радиуса: кольцо `r − 1 ..= r`.
        let s = Stroke::new(1.0, mul(st.fg_dim, a));
        painter.circle_stroke(at, (r - 1.0).max(0.5), s);
    }
}

/// Отметка переключателя веера — квадрат со стороной `2r` (в веере нет
/// кругов: «только прямые линии»): включён — заливка акцентом, выключен —
/// контур 1 px внутри квадрата.
fn toggle_mark_sq(painter: &Painter, at: Pos2, r: f32, on: bool, st: &RadialStyle, a: f32) {
    let rect = Rect::from_center_size(at, vec2(2.0 * r, 2.0 * r));
    if on {
        painter.rect_filled(rect, 0.0, mul(st.accent, a));
    } else {
        let s = Stroke::new(1.0, mul(st.fg_dim, a));
        painter.rect_stroke(rect, 0.0, s, StrokeKind::Inside);
    }
}

/// Зазор отметки переключателя от строки подписи, pt при масштабе 1.
const MARK_GAP: f32 = 3.0;

/// Добавка к ширине подписи переключателя при подборе столбца «значок над
/// подписью»: отметка (сторона `2r`) с зазором — слева от строки, подпись
/// остаётся по центру столбца, поэтому место — с обеих сторон.
#[must_use]
fn mark_pad(r: f32, s: f32) -> f32 {
    2.0 * (2.0 * r + MARK_GAP * s)
}

/// Центр отметки переключателя (сторона `2r`) у столбца со значком в `ic`
/// высотой `ich`: с подписью (центр строки `lc`, ширина текста `tw`) — слева
/// от строки на её высоте (место — [`mark_pad`]), без подписи — под значком.
/// Ни подпись, ни значок отметка не задевает.
#[must_use]
fn mark_at(ic: Pos2, ich: f32, label: Option<(Pos2, f32)>, r: f32, s: f32) -> Pos2 {
    match label {
        Some((lc, tw)) => Pos2::new(lc.x - 0.5 * tw - MARK_GAP * s - r, lc.y),
        // Значок — по чернилам в своей рамке `ich`: 1 pt от рамки хватает
        // (у веера — прежние 13 pt от центра значка, вид v7).
        None => ic + vec2(0.0, 0.5 * ich + s + r),
    }
}

/// Три квадрата «ещё…» веера вместо точек: сторона `2·r`, шаг `step`.
fn more_squares(painter: &Painter, at: Pos2, r: f32, step: f32, color: Color32) {
    for dx in [-step, 0.0, step] {
        let rect = Rect::from_center_size(at + vec2(dx, 0.0), vec2(2.0 * r, 2.0 * r));
        painter.rect_filled(rect, 0.0, color);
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
    /// Позы мест кадра (`Engine::presentation`): `poses[i]` ↔ `slots[i]`.
    poses: &'f [Pose],
    radial: &'r Radial<'a, A>,
    /// Кэш галлей кадра.
    tc: &'p TextCell,
    center: Pos2,
    k: f32,
    /// Множитель выключенной панели.
    fade: f32,
    /// Лупа и параллакс поля сот кадра (у других видов — нет).
    lens: hex::FieldLens,
    /// Меши дуг кадра (B4).
    arcs: &'p RefCell<ArcMeshes>,
}

/// Нарисовать кадр панели. Зовётся после ввода и команд (кадр движка уже
/// итоговый). Возвращает долю раскрытия `0..=1` (popup по нулю перестаёт рисоваться).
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
    let ctx = ui.ctx();
    // Доли анимаций и позы целей — тем же вычислителем, что и регистрация
    // (A1): нарисованное — ровно то, во что попадёт следующее нажатие.
    let t = present_frame(ctx, engine, &mut mem.timing, &inp);
    let tc = TextCell::new(std::mem::take(&mut mem.texts));
    tc.borrow_mut().begin(painter);
    mem.arcs.next = 0;
    let arcs = RefCell::new(std::mem::take(&mut mem.arcs));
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
        poses: &engine.presentation().slots,
        radial,
        tc: &tc,
        center: inp.square.center(),
        // Веер — свой масштаб текстов и значков (`s`, макет: кегли не
        // мельчают с подгонкой `k`).
        k: if inp.view == ViewKind::Wheel {
            // Колесо — свой масштаб `k` (не мельче 0,6: кегли читаются).
            wheel::wheel_k(inp.square.width()).max(0.6)
        } else {
            inp.fan
                .map_or_else(|| scale_of(inp.square.width()), |f| f.d.s)
        },
        fade: if inp.enabled { 1.0 } else { PANEL_DISABLED },
        arcs: &arcs,
    };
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
            paint_nodes(ctx, &sc, &mut mem.live, lt);
        }
        ViewKind::Orbit => {}
        ViewKind::Fan(_) => fan::paint_fan(ctx, &sc, engine, &mut mem.live, &mut mem.fan, lt, t),
        ViewKind::Wheel => {
            wheel::paint_wheel(ctx, &sc, engine, &mut mem.live, &mut mem.wheel, lt, t);
        }
    }
    if let Shape::Circle { c, r } = engine.decor().hub
        && inp.view == ViewKind::Orbit
    {
        let turn = if hub_class { 0.0 } else { t.expand };
        let hub = inp.hub;
        let hl = mem.live.see(ctx, LiveKey::Hub, hub.progress, hub.badge, lt);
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
                let fade = &mut mem.fade;
                chip::paint_list(ctx, &sc, lp, l, engine, &mut mem.live, lt, t, fade);
            }
            // Список свёрнутой панели не рисуется.
            (Some(_), _) => {}
            (None, _) if matches!(inp.view, ViewKind::Fan(_)) => {
                // Дети веера — значки 14 (макет), не значки ячеек.
                let mut kst = sc.st.clone();
                kst.icon_size = fan::FAN_KID_ICON * sc.k;
                let ksc = Scene { st: &kst, ..sc };
                chip::paint_chips(ctx, &ksc, engine, &mut mem.live, lt);
            }
            (None, _) if inp.view == ViewKind::Wheel => {
                // Дети колеса — значки 14, не значки секторов.
                let mut kst = sc.st.clone();
                kst.icon_size = wheel::WHEEL_KID_ICON * sc.k;
                let ksc = Scene { st: &kst, ..sc };
                chip::paint_chips(ctx, &ksc, engine, &mut mem.live, lt);
            }
            (None, _) => chip::paint_chips(ctx, &sc, engine, &mut mem.live, lt),
        }
        // У `HexOrbit` строки состояния нет: название и подсказка — в
        // карточке хаба (R2).
        // У веера — карточка в выемке или своя строка (`fan::paint_fan`).
        let fan_view = matches!(inp.view, ViewKind::Fan(_) | ViewKind::Wheel);
        if !sc.frame.collapsed && t.expand > 0.0 && !hexorbit && !fan_view {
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
    mem.arcs = arcs.into_inner();
    t.expand
}

/// Доли анимаций кадра и позы целей движка (`Engine::present`) по входу
/// рисования. Размещение зовёт её и до регистрации (`place::panel`).
pub(crate) fn present_frame(
    ctx: &egui::Context,
    engine: &mut Engine,
    mem: &mut TimingMemory,
    inp: &PaintInput<'_, '_>,
) -> Timing {
    let tin = TimingInput {
        style: inp.style,
        view: inp.view,
        class: inp.class,
        animate: inp.animate,
        expand: inp.expand,
    };
    let t = present::timing(
        ctx,
        &tin,
        engine.frame(),
        engine.slots().len(),
        engine.list(),
        mem,
    );
    let hub_fades = inp.expand.is_some() && inp.class != Class::Hub;
    engine.present(&t, inp.square, hub_fades);
    if engine.chip_transitions() {
        // Кадры — только пока идёт уход или возврат чипа (A2).
        ctx.request_repaint();
    }
    t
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
    arc(p, sc.arcs, sc.center, ring, (-90.0, 360.0 * t.ring), draw);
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
    let (now, pdt, sdt) = ctx.input(|i| (i.time, i.predicted_dt, i.stable_dt));
    // Гаснет и появляется плавно только при смене страницы (идёт её
    // вылет); первый выбор и снятие выбора — сразу, как раньше.
    let fade_secs = if t.page < 1.0 { st.anim_secs } else { 0.0 };
    let vis = mem
        .comet_vis
        .get(target.is_some(), now, sdt, secs(fade_secs));
    if 0.0 < vis && vis < 1.0 {
        ctx.request_repaint();
    }
    let vis = anim::linear(vis, target.is_some());
    let move_secs = secs(st.anim_secs * COMET_K);
    if let Some(target) = target {
        match mem.comet {
            // Первое появление или возвращение погасшей — сразу на месте.
            None => {
                mem.comet = Some(Comet {
                    from: target,
                    to: target,
                });
                mem.comet_k = anim::Tween::at(1.0);
            }
            Some(_) if mem.comet_hidden => {
                mem.comet = Some(Comet {
                    from: target,
                    to: target,
                });
                mem.comet_k = anim::Tween::at(1.0);
            }
            Some(c) if anim::shortest_angle_delta(c.to, target).abs() >= 1e-3 => {
                // Новая цель: перелёт с текущего положения.
                let cur = c.at(mem.comet_k.get(now, pdt, move_secs));
                mem.comet = Some(Comet {
                    from: cur,
                    to: anim::accumulate_angle(cur, target),
                });
                mem.comet_k.restart(0.0, 1.0, now);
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
    let k_move = mem.comet_k.get(now, pdt, move_secs);
    if k_move != 1.0 {
        ctx.request_repaint();
    }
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
) {
    let nodes = sc.radial.nodes_slice();
    for (i, (slot, item)) in sc.slots.iter().zip(&sc.frame.items).enumerate() {
        // Поза — общая с регистрацией (A1): раскрытие и вылет после смены
        // страницы — одна ступенька (`present::slot_pose`).
        let Some(pose) = sc.poses.get(i).filter(|p| p.shown()) else {
            continue;
        };
        // Свободные слоты — заглушки сотовых видов, не узлы кольца.
        if matches!(item.kind, ItemKind::Free { .. }) {
            continue;
        }
        let key = item.key();
        let f = item.flags;
        let on = matches!(item.kind, ItemKind::Nav { .. }) || f.enabled;
        let p = pose.p;
        let data = match item.kind {
            ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
            ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
        };
        let live = match data {
            Some(d) => lm.see(ctx, LiveKey::Node(d.id()), chip::ring_of(d), d.badge(), lt),
            None => Live {
                ring: None,
                bump: 0.0,
            },
        };
        let np = NodePaint {
            shape: pose.shape,
            scale: pose.scale,
            alpha: (p * 2.2).min(1.0) * sc.fade * if f.dimmed { DIM } else { 1.0 },
            bg_alpha: (p * 2.2).min(1.0) * sc.fade,
            q: pose.q,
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
    let ink = compose(
        st,
        Marks {
            selected: marked,
            matched,
            focused: np.focused,
            hovered: np.hot,
            enabled: np.on,
            checked: f.checked == Some(true),
            progress: np.live.ring,
        },
    );
    if matched {
        p.circle_stroke(
            pos,
            rr + 2.5 * k,
            Stroke::new(3.0 * k, mul(st.accent, 0.16 * a)),
        );
    }
    fill_shape(p, np.shape, bg, mul(ink.border, a));
    if let Some(fc) = ink.focus {
        focus_outline(p, np.shape, mul(fc, a));
    }
    let fg = mul(ink.icon, a);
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
                progress_ring(p, sc.arcs, pos, rr, v, k, mul(ink.progress, a));
            }
            if let Some(t) = np.hold {
                // Удержание — кольцо внутри кольца прогресса, внутри формы.
                let hold = mul(st.fg_hover, a);
                progress_ring(p, sc.arcs, pos, rr - 3.0 * k, t, k, hold);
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
    let mode = label_mode(sc);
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
        progress_ring(p, sc.arcs, hc, hr, v, k, mul(st.accent, fade));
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

    /// Дуга исчезающе малого радиуса (узел в начале вылета, скачок `dt`)
    /// не даёт не конечных вершин: стресс 10⁶ кадров нашёл полосы, у
    /// которых все точки пути совпали в `f32` (нулевые нормали epaint).
    #[test]
    fn tiny_arc_is_finite() {
        let arcs = RefCell::new(ArcMeshes::default());
        let out = Rig::new([1000.0, 700.0]).frame(vec![], |ui| {
            let p = ui.painter();
            let c = pos2(727.6, 384.7);
            for i in 0..300 {
                let r = 1e-9_f32 * 1.1_f32.powi(i);
                for (from, sweep) in [(-90.0, 15.0), (-90.0, 40.0), (10.0, 200.0), (0.0, 360.0)] {
                    arcs.borrow_mut().next = 0;
                    arc(
                        p,
                        &arcs,
                        c,
                        r,
                        (from, sweep),
                        Stroke::new(2.0, Color32::RED),
                    );
                }
            }
        });
        for s in out.flat() {
            if let EShape::Mesh(m) = s {
                for v in &m.vertices {
                    assert!(v.pos.is_finite(), "{:?}", v.pos);
                }
            }
        }
    }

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
        // Штрих круга в epaint 0.37 — снаружи радиуса; внешний край сглаживания
        // (полпикселя при ppp = 1) — край формы.
        assert!((circle.radius + circle.stroke.width + 0.5 - 20.0).abs() < 1e-4);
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

    /// B1: таблица `selected × progress{нет, 0, 0,5, 1} × focused × hovered ×
    /// matched × disabled` для тёмного и светлого стилей:
    /// - с прогрессом (`> 0`) акцентная линия одна — полоса прогресса;
    ///   контур выбора спокойный (не акцент), выбор — акцентным значком;
    /// - без прогресса (и при 0) выбор и совпадение — акцентный контур;
    /// - фокус — всегда отдельный контур `focus_ring`;
    /// - выбранный отличим от невыбранного при любом прогрессе (и при 100 %);
    /// - выключенный — значок `fg_disabled`;
    /// - наведение без выбора — контур `fg_dim`, значок `fg_hover`.
    #[test]
    fn compose_table() {
        for st in [
            RadialStyle::from_visuals(&egui::Visuals::dark()),
            RadialStyle::from_visuals(&egui::Visuals::light()),
        ] {
            let calm = st.line.lerp_to_gamma(st.fg, CALM_MIX);
            assert_ne!(calm, st.accent);
            assert_ne!(calm, st.line, "спокойный контур отличим от покоя");
            let mut n = 0;
            for bits in 0..32u32 {
                let b = |i: u32| bits & (1 << i) != 0;
                for progress in [None, Some(0.0), Some(0.5), Some(1.0)] {
                    let m = Marks {
                        selected: b(0),
                        focused: b(1),
                        hovered: b(2),
                        matched: b(3),
                        enabled: !b(4),
                        checked: false,
                        progress,
                    };
                    let ink = compose(&st, m);
                    let ctx = format!("{m:?}");
                    let has = progress.is_some_and(|v| v > 0.0);
                    let marked = m.selected || m.matched;
                    assert_eq!(ink.progress, st.accent, "{ctx}");
                    if has {
                        assert_ne!(ink.border, st.accent, "{ctx}: двойной акцент");
                    }
                    match (marked, has) {
                        (true, true) => assert_eq!(ink.border, calm, "{ctx}"),
                        (true, false) => assert_eq!(ink.border, st.accent, "{ctx}"),
                        (false, _) if m.hovered => assert_eq!(ink.border, st.fg_dim, "{ctx}"),
                        (false, _) => assert_eq!(ink.border, st.line, "{ctx}"),
                    }
                    assert_eq!(ink.focus, m.focused.then_some(st.focus_ring), "{ctx}");
                    let icon = if !m.enabled {
                        st.fg_disabled
                    } else if m.selected {
                        st.accent
                    } else if m.hovered {
                        st.fg_hover
                    } else {
                        st.fg
                    };
                    assert_eq!(ink.icon, icon, "{ctx}");
                    // Выбор различим при любом прогрессе.
                    if m.selected && m.enabled {
                        let other = compose(
                            &st,
                            Marks {
                                selected: false,
                                ..m
                            },
                        );
                        assert_ne!(ink, other, "{ctx}: выбор не различим");
                    }
                    n += 1;
                }
            }
            assert_eq!(n, 128);
            // Отметка переключателя — акцентный значок и без выбора.
            let on = compose(
                &st,
                Marks {
                    enabled: true,
                    checked: true,
                    ..Marks::default()
                },
            );
            assert_eq!(on.icon, st.accent);
        }
    }

    /// B1: кольцо прогресса орбиты (и удержания) — внутри формы и не
    /// заходит на контур/фокус 1 px у края: вершины меша после тесселяции не
    /// дальше `r − 1` (с растушёвкой), при 0,35/0,62/1.
    #[test]
    fn progress_ring_clear_of_contour() {
        let (c, r) = (pos2(100.0, 100.0), 26.0);
        let col = Color32::from_rgb(10, 120, 250);
        for v in [0.35_f32, 0.62, 1.0] {
            for k in [1.0_f32, 0.5] {
                let arcs = RefCell::new(ArcMeshes::default());
                let out = Rig::new([200.0, 200.0]).frame(vec![], |ui| {
                    progress_ring(ui.painter(), &arcs, c, r, v, k, col);
                });
                let shapes = out.flat();
                assert!(!shapes.is_empty(), "v={v}: кольцо есть");
                for s in shapes {
                    let EShape::Mesh(mesh) = s else {
                        panic!("дуга — меш: {s:?}");
                    };
                    for vert in &mesh.vertices {
                        let d = (vert.pos - c).length();
                        assert!(d <= r - 1.0 + 1e-3, "v={v} k={k}: вершина на {d}");
                    }
                }
            }
        }
    }

    /// Покрытие точки `p` мешем: композиция всех треугольников, накрывающих
    /// её, «поверх» (альфа вершин интерполируется барицентрически) —
    /// `1 − Π(1 − αᵢ)`. Наложение двух треугольников даёт `2α − α²` (шов).
    fn coverage(mesh: &egui::epaint::Mesh, p: Pos2) -> f32 {
        let mut keep = 1.0_f32;
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| mesh.vertices[i as usize]);
            let (pa, pb, pc) = (a.pos, b.pos, c.pos);
            let det = (pb.x - pa.x) * (pc.y - pa.y) - (pc.x - pa.x) * (pb.y - pa.y);
            if det.abs() < 1e-9 {
                continue;
            }
            let l1 = ((pb.x - p.x) * (pc.y - p.y) - (pc.x - p.x) * (pb.y - p.y)) / det;
            let l2 = ((pc.x - p.x) * (pa.y - p.y) - (pa.x - p.x) * (pc.y - p.y)) / det;
            let l3 = 1.0 - l1 - l2;
            if l1 < 0.0 || l2 < 0.0 || l3 < 0.0 {
                continue;
            }
            let alpha = (l1 * f32::from(a.color.a())
                + l2 * f32::from(b.color.a())
                + l3 * f32::from(c.color.a()))
                / 255.0;
            keep *= 1.0 - alpha;
        }
        1.0 - keep
    }

    /// B4: дуга — одна связная полоса в меше пула, без швов: при
    /// непрозрачности 0,1/0,5/0,9 покрытие ни в одной точке (сетка 0,25 pt со
    /// сдвигом от рёбер) не больше непрозрачности цвета — треугольники не
    /// накладываются (у отдельных сегментов стык давал бы `2α − α²`); меш —
    /// те же вершины, что тесселяция `PathShape::line` из тех же точек
    /// (растр прежний). Доли 1e-4, 0,5, 1 − 1e-4, 1; полный круг замкнут.
    #[test]
    fn arc_mesh_has_no_seams_and_matches_path_shape() {
        let (c, r) = (pos2(100.0, 100.0), 30.0);
        for alpha in [0.1_f32, 0.5, 0.9] {
            let col = Color32::from_rgb(40, 120, 250).gamma_multiply(alpha);
            for v in [1e-4_f32, 0.5, 1.0 - 1e-4, 1.0] {
                let arcs = RefCell::new(ArcMeshes::default());
                let stroke = Stroke::new(2.0, col);
                let out = Rig::new([200.0, 200.0]).frame(vec![], |ui| {
                    arc(ui.painter(), &arcs, c, r, (-90.0, 360.0 * v), stroke);
                });
                let meshes: Vec<_> = out
                    .flat()
                    .into_iter()
                    .filter_map(|s| match s {
                        EShape::Mesh(m) => Some(m),
                        _ => None,
                    })
                    .collect();
                assert_eq!(meshes.len(), 1, "α={alpha} v={v}: один меш");
                let mesh = &meshes[0];
                let a_max = f32::from(col.a()) / 255.0;
                let mut y = c.y - r - 3.0 + 0.113;
                while y < c.y + r + 3.0 {
                    let mut x = c.x - r - 3.0 + 0.071;
                    while x < c.x + r + 3.0 {
                        let cov = coverage(mesh, pos2(x, y));
                        assert!(cov <= a_max + 2e-3, "α={alpha} v={v} ({x}, {y}): {cov}");
                        x += 0.25;
                    }
                    y += 0.25;
                }
                // Неполная дуга — те же вершины, что `PathShape::line`.
                if v < 359.9 / 360.0 {
                    let n = ((v * 64.0).ceil() as usize).max(2);
                    let pts: Vec<Pos2> = (0..=n)
                        .map(|i| geom::polar(c.x, c.y, r, -90.0 + 360.0 * v * i as f32 / n as f32))
                        .collect();
                    let mut tess = egui::epaint::Tessellator::new(
                        1.0,
                        egui::epaint::TessellationOptions::default(),
                        [1, 1],
                        vec![],
                    );
                    let mut want = egui::epaint::Mesh::default();
                    tess.tessellate_shape(EShape::Path(PathShape::line(pts, stroke)), &mut want);
                    assert_eq!(want.vertices.len(), mesh.vertices.len());
                    for (a, b) in want.vertices.iter().zip(&mesh.vertices) {
                        assert!((a.pos - b.pos).length() < 1e-4 && a.color == b.color);
                    }
                    assert_eq!(want.indices, mesh.indices);
                }
            }
        }
    }

    /// B4: меши дуг переиспользуются: после прогрева у 1, 8 и 64 дуг за кадр
    /// буферы вершин и индексов те же (те же указатели, без выделений), пока
    /// вывод кадра отпущен; удержанный вывод — новый буфер (запасной путь).
    #[test]
    fn arc_meshes_are_pooled() {
        let (c, r) = (pos2(100.0, 100.0), 30.0);
        for count in [1usize, 8, 64] {
            let arcs = RefCell::new(ArcMeshes::default());
            let rig = Rig::new([200.0, 200.0]);
            let draw = |ui: &mut Ui| {
                arcs.borrow_mut().next = 0;
                for i in 0..count {
                    let v = 0.2 + 0.7 * (i as f32 / count as f32);
                    let stroke = Stroke::new(2.0, Color32::RED);
                    arc(ui.painter(), &arcs, c, r, (-90.0, 360.0 * v), stroke);
                }
            };
            let ptrs = |a: &ArcMeshes| -> Vec<(usize, usize)> {
                a.meshes
                    .iter()
                    .map(|m| (m.vertices.as_ptr() as usize, m.indices.as_ptr() as usize))
                    .collect()
            };
            for _ in 0..3 {
                drop(rig.frame(vec![], draw));
            }
            let before = ptrs(&arcs.borrow());
            assert_eq!(before.len(), count);
            for _ in 0..5 {
                drop(rig.frame(vec![], draw));
                assert_eq!(ptrs(&arcs.borrow()), before, "{count}: буферы те же");
            }
            // Вывод удержан — меш заменяется новым, старый кадр не портится.
            let held = rig.frame(vec![], draw);
            let _next = rig.frame(vec![], draw);
            assert_eq!(held.flat().len(), count);
        }
    }
}
