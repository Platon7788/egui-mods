//! Состояние панели, которым владеет потребитель: окно времени,
//! выделение, поиск с маской колсайтов, порядок и флаги дорожек, кэши и
//! переиспользуемые буферы.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{Galley, Mesh};
use egui::{Color32, FontId, Rect};
use egui_mods_core::color::{best_ink, mix_toward};
use egui_mods_core::history::NavigationHistory;
use prof_core::{Capture, FrameSet, Location, LocationId, TimeRange, ZoneRef};

use crate::calltree::TreeView;
use crate::camera::{AxisCamera, CamParams};
use crate::config::{Density, PlotScale, ProfConfig, RulerMode};
use crate::events::{LiveView, ProfView, TimeFlag, ViewScope};
use crate::flame::FlameView;
use crate::framebar::FrameBar;
use crate::location_colors::LocationColors;
use crate::messages::MsgView;
use crate::minimap::Minimap;
use crate::range_jobs::{MatchKey, RangeJobs};
use crate::stats::StatsView;
use crate::theme::ProfTheme;
use crate::timeline::TimelineCache;

/// Допуск будильников троттлинга, с: таймер ОС может разбудить чуть раньше
/// срока (`request_repaint_after` в egui 0.37 срок не сдвигает).
pub(crate) const WAKE_SLACK: f64 = 0.002;

/// Флаги дорожки потока. Порядок дорожек — порядок появления потоков
/// (стабилен: поток, ушедший в простой, не перескакивает), закреплённые —
/// сверху.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LanePrefs {
    /// Поток.
    pub thread_id: u32,
    /// Свёрнута: виден только заголовок.
    pub collapsed: bool,
    /// Скрыта (вернуть — меню «Потоки»).
    pub hidden: bool,
    /// Закреплена сверху.
    pub pinned: bool,
}

/// Счётчики последнего кадра — для тестов и отладки производительности.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugStats {
    /// Зон, просмотренных таймлайном за кадр (с LOD — порядка
    /// «пиксели × глубины», а не число зон в окне).
    pub visited_zones: usize,
    /// Шагов обхода полосы ожиданий блокировок за кадр (двоичных поисков
    /// по индексу ожиданий потока; порядка `ширина / lod_px` на дорожку,
    /// а не число ожиданий в окне).
    pub lock_wait_steps: usize,
    /// Корзин огибающей, запрошенных дорожками памяти за кадр (по одной
    /// на пиксель ширины на дорожку — `O(пикселей)`, а не число событий
    /// памяти в окне).
    pub mem_buckets: usize,
    /// Корзин огибающей, отданных дорожками графиков и счётчиков за кадр
    /// (`Series::envelope_into`: не больше ширины + 3 на дорожку —
    /// `O(пикселей)`, а не число точек в окне).
    pub plot_buckets: usize,
    /// Подписей зон с длительностью за кадр («имя · 1.23 ms»).
    pub duration_labels: usize,
    /// Дорожек, чья высота анимируется в этом кадре (свернуть /
    /// развернуть, новая глубина); `0` — анимации нет.
    pub lanes_animating: usize,
    /// Нарисовано отдельных зон.
    pub bars: usize,
    /// Нарисовано слитых пачек.
    pub merged_runs: usize,
    /// Из них погашено поиском.
    pub dimmed_bars: usize,
    /// Подписей зон, разложенных заново (промахи кэша галлей).
    pub label_layouts: usize,
    /// Пересчётов статистики за всё время.
    pub stats_rebuilds: u64,
    /// Перестроек дерева вызовов.
    pub tree_rebuilds: u64,
    /// Перестроек флейм-графа.
    pub flame_rebuilds: u64,
    /// Пересборок журнала сообщений.
    pub message_rebuilds: u64,
    /// Пересчётов миникарты.
    pub minimap_rebuilds: u64,
    /// Пересчётов столбцов полосы кадров.
    pub frame_bar_rebuilds: u64,
    /// Ячеек, отданных списком выделений вида «Память» за кадр (по
    /// видимым строкам — `O(видимых строк × колонок)`, а не число
    /// выделений).
    pub mem_list_cells: usize,
    /// Верх шкалы первой нарисованной дорожки памяти за кадр, байт (0 —
    /// дорожек памяти нет). Шкала устойчивая: пан на пиксель её не
    /// меняет.
    pub mem_scale: u64,
    /// Верх шкалы полосы кадров за кадр, нс (0 — полосы нет).
    pub frame_bar_scale_ns: u64,
}

/// Цвета видимого колсайта; строка hay нужна только отдельному test oracle.
#[derive(Clone, Debug)]
pub(crate) struct LocInfo {
    pub color: Color32,
    pub dim: Color32,
    pub ink: Color32,
    pub dim_ink: Color32,
    /// Имя и категория в нижнем регистре.
    #[cfg(test)]
    pub hay: String,
}

/// Всё, от чего зависят цвета колсайтов.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct ColorKey {
    sat: u32,
    light: u32,
    jitter: u32,
    dim: u32,
    unknown: Color32,
    lane_bg: Color32,
    on_light: Color32,
    on_dark: Color32,
}

impl ColorKey {
    fn of(t: &ProfTheme) -> Self {
        Self {
            sat: t.bar_saturation.to_bits(),
            light: t.bar_lightness.to_bits(),
            jitter: t.bar_lightness_jitter.to_bits(),
            dim: t.search_dim.to_bits(),
            unknown: t.bar_unknown,
            lane_bg: t.lane_bg,
            on_light: t.text_on_light,
            on_dark: t.text_on_dark,
        }
    }
}

/// Кэш подписей (галлей) по `(колсайт, ведро ширины)`. Сбрасывается при
/// пересоздании атласа глифов, смене шрифта или масштаба.
#[derive(Debug, Default)]
pub(crate) struct LabelCache {
    pub map: HashMap<(u32, u16), Arc<Galley>>,
    pub font: Option<FontId>,
    pub ppp: f32,
    pub atlas_size: [usize; 2],
    pub atlas_fill: f32,
}

impl LabelCache {
    /// Проверить, что закэшированные галлеи ещё валидны: атлас не
    /// пересоздан (его заполнение только растёт между пересозданиями),
    /// шрифт и масштаб те же. Без аллокаций. `true` — кэш сброшен.
    pub fn validate(&mut self, painter: &egui::Painter, font: &FontId, max: usize) -> bool {
        let ppp = painter.pixels_per_point();
        let (size, fill) =
            painter.fonts(|f| (f.font_image_resolution(), f.font_atlas_fill_ratio()));
        let stale = self.font.as_ref() != Some(font)
            || self.ppp.to_bits() != ppp.to_bits()
            || self.atlas_size != size
            || fill + 1e-6 < self.atlas_fill
            || self.map.len() > max;
        if stale {
            self.map.clear();
            self.font = Some(font.clone());
            self.ppp = ppp;
            self.atlas_size = size;
        }
        self.atlas_fill = fill;
        stale
    }
}

/// Точка истории окон (Alt+←/→): видимое окно таймлайна.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct ViewWindow {
    pub start_ns: f64,
    pub span_ns: f64,
}

/// Прежняя база сравнения на пути к рабочему потоку.
struct RetiredBaseline {
    _baseline: Option<(Arc<Capture>, String)>,
    #[cfg(test)]
    probe: Option<Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>>,
}

#[cfg(test)]
impl Drop for RetiredBaseline {
    fn drop(&mut self) {
        if let Some(probe) = &self.probe {
            *probe.lock().unwrap() = Some(std::thread::current().id());
        }
    }
}

/// Точный контекст отправленной маски; отправка не подтверждает установку кэша.
#[derive(Clone, Debug)]
struct PendingMaskRequest {
    source: u64,
    definitions: (u64, u64),
    query: Arc<str>,
    id: u64,
}

/// Цель попадания курсора на таймлайне.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Hit {
    /// Одна зона.
    Zone {
        zone: ZoneRef,
        index: usize,
        rect: Rect,
    },
    /// Пачка слитых субпиксельных зон `[from, to)` одной глубины.
    Run {
        thread: u32,
        depth: u16,
        from: usize,
        to: usize,
        t0: u64,
        t1: u64,
        rect: Rect,
    },
    /// Сообщение дорожки.
    Message { reference: prof_core::MessageRef },
    /// Заголовок дорожки.
    LaneHeader { thread: u32 },
    /// Дорожка памяти: момент под курсором.
    Memory {
        row: crate::timeline::MemRow,
        t: u64,
    },
    /// Дорожка графика или счётчика: момент под курсором.
    Plot { series: usize, t: u64 },
    /// Линейка: момент под курсором (флажки, меню линейки).
    Ruler { t: u64 },
    /// Ожидание блокировки (полоса в заголовке дорожки).
    LockWait {
        thread: u32,
        /// Представитель (самое долгое из слитых): экземпляр и начало —
        /// устойчивая ссылка ([`prof_core::LockTrack::find_wait`]).
        key: prof_core::LockKey,
        start_ns: u64,
        /// Сколько ожиданий слито в участок.
        count: u32,
        t0: u64,
        t1: u64,
    },
}

/// Состояние [`crate::prof_workspace`]. Держите его у себя между кадрами — по
/// одному на панель.
pub struct ProfState {
    /// Камера окна времени (f64: плавный масштаб, точность нс до ~104
    /// дней): текущее окно, анимация, бросок, мягкие границы.
    pub(crate) cam: AxisCamera,
    /// Параметры анимации последнего кадра (для API без конфига:
    /// [`Self::zoom_in`], [`Self::go_live`]).
    pub(crate) cam_params: CamParams,
    /// Время прошлого кадра (шаг анимаций), с.
    pub(crate) last_frame_time: Option<f64>,
    /// Шаг анимаций этого кадра, с.
    pub(crate) frame_dt: f64,
    /// «К живому» запрошено: переход к хвосту анимируется со следующего
    /// кадра.
    pub(crate) live_anim: bool,
    /// Сглаженное следование ([`crate::ProfConfig::follow_smooth_ms`]):
    /// отставание окна от хвоста, нс (затухает), и хвост прошлого кадра.
    pub(crate) follow_lag: f64,
    pub(crate) follow_prev_end: Option<f64>,
    /// Сколько секунд держат W/S/A/D (разгон).
    pub(crate) key_hold: f64,
    /// Живой вид: окно следует за хвостом (намерение пользователя;
    /// `false` — [`LiveView::Detached`]).
    pub(crate) follow: bool,
    /// Удержано наведением в этом кадре ([`LiveView::Held`]).
    pub(crate) held: bool,
    /// Удержание наведением взведено: «к живому» при курсоре над видом
    /// его снимает (иначе End под курсором ничего бы не сдвинул), уход
    /// курсора — взводит.
    pub(crate) hold_armed: bool,
    /// Живой вид прошлого кадра — для
    /// [`crate::ProfEvents::live_view_changed`].
    pub(crate) prev_live_view: LiveView,
    /// Поколение данных окна: идёт за поколением захвата, пока окно едет
    /// или данные в нём ещё могут меняться (у хвоста, под удержанием
    /// истории); у стоящего окна в «осевшей» истории стоит — нижние виды
    /// по окну не пересчитываются от записи за его краем.
    pub(crate) window_gen: u64,
    /// Окно целиком вне хранимой истории (плашка).
    pub(crate) evicted: bool,
    /// Длина окна, допустимая сверх предела конфига ([`Self::kept_span`]).
    span_kept: f64,
    pub(crate) window_init: bool,
    pub(crate) paused: bool,

    pub(crate) selected_zone: Option<ZoneRef>,
    pub(crate) selected_location: Option<LocationId>,

    // Поиск: маска по `LocationId::index`, пересчёт при смене строки и
    // дозаполнение для новых колсайтов.
    pub(crate) search: String,
    pub(crate) search_lower: String,
    pub(crate) search_dirty: bool,
    pub(crate) mask: Arc<Vec<bool>>,
    pub(crate) mask_valid: usize,
    pub(crate) mask_rev: u64,
    mask_query: Arc<str>,
    mask_applied_query: Arc<str>,
    mask_source: u64,
    mask_requested: Option<PendingMaskRequest>,
    mask_applied_definitions: Option<(u64, u64)>,
    mask_definitions_sent: Option<(u64, u64)>,
    mask_error: Option<String>,
    mask_invalid: bool,
    mask_cleanup: bool,

    pub(crate) scroll_y: f32,
    pub(crate) lanes: Vec<LanePrefs>,
    pub(crate) lane_index: HashMap<u32, usize>,
    /// Порядок показа дорожек (потоки) — пересобирается на кадр в тот же
    /// буфер.
    pub(crate) order: Vec<u32>,

    pub(crate) view: ProfView,
    pub(crate) frame_set: Option<LocationId>,

    pub(crate) locs: LocationColors,
    pub(crate) locs_key: ColorKey,
    locs_revision: Option<(u64, u64)>,
    pub(crate) last_generation: u64,
    pub(crate) now_time: f64,

    pub(crate) labels: LabelCache,
    pub(crate) timeline: TimelineCache,
    pub(crate) stats: StatsView,
    pub(crate) tree: TreeView,
    pub(crate) flame: FlameView,
    pub(crate) msgs: MsgView,
    pub(crate) jobs: crate::jobs::Jobs,
    pub(crate) budgets: prof_core::insights::Budgets,
    pub(crate) baseline: Option<(std::sync::Arc<Capture>, String)>,
    pub(crate) baseline_version: u64,
    /// Прежние базы, ждущие свободного слота освобождения: их уничтожает
    /// рабочий поток, не поток UI.
    pending_retire: std::collections::VecDeque<Box<dyn std::any::Any + Send>>,
    #[cfg(test)]
    baseline_retire_probe: Option<Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>>,
    pub(crate) insights: crate::insights_view::InsightsView,
    pub(crate) find: crate::find_view::FindView,
    pub(crate) compare: crate::compare_view::CompareView,
    pub(crate) locks: crate::locks_view::LocksView,
    pub(crate) memory: crate::memory_view::MemoryView,
    /// Вид «Стек / Исходник».
    pub(crate) source: crate::source_view::SourceView,
    /// Символизация стеков (`None` — кадры `модуль+смещение`).
    pub(crate) symbols: Option<Arc<crate::symbols::ProfSymbols>>,
    /// Переотображение префиксов путей исходников: `(с, на)`.
    pub(crate) source_map: Vec<(String, String)>,
    /// Версия [`Self::source_map`] (прочитанные исходники — по ней).
    pub(crate) source_map_version: u64,
    /// Показывать служебные кадры профайлера в стеках (по умолчанию —
    /// спрятаны).
    pub(crate) show_internal: bool,
    /// Читать исходники по сетевым путям и устройствам из данных записи.
    pub(crate) allow_remote_sources: bool,
    /// Ошибки фоновых задач по видам.
    job_errors: [Option<String>; crate::jobs::KINDS],
    job_accepted_generation: [Option<u64>; crate::jobs::KINDS],
    pub(crate) frames: FrameBar,
    pub(crate) minimap: Minimap,
    pub(crate) info: String,
    /// Ключ сводки: поколение истории, набор строк (смена языка — новая
    /// сводка), целостность.
    pub(crate) info_key: Option<(u64, usize, prof_core::Integrity)>,
    /// История отсоединена от профайлера ([`crate::ProfPanel::set_visible`]):
    /// пометка в сводке.
    pub(crate) detached: bool,
    /// История этого процесса ([`crate::SourceCapabilities::in_process`]):
    /// счётчики процесса к ней применимы. Ставит рабочее пространство.
    pub(crate) in_process: bool,
    /// В сводке есть ограничения записи — подсказка при наведении.
    pub(crate) info_restricted: bool,

    pub(crate) hover: Option<Hit>,
    pub(crate) menu_target: Option<Hit>,
    pub(crate) debug: DebugStats,
    pub(crate) body_rect: Rect,
    /// Весь таймлайн (линейка и дорожки) последнего кадра — зона
    /// удержания наведением.
    pub(crate) timeline_area: Rect,
    pub(crate) detail_rect: Rect,
    pub(crate) frame_bar_rect: Rect,
    pub(crate) minimap_rect: Rect,
    pub(crate) search_rect: Rect,
    /// История окон: «назад/вперёд» после переходов (Alt+←/→).
    pub(crate) history: NavigationHistory<ViewWindow>,
    /// Нажали «Очистить»: следующий кадр начнётся с [`Self::invalidate`].
    pub(crate) clear_pending: bool,

