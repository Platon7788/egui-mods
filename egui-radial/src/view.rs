//! Общая конфигурация видов (спека §9): ядро [`Core`] с полями билдера,
//! вид [`ViewKind`] с набором возможностей [`ViewOpts`], признак [`View`] и
//! выбор раскладки [`arrangement`]. Билдеры ядра и размещения вида —
//! макросы `core_builders!` и `placements!`: каждый вид получает один и тот
//! же набор методов с одним текстом документации.

use egui::{Align2, AsIdSalt, IdSalt, KeyboardShortcut, Order, Pos2, Vec2};

use crate::arrange::{
    Arrangement, FanChildren, HexFieldArrangement, HexOrbitArrangement, OrbitArrangement,
    WheelArrangement, fan_arrangement,
};
use crate::model::{Focus, FocusLoss, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;
use crate::texts::RadialTexts;

/// Поля билдера, общие для всех видов.
#[derive(Clone, Debug)]
pub(crate) struct Core<'a> {
    pub(crate) salt: IdSalt,
    pub(crate) style: Option<RadialStyle>,
    pub(crate) size: Size,
    pub(crate) selection: Selection,
    pub(crate) labels: Labels,
    pub(crate) texts: &'a RadialTexts,
    /// Имя панели для экранного диктора.
    pub(crate) name: &'a str,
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
    pub(crate) shortcut_hints: bool,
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
    /// Popup при потере фокуса окна (`show_popup`).
    pub(crate) focus_loss: FocusLoss,
    pub(crate) wheel_step: bool,
    /// Скорость анимаций экземпляра (`None` — `RadialStyle::anim_speed`).
    pub(crate) animation_speed: Option<f32>,
    /// Порог уборки памяти экземпляра (`crate::place::registry`).
    pub(crate) memory_ttl: Ttl,
    /// Ключ сессии (`session(..)`): хеш данных, которые сейчас показывает
    /// экземпляр; `None` — не задан (поведение без сессий).
    pub(crate) session: Option<egui::Id>,
}

impl Core<'_> {
    /// Ядро с солью `id` и числом мест `capacity`; остальное — умолчания.
    pub(crate) fn new(id: impl AsIdSalt, capacity: usize) -> Self {
        Self {
            salt: IdSalt::new(id),
            style: None,
            size: Size::default(),
            selection: Selection::default(),
            labels: Labels::default(),
            texts: &crate::texts::DEFAULT,
            name: "",
            capacity,
            filter: "",
            animate: true,
            enabled: true,
            align: Align2::CENTER_CENTER,
            focus: None,
            hub: Hub::default(),
            backdrop: false,
            shortcuts: false,
            shortcut_hints: false,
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
            focus_loss: FocusLoss::KeepOpen,
            wheel_step: false,
            animation_speed: None,
            memory_ttl: Ttl::default(),
            session: None,
        }
    }
}

/// Какой вид показывает панель.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewKind {
    /// Кольцо вокруг хаба.
    Orbit,
    /// Орбита из сот: 12 клеток `ring(2)` вокруг карточки хаба.
    HexOrbit,
    /// Поле сот: до 37 клеток `ring(0..=3)` от центра.
    HexField,
    /// Веер из угла (спека §9.3) с выбором детей (`Fan::children`).
    Fan(FanChildren),
    /// Колесо (спека §9.4): восемь секторов, дети горячего сектора — плитки.
    Wheel,
}

impl ViewKind {
    /// Имя публичного билдера вида (сообщения об ошибках приложения).
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Orbit => "Orbit",
            Self::HexOrbit => "HexOrbit",
            Self::HexField => "HexField",
            Self::Fan(_) => "Fan",
            Self::Wheel => "Wheel",
        }
    }
}

/// Возможности вида, нужные общему кадру панели.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewOpts {
    pub(crate) kind: ViewKind,
    /// Свободные слоты (`slots(true)` у сот, R10).
    pub(crate) slots: bool,
    pub(crate) pan: bool,
    pub(crate) lens: bool,
    pub(crate) parallax: bool,
    /// Угол веера (`Fan::corner`; остальные виды — `Auto`, не читают).
    pub(crate) corner: crate::fan::Corner,
    /// Подложка колеса (`Wheel::plate`; остальные виды — `true`, не читают).
    pub(crate) plate: bool,
    /// Пропорции колеса (`Wheel::hub_radius`, `Wheel::tile_depth`;
    /// остальные виды — умолчание, не читают).
    pub(crate) wheel: crate::arrange::wheel::WheelGeom,
}

