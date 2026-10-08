//! Тема панели: все цвета, шрифты и строки интерфейса ([`ProfStrings`]).
//!
//! Поля — простые `Color32` / `FontId` / `f32` и набор строк,
//! сгруппированные на «хром» (фон, текст, сетка, линейка) и «семантику»
//! (зоны, кадры, сообщения, графики), чтобы мост палитры из
//! `egui-theme-kit` отображал токены один в один. Вложенные темы
//! [`TableTheme`] (статистика, дерево, сообщения) и [`TabTheme`]
//! (переключатель видов) — те же, что у самостоятельных виджетов.
//!
//! Цвет колсайта ([`ProfTheme::location_color`]): явный
//! `Location::color` важнее всего; иначе — стабильный хэш имени (или
//! категории, если она задана) → тон, насыщенность и светлота — из темы.
//! Хэш от строки, а не от `LocationId`, поэтому цвета одинаковы между
//! запусками и между файлами.

use egui::{Color32, FontId};
use egui_tabs::TabTheme;
use egui_vtable::TableTheme;
use prof_core::{Level, Location};

use crate::strings::ProfStrings;

/// Тема [`crate::prof_view`].
#[derive(Clone, Debug)]
pub struct ProfTheme {
    // ── Хром ────────────────────────────────────────────────────────────
    /// Фон панели.
    pub bg: Color32,
    /// Фон полос инструментов, заголовков видов и полосы кадров.
    pub strip_bg: Color32,
    /// Фон чётной дорожки.
    pub lane_bg: Color32,
    /// Фон нечётной дорожки.
    pub lane_bg_alt: Color32,
    /// Фон заголовка дорожки.
    pub lane_header_bg: Color32,
    /// Основной текст (имена дорожек, подписи).
    pub text: Color32,
    /// Второстепенный текст (числа, подсказки).
    pub text_weak: Color32,
    /// Вертикальная сетка линейки.
    pub grid: Color32,
    /// Разделители (между дорожками, видами).
    pub separator: Color32,
    /// Фон линейки времени.
    pub ruler_bg: Color32,
    /// Подписи линейки.
    pub ruler_text: Color32,
    /// Риски линейки.
    pub ruler_tick: Color32,
    /// Полоса прокрутки дорожек: дорожка.
    pub scroll_track: Color32,
    /// Полоса прокрутки дорожек: ползунок.
    pub scroll_thumb: Color32,
    /// Разделитель таймлайна и нижнего вида (под курсором — `accent`).
    pub splitter: Color32,
    /// Акцент: фокус, активный разделитель, выделенный диапазон.
    pub accent: Color32,
    /// Заливка диапазона, выделяемого перетаскиванием.
    pub range_fill: Color32,

    // ── Зоны ────────────────────────────────────────────────────────────
    /// Насыщенность цветов колсайтов (HSL, `0..=1`).
    pub bar_saturation: f32,
    /// Светлота цветов колсайтов (HSL, `0..=1`).
    pub bar_lightness: f32,
    /// Разброс светлоты внутри одной категории (`0..=0.3`): зоны одной
    /// категории одного тона, но различимы.
    pub bar_lightness_jitter: f32,
    /// Цвет колсайта без записи в таблице (`?`).
    pub bar_unknown: Color32,
    /// Слитая пачка субпиксельных зон.
    pub bar_merged: Color32,
    /// Скругление зон, px.
    pub bar_rounding: u8,
    /// Чернила подписи на светлой зоне (тёмные).
    pub text_on_light: Color32,
    /// Чернила подписи на тёмной зоне (светлые).
    pub text_on_dark: Color32,
    /// Контур зоны под курсором.
    pub hover_outline: Color32,
    /// Контур выделенной зоны.
    pub selected_outline: Color32,
    /// Контур зон выделенного колсайта.
    pub location_outline: Color32,
    /// Метка открытой (незакрытой) зоны — правый край.
    pub open_marker: Color32,
    /// Ограничения записи (колсайт выключен / прорежен, зоны
    /// отфильтрованы): текст пометок и подсказок — данные неполные
    /// намеренно.
    pub restricted: Color32,
    /// Ожидание блокировки (полоса в заголовке дорожки, вид «Блокировки»).
    pub lock_wait: Color32,
    /// Насколько гасить зоны, не прошедшие поиск: доля смешения с фоном
    /// дорожки (`0..=1`).
    pub search_dim: f32,

