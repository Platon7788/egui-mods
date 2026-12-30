//! Приложение демо: вкладки-сцены, пульт и журнал событий.
//!
//! Демо само кадров не просит (ни `request_repaint`, ни таймеров): кадр
//! рисуется только по вводу или по запросу панели (анимация, удержание).
//! Счётчик «кадров за секунду» на пульте это доказывает: в покое он стоит.

use std::collections::VecDeque;

use std::time::Duration;

use egui::{
    Align2, Context, CornerRadius, FontId, Frame, Id, Key, KeyboardShortcut, Margin, Modifiers,
    Order, Panel, PointerButton, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit,
    Ui, Vec2, pos2, vec2,
};
use egui_radial::{
    Anchor, Anchors, Class, Corner, Fan, FanChildren, Focus, FocusLoss, HexField, HexOrbit, Host,
    Labels, Orbit, Pinning, Placement, Radial, RadialEvent, RadialId, RadialOutput, RadialState,
    RadialStyle, RadialTexts, Selection, Size, Wheel,
};

use crate::model::{Act, Camera, Mode, Model};
use crate::perf::Perf;
use crate::trace::Trace;

/// Сколько строк журнала показывать.
const LOG_LEN: usize = 12;
/// Ширина пульта, pt.
const PANEL_W: f32 = 340.0;

/// Вкладка-сцена.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Orbit,
    HexOrbit,
    HexField,
    Fan,
    Wheel,
    Hud,
    Popup,
    Dock,
    Host,
    /// Много вкладок-документов: места ролей + `session` (`crate::tabs`).
    Tabs,
}

/// Вид панели в узкой док-панели.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DockView {
    Orbit,
    HexOrbit,
    HexField,
    Fan,
    Wheel,
}

/// Что показывать HUD-ом над радаром.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HudKind {
    /// Автобой и быстрые действия (две независимые панели).
    Battle,
    /// Веер (один на радаре).
    Fan,
    /// Колесо, всегда открытое (режим «щелчком»).
    Wheel,
}

/// Вид палитры по Ctrl+Space.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PopupKind {
    Orbit,
    Fan,
    Wheel,
}

/// Служебные тексты панелей на языке демо.
fn texts(english: bool) -> &'static RadialTexts {
    static RU: RadialTexts = RadialTexts::russian();
    static EN: RadialTexts = RadialTexts::english();
    if english { &EN } else { &RU }
}

/// Общие билдеры группы «дополнительно» (фокус, включённость, память,
/// закрытие чипов нажатием вне) — одинаково для всех видов, кроме палитры.
macro_rules! extras {
    ($view:expr, $app:expr) => {{
        let mut v = $view
            .enabled($app.panels_enabled)
            .texts(texts($app.english))
            .shortcut_hints(true)
            .close_chips_on_click_outside($app.close_chips);
        if let Some(f) = $app.focus {
            v = v.focus(f);
        }
        if $app.short_memory {
            v = v.memory_ttl(2, Duration::from_secs(1));
        }
        v
    }};
}

/// Начальное положение главного HUD из группы «дополнительно»: слой,
/// сдвиг, `placement`.
macro_rules! hud_extras {
    ($view:expr, $app:expr) => {{
        let mut v = $view.offset($app.hud_offset);
        if let Some(o) = $app.order {
            v = v.order(o);
        }
        if let Some(anchor) = $app.hud_placement {
            v = v.placement(Placement::Pinned {
                anchor,
                margin: 12.0,
            });
        }
        v
    }};
}

/// Пропорции колеса по умолчанию, pt при масштабе 1 (`Wheel::hub_radius`,
/// `Wheel::tile_depth`).
const WHEEL_HUB: f32 = 54.0;
const WHEEL_TILE: f32 = 42.0;

/// Действующие пропорции колеса: то же приведение, что у крейта (плитки в
/// `30..=82`, затем центр в `40..=R1 − 52`, `R1 = 174 − плитки`) — для
/// подписи на пульте.
fn wheel_effective(hub: f32, tile: f32) -> (f32, f32) {
    let tile = tile.clamp(30.0, 82.0);
    let hub = hub.clamp(40.0, 174.0 - tile - 52.0);
    (hub, tile)
}

/// Действующий диаметр хаба орбиты (pt при 480): не меньше 28 и не больше
/// кольца узлов без зазора 10 pt.
fn orbit_hub_effective(st: &RadialStyle) -> f32 {
    let room = st.ring_radius - st.node_size.max(28.0) * 0.5 - 10.0;
    (st.hub_size * 0.5).min(room).max(14.0) * 2.0
}

/// Метрики стиля, которые правит пульт «Размеры»: при смене темы они
/// переходят в новый стиль (тема даёт только цвета).
fn copy_metrics(from: &RadialStyle, to: &mut RadialStyle) {
    to.node_size = from.node_size;
    to.ring_radius = from.ring_radius;
    to.hex_size = from.hex_size;
    to.hub_size = from.hub_size;
    to.chip_w = from.chip_w;
    to.chip_h = from.chip_h;
    to.chip_radius = from.chip_radius;
    to.chip_spread_deg = from.chip_spread_deg;
    to.icon_size = from.icon_size;
    to.anim_secs = from.anim_secs;
    to.stagger_ms = from.stagger_ms;
    to.track_opacity = from.track_opacity;
}

/// Какие виды показывает текущая вкладка (строки «Размеров», которые они
/// не читают, — серые).
#[derive(Clone, Copy, Default)]
struct Shown {
    orbit: bool,
    hex: bool,
    fan: bool,
    wheel: bool,
}

/// Строка «Размеров»: подпись, ползунок (серый, если вкладка его не читает),
/// подсказка.
fn size_row(
    ui: &mut Ui,
    on: bool,
    name: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    hint: &str,
) {
    ui.label(name);
    ui.add_enabled(on, egui::Slider::new(v, range).step_by(step))
        .on_hover_text(hint)
        .on_disabled_hover_text(format!("{hint}\n\nТекущая вкладка этот размер не читает."));
    ui.end_row();
}

/// Подписи кнопок мыши.
fn button_name(b: PointerButton) -> &'static str {
    match b {
        PointerButton::Primary => "левая",
        PointerButton::Middle => "средняя",
        _ => "правая",
    }
}

/// Подпись настройки «Потеря фокуса» колеса.
fn focus_loss_name(f: FocusLoss) -> &'static str {
    match f {
        FocusLoss::CloseMidGesture => "Закрыть в жесте",
        FocusLoss::Close => "Закрыть",
        _ => "Оставить",
    }
}

/// Режим закрепления на вкладке «Панель во вкладке-родителе».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PinMode {
    Off,
    Nine,
    Corners,
    Grid,
}

impl PinMode {
    fn title(self) -> &'static str {
        match self {
            Self::Off => "Выкл",
            Self::Nine => "Магнит: 9 якорей",
            Self::Corners => "Магнит: углы",
            Self::Grid => "Сетка 40",
        }
    }

    fn pinning(self) -> Pinning<'static> {
        match self {
            Self::Off => Pinning::Off,
            Self::Nine => Pinning::snap(),
            Self::Corners => Pinning::Snap {
                threshold: 28.0,
                unpin_distance: 40.0,
                margin: 12.0,
                anchors: Anchors::Corners,
            },
            Self::Grid => Pinning::Grid { step: 40.0 },
        }
    }
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::Orbit => "Орбита во вкладке",
            Self::HexOrbit => "Орбита из сот",
            Self::HexField => "Сотовое поле",
            Self::Fan => "Веер",
            Self::Wheel => "Колесо",
            Self::Hud => "HUD над радаром",
            Self::Popup => "Попап по Ctrl+Space",
            Self::Dock => "Узкая док-панель",
            Self::Host => "Панель во вкладке-родителе",
            Self::Tabs => "Вкладки",
        }
    }
}

/// Строка журнала.
struct LogLine {
    src: &'static str,
    text: String,
    /// Удержание одного узла пишется в одну строку (иначе 20 строк на жест).
    hold: Option<RadialId>,
}

pub struct App {
    model: Model,
    /// Сцена «Вкладки» (N документов, `session`).
    tabs_scene: crate::tabs::TabsScene,
    tab: Tab,
    query: String,
    focus_query: bool,
    pack: &'static egui_theme_kit::ThemePack,
    style: RadialStyle,
    fill_opacity: f32,
    labels: Labels,
    capacity: usize,
    size_pt: f32,
    dock_pt: f32,
    /// Диаметр HUD вкладки с рамкой (`RADIAL_DEMO_TAB_D`; иначе по рамке).
    tab_d: Option<f32>,
    /// Диаметр HUD автобоя (`RADIAL_DEMO_HUD_D`; иначе по радару).
    hud_d: Option<f32>,
    backdrop: bool,
    animate: bool,
    /// Скорость анимаций (ползунок) и быстрый «замедлить ×0.25».
    anim_speed: f32,
    slow: bool,
    shortcuts: bool,
    /// Служебные тексты по-английски (`RADIAL_DEMO_EN=1`).
    english: bool,
    /// Фокус клавиатуры док-панели в первом кадре (`RADIAL_DEMO_DOCK_FOCUS`,
    /// снимки контура фокуса строк списка).
    dock_focus: bool,
    nav_state: RadialState,
    battle_state: RadialState,
    quick_state: RadialState,
    palette_state: RadialState,
    dock_state: RadialState,
    /// Орбита из сот: состояние, свободные слоты (`RADIAL_DEMO_SLOTS`),
    /// ёмкость (`RADIAL_DEMO_HEX_CAPACITY`), класс последнего кадра.
    hex_state: RadialState,
    hex_slots: bool,
    hex_capacity: usize,
    hex_class: Class,
    /// Сотовое поле: состояние, возможности вида (`RADIAL_DEMO_LENS=0`
    /// выключает лупу), ёмкость (`RADIAL_DEMO_FIELD_CAPACITY`), класс.
    field_state: RadialState,
    field_pan: bool,
    field_lens: bool,
    field_parallax: bool,
    field_capacity: usize,
    field_class: Class,
    /// Веер: состояние, угол (`RADIAL_DEMO_CORNER=tl|tr|bl|br|auto`), дети
    /// (`RADIAL_DEMO_FAN_KIDS=row|plates|auto`: вид и модель с 3 / 5 детьми
    /// профайлера; `RADIAL_DEMO_FAN_MANY=1` — 5 детей при любом виде),
    /// ёмкость (`RADIAL_DEMO_FAN_CAPACITY`), окно сцены
    /// (`RADIAL_DEMO_FAN_W`/`_H`, по умолчанию 480 × 480), класс.
    fan_state: RadialState,
    fan_corner: Corner,
    fan_children: FanChildren,
    /// Детей у профайлера веера (3..=10; больше 6 — страница «ещё…»).
    fan_kids: usize,
    /// Веер и колесо с узлами-элементами и «Витриной» (13 узлов).
    showcase: bool,
    fan_capacity: usize,
    fan_area: Vec2,
    fan_class: Class,
    /// Фокус клавиатуры вееру в первом кадре (`RADIAL_DEMO_FAN_FOCUS=1`).
    fan_focus: bool,
    /// Колесо: состояние, открыто ли и где (`RADIAL_DEMO_WHEEL_AT=x,y` — открыть сразу в этой точке окна),
    /// больше детей (`RADIAL_DEMO_WHEEL_MANY=1`), класс.
    wheel_state: RadialState,
    wheel_open: bool,
    wheel_at: Pos2,
    /// Детей у профайлера колеса (3..=10; 7 — наибольшее без «ещё…»).
    wheel_kids: usize,
    wheel_capacity: usize,
    /// Кнопка мыши, нажатие которой по миру открывает колесо жестом.
    wheel_button: PointerButton,
    /// Popup колеса при потере фокуса окна (`RADIAL_DEMO_WHEEL_BLUR`).
    wheel_focus_loss: FocusLoss,
    /// Подложка колеса (`RADIAL_DEMO_WHEEL_PLATE=0` — без неё).
    wheel_plate: bool,
    /// Пропорции колеса (`Wheel::hub_radius`, `Wheel::tile_depth`), pt при
    /// масштабе 1: `RADIAL_DEMO_WHEEL_HUB`, `RADIAL_DEMO_WHEEL_TILE`.
    wheel_hub: f32,
    wheel_tile: f32,
    /// Колесо вкладки «Колесо» закреплено на экране: тот же `RadialState`
    /// показывается HUD-ом вместо popup (`RADIAL_DEMO_WHEEL_PIN=1`).
    wheel_pinned: bool,
    wheel_class: Class,
    /// Что над радаром: автобой, веер (`RADIAL_DEMO_FAN_HUD=1`) или колесо
    /// (`RADIAL_DEMO_WHEEL_HUD=1`: всегда открыто, режим «щелчком»).
    hud_kind: HudKind,
    wheel_hud_state: RadialState,
    /// HUD автобоя видом «орбита из сот» (`RADIAL_DEMO_HUD_HEX=1`).
    hud_hex: bool,
    /// HUD веера: состояние, хаб в начале (`RADIAL_DEMO_FAN_AT=x,y` от
    /// левого верхнего угла радара). Перенос хаба (`RADIAL_DEMO_FAN_MOVE=0` —
    /// выкл) и закрепление (`RADIAL_DEMO_FAN_PIN=off|nine|corners|grid`) —
    /// общие у всех HUD над радаром и закреплённого колеса.
    fan_hud_state: RadialState,
    hud_movable: bool,
    hud_pin: PinMode,
    fan_hud_at: Vec2,
    /// Палитра у указателя — орбита, веер (`RADIAL_DEMO_POPUP_FAN=1`) или
    /// колесо (`RADIAL_DEMO_POPUP_WHEEL=1`); точка открытия без указателя —
    /// `RADIAL_DEMO_POPUP_AT=x,y`.
    popup_kind: PopupKind,
    /// Группа «дополнительно»: `focus` (нет — умолчание размещения),
    /// `enabled`, `align` панелей во вкладках, `order`/`offset`/`placement`
    /// HUD, короткая `memory_ttl`, разовый `request_focus`, экземпляр
    /// панели текущей вкладки (для `forget`).
    focus: Option<Focus>,
    panels_enabled: bool,
    align: Align2,
    order: Option<Order>,
    hud_offset: Vec2,
    hud_placement: Option<Anchor>,
    short_memory: bool,
    want_focus: bool,
    tab_instance: Option<Id>,
    /// Popup: закрытие нажатием вне и выбором действия; чипы — нажатием вне
    /// (`close_on_click_outside`, `close_on_action`,
    /// `close_chips_on_click_outside`).
    close_outside: bool,
    close_action: bool,
    close_chips: bool,
    /// Поднять HUD быстрых действий над автобоем в следующем кадре
    /// (`RadialOutput::bring_to_front`).
    raise_quick: bool,
    /// Первое совпадение фильтра у орбиты (`RadialOutput::first_match`).
    nav_first: Option<RadialId>,
    /// Вид док-панели (`RADIAL_DEMO_DOCK_VIEW=orbit|hexorbit|hexfield`).
    dock_view: DockView,
    /// Вкладка-родитель: активная внутренняя вкладка, состояния и `Id`
    /// панелей двух вкладок, размер рамки (доли тела), режим закрепления.
    inner_tab: usize,
    tab_states: [RadialState; 2],
    tab_ids: [Id; 2],
    host_w: f32,
    host_h: f32,
    pin_mode: PinMode,
    popup_open: bool,
    popup_anchor: Pos2,
    battle_id: Id,
    quick_id: Id,
    camera: Camera,
    /// Прямоугольник радара прошлого прохода (якоря HUD).
    radar_rect: Rect,
    world: WorldStats,
    log: VecDeque<LogLine>,
    last_action: Option<Act>,
    nav_class: Class,
    dock_class: Class,
    /// Время кадров за последнюю секунду (счётчик простоя).
    frames: VecDeque<f64>,
    frame_total: u64,
    /// Режим замера (`RADIAL_DEMO_PERF`, Task 18).
    pub perf: Option<Perf>,
    /// Живой радар: мир перерисовывается каждый кадр, как игра (луч обзора).
    live: bool,
    /// Шаг прогресса кнопки «Событие» (`RADIAL_DEMO_STEP`, по умолчанию 0,17):
    /// снимки развёртки по величине изменения.
    progress_step: f32,
    /// Покадровый журнал приёмки (`RADIAL_DEMO_TRACE`, Task 19).
    trace: Option<Trace>,
}