    // ── Выделение диапазона и навигация ────────────────────────────────
    /// Выделенный диапазон времени.
    pub(crate) selection: Option<TimeRange>,
    /// Выделение прошлого кадра — для
    /// [`crate::ProfEvents::selection_changed`].
    pub(crate) prev_selection: Option<TimeRange>,
    /// Поколение данных выделения (как [`Self::window_gen`] для окна).
    pub(crate) sel_gen: u64,
    /// Жест перетаскивания таймлайна, начатый в этом касании.
    pub(crate) gesture: Option<crate::timeline::Gesture>,
    /// Рамка масштаба `(начало, конец)` во время жеста, нс.
    pub(crate) zoom_box: Option<(f64, f64)>,
    /// Общий курсор времени: момент под указателем (таймлайн, полоса
    /// кадров, миникарта) — считается в начале кадра.
    pub(crate) hover_time: Option<f64>,
    /// Флажки-закладки времени (по возрастанию времени).
    pub(crate) flags: Vec<TimeFlag>,
    /// Номер для подписи следующего флажка.
    pub(crate) flag_seq: u32,
    /// Версия флажков (любая правка) и версия прошлого кадра — для
    /// [`crate::ProfEvents::flags_changed`].
    pub(crate) flags_rev: u64,
    pub(crate) prev_flags_rev: u64,
    /// Время последнего шага камеры пользователем (слияние шагов в одну
    /// запись истории окон).
    pub(crate) last_nav_step: f64,
    /// Окно справки «?» открыто.
    pub(crate) help_open: bool,
    /// Режим подписей линейки, выбранный в меню линейки (`None` — из
    /// конфига).
    pub(crate) ruler_mode: Option<RulerMode>,
    /// Шкала Y дорожек графиков, выбранная в меню дорожки (по индексу
    /// ряда; `None` — из конфига).
    pub(crate) plot_scales: Vec<Option<PlotScale>>,
    /// Плотность строк, выбранная в меню таймлайна (`None` — из конфига).
    pub(crate) density: Option<Density>,
    /// Фильтр по имени в меню «Потоки».
    pub(crate) lanes_filter: String,
    /// Области видов по диапазону.
    pub(crate) flame_scope: ViewScope,
    pub(crate) tree_scope: ViewScope,
    /// Текущее совпадение поиска (обход ▲▼ / F3).
    pub(crate) search_cur: Option<MatchKey>,
    /// Счётчик поиска: `(всего, номер текущего)`.
    pub(crate) search_count: Option<(u64, Option<u64>)>,
    /// Задача счётчика и её ключ `(версия маски, текущее)`.
    pub(crate) search_count_id: u64,
    pub(crate) search_count_error: Option<String>,
    pub(crate) search_count_key: Option<(u64, u64, Vec<u32>, Option<MatchKey>)>,
    pub(crate) search_navigation: crate::search_nav::Navigation,
    /// Прокрутить дорожки к `(поток, глубина)` на следующем кадре.
    pub(crate) scroll_to: Option<(u32, u16)>,
    /// Фоновые расчёты по диапазону (виды по выделению, счётчик поиска).
    pub(crate) range_jobs: RangeJobs,
    /// Сводка выделения: `(диапазон, поколение, зон, кадров)`.
    pub(crate) sel_summary: Option<(TimeRange, u64, usize, usize)>,
}

impl Default for ProfState {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ProfState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfState")
            .field("start_ns", &self.cam.start)
            .field("span_ns", &self.cam.span)
            .field("follow", &self.follow)
            .field("paused", &self.paused)
            .field("selected_zone", &self.selected_zone)
            .field("selected_location", &self.selected_location)
            .field("search", &self.search)
            .field("view", &self.view)
            .field("lanes", &self.lanes)
            .field("debug", &self.debug)
            .finish_non_exhaustive()
    }
}

impl ProfState {
    /// Новое состояние: окно по умолчанию прижато к хвосту.
    #[must_use]
    pub fn new() -> Self {
        Self {
            cam: AxisCamera::new(0.0, ProfConfig::default().default_span_ns),
            cam_params: CamParams::default(),
            last_frame_time: None,
            frame_dt: 0.0,
            live_anim: false,
            follow_lag: 0.0,
            follow_prev_end: None,
            key_hold: 0.0,
            follow: true,
            held: false,
            hold_armed: true,
            prev_live_view: LiveView::Following,
            window_gen: u64::MAX,
            evicted: false,
            span_kept: 0.0,
            window_init: false,
            paused: false,
            selected_zone: None,
            selected_location: None,
            search: String::new(),
            search_lower: String::new(),
            search_dirty: false,
            mask: Arc::new(Vec::new()),
            mask_valid: 0,
            mask_rev: 0,
            mask_query: Arc::from(""),
            mask_applied_query: Arc::from(""),
            mask_source: 0,
            mask_requested: None,
            mask_applied_definitions: None,
            mask_definitions_sent: None,
            mask_error: None,
            mask_invalid: false,
            mask_cleanup: false,
            scroll_y: 0.0,
            lanes: Vec::new(),
            lane_index: HashMap::new(),
            order: Vec::new(),
            view: ProfView::Timeline,
            frame_set: None,
            locs: LocationColors::default(),
            locs_key: ColorKey::default(),
            locs_revision: None,
            last_generation: 0,
            now_time: 0.0,
            labels: LabelCache::default(),
            timeline: TimelineCache::default(),
            stats: StatsView::default(),
            tree: TreeView::default(),
            flame: FlameView::default(),
            msgs: MsgView::default(),
            jobs: crate::jobs::Jobs::default(),
            budgets: prof_core::insights::Budgets::default(),
            baseline: None,
            baseline_version: 0,
            pending_retire: std::collections::VecDeque::new(),
            #[cfg(test)]
            baseline_retire_probe: None,
            insights: crate::insights_view::InsightsView::default(),
            find: crate::find_view::FindView::default(),
            compare: crate::compare_view::CompareView::default(),
            locks: crate::locks_view::LocksView::default(),
            memory: crate::memory_view::MemoryView::default(),
            source: crate::source_view::SourceView::default(),
            symbols: None,
            source_map: Vec::new(),
            source_map_version: 0,
            show_internal: false,
            allow_remote_sources: false,
            job_errors: Default::default(),
            job_accepted_generation: Default::default(),
            frames: FrameBar::default(),
            minimap: Minimap::default(),
            info: String::new(),
            info_key: None,
            detached: false,
            in_process: false,
            info_restricted: false,
            hover: None,
            menu_target: None,
            debug: DebugStats::default(),
            body_rect: Rect::NOTHING,
            timeline_area: Rect::NOTHING,
            detail_rect: Rect::NOTHING,
            frame_bar_rect: Rect::NOTHING,
            minimap_rect: Rect::NOTHING,
            search_rect: Rect::NOTHING,
            history: NavigationHistory::new(64),
            clear_pending: false,
            selection: None,
            prev_selection: None,
            sel_gen: u64::MAX,
            gesture: None,
            zoom_box: None,
            hover_time: None,
            flags: Vec::new(),
            flag_seq: 0,
            flags_rev: 0,
            prev_flags_rev: 0,
            last_nav_step: f64::NEG_INFINITY,
            help_open: false,
            ruler_mode: None,
            plot_scales: Vec::new(),
            density: None,
            lanes_filter: String::new(),
            flame_scope: ViewScope::Window,
            tree_scope: ViewScope::Window,
            search_cur: None,
            search_count: None,
            search_count_id: 0,
            search_count_error: None,
            search_count_key: None,
            search_navigation: Default::default(),
            scroll_to: None,
            range_jobs: RangeJobs::default(),
            sel_summary: None,
        }
    }

    // ── Анализ ──────────────────────────────────────────────────────────

    /// Бюджеты для вида «Выводы» (`prof_core::insights::Budgets`, из TOML
    /// приложения); смена — пересчёт. Те же бюджеты — ничего не делает
    /// (можно звать каждый кадр).
    pub fn set_budgets(&mut self, budgets: prof_core::insights::Budgets) {
        if self.budgets == budgets {
            return;
        }
        self.budgets = budgets;
        self.jobs.cancel(crate::jobs::Kind::Insights);
        self.job_errors[crate::jobs::Kind::Insights as usize] = None;
        self.insights.reset();
        self.job_accepted_generation[crate::jobs::Kind::Insights as usize] = None;
    }

    /// Бюджеты вида «Выводы».
    #[must_use]
    pub fn budgets(&self) -> &prof_core::insights::Budgets {
        &self.budgets
    }

    /// База для вида «Сравнение» и её подпись (`None` — убрать). Файл
    /// приложение загружает по [`crate::ProfEvents::baseline_requested`].
    ///
    /// Заменяет базу и возвращает прежнюю: её уничтожение (последний `Arc`
    /// большой истории) приложение выбирает само — например, отдаёт
    /// фоновому потоку. Панель ([`crate::ProfPanel`], вид «Сравнение»)
    /// освобождает прежнюю базу сама, вне потока UI. Результат сравнения и
    /// его запрос сбрасываются.
    #[must_use]
    pub fn replace_baseline(
        &mut self,
        baseline: Option<(std::sync::Arc<Capture>, String)>,
    ) -> Option<(std::sync::Arc<Capture>, String)> {
        let previous = std::mem::replace(&mut self.baseline, baseline);
        self.baseline_version += 1;
        self.jobs.cancel(crate::jobs::Kind::Compare);
        self.job_errors[crate::jobs::Kind::Compare as usize] = None;
        self.job_accepted_generation[crate::jobs::Kind::Compare as usize] = None;
        self.compare.reset();
        previous
    }

    /// [`Self::replace_baseline`], а прежнюю базу уничтожает рабочий поток
    /// (поток UI на `Drop` большой истории не тратится). Занятый слот
    /// освобождения — база ждёт в очереди и уходит в следующем кадре.
    pub(crate) fn set_baseline_retiring(
        &mut self,
        ctx: &egui::Context,
        baseline: Option<(std::sync::Arc<Capture>, String)>,
    ) {
        let previous = self.replace_baseline(baseline);
        if previous.is_some() {
            self.pending_retire.push_back(Box::new(RetiredBaseline {
                _baseline: previous,
                #[cfg(test)]
                probe: self.baseline_retire_probe.take(),
            }));
        }
        self.flush_retire(ctx);
    }

    /// Перед сбросом состояния (смена сессии): забрать базу и очередь
    /// освобождения, чтобы новое состояние отдало их рабочему потоку.
    pub(crate) fn take_retirements(
        &mut self,
    ) -> std::collections::VecDeque<Box<dyn std::any::Any + Send>> {
        let previous = self.replace_baseline(None);
        let mut queue = std::mem::take(&mut self.pending_retire);
        if previous.is_some() {
            queue.push_back(Box::new(RetiredBaseline {
                _baseline: previous,
                #[cfg(test)]
                probe: self.baseline_retire_probe.take(),
            }));
        }
        queue
    }

    /// Принять очередь освобождения прежнего состояния
    /// ([`Self::take_retirements`]); уходит в рабочий поток с кадрами панели.
    pub(crate) fn adopt_retirements(
        &mut self,
        queue: std::collections::VecDeque<Box<dyn std::any::Any + Send>>,
    ) {
        self.pending_retire.extend(queue);
    }

    /// Отдать ожидающие освобождения рабочему потоку (по одному за раз).
    pub(crate) fn flush_retire(&mut self, ctx: &egui::Context) {
        if let Some(value) = self.pending_retire.pop_front()
            && let Err(value) = self.range_jobs.retire_any(ctx, value)
        {
            self.pending_retire.push_front(value);
        }
    }

    /// Текущая база сравнения.
    #[must_use]
    pub fn baseline(&self) -> Option<&Capture> {
        self.baseline.as_ref().map(|b| &*b.0)
    }

    /// Последний отчёт вида «Выводы».
    #[must_use]
    pub fn insights_report(&self) -> Option<&prof_core::insights::Report> {
        self.insights.report()
    }

    /// Последний результат вида «Найти зону».
    #[must_use]
    pub fn find_result(&self) -> Option<&prof_core::analysis::FindResult> {
        self.find.result()
    }

    /// Последний результат вида «Сравнение».
    #[must_use]
    pub fn compare_diff(&self) -> Option<&prof_core::analysis::CaptureDiff> {
        self.compare.diff()
    }

    /// Ключ выбранного вывода вида «Выводы» (`Insight::key`: переживает
    /// пересчёт с новыми числами).
    #[must_use]
    pub fn selected_insight(&self) -> Option<&prof_core::insights::InsightKey> {
        self.insights.selected()
    }

    /// Выбранная блокировка вида «Блокировки».
    #[must_use]
    pub fn selected_lock(&self) -> Option<prof_core::LockKey> {
        self.locks.selected()
    }

    /// Последняя сводка вида «Блокировки».
    #[must_use]
    pub fn lock_summaries(&self) -> Option<&[prof_core::analysis::LockSummary]> {
        self.locks.report()
    }

    /// Последний отчёт вида «Память».
    #[must_use]
    pub fn memory_report(&self) -> Option<&prof_core::analysis::MemoryReport> {
        self.memory.report()
    }

    /// Раздел вида «Память».
    #[must_use]
    pub fn memory_tab(&self) -> crate::MemoryTab {
        self.memory.tab
    }

    /// Открыть раздел вида «Память».
    pub fn set_memory_tab(&mut self, tab: crate::MemoryTab) {
        self.memory.tab = tab;
    }

    /// Фильтр пула вида «Память» (`None` — все пулы; 0 — общий пул кучи).
    #[must_use]
    pub fn memory_pool(&self) -> Option<u32> {
        self.memory.pool
    }

    /// Задать фильтр пула вида «Память» (пересчёт — на следующем кадре).
    pub fn set_memory_pool(&mut self, pool: Option<u32>) {
        self.memory.pool = pool;
    }

    /// Вид «Память» считает по окну (`true`) или по всей истории.
    #[must_use]
    pub fn memory_window_only(&self) -> bool {
        self.memory.window_only
    }

    /// Область вида «Память»: окно (`true`) или вся история.
    pub fn set_memory_window_only(&mut self, window_only: bool) {
        self.memory.window_only = window_only;
    }

    /// Колсайт, выбранный в разделе «Зоны» вида «Память».
    #[must_use]
    pub fn selected_memory_callsite(&self) -> Option<LocationId> {
        self.memory.selected_site()
    }

    /// Дерево стеков выделений последнего расчёта (раздел «Стеки»).
    #[must_use]
    pub fn memory_stack_tree(&self) -> Option<&prof_core::analysis::StackTree> {
        self.memory.stack_tree()
    }

    /// Строк списка выделений последнего расчёта (раздел «Выделения»).
    #[must_use]
    pub fn memory_alloc_count(&self) -> Option<usize> {
        self.memory.alloc_rows()
    }

    /// Счётчики досчёта отчёта по памяти (полные пересчёты, досчёты,
    /// пройдено событий) — по последнему результату.
    #[must_use]
    pub fn memory_cache_stats(&self) -> prof_core::analysis::MemoryCacheStats {
        self.memory.cache_stats()
    }

    /// Дерево стеков: снизу вверх (иначе сверху вниз).
    pub fn set_memory_stacks_bottom_up(&mut self, bottom_up: bool) {
        self.memory.stacks_bottom_up = bottom_up;
    }

    /// Дерево стеков: только живые на конец окна.
    pub fn set_memory_stacks_live(&mut self, live: bool) {
        self.memory.stacks_live = live;
    }

    /// Список выделений: только живые на конец окна.
    pub fn set_memory_allocs_live(&mut self, live: bool) {
        self.memory.allocs_live = live;
    }

    /// Список выделений: размер не меньше, байт.
    pub fn set_memory_allocs_min_size(&mut self, bytes: u64) {
        self.memory.allocs_min_size = bytes;
    }

    /// Показать стек в дереве стеков вида «Память».
    pub fn show_memory_stack_in_tree(&mut self, stack: u32) {
        self.memory.show_stack_in_tree(stack);
        self.set_view(ProfView::Memory);
    }

    /// Стек выбранной группы утечек вида «Память» (0 — группа без стека).
    #[must_use]
    pub fn selected_memory_leak_stack(&self) -> Option<u32> {
        self.memory.selected_leak_stack()
    }

    /// Показать в виде «Память» группу утечек со стеком `stack` (как
    /// переход по `Evidence::Callstack` из «Выводов»).
    pub fn show_memory_stack(&mut self, stack: u32) {
        self.memory.focus_stack(stack);
        self.set_view(ProfView::Memory);
    }

    // ── Символы и исходники ─────────────────────────────────────────────

