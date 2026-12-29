# Changelog

## Не выпущено

- Исправлено: Ctrl+колесо меняет размер шрифта одинаково на любой частоте экрана (на 240 Гц щелчок мог не менять ничего).
- **Изменено (визуально):** сочетание в подсказке пустого списка закладок — со знаком клавиши: «Ctrl+,» вместо «Ctrl+Comma».
- Исправлено: поиск целого читал отрицательные числа как hex (`-10` искал −16). Знак разбирается отдельно, модуль — одинаково для обоих знаков (десятичный, `0x`/`h` — hex); второй знак (`--5`) — ошибка. Тест `integer_search_reads_both_signs_the_same_way`.
- Исправлено: переход (Ctrl+G, F3, слот, список закладок, поиск, `goto_offset`) молча терял недопечатанный байт — теперь записывает его, как уход стрелкой. Ctrl+Z при введённом первом нибле отменяет только его. Тесты `jumps_commit_the_half_typed_byte`, `undo_first_drops_only_the_half_typed_byte`.
- Исправлено: правый клик вне выделения оставлял старое выделение, и «Копировать» в меню копировало не то место. Тест `right_click_outside_the_selection_drops_it`.
- История: точка вне источника пропускается и не теряется; если на этой стороне нет ни одной доступной — `goto_out_of_range` с адресом ближайшей (раньше Alt+← молча ничего не делал). `HexState::history_mut()`. Тест `history_skips_addresses_missing_from_the_source`.
- События: `cursor_moved`/`selection_changed` приходят при любом изменении за кадр (F2, undo/redo, Tab, опустевший источник). **Новое поле** `HexEvents::view_changed` — пользователь сменил размер шрифта; структура не `#[non_exhaustive]`, полный литерал `HexEvents { … }` вне крейта потребует поля. Тесты `every_state_change_is_reported`, `font_zoom_and_reset_report_view_changed`.
- Курсор правки просит кадры только к границам мигания (4 в секунду вместо 25), а без фокуса рисуется ровно и кадров не просит. Тест `edit_cursor_repaints_on_blink_edges_and_not_without_focus`.
- Колесо не прокручивает одновременно и виджет, и внешний `ScrollArea`: родителю остаётся только остаток у края. Тест `wheel_scrolls_the_view_or_the_parent_but_not_both`.
- Автопрокрутка при выделении — 30 строк/с при любой частоте кадров; у предела кадров не просит. Тест `drag_autoscroll_speed_does_not_depend_on_the_frame_rate`.
- Список закладок строит только видимые строки; крестик подписан («Удалить закладку», `HexLabels::bookmark_remove`), фокус клавиатуры виден. Tab без текстовой колонки уходит к следующему виджету. Тесты `bookmark_popup_builds_only_visible_rows_with_labelled_buttons`, `tab_leaves_the_widget_when_there_is_no_text_column`.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах), smallvec 1.16.6.
- **Ломающее (ревью API оверлеев, 2026-11-11):** `Hint`, `HintKind`, `HintLine` — реэкспорт `egui_hint` вместо своей копии и конвертера `to_overlay_hint` (те же `&mut`-методы и поле `lines`, плюс `kbd`/`font`; `HintKind`/`HintLine` — `#[non_exhaustive]`). Подсказка ячейки ждёт новую `HexConfig::tooltip_delay` (0,4 с, `tooltip_delay_secs()` зажимает `0..=60`, NaN → 0,4) через `egui_hint::HoverDelay` (grace time egui между ячейками) — прежде появлялась сразу; ширина текста — `max_text_width(460)`. Карточки goto/поиска/«копировать как»/закладок — `Card::show_in`: подслой слоя виджета, а не `Order::Foreground` поверх чужих окон. Тесты `hover_hint_waits_for_the_tooltip_delay`, `h02_search_chrome_focus_owns_f3_after_pointer_submit` (слой карточки).

