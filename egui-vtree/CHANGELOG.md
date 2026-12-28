# Changelog

## Не выпущено

- `TreeEvents::columns_changed`: пользователь скрыл/показал колонку в меню шапки или закончил менять ширину (одно событие по отпусканию). Тест `columns_changed_fires_once_when_the_resize_ends`.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); эталоны `frame_snapshot` пересняты по той же причине, что в egui-vtable (48 кадров совпали с 0.37).
- Обрезанный заголовок колонки показывает полное название при наведении (общий renderer шапки таблицы/дерева).

- Исправлены hover_text/hover_ui над Button/Checkbox и статичными ячейками выделяемых строк: подсказка привязана к настоящему Response после отрисовки контрола, без конкурирующей hover-зоны.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- `TreeState::remap_selection_by_key` / `remap_selection_by_key_with`: перенос выделения, якоря, курсора, `scroll_to_node` и правки по ключам **без** раскрытия и сворачивания под фильтром — для деревьев, раскрытие которых строит модель (просьба VectRE: проект, раскрытый при пересборке, сворачивался обратно из старой арены).
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- AccessKit: треугольник раскрытия — `Role::DisclosureTriangle` (было `Button`). Эталоны `frame_snapshot` пересняты (`Glyph::is_color` в epaint 0.37).

### Паритет с vtable и удобство (2026-10-16)

- Identity строки по `TreeNode::key`: нажатие, начатое до **пересборки
  арены**, завершается кликом/двойным кликом по узлу с тем же ключом (как
  keyed-строки vtable). Без ключа — прежняя generational identity: append не
  отменяет клик, пересобранная арена и занявший слот узел нажатие не наследуют.
  Контракт `key()` ужесточён: ключ уникален в дереве. Повтор среди видимых
  строк не ломает ввод (строка-дубль получает id арены), но identity через
  пересборку у неё теряется.
- `TreeState::remap_by_key(&old, &mut new)` / `remap_by_key_with` — перенос
  выделения, якоря, курсора, `scroll_to`, редактора и раскрытия на
  пересобранную арену по ключам; прокрутка сохраняется.
- Массовое раскрытие (до 64 узлов — инкрементальный журнал, больше — одна
  версия и одна пересборка вида): `TreeArena::expand_all`,
  `collapse_all`, `set_subtree_expanded`, `expand_ancestors` (ленивые узлы
  без детей не раскрываются). `TreeState::reveal_node` раскрывает предков и
  прокручивает к узлу (раньше `scroll_to_node` молча игнорировал узел под
  свёрнутым родителем).
- Обход без рекурсии: `TreeArena::preorder`, `descendants`, `ancestors`,
  `depth` (итератор `Descendants`). `TreeState::view_rows()` отдаёт видимые
  строки с глубиной и эффективными флагами раскрытия (`ViewRow`).
- Документация: явные отличия умолчаний от `TableConfig` (`borders.inner_h`,
  `drop_positions`), описания полей `TreeConfig`, актуальный `TreeNode::key`,
  полный список структурных операций и полей `ColumnDef` в README.
- Тесты паритета: плотные колонки дерева (`padding_x` с глубиной,
  `header_align`, `resizable(false)`, `max`), identity при append/пересборке/
  переиспользовании слота, жизненный цикл редактора и Shift-диапазон.

### Плотные колонки (2026-10-15)

- Append-follow сохраняет дно при изменении высоты viewport, не отбирая
  управление у ручной прокрутки. Меню колонок разделяет компактный вид vtable.
- Общий `ColumnDef` получил `header_align`, `resizable`, `max`, `padding_x`;
  шапка и ширины следуют тем же ограничениям, что vtable. Отступы содержимого
  дерева учитывают `padding_x`, включая колонку с треугольником и глубиной.

### Удаление legacy (2026-10-13)

- **Ломающее:** `TreeState::scroll_to` удалён. Миграция: `scroll_to_node`.
- **Ломающее:** `TreeState::remap_selection(f)` и `remap_selection_to(&arena, f)`
  объединены в `remap_selection(&arena, f)`: перенос и привязка к арене одним
  вызовом. Миграция: добавить первым аргументом арену, с которой будет
  рисоваться следующий кадр (`remap_selection_to` — просто переименовать).
- **Ломающее:** `TreeEvents::drop_over` заменено методом
  `TreeEvents::drop_allowed()`.
