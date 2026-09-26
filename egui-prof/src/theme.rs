//! Тема панели: все цвета, шрифты и строки интерфейса.
//!
//! Поля — простые `Color32` / `FontId` / `f32` / `Cow<'static, str>`,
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

use std::borrow::Cow;

use egui::{Color32, FontId};
use egui_tabs::TabTheme;
use egui_vtable::TableTheme;
use prof_core::{Level, Location};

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
    /// Вкладка «Таймлайн».
    pub s_view_timeline: Cow<'static, str>,
    /// Вкладка «Флейм-граф».
    pub s_view_flame: Cow<'static, str>,
    /// Вкладка «Статистика».
    pub s_view_stats: Cow<'static, str>,
    /// Вкладка «Дерево вызовов».
    pub s_view_tree: Cow<'static, str>,
    /// Вкладка «Сообщения».
    pub s_view_messages: Cow<'static, str>,
    /// Кнопка паузы.
    pub s_pause: Cow<'static, str>,
    /// Кнопка продолжения записи.
    pub s_resume: Cow<'static, str>,
    /// Кнопка очистки.
    pub s_clear: Cow<'static, str>,
    /// Переключатель «следовать за хвостом».
    pub s_follow: Cow<'static, str>,
    /// Кнопка «вся история».
    pub s_fit: Cow<'static, str>,
    /// Кнопка сохранения `.prof`.
    pub s_save: Cow<'static, str>,
    /// Кнопка экспорта Chrome Trace.
    pub s_export: Cow<'static, str>,
    /// Подсказка поля поиска.
    pub s_search_hint: Cow<'static, str>,
    /// Меню потоков.
    pub s_threads: Cow<'static, str>,
    /// Пункт «показать все потоки».
    pub s_show_all: Cow<'static, str>,
    /// Пустой захват.
    pub s_empty: Cow<'static, str>,
    /// Суффикс числа зон дорожки.
    pub s_zones: Cow<'static, str>,
    /// Суффикс «потоков» в сводке.
    pub s_threads_count: Cow<'static, str>,
    /// «потеряно событий» в сводке.
    pub s_dropped: Cow<'static, str>,
    /// Подсказка пачки: «N зон».
    pub s_merged: Cow<'static, str>,
    /// «суммарно».
    pub s_sum: Cow<'static, str>,
    /// «всего» (total).
    pub s_total: Cow<'static, str>,
    /// «собственное» (self).
    pub s_self: Cow<'static, str>,
    /// «вызовов».
    pub s_count: Cow<'static, str>,
    /// «кадра».
    pub s_of_frame: Cow<'static, str>,
    /// «окна».
    pub s_of_window: Cow<'static, str>,
    /// «поток».
    pub s_thread: Cow<'static, str>,
    /// «аргумент».
    pub s_arg: Cow<'static, str>,
    /// «открыта».
    pub s_open: Cow<'static, str>,
    /// «без конца (потеря)».
    pub s_orphan: Cow<'static, str>,
    /// «рекурсия».
    pub s_recursive: Cow<'static, str>,
    /// «разрыв записи».
    pub s_gap: Cow<'static, str>,
    /// «Кадр».
    pub s_frame: Cow<'static, str>,
    /// «Кадры» — выбор набора кадров.
    pub s_frame_set: Cow<'static, str>,
    /// Меню: приблизить.
    pub s_zoom_to: Cow<'static, str>,
    /// Меню: к исходнику.
    pub s_go_to_source: Cow<'static, str>,
    /// Меню: выделить колсайт.
    pub s_select_location: Cow<'static, str>,
    /// Меню: свернуть дорожку.
    pub s_collapse: Cow<'static, str>,
    /// Меню: развернуть дорожку.
    pub s_expand: Cow<'static, str>,
    /// Меню: закрепить дорожку сверху.
    pub s_pin: Cow<'static, str>,
    /// Меню: открепить.
    pub s_unpin: Cow<'static, str>,
    /// Меню: скрыть дорожку.
    pub s_hide: Cow<'static, str>,
    /// Статистика: по окну.
    pub s_scope_window: Cow<'static, str>,
    /// Статистика: по всей истории.
    pub s_scope_history: Cow<'static, str>,
    /// «Все потоки».
    pub s_all_threads: Cow<'static, str>,
    /// Дерево: сверху вниз.
    pub s_top_down: Cow<'static, str>,
    /// Дерево: снизу вверх.
    pub s_bottom_up: Cow<'static, str>,
    /// Флейм-граф: сброс фокуса.
    pub s_reset_focus: Cow<'static, str>,
    /// Колонки: имя.
    pub s_col_name: Cow<'static, str>,
    /// Колонки: число вызовов.
    pub s_col_count: Cow<'static, str>,
    /// Колонки: total.
    pub s_col_total: Cow<'static, str>,
    /// Колонки: self.
    pub s_col_self: Cow<'static, str>,
    /// Колонки: доля self.
    pub s_col_pct: Cow<'static, str>,
    /// Колонки: среднее.
    pub s_col_mean: Cow<'static, str>,
    /// Колонки: минимум.
    pub s_col_min: Cow<'static, str>,
    /// Колонки: максимум.
    pub s_col_max: Cow<'static, str>,
    /// Колонки: p95.
    pub s_col_p95: Cow<'static, str>,
    /// Колонки: время.
    pub s_col_time: Cow<'static, str>,
    /// Колонки: поток.
    pub s_col_thread: Cow<'static, str>,
    /// Колонки: уровень.
    pub s_col_level: Cow<'static, str>,
    /// Колонки: текст.
    pub s_col_text: Cow<'static, str>,
    /// Имя дорожки таймлайна для AccessKit.
    pub s_a11y_timeline: Cow<'static, str>,
    /// Имя полосы кадров для AccessKit.
    pub s_a11y_frames: Cow<'static, str>,
    /// Имя миникарты для AccessKit.
    pub s_a11y_minimap: Cow<'static, str>,
    /// Имя флейм-графа для AccessKit.
    pub s_a11y_flame: Cow<'static, str>,
    /// Колсайт выключен.
    pub s_state_off: Cow<'static, str>,
    /// Колсайт прорежен (далее «1/N»).
    pub s_state_sampled: Cow<'static, str>,
    /// Причина ограничения: вызов API.
    pub s_reason_api: Cow<'static, str>,
    /// Причина ограничения: правило по маске имени.
    pub s_reason_rule: Cow<'static, str>,
    /// Причина ограничения: авто-приглушение.
    pub s_reason_auto: Cow<'static, str>,
    /// Причина ограничения: задано до подключения (снимок).
    pub s_reason_snapshot: Cow<'static, str>,
    /// Единица частоты вызовов.
    pub s_calls_per_s: Cow<'static, str>,
    /// «среднее».
    pub s_mean: Cow<'static, str>,
    /// Выброшено фильтром коротких зон (далее число).
    pub s_filtered: Cow<'static, str>,
    /// Сводка: колсайтов с ограничениями (после числа).
    pub s_restricted: Cow<'static, str>,
    /// Заголовок подсказки: ограниченные колсайты.
    pub s_restricted_title: Cow<'static, str>,
    /// Заголовок подсказки: отфильтрованные короткие зоны.
    pub s_filtered_title: Cow<'static, str>,
    /// Пояснение: что значат ограничения для статистики.
    pub s_restricted_note: Cow<'static, str>,
    /// «и ещё» (далее число).
    pub s_and_more: Cow<'static, str>,
    /// Вид: выводы правил (insights).
    pub s_view_insights: Cow<'static, str>,
    /// Вид: «найти зону».
    pub s_view_find: Cow<'static, str>,
    /// Вид: сравнение с базой.
    pub s_view_compare: Cow<'static, str>,
    /// Кнопка: пересчитать.
    pub s_recompute: Cow<'static, str>,
    /// Флажок: пересчитывать при новых данных.
    pub s_auto: Cow<'static, str>,
    /// Идёт фоновый расчёт.
    pub s_computing: Cow<'static, str>,
    /// «расчёт» (далее длительность).
    pub s_took: Cow<'static, str>,
    /// «с назад» (после числа секунд).
    pub s_seconds_ago: Cow<'static, str>,
    /// Данные неполные (потери).
    pub s_incomplete: Cow<'static, str>,
    /// Вид ещё не посчитан.
    pub s_empty_view: Cow<'static, str>,
    /// Выводов нет.
    pub s_no_insights: Cow<'static, str>,
    /// Колонки: уровень вывода.
    pub s_col_severity: Cow<'static, str>,
    /// Колонки: правило.
    pub s_col_rule: Cow<'static, str>,
    /// Колонки: вывод.
    pub s_col_title: Cow<'static, str>,
    /// «окно» (ссылка на интервал).
    pub s_window: Cow<'static, str>,
    /// «зона» (ссылка на зону).
    pub s_zone: Cow<'static, str>,
    /// «Найти зону»: искать выделенный колсайт.
    pub s_find_selected: Cow<'static, str>,
    /// «Найти зону»: искать по имени.
    pub s_find_by_name: Cow<'static, str>,
    /// «Найти зону»: подсказка поля имени.
    pub s_find_hint: Cow<'static, str>,
    /// «Найти зону»: колсайт не выделен.
    pub s_find_none: Cow<'static, str>,
    /// «Найти зону»: что сделать.
    pub s_find_prompt: Cow<'static, str>,
    /// Предыдущий экземпляр (до середины окна).
    pub s_prev: Cow<'static, str>,
    /// Следующий экземпляр (после середины окна).
    pub s_next: Cow<'static, str>,
    /// Колонки: длительность.
    pub s_col_duration: Cow<'static, str>,
    /// «экземпляров» (после числа).
    pub s_instances: Cow<'static, str>,
    /// «фризы».
    pub s_hitches: Cow<'static, str>,
    /// Сравнение: хуже.
    pub s_verdict_regression: Cow<'static, str>,
    /// Сравнение: лучше.
    pub s_verdict_improvement: Cow<'static, str>,
    /// Сравнение: в пределах шума.
    pub s_verdict_unchanged: Cow<'static, str>,
    /// Сравнение: только в новом.
    pub s_verdict_added: Cow<'static, str>,
    /// Сравнение: только в базе.
    pub s_verdict_removed: Cow<'static, str>,
    /// Метрика сравнения: на вызов.
    pub s_metric_per_call: Cow<'static, str>,
    /// Метрика сравнения: на кадр.
    pub s_metric_per_frame: Cow<'static, str>,
    /// Колонки: база.
    pub s_col_base: Cow<'static, str>,
    /// Колонки: сейчас.
    pub s_col_new: Cow<'static, str>,
    /// Колонки: Δ вызовов.
    pub s_col_calls_delta: Cow<'static, str>,
    /// Колонки: вывод сравнения.
    pub s_col_verdict: Cow<'static, str>,
    /// Кнопка: текущая история как база.
    pub s_baseline_current: Cow<'static, str>,
    /// Кнопка: загрузить базу.
    pub s_baseline_load: Cow<'static, str>,
    /// Кнопка: убрать базу.
    pub s_baseline_clear: Cow<'static, str>,
    /// Подпись базы-снимка.
    pub s_baseline_snapshot: Cow<'static, str>,
    /// Нет базы для сравнения.
    pub s_baseline_prompt: Cow<'static, str>,
    /// Ожидание блокировки (подсказка).
    pub s_lock_wait: Cow<'static, str>,
    /// «держал».
    pub s_held_by: Cow<'static, str>,
    /// Подсказка слитого участка ожиданий: «ожиданий слито» N.
    pub s_merged_waits: Cow<'static, str>,
    /// Подсказка: клик приближает.
    pub s_click_to_zoom: Cow<'static, str>,
    /// Ожидание идёт (не закончилось к концу истории).
    pub s_ongoing: Cow<'static, str>,
    /// Фоновый расчёт упал (перед текстом ошибки).
    pub s_job_failed: Cow<'static, str>,
    /// Шапка вида: новый расчёт не удался, показан прежний результат.
    pub s_result_stale: Cow<'static, str>,
    /// Вид: блокировки.
    pub s_view_locks: Cow<'static, str>,
    /// Колонки: блокировка.
    pub s_col_lock: Cow<'static, str>,
    /// Колонки: захватов.
    pub s_col_acquisitions: Cow<'static, str>,
    /// Колонки: с ожиданием.
    pub s_col_contended: Cow<'static, str>,
    /// Колонки: ожидание Σ.
    pub s_col_wait_total: Cow<'static, str>,
    /// Колонки: ожидание max.
    pub s_col_wait_max: Cow<'static, str>,
    /// Колонки: удержание Σ.
    pub s_col_hold_total: Cow<'static, str>,
    /// Колонки: удержание max.
    pub s_col_hold_max: Cow<'static, str>,
    /// Группировка: по имени.
    pub s_by_name: Cow<'static, str>,
    /// Группировка: по экземплярам.
    pub s_by_instance: Cow<'static, str>,
    /// «с конкуренцией» (после числа).
    pub s_with_contention: Cow<'static, str>,
    /// Нет блокировок.
    pub s_no_locks: Cow<'static, str>,
    /// Худшее ожидание.
    pub s_worst_wait: Cow<'static, str>,
    /// Самое долгое удержание.
    pub s_longest_hold: Cow<'static, str>,
    /// Места захвата с ожиданием.
    pub s_wait_sites: Cow<'static, str>,
    /// Держатели, из-за которых ждали.
    pub s_blockers: Cow<'static, str>,
    /// Меню: все экземпляры колсайта («Найти зону»).
    pub s_find_all: Cow<'static, str>,
    /// Меню: выключить запись колсайта.
    pub s_callsite_off: Cow<'static, str>,
    /// Меню: выборка колсайта.
    pub s_callsite_sample: Cow<'static, str>,
    /// Меню: снова записывать колсайт.
    pub s_callsite_on: Cow<'static, str>,
    /// Вид: память.
    pub s_view_memory: Cow<'static, str>,
    /// Нет записей памяти.
    pub s_no_memory: Cow<'static, str>,
    /// Сводка: занятая память на конец окна.
    pub s_mem_live: Cow<'static, str>,
    /// Сводка: «на начало» (занятая память на начало окна).
    pub s_mem_at_start: Cow<'static, str>,
    /// Сводка: пик окна (ссылка на момент).
    pub s_mem_peak: Cow<'static, str>,
    /// Сводка: пик за всё время приёма.
    pub s_mem_peak_all: Cow<'static, str>,
    /// «выделений» (после числа).
    pub s_mem_allocs: Cow<'static, str>,
    /// «освобождений» (после числа).
    pub s_mem_frees: Cow<'static, str>,
    /// «перевыделений» (после числа).
    pub s_mem_reallocs: Cow<'static, str>,
    /// «выделено» (перед байтами).
    pub s_mem_allocated: Cow<'static, str>,
    /// «освобождено» (перед байтами).
    pub s_mem_freed: Cow<'static, str>,
    /// Churn: «выделений на кадр».
    pub s_mem_per_frame: Cow<'static, str>,
    /// Живое «неизвестной судьбы» (до перезапуска учёта).
    pub s_mem_uncertain: Cow<'static, str>,
    /// Учёт по выборке: «семплинг, шаг» (далее байты).
    pub s_mem_sampled: Cow<'static, str>,
    /// Целостность: освобождений без выделения после начала учёта
    /// (аномалия; далее число).
    pub s_mem_unknown_frees: Cow<'static, str>,
    /// Подсказка к [`ProfTheme::s_mem_unknown_frees`].
    pub s_mem_unknown_frees_hint: Cow<'static, str>,
    /// Целостность: освобождений блоков, выделенных до начала учёта (не
    /// аномалия; далее число).
    pub s_mem_pre_start_frees: Cow<'static, str>,
    /// Подсказка к [`ProfTheme::s_mem_pre_start_frees`].
    pub s_mem_pre_start_frees_hint: Cow<'static, str>,
    /// Целостность: потерянных освобождений.
    pub s_mem_missed_frees: Cow<'static, str>,
    /// Фильтр: все пулы.
    pub s_all_pools: Cow<'static, str>,
    /// Раздел: колсайты зон.
    pub s_mem_tab_callsites: Cow<'static, str>,
    /// Раздел: утечки.
    pub s_mem_tab_leaks: Cow<'static, str>,
    /// Раздел: кадры (churn).
    pub s_mem_tab_frames: Cow<'static, str>,
    /// Раздел: распределение размеров.
    pub s_mem_tab_sizes: Cow<'static, str>,
    /// Раздел: пулы.
    pub s_mem_tab_pools: Cow<'static, str>,
    /// Колонки: выделений.
    pub s_col_allocs: Cow<'static, str>,
    /// Колонки: выделено байт.
    pub s_col_alloc_bytes: Cow<'static, str>,
    /// Колонки: освобождений.
    pub s_col_frees: Cow<'static, str>,
    /// Колонки: освобождено байт.
    pub s_col_free_bytes: Cow<'static, str>,
    /// Колонки: выделено − освобождено.
    pub s_col_net: Cow<'static, str>,
    /// Колонки: живых выделений на конец.
    pub s_col_live: Cow<'static, str>,
    /// Колонки: живых байт на конец.
    pub s_col_live_bytes: Cow<'static, str>,
    /// Колонки: наибольшее число выделений в одном кадре.
    pub s_col_per_frame_max: Cow<'static, str>,
    /// Колонки: стек (или зона) группы утечек.
    pub s_col_stack: Cow<'static, str>,
    /// Колонки: пул.
    pub s_col_pool: Cow<'static, str>,
    /// Колонки: байт.
    pub s_col_bytes: Cow<'static, str>,
    /// Колонки: старейшее выделение группы.
    pub s_col_oldest: Cow<'static, str>,
    /// Колонки: занято на конец окна.
    pub s_col_live_end: Cow<'static, str>,
    /// Колонки: пик окна.
    pub s_col_peak: Cow<'static, str>,
    /// Утечки: выделения окна, живые на его конец.
    pub s_leaks_live: Cow<'static, str>,
    /// Утечки: рост без возврата по последним кадрам.
    pub s_leaks_growth: Cow<'static, str>,
    /// Группировка утечек: по стеку.
    pub s_group_stack: Cow<'static, str>,
    /// Группировка утечек: по зоне выделения.
    pub s_group_callsite: Cow<'static, str>,
    /// «рост без возврата» (сводка, далее байты).
    pub s_growth: Cow<'static, str>,
    /// «растёт в» (далее число кадров).
    pub s_growth_rising: Cow<'static, str>,
    /// Утечек нет.
    pub s_no_leaks: Cow<'static, str>,
    /// Роста без возврата нет.
    pub s_no_growth: Cow<'static, str>,
    /// Кнопка: копировать стек.
    pub s_copy_stack: Cow<'static, str>,
    /// У выделения нет стека (как включить).
    pub s_no_stack: Cow<'static, str>,
    /// Ссылка: к старейшему выделению группы.
    pub s_goto_alloc: Cow<'static, str>,
    /// Размеры: считать по числу выделений.
    pub s_by_count: Cow<'static, str>,
    /// Размеры: считать по байтам.
    pub s_by_bytes: Cow<'static, str>,
    /// Выделения вне зон.
    pub s_outside_zones: Cow<'static, str>,
    /// Имя общего пула кучи (пул 0).
    pub s_heap: Cow<'static, str>,
    /// Дорожка таймлайна: вся память (сумма пулов).
    pub s_mem_total: Cow<'static, str>,
    /// Подсказка: клик — окно на кадр.
    pub s_click_frame: Cow<'static, str>,
    /// Меню дорожки памяти: открыть вид «Память» по этому пулу.
    pub s_open_memory: Cow<'static, str>,
    /// Пустой раздел («нет данных в окне»).
    pub s_mem_empty_window: Cow<'static, str>,
    /// Кнопка: фильтр вида «Память» — только этот пул.
    pub s_mem_only_pool: Cow<'static, str>,
    /// Раздел: дерево стеков выделений.
    pub s_mem_tab_stacks: Cow<'static, str>,
    /// Раздел: список отдельных выделений.
    pub s_mem_tab_allocs: Cow<'static, str>,
    /// Сводка: живые «судьба неизвестна из-за потерь» (далее число).
    pub s_mem_lost: Cow<'static, str>,
    /// Сводка: освобождений без выделения в потоке с потерями.
    pub s_mem_lost_frees: Cow<'static, str>,
    /// Утечки: «групп» (после числа).
    pub s_leak_groups: Cow<'static, str>,
    /// Утечки: «показаны первые» (далее число групп).
    pub s_shown_first: Cow<'static, str>,
    /// Фильтр: все выделения.
    pub s_allocs_all: Cow<'static, str>,
    /// Фильтр: только живые на конец окна.
    pub s_allocs_live: Cow<'static, str>,
    /// Фильтр: минимальный размер выделения.
    pub s_min_size: Cow<'static, str>,
    /// Узел дерева стеков без записанного стека.
    pub s_no_stack_node: Cow<'static, str>,
    /// Колонки: кадр стека.
    pub s_col_frame: Cow<'static, str>,
    /// Колонки: байт выделено стеками, кончающимися на узле.
    pub s_col_self_bytes: Cow<'static, str>,
    /// Колонки: размер блока.
    pub s_col_size: Cow<'static, str>,
    /// Колонки: адрес блока.
    pub s_col_address: Cow<'static, str>,
    /// Колонки: состояние выделения.
    pub s_col_state: Cow<'static, str>,
    /// Колонки: время жизни выделения.
    pub s_col_lifetime: Cow<'static, str>,
    /// Состояние: живо на конец истории.
    pub s_alloc_live: Cow<'static, str>,
    /// Состояние: освобождено.
    pub s_alloc_freed: Cow<'static, str>,
    /// Состояние: судьба неизвестна.
    pub s_alloc_unknown: Cow<'static, str>,
    /// Кнопка: окно таймлайна на момент.
    pub s_goto_moment: Cow<'static, str>,
    /// Кнопка: показать стек в дереве стеков.
    pub s_stack_in_tree: Cow<'static, str>,
    /// Нет выделений по фильтру.
    pub s_no_allocs: Cow<'static, str>,
    /// Нет стеков по фильтру.
    pub s_no_stacks: Cow<'static, str>,

    // ── Стек / Исходник ─────────────────────────────────────────────────
    /// Вкладка: стек выбранного объекта и исходник.
    pub s_view_source: Cow<'static, str>,
    /// Вид «Стек / Исходник» без выбора — как выбрать.
    pub s_src_no_subject: Cow<'static, str>,
    /// У объекта нет стека — как включить.
    pub s_src_no_stack: Cow<'static, str>,
    /// Заголовок: стек по id.
    pub s_src_subject_stack: Cow<'static, str>,
    /// Заголовок: стек зоны.
    pub s_src_subject_zone: Cow<'static, str>,
    /// Заголовок: стек сообщения.
    pub s_src_subject_message: Cow<'static, str>,
    /// Заголовок: стек ожидания блокировки.
    pub s_src_subject_wait: Cow<'static, str>,
    /// Заголовок: только файл исходника (без стека).
    pub s_src_subject_file: Cow<'static, str>,
    /// Объект ушёл из истории (удержание) или не найден.
    pub s_src_gone: Cow<'static, str>,
    /// Горячие стеки: откуда вызывается (меню, кнопки, заголовок).
    pub s_hot_stacks: Cow<'static, str>,
    /// Горячие стеки сообщений (заголовок).
    pub s_hot_messages: Cow<'static, str>,
    /// Горячие стеки ожиданий блокировок (заголовок).
    pub s_hot_waits: Cow<'static, str>,
    /// Горячих стеков нет (у событий нет стеков).
    pub s_hot_none: Cow<'static, str>,
    /// «со стеком» (доля событий со стеком).
    pub s_hot_coverage: Cow<'static, str>,
    /// «без стека» (событий без стека).
    pub s_hot_without: Cow<'static, str>,
    /// Меню / кнопка: стек зоны.
    pub s_stack_of_zone: Cow<'static, str>,
    /// Меню / кнопка: стек сообщения.
    pub s_stack_of_message: Cow<'static, str>,
    /// Меню / кнопка: стек ожидания.
    pub s_stack_of_wait: Cow<'static, str>,
    /// Кнопка: открыть в «Стек / Исходник».
    pub s_open_stack: Cow<'static, str>,
    /// Кнопка: открыть файл в IDE ([`crate::ProfEvents::source_jump`]).
    pub s_open_in_ide: Cow<'static, str>,
    /// Переключатель: показать служебные кадры профайлера в стеках.
    pub s_show_internal: Cow<'static, str>,
    /// Подсказка: «Открыть в IDE» недоступно — файл не найден на диске.
    pub s_ide_needs_file: Cow<'static, str>,
    /// Горячие стеки: «учтено» (далее «N из M групп · X % событий») —
    /// счётчики строк исходника по самым тяжёлым группам.
    pub s_hot_counted: Cow<'static, str>,
    /// … «групп».
    pub s_hot_groups: Cow<'static, str>,
    /// … «событий».
    pub s_hot_events: Cow<'static, str>,
    /// Исходник: путь из данных — сетевой (UNC) или устройство, не читается
    /// без разрешения ([`crate::ProfState::set_allow_remote_sources`]).
    pub s_src_remote: Cow<'static, str>,
    /// Исходник: строка обрезана при показе (далее — длина).
    pub s_src_line_cut: Cow<'static, str>,
    /// Подсказка к кадру: двойной клик — в IDE.
    pub s_ide_hint: Cow<'static, str>,
    /// Подсказка к узлу дерева стеков: двойной клик — «Стек / Исходник».
    pub s_open_stack_hint: Cow<'static, str>,
    /// Колонки: функция кадра.
    pub s_col_function: Cow<'static, str>,
    /// Колонки: файл и строка кадра.
    pub s_col_location: Cow<'static, str>,
    /// Колонки: модуль кадра.
    pub s_col_module: Cow<'static, str>,
    /// Колонки: событий со стеком.
    pub s_col_events: Cow<'static, str>,
    /// Колонки: доля.
    pub s_col_share: Cow<'static, str>,
    /// Колонки: потоков.
    pub s_col_threads: Cow<'static, str>,
    /// Колонки: строка исходника (номер).
    pub s_col_line: Cow<'static, str>,
    /// Колонки: счётчик строки исходника.
    pub s_col_hits: Cow<'static, str>,
    /// Пометка встроенного кадра.
    pub s_inline: Cow<'static, str>,
    /// «ещё» (далее — число кадров стека).
    pub s_stack_more: Cow<'static, str>,
    /// «кадров» (после числа).
    pub s_frames: Cow<'static, str>,
    /// Подпись строки стека в подсказке («стек»).
    pub s_stack: Cow<'static, str>,
    /// Файл исходника не найден (далее путь).
    pub s_src_not_found: Cow<'static, str>,
    /// «Искали:» (далее пути поиска).
    pub s_src_tried: Cow<'static, str>,
    /// Подсказка: переотображение путей для сборок с другой машины.
    pub s_src_map_hint: Cow<'static, str>,
    /// У кадра нет файла (нет символов или строк).
    pub s_src_no_file: Cow<'static, str>,
    /// Исходник читается.
    pub s_src_loading: Cow<'static, str>,
    /// Файл больше предела просмотра.
    pub s_src_too_big: Cow<'static, str>,
    /// Счётчики строк — по горячим стекам.
    pub s_src_counts_hot: Cow<'static, str>,
    /// Счётчики строк — по одному стеку.
    pub s_src_counts_stack: Cow<'static, str>,
    /// «строка» (заголовок исходника).
    pub s_src_line: Cow<'static, str>,
    /// Символизация не подключена: кадры — `модуль+смещение`.
    pub s_sym_off: Cow<'static, str>,
    /// Символы в очереди (далее число адресов).
    pub s_sym_pending: Cow<'static, str>,
    /// Кадр ждёт символов.
    pub s_sym_resolving: Cow<'static, str>,
    /// Причина: файл модуля не найден.
    pub s_sym_module_not_found: Cow<'static, str>,
    /// Причина: файл модуля — другая сборка.
    pub s_sym_module_mismatch: Cow<'static, str>,
    /// Причина: PDB не найден.
    pub s_sym_pdb_not_found: Cow<'static, str>,
    /// Причина: PDB не совпадает с модулем.
    pub s_sym_pdb_mismatch: Cow<'static, str>,
    /// Символы: найденный модуль или PDB — другая сборка (идентичность из
    /// записи не совпала).
    pub s_sym_build_mismatch: Cow<'static, str>,
    /// Символы: путь из данных отвергнут (сетевой, устройство).
    pub s_sym_path_rejected: Cow<'static, str>,
    /// Причина: нет отладочной информации.
    pub s_sym_no_debug_info: Cow<'static, str>,
    /// Причина: нет символа по адресу.
    pub s_sym_no_symbol: Cow<'static, str>,
    /// Причина: адрес вне модулей записи.
    pub s_sym_outside: Cow<'static, str>,
    /// Причина: прочая ошибка (далее текст).
    pub s_sym_error: Cow<'static, str>,
    /// Имя — ближайший экспорт (может быть неточным).
    pub s_sym_export: Cow<'static, str>,
    /// У сообщения нет стека — как включить.
    pub s_msg_no_stack: Cow<'static, str>,
    /// У ожидания нет стека — как включить.
    pub s_wait_no_stack: Cow<'static, str>,
}