- Исправлено: Esc при открытом списке `ComboBox` (кодировка, ширина целого) в панели поиска закрывал панель вместе со списком — панель забирала Esc раньше списка. Теперь первый Esc закрывает только открытый список (или другое всплывающее окно egui), панель — следующим. Тест `h02_escape_closes_open_combo_before_the_overlay`.
- **Ломающее:** панели goto/поиска/«копировать как»/закладок переведены на общий скин и `egui-popup` (`Card`, `header`). В `HexTheme` удалены `overlay_bg`, `overlay_fg`, `tooltip_warning` (и зашитый красный крестика) — вместо них `HexTheme::overlay: egui_mods_core::overlay::OverlaySkin` (`dark()`/`light()` по умолчанию; мост `egui-theme-kit` собирает его через `overlay_skin`, фича `hex` теперь включает `overlay`). Миграция: `theme.overlay_bg` → `theme.overlay.bg`, `overlay_fg` → `overlay.fg`, `tooltip_warning` → `overlay.warn`.
- Вид панелей: ширина карточки — ровно 380 pt вместе с рамкой (была 382); внутренний отступ — 8 pt; крестик «×» нарисован линиями цвета `overlay.close` со своей подложкой при наведении и кольцом фокуса, подпись для скринридера прежняя; ошибки (goto/поиск) — `overlay.danger`, «устарело» — `overlay.warn`, строки списков и крестики закладок — в `overlay.fg`/`overlay.close`; рамка панели — `overlay.border` и тень скина (раньше `hair` и тень `egui`), кнопки внутри — по правилу скина (наведение — подложка и акцентный текст); выделение в полях — `overlay.selection_bg`/`selection_fg` (раньше `theme.selection`/`accent`). Предупреждение подсказки — `overlay.warn`.
- **Ломающее по виду:** подсказка при наведении переведена на `egui-hint` (`HintAt::pointer`, `HintCache<TooltipKey>`; зависимость `egui-hint`) в скине `HexTheme::overlay`. Публичные `Hint`/`HintLine`/`HintKind` и хук `HexView::hint` не изменены — это источник данных, внутри он конвертируется в `egui_hint::Hint`; строки, ключ кэша и условия показа (нет нажатия и drag, ячейка `exact`, пустая подсказка не показывается) прежние. Вид: рамка, фон, тень и скругление — скин (`overlay.bg`/`border`/`shadow`, отступ 8 pt); заголовок теперь `overlay.fg` (был `theme.fg`), текст — `overlay.fg` (был цвет стиля egui), приглушённые строки — `overlay.fg_dim`, предупреждение — `overlay.warn` с глифом перед текстом. Ширина: прежние 460 pt текста сохранены, наружная ширина подсказки — 478 pt (460 + 2·(8 + 1) на рамку).
- `AddressWidth::Hidden`: скрывает адресную колонку, её заголовок, зазор и разделитель; Auto-ширина использует освободившееся место, hit-test байтов сохранён. Значение по умолчанию не изменено.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- AccessKit: область данных — `Role::Grid` (было `Other`).
- Во встроенных шрифтах egui 0.37 нет «↑ ↓ → ⚠» — кнопки поиска «пред./след.» — `ICON_ARROW_UPWARD`/`ICON_ARROW_DOWNWARD`, «перейти по указателю» в инспекторе — `ICON_ARROW_FORWARD` (имя AccessKit — подпись), предупреждение в подсказке — `ICON_WARNING` из `egui-icons`; `tip_pointer` — «указатель на 0x…» / «pointer to 0x…» вместо стрелки. `egui_icons::install` — в `hex_view` и `hex_inspector`.

### Удаление устаревшего (2026-10-13)

Устаревшие пути удалены без прослоек совместимости.

- **Несовместимо:** `HexConfig::edit` по умолчанию `EditMode::ReadOnly` (правка —
  opt-in; раньше `Explicit`). Миграция: `HexConfig { edit: EditMode::Explicit, .. }`.
  С `serde`: конфиги, сохранённые без поля `edit`, теперь загружаются как `ReadOnly`.
