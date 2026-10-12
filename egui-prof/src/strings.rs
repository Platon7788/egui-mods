//! Строки интерфейса панели: [`ProfStrings`] — русский набор
//! ([`ProfStrings::ru`], по умолчанию) и английский ([`ProfStrings::en`]).
//!
//! Набор живёт в теме ([`crate::ProfTheme::strings`]), но к палитре не
//! относится: мост палитры (`egui_theme_kit::widgets::prof_theme`) его не
//! трогает, язык выбирает приложение ([`crate::ProfTheme::with_strings`],
//! [`crate::ProfTheme::english`]). Поля задаёт один макрос, у каждой
//! строки — и русский, и английский текст: строка без перевода не
//! соберётся. Строки — части фраз: числа, имена и разделители панель
//! подставляет сама (`«N» потеряно` → `N dropped`), порядок частей в
//! обоих языках одинаков.

use std::borrow::Cow;

/// Поля [`ProfStrings`], [`ProfStrings::ru`], [`ProfStrings::en`] и
/// [`ProfStrings::iter`] из одного списка `имя: "ru", "en";`.
macro_rules! prof_strings {
    ($( $(#[$meta:meta])* $name:ident: $ru:expr, $en:expr; )*) => {
        /// Строки интерфейса панели (см. модуль). Поля — `Cow<'static,
        /// str>`: свой перевод можно собрать из любого набора
        /// (`ProfStrings { save: "Speichern…".into(), ..ProfStrings::en() }`).
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct ProfStrings {
            $( $(#[$meta])* pub $name: Cow<'static, str>, )*
        }

        impl ProfStrings {
            /// Русский набор (по умолчанию).
            #[must_use]
            pub fn ru() -> Self {
                Self { $( $name: Cow::Borrowed($ru), )* }
            }

            /// Английский набор.
            #[must_use]
            pub fn en() -> Self {
                Self { $( $name: Cow::Borrowed($en), )* }
            }

            /// Все строки набора: `(имя поля, текст)` в порядке объявления
            /// (проверки полноты перевода, поиск по подписям).
            pub fn iter(&self) -> impl Iterator<Item = (&'static str, &str)> + '_ {
                [$( (stringify!($name), self.$name.as_ref()), )*].into_iter()
            }
        }
    };
}

impl ProfStrings {
    /// Строки справки по управлению (окно «?»): «жест\tдействие».
    #[must_use]
    pub fn help_rows(&self) -> [&str; 21] {
        [
            &*self.help_wheel,
            &*self.help_pan_wheel,
            &*self.help_lanes,
            &*self.help_drag,
            &*self.help_select,
            &*self.help_zoom_box,
            &*self.help_double,
            &*self.help_wasd,
            &*self.help_arrows,
            &*self.help_frames,
            &*self.help_home_end,
            &*self.help_fit,
            &*self.help_fit_all,
            &*self.help_history,
            &*self.help_search,
            &*self.help_flags,
            &*self.help_esc,
            &*self.help_ruler_menu,
            &*self.help_frame_bar,
            &*self.help_minimap,
            &*self.help_help,
        ]
    }

    /// Имя в кавычках набора (`«имя»` / `“name”`).
    #[must_use]
    pub fn quoted(&self, name: &str) -> String {
        format!("{}{name}{}", self.quote_open, self.quote_close)
    }
}

impl Default for ProfStrings {
    fn default() -> Self {
        Self::ru()
    }
}

prof_strings! {
    workspace_title: "Исследование производительности", "Performance investigation";
    workspace_source: "Источник", "Source";
    workspace_live: "Живой поток", "Live stream";
    workspace_file: "Файл", "File";
    workspace_external: "Внешний снимок", "External capture";
    workspace_empty: "Нет источника", "No source";
    workspace_question: "Что исследуем?", "What are we investigating?";
    workspace_cpu: "Время выполнения", "Execution time";
    workspace_memory: "Память", "Memory";
    workspace_waits: "Ожидания", "Waits";
    workspace_compare: "Изменения", "Changes";
    workspace_scope_step: "1 · Область", "1 · Scope";
    workspace_evidence_step: "2 · Факты", "2 · Evidence";
    workspace_object_step: "3 · Объект", "3 · Object";
    workspace_check_step: "4 · Проверка", "4 · Check";
    workspace_window: "Видимое окно", "Visible window";
    workspace_selection: "Выделенный интервал", "Selected interval";
    workspace_history: "Вся сохранённая история", "Retained history";
    workspace_no_selection: "Сначала выделите интервал на таймлайне.", "Select an interval on the timeline first.";
    workspace_scope_hint: "Выберите интервал и потоки. Область расчёта показана явно.", "Choose an interval and threads. Analysis scope is shown explicitly.";
    workspace_cpu_hint: "Сравните self и inclusive время. Они не равны загрузке CPU.", "Compare self and inclusive time. These are not CPU utilization.";
    workspace_memory_hint: "Учёт аллокатора не равен RSS процесса. Отсутствие событий не означает нулевые расходы.", "Allocator accounting is not process RSS. Missing events do not mean zero cost.";
    workspace_waits_hint: "Длительность ожидания сама по себе не доказывает причину задержки.", "Wait duration alone does not prove the cause of a delay.";
    workspace_compare_hint: "Для сравнения требуется явная база. Проверяйте сопоставимость областей и условий.", "Comparison requires an explicit baseline. Check that scopes and conditions match.";
    workspace_object_hint: "Выберите экземпляр зоны или колсайт в инструменте. Колсайт объединяет вызовы; экземпляр — один вызов.", "Select a zone instance or callsite in a tool. A callsite aggregates calls; an instance is one call.";
    workspace_check_hint: "Проверьте гипотезу на другом интервале или базе. Панель показывает факты, а не автоматический диагноз.", "Check your hypothesis on another interval or baseline. The panel shows evidence, not an automatic diagnosis.";
    workspace_tools: "Экспертный инструмент", "Expert tool";
    workspace_navigation: "Навигация, поиск и потоки", "Navigation, search and threads";
    workspace_capture_version: "Версия снимка", "Capture version";
    workspace_accepted_version: "Версия результата", "Result version";
    workspace_accepted_range: "Интервал результата от удержанного начала", "Result range from retained start";
    workspace_analysis_scope: "Область CPU / поиска", "CPU / find scope";
    workspace_result_thread: "Поток результата", "Result thread";
    workspace_all_threads: "Все потоки", "All threads";
    text_unavailable: "Текст недоступен", "Text unavailable";
    text_incomplete: "Текст неполный", "Text incomplete";
    message_expired: "Сообщение вытеснено из истории", "Message expired from history";
    message_open_detail: "Нажмите на строку для полного текста", "Click the row for the full text";
    text_empty: "Пустой текст", "Empty text";
    arg_absent: "Аргумент отсутствует", "No argument";
    text_storage_losses: "Отказы сохранения текста", "Text storage refusals";
    text_storage_losses_hint: "Текст некоторых записей недоступен или неполон. Счётчик показывает отказы сохранения текста, а не количество потерянных байтов.", "Some recorded text is unavailable or incomplete. The counter records text storage refusals, not lost bytes.";
    workspace_complete: "Нет зарегистрированных потерь, повреждений или отказов сохранения текста", "No recorded loss, corruption or text storage refusal";
    workspace_incomplete: "Данные неполные: потери, повреждения или недоступный текст", "Incomplete data: loss, corruption or unavailable text";
    workspace_repaired: "Есть зоны с восстановленными границами", "Some zone boundaries were repaired";
    workspace_receiving: "Приём включён", "Receiving enabled";
    workspace_paused: "Приём приостановлен", "Receiving paused";
    workspace_pause: "Приостановить приём", "Pause receiving";
    workspace_resume: "Продолжить приём", "Resume receiving";
    workspace_follow: "К последним данным", "Go to latest data";
    workspace_held: "Просмотр удержан", "Viewing held";
    workspace_detached: "Просмотр отсоединён от хвоста", "Viewing detached from tail";
    workspace_history_detached: "История отсоединена от приёма", "History detached from receiving";
    workspace_clear: "Очистить историю…", "Clear history…";
    workspace_clear_confirm: "Удалить сохранённую историю?", "Delete retained history?";
    workspace_cancel: "Отмена", "Cancel";
    workspace_save: "Сохранить…", "Save…";
    workspace_export: "Экспорт…", "Export…";
    workspace_baseline: "Открыть базу…", "Open baseline…";
    /// Кнопка в «Фактах» вопроса «Память» без событий памяти
    /// ([`crate::ProfEvents::memory_accounting_requested`]).
    workspace_enable_memory: "Включить учёт памяти", "Enable memory accounting";
    /// Итог фоновой операции: сохранено.
    workspace_io_saved: "Сохранено", "Saved";
    /// Итог фоновой операции: экспортировано.
    workspace_io_exported: "Экспортировано", "Exported";
    /// Итог фоновой операции: база сравнения загружена.
    workspace_io_loaded: "База загружена", "Baseline loaded";
    /// Итог фоновой операции или запуска IDE: ошибка.
    workspace_io_failed: "Ошибка", "Error";
    /// Запуск IDE: команда не задана (пустой шаблон).
    ide_empty: "команда IDE пуста", "IDE command is empty";
    /// Запуск IDE: путь похож на опцию (начинается с `-`).
    ide_path_option: "путь похож на опцию", "path looks like an option";
    /// Запуск IDE: сетевой путь или устройство.
    ide_path_network: "сетевой путь или устройство", "network path or device";
    /// Запуск IDE: путь не абсолютный.
    ide_path_relative: "путь не абсолютный", "path is not absolute";
    /// Запуск IDE: не обычный файл.
    ide_path_not_file: "не обычный файл", "not a regular file";
    /// Кнопка: скрыть итог операции.
    workspace_notice_dismiss: "Скрыть", "Dismiss";
    workspace_zones: "Зоны", "Zones";
    workspace_range: "Интервал от удержанного начала", "Range from retained start";
    workspace_instance: "Экземпляр зоны", "Zone instance";
    workspace_inclusive: "Inclusive", "Inclusive";
    workspace_self_time: "Self", "Self";
    workspace_open_zone: "Зона открыта; длительность продолжается", "Zone is open; duration is ongoing";
    workspace_evicted_object: "Выбранный экземпляр уже вытеснен из истории", "Selected instance has been evicted from history";
    workspace_open_source: "Стек / исходник", "Stack / source";
    workspace_callsite: "Колсайт", "Callsite";
    workspace_no_object: "Объект ещё не выбран", "No object selected";
    workspace_busy: "Расчёт в фоне…", "Computing in background…";
    /// Source имеет собственный объект (сообщение, блокировку или стек).
    workspace_source_object: "Детали объекта показаны в инструменте ниже.", "Object details are shown in the tool below.";
    /// Глубина вложенности одного экземпляра зоны.
    workspace_depth: "Глубина", "Depth";
    workspace_stale: "Показан предыдущий результат", "Showing previous result";
    workspace_back: "Назад", "Back";
    workspace_next: "Далее", "Next";
    workspace_empty_hint: "Подключите живой источник или откройте файл. Данных пока нет.", "Connect a live source or open a file. No data yet.";
    // ── Общее ───────────────────────────────────────────────────────────
    /// Вкладка «Таймлайн».
    view_timeline: "Таймлайн", "Timeline";
    /// Вкладка «Флейм-граф».
    view_flame: "Флейм-граф", "Flame graph";
    /// Вкладка «Статистика».
    view_stats: "Статистика", "Statistics";
    /// Вкладка «Дерево вызовов».
    view_tree: "Дерево вызовов", "Call tree";
    /// Вкладка «Сообщения».
    view_messages: "Сообщения", "Messages";
    /// Кнопка паузы записи (коллектор выбрасывает данные; заморозить
    /// картинку, не теряя запись, — кнопка «Живой» / отцепление вида).
    pause: "Остановить запись", "Stop recording";
    /// Кнопка продолжения записи.
    resume: "Продолжить запись", "Resume recording";
    /// Кнопка очистки.
    clear: "Очистить", "Clear";
    /// Кнопка живого вида (горит, пока окно следует за хвостом записи;
    /// нажатие — заморозить вид / вернуться к живому).
    follow: "Живой", "Live";
    /// Плашка на таймлайне и подсказка кнопки «Живой» в отцеплённом виде:
    /// вернуться к хвосту записи (далее — насколько запись ушла вперёд).
    go_live: "К живому", "Go live";
    /// Подсказка кнопки «Живой» в отцеплённом виде (клавиша).
    go_live_hint:
        "Вернуть окно к хвосту записи (End)",
        "Bring the window back to the recording's tail (End)";
    /// Плашка на таймлайне: окно удержано наведением.
    live_held: "Живой — удержано", "Live — held";
    /// Подсказка кнопки «Живой» при следовании.
    freeze_view:
        "Заморозить вид: окно стоит, запись идёт",
        "Freeze the view: the window stays, recording continues";
    /// Плашка: окно целиком вне хранимой истории (удержание выбросило
    /// данные или окно уведено за край).
    window_evicted: "Окно вне хранимой истории", "The window is outside the stored history";
    /// Кнопка «вся история».
    fit: "Вся история", "Whole history";
    /// Подсказка кнопки «+»: приблизить окно (колесо, W).
    zoom_in:
        "Приблизить (колесо, W)",
        "Zoom in (wheel, W)";
    /// Подсказка кнопки «−»: отдалить окно (колесо, S).
    zoom_out:
        "Отдалить (колесо, S)",
        "Zoom out (wheel, S)";
    /// Кнопка: вписать выделенную зону (F).
    fit_selection: "К зоне", "Fit zone";
    /// Индикатор длины окна (далее — длина).
    window_len: "Окно", "Window";
    /// Подсказка индикатора длины окна.
    window_len_hint:
        "Длина окна: выбрать из списка",
        "Window length: pick a preset";
    // ── Выделение и навигация ───────────────────────────────────────────
    /// Подсказка кнопки «◀»: назад по истории окон.
    nav_back: "Назад по истории окон (Alt+←)", "Back in window history (Alt+←)";
    /// Подсказка кнопки «▶»: вперёд по истории окон.
    nav_forward: "Вперёд по истории окон (Alt+→)", "Forward in window history (Alt+→)";
    /// Кнопка: вписать выделенный диапазон времени.
    fit_range: "К выделению", "Fit selection";
    /// Подсказка кнопки «К выделению».
    fit_range_hint:
        "Вписать выделенный диапазон (F, двойной клик по выделению)",
        "Fit the selected range (F, double click on the selection)";
    /// Пункт меню: приблизить окно к выделенному диапазону.
    zoom_to_selection: "Приблизить к выделению", "Zoom to selection";
    /// Пункт меню: снять выделение диапазона.
    clear_selection: "Снять выделение (Esc)", "Clear selection (Esc)";
    /// Пункт меню: статистика по выделенному диапазону.
    stats_of_selection: "Статистика по выделению", "Statistics of the selection";
    /// Пункт меню: флейм-граф по выделенному диапазону.
    flame_of_selection: "Флейм-граф по выделению", "Flame graph of the selection";
    /// Пункт меню: дерево вызовов по выделенному диапазону.
    tree_of_selection: "Дерево вызовов по выделению", "Call tree of the selection";
    /// Область видов: выделенный диапазон времени.
    scope_selection: "Выделение", "Selection";
    /// Вид по выделению без выделения.
    no_selection:
        "Нет выделения: Shift+перетаскивание по таймлайну или перетаскивание по линейке",
        "No selection: Shift+drag on the timeline or drag on the ruler";
    /// Суффикс числа кадров в диапазоне.
    frames_suffix: "кадров", "frames";
    /// Подсказка кнопки «▲»: предыдущее совпадение поиска.
    search_applied: "Показанный поиск", "Displayed search";
    search_prev:
        "Предыдущее совпадение (Shift+Enter, Shift+F3)",
        "Previous match (Shift+Enter, Shift+F3)";
    /// Подсказка кнопки «▼»: следующее совпадение поиска.
    search_next: "Следующее совпадение (Enter, F3)", "Next match (Enter, F3)";
    /// Поиск: совпадений нет.
    search_none: "нет совпадений", "no matches";
    /// Меню флажков-закладок времени.
    flags: "Флажки", "Flags";
    /// Флажок: перейти к нему.
    flag_go: "Перейти", "Go to";
    /// Флажок: удалить.
    flag_remove: "Удалить", "Remove";
    /// Удалить все флажки.
    flags_clear: "Удалить все", "Remove all";
    /// Пункт меню линейки: поставить флажок здесь.
    flag_here: "Флажок здесь (M)", "Flag here (M)";
    /// Меню линейки: время от начала записи.
    ruler_from_start: "Время от начала записи", "Time since recording start";
    /// Меню линейки: стенные часы.
    ruler_wall_clock: "Стенные часы", "Wall clock";
    /// Меню линейки: смещения от метки (прежние подписи).
    ruler_offsets: "Смещения от метки", "Offsets from a mark";
    /// Подсказка кнопки «?».
    help: "Справка по управлению (?)", "Controls help (?)";
    /// Заголовок справки.
    help_title: "Управление", "Controls";
    /// Кнопка закрытия справки.
    help_close: "Закрыть", "Close";
    /// Справка: жест и действие через табуляцию.
    help_wheel: "Колесо\tмасштаб к курсору", "Wheel\tzoom at the cursor";
    /// Справка.
    help_pan_wheel:
        "Shift+колесо, горизонтальная прокрутка\tсдвиг по времени",
        "Shift+wheel, horizontal scroll\tpan in time";
    /// Справка.
    help_lanes:
        "Alt+колесо, колесо над заголовком дорожки или полосой прокрутки\tлистать дорожки",
        "Alt+wheel, wheel over a lane header or the scrollbar\tscroll lanes";
    /// Справка.
    help_drag:
        "Перетаскивание\tсдвиг (бросок — с инерцией)",
        "Drag\tpan (flick for inertia)";
    /// Справка.
    help_select:
        "Shift+перетаскивание, перетаскивание по линейке\tвыделить диапазон и измерить",
        "Shift+drag, drag on the ruler\tselect and measure a range";
    /// Справка.
    help_zoom_box:
        "Ctrl+перетаскивание, средняя кнопка\tмасштаб рамкой",
        "Ctrl+drag, middle button drag\tzoom to a box";
    /// Справка.
    help_double:
        "Двойной клик\tзона или выделение — вписать, пусто — отдалить ×4",
        "Double click\tzone or selection — fit, empty space — zoom out ×4";
    /// Справка.
    help_wasd:
        "W / S, A / D\tмасштаб и сдвиг с разгоном",
        "W / S, A / D\tzoom and pan, accelerating";
    /// Справка.
    help_arrows: "← → ↑ ↓\tшаг сдвига и масштаба", "← → ↑ ↓\tpan and zoom step";
    /// Справка.
    help_frames: "[ / ]\tпредыдущий / следующий кадр", "[ / ]\tprevious / next frame";
    /// Справка.
    help_home_end:
        "Home / End\tначало истории / к живому (конец)",
        "Home / End\tstart of history / go live (end)";
    /// Справка.
    help_fit: "F\tвписать выделенную зону или диапазон", "F\tfit the selected zone or range";
    /// Справка.
    help_fit_all:
        "Z / Shift+Z\tвся история / прежнее окно",
        "Z / Shift+Z\twhole history / previous window";
    /// Справка.
    help_history:
        "Alt+← / Alt+→, кнопки мыши 4 / 5, ◀ ▶\tистория окон",
        "Alt+← / Alt+→, mouse buttons 4 / 5, ◀ ▶\twindow history";
    /// Справка.
    help_search:
        "Ctrl+F; Enter / Shift+Enter, F3 / Shift+F3\tпоиск; следующее / предыдущее совпадение",
        "Ctrl+F; Enter / Shift+Enter, F3 / Shift+F3\tsearch; next / previous match";
    /// Справка.
    help_flags:
        "M\tфлажок в момент курсора; клик по флажку на линейке — переход",
        "M\tflag at the cursor; click a flag on the ruler to go to it";
    /// Справка.
    help_esc: "Esc\tснять выделение зоны и диапазона", "Esc\tclear the zone and range selection";
    /// Справка.
    help_ruler_menu:
        "Правый клик по линейке\tподписи времени, флажок, выделение",
        "Right click on the ruler\ttime labels, flag, selection";
    /// Справка.
    help_frame_bar:
        "Полоса кадров: колесо, перетаскивание, Shift+перетаскивание\tмасштаб, сдвиг, диапазон кадров",
        "Frame bar: wheel, drag, Shift+drag\tzoom, pan, frame range";
    /// Справка.
    help_minimap:
        "Миникарта: рамка, края рамки, колесо\tсдвиг, длина окна, масштаб",
        "Minimap: frame body, its edges, wheel\tpan, window length, zoom";
    /// Справка.
    help_help: "?\tэта справка", "?\tthis help";
    /// Кнопка сохранения `.prof`.
    save: "Сохранить…", "Save…";
    /// Кнопка экспорта Chrome Trace.
    export: "Chrome Trace…", "Chrome Trace…";
    /// Подсказка поля поиска.
    search_hint: "фильтр зон", "filter zones";
    /// Меню потоков.
    threads: "Потоки", "Threads";
    /// Пункт «показать все потоки».
    show_all: "Показать все", "Show all";
    /// Пустой захват.
    empty:
        "Нет данных. Включите запись и вызовите profile_scope!.",
        "No data. Enable recording and call profile_scope!.";
    /// Пустой файл/внешний снимок: UI не может включить запись в нём.
    empty_snapshot:
        "Этот источник не содержит записанных событий.",
        "This source contains no recorded events.";
    /// Суффикс числа зон дорожки.
    zones: "зон", "zones";
    /// Суффикс «потоков» в сводке.
    threads_count: "потоков", "threads";
    /// «потеряно событий» в сводке.
    dropped: "потеряно", "dropped";
    /// Подсказка пачки: «N зон».
    merged: "зон", "zones";
    /// «суммарно».
    sum: "суммарно", "total";
    /// «всего» (total).
    total: "всего", "total";
    /// «собственное» (self).
    self_time: "собственное", "self";
    /// «вызовов».
    count: "вызовов", "calls";
    /// «кадра».
    of_frame: "кадра", "of frame";
    /// «окна».
    of_window: "окна", "of window";
    /// «поток».
    thread: "поток", "thread";
    /// «аргумент».
    arg: "аргумент", "argument";
    /// «открыта».
    open: "открыта", "open";
    /// «без конца (потеря)».
    orphan: "без конца (потеря событий)", "no end (events lost)";
    /// «рекурсия».
    recursive: "рекурсия", "recursion";
    /// «разрыв записи».
    gap: "разрыв записи", "recording gap";
    /// «Кадр».
    frame: "Кадр", "Frame";
    /// «Кадры» — выбор набора кадров.
    frame_set: "Кадры", "Frames";
    /// Меню: приблизить.
    zoom_to: "Приблизить", "Zoom to";
    /// Меню: к исходнику.
    go_to_source: "К исходнику", "Go to source";
    /// Меню: выделить колсайт.
    select_location: "Выделить колсайт", "Select callsite";
    /// Меню: свернуть дорожку.
    collapse: "Свернуть", "Collapse";
    /// Меню: развернуть дорожку.
    expand: "Развернуть", "Expand";
    /// Меню: закрепить дорожку сверху.
    pin: "Закрепить сверху", "Pin to top";
    /// Меню: открепить.
    unpin: "Открепить", "Unpin";
    /// Меню: скрыть дорожку.
    hide: "Скрыть", "Hide";
    /// Статистика: по окну.
    scope_window: "Окно", "Window";
    /// Статистика: по всей истории.
    scope_history: "Вся история", "Whole history";
    /// «Все потоки».
    all_threads: "Все потоки", "All threads";
    /// Дерево: сверху вниз.
    top_down: "Сверху вниз", "Top-down";
    /// Дерево: снизу вверх.
    bottom_up: "Снизу вверх", "Bottom-up";
    /// Флейм-граф: сброс фокуса.
    reset_focus: "Сбросить фокус", "Reset focus";
    /// Колонки: имя.
    col_name: "Зона", "Zone";
    /// Колонки: число вызовов.
    col_count: "Вызовов", "Calls";
    /// Колонки: total.
    col_total: "Total", "Total";
    /// Колонки: self.
    col_self: "Self", "Self";
    /// Колонки: доля self.
    col_pct: "% self", "% self";
    /// Колонки: среднее.
    col_mean: "Среднее", "Mean";
    /// Колонки: минимум.
    col_min: "Мин", "Min";
    /// Колонки: максимум.
    col_max: "Макс", "Max";
    /// Колонки: p95.
    col_p95: "p95", "p95";
    /// Колонки: время.
    col_time: "Время", "Time";
    /// Колонки: поток.
    col_thread: "Поток", "Thread";
    /// Колонки: уровень.
    col_level: "Уровень", "Level";
    /// Колонки: текст.
    col_text: "Текст", "Text";
    /// Имя дорожки таймлайна для AccessKit.
    a11y_timeline: "Таймлайн профайлера", "Profiler timeline";
    /// Имя полосы кадров для AccessKit.
    a11y_frames: "Полоса кадров", "Frame bar";
    /// Имя миникарты для AccessKit.
    a11y_minimap: "Миникарта истории", "History minimap";
    /// Имя флейм-графа для AccessKit.
    a11y_flame: "Флейм-граф", "Flame graph";
    /// Колсайт выключен.
    state_off: "выкл", "off";
    /// Колсайт прорежен (далее «1/N»).
    state_sampled: "выборка", "sampled";
    /// Причина ограничения: вызов API.
    reason_api: "вручную", "manual";
    /// Причина ограничения: правило по маске имени.
    reason_rule: "по правилу", "by rule";
    /// Причина ограничения: авто-приглушение.
    reason_auto: "авто-приглушение", "auto-muted";
    /// Причина ограничения: задано до подключения (снимок).
    reason_snapshot: "задано до подключения", "set before connecting";
    /// Единица частоты вызовов.
    calls_per_s: "выз/с", "calls/s";
    /// «среднее».
    mean: "среднее", "mean";
    /// Выброшено фильтром коротких зон (далее число).
    filtered: "отфильтровано", "filtered";
    /// Сводка: колсайтов с ограничениями (после числа).
    restricted: "огранич.", "restricted";
    /// Заголовок подсказки: ограниченные колсайты.
    restricted_title: "Запись ограничена", "Recording restricted";
    /// Заголовок подсказки: отфильтрованные короткие зоны.
    filtered_title: "Короткие зоны не записаны", "Short zones not recorded";
    /// Пояснение: что значат ограничения для статистики.
    restricted_note:
        "Вызовов у этих колсайтов меньше, чем было: их время учтено в собственном времени родителей.",
        "These callsites have fewer calls than actually happened: their time is counted in their parents' self time.";
    /// «и ещё» (далее число).
    and_more: "и ещё", "and more";
    /// Вид: выводы правил (insights).
    view_insights: "Выводы", "Insights";
    /// Вид: «найти зону».
    view_find: "Найти зону", "Find zone";
    /// Вид: сравнение с базой.
    view_compare: "Сравнение", "Compare";
    /// Кнопка: пересчитать.
    recompute: "Пересчитать", "Recompute";
    /// Флажок: пересчитывать при новых данных.
    auto: "авто", "auto";
    /// Идёт фоновый расчёт.
    computing: "считается…", "computing…";
    /// «расчёт» (далее длительность).
    took: "расчёт", "took";
    /// «с назад» (после числа секунд).
    seconds_ago: "с назад", "s ago";
    /// Данные неполные (потери).
    incomplete: "данные неполные", "incomplete data";
    /// Вид ещё не посчитан.
    empty_view: "Нет данных", "No data";
    /// Выводов нет.
    no_insights: "Замечаний нет", "No findings";
    /// Колонки: уровень вывода.
    col_severity: "Уровень", "Severity";
    /// Колонки: правило.
    col_rule: "Правило", "Rule";
    /// Колонки: вывод.
    col_title: "Вывод", "Finding";
    /// «окно» (ссылка на интервал).
    window: "окно", "window";
    /// «зона» (ссылка на зону).
    zone: "зона", "zone";
    /// «Найти зону»: искать выделенный колсайт.
    find_selected: "Выделенный", "Selected";
    /// «Найти зону»: искать по имени.
    find_by_name: "По имени", "By name";
    /// «Найти зону»: подсказка поля имени.
    find_hint: "имя содержит…", "name contains…";
    /// «Найти зону»: колсайт не выделен.
    find_none: "— не выделен —", "— none selected —";
    /// «Найти зону»: что сделать.
    find_prompt:
        "Выделите зону или строку статистики либо введите часть имени",
        "Select a zone or a statistics row, or type part of a name";
    /// Предыдущий экземпляр (до середины окна).
    prev: "Предыдущий экземпляр", "Previous instance";
    /// Следующий экземпляр (после середины окна).
    next: "Следующий экземпляр", "Next instance";
    /// Колонки: длительность.
    col_duration: "Длительность", "Duration";
    /// «экземпляров» (после числа).
    instances: "экземпляров", "instances";
    /// «фризы».
    hitches: "фризы", "hitches";
    /// Сравнение: хуже.
    verdict_regression: "хуже", "worse";
    /// Сравнение: лучше.
    verdict_improvement: "лучше", "better";
    /// Сравнение: в пределах шума.
    verdict_unchanged: "шум", "noise";
    /// Сравнение: только в новом.
    verdict_added: "новый", "new";
    /// Сравнение: только в базе.
    verdict_removed: "пропал", "gone";
    /// Метрика сравнения: на вызов.
    metric_per_call: "на вызов", "per call";
    /// Метрика сравнения: на кадр.
    metric_per_frame: "на кадр", "per frame";
    /// Колонки: база.
    col_base: "База", "Baseline";
    /// Колонки: сейчас.
    col_new: "Сейчас", "Now";
    /// Колонки: Δ вызовов.
    col_calls_delta: "Δ вызовов", "Δ calls";
    /// Колонки: вывод сравнения.
    col_verdict: "Итог", "Verdict";
    /// Кнопка: текущая история как база.
    baseline_current: "Текущая как база", "Current as baseline";
    /// Кнопка: загрузить базу.
    baseline_load: "Загрузить базу…", "Load baseline…";
    /// Кнопка: убрать базу.
    baseline_clear: "Убрать базу", "Clear baseline";
    /// Подпись базы-снимка.
    baseline_snapshot: "снимок истории", "history snapshot";
    /// Нет базы для сравнения.
    baseline_prompt:
        "Нет базы: «Текущая как база» или «Загрузить базу…»",
        "No baseline: “Current as baseline” or “Load baseline…”";
    /// Ожидание блокировки (подсказка).
    lock_wait: "ждёт", "waits";
    /// «держал».
    held_by: "держал", "held by";
    /// Подсказка слитого участка ожиданий: «ожиданий слито» N.
    merged_waits: "ожиданий на участке:", "waits in span:";
    /// Подсказка: клик приближает.
    click_to_zoom: "клик — приблизить", "click to zoom";
    /// Ожидание идёт (не закончилось к концу истории).
    ongoing: "идёт", "ongoing";
    /// Фоновый расчёт упал (перед текстом ошибки).
    job_failed: "Расчёт не удался", "Computation failed";
    /// Шапка вида: новый расчёт не удался, показан прежний результат.
    result_stale: "результат устарел", "result is stale";
    /// Вид: блокировки.
    view_locks: "Блокировки", "Locks";
    /// Колонки: блокировка.
    col_lock: "Блокировка", "Lock";
    /// Колонки: захватов.
    col_acquisitions: "Захватов", "Acquisitions";
    /// Колонки: с ожиданием.
    col_contended: "С ожиданием", "Contended";
    /// Колонки: ожидание Σ.
    col_wait_total: "Ожидание Σ", "Wait Σ";
    /// Колонки: ожидание max.
    col_wait_max: "Ожидание max", "Wait max";
    /// Колонки: удержание Σ.
    col_hold_total: "Удержание Σ", "Hold Σ";
    /// Колонки: удержание max.
    col_hold_max: "Удержание max", "Hold max";
    /// Группировка: по имени.
    by_name: "По имени", "By name";
    /// Группировка: по экземплярам.
    by_instance: "По экземплярам", "By instance";
    /// «с конкуренцией» (после числа).
    with_contention: "с конкуренцией", "contended";
    /// Нет блокировок.
    no_locks:
        "Блокировок нет: используйте prof_core::sync::{Mutex, RwLock}",
        "No locks: use prof_core::sync::{Mutex, RwLock}";
    /// Худшее ожидание.
    worst_wait: "Худшее ожидание", "Worst wait";
    /// Самое долгое удержание.
    longest_hold: "Самое долгое удержание", "Longest hold";
    /// Места захвата с ожиданием.
    wait_sites: "Где ждали", "Where it waited";
    /// Держатели, из-за которых ждали.
    blockers: "Из-за кого ждали", "Who it waited for";
    /// Меню: все экземпляры колсайта («Найти зону»).
    find_all: "Найти все экземпляры", "Find all instances";
    /// Меню: выключить запись колсайта.
    callsite_off: "Не записывать колсайт", "Stop recording callsite";
    /// Меню: выборка колсайта.
    callsite_sample: "Записывать 1 из 10", "Record 1 in 10";
    /// Меню: снова записывать колсайт.
    callsite_on: "Записывать колсайт", "Record callsite";
    /// Команда колсайта меняет состояние процесса, не состояние приёма UI.
    callsite_control_persistence: "Команда меняет запись в инструментируемом процессе. Настройка сохраняется после отключения вьюера: восстановите её явно. Пауза приёма — отдельное действие.", "This command changes recording in the instrumented process. The setting remains after the viewer disconnects; restore it explicitly. Pausing reception is a separate action.";
    /// Вид: память.
    view_memory: "Память", "Memory";
    /// Нет записей памяти.
    no_memory:
        "Записей памяти нет: prof_alloc::ProfAlloc как #[global_allocator] или пулы prof_core::pool!",
        "No memory records: prof_alloc::ProfAlloc as #[global_allocator] or prof_core::pool! pools";
    /// Сводка: занятая память на конец окна.
    mem_live: "Занято", "In use";
    /// Сводка: «на начало» (занятая память на начало окна).
    mem_at_start: "на начало", "at start";
    /// Сводка: пик окна (ссылка на момент).
    mem_peak: "пик", "peak";
    /// Сводка: пик за всё время приёма.
    mem_peak_all: "пик за всё время", "all-time peak";
    /// «выделений» (после числа).
    mem_allocs: "выделений", "allocations";
    /// «освобождений» (после числа).
    mem_frees: "освобождений", "frees";
    /// «перевыделений» (после числа).
    mem_reallocs: "перевыделений", "reallocations";
    /// «выделено» (перед байтами).
    mem_allocated: "выделено", "allocated";
    /// «освобождено» (перед байтами).
    mem_freed: "освобождено", "freed";
    /// Churn: «выделений на кадр».
    mem_per_frame: "выделений на кадр", "allocations per frame";
    /// Живое «неизвестной судьбы» (до перезапуска учёта).
    mem_uncertain: "неизвестной судьбы", "of unknown fate";
    /// Учёт по выборке: «семплинг, шаг» (далее байты).
    mem_sampled: "выборка, шаг", "sampled, step";
    /// Целостность: освобождений без выделения после начала учёта
    /// (аномалия; далее число).
    mem_unknown_frees: "освобождений без выделения", "frees without allocation";
    /// Подсказка к [`ProfStrings::mem_unknown_frees`].
    mem_unknown_frees_hint:
        "Адрес уже встречался после начала учёта, а выделение блока не записано \
                 (или освобождение повторное) — аномалия учёта. Такие освобождения пропущены.",
        "The address was already seen after accounting started, but the block's allocation was not recorded (or the free is a double free): an accounting anomaly. Such frees are skipped.";
    /// Целостность: освобождений блоков, выделенных до начала учёта (не
    /// аномалия; далее число).
    mem_pre_start_frees:
        "освобождено выделенных до начала учёта",
        "freed blocks allocated before accounting started";
    /// Подсказка к [`ProfStrings::mem_pre_start_frees`].
    mem_pre_start_frees_hint:
        "Блоки выделены до начала учёта (до install, в паузе учёта, до начала \
                 принятой истории) и освобождены при учёте: размер неизвестен, в ряды \
                 и сводку не входят. Не ошибка.",
        "The blocks were allocated before accounting started (before install, while accounting was paused, before the start of the received history) and freed while accounting: their size is unknown, they are not in the series or the summary. Not an error.";
    /// Целостность: потерянных освобождений.
    mem_missed_frees: "потерянных освобождений", "missed frees";
    /// Фильтр: все пулы.
    all_pools: "Все пулы", "All pools";
    /// Раздел: колсайты зон.
    mem_tab_callsites: "Зоны", "Zones";
    /// Раздел: утечки.
    mem_tab_leaks: "Утечки", "Leaks";
    /// Раздел: кадры (churn).
    mem_tab_frames: "Кадры", "Frames";
    /// Раздел: распределение размеров.
    mem_tab_sizes: "Размеры", "Sizes";
    /// Раздел: пулы.
    mem_tab_pools: "Пулы", "Pools";
    /// Колонки: выделений.
    col_allocs: "Выделений", "Allocations";
    /// Колонки: выделено байт.
    col_alloc_bytes: "Выделено", "Allocated";
    /// Колонки: освобождений.
    col_frees: "Освобождений", "Frees";
    /// Колонки: освобождено байт.
    col_free_bytes: "Освобождено", "Freed";
    /// Колонки: выделено − освобождено.
    col_net: "Прирост", "Net";
    /// Колонки: живых выделений на конец.
    col_live: "Живых", "Live";
    /// Колонки: живых байт на конец.
    col_live_bytes: "Живых байт", "Live bytes";
    /// Колонки: наибольшее число выделений в одном кадре.
    col_per_frame_max: "Макс/кадр", "Max/frame";
    /// Колонки: стек (или зона) группы утечек.
    col_stack: "Стек / зона", "Stack / zone";
    /// Колонки: пул.
    col_pool: "Пул", "Pool";
    /// Колонки: байт.
    col_bytes: "Байт", "Bytes";
    /// Колонки: старейшее выделение группы.
    col_oldest: "Старейшее", "Oldest";
    /// Колонки: занято на конец окна.
    col_live_end: "Занято", "In use";
    /// Колонки: пик окна.
    col_peak: "Пик", "Peak";
    /// Утечки: выделения окна, живые на его конец.
    leaks_live: "Живые на конец", "Live at end";
    /// Утечки: рост без возврата по последним кадрам.
    leaks_growth: "Рост без возврата", "Growth without release";
    /// Группировка утечек: по стеку.
    group_stack: "По стеку", "By stack";
    /// Группировка утечек: по зоне выделения.
    group_callsite: "По зоне", "By zone";
    /// «рост без возврата» (сводка, далее байты).
    growth: "рост без возврата", "growth without release";
    /// «растёт в» (далее число кадров).
    growth_rising: "растёт в кадрах:", "rising in frames:";
    /// Утечек нет.
    no_leaks:
        "Утечек нет: выделения окна освобождены",
        "No leaks: the window's allocations were freed";
    /// Роста без возврата нет.
    no_growth: "Роста без возврата нет", "No growth without release";
    /// Кнопка: копировать стек.
    copy_stack: "Копировать стек", "Copy stack";
    /// У выделения нет стека (как включить).
    no_stack:
        "Стека нет: prof_alloc::Config::callstack_depth > 0",
        "No stack: prof_alloc::Config::callstack_depth > 0";
    /// Ссылка: к старейшему выделению группы.
    goto_alloc: "к выделению", "to allocation";
    /// Размеры: считать по числу выделений.
    by_count: "По числу", "By count";
    /// Размеры: считать по байтам.
    by_bytes: "По байтам", "By bytes";
    /// Выделения вне зон.
    outside_zones: "вне зон", "outside zones";
    /// Имя общего пула кучи (пул 0).
    heap: "куча", "heap";
    /// Дорожка таймлайна: вся память (сумма пулов).
    mem_total: "вся память", "all memory";
    /// Подсказка: клик — окно на кадр.
    click_frame: "клик — окно на кадр", "click — window to frame";
    /// Меню дорожки памяти: открыть вид «Память» по этому пулу.
    open_memory: "Открыть «Память» по пулу", "Open “Memory” for pool";
    /// Пустой раздел («нет данных в окне»).
    mem_empty_window: "В окне нет событий памяти", "No memory events in the window";
    /// Кнопка: фильтр вида «Память» — только этот пул.
    mem_only_pool: "Только этот пул", "Only this pool";
    /// Раздел: дерево стеков выделений.
    mem_tab_stacks: "Стеки", "Stacks";
    /// Раздел: список отдельных выделений.
    mem_tab_allocs: "Выделения", "Allocations";
    /// Сводка: живые «судьба неизвестна из-за потерь» (далее число).
    mem_lost: "неизвестно из-за потерь", "unknown due to losses";
    /// Сводка: освобождений без выделения в потоке с потерями.
    mem_lost_frees:
        "освобождений без выделения при потерях",
        "frees without allocation during losses";
    /// Утечки: «групп» (после числа).
    leak_groups: "групп", "groups";
    /// Утечки: «показаны первые» (далее число групп).
    shown_first: "показаны первые", "showing first";
    /// Фильтр: все выделения.
    allocs_all: "Все", "All";
    /// Фильтр: только живые на конец окна.
    allocs_live: "Живые", "Live";
    /// Фильтр: минимальный размер выделения.
    min_size: "от, байт", "min, bytes";
    /// Узел дерева стеков без записанного стека.
    no_stack_node: "[без стека]", "[no stack]";
    /// Колонки: кадр стека.
    col_frame: "Кадр стека", "Stack frame";
    /// Колонки: байт выделено стеками, кончающимися на узле.
    col_self_bytes: "Своё", "Self";
    /// Колонки: размер блока.
    col_size: "Размер", "Size";
    /// Колонки: адрес блока.
    col_address: "Адрес", "Address";
    /// Колонки: состояние выделения.
    col_state: "Состояние", "State";
    /// Колонки: время жизни выделения.
    col_lifetime: "Жизнь", "Lifetime";
    /// Состояние: живо на конец истории.
    alloc_live: "живо", "live";
    /// Состояние: освобождено.
    alloc_freed: "освобождено", "freed";
    /// Состояние: судьба неизвестна.
    alloc_unknown: "неизвестно", "unknown";
    /// Кнопка: окно таймлайна на момент.
    goto_moment: "К моменту", "To moment";
    /// Кнопка: показать стек в дереве стеков.
    stack_in_tree: "Стек в дереве", "Stack in tree";
    /// Нет выделений по фильтру.
    no_allocs: "Нет выделений по фильтру", "No allocations match the filter";
    /// Нет стеков по фильтру.
    no_stacks: "Нет стеков по фильтру", "No stacks match the filter";

    // ── Стек / Исходник ───────────────────────────────────────────────────
    /// Вкладка: стек выбранного объекта и исходник.
    view_source: "Стек / Исходник", "Stack / Source";
    /// Вид «Стек / Исходник» без выбора — как выбрать.
    src_no_subject:
        "Выберите объект со стеком: зона (меню «Стек зоны»), сообщение, ожидание блокировки, выделение или утечка",
        "Pick something with a stack: a zone (menu “Zone stack”), a message, a lock wait, an allocation or a leak";
    /// У объекта нет стека — как включить.
    src_no_stack:
        "Стека нет: колсайт со стеком — profile_scope!(\"…\", callstack); сообщения и ожидания — CallstackConfig; выделения — prof_alloc::Config::callstack_depth",
        "No stack: a callsite with a stack — profile_scope!(\"…\", callstack); messages and waits — CallstackConfig; allocations — prof_alloc::Config::callstack_depth";
    /// Заголовок: стек по id.
    src_subject_stack: "Стек", "Stack";
    /// Заголовок: стек зоны.
    src_subject_zone: "Зона", "Zone";
    /// Заголовок: стек сообщения.
    src_subject_message: "Сообщение", "Message";
    /// Заголовок: стек ожидания блокировки.
    src_subject_wait: "Ожидание", "Wait";
    /// Заголовок: только файл исходника (без стека).
    src_subject_file: "Исходник", "Source";
    /// Объект ушёл из истории (удержание) или не найден.
    src_gone: "Объект ушёл из истории", "The object has left the history";
    /// Горячие стеки: откуда вызывается (меню, кнопки, заголовок).
    hot_stacks: "Стеки вызова", "Call stacks";
    /// Горячие стеки сообщений (заголовок).
    hot_messages: "Стеки сообщений", "Message stacks";
    /// Горячие стеки ожиданий блокировок (заголовок).
    hot_waits: "Стеки ожиданий", "Wait stacks";
    /// Горячих стеков нет (у событий нет стеков).
    hot_none: "У событий нет стеков", "The events have no stacks";
    /// «со стеком» (доля событий со стеком).
    hot_coverage: "со стеком", "with stack";
    /// «без стека» (событий без стека).
    hot_without: "без стека", "without stack";
    /// Меню / кнопка: стек зоны.
    stack_of_zone: "Стек зоны", "Zone stack";
    /// Меню / кнопка: стек сообщения.
    stack_of_message: "Стек сообщения", "Message stack";
    /// Меню / кнопка: стек ожидания.
    stack_of_wait: "Стек ожидания", "Wait stack";
    /// Кнопка: открыть в «Стек / Исходник».
    open_stack: "Стек / Исходник", "Stack / Source";
    /// Кнопка: открыть файл в IDE ([`crate::ProfEvents::source_jump`]).
    open_in_ide: "Открыть в IDE", "Open in IDE";
    /// Переключатель: показать служебные кадры профайлера в стеках.
    show_internal: "Показать служебные", "Show internal";
    /// Подсказка: «Открыть в IDE» недоступно — файл не найден на диске.
    ide_needs_file:
        "файл не найден на диске — открыть в IDE нечего",
        "file not found on disk — nothing to open in the IDE";
    /// Горячие стеки: «учтено» (далее «N из M групп · X % событий») —
    /// счётчики строк исходника по самым тяжёлым группам.
    hot_counted: "счётчики строк: учтено", "line counters: counted";
    /// … «групп».
    hot_groups: "групп", "groups";
    /// … «событий».
    hot_events: "событий", "events";
    /// Исходник: путь из данных — сетевой (UNC) или устройство, не читается
    /// без разрешения ([`crate::ProfState::set_allow_remote_sources`]).
    src_remote:
        "Сетевой путь или устройство из данных записи — не читается (SMB/NTLM). Переотобразите путь на локальный каталог",
        "A network path or device from the recorded data is not read (SMB/NTLM). Remap the path to a local directory";
    /// Исходник: строка обрезана при показе (далее — длина).
    src_line_cut: "строка обрезана при показе, символов", "line truncated for display, characters";
    /// Подсказка к кадру: двойной клик — в IDE.
    ide_hint: "двойной клик — открыть в IDE", "double-click — open in IDE";
    /// Подсказка к узлу дерева стеков: двойной клик — «Стек / Исходник».
    open_stack_hint: "двойной клик — «Стек / Исходник»", "double-click — “Stack / Source”";
    /// Колонки: функция кадра.
    col_function: "Функция", "Function";
    /// Колонки: файл и строка кадра.
    col_location: "Файл:строка", "File:line";
    /// Колонки: модуль кадра.
    col_module: "Модуль", "Module";
    /// Колонки: событий со стеком.
    col_events: "Событий", "Events";
    /// Колонки: доля.
    col_share: "Доля", "Share";
    /// Колонки: потоков.
    col_threads: "Потоков", "Threads";
    /// Колонки: строка исходника (номер).
    col_line: "Строка", "Line";
    /// Колонки: счётчик строки исходника.
    col_hits: "Раз", "Hits";
    /// Пометка встроенного кадра.
    inline: "inline", "inline";
    /// «ещё» (далее — число кадров стека).
    stack_more: "ещё", "more";
    /// «кадров» (после числа).
    frames: "кадров", "frames";
    /// Подпись строки стека в подсказке («стек»).
    stack: "стек", "stack";
    /// Файл исходника не найден (далее путь).
    src_not_found: "Файл исходника не найден", "Source file not found";
    /// «Искали:» (далее пути поиска).
    src_tried: "Искали", "Tried";
    /// Подсказка: переотображение путей для сборок с другой машины.
    src_map_hint:
        "Сборка с другой машины — задайте переотображение путей (ProfState::set_source_path_map)",
        "A build from another machine — set a path remapping (ProfState::set_source_path_map)";
    /// У кадра нет файла (нет символов или строк).
    src_no_file:
        "У кадра нет файла исходника (нет символов или строк)",
        "The frame has no source file (no symbols or line info)";
    /// Исходник читается.
    src_loading: "Загрузка исходника…", "Loading source…";
    /// Файл больше предела просмотра.
    src_too_big: "Файл больше предела просмотра", "The file exceeds the viewer limit";
    /// Счётчики строк — по горячим стекам.
    src_counts_hot: "счётчики — горячие стеки", "counters — hot stacks";
    /// Счётчики строк — по одному стеку.
    src_counts_stack: "счётчики — стек", "counters — stack";
    /// «строка» (заголовок исходника).
    src_line: "строка", "line";
    /// Символизация не подключена: кадры — `модуль+смещение`.
    sym_off:
        "символизация выключена: кадры — модуль+смещение",
        "symbolization off: frames are module+offset";
    /// Символы в очереди (далее число адресов).
    sym_pending: "символы: в очереди", "symbols: queued";
    /// Кадр ждёт символов.
    sym_resolving: "символ загружается…", "loading symbol…";
    /// Причина: файл модуля не найден.
    sym_module_not_found: "Файл модуля не найден", "Module file not found";
    /// Причина: файл модуля — другая сборка.
    sym_module_mismatch:
        "Файл модуля — другая сборка (размер образа)",
        "Module file is a different build (image size)";
    /// Причина: PDB не найден.
    sym_pdb_not_found: "PDB не найден", "PDB not found";
    /// Причина: PDB не совпадает с модулем.
    sym_pdb_mismatch:
        "PDB не совпадает с модулем (GUID/age)",
        "PDB does not match the module (GUID/age)";
    /// Символы: найденный модуль или PDB — другая сборка (идентичность из
    /// записи не совпала).
    sym_build_mismatch:
        "Файл символов — другая сборка (не та, что в записи)",
        "Symbol file is a different build (not the recorded one)";
    /// Символы: путь из данных отвергнут (сетевой, устройство).
    sym_path_rejected:
        "Путь из записи отвергнут (сетевой или устройство)",
        "Path from the recording rejected (network or device)";
    /// Причина: нет отладочной информации.
    sym_no_debug_info: "Нет отладочной информации", "No debug info";
    /// Причина: нет символа по адресу.
    sym_no_symbol: "Нет символа по адресу", "No symbol at the address";
    /// Причина: адрес вне модулей записи.
    sym_outside: "Адрес вне модулей записи", "Address outside the recorded modules";
    /// Причина: прочая ошибка (далее текст).
    sym_error: "Ошибка символов", "Symbol error";
    /// Имя — ближайший экспорт (может быть неточным).
    sym_export:
        "имя — ближайший экспорт (может быть неточным)",
        "name is the nearest export (may be inaccurate)";
    /// У сообщения нет стека — как включить.
    msg_no_stack:
        "Стека нет: CallstackConfig::messages (уровень сообщений со стеком)",
        "No stack: CallstackConfig::messages (level of messages with a stack)";
    /// У ожидания нет стека — как включить.
    wait_no_stack:
        "Стека нет: CallstackConfig::lock_waits",
        "No stack: CallstackConfig::lock_waits";

    // ── Добавлено с выносом строк ──────────────────────────────────────
    /// Открывающая кавычка вокруг имени в заголовках («имя»).
    quote_open: "«", "“";
    /// Закрывающая кавычка вокруг имени в заголовках.
    quote_close: "»", "”";
    /// Исходник: путь — не обычный файл.
    not_a_file: "не обычный файл", "not a regular file";
    /// Отметка разрыва: история была отсоединена от профайлера (`LiveCollector::detach`).
    detached: "история отсоединена", "history detached";
    /// Сводка панели: история отсоединена от профайлера — запись в неё не идёт.
    panel_hidden: "скрыта: не пишется", "hidden: not recording";
    /// Вид «Память»: запись неполная (далее число потерянных событий).
    mem_incomplete: "Запись неполная — потеряно событий:", "Recording incomplete — events lost:";
    /// Вид «Память»: потеряно блоков транспортом (далее число).
    mem_lost_blocks: "потеряно блоков:", "blocks lost:";
    /// Вид «Память»: что значит неполная запись.
    mem_incomplete_note: "утечки и итоги неточны", "leaks and totals are inaccurate";
    /// Предупреждение: из истории выпали блоки записи (переполнение бэклога
    /// приёма или потеря транспорта) — далее число блоков.
    history_gap: "Пропуск в истории — потеряно блоков записи:", "History gap — recording blocks lost:";
    /// Вид «Память»: приём не успевал, записи памяти прорежены (далее число).
    mem_thinned: "Приём не успевал — записи памяти прорежены:", "Ingest fell behind — memory records thinned:";
    /// Подсказка к предупреждению о прореженной памяти.
    mem_thinned_hint:
        "Поток событий памяти больше, чем успевает принять история: часть записей памяти убрана, зоны и блокировки целы. Утечки и итоги памяти неточны. Размер кольца не поможет — включите семплинг учёта памяти (sample_bytes) или пишите в файл.",
        "The memory event stream is larger than the history can ingest: some memory records were removed, zones and locks are intact. Leaks and memory totals are inaccurate. A bigger ring does not help — enable memory sampling (sample_bytes) or record to a file.";
    /// Вид «Память»: история памяти начинается позже истории зон (далее момент).
    mem_since: "память с", "memory from";
    /// Подсказка к предупреждению о пропуске в истории.
    history_gap_hint:
        "Приём не успевал за записью (бэклог переполнился) или транспорт потерял блоки: зоны и события памяти этого времени отсутствуют. Включите семплинг учёта памяти (sample_bytes) или увеличьте memory_budget.",
        "Ingest could not keep up (the backlog overflowed) or the transport lost blocks: zones and memory events of that time are missing. Enable memory sampling (sample_bytes) or raise memory_budget.";
    /// Вид «Память»: стеки выделений не поместились в таблицу (далее число).
    mem_stacks_dropped: "Таблица стеков полна — выделений без стека:", "Stack table full — allocations without a stack:";
    /// Подсказка к предупреждению о полной таблице стеков.
    mem_stacks_dropped_hint:
        "Таблица стеков процесса исчерпана: новые стеки не записываются, сводки по стекам неполны. Увеличьте её при запуске: prof_alloc::configure_stacks(StackTableConfig { max_stacks, max_frames }) или уменьшите callstack_depth.",
        "The process stack table is full: new stacks are not recorded, per-stack summaries are incomplete. Enlarge it at startup: prof_alloc::configure_stacks(StackTableConfig { max_stacks, max_frames }) or lower callstack_depth.";
    /// Подсказка к предупреждению о неполной записи памяти.
    mem_incomplete_hint:
        "Кольца потоков переполнялись, события памяти потеряны: выделения без освобождений могут оказаться ложными утечками, суммы — меньше настоящих. Увеличьте кольцо (ProfilerBuilder::ring_bytes) для потоков, пишущих память.",
        "Thread rings overflowed and memory events were lost: allocations without frees may be false leaks, totals are lower than real. Increase the ring (ProfilerBuilder::ring_bytes) for threads that record memory.";
    // ── Аудит UI, этап 4: полировка ──────────────────────────────────────
    /// Меню дорожки графика: шкала Y по значениям в окне.
    plot_scale_window: "Шкала по окну", "Scale to the window";
    /// Меню дорожки графика: шкала Y по всей истории.
    plot_scale_history: "Шкала по всей истории", "Scale to the whole history";
    /// Меню таймлайна: плотность строк.
    density: "Плотность строк", "Row density";
    /// Плотность: компактно.
    density_compact: "Компактно", "Compact";
    /// Плотность: обычно.
    density_normal: "Обычно", "Normal";
    /// Плотность: просторно.
    density_comfortable: "Просторно", "Comfortable";
    /// Меню «Потоки»: свернуть все дорожки.
    collapse_all: "Свернуть все", "Collapse all";
    /// Меню «Потоки»: развернуть все дорожки.
    expand_all: "Развернуть все", "Expand all";
    /// Меню «Потоки»: подсказка поля фильтра по имени.
    lanes_filter: "Фильтр по имени…", "Filter by name…";
    /// Меню «Потоки» и дорожки: поднять дорожку.
    lane_up: "Выше", "Move up";
    /// Меню «Потоки» и дорожки: опустить дорожку.
    lane_down: "Ниже", "Move down";
    /// Меню выделения: вид «Найти зону» по выделенному диапазону.
    find_in_selection: "Найти зону в выделении", "Find zone in the selection";
    /// Гистограмма «Найти зону»: линейная ось длительностей (иначе — логарифм).
    hist_linear: "Линейная ось", "Linear axis";
    /// Подсказка переключателя шкалы гистограммы «Найти зону».
    hist_linear_hint:
        "Длительности по линейной оси (иначе — по логарифмической)",
        "Durations on a linear axis (otherwise logarithmic)";
}
