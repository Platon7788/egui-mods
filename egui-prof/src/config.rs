//! Настройки панели: размеры, пределы масштаба, частоты, троттлинг.
//!
//! Все поля открыты; перед использованием панель берёт
//! [`ProfConfig::sanitized`] — `NaN` и `±∞` заменяются умолчаниями,
//! конечные значения зажимаются в допустимый диапазон поля, пределы
//! масштаба упорядочиваются (`min_span ≤ default_span ≤ max_span`). Конфиг `Copy` — копия
//! на кадр не аллоцирует.

use egui_mods_core::sanitize::{clamp_or, positive_or};

/// Схема колеса мыши над таймлайном.
///
/// В обеих схемах: Ctrl+колесо и щипок тачпада — масштаб времени к
/// курсору; Shift+колесо и горизонтальная прокрутка тачпада — сдвиг
/// времени; Alt+колесо и колесо над полосой прокрутки дорожек — прокрутка
/// дорожек по вертикали. Масштаб и сдвиг колесом анимированы
/// ([`ProfConfig::animate`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum WheelMode {
    /// Как в puffin и в `ScrollArea` egui: колесо листает дорожки по
    /// вертикали (прежнее умолчание).
    ScrollLanes,
    /// Как в Tracy и по SPEC §8.3 (по умолчанию): колесо масштабирует
    /// время вокруг курсора; листать дорожки — Alt+колесом, колесом над
    /// полосой прокрутки, перетаскиванием.
    #[default]
    Zoom,
}

/// Что делает перетаскивание основной кнопкой по полосе кадров.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum FrameBarDrag {
    /// Сдвиг полосы (с броском); Shift+перетаскивание — диапазон кадров
    /// (по умолчанию).
    #[default]
    Pan,
    /// Диапазон кадров (прежнее поведение); сдвиг — Shift+перетаскиванием
    /// и средней кнопкой.
    Select,
}

/// Шкала по вертикали полосы кадров.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum FrameBarScale {
    /// Неизменная шкала: `k` × бюджет кадра (`k` ≥ 1, по умолчанию 2).
    /// Кадр длиннее — столбик до верха с засечкой «обрезано»
    /// ([`crate::ProfTheme::frame_clipped`]), длительность — в подсказке.
    /// Выброс, вошедший в историю или ушедший из неё, масштаб не меняет.
    Budget(f32),
    /// По видимым столбикам: «красивый» шаг 1-2-5, рост — сразу, сжатие —
    /// только если данные ниже 40 % шкалы дольше
    /// [`ProfConfig::axis_shrink_ms`].
    Auto,
}

impl Default for FrameBarScale {
    fn default() -> Self {
        Self::Budget(2.0)
    }
}

/// Шкала Y дорожек графиков и счётчиков (`profile_plot!`,
/// `profile_counter!`).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum PlotScale {
    /// По значениям в окне: «красивые» границы 1-2-5, рост — сразу,
    /// сжатие — с задержкой [`ProfConfig::axis_shrink_ms`]. Выброс вне
    /// окна график не сплющивает.
    #[default]
    Window,
    /// По всей истории (`Series::value_range`) — прежнее поведение.
    History,
    /// Постоянные границы `(min, max)`, `min < max`.
    Fixed(f64, f64),
}

/// Подписи линейки времени.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum RulerMode {
    /// Время от начала записи у каждой отметки (`1.250 s`, `1.260 s`),
    /// точность — по шагу отметок (по умолчанию): подписи не «едут» при
    /// сдвиге окна.
    #[default]
    FromStart,
    /// Стенные часы: время суток по настенному времени записи
    /// (`StreamInfo::wall_unix_ns`) со сдвигом
    /// [`ProfConfig::wall_clock_utc_offset_min`] — `14:03:12.250`. Запись без
    /// настенного времени подписывается как [`RulerMode::FromStart`].
    WallClock,
    /// Смещения от метки слева (`+10 ms`, `+20 ms`), абсолютное время —
    /// только у метки (прежнее поведение).
    Offsets,
}