impl Default for ProfTheme {
    fn default() -> Self {
        Self::dark()
    }
}

fn b(s: &'static str) -> Cow<'static, str> {
    Cow::Borrowed(s)
}

impl ProfTheme {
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

            ..Self::strings_ru()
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

            ..Self::strings_ru()
        }
    }

    /// Строки интерфейса (русский) поверх тёмной палитры-заглушки; сами
    /// цвета заменяют [`ProfTheme::dark`] / [`ProfTheme::light`].
    fn strings_ru() -> Self {
        let c = Color32::PLACEHOLDER;
        Self {
            bg: c,
            strip_bg: c,
            lane_bg: c,
            lane_bg_alt: c,
            lane_header_bg: c,
            text: c,
            text_weak: c,
            grid: c,
            separator: c,
            ruler_bg: c,
            ruler_text: c,
            ruler_tick: c,
            scroll_track: c,
            scroll_thumb: c,
            splitter: c,
            accent: c,
            range_fill: c,
            bar_saturation: 0.5,
            bar_lightness: 0.5,
            bar_lightness_jitter: 0.0,
            bar_unknown: c,
            bar_merged: c,
            bar_rounding: 0,
            text_on_light: c,
            text_on_dark: c,
            hover_outline: c,
            selected_outline: c,
            location_outline: c,
            open_marker: c,
            restricted: c,
            lock_wait: c,
            search_dim: 0.5,
            frame_marker: c,
            frame_label: c,
            frame_bar_bg: c,
            frame_normal: c,
            frame_over_budget: c,
            frame_in_window: c,
            frame_selected: c,
            budget_line: c,
            minimap_bg: c,
            minimap_activity: c,
            minimap_window: c,
            minimap_window_stroke: c,
            plot_line: c,
            plot_fill: c,
            counter_line: c,
            msg_trace: c,
            msg_debug: c,
            msg_info: c,
            msg_warn: c,
            msg_error: c,
            msg_badge_ink: c,
            mem_line: c,
            mem_fill: c,
            mem_peak: c,
            mem_leak: c,
            mem_alloc: c,
            mem_free: c,
            mem_pools: [c; 6],
            mem_live: c,
            mem_unknown: c,
            source_line_bg: c,
            source_count: c,
            stack_inline: c,
            stack_unresolved: c,
            font_label: FontId::proportional(12.0),
            font_ui: FontId::proportional(13.0),
            font_small: FontId::proportional(11.0),
            table: TableTheme::default(),
            tabs: TabTheme::default(),

            s_view_timeline: b("Таймлайн"),
            s_view_flame: b("Флейм-граф"),
            s_view_stats: b("Статистика"),
            s_view_tree: b("Дерево вызовов"),
            s_view_messages: b("Сообщения"),
            s_pause: b("Пауза"),
            s_resume: b("Запись"),
            s_clear: b("Очистить"),
            s_follow: b("За хвостом"),
            s_fit: b("Вся история"),
            s_save: b("Сохранить…"),
            s_export: b("Chrome Trace…"),
            s_search_hint: b("фильтр зон"),
            s_threads: b("Потоки"),
            s_show_all: b("Показать все"),
            s_empty: b("Нет данных. Включите запись и вызовите profile_scope!."),
            s_zones: b("зон"),
            s_threads_count: b("потоков"),
            s_dropped: b("потеряно"),
            s_merged: b("зон"),
            s_sum: b("суммарно"),
            s_total: b("всего"),
            s_self: b("собственное"),
            s_count: b("вызовов"),
            s_of_frame: b("кадра"),
            s_of_window: b("окна"),
            s_thread: b("поток"),
            s_arg: b("аргумент"),
            s_open: b("открыта"),
            s_orphan: b("без конца (потеря событий)"),
            s_recursive: b("рекурсия"),
            s_gap: b("разрыв записи"),
            s_frame: b("Кадр"),
            s_frame_set: b("Кадры"),
            s_zoom_to: b("Приблизить"),
            s_go_to_source: b("К исходнику"),
            s_select_location: b("Выделить колсайт"),
            s_collapse: b("Свернуть"),
            s_expand: b("Развернуть"),
            s_pin: b("Закрепить сверху"),
            s_unpin: b("Открепить"),
            s_hide: b("Скрыть"),
            s_scope_window: b("Окно"),
            s_scope_history: b("Вся история"),
            s_all_threads: b("Все потоки"),
            s_top_down: b("Сверху вниз"),
            s_bottom_up: b("Снизу вверх"),
            s_reset_focus: b("Сбросить фокус"),
            s_col_name: b("Зона"),
            s_col_count: b("Вызовов"),
            s_col_total: b("Total"),
            s_col_self: b("Self"),
            s_col_pct: b("% self"),
            s_col_mean: b("Среднее"),
            s_col_min: b("Мин"),
            s_col_max: b("Макс"),
            s_col_p95: b("p95"),
            s_col_time: b("Время"),
            s_col_thread: b("Поток"),
            s_col_level: b("Уровень"),
            s_col_text: b("Текст"),
            s_a11y_timeline: b("Таймлайн профайлера"),
            s_a11y_frames: b("Полоса кадров"),
            s_a11y_minimap: b("Миникарта истории"),
            s_a11y_flame: b("Флейм-граф"),
            s_state_off: b("выкл"),
            s_state_sampled: b("выборка"),
            s_reason_api: b("вручную"),
            s_reason_rule: b("по правилу"),
            s_reason_auto: b("авто-приглушение"),
            s_reason_snapshot: b("задано до подключения"),
            s_calls_per_s: b("выз/с"),
            s_mean: b("среднее"),
            s_filtered: b("отфильтровано"),
            s_restricted: b("огранич."),
            s_restricted_title: b("Запись ограничена"),
            s_filtered_title: b("Короткие зоны не записаны"),
            s_restricted_note: b(
                "Вызовов у этих колсайтов меньше, чем было: их время учтено в собственном времени родителей.",
            ),
            s_and_more: b("и ещё"),
            s_view_insights: b("Выводы"),
            s_view_find: b("Найти зону"),
            s_view_compare: b("Сравнение"),
            s_recompute: b("Пересчитать"),
            s_auto: b("авто"),
            s_computing: b("считается…"),
            s_took: b("расчёт"),
            s_seconds_ago: b("с назад"),
            s_incomplete: b("данные неполные"),
            s_empty_view: b("Нет данных"),
            s_no_insights: b("Замечаний нет"),
            s_col_severity: b("Уровень"),
            s_col_rule: b("Правило"),
            s_col_title: b("Вывод"),
            s_window: b("окно"),
            s_zone: b("зона"),
            s_find_selected: b("Выделенный"),
            s_find_by_name: b("По имени"),
            s_find_hint: b("имя содержит…"),
            s_find_none: b("— не выделен —"),
            s_find_prompt: b("Выделите зону или строку статистики либо введите часть имени"),
            s_prev: b("Предыдущий экземпляр"),
            s_next: b("Следующий экземпляр"),
            s_col_duration: b("Длительность"),
            s_instances: b("экземпляров"),
            s_hitches: b("фризы"),
            s_verdict_regression: b("хуже"),
            s_verdict_improvement: b("лучше"),
            s_verdict_unchanged: b("шум"),
            s_verdict_added: b("новый"),
            s_verdict_removed: b("пропал"),
            s_metric_per_call: b("на вызов"),
            s_metric_per_frame: b("на кадр"),
            s_col_base: b("База"),
            s_col_new: b("Сейчас"),
            s_col_calls_delta: b("Δ вызовов"),
            s_col_verdict: b("Итог"),
            s_baseline_current: b("Текущая как база"),
            s_baseline_load: b("Загрузить базу…"),
            s_baseline_clear: b("Убрать базу"),
            s_baseline_snapshot: b("снимок истории"),
            s_baseline_prompt: b("Нет базы: «Текущая как база» или «Загрузить базу…»"),
            s_find_all: b("Найти все экземпляры"),
            s_lock_wait: b("ждёт"),
            s_held_by: b("держал"),
            s_job_failed: b("Расчёт не удался"),
            s_ongoing: b("идёт"),
            s_result_stale: b("результат устарел"),
            s_merged_waits: b("ожиданий на участке:"),
            s_click_to_zoom: b("клик — приблизить"),
            s_view_locks: b("Блокировки"),
            s_col_lock: b("Блокировка"),
            s_col_acquisitions: b("Захватов"),
            s_col_contended: b("С ожиданием"),
            s_col_wait_total: b("Ожидание Σ"),
            s_col_wait_max: b("Ожидание max"),
            s_col_hold_total: b("Удержание Σ"),
            s_col_hold_max: b("Удержание max"),
            s_by_name: b("По имени"),
            s_by_instance: b("По экземплярам"),
            s_with_contention: b("с конкуренцией"),
            s_no_locks: b("Блокировок нет: используйте prof_core::sync::{Mutex, RwLock}"),
            s_worst_wait: b("Худшее ожидание"),
            s_longest_hold: b("Самое долгое удержание"),
            s_wait_sites: b("Где ждали"),
            s_blockers: b("Из-за кого ждали"),
            s_callsite_off: b("Не записывать колсайт"),
            s_callsite_sample: b("Записывать 1 из 10"),
            s_callsite_on: b("Записывать колсайт"),
            s_view_memory: b("Память"),
            s_no_memory: b(
                "Записей памяти нет: prof_alloc::ProfAlloc как #[global_allocator] или пулы prof_core::pool!",
            ),
            s_mem_live: b("Занято"),
            s_mem_at_start: b("на начало"),
            s_mem_peak: b("пик"),
            s_mem_peak_all: b("пик за всё время"),
            s_mem_allocs: b("выделений"),
            s_mem_frees: b("освобождений"),
            s_mem_reallocs: b("перевыделений"),
            s_mem_allocated: b("выделено"),
            s_mem_freed: b("освобождено"),
            s_mem_per_frame: b("выделений на кадр"),
            s_mem_uncertain: b("неизвестной судьбы"),
            s_mem_sampled: b("выборка, шаг"),
            s_mem_unknown_frees: b("освобождений без выделения"),
            s_mem_unknown_frees_hint: b(
                "Адрес уже встречался после начала учёта, а выделение блока не записано \
                 (или освобождение повторное) — аномалия учёта. Такие освобождения пропущены.",
            ),
            s_mem_pre_start_frees: b("освобождено выделенных до начала учёта"),
            s_mem_pre_start_frees_hint: b(
                "Блоки выделены до начала учёта (до install, в паузе учёта, до начала \
                 принятой истории) и освобождены при учёте: размер неизвестен, в ряды \
                 и сводку не входят. Не ошибка.",
            ),
            s_mem_missed_frees: b("потерянных освобождений"),
            s_all_pools: b("Все пулы"),
            s_mem_tab_callsites: b("Зоны"),
            s_mem_tab_leaks: b("Утечки"),
            s_mem_tab_frames: b("Кадры"),
            s_mem_tab_sizes: b("Размеры"),
            s_mem_tab_pools: b("Пулы"),
            s_col_allocs: b("Выделений"),
            s_col_alloc_bytes: b("Выделено"),
            s_col_frees: b("Освобождений"),
            s_col_free_bytes: b("Освобождено"),
            s_col_net: b("Прирост"),
            s_col_live: b("Живых"),
            s_col_live_bytes: b("Живых байт"),
            s_col_per_frame_max: b("Макс/кадр"),
            s_col_stack: b("Стек / зона"),
            s_col_pool: b("Пул"),
            s_col_bytes: b("Байт"),
            s_col_oldest: b("Старейшее"),
            s_col_live_end: b("Занято"),
            s_col_peak: b("Пик"),
            s_leaks_live: b("Живые на конец"),
            s_leaks_growth: b("Рост без возврата"),
            s_group_stack: b("По стеку"),
            s_group_callsite: b("По зоне"),
            s_growth: b("рост без возврата"),
            s_growth_rising: b("растёт в кадрах:"),
            s_no_leaks: b("Утечек нет: выделения окна освобождены"),
            s_no_growth: b("Роста без возврата нет"),
            s_copy_stack: b("Копировать стек"),
            s_no_stack: b("Стека нет: prof_alloc::Config::callstack_depth > 0"),
            s_goto_alloc: b("к выделению"),
            s_by_count: b("По числу"),
            s_by_bytes: b("По байтам"),
            s_outside_zones: b("вне зон"),
            s_heap: b("куча"),
            s_mem_total: b("вся память"),
            s_click_frame: b("клик — окно на кадр"),
            s_open_memory: b("Открыть «Память» по пулу"),
            s_mem_empty_window: b("В окне нет событий памяти"),
            s_mem_only_pool: b("Только этот пул"),
            s_mem_tab_stacks: b("Стеки"),
            s_mem_tab_allocs: b("Выделения"),
            s_mem_lost: b("неизвестно из-за потерь"),
            s_mem_lost_frees: b("освобождений без выделения при потерях"),
            s_leak_groups: b("групп"),
            s_shown_first: b("показаны первые"),
            s_allocs_all: b("Все"),
            s_allocs_live: b("Живые"),
            s_min_size: b("от, байт"),
            s_no_stack_node: b("[без стека]"),
            s_col_frame: b("Кадр стека"),
            s_col_self_bytes: b("Своё"),
            s_col_size: b("Размер"),
            s_col_address: b("Адрес"),
            s_col_state: b("Состояние"),
            s_col_lifetime: b("Жизнь"),
            s_alloc_live: b("живо"),
            s_alloc_freed: b("освобождено"),
            s_alloc_unknown: b("неизвестно"),
            s_goto_moment: b("К моменту"),
            s_stack_in_tree: b("Стек в дереве"),
            s_no_allocs: b("Нет выделений по фильтру"),
            s_no_stacks: b("Нет стеков по фильтру"),

            s_view_source: b("Стек / Исходник"),
            s_src_no_subject: b(
                "Выберите объект со стеком: зона (меню «Стек зоны»), сообщение, ожидание блокировки, выделение или утечка",
            ),
            s_src_no_stack: b(
                "Стека нет: колсайт со стеком — profile_scope!(\"…\", callstack); сообщения и ожидания — CallstackConfig; выделения — prof_alloc::Config::callstack_depth",
            ),
            s_src_subject_stack: b("Стек"),
            s_src_subject_zone: b("Зона"),
            s_src_subject_message: b("Сообщение"),
            s_src_subject_wait: b("Ожидание"),
            s_src_subject_file: b("Исходник"),
            s_src_gone: b("Объект ушёл из истории"),
            s_hot_stacks: b("Стеки вызова"),
            s_hot_messages: b("Стеки сообщений"),
            s_hot_waits: b("Стеки ожиданий"),
            s_hot_none: b("У событий нет стеков"),
            s_hot_coverage: b("со стеком"),
            s_hot_without: b("без стека"),
            s_stack_of_zone: b("Стек зоны"),
            s_stack_of_message: b("Стек сообщения"),
            s_stack_of_wait: b("Стек ожидания"),
            s_open_stack: b("Стек / Исходник"),
            s_open_in_ide: b("Открыть в IDE"),
            s_show_internal: b("Показать служебные"),
            s_ide_needs_file: b("файл не найден на диске — открыть в IDE нечего"),
            s_hot_counted: b("счётчики строк: учтено"),
            s_hot_groups: b("групп"),
            s_hot_events: b("событий"),
            s_src_remote: b(
                "Сетевой путь или устройство из данных записи — не читается (SMB/NTLM). Переотобразите путь на локальный каталог",
            ),
            s_src_line_cut: b("строка обрезана при показе, символов"),
            s_ide_hint: b("двойной клик — открыть в IDE"),
            s_open_stack_hint: b("двойной клик — «Стек / Исходник»"),
            s_col_function: b("Функция"),
            s_col_location: b("Файл:строка"),
            s_col_module: b("Модуль"),
            s_col_events: b("Событий"),
            s_col_share: b("Доля"),
            s_col_threads: b("Потоков"),
            s_col_line: b("Строка"),
            s_col_hits: b("Раз"),
            s_inline: b("inline"),
            s_stack_more: b("ещё"),
            s_frames: b("кадров"),
            s_stack: b("стек"),
            s_src_not_found: b("Файл исходника не найден"),
            s_src_tried: b("Искали"),
            s_src_map_hint: b(
                "Сборка с другой машины — задайте переотображение путей (ProfState::set_source_path_map)",
            ),
            s_src_no_file: b("У кадра нет файла исходника (нет символов или строк)"),
            s_src_loading: b("Загрузка исходника…"),
            s_src_too_big: b("Файл больше предела просмотра"),
            s_src_counts_hot: b("счётчики — горячие стеки"),
            s_src_counts_stack: b("счётчики — стек"),
            s_src_line: b("строка"),
            s_sym_off: b("символизация выключена: кадры — модуль+смещение"),
            s_sym_pending: b("символы: в очереди"),
            s_sym_resolving: b("символ загружается…"),
            s_sym_module_not_found: b("Файл модуля не найден"),
            s_sym_module_mismatch: b("Файл модуля — другая сборка (размер образа)"),
            s_sym_pdb_not_found: b("PDB не найден"),
            s_sym_pdb_mismatch: b("PDB не совпадает с модулем (GUID/age)"),
            s_sym_build_mismatch: b("Файл символов — другая сборка (не та, что в записи)"),
            s_sym_path_rejected: b("Путь из записи отвергнут (сетевой или устройство)"),
            s_sym_no_debug_info: b("Нет отладочной информации"),
            s_sym_no_symbol: b("Нет символа по адресу"),
            s_sym_outside: b("Адрес вне модулей записи"),
            s_sym_error: b("Ошибка символов"),
            s_sym_export: b("имя — ближайший экспорт (может быть неточным)"),
            s_msg_no_stack: b("Стека нет: CallstackConfig::messages (уровень сообщений со стеком)"),
            s_wait_no_stack: b("Стека нет: CallstackConfig::lock_waits"),
        }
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