    // ── Кадры ───────────────────────────────────────────────────────────
    /// Линии отметок кадров на таймлайне.
    pub frame_marker: Color32,
    /// Подписи кадров на линейке.
    pub frame_label: Color32,
    /// Полоса кадров: фон.
    pub frame_bar_bg: Color32,
    /// Полоса кадров: кадр в бюджете.
    pub frame_normal: Color32,
    /// Полоса кадров: кадр сверх бюджета.
    pub frame_over_budget: Color32,
    /// Полоса кадров: кадры в текущем окне.
    pub frame_in_window: Color32,
    /// Полоса кадров: выделенный кадр / диапазон.
    pub frame_selected: Color32,
    /// Полоса кадров: линия бюджета.
    pub budget_line: Color32,

    // ── Миникарта ───────────────────────────────────────────────────────
    /// Фон миникарты.
    pub minimap_bg: Color32,
    /// Активность потоков на миникарте.
    pub minimap_activity: Color32,
    /// Заливка окна на миникарте.
    pub minimap_window: Color32,
    /// Рамка окна на миникарте.
    pub minimap_window_stroke: Color32,
    /// Ручки краёв рамки окна на миникарте (тянуть — длина окна); видны
    /// на фоне миникарты (≥ 3:1).
    pub minimap_handle: Color32,

    // ── Живой вид и оси ─────────────────────────────────────────────────
    /// Живой вид: точка кнопки «Живой», фон плашек «К живому» и
    /// «удержано».
    pub live_badge: Color32,
    /// Текст на [`ProfTheme::live_badge`] (читаемый, AA).
    pub live_badge_ink: Color32,
    /// Подписи осей Y (дорожки памяти, графики, полоса кадров) — текст,
    /// читаемый на фонах дорожек.
    pub axis_text: Color32,
    /// Линии сетки осей Y.
    pub axis_grid: Color32,
    /// Полоса кадров: засечка «обрезано» на столбике выше шкалы.
    pub frame_clipped: Color32,

    // ── Выделение и навигация ───────────────────────────────────────────
    /// Заливка выделенного диапазона времени и рамки масштаба
    /// (полупрозрачная, поверх зон).
    pub selection_fill: Color32,
    /// Края выделенного диапазона и рамки масштаба — графика, видимая на
    /// фонах дорожек (≥ 3:1).
    pub selection_edge: Color32,
    /// Флажки-закладки времени: значок и подпись на линейке (текст,
    /// читаемый на фоне линейки, AA), линия через дорожки.
    pub flag: Color32,
    /// Общий курсор времени: линия под указателем на таймлайне, полосе
    /// кадров и миникарте (≥ 3:1 на их фонах).
    pub cursor_line: Color32,

    // ── Графики и сообщения ─────────────────────────────────────────────
    /// Линия графика (`profile_plot!`).
    pub plot_line: Color32,
    /// Заливка под графиком.
    pub plot_fill: Color32,
    /// Линия счётчика (`profile_counter!`).
    pub counter_line: Color32,
    /// Сообщение уровня Trace.
    pub msg_trace: Color32,
    /// Сообщение уровня Debug.
    pub msg_debug: Color32,
    /// Сообщение уровня Info.
    pub msg_info: Color32,
    /// Сообщение уровня Warn.
    pub msg_warn: Color32,
    /// Сообщение уровня Error.
    pub msg_error: Color32,
    /// Чернила бейджа уровня сообщения в таблице.
    pub msg_badge_ink: Color32,

    // ── Память ──────────────────────────────────────────────────────────
    /// Линия занятой памяти (дорожка «вся память» на таймлайне).
    pub mem_line: Color32,
    /// Заливка под графиком занятой памяти.
    pub mem_fill: Color32,
    /// Пик занятой памяти: маркер на дорожке, ссылка в сводке вида
    /// «Память» (текст — читаемый на фонах панели).
    pub mem_peak: Color32,
    /// Утечки и рост без возврата: текст сводки, `net > 0` в таблице
    /// (читаемый на фонах панели).
    pub mem_leak: Color32,
    /// Столбики выделений (churn по кадрам, гистограмма размеров).
    pub mem_alloc: Color32,
    /// Освобождения (`net < 0` в таблице — текст, читаемый на фонах).
    pub mem_free: Color32,
    /// Линии пулов на таймлайне — по кругу в порядке появления пулов.
    pub mem_pools: [Color32; 6],
    /// Живые выделения: «живо» в списке выделений, живые байты в дереве
    /// стеков (текст, читаемый на фонах панели и таблицы).
    pub mem_live: Color32,
    /// Судьба неизвестна (до перезапуска учёта, потери событий): список
    /// выделений, сводка «неизвестно из-за потерь» (текст, читаемый).
    pub mem_unknown: Color32,