/// Плотность строк таймлайна: высоты строки глубины, заголовка дорожки,
/// зазора, дорожек графиков и памяти и размер шрифта подписей зон.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// Компактно: строка 14 px, заголовок 16 px, подписи на 1 px мельче —
    /// больше дорожек на экране.
    Compact,
    /// Как задано полями конфига (`row_h`, `lane_header_h`, `lane_gap`,
    /// `plot_h`, `memory_h`) и шрифтом темы — по умолчанию.
    #[default]
    Normal,
    /// Просторно: строка 22 px, заголовок 24 px, подписи на 1 px крупнее.
    Comfortable,
}

impl Density {
    /// Все значения по порядку (меню).
    pub const ALL: [Self; 3] = [Self::Compact, Self::Normal, Self::Comfortable];

    /// Конфиг с размерами этой плотности (`Normal` — без изменений).
    #[must_use]
    pub fn apply(self, cfg: &ProfConfig) -> ProfConfig {
        let mut c = *cfg;
        match self {
            Self::Normal => {}
            Self::Compact => {
                c.row_h = 14.0;
                c.lane_header_h = 16.0;
                c.lane_gap = 2.0;
                c.plot_h = 34.0;
                c.memory_h = 40.0;
            }
            Self::Comfortable => {
                c.row_h = 22.0;
                c.lane_header_h = 24.0;
                c.lane_gap = 6.0;
                c.plot_h = 54.0;
                c.memory_h = 62.0;
            }
        }
        c.density = self;
        c
    }

    /// Шрифт подписей зон этой плотности из шрифта темы.
    #[must_use]
    pub fn label_font(self, font: &egui::FontId) -> egui::FontId {
        let d = match self {
            Self::Compact => -1.0,
            Self::Normal => 0.0,
            Self::Comfortable => 1.0,
        };
        egui::FontId::new((font.size + d).max(6.0), font.family.clone())
    }
}