/// Засечь вызов панели в режиме замера.
fn timed<R>(perf: &mut Option<Perf>, f: impl FnOnce() -> R) -> R {
    match perf {
        Some(p) => p.panel(f),
        None => f(),
    }
}

/// Что получил мир (радар): доказательство сквозного ввода.
#[derive(Default)]
struct WorldStats {
    clicks: u32,
    drags: u32,
    wheels: u32,
    keys: u32,
}

impl App {
    pub fn new(ctx: &Context) -> Self {
        egui_icons::install(ctx);
        let env = |name: &str| std::env::var(name).ok();
        let flag = |name: &str| env(name).is_some_and(|v| v == "1");
        let pack = if flag("RADIAL_DEMO_LIGHT") {
            egui_theme_kit::first_light().unwrap_or_else(egui_theme_kit::default_pack)
        } else {
            egui_theme_kit::by_id_or_default(env("RADIAL_DEMO_PACK").as_deref())
        };
        pack.apply(ctx);
        // Дробный масштаб для проверки контуров и швов (125 % = 1.25): без
        // переменной остаётся масштаб окна.
        if let Some(ppp) = env("RADIAL_DEMO_PPP")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite() && (0.5..=4.0).contains(v))
        {
            ctx.set_pixels_per_point(ppp);
        }
        let num = |name: &str, d: f32| {
            env(name)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(d)
        };
        // Пара чисел `x,y`.
        let pair = |name: &str| {
            let v = env(name)?;
            let (x, y) = v.split_once(',')?;
            Some(vec2(
                x.trim().parse::<f32>().ok()?,
                y.trim().parse::<f32>().ok()?,
            ))
            .filter(|v| v.is_finite())
        };

        let mut nav_state = RadialState::default();
        nav_state.collapsed = flag("RADIAL_DEMO_COLLAPSED");
        if let Some(open) = env("RADIAL_DEMO_OPEN") {
            nav_state.set_open(Some(RadialId::new(open.as_str())));
        }
        nav_state.select(RadialId::new(
            env("RADIAL_DEMO_SELECT").as_deref().unwrap_or("profiler"),
        ));
        let mut battle_state = RadialState::default();
        battle_state.collapsed = flag("RADIAL_DEMO_HUD_COLLAPSED");
        if let Some(open) = env("RADIAL_DEMO_HUD_OPEN") {
            battle_state.set_open(Some(RadialId::new(open.as_str())));
        }
        let mut tab_states = [RadialState::default(), RadialState::default()];
        // Первая вкладка начинает закреплённой в правом нижнем углу
        // (`RADIAL_DEMO_TAB_PIN=tl|tr|bl|br` — другой угол).
        tab_states[0].placement = Some(Placement::Pinned {
            anchor: match env("RADIAL_DEMO_TAB_PIN").as_deref() {
                Some("tl") => Anchor::TopLeft,
                Some("tr") => Anchor::TopRight,
                Some("bl") => Anchor::BottomLeft,
                _ => Anchor::BottomRight,
            },
            margin: 12.0,
        });
        if let Some(open) = env("RADIAL_DEMO_TAB_OPEN") {
            tab_states[0].set_open(Some(RadialId::new(open.as_str())));
        }
        let mut dock_state = RadialState::default();
        if let Some(open) = env("RADIAL_DEMO_DOCK_OPEN") {
            dock_state.set_open(Some(RadialId::new(open.as_str())));
        }
        let mut fan_state = RadialState::default();
        fan_state.collapsed = flag("RADIAL_DEMO_COLLAPSED");
        if let Some(open) = env("RADIAL_DEMO_FAN_OPEN") {
            fan_state.open = Some(RadialId::new(format!("fan.{open}")).value());
        }
        fan_state.selected = Some(
            RadialId::new(format!(
                "fan.{}",
                env("RADIAL_DEMO_FAN_SELECT")
                    .as_deref()
                    .unwrap_or("profiler")
            ))
            .value(),
        );
        let fan_kids = env("RADIAL_DEMO_FAN_KIDS");
        let mut hex_state = RadialState::default();
        hex_state.collapsed = flag("RADIAL_DEMO_COLLAPSED");
        if let Some(open) = env("RADIAL_DEMO_HEX_OPEN") {
            hex_state.set_open(Some(RadialId::new(open.as_str())));
        }
        if let Some(sel) = env("RADIAL_DEMO_HEX_SELECT") {
            hex_state.select(RadialId::new(sel.as_str()));
        }
        let mut field_state = RadialState::default();
        if let Some(open) = env("RADIAL_DEMO_FIELD_OPEN") {
            field_state.set_open(Some(RadialId::new(open.as_str())));
        }
        if let Some(sel) = env("RADIAL_DEMO_FIELD_SELECT") {
            field_state.select(RadialId::new(sel.as_str()));
        }
        // Начальный сдвиг поля, pt при 480: `RADIAL_DEMO_HEX_PAN=x,y`.
        if let Some(v) = pair("RADIAL_DEMO_HEX_PAN") {
            field_state.pan = v;
        }
        let perf = Perf::from_env();
        let mut model = Model::new();
        if let Some(p) = env("RADIAL_DEMO_PROFILER").and_then(|v| v.parse::<f32>().ok()) {
            model.profiler = p.clamp(0.0, 1.0);
        }
        if flag("RADIAL_DEMO_BATTLE") {
            model.battle_on = true;
            model.kills = 3;
        }
        model.dark_mode = pack.palette.is_dark;
        let kids = |name: &str| {
            env(name)
                .and_then(|v| v.parse::<usize>().ok())
                .map(|n| n.clamp(3, 10))
        };