    // ── Стеки и исходник ────────────────────────────────────────────────
    /// Фон строки исходника, на которую указывает кадр (вид «Стек /
    /// Исходник»); текст таблицы (`table.fg`) на нём читается.
    pub source_line_bg: Color32,
    /// Счётчики на строках исходника (сколько раз строка в горячих стеках
    /// выбора) — текст, читаемый на фонах таблицы.
    pub source_count: Color32,
    /// Встроенные (inline) кадры стека — текст, читаемый на фонах панели и
    /// таблицы.
    pub stack_inline: Color32,
    /// Кадры без символов (`модуль+смещение`, причина — в подсказке) —
    /// текст, читаемый на фонах панели и таблицы.
    pub stack_unresolved: Color32,

    // ── Шрифты ──────────────────────────────────────────────────────────
    /// Подписи зон и флейм-графа.
    pub font_label: FontId,
    /// Заголовки дорожек, подсказки.
    pub font_ui: FontId,
    /// Линейка, числа полосы кадров.
    pub font_small: FontId,

    // ── Вложенные темы ──────────────────────────────────────────────────
    /// Таблицы (статистика, сообщения) и дерево вызовов.
    pub table: TableTheme,
    /// Переключатель видов.
    pub tabs: TabTheme,

    // ── Строки ──────────────────────────────────────────────────────────
    /// Строки интерфейса ([`ProfStrings::ru`] по умолчанию,
    /// [`ProfTheme::with_strings`] / [`ProfTheme::english`]). Мост палитры
    /// их не трогает.
    pub strings: ProfStrings,
}

impl Default for ProfTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl ProfTheme {
    /// Нормализует публичные размеры шрифтов, сохраняя семейства и исходную тему.
    /// Корректная тема возвращается без копирования палитры и строк.
    pub(crate) fn sanitized(&self) -> std::borrow::Cow<'_, Self> {
        let sizes = [&self.font_label, &self.font_ui, &self.font_small];
        if sizes
            .iter()
            .all(|f| f.size.is_finite() && f.size > 0.0 && f.size <= 512.0)
        {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut theme = self.clone();
        for (font, fallback) in [
            (&mut theme.font_label, 12.0),
            (&mut theme.font_ui, 13.0),
            (&mut theme.font_small, 11.0),
        ] {
            font.size = egui_mods_core::sanitize::positive_or(font.size, fallback).min(512.0);
        }
        std::borrow::Cow::Owned(theme)
    }

    /// Тёмная тема.
    #[must_use]
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(20, 21, 26),
            strip_bg: Color32::from_rgb(28, 29, 36),
            lane_bg: Color32::from_rgb(22, 23, 29),
            lane_bg_alt: Color32::from_rgb(26, 27, 34),
            lane_header_bg: Color32::from_rgb(33, 35, 44),
            text: Color32::from_rgb(222, 224, 232),
            text_weak: Color32::from_rgb(146, 150, 166),
            grid: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            separator: Color32::from_rgb(48, 50, 62),
            ruler_bg: Color32::from_rgb(30, 31, 39),
            ruler_text: Color32::from_rgb(170, 174, 190),
            ruler_tick: Color32::from_rgb(88, 92, 110),
            scroll_track: Color32::from_rgb(30, 31, 39),
            scroll_thumb: Color32::from_rgb(78, 82, 100),
            splitter: Color32::from_rgb(48, 50, 62),
            accent: Color32::from_rgb(110, 168, 255),
            range_fill: Color32::from_rgba_unmultiplied(110, 168, 255, 40),

            bar_saturation: 0.50,
            bar_lightness: 0.56,
            bar_lightness_jitter: 0.08,
            bar_unknown: Color32::from_rgb(120, 124, 138),
            bar_merged: Color32::from_rgb(96, 100, 118),
            bar_rounding: 2,
            text_on_light: Color32::from_rgb(18, 18, 22),
            text_on_dark: Color32::from_rgb(245, 246, 250),
            hover_outline: Color32::from_rgb(255, 255, 255),
            selected_outline: Color32::from_rgb(255, 208, 90),
            location_outline: Color32::from_rgb(255, 160, 60),
            open_marker: Color32::from_rgb(255, 110, 90),
            restricted: Color32::from_rgb(180, 160, 240),
            lock_wait: Color32::from_rgb(235, 90, 80),
            search_dim: 0.78,