- **Несовместимо:** одна типизированная схема ошибок. `eval_goto(input, env)`
  возвращает `Result<u64, GotoError>` (строковые `eval_goto`/`eval_goto_in` удалены;
  бывш. `eval_goto_err` стал `eval_goto`). Текст: `err.message(&cfg.texts)`.
  `Pattern::{parse_hex, from_text, from_int, from_query}` возвращают
  `Result<Pattern, PatternError>` (строковые обёртки и `from_query_in` удалены, суффикс
  `_err` убран). `SearchJob::error()` и `SearchState::error` — `PatternError`
  (`error_kind` удалён). Текст: `e.message(&labels)`.
- **Несовместимо:** русские `CopyFormat::label()`, `RegionKind::label()`,
  `ByteCategory::label()` удалены — `label_in(&cfg.texts)`. Технические `label()` у
  `Radix`/`Unit`/`Endian`/`TextEncoding` остались.
- **Несовместимо:** `HexState::bookmarks()` теперь возвращает `&Bookmarks`;
  изменяемый доступ — `bookmarks_mut()`; `bookmarks_ref()` удалён.
- `layout` (`Geometry`, `Hit`) и `HexState::{geometry, drawn_scroll, glyph_layouts,
  window_reads}` больше не `#[doc(hidden)]`: документированный публичный API для
  оверлеев хоста (README, раздел Geometry).

### Фокус и цвета на акценте (2026-10-12)

- `HexTheme::cursor_text` (новое поле, пресеты заполнены): цвет цифр и символа
  под заливкой курсора в активной колонке (вне правки). Раньше текст брал обычный
  `fg` и на курсоре SlateRider читался 1.2–4:1. Мост `hex_theme` ставит
  `cursor = accent_fill α150` и чернила, читаемые на сложенном курсоре (≥ 4.5:1).
  Литерал `HexTheme { .. }` вне крейта потребует нового поля (в VectRE/E-NxT/NxT-REDB
  литералов нет — берутся пресеты).
- Каретка правки — рамка ячейки 1 px `Inside` (была `expand(1)` + 1.5 px `Outside`:
  залезала на 2.5 px в соседей). Контур выделения (`outline_rect` и многострочное
  кольцо) тоже `Inside`: линия лежит в ячейках выделения, не снаружи.

### Заявки VectRE: RV-H H7 №4–6, UI-3 №1–2 (2026-10-12)

Всё добавочное и по умолчанию выключено. У `HexSource` новые методы с умолчаниями
(`readable_end`, `holes_version`), у `HexConfig`/`HexEvents` новые поля — литералы
структур этих двух типов, собранные через `..Default::default()`, не затронуты.
**Но `HexLabels` теперь `#[non_exhaustive]`**: литерал `HexLabels { .. }` и
`..Default::default()` вне крейта не компилируются — берите `russian()`/`english()` и
присваивайте поля (тип появился в этой же ветке, выпущенных потребителей нет).