/// Настройки [`crate::prof_view`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ProfConfig {
    /// Высота строки одной глубины зон, px.
    pub row_h: f32,
    /// Высота заголовка дорожки потока (имя, число зон, сообщения), px.
    pub lane_header_h: f32,
    /// Зазор между дорожками, px.
    pub lane_gap: f32,
    /// Высота дорожки графика/счётчика, px.
    pub plot_h: f32,
    /// Высота линейки времени, px.
    pub ruler_h: f32,
    /// Высота полосы кадров, px (`0` — без полосы).
    pub frame_bar_h: f32,
    /// Высота миникарты, px (`0` — без миникарты).
    pub minimap_h: f32,
    /// Доля высоты под таймлайн, когда снизу открыт другой вид
    /// (`0.1..=0.95`).
    pub timeline_fraction: f32,
    /// Зоны уже этого, px, сливаются в «пачку» (LOD).
    pub lod_px: f32,
    /// Минимальная ширина зоны для подписи, px.
    pub min_label_px: f32,
    /// Минимальное расстояние между подписями линейки, px.
    pub min_tick_px: f32,
    /// Наименьшее окно, нс (предел приближения).
    pub min_span_ns: f64,
    /// Наибольшее окно, нс (предел отдаления).
    pub max_span_ns: f64,
    /// Окно при первом показе, нс.
    pub default_span_ns: f64,
    /// Схема колеса мыши (по умолчанию [`WheelMode::Zoom`]; прежняя —
    /// [`WheelMode::ScrollLanes`]).
    pub wheel_mode: WheelMode,
    /// Скорость масштаба колесом: множитель окна `exp(-dy × k)` на точку
    /// прокрутки (не зависит от частоты кадров — сумма дельт та же).
    pub wheel_zoom_speed: f32,
    /// Скорость масштаба клавишами W/S: `e`-кратно в секунду.
    pub key_zoom_rate: f32,
    /// Скорость сдвига клавишами A/D: окон в секунду.
    pub key_pan_rate: f32,
    /// Частота перерисовки при записи с новыми данными, кадров/с.
    pub repaint_fps: f32,
    /// Через сколько мс без новых данных запись считается простаивающей.
    pub idle_after_ms: f32,
    /// Период опроса простаивающей записи, мс.
    pub idle_repaint_ms: f32,
    /// Не чаще, чем раз в столько мс, пересчитывать статистику, дерево
    /// вызовов, флейм-граф, сообщения и миникарту.
    pub stats_throttle_ms: f32,
    /// Фоновые виды анализа (выводы, «найти зону», сравнение, блокировки,
    /// память) при живой
    /// записи пересчитываются не чаще, чем раз в столько мс (смена
    /// запроса — сразу).
    pub analysis_refresh_ms: f32,
    /// Бюджет кадра для полосы кадров, мс.
    pub frame_budget_ms: f32,
    /// Желаемая ширина столбика кадра в полосе кадров, px.
    pub frame_bar_px: f32,
    /// Рисовать графики и счётчики отдельными дорожками.
    pub show_plots: bool,
    /// Рисовать маркеры сообщений на дорожках.
    pub show_messages: bool,
    /// Дорожки занятой памяти на таймлайне (по пулам; при нескольких пулах
    /// — ещё и «вся память»), с маркером пика. Рисуются, только если в
    /// захвате есть учёт памяти (`Capture::mem`), — захват без памяти
    /// выглядит как прежде.
    pub show_memory: bool,
    /// Высота дорожки памяти, px.
    pub memory_h: f32,
    /// Данные живые (идёт запись): панель опрашивает перерисовку. Для
    /// загруженного файла — `false`, перерисовки только по вводу.
    pub live: bool,
    /// Перерисовка при записи — опросом по таймеру (`repaint_fps`, в
    /// простое — `idle_repaint_ms`). Нужна, только если историю наполняет
    /// код приложения, не дающий событий. Коллекторы дают события:
    /// `LiveCollector` — «история изменилась», `Collector` — «есть новые
    /// данные» (`Collector::set_on_data`); [`crate::ProfPanel::with_live`]
    /// и [`crate::ProfPanel::with_collector`] подписываются сами и
    /// выключают опрос: в простое и на паузе — ни одного кадра.
    pub poll_repaint: bool,
    /// Потолок кэша подписей зон (галлей); при переполнении кэш
    /// очищается.
    pub max_label_cache: usize,
    /// Панель — единственное содержимое своего вьюпорта (окно профайлера,
    /// внешний вьюер). Хвост кадра egui после прохода — тесселяция и
    /// отрисовка — тогда работа профайлера и в учёт памяти не пишется;
    /// встроенная панель (`false`, по умолчанию) делит сетку кадра с UI
    /// приложения — хвост пишется в пул `egui-frame`
    /// ([`crate::EGUI_FRAME_POOL`]), виден и отфильтровывается в «Памяти».
    /// Для точных цифр памяти приложения держите панель в отдельном
    /// вьюпорте. См. [`crate::FrameTailPlugin`].
    pub own_viewport: bool,
    /// Живой вид: пока курсор над таймлайном или полосой кадров, окно не
    /// едет за хвостом (состояние [`crate::LiveView::Held`]); запись идёт.
    /// Уход курсора возвращает к хвосту. `false` — окно едет и под
    /// курсором (прежнее поведение).
    pub live_hold_on_hover: bool,
    /// Живой вид: клик по зоне (выделение) отцепляет окно от хвоста
    /// ([`crate::LiveView::Detached`]) — выбранная зона не уезжает.
    /// `false` — выделение следование не снимает (прежнее поведение).
    pub detach_on_select: bool,
    /// Шкала по вертикали полосы кадров (по умолчанию `Budget(2.0)`;
    /// прежняя «по видимым» — [`FrameBarScale::Auto`]).
    pub frame_bar_scale: FrameBarScale,
    /// Шкала Y графиков и счётчиков (по умолчанию по окну; прежняя «по
    /// всей истории» — [`PlotScale::History`]).
    pub plot_scale: PlotScale,
    /// Файл (`live == false`) открывается всей историей, без следования
    /// за хвостом. `false` — хвостом в `default_span_ns` (прежнее
    /// поведение). На живую запись не влияет.
    pub fit_on_open: bool,
    /// Устойчивые шкалы Y (дорожки памяти, графики, полоса кадров в
    /// [`FrameBarScale::Auto`]): через сколько мс данных ниже 40 % шкалы
    /// она сжимается. Рост — сразу.
    pub axis_shrink_ms: f32,
    /// Анимировать масштаб и сдвиг колесом, клавиши ←/→/↑/↓, переходы
    /// (вписать зону, кадр, историю, «к живому», история окон). `false` —
    /// всё мгновенно (прежнее поведение).
    pub animate: bool,
    /// Постоянная времени анимации масштаба и сдвига колесом, мс (`0` —
    /// мгновенно).
    pub zoom_anim_ms: f32,
    /// Длительность анимированных переходов (вписать зону, кадр,
    /// историю, «к живому», история окон, возврат в границы), мс; переход
    /// замедляется к концу и кончается точно в срок (`0` — мгновенно).
    pub fit_anim_ms: f32,
    /// Инерция: брошенное перетаскиванием окно (таймлайн, полоса кадров,
    /// графики) продолжает движение с затуханием. `false` — окно встаёт
    /// при отпускании (прежнее поведение).
    pub fling: bool,
    /// Постоянная затухания броска, мс: весь путь броска — скорость
    /// отпускания × это время.
    pub fling_decay_ms: f32,
    /// Перетаскивание по полосе кадров (по умолчанию сдвиг; прежнее «выбор
    /// диапазона» — [`FrameBarDrag::Select`]).
    pub frame_bar_drag: FrameBarDrag,
    /// Выделение диапазона времени: Shift+перетаскивание по дорожкам и
    /// перетаскивание по линейке выделяют диапазон (длительность, зоны,
    /// кадры; статистика, флейм и дерево по нему). `false` — оба жеста
    /// сдвигают окно (прежнее поведение); выделение — только
    /// [`crate::ProfState::set_selection`].
    pub range_select: bool,
    /// Масштаб рамкой: перетаскивание средней кнопкой и Ctrl+перетаскивание
    /// по таймлайну показывают отмеченный диапазон (как в Tracy). `false` —
    /// оба жеста сдвигают окно (прежнее поведение).
    pub zoom_box: bool,
    /// Подписи линейки (по умолчанию [`RulerMode::FromStart`]; прежние
    /// смещения — [`RulerMode::Offsets`]). Меню линейки (правый клик)
    /// меняет режим панели ([`crate::ProfState::set_ruler_mode`]).
    pub ruler_mode: RulerMode,
    /// Сдвиг стенных часов линейки от UTC, минуты (`0` — UTC;
    /// `-1440..=1440`).
    pub wall_clock_utc_offset_min: i32,
    /// История окон (Alt+←/→, кнопки ◀ ▶): шаги колеса, сдвига и клавиш
    /// W/S/A/D/стрелок, идущие чаще, чем раз в столько мс, копятся в одну
    /// запись («назад» — к виду до серии шагов). `0` — шаги камеры в
    /// историю не пишутся, только переходы (прежнее поведение).
    pub coalesce_history_ms: f32,
    /// Плотность строк таймлайна (по умолчанию [`Density::Normal`] — поля
    /// размеров как заданы). Меню пустого места таймлайна меняет плотность
    /// панели ([`crate::ProfState::set_density`]).
    pub density: Density,
    /// Длительность в подписи зоны, когда помещается целиком после имени
    /// («имя  1.23 ms», как в Tracy и Perfetto); иначе — только имя (с
    /// многоточием). `false` — только имя (прежнее поведение).
    pub zone_duration_labels: bool,
    /// Анимация высоты дорожек (свернуть / развернуть, новая глубина
    /// вложенности): дорожки ниже доезжают плавно за столько мс; кадры
    /// просятся, только пока анимация идёт. `0` или `animate == false` —
    /// сразу (прежнее поведение).
    pub lane_anim_ms: f32,
    /// Перетаскивание заголовка дорожки меняет порядок дорожек (в своей
    /// группе: закреплённые / остальные). По умолчанию выключено —
    /// перетаскивание по заголовку сдвигает окно, как по дорожке; порядок
    /// меняют и кнопки ▲ ▼ меню «Потоки» ([`crate::ProfState::move_lane`]).
    pub lane_drag: bool,
    /// Колесо над заголовком дорожки листает дорожки по вертикали при
    /// любой схеме колеса (как над полосой прокрутки). `false` — над
    /// заголовком колесо делает то же, что над дорожками (прежнее
    /// поведение).
    pub header_wheel_scrolls: bool,
    /// Ручки окна таймлайна на полосе кадров: перетаскивание края рамки
    /// окна у верха полосы (ушко) меняет начало или конец окна. `false` —
    /// перетаскивание там сдвигает полосу, как везде (прежнее поведение).
    pub frame_bar_handles: bool,
    /// Сглаженное следование за хвостом: порция данных не сдвигает окно
    /// скачком, окно догоняет хвост экспоненциально с этой постоянной
    /// времени, мс. Кадры просятся, пока окно догоняет, — при записи это
    /// кадры сверх событий данных (до частоты экрана), поэтому по умолчанию
    /// `0` — окно встаёт к хвосту с каждой порцией (прежнее поведение).
    pub follow_smooth_ms: f32,
}