- **Ломающее:** `RowDragPayload::rows()` удалён (см. `egui-vtable`).
  Миграция: `rows_iter()`.

### Заявка VectRE ADOPT-1 №7: данные и представление в отметке экспорта (2026-10-13)

- Пара к таблице: `TreeExportView::data_stale(&state, &arena)` (экземпляр
  арены, `topology_version`, `data_version`, `invalidate_view()`) и
  `TreeExportView::view_changed(&state, &cols)` (фильтр, маска, сортировка,
  колонки); `TreeExportView::columns_valid(&cols)` — захваченные колонки ещё
  есть в `cols`. Прерывать идущий экспорт нужно по
  `data_stale || !columns_valid`. «Чистого роста» у дерева нет: версия
  топологии растёт при любой правке структуры, а дописывание от удаления или
  переноса по ней не отличить.
- **Смена семантики:** раскрытие и сворачивание узлов больше не делают снимок
  устаревшим (ни `data_stale`, ни `is_stale`): отметка берёт
  `topology_version` вместо `version`, а `items` и так включают потомков
  свёрнутых. Раньше развернуть узел посреди экспорта значило прервать его.

### Аудит 2026-10-12, этап 3b: общий каркас

- `virtual_tree` рисует кадр через `egui_vtable::frame` (геометрия, колонки,
  колесо/`scroll_to`/автопрокрутка, шапка, сетка, рамка, метка сброса,
  полоса прокрутки, Ctrl+A / Ctrl+C): копия скелета из `widget.rs` удалена
  (~150 строк). В дереве остались только плоский вид, отрисовка строк,
  отступы и треугольники. Поведение и стоимость кадра прежние (снимки кадра
  `tests/frame_snapshot.rs`, сняты до рефакторинга; замер `frame_cost_100k`).