- **`HexConfig::collapse_holes`** (умолч. `false`): строки только по читаемым отрезкам
  источника, между ними — строка-разделитель с размером пропуска (`HexLabels::gap_row`),
  адреса настоящие. Новый метод `HexSource::readable_end(offset) -> Option<u64>` (конец
  читаемого отрезка; умолчание `None` = «до конца источника», пробрасывается через
  `&T`/`Box<T>`/`Arc<T>`) вместе с `next_readable` даёт карту отрезков за O(отрезков)
  вызовов. Обход источника идёт **порциями** (≤ 4096 вызовов и 3 мс на кадр, перерисовка
  запрашивается только пока строим), читаемые отрезки кэшируются под
  `(len, base, HexSource::holes_version())` — рост `version()` данных и смена `bpr`
  (Auto при ресайзе) источник заново не трогают, серии строк пересобираются из кэша (чистый
  CPU). Новый `HexSource::holes_version() -> u64` (умолчание 0, пробрасывается через
  `&T`/`Box<T>`/`Arc<T>`): растите его, когда регионы появились/исчезли/сдвинулись;
  контракт `next_readable`/`readable_end` описан в их доках. Бессмысленные ответы
  (`readable_end <= offset` — шаг страницей, а не байтом; нечитаемый «читаемый» байт —
  страница считается дыркой) терпятся ограниченно; сдавшийся обход (> 1M отрезков, > 2M
  вызовов, > 1024 плохих ответов) показывает обычную сетку и один раз выставляет
  `HexEvents::collapse_incomplete`. Скроллбар решается по сжатому числу строк (контент,
  который после сжатия помещается, полосы не показывает). `snap_*` садится на настоящий
  читаемый байт (`конец отрезка − 1` / начало следующего), `goto` с `select_len` не заходит
  за читаемый конец серии. Контур выделения рисуется по кускам: не заходит в
  строки-разделители и соседние куски, обрезанные края открыты. Подписи разделителей
  кэшируются (без `String` на кадр). `HexState::visible_pieces()` — показанные куски
  (`viewport_offsets()` накрывает и скрытые пропуски — задокументировано). Прокрутка, goto (адрес в дырке —
  к ближайшей читаемой строке, вне источника — прежний `goto_out_of_range`), клавиатура
  (вверх/вниз/страницы перешагивают пропуск, курсор не уходит в скрытую строку),
  выделение, поиск, закладки работают через пропуски. Каждый видимый отрезок строки имеет
  свои кэши окна/детекта (кадр без изменений ничего не перечитывает).
- **`HexEvents::clicked: Option<(u64, Column)>`** — первичный клик мыши по байту
  (клавиатурные перемещения его не выставляют).
- **`pub use smol_str::SmolStr`** в корне крейта.
- **Копирование из кода** (общий путь с Ctrl+C — `input::copy_payload`):
  `HexState::copy_as(source, cfg, fmt) -> Result<CopyOutcome, CopyRejection>` и
  `HexState::request_copy(fmt)` (исполняется виджетом в следующем кадре без фокуса,
  события `copied` / `copy_truncated`). **Недоступные байты (дырки без патча) больше не
  превращаются в `00`:** hex-форматы (`HexSpaced`, `HexCompact`, `HexDump`) пишут `??`
  (`CopyOutcome::had_holes`, `HexEvents::copy_had_holes`), остальные форматы (массивы,
  Python, Base64, текст) отказывают — `CopyRejection::Holes`, `HexEvents::copy_rejected`.
  `format_bytes_masked` — то же для своих буферов с маской достоверности.
- **`HexLabels`** (`HexConfig::texts`): `russian()` (умолч.) и `english()` — названия форматов
  копирования, заголовки окон, ошибки goto, подсказки поиска/закладок (сочетания берутся из
  актуального `KeyMap`), подсказка при наведении, описание для скринридера, подпись
  разделителя, ошибки goto/`Pattern`/`FillError`, подписи инспектора и поле `revision`.
  `CopyFormat::label_in(&HexLabels)`, `RegionKind::label_in`, `ByteCategory::label_in`
  (русские `label()` позже удалены); `GotoError::message`,
  `PatternError::message`, `GotoError::message`, `FillError::message` — тексты по подписям
  хоста. Кэш подсказки при наведении учитывает отпечаток подписей и поколение окна/детекта
  именно того куска, над которым курсор.

### Слоты закладок: новые умолчания (VectRE UI-1, 2026-10-12)

- **Изменено поведение по умолчанию.** `KeyMap::bookmark_slot_goto` теперь
  `Alt` (было `Ctrl`), `bookmark_slot_set` — `Ctrl+Alt` (было `Ctrl+Shift`).
  Умолчания согласованы с `egui-listing` и не пересекаются с Ctrl+1…9
  вкладок `egui-tabs`. Прежнее поведение — задать оба поля в `KeyMap`
  вручную (`COMMAND` / `COMMAND | SHIFT`) — но сравнение теперь точное, а
  Ctrl+цифра снова столкнётся с вкладками `egui-tabs`.
- Слоты сравнивают модификаторы **точно** и цифру — и по физической клавише
  (`consume_digit_exact`, AZERTY / QWERTZ); текст того же нажатия
  (`Alt+1` → `"1"`) не попадает в правку байтов. Подсказка
  в списке закладок показывает `Ctrl+Alt+1…9`.