        Self {
            model,
            tabs_scene: crate::tabs::TabsScene::new(),
            tab: match env("RADIAL_DEMO_TAB").as_deref() {
                _ if perf.as_ref().is_some_and(Perf::wants_hud_tab) => Tab::Hud,
                _ if perf.as_ref().is_some_and(Perf::wants_fan_hud) => Tab::Hud,
                _ if perf.as_ref().is_some_and(Perf::wants_fan_tab) => Tab::Fan,
                _ if perf.as_ref().is_some_and(Perf::wants_field_tab) => Tab::HexField,
                _ if perf.as_ref().is_some_and(Perf::wants_wheel_hud) => Tab::Hud,
                _ if perf.as_ref().is_some_and(Perf::wants_wheel_tab) => Tab::Wheel,
                Some("hud") => Tab::Hud,
                Some("hexorbit") => Tab::HexOrbit,
                Some("hexfield") => Tab::HexField,
                Some("fan") => Tab::Fan,
                Some("wheel") => Tab::Wheel,
                Some("popup") => Tab::Popup,
                Some("dock") => Tab::Dock,
                Some("host") => Tab::Host,
                Some("tabs") => Tab::Tabs,
                _ => Tab::Orbit,
            },
            query: env("RADIAL_DEMO_FILTER").unwrap_or_default(),
            focus_query: false,
            pack,
            style: egui_theme_kit::widgets::radial_theme(&pack.palette),
            fill_opacity: num("RADIAL_DEMO_OPACITY", 1.0),
            labels: match env("RADIAL_DEMO_LABELS").as_deref() {
                Some("always") => Labels::Always,
                Some("none") => Labels::None,
                _ => Labels::Auto,
            },
            capacity: num("RADIAL_DEMO_CAPACITY", 8.0) as usize,
            size_pt: num("RADIAL_DEMO_SIZE", 480.0),
            dock_pt: num("RADIAL_DEMO_DOCK", 200.0),
            tab_d: env("RADIAL_DEMO_TAB_D").and_then(|v| v.parse().ok()),
            hud_d: env("RADIAL_DEMO_HUD_D").and_then(|v| v.parse().ok()),
            backdrop: flag("RADIAL_DEMO_BACKDROP"),
            animate: !flag("RADIAL_DEMO_NOANIM"),
            anim_speed: num("RADIAL_DEMO_SPEED", 1.0),
            slow: flag("RADIAL_DEMO_SLOW"),
            shortcuts: true,
            english: flag("RADIAL_DEMO_EN"),
            dock_focus: flag("RADIAL_DEMO_DOCK_FOCUS"),
            nav_state,
            battle_state,
            quick_state: RadialState::default(),
            palette_state: RadialState::default(),
            dock_state,
            hex_state,
            fan_state,
            fan_corner: match env("RADIAL_DEMO_CORNER").as_deref() {
                Some("tl") => Corner::TopLeft,
                Some("tr") => Corner::TopRight,
                Some("bl") => Corner::BottomLeft,
                Some("br") => Corner::BottomRight,
                _ => Corner::Auto,
            },
            fan_children: match fan_kids.as_deref() {
                Some("row") => FanChildren::Row,
                Some("auto") => FanChildren::Auto,
                _ => FanChildren::Plates,
            },
            fan_kids: kids("RADIAL_DEMO_FAN_KIDS_N").unwrap_or(
                if fan_kids.as_deref() == Some("plates")
                    || flag("RADIAL_DEMO_FAN_MANY")
                    || perf.as_ref().is_some_and(Perf::wants_fan)
                {
                    5
                } else {
                    3
                },
            ),
            showcase: flag("RADIAL_DEMO_SHOWCASE"),
            fan_capacity: num("RADIAL_DEMO_FAN_CAPACITY", 7.0).clamp(3.0, 7.0) as usize,
            fan_area: vec2(
                num("RADIAL_DEMO_FAN_W", 480.0),
                num("RADIAL_DEMO_FAN_H", 480.0),
            ),
            fan_class: Class::Full,
            fan_focus: flag("RADIAL_DEMO_FAN_FOCUS"),
            wheel_state: RadialState::default(),
            wheel_open: pair("RADIAL_DEMO_WHEEL_AT").is_some(),
            wheel_at: pair("RADIAL_DEMO_WHEEL_AT").map_or(pos2(500.0, 360.0), |v| pos2(v.x, v.y)),
            wheel_kids: kids("RADIAL_DEMO_WHEEL_KIDS_N")
                .unwrap_or(if flag("RADIAL_DEMO_WHEEL_MANY") { 7 } else { 3 }),
            wheel_capacity: num("RADIAL_DEMO_WHEEL_CAPACITY", 8.0).clamp(1.0, 8.0) as usize,
            wheel_button: match env("RADIAL_DEMO_WHEEL_BUTTON").as_deref() {
                Some("left") => PointerButton::Primary,
                Some("middle") => PointerButton::Middle,
                _ => PointerButton::Secondary,
            },
            wheel_focus_loss: match env("RADIAL_DEMO_WHEEL_BLUR").as_deref() {
                Some("gesture") => FocusLoss::CloseMidGesture,
                Some("close") => FocusLoss::Close,
                _ => FocusLoss::KeepOpen,
            },
            wheel_plate: env("RADIAL_DEMO_WHEEL_PLATE").as_deref() != Some("0"),
            wheel_hub: num("RADIAL_DEMO_WHEEL_HUB", WHEEL_HUB),
            wheel_tile: num("RADIAL_DEMO_WHEEL_TILE", WHEEL_TILE),
            wheel_pinned: flag("RADIAL_DEMO_WHEEL_PIN"),
            wheel_class: Class::Full,
            hud_kind: if flag("RADIAL_DEMO_WHEEL_HUD")
                || perf.as_ref().is_some_and(Perf::wants_wheel_hud)
            {
                HudKind::Wheel
            } else if flag("RADIAL_DEMO_FAN_HUD") || perf.as_ref().is_some_and(Perf::wants_fan_hud)
            {
                HudKind::Fan
            } else {
                HudKind::Battle
            },
            wheel_hud_state: RadialState::default(),
            hex_slots: flag("RADIAL_DEMO_SLOTS")
                || perf.as_ref().is_some_and(Perf::wants_field_pan),
            hex_capacity: num("RADIAL_DEMO_HEX_CAPACITY", 12.0).clamp(1.0, 12.0) as usize,
            hex_class: Class::Full,
            field_state,
            field_pan: flag("RADIAL_DEMO_PAN") || perf.as_ref().is_some_and(Perf::wants_field_pan),
            field_lens: env("RADIAL_DEMO_LENS").as_deref() != Some("0"),
            field_parallax: env("RADIAL_DEMO_PARALLAX").as_deref() != Some("0"),
            field_capacity: num("RADIAL_DEMO_FIELD_CAPACITY", 37.0).clamp(1.0, 37.0) as usize,
            field_class: Class::Full,
            hud_hex: flag("RADIAL_DEMO_HUD_HEX"),
            fan_hud_state: RadialState::default(),
            hud_movable: env("RADIAL_DEMO_FAN_MOVE").as_deref() != Some("0"),
            hud_pin: match env("RADIAL_DEMO_FAN_PIN").as_deref() {
                // Замер тяги хаба: отпускание не прижимает хаб к якорю, он
                // возвращается туда же, откуда начался цикл.
                _ if perf.as_ref().is_some_and(Perf::wants_fan_hud) => PinMode::Off,
                Some("off") => PinMode::Off,
                Some("corners") => PinMode::Corners,
                Some("grid") => PinMode::Grid,
                _ => PinMode::Nine,
            },
            fan_hud_at: pair("RADIAL_DEMO_FAN_AT").unwrap_or(vec2(70.0, 70.0)),
            popup_kind: if flag("RADIAL_DEMO_POPUP_WHEEL") {
                PopupKind::Wheel
            } else if flag("RADIAL_DEMO_POPUP_FAN") {
                PopupKind::Fan
            } else {
                PopupKind::Orbit
            },
            focus: None,
            panels_enabled: true,
            align: Align2::CENTER_CENTER,
            order: None,
            hud_offset: Vec2::ZERO,
            hud_placement: None,
            short_memory: false,
            want_focus: false,
            tab_instance: None,
            close_outside: true,
            close_action: true,
            close_chips: true,
            raise_quick: false,
            nav_first: None,
            dock_view: match env("RADIAL_DEMO_DOCK_VIEW").as_deref() {
                Some("hexorbit") => DockView::HexOrbit,
                Some("hexfield") => DockView::HexField,
                Some("fan") => DockView::Fan,
                Some("wheel") => DockView::Wheel,
                _ => DockView::Orbit,
            },
            inner_tab: usize::from(env("RADIAL_DEMO_INNER").as_deref() == Some("2")),
            tab_states,
            tab_ids: [
                Id::unique(("radial-demo.tab-hud", 1)),
                Id::unique(("radial-demo.tab-hud", 2)),
            ],
            host_w: num("RADIAL_DEMO_HOST_W", 1.0).clamp(0.3, 1.0),
            host_h: num("RADIAL_DEMO_HOST_H", 1.0).clamp(0.3, 1.0),
            pin_mode: match env("RADIAL_DEMO_PINMODE").as_deref() {
                Some("off") => PinMode::Off,
                Some("corners") => PinMode::Corners,
                Some("grid") => PinMode::Grid,
                _ => PinMode::Nine,
            },
            popup_open: flag("RADIAL_DEMO_POPUP"),
            popup_anchor: pair("RADIAL_DEMO_POPUP_AT")
                .map_or(pos2(f32::NAN, f32::NAN), |v| v.to_pos2()),
            battle_id: Id::unique(("radial-demo.battle", 1)),
            quick_id: Id::unique(("radial-demo.quick", 1)),
            camera: Camera::default(),
            radar_rect: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            world: WorldStats::default(),
            log: VecDeque::with_capacity(LOG_LEN + 1),
            last_action: None,
            nav_class: Class::Full,
            dock_class: Class::Full,
            frames: VecDeque::new(),
            frame_total: 0,
            perf,
            live: flag("RADIAL_DEMO_LIVE"),
            progress_step: num("RADIAL_DEMO_STEP", 0.17),
            trace: Trace::from_env(),
        }
    }

    fn set_pack(&mut self, ctx: &Context, pack: &'static egui_theme_kit::ThemePack) {
        self.pack = pack;
        // Переключатель «Тёмная» в «Настройках» орбиты показывает тему.
        self.model.dark_mode = pack.palette.is_dark;
        pack.apply(ctx);
        let old = std::mem::replace(
            &mut self.style,
            egui_theme_kit::widgets::radial_theme(&pack.palette),
        );
        copy_metrics(&old, &mut self.style);
    }

    /// Стиль панелей кадра: мост темы + ползунок `fill_opacity`.
    fn style(&self) -> RadialStyle {
        let mut s = self.style.clone();
        s.fill_opacity = self.fill_opacity;
        s
    }

    /// Скорость анимаций панелей: «замедлить» главнее ползунка.
    fn speed(&self) -> f32 {
        if self.slow { 0.25 } else { self.anim_speed }
    }

    /// Один кадр.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if let Some(p) = &mut self.perf {
            p.begin();
            if let Some(q) = p.query()
                && self.query != q
            {
                q.clone_into(&mut self.query);
            }
        }
        self.count_frame(&ctx);
        if let Some(t) = &mut self.trace {
            t.begin(&ctx);
        }
        self.app_shortcuts(&ctx);

        Panel::left("radial-demo.controls")
            .resizable(false)
            .exact_size(PANEL_W)
            .show(ui, |ui| self.controls(ui, &ctx));
        Panel::top("radial-demo.tabs")
            .resizable(false)
            .show(ui, |ui| self.tabs(ui));
        // Экземпляр панели текущей вкладки (кнопка «Забыть память» пульта)
        // ставит сцена этого кадра.
        self.tab_instance = None;
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Orbit => self.orbit_tab(ui),
            Tab::HexOrbit => self.hexorbit_tab(ui),
            Tab::HexField => self.hexfield_tab(ui),
            Tab::Fan => self.fan_tab(ui),
            Tab::Wheel => self.wheel_tab(ui),
            Tab::Hud => self.radar(ui),
            Tab::Popup => popup_help(ui),
            Tab::Dock => self.dock_tab(ui),
            Tab::Host => self.host_tab(ui),
            Tab::Tabs => self.tabs_scene.ui(ui, texts(self.english)),
        });
        if self.tab == Tab::Hud {
            self.huds(&ctx);
        }
        self.popup(&ctx);
        if let Some(t) = &mut self.trace {
            let w = &self.world;
            t.end(&ctx, [w.clicks, w.drags, w.wheels, w.keys]);
        }
        if let Some(p) = &mut self.perf {
            p.end(&ctx);
        }
    }

    /// Счётчик кадров за последнюю секунду.
    fn count_frame(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        self.frames.push_back(now);
        while self.frames.front().is_some_and(|&t| t < now - 1.0) {
            self.frames.pop_front();
        }
        self.frame_total += 1;
    }

    /// Ctrl+K — фильтр, Ctrl+Space — палитра у указателя.
    fn app_shortcuts(&mut self, ctx: &Context) {
        let ctrl = |k| KeyboardShortcut::new(Modifiers::CTRL, k);
        if ctx.input_mut(|i| i.consume_shortcut(&ctrl(Key::K))) {
            self.focus_query = true;
            // Фильтр общий у орбиты, сот, веера, колеса и HUD веера/колеса.
            let uses_filter = match self.tab {
                Tab::Orbit | Tab::HexOrbit | Tab::HexField | Tab::Fan | Tab::Wheel => true,
                Tab::Hud => self.hud_kind != HudKind::Battle,
                _ => false,
            };
            if !uses_filter {
                self.tab = Tab::Orbit;
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&ctrl(Key::Space))) {
            if self.popup_open {
                self.popup_open = false;
            } else {
                self.popup_open = true;
                self.popup_anchor = ctx
                    .input(|i| i.pointer.hover_pos())
                    .unwrap_or_else(|| ctx.content_rect().center());
            }
        }
    }

    fn push_log(&mut self, src: &'static str, text: String, hold: Option<RadialId>) {
        if hold.is_some()
            && let Some(last) = self.log.front_mut()
            && last.src == src
            && last.hold == hold
        {
            last.text = text;
            return;
        }
        self.log.push_front(LogLine { src, text, hold });
        self.log.truncate(LOG_LEN);
    }

    /// Записать события панели в журнал.
    fn log_events(
        &mut self,
        src: &'static str,
        radial: &Radial<'_, Act>,
        events: &[RadialEvent<Act>],
    ) {
        for e in events {
            let hold = match e {
                RadialEvent::HoldProgress { id, .. } => Some(*id),
                _ => None,
            };
            self.push_log(src, describe(radial, e), hold);
        }
    }

    // -----------------------------------------------------------------------
    // Применение событий: данные меняет приложение
    // -----------------------------------------------------------------------

    fn apply_nav(&mut self, ctx: &Context, events: &[RadialEvent<Act>]) {
        for e in events {
            match e {
                RadialEvent::Action(a) => {
                    self.last_action = Some(*a);
                    if *a == Act::Downloads {
                        self.model.downloads = 0;
                    }
                    if *a == Act::Leaks {
                        self.model.leaks_warn = false;
                    }
                }
                RadialEvent::Toggled { id, on } => {
                    if *id == RadialId::new("settings.dark") {
                        // Переключатель темы: противоположный пак (тот же
                        // выбор — кнопка рядом с темой на пульте).
                        if *on != self.pack.palette.is_dark {
                            let next = egui_theme_kit::opposite(self.pack).or_else(|| {
                                if *on {
                                    egui_theme_kit::first_dark()
                                } else {
                                    egui_theme_kit::first_light()
                                }
                            });
                            if let Some(p) = next {
                                self.set_pack(ctx, p);
                            }
                        }
                        self.model.dark_mode = *on;
                    } else if *id == RadialId::new("settings.sound") {
                        self.model.sound = *on;
                    }
                }
                RadialEvent::Stepped { id, value } if *id == RadialId::new("settings.zoom") => {
                    self.model.zoom_step = *value;
                }
                _ => {}
            }
        }
    }

    fn apply_battle(&mut self, events: &[RadialEvent<Act>]) {
        for e in events {
            match e {
                RadialEvent::Action(Act::Battle(on)) => self.model.battle_on = *on,
                RadialEvent::Toggled { id, on } => {
                    let modes = [
                        ("b.mode.atk", Mode::Attack),
                        ("b.mode.def", Mode::Defend),
                        ("b.mode.gat", Mode::Gather),
                    ];
                    if let Some((_, m)) = modes.iter().find(|(k, _)| *id == RadialId::new(*k)) {
                        // Радио: выключить текущий режим нельзя, выбор другого
                        // выключает прежний.
                        if *on {
                            self.model.mode = *m;
                        }
                    } else if *id == RadialId::new("b.heal") {
                        self.model.auto_heal = *on;
                    }
                }
                RadialEvent::Stepped { id, value } if *id == RadialId::new("b.thr") => {
                    self.model.hp_threshold = *value;
                }
                _ => {}
            }
        }
    }

    fn apply_quick(&mut self, events: &[RadialEvent<Act>]) {
        for e in events {
            match e {
                RadialEvent::Action(Act::Potion) => {
                    self.model.potions = self.model.potions.saturating_sub(1);
                }
                RadialEvent::Action(Act::Shield) => self.model.shield_ready = false,
                RadialEvent::Action(Act::Mark) => self.next_target(),
                RadialEvent::Action(a) => self.last_action = Some(*a),
                _ => {}
            }
        }
    }

    /// Следующая враждебная цель (действие «Метка»).
    fn next_target(&mut self) {
        let n = self.model.targets.len();
        let start = self.model.selected_target.map_or(0, |i| i + 1);
        self.model.selected_target = (0..n)
            .map(|k| (start + k) % n)
            .find(|&i| self.model.targets[i].hostile);
    }

    /// «Сброс»: состояния всех панелей (выбор, раскрытие, страницы,
    /// положения HUD), открытые колесо и палитра, данные модели, журнал.
    fn reset(&mut self) {
        for s in [
            &mut self.nav_state,
            &mut self.battle_state,
            &mut self.quick_state,
            &mut self.palette_state,
            &mut self.dock_state,
            &mut self.hex_state,
            &mut self.field_state,
            &mut self.fan_state,
            &mut self.wheel_state,
            &mut self.wheel_hud_state,
            &mut self.fan_hud_state,
        ] {
            *s = RadialState::default();
        }
        self.tab_states = [RadialState::default(), RadialState::default()];
        self.wheel_open = false;
        self.popup_open = false;
        self.model = Model::new();
        self.model.dark_mode = self.pack.palette.is_dark;
        self.log.clear();
    }

    /// Положение HUD сменили на пульте — забыть перенос, чтобы новое
    /// начальное положение было видно сразу.
    fn forget_hud_placement(&mut self) {
        self.battle_state.placement = None;
        self.fan_hud_state.placement = None;
        self.wheel_hud_state.placement = None;
    }

    /// Какие виды показывает текущая вкладка.
    fn shown(&self) -> Shown {
        let mut v = Shown::default();
        match self.tab {
            Tab::Orbit | Tab::Host => v.orbit = true,
            Tab::HexOrbit | Tab::HexField => v.hex = true,
            Tab::Fan => v.fan = true,
            Tab::Wheel => v.wheel = true,
            Tab::Hud => match self.hud_kind {
                HudKind::Battle => {
                    v.orbit = true;
                    v.hex = self.hud_hex;
                }
                HudKind::Fan => v.fan = true,
                HudKind::Wheel => v.wheel = true,
            },
            Tab::Popup => match self.popup_kind {
                PopupKind::Orbit => v.orbit = true,
                PopupKind::Fan => v.fan = true,
                PopupKind::Wheel => v.wheel = true,
            },
            Tab::Dock => match self.dock_view {
                DockView::Orbit => v.orbit = true,
                DockView::HexOrbit | DockView::HexField => v.hex = true,
                DockView::Fan => v.fan = true,
                DockView::Wheel => v.wheel = true,
            },
            // У сцены «Вкладки» — свои панели и стиль.
            Tab::Tabs => {}
        }
        v
    }

    /// Состояние панели текущей вкладки, которую можно свернуть (`None` —
    /// поле сот, палитра, popup-колесо, сцена «Вкладки»).
    fn current_state(&mut self) -> Option<&mut RadialState> {
        Some(match self.tab {
            Tab::Orbit => &mut self.nav_state,
            Tab::HexOrbit => &mut self.hex_state,
            Tab::Fan => &mut self.fan_state,
            Tab::Wheel if self.wheel_pinned => &mut self.wheel_state,
            Tab::Hud => match self.hud_kind {
                HudKind::Battle => &mut self.battle_state,
                HudKind::Fan => &mut self.fan_hud_state,
                HudKind::Wheel => &mut self.wheel_hud_state,
            },
            Tab::Dock if self.dock_view != DockView::HexField => &mut self.dock_state,
            Tab::Host => &mut self.tab_states[self.inner_tab],
            _ => return None,
        })
    }

    /// Группа «Размеры и состояние»: метрики стиля, пропорции колеса,
    /// свёрнутость панели текущей вкладки.
    fn sizes_ui(&mut self, ui: &mut Ui) {
        let v = self.shown();
        let any = v.orbit || v.hex || v.fan || v.wheel;
        ui.label(
            RichText::new(
                "Длины — pt стиля при площади 480 (колесо — при квадрате 364), панель \
                 масштабирует их вместе с «Размером». Серые строки текущая вкладка не \
                 читает. Значения держатся между кадрами, в покое кадров не просят.",
            )
            .weak()
            .small(),
        );
        let off_hint = match self.tab {
            Tab::HexField => "Поле сот не сворачивается: у него нет хаба (R9).",
            Tab::Popup => "Палитра не сворачивается — она закрывается.",
            Tab::Wheel => {
                "Popup-колесо не сворачивается: «Закрепить на экране» показывает его \
                 HUD-ом, а HUD сворачивается."
            }
            Tab::Dock => "Поле сот в доке не сворачивается (R9).",
            _ => "У сцены «Вкладки» — свои панели.",
        };
        match self.current_state() {
            Some(st) => {
                ui.checkbox(&mut st.collapsed, "панель свёрнута")
                    .on_hover_text(
                        "RadialState::collapsed панели текущей вкладки — то же, что короткое \
                     нажатие хаба (у колеса — центра). Состояние меняет приложение, \
                     события Collapsed нет.",
                    );
            }
            None => {
                let mut off = false;
                ui.add_enabled(false, egui::Checkbox::new(&mut off, "панель свёрнута"))
                    .on_disabled_hover_text(off_hint);
            }
        }
        let st = &mut self.style;
        let (wheel_hub, wheel_tile) = (&mut self.wheel_hub, &mut self.wheel_tile);
        egui::Grid::new("radial-demo.grid-sizes")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                size_row(
                    ui,
                    v.orbit,
                    "Хаб орбиты",
                    &mut st.hub_size,
                    20.0..=240.0,
                    1.0,
                    "hub_size: диаметр хаба орбиты. Не меньше 28 (цель попадания) и не \
                     больше кольца узлов без зазора 10 pt — хаб с бейджем не накрывает \
                     узлы. Центр сот, веера и колеса — свои (ниже).",
                );
                ui.label("");
                ui.label(
                    RichText::new(format!("действует: {:.0} pt", orbit_hub_effective(st)))
                        .weak()
                        .small(),
                );
                ui.end_row();
                size_row(
                    ui,
                    v.orbit,
                    "Узел орбиты",
                    &mut st.node_size,
                    20.0..=90.0,
                    1.0,
                    "node_size: диаметр узла орбиты (не меньше 28; много узлов — \
                     ужимаются по хорде кольца)",
                );
                size_row(
                    ui,
                    v.orbit,
                    "Кольцо орбиты",
                    &mut st.ring_radius,
                    60.0..=220.0,
                    1.0,
                    "ring_radius: радиус кольца узлов орбиты",
                );
                size_row(
                    ui,
                    v.orbit,
                    "Дуга чипов",
                    &mut st.chip_radius,
                    120.0..=260.0,
                    1.0,
                    "chip_radius: радиус дуги, по которой стоят чипы детей орбиты",
                );
                size_row(
                    ui,
                    v.hex,
                    "Сота",
                    &mut st.hex_size,
                    16.0..=60.0,
                    1.0,
                    "hex_size: сторона соты (орбита из сот, поле; сверху ограничена \
                     диаметром). Центр орбиты из сот — карточка 1,75 соты: растёт вместе с \
                     сотами, отдельного размера нет (кольцо 1 вокруг — зазор до сот).",
                );
                size_row(
                    ui,
                    v.orbit || v.hex,
                    "Ширина чипа",
                    &mut st.chip_w,
                    40.0..=160.0,
                    1.0,
                    "chip_w: ширина чипа детей орбиты (у сот ширина — по тексту, chip_w — \
                     запасная)",
                );
                size_row(
                    ui,
                    v.orbit || v.hex,
                    "Высота чипа",
                    &mut st.chip_h,
                    16.0..=44.0,
                    1.0,
                    "chip_h: высота чипа детей орбиты и сот (не ниже 20)",
                );
                size_row(
                    ui,
                    v.orbit || v.hex,
                    "Разброс чипов, °",
                    &mut st.chip_spread_deg,
                    8.0..=60.0,
                    1.0,
                    "chip_spread_deg: угловой шаг чипов по дуге (орбита, соты)",
                );
                size_row(
                    ui,
                    v.orbit || v.hex,
                    "Значок",
                    &mut st.icon_size,
                    10.0..=22.0,
                    1.0,
                    "icon_size: значок узлов, хаба и чипов орбиты и сот (не больше 22); у \
                     веера и колеса — размеры вида v7",
                );
                size_row(
                    ui,
                    any,
                    "Анимация, с",
                    &mut st.anim_secs,
                    0.05..=2.0,
                    0.05,
                    "anim_secs: длительность раскрытия узла (все виды; «Скорость» делит её)",
                );
                size_row(
                    ui,
                    any,
                    "Ступенька, мс",
                    &mut st.stagger_ms,
                    0.0..=200.0,
                    5.0,
                    "stagger_ms: задержка между соседними узлами при раскрытии (0 — разом)",
                );
                size_row(
                    ui,
                    v.wheel,
                    "Центр колеса",
                    wheel_hub,
                    30.0..=90.0,
                    1.0,
                    "Wheel::hub_radius: апофема центра колеса, pt при квадрате 364 (40 … \
                     R1 − 52, при плитках по умолчанию — до 80). Габарит колеса не \
                     меняется: центр растёт за счёт секторов.",
                );
                size_row(
                    ui,
                    v.wheel,
                    "Плитки колеса",
                    wheel_tile,
                    24.0..=90.0,
                    1.0,
                    "Wheel::tile_depth: глубина плиток детей (30 … 82). Внешний край плиток \
                     постоянен — они растут внутрь за счёт секторов; если сектор стал бы \
                     мельче 48 pt, уступает центр.",
                );
                let (h, t) = wheel_effective(*wheel_hub, *wheel_tile);
                ui.label("");
                ui.label(
                    RichText::new(format!(
                        "действует: центр {h:.0}, плитки {t:.0}, сектор {:.0} pt",
                        174.0 - t - (h + 4.0)
                    ))
                    .weak()
                    .small(),
                );
                ui.end_row();
            });
        if v.fan {
            ui.label(
                RichText::new(
                    "Веер: ячейки, хаб и карточка — утверждённый вид v7, меняется только \
                     «Размер» (Size).",
                )
                .weak()
                .small(),
            );
        }
        if ui
            .button("Размеры по умолчанию")
            .on_hover_text("Метрики стиля темы и пропорции колеса 54 / 42")
            .clicked()
        {
            let d = egui_theme_kit::widgets::radial_theme(&self.pack.palette);
            let track = self.style.track_opacity;
            copy_metrics(&d, &mut self.style);
            self.style.track_opacity = track;
            self.wheel_hub = WHEEL_HUB;
            self.wheel_tile = WHEEL_TILE;
        }
    }

    /// Группа «дополнительно»: билдеры, которых нет на основном пульте.
    fn extras_ui(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label(
            RichText::new("Действуют на панели вкладок и HUD (не на палитру).")
                .weak()
                .small(),
        );
        egui::Grid::new("radial-demo.grid-extra")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Фокус");
                let focuses = [
                    (None, "умолчание"),
                    (Some(Focus::Tab), "Tab"),
                    (Some(Focus::Manual), "Manual"),
                    (Some(Focus::Off), "Off"),
                ];
                let name = focuses
                    .iter()
                    .find(|(f, _)| *f == self.focus)
                    .map_or("?", |(_, n)| n);
                egui::ComboBox::from_id_salt("radial-demo.focus")
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (f, n) in focuses {
                            ui.selectable_value(&mut self.focus, f, n);
                        }
                    })
                    .response
                    .on_hover_text(
                        "focus: умолчание — Tab у show/show_in, Off у show_hud; Manual — \
                         только кнопкой «Фокус панели» (request_focus); Off — Tab мимо панели",
                    );
                ui.end_row();

                ui.label("Выравнивание");
                let aligns = [
                    (Align2::LEFT_TOP, "лево-верх"),
                    (Align2::CENTER_TOP, "центр-верх"),
                    (Align2::RIGHT_TOP, "право-верх"),
                    (Align2::LEFT_CENTER, "лево"),
                    (Align2::CENTER_CENTER, "центр"),
                    (Align2::RIGHT_CENTER, "право"),
                    (Align2::LEFT_BOTTOM, "лево-низ"),
                    (Align2::CENTER_BOTTOM, "центр-низ"),
                    (Align2::RIGHT_BOTTOM, "право-низ"),
                ];
                let name = aligns
                    .iter()
                    .find(|(a, _)| *a == self.align)
                    .map_or("?", |(_, n)| n);
                egui::ComboBox::from_id_salt("radial-demo.align")
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (a, n) in aligns {
                            ui.selectable_value(&mut self.align, a, n);
                        }
                    })
                    .response
                    .on_hover_text(
                        "align: квадрат орбиты и сот в лишнем месте вкладки (уменьшите «Размер»)",
                    );
                ui.end_row();

                ui.label("Слой HUD");
                let orders = [
                    (None, "умолчание"),
                    (Some(Order::Background), "Background"),
                    (Some(Order::Middle), "Middle"),
                    (Some(Order::Foreground), "Foreground"),
                ];
                let name = orders
                    .iter()
                    .find(|(o, _)| *o == self.order)
                    .map_or("?", |(_, n)| n);
                egui::ComboBox::from_id_salt("radial-demo.order")
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (o, n) in orders {
                            ui.selectable_value(&mut self.order, o, n);
                        }
                    })
                    .response
                    .on_hover_text(
                        "order: HUD с рамкой — Middle (ниже всплывающих окон); Background \
                         прячет HUD под центральной панелью; Foreground — над выпадающими \
                         списками пульта",
                    );
                ui.end_row();

                ui.label("Сдвиг HUD");
                let changed = ui
                    .horizontal(|ui| {
                        let x = ui.add(egui::DragValue::new(&mut self.hud_offset.x).prefix("x "));
                        let y = ui.add(egui::DragValue::new(&mut self.hud_offset.y).prefix("y "));
                        x.changed() || y.changed()
                    })
                    .inner;
                if changed {
                    self.forget_hud_placement();
                }
                ui.end_row();

                ui.label("Начало HUD");
                let mut placement = self.hud_placement;
                let name = |p: Option<Anchor>| {
                    p.map_or("по якорю".to_owned(), |a| format!("{a:?}"))
                };
                egui::ComboBox::from_id_salt("radial-demo.placement")
                    .selected_text(name(placement))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut placement, None, name(None));
                        for a in [
                            Anchor::TopLeft,
                            Anchor::Top,
                            Anchor::TopRight,
                            Anchor::Left,
                            Anchor::Center,
                            Anchor::Right,
                            Anchor::BottomLeft,
                            Anchor::Bottom,
                            Anchor::BottomRight,
                        ] {
                            ui.selectable_value(&mut placement, Some(a), name(Some(a)));
                        }
                    })
                    .response
                    .on_hover_text(
                        "placement: начальное положение главного HUD (Pinned у якоря), пока \
                         его не перенесли; смена сбрасывает перенос",
                    );
                if placement != self.hud_placement {
                    self.hud_placement = placement;
                    self.forget_hud_placement();
                }
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.panels_enabled, "панели включены")
                .on_hover_text("enabled(false): панель приглушена и поглощает ввод");
            ui.checkbox(&mut self.model.debug_hidden, "скрыть «Отладку»")
                .on_hover_text("Node::visible(false): узел «Отладка» орбиты не показывается и не занимает место");
            ui.checkbox(&mut self.short_memory, "короткая память")
                .on_hover_text(
                    "memory_ttl(2 прохода, 1 с): скрытая панель забывает память, когда \
                 показывается другая (RadialState остаётся)",
                );
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Фокус панели")
                .on_hover_text("request_focus(true) панели текущей вкладки (нужно при Manual)")
                .clicked()
            {
                self.want_focus = true;
            }
            if ui
                .add_enabled(
                    self.tab_instance.is_some(),
                    egui::Button::new("Забыть память"),
                )
                .on_hover_text(
                    "forget(ctx, instance) панели текущей вкладки: следующий показ — как \
                     первый (без анимации «из ничего»)",
                )
                .clicked()
                && let Some(id) = self.tab_instance
            {
                Orbit::forget(ctx, id);
                self.push_log("демо", "forget: память панели забыта".to_owned(), None);
            }
        });
    }

    // -----------------------------------------------------------------------
    // Пульт
    // -----------------------------------------------------------------------

    fn controls(&mut self, ui: &mut Ui, ctx: &Context) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.controls_inner(ui, ctx));
    }

    fn controls_inner(&mut self, ui: &mut Ui, ctx: &Context) {
        // Пульт узкий: ползунки короче умолчания, чтобы строка помещалась.
        ui.spacing_mut().slider_width = 90.0;
        ui.add_space(6.0);
        ui.heading("egui-radial");
        ui.label(
            RichText::new("Круговые панели: орбита, соты, веер, колесо, HUD, палитра, док").weak(),
        );
        ui.add_space(4.0);
        help(ui);
        ui.separator();

        egui::Grid::new("radial-demo.grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Тема");
                ui.horizontal(|ui| {
                    let mut choice = self.pack.id;
                    egui::ComboBox::from_id_salt("radial-demo.pack")
                        .selected_text(self.pack.name)
                        .show_ui(ui, |ui| {
                            for p in egui_theme_kit::packs() {
                                ui.selectable_value(&mut choice, p.id, p.name);
                            }
                        });
                    if choice != self.pack.id
                        && let Some(p) = egui_theme_kit::by_id(choice)
                    {
                        self.set_pack(ctx, p);
                    }
                    let dark = self.pack.palette.is_dark;
                    if ui
                        .button(if dark {
                            "Светлая"
                        } else {
                            "Тёмная"
                        })
                        .on_hover_text(
                            "Пак противоположной яркости (то же — переключатель «Тёмная» \
                             в «Настройках» орбиты)",
                        )
                        .clicked()
                        && let Some(p) = egui_theme_kit::opposite(self.pack)
                    {
                        self.set_pack(ctx, p);
                    }
                });
                ui.end_row();

                ui.label("Заливка");
                ui.add(egui::Slider::new(&mut self.fill_opacity, 0.2..=1.0).text("fill_opacity"));
                ui.end_row();

                ui.label("Трек");
                ui.add(
                    egui::Slider::new(&mut self.style.track_opacity, 0.0..=1.0)
                        .text("track_opacity"),
                );
                ui.end_row();

                ui.label("Скорость");
                ui.add_enabled(
                    !self.slow,
                    egui::Slider::new(&mut self.anim_speed, 0.25..=4.0)
                        .logarithmic(true)
                        .fixed_decimals(2)
                        .suffix("×"),
                );
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.slow, "Замедлить ×0.25");
                ui.end_row();

                ui.label("Подписи");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.labels, Labels::Auto, "Auto");
                    ui.radio_value(&mut self.labels, Labels::Always, "Всегда");
                    ui.radio_value(&mut self.labels, Labels::None, "Нет");
                });
                ui.end_row();

                ui.label("Ёмкость орбиты");
                ui.add(egui::Slider::new(&mut self.capacity, 3..=12).text("мест"));
                ui.end_row();

                ui.label("Размер");
                let class = match self.tab {
                    Tab::HexOrbit => self.hex_class,
                    Tab::HexField => self.field_class,
                    Tab::Fan => self.fan_class,
                    Tab::Wheel => self.wheel_class,
                    _ => self.nav_class,
                };
                ui.add(
                    egui::Slider::new(&mut self.size_pt, 120.0..=640.0)
                        .step_by(4.0)
                        .text(format!("pt · {class:?}")),
                );
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.backdrop, "подложка")
                .on_hover_text("backdrop: диск под панелью (орбита, соты, веер, колесо, HUD)");
            ui.checkbox(&mut self.animate, "анимация");
            ui.checkbox(&mut self.shortcuts, "сочетания F2/F3")
                .on_hover_text("shortcuts: F2 — «Обзор», F3 — «Карта» орбиты");
            ui.checkbox(&mut self.english, "служебные тексты: English")
                .on_hover_text(
                    "texts: «Ещё», «Выберите пункт», «Вкл»… — подписи узлов свои у приложения",
                );
        });

        egui::CollapsingHeader::new("Размеры и состояние")
            .default_open(true)
            .show(ui, |ui| self.sizes_ui(ui));

        egui::CollapsingHeader::new("Соты")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("radial-demo.grid-hex")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Ёмкость сот");
                        ui.add(egui::Slider::new(&mut self.hex_capacity, 1..=12).text("позиций"));
                        ui.end_row();
                        ui.label("Ёмкость поля");
                        ui.add(egui::Slider::new(&mut self.field_capacity, 1..=37).text("клеток"));
                        ui.end_row();
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.hex_slots, "слоты сот")
                        .on_hover_text("slots: свободная клетка — «+», нажатие добавляет узел");
                    ui.checkbox(&mut self.field_pan, "тяга поля").on_hover_text(
                        "HexField::pan: тяга с пустого места и с сот, двойной клик — домой",
                    );
                    ui.checkbox(&mut self.field_lens, "лупа")
                        .on_hover_text("HexField::lens: соты под указателем крупнее");
                    ui.checkbox(&mut self.field_parallax, "параллакс")
                        .on_hover_text("HexField::parallax: картинка поля едет к указателю");
                });
            });

        egui::CollapsingHeader::new("Веер и колесо")
            .default_open(true)
            .show(ui, |ui| {
                egui::Grid::new("radial-demo.grid-fan")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Ёмкость веера");
                        ui.add(egui::Slider::new(&mut self.fan_capacity, 3..=7));
                        ui.end_row();

                        ui.label("Угол");
                        ui.horizontal_wrapped(|ui| {
                            for (c, t) in [
                                (Corner::TopLeft, "ЛВ"),
                                (Corner::TopRight, "ПВ"),
                                (Corner::BottomLeft, "ЛН"),
                                (Corner::BottomRight, "ПН"),
                                (Corner::Auto, "Auto"),
                            ] {
                                ui.radio_value(&mut self.fan_corner, c, t);
                            }
                        });
                        ui.end_row();

                        ui.label("Дети веера");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut self.fan_children, FanChildren::Plates, "Плашки");
                            ui.radio_value(&mut self.fan_children, FanChildren::Row, "Ряд");
                            ui.radio_value(&mut self.fan_children, FanChildren::Auto, "Auto")
                                .on_hover_text(
                                    "Ряд — до 4 детей без переключателей и шагов, если подписи \
                                     помещаются; иначе плашки («Витрина» — всегда плашки)",
                                );
                        });
                        ui.end_row();

                        ui.label("Детей у веера");
                        ui.add(egui::Slider::new(&mut self.fan_kids, 3..=10))
                            .on_hover_text("Детей «Профайлера»; больше 6 — страница плашек «ещё…»");
                        ui.end_row();

                        ui.label("Ёмкость колеса");
                        ui.add(egui::Slider::new(&mut self.wheel_capacity, 1..=8))
                            .on_hover_text("Узлов больше ёмкости — страницы колеса");
                        ui.end_row();

                        ui.label("Детей у колеса");
                        ui.add(egui::Slider::new(&mut self.wheel_kids, 3..=10))
                            .on_hover_text("Детей «Профайлера»; 7 — наибольшее число плиток; больше — 6 + «ещё…»");
                        ui.end_row();

                        ui.label("Жест колеса");
                        ui.horizontal(|ui| {
                            for b in [
                                PointerButton::Primary,
                                PointerButton::Secondary,
                                PointerButton::Middle,
                            ] {
                                ui.radio_value(&mut self.wheel_button, b, button_name(b));
                            }
                        });
                        ui.end_row();

                        ui.label("Подложка колеса");
                        ui.checkbox(&mut self.wheel_plate, "оффсет 6 pt со ступенью под плитками")
                            .on_hover_text(
                                "Подложка под секторами (макет v7): зазоры между секторами — \
                                 её цвета, поле вокруг и ступень над плитками поглощают \
                                 нажатие (не команда, не «мимо»); выключена — зазоры \
                                 прозрачны, поле пропускает ввод миру",
                            );
                        ui.end_row();

                        ui.label("Потеря фокуса");
                        egui::ComboBox::from_id_salt("wheel-focus-loss")
                            .selected_text(focus_loss_name(self.wheel_focus_loss))
                            .show_ui(ui, |ui| {
                                for f in [
                                    FocusLoss::KeepOpen,
                                    FocusLoss::CloseMidGesture,
                                    FocusLoss::Close,
                                ] {
                                    ui.selectable_value(
                                        &mut self.wheel_focus_loss,
                                        f,
                                        focus_loss_name(f),
                                    );
                                }
                            })
                            .response
                            .on_hover_text(
                                "Окно потеряло фокус (Alt+Tab), пока колесо открыто: жест \
                                 отменяется всегда, команды нет; «Оставить» — колесо ждёт \
                                 щелчка, «Закрыть в жесте» — закрыть, только если кнопка \
                                 была зажата, «Закрыть» — закрыть всегда",
                            );
                        ui.end_row();
                    });
                ui.checkbox(&mut self.showcase, "витрина: +5 узлов")
                    .on_hover_text(
                        "Узлы-шаг (колесо мыши), переключатель, индикатор, удержание и \
                         «Витрина» с 9 детьми всех видов: у веера — «Ещё», у колеса — \
                         страницы (13 узлов на 8 секторов), у детей — «ещё…»",
                    );
            });

        egui::CollapsingHeader::new("HUD и палитра")
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("HUD над радаром:");
                    ui.radio_value(&mut self.hud_kind, HudKind::Battle, "бой");
                    ui.radio_value(&mut self.hud_kind, HudKind::Fan, "веер");
                    ui.radio_value(&mut self.hud_kind, HudKind::Wheel, "колесо");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled(
                        self.hud_kind == HudKind::Battle,
                        egui::Checkbox::new(&mut self.hud_hex, "автобой из сот"),
                    )
                    .on_hover_text("Автобой над радаром — HexOrbit вместо Orbit");
                    ui.checkbox(&mut self.hud_movable, "перенос").on_hover_text(
                        "movable: тяга, начатая на хабе (у колеса — на центре), переносит \
                         HUD; короткое нажатие по-прежнему сворачивает. Все HUD над \
                         радаром и закреплённое колесо вкладки «Колесо»",
                    );
                    egui::ComboBox::from_id_salt("fan-hud-pin")
                        .selected_text(self.hud_pin.title())
                        .show_ui(ui, |ui| {
                            for m in [PinMode::Nine, PinMode::Corners, PinMode::Grid, PinMode::Off]
                            {
                                ui.selectable_value(&mut self.hud_pin, m, m.title());
                            }
                        })
                        .response
                        .on_hover_text(
                            "pinning: магнит к якорям рамки (призраки видны во время тяги) \
                             или сетка; действует вместе с «перенос»",
                        );
                    ui.checkbox(&mut self.live, "живой радар")
                        .on_hover_text("Мир HUD перерисовывается каждый кадр, как игра");
                });
                ui.horizontal(|ui| {
                    ui.label("Палитра Ctrl+Space:");
                    ui.radio_value(&mut self.popup_kind, PopupKind::Orbit, "орбита");
                    ui.radio_value(&mut self.popup_kind, PopupKind::Fan, "веер");
                    ui.radio_value(&mut self.popup_kind, PopupKind::Wheel, "колесо");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.close_outside, "popup: закрыть нажатием вне")
                        .on_hover_text(
                            "close_on_click_outside: палитра и колесо вкладки «Колесо»; \
                             выключено — закрывают Esc, центр и выбор",
                        );
                    ui.checkbox(&mut self.close_action, "popup: закрыть выбором")
                        .on_hover_text(
                            "close_on_action: Action закрывает палитру и колесо; выключено \
                             — остаются открытыми для серии действий",
                        );
                    ui.checkbox(&mut self.close_chips, "чипы: закрыть нажатием вне")
                        .on_hover_text(
                            "close_chips_on_click_outside: открытые чипы панелей вкладок и HUD \
                             закрываются нажатием мимо панели",
                        );
                });
                if ui
                    .add_enabled(
                        self.tab == Tab::Hud && self.hud_kind == HudKind::Battle,
                        egui::Button::new("Поднять «Быстрые» наверх"),
                    )
                    .on_hover_text(
                        "RadialOutput::bring_to_front: HUD быстрых действий — над автобоем \
                         (перенесите автобой на них, чтобы увидеть порядок)",
                    )
                    .clicked()
                {
                    self.raise_quick = true;
                }
            });

        egui::CollapsingHeader::new("Дополнительно")
            .default_open(false)
            .show(ui, |ui| self.extras_ui(ui, ctx));

        ui.add_space(4.0);
        if ui
            .add_sized(
                [ui.available_width(), 26.0],
                egui::Button::new(format!(
                    "Событие: +1 загрузка, профайлер +{:.0} %",
                    self.progress_step * 100.0
                )),
            )
            .clicked()
        {
            self.model.downloads += 1;
            let p = self.model.profiler + self.progress_step;
            // Ровно 100 % остаётся 100 % (снимок замкнутого контура).
            self.model.profiler = if p > 1.0 + 1e-6 {
                p.rem_euclid(1.0)
            } else {
                p.min(1.0)
            };
        }
        ui.horizontal(|ui| {
            if ui.button("Удар по цели −15 %").clicked() {
                self.model.hit_target();
            }
            if ui.button("Щит готов").clicked() {
                self.model.shield_ready = true;
            }
            if ui
                .button("Сброс")
                .on_hover_text("Состояния всех панелей и данные модели")
                .clicked()
            {
                self.reset();
            }
        });
        ui.add_space(4.0);
        ui.separator();

        ui.horizontal(|ui| {
            ui.label("Кадров за секунду:");
            ui.label(
                RichText::new(self.frames.len().to_string())
                    .strong()
                    .monospace(),
            );
            ui.label(
                RichText::new(format!("всего {}", self.frame_total))
                    .weak()
                    .monospace(),
            );
        });
        ui.label(
            RichText::new(
                "Демо само кадров не просит: в покое счётчик стоит (CPU ≈ 0 %). Кадры идут \
                 только от ввода, анимации раскрытия и удержания.",
            )
            .weak()
            .small(),
        );
        // Кто просил этот кадр (`request_repaint` прошлого прохода): пусто —
        // кадр от ввода.
        let causes = ctx.repaint_causes();
        let causes = if causes.is_empty() {
            "ввод".to_owned()
        } else {
            causes
                .iter()
                .map(|c| {
                    let file = c.file.rsplit(['/', '\\']).next().unwrap_or(c.file);
                    format!("{file}:{}", c.line)
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        ui.label(
            RichText::new(format!("Причина кадра: {causes}"))
                .weak()
                .small(),
        );
        ui.separator();

        ui.label(RichText::new("Журнал RadialEvent").strong());
        ui.add_space(2.0);
        if self.log.is_empty() {
            ui.label(RichText::new("событий ещё не было").weak());
        }
        let accent = self.style.accent;
        for (i, line) in self.log.iter().enumerate() {
            ui.horizontal(|ui| {
                let src = RichText::new(line.src).small().color(accent);
                ui.label(src);
                let text = RichText::new(&line.text).monospace().small();
                ui.label(if i == 0 { text.strong() } else { text.weak() });
            });
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for tab in [
                Tab::Orbit,
                Tab::HexOrbit,
                Tab::HexField,
                Tab::Fan,
                Tab::Wheel,
                Tab::Hud,
                Tab::Popup,
                Tab::Dock,
                Tab::Host,
                Tab::Tabs,
            ] {
                ui.selectable_value(&mut self.tab, tab, tab.title());
            }
            ui.separator();
            let edit = TextEdit::singleline(&mut self.query)
                .hint_text("Фильтр панелей (Ctrl+K)")
                .desired_width(ui.available_width().min(240.0));
            let r = ui.add(edit);
            if std::mem::take(&mut self.focus_query) {
                r.request_focus();
            }
        });
        ui.add_space(2.0);
    }

    // -----------------------------------------------------------------------
    // Сцены
    // -----------------------------------------------------------------------

    /// U1/U2: орбита в потоке вкладки, `Size::Fit`.
    fn orbit_tab(&mut self, ui: &mut Ui) {
        let radial = self.model.nav();
        let selected = self
            .nav_state
            .selected_id()
            .and_then(|id| radial.find(id))
            .map_or("—", |v| v.data.label());
        let action = self.last_action.map_or("—", Act::name);
        let first = self
            .nav_first
            .and_then(|id| radial.find(id))
            .map_or("—", |v| v.data.label());
        ui.label(format!(
            "Выбрано: {selected} · последнее действие: {action} · класс: {:?} · первое \
             совпадение фильтра: {first}",
            self.nav_class
        ));
        inline_hint(ui);
        let hub = egui_radial::Hub::new()
            .glyph(crate::model::glyph(egui_icons::icons::ICON_APPS))
            .badge(egui_radial::Badge::count(self.model.downloads.max(1)))
            .progress(self.model.profiler);
        if self.perf.as_ref().is_some_and(|p| p.no_panel) {
            // База замера: тот же кадр без панели.
            let c = ui.available_rect_before_wrap().center();
            if let Some(p) = &mut self.perf {
                p.hub = Some((c, self.style.ring_radius));
            }
            return;
        }
        let focus = std::mem::take(&mut self.want_focus);
        let orbit = extras!(Orbit::new("nav"), self)
            .align(self.align)
            .request_focus(focus)
            .style(self.style())
            .size(Size::Fit {
                min: 160.0,
                max: self.size_pt,
            })
            .labels(self.labels)
            .capacity(self.capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .shortcuts(self.shortcuts)
            .hub(hub);
        let out = timed(&mut self.perf, || {
            orbit.show(ui, &radial, &mut self.nav_state)
        });
        if let Some(p) = &mut self.perf {
            let d = out.used_rect.width();
            p.hub = Some((out.used_rect.center(), self.style.ring_radius * d / 480.0));
        }
        self.nav_class = out.class;
        self.nav_first = out.first_match;
        self.tab_instance = Some(out.instance);
        self.trace_hex("орбита", &radial, &out, Vec2::ZERO);
        self.log_events("орбита", &radial, &out.events);
        self.apply_nav(ui.ctx(), &out.events);
    }

    /// Орбита из сот в потоке вкладки (`Size::Fit`, фильтр общий с орбитой).
    fn hexorbit_tab(&mut self, ui: &mut Ui) {
        let radial = self.model.hex();
        let action = self.last_action.map_or("—", Act::name);
        ui.label(format!(
            "Последнее действие: {action} · класс: {:?} · слоты: {}",
            self.hex_class,
            if self.hex_slots { "вкл" } else { "выкл" }
        ));
        inline_hint(ui);
        let hub = egui_radial::Hub::new()
            .glyph(crate::model::glyph(egui_icons::icons::ICON_APPS))
            .badge(egui_radial::Badge::count(self.model.downloads.max(1)))
            .progress(self.model.profiler);
        let focus = std::mem::take(&mut self.want_focus);
        let view = extras!(HexOrbit::new("hexorbit"), self)
            .align(self.align)
            .request_focus(focus)
            .style(self.style())
            .size(Size::Fit {
                min: 160.0,
                max: self.size_pt,
            })
            .labels(self.labels)
            .capacity(self.hex_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .shortcuts(self.shortcuts)
            .slots(self.hex_slots)
            .hub(hub);
        let out = timed(&mut self.perf, || {
            view.show(ui, &radial, &mut self.hex_state)
        });
        self.hex_class = out.class;
        self.tab_instance = Some(out.instance);
        self.trace_hex("соты", &radial, &out, self.hex_state.pan);
        self.log_events("соты", &radial, &out.events);
        self.apply_hex(&out.events);
    }

    /// Сотовое поле в прямоугольнике вкладки (`show_in`, `Size::Fit`, фильтр
    /// общий с орбитой).
    fn hexfield_tab(&mut self, ui: &mut Ui) {
        let radial = self.model.field();
        let action = self.last_action.map_or("—", Act::name);
        ui.label(format!(
            "Последнее действие: {action} · класс: {:?} · слоты: {}",
            self.field_class,
            if self.hex_slots { "вкл" } else { "выкл" }
        ));
        ui.label(
            RichText::new(
                "Поле не переносится и не сворачивается (у поля нет хаба, R9): тяга поля \
                 («тяга поля» в «Сотах») сдвигает соты внутри, место и размер поля задаёт \
                 приложение (здесь — тело вкладки; в доке — рамка Host::Rect).",
            )
            .weak()
            .small(),
        );
        let rect = ui.available_rect_before_wrap();
        let hub = egui_radial::Hub::new()
            .glyph(crate::model::glyph(egui_icons::icons::ICON_APPS))
            .badge(egui_radial::Badge::count(self.model.downloads.max(1)));
        if self.perf.as_ref().is_some_and(|p| p.no_panel) {
            // База замера: тот же кадр без панели.
            if let Some(p) = &mut self.perf {
                let d = rect.width().min(rect.height()).min(self.size_pt);
                p.hub = Some((rect.center(), 0.3 * d));
            }
            return;
        }
        let focus = std::mem::take(&mut self.want_focus);
        let view = extras!(HexField::new("hexfield"), self)
            .request_focus(focus)
            .style(self.style())
            .size(Size::Fit {
                min: 160.0,
                max: self.size_pt,
            })
            .labels(self.labels)
            .capacity(self.field_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .shortcuts(self.shortcuts)
            .slots(self.hex_slots)
            .pan(self.field_pan)
            .lens(self.field_lens)
            .parallax(self.field_parallax)
            .hub(hub);
        let out = timed(&mut self.perf, || {
            view.show_in(ui, rect, &radial, &mut self.field_state)
        });
        if let Some(p) = &mut self.perf {
            let d = out.used_rect.width();
            p.hub = Some((out.used_rect.center(), 0.3 * d));
        }
        self.field_class = out.class;
        self.tab_instance = Some(out.instance);
        self.trace_hex("поле", &radial, &out, self.field_state.pan);
        self.log_events("поле", &radial, &out.events);
        self.apply_field(&out.events);
    }

    /// Веер в «сцене» вкладки (`show_in` в окне `fan_area`, по умолчанию
    /// 480 × 480, как сцена макета): угол, дети, подписи, ёмкость, фильтр,
    /// подложка — с пульта.
    fn fan_tab(&mut self, ui: &mut Ui) {
        let radial = self.model.fan(self.fan_kids, self.showcase);
        let action = self.last_action.map_or("—", Act::name);
        ui.label(format!(
            "Последнее действие: {action} · класс: {:?} · угол: {:?} · дети: {:?} · звук: {} · \
             масштаб: {:.2}",
            self.fan_class,
            self.fan_corner,
            self.fan_children,
            if self.model.sound {
                "вкл"
            } else {
                "выкл"
            },
            self.model.zoom_step,
        ));
        inline_hint(ui);
        let avail = ui.available_rect_before_wrap();
        let size = vec2(
            self.fan_area.x.min(avail.width()),
            self.fan_area.y.min(avail.height()),
        );
        let rect = Rect::from_min_size(avail.min + vec2(2.0, 2.0), size);
        // Сцена — тон мира с тонкой рамкой (подложка веера читается на ней,
        // как в макете).
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(6),
            ui.visuals().extreme_bg_color,
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            StrokeKind::Outside,
        );
        let hub = egui_radial::Hub::new()
            .glyph(crate::model::glyph(egui_icons::icons::ICON_APPS))
            .badge(egui_radial::Badge::count(self.model.downloads.max(1)));
        if self.perf.as_ref().is_some_and(|p| p.no_panel) {
            // База замера: тот же кадр без панели (веер 304 pt в правом
            // нижнем углу сцены, хаб в 38 pt от вершины).
            if let Some(p) = &mut self.perf {
                p.hub = Some((rect.max - vec2(38.0, 38.0), 142.0));
                p.fan_deg = 225.0;
            }
            return;
        }
        let focus = std::mem::take(&mut self.fan_focus) | std::mem::take(&mut self.want_focus);
        let view = extras!(Fan::new("fan"), self)
            .style(self.style())
            .size(Size::Fit {
                min: 160.0,
                max: self.size_pt,
            })
            .corner(self.fan_corner)
            .children(self.fan_children)
            .labels(self.labels)
            .capacity(self.fan_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .shortcuts(self.shortcuts)
            .request_focus(focus)
            .hub(hub);
        let out = timed(&mut self.perf, || {
            view.show_in(ui, rect, &radial, &mut self.fan_state)
        });
        if let Some(p) = &mut self.perf {
            // Хаб в 38·k от вершины (правый нижний угол при `Auto`), лучи
            // ячеек начинаются на 142·k от него.
            let k = out.used_rect.width() / 303.961_3;
            p.hub = Some((out.used_rect.max - vec2(38.0, 38.0) * k, 142.0 * k));
            p.fan_deg = 225.0;
        }
        self.fan_class = out.class;
        self.tab_instance = Some(out.instance);
        self.trace_hex("веер", &radial, &out, Vec2::ZERO);
        self.log_events("веер", &radial, &out.events);
        self.apply_fan(&out.events);
    }

    /// Колесо над «миром» вкладки: нажатие выбранной кнопкой по миру
    /// открывает палитру-колесо у указателя (`show_popup`), смах к сектору или
    /// плитке и отпускание выбирают без второго клика; отпускание без сдвига
    /// оставляет колесо открытым (режим «щелчком»). Кнопка «Открыть колесо»
    /// открывает его в центре мира сразу в режиме «щелчком». Клик мира
    /// игнорируется, пока `pointer_over` (R-W9).
    fn wheel_tab(&mut self, ui: &mut Ui) {
        let radial = self.model.wheel(self.wheel_kids, self.showcase);
        let action = self.last_action.map_or("—", Act::name);
        let mut open_center = false;
        let mut pin_toggle = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.wheel_pinned, egui::Button::new("Открыть колесо"))
                .on_hover_text("В центре мира, режим «щелчком»: наведение и клик, цифры, Esc")
                .clicked()
            {
                open_center = true;
            }
            if ui
                .add_enabled(self.wheel_open, egui::Button::new("Закрыть"))
                .clicked()
            {
                self.wheel_open = false;
            }
            let pin_text = if self.wheel_pinned {
                "Открепить"
            } else {
                "Закрепить на экране"
            };
            if ui
                .button(pin_text)
                .on_hover_text(
                    "Тот же RadialState показывается HUD-ом вместо popup (решение \
                     приложения, без нового API): центр — свернуть/развернуть, тяга \
                     центра — перенос («перенос» на пульте), у краёв мира — магнит. \
                     «Открепить» — снова popup по жесту.",
                )
                .clicked()
            {
                pin_toggle = true;
            }
            ui.label(format!(
                "Кнопка «{}» по миру — жест: нажал, смахнул, отпустил. Потеря фокуса окна \
                 (Alt+Tab) отменяет жест без команды; колесо: {}.",
                button_name(self.wheel_button),
                match self.wheel_focus_loss {
                    FocusLoss::CloseMidGesture => "закроется, если кнопка была зажата",
                    FocusLoss::Close => "закроется",
                    _ => "останется открытым",
                }
            ));
        });
        ui.label(format!(
            "Последнее действие: {action} · класс: {:?} · звук: {} · масштаб: {:.2}",
            self.wheel_class,
            if self.model.sound {
                "вкл"
            } else {
                "выкл"
            },
            self.model.zoom_step,
        ));
        ui.label(
            RichText::new(if self.wheel_pinned {
                "Колесо закреплено (HUD): короткое нажатие центра — свернуть/развернуть, тяга \
                 центра — перенос, сектора — щелчком или жестом с сектора."
            } else {
                "Popup-колесо — жест: не сворачивается и не переносится, закрывается выбором, \
                 Esc или нажатием вне. Постоянное колесо — «Закрепить на экране» или «HUD над \
                 радаром», «колесо»."
            })
            .weak()
            .small(),
        );
        let rect = ui.available_rect_before_wrap();
        let world = ui.allocate_rect(rect, Sense::click_and_drag());
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(6),
            ui.visuals().extreme_bg_color,
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            StrokeKind::Inside,
        );
        let ctx = ui.ctx().clone();
        if pin_toggle {
            // Закрепить: popup больше не вызывается (с тем же состоянием popup
            // и HUD одновременно не показывают), HUD — в точке открытия.
            self.wheel_pinned = !self.wheel_pinned;
            self.wheel_open = false;
            self.wheel_state.placement = None;
            self.wheel_state.collapsed = false;
            if !rect.contains(self.wheel_at) {
                self.wheel_at = rect.center();
            }
        }
        if self.wheel_pinned {
            self.wheel_pinned_hud(&ctx, rect, &world);
            return;
        }
        // Замер колеса: закрытое (выбор закрывает popup) открывается снова.
        if self.perf.as_ref().is_some_and(Perf::wants_wheel_tab) && !self.wheel_open {
            open_center = true;
        }
        if open_center {
            self.wheel_at = rect.center();
            self.wheel_open = true;
        }
        if self.perf.as_ref().is_some_and(|p| p.no_panel) {
            // База замера: тот же кадр без колеса (центр и кольцо секторов —
            // как у колеса 364 pt в центре мира). Без этой ветки «база»
            // `wheelhover` рисовала колесо (панели ≈ 100–160 мкс в отчёте).
            if let Some(p) = &mut self.perf {
                p.hub = Some((self.wheel_at, 95.0));
            }
            return;
        }
        let button = self.wheel_button;
        let press = ctx.input(|i| {
            i.pointer
                .button_pressed(button)
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if let Some(at) = press.filter(|a| rect.contains(*a))
            && !self.wheel_open
        {
            self.wheel_at = at;
            self.wheel_open = true;
        }
        let view = extras!(Wheel::new("wheel"), self)
            .style(self.style())
            .size(Size::Fit {
                min: 160.0,
                max: self.size_pt,
            })
            .plate(self.wheel_plate)
            .on_focus_loss(self.wheel_focus_loss)
            .hub_radius(self.wheel_hub)
            .tile_depth(self.wheel_tile)
            .close_on_click_outside(self.close_outside)
            .close_on_action(self.close_action)
            .labels(self.labels)
            .capacity(self.wheel_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .wheel_step(true)
            .shortcuts(self.shortcuts);
        let (at, open) = (self.wheel_at, self.wheel_open);
        let out = timed(&mut self.perf, || {
            view.show_popup(&ctx, at, open, &radial, &mut self.wheel_state)
        });
        if let Some(p) = &mut self.perf {
            // Середина секторов — 95·k от центра (апофемы 58 и 132 при
            // стороне 364).
            let k = out.used_rect.width() / 364.0;
            p.hub = Some((self.wheel_at, 95.0 * k));
        }
        self.wheel_class = out.class;
        self.tab_instance = Some(out.instance);
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            self.wheel_open = false;
        }
        // R-W9: клик мира в кадре жеста без сдвига — не клик мира.
        if world.clicked() && !out.pointer_over && !self.wheel_open {
            self.push_log("мир", "клик мира".to_owned(), None);
        }
        self.trace_hex("колесо", &radial, &out, Vec2::ZERO);
        self.log_events("колесо", &radial, &out.events);
        self.apply_fan(&out.events);
    }

    /// Колесо вкладки «Колесо», закреплённое на экране: тот же `RadialState`
    /// HUD-ом в рамке мира (R-W13: решение приложения, без нового API).
    /// Центр — свернуть/развернуть, тяга центра — перенос, магнит — по пульту.
    fn wheel_pinned_hud(&mut self, ctx: &Context, rect: Rect, world: &egui::Response) {
        let radial = self.model.wheel(self.wheel_kids, self.showcase);
        let view = extras!(Wheel::new("wheel-pinned"), self)
            .style(self.style())
            .size(Size::Fit {
                min: 160.0,
                max: self.size_pt,
            })
            .plate(self.wheel_plate)
            .hub_radius(self.wheel_hub)
            .tile_depth(self.wheel_tile)
            .labels(self.labels)
            .capacity(self.wheel_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .wheel_step(true)
            .shortcuts(self.shortcuts)
            .movable(self.hud_movable)
            .pinning(self.hud_pin.pinning())
            .host(Host::Rect(rect))
            .anchor(self.wheel_at);
        let id = self.battle_id.with("wheel-pinned");
        let out = timed(&mut self.perf, || {
            view.show_hud(ctx, id, &radial, &mut self.wheel_state)
        });
        self.wheel_class = out.class;
        self.tab_instance = Some(out.instance);
        if world.clicked() && !out.pointer_over {
            self.push_log("мир", "клик мира".to_owned(), None);
        }
        self.trace_hex("колесо", &radial, &out, Vec2::ZERO);
        self.log_events("колесо", &radial, &out.events);
        self.apply_fan(&out.events);
    }

    /// Элементы с префиксом `prefix` (сот, поля, веера, колеса): узлы
    /// `.sound`/`.zoom` и дети «Витрины» `.toggle`/`.step` — звук и масштаб
    /// модели; действие — последнее действие. Остальное — `false`.
    fn apply_elements(&mut self, prefix: &str, e: &RadialEvent<Act>) -> bool {
        let is = |id: &RadialId, tails: [&str; 2]| {
            tails
                .iter()
                .any(|t| *id == RadialId::new(format!("{prefix}.{t}")))
        };
        match e {
            RadialEvent::Action(a) => {
                self.last_action = Some(*a);
                if *a == Act::Downloads {
                    self.model.downloads = 0;
                }
                true
            }
            RadialEvent::Toggled { id, on } if is(id, ["sound", "toggle"]) => {
                self.model.sound = *on;
                true
            }
            RadialEvent::Stepped { id, value } if is(id, ["zoom", "step"]) => {
                self.model.zoom_step = *value;
                true
            }
            _ => false,
        }
    }

    /// События веера и колеса (вкладки, HUD, док): общие id `fan.*`.
    fn apply_fan(&mut self, events: &[RadialEvent<Act>]) {
        for e in events {
            self.apply_elements("fan", e);
        }
    }

    /// События сотового поля: как у орбиты из сот, свои id элементов и
    /// новых узлов.
    fn apply_field(&mut self, events: &[RadialEvent<Act>]) {
        for e in events {
            if self.apply_elements("field", e) {
                continue;
            }
            let RadialEvent::SlotRequested(k) = e else {
                continue;
            };
            let Ok(pos) = u8::try_from(*k) else { continue };
            if self.model.field_added.contains(&pos) {
                continue;
            }
            self.model.field_added.push(pos);
            let slots = &mut self.field_state.slots;
            if slots.len() <= *k {
                slots.resize(*k + 1, None);
            }
            slots[*k] = Some(RadialId::new(("field.new", pos)).value());
        }
    }

    /// События орбиты из сот: действия и элементы — как у навигации,
    /// свободный слот — новый узел на запрошенной позиции.
    fn apply_hex(&mut self, events: &[RadialEvent<Act>]) {
        for e in events {
            if self.apply_elements("hex", e) {
                continue;
            }
            let RadialEvent::SlotRequested(k) = e else {
                continue;
            };
            let Ok(pos) = u8::try_from(*k) else { continue };
            if self.model.hex_added.contains(&pos) {
                continue;
            }
            self.model.hex_added.push(pos);
            let slots = &mut self.hex_state.slots;
            if slots.len() <= *k {
                slots.resize(*k + 1, None);
            }
            slots[*k] = Some(RadialId::new(("hex.new", pos)).value());
        }
    }

    /// Радар-мир: точки целей, клик — выбор цели, колесо — масштаб, тяга —
    /// сдвиг, WASD — сдвиг с клавиатуры. Над ним — два HUD (`huds`).
    fn radar(&mut self, ui: &mut Ui) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let center = rect.center();
        let cam = &mut self.camera;
        if resp.dragged() {
            cam.pan += resp.drag_delta();
            if resp.drag_started() {
                self.world.drags += 1;
            }
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let wheel = ui.input(|i| {
                    i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::MouseWheel { .. }))
                });
                if wheel {
                    self.world.wheels += 1;
                }
                let p = resp.hover_pos().unwrap_or(center);
                let world = (p - center - cam.pan) / cam.zoom;
                cam.zoom = (cam.zoom * (scroll * 0.0025).exp()).clamp(0.35, 4.0);
                cam.pan = p - center - world * cam.zoom;
            }
        }
        if !ui.ctx().egui_wants_keyboard_input() {
            let step = 24.0;
            let moved = ui.input(|i| {
                let mut d = vec2(0.0, 0.0);
                for (k, v) in [
                    (Key::W, vec2(0.0, step)),
                    (Key::S, vec2(0.0, -step)),
                    (Key::A, vec2(step, 0.0)),
                    (Key::D, vec2(-step, 0.0)),
                ] {
                    if i.key_pressed(k) {
                        d += v;
                    }
                }
                d
            });
            if moved != vec2(0.0, 0.0) {
                cam.pan += moved;
                self.world.keys += 1;
            }
        }
        let cam = *cam;
        let to_screen = |w: Pos2| center + cam.pan + w.to_vec2() * cam.zoom;
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            self.world.clicks += 1;
            let hit = self
                .model
                .targets
                .iter()
                .enumerate()
                .map(|(i, t)| (i, to_screen(t.pos).distance(p)))
                .filter(|&(_, d)| d < 18.0)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = hit {
                self.model.selected_target = Some(i);
                let name = self.model.targets[i].name;
                self.push_log("мир", format!("цель: {name}"), None);
            }
        }

        // Рисование мира.
        let v = ui.visuals();
        let painter = ui.painter_at(rect);
        let st = &self.style;
        let stage = v.extreme_bg_color;
        painter.rect_filled(rect, CornerRadius::same(10), stage);
        let grid = 34.0 * cam.zoom;
        let line = Stroke::new(1.0, st.line.gamma_multiply(0.45));
        if grid > 6.0 {
            let o = center + cam.pan;
            let mut x = o.x - ((o.x - rect.left()) / grid).floor() * grid;
            while x < rect.right() {
                painter.vline(x, rect.y_range(), line);
                x += grid;
            }
            let mut y = o.y - ((o.y - rect.top()) / grid).floor() * grid;
            while y < rect.bottom() {
                painter.hline(rect.x_range(), y, line);
                y += grid;
            }
        }
        let me = to_screen(Pos2::ZERO);
        for r in [80.0, 160.0, 240.0, 320.0] {
            // Кольца дальности бледнее колец панелей: мир — фон.
            painter.circle_stroke(
                me,
                r * cam.zoom,
                Stroke::new(1.0, st.line.gamma_multiply(0.55)),
            );
        }
        if self.live {
            // Живой мир: луч обзора крутится, кадр — каждый проход (как
            // игра). Панели HUD при этом не должны терять ввод.
            let a = (ui.input(|i| i.time) * 1.2) as f32;
            let tip = me + 320.0 * cam.zoom * vec2(a.cos(), a.sin());
            painter.line_segment([me, tip], Stroke::new(2.0, st.accent.gamma_multiply(0.6)));
            ui.ctx().request_repaint();
        }
        painter.add(Shape::convex_polygon(
            vec![
                me + vec2(0.0, -9.0),
                me + vec2(7.0, 7.0),
                me + vec2(-7.0, 7.0),
            ],
            st.accent,
            Stroke::NONE,
        ));
        for (i, t) in self.model.targets.iter().enumerate() {
            let p = to_screen(t.pos);
            if !rect.expand(20.0).contains(p) {
                continue;
            }
            let col = if t.hostile { st.critical } else { st.fg_dim };
            painter.circle_filled(p, 5.5, col);
            if self.model.selected_target == Some(i) {
                painter.circle_stroke(p, 11.0, Stroke::new(1.5, st.accent));
                painter.text(
                    p + vec2(14.0, -8.0),
                    Align2::LEFT_BOTTOM,
                    t.name,
                    FontId::proportional(12.0),
                    st.fg,
                );
                let bar = Rect::from_min_size(p + vec2(14.0, -5.0), vec2(48.0, 4.0));
                painter.rect_filled(bar, 2.0, st.line);
                let mut fill = bar;
                fill.set_width(48.0 * t.hp.clamp(0.0, 1.0));
                painter.rect_filled(fill, 2.0, st.critical);
            }
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, st.line),
            StrokeKind::Inside,
        );
        let w = &self.world;
        painter.text(
            rect.left_bottom() + vec2(12.0, -10.0),
            Align2::LEFT_BOTTOM,
            format!(
                "Мир получил: клики {} · тяги {} · колесо {} · WASD {} · масштаб ×{:.2}",
                w.clicks, w.drags, w.wheels, w.keys, cam.zoom
            ),
            FontId::proportional(12.0),
            st.fg_dim,
        );
        let move_hint = if self.hud_movable {
            "Тяните за хаб (у колеса — за центр), чтобы перенести; у краёв — магнит \
             (призраки якорей). Короткое нажатие хаба — свернуть/развернуть."
        } else {
            "Перенос выключен («перенос» на пульте); короткое нажатие хаба — \
             свернуть/развернуть."
        };
        let kind_hint = match self.hud_kind {
            HudKind::Wheel => {
                "Колесо-HUD — постоянное: сворачивается центром, как орбита, и переносится.\n\
                 Popup-колесо (вкладка «Колесо», Ctrl+Space) — жест: не сворачивается, \
                 закрывается выбором или Esc."
            }
            HudKind::Fan => "Веер-HUD: хаб — точка панели, угол веера — по месту хаба.",
            HudKind::Battle => "Автобой (Orbit или HexOrbit — «автобой из сот») и «Быстрые».",
        };
        painter.text(
            rect.left_top() + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            format!(
                "Пустое место панелей пропускает клик, тягу и колесо к радару.\n{move_hint}\n\
                 {kind_hint}"
            ),
            FontId::proportional(12.0),
            st.fg_dim,
        );
        self.radar_rect = rect;
    }

    /// U8: панели над радаром — автобой и быстрые действия (у каждой свой
    /// `Id` и `RadialState`), или веер, или колесо (переключатель пульта).
    fn huds(&mut self, ctx: &Context) {
        if self.perf.as_ref().is_some_and(|p| p.no_panel) {
            return;
        }
        let r = self.radar_rect;
        let battle_d = self
            .hud_d
            .unwrap_or_else(|| 360.0_f32.min(r.height() - 40.0).max(160.0));
        match self.hud_kind {
            HudKind::Wheel => self.wheel_hud(ctx, r),
            // Веер занимает радар один: закрепление в любом углу не
            // перекрывается быстрыми действиями.
            HudKind::Fan => self.fan_hud(ctx, r),
            HudKind::Battle => {
                self.battle_hud(ctx, r, battle_d);
                self.quick_hud(ctx, r);
            }
        }
    }

    /// HUD-колесо над радаром: в центре радара, всегда открыто (режим
    /// «щелчком»), дети, ёмкость, перенос, закрепление — с пульта.
    fn wheel_hud(&mut self, ctx: &Context, r: Rect) {
        let radial = self.model.wheel(self.wheel_kids, self.showcase);
        let view = extras!(Wheel::new("wheel-hud"), self)
            .style(self.style())
            .size(Size::Fixed(self.size_pt))
            .plate(self.wheel_plate)
            .hub_radius(self.wheel_hub)
            .tile_depth(self.wheel_tile)
            .labels(self.labels)
            .capacity(self.wheel_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .shortcuts(self.shortcuts)
            .backdrop(self.backdrop)
            .wheel_step(true)
            .movable(self.hud_movable)
            .pinning(self.hud_pin.pinning())
            .host(Host::Rect(r))
            .anchor(r.center());
        let view = hud_extras!(view, self);
        let id = self.battle_id.with("wheel");
        let out = timed(&mut self.perf, || {
            view.show_hud(ctx, id, &radial, &mut self.wheel_hud_state)
        });
        if let Some(p) = &mut self.perf {
            let k = out.used_rect.width() / 364.0;
            p.hub = Some((out.used_rect.center(), 95.0 * k));
        }
        self.tab_instance = Some(out.instance);
        self.log_events("колесо-HUD", &radial, &out.events);
        self.trace_hud(0, "колесо-HUD", &radial, &out);
        self.apply_fan(&out.events);
    }

    /// HUD веера над радаром: хаб — положение, угол по хабу, перенос и
    /// закрепление — с пульта.
    fn fan_hud(&mut self, ctx: &Context, r: Rect) {
        let radial = self.model.fan(self.fan_kids, self.showcase);
        let hub = egui_radial::Hub::new()
            .glyph(crate::model::glyph(egui_icons::icons::ICON_APPS))
            .badge(egui_radial::Badge::count(self.model.downloads.max(1)));
        let view = extras!(Fan::new("fan-hud"), self)
            .style(self.style())
            .size(Size::Fixed(480.0))
            .corner(self.fan_corner)
            .children(self.fan_children)
            .labels(self.labels)
            .capacity(self.fan_capacity)
            .filter(&self.query)
            .animate(self.animate)
            .animation_speed(self.speed())
            .shortcuts(self.shortcuts)
            .backdrop(self.backdrop)
            .wheel_step(true)
            .movable(self.hud_movable)
            .host(Host::Rect(r))
            .pinning(self.hud_pin.pinning())
            .hub(hub)
            .anchor(r.min + self.fan_hud_at);
        let view = hud_extras!(view, self);
        let id = self.battle_id.with("fan");
        let out = timed(&mut self.perf, || {
            view.show_hud(ctx, id, &radial, &mut self.fan_hud_state)
        });
        if let Some(p) = &mut self.perf {
            // Хаб замера — там, где начат цикл (тяга возвращает его туда же);
            // веер раскрыт к правому нижнему углу, радиус внутренней дуги 142.
            p.hub = Some((r.min + self.fan_hud_at, 142.0));
            p.fan_deg = 45.0;
        }
        self.tab_instance = Some(out.instance);
        self.log_events("веер-HUD", &radial, &out.events);
        self.trace_hud(0, "веер-HUD", &radial, &out);
        // Приёмка Task 9: квадрат веера и размещение — по ним скрипт находит
        // хаб (угол квадрата с отступом 38·k) на каждом кадре тяги (события
        // уже записал `trace_hud`).
        if let Some(t) = &mut self.trace {
            use std::fmt::Write as _;
            let r = out.used_rect;
            let _ = write!(
                t.hex,
                "веерHUD rect={:.0},{:.0},{:.0},{:.0} class={:?} placement={} ",
                r.min.x,
                r.min.y,
                r.max.x,
                r.max.y,
                out.class,
                format!("{:?}", self.fan_hud_state.placement).replace(' ', "")
            );
        }
        self.apply_fan(&out.events);
    }

    /// HUD автобоя (орбита или орбита из сот).
    fn battle_hud(&mut self, ctx: &Context, r: Rect, battle_d: f32) {
        let radial = self.model.battle();
        let anchor = pos2(r.left() + battle_d * 0.5 + 24.0, r.center().y);
        let out = if self.hud_hex {
            // Автобой видом «орбита из сот» (`RADIAL_DEMO_HUD_HEX=1`): те же
            // узлы, удержание, колесо шага, перенос и закрепление.
            let view = extras!(HexOrbit::new("battle-hex"), self)
                .style(self.style())
                .size(Size::Fixed(battle_d))
                .selection(Selection::None)
                .labels(self.labels)
                .animate(self.animate)
                .animation_speed(self.speed())
                .backdrop(self.backdrop)
                .movable(self.hud_movable)
                .host(Host::Rect(r))
                .pinning(self.hud_pin.pinning())
                .wheel_step(true)
                .hub(self.model.battle_hub())
                .anchor(anchor);
            let view = hud_extras!(view, self);
            let id = self.battle_id.with("hex");
            timed(&mut self.perf, || {
                view.show_hud(ctx, id, &radial, &mut self.battle_state)
            })
        } else {
            let orbit = extras!(Orbit::new("battle"), self)
                .style(self.style())
                .size(Size::Fixed(battle_d))
                .selection(Selection::None)
                .labels(self.labels)
                .animate(self.animate)
                .animation_speed(self.speed())
                .backdrop(self.backdrop)
                .movable(self.hud_movable)
                .host(Host::Rect(r))
                .pinning(self.hud_pin.pinning())
                .wheel_step(true)
                .hub(self.model.battle_hub())
                .anchor(anchor);
            let orbit = hud_extras!(orbit, self);
            let id = self.battle_id;
            timed(&mut self.perf, || {
                orbit.show_hud(ctx, id, &radial, &mut self.battle_state)
            })
        };
        self.tab_instance = Some(out.instance);
        self.log_events("автобой", &radial, &out.events);
        self.trace_hud(0, "автобой", &radial, &out);
        self.apply_battle(&out.events);
    }

    /// HUD быстрых действий у правого нижнего угла радара.
    fn quick_hud(&mut self, ctx: &Context, r: Rect) {
        let quick_d = 300.0_f32.min(r.height() * 0.5).max(160.0);
        let radial = self.model.quick();
        let orbit = extras!(Orbit::new("quick"), self)
            .style(self.style())
            .size(Size::Fixed(quick_d))
            .selection(Selection::Momentary)
            .labels(self.labels)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .hub(egui_radial::Hub::new().glyph(crate::model::glyph(egui_icons::icons::ICON_BOLT)))
            .anchor(r.right_bottom() - vec2(quick_d * 0.5 + 24.0, quick_d * 0.5 + 34.0));
        let id = self.quick_id;
        let out = timed(&mut self.perf, || {
            orbit.show_hud(ctx, id, &radial, &mut self.quick_state)
        });
        if std::mem::take(&mut self.raise_quick) {
            out.bring_to_front(ctx);
        }
        self.log_events("быстрые", &radial, &out.events);
        self.trace_hud(1, "быстрые", &radial, &out);
        self.apply_quick(&out.events);
    }

    /// Записать `pointer_over` и события HUD `i` (0 — главный HUD, 1 —
    /// быстрые действия) с меткой источника `src` в журнал приёмки.
    fn trace_hud(
        &mut self,
        i: usize,
        src: &'static str,
        radial: &Radial<'_, Act>,
        out: &RadialOutput<Act>,
    ) {
        if let Some(t) = &mut self.trace {
            t.over[i] = out.pointer_over;
            t.layers[i] = out.layer;
            t.events.extend(
                out.events
                    .iter()
                    .map(|e| format!("{src}:{}", describe(radial, e))),
            );
        }
    }

    /// Записать состояние и события вида сот в журнал приёмки (Task 12):
    /// `pan` — сдвиг поля (pt при 480), фокус панели, прямоугольник, класс.
    fn trace_hex(
        &mut self,
        src: &'static str,
        radial: &Radial<'_, Act>,
        out: &RadialOutput<Act>,
        pan: Vec2,
    ) {
        if let Some(t) = &mut self.trace {
            use std::fmt::Write as _;
            let r = out.used_rect;
            let _ = write!(
                t.hex,
                "{src} pan={:.1},{:.1} over={} focused={} rect={:.0},{:.0},{:.0},{:.0} class={:?} ",
                pan.x,
                pan.y,
                u8::from(out.pointer_over),
                u8::from(out.focused),
                r.min.x,
                r.min.y,
                r.max.x,
                r.max.y,
                out.class,
            );
            t.events.extend(
                out.events
                    .iter()
                    .map(|e| format!("{src}:{}", describe(radial, e))),
            );
        }
    }

    /// U3: палитра у указателя. Вызывается каждый кадр: закрытая и
    /// доигравшая анимацию ничего не делает.
    fn popup(&mut self, ctx: &Context) {
        let radial = self.model.palette();
        let anchor = if self.popup_anchor.x.is_finite() {
            self.popup_anchor
        } else {
            ctx.content_rect().center()
        };
        // Подписи — с пульта; палитра-орбита — всегда с подложкой (читается
        // поверх любой вкладки), веер и колесо — по флажку «подложка».
        let out = match self.popup_kind {
            // Хаб — в точке открытия, веер — в сторону большего места.
            PopupKind::Fan => Fan::new("palette-fan")
                .texts(texts(self.english))
                .style(self.style())
                .size(Size::Fixed(480.0))
                .close_on_click_outside(self.close_outside)
                .close_on_action(self.close_action)
                .selection(Selection::Momentary)
                .labels(self.labels)
                .backdrop(self.backdrop)
                .animate(self.animate)
                .animation_speed(self.speed())
                .show_popup(
                    ctx,
                    anchor,
                    self.popup_open,
                    &radial,
                    &mut self.palette_state,
                ),
            PopupKind::Wheel => Wheel::new("palette-wheel")
                .texts(texts(self.english))
                .style(self.style())
                .size(Size::Fixed(364.0))
                .plate(self.wheel_plate)
                .hub_radius(self.wheel_hub)
                .tile_depth(self.wheel_tile)
                .close_on_click_outside(self.close_outside)
                .close_on_action(self.close_action)
                .selection(Selection::Momentary)
                .labels(self.labels)
                .backdrop(self.backdrop)
                .animate(self.animate)
                .animation_speed(self.speed())
                .show_popup(
                    ctx,
                    anchor,
                    self.popup_open,
                    &radial,
                    &mut self.palette_state,
                ),
            PopupKind::Orbit => Orbit::new("palette")
                .texts(texts(self.english))
                .style(self.style())
                .size(Size::Fixed(380.0))
                .close_on_click_outside(self.close_outside)
                .close_on_action(self.close_action)
                .selection(Selection::Momentary)
                .labels(self.labels)
                .backdrop(true)
                .animate(self.animate)
                .animation_speed(self.speed())
                .show_popup(
                    ctx,
                    anchor,
                    self.popup_open,
                    &radial,
                    &mut self.palette_state,
                ),
        };
        if self.popup_open || !out.events.is_empty() {
            self.trace_hex("палитра", &radial, &out, Vec2::ZERO);
        }
        self.log_events("палитра", &radial, &out.events);
        for e in &out.events {
            match e {
                RadialEvent::Closed => self.popup_open = false,
                RadialEvent::Action(a) => self.last_action = Some(*a),
                _ => {}
            }
        }
    }

    /// U7: «Действия» в узкой док-панели; размер панели — ползунок.
    fn dock_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Ширина док-панели");
            ui.add(
                egui::Slider::new(&mut self.dock_pt, 80.0..=520.0)
                    .step_by(4.0)
                    .text("pt"),
            );
            ui.label(format!("класс: {:?}", self.dock_class));
            ui.separator();
            ui.radio_value(&mut self.dock_view, DockView::Orbit, "Orbit");
            ui.radio_value(&mut self.dock_view, DockView::HexOrbit, "HexOrbit");
            ui.radio_value(&mut self.dock_view, DockView::HexField, "HexField");
            ui.radio_value(&mut self.dock_view, DockView::Fan, "Fan");
            ui.radio_value(&mut self.dock_view, DockView::Wheel, "Wheel");
        });
        ui.label(
            RichText::new(
                "Full ≥ 360 · Compact 220..360 · Tiny 160..220 · Hub < 160 (нажатие хаба \
                 открывает палитру).",
            )
            .weak(),
        );
        ui.add_space(8.0);
        let w = self.dock_pt;
        let h = (w * 1.25 + 28.0).min(ui.available_height());
        let style = self.style();
        let frame = Frame::new()
            .fill(ui.visuals().panel_fill)
            .stroke(Stroke::new(1.0, style.line))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(6));
        let radial = self.model.quick_bag();
        let labels = self.labels;
        let animate = self.animate;
        let speed = self.speed();
        let focus = std::mem::take(&mut self.dock_focus) | std::mem::take(&mut self.want_focus);
        let view = self.dock_view;
        let (wheel_hub, wheel_tile) = (self.wheel_hub, self.wheel_tile);
        let hub = egui_radial::Hub::new().glyph(crate::model::glyph(egui_icons::icons::ICON_BOLT));
        let state = &mut self.dock_state;
        let out = frame
            .show(ui, |ui| {
                ui.set_width(w - 12.0);
                ui.set_height(h - 12.0);
                ui.label(RichText::new("Действия").strong());
                // Тот же набор билдеров у всех пяти видов (R1).
                match view {
                    DockView::Orbit => Orbit::new("dock")
                        .texts(texts(self.english))
                        .style(style)
                        .selection(Selection::Momentary)
                        .labels(labels)
                        .animate(animate)
                        .animation_speed(speed)
                        .request_focus(focus)
                        .hub(hub)
                        .show(ui, &radial, state),
                    DockView::HexOrbit => HexOrbit::new("dock-hex")
                        .texts(texts(self.english))
                        .style(style)
                        .selection(Selection::Momentary)
                        .labels(labels)
                        .animate(animate)
                        .animation_speed(speed)
                        .request_focus(focus)
                        .hub(hub)
                        .show(ui, &radial, state),
                    DockView::HexField => HexField::new("dock-field")
                        .texts(texts(self.english))
                        .style(style)
                        .selection(Selection::Momentary)
                        .labels(labels)
                        .animate(animate)
                        .animation_speed(speed)
                        .request_focus(focus)
                        .hub(hub)
                        .show(ui, &radial, state),
                    DockView::Fan => Fan::new("dock-fan")
                        .texts(texts(self.english))
                        .style(style)
                        .selection(Selection::Momentary)
                        .labels(labels)
                        .animate(animate)
                        .animation_speed(speed)
                        .request_focus(focus)
                        .hub(hub)
                        .show(ui, &radial, state),
                    DockView::Wheel => Wheel::new("dock-wheel")
                        .texts(texts(self.english))
                        .style(style)
                        .hub_radius(wheel_hub)
                        .tile_depth(wheel_tile)
                        .selection(Selection::Momentary)
                        .labels(labels)
                        .animate(animate)
                        .animation_speed(speed)
                        .request_focus(focus)
                        .hub(hub)
                        .show(ui, &radial, state),
                }
            })
            .inner;
        self.dock_class = out.class;
        self.tab_instance = Some(out.instance);
        let pan = self.dock_state.pan;
        self.trace_hex("док", &radial, &out, pan);
        self.log_events("док", &radial, &out.events);
        for e in &out.events {
            if *e == RadialEvent::HubClicked {
                self.popup_open = true;
                self.popup_anchor = out.used_rect.center();
            }
        }
        self.apply_quick(&out.events);
        self.apply_bag(&out.events);
    }

    /// События «Сумки» (переключатель и шаг детей).
    fn apply_bag(&mut self, events: &[RadialEvent<Act>]) {
        for e in events {
            match *e {
                RadialEvent::Toggled { id, on } if id == RadialId::new("bag.auto") => {
                    self.model.sound = on;
                }
                RadialEvent::Stepped { id, value } if id == RadialId::new("bag.thr") => {
                    self.model.hp_threshold = value;
                }
                _ => {}
            }
        }
    }
}

