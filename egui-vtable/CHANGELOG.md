# Changelog

## Не выпущено

- `TableRow::has_cell_ui`: `false` у текстовых колонок избавляет от лишнего `Ui` на каждую видимую ячейку (кадр замера: 142 мкс против 303 с ним; по умолчанию `Ui` создаётся, как раньше).
- Быстрее: новая `rows_version` под сортировкой начинает с прошлого порядка — правка нескольких строк больше не сортирует таблицу с нуля (1 млн строк: 40 → 3–4 мс, при 10 тыс. изменённых — 27 мс); усечение не сортирует вовсе.
- Программам чтения с экрана: строка читается целиком, строка под курсором объявляется текущей, у заголовков — роль и направление сортировки, у таблицы — множественный выбор.
- Исправлено: при `auto_scroll_on_append` щелчок колеса вверх всегда отпускает конец списка. На частых экранах и при высоких строках поток новых строк возвращал вид обратно.
- Исправлено: клик по строке без `key()` терялся, если между нажатием и отпусканием в источник дописали строки.
- Исправлено: после Esc во время ресайза колонки или перетаскивания ползунка отпускание кнопки давало прыжок.
- Исправлено: таблица в окне без фокуса отменяла перетаскивание, начатое в другом окне приложения.
- `StreamQueue` будит окно, где создана, а не главное; `StreamQueue::for_viewport` задаёт окно явно.
- `TableEvents::columns_changed`: пользователь скрыл/показал колонку в меню шапки или закончил менять ширину (одно событие по отпусканию). Тест `columns_changed_fires_once_per_resize_and_on_menu_toggle`.
- Исправлено: при смене `rows_version` со сдвигом строк якорь Shift-диапазона прыгал на курсор. Теперь он едет со своей строкой по ключу; строка исчезла — встаёт на курсор. После `replace_selection` якорь (первая строка набора) тоже сохраняется. Тест `shift_anchor_follows_its_row_and_falls_back_to_the_cursor`.
- Производительность: снимок ключей выделения обновляется по разнице — ключ спрашивается только у новых строк, а не у всех выделенных. Тест `growing_a_large_selection_asks_keys_only_for_new_rows`.
- `layout::wheel_leftover` переехал в `egui_mods_core::scroll` (прежний путь — реэкспорт). Скрытая `frame::draw_header` получила параметр `columns_changed`.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); эталоны `frame_snapshot` пересняты: хеш берётся с `Debug` фигур, а epaint 0.38 добавил поля; без них все 42 кадра совпали с 0.37 символ в символ.
- `TableRow[Ctx]::cell_ui`: настоящий egui-контрол в видимой ячейке, стабильный id строки/колонки, content-rect и clip; `true` заменяет штатные painter/hit-test/editor. `cell` по-прежнему задаёт канонический текст copy/filter, `cell_enabled` отключает контрол.

- Добавлен `TableRow[Ctx]::cell_enabled`: disabled checkbox/button сохраняют геометрию, отключают ввод и приглушаются.

- Opt-in `TableTheme::button_height`, `header_separators` и `CellKind::ActionLink` для компактных consumer-таблиц: крупная область кнопки, спокойная шапка и текстовые действия. Default Button geometry сохранена; новый тип поддерживает подсказки таблицы/дерева и курсор-руку.

- Обрезанный заголовок колонки показывает полное название при наведении (общий renderer шапки таблицы/дерева).

- Исправлены hover_text/hover_ui над Button/Checkbox и статичными ячейками выделяемых строк: подсказка привязана к настоящему Response после отрисовки контрола, без конкурирующей hover-зоны.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- AccessKit: строка — `Role::Row` (было `SelectableLabel`), флажок — `Role::CheckBox`. Эталоны `frame_snapshot` пересняты: у `Glyph` в epaint 0.37 новое поле `is_color`, поведенческие сценарии совпали.

### Стабильные клики по keyed-строкам (2026-10-16)

- ID строки со стабильным key больше не меняется при каждой версии данных:
  append между press/release не отменяет click/double-click. Удаление key
  по-прежнему не передаёт нажатие строке-замене. Unkeyed version guard сохранён.

### Плотные колонки и независимая шапка (2026-10-15)

- Меню колонок компактное (160 pt), с выровненными слева пунктами и счётчиком
  видимых колонок; последняя колонка по-прежнему защищена от скрытия.
- Follow сохраняет дно при изменении высоты viewport, в том числе после
  первого расчёта DPI; ручной ввод по-прежнему имеет приоритет (также в vtree).
- `TableState::is_at_bottom()` / `TreeState::is_at_bottom()` позволяют хосту
  сохранить follow при batch-замене истории той же длины.
- `ColumnDef::header_align`: выравнивание шапки отдельно от содержимого;
  `None` сохраняет наследование `align`.
- `ColumnDef::{resizable,max,padding_x}`: блокировка resize отдельных колонок,
  верхняя граница ширины и настраиваемые отступы. Умолчания прежние;
  layout, resize и override соблюдают min/max, NaN/∞ нормализуются.
- Несортируемая шапка больше не резервирует место под стрелку — узкие ID
  не обрезаются из-за несуществующего элемента.
- Шапка/layout общие с vtree; дерево использует те же настройки отступов ячеек.
- Для пользователей литералов `ColumnDef { .. }` добавлены поля; рекомендуется
  конструктор `ColumnDef::new` и builder-методы.

### Удаление legacy (2026-10-13)

Убраны устаревшие и дублирующие API; поведение живых путей не менялось.

- **Ломающее:** `TableState::scroll_row_debug` / `set_scroll_row_debug`
  удалены. Миграция: `scroll_row` / `set_scroll_row`.
- **Ломающее:** `TableState::apply_eviction` и `shift_indices_for_eviction`
  удалены вместе с `RetentionBuffer`-путём. Миграция: `StreamSource` с
  `virtual_table` — виджет сам сдвигает выделение, курсор, редактор и
  прокрутку (якорь прокрутки под фильтром/сортировкой покрыт тестами
  `stream_widget`).
- **Ломающее:** `impl TableSource for RingBuffer` удалён. Миграция:
  `StreamSource` для FIFO-потока, `Vec` / срез для остального.
- **Ломающее:** `virtual_table_source[_with]`, `TableState::filtered_len_source[_with]`
  и `export_order_source_with` удалены; `virtual_table[_with]`,
  `filtered_len[_with]` и `export_order[_with]` теперь обобщены по
  `TableSource` (срезы и `Vec` работают как раньше). Миграция: переименовать
  вызов; для `export_order_source_with(&s, &(), ..)` — `export_order(&s, ..)`.