### H04 — границы Region и undo scope (2026-10-08)

- `Region::len` насыщается до нуля после ручного end<start, согласованно
  с is_empty; публичный malformed range не вызывает underflow.
- `with_undo_group` закрывает свой уровень через safe RAII при unwind,
  не теряя committed edits и не закрывая внешнюю вложенную группу.
  Следующие независимые правки не попадают в аварийно оставленную группу.
- Два actual Rig oracle проверяют raced AB/navigation подтверждение,
  сохранность committed overlay/undo и exactly-once сохранённые ниблы.

### H01–H03 — повторный аудит (2026-10-08)

- Optimistic проверка len/base/version после чтения draft и originals
  подтверждения предотвращает мутацию patches/undo при публикации из read.
  `DraftReadStatus` различает race и обычную дырку; `low_nibble` сохраняет
  второй введённый нибл прерванного подтверждения. Без retry/блокировки.
- F3/Shift+F3 overlay принадлежат сфокусированному search editor, а не
  чужому полю ввода; потребляются только fresh немодифицированные команды.
- После Enter-submit search editor сохраняет фокус; F3 также поддерживает
  кнопки/checkbox именно этого Area по layer identity actual response.
  Legacy search flow восстановлен без разрешения чужих редакторов.
- Click-submit «Найти» явно фокусирует actual Run Response, поскольку
  обычный pointer Button в egui сам focus не запрашивает; F3 продолжает поиск.
- Проверка backward поиска около `u64::MAX` подтвердила существующий
  корректный invariant `hi + overlap <= end`; лишняя правка не внесена.

### H02–H03 — владение вводом и bounded search (2026-10-08)

- Native Copy без клавиши поддержан и объединён с keyboard binding в одну
  выдачу; custom KeyMap сохраняется. Blur/disabled/modal-blocked UI не
  применяют ввод; owned drag учитывает финальную primary release-позицию.
- Enter overlay подтверждается только владельцем TextEdit до его lost-focus;
  modified/repeat Escape не закрывает overlay и не потребляется.
- `MAX_SEARCH_CHUNK_BYTES` (1 МиБ), `MAX_SEARCH_PATTERN_BYTES` (64 КиБ),
  `SearchJob::error`: слишком большой или некорректный образец — явная
  terminal ошибка, видимая также через `SearchState::error`, без чтения.
  Чанк зажимается, образец не усекается; parsers не создают unbounded scratch.
- Deadline использует checked arithmetic, один шаг ограничен одной секундой.
  Бюджет cooperative: callback источника и один ограниченный scan не прерываются.

### H01 — происхождение draft и ReadOnly (2026-10-08)

- Незавершённый нибл хранит цель, len/base/version источника и предыдущее
  значение байта. Старый нибл не объединяется с байтом нового источника.
- Отзыв прав правки (ReadOnly или неправимый формат) не коммитит draft
  при навигации; UI undo/redo в ReadOnly не меняют committed patches.
  Программные API правки/undo остаются под управлением приложения.
- Новые `HexEditDraft`, `InterruptedEdit`, `EditInterruptReason`,
  `HexEvents::interrupted_edits` и `HexState::edit_draft` передают данные
  прерванной правки потребителю для сохранения/проверенного восстановления.
  Внутренняя очередь не накапливается, автоматического переноса правки нет.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

Аудит 23.09.2026 и новые возможности.

**Исправлено**
- `byte_at` брал байт из вида окна, собранного под патчи прошлого кадра: undo → новая правка →
  undo в одном кадре (и Ctrl+Z + ввод, и коммит нибла) воскрешали снятый патч. Окно теперь
  хранит сырые байты отдельно от вида с патчами.
- Источники около 2⁶⁴: переполнение `first * bpr` (паника в debug), потеря точности `f64`
  (курсор вне окна после goto, колесо не двигало на 2⁵⁸ строк). Прокрутка — точная строка `u64`
  + доля; вся арифметика строк насыщающая.
