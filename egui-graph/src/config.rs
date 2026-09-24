//! Конфигурация виджета: раскладка, ввод, LOD, миникарта, анимации.

use egui::Vec2;

/// Алгоритм раскладки.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum LayoutKind {
    /// Слоистая (Sugiyama) — для CFG, графов вызовов, DAG-потоков.
    #[default]
    Layered,
    /// Позиции из `Node::pos` — редактор.
    Manual,
}

/// Направление потока.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum Direction {
    /// Сверху вниз (CFG).
    #[default]
    TopDown,
    /// Слева направо (потоки задач).
    LeftRight,
}

/// Стиль рёбер.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum EdgeStyle {
    /// Ортогональные с дорожками и скруглениями `edge_radius`.
    #[default]
    Orthogonal,
    /// Те же маршруты, но с максимальным скруглением — плавные кривые.
    Curved,
    /// Отрезок порт→порт (без обхода узлов).
    Straight,
}

/// Пресеты раскладки клавиш/мыши.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum InputPreset {
    /// IDA / Binary Ninja: LMB-drag по холсту — pan, Shift+LMB — рамка,
    /// колесо — скролл, Ctrl+колесо — zoom.
    #[default]
    Disassembler,
    /// n8n / Figma: колесо — zoom, LMB-drag по холсту — рамка, Space/MMB — pan.
    Editor,
}

/// Фон холста.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum GridStyle {
    None,
    #[default]
    Dots,
    Lines,
}

/// Угол холста для оверлеев.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

/// Параметры раскладки (графовые единицы = пиксели при zoom 1).
#[derive(Clone, Debug)]
pub struct LayoutConfig {
    pub kind: LayoutKind,
    pub direction: Direction,
    /// Зазор между узлами в слое.
    pub node_gap: f32,
    /// Базовый зазор между слоями (растёт на число дорожек × `track_gap`).
    pub layer_gap: f32,
    /// Шаг дорожек горизонтальных сегментов рёбер.
    pub track_gap: f32,
    /// Шаг внешних каналов обратных рёбер и петель.
    pub channel_gap: f32,
    pub edge_style: EdgeStyle,
    /// Радиус скругления углов ортогональных рёбер.
    pub edge_radius: f32,
    /// Шаг портов вдоль грани узла.
    pub port_spacing: f32,
    /// Число свипов минимизации пересечений.
    pub crossing_sweeps: u8,
    /// Зазор между компонентами связности.
    pub component_gap: f32,
    /// Лимит строк тела (остальное — футер «… +N»; раскрывается кликом).
    pub max_body_lines: Option<usize>,
    /// Лимит символов строки тела: длиннее — первые `max − 1` символов и
    /// «…» (ширина узла меряется по обрезанной строке, отрисовка и
    /// hit-test — по ней же). Переноса строк в теле нет, поэтому без лимита
    /// один длинный комментарий растягивает узел на весь граф. `None` — без
    /// обрезки; `Some(0)` трактуется как `Some(1)` (только «…»).
    pub max_line_chars: Option<usize>,
    /// Минимальная ширина узла.
    pub min_node_width: f32,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            kind: LayoutKind::Layered,
            direction: Direction::TopDown,
            node_gap: 24.0,
            layer_gap: 40.0,
            track_gap: 10.0,
            channel_gap: 16.0,
            edge_style: EdgeStyle::Orthogonal,
            edge_radius: 6.0,
            port_spacing: 14.0,
            crossing_sweeps: 8,
            component_gap: 60.0,
            max_body_lines: Some(60),
            max_line_chars: Some(160),
            min_node_width: 80.0,
        }
    }
}