- **Ломающее:** `TableEvents::drop_over` заменено методом
  `TableEvents::drop_allowed()` (`drop_hovering == Some(true)`).
- **Ломающее:** `RowDragPayload::rows()` и `RowRanges::as_slice()` удалены
  (плоский вектор больше не кэшируется). Миграция: `rows_iter()` /
  `RowRanges::iter()`, при необходимости `.collect::<Vec<_>>()`.
- **Ломающее:** `RowDragPayload::rows_iter()` возвращает `Option<RowIndices<'_>>`
  вместо `Option<Box<dyn Iterator>>`, `RowRanges::iter()` — `RowIndices<'_>`:
  без аллокаций, `ExactSizeIterator` (`len()`), `Clone`. Обычные
  `for`/`collect`/`map` вызовы не меняются.
- Исправлено: удерживаемый (ещё не забранный `take_edit_draft`) черновик
  правки при FIFO-выселении `StreamSource` теперь едет вместе со своей
  строкой (`CellEditInterrupted::row`); у выселенной строки индекс прежний,
  identity — `key`. Раньше это делал только удалённый ручной путь.
- **Ломающее:** `ColumnState::hidden_mut` удалён. Миграция: `is_hidden` /
  `set_hidden`.
- `Selection` теперь реэкспорт `egui_mods_core::Selection` (те же варианты,
  дополнительно `Hash`); путь `egui_vtable::Selection` прежний.
- Внутреннее: защита внешнего порядка — enum `ExternalOrderGuard` вместо
  `Option<Option<..>>`; публичное API `set_accepted_external_sort` /
  `clear_accepted_external_sort` не менялось.
- Тесты: покрытие якоря прокрутки при FIFO-выселении перенесено на
  `StreamSource` (`fifo_eviction_in_identity_view_keeps_top_row`,
  `fifo_eviction_under_sort_keeps_top_source_row`,
  `fifo_eviction_moves_a_held_draft_with_its_surviving_row`).

### Заявка VectRE ADOPT-1 №7: данные и представление в отметке экспорта (2026-10-13)

- `ExportView::data_stale(&state, &rows, rows_version) -> bool` (без `cols`,
  O(1), без аллокаций): изменились ли **данные**. Прерывать идущий экспорт
  нужно только по нему — он пишет по захваченным `order` / `columns`, поэтому
  смена фильтра, сортировки, маски и колонок его не портит.
  `ExportView::view_changed(&state, &cols)` — изменилось ли представление.
  `ExportView::source_len()` — длина источника в момент снимка.
  `ExportView::columns_valid(&cols)` — захваченные колонки ещё есть в
  определениях (`max < cols.len()`, O(колонок), без аллокаций); цикл экспорта
  прерывается по `data_stale || !columns_valid`.
- Усечение с последующим дорастанием: `TableState` считает замеченные
  усечения (одно сравнение длины в общей точке пересборки индекса — кадр
  виджета, `filtered_len`, `export_order`), счётчик входит в данные отметки.
  Источник, который хоть на одном кадре после снимка был короче, делает
  `data_stale` истинным, даже если потом дорос до прежней длины или больше.
  Без кадра между усечением и дорастанием (например, `clear()` + заполнение в
  одном обработчике) legacy-источник без `source_id` / FIFO-окна это не
  выдаёт — контракт `rows_version` в README уточнён: замена содержимого требует
  новой версии, без неё — только дописывание и усечение хвоста.
- README: прямое сравнение `view.stamp` с `state.export_stamp(..)` строгое
  (любая смена длины — «не равно»); для решений об экспорте — методы выше.
- `ExportStamp` внутри разделён на данные (`source_id`, FIFO-голова
  `(source_id, content_revision, first_sequence)`, `rows_version`, длина,
  эпоха `invalidate_view`) и представление (фильтр, сортировка, `sort_external`,
  маска, колонки).
- Решения: `invalidate_view()` — смена **данных** (консервативно: «данные той
  же длины могли поменяться молча»; так же `remap_selection`); сдвиг головы
  FIFO и `content_revision` — данные; усечение источника — данные
  (индексы могут выйти за границу), в том числе замеченное кадром и потом
  «заросшее»; **чистый рост длины не считается
  устареванием**: контракт крейта — дописывание в хвост не требует смены
  `rows_version` и не сдвигает индексы существующих строк, захваченный `order`
  остаётся верным (новые строки в файл не попадут).
- **Смена семантики:** `ExportView::is_stale` = `data_stale || view_changed`, то
  есть больше не возвращает `true` при чистом росте длины источника (раньше
  любая смена `rows.len()` была устареванием). Миграция: если нужна прежняя
  строгость — добавьте `view.source_len() != rows.len()`; для прерывания
  экспорта переходите на `data_stale`.

### Аудит 2026-10-12, этап 3b: общий каркас

- Покадровый скелет вынесен в `#[doc(hidden)] pub mod frame` (его же
  использует `egui-vtree`): `FrameGeom` (прямоугольники шапки/тела/полосы
  прокрутки, пределы прокрутки), `layout_columns`, `scroll_frame` (follow,
  `scroll_to` по центру, колесо с остатком родителю, автопрокрутка при drag,
  `origin`/`scroll_y`/диапазон строк), `draw_header`, `guard_unprepared`,
  `header_drop_denied`, `paint_chrome` (сетка, рамка, метка сброса),
  `paint_scrollbar`, затворы Ctrl+A / Ctrl+C. `widget.rs` таблицы короче на
  ~230 строк; порядок отрисовки и обращений к `ui` прежний.
- `#[doc(hidden)] pub mod hooks`: `directed` (общее тело `compare_dir`) и
  макрос `forward_unit_ctx_hooks!` — мост `TableRow -> TableRowCtx<()>` (и
  `TreeNode -> TreeNodeCtx<()>` в дереве) пишется в одном месте.
- Общий supertrait для хуков `TableRow`/`TreeNode` **не введён**: потребители
  пишут `impl TableRow for X { fn cell(..) }`, а метод supertrait'а нельзя
  определить в `impl` подтрейта (E0407) — это ломало бы VectRE, E-NxT и
  NxT-REDB. Расхождение умолчаний (`compare` / `matches` обязательны у
  `TableRow`, необязательны у `TreeNode`) оставлено и описано в документации
  трейтов.