- Дырки: вызов `read` на байт дырки и бюджет только между чанками — миллионы вызовов за кадр на
  живой памяти. Новый `HexSource::next_readable`, бюджет проверяется и внутри чанка; документация
  `read` приведена к коду.
- Регионы, начинающиеся ниже `base`, «заворачивались» (`wrapping_sub`) и пропадали в стилях,
  overview и выделении двойным кликом.
- Delete/Backspace по выделению писал запись undo на каждый байт (256 записей — и старые
  правки молча терялись), ограничивал откат 1 МиБ; теперь одна групповая запись и обход только
  патчей диапазона.
- Вставка в текстовую колонку разбиралась как hex («Cafe» → `CA FE`); обрезка пробелов
  непоследовательна; непредставимые символы молча становились `?`.
- `write_bytes` читал источник дважды на байт — теперь один блок; redo правки в дырке ничего
  не делал.
- Overview пересчитывал всю энтропию на любую правку (мигание) и цвета регионов по версии
  патчей.
- Копирование до 64 МиБ синхронно и молча обрезалось.
- NaN/∞ в `font_size`, `overview_width`, `search.budget_ms` (паника `Duration::from_secs_f32`).
- 32-битные усечения `(len - off) as usize` до `min`.
- История сдвигала позицию, даже если точка вне источника.
- Кэш детекта не видел изменений хуков `HexView`; «RVA → VA» считался от начала среза.
- Поиск копировал все результаты каждый кадр; новый запуск показывал «устарели» по ключу
  старого; ASCII/Latin-1 молча заменяли символы на `?`.
- `cargo doc`: битая ссылка в `layout.rs`; мёртвый код и дубли (выделение Shift ×4, декодер
  LE/BE ×3, два чтения с дырками, `addr`/`addr_of`).

**Добавлено**
- `HexSource::next_readable`; проброс всех методов через `&T`/`Box`/`Arc`.
- `Patches`: хранение отрезками, `splice`, `revert_range`, `segments`, `covers`,
  `changes_since`, `refresh_originals`.
- Undo: группы (`UndoStack::begin_group/end_group`, `HexState::with_undo_group`), лимит памяти
  (`cfg.undo_bytes`), `EditKind::Fill`; `HexState::fill_offsets`/`fill_selection`.
- `HexState::set_linked_offsets` (подсветка синхронизации, `HexTheme::linked`),
  `HexEvents::viewport_changed: Option<Range<u64>>`, `copy_truncated`, `paste_rejected`.
- Инспектор: f16, bf16, u24/i24, u128/i128, дата/время DOS; модуль `values`.
- Goto-выражения (`eval_goto`, `GotoEnv`): `+ - *`, скобки, `$`, `$start`, `$end`, `$base`.
- Поиск: `SearchScope` (диапазон, назад, первое совпадение), `find_scoped`, флажки «в
  выделении» и «назад» в overlay; кодировка `TextEncoding::Utf16Be` (текст, копирование,
  вставка, поиск).
- Возможность `serde`: `HexConfig`, `Patches`, закладки (`serde_bookmarks`).
- AccessKit: `WidgetInfo` основного виджета, подписи кнопок overlay.
- `HexConfig::{copy_limit, paste_limit, undo_bytes, refresh_originals}`, `font_size_px`,
  `overview_width_px`, `SearchConfig::budget`; `HexView::{version, rva_base}`;
  `HexState::{scroll_position, replace_patches, refresh_originals, byte_at}`;
  `HexRegions` — `Send + Sync`.

**Несовместимо**
- `HexEvents::viewport_changed`: `bool` → `Option<Range<u64>>`.
- `UndoStack::undo/redo` возвращают `Option<&[Edit]>` (запись может быть группой).
- `parse_paste(text, enc, column) -> Result<Vec<u8>, char>`.
- `Pattern::from_text` возвращает `Result`.
- Новые варианты `TextEncoding::Utf16Be`, `EditKind::Fill`; новые поля `HexConfig`, `HexTheme`,
  `SearchPopup`, `SearchState` (конструирование литералом — через `Default`).
