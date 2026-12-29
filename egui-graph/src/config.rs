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

impl LayoutConfig {
    /// Конечная копия для raw layout API: расстояния 0..65536, sweeps ≤32.
    #[must_use]
    pub fn normalized(&self) -> Self {
        use egui_mods_core::sanitize::clamp_or;
        let mut c = self.clone();
        let d = Self::default();
        let distance = |v, fallback| clamp_or(v, 0.0, 65536.0, fallback);
        c.node_gap = distance(c.node_gap, d.node_gap);
        c.layer_gap = distance(c.layer_gap, d.layer_gap);
        c.track_gap = distance(c.track_gap, d.track_gap);
        c.channel_gap = distance(c.channel_gap, d.channel_gap);
        c.edge_radius = distance(c.edge_radius, d.edge_radius);
        c.port_spacing = distance(c.port_spacing, d.port_spacing);
        c.component_gap = distance(c.component_gap, d.component_gap);
        c.min_node_width = clamp_or(c.min_node_width, 1.0, 65536.0, d.min_node_width);
        c.crossing_sweeps = c.crossing_sweeps.min(32);
        c
    }
}

/// Атомарный clipboard-бюджет. Ноль запрещает соответствующий экспорт;
/// превышение сообщает `copy_rejected`, не отправляя усечённый текст.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphCopyLimits {
    pub max_nodes: usize,
    pub max_bytes: usize,
}
impl Default for GraphCopyLimits {
    fn default() -> Self {
        Self {
            max_nodes: 4096,
            max_bytes: 8 * 1024 * 1024,
        }
    }
}