    /// Символизация стеков: имена функций, `файл:строка` и встроенные
    /// функции в видах «Память», «Стек / Исходник», подсказках таймлайна,
    /// сообщениях, блокировках, «Выводах». `None` (по умолчанию) — кадры
    /// `модуль+смещение`. Смена — имена запросятся заново (кэши видов
    /// сверяются с экземпляром и поколением символов).
    pub fn set_symbols(&mut self, symbols: Option<Arc<crate::symbols::ProfSymbols>>) {
        let same = match (&self.symbols, &symbols) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.symbols = symbols;
            self.jobs.cancel(crate::jobs::Kind::Hot);
            self.job_errors[crate::jobs::Kind::Hot as usize] = None;
        }
    }

    /// Символизация стеков панели.
    #[must_use]
    pub fn symbols(&self) -> Option<&Arc<crate::symbols::ProfSymbols>> {
        self.symbols.as_ref()
    }

    /// Переотображение префиксов путей исходников для сборок с другой
    /// машины: `(префикс в символах, каталог здесь)` — `C:\agent\build` →
    /// `D:\src`, `/rustc/<hash>` → `…/lib/rustlib/src/rust`. Сравнение —
    /// по границе компонента пути, разделители `\` и `/` равны, на
    /// Windows без регистра. Файл ищется по переотображениям по порядку,
    /// затем как записан.
    pub fn set_source_path_map(&mut self, map: Vec<(String, String)>) {
        if self.source_map != map {
            self.source_map = map;
            self.source_map_version += 1;
        }
    }

    /// Переотображение путей исходников.
    #[must_use]
    pub fn source_path_map(&self) -> &[(String, String)] {
        &self.source_map
    }

    /// Показывать служебные кадры профайлера в стеках — зону, захват
    /// стека, аллокатор учёта памяти (`prof_symbols::is_internal_function`).
    /// По умолчанию `false`: ведущие служебные кадры срезаются во всех
    /// видах (стек, исходник, память, подсказки, копирование стека).
    /// Переключение мгновенное — по уже известным символам, без
    /// пересимволизации.
    pub fn set_show_internal_frames(&mut self, show: bool) {
        self.show_internal = show;
    }

    /// Разрешить чтение исходника по сетевому пути (UNC) или устройству,
    /// записанному в данных (символах) записи. По умолчанию `false`: путь
    /// из чужих данных не открывается — простое открытие вида «Стек /
    /// Исходник» не должно ходить по SMB (утечка NTLM) и ждать недоступный
    /// хост. Переотображение путей
    /// ([`Self::set_source_path_map`]) — выбор пользователя, его сетевые
    /// каталоги читаются всегда.
    pub fn set_allow_remote_sources(&mut self, allow: bool) {
        if self.allow_remote_sources != allow {
            self.allow_remote_sources = allow;
            // Прочитанное с прежним правилом — заново.
            self.source_map_version += 1;
        }
    }

    /// Разрешены ли сетевые пути исходников из данных.
    #[must_use]
    pub fn allow_remote_sources(&self) -> bool {
        self.allow_remote_sources
    }

    /// Показываются ли служебные кадры (см.
    /// [`Self::set_show_internal_frames`]).
    #[must_use]
    pub fn show_internal_frames(&self) -> bool {
        self.show_internal
    }

    /// Показать стек объекта в виде «Стек / Исходник» (вид открывается).
    pub fn show_stack(&mut self, subject: crate::source_view::StackSubject) {
        self.source.set_subject(Some(subject));
        self.set_view(ProfView::Source);
    }

    /// Показать горячие стеки (откуда вызывается колсайт, пишутся
    /// сообщения, ждут блокировку) в виде «Стек / Исходник»; объект,
    /// показанный до этого, остаётся (его группа выделится).
    pub fn show_hot_stacks(&mut self, query: crate::source_view::HotStacksQuery) {
        self.source.set_hot(Some(query));
        self.set_view(ProfView::Source);
    }

    /// Открыть файл исходника на строке `line` (без стека) в виде «Стек /
    /// Исходник» — например, место колсайта [`crate::SourceLink`].
    pub fn show_source(&mut self, file: &str, line: u32) {
        self.source.set_manual(crate::symbols::SourcePos {
            file: file.into(),
            line,
            column: None,
        });
        self.set_view(ProfView::Source);
    }

    /// Объект вида «Стек / Исходник».
    #[must_use]
    pub fn stack_subject(&self) -> Option<crate::source_view::StackSubject> {
        self.source.subject()
    }

    /// Запрос горячих стеков вида «Стек / Исходник».
    #[must_use]
    pub fn hot_stacks_query(&self) -> Option<crate::source_view::HotStacksQuery> {
        self.source.hot_query()
    }

    /// Последний результат горячих стеков.
    #[must_use]
    pub fn hot_stacks(&self) -> Option<&prof_core::analysis::HotStacks> {
        self.source.hot()
    }

    /// Выбранная группа горячих стеков (id стека).
    #[must_use]
    pub fn selected_hot_stack(&self) -> Option<u32> {
        self.source.selected_hot()
    }

    /// Стек, показанный видом «Стек / Исходник» на последнем кадре.
    #[must_use]
    pub fn shown_stack(&self) -> Option<u32> {
        self.source.shown_stack()
    }

    /// Место исходника вида «Стек / Исходник»: файл (как в символах) и
    /// строка.
    #[must_use]
    pub fn source_target(&self) -> Option<(&str, u32)> {
        self.source.target().map(|p| (&*p.file, p.line))
    }

    /// Найденный на диске файл исходника цели (`None` — ещё читается или
    /// не найден).
    #[must_use]
    pub fn source_path(&self) -> Option<&std::path::Path> {
        self.source.source_path(self.source_map_version)
    }

    /// Счётчик строки `line` файла цели вида «Стек / Исходник» (колонка
    /// «Раз»): событий горячих стеков, где есть эта строка, иначе — кадров
    /// показанного стека. Для тестов.
    #[doc(hidden)]
    #[must_use]
    pub fn source_line_hits(&self, line: u32) -> Option<u64> {
        self.source.line_hits(line)
    }

    /// Окно камеры оси графика `(start, span)` и прямоугольник графика
    /// последнего кадра — для тестов: `"frames"` — полоса кадров (номера
    /// кадров), `"churn"` — churn «Памяти» (кадры отчёта), `"sizes"` —
    /// гистограмма размеров (корзины), `"find"` — гистограмма «Найти зону»
    /// (логарифм длительности).
    #[doc(hidden)]
    #[must_use]
    pub fn axis_view(&self, axis: &str) -> Option<((f64, f64), Rect)> {
        match axis {
            "frames" => Some((self.frames.view(), self.frame_bar_rect)),
            "churn" => Some(self.memory.churn_view()),
            "sizes" => Some(self.memory.sizes_view()),
            "find" => Some(self.find.hist_view()),
            _ => None,
        }
    }

    /// Верх устойчивой шкалы Y графика на последнем кадре — для тестов:
    /// `"churn"` (выделений за кадр), `"sizes"` (штук или байт корзины),
    /// `"find"` (экземпляров в столбике). Шкала «красивая» (1-2-5), растёт
    /// сразу, сжимается после `axis_shrink_ms`.
    #[doc(hidden)]
    #[must_use]
    pub fn axis_scale(&self, axis: &str) -> Option<f64> {
        match axis {
            "churn" => Some(self.memory.churn_scale()),
            "sizes" => Some(self.memory.sizes_scale()),
            "find" => Some(self.find.hist_scale()),
            _ => None,
        }
    }

    /// Выбранный диапазон длительностей гистограммы «Найти зону», нс.
    #[doc(hidden)]
    #[must_use]
    pub fn find_duration_range(&self) -> Option<(u64, u64)> {
        self.find.range()
    }

    /// Незавершённый запрос выбранного вида, включая диапазонные расчёты.
    #[must_use]
    pub fn analysis_pending(&self, view: crate::ProfView) -> bool {
        if self.search_mask_pending()
            && matches!(
                view,
                ProfView::Stats
                    | ProfView::Flame
                    | ProfView::CallTree
                    | ProfView::Messages
                    | ProfView::Timeline
                    | ProfView::Memory
                    | ProfView::Locks
            )
        {
            return true;
        }
        match view {
            crate::ProfView::Stats => self.stats.status().0,
            crate::ProfView::Flame => self.flame.status().0,
            crate::ProfView::CallTree => self.tree.status().0,
            crate::ProfView::Messages => self.msgs.pending(&self.search_lower),
            crate::ProfView::Insights => self.jobs.busy(crate::jobs::Kind::Insights),
            crate::ProfView::FindZone => self.jobs.busy(crate::jobs::Kind::Find),
            crate::ProfView::Compare => self.jobs.busy(crate::jobs::Kind::Compare),
            crate::ProfView::Locks => self.jobs.busy(crate::jobs::Kind::Locks),
            crate::ProfView::Memory => self.jobs.busy(crate::jobs::Kind::Memory),
            crate::ProfView::Source => {
                self.jobs.busy(crate::jobs::Kind::Hot) || self.source.source_busy()
            }
            crate::ProfView::Timeline => false,
        }
    }
    /// Терминальная ошибка последнего запроса (старый результат может остаться).
    #[must_use]
    pub fn analysis_error(&self, view: crate::ProfView) -> Option<&str> {
        if matches!(
            view,
            ProfView::Stats
                | ProfView::Flame
                | ProfView::CallTree
                | ProfView::Messages
                | ProfView::Timeline
                | ProfView::Memory
                | ProfView::Locks
        ) && self.mask_error.is_some()
        {
            return self.mask_error.as_deref();
        }
        match view {
            crate::ProfView::Stats => self.stats.status().1,
            crate::ProfView::Flame => self.flame.status().1,
            crate::ProfView::CallTree => self.tree.status().1,
            crate::ProfView::Messages => self.msgs.error(),
            crate::ProfView::Insights => self.job_error(crate::jobs::Kind::Insights),
            crate::ProfView::FindZone => self.job_error(crate::jobs::Kind::Find),
            crate::ProfView::Compare => self.job_error(crate::jobs::Kind::Compare),
            crate::ProfView::Locks => self.job_error(crate::jobs::Kind::Locks),
            crate::ProfView::Memory => self.job_error(crate::jobs::Kind::Memory),
            crate::ProfView::Source => self.job_error(crate::jobs::Kind::Hot),
            crate::ProfView::Timeline => None,
        }
    }
    /// Явно выбранный поток CPU/поискового анализа (`None` — все потоки).
    #[must_use]
    pub fn analysis_thread(&self, view: crate::ProfView) -> Option<u32> {
        match view {
            crate::ProfView::Stats => self.stats.thread,
            crate::ProfView::Flame => self.flame.thread,
            crate::ProfView::CallTree => self.tree.thread,
            crate::ProfView::FindZone => self.find.thread,
            _ => None,
        }
    }

    /// Поток успешно принятого результата CPU/поиска. Внешний `None` —
    /// контекст неизвестен/нет результата; `Some(None)` — все потоки.
    #[must_use]
    pub fn analysis_result_thread(&self, view: crate::ProfView) -> Option<Option<u32>> {
        match view {
            crate::ProfView::Stats => self.stats.result_thread(),
            crate::ProfView::Flame => self.flame.result_thread(),
            crate::ProfView::CallTree => self.tree.result_thread(),
            crate::ProfView::FindZone => self.find.result_thread(),
            _ => None,
        }
    }

    /// Снимок и фактическая область последнего успешного диапазонного вида.
    /// `None` внутри кортежа означает всю историю; внешний `None` — контекст
    /// диапазона неизвестен или результат отсутствует. Для остальных видов
    /// поколение доступно через `analysis_accepted_generation`.
    #[must_use]
    pub fn analysis_result_context(
        &self,
        view: crate::ProfView,
    ) -> Option<(u64, Option<TimeRange>)> {
        match view {
            crate::ProfView::Stats => self.stats.status().2,
            crate::ProfView::Flame => self.flame.status().2,
            crate::ProfView::CallTree => self.tree.status().2,
            crate::ProfView::Messages => self.msgs.context(),
            _ => None,
        }
    }

    /// Поколение снимка последнего успешно принятого анализа. Отсутствие
    /// поколения означает отсутствие известного принятого результата, а не всю историю.
    #[must_use]
    pub fn analysis_accepted_generation(&self, view: crate::ProfView) -> Option<u64> {
        if let Some((generation, _)) = self.analysis_result_context(view) {
            return Some(generation);
        }
        use crate::jobs::Kind;
        let kind = match view {
            crate::ProfView::Insights => Kind::Insights,
            crate::ProfView::FindZone => Kind::Find,
            crate::ProfView::Compare => Kind::Compare,
            crate::ProfView::Locks => Kind::Locks,
            crate::ProfView::Memory => Kind::Memory,
            crate::ProfView::Source => Kind::Hot,
            _ => return None,
        };
        self.job_accepted_generation[kind as usize]
    }

    /// Актуальность принятого результата по данным его области, а не глобальному
    /// поколению: новые зоны за замершим окном и зоны без сообщений не делают его старым.
    #[must_use]
    pub fn analysis_result_stale(&self, view: crate::ProfView, cap: &Capture) -> bool {
        if (self.search_mask_pending() || self.mask_error.is_some())
            && matches!(
                view,
                crate::ProfView::Stats
                    | crate::ProfView::Flame
                    | crate::ProfView::CallTree
                    | crate::ProfView::Messages
                    | crate::ProfView::Timeline
                    | crate::ProfView::Memory
                    | crate::ProfView::Locks
            )
        {
            return true;
        }
        match view {
            crate::ProfView::Stats => self.stats.stale(self, cap),
            crate::ProfView::Flame => self.flame.stale(self, cap),
            crate::ProfView::CallTree => self.tree.stale(self, cap),
            crate::ProfView::Messages => self.msgs.stale(cap, &self.search_lower),
            crate::ProfView::FindZone if self.find.metadata_stale(cap) => true,
            _ => self
                .analysis_accepted_generation(view)
                .is_some_and(|generation| {
                    generation != cap.generation()
                        || self.analysis_pending(view)
                        || self.analysis_error(view).is_some()
                }),
        }
    }

    /// Фоновые расчёты ещё идут (тесты, индикаторы приложения).
    #[must_use]
    pub fn analysis_busy(&self) -> bool {
        self.jobs.any_busy() || self.source.source_busy() || self.range_jobs.any_busy()
    }

    /// Фоновые расчёты всё закончили, включая пробуждение UI по последнему
    /// результату. Для headless-тестов приложений: после этого и ещё одного
    /// кадра новых кадров панель не просит.
    #[must_use]
    pub fn analysis_quiescent(&self) -> bool {
        self.jobs.quiescent() && self.source.source_quiescent() && self.range_jobs.quiescent()
    }

    /// «Найти зону» — искать выделенный колсайт (а не по имени).
    pub(crate) fn find_by_selection(&mut self) {
        self.find.by_selection();
    }

    /// Отправить фоновую задачу вида: прежняя ошибка вида снимается —
    /// шапка показывает «вычисление», а не ошибку прошлых параметров.
    pub(crate) fn submit_job(
        &mut self,
        ctx: &egui::Context,
        cap: &Capture,
        request: crate::jobs::Request,
    ) {
        self.job_errors[request.kind() as usize] = None;
        self.jobs.submit(ctx, cap, request);
        // Шапку вида этого кадра уже нарисовали по прежнему состоянию:
        // один кадр — показать «вычисление» вместо старой сводки/ошибки
        // (дальше кадров нет до готового результата).
        ctx.request_repaint();
    }

    /// Принять готовые фоновые расчёты (зовётся в начале кадра).
    pub(crate) fn poll_jobs(&mut self) {
        let now = self.now_time;
        self.range_jobs.poll();
        if let Some(output) = self
            .range_jobs
            .take(crate::range_jobs::Slot::Search, self.search_count_id)
        {
            match output {
                crate::range_jobs::Output::Search { total, before } => {
                    // Номер относится к совпадению, выбранному при отправке.
                    let ordinal = match &self.search_count_key {
                        Some((_, _, _, k)) if *k == self.search_cur => {
                            self.search_cur.map(|_| before + 1)
                        }
                        _ => None,
                    };
                    self.search_count = Some((total, ordinal));
                    self.search_count_error = None;
                }
                crate::range_jobs::Output::Failed(error) => self.search_count_error = Some(error),
                _ => unreachable!("слот счётчика поиска"),
            }
        }
        self.source.poll_sources();
        let mut done = Vec::new();
        self.jobs.poll(|d| done.push(d));
        for d in done {
            use crate::jobs::{Kind, Output};
            // Успех снимает прежнюю ошибку вида, паника — ставит.
            let (kind, error) = match d.output {
                Output::Insights(r) => {
                    self.insights.accept(r, d.generation, d.took, now);
                    (Kind::Insights, None)
                }
                Output::Find(r) => {
                    self.find.accept(r, d.took);
                    (Kind::Find, None)
                }
                Output::Compare(r) => {
                    self.compare.accept(r, d.took);
                    (Kind::Compare, None)
                }
                Output::Locks(r) => {
                    self.locks.accept(r, d.took);
                    (Kind::Locks, None)
                }
                Output::Memory(r) => {
                    self.memory.accept(r, d.took);
                    (Kind::Memory, None)
                }
                Output::Hot(r) => {
                    self.source.accept_hot(r, d.took);
                    (Kind::Hot, None)
                }
                Output::Failed(kind, msg) => (kind, Some(msg)),
            };
            if error.is_none() {
                self.job_accepted_generation[kind as usize] = Some(d.generation);
            }
            self.job_errors[kind as usize] = error;
        }
    }

    // ── Окно ────────────────────────────────────────────────────────────

    /// Видимое окно `[start, end)` в нс оси захвата (округлено наружу).
    /// Во время анимации камеры ([`Self::is_animating`]) — промежуточное
    /// окно этого кадра; куда оно придёт — [`Self::window_target`].
    #[must_use]
    pub fn window(&self) -> TimeRange {
        range_of(self.cam.start, self.cam.span)
    }

    /// Окно, к которому идёт анимация камеры (без анимации — текущее
    /// [`Self::window`]).
    #[must_use]
    pub fn window_target(&self) -> TimeRange {
        let (s, l) = self.cam.goal();
        range_of(s, l)
    }

    /// Начало окна и его длина, нс (без округления; во время анимации —
    /// промежуточные).
    #[must_use]
    pub fn window_f64(&self) -> (f64, f64) {
        (self.cam.start, self.cam.span)
    }

    /// Показать окно `range` сразу, без анимации (отцепляет от хвоста —
    /// [`LiveView::Detached`]). Пределы масштаба применятся на следующем
    /// кадре.
    pub fn set_window(&mut self, range: TimeRange) {
        self.cam
            .set(range.start_ns as f64, (range.len() as f64).max(1.0));
        self.follow = false;
        self.live_anim = false;
        self.window_init = true;
    }

    /// Показать окно `range` анимированным переходом
    /// ([`crate::ProfConfig::animate`], [`crate::ProfConfig::fit_anim_ms`]);
    /// прежнее окно уходит в историю (Alt+←). Отцепляет от хвоста.
    pub fn set_window_animated(&mut self, range: TimeRange) {
        if self.window_init {
            self.remember();
        }
        let p = self.cam_params;
        let animate = self.window_init;
        self.cam.fit_exact(
            range.start_ns as f64,
            (range.len() as f64).max(1.0),
            animate,
            &p,
        );
        self.detach();
        self.window_init = true;
    }

    /// Приблизить окно в 1.5 раза вокруг его середины (анимированно;
    /// кнопка «+» панели). Отцепляет от хвоста.
    pub fn zoom_in(&mut self) {
        self.zoom_center(1.0 / ZOOM_STEP);
    }

    /// Отдалить окно в 1.5 раза вокруг его середины (анимированно; кнопка
    /// «−» панели). Отцепляет от хвоста.
    pub fn zoom_out(&mut self) {
        self.zoom_center(ZOOM_STEP);
    }

    fn zoom_center(&mut self, factor: f64) {
        let p = self.cam_params;
        self.cam.zoom_at_frac(factor, 0.5, &p);
        self.detach();
        self.window_init = true;
    }

    /// Задать длину окна `span_ns` (меню длины окна панели): при
    /// следовании за хвостом правый край остаётся у хвоста и следование
    /// не снимается, иначе — вокруг середины окна. Анимированно.
    pub fn set_window_len(&mut self, span_ns: f64) {
        if !span_ns.is_finite() || span_ns <= 0.0 {
            return;
        }
        let p = self.cam_params;
        let factor = span_ns / self.cam.goal().1;
        let frac = if self.follow { 1.0 } else { 0.5 };
        self.cam.zoom_at_frac(factor, frac, &p);
        self.window_init = true;
    }

    /// Камера окна или полосы кадров ещё движется (анимация масштаба,
    /// перехода или бросок) или высота дорожки доезжает до новой
    /// ([`crate::ProfConfig::lane_anim_ms`]). Панель в это время сама
    /// заказывает кадры (`request_repaint`), по окончании — ни одного.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        self.cam.is_animating()
            || self.live_anim
            || self.frames.is_animating()
            || self.debug.lanes_animating > 0
            || self.follow_lag > 0.0
    }

    /// Состояние живого вида на последнем кадре (у загруженного файла
    /// смысла нет: он не растёт).
    #[must_use]
    pub fn live_view(&self) -> LiveView {
        if !self.follow {
            LiveView::Detached
        } else if self.held {
            LiveView::Held
        } else {
            LiveView::Following
        }
    }

    /// К живому: окно — к хвосту записи и едет за ним (со следующего
    /// кадра). Удержание наведением снова взводится, когда курсор уйдёт с
    /// таймлайна и полосы кадров, — иначе окно под курсором не сдвинулось
    /// бы.
    pub fn go_live(&mut self) {
        if !self.follow {
            // Переход к хвосту — анимированный (со следующего кадра).
            self.live_anim = true;
        }
        self.follow = true;
        self.held = false;
        self.hold_armed = false;
    }

    /// Окно целиком вне хранимой истории на последнем кадре (удержание
    /// записи выбросило его данные или окно уведено за край): панель
    /// показывает плашку с «К живому» и «Вся история».
    #[must_use]
    pub fn window_evicted(&self) -> bool {
        self.evicted
    }

    /// Пауза записи: коллектор выбрасывает данные, история замирает,
    /// перерисовки нет (заморозить картинку, не теряя запись, —
    /// [`Self::detach`]). Сам коллектор ставит на паузу
    /// приложение ([`crate::ProfEvents::pause_requested`]) или
    /// [`crate::ProfPanel`].
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Поставить панель на паузу (только вид; коллектор — отдельно).
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Момент под экранной координатой `x` (по прямоугольнику таймлайна
    /// последнего кадра). `None` до первого кадра.
    #[must_use]
    pub fn time_at_x(&self, x: f32) -> Option<f64> {
        let r = self.body_rect;
        (r.is_finite() && r.width() > 0.0)
            .then(|| self.cam.start + f64::from((x - r.left()) / r.width()) * self.cam.span)
    }

    /// Экранная `x` момента `t_ns` (по прямоугольнику последнего кадра).
    #[must_use]
    pub fn x_at_time(&self, t_ns: f64) -> Option<f32> {
        let r = self.body_rect;
        (r.is_finite() && r.width() > 0.0).then(|| {
            r.left() + ((t_ns - self.cam.start) / self.cam.span * f64::from(r.width())) as f32
        })
    }

    /// Прямоугольник дорожек таймлайна (без линейки) последнего кадра.
    #[must_use]
    pub fn timeline_rect(&self) -> Rect {
        self.body_rect
    }

    /// Прямоугольник нижнего вида (статистика, дерево…) последнего кадра;
    /// `Rect::NOTHING`, если открыт только таймлайн.
    #[must_use]
    pub fn detail_rect(&self) -> Rect {
        self.detail_rect
    }

    /// Прямоугольник полосы кадров последнего кадра.
    #[must_use]
    pub fn frame_bar_rect(&self) -> Rect {
        self.frame_bar_rect
    }

    /// Прямоугольник миникарты последнего кадра.
    #[must_use]
    pub fn minimap_rect(&self) -> Rect {
        self.minimap_rect
    }

    /// Прямоугольник поля поиска последнего кадра.
    #[must_use]
    pub fn search_rect(&self) -> Rect {
        self.search_rect
    }

    // ── Выделение ───────────────────────────────────────────────────────

    /// Выделенная зона.
    #[must_use]
    pub fn selected_zone(&self) -> Option<ZoneRef> {
        self.selected_zone
    }

    /// Выделить зону (или снять выделение). Колсайт не меняется.
    pub fn select_zone(&mut self, zone: Option<ZoneRef>) {
        self.selected_zone = zone;
    }

    /// Выделенный колсайт (его зоны подсвечены, строка статистики
    /// выделена).
    #[must_use]
    pub fn selected_location(&self) -> Option<LocationId> {
        self.selected_location
    }

    /// Выделить колсайт (или снять).
    pub fn select_location(&mut self, location: Option<LocationId>) {
        self.selected_location = location;
    }

    /// Зона под курсором на последнем кадре.
    #[must_use]
    pub fn hovered_zone(&self) -> Option<ZoneRef> {
        match self.hover {
            Some(Hit::Zone { zone, .. }) => Some(zone),
            _ => None,
        }
    }

    /// Под курсором пачка слитых зон: их число.
    #[must_use]
    pub fn hovered_run_len(&self) -> Option<usize> {
        match self.hover {
            Some(Hit::Run { from, to, .. }) => Some(to - from),
            _ => None,
        }
    }

    // ── Диапазон времени, флажки, курсор ───────────────────────────────

    /// Выделенный диапазон времени (Shift+перетаскивание по таймлайну,
    /// перетаскивание по линейке): измерение, виды по выделению
    /// ([`ViewScope::Selection`]).
    #[must_use]
    pub fn selection(&self) -> Option<TimeRange> {
        self.selection
    }

    /// Выделить диапазон (`None` или пустой — снять). Окно не меняется.
    pub fn set_selection(&mut self, range: Option<TimeRange>) {
        let range = range.filter(|r| !r.is_empty());
        if self.selection != range {
            self.selection = range;
            self.sel_gen = u64::MAX;
        }
    }

    /// Вписать всю историю в окно — вместе с её последним событием.
    pub(crate) fn fit_history(&mut self, cap: &Capture, cfg: &ProfConfig) {
        let r = cap.time_range();
        self.fit(r.start_ns, r.end_ns, 0.0, cfg);
    }

    /// Вписать выделенный диапазон в окно (анимированно, прежнее окно — в
    /// историю; отцепляет от хвоста). `false` — выделения нет.
    pub fn fit_selection(&mut self) -> bool {
        let Some(r) = self.selection else {
            return false;
        };
        self.fit_raw(r.start_ns, r.end_ns, 0.0);
        true
    }

    /// Момент под указателем (нс оси захвата) на последнем кадре: общий
    /// курсор времени таймлайна, полосы кадров и миникарты. `None` —
    /// указатель не над ними.
    #[must_use]
    pub fn hover_time(&self) -> Option<f64> {
        self.hover_time
    }

    /// Флажки-закладки времени по возрастанию времени (клавиша M, меню
    /// «Флажки»). Живут в состоянии панели; сохранить между запусками —
    /// [`Self::set_flags`] при загрузке и [`crate::ProfEvents::flags_changed`].
    #[must_use]
    pub fn flags(&self) -> &[TimeFlag] {
        &self.flags
    }

    /// Поставить флажок в момент `time_ns` с подписью `label` (пустая —
    /// порядковый номер); возвращает его индекс в [`Self::flags`].
    pub fn add_flag(&mut self, time_ns: u64, label: impl Into<String>) -> usize {
        let mut label = label.into();
        self.flag_seq += 1;
        if label.trim().is_empty() {
            label = self.flag_seq.to_string();
        }
        let i = self.flags.partition_point(|f| f.time_ns <= time_ns);
        self.flags.insert(i, TimeFlag { time_ns, label });
        self.flags_rev += 1;
        i
    }

    /// Удалить флажок `index`.
    pub fn remove_flag(&mut self, index: usize) -> Option<TimeFlag> {
        (index < self.flags.len()).then(|| {
            self.flags_rev += 1;
            self.flags.remove(index)
        })
    }

    /// Заменить все флажки (восстановить сохранённые).
    pub fn set_flags(&mut self, mut flags: Vec<TimeFlag>) {
        flags.sort_by_key(|f| f.time_ns);
        if self.flags != flags {
            self.flags = flags;
            self.flags_rev += 1;
        }
    }

    /// Переименовать флажок `index`.
    pub fn rename_flag(&mut self, index: usize, label: impl Into<String>) {
        if let Some(f) = self.flags.get_mut(index) {
            let label = label.into();
            if f.label != label {
                f.label = label;
                self.flags_rev += 1;
            }
        }
    }

    /// Перейти к флажку `index`: окно (той же длины) — с флажком
    /// посередине, анимированно; прежнее окно — в историю. Отцепляет от
    /// хвоста.
    pub fn go_to_flag(&mut self, index: usize) -> bool {
        let Some(t) = self.flags.get(index).map(|f| f.time_ns) else {
            return false;
        };
        self.center_on(t as f64);
        true
    }

    /// Режим подписей линейки, выбранный в меню линейки (`None` — из
    /// конфига, [`crate::ProfConfig::ruler_mode`]).
    #[must_use]
    pub fn ruler_mode(&self) -> Option<RulerMode> {
        self.ruler_mode
    }

    /// Задать режим подписей линейки панели (`None` — из конфига).
    pub fn set_ruler_mode(&mut self, mode: Option<RulerMode>) {
        self.ruler_mode = mode;
    }

    /// Шкала Y дорожки графика `series` (индекс в `Capture::series`):
    /// выбранная в меню дорожки или [`crate::ProfConfig::plot_scale`].
    #[must_use]
    pub fn plot_scale_of(&self, series: usize, cfg: &ProfConfig) -> PlotScale {
        self.plot_scales
            .get(series)
            .copied()
            .flatten()
            .unwrap_or(cfg.plot_scale)
    }

    /// Задать шкалу Y дорожки графика `series` (`None` — из конфига).
    /// Постоянные границы `Fixed(min, max)` с `min ≥ max` или не конечными
    /// числами не принимаются.
    pub fn set_plot_scale(&mut self, series: usize, scale: Option<PlotScale>) {
        if let Some(PlotScale::Fixed(lo, hi)) = scale
            && !(lo.is_finite() && hi.is_finite() && lo < hi)
        {
            return;
        }
        if self.plot_scales.len() <= series {
            if scale.is_none() {
                return;
            }
            self.plot_scales.resize(series + 1, None);
        }
        self.plot_scales[series] = scale;
    }

    /// Область вида «Найти зону»: окно, выделение
    /// ([`ViewScope::Selection`] — без выделения считается по окну) или
    /// вся история.
    #[must_use]
    pub fn find_scope(&self) -> ViewScope {
        if self.find.in_selection {
            ViewScope::Selection
        } else if self.find.window_only {
            ViewScope::Window
        } else {
            ViewScope::History
        }
    }

    /// Задать область вида «Найти зону» (меню выделения — «Найти зону в
    /// выделении»).
    pub fn set_find_scope(&mut self, scope: ViewScope) {
        self.find.in_selection = scope == ViewScope::Selection;
        self.find.window_only = scope != ViewScope::History;
    }

    /// Гистограмма «Найти зону» по линейной оси длительностей (иначе —
    /// логарифмической, по умолчанию).
    #[must_use]
    pub fn find_hist_linear(&self) -> bool {
        self.find.linear
    }

    /// Переключить ось гистограммы «Найти зону» (лин / лог).
    pub fn set_find_hist_linear(&mut self, linear: bool) {
        self.find.linear = linear;
    }

    /// Плотность строк, выбранная в меню таймлайна (`None` — из
    /// конфига, [`crate::ProfConfig::density`]).
    #[must_use]
    pub fn density(&self) -> Option<Density> {
        self.density
    }

    /// Задать плотность строк панели (`None` — из конфига).
    pub fn set_density(&mut self, density: Option<Density>) {
        self.density = density;
    }

    /// Окно справки по управлению («?») открыто.
    #[must_use]
    pub fn help_open(&self) -> bool {
        self.help_open
    }

    /// Открыть или закрыть окно справки по управлению.
    pub fn set_help_open(&mut self, open: bool) {
        self.help_open = open;
    }

    /// Есть куда идти по истории окон: назад (`back = true`) или вперёд.
    #[must_use]
    pub fn can_navigate(&self, back: bool) -> bool {
        if back {
            self.history.can_back()
        } else {
            self.history.can_forward()
        }
    }

    /// Область таблицы статистики: окно, выделение или вся история.
    #[must_use]
    pub fn stats_scope(&self) -> ViewScope {
        self.stats.scope
    }

    /// Задать область таблицы статистики.
    pub fn set_stats_scope(&mut self, scope: ViewScope) {
        self.stats.scope = scope;
    }

    /// Область флейм-графа: окно или выделение ([`ViewScope::History`] —
    /// как окно).
    #[must_use]
    pub fn flame_scope(&self) -> ViewScope {
        self.flame_scope
    }

    /// Задать область флейм-графа.
    pub fn set_flame_scope(&mut self, scope: ViewScope) {
        self.flame_scope = scope;
    }

    /// Область дерева вызовов: окно или выделение ([`ViewScope::History`]
    /// — как окно).
    #[must_use]
    pub fn tree_scope(&self) -> ViewScope {
        self.tree_scope
    }

    /// Задать область дерева вызовов.
    pub fn set_tree_scope(&mut self, scope: ViewScope) {
        self.tree_scope = scope;
    }

    /// Счётчик поиска: `(номер текущего совпадения, всего)` (номер —
    /// после перехода ▲▼ / F3; считается в фоне). `None` — поиска нет или
    /// Ожидает ли счётчик или переход поиска фонового результата.
    #[must_use]
    pub fn search_pending(&self) -> bool {
        self.search_mask_pending()
            || self.range_jobs.busy(crate::range_jobs::Slot::Search)
            || self.range_jobs.busy(crate::range_jobs::Slot::Navigate)
    }

    /// Повторить неудачный счётчик; повтор перехода выполняется обычным шагом.
    pub fn retry_search_counter(&mut self) {
        self.search_count_key = None;
        self.search_count_error = None;
        if self.mask_error.take().is_some() {
            self.mask_requested = None;
            self.mask_definitions_sent = None;
            self.search_dirty = self.mask_invalid;
        }
    }

    /// Терминальная ошибка поиска; повтор шага либо смена запроса повторяет расчёт.
    #[must_use]
    pub fn search_error(&self) -> Option<&str> {
        self.mask_error.as_deref().or(self
            .search_navigation
            .error
            .as_deref()
            .or(self.search_count_error.as_deref()))
    }

    /// счёт ещё не готов.
    #[must_use]
    pub fn search_counter(&self) -> Option<(Option<u64>, u64)> {
        if self.search_lower.is_empty() {
            return None;
        }
        self.search_count.map(|(total, k)| (k, total))
    }

    /// К следующему (`forward = true`) или предыдущему совпадению поиска
    /// по времени (по кругу): зона выделяется, окно анимированно
    /// показывает её, вид отцепляется от хвоста. `None` — совпадений нет.
    pub fn search_step(&mut self, cap: &Capture, forward: bool) -> Option<ZoneRef> {
        let mut ev = crate::ProfEvents::default();
        crate::search_nav::step(cap, self, &mut ev, forward)
    }

    // ── Поиск ───────────────────────────────────────────────────────────

    /// Строка поиска.
    #[must_use]
    pub fn search(&self) -> &str {
        &self.search
    }

    /// Задать запрошенную строку: панель отправит пересчёт маски в worker.
    /// До принятия результата действует [`Self::applied_search`]; готовность
    /// и ошибку сообщают [`Self::search_mask_pending`] и [`Self::search_error`].
    pub fn set_search(&mut self, needle: &str) {
        if self.search != needle {
            self.search.clear();
            self.search.push_str(needle);
            self.search_dirty = true;
        }
    }

    /// Проходит ли колсайт поиск (пустой поиск — проходят все).
    #[must_use]
    pub fn matches(&self, location: LocationId) -> bool {
        self.search_lower.is_empty()
            || location
                .index()
                .and_then(|i| self.mask.get(i).copied())
                .unwrap_or(false)
    }

    // ── Вид ─────────────────────────────────────────────────────────────

    /// Открытый вид.
    #[must_use]
    pub fn view(&self) -> ProfView {
        self.view
    }

    /// Открыть вид.
    pub fn set_view(&mut self, view: ProfView) {
        self.view = view;
    }

    /// Набор кадров полосы кадров и отметок (`None` — главный,
    /// `Capture::main_frames`).
    #[must_use]
    pub fn frame_set(&self) -> Option<LocationId> {
        self.frame_set
    }

    /// Выбрать набор кадров.
    pub fn set_frame_set(&mut self, set: Option<LocationId>) {
        self.frame_set = set;
    }

    // ── Дорожки ─────────────────────────────────────────────────────────

    /// Потоки в порядке показа на последнем кадре (закреплённые сверху,
    /// скрытые пропущены).
    #[must_use]
    pub fn lane_order(&self) -> &[u32] {
        &self.order
    }

    /// Флаги всех известных дорожек в порядке появления.
    #[must_use]
    pub fn lane_prefs(&self) -> &[LanePrefs] {
        &self.lanes
    }

    fn prefs_mut(&mut self, thread_id: u32) -> &mut LanePrefs {
        let i = match self.lane_index.get(&thread_id) {
            Some(&i) => i,
            None => {
                self.lanes.push(LanePrefs {
                    thread_id,
                    collapsed: false,
                    hidden: false,
                    pinned: false,
                });
                self.lane_index.insert(thread_id, self.lanes.len() - 1);
                self.lanes.len() - 1
            }
        };
        &mut self.lanes[i]
    }

    /// Свернуть/развернуть дорожку.
    pub fn set_lane_collapsed(&mut self, thread_id: u32, collapsed: bool) {
        self.prefs_mut(thread_id).collapsed = collapsed;
    }

    /// Скрыть/показать дорожку.
    pub fn set_lane_hidden(&mut self, thread_id: u32, hidden: bool) {
        self.prefs_mut(thread_id).hidden = hidden;
    }

    /// Закрепить дорожку сверху/открепить.
    pub fn set_lane_pinned(&mut self, thread_id: u32, pinned: bool) {
        self.prefs_mut(thread_id).pinned = pinned;
    }

    /// Свернуть или развернуть все дорожки.
    pub fn set_all_lanes_collapsed(&mut self, collapsed: bool) {
        for p in &mut self.lanes {
            p.collapsed = collapsed;
        }
    }

    /// Сдвинуть дорожку на одно место вверх (`up`) или вниз среди видимых
    /// дорожек своей группы (закреплённые / остальные). `false` — сдвигать
    /// некуда.
    pub fn move_lane(&mut self, thread_id: u32, up: bool) -> bool {
        let Some(p) = self.lane(thread_id) else {
            return false;
        };
        let Some(k) = self.order.iter().position(|&t| t == thread_id) else {
            return false;
        };
        let neighbour = if up {
            k.checked_sub(1).map(|j| self.order[j])
        } else {
            self.order.get(k + 1).copied()
        };
        match neighbour {
            Some(t) if self.lane(t).is_some_and(|q| q.pinned == p.pinned) => {
                self.move_lane_to(thread_id, t, !up)
            }
            _ => false,
        }
    }

    /// Поставить дорожку `thread_id` рядом с дорожкой `target` (после неё
    /// — `after`, иначе перед ней). Закреплённость дорожки не меняется:
    /// порядок показа — закреплённые сверху. `false` — дорожек нет или это
    /// одна дорожка.
    pub fn move_lane_to(&mut self, thread_id: u32, target: u32, after: bool) -> bool {
        if thread_id == target {
            return false;
        }
        let (Some(&from), Some(_)) = (
            self.lane_index.get(&thread_id),
            self.lane_index.get(&target),
        ) else {
            return false;
        };
        let p = self.lanes.remove(from);
        let at = self
            .lanes
            .iter()
            .position(|q| q.thread_id == target)
            .map_or(self.lanes.len(), |i| i + usize::from(after));
        self.lanes.insert(at, p);
        self.lane_index.clear();
        for (i, q) in self.lanes.iter().enumerate() {
            self.lane_index.insert(q.thread_id, i);
        }
        // Порядок показа — сразу (те же видимые дорожки, новый порядок).
        let visible = std::mem::take(&mut self.order);
        for pinned in [true, false] {
            for q in &self.lanes {
                if q.pinned == pinned && visible.contains(&q.thread_id) {
                    self.order.push(q.thread_id);
                }
            }
        }
        true
    }

    /// Флаги дорожки.
    #[must_use]
    pub fn lane(&self, thread_id: u32) -> Option<LanePrefs> {
        self.lane_index.get(&thread_id).map(|&i| self.lanes[i])
    }

    /// Вертикальная прокрутка дорожек, px.
    #[must_use]
    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    /// Экранный верх заголовка дорожки на последнем кадре.
    #[must_use]
    pub fn lane_top(&self, thread_id: u32) -> Option<f32> {
        self.timeline
            .rows
            .iter()
            .find(|r| r.thread == Some(thread_id))
            .map(|r| r.top)
    }

    // ── Отладка ─────────────────────────────────────────────────────────

    /// Счётчики последнего кадра.
    #[must_use]
    pub fn debug(&self) -> &DebugStats {
        &self.debug
    }

    /// Строки статистики, как их показывает таблица (исходный порядок).
    pub fn stats_rows(&self) -> impl ExactSizeIterator<Item = &prof_core::ScopeStats> {
        self.stats.rows.iter().map(|r| &r.stats)
    }

    /// Состояние таблицы статистики (выделение, сортировка).
    #[must_use]
    pub fn stats_table(&self) -> &egui_vtable::TableState {
        &self.stats.table
    }

    /// Забыть все кэши, привязанные к захвату. Вызывайте при подмене
    /// захвата (например, открыли файл вместо живой записи); панель и так
    /// замечает уменьшение `generation` или числа колсайтов.
    pub fn invalidate(&mut self) {
        self.locs.clear();
        self.locs_revision = None;
        self.mask = Arc::new(Vec::new());
        self.mask_valid = 0;
        self.mask_rev += 1;
        self.mask_source = self
            .mask_source
            .checked_add(1)
            .expect("search source epoch overflow");
        self.mask_requested = None;
        self.mask_applied_definitions = None;
        self.mask_definitions_sent = None;
        self.mask_error = None;
        self.mask_cleanup = false;
        self.search_dirty = true;
        self.search_lower.clear();
        self.labels.map.clear();
        self.timeline = TimelineCache::default();
        self.stats.invalidate();
        self.tree.invalidate();
        self.flame.invalidate();
        self.msgs.invalidate();
        self.frames.invalidate();
        self.minimap.invalidate();
        self.info_key = None;
        self.selected_zone = None;
        self.hover = None;
        self.menu_target = None;
        self.last_generation = 0;
        self.window_gen = u64::MAX;
        // Длинное окно — по прежней истории.
        self.span_kept = 0.0;
        // Анализ — по прежнему захвату: задачи, результаты, запросы и
        // выделение прочь (ключи видов — поколение, у другого захвата оно
        // может совпасть); настройки видов (строка и режим поиска,
        // область, группировка, «авто») остаются.
        self.jobs = crate::jobs::Jobs::default();
        self.job_errors = Default::default();
        self.job_accepted_generation = Default::default();
        self.insights.reset();
        self.find.reset();
        self.compare.reset();
        self.locks.reset();
        self.memory.reset();
        self.source.reset();
        // Виды по диапазону и счётчик поиска — по прежнему захвату;
        // выделение и флажки — время, их выбор пользователя остаётся.
        self.range_jobs.reset();
        self.sel_gen = u64::MAX;
        self.sel_summary = None;
        self.search_cur = None;
        self.search_count = None;
        self.search_count_key = None;
        self.search_count_error = None;
        self.search_navigation = Default::default();
        self.gesture = None;
        self.zoom_box = None;
    }

    /// Ошибка последней задачи вида (паника анализа).
    pub(crate) fn job_error(&self, kind: crate::jobs::Kind) -> Option<&str> {
        self.job_errors[kind as usize].as_deref()
    }

    // ── Внутреннее ──────────────────────────────────────────────────────

    /// Подготовка кадра: кэши колсайтов, маска поиска, дорожки, окно.
    pub(crate) fn sync(
        &mut self,
        cap: &Capture,
        cfg: &ProfConfig,
        theme: &ProfTheme,
        time: f64,
        pointer: Option<egui::Pos2>,
    ) {
        self.now_time = time;
        self.frame_dt = self
            .last_frame_time
            .map_or(0.0, |t| (time - t).clamp(0.0, crate::camera::MAX_DT));
        self.last_frame_time = Some(time);
        self.cam_params = CamParams::of(cfg);
        let generation = cap.generation();
        if std::mem::take(&mut self.clear_pending)
            || generation < self.last_generation
            || cap.locations().len() < self.locs.len()
        {
            self.invalidate();
        }
        self.last_generation = generation;
        self.sync_locations(cap, theme);
        self.update_mask();
        self.sync_lanes(cap);
        // Удержание наведением — по прямоугольникам прошлого кадра и
        // курсору этого: окно не сдвигается уже в кадре входа курсора.
        let over = pointer
            .is_some_and(|p| self.timeline_area.contains(p) || self.frame_bar_rect.contains(p));
        if !over {
            self.hold_armed = true;
        }
        self.held = cfg.live && self.follow && over && self.hold_armed;
        self.sync_window(cap, cfg);
        self.sync_window_gen(cap, cfg);
        self.sync_sel_gen(cap);
        self.sync_hover_time(cap, pointer);
        if self
            .selected_zone
            .is_some_and(|z| cap.find(z).is_none() && !cap.is_empty())
        {
            // Зона ушла из истории (удержание) — выделение снимаем.
            self.selected_zone = None;
        }
    }

    fn sync_locations(&mut self, cap: &Capture, theme: &ProfTheme) {
        let revision = cap.locations_revision();
        if self.locs_revision != Some(revision) {
            // Append-only сохраняет уже вычисленные цвета. Но поздний
            // DefCallsite может заменить «?» без изменения длины таблицы.
            if !self
                .locs_revision
                .is_some_and(|old| cap.can_extend_locations_from(old))
            {
                self.locs.clear();
                // Полные и усечённые galley имеют ключ location, не имя.
                // Поздний Def заменяет содержимое того же ключа.
                self.labels.map.clear();
                self.mask_valid = 0;
            }
            self.locs_revision = Some(revision);
        }
        self.locs.set_len(cap.locations().len());
        let key = ColorKey::of(theme);
        if key != self.locs_key {
            // Только уже посещённые цвета, без нормализации/хэширования
            // всех определений. Следующий draw вычислит нужные значения.
            self.locs.clear_colors();
            self.locs_key = key;
        }
    }

    /// Подготовить ограниченный запрос; нормализация всех определений и
    /// поиск по их тексту выполняются исключительно в range-worker.
    pub(crate) fn update_mask(&mut self) {
        if !std::mem::take(&mut self.search_dirty) {
            return;
        }
        self.mask_error = None;
        self.mask_invalid = self.search.len() > crate::range_jobs::search_mask::MAX_QUERY_BYTES;
        if self.mask_invalid {
            self.mask_error = Some(format!(
                "search query exceeds {} UTF-8 bytes",
                crate::range_jobs::search_mask::MAX_QUERY_BYTES
            ));
            self.mask_cleanup = true;
            return;
        }
        let query = self.search.trim();
        if self.mask_query.as_ref() != query {
            self.mask_cleanup |= query.is_empty() && !self.mask_query.is_empty();
            self.mask_query = Arc::from(query);
            self.mask_requested = None;
        }
        if query.is_empty() && !self.search_lower.is_empty() {
            self.accept_search_mask(String::new(), Arc::new(Vec::new()), self.locs_revision);
        }
    }

    fn accept_search_mask(
        &mut self,
        query: String,
        mask: Arc<Vec<bool>>,
        definitions: Option<(u64, u64)>,
    ) {
        self.search_lower = query;
        self.mask_valid = mask.len();
        self.mask = mask;
        self.mask_applied_definitions = definitions;
        self.mask_applied_query = self.mask_query.clone();
        self.mask_rev += 1;
        self.search_cur = None;
        self.search_count = None;
        self.search_count_key = None;
        self.search_count_error = None;
        self.search_navigation = Default::default();
        self.range_jobs.cancel(crate::range_jobs::Slot::Search);
        self.range_jobs.cancel(crate::range_jobs::Slot::Navigate);
    }

    /// Принимать после poll_jobs: completion wake должен принять результат
    /// в том же кадре без ожидания следующего движения мыши.
    pub(crate) fn prepare_search_mask(&mut self, ctx: &egui::Context, cap: &Capture) {
        use crate::range_jobs::{Output, Slot, Task, search_mask};
        self.update_mask();
        if self.mask_cleanup {
            self.mask_cleanup = false;
            let request = search_mask::Request {
                source: self.mask_source,
                revision: cap.locations_revision(),
                locations: None,
                query: Arc::from(""),
            };
            self.range_jobs
                .submit(ctx, cap, Slot::Mask, Task::Mask(request));
            self.mask_definitions_sent = None;
        }
        if self.mask_invalid {
            return;
        }
        let revision = cap.locations_revision();
        if self.mask_query.is_empty() {
            self.mask_applied_query = self.mask_query.clone();
            self.mask_applied_definitions = Some(revision);
            self.mask_requested = None;
            return;
        }
        let same = self.mask_requested.as_ref().is_some_and(|request| {
            request.source == self.mask_source
                && request.definitions == revision
                && Arc::ptr_eq(&request.query, &self.mask_query)
        });
        if !same {
            let locations =
                (self.mask_definitions_sent != Some(revision)).then(|| cap.locations_snapshot());
            let request = search_mask::Request {
                source: self.mask_source,
                revision,
                locations,
                query: self.mask_query.clone(),
            };
            let id = self
                .range_jobs
                .submit(ctx, cap, Slot::Mask, Task::Mask(request));
            self.mask_requested = Some(PendingMaskRequest {
                source: self.mask_source,
                definitions: revision,
                query: self.mask_query.clone(),
                id,
            });
            self.mask_error = None;
        }
        if let Some(request) = self.mask_requested.clone()
            && let Some(output) = self.range_jobs.take(Slot::Mask, request.id)
        {
            match output {
                Output::Mask(result)
                    if result.source == request.source
                        && result.revision == request.definitions
                        && result.revision == revision =>
                {
                    self.mask_definitions_sent = Some(result.revision);
                    self.accept_search_mask(result.query, result.mask, Some(result.revision));
                    self.mask_error = None;
                    ctx.request_repaint();
                }
                Output::Failed(error) => {
                    self.mask_error = Some(error);
                    self.mask_definitions_sent = None;
                }
                Output::Mask(_) => {}
                _ => unreachable!("search mask slot"),
            }
        }
    }

    /// Запрошенная строка/определения ещё не соответствуют принятой маске.
    #[must_use]
    pub fn search_mask_pending(&self) -> bool {
        !self.mask_invalid
            && self.mask_error.is_none()
            && !self.mask_query.is_empty()
            && (self.mask_applied_definitions != self.locs_revision
                || !Arc::ptr_eq(&self.mask_applied_query, &self.mask_query))
    }

    /// Точная готовность принятой маски для текущей строки и определений.
    pub(crate) fn search_mask_ready(&self) -> bool {
        !self.search_dirty
            && !self.mask_invalid
            && self.mask_error.is_none()
            && self.mask_applied_definitions == self.locs_revision
            && Arc::ptr_eq(&self.mask_applied_query, &self.mask_query)
    }

    /// Строка, к которой действительно относится показанная маска.
    #[must_use]
    pub fn applied_search(&self) -> &str {
        &self.search_lower
    }

    pub(crate) fn loc(
        &mut self,
        cap: &Capture,
        theme: &ProfTheme,
        id: LocationId,
    ) -> Option<&LocInfo> {
        self.locs.get(cap, theme, id)
    }

    fn sync_lanes(&mut self, cap: &Capture) {
        for lane in cap.lanes() {
            let _ = self.prefs_mut(lane.thread_id());
        }
        self.order.clear();
        for pinned in [true, false] {
            for p in &self.lanes {
                if p.pinned == pinned && !p.hidden && cap.lane(p.thread_id).is_some() {
                    self.order.push(p.thread_id);
                }
            }
        }
    }

    /// Сглаженное следование: порция данных сдвигает хвост скачком, окно
    /// догоняет его экспоненциально за `follow_smooth_ms` — отставание
    /// копится и затухает, пока камера сама не анимируется (масштаб,
    /// переход). Меньше четверти пикселя — догнало, кадров больше не надо.
    fn smooth_follow(&mut self, end: f64, cfg: &ProfConfig, width: f32) {
        let tau = f64::from(cfg.follow_smooth_ms) / 1000.0;
        if !(cfg.animate && tau > 0.0) || self.cam.is_animating() {
            self.follow_lag = 0.0;
            return;
        }
        let span = self.cam.span.max(1.0);
        if let Some(prev) = self.follow_prev_end {
            let d = end - prev;
            // Скачок больше окна (догонять нечего) — сразу.
            if d > 0.0 && d < span {
                self.follow_lag += d;
            } else if d >= span {
                self.follow_lag = 0.0;
            }
        }
        self.follow_lag *= (-self.frame_dt / tau).exp();
        if self.follow_lag / span * f64::from(width.max(1.0)) < 0.25 {
            self.follow_lag = 0.0;
        }
        self.cam.start -= self.follow_lag;
    }

    fn sync_window(&mut self, cap: &Capture, cfg: &ProfConfig) {
        self.cam.sanitize(cfg.default_span_ns);
        let history = cap.time_range();
        self.cam.bounds =
            (!cap.is_empty()).then_some((history.start_ns as f64, history.end_ns as f64));
        self.span_kept = self.kept_span();
        self.cam
            .set_limits(cfg.min_span_ns, cfg.max_span_ns.max(self.span_kept));
        if !self.window_init {
            self.cam.set(self.cam.start, cfg.default_span_ns);
            if !cap.is_empty() {
                self.window_init = true;
                if !cfg.live {
                    // Файл — вся история, без следования.
                    self.cam.set(history.start_ns as f64, history.len() as f64);
                    self.follow = false;
                }
            }
        }
        if !(self.cam.min_span..=self.cam.max_span).contains(&self.cam.span) {
            let (s, l) = (self.cam.start, self.cam.span);
            self.cam.set(s, l);
        }
        // Шаг анимации и броска — до следования (цель у хвоста обновляется
        // ниже).
        let width = if self.body_rect.is_finite() {
            self.body_rect.width()
        } else {
            1.0
        };
        let p = self.cam_params;
        self.cam.tick(self.frame_dt, width, &p);
        // «К живому» запрошено — переход начинается в этом кадре (или не
        // начинается вовсе: пауза, удержание, пустая история).
        let live_anim = std::mem::take(&mut self.live_anim);
        if self.follow && !self.held && !self.paused && !cap.is_empty() {
            // Окно полуоткрыто: край — на 1 нс позже последнего события,
            // иначе виды по окну его не считают. Событий ещё нет — одни
            // аннотации: показать хотя бы их.
            let end = match cap.last_event_ns() {
                0 => history.end_ns,
                last => last.saturating_add(1),
            } as f64;
            if live_anim && p.animate {
                let span = self.cam.goal().1;
                self.cam.animate_to_end(end, span, &p);
                self.follow_lag = 0.0;
            } else {
                self.cam.follow_end(end);
                self.smooth_follow(end, cfg, width);
            }
            self.follow_prev_end = Some(end);
        } else {
            self.follow_lag = 0.0;
            self.follow_prev_end = None;
        }
        if !self.scroll_y.is_finite() {
            self.scroll_y = 0.0;
        }
    }

    /// Поколение данных окна (см. [`Self::window_gen`]) и плашка «окно
    /// вне истории».
    fn sync_window_gen(&mut self, cap: &Capture, cfg: &ProfConfig) {
        let w = self.window();
        let moving = (self.follow && !self.held && !self.paused) || self.cam.is_animating();
        // Данные окна ещё могут прийти (отстающие потоки; память — до
        // водяного знака `settle_ns`) или уходят удержанием истории.
        // Конец — последнего события: аннотация из будущего данных не
        // завершает.
        let unsettled = cap.last_event_ns() < w.end_ns.saturating_add(cap.settle_ns())
            || cap.start_ns() > w.start_ns;
        if moving || unsettled || self.window_gen == u64::MAX {
            self.window_gen = cap.generation();
        }
        self.evicted = !cap.is_empty()
            && !(cfg.live && self.follow)
            && (w.end_ns <= cap.start_ns() || w.start_ns >= cap.time_range().end_ns);
    }

    /// Поколение данных для ключа вида: по окну (`windowed`) — поколение
    /// данных окна, по всей истории — поколение захвата.
    pub(crate) fn data_gen(&self, cap: &Capture, windowed: bool) -> u64 {
        if windowed {
            self.window_gen
        } else {
            cap.generation()
        }
    }

    /// Отцепить живой вид ([`LiveView::Detached`]): окно стоит, запись идёт.
    pub fn detach(&mut self) {
        self.follow = false;
        self.held = false;
        self.live_anim = false;
    }

    /// Масштаб вокруг момента под долей `frac` окна: момент остаётся под
    /// той же точкой экрана на каждом кадре анимации. Отцепляет вид.
    pub(crate) fn zoom_at_frac(&mut self, factor: f64, frac: f64) {
        if !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() < 1e-12 {
            return;
        }
        let p = self.cam_params;
        self.cam.zoom_at_frac(factor, frac, &p);
        self.detach();
    }

    /// Сдвиг окна на `dt` нс (сразу или анимированно). Отцепляет вид.
    pub(crate) fn pan(&mut self, dt: f64, animate: bool) {
        if dt.is_finite() && dt != 0.0 {
            let p = self.cam_params;
            self.cam.pan(dt, animate, &p);
            self.detach();
        }
    }

    /// Встать окном с началом `start` (длина прежняя) сразу. Отцепляет вид.
    pub(crate) fn set_start(&mut self, start: f64) {
        let span = self.cam.goal().1;
        self.cam.set(start, span);
        self.detach();
        self.window_init = true;
    }

    /// Якорь истории для текущего окна (куда идёт анимация): начало и
    /// длина (нс) как есть, без округления до целых.
    fn anchor(&self) -> ViewWindow {
        let (s, l) = self.cam.goal();
        ViewWindow {
            start_ns: s.max(0.0),
            span_ns: l.max(1.0),
        }
    }

    /// Запомнить окно перед переходом (приближение к зоне, кадру, клик по
    /// миникарте, сообщению…).
    pub(crate) fn remember(&mut self) {
        let a = self.anchor();
        self.history.push(a);
    }

    /// Назад (`back = true`) или вперёд по истории окон. `true` — окно
    /// сменилось.
    pub fn navigate(&mut self, back: bool) -> bool {
        let cur = self.anchor();
        let to = if back {
            self.history.back(cur)
        } else {
            self.history.forward(cur)
        };
        match to {
            Some(a) => {
                let p = self.cam_params;
                let (start, span) = self.within_history(a);
                self.cam.fit_exact(start, span, true, &p);
                self.detach();
                true
            }
            None => false,
        }
    }

    /// Окно из истории переходов в нынешних границах: длина — в пределах
    /// камеры, а окно не короче истории (бывшее «вся история» после среза
    /// удержанием) сдвинуто так, чтобы история была в нём целиком.
    fn within_history(&self, a: ViewWindow) -> (f64, f64) {
        let span = self.cam.clamp_span(a.span_ns.max(1.0));
        let start = match self.cam.bounds {
            Some((from, to)) if span >= to - from => a.start_ns.max(to - span).min(from),
            _ => a.start_ns,
        };
        (start, span)
    }

    /// Допустимая длина окна помимо предела конфига: вся история, а если её
    /// срезало удержание — показанное (или цель перехода), пока оно длиннее:
    /// срез не сжимает окно, а приблизив, дальше истории не отъехать.
    fn kept_span(&self) -> f64 {
        let history = self.cam.bounds.map_or(0.0, |(a, b)| b - a);
        let shown = self.cam.span.max(self.cam.goal().1);
        // Запас — на округление шагов анимации.
        if shown <= self.span_kept * (1.0 + 1e-9) {
            history.max(shown)
        } else {
            history
        }
    }

    /// Наибольшая длина окна: предел конфига, но не меньше всей истории —
    /// её всегда можно показать целиком (и вернуться к ней колесом).
    fn max_span(&self, cfg: &ProfConfig) -> f64 {
        self.cam
            .bounds
            .map_or(cfg.max_span_ns, |(a, b)| cfg.max_span_ns.max(b - a))
    }

    /// Показать диапазон с полями `pad` доли по краям (переход: прошлое
    /// окно уходит в историю).
    pub(crate) fn fit(&mut self, t0: u64, t1: u64, pad: f64, cfg: &ProfConfig) {
        if self.window_init {
            self.remember();
        }
        let len = (t1.saturating_sub(t0) as f64).max(1.0);
        let span = (len * (1.0 + 2.0 * pad)).clamp(cfg.min_span_ns, self.max_span(cfg));
        let start = t0 as f64 + len / 2.0 - span / 2.0;
        let p = CamParams::of(cfg);
        let animate = self.window_init;
        self.cam.fit_exact(start, span, animate, &p);
        self.detach();
        self.window_init = true;
    }

    /// Показать `[t0, t1)` с полями `pad` доли (как [`Self::fit`], пределы
    /// длины — камеры, без конфига).
    pub(crate) fn fit_raw(&mut self, t0: u64, t1: u64, pad: f64) {
        if self.window_init {
            self.remember();
        }
        let len = (t1.saturating_sub(t0) as f64).max(1.0);
        // Предел — до расчёта начала: иначе окно съедет от середины.
        let span = self.cam.clamp_span(len * (1.0 + 2.0 * pad));
        let start = t0 as f64 + len / 2.0 - span / 2.0;
        let p = self.cam_params;
        let animate = self.window_init;
        self.cam.fit_exact(start, span, animate, &p);
        self.detach();
        self.window_init = true;
    }

    /// Окно той же длины с моментом `t` посередине (анимированно; прежнее
    /// окно — в историю). Отцепляет вид.
    pub(crate) fn center_on(&mut self, t: f64) {
        if !t.is_finite() {
            return;
        }
        if self.window_init {
            self.remember();
        }
        let span = self.cam.goal().1;
        let p = self.cam_params;
        let animate = self.window_init;
        self.cam.fit_exact(t - span / 2.0, span, animate, &p);
        self.detach();
        self.window_init = true;
    }

    /// Шаг камеры пользователем (колесо, сдвиг, клавиши): первый шаг
    /// серии пишет окно до неё в историю, следующие ближе
    /// [`ProfConfig::coalesce_history_ms`] — копятся в ту же запись.
    pub(crate) fn nav_step(&mut self, cfg: &ProfConfig) {
        let gap = f64::from(cfg.coalesce_history_ms) / 1000.0;
        if gap <= 0.0 || !self.window_init {
            return;
        }
        if self.now_time - self.last_nav_step > gap {
            self.remember();
        }
        self.last_nav_step = self.now_time;
    }

    /// Диапазон области вида (`None` — вся история или выделения нет).
    pub(crate) fn scope_range(&self, scope: ViewScope) -> Option<TimeRange> {
        match scope {
            ViewScope::Window => Some(self.window()),
            ViewScope::Selection => self.selection,
            ViewScope::History => None,
        }
    }

    /// Поколение данных области вида.
    pub(crate) fn scope_gen(&self, cap: &Capture, scope: ViewScope) -> u64 {
        match scope {
            ViewScope::Window => self.window_gen,
            ViewScope::Selection => self.sel_gen,
            ViewScope::History => cap.generation(),
        }
    }

    /// Поколение данных выделения: идёт за захватом, пока данные в нём
    /// могут меняться (у хвоста, под удержанием истории).
    fn sync_sel_gen(&mut self, cap: &Capture) {
        let Some(s) = self.selection else {
            self.sel_gen = u64::MAX;
            return;
        };
        let unsettled = cap.last_event_ns() < s.end_ns.saturating_add(cap.settle_ns())
            || cap.start_ns() > s.start_ns;
        if unsettled || self.sel_gen == u64::MAX {
            self.sel_gen = cap.generation();
        }
    }

    /// Общий курсор времени: момент под указателем по прямоугольникам
    /// прошлого кадра — таймлайн (линейка и дорожки), полоса кадров,
    /// миникарта. Все виды рисуют линию уже в этом кадре.
    fn sync_hover_time(&mut self, cap: &Capture, pointer: Option<egui::Pos2>) {
        self.hover_time = None;
        let Some(p) = pointer else { return };
        let body = self.body_rect;
        if self.timeline_area.contains(p) && body.is_positive() && body.x_range().contains(p.x) {
            self.hover_time = self.time_at_x(p.x);
        } else if self.frame_bar_rect.contains(p)
            && self.frame_bar_rect.is_positive()
            && let Some(fs) = self.frames_of(cap).filter(|f| !f.is_empty())
        {
            self.hover_time =
                crate::framebar::time_at(fs, self.frames.view(), self.frame_bar_rect, p.x);
        } else if self.minimap_rect.contains(p)
            && self.minimap_rect.is_positive()
            && !cap.is_empty()
        {
            let r = self.minimap_rect;
            let len = cap.time_range().len() as f64;
            let f = f64::from(((p.x - r.left()) / r.width()).clamp(0.0, 1.0));
            self.hover_time = Some(cap.start_ns() as f64 + f * len);
        }
    }

    /// Сводка выделения: зон (пересекающих диапазон, все потоки и
    /// глубины) и кадров выбранного набора. `O(потоки × глубины × log n)`,
    /// кэш по диапазону и поколению.
    pub(crate) fn selection_summary(&mut self, cap: &Capture, r: TimeRange) -> (usize, usize) {
        let generation = cap.generation();
        if let Some((sr, g, z, f)) = self.sel_summary
            && sr == r
            && g == generation
        {
            return (z, f);
        }
        let mut zones = 0usize;
        for lane in cap.lanes() {
            for depth in 0..lane.depth_count() {
                zones += lane.zone_range(depth, r).len();
            }
        }
        let frames = self.frames_of(cap).map_or(0, |fs| fs.range_in(r).len());
        self.sel_summary = Some((r, generation, zones, frames));
        (zones, frames)
    }

    /// Выбранный набор кадров (или главный).
    pub(crate) fn frames_of<'a>(&self, cap: &'a Capture) -> Option<&'a FrameSet> {
        self.frame_set
            .and_then(|l| cap.frames(l))
            .or_else(|| cap.main_frames())
    }

    /// Выделить зону и её колсайт, отметить события.
    pub(crate) fn pick_zone(
        &mut self,
        zone: Option<ZoneRef>,
        location: Option<LocationId>,
        ev: &mut crate::ProfEvents,
    ) {
        if self.selected_zone != zone {
            self.selected_zone = zone;
            ev.zone_selection_changed = true;
        }
        if zone.is_some() || location.is_none() {
            self.pick_location(location, ev);
        }
    }

    pub(crate) fn pick_location(
        &mut self,
        location: Option<LocationId>,
        ev: &mut crate::ProfEvents,
    ) {
        if self.selected_location != location {
            self.selected_location = location;
            ev.location_selection_changed = true;
        }
    }
}