- Тесты: `tests/frame_snapshot.rs` (эталонные хеши всех фигур кадра: шапка,
  сетка, скруглённая рамка, полоса прокрутки, метка сброса, автопрокрутка,
  Ctrl+A / Ctrl+C, AccessKit; сняты до рефакторинга; игнорируемый замер
  `frame_cost_100k`), `tests/trait_surface.rs` (все хуки с точными
  сигнатурами, прямые `impl TableRowCtx`, пересылка моста).

### Аудит 2026-10-12, этап 3: производительность на 1M

- Перетаскивание большого выделения (`P8`): при выделении от
  `RowRanges::MIN_SELECTION` (4096) строк и порядке отображения без фильтра
  и сортировки payload несёт `DragItems::RowRanges` (отрезки исходных
  индексов), а в происхождении drag лежит выделение отрезками. Раньше
  материализовались `Vec<usize>` на выделение (8 МБ на 1M) и замороженная
  копия поштучно: кадр начала drag на 1M выделенных строк — 8–12,6 мс до,
  0,03 мс после (`cargo test -p egui-vtable --release --test drag_ranges --
  --ignored --nocapture perf_drag`). Меньшие выделения и отсортированный/
  отфильтрованный вид остаются `DragItems::Rows(Vec<usize>)`. Замер — для
  строк без `TableRow::key()`: у таблицы с ключами начало drag по-прежнему
  собирает ключи выделения (`Vec<u64>`, сортировка) для переноса при смене
  `rows_version` посреди перетаскивания.
- Публичный API: новый вариант `DragItems::RowRanges(RowRanges)`
  (**совместимость**: исчерпывающий `match` по `DragItems` у потребителя
  потребует новую ветку; `RowDragPayload::rows()` по-прежнему возвращает
  `Option<&[usize]>` — для отрезков вектор собирается лениво при первом
  вызове). Новые: `RowRanges` (`new`, `ranges`, `len`, `contains`, `iter`,
  `as_slice`, `MIN_SELECTION`), `RowDragPayload::{rows_iter, row_ranges,
  contains_row}`; `node_bits()` для таблицы по-прежнему `None`.

### Аудит 2026-10-12, этап 2: дублирование, паритет, мёртвый код

Общий код (одно место вместо копий в таблице и дереве):

- `ColumnState` (`#[doc(hidden)]`): флаги скрытия, override-ширины и их методы
  `is_column_hidden` / `set_column_hidden` / `column_width_override` /
  `set_column_width` — одно хранилище для `TableState` и `TreeState`.
- `dnd::probe_drop_rounded`, `dnd::resolve_drop`, `dnd::header_drop_zone` —
  общий хвост разбора цели сброса (подпись у указателя, курсор, подсветка) и
  шапка как зона «сюда нельзя». Копии в `widget.rs` обоих крейтов удалены.
- Клавиатурная навигация (клавиша → позиция, докрутка, кэш позиции курсора,
  выбор колонки для F2), `same_mask`, правило «первое отпускание кнопки кадра»
  (`dnd`, `pointer_gesture`, цель сброса дерева) и запись TSV-ячейки живут в
  `egui-mods-core` (`nav`, `mask`, `pointer`, `tsv::write_cell`).
- `BoundedTsv`, `publish`, `bounded_count` и типы бюджета копирования
  (`CopyLimits`, `CopyLimitKind`, `CopyRejection`, `CopyOverflow`,
  `CopyTruncated`) переехали в `egui_mods_core::tsv`; прежние пути
  `egui_vtable::{CopyLimits, …}` и `egui_vtable::clipboard::BoundedTsv`
  сохранены реэкспортом (BoundedTsv использует VectRE).

Паритет с `egui-vtree`:

- Настоящие `TableState::scroll_row()` / `set_scroll_row(f64)` — хост может
  сохранять и восстанавливать прокрутку; нефинитное значение отбрасывается.
- `replace_selection`: курсор — **последний** входящий индекс (раньше —
  максимум набора); якорь пользователя сохраняется, если входит в новый
  набор, иначе — первый входящий; пустой набор снимает якорь и курсор.
- `set_columns_menu_title(Option<Arc<str>>)` и `set_copy_columns(Option<Arc<[usize]>>)`:
  подпись меню и набор колонок копирования без `Box::leak` (перекрывают
  `TableConfig::columns_menu_title` и `CopyColumns::Set(&'static [usize])`,
  пока заданы).
- `AccessLabels` (`EN` — умолчание, `RU`) в `TableConfig::access_labels`:
  суффиксы подписи шкалы ` (unknown)` / ` (invalid)` больше не зашиты
  (`meter_widget_info_with`; `meter_widget_info` остался с английскими).
- `#[must_use]` на `start_editing`, `set_column_hidden`, `set_column_width`,
  `FifoWindow::checked_len`.

Мёртвый код и legacy:

- Удалены `paint::draw_cell`, `draw_frame`, `draw_cell_spans`, `draw_header`
  (остались `_with_tooltip` / `_rounded` варианты, которые зовут виджеты),
  `paint::push_tsv_cell`, `pub use IndexCache` (тип недостижим), `pub`
  `clipboard::publish` / `bounded_count` (теперь `egui_mods_core::tsv`).
  Константы настройки `dnd` (`DRAG_LABEL_OFFSET`, `DRAG_LABEL_PAD`,
  `DROP_FILL_ALPHA`, `DROP_STROKE_W`, `DROP_LINE_W`, `DROP_KNOB_R`,
  `AUTOSCROLL_MIN_RPS`, `AUTOSCROLL_MAX_RPS`) стали `pub(crate)`.
- `apply_eviction` и `shift_indices_for_eviction` помечены `#[deprecated]`:
  рекомендованная модель потока — `StreamSource` / `FifoWindow` с
  `virtual_table_source` (синхронизирует выделение, курсор, редактор и
  прокрутку сам). Потребители (VectRE, E-NxT, NxT-REDB) их не вызывают.
- `docs/audit-probes` (отдельный workspace с намеренно красными оракулами)
  удалён: оракулы покрыты тестами крейтов, два недостающих перенесены
  (`shared_cells::infinite_fixed_and_enormous_stretch_widths_…`,
  `lifecycle::editor_clip_stays_below_the_header_at_fractional_scroll`).
- `docs/validation` (413 файлов измерений, 4.9 МБ) и `benches/` (парный стенд на
  замороженном baseline `57b927f`, скрипты, читавшие нетрекаемые
  `.git/vtable-vtree-bench`) удалены. Потоковые стенды самодостаточны и лежат
  примерами: `cargo run --release -p egui-vtable --example bench_stream`
  (`--list`, `--scene=…`, `--oracle-only`, `--control`, `--memory`) и
  `egui-vtree --example bench_tree_stream`.