- Мост `TreeNode -> TreeNodeCtx<()>` собран макросом
  `egui_vtable::forward_unit_ctx_hooks!` (общим с `TableRow`), `compare_dir`
  по умолчанию — `egui_vtable::hooks::directed`. Сигнатуры и умолчания
  `TreeNode`/`TreeNodeCtx` не менялись; `tests/trait_surface.rs` реализует
  все хуки и проверяет пересылку. Общий supertrait невозможен без поломки
  потребителей (метод supertrait'а нельзя определить в `impl` подтрейта);
  умолчания `compare` (`Equal`) и `matches` (`false`) остаются отличиями от
  `TableRow` и описаны в документации.

### Аудит 2026-10-12, этап 3: производительность дерева на 1M

Замеры: 1 000 000 корней в виде (у каждого 1000-го по 10 детей), release,
медиана; «до» и «после» сняты подряд на одной машине стендом
`cargo test -p egui-vtree --release --lib -- --ignored --nocapture perf_1m`.

| Операция на 1M строк | до | после |
|----------------------|----|-------|
| раскрыть / свернуть один узел | 6,9 мс | 2,0 мс |
| дописать корень | 7,0 мс | < 0,001 мс |
| Ctrl+A (выделить весь вид) | 91 мс | 3–4 мс |
| Shift+click на 50 строк (путь виджета) | 1,6–1,9 мс | 0,07–0,1 мс |
| Shift+click на 900 тыс. строк | 77–85 мс | 2,5–3,5 мс |
| `clear_selection` при 1M выделенных | 7,4 мс | 0,13 мс |

- Плоский вид правится на месте (`P3`). Арена ведёт ограниченный журнал
  структурных правок (смена раскрытия, дописывание корня или ребёнка в конец);
  при обычном виде (без фильтра и маски) кэш применяет их без полного обхода:
  раскрытие и сворачивание — склейка видимого поддерева узла, дописывание
  корней и детей раскрытого узла — вставка в конец блока. Остаток цены —
  линейный поиск строки узла и сдвиг хвоста вектора (1M строк ≈ 2 мс), но
  не обход арены. Всё остальное (удаление, вставка в середину,
  `sort_children`, `reparent`/`move_node`, `set_expandable`, retention,
  смена фильтра/маски/сортировки, дописывание под внутренней сортировкой,
  больше 8 правок раскрытия или дописывания детей между кадрами,
  переполнение журнала в 4096 записей) — полная пересборка, как раньше. Счётчики пересборок и обойдённых узлов
  (`FlatStats`) доказывают это в тестах; случайные последовательности правок
  сверяются с полной пересборкой.
- Выделение хранится плотным массивом поколений по слотам арены (`P6`):
  `contains` / `insert` / `remove` / `len` — O(1), обход `selected()` — по
  возрастанию слота, как раньше у `BTreeSet`. Ctrl+A — линейная запись без
  дерева. Shift+click и Shift+стрелки берут позицию нажатой строки из цикла
  отрисовки, а позицию якоря — из кэша (поиск O(n) только после
  пересборки вида), вместо трёх проходов по виду; перенос диапазона —
  O(длина диапазона). Цена: 4 байта на слот до старшего выбранного индекса
  (`release_cached_memory` отдаёт хвост).
- Чистка мёртвых узлов в выделении привязана к эпохе освобождения слотов
  арены, а не к версии топологии: дописывание узлов большое выделение уже
  не пересматривает. Публичный API не менялся.

### Аудит 2026-10-12, этап 2: дублирование, паритет, мёртвый код

Общий код с таблицей: `ColumnState` (скрытие, ширины), цель сброса
(`dnd::probe_drop_rounded` / `resolve_drop` / `header_drop_zone`), навигация и
правило «первое отпускание кнопки» (`egui-mods-core`), `BoundedTsv` / `publish`
из `egui_mods_core::tsv`. Отдельная проверка позиции отпускания перед
`drop_target` убрана: скруглённая рамка проверяется внутри общей цели.

Паритет с `egui-vtable`:

- `TreeState::scroll_row()` / `set_scroll_row(f64)` — настоящий публичный
  доступ к прокрутке (хосты её сохраняют); `debug_scroll_row` удалён.
- `scroll_to_node(id)` вместо `scroll_to(id)` (то же понятие, что
  `TableState::scroll_to_row`); `scroll_to` остался `#[deprecated]`-алиасом.
- `replace_selection`: курсор — **последний** входящий узел (раньше не
  менялся); якорь пользователя сохраняется, если входит в новый набор, иначе —
  первый входящий; пустой набор снимает якорь и курсор. После `replace_selection`
  и `remap_selection` ближайший кадр подрезает уже удалённые id.
- Новые `has_selection()` и `range_select_to(id)` (диапазон в плоском виде
  последнего кадра от якоря; якорь вне вида или не задан — от самого узла).
- `export_view` / `export_view_with` / `export_stamp` и
  `TreeExportView::is_stale(&state, &arena, &cols)`: порядок экспорта
  (`filtered_preorder_items`) со штампом актуальности — арена, версии,
  `invalidate_view`, фильтр, маска, сортировка, видимые колонки.
- `set_columns_menu_title(Option<Arc<str>>)` и
  `set_copy_columns(Option<Arc<[usize]>>)`: подпись меню и набор колонок
  копирования без `Box::leak`.
- `TreeConfig::access_labels` (`AccessLabels::EN` по умолчанию, `RU`):
  `Expand` / `Collapse` у кнопки-треугольника и суффиксы подписи шкалы больше
  не зашиты.
- Колесо и автопрокрутка дерева игнорируют срезанный скруглением угол (как у
  таблицы), фокус берётся тем же `claim_focus` с `Rect::NOTHING` вне рамки.
- `remap_selection` сбрасывает кэш позиции курсора; в доке описано отличие от
  таблицы (вид дерева следует за версией арены сам).

Жизненный цикл редактора (как у таблицы):

- Новый модуль `editor`: `open()` фиксирует identity сразу (F2 и двойной
  клик), `validate` / `finish_undrawn` перенесены из `widget.rs`.
- Неоднозначный ключ узла прерывает правку с `AmbiguousIdentity` (раньше у
  дерева проверки не было), draft сохраняется.
- `start_editing` не паникует при исчерпании счётчика сессий — возвращает
  `false`.
- Метка строки при правке — текущий черновик (была исходная).
- F2 и двойной клик не открывают редактор поверх неснятого `pending_edit` и в
  кадре с `cell_edit_interrupted`.
- Поля `edit_draft` / `edit_draft_reported` → `pending_edit` /
  `pending_edit_reported` (внутренние).

`#[must_use]`: `start_editing`, `set_column_hidden`, `set_column_width`,
`toggle_selection`, `apply_retention`, `remap_selection`,
`TreeArena::{topology_version, roots}`, геттеры `Node`,
`TreeRetention::with_capacity`, `TreeSubtree::new`, `PreparedFlat::len`.

Документация: `lib.rs` и `widget.rs` описывают полный ключ кэша (версия
данных — только при фильтре/внутренней сортировке); `TreeNode::cell_kind`
перечисляет все `CellKind`; `NodeId::to_u64` — не про `BTreeSet`.
Стенд потоковой retention — пример `bench_tree_stream` (раньше лежал в
`egui-vtable/benches`, который удалён).

Миграция:

- `TreeState::scroll_to(id)` → `scroll_to_node(id)` (старое имя —
  `#[deprecated]`; его зовёт NxT-REDB — `inspect_hex.rs`, `structure_editor.rs`,
  `egui-prof` уже переведён).
- `TreeState::debug_scroll_row()` → `scroll_row()` (удалён; потребителей нет).
- `TreeConfig` получил поле `access_labels`: литерал без `..Default::default()`
  надо дополнить.
- `replace_selection` двигает курсор на последний входящий узел; якорь —
  прежний, если входит в набор.
- Ленивая подгрузка многих детей одного раскрытого узла — инкрементально
  (лимит поисков считается по родителям, не по детям).
- `start_editing`, `toggle_selection`, `remap_selection`, `apply_retention`,
  `set_column_*` стали `#[must_use]`: вызовы с игнорируемым результатом дают
  предупреждение (`let _ =` или проверка `bool`).
- `egui_vtable::clipboard::{publish, bounded_count}` → `egui_mods_core::tsv::*`
  (для кода, зовущего их напрямую; потребителей нет).

### Аудит 2026-10-12: баги и производительность

- B1: Ctrl+C не просматривает плоский вид после последнего выделенного узла
  (копия одного узла больше не упирается в `max_scan_rows` вида).
- B2: `TreeState::start_editing` на узле за экраном просит кадр под отложенный
  `scroll_to`.
- B3: дерево просит один кадр при смене `visible_len()` — счёт «N из M» над
  деревом догоняет без ввода (как у таблицы).
- B5: последнюю видимую колонку нельзя скрыть через меню шапки; при полностью
  скрытых колонках меню открывается по всей шапке (общий код `egui-vtable`).
- B7: колесо над деревом «съедается» как у вложенного `ScrollArea`: дерево
  вычитает из `smooth_scroll_delta` прокрученное, остаток у края уходит
  родителю (заявка E-NxT №7).
- B10: подсветка цели перетаскивания обрезается по телу (не заходит на шапку
  при частично прокрученной строке).
- B11: коммит правки закрывает редактор через `stop_editing()` (сбрасывает и
  `edit_focus_pending`).
- P2: правка данных узла (`update_data`, `get_mut`) без фильтра и внутренней
  сортировки не пересобирает плоский вид: `data_version` входит в ключ кэша
  только при активных фильтре/сортировке.
- P10: буферы раскладки колонок и кэш ширин `Auto`/`Chars` в состоянии, сверка
  редактора в буфере, один зонд AccessKit за кадр (общий код с таблицей).
- Не сделано в этой фазе: P3 (инкрементальное сплайсинг-обновление плоского
  вида), P6 (`BTreeSet<NodeId>` выделения) — вне заявленного объёма.
- Публичный API не менялся. Побочное: у `TableTheme` появились поля
  `check_fill` и `check_mark` (см. `egui-vtable`); фокус на стрелке раскрытия —
  рамка 1 px акцентом.
- По ревью: `start_editing` на узле, срезанном клипом родителя, не крутит кадры
  в простое; колесо внутри диапазона забирается целиком (родителю — только
  остаток у края, `stick_to_bottom` родителя не снимается).

### Заявки VectRE: копирование, фильтр, экспорт, DnD (2026-10-12)

- UI-4 №1–2: `TreeConfig::copy_overflow` / `TreeEvents::copy_truncated` и
  `CopyColumns::Set(&[..])` — как в `egui-vtable` (общий путь `BoundedTsv`).
- UI-4 №4: реэкспорт `filter_bar` / `FilterBarOptions` / `FilterBarLabels`.
- UI-4 №5: `TreeState::matched_len[_with](&arena)` — число совпавших с фильтром
  и маской узлов независимо от раскрытия и без предков (кэш по арене, версиям,
  фильтру и маске). Документация `filtered_len` уточнена: это строки вида
  (совпавшие вместе с предками), а не совпадения.
- UI-6 №5: `TreeState::filtered_preorder[_with](&arena, [ctx,] cols)` — все
  узлы под фильтром (совпавшие и их предки), включая потомков свёрнутых, в
  порядке показа с текущей сортировкой; `TreeArena::path(id) -> Option<Vec<usize>>`
  (позиция «корень/ребёнок/…», O(глубина × братья) — для единичных поисков) и
  обратное `node_at_path`. Для обхода целиком — `filtered_preorder_items[_with]`
  → `PreorderItem { node, depth, index }` и `PreorderItem::apply(&mut path)`:
  путь каждого узла за O(1) амортизированно (без квадратичных вызовов `path`).
  `matched_len` без фильтра и маски — O(1) (`arena.len()`).
- RV-H H5: шапка колонок при перетаскивании — зона «нельзя» (подпись
  `drag_label` с `row: None, allowed: false`, `NoDrop`); `TreeEvents::drop_hovering:
  Option<bool>` и `body_rect: Option<Rect>`; подпись хоста вне дерева —
  `TableTheme::paint_drag_label` (тема общая с таблицей).

- Opt-in prepared visibility: закрытый worker-снимок топологии/данных,
  точный запрос и проверенный импорт полного плоского кэша без DFS в UI.
  Default синхронный путь и worker используют один канонический DFS;
  pending сохраняет принятый вид, новая арена не показывает чужие NodeId.
  Устаревшие controls запрещают действия по строкам; safe scroll/paint сохраняются,
  внешние pending source/context/query покрывает явный caller guard.
- Разделены topology и expansion revisions; флаги раскрытия/сворачивания
  используют COW страницы по 256 генерационных слотов. Снимок флагов O(1),
  toggle общей страницы копирует страницу и корень указателей; нет clone
  BTreeSet на запрос. RetiredFlat возвращает весь старый payload для worker Drop.

- Стресс-замеры выявили дорогой retention preflight: полный clone/sort roots
  заменён ограниченной heap старейших кандидатов; membership использует
  существующий foldhash, а scroll/flat sync делает один проход. FIFO/защита
  проверены 5120 независимыми моделями, scroll compensation — actual Rig.

- Общие display/hover UI hooks совпадают с таблицей: ширина preview учитывает
  отступ глубины, треугольник, иконку и clip. Copy/edit используют канонический
  текст; пользовательский rich tooltip строится только при фактическом показе.

- Read-only шапка/тело переиспользуют parent Ui без дополнительных UiStack
  при выключенном AccessKit. Clip тела/DnD ограничен и восстанавливается при
  panic; editable путь сохраняет отдельный body Ui для layout редактора.

- Нативное `Event::Copy` и Ctrl/Command+C копируют выбранные узлы один раз;
  фокус приложения, дерева и активного редактора учитывается до потребления
  команды. AltGr+C/A не перехватываются как массовые команды.

- Обычные ячейки больше не создают отдельный Ui; общий renderer ограничивает
  paint и input границами ячейки. Строки переиспользуют body Ui при выключенном
  AccessKit; accessibility-иерархия и отдельный editor scope сохраняются.

- Append-follow теперь предшествует ручному scroll: колесо и scroll_to того
  же кадра не перезаписываются входящими данными. Ctrl+A пустого view
  очищает hidden selection ровно один раз.

### Явное потоковое удержание root subtrees (2026-10-07)

- `TreeRetention` по умолчанию выключен; отдельные admission/enforce операции
  ограничивают live nodes, планируют целые FIFO roots по возрасту появления,
  независимо от sorting. Обычные arena API ничего не вытесняют.
- `TreeSubtree` хранит staging плоско, без рекурсивного Drop; lazy/expanded
  flags сохраняются. Отказ возвращает входящие данные до удаления victims.
- `admit_roots` проверяет весь batch, выполняет один victim plan/detach,
  возвращает mappings и общий `TreeRetentionReport`. Oversized/protected/
  числовой отказ не допускает частичный batch. `admit_root` делегирует ему.
- `TreeState::apply_retention` проверяет arena scope, снимает stale intents,
  сохраняет editor draft и не компенсирует scroll дважды при повторном отчёте.
- Identity/структурные/arrival counters не wrap; ревизии всего batch
  проверяются до mutation. Drop victims вызывается после полной публикации:
  panic сохраняет связность, но не обещает rollback пользовательских данных.
- Стоимость preflight — O(roots log roots + protected log protected + removed + incoming) на batch;
  заявлений о throughput без измерения нет. Добавлены reference-model,
  refusal, deep-tree, recovery, Drop-panic и counter-overflow проверки.

### Модернизация дерева (2026-10-07)

- Состояние привязано к экземпляру арены: замена очищает stale ссылки,
  сохраняет настройки и draft. Намеренный перенос — bind/remap;
  frozen drag provenance переживает замену арены.
- `get_mut` повышает семантическую ревизию до выдачи ссылки; добавлены
  `update_data`, `invalidate_data`, `invalidate_view` и cold cache release.
  `sort_children` публикует порядок только после успешного sort.
- Редактор проверяет identity/исходный текст/разрешение до commit;
  interruption удерживается до `take_edit_draft`, событие приходит один раз.
- Shift выбирает видимый диапазон, Ctrl+Shift добавляет его. Ctrl+A заменяет
  набор текущим flat view без неявных потомков; якорь `replace_selection` —
  первый переданный узел. Hidden anchor разрешается в видимого предка.
  Follow-on-append учитывает финальную прокрутку кадра.
- Отдельное `load_requested` для lazy-узлов; настоящая глубина — `usize`,
  визуальный отступ ограничен ячейкой. Body/cell input ограничен clip.
- Общие Meter, цветной Unicode и rounded frame из vtable.
- `TreeCopyFormat::{Indented, Flat}`, `CopyColumns`, `copy_limits` и
  атомарный отказ `copy_rejected`; primary drop использует release-позицию.
  Setters колонок возвращают `bool`, предел UI-state — 65 536 slots.

### Аудит архитектуры (2026-10-07)

- Добавлена ссылка на совместный отчет vtable/vtree: состояние арены,
  редактора, кэша и общих helpers; оценки и проверяемые пути улучшения.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено / исправлено (перетаскивание — заявка VectRE 26.09.2026)

- Сброс в пустое место под строками — `TreeNode::accepts_drop_empty(payload)`
  / `TreeNodeCtx::accepts_drop_empty(ctx, payload)` (по умолчанию `true` —
  прежнее поведение): подсветка разрешённой пустой зоны рамкой
  `drop_target`, при запрете — рамка `drop_denied`, курсор `NoDrop`, ни
  `drop_over`, ни `dropped`. Как в `egui-vtable`.
- `TreeNode::key()` / `TreeNodeCtx::key(ctx)` (`None`) — устойчивый ключ
  узла. Дерево запоминает `instance_id` арены на начало drag и ключи
  перетаскиваемых узлов; если арену **пересобрали** (новый экземпляр — те
  же `NodeId` у других узлов), свои узлы и их поддеревья узнаются по
  ключам, без ключей — никакие (решает `accepts_drop`). Правки той же арены
  происхождение не ломают (`NodeId` генерационные). Раньше
  `Single(NodeId)` отбраковывал чужой узел новой арены как свой.
- Подпись у указателя — `TreeNode::drag_label(payload, hover)` /
  `TreeNodeCtx::drag_label(ctx, payload, hover)` с
  `DropHover<'_, Self, NodeId>` (реэкспорт), по умолчанию выключена.
- README: пересборка арены во время drag, известное ограничение с файлами
  из проводника.

### Добавлено (перетаскивание узлов — заявка VectRE 25.09.2026)

- Drag & drop узлов на общем коде `egui_vtable::dnd`, **opt-in**:
  `TreeConfig::drag_rows` / `accept_drops` (`false`), `drop_positions`
  (`DropPositions::ALL`), `drop_highlight` (`true`). Payload —
  `RowDragPayload` с `DragItems::Nodes` (выделение в порядке плоского вида
  или один узел), поэтому перенос дерево ↔ таблица и дерево ↔ дерево
  работает без посредника.
- `TreeEvents`: `drag_started: Option<NodeId>`, `dragging`,
  `drop_hover: Option<(NodeId, Rect)>`, `dropped_on: Option<NodeId>`,
  `drop_position: Option<DropPosition>`, `drop_over`, `dropped`,
  `drop_payload`.
- `TreeNode`/`TreeNodeCtx`: `draggable()` (`true`), `accepts_children()`
  (`false`; «внутрь» разрешено раскрываемым узлам и контейнерам без детей),
  `accepts_drop(payload, pos)` (`true`).
- Встроено: «внутрь» листа нет — его строка делится на «перед»/«после»;
  узел нельзя сбросить в себя и своё поддерево (цикл); линия «между»
  начинается от отступа узла; `NoDrop` на запрещённых; Esc; автопрокрутка у
  краёв; ни одного кадра после drag.
- `dragged_nodes(&RowDragPayload) -> Option<Vec<NodeId>>`.
- `TreeArena::move_node(id, target, DropPosition)` — применить сброс одной
  строкой (соседом перед/после, последним ребёнком), с отказом на цикл;
  `TreeArena::reparent_at(id, parent, index)` — перенос на позицию.
  `reparent` — через него же (поведение прежнее).
- `TreeConfig::double_click_toggles: bool` (`true`): при `false` двойной
  клик по раскрываемому узлу даёт только `double_clicked`, треугольник и
  ←/→ по-прежнему раскрывают.
- Реэкспорт `DragItems`, `DropPosition`, `DropPositions`, `RowDragPayload`.
- Демо: флажки «drag & drop» и «двойной клик раскрывает»; таблица
  «Свободные» справа — перенос дерево ↔ таблица.
- Тесты `tests/dnd.rs` (12): умолчания, флаги выключены — без изменений,
  порог drag и payload узлов, `draggable`, зоны и «внутрь» только у
  контейнеров, защита от циклов, фильтр источников, дерево → таблица и
  таблица → дерево, мультивыделение, линия от отступа, `double_click_toggles`,
  автопрокрутка + Esc + тишина; `reparent_at_and_move_node` в арене.

### Добавлено (внешняя маска узлов)

- `TreeState::set_node_mask(Option<Arc<[bool]>>)` / `node_mask()` — паритет
  с `TableState::set_row_mask`: узел совпал, только если `mask[id.slot()]`
  (слоты за концом маски — нет), по «и» со строковым фильтром; видны
  совпавшие узлы и их предки, раскрытые автоматически без изменения флагов
  арены, — как у `set_filter`. Маска — часть ключа плоского кэша
  (сравнение по указателю `Arc`); новая маска сбрасывает локальные
  сворачивания отфильтрованного вида. `filtered_len` учитывает её в том же
  кадре.
- `NodeId::slot()` — индекс слота в маске; `TreeArena::slot_count()` стал
  публичным; `TreeArena::mask_where(|id, data| …) -> Arc<[bool]>` — маска
  по предикату за один проход по слотам.
- Тест `node_mask_keeps_ancestors_like_text_filter_and_combines_with_it`.

### Изменено (дедупликация workspace)

- Сброс нечислового `scroll_row` — общий `egui_mods_core::sanitize::finite_or`
  (поведение прежнее; высота строки — через `egui_vtable::layout::sanitize_row_h`,
  тоже на `finite_or`).
- Тесты (`tests/basic.rs`, `tests/parity.rs`) переведены на общий стенд
  `egui-test-rig` (dev-зависимость); имена и проверки прежние.

### Исправлено (аудит 23.09.2026)

- **Чужая структура после подмены арены**: ключ плоского кэша был только
  `arena.version()` — новая арена с той же версией показывала старый
  `flat_cache` с валидными `NodeId`. Ключ теперь включает уникальный
  идентификатор экземпляра арены (новый у `new`/`default` и у `clone`).
- **ABA поколений**: `generation` переполнялся `u32::MAX → 1` при LIFO
  free-list — через 2³² циклов на слоте старые `NodeId` оживали. Слот на
  последнем поколении теперь выводится из оборота (как в `slotmap`).
- **Застревающий редактор** (свёрнут родитель, прокрутка, скрытая колонка,
  фильтр) — как в `egui-vtable`: коммит не нарисованного редактора,
  докрутка к только что открытому, отмена для удалённого узла. Клик по
  другой строке — коммит, Esc — отмена.
- Ctrl+C работал только при `keyboard_nav` — теперь независимо (как в
  таблице); копируются только видимые колонки, без `String`/`format!` на
  ячейку.
- `RowStyle.bg` и `RowStyle.weak` игнорировались — реализованы.
- Позиция курсора (O(n)) больше не ищется каждый кадр — только на
  клавишах, с кэшем.
- Контекстное меню заголовка: O(колонок) вместо O(колонок²).
- `TreeArena::len()` — O(1) (счётчик) вместо O(слотов).
- `remove` отвязывает от родителя поиском с конца (снятие последних
  детей — O(1)); для пачек — `remove_many` (O(k) вместо O(k²)).
- Выделение чистится от мёртвых узлов только при смене структуры арены, а
  не каждый кадр.

### Добавлено (паритет с `egui-vtable`)

- Сортировка кликом по заголовку + `TreeEvents::sort_changed`,
  `TreeState::{sort, set_sort}`: братья внутри каждого родителя, устойчиво,
  по новым `TreeNode::{compare, compare_dir}` (по умолчанию — порядок
  структуры); уважает `ColumnDef::sort_external`.
- Фильтр `TreeState::{set_filter, filter}` по `TreeNode::matches` (раньше
  не вызывался): видны совпавшие узлы и их предки, предки раскрыты
  автоматически **без изменения** `expanded` в арене; сворачивание в
  отфильтрованном виде локальное (без `toggled_expand`) и сбрасывается со
  сменой фильтра.
- `TreeNodeCtx<C>` + `virtual_tree_with(…, ctx, …)` — контекст дерева, как
  `TableRowCtx`/`virtual_table_with`; любой `TreeNode` — `TreeNodeCtx<()>`.
- `TreeConfig::auto_scroll_on_append`, `TreeConfig::borders: Borders`
  (включая `inner_v`).
- Ctrl+A (в `Selection::Multi`), постраничный прыжок кликом по дорожке
  скроллбара, выделение строки правым кликом.
- `→` на раскрытом узле — к первому ребёнку; `←` к родителю докручивает.
- `TreeState::{filtered_len, filtered_len_with, visible_len, view,
  remap_selection, replace_selection, selection_len, selection_anchor,
  cursor}`; `Clone` и `Debug` для `TreeState`.
- `TreeArena::{insert_at, reparent, sort_children, remove_many, clear,
  contains, instance_id}`; `Clone` (с новым id экземпляра) и `Debug` для
  `TreeArena`; `Clone`/`Debug` для `Node`. Методы арены больше не требуют
  `T: TreeNode`.
- `SCROLLBAR_W` реэкспортирован из `egui-vtable`, `Borders` — из корня.

- `TreeArena::set_expandable(id, on)` и `Node::expandable()` — треугольник
  раскрытия у узла без детей: ленивое дерево создаёт их в обработчике
  `toggled_expand`. Раскрытие двойным кликом и `→` учитывают флаг.
- `TreeNode::cell_texture(col)` — иконка-текстура ячейки (паритет с
  `egui-vtable`).
- `CellKind::Arrow(Dir)` — векторная стрелка (паритет с `egui-vtable`).

### Изменено

- ~500 строк дублированного кода (ширины, заголовок, ячейки, кнопка,
  редактор, скроллбар, обрезка текста) удалены — используется
  `egui_vtable::paint` / `egui_vtable::layout`. Центровка `Arrow`/`Checkbox`
  совпадает с таблицей; `Auto`/`Chars`-ширины — с `SORT_ARROW_W`, а не с
  локальной `12.0`.
- Инлайн-редактор: уход фокуса — коммит (было — отмена).
- Клавиатурная навигация в `Selection::None` не выделяет, двигает курсор.
- Удалено мёртвое поле `FlatRow::is_last_child`.

### Совместимость (ломающее)

- `TreeConfig::{borders_outer, borders_inner_h}` заменены на
  `borders: Borders` (`Borders { outer: true, inner_h: false, inner_v:
  false }` — прежние умолчания). Добавлено поле `auto_scroll_on_append` —
  литералы `TreeConfig { … }` без `..Default::default()` перестанут
  собираться.
- `TreeEvents` получил поле `sort_changed` (структура `#[non_exhaustive]`).
- Клик по сортируемому заголовку теперь сортирует (у `ColumnDef` по
  умолчанию `sortable = true`); без `TreeNode::compare` порядок не
  меняется, но стрелка рисуется — выключайте `sortable(false)`.

### Изменено (прежние записи)

- Чекбокс, стрелка и иконка рисуются общим кодом из `egui-vtable`, а не
  копией: визуальные правки больше не расходятся между таблицей и деревом.
- Снятый чекбокс — с заливкой, галочка контрастная (см. CHANGELOG vtable).

## 0.1.0

Первая версия; паритет с `egui-vtable` по замечаниям VectRE.
