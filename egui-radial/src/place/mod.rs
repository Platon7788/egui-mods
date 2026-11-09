//! Размещения панели (спека §6): размер [`Size`] и общий кадр панели над
//! движком.
//!
//! Встроенные размещения — в [`inline`] (`show` выделяет квадрат, `show_in`
//! только рисует и регистрирует узлы); слои над миром — [`hud`]
//! (`show_hud`, постоянный) и [`popup`] (`show_popup`, открывается по
//! параметру); общая механика слоя — [`layer`]; рамка, положение и
//! закрепление HUD (чистая математика) — [`pin`]. Билдер вида —
//! `crate::orbit::Orbit`, рисование — `crate::paint`.

pub(crate) mod hud;
pub(crate) mod inline;
pub(crate) mod layer;
pub(crate) mod list;
pub mod pin;
pub(crate) mod popup;
pub(crate) mod registry;

use egui::{Align2, Context, Id, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

use crate::RadialOutput;
use crate::arrange::{self, Arrangement, HubKind, Params, Quadrant};
use crate::engine::a11y::{self, PanelRole};
use crate::engine::command::Command;
use crate::engine::controls::{self, ControlsInput, ControlsMemory};
use crate::engine::frame::{FrameInput, ItemKind, Target, TargetKey};
use crate::engine::gesture::{self, GestureStep};
use crate::engine::input::{self, InputMemory, InputOptions};
use crate::engine::keys::{self, KeyInput, KeyMemory};
use crate::engine::pan::{self, PanMemory};
use crate::engine::{Engine, WheelMemory};
use crate::fan::Corner;
use crate::geom::{self, Class};
use crate::model::{Focus, Radial};
use crate::paint::{self, PaintInput, PaintMemory};
use crate::state::RadialState;
use crate::style::RadialStyle;
use crate::view::{Core, ViewKind, ViewOpts, arrangement};

/// Наибольший диаметр (защита от враждебных чисел).
const MAX_DIAMETER: f32 = 16384.0;

/// Размер квадрата панели (спека §4.1).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Size {
    /// Квадрат фиксированного диаметра (макет — 480 pt).
    Fixed(f32),
    /// Квадрат по меньшей конечной стороне доступной области, зажатый только
    /// сверху (`≤ max`). Меньше `min` — класс [`Class::Hub`] (рисуется только
    /// хаб), квадрат равен доступному размеру.
    Fit {
        /// Нижняя граница полноценного вида (по умолчанию 160).
        min: f32,
        /// Верхняя граница диаметра (по умолчанию 640).
        max: f32,
    },
}

impl Default for Size {
    fn default() -> Self {
        Self::Fit {
            min: geom::FIT_MIN_DEFAULT,
            max: geom::FIT_MAX_DEFAULT,
        }
    }
}

impl Size {
    /// Диаметр для доступной области `avail` (мусор очищается).
    #[must_use]
    pub(crate) fn diameter(self, avail: Vec2) -> f32 {
        match self {
            Self::Fixed(d) => positive_or(d, arrange::BASE_DIAMETER).min(MAX_DIAMETER),
            Self::Fit { min, max } => geom::fit(avail, min, max).min(MAX_DIAMETER),
        }
    }

    /// Нижняя граница полноценного вида.
    #[must_use]
    fn min(self) -> f32 {
        match self {
            Self::Fixed(_) => geom::FIT_MIN_DEFAULT,
            Self::Fit { min, .. } => non_negative_or(min, geom::FIT_MIN_DEFAULT),
        }
    }
}

/// Масштаб вида (R-F3): `k`, сторона квадрата вида и диаметр метрик стиля
/// и класса размера.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewScale {
    /// Масштаб вида от его базы.
    pub(crate) k: f32,
    /// Сторона квадрата вида, pt.
    pub(crate) side: f32,
    /// Диаметр для `scaled_style` и `geom::class` (`480·k`).
    pub(crate) diameter: f32,
    /// У вида своя база (не 480): квадрат вида не больше её.
    pub(crate) own_base: bool,
}

/// Масштаб вида со стороной квадрата размещения `d` и базой `base`
/// (`Arrangement::base_side`, R-F3). База 480 (орбита, соты) — прежнее
/// поведение: `k = d/480`, сторона — `d` (вид растёт до `Size::Fit { max }`),
/// мусор `d` проходит как раньше (его чистит `scaled_style`). Своя база
/// (веер 317, колесо 364) — `k = min(1, d/base)`, сторона `k·base`, диаметр
/// метрик `480·k`; мусорный или отрицательный `d` — `k = 1`; мусорная база —
/// как 480.
#[must_use]
pub(crate) fn view_scale(d: f32, base: f32) -> ViewScale {
    let base = positive_or(base, arrange::BASE_DIAMETER).min(MAX_DIAMETER);
    if base == arrange::BASE_DIAMETER {
        return ViewScale {
            k: d / arrange::BASE_DIAMETER,
            side: d,
            diameter: d,
            own_base: false,
        };
    }
    let k = if d.is_finite() && d >= 0.0 {
        (d / base).min(1.0)
    } else {
        1.0
    };
    ViewScale {
        k,
        side: k * base,
        diameter: k * arrange::BASE_DIAMETER,
        own_base: true,
    }
}

/// Сторона квадрата прижима колеса при диаметре `d` и пропорциях `g`
/// (R-W3): с полосой плиток у `Tiles` (с подложкой над ней при `plate`), без
/// неё у `Callouts` (выноски уходят от края сами).
#[must_use]
pub(crate) fn wheel_side(
    children: arrange::ChildrenStyle,
    plate: bool,
    g: arrange::wheel::WheelGeom,
    d: f32,
) -> f32 {
    let wd = arrange::wheel::WheelDims::of(view_scale(d, arrange::wheel::WHEEL_BASE).k, g);
    match children {
        arrange::ChildrenStyle::Callouts => wd.side_callouts(),
        _ if plate => wd.side_plate(),
        _ => wd.side(),
    }
}

/// Квадрат диаметра `d` в области `area` по `align`. Не конечная сторона
/// области (высота в вертикальном `ScrollArea`) заменяется диаметром.
#[must_use]
pub(crate) fn place_square(area: Rect, d: f32, align: Align2) -> Rect {
    let side = |v: f32| finite_or(v, d).max(0.0);
    let min = egui::pos2(finite_or(area.min.x, 0.0), finite_or(area.min.y, 0.0));
    let frame = Rect::from_min_size(min, vec2(side(area.width()), side(area.height())));
    align.align_size_within_rect(Vec2::splat(d), frame)
}

/// Гистерезис ориентации веера у HUD, pt (R-F5): сторона по оси меняется,
/// только когда хаб ушёл за центр рамки дальше этого.
pub(crate) const ORIENT_HYST: f32 = 16.0;

/// Ориентация `Auto` веера по хабу `hub` в рамке `host` (R-F5): хаб левее
/// центра — вершина у левого края (веер раскрыт вправо), выше — у верхнего.
/// С прошлой ориентацией `prev` сторона по оси держится, пока хаб не ушёл за
/// центр дальше [`ORIENT_HYST`]; без неё — строгое сравнение (на центре —
/// правая/нижняя, как `Corner::Auto` у `show`). Мусор в хабе — прошлая
/// ориентация по этой оси (её нет — правая/нижняя); мусорная рамка — нулевая.
#[must_use]
pub(crate) fn fan_orient(hub: Pos2, host: Rect, prev: Option<Quadrant>) -> Quadrant {
    let c = pin::sanitize_rect(host, Rect::ZERO).center();
    let side = |v: f32, mid: f32, was: Option<bool>| {
        if !v.is_finite() {
            return was.unwrap_or(false);
        }
        match was {
            Some(true) => v <= mid + ORIENT_HYST,
            Some(false) => v < mid - ORIENT_HYST,
            None => v < mid,
        }
    };
    Quadrant::from_sides(
        side(hub.x, c.x, prev.map(Quadrant::left)),
        side(hub.y, c.y, prev.map(Quadrant::top)),
    )
}