impl Default for ProfConfig {
    fn default() -> Self {
        Self {
            row_h: 18.0,
            lane_header_h: 20.0,
            lane_gap: 4.0,
            plot_h: 44.0,
            ruler_h: 22.0,
            frame_bar_h: 56.0,
            minimap_h: 26.0,
            timeline_fraction: 0.6,
            lod_px: 2.0,
            min_label_px: 28.0,
            min_tick_px: 80.0,
            min_span_ns: 100.0,
            max_span_ns: 3.6e12,
            default_span_ns: 100e6,
            wheel_mode: WheelMode::Zoom,
            wheel_zoom_speed: 0.004,
            key_zoom_rate: 3.0,
            key_pan_rate: 1.0,
            repaint_fps: 30.0,
            idle_after_ms: 1000.0,
            idle_repaint_ms: 250.0,
            stats_throttle_ms: 150.0,
            analysis_refresh_ms: 2000.0,
            frame_budget_ms: 1000.0 / 60.0,
            frame_bar_px: 3.0,
            show_plots: true,
            show_messages: true,
            show_memory: true,
            memory_h: 52.0,
            live: true,
            poll_repaint: true,
            max_label_cache: 4096,
            own_viewport: false,
            live_hold_on_hover: true,
            detach_on_select: true,
            frame_bar_scale: FrameBarScale::Budget(2.0),
            plot_scale: PlotScale::Window,
            fit_on_open: true,
            axis_shrink_ms: 2000.0,
            animate: true,
            zoom_anim_ms: 70.0,
            fit_anim_ms: 250.0,
            fling: true,
            fling_decay_ms: 250.0,
            frame_bar_drag: FrameBarDrag::Pan,
            range_select: true,
            zoom_box: true,
            ruler_mode: RulerMode::FromStart,
            wall_clock_utc_offset_min: 0,
            coalesce_history_ms: 400.0,
            density: Density::Normal,
            zone_duration_labels: true,
            lane_anim_ms: 120.0,
            lane_drag: false,
            header_wheel_scrolls: true,
            frame_bar_handles: true,
            follow_smooth_ms: 0.0,
        }
    }
}