impl App {
    /// Панель во вкладке-родителе (спека §6.1): у каждой из двух внутренних
    /// вкладок своя HUD-панель в рамке `Host::Rect(тело вкладки)` со своим
    /// `RadialState` (положение, закрепление); скрытая вкладка просто не
    /// вызывает `show_hud`. Размер рамки — ползунки.
    fn host_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Рамка");
            ui.add(egui::Slider::new(&mut self.host_w, 0.3..=1.0).text("ширина"));
            ui.add(egui::Slider::new(&mut self.host_h, 0.3..=1.0).text("высота"));
        });
        ui.horizontal(|ui| {
            ui.label("Закрепление");
            for m in [PinMode::Nine, PinMode::Corners, PinMode::Grid, PinMode::Off] {
                ui.selectable_value(&mut self.pin_mode, m, m.title());
            }
        });
        let state_text = |s: &RadialState| match s.placement {
            Some(Placement::Pinned { anchor, .. }) => format!("Pinned({anchor:?})"),
            Some(Placement::Floating { frac, .. }) => {
                format!("Floating({:.2}, {:.2})", frac.x, frac.y)
            }
            _ => "начальное (по центру)".to_owned(),
        };
        ui.label(
            RichText::new(format!(
                "Вкладка 1: {} · Вкладка 2: {}",
                state_text(&self.tab_states[0]),
                state_text(&self.tab_states[1])
            ))
            .monospace(),
        );
        ui.label(
            RichText::new(
                "Тяните хаб: призраки якорей видны только во время тяги, у якоря панель \
                 прилипает, отпустите — Pinned. Закреплённая следует за рамкой; тяга дальше \
                 40 pt — Unpinned. Ctrl+D — DockRequested (слот выбирает приложение).",
            )
            .weak(),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (i, name) in ["Вкладка 1", "Вкладка 2"].into_iter().enumerate() {
                ui.selectable_value(&mut self.inner_tab, i, name);
            }
        });
        let avail = ui.available_rect_before_wrap();
        let body = Rect::from_min_size(
            avail.min,
            vec2(avail.width() * self.host_w, avail.height() * self.host_h),
        );
        ui.allocate_rect(avail, Sense::hover());
        let style = self.style();
        let painter = ui.painter();
        painter.rect_filled(body, CornerRadius::same(6), ui.visuals().extreme_bg_color);
        painter.rect_stroke(
            body,
            CornerRadius::same(6),
            Stroke::new(1.0, style.line),
            StrokeKind::Inside,
        );
        painter.text(
            body.left_top() + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            format!(
                "Тело вкладки {} — рамка Host::Rect {:.0} × {:.0}",
                self.inner_tab + 1,
                body.width(),
                body.height()
            ),
            FontId::proportional(12.0),
            style.fg_dim,
        );

        let i = self.inner_tab;
        let radial = self.model.quick_bag();
        let glyph = if i == 0 {
            egui_icons::icons::ICON_BOLT
        } else {
            egui_icons::icons::ICON_APPS
        };
        let d = self
            .tab_d
            .unwrap_or_else(|| 240.0_f32.min(body.height() - 8.0).max(160.0));
        let ctx = ui.ctx().clone();
        let out = Orbit::new("tab-hud")
            .texts(texts(self.english))
            .style(style)
            .size(Size::Fixed(d))
            .selection(Selection::Momentary)
            .labels(self.labels)
            .animate(self.animate)
            .animation_speed(self.speed())
            .backdrop(self.backdrop)
            .hub(egui_radial::Hub::new().glyph(crate::model::glyph(glyph)))
            .movable(true)
            .host(Host::Rect(body))
            .pinning(self.pin_mode.pinning())
            .dock_request_key(Some(KeyboardShortcut::new(Modifiers::CTRL, Key::D)))
            .show_hud(&ctx, self.tab_ids[i], &radial, &mut self.tab_states[i]);
        let src = if i == 0 {
            "вкладка 1"
        } else {
            "вкладка 2"
        };
        self.log_events(src, &radial, &out.events);
        self.apply_quick(&out.events);
        self.apply_bag(&out.events);
    }
}