/// Ориентация веера у HUD (R-F6, без нового состояния): положения нет —
/// [`Corner`] вида (`Auto` — по хабу, [`fan_orient`]); `Floating` (после
/// тяги хаба) — `Auto` по хабу; `Pinned` у угла рамки — этот угол, у
/// середины стороны и центра — `Auto` по хабу с прошлой ориентацией.
#[must_use]
pub(crate) fn quadrant_for(
    corner: Corner,
    placement: Option<pin::Placement>,
    hub: Pos2,
    host: Rect,
    prev: Option<Quadrant>,
) -> Quadrant {
    use pin::Anchor as A;
    let auto = || fan_orient(hub, host, prev);
    match placement {
        None => match corner {
            Corner::TopLeft => Quadrant::TopLeft,
            Corner::TopRight => Quadrant::TopRight,
            Corner::BottomLeft => Quadrant::BottomLeft,
            Corner::BottomRight => Quadrant::BottomRight,
            Corner::Auto => auto(),
        },
        Some(pin::Placement::Floating { .. }) => auto(),
        Some(pin::Placement::Pinned { anchor, .. }) => match anchor {
            A::TopLeft => Quadrant::TopLeft,
            A::TopRight => Quadrant::TopRight,
            A::BottomLeft => Quadrant::BottomLeft,
            A::BottomRight => Quadrant::BottomRight,
            A::Top | A::Left | A::Center | A::Right | A::Bottom => auto(),
        },
    }
}

/// Угол веера по ориентации (обратное [`quadrant_for`] для явного угла).
#[must_use]
pub(crate) const fn corner_of(q: Quadrant) -> Corner {
    match q {
        Quadrant::TopLeft => Corner::TopLeft,
        Quadrant::TopRight => Corner::TopRight,
        Quadrant::BottomLeft => Corner::BottomLeft,
        Quadrant::BottomRight => Corner::BottomRight,
    }
}

/// Вход раскладки вне кадра панели — центр в нуле, квадрат `d` (стиль уже
/// под `d`), масштаб вида `k`, ориентация `quadrant`, `count` мест: форма
/// хаба и подложки для занятого свёрнутой панели, сдвига хаба и призраков.
#[must_use]
pub(crate) fn probe_params<'s>(
    style: &'s RadialStyle,
    d: f32,
    k: f32,
    quadrant: Quadrant,
    collapsed: bool,
    count: usize,
) -> Params<'s> {
    let r = Rect::from_center_size(Pos2::ZERO, Vec2::splat(d));
    Params {
        center: Pos2::ZERO,
        diameter: d,
        style,
        collapsed,
        chip_bounds: r,
        list_bounds: r,
        pan: Vec2::ZERO,
        positions: &[],
        hub_class: false,
        chip_width: None,
        scale: k,
        quadrant,
        children: arrange::ChildrenStyle::default(),
        plate: true,
        wheel: arrange::wheel::WheelGeom::default(),
        count,
    }
}

/// Память экземпляра между кадрами (в `Memory` по `Id` экземпляра).
#[derive(Clone, Debug, Default)]
struct Instance {
    engine: Engine,
    input: InputMemory,
    keys: KeyMemory,
    controls: ControlsMemory,
    paint: PaintMemory,
    /// Сдвиг поля сот (показанный, фильтр).
    pan: PanMemory,
    class: Option<Class>,
    /// Память колеса: горячий сектор, жест (`Wheel`; у остальных видов пуста).
    wheel: WheelMemory,
    /// Проход, в котором экземпляр уже показан (обнаружение двойников).
    pass: Option<u64>,
    /// Отметки показа для уборки памяти (`registry`).
    seen: registry::Seen,
    /// Итоговое эффективное состояние прошлого кадра (A7): с ним сравнивается
    /// приведённый вход, чтобы повторный ремонт того же мусора не просил кадр.
    effective: Option<Effective>,
    /// Ключ сессии последнего показа (`session(..)`; `None` — не задавался).
    session: Option<Id>,
}

impl Instance {
    /// Сменилась сессия (`session(..)`): временное состояние — к началу,
    /// как у первого показа, но анимации сразу в покое (`PaintMemory::settle`).
    /// Остаются кэш текстов и пулы рисования (ключ — содержимое), отметки
    /// реестра (`seen`, место в нём) и проход (обнаружение двойников).
    fn reset_session(&mut self, session: Id) {
        let mut paint = std::mem::take(&mut self.paint);
        paint.settle();
        *self = Self {
            paint,
            pass: self.pass,
            seen: self.seen,
            session: Some(session),
            ..Self::default()
        };
    }

    /// Идёт нажатие на виджете панели или жест колеса: захват egui (тяга,
    /// возможный клик) принадлежит её виджетам.
    fn busy(&self) -> bool {
        self.input.pressed() || self.wheel.gesture.is_some()
    }
}

/// Основа `Id` виджетов панели: без сессии — `Id` экземпляра (как было), с
/// ключом — своя у каждого ключа (`RadialOutput::widgets`).
pub(crate) fn widgets_id(instance: Id, session: Option<Id>) -> Id {
    session.map_or(instance, |s| instance.with(("egui-radial.session", s)))
}

/// Вход показа с ключом сессии `session` (до памяти размещения и движка):
/// ключ записи экземпляра `instance` сменился — временное состояние
/// сбрасывается ([`Instance::reset_session`]), фокус клавиатуры у хаба
/// прошлой сессии отдаётся, захват тяги egui её виджетами снимается.
/// Возвращает «сессия сменилась» — размещение сбрасывает и свою память
/// (HUD, popup). Первый показ (записи нет) и первый ключ у записи без ключа
/// — без сброса; без ключа — ничего (ни чтения, ни записи). Без выделений.
pub(crate) fn session_enter(ctx: &Context, instance: Id, session: Option<Id>) -> bool {
    let Some(new) = session else {
        return false;
    };
    let switched = ctx.data_mut(|d| {
        let inst = registry::instance_mut(d, instance)?;
        let old = inst.session.replace(new)?;
        if old == new {
            return None;
        }
        let busy = inst.busy();
        inst.reset_session(new);
        Some((old, busy))
    });
    let Some((old, busy)) = switched else {
        return false;
    };
    // Колесо новой вкладки под неподвижным указателем горячего не выбирает,
    // пока указатель не сдвинется (иначе кадром позже раскрылся бы сектор
    // под ним — анимация, которой пользователь не просил).
    let at = ctx.input(|i| i.pointer.hover_pos());
    ctx.data_mut(|d| {
        if let Some(inst) = registry::instance_mut(d, instance) {
            inst.wheel.still = at;
        }
    });
    // Фокус принадлежал виджету прошлой вкладки: egui снял бы его сам только
    // в конце прохода (виджета больше нет), а мир и popup в этом кадре уже
    // спрашивают, у кого фокус.
    let hub = input::widget_id(widgets_id(instance, Some(old)), TargetKey::Hub);
    ctx.memory_mut(|m| m.surrender_focus(hub));
    if busy {
        // Нажатие прошлой вкладки не продолжается тягой в новой (и не держит
        // «тянут другой виджет» до отпускания). Возможный клик egui забудет
        // сам: его виджета в следующем проходе нет.
        ctx.stop_dragging();
    }
    true
}

/// Эффективное состояние панели — то, что видит приложение после кадра:
/// выбор, раскрытие, страница, свёрнутость и сдвиг поля (у поля сот). Сдвиг —
/// битами с единым нулём (`-0.0` → `0.0`); NaN сюда не попадает — сдвиг поля
/// уже зажат (`clamp_pan`), а у остальных видов он не читается и не
/// сравнивается. Сравнение битов не паникует (`Vec2 ==` с NaN в debug
/// паникует, emath) и строго: «то же» — значит ровно то же.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Effective {
    selected: Option<u64>,
    open: Option<u64>,
    page: usize,
    collapsed: bool,
    pan: [u32; 2],
}

impl Effective {
    fn of(s: &RadialState, field: bool) -> Self {
        // `+ 0.0` даёт `0.0` из `-0.0`, остальное не меняет.
        let bits = |v: f32| (v + 0.0).to_bits();
        Self {
            selected: s.selected,
            open: s.open,
            page: s.page,
            collapsed: s.collapsed,
            pan: if field {
                [bits(s.pan.x), bits(s.pan.y)]
            } else {
                [0, 0]
            },
        }
    }
}