- Документация: заголовок `api.rs` без устаревшего «ровно §4.1 PORTING-PLAN»;
  ссылки на удалённые артефакты в `docs/*.md` помечены.

Миграция:

- `TableState::scroll_row_debug` / `set_scroll_row_debug` →
  `scroll_row` / `set_scroll_row` (старые имена — `#[deprecated]`-алиасы;
  у потребителей вызовов нет).
- `TreeState::scroll_to(id)` → `scroll_to_node(id)` (см. `egui-vtree`).
- `paint::draw_cell` → `draw_cell_with_tooltip(…, true, &AccessLabels::EN)`;
  `draw_cell_spans` → `draw_cell_spans_with_tooltip(…, true, &AccessLabels::EN)`;
  у обоих `_with_tooltip` появился последний параметр `access: &AccessLabels`
  (`#[doc(hidden)]`, потребители не вызывают).
- `paint::draw_header` → `draw_header_rounded(…, outer = rect, radius = 0.0)`;
  `paint::draw_frame` → `draw_frame_rounded(…, radius = 0.0)`;
  `paint::push_tsv_cell` → `egui_mods_core::tsv::write_cell`.
- `egui_vtable::clipboard::{publish, bounded_count}` → `egui_mods_core::tsv::*`.
- `TableConfig` получил поле `access_labels`: литерал без
  `..Default::default()` надо дополнить.
- Курсор после `replace_selection` — последний входящий индекс (был максимум);
  якорь — прежний, если входит в набор (иначе первый входящий).
- `start_editing`, `set_column_hidden`, `set_column_width` теперь `#[must_use]`:
  вызовы с игнорируемым результатом дают предупреждение (`let _ =` или проверка).
- `apply_eviction` / `shift_indices_for_eviction` — предупреждение
  `deprecated`; переход на `StreamSource`.

### Аудит 2026-10-12: баги и производительность

Баги:

- B1: Ctrl+C одной строки в сортированном виде длиннее `max_scan_rows` больше
  не отказывает `ScanRows`: просмотр вида останавливается после последней
  выделенной строки.
- B2: `TableState::start_editing` на строке за экраном просит кадр под отложенный
  `scroll_to` (раньше таблица «замирала» до движения мыши).
- B4: `select()` / `replace_selection()` между кадрами вместе со сменой
  `rows_version` больше не затираются старым снимком ключей; перенос по ключам
  применяется, только пока снимок описывает текущие выделение и курсор.
  `TableEvents::selection_changed` при смене версии теперь true лишь если
  выделение или курсор реально изменились (раньше — на каждую смену версии).
- B5: последнюю видимую колонку нельзя скрыть через меню шапки (пункт
  недоступен); если все колонки скрыты программно (`set_column_hidden`), меню
  открывается правым кликом по всей пустой шапке. Касается и `egui-vtree`.
- B6: `StreamSource::push` не ограничен `max_batch` (лимит только для пакетов),
  как и сказано в документации; `max_batch = 0` больше не отвергает каждый push.
- B7: колесо над таблицей «съедается» как у вложенного `ScrollArea`: таблица
  вычитает из `smooth_scroll_delta` прокрученное, остаток у края уходит
  родителю (заявка E-NxT №7).
- B8: `apply_eviction` / `shift_indices_for_eviction` сбрасывают начатое
  перетаскивание (его индексы чужие) и сдвигают индекс строки в удерживаемом
  черновике прерванной правки.
- B9: подпись `Badge` и глиф `CellKind::Icon` обрезаются с `…` по ширине
  ячейки.

Производительность (замер 1 000 000 строк, release, `perf_harness`):

- P1: дописывание под сортировкой не пересортировывает все строки: новые
  сортируются отдельно и вливаются бинарным поиском (certified `FifoWindow` —
  ещё и вытеснение одним проходом без `compare`). Δ=100: 1.7 мс против 210 мс
  полной пересортировки. Побочно: `sort_unstable_by` вместо `sort_by` (P5; ничья
  решается индексом, порядок тот же).
- P4: фильтр/маска дописываются за O(Δ) вызовов `get` (раньше `iter().skip(old)`
  звал `get` на весь префикс): Δ=100 — 0.5 мкс против 0.9 мс.
  README: утверждение «O(Δ)» теперь верно для `Vec`, срезов и `RingBuffer`.
- P7: перенос выделения по ключам при смене версии — O(k), если выделенные
  строки остались на месте (иначе прежний проход O(n)). Сверка редактора
  (`editor::validate`) сохранила проход по источнику намеренно: только он видит
  новый дубликат ключа (`AmbiguousIdentity`).
- P9: подпись `Button`/`Badge` раскладывается один раз и с `PLACEHOLDER`
  (измерение `button_rect` и отрисовка делят запись кэша, hover не создаёт
  новую раскладку); обрезанные галереи тоже с `PLACEHOLDER`.
- P10: буферы раскладки колонок (`LayoutScratch`) живут в состоянии; ширины
  `Auto`/`Chars` кэшируются по колонке, шрифту, тексту, `pixels_per_point` и
  набору шрифтов; сверка редактора — в буфере состояния; `data_mut` на колонку
  в шапке только пока зажата кнопка; зонд AccessKit — один раз за кадр. Не
  сделано: `Vec` на стрелку/треугольник (epaint `PathShape` владеет `Vec<Pos2>`).

Публичный API: добавлены `TableTheme::check_fill` и `TableTheme::check_mark`
(`Option<Color32>`, см. ниже) и `paint::checkbox_focus_color`; для хостов со
структурным литералом `TableTheme { .. }` без `..Default` нужно дописать поля
(VectRE, E-NxT, NxT-REDB используют `..` — менять нечего). Остальное —
`#[doc(hidden)]` (`layout::LayoutScratch`, `compute_widths_into`,
`layout::wheel_leftover`, `paint::idle_outline`, `paint::readable_accent`).

Поправки по ревью этого этапа:
- Кэш ширин `Auto`/`Chars` замечает смену шрифтов контекста (`set_fonts`,
  `add_font`): ключом был адрес `FontDefinitions`, у egui он постоянен, и
  ширины оставались от прежних метрик. Теперь — зонд-галлея из кэша egui,
  который `set_fonts` очищает.
- `start_editing` на строке в видимом диапазоне, которую срезал клип родителя:
  кадр просится только когда отложенная прокрутка реально сдвинет строку —
  иначе приложение крутило кадры в простое. Тест
  `start_editing_on_a_row_clipped_by_the_parent_does_not_spin`.