/// Вид: общее ядро билдера и набор возможностей.
pub(crate) trait View<'a> {
    /// Общие поля билдера.
    fn core(&self) -> &Core<'a>;
    /// Возможности вида.
    fn opts(&self) -> ViewOpts;
}

/// Раскладка вида.
pub(crate) fn arrangement(kind: ViewKind) -> &'static dyn Arrangement {
    match kind {
        ViewKind::Orbit => &OrbitArrangement,
        ViewKind::HexOrbit => &HexOrbitArrangement,
        ViewKind::HexField => &HexFieldArrangement,
        // Ориентация — из `Params::quadrant` (ставит размещение, Task 6).
        ViewKind::Fan(children) => fan_arrangement(children),
        ViewKind::Wheel => &WheelArrangement,
    }
}

/// Билдеры ядра (R1) и `forget` для вида `$ty` с полем `core`.
macro_rules! core_builders {
    ($ty:ident) => {
        impl<'a> $ty<'a> {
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
                self.core.memory_ttl = Ttl::new(passes, after);
                self
            }

            /// Забыть память экземпляра `instance` сейчас (удалённое место панели,
            /// закрытая док-панель): `RadialOutput::instance` прошлого показа, у HUD —
            /// его `hud_id`. Убирает **всё**, что крейт держит по экземпляру (запись
            /// движка и ввода с кэшем текстов, память HUD и popup; запись реестра
            /// уходит ближайшим обходом), для любого вида — функция одна на все
            /// виды. `RadialState` приложения не трогается; следующий показ с тем же
            /// `Id` — как первый. Неизвестный `Id` — ничего.
            ///
            /// Слой egui (`LayerId` HUD и popup, список `Tiny`) этим не
            /// освободить: в egui 0.37 нет API удаления слоя. Поэтому против роста
            /// слоёв помогает не `forget`, а постоянный `Id` места; закрытая
            /// вкладка в месте с [`Self::session`] ничего не держит — `forget`
            /// для неё не нужен.
            pub fn forget(ctx: &Context, instance: Id) {
                crate::place::registry::forget(ctx, instance);
            }

            /// Ключ сессии — чьи данные экземпляр показывает сейчас (вкладка,
            /// документ, сессия): любое `Hash + Debug`-значение, как соль
            /// `new(..)` (`u64` вкладки, `Id`, строка, кортеж «документ +
            /// панель»). Нужен, когда **одно место**
            /// (постоянный `Id` экземпляра; у HUD и popup это ещё и слой egui)
            /// по очереди показывает разные вкладки, а их данные — свои
            /// `RadialState` у приложения.
            ///
            /// Смена ключа у того же экземпляра между показами сбрасывает его
            /// **временное** состояние до кадра движка, без событий (ни
            /// `Closed`, ни `HoldCancelled`, ни действий): открытый popup и
            /// перелёт свёрнутого HUD, горячий сектор и жест колеса, нажатие,
            /// тяга и удержание, наведение и roving-фокус, перенос HUD и его
            /// призраки; анимации сразу в покое (без перелёта из позы прошлой
            /// вкладки — чипы раскрытого узла новой вкладки не вылетают заново).
            /// `Id` виджетов панели (`RadialOutput::widgets`) зависят от
            /// ключа: фокус клавиатуры, захват нажатия и тяга egui остаются у
            /// виджетов прошлой вкладки и с ними уходят (фокус у хаба
            /// отдаётся сразу). Слой egui (`hud_id`) и память экземпляра — те
            /// же, поэтому вкладок может быть сколько угодно: слоёв и записей
            /// не прибавляется. `RadialState` (выбор, раскрытие, страница,
            /// свёрнутость, положение и закрепление HUD, сдвиг и слоты поля)
            /// принадлежит приложению и не трогается; кэши текстов сохраняются.
            ///
            /// Первый показ и показы без `session` — как раньше; тот же ключ —
            /// ничего не сбрасывает. Цена — одно чтение записи экземпляра за
            /// показ, без выделений.
            pub fn session(mut self, key: impl AsIdSalt) -> Self {
                self.core.session = Some(Id::NULL.with(key));
                self
            }

            /// Колесо мыши над узлом-шагом меняет значение (по умолчанию
            /// **выключено**; узел переопределяет `Node::wheel_step`). Одно событие
            /// колеса — один шаг (вверх — больше), тачпад — шаг на 40 pt прокрутки.
            /// Колесо забирается, только пока указатель над самим шагом; над другими
            /// узлами и без `wheel_step` колесо поглощается панелью и ничего не
            /// делает, над пустым местом — уходит миру.
            pub fn wheel_step(mut self, on: bool) -> Self {
                self.core.wheel_step = on;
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
                self.core.shortcuts = on;
                self
            }

            /// Показывать сочетание узла в строке состояния после подсказки (по
            /// умолчанию **выключено**). Видно только работающее сочетание: при
            /// включённых [`Self::shortcuts`] и у узла без `hold_to_confirm`.
            pub fn shortcut_hints(mut self, on: bool) -> Self {
                self.core.shortcut_hints = on;
                self
            }

            /// Запросить фокус клавиатуры для хаба в этом кадре (одноразово:
            /// передавайте `true` в кадре события, например по горячей клавише
            /// приложения). Единственный путь к фокусу при `Focus::Manual`; при
            /// `Focus::Tab` — то же, что Tab до хаба; при `Focus::Off` игнорируется.
            /// Держит ли панель фокус — [`crate::RadialOutput::focused`].
            pub fn request_focus(mut self, on: bool) -> Self {
                self.core.request_focus = on;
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
                self.core.backdrop = on;
                self
            }

            /// Стиль (по умолчанию — `RadialStyle::from_visuals` текущего `Ui`).
            /// Нулевой `anim_secs` выключает анимацию, как и [`Self::animate`].
            pub fn style(mut self, style: RadialStyle) -> Self {
                self.core.style = Some(style);
                self
            }

            /// Размер квадрата (по умолчанию `Size::Fit { min: 160, max: 640 }`).
            pub fn size(mut self, size: Size) -> Self {
                self.core.size = size;
                self
            }

            /// Кто ведёт выбор (по умолчанию `Selection::Persistent`; комета едет к
            /// выбранному только в этом режиме).
            pub fn selection(mut self, selection: Selection) -> Self {
                self.core.selection = selection;
                self
            }

            /// Где показывать подписи (по умолчанию `Labels::Auto`). Класс размера
            /// может подавить подписи: `Compact` — только `Auto`, `Tiny` и `Hub` — нет.
            pub fn labels(mut self, labels: Labels) -> Self {
                self.core.labels = labels;
                self
            }

            /// Служебные тексты панели на языке приложения (по умолчанию
            /// [`RadialTexts::russian`](crate::RadialTexts::russian)): «Ещё», «Выберите пункт», имена для
            /// экранного диктора. Когда показывать подписи узлов — [`Self::labels`].
            pub fn texts(mut self, texts: &'a $crate::RadialTexts) -> Self {
                self.core.texts = texts;
                self
            }

            /// Имя панели для экранного диктора («Разделы», «Инструменты»);
            /// на экране не показывается. По умолчанию имени нет — задавайте,
            /// когда панелей в окне несколько: иначе диктор их не различает.
            pub fn name(mut self, name: &'a str) -> Self {
                self.core.name = name;
                self
            }

            /// Мест в кольце (по умолчанию 8 у `Orbit`, 12 у `HexOrbit`, 37 у
            /// `HexField` — не больше клеток, что помещаются в диаметр; больше
            /// узлов — страницы).
            pub fn capacity(mut self, capacity: usize) -> Self {
                self.core.capacity = capacity;
                self
            }

            /// Строка фильтра (пустая — фильтра нет).
            pub fn filter(mut self, query: &'a str) -> Self {
                self.core.filter = query;
                self
            }

            /// Анимация раскрытия, чипов и кометы, у [`crate::HexField`] — ещё лупы и
            /// возврата сдвига поля (по умолчанию включена; выключенная — всё сразу).
            /// ОС-настройку «пониженная анимация» egui не сообщает — выключатель на
            /// приложении.
            pub fn animate(mut self, on: bool) -> Self {
                self.core.animate = on;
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
                self.core.animation_speed = Some(speed);
                self
            }

            /// Панель включена (выключенная рисуется приглушённо и поглощает ввод).
            pub fn enabled(mut self, on: bool) -> Self {
                self.core.enabled = on;
                self
            }

            /// Положение квадрата в избыточной области (по умолчанию по центру). У
            /// `show_hud` избыточная область — рамка [`Self::host`].
            pub fn align(mut self, align: Align2) -> Self {
                self.core.align = align;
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
                self.core.focus = Some(focus);
                self
            }

            /// Перенос HUD мышью (по умолчанию **выключен**; только `show_hud`, у
            /// остальных размещений игнорируется). Тяга, начатая на хабе, двигает
            /// панель сразу под указателем (положение — в `RadialState::placement`
            /// относительно рамки [`Self::host`], квадрат панели прижат к рамке
            /// целиком); при отпускании — `RadialEvent::Moved(центр в координатах
            /// рамки)`. Тяга, начатая на узле, панель не двигает; короткое нажатие
            /// хаба по-прежнему сворачивает/разворачивает. Закрепление у краёв —
            /// [`Self::pinning`]. У [`crate::Wheel`] тяга, начатая на центре, —
            /// перенос, а не жест колеса (жест с секторов и плиток остаётся). У
            /// [`crate::HexField`] игнорируется: хаба, за который тянут, у поля
            /// нет (R9).
            pub fn movable(mut self, on: bool) -> Self {
                self.core.movable = on;
                self
            }

            /// Порядок слоя HUD/popup. По умолчанию `Order::Foreground`, у HUD с
            /// рамкой `Host::Rect` (панель вкладки) — `Order::Middle`: ниже
            /// всплывающих окон приложения. Внутри
            /// одного `Order` HUD-ы лежат в порядке первого показа; поднять —
            /// [`crate::RadialOutput::bring_to_front`]. Popup каждый кадр встаёт
            /// наверх своего `Order`, поэтому при равном `Order` он выше HUD.
            pub fn order(mut self, order: Order) -> Self {
                self.core.order = Some(order);
                self
            }

            /// Центр HUD в экранной точке `pos` вместо выравнивания [`Self::align`]
            /// в рамке (квадрат прижимается к рамке). У popup — точка открытия
            /// задаётся аргументом `show_popup`. `RadialState::placement` (перенос,
            /// закрепление) и [`Self::placement`] главнее якоря.
            pub fn anchor(mut self, pos: Pos2) -> Self {
                self.core.anchor = Some(pos);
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
            /// вызывайте `show_hud`: `RadialState` вкладки остаётся у приложения.
            /// Вкладки, по очереди показываемые в одном месте, делят один `hud_id`
            /// места и различаются ключом [`Self::session`].
            pub fn host(mut self, host: Host) -> Self {
                self.core.host = host;
                self
            }

            /// Начальное положение HUD относительно рамки, пока
            /// `RadialState::placement` пуст (перенос и закрепление пишут туда). Без
            /// него — [`Self::anchor`], иначе [`Self::align`] в рамке; к обоим
            /// прибавляется [`Self::offset`].
            pub fn placement(mut self, placement: Placement) -> Self {
                self.core.placement = Some(placement);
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
            /// закрепление само не просит. У [`crate::HexField`] игнорируется,
            /// как и [`Self::movable`].
            pub fn pinning(mut self, pinning: Pinning<'a>) -> Self {
                self.core.pinning = pinning;
                self
            }

            /// Сочетание «встроить панель в раскладку» (по умолчанию нет): нажатие,
            /// пока HUD показан и включён, шлёт `RadialEvent::DockRequested` — слот
            /// и переход на `show` выбирает приложение. Срабатывает без фокуса
            /// панели и съедается; пока фокус в текстовом поле, сочетание без
            /// модификаторов не перехватывается (`egui_mods_core::shortcut`). Только
            /// `show_hud`.
            pub fn dock_request_key(mut self, key: Option<KeyboardShortcut>) -> Self {
                self.core.dock_request_key = key;
                self
            }

            /// Сдвиг HUD после выравнивания или якоря, pt (по умолчанию нулевой).
            pub fn offset(mut self, offset: Vec2) -> Self {
                self.core.offset = offset;
                self
            }

            /// Popup закрывается нажатием вне панели; по умолчанию **включено**.
            /// Правило: нажатие, которое панель поглотила (любой её виджет — узел,
            /// чип, хаб, подложка, в том числе угол ограничивающего квадрата узла и
            /// промах рядом с ним, который egui приписал узлу), popup не закрывает;
            /// нажатие, ушедшее миру, закрывает всегда (и достаётся миру как обычно).
            pub fn close_on_click_outside(mut self, on: bool) -> Self {
                self.core.close_on_click_outside = on;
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
                self.core.close_chips_on_click_outside = on;
                self
            }

            /// Popup закрывается после выбора действия (`RadialEvent::Action`); по
            /// умолчанию **включено**. Переключатели, шаги и раскрытие узла (в том
            /// числе действие с детьми, раскрывшее чипы) popup не закрывают.
            pub fn close_on_action(mut self, on: bool) -> Self {
                self.core.close_on_action = on;
                self
            }

            /// Popup при потере фокуса окна (по умолчанию
            /// [`crate::FocusLoss::KeepOpen`]: остаётся открытым). Закрытие —
            /// `RadialEvent::Closed`, без команды; идущий жест колеса
            /// отменяется при любом значении. Действует в `show_popup`; у
            /// остальных размещений закрывать нечего.
            pub fn on_focus_loss(mut self, focus_loss: $crate::FocusLoss) -> Self {
                self.core.focus_loss = focus_loss;
                self
            }

            /// Оформление хаба: значок, бейдж и кольцо прогресса — «статус»
            /// свёрнутой панели. У [`crate::HexField`] хаба нет (R9), и
            /// оформление действует только в классе `Hub` — на кнопке-хабе.
            pub fn hub(mut self, hub: Hub<'a>) -> Self {
                self.core.hub = hub;
                self
            }
        }
    };
}
pub(crate) use core_builders;

/// Размещения `show`, `show_in`, `show_hud`, `show_popup` вида `$ty`.
macro_rules! placements {
    ($ty:ident) => {
        impl $ty<'_> {
            /// Панель в потоке `ui`: квадрат по [`crate::Size`] и `align` в доступной
            /// области выделяется (`allocate_rect`), панель рисуется в нём.
            /// `Id` экземпляра — `ui.scope_id().with_salt(IdSalt::new(id))`.
            pub fn show<A: Clone>(
                self,
                ui: &mut egui::Ui,
                radial: &$crate::model::Radial<'_, A>,
                state: &mut $crate::state::RadialState,
            ) -> $crate::RadialOutput<A> {
                $crate::place::inline::show(&self, ui, radial, state)
            }

            /// Панель в прямоугольнике `rect` поверх содержимого того же `ui`:
            /// **ничего не выделяет** (только рисование и `interact` узлов), курсор и
            /// `min_rect` не меняются. Квадрат — по [`crate::Size`] от размера `rect`
            /// и `align` внутри него.
            pub fn show_in<A: Clone>(
                self,
                ui: &mut egui::Ui,
                rect: egui::Rect,
                radial: &$crate::model::Radial<'_, A>,
                state: &mut $crate::state::RadialState,
            ) -> $crate::RadialOutput<A> {
                $crate::place::inline::show_in(&self, ui, rect, radial, state)
            }

            /// Постоянная панель в своём слое над миром (спека §6, §6.1, U5/U8).
            ///
            /// `hud_id` — `Id` экземпляра и слоя (соль `new(id)` вида не участвует):
            /// один постоянный на место, где панель может быть видна (у одновременно
            /// видимых панелей — разные: панель-слот дока, а не вкладка). egui 0.37
            /// слоёв не освобождает, и каждый новый `hud_id` остаётся в окне
            /// навсегда и удорожает каждый проход, поэтому не включайте в него
            /// номер вкладки или сессии: место показывает вкладку — передайте её
            /// `RadialState` и её ключ в [`Self::session`] (временное состояние
            /// прошлой вкладки сбросится само; отладочная сборка предупреждает
            /// после 256 слоёв egui в окне). Слой —
            /// `LayerId::new(order, hud_id)` ([`Self::order`]; по умолчанию
            /// `Foreground`, у рамки `Host::Rect` — `Middle`). Ничего не выделяет;
            /// клики, тяга и колесо над пустым местом уходят миру, над узлами —
            /// поглощаются (колесо тоже). `ctx.is_pointer_over_egui()` истинен только
            /// над нарисованным; надёжнее [`crate::RadialOutput::pointer_over`].
            ///
            /// Рамка — [`Self::host`] (по умолчанию окно, `ctx.content_rect()`):
            /// панель обрезается по ней, перенос и прижим ограничены ею. Положение —
            /// центр квадрата (у [`crate::Fan`] — её хаб: `Moved`, `placement` и
            /// якорь означают хаб): `RadialState::placement` (относительно рамки, не
            /// зависит от её размера), иначе [`Self::placement`], иначе
            /// [`Self::anchor`], иначе [`Self::align`] в рамке; к двум последним —
            /// [`Self::offset`]. Квадрат прижимается к рамке целиком. Фокус по
            /// умолчанию `Focus::Off`. Роль AccessKit корня — `Toolbar`. Приложение
            /// вызывает `show_hud` каждый кадр, пока HUD показан; скрытая вкладка —
            /// не вызывать (состояние остаётся).
            pub fn show_hud<A: Clone>(
                self,
                ctx: &egui::Context,
                hud_id: egui::Id,
                radial: &$crate::model::Radial<'_, A>,
                state: &mut $crate::state::RadialState,
            ) -> $crate::RadialOutput<A> {
                $crate::place::hud::show_hud(&self, ctx, hud_id, radial, state)
            }

            /// Всплывающая палитра с центром в `anchor` (квадрат прижат к
            /// `ctx.content_rect()` целиком), открытая, пока `open`.
            ///
            /// Вызывайте каждый кадр, передавая `anchor` постоянным на время
            /// открытия (например, позицию указателя в момент открытия). По
            /// `RadialEvent::Closed` приложение передаёт `open = false` — тогда
            /// проигрывается анимация закрытия, после неё вызов ничего не делает и
            /// кадров не просит. `Id` экземпляра — `Id::NULL.with_salt(соль new(id))`.
            pub fn show_popup<A: Clone>(
                self,
                ctx: &egui::Context,
                anchor: egui::Pos2,
                open: bool,
                radial: &$crate::model::Radial<'_, A>,
                state: &mut $crate::state::RadialState,
            ) -> $crate::RadialOutput<A> {
                $crate::place::popup::show_popup(&self, ctx, anchor, open, radial, state)
            }
        }
    };
}
pub(crate) use placements;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::Orbit;

    /// Каждый билдер ядра пишет своё поле `Core`.
    #[test]
    fn orbit_builders_write_core() {
        assert_eq!(Orbit::new("a").core.capacity, 8);
        let o = Orbit::new("a")
            .capacity(5)
            .filter("ab")
            .wheel_step(true)
            .movable(true)
            .memory_ttl(7, Duration::from_secs(3))
            .animation_speed(2.0)
            .animate(false)
            .enabled(false)
            .labels(Labels::Always);
        let c = &o.core;
        assert_eq!(c.capacity, 5);
        assert_eq!(c.filter, "ab");
        assert!(c.wheel_step && c.movable);
        assert!(!c.animate && !c.enabled);
        assert_eq!(c.animation_speed, Some(2.0));
        assert_eq!(c.memory_ttl, Ttl::new(7, Duration::from_secs(3)));
        assert_eq!(c.labels, Labels::Always);
        assert_eq!(o.opts().kind, ViewKind::Orbit);
    }

    /// Вид выбирает свою раскладку: число позиций сетки у каждого своё.
    #[test]
    fn arrangement_by_kind() {
        let st =
            crate::arrange::scaled_style(&RadialStyle::from_visuals(&egui::Visuals::dark()), 480.0);
        let p = crate::arrange::Params {
            center: Pos2::new(240.0, 240.0),
            diameter: 480.0,
            style: &st,
            collapsed: false,
            chip_bounds: egui::Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.0)),
            list_bounds: egui::Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.0)),
            pan: Vec2::ZERO,
            positions: &[],
            hub_class: false,
            chip_width: None,
            scale: 1.0,
            quadrant: crate::arrange::Quadrant::default(),
            plate: true,
            wheel: crate::arrange::wheel::WheelGeom::default(),
            count: 0,
        };
        let n = |k: ViewKind| arrangement(k).positions(&p);
        assert_eq!(
            (
                n(ViewKind::Orbit),
                n(ViewKind::HexOrbit),
                n(ViewKind::HexField),
                n(ViewKind::Fan(FanChildren::default()))
            ),
            (0, 12, 37, 0)
        );
        // Веер — своя база (R-F3) и страницы детей (R-C4).
        let fan = arrangement(ViewKind::Fan(FanChildren::Auto));
        assert!((fan.base_side() - 303.96).abs() < 0.01);
        assert_eq!(fan.kids_page(), Some(6));
    }
}