/// Подсказка встроенных вкладок: перенос и закрепление — у HUD.
fn inline_hint(ui: &mut Ui) {
    ui.label(
        RichText::new(
            "Панель вкладки встроена в раскладку (show / show_in) и не переносится; \
             короткое нажатие хаба сворачивает её. Перенос тягой хаба и закрепление у краёв \
             — у HUD: «HUD над радаром» (бой — Orbit, «автобой из сот» — HexOrbit, веер, \
             колесо) и «Панель во вкладке-родителе».",
        )
        .weak()
        .small(),
    );
}

/// «Что где смотреть»: краткий путеводитель по вкладкам и пульту.
fn help(ui: &mut Ui) {
    egui::CollapsingHeader::new("Что где смотреть")
        .default_open(false)
        .show(ui, |ui| {
            let items: [(&str, &str); 15] = [
                (
                    "Размеры",
                    "«Размеры и состояние»: хаб, узлы, кольцо орбиты, сота, чипы, значок, \
                     анимация; центр и плитки колеса (Wheel::hub_radius, tile_depth); \
                     «панель свёрнута» — RadialState::collapsed текущей вкладки. Серые \
                     строки вкладка не читает.",
                ),
                (
                    "Орбита",
                    "13 узлов на 8 мест — страницы и «Ещё»; «Память» — чипы; «Настройки» — \
                     переключатели «Тёмная» (меняет тему) и «Звук», шаг «Масштаб»; F2/F3 — \
                     сочетания; фильтр — Ctrl+K; «Отладка» выключена.",
                ),
                (
                    "Орбита из сот",
                    "Узлы-переключатель и шаг, «Витрина» — 9 детей всех видов (удержание \
                     «Сброс»); «Соты» на пульте: ёмкость, слоты «+».",
                ),
                (
                    "Сотовое поле",
                    "До 37 сот, лупа, параллакс, тяга (двойной клик — домой), слоты. Поле \
                     не переносится и не сворачивается (нет хаба, R9): место задаёт \
                     приложение, содержимое двигает тяга поля.",
                ),
                (
                    "Веер",
                    "Угол, дети (плашки/ряд/Auto), ёмкость — «Веер и колесо». «Детей у \
                     веера» > 6 — страница «ещё…»; «витрина» — шаг (колесо мыши), \
                     переключатель, индикатор, удержание и «Витрина».",
                ),
                (
                    "Колесо",
                    "«Открыть колесо» — режим «щелчком»; нажатие выбранной кнопкой по миру \
                     — жест «нажал — смахнул — отпустил». Отпускание на секторе с детьми \
                     (не на плитке) — без действия, колесо открыто: такой сектор выбирают \
                     щелчком или клавиатурой. Цифры 1–8, стрелки, Enter, Esc. «витрина» — \
                     13 узлов: страницы, переключатель (отметка слева от подписи), \
                     индикатор (значение под подписью); детей > 7 — 6 плиток + «ещё…». \
                     «Подложка колеса» — оффсет 6 pt со ступенью под плитками (поле \
                     поглощает нажатие). «Потеря фокуса» — что делает popup при Alt+Tab: \
                     оставить, закрыть в жесте, закрыть. Popup не сворачивается; \
                     «Закрепить на экране» показывает то же колесо HUD-ом (сворачивается \
                     центром, переносится тягой центра).",
                ),
                (
                    "HUD над радаром",
                    "Переключатель «бой / веер / колесо», «автобой из сот» — HexOrbit. Пустое \
                     место пропускает ввод миру (счётчики внизу). Короткое нажатие хаба \
                     (у колеса — центра) сворачивает, тяга — переносит («перенос»), у краёв \
                     — магнит или сетка. «Поднять «Быстрые»» — bring_to_front.",
                ),
                (
                    "Палитра",
                    "Ctrl+Space на любой вкладке; вид — «орбита / веер / колесо» на пульте.",
                ),
                (
                    "Док",
                    "Ширина 80–520 pt: классы Full / Compact / Tiny / Hub у всех пяти видов; \
                     «Сумка» — 14 детей (в Tiny — список).",
                ),
                (
                    "Вкладка-родитель",
                    "HUD в рамке Host::Rect, перенос, закрепление, две вкладки, Ctrl+D.",
                ),
                (
                    "Вкладки",
                    "До 200 вкладок-документов, в каждой колесо (правый клик) и HUD. Места \
                     панелей — постоянные Id ролей, ключ вкладки — session(id): при смене \
                     вкладки колесо и тяга прошлой не переходят, данные (выбор, положение \
                     HUD) — свои у каждой. «Карусель» создаёт, закрывает и переключает \
                     вкладки каждый кадр — строка сводки: слоёв egui и экземпляров не \
                     прибавляется; «Антишаблон» (свой Id у вкладки) — слои растут.",
                ),
                (
                    "Дополнительно",
                    "Focus, enabled, align, order, offset, placement, memory_ttl, forget, \
                     Node::visible («скрыть «Отладку»»).",
                ),
                (
                    "Подложка",
                    "Флажок «подложка» — все виды и HUD; палитра-орбита — всегда с подложкой.",
                ),
                (
                    "Масштаб",
                    "Запуск с `RADIAL_DEMO_PPP=1.25` (или 1.5) — дробный масштаб экрана (0,5–4): контур 1 px должен ложиться на пиксели, швы подложки веера не должны светиться.",
                ),
                (
                    "Экранный диктор",
                    "AccessKit включён: Экранный диктор Windows читает узлы и значения.",
                ),
            ];
            for (title, text) in items {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new(title).strong().small());
                    ui.label(RichText::new(text).small());
                });
            }
        });
}