/// Просить ли кадр по итогу кадра панели (A7). Кадр нужен, если приложение,
/// нарисованное до панели, видело не то, что получилось:
/// - событие для приложения (`Toggled`, `Stepped`, `Action`…) — даже без
///   смены состояния;
/// - панель сама изменила состояние (команды ввода, тяга, возврат, фильтр):
///   `fin != norm`;
/// - приведение исправило вход **и** дало новый итог (`norm != last`).
///   Повторный ремонт с тем же итогом кадра не просит: иначе приложение,
///   каждый кадр пишущее один и тот же (или разный, но равносильный) мусор,
///   держало бы панель в вечной перерисовке.
///
/// Смена **допустимого** состояния самим приложением (`raw == norm`) кадра
/// не просит: приложение знает, что записало.
fn wake(
    events: bool,
    raw: Effective,
    norm: Effective,
    fin: Effective,
    last: Option<Effective>,
) -> bool {
    events || fin != norm || (norm != raw && last != Some(norm))
}

/// Анимация разрешена: билдер `animate(true)` и `anim_secs` не нулевой.
/// Нулевой (или отрицательный) `anim_secs` `normalized` заменил бы
/// умолчанием, поэтому смотрим на исходный стиль.
fn animation_on(core: &Core<'_>, base: &RadialStyle) -> bool {
    core.animate && !(base.anim_secs.is_finite() && base.anim_secs <= 0.0)
}

/// Как размещение показывает панель в этом кадре.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    /// Квадрат панели.
    pub(crate) square: Rect,
    /// Область вида: квадрат веера встаёт в её угол (R-F4), дети веера
    /// занимают её (`show_in` — весь прямоугольник; иначе — квадрат).
    pub(crate) area: Rect,
    /// Роль корня AccessKit.
    pub(crate) role: PanelRole,
    /// Границы прижима чипов (квадрат; у HUD/popup — `content_rect`).
    pub(crate) chip_bounds: Rect,
    /// Рамка списка детей класса `Tiny` (окно; у HUD — `Host`).
    pub(crate) list_bounds: Rect,
    /// Режим фокуса (умолчание размещения уже подставлено).
    pub(crate) focus: Focus,
    /// Запрос фокуса хабу в этом кадре (`Orbit::request_focus`, захват popup).
    pub(crate) request_focus: bool,
    /// Esc и без фокуса панели, если фокуса нет ни у кого (popup).
    pub(crate) escape_unfocused: bool,
    /// Нажатие хаба вне класса `Hub` не сворачивает, а отмечается в
    /// [`Extra::hub_pressed`] (popup: хаб-«×» закрывает).
    pub(crate) hub_closes: bool,
    /// Ввод и клавиатура; `false` — только рисование (закрывающийся popup).
    pub(crate) interactive: bool,
    /// Цель анимации раскрытия вместо `!collapsed` (popup: `open`).
    pub(crate) expand: Option<bool>,
    /// Начать «с чистого листа»: чипы закрыты, roving — хаб, чипы прошлого
    /// показа не доигрываются (popup в кадре открытия).
    pub(crate) reset: bool,
    /// Прокол углов прямоугольников (Ф1): HUD — углы вне форм пропускают
    /// ввод миру; встроенные и popup — поглощают (R-C3).
    pub(crate) puncture: bool,
    /// Ориентация веера, решённая размещением (HUD, popup — R-F5): квадрат
    /// вида — сам `square`. `None` — по углу вида в области (R-F4).
    pub(crate) quadrant: Option<Quadrant>,
    /// Кадр открытия popup: если в нём зажата кнопка указателя, у колеса
    /// начинается жест (R-W7). У остальных размещений — `false`.
    pub(crate) opening: bool,
    /// Встроенное размещение (`show`, `show_in`): колесо с плитками ужимается
    /// так, чтобы подложка и плитки легли в квадрат (`arrange::wheel::fit_k`);
    /// у HUD и popup — `false` (их квадрат прижимается к рамке целиком).
    pub(crate) fit_drawn: bool,
    /// Встроенное размещение: панель целиком вне обрезки своего `Ui` фигур не
    /// отдаёт (аудит A3; ввод, клавиатура и AccessKit — как у видимой). У
    /// HUD и popup — `false`.
    pub(crate) cull: bool,
}

impl Place {
    /// Встроенное размещение в квадрате `square`; список детей класса
    /// `Tiny` — в окне `screen` (`ctx.content_rect()`).
    pub(crate) fn inline(core: &Core<'_>, square: Rect, screen: Rect) -> Self {
        Self {
            square,
            area: square,
            role: PanelRole::Navigation,
            chip_bounds: square,
            list_bounds: screen,
            focus: core.focus.unwrap_or(Focus::Tab),
            request_focus: core.request_focus,
            escape_unfocused: false,
            hub_closes: false,
            interactive: true,
            expand: None,
            reset: false,
            puncture: false,
            quadrant: None,
            opening: false,
            fit_drawn: true,
            cull: true,
        }
    }

    /// Слой над миром (HUD, popup): чипы прижаты к `content`, остальное —
    /// как у встроенных; особенности popup задаёт он сам поверх.
    pub(crate) fn layer(
        core: &Core<'_>,
        square: Rect,
        content: Rect,
        role: PanelRole,
        focus: Focus,
    ) -> Self {
        Self {
            role,
            chip_bounds: content,
            list_bounds: content,
            focus,
            fit_drawn: false,
            cull: false,
            ..Self::inline(core, square, content)
        }
    }
}

/// Что панель сообщает размещению сверх [`RadialOutput`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Extra {
    /// Прямоугольник показанного под указателем (цель или подложка, по
    /// геометрии — не по наведению egui, A5) — для `Areas::set_state` слоя
    /// HUD/popup.
    pub(crate) hot_rect: Option<Rect>,
    /// Ограничивающий прямоугольник хаба.
    pub(crate) hub_rect: Rect,
    /// Нажатие закреплено на хабе (перенос HUD).
    pub(crate) pressing_hub: bool,
    /// Второй Esc (чипов нет).
    pub(crate) escaped: bool,
    /// Нажат хаб при `Place::hub_closes`.
    pub(crate) hub_pressed: bool,
    /// В этом кадре было нажатие (любой кнопкой), не доставшееся ни одному
    /// виджету панели (ушло миру).
    pub(crate) pressed_outside: bool,
    /// Доля раскрытия после рисования.
    pub(crate) expand: f32,
    /// Мест в кадре (ячеек веера — подложка призраков HUD).
    pub(crate) cells: usize,
    /// Жест колеса отменён в этом кадре потерей фокуса окна
    /// (`FocusLoss::CloseMidGesture` у popup).
    pub(crate) gesture_focus_lost: bool,
}

impl Default for Extra {
    fn default() -> Self {
        Self {
            hot_rect: None,
            hub_rect: Rect::NOTHING,
            pressing_hub: false,
            escaped: false,
            hub_pressed: false,
            pressed_outside: false,
            expand: 0.0,
            cells: 0,
            gesture_focus_lost: false,
        }
    }
}

/// Неизменный вход кадра панели (после первого `Engine::run`).
struct Pass<'p, 'a, 'r, A> {
    ctx: &'p Context,
    core: &'p Core<'a>,
    arr: &'static dyn Arrangement,
    place: &'p Place,
    /// Основа `Id` виджетов ([`widgets_id`]).
    widgets: Id,
    radial: &'p Radial<'r, A>,
    params: &'p Params<'p>,
    fin: &'p FrameInput<'p>,
    class: Class,
    /// Преобразование слоя панели или списка недопустимо (A8): ввод
    /// указателя не исполняется.
    refused: bool,
}