- Фокус на отмеченном/наведённом чекбоксе виден: полный акцент 1 px — только
  у фокуса (наведение — акцент 60 %, у отмеченного рамка в цвет заливки), а на
  залитом боксе кольцо цветом галочки.
- Колесо: внутри диапазона таблица забирает дельту целиком (остаток округления
  ~1e-6 «прокручивал» родителя и снимал у него `stick_to_bottom`); родителю
  уходит только непрокрученный остаток у края (`layout::wheel_leftover`).
- Документировано: быстрый путь переноса выделения по ключам (O(k)) оставляет
  строку выделенной, если её ключ на месте, даже когда тот же ключ появился ещё
  у одной строки, и сохраняет выделенные строки без ключа (полный проход их
  сбрасывал). Сортированный вид при дозаписи сливает новые строки в готовый
  порядок: правка строк «на месте» без смены `rows_version` порядок больше не
  чинит — меняйте версию.

### Кнопки в ячейках: шрифт и состояния

- Подпись `Button`/`Badge` — шрифт ячейки −1 pt, при необходимости меньше, пока
  чернила не поместятся в пилюлю с зазором ≥ 1 px сверху и снизу (одна и та же
  раскладка для ширины и для отрисовки).
- Hover/нажатие/фокус без акцентной заливки: покой — база `bg + white 28`
  и видимый контур (из `fg_dim`, контраст ≥ 3:1 с фоном); hover — база светлее,
  подпись и контур (60 %) акцентом; нажатие — база темнее покоя; клавиатурный
  фокус — рамка 1 px акцентом строго внутри пилюли. Акцентная подпись
  светлеет/темнеет до контраста ≥ 4.5:1 с заливкой.
- `CellKind::Checkbox`: кольцо клавиатурного фокуса (1 px акцент, Inside);
  `TableTheme::check_mark: Option<Color32>` — цвет галочки на акцентной заливке
  (`None` — прежний автоконтраст) и `TableTheme::check_fill: Option<Color32>` —
  заливка отмеченного чекбокса (`None` — прежний `accent`). Мост kit задаёт
  `accent_fill` + `on_accent`: в SlateRider галочка белая на `#3078BA` (4.64:1).
- Проверка: `vtable-demo` со `VTABLE_DEMO_SHOT=<png>` — релизный скриншот
  (сохранён как `vtable-pill-1.png` в рабочей папке сессии); состояния — тестами
  `button_states_never_fill_with_accent_and_stay_inside_the_pill`,
  `button_and_badge_labels_fit_vertically_inside_the_pill`,
  `idle_outline_is_visible_and_hover_label_is_readable`,
  `checkbox_focus_ring_is_inside_and_mark_colour_is_configurable`.

### Длинная подпись `Button` / `Badge` (заявка E-NxT №4, 2026-10-12)

- `CellKind::Button`: подпись шире `rect − 2·8` px больше не вылезает за пилюлю
  и не режется клипом ячейки — она обрезается с `…` тем же `elided_job`, что и
  `CellKind::Text` (через `truncated_galley`). Полный текст — в подсказке при
  наведении и в имени AccessKit (`WidgetInfo`). Влезающая подпись рисуется
  прежней раскладкой (тот же galley из кэша, лишних аллокаций нет).
- `CellKind::Badge`: та же ошибка при сжатой колонке (метка резалась клипом) —
  теперь `…` и подсказка с полным текстом.
- `paint::draw_button` и `paint::draw_badge` возвращают `bool` — «подпись
  обрезана» (раньше `()`); существующие вызовы без использования результата
  компилируются как раньше.
- Тесты: `button_long_label_is_elided_inside_the_pill`,
  `button_short_label_is_not_elided`, `button_label_that_just_fits_is_not_elided`,
  `button_elided_label_keeps_full_text_in_hover_tooltip`,
  `badge_long_label_is_elided_inside_the_pill`, `badge_short_label_is_not_elided`.
  В `vtable-demo` каждая третья кнопка колонки «Действие» — с длинной подписью.

### Заявка NxT-REDB Studio №6 (2026-10-12)

- Счёт «N из M» над таблицей больше не отстаёт: когда число видимых строк
  (`visible_len()`) меняется — фильтр, строки, маска, — виджет просит ещё один
  кадр, и счёт, нарисованный до таблицы из `visible_len()`, догоняет без кода
  хоста и без ввода. В покое кадров не просит. Точный счёт в том же кадре —
  по-прежнему `filtered_len`/`filtered_len_with`.

### Заявки VectRE: копирование, экспорт, DnD (2026-10-12)

- UI-4 №1: `BoundedTsv::finish_partial() -> (String, usize, Option<CopyRejection>)`
  отдаёт начало до первого превышения бюджета по границе строки.
  `TableConfig::copy_overflow: CopyOverflow` (`Refuse` по умолчанию — прежнее
  поведение, `Truncate` — в буфер уходит начало) и событие
  `TableEvents::copy_truncated: Option<CopyTruncated { copied, total, reason }>`
  (`total: Option<usize>` — `None`, если копию остановил лимит просмотра
  `max_scan_rows`; подсчёт идёт только в пределах того же бюджета, O(бюджет));
  если не влезла уже первая строка — обычный `copy_rejected`.
- UI-4 №2: `CopyColumns::Set(&'static [usize])` — колонки копии в заданном
  порядке, независимо от скрытия; текст из канонического `cell`. Индексы
  `>= cols.len()` дают пустую ячейку без вызова `cell` (в таблице и дереве). Остаётся `Copy`.
- UI-4 №4: реэкспорт общего поля фильтра `filter_bar` / `FilterBarOptions` /
  `FilterBarLabels` из `egui-mods-core`.
- UI-6 №5: `TableState::export_order[_with|_source_with]` → `ExportView
  { order, columns, stamp }`: порядок показа (фильтр, сортировка, маска) и
  видимые колонки; `ExportView::is_stale(state, &source, rows_version,
  &cols)` / `TableState::export_stamp(&source, rows_version, &cols)` позволяют
  хосту заметить (в том числе сдвиг скользящего FIFO-окна, `invalidate_view()`,
  смену маски по `Arc::ptr_eq` и флага `sort_external`), что данные
  сменились посреди экспорта кадрами с бюджетом.
- RV-H H5 №1: `TableTheme::paint_drag_label(ctx, id, pointer, text, allowed)`
  рисует подпись хоста вне таблицы тем же видом, что подпись виджета;
  `dnd::paint_drag_label` больше не `#[doc(hidden)]` (низкоуровневый вариант).