/// Раскладка ввода. `preset` задаёт умолчания `pan_lmb / marquee_lmb /
/// wheel_zooms`; остальные поля независимы.
#[derive(Clone, Debug)]
pub struct InputConfig {
    pub preset: InputPreset,
    /// LMB-drag по пустому холсту двигает камеру.
    pub pan_lmb: bool,
    /// LMB-drag по пустому холсту рисует рамку выделения (Shift — всегда).
    pub marquee_lmb: bool,
    /// Колесо без модификаторов — zoom (иначе скролл; Ctrl+колесо — zoom всегда).
    pub wheel_zooms: bool,
    /// Инерция панорамы после отпускания.
    pub pan_inertia: bool,
    /// Привязка перетаскиваемых узлов к сетке с шагом.
    pub snap_to_grid: Option<f32>,
    /// Забирать фокус при наведении, если сейчас ничего не в фокусе.
    pub auto_focus: bool,
    /// Забирать фокус при движении мыши над графом и у других виджетов
    /// (кроме текстовых полей). По умолчанию выключено: листинг/таблица
    /// рядом теряли бы клавиатуру от простого проезда мышью.
    pub auto_focus_steal: bool,
    /// Разрешить перетаскивание узлов.
    pub node_drag: bool,
    /// Клавиатурная навигация при фокусе.
    pub keyboard: bool,
    /// Отдавать `context` по ПКМ.
    pub context_menu: bool,
    /// Ctrl+C — текст выбранных узлов в буфер.
    pub copy_to_clipboard: bool,
}

impl InputConfig {
    /// Умолчания пресета.
    #[must_use]
    pub fn preset(preset: InputPreset) -> Self {
        let (pan_lmb, marquee_lmb, wheel_zooms) = match preset {
            InputPreset::Disassembler => (true, false, false),
            InputPreset::Editor => (false, true, true),
        };
        Self {
            preset,
            pan_lmb,
            marquee_lmb,
            wheel_zooms,
            pan_inertia: false,
            snap_to_grid: None,
            auto_focus: true,
            auto_focus_steal: false,
            node_drag: true,
            keyboard: true,
            context_menu: true,
            copy_to_clipboard: true,
        }
    }
}

impl Default for InputConfig {
    fn default() -> Self {
        Self::preset(InputPreset::Disassembler)
    }
}

/// Уровни детализации по zoom.
#[derive(Clone, Debug)]
pub struct LodConfig {
    /// Ниже — тело без текста (полоски строк).
    pub text_min_zoom: f32,
    /// Ниже — только заливка узла цветом вида.
    pub header_min_zoom: f32,
    /// Ниже — рёбра без стрелок и подписей.
    pub arrows_min_zoom: f32,
    /// Ступеней zoom на единицу для кэша галлей (16 → шаг 6,25 %).
    pub zoom_buckets: u16,
}

impl Default for LodConfig {
    fn default() -> Self {
        Self {
            text_min_zoom: 0.35,
            header_min_zoom: 0.18,
            arrows_min_zoom: 0.25,
            zoom_buckets: 16,
        }
    }
}

/// Миникарта.
#[derive(Clone, Debug)]
pub struct MinimapConfig {
    pub show: bool,
    pub corner: Corner,
    pub size: Vec2,
    pub margin: f32,
    /// Скрывать, когда весь граф помещается в холст.
    pub auto_hide_when_fits: bool,
    /// Рисовать рёбра (центр→центр).
    pub edges: bool,
    /// Рёбра не рисуются, если их больше.
    pub max_edges: usize,
}

impl Default for MinimapConfig {
    fn default() -> Self {
        Self {
            show: true,
            corner: Corner::BottomRight,
            size: Vec2::new(220.0, 150.0),
            margin: 8.0,
            auto_hide_when_fits: true,
            edges: true,
            max_edges: 3000,
        }
    }
}

/// Пульсация рёбер — декоративные капли, бегущие вдоль ребра от `from` к
/// `to` со скоростью, задаваемой `period`. Включение — `Some(..)` в
/// [`GraphConfig::pulse`]; список пульсирующих рёбер держит
/// [`crate::GraphState::set_edge_pulse`], а `GraphConfig::pulse_all`
/// включает пульс сразу для всех видимых рёбер (n8n-style «поток данных»).
///
/// Если `GraphConfig::pulse == None`, стоимость фичи в кадре — ноль:
/// проход не выполняется, `state.edge_pulses` игнорируется.
#[derive(Clone, Debug)]
pub struct PulseConfig {
    /// Период движения одной капли от `from` к `to`, секунд.
    pub period: f32,
    /// Сколько капель на ребро (равномерно по фазе).
    pub dots: u8,
    /// Радиус капли в экранных пикселях (не зависит от зума — иначе на
    /// zoom-in капли превращаются в пятна, на zoom-out исчезают).
    pub dot_radius: f32,
    /// Явный цвет капель. `None` — берётся цвет ребра, осветлённый на
    /// `brightness` в сторону белого.
    pub color: Option<egui::Color32>,
    /// Осветление относительно цвета ребра (0..255), если `color: None`.
    pub brightness: u8,
    /// Скрывать пульс ниже этого зума (капли теряют смысл на дальнем
    /// уровне).
    pub min_zoom: f32,
    /// Разброс фазы между рёбрами (0..1): `0` — все в фазе, `1` —
    /// распределены по периоду.
    pub jitter: f32,
}

