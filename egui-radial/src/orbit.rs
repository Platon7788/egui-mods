//! Вид «Орбита» (спека §9.1): публичный билдер [`Orbit`] над движком и
//! раскладкой `OrbitArrangement`.
//!
//! Узлы стоят на кольце вокруг хаба равными углами от верха по часовой
//! стрелке; дети раскрытого узла вылетают чипами по дуге того же угла.
//! Размещения — `show` / `show_in` (`crate::place::inline`), `show_hud`
//! (`crate::place::hud`), `show_popup` (`crate::place::popup`); рисование —
//! `crate::paint`.

use std::time::Duration;

use egui::{Align2, AsIdSalt, Context, Id, IdSalt, KeyboardShortcut, Order, Pos2, Vec2};

use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;

/// Круговая панель «Орбита» (спека §9.1): узлы на кольце вокруг хаба.
///
/// ```no_run
/// # fn f(ui: &mut egui::Ui, state: &mut egui_radial::RadialState) {
/// use egui_radial::{Node, Orbit, Radial};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Карта", 2));
/// let out = Orbit::new("nav").capacity(8).show(ui, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Клавиатура (спека §7.7): при `Focus::Tab` хаб — единственная остановка
/// Tab; внутри ←/↑ и →/↓ ходят по кольцу (и по чипам), Home/End — края,
/// Enter/Space — выбор (на узле с детьми — раскрыть и перейти к первому
/// чипу), Esc — закрыть чипы и вернуться к родителю, второй Esc отдаёт фокус
/// (у popup — закрывает его). На шаге в фокусе ←/→ меняют значение.
///
/// Элементы управления (спека §5.3, §7.6): переключатель шлёт
/// `RadialEvent::Toggled` (состояние ведёт приложение), шаг — `Stepped`
/// (клик по левой/правой половине, ←/→, колесо при [`Self::wheel_step`],
/// AccessKit Increment/Decrement), индикатор только показывает долю.
/// `hold_to_confirm` у узла — действие только после удержания (мышь или
/// Enter/Space); подробности и правила отмены — у
/// [`crate::model::Node::hold_to_confirm`].
#[derive(Clone, Debug)]
#[must_use]
pub struct Orbit<'a> {
    pub(crate) salt: IdSalt,
    pub(crate) style: Option<RadialStyle>,
    pub(crate) size: Size,
    pub(crate) selection: Selection,
    pub(crate) labels: Labels,
    pub(crate) capacity: usize,
    pub(crate) filter: &'a str,
    pub(crate) animate: bool,
    pub(crate) enabled: bool,
    pub(crate) align: Align2,
    /// `None` — умолчание размещения: `Tab` у встроенных, `Off` у HUD,
    /// `Manual` с захватом при открытии у popup.
    pub(crate) focus: Option<Focus>,
    pub(crate) hub: Hub<'a>,
    pub(crate) backdrop: bool,
    pub(crate) shortcuts: bool,
    pub(crate) request_focus: bool,
    pub(crate) movable: bool,
    /// `None` — умолчание: `Middle` у HUD с `Host::Rect`, иначе `Foreground`.
    pub(crate) order: Option<Order>,
    pub(crate) host: Host,
    pub(crate) pinning: Pinning<'a>,
    /// Начальное положение HUD, пока `RadialState::placement` пуст.
    pub(crate) placement: Option<Placement>,
    pub(crate) dock_request_key: Option<KeyboardShortcut>,
    pub(crate) anchor: Option<Pos2>,
    pub(crate) offset: Vec2,
    pub(crate) close_on_click_outside: bool,
    pub(crate) close_chips_on_click_outside: bool,
    pub(crate) close_on_action: bool,
    pub(crate) wheel_step: bool,
    /// Скорость анимаций экземпляра (`None` — `RadialStyle::anim_speed`).
    pub(crate) animation_speed: Option<f32>,
    /// Порог уборки памяти экземпляра (`crate::place::registry`).
    pub(crate) memory_ttl: Ttl,
}