- RV-H H5 №2: шапка колонок во время перетаскивания (при `accept_drops` и
  `header`) — зона «нельзя»: подпись `drag_label` с `row: None, allowed:
  false`, курсор `NoDrop`. Новые поля `TableEvents::drop_hovering:
  Option<bool>` (payload над телом или шапкой; `Some(allowed)`) и `body_rect:
  Option<Rect>`. `drop_over` / `dropped` не изменились.

- Opt-in guard принятого внешнего sort и caller readiness блокирует действия
  по устаревшим строкам после header в том же кадре. Header/paint/scroll
  сохраняются; default synchronous поведение не изменено.

- Общие `cell_display`/`cell_display_spans` получают видимую ширину текста
  после padding, clip и leading texture; канонический `cell` остаётся для
  copy/edit. `CellTextLayout::glyph_width` измеряет шрифт только по запросу.
  `has_hover_ui`/`hover_ui` позволяют ленивую цветную подсказку без двойного
  автоматического tooltip; packet storage/форматирование остаются у consumer.

- Шапка и тело обычной read-only таблицы не создают отдельные UiStack при
  выключенном AccessKit. Временный clip восстанавливается также при panic;
  editable путь сохраняет body Ui, чтобы новый редактор не менял layout родителя.

- Нативное копирование обрабатывает `Event::Copy` и совместимый Ctrl/Command+C
  один раз. Команды строк требуют фокуса приложения и таблицы; редактор
  сохраняет свой ввод. AltGr+C/A не трактуются как команды строк.

- При выключенном AccessKit строки переиспользуют body Ui с временным clip;
  явные ID ввода и editor session сохраняются. При включённом AccessKit
  отдельные row Ui остаются для прежней accessibility-иерархии.

- Append-follow теперь предшествует ручному scroll: колесо и scroll_to того
  же кадра не перезаписываются входящими данными. Ctrl+A пустого view
  очищает hidden selection ровно один раз.

- FIFO eviction отменяет собственный index-based drag и восстанавливает
  filtered scroll anchor, включая несколько синхронизаций до кадра.

### Потоковый borrowed источник

- `TableSource` и `virtual_table_source[_with]` читают slice/Vec/RingBuffer
  через borrowed lookup без полной материализации строк; старый slice API сохранён.
- `StreamSource` хранит sequence identity и сертификат FIFO окна; фильтр
  проверяет новый retained хвост, а смена source сохраняет interrupted draft.
- `StreamQueue` ограничивает ingress и будит UI после публикации; drain
  переиспользует Vec. Добавлен native пример `streaming`, paused по умолчанию:
  worker паркуется через Condvar, idle не запускает repaint loop.

### Модернизация таблицы и общего слоя (2026-10-07)

- Редактор проверяет уникальную identity, разрешение и исходный текст до
  commit; interruption сохраняется до `take_edit_draft`, событие приходит
  один раз. Активная или ожидающая восстановления правка блокирует новую.
- Remap/eviction переносит редактор и инвалидирует view; добавлены явные
  `invalidate_view` для контекста и `release_cached_memory` для cold path.
- Shift следует display-порядку; Ctrl+Shift добавляет диапазон, Ctrl+A
  заменяет набор текущим view. Буквальный Ctrl поддержан наряду с Command.
- Drag membership заморожен по payload; primary release-позиция важнее
  последующего hover, secondary release отменяет drop.
- Общие Meter, Unicode `cell_spans` и rounded frame с согласованным clip/input.
- TSV ограничен `copy_limits` и `copy_columns`; отказ `copy_rejected` не
  публикует частичный результат. Setters колонок возвращают `bool`,
  отвергают индексы от 65 536 и санитизируют ширину.

### Аудит архитектуры (2026-10-07)

- Добавлен совместный отчет vtable/vtree с оценками, воспроизводимыми
  проверками дефектов и последовательностью модернизации. Изолированный
  стенд утверждает желаемую корректность и ожидаемо падает на исходном коде.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено / исправлено (перетаскивание — заявка VectRE 26.09.2026)

- Сброс в **пустое место под строками** (и в тело пустой таблицы) теперь
  решает `TableRow::accepts_drop_empty(payload) -> bool` /
  `TableRowCtx::accepts_drop_empty(ctx, payload) -> bool` (ассоциированная
  функция — строки там нет; `where Self: Sized`). `true` — рамка
  `drop_target` с заливкой по пустой зоне (от низа последней строки до низа
  тела, при `drop_highlight`), курсор `Grabbing`, `drop_over`, `dropped` с
  `dropped_on == None`; `false` — рамка `drop_denied`, курсор `NoDrop`, ни
  `drop_over`, ни `dropped`, ни `drop_payload`. Раньше пустое место
  принимало любой payload без подсветки.
  - **Умолчание — «разрешено»**: так пустое место работало до метода, и
    потребители уже обрабатывают `dropped` без `dropped_on` как «в конец»;
    умолчание «запрещено» молча превратило бы такие сбросы в no-op.
  - Новое видимое поведение при `accept_drops` + `drop_highlight`:
    разрешённая пустая зона теперь подсвечивается.
- Своё перетаскивание **после пересборки строк** посреди drag: таблица
  помнит `rows_version` на начало drag и ключи (`key()`) перетаскиваемых
  строк. Пока версия та же — «своё» по происхождению (O(1)); сменилась —
  по ключам, а без ключей никакая строка своей не считается (решает
  `accepts_drop`). Раньше `Single(index)` отбраковывал чужую строку,
  оказавшуюся под старым индексом.
- Подпись у указателя: `TableRow::drag_label(payload, hover) ->
  Option<String>` / `TableRowCtx::drag_label(ctx, payload, hover)`, по
  умолчанию `None` (выключено). `dnd::DropHover<'_, R, I> { row:
  Option<(&R, I)>, position: Option<DropPosition>, allowed: bool }`
  (реэкспорт в корне). Рисуется целью на слое `Tooltip` у указателя, не
  выходя за окно; стиль — из `TableTheme` (`bg`, `fg`, `font_ui`,
  рамка `drop_target`/`drop_denied`), новых цветов нет.
- Служебное (`#[doc(hidden)]`): `dnd::DropFrame::empty`, `dnd::DragKeys`,
  `dnd::paint_drag_label`, константы `DRAG_LABEL_OFFSET`/`DRAG_LABEL_PAD`.
- README: известное ограничение — файлы из проводника (winit на Windows не
  шлёт `CursorMoved` во время OLE-drag) через этот механизм не идут.

### Добавлено (перетаскивание строк — заявка VectRE 25.09.2026)