impl ProfConfig {
    /// Копия с санитизированными полями: `NaN`/`±∞`/`0`/отрицательные —
    /// умолчания, доли и скорости зажаты в разумные пределы,
    /// `min_span_ns ≤ default_span_ns ≤ max_span_ns`.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let d = Self::default();
        let min_span = clamp_or(self.min_span_ns, 1.0, 1e15, d.min_span_ns);
        let max_span = clamp_or(self.max_span_ns, 1.0, 1e15, d.max_span_ns);
        let (min_span, max_span) = if min_span <= max_span {
            (min_span, max_span)
        } else {
            (max_span, min_span)
        };
        let default_span =
            positive_or(self.default_span_ns, d.default_span_ns).clamp(min_span, max_span);
        Self {
            row_h: clamp_or(self.row_h, 4.0, 200.0, d.row_h),
            lane_header_h: clamp_or(self.lane_header_h, 8.0, 200.0, d.lane_header_h),
            lane_gap: clamp_or(self.lane_gap, 0.0, 100.0, d.lane_gap),
            plot_h: clamp_or(self.plot_h, 8.0, 1000.0, d.plot_h),
            ruler_h: clamp_or(self.ruler_h, 8.0, 200.0, d.ruler_h),
            frame_bar_h: clamp_or(self.frame_bar_h, 0.0, 1000.0, d.frame_bar_h),
            minimap_h: clamp_or(self.minimap_h, 0.0, 1000.0, d.minimap_h),
            timeline_fraction: clamp_or(self.timeline_fraction, 0.1, 0.95, d.timeline_fraction),
            lod_px: clamp_or(self.lod_px, 0.25, 64.0, d.lod_px),
            min_label_px: clamp_or(self.min_label_px, 4.0, 10_000.0, d.min_label_px),
            min_tick_px: clamp_or(self.min_tick_px, 16.0, 10_000.0, d.min_tick_px),
            min_span_ns: min_span,
            max_span_ns: max_span,
            default_span_ns: default_span,
            wheel_mode: self.wheel_mode,
            wheel_zoom_speed: clamp_or(self.wheel_zoom_speed, 1e-5, 1.0, d.wheel_zoom_speed),
            key_zoom_rate: clamp_or(self.key_zoom_rate, 0.01, 100.0, d.key_zoom_rate),
            key_pan_rate: clamp_or(self.key_pan_rate, 0.01, 100.0, d.key_pan_rate),
            repaint_fps: clamp_or(self.repaint_fps, 0.5, 240.0, d.repaint_fps),
            idle_after_ms: clamp_or(self.idle_after_ms, 0.0, 3.6e6, d.idle_after_ms),
            idle_repaint_ms: clamp_or(self.idle_repaint_ms, 1.0, 3.6e6, d.idle_repaint_ms),
            stats_throttle_ms: clamp_or(self.stats_throttle_ms, 0.0, 60_000.0, d.stats_throttle_ms),
            analysis_refresh_ms: clamp_or(
                self.analysis_refresh_ms,
                100.0,
                3_600_000.0,
                d.analysis_refresh_ms,
            ),
            frame_budget_ms: clamp_or(self.frame_budget_ms, 0.001, 1e6, d.frame_budget_ms),
            frame_bar_px: clamp_or(self.frame_bar_px, 1.0, 100.0, d.frame_bar_px),
            show_plots: self.show_plots,
            show_messages: self.show_messages,
            show_memory: self.show_memory,
            memory_h: clamp_or(self.memory_h, 8.0, 1000.0, d.memory_h),
            live: self.live,
            poll_repaint: self.poll_repaint,
            max_label_cache: self.max_label_cache.clamp(16, 1 << 20),
            own_viewport: self.own_viewport,
            live_hold_on_hover: self.live_hold_on_hover,
            detach_on_select: self.detach_on_select,
            frame_bar_scale: match self.frame_bar_scale {
                FrameBarScale::Budget(k) => FrameBarScale::Budget(clamp_or(k, 1.0, 100.0, 2.0)),
                FrameBarScale::Auto => FrameBarScale::Auto,
            },
            plot_scale: match self.plot_scale {
                PlotScale::Fixed(lo, hi) if lo.is_finite() && hi.is_finite() && lo < hi => {
                    PlotScale::Fixed(lo, hi)
                }
                PlotScale::Fixed(..) => d.plot_scale,
                other => other,
            },
            fit_on_open: self.fit_on_open,
            axis_shrink_ms: clamp_or(self.axis_shrink_ms, 0.0, 3_600_000.0, d.axis_shrink_ms),
            animate: self.animate,
            zoom_anim_ms: clamp_or(self.zoom_anim_ms, 0.0, 5_000.0, d.zoom_anim_ms),
            fit_anim_ms: clamp_or(self.fit_anim_ms, 0.0, 5_000.0, d.fit_anim_ms),
            fling: self.fling,
            fling_decay_ms: clamp_or(self.fling_decay_ms, 10.0, 10_000.0, d.fling_decay_ms),
            frame_bar_drag: self.frame_bar_drag,
            range_select: self.range_select,
            zoom_box: self.zoom_box,
            ruler_mode: self.ruler_mode,
            wall_clock_utc_offset_min: self.wall_clock_utc_offset_min.clamp(-1440, 1440),
            coalesce_history_ms: clamp_or(
                self.coalesce_history_ms,
                0.0,
                60_000.0,
                d.coalesce_history_ms,
            ),
            density: self.density,
            zone_duration_labels: self.zone_duration_labels,
            lane_anim_ms: clamp_or(self.lane_anim_ms, 0.0, 5_000.0, d.lane_anim_ms),
            lane_drag: self.lane_drag,
            header_wheel_scrolls: self.header_wheel_scrolls,
            frame_bar_handles: self.frame_bar_handles,
            follow_smooth_ms: clamp_or(self.follow_smooth_ms, 0.0, 5_000.0, d.follow_smooth_ms),
        }
        .with_density()
    }

    /// Размеры плотности [`ProfConfig::density`] (после санитизации).
    fn with_density(self) -> Self {
        self.density.apply(&self)
    }

    /// Период перерисовки при записи, с.
    #[must_use]
    pub fn repaint_interval_secs(&self) -> f64 {
        1.0 / f64::from(self.repaint_fps)
    }
}