/// Раскладка ввода. [`InputConfig::preset`] задаёт умолчания `pan_lmb /
/// marquee_lmb / wheel_zooms`; дальше поля независимы.
#[derive(Clone, Debug)]
pub struct InputConfig {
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
    /// Разрешить перетаскивание узлов (opt-in, по умолчанию выключено;
    /// per-node — `GraphView::can_move`).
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
            pan_lmb,
            marquee_lmb,
            wheel_zooms,
            pan_inertia: false,
            snap_to_grid: None,
            auto_focus: true,
            auto_focus_steal: false,
            node_drag: false,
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

/// Уровни детализации. Пороги текста — в *физических пикселях* размера
/// шрифта (`font_size × zoom × pixels_per_point`), а не в zoom: читаемость
/// текста зависит от пикселей, а не от масштаба камеры и DPI.
#[derive(Clone, Debug)]
pub struct LodConfig {
    /// Ниже этого размера шрифта (px) тело рисуется полосками-строками.
    pub text_min_px: f32,
    /// Ниже этого размера шрифта (px) узел — только заливка цветом вида.
    pub header_min_px: f32,
    /// Ниже — рёбра без стрелок (zoom камеры).
    pub arrows_min_zoom: f32,
    /// Максимальный размер растеризации текста (физические px). Выше —
    /// галлея этого размера масштабируется трансформацией (крупный текст
    /// переносит растяжение, а атлас глифов не растёт).
    pub max_text_px: f32,
    /// Бюджет пересборки галлей на кадр во время анимации камеры (число
    /// галлей; `0` — без лимита). Остальной текст кадра рисуется из
    /// ближайшего имеющегося размера, пока не доберётся очередь.
    pub text_build_budget: usize,
}

impl Default for LodConfig {
    fn default() -> Self {
        Self {
            text_min_px: 6.0,
            header_min_px: 5.0,
            arrows_min_zoom: 0.25,
            max_text_px: 96.0,
            text_build_budget: 64,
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

/// Раскладка крупного графа в рабочем потоке.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundLayout {
    /// С какого размера (узлы + рёбра) считать в потоке. Меньшие графы
    /// считаются на месте, и раскладка готова в том же кадре.
    pub min_items: usize,
    /// Надпись на пустом холсте, пока считается первая раскладка; пустая
    /// строка — без надписи.
    pub text: &'static str,
}

impl Default for BackgroundLayout {
    fn default() -> Self {
        Self {
            min_items: 2_000,
            text: "Раскладка…",
        }
    }
}

/// Конфигурация виджета.
#[derive(Clone, Debug)]
pub struct GraphConfig {
    /// Ограничение library-owned вывода при Copy выбранных узлов.
    pub copy_limits: GraphCopyLimits,
    pub layout: LayoutConfig,
    /// Крупные графы раскладываются в рабочем потоке, чтобы окно не замирало
    /// (только `Layered`). `None` — всегда на месте: раскладка готова в том же
    /// кадре, где изменился граф.
    pub background_layout: Option<BackgroundLayout>,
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
    /// Остальные подписи: статистика и имена для экранного диктора.
    pub labels: crate::GraphLabels,
    /// Tab/Shift+Tab по узлам.
    pub tab_navigation: bool,
    /// Вписать граф при первой раскладке и при каждой перераскладке.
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
            copy_limits: GraphCopyLimits::default(),
            layout: LayoutConfig::default(),
            background_layout: Some(BackgroundLayout::default()),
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
            labels: crate::GraphLabels::russian(),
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
    /// Умолчания с английскими подписями: `labels`, `empty_text` и надпись
    /// фоновой раскладки.
    #[must_use]
    pub fn english() -> Self {
        Self {
            background_layout: Some(BackgroundLayout {
                text: "Laying out…",
                ..BackgroundLayout::default()
            }),
            empty_text: "Graph is empty",
            labels: crate::GraphLabels::english(),
            ..Self::default()
        }
    }
}

impl GraphConfig {
    /// Копия для кадра: конечные размеры, шрифт 1..128, zoom 0.001..64,
    /// высота строки 1..1024, расстояния до 65536, времена до 60 секунд.
    /// Исходная конфигурация потребителя не изменяется.
    #[must_use]
    pub fn normalized(&self) -> Self {
        use egui_mods_core::sanitize::clamp_or;
        let mut c = self.clone();
        let d = Self::default();
        let distance = |v, fallback| clamp_or(v, 0.0, 65536.0, fallback);
        c.font_size = clamp_or(c.font_size, 1.0, 128.0, d.font_size);
        c.line_h = c
            .line_h
            .map(|v| clamp_or(v, 1.0, 1024.0, c.font_size + 4.0));
        c.node_padding.x = distance(c.node_padding.x, d.node_padding.x);
        c.node_padding.y = distance(c.node_padding.y, d.node_padding.y);
        c.layout = c.layout.normalized();
        c.grid_step = clamp_or(c.grid_step, 1.0, 65536.0, d.grid_step);
        c.input.snap_to_grid = c.input.snap_to_grid.map(|v| clamp_or(v, 1.0, 65536.0, 1.0));
        (c.zoom_min, c.zoom_max) = crate::camera::zoom_limits(c.zoom_min, c.zoom_max);
        c.fit_max_zoom = clamp_or(
            c.fit_max_zoom,
            c.zoom_min,
            c.zoom_max,
            d.fit_max_zoom.clamp(c.zoom_min, c.zoom_max),
        );
        c.fit_padding = distance(c.fit_padding, d.fit_padding);
        c.zoom_smoothing = clamp_or(c.zoom_smoothing, 0.0, 60.0, d.zoom_smoothing);
        c.anim_duration = clamp_or(c.anim_duration, 0.0, 60.0, d.anim_duration);
        c.tooltip_delay = clamp_or(c.tooltip_delay, 0.0, 60.0, d.tooltip_delay);
        c.lod.text_min_px = clamp_or(c.lod.text_min_px, 0.0, 4096.0, d.lod.text_min_px);
        c.lod.header_min_px = clamp_or(c.lod.header_min_px, 0.0, 4096.0, d.lod.header_min_px);
        c.lod.max_text_px = clamp_or(c.lod.max_text_px, 8.0, 512.0, d.lod.max_text_px);
        c.lod.arrows_min_zoom = clamp_or(c.lod.arrows_min_zoom, 0.0, 64.0, d.lod.arrows_min_zoom);
        c.minimap.size.x = clamp_or(c.minimap.size.x, 20.0, 65536.0, d.minimap.size.x);
        c.minimap.size.y = clamp_or(c.minimap.size.y, 20.0, 65536.0, d.minimap.size.y);
        c.minimap.margin = distance(c.minimap.margin, d.minimap.margin);
        if let Some(p) = &mut c.pulse {
            let defaults = PulseConfig::default();
            p.period = clamp_or(p.period, 0.001, 60.0, defaults.period);
            p.dots = p.dots.min(32);
            p.dot_radius = clamp_or(p.dot_radius, 0.0, 128.0, defaults.dot_radius);
            p.min_zoom = clamp_or(p.min_zoom, 0.0, 64.0, defaults.min_zoom);
            p.jitter = clamp_or(p.jitter, 0.0, 1.0, defaults.jitter);
        }
        // max_body_lines/max_line_chars — явный договор о данных, не размеры paint.
        c
    }

    /// Высота строки тела.
    #[must_use]
    pub fn line_height(&self) -> f32 {
        let font = egui_mods_core::sanitize::clamp_or(self.font_size, 1.0, 128.0, 12.0);
        egui_mods_core::sanitize::clamp_or(
            self.line_h.unwrap_or(font + 4.0),
            1.0,
            1024.0,
            font + 4.0,
        )
    }

    /// Высота шапки узла.
    #[must_use]
    pub fn header_height(&self) -> f32 {
        self.line_height() + 6.0
    }
}