/// Шаг кнопок «+» / «−».
const ZOOM_STEP: f64 = 1.5;

/// Окно `[start, start + span)` в целых нс (округлено наружу).
fn range_of(start: f64, span: f64) -> TimeRange {
    let s = start.max(0.0).floor();
    let e = (start + span).max(0.0).ceil();
    TimeRange::new(s as u64, (e as u64).max((s as u64).saturating_add(1)))
}

/// Четыре цвета колсайта, независимо от текста поиска.
pub(crate) fn loc_colors(loc: Option<&Location>, theme: &ProfTheme) -> [Color32; 4] {
    let color = theme.location_color(loc);
    let dim_t = if theme.search_dim.is_finite() {
        theme.search_dim.clamp(0.0, 1.0)
    } else {
        0.75
    };
    let dim = mix_toward(color, theme.lane_bg, dim_t);
    let inks = [theme.text_on_light, theme.text_on_dark];
    [
        color,
        dim,
        best_ink(color, &inks),
        mix_toward(best_ink(dim, &inks), dim, 0.35),
    ]
}

/// Цвета и строка поиска колсайта.
#[cfg(test)]
pub(crate) fn loc_info(loc: Option<&Location>, theme: &ProfTheme) -> LocInfo {
    let [color, dim, ink, dim_ink] = loc_colors(loc, theme);
    let mut hay = String::new();
    if let Some(loc) = loc {
        hay.extend(loc.name.chars().flat_map(char::to_lowercase));
        if !loc.category.is_empty() {
            hay.push('\u{1}');
            hay.extend(loc.category.chars().flat_map(char::to_lowercase));
        }
    }
    LocInfo {
        color,
        dim,
        ink,
        dim_ink,
        hay,
    }
}