impl<A: Clone> Pass<'_, '_, '_, A> {
    fn hub_only(&self, e: &Engine) -> bool {
        e.frame().collapsed || self.class == Class::Hub
    }

    /// Прогнать команды на движке (если есть) без повторной сборки кадра
    /// (кадр собран первым `Engine::run` этого же вызова); `true` —
    /// состояние изменилось.
    fn run(
        &self,
        inst: &mut Instance,
        state: &mut RadialState,
        cmds: &[Command],
        out: &mut RadialOutput<A>,
    ) -> bool {
        !cmds.is_empty()
            && inst.engine.run_more(
                self.arr,
                self.params,
                self.radial,
                state,
                self.fin,
                cmds,
                &mut out.events,
            )
    }

    /// `Expand`/`Collapse` AccessKit у колеса (R-W6): раскрытое — горячий
    /// сектор, а не `RadialState::open`, поэтому команды запросов с
    /// индекса `from` исполняются здесь: `Expand` сектора с детьми делает
    /// его горячим, `Collapse` снимает горячий (дети — кадром ниже).
    fn wheel_expand(&self, inst: &mut Instance, cmds: &mut Vec<Command>, from: usize) {
        let frame = inst.engine.frame();
        let mut changed = false;
        let mut i = from;
        while i < cmds.len() {
            match cmds[i] {
                Command::Expand(key) => {
                    let ok = match frame.resolve_key(key) {
                        Some(t @ Target::Slot(_)) => frame
                            .target_data(self.radial, t)
                            .filter(|(_, r)| r.flags.enabled && r.flags.has_children)
                            .map(|(_, r)| r.id),
                        _ => None,
                    };
                    if let Some(id) = ok.filter(|&id| inst.wheel.hot != Some(id)) {
                        inst.wheel.hot = Some(id);
                        changed = true;
                    }
                    cmds.remove(i);
                }
                Command::CloseChips => {
                    changed |= inst.wheel.hot.take().is_some();
                    cmds.remove(i);
                }
                _ => i += 1,
            }
        }
        if changed {
            self.ctx.request_repaint();
        }
    }

    /// Клавиатура и AccessKit до регистрации (команды к свежему кадру):
    /// сочетания, запросы AccessKit, запрос/отказ фокуса, клавиши панели.
    /// Возвращает «второй Esc».
    fn keyboard(&self, inst: &mut Instance, kin: &KeyInput, cmds: &mut Vec<Command>) -> bool {
        let ctx = self.ctx;
        keys::shortcuts(ctx, self.radial, &mut inst.keys, kin, cmds);
        if kin.enabled {
            let n0 = cmds.len();
            a11y::poll(
                ctx,
                &inst.engine,
                self.widgets,
                kin.hub,
                self.place.focus,
                &mut inst.keys,
                cmds,
            );
            if self.fin.open_override.is_some() {
                self.wheel_expand(inst, cmds, n0);
            }
        }
        keys::request(ctx, kin);
        keys::before(
            ctx,
            self.arr,
            self.radial,
            &inst.engine,
            &mut inst.keys,
            kin,
            cmds,
        );
        inst.keys.take_escaped()
    }

    /// Регистрация целей в корне панели `pui` с описанием для AccessKit,
    /// фильтр фокуса. Возвращает ввод кадра и «хаб в фокусе».
    fn pointer(
        &self,
        pui: &mut Ui,
        lui: Option<&mut Ui>,
        inst: &mut Instance,
        kin: &KeyInput,
        backdrop: Option<Rect>,
        pan: Option<Rect>,
        culled: bool,
    ) -> (input::Interactions, bool) {
        let ctx = self.ctx;
        let hub_focusable = keys::hub_focusable(ctx, kin);
        let focused_before = ctx.memory(|m| m.has_focus(kin.hub));
        let roving = inst.keys.roving();
        let opts = InputOptions {
            hub_only: kin.hub_only,
            enabled: kin.enabled && !self.refused,
            hub_focusable,
            roving,
            backdrop,
            pan,
            pass: ctx.cumulative_pass_nr(),
            list_layer: lui.as_ref().map(|u| u.layer_id()),
            puncture: self.place.puncture,
            culled,
        };
        let describer = a11y::Describer {
            radial: self.radial,
            frame: inst.engine.frame(),
            panel: self.place.role,
            hub_only: kin.hub_only,
            hub_focusable,
            active: roving
                .filter(|_| focused_before)
                .map(|k| input::widget_id(self.widgets, k)),
            armed: inst.controls.armed(ctx.input(|i| i.time)),
            hub_badge: self.core.hub.badge,
            hub_progress: self.core.hub.progress,
            list: inst.engine.list().is_some(),
            focus_only_hub: inst.engine.decor().kind == HubKind::FocusOnly,
        };
        let io = input::register(
            pui,
            lui,
            &inst.engine,
            &mut inst.input,
            self.widgets,
            &opts,
            &mut |u, id, key, rect| describer.describe(u, id, key, rect),
        );
        let focused = keys::after_register(ctx, kin);
        inst.keys.note_focus(ctx.memory(|m| m.focused()));
        (io, focused)
    }
}

/// Центр лупы поля сот (R3, спайк С8): указатель в координатах слоя панели —
/// только пока egui наводит **наш** виджет поля (сота, циклический узел,
/// свободный слот, пустое место площади тяги) и нет тяги (R6). Чип, хаб,
/// список, перекрытие поля другим слоем (`Area`, окно, popup — тогда egui не
/// наводит ни одну соту) и выключенная панель лупу не включают. Хит лупа не
/// видит: регистрация уже прошла.
fn lens_pointer(
    pui: &Ui,
    opts: ViewOpts,
    live: bool,
    io: &input::Interactions,
) -> Option<egui::Pos2> {
    if opts.kind != ViewKind::HexField || !live || io.panning {
        return None;
    }
    let cell = io
        .hovered_key()
        .is_some_and(|k| matches!(k, TargetKey::Node(_) | TargetKey::Nav | TargetKey::Free(_)));
    if !cell && !(io.hovered.is_none() && io.over_pan) {
        return None;
    }
    input::layer_pointer(pui)
}

/// Смещение клетки первого совпадения фильтра от центра поля (pt при 480):
/// сам узел или, если совпал ребёнок, его родитель на поле (R8). `origin` —
/// центр поля на экране, `k` — масштаб.
fn first_match_cell<A>(
    engine: &Engine,
    radial: &Radial<'_, A>,
    origin: egui::Pos2,
    k: f32,
) -> Option<(crate::model::RadialId, Vec2)> {
    let frame = engine.frame();
    let id = frame.first_match?;
    let slot = |id| match frame.resolve_key(TargetKey::Node(id)) {
        Some(Target::Slot(i)) => engine.slots().get(i),
        _ => None,
    };
    let s = slot(id).or_else(|| radial.find(id).and_then(|v| v.parent).and_then(slot))?;
    let c = (s.shape.bounds().center() - origin) / k;
    (c.x.is_finite() && c.y.is_finite() && k > 0.0).then_some((id, c))
}

/// Запас вокруг квадрата встроенной панели при отсечении невидимой (pt при
/// масштабе 1): свечение кометы (14), контур фокуса, растушёвка.
const CULL_MARGIN: f32 = 24.0;

/// Сдвиг поля сот короче этого (pt при 480) — покой: строка состояния без
/// столкновения возвращается вниз (B3).
const PAN_REST: f32 = 0.5;