fn popup_help(ui: &mut Ui) {
    ui.add_space(12.0);
    ui.heading("Палитра у указателя");
    ui.label(
        "Ctrl+Space — открыть/закрыть палитру у указателя (на любой вкладке; вид — орбита, \
         веер или колесо — «Палитра Ctrl+Space» на пульте). Закрывается \
         выбором действия, Esc (первый закрывает чипы, второй — палитру), кликом вне или \
         хабом «×». Фокус возвращается тому, у кого был до открытия.",
    );
    ui.add_space(8.0);
    ui.label(RichText::new("Стрелки — по кругу, Enter — выбрать, Home/End — края.").weak());
}

/// Строка журнала для события (id узлов — подписями).
fn describe(radial: &Radial<'_, Act>, e: &RadialEvent<Act>) -> String {
    let name = |id: &RadialId| {
        radial.find(*id).map_or_else(
            || format!("#{:x}", id.value()),
            |v| v.data.label().to_owned(),
        )
    };
    match e {
        RadialEvent::Action(a) => format!("Action({})", a.name()),
        RadialEvent::Toggled { id, on } => format!("Toggled({}, {on})", name(id)),
        RadialEvent::Stepped { id, value } => format!("Stepped({}, {value})", name(id)),
        RadialEvent::Selected(id) => format!("Selected({})", name(id)),
        RadialEvent::Opened(id) => format!("Opened({})", name(id)),
        RadialEvent::PageChanged(p) => format!("PageChanged({p})"),
        RadialEvent::Collapsed(c) => format!("Collapsed({c})"),
        RadialEvent::Moved(p) => format!("Moved({:.0}, {:.0})", p.x, p.y),
        RadialEvent::Pinned(a) => format!("Pinned({a:?})"),
        RadialEvent::Unpinned => "Unpinned".to_owned(),
        RadialEvent::DockRequested => "DockRequested".to_owned(),
        RadialEvent::HubClicked => "HubClicked".to_owned(),
        RadialEvent::Closed => "Closed".to_owned(),
        RadialEvent::HoldProgress { id, t } => format!("HoldProgress({}, {t:.2})", name(id)),
        RadialEvent::HoldCancelled { id } => format!("HoldCancelled({})", name(id)),
        other => format!("{other:?}"),
    }
}