            frame_marker: Color32::from_rgba_unmultiplied(255, 176, 72, 90),
            frame_label: Color32::from_rgb(230, 170, 90),
            frame_bar_bg: Color32::from_rgb(24, 25, 31),
            frame_normal: Color32::from_rgb(92, 176, 120),
            frame_over_budget: Color32::from_rgb(230, 96, 82),
            frame_in_window: Color32::from_rgb(120, 170, 255),
            frame_selected: Color32::from_rgb(255, 208, 90),
            budget_line: Color32::from_rgba_unmultiplied(255, 208, 90, 150),

            minimap_bg: Color32::from_rgb(24, 25, 31),
            minimap_activity: Color32::from_rgb(92, 120, 170),
            minimap_window: Color32::from_rgba_unmultiplied(110, 168, 255, 46),
            minimap_window_stroke: Color32::from_rgb(110, 168, 255),
            minimap_handle: Color32::from_rgb(200, 222, 255),

            live_badge: Color32::from_rgb(200, 56, 48),
            live_badge_ink: Color32::from_rgb(255, 255, 255),
            axis_text: Color32::from_rgb(160, 164, 180),
            axis_grid: Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            frame_clipped: Color32::from_rgb(250, 250, 255),

            selection_fill: Color32::from_rgba_unmultiplied(110, 168, 255, 38),
            selection_edge: Color32::from_rgb(140, 190, 255),
            flag: Color32::from_rgb(120, 220, 150),
            cursor_line: Color32::from_rgb(232, 234, 244),

            plot_line: Color32::from_rgb(120, 200, 255),
            plot_fill: Color32::from_rgba_unmultiplied(120, 200, 255, 28),
            counter_line: Color32::from_rgb(190, 150, 255),
            msg_trace: Color32::from_rgb(130, 134, 150),
            msg_debug: Color32::from_rgb(110, 170, 220),
            msg_info: Color32::from_rgb(110, 200, 140),
            msg_warn: Color32::from_rgb(240, 190, 70),
            msg_error: Color32::from_rgb(240, 90, 80),
            msg_badge_ink: Color32::from_rgb(16, 16, 20),

            mem_line: Color32::from_rgb(120, 210, 170),
            mem_fill: Color32::from_rgba_unmultiplied(120, 210, 170, 34),
            mem_peak: Color32::from_rgb(255, 196, 80),
            mem_leak: Color32::from_rgb(240, 110, 90),
            mem_alloc: Color32::from_rgb(110, 170, 240),
            mem_free: Color32::from_rgb(120, 200, 140),
            mem_pools: [
                Color32::from_rgb(120, 210, 170),
                Color32::from_rgb(110, 168, 255),
                Color32::from_rgb(235, 150, 90),
                Color32::from_rgb(200, 140, 235),
                Color32::from_rgb(230, 205, 90),
                Color32::from_rgb(110, 200, 225),
            ],
            mem_live: Color32::from_rgb(120, 180, 250),
            mem_unknown: Color32::from_rgb(225, 175, 95),

            source_line_bg: Color32::from_rgb(70, 58, 22),
            source_count: Color32::from_rgb(255, 196, 80),
            stack_inline: Color32::from_rgb(140, 200, 250),
            stack_unresolved: Color32::from_rgb(150, 152, 166),

            font_label: FontId::proportional(12.0),
            font_ui: FontId::proportional(13.0),
            font_small: FontId::proportional(11.0),

            table: TableTheme::default(),
            tabs: TabTheme::default(),