/// Кадр панели в квадрате `place.square`: движок, клавиатура и AccessKit,
/// ввод указателя, команды, рисование. Ничего не выделяет (это дело `show`).
///
/// Корень панели — дочерний `Ui` с ролью `place.role` (спека §7.8): узлы
/// регистрируются в нём и становятся его детьми в дереве AccessKit. Свой
/// виджет дочерний `Ui` регистрирует пустым (`min_rect` не растёт: только
/// `interact` и `painter`), так что попадание и сквозной ввод не меняются.
///
/// Порядок кадра: движок → сочетания, запросы AccessKit, клавиши (команды к
/// свежему кадру) → регистрация целей (клик, Enter/Space на хабе) → команды
/// указателя → roving к итоговому кадру → рисование.
pub(crate) fn panel<A: Clone>(
    core: &Core<'_>,
    opts: ViewOpts,
    ui: &mut Ui,
    instance: Id,
    place: &Place,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> (RadialOutput<A>, Extra) {
    let ctx = ui.ctx().clone();
    // Масштаб вида от его базы (R-F3): веер и колесо не растут больше своего
    // габарита — квадрат вида ужимается к центру квадрата размещения.
    let arr = arrangement(opts.kind);
    let vs = view_scale(place.square.width(), arr.base_side());
    // Колесо с плитками во встроенном размещении: подложка (оффсет
    // не масштабируется) и плитки над соседним сектором — в квадрате.
    let vs = if place.fit_drawn
        && opts.kind == ViewKind::Wheel
        && opts.children == arrange::ChildrenStyle::Tiles
        && vs.own_base
    {
        let k = arrange::wheel::fit_k(place.square.width(), vs.k, opts.plate, opts.wheel);
        ViewScale {
            k,
            side: k * arrange::wheel::WHEEL_BASE,
            diameter: k * arrange::BASE_DIAMETER,
            own_base: true,
        }
    } else {
        vs
    };
    // Веер (R-F4): квадрат — в углу области вида по ориентации, дети — во
    // всей области (и в границах чипов размещения).
    let fan = matches!(opts.kind, ViewKind::Fan(_));
    let quadrant = if let Some(q) = place.quadrant.filter(|_| fan) {
        q
    } else if fan {
        crate::fan::quadrant_for(opts.corner, core.align, core.anchor, place.area)
    } else {
        arrange::Quadrant::default()
    };
    let square = if fan {
        crate::fan::corner_square(place.area, vs.side, quadrant)
    } else if vs.own_base {
        Rect::from_center_size(place.square.center(), Vec2::splat(vs.side))
    } else {
        place.square
    };
    let chip_bounds = if fan {
        place.chip_bounds.union(place.area)
    } else {
        place.chip_bounds
    };
    // Запись экземпляра забирается из своего места `IdTypeMap` и в конце
    // кладётся обратно (без `remove_temp`/`insert_temp`: те упаковывали бы
    // `Instance` в новый `Box` каждый кадр). В месте на время кадра остаётся
    // пустая запись с номером прохода — для обнаружения двойников.
    let pass_nr = ctx.cumulative_pass_nr();
    let (mut inst, twin) = ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or_default::<Instance>(instance);
        let twin = slot.pass == Some(pass_nr);
        let inst = std::mem::take(slot);
        slot.pass = Some(pass_nr);
        (inst, twin)
    });
    if cfg!(debug_assertions) && twin {
        panic!(
            "egui-radial: два экземпляра панели на один Id {instance:?} в одном проходе — \
             задайте разные соли {}::new(..)",
            opts.kind.name()
        );
    }
    // Панель пропустила проход (скрытая вкладка, закрытая док-панель):
    // жест колеса, начатый до скрытия, не продолжается и не выбирает по
    // отпусканию, случившемуся без неё (как удержание, `engine::controls`).
    let skipped = inst.pass.is_some_and(|p| p.saturating_add(1) < pass_nr);
    inst.pass = Some(pass_nr);
    if skipped && inst.wheel.gesture.take().is_some() {
        inst.wheel.suppress = true;
    }
    // Ключ сессии (смену уже обработал `session_enter` размещения); виджеты
    // панели — от основы этой сессии.
    if core.session.is_some() {
        inst.session = core.session;
    }
    let widgets = widgets_id(instance, core.session);
    let field = opts.kind == ViewKind::HexField;
    // Вход приложения как есть (до сброса popup и приведения).
    let raw = Effective::of(state, field);
    if place.reset {
        state.open = None;
        inst.keys.set_roving(None);
        inst.keys.note_focus(None);
        inst.wheel = WheelMemory::default();
    }

    // Диаметр метрик стиля и класса — `480·k` (у видов с базой 480 — сама
    // сторона квадрата).
    let d = vs.diameter;
    let class = geom::class_with_min(d, core.size.min(), inst.class);
    // Веер ниже `FAN_K_MIN` (R-F3) ужимается равномерно, а не по макету:
    // класс не выше `Tiny` (дети списком). Колесо своей границы `Hub` при
    // `k < 0,6` не получает: приёмка в окне рисует его и мельче (кегль с
    // полом `k = 0,6`), `Hub` — по общему порогу `480·k < 160`.
    let class = match class {
        Class::Full | Class::Compact if fan && vs.k < arrange::FAN_K_MIN => Class::Tiny,
        c => c,
    };
    inst.class = Some(class);
    let base = core
        .style
        .clone()
        .unwrap_or_else(|| RadialStyle::from_visuals(ui.visuals()));
    let mut style = arrange::scaled_style(&base, d);
    // Скорость анимаций: делим времена (смысловые длительности — удержание,
    // окно AccessKit — живут не в стиле и не меняются).
    let speed = core
        .animation_speed
        .map_or(style.anim_speed, crate::style::sanitize_speed);
    style.anim_secs /= speed;
    style.stagger_ms /= speed;
    // Сдвиг поля сот (R7): в состоянии — зажатый (мусор → 0), в раскладке —
    // показанный (анимация возврата); во время тяги — сразу.
    let pan_secs = if animation_on(core, &base) {
        arrange::PAN_SECS / speed
    } else {
        0.0
    };
    let prev_shown = inst.pan.shown;
    let shown = if field {
        state.pan = arrange::clamp_pan(state.pan);
        let dragging = inst.input.panning();
        pan::shown(&ctx, &mut inst.pan, state.pan, dragging, pan_secs)
    } else {
        state.pan
    };
    let k = arrange::scale_k(d);
    // Ширины скошенных чипов сот (волна 5) — по содержимому, текстом кадра:
    // кэш галлей экземпляра взят на время раскладки (до рисования вернётся),
    // попадание кэша — без выделений.
    let texts = inst.paint.take_texts();
    let measure_painter = ui.painter().clone();
    let measure = |node: usize, child: usize| {
        radial
            .nodes_slice()
            .get(node)
            .and_then(|n| n.children().get(child))
            .map_or(style.chip_w, |c| {
                paint::chamfer_chip_width(&texts, &measure_painter, &style, d, c.data())
            })
    };
    // Веер: ширина ребёнка — ширина его имени (правило подписей ряда, R-F7).
    let kid_font = paint::FAN_KID_FONT * arrange::fan_fit(vs.side).s;
    let measure_name = |node: usize, child: usize| {
        radial
            .nodes_slice()
            .get(node)
            .and_then(|n| n.children().get(child))
            .map_or(0.0, |c| {
                paint::text_width(&texts, &measure_painter, c.data().label(), kid_font)
            })
    };
    let chamfer = matches!(opts.kind, ViewKind::HexOrbit | ViewKind::HexField);
    let chip_width = if chamfer {
        Some(arrange::ChipWidth(&measure))
    } else if fan {
        Some(arrange::ChipWidth(&measure_name))
    } else {
        None
    };
    let params = Params {
        center: square.center(),
        diameter: d,
        style: &style,
        collapsed: state.collapsed,
        chip_bounds,
        list_bounds: place.list_bounds,
        pan: shown,
        positions: &[],
        hub_class: class == Class::Hub,
        chip_width,
        scale: vs.k,
        quadrant,
        children: opts.children,
        plate: opts.plate,
        wheel: opts.wheel,
        count: 0,
    };
    // Системы координат (A8): слой панели, слой списка (экранное меню у
    // преобразованного якоря), окно в координатах списка.
    let list_layer = list::layer(instance);
    let refused = !input::layer_ok(&ctx, ui.layer_id()) || !input::layer_ok(&ctx, list_layer);
    {
        let to_h = ctx.layer_transform_to_global(ui.layer_id());
        let from_l = ctx.layer_transform_from_global(list_layer);
        let ident = egui::emath::TSTransform::IDENTITY;
        let (space, clip) = if refused {
            (ident, Rect::EVERYTHING)
        } else {
            let from_l = from_l.unwrap_or(ident);
            (from_l * to_h.unwrap_or(ident), from_l * ctx.content_rect())
        };
        inst.engine.set_surfaces(ui.layer_id(), space, clip);
    }
    // Горячий сектор колеса (R-W6): по указателю, который двигался в этом
    // кадре, и roving-цели; раскладка прошлого кадра. Раскрытие кадра — им, а
    // не `RadialState::open`.
    let wheel = opts.kind == ViewKind::Wheel;
    let wd = arrange::wheel::WheelDims::of(vs.k, opts.wheel);
    // Жест колеса (R-W7): начало (кадр открытия popup с зажатой кнопкой или
    // нажатие на своём секторе/плитке/центре и тяга), шаг, отмены.
    let mut gstep: Option<GestureStep> = None;
    let mut gesture_focus_lost = false;
    if wheel && place.interactive {
        if !ctx.input(|i| i.pointer.any_down()) {
            inst.wheel.suppress = false;
        }
        if inst.wheel.gesture.is_none() && !inst.wheel.suppress {
            let sig = || gesture::model_sig(radial, state.page);
            inst.wheel.gesture = if place.opening {
                gesture::begin_on_open(&ctx, gesture::area_id(widgets), core.filter, sig)
            } else {
                let own = inst.input.pressed_target().is_some();
                gesture::begin_on_press(&ctx, ui.layer_id(), own, core.filter, sig)
            };
        }
        if let Some(g) = inst.wheel.gesture.as_mut() {
            if gesture::model_sig(radial, state.page) != g.sig {
                g.stale = true;
            }
            let s = gesture::step(g, &ctx, ui.layer_id());
            if s == GestureStep::Cancel {
                inst.wheel.gesture = None;
                inst.wheel.suppress = true;
                gesture_focus_lost = !ctx.input(|i| i.focused);
            }
            gstep = Some(s);
        }
    } else if wheel {
        inst.wheel.gesture = None;
    }
    let in_gesture = matches!(
        gstep,
        Some(GestureStep::Continue(_) | GestureStep::Release(_))
    );
    // Горячий сектор колеса (R-W6): по указателю, который двигался в этом
    // кадре (в жесте — каждый кадр, «смах»), и roving-цели; раскладка прошлого
    // кадра. Раскрытие кадра — им, а не `RadialState::open`.
    if wheel && place.interactive {
        let (at, pressed) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_pressed()));
        // Состав или видимость сменились под неподвижным указателем (дети
        // подгрузились у сектора под ним): горячий, выбранный указателем,
        // пересчитывается, как при движении, — иначе плитки появлялись бы
        // только после сдвига мыши. Горячий клавиатуры не трогается. Раскладка
        // выбора — прошлого кадра (мест могло стать больше), поэтому выбор
        // повторяется ещё одним кадром по свежей раскладке (один кадр сверх).
        let sig = gesture::view_sig(radial, state.page);
        let remodel = sig != inst.wheel.sig && inst.wheel.by_pointer;
        inst.wheel.sig = sig;
        let repick = std::mem::replace(&mut inst.wheel.repick, remodel);
        if remodel {
            ctx.request_repaint();
        }
        // После смены сессии неподвижный указатель — не движение (покой).
        if at != inst.wheel.still {
            inst.wheel.still = None;
        }
        let still = inst.wheel.still.is_some();
        let moved = (at != inst.wheel.ptr && !still) || pressed || remodel || repick;
        // Пока у движка нет кадра (первый кадр открытия, пустая модель), выбирать
        // не из чего: движение не «съедается», иначе указатель, вставший на
        // сектор вместе с открытием, не открыл бы его детей, пока не двинется.
        inst.wheel.ptr = at.filter(|_| !inst.engine.frame().items.is_empty());
        let screen = match gstep {
            Some(GestureStep::Continue(p) | GestureStep::Release(p)) => Some(p),
            _ => at.filter(|_| moved),
        };
        let pointer = screen.and_then(|g| gesture::to_panel(&ctx, ui.layer_id(), g));
        let _ = inst.engine.wheel_hot(
            radial,
            &params,
            &mut inst.wheel,
            pointer,
            inst.keys.roving(),
            in_gesture,
        );
        if in_gesture {
            // Колесо мыши в жесте миру не уходит.
            gesture::swallow_wheel(&ctx);
        }
    } else if wheel {
        inst.wheel.hot = None;
    }
    // Фильтр на время жеста заморожен: его смена не переводит страницу
    // детей и не переназначает цель до отпускания.
    let frozen = inst
        .wheel
        .gesture
        .as_ref()
        .map(|g| std::sync::Arc::clone(&g.filter));
    // Свободные слоты — у видов с позициями и `slots(true)` (R10).
    let fin = FrameInput::new(core.capacity, frozen.as_deref().unwrap_or(core.filter))
        .with_selection(core.selection)
        .with_class(class)
        .with_positions(arr.positions(&params), opts.slots)
        // Поле сот не сворачивается (R9).
        .with_collapsible(opts.kind != ViewKind::HexField);
    let fin = if wheel {
        fin.with_open_override(inst.wheel.hot)
    } else {
        fin
    };
    let p = Pass {
        ctx: &ctx,
        core,
        arr,
        place,
        widgets,
        radial,
        params: &params,
        fin: &fin,
        class,
        refused,
    };

    let mut out = RadialOutput::default();
    let mut extra = Extra {
        gesture_focus_lost,
        ..Extra::default()
    };
    if place.interactive {
        // Колесо над списком прошлого кадра — прокрутка до раскладки этого.
        list::wheel(
            &ctx,
            &mut inst.engine,
            instance,
            radial,
            core.wheel_step,
            (pass_nr, ui.layer_id()),
        );
    }
    // Приведение к составу (и автопереход фильтра) — без команд; кадр о
    // нём решает `wake` в конце по эффективным состояниям.
    // Дети веера и выноски колеса — во всей области, а не в квадрате вида.
    inst.engine
        .set_kids_clamp((fan || wheel).then_some(chip_bounds));
    let _ = inst
        .engine
        .run(arr, &params, radial, state, &fin, &[], &mut out.events);
    let norm = Effective::of(state, field);
    if place.reset {
        // Чипы прошлого показа не доигрываются; раскрытие — с нуля.
        inst.engine.end_chip_transitions();
        inst.paint.timing.reset_expand(ctx.input(|i| i.time));
    }
    // В выключенном родительском `Ui` egui кликов виджетам не даёт: панель
    // рисуется приглушённо и команд не исполняет сама.
    let enabled = p.core.enabled && ui.is_enabled();
    let mut kin = KeyInput {
        hub: input::widget_id(widgets, TargetKey::Hub),
        focus: place.focus,
        request_focus: place.request_focus,
        enabled,
        hub_only: p.hub_only(&inst.engine),
        shortcuts: core.shortcuts,
        // Право на Esc без фокуса — только явное правило размещения (popup).
        // Открытый список такого права не даёт (A4): без фокуса панели Esc
        // принадлежит миру (игре); список закрывают фокус, клик вне и Esc
        // панели в фокусе.
        escape_unfocused: place.escape_unfocused,
        shift: arrange::pan_offset(&params),
        digits: opts.kind == ViewKind::Wheel,
    };

    let roving_before = inst.keys.roving();
    let roving_at_start = roving_before;
    if place.interactive {
        let mut cmds = Vec::new();
        if inst.engine.list().is_some() && list::lost_focus(&ctx, kin.hub, inst.keys.last_focus()) {
            cmds.push(Command::CloseChips);
        }
        // Esc во время удержания — только отмена (до клавиш панели).
        controls::escape(&ctx, &mut inst.controls, &mut out.events);
        extra.escaped = p.keyboard(&mut inst, &kin, &mut cmds);
        let _ = p.run(&mut inst, state, &cmds, &mut out);
    }
    kin.hub_only = p.hub_only(&inst.engine);
    keys::fix_roving(&mut inst.keys, inst.engine.frame(), radial, kin.hub_only);
    if let Some(k) = inst.keys.roving().filter(|&k| Some(k) != roving_before) {
        // Клавиатура увела фокус на строку за краем списка — прокрутить к ней.
        let _ = inst.engine.scroll_list_to(k);
    }

    let mut pui = ui.new_child(
        UiBuilder::new()
            .id_salt(widgets)
            .max_rect(square)
            .accessibility_role(place.role.role()),
    );
    // Встроенная панель целиком за краем обрезки своего `Ui` (прокрученная
    // `ScrollArea`, аудит A3). Нарисованное встроенной панели лежит в
    // квадрате и области `show_in` (чипы и выноски прижаты к ним), запас —
    // свечение кометы и контуры.
    let culled_view =
        place.cull && !pui.is_rect_visible(square.union(place.area).expand(CULL_MARGIN));
    // Вход рисования без итогов ввода (наведение, фокус, удержание, лупа):
    // им же доли анимаций и позы считаются до регистрации (A1).
    let pin_base = PaintInput {
        style: &style,
        list_style: None,
        square,
        class,
        view: opts.kind,
        wheel: opts.wheel,
        labels: core.labels,
        selection: core.selection,
        enabled,
        animate: animation_on(core, &base),
        backdrop: core.backdrop,
        hub: &core.hub,
        hovered: None,
        focus: None,
        expand: place.expand,
        hold: None,
        lens: None,
        pan_hold: None,
        lens_on: opts.lens,
        parallax_on: opts.parallax,
        speed,
        pan_rest: false,
        fan: fan.then(|| fan_frame_of(&params, inst.engine.frame().items.len())),
    };
    let mut io = input::Interactions::default();
    let mut focused = false;
    if place.interactive {
        let backdrop = (core.backdrop && !kin.hub_only).then(|| {
            Rect::from_center_size(
                square.center(),
                Vec2::splat(2.0 * paint::backdrop_radius(&style, d)),
            )
        });
        let parent = inst
            .engine
            .frame()
            .open
            .map(|id| input::widget_id(widgets, TargetKey::Node(id)));
        let mut lui = inst
            .engine
            .list()
            .filter(|_| !kin.hub_only)
            .map(|l| list::ui(&ctx, instance, l, parent));
        // Площадь тяги — квадрат поля (∩ обрезка) при `pan(true)` (R5).
        let pan_rect = pan_area(
            field && opts.pan && !kin.hub_only && !refused,
            &inst.engine,
            square,
        );
        // Позы целей этого кадра (A1) — тем же вычислителем, что рисование:
        // виджеты регистрируются той формой, что будет нарисована (по ней
        // egui решит попадание следующего прохода).
        let _ = paint::present_frame(&ctx, &mut inst.engine, &mut inst.paint.timing, &pin_base);
        // Площадь жеста popup — первой, ниже целей: `Sense::drag()` на рамку;
        // тягу в кадре открытия забрал `gesture::begin_on_open`.
        if inst.wheel.gesture.as_ref().is_some_and(|g| g.from_open)
            && place.chip_bounds.is_finite()
            && place.chip_bounds.is_positive()
        {
            let _ = pui.interact(place.chip_bounds, gesture::area_id(widgets), Sense::drag());
        }
        // Отпускание жеста — клик, который egui считает «мимо» хаба (тягу
        // держала площадь жеста, хаб не наведён) и снимает с него фокус при
        // регистрации (`SurrenderFocusOn::Clicks`, egui-0.37.0
        // `context.rs:1844`). Этот клик — колеса: фокус возвращается, иначе
        // клавиатура режима «щелчком» не действует.
        let hub_focus =
            matches!(gstep, Some(GestureStep::Release(_))) && ctx.memory(|m| m.has_focus(kin.hub));
        // Встроенная панель за краем обрезки без AccessKit, нажатия, удержания,
        // жеста и фокуса: регистрируется только хаб (A3).
        let light = culled_view
            && lui.is_none()
            && inst.input.pressed_target().is_none()
            && !inst.input.panning()
            && inst.controls.hold_progress().is_none()
            && inst.wheel.gesture.is_none()
            && !ctx.memory(|m| m.has_focus(kin.hub))
            && !ctx.has_accesskit_node(pui.unique_id());
        (io, focused) = p.pointer(
            &mut pui,
            lui.as_mut(),
            &mut inst,
            &kin,
            backdrop,
            pan_rect,
            light,
        );
        if hub_focus && !ctx.memory(|m| m.has_focus(kin.hub)) {
            ctx.memory_mut(|m| m.request_focus(kin.hub));
            focused = true;
        }
        // Нажатие «вне» — только то, что не досталось ни одному виджету панели
        // (поглощённое панелью миру не ушло и popup не закрывает).
        let (pressed, primary) = ctx.input(|i| {
            i.events
                .iter()
                .fold((false, false), |(any, prim), e| match e {
                    egui::Event::PointerButton {
                        pressed: true,
                        button,
                        ..
                    } => (true, prim || *button == egui::PointerButton::Primary),
                    _ => (any, prim),
                })
        });
        extra.pressed_outside = pressed && !io.press_hit;
        // Чипы закрываются нажатием основной кнопкой вне панели (спека §7.5;
        // тот же признак «не досталось ни одному виджету панели», что у
        // popup). Popup закрывается целиком — у него это его правило.
        // Клик по пустому месту площади тяги — тоже «мимо целей».
        if core.close_chips_on_click_outside
            && enabled
            && !place.hub_closes
            && ((primary && !io.press_hit) || io.pan_clicked)
            && state.open.is_some()
        {
            io.cmds.push(Command::CloseChips);
        }
        if place.hub_closes && class != Class::Hub {
            // Хаб popup — «×»: закрыть, а не свернуть.
            let before = io.cmds.len();
            io.cmds
                .retain(|c| !matches!(c, Command::HubPress | Command::Activate(TargetKey::Hub)));
            extra.hub_pressed = io.cmds.len() != before;
        }
        if in_gesture {
            // Пассивный ввод: клики и нажатия вне — не команды; подсвечено то,
            // что выберет отпускание.
            io.cmds.clear();
            io.hovered = pick_key(&inst.engine, inst.wheel.pick).map(|k| (k, Rect::NOTHING));
        }
        if let Some(GestureStep::Release(at)) = gstep
            && let Some(g) = inst.wheel.gesture.take()
        {
            let local = gesture::to_panel(&ctx, pui.layer_id(), at).map(|q| q - square.center());
            if g.max_moved > wd.gesture_min
                && !g.stale
                && let Some(v) = local
            {
                if geom::oct_r(v) < wd.r0 {
                    // Q2: отпускание в центре после смаха — отмена; popup
                    // закрывается (хаб-«×»), остальные виды остаются.
                    extra.hub_pressed |= place.hub_closes;
                } else if let Some(key) = pick_key(&inst.engine, inst.wheel.pick)
                    && swipe_target(&inst.engine, radial, key)
                {
                    io.cmds.push(Command::Activate(key));
                }
            }
        }
        let list_ui = lui.as_ref().map(|u| u.layer_id());
        let cin = ControlsInput {
            enabled: enabled && !refused,
            hub_only: kin.hub_only,
            focused,
            roving: inst.keys.roving(),
            pressed: inst.input.pressed_target(),
            wheel_step: core.wheel_step,
            pointer: ctx
                .input(|i| i.pointer.hover_pos())
                .and_then(|g| input::surface_points(&ctx, pui.layer_id(), list_ui, g)),
            panning: io.panning,
            pass: pass_nr,
        };
        let hold_frame = controls::after_register(
            &ctx,
            &inst.engine,
            radial,
            &mut inst.controls,
            &cin,
            &mut io,
            &mut out.events,
        );
        if hold_frame {
            // Кадры — только пока идёт удержание (и один после его конца).
            ctx.request_repaint();
        }
        let _ = p.run(&mut inst, state, &io.cmds, &mut out);
        // Покрытие — по показанной геометрии (A5); строка списка — в своём
        // слое (его состояние — подложка списка).
        extra.hot_rect = io.covered;
        if in_gesture {
            // Мир под колесом на время жеста — под рамкой колеса (W8).
            extra.hot_rect = Some(place.chip_bounds);
        }
        if let Some(sq) = pan_rect {
            // Квадрат поля — нарисованное **каждый кадр** (спайк С5): иначе
            // колесо над пустым местом площади ушло бы `ScrollArea` мира, а
            // клик поглощался. Цель за квадратом (чип) — своим прямоугольником.
            extra.hot_rect = match extra.hot_rect {
                Some(r) if !sq.contains_rect(r) => Some(r),
                _ => Some(sq),
            };
            // Колесо над квадратом в том же слое (`show`/`show_in`) площадь
            // не забирает — гасим сами (С6); шаг колесом уже посчитан.
            if pui.rect_contains_pointer(sq) {
                ctx.input_mut(|i| {
                    i.smooth_scroll_delta = Vec2::ZERO;
                    i.events
                        .retain(|e| !matches!(e, egui::Event::MouseWheel { .. }));
                });
            }
        }
        extra.pressing_hub = inst.input.pressing_hub();
    } else {
        // Не интерактивна (закрывается): незавершённое нажатие забывается,
        // идущее удержание отменяется (`HoldCancelled`).
        inst.input = InputMemory::default();
        inst.controls.cancel(&mut out.events);
    }
    kin.hub_only = p.hub_only(&inst.engine);
    let roving_before = inst.keys.roving();
    keys::finish(&mut inst.keys, &inst.engine, radial, kin.hub_only, focused);
    if let Some(k) = inst.keys.roving().filter(|&k| Some(k) != roving_before) {
        let _ = inst.engine.scroll_list_to(k);
    }
    if wheel && place.interactive {
        let was = inst.wheel.hot;
        let now = inst.engine.wheel_hot(
            radial,
            &params,
            &mut inst.wheel,
            None,
            inst.keys.roving(),
            false,
        );
        if was != now {
            // Клавиатура сменила горячий сектор: дети — кадром ниже.
            ctx.request_repaint();
        }
    }
    let home = inst.keys.take_home();
    if field {
        let mut fp = FieldPan {
            arr,
            params: &params,
            radial,
            k,
            prev_shown,
            secs: pan_secs,
        };
        fp.run(&ctx, &mut inst, state, &io, home, focused, roving_at_start);
    }
    // Итог кадра (команды, тяга, возврат, фильтр) против входа и прошлого
    // итога: кадр — ровно один, если приложение до панели видело не то.
    let fin = Effective::of(state, field);
    if wake(!out.events.is_empty(), raw, norm, fin, inst.effective) {
        ctx.request_repaint();
    }
    inst.effective = Some(fin);

    // Список детей класса `Tiny` — в масштабе 1 (читается как меню при любом
    // диаметре панели), со временами анимаций панели.
    let list_style = inst.engine.list().map(|_| {
        let mut s = arrange::scaled_style(&base, arrange::BASE_DIAMETER);
        s.anim_secs = style.anim_secs;
        s.stagger_ms = style.stagger_ms;
        s
    });
    let list_painter = inst
        .engine
        .list()
        .filter(|_| !kin.hub_only)
        .map(|l| egui::Painter::new(ctx.clone(), list::layer(instance), l.card));
    let lens = lens_pointer(&pui, opts, enabled && place.interactive, &io);
    let pan_hold = if opts.kind == ViewKind::HexField && io.panning {
        input::layer_pointer(&pui)
    } else {
        None
    };
    let pin = PaintInput {
        list_style: list_style.as_ref(),
        hovered: io.hovered_key(),
        focus: focused.then(|| inst.keys.roving().unwrap_or(TargetKey::Hub)),
        hold: inst.controls.hold_progress(),
        lens,
        pan_hold,
        pan_rest: arrange::clamp_pan(state.pan).length() < PAN_REST,
        fan: fan.then(|| fan_frame_of(&params, inst.engine.frame().items.len())),
        ..pin_base
    };
    inst.paint.put_texts(&texts);
    // За краем обрезки не рисовать (A3); список `Tiny` — в своём слое, с ним
    // рисуется всё.
    extra.expand = if culled_view && list_painter.is_none() {
        inst.paint.skip(&ctx, &mut inst.engine, &pin)
    } else {
        paint::paint(
            &pui,
            list_painter.as_ref(),
            &mut inst.engine,
            &mut inst.paint,
            radial,
            &pin,
        )
    };
    if let Some(l) = inst.engine.list().filter(|_| list_painter.is_some()) {
        list::raise(&ctx, instance, l.card);
    }
    // Снимок нарисованного — цели нажатия и наведения следующего прохода.
    inst.engine.seal(pass_nr);
    extra.hub_rect = inst.engine.decor().hub.bounds();
    extra.cells = inst.engine.frame().items.len();

    out.first_match = inst.engine.frame().first_match;
    out.pointer_over = io.pointer_over() || in_gesture;
    out.bad_transform = refused;
    out.used_rect = square;
    out.class = class;
    out.focused = focused;
    out.instance = instance;
    out.widgets = widgets;
    let show = registry::Show::of(&ctx, core.memory_ttl);
    // Запись — на место, показ — в реестр окна, попутно уборка ушедших.
    ctx.data_mut(|d| registry::put_back(d, instance, inst, show));
    (out, extra)
}