impl<'a> Orbit<'a> {
    /// Панель с солью `id`. У встроенных размещений `Id` экземпляра —
    /// `ui.scope_id().with_salt(IdSalt::new(id))`; два экземпляра на одном `Id` в одном
    /// проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            salt: IdSalt::new(id),
            style: None,
            size: Size::default(),
            selection: Selection::default(),
            labels: Labels::default(),
            capacity: 8,
            filter: "",
            animate: true,
            enabled: true,
            align: Align2::CENTER_CENTER,
            focus: None,
            hub: Hub::default(),
            backdrop: false,
            shortcuts: false,
            request_focus: false,
            movable: false,
            order: None,
            host: Host::Screen,
            pinning: Pinning::Off,
            placement: None,
            dock_request_key: None,
            anchor: None,
            offset: Vec2::ZERO,
            close_on_click_outside: true,
            close_chips_on_click_outside: true,
            close_on_action: true,
            wheel_step: false,
            animation_speed: None,
            memory_ttl: Ttl::default(),
        }
    }

    /// Порог уборки памяти экземпляра (движок, ввод, анимации, кэш текстов —
    /// всё, кроме `RadialState`, которым владеет приложение). Экземпляр, не
    /// показанный **и** `passes` проходов egui своего окна, **и** `after` по
    /// часам `input.time`, забывается, когда показывается любая другая
    /// панель того же окна; по умолчанию 1024 прохода и 30 с. Оба условия
    /// нужны: простой событийного цикла — ноль проходов (скрытая надолго
    /// вкладка не теряет память без дела), а частые кадры других панелей не
    /// стирают скрытую на секунду. Проходов не меньше 2.
    ///
    /// Возвращение забытой панели — как первый показ: выбор, раскрытие,
    /// страница и положение (`RadialState`) на месте, без анимации «из
    /// ничего»; незавершённые нажатие и удержание забыты без событий. Уборка
    /// не просит кадров и таймеров не держит. Сразу и явно — [`Self::forget`].
    pub fn memory_ttl(mut self, passes: u64, after: Duration) -> Self {
        self.memory_ttl = Ttl::new(passes, after);
        self
    }

    /// Забыть память экземпляра `instance` сейчас (закрытая сессия, вкладка,
    /// удалённая панель): `RadialOutput::instance` прошлого показа, у HUD —
    /// его `hud_id`. `RadialState` приложения не трогается; следующий показ
    /// с тем же `Id` — как первый. Неизвестный `Id` — ничего.
    pub fn forget(ctx: &Context, instance: Id) {
        crate::place::registry::forget(ctx, instance);
    }

    /// Колесо мыши над узлом-шагом меняет значение (по умолчанию
    /// **выключено**; узел переопределяет `Node::wheel_step`). Одно событие
    /// колеса — один шаг (вверх — больше), тачпад — шаг на 40 pt прокрутки.
    /// Колесо забирается, только пока указатель над самим шагом; над другими
    /// узлами и без `wheel_step` колесо поглощается панелью и ничего не
    /// делает, над пустым местом — уходит миру.
    pub fn wheel_step(mut self, on: bool) -> Self {
        self.wheel_step = on;
        self
    }

    /// Сочетания клавиш узлов (`Node::shortcut`), по умолчанию **выключены**.
    /// Включённые действуют, пока экземпляр показан и включён, — независимо от
    /// сворачивания и страницы (узел на другой странице или в свёрнутой
    /// панели срабатывает без раскрытия: действие, переключатель). Сработавшее
    /// сочетание съедается: если оно есть у двух экземпляров, выигрывает тот,
    /// кого вызвали в кадре раньше. Пока фокус в текстовом поле, сочетания без
    /// модификаторов и на клавиши поля не перехватываются
    /// (`egui_mods_core::shortcut::consume_first`).
    pub fn shortcuts(mut self, on: bool) -> Self {
        self.shortcuts = on;
        self
    }

    /// Запросить фокус клавиатуры для хаба в этом кадре (одноразово:
    /// передавайте `true` в кадре события, например по горячей клавише
    /// приложения). Единственный путь к фокусу при `Focus::Manual`; при
    /// `Focus::Tab` — то же, что Tab до хаба; при `Focus::Off` игнорируется.
    /// Держит ли панель фокус — [`crate::RadialOutput::focused`].
    pub fn request_focus(mut self, on: bool) -> Self {
        self.request_focus = on;
        self
    }

    /// Подложка площади — диск цвета `RadialStyle::bg`, вписанный в квадрат
    /// панели (под кольцом, подписями и строкой состояния; по
    /// умолчанию **выключена**: пустое место панели прозрачно и пропускает
    /// ввод миру). Включённая подложка — нарисованный непрозрачный элемент и
    /// потому **поглощает** нажатия (без действия; область — описанный около
    /// диска квадрат, как у узлов). `fill_opacity` умножает её цвет. Полезна
    /// для HUD над пёстрым миром.
    pub fn backdrop(mut self, on: bool) -> Self {
        self.backdrop = on;
        self
    }

    /// Стиль (по умолчанию — `RadialStyle::from_visuals` текущего `Ui`).
    /// Нулевой `anim_secs` выключает анимацию, как и [`Self::animate`].
    pub fn style(mut self, style: RadialStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Размер квадрата (по умолчанию `Size::Fit { min: 160, max: 640 }`).
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Кто ведёт выбор (по умолчанию `Selection::Persistent`; комета едет к
    /// выбранному только в этом режиме).
    pub fn selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    /// Где показывать подписи (по умолчанию `Labels::Auto`). Класс размера
    /// может подавить подписи: `Compact` — только `Auto`, `Tiny` и `Hub` — нет.
    pub fn labels(mut self, labels: Labels) -> Self {
        self.labels = labels;
        self
    }

    /// Мест в кольце (по умолчанию 8; больше узлов — страницы).
    pub fn capacity(mut self, capacity: usize) -> Self {
        self.capacity = capacity;
        self
    }

    /// Строка фильтра (пустая — фильтра нет).
    pub fn filter(mut self, query: &'a str) -> Self {
        self.filter = query;
        self
    }

    /// Анимация раскрытия, чипов и кометы (по умолчанию включена). ОС-настройку
    /// «пониженная анимация» egui не сообщает — выключатель на приложении.
    pub fn animate(mut self, on: bool) -> Self {
        self.animate = on;
        self
    }

    /// Скорость всех анимаций этого экземпляра — множитель поверх
    /// `RadialStyle::anim_speed` (заменяет его): `2.0` — вдвое быстрее,
    /// `0.25` — вчетверо медленнее. Зажимается в `0.1..=5`; `NaN`, `±∞`,
    /// `0` и отрицательное → 1. Делит длительности раскрытия и сворачивания,
    /// ступеньки узлов, кометы, чипов, живых значений и открытия popup;
    /// `hold_to_confirm` и окно подтверждения AccessKit (3 с) не меняет.
    /// `animate(false)` и нулевой `anim_secs` по-прежнему мгновенны.
    pub fn animation_speed(mut self, speed: f32) -> Self {
        self.animation_speed = Some(speed);
        self
    }

    /// Панель включена (выключенная рисуется приглушённо и поглощает ввод).
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    /// Положение квадрата в избыточной области (по умолчанию по центру). У
    /// `show_hud` избыточная область — рамка [`Self::host`].
    pub fn align(mut self, align: Align2) -> Self {
        self.align = align;
        self
    }

    /// Фокусируемость с клавиатуры. Умолчание зависит от размещения:
    /// `show`/`show_in` — `Focus::Tab`, `show_hud` — `Focus::Off`, `show_popup`
    /// — `Focus::Manual` с захватом фокуса при открытии и возвратом при
    /// закрытии. `Tab` — хаб в порядке Tab (единственная остановка панели);
    /// `Manual` — фокус только по [`Self::request_focus`] (у popup — ещё и при
    /// открытии); `Off` — панель фокус не берёт и, если он у хаба оказался,
    /// отдаёт (`egui_wants_keyboard_input()` мира не ломается).
    pub fn focus(mut self, focus: Focus) -> Self {
        self.focus = Some(focus);
        self
    }

    /// Перенос HUD мышью (по умолчанию **выключен**; только `show_hud`, у
    /// остальных размещений игнорируется). Тяга, начатая на хабе, двигает
    /// панель сразу под указателем (положение — в `RadialState::placement`
    /// относительно рамки [`Self::host`], квадрат панели прижат к рамке
    /// целиком); при отпускании — `RadialEvent::Moved(центр в координатах
    /// рамки)`. Тяга, начатая на узле, панель не двигает; короткое нажатие
    /// хаба по-прежнему сворачивает/разворачивает. Закрепление у краёв —
    /// [`Self::pinning`].
    pub fn movable(mut self, on: bool) -> Self {
        self.movable = on;
        self
    }

    /// Порядок слоя HUD/popup. По умолчанию `Order::Foreground`, у HUD с
    /// рамкой `Host::Rect` (панель вкладки) — `Order::Middle`: ниже
    /// всплывающих окон приложения. Внутри
    /// одного `Order` HUD-ы лежат в порядке первого показа; поднять —
    /// [`crate::RadialOutput::bring_to_front`]. Popup каждый кадр встаёт
    /// наверх своего `Order`, поэтому при равном `Order` он выше HUD.
    pub fn order(mut self, order: Order) -> Self {
        self.order = Some(order);
        self
    }

    /// Центр HUD в экранной точке `pos` вместо выравнивания [`Self::align`]
    /// в рамке (квадрат прижимается к рамке). У popup — точка открытия
    /// задаётся аргументом `show_popup`. `RadialState::placement` (перенос,
    /// закрепление) и [`Self::placement`] главнее якоря.
    pub fn anchor(mut self, pos: Pos2) -> Self {
        self.anchor = Some(pos);
        self
    }

    /// Рамка HUD (спека §6.1; по умолчанию `Host::Screen` —
    /// `ctx.content_rect()`). `Host::Rect(rect)` — тело вкладки или
    /// док-панели, которое приложение даёт **каждый кадр до** `show_hud`:
    /// положение считается относительно рамки, перенос и прижим ограничены
    /// ею, панель обрезается по ней (не вылезает на соседние вкладки), слой по
    /// умолчанию `Order::Middle`. Рамка пересекается с окном; мусор (NaN,
    /// `±∞`, отрицательный размер) не паникует: не конечная рамка — окно,
    /// пустое пересечение — рамка нулевого размера (панель не видна и не
    /// принимает ввод, состояние не меняется). Скрыта вкладка — просто не
    /// вызывайте `show_hud`: `RadialState` и память экземпляра остаются (у
    /// каждой вкладки свой `hud_id`).
    pub fn host(mut self, host: Host) -> Self {
        self.host = host;
        self
    }

    /// Начальное положение HUD относительно рамки, пока
    /// `RadialState::placement` пуст (перенос и закрепление пишут туда). Без
    /// него — [`Self::anchor`], иначе [`Self::align`] в рамке; к обоим
    /// прибавляется [`Self::offset`].
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Закрепление при переносе HUD (по умолчанию `Pinning::Off`; работает
    /// только вместе с [`Self::movable`]). `Pinning::snap()` — магнит к
    /// девяти якорям рамки: во время тяги хаба рисуются призраки панели у
    /// разрешённых якорей (контур 1 px внутри формы, ближайший в пределах
    /// порога — цветом), панель прилипает к ближайшему якорю в пределах
    /// `threshold`, отпускание у якоря — `RadialEvent::Pinned(якорь)` и
    /// `Placement::Pinned`. Закреплённая панель следует за рамкой при любом
    /// размере и остаётся переносимой: тяга дальше `unpin_distance` от якоря
    /// — `RadialEvent::Unpinned` и `Placement::Floating`. `Pinning::Grid` —
    /// угол квадрата прилипает к сетке, положение остаётся свободным.
    /// Призраки рисуются и магнит действует только во время тяги; кадров
    /// закрепление само не просит.
    pub fn pinning(mut self, pinning: Pinning<'a>) -> Self {
        self.pinning = pinning;
        self
    }

    /// Сочетание «встроить панель в раскладку» (по умолчанию нет): нажатие,
    /// пока HUD показан и включён, шлёт `RadialEvent::DockRequested` — слот
    /// и переход на `show` выбирает приложение. Срабатывает без фокуса
    /// панели и съедается; пока фокус в текстовом поле, сочетание без
    /// модификаторов не перехватывается (`egui_mods_core::shortcut`). Только
    /// `show_hud`.
    pub fn dock_request_key(mut self, key: Option<KeyboardShortcut>) -> Self {
        self.dock_request_key = key;
        self
    }

    /// Сдвиг HUD после выравнивания или якоря, pt (по умолчанию нулевой).
    pub fn offset(mut self, offset: Vec2) -> Self {
        self.offset = offset;
        self
    }

    /// Popup закрывается нажатием вне панели; по умолчанию **включено**.
    /// Правило: нажатие, которое панель поглотила (любой её виджет — узел,
    /// чип, хаб, подложка, в том числе угол ограничивающего квадрата узла и
    /// промах рядом с ним, который egui приписал узлу), popup не закрывает;
    /// нажатие, ушедшее миру, закрывает всегда (и достаётся миру как обычно).
    pub fn close_on_click_outside(mut self, on: bool) -> Self {
        self.close_on_click_outside = on;
        self
    }

    /// Открытые чипы закрываются нажатием основной кнопки вне панели (спека
    /// §7.5); по умолчанию **включено**. «Вне» — то же правило, что у popup:
    /// нажатие, не доставшееся ни одному виджету панели (узел, чип, хаб,
    /// подложка). Нажатие при этом уходит миру как обычно. Действует в
    /// `show`, `show_in` и `show_hud`; popup по нажатию вне закрывается
    /// целиком ([`Self::close_on_click_outside`]). Esc закрывает чипы, пока
    /// фокус у панели.
    pub fn close_chips_on_click_outside(mut self, on: bool) -> Self {
        self.close_chips_on_click_outside = on;
        self
    }

    /// Popup закрывается после выбора действия (`RadialEvent::Action`); по
    /// умолчанию **включено**. Переключатели, шаги и раскрытие узла (в том
    /// числе действие с детьми, раскрывшее чипы) popup не закрывают.
    pub fn close_on_action(mut self, on: bool) -> Self {
        self.close_on_action = on;
        self
    }

    /// Оформление хаба: значок, бейдж и кольцо прогресса — «статус»
    /// свёрнутой панели.
    pub fn hub(mut self, hub: Hub<'a>) -> Self {
        self.hub = hub;
        self
    }
}