- `SearchJob::results()` при обходе назад — по убыванию.

**Изменено**
- Общие куски вынесены в `egui-mods-core` (поведение не изменилось): санитизация чисел
  конфига (`font_size`, `overview_width`, `search.budget_ms`, «строк в окне» для прокрутки) —
  `sanitize::{finite_or, clamp_or, positive_or, non_negative_or}`; шаг масштаба шрифта по
  Ctrl+колесу — `text::zoomed_font_size` (тот же код, что у `egui-listing`); вертикальный
  сдвиг текста ячеек — `text::ink_center_y`; hex-запись байтов в `format_bytes`
  (`HexSpaced`, `HexCompact`, массивы, `HexDump`) — `fmt::push_hex_bytes`/`push_hex_byte`,
  вывод байт-в-байт прежний.
- Headless-тесты на общем стенде `egui-test-rig` (dev-зависимость): `tests/common` больше не
  собирает `RawInput`, события и развёртку фигур сам.
- README переведён на английский, как у остальных крейтов workspace (содержание прежнее).

## 0.1.0 — 2026-09-19

Первая версия.

- Модель: `HexSource` только для чтения (дырки, `version`), `BytesSource`, `HexRegions` со
  слоями и ленивым индексом, `Patches` (оверлей `оригинал/новое`, `runs`, `apply_to`),
  `UndoStack` с коалесценцией, хуки `HexView`.
- Виджет `hex_view`: колонки `[гаттер] │ адрес │ данные │ [текст] │ [overview] │ скроллбар`;
  радиксы/юниты/LE-BE, `Auto` bpr, кодировки текста ASCII/Latin-1/UTF-8/UTF-16LE; слои стилей
  (категории, регионы `Band/Ink/Both` с торцами, детект строк/указателей/энтропии, поиск,
  патчи, дырки, вхождения выделения, выделение единым контуром, курсор/hover в обеих колонках);
  прокрутка в строках `f64` (источники до 2⁶⁴), плавная прокрутка, вспышка цели; клавиатура
  и мышь (drag-выделение, двойной/тройной клик, скроллбар, overview); правка
  `ReadOnly/Explicit/Direct` ниблами и символами, вставка поверх, откат байта; поиск
  hex-маски/текст/целое с бюджетом на кадр; overview регионов/энтропии; overlays goto
  (`+off`, имена), поиск, «копировать как», закладки; подсказка со стандартными строками и
  хуком; события кадра.
- `hex_inspector`: целые/float/символы/указатель/RVA/время/GUID/LEB128, сводка выделения
  (сумма, CRC-32, энтропия).
- Кэш галлей ячеек с `override_text_color`; сброс по отпечатку шрифта и по зонду атласа
  глифов epaint.
- `NavigationHistory`/`Bookmarks` перенесены в `egui-mods-core` (реэкспорт в `egui-listing`).
- Подписи колонок — в конфиге (`ColumnLabels`), глубина undo — живой `cfg.undo_depth`,
  overlay-панели — в цветах темы, сводка инспектора кэшируется.
- Аудит 21.09.2026 (модель/пайплайн/ввод/доки/тесты): `read_patched` терял байты за первой
  дыркой; правка в дырке молча игнорировалась; ключ кэша галлей обрезал длинные подписи
  адреса и склеивал строки; bucket-ы overview не покрывали полосу на коротких источниках;
  мёртвые поля конфига/темы; спека приведена к коду.
- Визуальная ревизия 21.09.2026: текстовая колонка прижата к правому краю (`TextAlign`,
  раньше при фиксированном bpr справа зияла пустота), строки рисуются целиком
  (`snap_scroll`), инспектор перестал раздувать контейнер длинными значениями
  (боковая панель выдавливала hex-виджет), демо переключает все темы workspace.
- 74 unit + 39 headless-тестов виджета (на момент 0.1.0); демо `hex-demo` со скриншот-режимом
  (`HEX_DEMO_SCENE=image|memory|light|search|edit|pack:<id>`).