/// Квадрат площади тяги поля (`HexField::pan`, R5): квадрат панели ∩
/// обрезка раскладки; `None` — тяги нет.
fn pan_area(on: bool, engine: &Engine, square: Rect) -> Option<Rect> {
    if !on {
        return None;
    }
    let r = engine.clip().map_or(square, |c| c.intersect(square));
    r.is_positive().then_some(r)
}

/// Цель под жестом колеса по выбору `wheel_hot` и кадру движка: ребёнок
/// (включая «ещё…») или сектор-узел. Нужна и подсветке, и отпусканию.
fn pick_key(engine: &Engine, pick: arrange::wheel::Pick) -> Option<TargetKey> {
    let frame = engine.frame();
    if let Some(j) = pick.child {
        return frame.chips.get(j).map(crate::engine::frame::Chip::key);
    }
    let it = frame.items.get(pick.sector?)?;
    matches!(it.kind, ItemKind::Node { .. }).then(|| it.key())
}

/// Отпускание жеста действует на цель `key`: узел без детей (контейнер без
/// выбранного ребёнка — без действия) и без `hold_to_confirm`; «ещё…» —
/// не цель выбора.
fn swipe_target<A>(engine: &Engine, radial: &Radial<'_, A>, key: TargetKey) -> bool {
    if key == TargetKey::ChipMore {
        return false;
    }
    let frame = engine.frame();
    frame
        .resolve_key(key)
        .and_then(|t| frame.target_data(radial, t))
        .is_some_and(|(d, r)| {
            r.flags.enabled && (r.chip || !r.flags.has_children) && d.hold_to_confirm().is_none()
        })
}