- Drag & drop строк, **opt-in** (как `text_editable`): при выключенных
  флагах поведение и стоимость кадра прежние — ни payload, ни новых
  hit-test, ни перерисовок.
  - `TableConfig::drag_rows: bool` (`false`) — строки источник: нажатие и
    сдвиг за порог egui (`is_decidedly_dragging`) кладут в
    `egui::DragAndDrop` типизированный `RowDragPayload { source: Id, items:
    DragItems }` — выделение (в порядке отображения, только прошедшие
    фильтр), если строку взяли из него, иначе одна строка. Нажатие на полосе
    прокрутки, заголовке, ресайзере и в редактируемой строке drag не
    начинает (проверка `press_origin` внутри строки).
  - `TableConfig::accept_drops: bool` (`false`) — таблица цель любого
    `RowDragPayload` (своего, другой таблицы, дерева, потребителя).
  - `TableConfig::drop_positions: DropPositions { before, into, after }`
    (`BETWEEN`) — разрешённые позиции и зоны строки (с `into` и соседями —
    четверти, без `into` — половины); `DropPosition::{Before, Into, After}`.
  - `TableConfig::drop_highlight: bool` (`true`) — линия «между» / рамка с
    заливкой цвета нового `TableTheme::drop_target`, рамка «нельзя» —
    `TableTheme::drop_denied`.
  - `TableRow`/`TableRowCtx`: `draggable()` (`true`) и
    `accepts_drop(payload, pos)` (`true`) — запрет по строкам и фильтр
    источников по `payload.source`.
  - `TableEvents`: `drag_started: Option<usize>`, `dragging: bool`,
    `drop_hover: Option<(usize, Rect)>`, `dropped_on: Option<usize>`,
    `drop_position: Option<DropPosition>`, `drop_over: bool`,
    `dropped: bool` (в т. ч. в пустое место под строками),
    `drop_payload: Option<Arc<RowDragPayload>>`.
  - Встроено: своя перетаскиваемая строка — не цель; запрещённая строка —
    курсор `NoDrop`, без `dropped_on`; Esc отменяет; автопрокрутка у краёв
    тела (4…30 строк/с, кадры просятся только пока едет); после drag — ни
    одного лишнего кадра.
- Модуль `egui_vtable::dnd` — общий код с `egui-vtree`: `drop_position`,
  `paint_drop_highlight`, `paint_drop_denied`, константы подсветки и
  автопрокрутки.
- Демо: флажок «drag & drop» — перенос строк и мультивыделения
  «перед»/«после».
- Тесты `tests/dnd.rs` (16): флаги по умолчанию выключены и ничего не
  меняют, порог drag, полоса прокрутки/заголовок/ресайзер, `draggable`,
  цель и сброс в одной таблице, пустое место, зоны позиций, `accepts_drop`
  (запрет, отметка «нельзя», фильтр источника), мультивыделение, подсветка
  цветом темы, автопрокрутка, тишина после drag (сверка с эталоном без
  флагов), Esc, редактор/двойной клик/выделение.

### Добавлено (внешняя маска строк)

- `TableState::set_row_mask(Option<Arc<[bool]>>)` / `row_mask()` — внешняя
  маска строк: видна строка `i`, только если `mask[i] == true` (строки за
  концом маски скрыты); сочетается со строковым фильтром по «и» и с
  сортировкой. Маска — часть ключа кэша индекса и сравнивается по
  указателю `Arc` (тот же `Arc` — без пересборки). Новая маска,
  продолжающая прежнюю (прежняя — префикс), без сортировки дописывает
  только открывшийся хвост — O(Δ), как стриминг под фильтром; хвост
  источника под маской тоже дописывается инкрементально. `filtered_len` /
  `filtered_len_with` учитывают маску в том же кадре через общий кэш.
- Тесты `mask_hides_rows_and_combines_with_filter_and_sort`,
  `same_mask_arc_is_a_cache_hit_and_new_arc_rebuilds`,
  `extended_mask_and_streaming_tail_are_incremental`,
  `row_mask_goes_through_the_shared_index_cache`.

### Изменено (дедупликация workspace)

- Санитизация чисел — общие `egui_mods_core::sanitize`: `sanitize_row_h`
  = `finite_or(row_h, 20.0).max(1.0)`, сброс нечислового `scroll_row` —
  `finite_or(scroll_row, 0.0)`. Поведение прежнее.
- Вертикальное центрирование по чернилам (текст ячейки, заголовок,
  кнопка, badge, одиночный глиф `Icon`) — `egui_mods_core::text::ink_center_y`
  вместо `mesh_bounds.center().y`. Для галлеи с глифами — то же значение;
  у галлеи без видимых глифов (пустая строка, пробелы) `mesh_bounds` пуст
  и его центр был `NaN` — теперь берётся центр строки, позиция фигуры
  конечна (видимых изменений нет: рисовать нечего).
- Тесты (`tests/basic.rs`, `tests/lifecycle.rs`) переведены на общий
  стенд `egui-test-rig` (dev-зависимость); имена и проверки прежние.

### Изменено

- `contrast_ink` (реэкспорт `egui_vtable::contrast_ink` сохранён) — теперь
  `egui_mods_core::color::contrast_ink`: чернила по максимальному контрасту
  WCAG, а не по порогу яркости BT.601. На средних заливках (красный,
  небесно-синий) галочка может стать тёмной вместо белой — контраст выше.

### Исправлено (аудит 23.09.2026)

- **O(n) копия индекса каждый кадр**: `virtual_table` делал
  `ensure_index(..).to_vec()` — 8 МБ аллокации и memcpy на кадр при 1M
  строк. Теперь отображение вынимается из состояния на кадр и возвращается;
  без фильтра и сортировки оно вообще не материализуется (identity `0..n`
  хранится одним числом).
- **`blend` для premultiplied `Color32`**: альфа `over` учитывалась дважды —
  зебра `from_white_alpha(8)` на тёмном фоне пропадала, на светлом темнила,
  база кнопки совпадала с фоном, hover ползунка темнел. Теперь честный
  оператор «over»: `over + base·(1−α)`.
- **Застревающий редактор**: Esc/потеря фокуса обрабатывались, только
  когда ячейка рисовалась; прокрутка прочь, скрытие колонки или фильтр
  оставляли `editing` навсегда и блокировали двойной клик/F2. Теперь
  не нарисованный открытый редактор коммитится; только что открытый
  (`start_editing`) за экраном — таблица докручивает к нему, а
  отфильтрованный/скрытый — отменяется. Невалидный редактор (строка/колонка
  вне диапазона, не `Text`, `cell_editable == false`, `text_editable ==
  false`) отменяется на кадре открытия — документированная проверка раньше
  фактически отсутствовала.