            strings: ProfStrings::ru(),
        }
    }

    /// Светлая тема.
    #[must_use]
    pub fn light() -> Self {
        let table = TableTheme {
            bg: Color32::from_rgb(250, 250, 252),
            fg: Color32::from_rgb(24, 26, 32),
            fg_dim: Color32::from_rgb(100, 104, 118),
            hair: Color32::from_black_alpha(28),
            selection: Color32::from_rgba_unmultiplied(40, 110, 220, 60),
            hover: Color32::from_rgba_unmultiplied(40, 110, 220, 26),
            header_bg: Color32::from_rgb(236, 237, 242),
            accent: Color32::from_rgb(40, 110, 220),
            ..TableTheme::default()
        };
        Self {
            bg: Color32::from_rgb(246, 247, 250),
            strip_bg: Color32::from_rgb(234, 236, 242),
            lane_bg: Color32::from_rgb(250, 250, 252),
            lane_bg_alt: Color32::from_rgb(243, 244, 248),
            lane_header_bg: Color32::from_rgb(228, 230, 238),
            text: Color32::from_rgb(24, 26, 32),
            text_weak: Color32::from_rgb(100, 104, 118),
            grid: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
            separator: Color32::from_rgb(208, 211, 222),
            ruler_bg: Color32::from_rgb(236, 237, 242),
            ruler_text: Color32::from_rgb(70, 74, 88),
            ruler_tick: Color32::from_rgb(160, 164, 180),
            scroll_track: Color32::from_rgb(232, 234, 240),
            scroll_thumb: Color32::from_rgb(170, 174, 190),
            splitter: Color32::from_rgb(208, 211, 222),
            accent: Color32::from_rgb(40, 110, 220),
            range_fill: Color32::from_rgba_unmultiplied(40, 110, 220, 36),

            bar_saturation: 0.58,
            bar_lightness: 0.66,
            bar_lightness_jitter: 0.08,
            bar_unknown: Color32::from_rgb(170, 174, 186),
            bar_merged: Color32::from_rgb(160, 164, 178),
            bar_rounding: 2,
            text_on_light: Color32::from_rgb(18, 18, 22),
            text_on_dark: Color32::from_rgb(250, 250, 252),
            hover_outline: Color32::from_rgb(20, 20, 24),
            selected_outline: Color32::from_rgb(214, 120, 0),
            location_outline: Color32::from_rgb(230, 90, 20),
            open_marker: Color32::from_rgb(210, 50, 40),
            restricted: Color32::from_rgb(98, 70, 180),
            lock_wait: Color32::from_rgb(190, 35, 35),
            search_dim: 0.75,

            frame_marker: Color32::from_rgba_unmultiplied(214, 120, 0, 90),
            frame_label: Color32::from_rgb(170, 90, 0),
            frame_bar_bg: Color32::from_rgb(240, 241, 246),
            frame_normal: Color32::from_rgb(70, 160, 100),
            frame_over_budget: Color32::from_rgb(214, 70, 60),
            frame_in_window: Color32::from_rgb(40, 110, 220),
            frame_selected: Color32::from_rgb(214, 140, 0),
            budget_line: Color32::from_rgba_unmultiplied(214, 120, 0, 170),

            minimap_bg: Color32::from_rgb(240, 241, 246),
            minimap_activity: Color32::from_rgb(120, 146, 196),
            minimap_window: Color32::from_rgba_unmultiplied(40, 110, 220, 40),
            minimap_window_stroke: Color32::from_rgb(40, 110, 220),
            minimap_handle: Color32::from_rgb(24, 78, 170),

            live_badge: Color32::from_rgb(196, 40, 34),
            live_badge_ink: Color32::from_rgb(255, 255, 255),
            axis_text: Color32::from_rgb(88, 92, 106),
            axis_grid: Color32::from_rgba_unmultiplied(0, 0, 0, 24),
            frame_clipped: Color32::from_rgb(20, 20, 24),

            selection_fill: Color32::from_rgba_unmultiplied(40, 110, 220, 34),
            selection_edge: Color32::from_rgb(30, 90, 200),
            flag: Color32::from_rgb(20, 116, 60),
            cursor_line: Color32::from_rgb(36, 38, 48),

            plot_line: Color32::from_rgb(20, 120, 200),
            plot_fill: Color32::from_rgba_unmultiplied(20, 120, 200, 30),
            counter_line: Color32::from_rgb(120, 70, 200),
            msg_trace: Color32::from_rgb(140, 144, 156),
            msg_debug: Color32::from_rgb(60, 130, 200),
            msg_info: Color32::from_rgb(50, 150, 90),
            msg_warn: Color32::from_rgb(210, 150, 20),
            msg_error: Color32::from_rgb(210, 50, 40),
            msg_badge_ink: Color32::from_rgb(255, 255, 255),

            mem_line: Color32::from_rgb(20, 130, 95),
            mem_fill: Color32::from_rgba_unmultiplied(20, 130, 95, 34),
            mem_peak: Color32::from_rgb(140, 80, 0),
            mem_leak: Color32::from_rgb(190, 50, 40),
            mem_alloc: Color32::from_rgb(40, 110, 210),
            mem_free: Color32::from_rgb(30, 120, 65),
            mem_pools: [
                Color32::from_rgb(20, 130, 95),
                Color32::from_rgb(40, 100, 210),
                Color32::from_rgb(190, 90, 20),
                Color32::from_rgb(140, 60, 190),
                Color32::from_rgb(140, 110, 0),
                Color32::from_rgb(0, 120, 150),
            ],
            mem_live: Color32::from_rgb(30, 95, 185),
            mem_unknown: Color32::from_rgb(145, 90, 0),

            source_line_bg: Color32::from_rgb(255, 236, 170),
            source_count: Color32::from_rgb(150, 88, 0),
            stack_inline: Color32::from_rgb(30, 90, 175),
            stack_unresolved: Color32::from_rgb(100, 102, 116),

            font_label: FontId::proportional(12.0),
            font_ui: FontId::proportional(13.0),
            font_small: FontId::proportional(11.0),

            table,
            tabs: TabTheme::default(),

            strings: ProfStrings::ru(),
        }
    }

    /// Та же тема с набором строк `strings` (язык панели; мост палитры
    /// строки не трогает — `prof_theme(palette).with_strings(..)`).
    #[must_use]
    pub fn with_strings(mut self, strings: ProfStrings) -> Self {
        self.strings = strings;
        self
    }

    /// Та же тема с английскими строками ([`ProfStrings::en`]):
    /// `ProfTheme::dark().english()`.
    #[must_use]
    pub fn english(self) -> Self {
        self.with_strings(ProfStrings::en())
    }

    /// Цвет колсайта: явный `Location::color`, иначе хэш имени (или
    /// категории) → тон; насыщенность и светлота — из темы. `None` —
    /// [`ProfTheme::bar_unknown`].
    #[must_use]
    pub fn location_color(&self, location: Option<&Location>) -> Color32 {
        let Some(loc) = location else {
            return self.bar_unknown;
        };
        if let Some(rgb) = loc.color {
            let [_, r, g, b] = rgb.to_be_bytes();
            return Color32::from_rgb(r, g, b);
        }
        let s = sanitize01(self.bar_saturation, 0.5);
        let l = sanitize01(self.bar_lightness, 0.55);
        let jitter = sanitize01(self.bar_lightness_jitter, 0.0).min(0.3);
        let (key, l) = if loc.category.is_empty() {
            (loc.name.as_ref(), l)
        } else if jitter == 0.0 {
            // Без разброса имя не влияет на результат. Не читаем большой
            // текст ради множителя ноль; диапазон светлоты остаётся прежним.
            (loc.category.as_ref(), l.clamp(0.05, 0.95))
        } else {
            // Тон — от категории, светлота чуть гуляет по имени.
            let n = fnv1a(loc.name.as_bytes());
            let t = (n >> 11) as f32 / (1u64 << 53) as f32; // 0..1
            (
                loc.category.as_ref(),
                (l + (t - 0.5) * 2.0 * jitter).clamp(0.05, 0.95),
            )
        };
        let h = fnv1a(key.as_bytes());
        // Тон — равномерно по кругу от старших 53 бит хэша.
        let hue = ((h >> 11) as f64 / (1u64 << 53) as f64 * 360.0) as f32;
        hsl(hue, s, l)
    }

    /// Цвет уровня сообщения.
    #[must_use]
    pub fn level_color(&self, level: Level) -> Color32 {
        match level {
            Level::Trace => self.msg_trace,
            Level::Debug => self.msg_debug,
            Level::Info => self.msg_info,
            Level::Warn => self.msg_warn,
            Level::Error => self.msg_error,
        }
    }

    /// Цвет пула учёта памяти по его номеру в порядке появления
    /// (`MemTrack::pools`): [`ProfTheme::mem_pools`] по кругу.
    #[must_use]
    pub fn pool_color(&self, index: usize) -> Color32 {
        self.mem_pools[index % self.mem_pools.len()]
    }
}

fn sanitize01(v: f32, default: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        default
    }
}

/// FNV-1a 64: стабилен между запусками и платформами.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    // Перемешивание хвоста: FNV слабо разводит старшие биты коротких строк.
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h
}

/// HSL → sRGB (`h` в градусах, `s`/`l` в `0..=1`).
pub(crate) fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(to(r), to(g), to(b))
}