impl Default for PulseConfig {
    fn default() -> Self {
        Self {
            period: 1.2,
            dots: 2,
            dot_radius: 2.5,
            color: None,
            brightness: 96,
            min_zoom: 0.35,
            jitter: 0.5,
        }
    }
}

/// Конфигурация виджета.
#[derive(Clone, Debug)]
pub struct GraphConfig {
    pub layout: LayoutConfig,
    pub input: InputConfig,
    pub lod: LodConfig,
    pub minimap: MinimapConfig,
    pub grid: GridStyle,
    /// Шаг сетки (графовые единицы).
    pub grid_step: f32,
    /// Базовый размер шрифта (при zoom 1).
    pub font_size: f32,
    /// Высота строки тела; `None` → `font_size + 4`.
    pub line_h: Option<f32>,
    /// Внутренние отступы узла (x, y).
    pub node_padding: Vec2,
    pub zoom_min: f32,
    pub zoom_max: f32,
    /// Постоянная времени плавного zoom (с); `0` — мгновенно.
    pub zoom_smoothing: f32,
    /// Длительность анимаций фокусировки/перестроения (с); `0` — без анимаций.
    pub anim_duration: f32,
    /// Анимировать переезд узлов при перераскладке.
    pub animate_layout: bool,
    /// Приглушать узлы/рёбра, не связанные с hovered/выбранными.
    pub dim_unrelated: bool,
    /// Подписи `T`/`F` у условных рёбер.
    pub edge_labels: bool,
    /// Пилюля статистики в углу.
    pub stats_overlay: bool,
    /// Подсказки `GraphView::hint` при наведении.
    pub tooltips: bool,
    pub tooltip_delay: f32,
    /// Текст для пустого графа.
    pub empty_text: &'static str,
    /// Tab/Shift+Tab по узлам.
    pub tab_navigation: bool,
    /// Вписать граф при первой раскладке и при каждой смене версии.
    pub fit_on_change: bool,
    /// Отступ при `fit` (экранные px).
    pub fit_padding: f32,
    /// Максимальный zoom при `fit`: маленький граф не раздувается до
    /// `zoom_max`.
    pub fit_max_zoom: f32,
    /// Параметры пульсации рёбер. `None` — фича полностью выключена, ни
    /// одного шейпа/пробуждения кадра. `Some` активирует проход и
    /// использует список пульсирующих рёбер из
    /// [`crate::GraphState::set_edge_pulse`] (или все — при `pulse_all`).
    pub pulse: Option<PulseConfig>,
    /// Пульсировать все видимые рёбра, не сверяясь с
    /// `GraphState::edge_pulses`. Требует `pulse: Some(..)`.
    pub pulse_all: bool,
}

impl Default for GraphConfig {
    fn default() -> Self {
        Self {
            layout: LayoutConfig::default(),
            input: InputConfig::default(),
            lod: LodConfig::default(),
            minimap: MinimapConfig::default(),
            grid: GridStyle::Dots,
            grid_step: 24.0,
            font_size: 12.0,
            line_h: None,
            node_padding: Vec2::new(8.0, 4.0),
            zoom_min: 0.05,
            zoom_max: 4.0,
            zoom_smoothing: 0.08,
            anim_duration: 0.25,
            animate_layout: true,
            dim_unrelated: true,
            edge_labels: false,
            stats_overlay: false,
            tooltips: true,
            tooltip_delay: 0.4,
            empty_text: "Граф пуст",
            tab_navigation: true,
            fit_on_change: false,
            fit_padding: 24.0,
            fit_max_zoom: 1.0,
            pulse: None,
            pulse_all: false,
        }
    }
}

impl GraphConfig {
    /// Высота строки тела.
    #[must_use]
    pub fn line_height(&self) -> f32 {
        self.line_h.unwrap_or(self.font_size + 4.0)
    }

    /// Высота шапки узла.
    #[must_use]
    pub fn header_height(&self) -> f32 {
        self.line_height() + 6.0
    }
}