/// Переиспользуемая сетка столбиков: `Arc<Mesh>` отдаётся egui на кадр и
/// забирается обратно, когда egui его отпустил (ноль аллокаций в
/// установившемся режиме).
pub(crate) fn take_mesh(slot: &mut Arc<Mesh>) -> &mut Mesh {
    if Arc::get_mut(slot).is_none() {
        let cap = (slot.vertices.capacity(), slot.indices.capacity());
        let mut m = Mesh::default();
        m.vertices.reserve(cap.0);
        m.indices.reserve(cap.1);
        *slot = Arc::new(m);
    }
    let m = Arc::get_mut(slot).expect("единственный владелец");
    m.clear();
    m
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui_test_rig::{FrameOutput, Rig};
    use prof_core::analysis::synth::{SynthConfig, synth_capture};

    use super::*;
    use crate::events::ProfView;
    use crate::jobs::{Kind, Request};

    fn define_location(cap: &mut Capture, id: u32, name: &str, category: &str) {
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 0, 0, 0);
        let mut location = Location::new("", "test.rs", 1, "");
        location.name = name.to_owned().into();
        location.category = category.to_owned().into();
        writer.def_callsite(LocationId::from_raw(id), &location);
        cap.ingest_block(&writer.finish());
    }

    fn ready_mask(cap: &Capture, state: &mut ProfState) {
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(20);
        state.prepare_search_mask(&ctx, cap);
        while state.search_mask_pending() || state.range_jobs.any_busy() {
            assert!(Instant::now() < deadline, "mask worker timed out");
            std::thread::sleep(Duration::from_millis(2));
            state.range_jobs.poll();
            state.prepare_search_mask(&ctx, cap);
            assert!(state.search_error().is_none(), "{:?}", state.search_error());
        }
    }

    #[test]
    fn default_empty_search_tree_rows_remain_interactive_after_async_settle() {
        let mut cap = Capture::new();
        define_location(&mut cap, 1, "clickable-empty-search", "CPU");
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer.zone_begin(1_000_000, LocationId::from_raw(1));
        writer.zone_end(10_000_000, false);
        cap.ingest_block(&writer.finish());
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let rig = Rig::new([1200.0, 800.0]);
        let mut state = ProfState::new();
        state.set_view(ProfView::CallTree);
        state.set_window(cap.time_range());
        let out = settle(&rig, &cap, &cfg, &mut state);
        assert!(state.search_mask_ready());
        let hit = out
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "clickable-empty-search")
            .expect("видимая строка дерева");
        let at = hit.pos + hit.galley.rect.center().to_vec2();
        drop(rig.frame(vec![egui::Event::PointerMoved(at)], |ui| {
            let _ =
                crate::widget::render(ui, egui::Id::unique("prof"), &cap, &cfg, &theme, &mut state);
        }));
        drop(
            rig.frame(egui_test_rig::ev::click(at, egui::Modifiers::NONE), |ui| {
                let _ = crate::widget::render(
                    ui,
                    egui::Id::unique("prof"),
                    &cap,
                    &cfg,
                    &theme,
                    &mut state,
                );
            }),
        );
        assert_eq!(state.selected_location(), Some(LocationId::from_raw(1)));
    }

    #[test]
    fn oversized_raw_search_is_refused_before_whitespace_trimming() {
        let mut state = ProfState::new();
        state.set_search(&" ".repeat(crate::range_jobs::search_mask::MAX_QUERY_BYTES + 1));
        state.update_mask();
        assert!(state.mask_invalid);
        assert!(state.search_error().is_some());
        assert!(!state.search_mask_ready());
        assert!(!state.range_jobs.any_busy());
    }

    #[test]
    fn initial_empty_query_has_ready_applied_mask_without_worker() {
        let cap = Capture::new();
        let mut state = ProfState::new();
        state.sync(&cap, &ProfConfig::default(), &ProfTheme::dark(), 0.0, None);
        state.prepare_search_mask(&egui::Context::default(), &cap);
        assert!(state.search_mask_ready());
        assert!(!state.range_jobs.any_busy());
    }

    #[test]
    fn pending_raw_admission_coalesces_latest_query_without_false_cache_ack() {
        use crate::range_jobs::{Slot, Task};
        use std::sync::Barrier;
        let mut cap = Capture::new();
        define_location(&mut cap, 1, "alpha", "");
        define_location(&mut cap, 2, "beta", "");
        define_location(&mut cap, 3, "gamma", "");
        let rig = Rig::new([1100.0, 700.0]);
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..ProfConfig::default()
        };
        let mut state = ProfState::new();
        drop(frame(&rig, &cap, &cfg, &mut state));
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        state.range_jobs.submit(
            rig.ctx(),
            &Capture::new(),
            Slot::Stats,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        for query in ["alpha", "beta", "gamma"] {
            state.set_search(query);
            drop(frame(&rig, &cap, &cfg, &mut state));
        }
        let unknown = state.applied_search().is_empty();
        let pending = state.search_mask_pending();
        let no_ack = state.mask_definitions_sent.is_none();
        release.wait();
        assert!(
            unknown && pending && no_ack,
            "submit не подтверждает установленный worker cache"
        );
        drop(settle(&rig, &cap, &cfg, &mut state));
        assert!(state.search_error().is_none(), "{:?}", state.search_error());
        assert_eq!(state.applied_search(), "gamma");
        assert_eq!(&**state.mask, &[false, false, true]);
        assert!(!state.search_mask_pending());
    }

    #[test]
    fn same_length_location_definition_replaces_cached_placeholder_and_search_mask() {
        let mut cap = Capture::new();
        define_location(&mut cap, 3, "third", "");
        let theme = ProfTheme::dark();
        let mut state = ProfState::new();
        state.set_search("РЕНДЕР");
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        let id = LocationId::from_raw(1);
        assert_eq!(state.locs.len(), 3);

        assert!(!state.matches(id));
        let old_mask = state.mask.clone();
        let old_revision = state.mask_rev;
        define_location(&mut cap, 1, "Рендер сцены", "CPU");
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        assert_eq!(state.locs.len(), 3);
        assert_eq!(state.applied_search(), "рендер");
        assert_eq!(
            state.loc(&cap, &theme, id).unwrap().color,
            theme.location_color(Some(&cap.locations()[0]))
        );
        assert!(state.matches(id));
        assert!(state.mask_rev > old_revision);
        assert!(!old_mask[0], "уже отправленная worker маска неизменна");
    }

    #[test]
    fn integrity_only_text_loss_refreshes_source_summary_without_zone_generation() {
        let mut cap = synth(2);
        let cfg = ProfConfig {
            live: false,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark().english();
        let rig = Rig::new([1400.0, 900.0]);
        let mut state = ProfState::new();
        let mut workspace = crate::ProfWorkspace::default();
        drop(rig.frame_dt(0.0, vec![], |ui| {
            let _ = crate::prof_workspace(
                ui,
                egui::Id::unique("integrity"),
                &cap,
                &cfg,
                &theme,
                &mut state,
                &mut workspace,
                None,
            );
        }));
        let old_key = state.info_key;
        let generation = cap.generation();
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 0, 0, 0);
        writer.capture_integrity(prof_core::format::SavedIntegrity {
            text_storage_losses: 7,
            ..Default::default()
        });
        cap.ingest_block(&writer.finish());
        assert_eq!(cap.generation(), generation);
        drop(rig.frame_dt(0.0, vec![], |ui| {
            let _ = crate::prof_workspace(
                ui,
                egui::Id::unique("integrity"),
                &cap,
                &cfg,
                &theme,
                &mut state,
                &mut workspace,
                None,
            );
        }));
        assert_ne!(state.info_key, old_key);
        assert!(
            state
                .info
                .contains(theme.strings.text_storage_losses.as_ref())
        );
        assert!(state.info.contains('7'));
        assert!(!cap.integrity().is_complete());
    }

    #[test]
    fn late_definition_refreshes_frozen_find_by_name_without_zone_generation() {
        let mut cap = Capture::new();
        define_location(&mut cap, 3, "third", "");
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer.zone_begin(1_000_000, LocationId::from_raw(1));
        writer.zone_end(10_000_000, false);
        cap.ingest_block(&writer.finish());
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..ProfConfig::default()
        };
        let rig = Rig::new([1200.0, 800.0]);
        let mut st = ProfState::new();
        st.set_view(ProfView::FindZone);
        st.find.by_name = true;
        st.find.name = "late render".into();
        st.find.window_only = true;
        st.set_window(cap.time_range());
        let _ = settle(&rig, &cap, &cfg, &mut st);
        assert_eq!(st.find_result().unwrap().hits.len(), 0);
        let generation = st.data_gen(&cap, true);
        define_location(&mut cap, 1, "Late render label", "CPU");
        assert_eq!(st.data_gen(&cap, true), generation);
        assert!(
            st.analysis_result_stale(ProfView::FindZone, &cap),
            "старый by-name результат не текущий"
        );
        let _ = settle(&rig, &cap, &cfg, &mut st);
        assert_eq!(
            st.find_result().unwrap().hits.len(),
            1,
            "позднее имя запускает новый поиск без мыши"
        );
        assert!(!st.analysis_result_stale(ProfView::FindZone, &cap));
    }

    #[test]
    fn late_definition_resorts_cached_stats_names_without_numeric_requery() {
        let mut cap = Capture::new();
        define_location(&mut cap, 2, "middle", "");
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        for id in [1, 2] {
            writer.zone_begin(u64::from(id) * 1_000_000, LocationId::from_raw(id));
            writer.zone_end(u64::from(id) * 1_000_000 + 100_000, false);
        }
        cap.ingest_block(&writer.finish());
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..ProfConfig::default()
        };
        let rig = Rig::new([1200.0, 800.0]);
        let mut st = ProfState::new();
        st.set_view(ProfView::Stats);
        st.set_stats_scope(crate::ViewScope::Window);
        st.set_window(cap.time_range());
        st.stats.table.set_sort(Some((0, true)));
        let _ = settle(&rig, &cap, &cfg, &mut st);
        let names = |st: &ProfState, cap: &Capture| {
            st.stats
                .table
                .view()
                .iter()
                .map(|&i| {
                    cap.location(st.stats.rows[i].stats.location)
                        .unwrap()
                        .name
                        .clone()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&st, &cap), ["?", "middle"]);
        let before = st.debug.stats_rebuilds;
        let numeric = st
            .stats
            .rows
            .iter()
            .map(|r| (r.stats.location, r.stats.count, r.stats.total_ns))
            .collect::<Vec<_>>();
        define_location(&mut cap, 1, "zzz", "");
        let _ = settle(&rig, &cap, &cfg, &mut st);
        assert_eq!(
            names(&st, &cap),
            ["middle", "zzz"],
            "кэш сортировки обновляется по metadata revision"
        );
        assert_eq!(
            st.debug.stats_rebuilds, before,
            "имена не требуют повторного числового расчёта"
        );
        assert_eq!(
            st.stats
                .rows
                .iter()
                .map(|r| (r.stats.location, r.stats.count, r.stats.total_ns))
                .collect::<Vec<_>>(),
            numeric
        );
    }

    #[test]
    fn late_definition_refreshes_rendered_zone_label_without_mouse() {
        let mut cap = Capture::new();
        define_location(&mut cap, 3, "third", "");
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer.zone_begin(1_000_000, LocationId::from_raw(1));
        writer.zone_end(10_000_000, false);
        cap.ingest_block(&writer.finish());
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..ProfConfig::default()
        };
        let mut theme = ProfTheme::dark();
        let rig = Rig::new([1200.0, 800.0]);
        let mut state = ProfState::new();
        state.set_view(ProfView::Timeline);
        state.set_window(cap.time_range());
        let draw = |cap: &Capture, theme: &ProfTheme, state: &mut ProfState| {
            rig.frame_dt(0.0, vec![], |ui| {
                let _ = crate::widget::render(
                    ui,
                    egui::Id::unique("late-label"),
                    cap,
                    &cfg,
                    theme,
                    state,
                );
            })
        };
        let _ = draw(&cap, &theme, &mut state);
        let out = draw(&cap, &theme, &mut state);
        assert!(out.has_text("?"), "placeholder действительно нарисован");
        let key = (1, u16::MAX);
        let old_galley = state
            .labels
            .map
            .get(&key)
            .expect("полная подпись закэширована")
            .clone();
        theme.search_dim = 0.42;
        let _ = draw(&cap, &theme, &mut state);
        assert!(
            Arc::ptr_eq(&old_galley, state.labels.map.get(&key).unwrap()),
            "палитра сохраняет подпись"
        );
        define_location(&mut cap, 4, "fourth", "");
        let _ = draw(&cap, &theme, &mut state);
        assert!(
            Arc::ptr_eq(&old_galley, state.labels.map.get(&key).unwrap()),
            "append сохраняет подпись"
        );
        define_location(&mut cap, 1, "Late render label", "CPU");
        let out = draw(&cap, &theme, &mut state);
        assert!(
            out.has_text("Late render label"),
            "определение обновляет отрисовку без мыши"
        );
        assert!(!Arc::ptr_eq(
            &old_galley,
            state.labels.map.get(&key).unwrap()
        ));
    }

    #[test]
    fn source_sync_keeps_colors_lazy_and_visible_colors_exact() {
        let mut cap = Capture::new();
        let name = "АбВİж🙂".repeat(512);
        define_location(&mut cap, 1, &name, "CPU");
        define_location(&mut cap, 2, "second", "GPU");
        let mut theme = ProfTheme::dark();
        let mut state = ProfState::new();
        state.sync_locations(&cap, &theme);
        assert_eq!(
            state.locs.len(),
            2,
            "metadata length is independent of cache"
        );
        assert_eq!(state.locs.cached_len(), 0, "sync does not hash all names");
        let id = LocationId::from_raw(1);
        let expected = loc_info(cap.location(id), &theme);
        let actual = state.loc(&cap, &theme, id).unwrap();
        assert_eq!(
            (actual.color, actual.dim, actual.ink, actual.dim_ink),
            (expected.color, expected.dim, expected.ink, expected.dim_ink)
        );
        assert_eq!(state.locs.cached_len(), 1);
        assert!(state.loc(&cap, &theme, LocationId::from_raw(99)).is_none());
        define_location(&mut cap, 3, "third", "CPU");
        state.sync_locations(&cap, &theme);
        assert_eq!(state.locs.len(), 3);
        assert_eq!(
            state.locs.cached_len(),
            1,
            "append retains only visited colors"
        );
        theme.bar_lightness = 0.21;
        state.sync_locations(&cap, &theme);
        assert_eq!(
            state.locs.cached_len(),
            0,
            "palette does not hash hidden locations"
        );
        let expected = loc_info(cap.location(id), &theme);
        let actual = state.loc(&cap, &theme, id).unwrap();
        assert_eq!(
            (actual.color, actual.dim, actual.ink, actual.dim_ink),
            (expected.color, expected.dim, expected.ink, expected.dim_ink)
        );
    }

    #[test]
    fn palette_only_refresh_preserves_published_mask_and_reuses_color_storage() {
        let mut cap = Capture::new();
        define_location(&mut cap, 1, "Color source", "CPU");
        let mut theme = ProfTheme::dark();
        let mut state = ProfState::new();
        state.set_search("source");
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        let id = LocationId::from_raw(1);
        let _ = state.loc(&cap, &theme, id).unwrap();
        let capacity = state.locs.capacity();
        let mask = state.mask.clone();
        let revision = state.mask_rev;
        theme.bar_lightness = 0.28;
        theme.search_dim = 0.42;
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        assert_eq!(
            state.locs.capacity(),
            capacity,
            "палитра переиспользует выделенную память цветов"
        );
        assert!(Arc::ptr_eq(&mask, &state.mask));
        assert_eq!(state.mask_rev, revision);
        let expected = loc_info(Some(&cap.locations()[0]), &theme);
        let actual = state.loc(&cap, &theme, id).unwrap();
        assert_eq!(
            (actual.color, actual.dim, actual.ink, actual.dim_ink),
            (expected.color, expected.dim, expected.ink, expected.dim_ink)
        );
    }

    #[test]
    fn append_only_and_duplicate_definitions_keep_cached_prefix_and_shared_mask() {
        let mut cap = Capture::new();
        define_location(&mut cap, 1, "first", "CPU");
        let theme = ProfTheme::dark();
        let mut state = ProfState::new();
        state.set_search("first");
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        let id = LocationId::from_raw(1);
        let original_color = state.loc(&cap, &theme, id).unwrap().color;
        let mask = state.mask.clone();
        let revision = state.mask_rev;
        define_location(&mut cap, 1, "first", "CPU");
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        assert_eq!(state.loc(&cap, &theme, id).unwrap().color, original_color);
        assert_eq!(state.mask_rev, revision);
        assert!(Arc::ptr_eq(&mask, &state.mask));
        define_location(&mut cap, 2, "second", "CPU");
        state.sync_locations(&cap, &theme);
        state.update_mask();
        ready_mask(&cap, &mut state);
        assert_eq!(
            state.loc(&cap, &theme, id).unwrap().color,
            original_color,
            "append сохраняет цвет префикса"
        );
        assert_eq!(&**mask, &[true]);
        assert_eq!(&**state.mask, &[true, false]);
        state.set_search("second");
        state.update_mask();
        ready_mask(&cap, &mut state);
        assert_eq!(&**mask, &[true]);
        assert_eq!(&**state.mask, &[false, true]);
    }

    #[test]
    #[ignore = "полный поисковый путь 100k: --ignored --nocapture"]
    fn full_search_pipeline_100k_pilot() {
        const N: u32 = 100_000;
        let owned = std::env::var_os("EGUI_PROF_PILOT_OWNED").is_some();
        for unicode in [false, true] {
            let mut cap = Capture::new();
            let tail = if unicode {
                "АбВİж🙂".repeat(256)
            } else {
                String::new()
            };
            for id in 1..=N {
                // Отдельные небольшие system blocks не превышают лимит формата.
                define_location(&mut cap, id, &format!("Node {id} {tail}"), "CPU");
            }
            let mut writer = prof_core::format::BlockWriter::new();
            writer.begin(Vec::new(), 1, 0, 0);
            let mut sequence = 0;
            for id in 1..=N {
                let tick = u64::from(id) * 100;
                writer.zone_begin(tick, LocationId::from_raw(id));
                writer.zone_end(tick + 50, false);
                if id.is_multiple_of(128) || id == N {
                    cap.ingest_block(&writer.finish());
                    sequence += 1;
                    writer.begin(Vec::new(), 1, sequence, 0);
                }
            }
            assert_eq!(cap.locations().len(), N as usize);
            let publication_t = Instant::now();
            if !owned {
                cap = cap.snapshot();
            }
            eprintln!(
                "search-pilot owned={owned} unicode={unicode} publication_setup={:?}",
                publication_t.elapsed()
            );
            let cfg = ProfConfig {
                live: false,
                animate: false,
                ..ProfConfig::default()
            };
            let theme = ProfTheme::dark();
            let rig = Rig::new([1200.0, 800.0]);
            let mut state = ProfState::new();
            state.set_view(ProfView::CallTree);
            state.set_tree_scope(crate::ViewScope::History);
            let t = Instant::now();
            state.sync_locations(&cap, &theme);
            eprintln!(
                "search-pilot owned={owned} locations={N} unicode={unicode} cold_colors_only={:?} cached_colors={}",
                t.elapsed(),
                state.locs.cached_len()
            );
            let draw = |state: &mut ProfState| {
                rig.frame_dt(0.0, vec![], |ui| {
                    let _ = crate::widget::render(
                        ui,
                        egui::Id::unique("prof"),
                        &cap,
                        &cfg,
                        &theme,
                        state,
                    );
                })
            };
            drop(draw(&mut state));
            let settle_deadline = Instant::now() + Duration::from_secs(90);
            while state.analysis_busy() || !state.analysis_quiescent() {
                assert!(Instant::now() < settle_deadline);
                std::thread::sleep(Duration::from_millis(2));
                drop(draw(&mut state));
            }
            drop(draw(&mut state));
            let reference_t = Instant::now();
            let reference = cap
                .locations()
                .iter()
                .map(|loc| loc_info(Some(loc), &theme).hay)
                .collect::<Vec<_>>();
            eprintln!(
                "search-pilot reference_cold_normalize={:?} hay_bytes={}",
                reference_t.elapsed(),
                reference.iter().map(String::len).sum::<usize>()
            );
            for needle in ["NODE", "not-present", "19", "Ж🙂", "İЖ"] {
                let t = Instant::now();
                let request_started = t;
                state.set_search(needle);
                let out = draw(&mut state);
                drop(out);
                let full_frame = t.elapsed();
                let deadline = Instant::now() + Duration::from_secs(90);
                let mut max_adopt_frame = Duration::ZERO;
                let mut mask_latency = state.search_mask_ready().then(|| request_started.elapsed());
                let mut flat_latency = None;
                while state.analysis_busy() || !state.analysis_quiescent() {
                    assert!(Instant::now() < deadline, "search pilot background timeout");
                    std::thread::sleep(Duration::from_millis(2));
                    let frame_t = Instant::now();
                    drop(draw(&mut state));
                    max_adopt_frame = max_adopt_frame.max(frame_t.elapsed());
                    if mask_latency.is_none() && state.search_mask_ready() {
                        mask_latency = Some(request_started.elapsed());
                    }
                    if flat_latency.is_none()
                        && state.search_mask_ready()
                        && !state.tree.status().0
                        && !state.analysis_result_stale(ProfView::CallTree, &cap)
                    {
                        flat_latency = Some(request_started.elapsed());
                    }
                }
                let frame_t = Instant::now();
                drop(draw(&mut state));
                max_adopt_frame = max_adopt_frame.max(frame_t.elapsed());
                if mask_latency.is_none() && state.search_mask_ready() {
                    mask_latency = Some(request_started.elapsed());
                }
                if flat_latency.is_none()
                    && state.search_mask_ready()
                    && !state.tree.status().0
                    && !state.analysis_result_stale(ProfView::CallTree, &cap)
                {
                    flat_latency = Some(request_started.elapsed());
                }
                assert!(
                    mask_latency.is_some() && flat_latency.is_some(),
                    "{owned} {needle} mask/flat not adopted"
                );
                assert!(!state.analysis_result_stale(ProfView::CallTree, &cap));
                // Тот же вход и отдельный прогретый location cache — стоимость
                // маски без геометрии/таблицы. Это decomposition, не speedup.
                let t = Instant::now();
                let lower: String = needle.trim().chars().flat_map(char::to_lowercase).collect();
                let oracle = reference
                    .iter()
                    .map(|hay| hay.contains(&lower))
                    .collect::<Vec<_>>();
                let mask = t.elapsed();
                assert_eq!(&**state.mask, &oracle);
                let mut shared_samples = Vec::new();
                let mut copying_samples = Vec::new();
                // Парные AB/BA: это стоимость передачи маски, не обещание
                // ускорения всего фильтра/кадра.
                for pair in 0..4 {
                    for copying in if pair % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let t = Instant::now();
                        for _ in 0..8 {
                            if copying {
                                std::hint::black_box([
                                    (*state.mask).clone(),
                                    (*state.mask).clone(),
                                    (*state.mask).clone(),
                                ]);
                            } else {
                                std::hint::black_box([
                                    state.mask.clone(),
                                    state.mask.clone(),
                                    state.mask.clone(),
                                ]);
                            }
                        }
                        if copying {
                            copying_samples.push(t.elapsed());
                        } else {
                            shared_samples.push(t.elapsed());
                        }
                    }
                }
                let t = Instant::now();
                let out = draw(&mut state);
                drop(out);
                eprintln!(
                    "search-pilot owned={owned} unicode={unicode} query={needle:?} full_changed_frame={full_frame:?} isolated_mask={mask:?} shared_8x3_abba={shared_samples:?} copy_8x3_abba={copying_samples:?} accepted_mask_latency={mask_latency:?} accepted_flat_latency={flat_latency:?} max_followup_ui_frame={max_adopt_frame:?} full_unchanged_frame={:?}",
                    t.elapsed()
                );
            }
        }
    }

    fn synth(frames: u32) -> Capture {
        synth_capture(&SynthConfig {
            frames,
            ..SynthConfig::default()
        })
    }

    fn frame(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
        let theme = ProfTheme::dark();
        rig.frame(vec![], |ui| {
            let _ = crate::widget::render(ui, egui::Id::unique("prof"), cap, cfg, &theme, st);
        })
    }

    /// Кадры, пока фоновые расчёты не закончатся (и ещё один — принять).
    fn settle(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
        let deadline = Instant::now() + Duration::from_secs(20);
        let _ = frame(rig, cap, cfg, st);
        while st.analysis_busy() || !st.analysis_quiescent() {
            assert!(Instant::now() < deadline, "фоновый расчёт завис");
            std::thread::sleep(Duration::from_millis(2));
            let _ = frame(rig, cap, cfg, st);
        }
        frame(rig, cap, cfg, st)
    }

    fn draw_count(cap: &Capture) -> usize {
        let i = cap
            .locations()
            .iter()
            .position(|l| l.name == "draw")
            .expect("draw");
        let id = prof_core::LocationId::from_raw(u32::try_from(i + 1).unwrap());
        cap.history_stats_for(id).expect("draw").count as usize
    }

    #[test]
    fn clear_keeps_view_settings_and_requeries_find() {
        let before = synth(200);
        let mut cleared = before.clone();
        cleared.clear();
        let cfg = ProfConfig {
            live: true,
            ..ProfConfig::default()
        };
        let rig = Rig::new([1400.0, 900.0]);
        let mut st = ProfState::new();
        st.set_view(ProfView::FindZone);
        st.find.by_name = true;
        st.find.name = "draw".into();
        let tid = before.lanes().next().expect("поток").thread_id();
        st.find.thread = Some(tid);
        st.locks.per_instance = true;
        st.locks.window_only = true;
        st.insights.manual = true;
        let _ = settle(&rig, &before, &cfg, &mut st);
        assert!(st.find_result().is_some());

        // «Очистить» при живой записи (карточка источника ставит флаг после
        // подтверждения): приложение очищает историю после кадра, следующий
        // кадр — уже по пустой.
        st.clear_pending = true;
        let _ = frame(&rig, &cleared, &cfg, &mut st);
        assert!(
            st.find_result().is_none(),
            "результат прежней истории сброшен"
        );
        assert!(st.analysis_busy(), "«Найти зону» перезапрошен сразу");
        let _ = settle(&rig, &cleared, &cfg, &mut st);
        assert!(
            st.find.by_name && st.find.name == "draw",
            "режим и строка поиска"
        );
        assert_eq!(st.find.thread, Some(tid), "фильтр потока");
        assert!(
            st.locks.per_instance && st.locks.window_only,
            "настройки блокировок"
        );
        assert!(st.insights.manual, "режим «авто» выводов");
        let r = st.find_result().expect("поиск по новой истории");
        assert!(r.hits.is_empty(), "результат — пустой новой истории");
        assert!(draw_count(&before) > 0);
    }

    #[test]
    fn session_reset_hands_the_old_baseline_to_the_new_state_worker() {
        use std::sync::Mutex;
        let rig = Rig::new([400.0, 300.0]);
        let mut st = ProfState::new();
        let base = Arc::new(synth(4));
        let weak = Arc::downgrade(&base);
        st.set_baseline_retiring(rig.ctx(), Some((base, "base".into())));
        let probe = Arc::new(Mutex::new(None));
        st.baseline_retire_probe = Some(probe.clone());
        // Сброс сессии (как в `ProfWorkspace::prepare`).
        let queue = st.take_retirements();
        st = ProfState::new();
        st.adopt_retirements(queue);
        assert!(weak.upgrade().is_some(), "сброс не уничтожает базу сам");
        let deadline = Instant::now() + Duration::from_secs(20);
        while weak.upgrade().is_some() || st.analysis_busy() {
            assert!(
                Instant::now() < deadline,
                "база прежней сессии не освобождена"
            );
            st.flush_retire(rig.ctx());
            std::thread::sleep(Duration::from_millis(2));
            st.poll_jobs();
        }
        let thread = probe.lock().unwrap().expect("база уничтожена");
        assert_ne!(thread, std::thread::current().id(), "не на потоке UI");
    }

    #[test]
    fn replaced_baseline_is_dropped_on_the_worker_thread_even_when_the_slot_is_busy() {
        use std::sync::Mutex;
        let rig = Rig::new([400.0, 300.0]);
        let mut st = ProfState::new();
        let mut weaks = Vec::new();
        let mut probes = Vec::new();
        // Три замены подряд: первая уходит рабочему потоку сразу, остальные
        // ждут свободного слота — на потоке UI не уничтожается ни одна.
        for i in 0..3 {
            let base = Arc::new(synth(4));
            weaks.push(Arc::downgrade(&base));
            let probe = Arc::new(Mutex::new(None));
            probes.push(probe.clone());
            st.set_baseline_retiring(rig.ctx(), Some((base, format!("base {i}"))));
            st.baseline_retire_probe = Some(probe);
        }
        st.set_baseline_retiring(rig.ctx(), None);
        let deadline = Instant::now() + Duration::from_secs(20);
        while weaks.iter().any(|w| w.upgrade().is_some()) || st.analysis_busy() {
            assert!(Instant::now() < deadline, "прежние базы не освобождены");
            std::thread::sleep(Duration::from_millis(2));
            st.poll_jobs();
            st.flush_retire(rig.ctx());
        }
        for probe in probes {
            let thread = probe.lock().unwrap().expect("база уничтожена");
            assert_ne!(thread, std::thread::current().id(), "не на потоке UI");
        }
    }

    #[test]
    fn failed_job_is_shown_over_stale_result_and_cleared_on_resubmit() {
        let cap = synth(60);
        let cfg = ProfConfig {
            live: false,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let rig = Rig::new([1400.0, 900.0]);
        let mut st = ProfState::new();
        st.set_view(ProfView::FindZone);
        st.find.by_name = true;
        st.find.name = "draw".into();
        let _ = settle(&rig, &cap, &cfg, &mut st);
        assert!(st.find_result().is_some());
        assert_eq!(
            st.analysis_accepted_generation(ProfView::FindZone),
            Some(cap.generation())
        );
        assert!(!st.analysis_result_stale(ProfView::FindZone, &cap));

        // Новый расчёт упал: прежний результат остаётся, но шапка говорит
        // об ошибке и о том, что результат устарел.
        let ctx = egui::Context::default();
        st.submit_job(&ctx, &cap, Request::Panic(Kind::Find));
        let out = settle(&rig, &cap, &cfg, &mut st);
        assert!(st.job_error(Kind::Find).is_some());
        assert_eq!(
            st.analysis_accepted_generation(ProfView::FindZone),
            Some(cap.generation()),
            "ошибка не меняет поколение принятого результата"
        );
        assert!(st.analysis_result_stale(ProfView::FindZone, &cap));
        let head = out
            .texts()
            .into_iter()
            .find(|t| t.starts_with(theme.strings.job_failed.as_ref()))
            .unwrap_or_else(|| panic!("ошибка в шапке: {:?}", out.texts()));
        assert!(head.contains(theme.strings.result_stale.as_ref()), "{head}");

        // Новые параметры — ошибка прежнего расчёта снята сразу, пока идёт
        // новый — «вычисление», не ошибка.
        st.find.name = "render".into();
        let _ = frame(&rig, &cap, &cfg, &mut st);
        assert!(
            st.job_error(Kind::Find).is_none(),
            "ошибка снята при отправке"
        );
        let out = frame(&rig, &cap, &cfg, &mut st);
        assert!(
            !out.texts()
                .iter()
                .any(|t| t.starts_with(theme.strings.job_failed.as_ref())),
            "старая ошибка не висит: {:?}",
            out.texts()
        );
        let out = settle(&rig, &cap, &cfg, &mut st);
        assert!(
            !out.texts()
                .iter()
                .any(|t| t.contains(theme.strings.result_stale.as_ref()))
        );
    }

    #[test]
    fn failed_job_without_result_shows_error_only_when_idle() {
        let cap = synth(30);
        let cfg = ProfConfig {
            live: false,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let rig = Rig::new([1400.0, 900.0]);
        let mut st = ProfState::new();
        st.set_view(ProfView::Insights);
        st.insights.manual = true;
        // Первый (автоматический) расчёт подменён паникой.
        let ctx = egui::Context::default();
        st.insights.requested_generation = Some(cap.generation());
        st.submit_job(&ctx, &cap, Request::Panic(Kind::Insights));
        let out = settle(&rig, &cap, &cfg, &mut st);
        assert!(st.insights_report().is_none());
        let failed: Vec<String> = out
            .texts()
            .into_iter()
            .filter(|t| t.starts_with(theme.strings.job_failed.as_ref()))
            .collect();
        assert_eq!(failed.len(), 2, "в шапке и в заглушке: {:?}", out.texts());
        assert!(
            failed
                .iter()
                .all(|t| !t.contains(theme.strings.result_stale.as_ref()))
        );
    }

    /// Диапазон с полями длиннее предела камеры — посередине окна, а не у
    /// его края.
    #[test]
    fn fit_raw_keeps_the_range_centred_at_the_limit() {
        let day = 86_400_000_000_000u64;
        let mut st = ProfState::new();
        st.cam.set_limits(100.0, day as f64);
        st.fit_raw(0, day, 0.1);
        assert_eq!(st.window(), TimeRange::new(0, day));
    }
}