/// Сдвиг поля сот после ввода кадра (R7, R8): тяга за рукой, возврат
/// двойным кликом и Home, сдвиг фильтром, клетка roving — в кадр;
/// показанный сдвиг и перекладка мест в том же кадре.
struct FieldPan<'p, 'r, A> {
    arr: &'static dyn Arrangement,
    params: &'p Params<'p>,
    radial: &'p Radial<'r, A>,
    k: f32,
    prev_shown: Vec2,
    secs: f32,
}

impl<A> FieldPan<'_, '_, A> {
    fn run(
        &mut self,
        ctx: &Context,
        inst: &mut Instance,
        state: &mut RadialState,
        io: &input::Interactions,
        home: bool,
        focused: bool,
        roving_at_start: Option<TargetKey>,
    ) {
        let p = self.params;
        let mem = &mut inst.pan;
        // Тяга — от точки нажатия (С2): сдвиг, который пользователь видел
        // в кадре нажатия, плюс путь руки.
        if io.pressing && mem.at_press.is_none() {
            mem.at_press = Some(self.prev_shown);
        }
        if io.panning
            && let Some(at) = mem.at_press
        {
            state.pan = arrange::clamp_pan(at + io.pan_delta / self.k);
        }
        if !io.pressing {
            mem.at_press = None;
        }
        if io.pan_home || home {
            state.pan = Vec2::ZERO;
            mem.filter_pan = None;
        }
        let origin = p.center + p.pan * self.k;
        let fm = first_match_cell(&inst.engine, self.radial, origin, self.k);
        let frame = inst.engine.frame();
        let _ = pan::filter_shift(
            mem,
            fm,
            frame.filter_active,
            io.panning || inst.input.panning(),
            &mut state.pan,
        );
        // Клавиатура увела roving на клетку за краем квадрата — подвинуть
        // поле ровно настолько, чтобы она была видна целиком (к нулю).
        if let Some(rect) = inst
            .keys
            .roving()
            .filter(|&r| focused && Some(r) != roving_at_start && !io.panning)
            .and_then(|r| match frame.resolve_key(r) {
                Some(Target::Slot(i)) => inst.engine.slots().get(i),
                _ => None,
            })
            .map(|s| s.shape.bounds())
            && let Some(view) = inst.engine.clip()
        {
            let at_target = rect.translate((state.pan - p.pan) * self.k);
            state.pan = pan::reveal(state.pan, at_target, view, self.k);
        }
        state.pan = arrange::clamp_pan(state.pan);
        let shown = pan::shown(ctx, mem, state.pan, io.panning, self.secs);
        if shown != p.pan {
            inst.engine.relayout(
                self.arr,
                &Params {
                    pan: shown,
                    ..*self.params
                },
            );
        }
    }
}

/// Веер кадра с `n` ячейками (рисование веера: нарисованные ячейки, бейджи,
/// размеры) — та же функция, что у раскладки.
fn fan_frame_of(params: &Params<'_>, n: usize) -> arrange::FanFrame {
    arrange::fan_frame(
        &Params {
            count: n,
            ..*params
        },
        n,
    )
}
