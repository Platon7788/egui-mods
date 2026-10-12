# Changelog

## Не выпущено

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