- **Клик по другой строке во время правки** терял набранный текст (отмена) —
  теперь коммит; отмена только по Esc.
- `remap_selection` переносит и **якорь** Shift-диапазона (раньше
  `replace` оставлял старый номер, если тот попал в новый набор), и
  сравнивает состав как множество (перестановка не считалась «без
  изменений»).
- `apply_eviction` / `shift_indices_for_eviction` компенсируют **прокрутку**:
  верхняя видимая строка остаётся на месте (без фильтра/сортировки — сразу,
  иначе — по свежему индексу на следующем кадре).
- **Стриминг с активным фильтром**: каждое добавление строк вызывало полный
  O(n) rebuild — теперь фильтруется только дописанный хвост (без
  сортировки), усечение — без прохода.
- Позиция курсора в отображении (`view.iter().position`, O(n)) больше не
  ищется каждый кадр под фокусом — только на клавишах навигации, с кэшем по
  (курсор, поколение индекса); без сортировки — O(1)/O(log n).
- **Ctrl+C** копировал скрытые колонки — теперь только видимые; без
  `String` на ячейку и без лишней сортировки выделения.
- Смена флага `ColumnDef::sort_external` у колонки текущей сортировки
  теперь пересобирает индекс (флаг вошёл в ключ кэша).
- Клавиатурная навигация в `Selection::None` больше не выделяет строки —
  двигается только курсор.
- `row_h` санитизируется один раз и передаётся вниз (раньше `draw_body` и
  сетка пересчитывали `cfg.row_h.max(1.0)` — `NaN` давал 1 px против 20 px
  у остального кадра).
- Обрезка текста «…» — бинарный поиск без вспомогательного `Vec` границ
  символов на каждую обрезанную ячейку.
- Удалён мёртвый код (`Pos2Ext`, `let _ = …`, `mid == usize::MAX`,
  параметр `_widths`); исправлены ложные doc-комментарии `layout.rs`
  («не аллоцирует», «больше `avail_w` не бывает» — бывает: горизонтальной
  прокрутки нет, лишнее клипается).

### Добавлено

- `TableState::filtered_len(rows, rows_version, cols)` / `filtered_len_with(…, ctx, …)` —
  число строк после фильтра **в текущем кадре**, до `virtual_table` (для «N из M»
  и «ничего не найдено» над таблицей без мигания на кадр). Делит кэш индекса с
  виджетом: `virtual_table` в том же кадре второй проход не делает, при
  неизменном `(len, rows_version, filter, sort)` вызов — O(1). Запрос VectRE
  (UI-V-17). `visible_len()` по-прежнему отдаёт значение прошлого кадра.
- `CellKind::Arrow(Dir)` — векторная стрелка направления (`Up`/`Down`/`Left`/`Right`).
  Раньше стрелку рисовали текстом `"↑"`; в UI-шрифтах без этого глифа выходил
  «тофу»-квадрат.
- `CellKind::Badge { fg, bg, corner_radius }` — «pill» со статусом
  (уровень лога `INFO`/`WARN`/`ERROR`, статус `OK`/`FAIL`, chip-полоски)
  с явными цветами. `hug`-ширина (`text + 2·pad`, без минимума 24 px
  как у `Button`), выравнивание по `col.align`, некликабельный.
  `corner_radius: None` — pill (`height/2`); `Some(r)` — заданный
  радиус. Общая `paint::draw_badge` — используется и в `egui-vtree`.
- `TableRow::cell_texture(col)` / `TableRowCtx::cell_texture` — иконка-текстура
  ячейки (значок exe, миниатюра). В `CellKind::Text` рисуется слева от текста,
  в `CellKind::Icon` — вместо глифа; в узкой колонке не рисуется вовсе.
- Модуль общей отрисовки ячеек: `draw_arrow`, `draw_checkbox`,
  `draw_leading_texture`, `draw_icon_texture`, `arrow_size`, `arrow_center`,
  `checkbox_center`, `cell_icon_size`, `blend`, `contrast_ink` — публичные и
  переиспользуются в `egui-vtree`, чтобы таблица и дерево не расходились.

- `TableState::selection_anchor()` — якорь Shift-диапазона.
- Контракт `TableRow::compare` задокументирован: **полный порядок**
  (`total_cmp` для `f64`), иначе `sort_by` вправе паниковать; пример —
  колонка `Ratio` (с `NaN`) в `examples/demo.rs`.
- Общий для таблицы и дерева код отрисовки вынесен в `paint` / `layout`
  (`pub`, `#[doc(hidden)]` — внутренняя кухня, не стабильный API):
  `compute_widths`, `accumulate_xs`, `sanitize_row_h`, `draw_header`,
  `draw_cell`, `cell_editor`, `draw_scrollbar`, `draw_grid`, `draw_frame`,
  `truncated_galley`, `draw_text_cell`, `button_rect`, `draw_button`,
  `claim_focus`, `push_tsv_cell` и др. `egui-vtree` больше не держит копию.

### Изменено

- Инлайн-редактор: уход фокуса — **коммит** (было — отмена).
- `TableState::view()` в режиме без фильтра и сортировки материализует
  `0..n` лениво при первом вызове (O(n) один раз, дальше — инкрементально);
  `visible_len()` / `IndexCache::{len, iter, source_at}` обходятся без этого.
- `HEADER_PAD_X` и `SCROLLBAR_W` переехали в модуль `paint` (реэкспорт из
  корня крейта сохранён — пути `egui_vtable::HEADER_PAD_X` работают).
- Модуль `layout` стал публичным (ради общего кода с `egui-vtree`).
- Снятый чекбокс рисуется с заливкой: на тёмной и «дырчатой» подложке
  прозрачный квадрат сливался с фоном и контур терялся.
- Галочка берёт контрастные к заливке чернила (`contrast_ink`), а не
  белый всегда — на светлом акценте темы она была не видна.

### Совместимость

- Цвета, построенные через `blend` с полупрозрачным `over`, стали
  светлее/темнее «как задумано» — визуально заметно на зебре, кнопках и
  ползунке.
- `CellKind` получил варианты (`Arrow`, `Badge`) — исчерпывающий `match`
  по нему у потребителя перестанет компилироваться.

## 0.1.0

Первая версия; по замечаниям VectRE закрыты пункты 1–14
(`docs/VECTRE-FEEDBACK.md`).
