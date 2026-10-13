# Модернизация egui-vtable + egui-vtree, 2026-10-07

## Статус и область отчета

Реализация и финальная матрица корректности завершены. Принят 41 валидный
измерительный run: 12 обычных сцен, 19 table + 4 tree streaming, ingress,
2 memory и 3 основных single-source packet pilots.
[Парные результаты](MEASUREMENTS-2026-10-07.md),
[packet stress](SCALE-MEASUREMENTS-2026-10-07.md) и
доказательства *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)* сохраняют области и ограничения.
Состояние clean/commit/push записывается отдельно в checks.delivery.

Исходная точка — `57b927f00ce1d02edc5b16f6dc6675849aa0afcd`, Rust 1.99.0,
egui 0.36.2. [Исходный аудит](AUDIT-2026-10-07.md) и его RED-стенд сохранены
как исторические доказательства; номера строк там относятся к baseline.
Настоящий отчет связывает VT01–VT20 и S01–S09 с новой реализацией.
[Migration](MIGRATION.md) описывает требования к вызывающему коду.

Порядок выбора был задан до оптимизации: принадлежность пользовательского
намерения объекту → сохранность draft → свежесть view → маршрутизация
ввода/геометрия → конечные ресурсы → измерение корректных альтернатив.
Эталоном служат непосредственный filter/sort по актуальным данным, display
диапазон selection, полная модель root-subtree FIFO и release Event.pos.
Быстрый путь допускается лишь в области, где его сертификат равносилен
этому эталону; при изменении условий остается полный rebuild.

## Изменения по исходному аудиту

В таблице ниже «реализовано» означает наличие кода и конкретных проверок,
а не завершение всей финальной матрицы. Пути `src`/`tests` в колонках
относятся к vtable, если явно не указан vtree.

| ID | Реализованный контракт | Проверяемый эталон / доказательство |
|---|---|---|
| VT01 | Private origin редактора: identity, исходный текст, разрешение, версия и стабильная editor session. Автоматический перенос только при однозначной identity; конфликт превращается в recoverable interruption. | `src/editor.rs`, `tests/modernization.rs`, `tests/key_remap.rs`, `tests/lifecycle.rs`: reorder/delete/duplicate keys, исходный текст, focus/cursor/undo. |
| VT02 | TreeState привязан к arena instance. Замена сбрасывает document intents, сохраняет предпочтения и draft. Намеренный перенос — явный bind/remap; frozen drag provenance переживает replacement. | `vtree/src/state.rs`, `vtree/tests/modernization.rs`: новая арена с равным slot/generation не принимает чужую правку. |
| VT03 | `get_mut` повышает semantic revision до выдачи ссылки; `update_data`/`invalidate_data` доступны явно. Внутренняя структурная работа использует отдельный raw helper. | `vtree/src/arena.rs`, unit/modernization tests: rename под filter/sort, revision exhaustion до mutation. |
| VT04 | Оба состояния имеют `invalidate_view`; изменение контекста таблицы также выражается через caller `rows_version`. Адрес контекста не считается revision. | Context/fresh-state сравнения в modernization tests; `src/state.rs`, `vtree/src/state.rs`. |
| VT05 | Legacy eviction инвалидирует index; certified FIFO источник синхронизирует окно автоматически. Сохранившийся filtered prefix переносится, новый retained tail проверяется отдельно. | `tests/stream_widget.rs`, `tests/streaming.rs`, `src/index_fifo_tests.rs`: fixed-capacity, filtered window, большие bursts и idle. |
| VT06 | UI Shift работает в display-порядке, Ctrl+Shift добавляет диапазон; программный `range_select_to` сохраняет source-index контракт. Ctrl+A заменяет selection текущим view. | `tests/bulk_selection.rs`, `vtree/tests/bulk_selection.rs`: реальные modifier-click/key, sort/filter/collapse, скрытый anchor. |
| VT07 | Drop завершает конкретный primary release Event.pos; поздний hover не меняет адрес. Secondary-first release отменяет payload. Итоговая release-точка проверяется по body/rounded geometry. | Shared `src/dnd.rs`, DnD tests обоих крейтов; отдельные release→outside-hover и secondary сценарии. |
| VT08 | Shared dimension/font/row sanitation; ограниченные widths/weights, устойчивая арифметика, конечные координаты. | `src/layout.rs`, `tests/numeric_state.rs`, `vtree/tests/numeric_state.rs`: NaN/∞/negative/extreme matrix. |
| VT09 | Follow-on-append применяется до явного scroll_to/wheel, keyboard/bar могут изменить итог позднее; `at_bottom` вычисляется после итоговой прокрутки. | `tests/follow_append_input.rs` и аналог vtree: append+Home/wheel/scroll_to, idle follow и следующий append. |
| VT10 | Body Ui и отдельный editor Ui наследуют body/cell clip; ID редактора принадлежит session, а не случайно переиспользованной строке. | Shared editor и modernization tests: фактический clip и внешний TextEdit focus. |
| VT11 | Tree sort делает copy → sort → publish: panic comparator не вынимает достижимые roots/children из арены. | `vtree/src/arena.rs`, unit/modernization panic oracle: исходные links/order/version сохраняются. Это не rollback произвольного callback. |
| VT12 | Lazy expansion отдельно выдает `load_requested`; фильтр может управлять локальным collapse без потери запроса загрузки. | `vtree/tests/modernization.rs`: shape lazy triangle под фильтром и plain lazy control; отсутствие `toggled` само по себе не дефект. |
| VT13 | Drag membership заморожен по фактическому payload, не текущему selection; body-clipped input не принимает header/outside действия. | DnD и bulk-selection tests: selection change в активном drag, instance replacement и клип. |
| VT14 | Реальная depth хранится как usize; визуальный отступ/triangle ограничен первой ячейкой, глубина обозначается elision. | `vtree/tests/modernization.rs`, `vtree/tests/hostile_indent_font.rs`: глубокое дерево, узкая колонка, невалидные размеры шрифта. |
| VT15 | Живой скрытый anchor разрешается через видимого предка; диапазон строится по flat view. `replace_selection` берет первый входящий узел как детерминированный anchor. | `vtree/tests/bulk_selection.rs`, navigation/state tests. |
| VT16 | Clipboard имеет row/cell/scan/byte budgets, canonical text и атомарный `copy_rejected`; частичный TSV не отправляется. Tree форматы Indented/Flat и явный выбор колонок. | `tests/clipboard.rs`, `vtree/tests/clipboard.rs`, shared copy helpers. Без неявных descendants/filter-hidden строк. |
| VT17 | Shared bounded elision вместо повторных prefix layout, повторное использование scratch, O(K) remap storage для tracked keys, явный cold cache release. README больше не обещает zero allocation/FPS. | `tests/shared_cells.rs`, index/state tests и release-стенды. Измеренная стоимость и регрессии опубликованы в парном отчёте; arbitrary mask prefix comparison остается O(N). |
| VT18 | Resize/scrollbar учитывают авторитетное последнее primary release движение один раз, отдельно от preview. | `src/pointer_gesture.rs`, shared-cell/gesture tests: release+поздний hover, cancellation и последующий idle. |
| VT19 | Ограниченные bool setters колонок, hostile font sanitation, проверка sort column до consumer compare, собственный cell clip и editor Escape ownership. | Numeric/shared-cell/modernization tests; custom FontFamily сохраняется. |
| VT20 | Shared metadata custom controls; visible row selected/index/level/expanded и parent table/tree-grid counts. Tree не заявляет глобальные display indices как sibling position/size. | `tests/row_accessibility.rs`, `vtree/tests/row_accessibility.rs`, shared-cell semantics tests. Это headless metadata oracle, не native screen-reader QA. |

## Общий слой и новые возможности

Tree использует общие vtable layout/paint/editor/DnD helpers; источник арены
и orchestration остаются отдельными. Реализация разделена на editor,
navigation, header/cell paint, source synchronization и clipboard модули.
Новый слой не требует unsafe production переписывания хранилищ.

- `CellKind::Meter` поддерживает Fraction/Range/Unknown, finite bounds и
  отдельное invalid состояние. Палитра задается `TableTheme`, bridge находится
  в ThemeKit; shared renderer используется таблицей и деревом.
- `CellTextSpan` описывает byte ranges Unicode с optional color. Некорректные,
  перекрывающиеся или не-char-boundary spans пропускаются безопасно. Editing
  и copy сохраняют каноническую строку, а не окрашенное/усеченное представление.
- `corner_radius` по умолчанию 0; rounded frame/header/body rows/scrollbar
  согласованы с clip/hit testing. Углы не закрашиваются угаданным host background.
- Active или pending draft блокирует новую правку. `cell_edit_interrupted`
  сообщает ее один раз, но recovery slot остается до `take_edit_draft`.
  Явный `stop_editing` отказывается от active правки и не удаляет pending
  recovery. `take_edit_draft` может извлечь и active правку для явного переноса.
- `release_cached_memory` — cold операция: сбрасывает производные кэши без
  удаления selection/preferences/draft/drag intent. На idle нет автоматического
  shrink; уменьшение RSS не гарантируется behavior allocator/egui/host.

## Потоковая архитектура S01–S09

| Этап | Фактическая реализация / состояние |
|---|---|
| S01 | Контракты dense immutable snapshot, identity, FIFO delta и lossless recovery зафиксированы в Source API, migration и reference tests. |
| S02 | `TableSource` и `virtual_table_source[_with]`; slice/Vec/array/RingBuffer adapters. Старые slice entry points остаются wrappers того же движка. |
| S03 | Safe `StreamSource`: retained RingBuffer, проверенные sequence/epoch/revision, reusable `push_batch_from`; finite admission refusal оставляет incoming у caller. |
| S04 | До render синхронизируются selection/anchor/cursor/editor/scroll. `SourceSync` сообщает FIFO/reset. Source replacement, некорректный/немонотонный сертификат не переносят intents на чужие строки. |
| S05 | Certified filter-only FIFO view хранит sequence/head, проверяет лишь вновь retained tail, удаляет prefix и редко compacts. Identity view O(1). Sort/context/caller revision/mask changes используют полный fallback. Panic callback помечает index dirty до partial mutation и требует rebuild при retry. |
| S06 | Bounded `StreamQueue` с coalesced wake и reusable drain. Native пример paused по умолчанию, Condvar parking, конечный burst, stop/notify/join, retained recovery и явные ошибки. Headless concurrency/wake oracles есть; native wake QA отдельно. |
| S07 | Opt-in `TreeRetention` целых root subtrees: finite live-node cap, oldest creation-root FIFO независимо от UI sort, protected roots, preview/admission/enforce. `admit_roots` публикует весь batch и выдает mappings/report. Обычные add/remove APIs не включают скрытое eviction. |
| S08 | Закрыты 19 table + 4 tree парных сцен, ingress/2 memory и 3 single-source pilots; 12 ordinary сцен имеют собственные controls. Полные результаты и пределы — в двух measured отчётах. |
| S09 | README/CHANGELOG/MIGRATION/demo обновлены; measured domains, strict workspace gate и scratch-consumer прошли. Delivery отражена в checks.delivery; native QA отдельно. |

### Границы fast path и ресурсов

FIFO certification — обещание источника: тот же source epoch/content revision
означает неизменность всех сохранившихся sequence и row-dependent metadata.
Смена внешнего context выражается caller revision или `invalidate_view`.
Нет O(N) хеширования произвольного контекста на каждый кадр.
Bare RingBuffer не имеет такого сертификата: host явно управляет remap/version.
Custom TableSource обязан быть dense и неизменным на весь widget call;
`get(None)` внутри заявленного диапазона нарушает контракт и может вызвать panic.
Для валидного FIFO сертификата канонический row key вычисляется из
`first_sequence + source_index`; conflicting/ambiguous custom keys его не
подменяют. Вне certified FIFO сохраняется source-key/row-key fallback.
Near-MAX unit oracle проверяет эту identity без полного scan.

После FIFO eviction positional mask становится **пустой запрещающей маской**,
а не None/show-all: требуется свежий `set_row_mask`, событие сообщает
`mask_requires_remap`. Own index-based drag при eviction/replacement отменяется.
Чужие async jobs, payloads и masks host обязан квалифицировать своей identity
и синхронизировать до обработки результатов.

Queue/source ограничивают **число элементов**, не общий размер пользовательских
строк, время callback или память application payload. Drain budget конечен,
но вызванный callback нельзя прервать внутри его работы. Блокировка producer
не удерживается в paint. Byte budget clipboard не является общим пределом
памяти источника или editor draft; отказ не должен терять draft.

Scan budget отдельно ограничивает просмотр view при sparse selection:
sorted table/tree экспорт может явно отказать даже при малом числе выбранных
строк в очень большом view. Ascending table путь обходит selection и проверяет
принадлежность view. Это наблюдаемый ресурсный отказ, не silent truncation.

TreeRetention preflight имеет expected `O(R log(K + 1) + P + D + I)` на batch:
R — retained roots, P — protected root IDs, D — removed nodes,
I — incoming nodes, K = min(R, node deficit). Bounded heap не копирует
все R roots при малом incoming; при большом deficit K может достичь R.
Staging/mappings/retired data требуют временной памяти.
При слишком большом целом incoming batch либо нехватке неприкосновенных
victims возвращаются все incoming данные до mutation. Снижение capacity
применяется явно; пустой admission не является скрытым enforce.
Protected roots могут не позволить достичь cap — это наблюдаемый отказ.

Данные victims дропаются после полной публикации incoming forests. Паника
пользовательского Drop оставляет структурно связную арену, но не обещает
rollback внешних эффектов или обычный возвращенный report после unwind.
`apply_retention` проверяет arena scope, восстанавливает draft удаленного
editor и не компенсирует scroll повторно тем же отчетом. Host все равно
обрабатывает удаленные IDs для внешних jobs/masks. Deep staging/drop обход
итеративный; full flat rebuild и сортировка дерева остаются возможными O(N)
операциями. Нет заявления O(1) для полного tree frame.

## Что выявило независимое ревью после первой реализации

Ревью проверяло переходы с тем же эталоном, а не только наличие новых API.

1. Incremental FIFO callback мог принять sequence, затем panic на следующем,
   оставив старый валидный key и дублируя принятый tail при retry. Index теперь
   помечается invalidated до callbacks/mutation, очищается лишь при успешном
   завершении; отдельный partial-then-panic oracle проверяет retry.
2. Одного исправления drop координаты в shared helper было недостаточно:
   tree wrapper еще gating по final hover. Admission теперь проверяет
   авторитетную release-точку, включая outside/cut-corner и secondary-first.
3. Ellipsis глубины дерева оставался обходом font sanitation. Hostile-font
   oracle заставляет действительно нарисовать marker в узкой первой колонке.
4. Whole-scrollbar horizontal rounded clip мог сузить/убрать bar. Общий
   vertical inset сохраняет ширину track и согласует paint/drag geometry.
5. Global display position/size для TreeItem ошибочно объявляли sibling
   семантику. TreeGrid сообщает глобальные counts, Row — index/level/expanded;
   ложные sibling fields не публикуются.
6. Повторная проверка append+scroll обнаружила, что ранний пользовательский
   scroll_to/wheel мог быть перезаписан follow в том же кадре. Follow перенесен
   перед явным вводом; реальные painted-row/next-append oracles это проверяют.
7. Identity/structure/arrival counters не должны wrap. Checked admission
   revision room проверяется до удаления victims; локальные near-MAX tests
   не отравляют глобальный счетчик. FIFO victims проверены после root sorting.
8. Native streaming fixture исправил порядок drain аргументов и публикует
   последние Full/offered counters до конечного burst wake. Это bounded
   active wake, не периодический idle polling.
9. `egui-winit` публикует нативное Ctrl+C как `Event::Copy` без `Key::C`.
   Общий helper потребляет semantic Copy и допустимый keyboard fallback
   один раз, без scratch allocation; AltGr и посторонние события сохраняются.
   Оба виджета проверяют нативный/текущий widget focus и ownership редактора.
   Реальный TextEdit сохраняет копирование собственного draft, а не строк.
10. В release без AccessKit idle row metadata не вызывает лишние context
    locks. Click/FocusGained/ValueChanged проверяются одним shared fixture
    также в release; debug metadata и активный AccessKit сохраняют прежний путь.
11. Шапка/read-only тело переиспользуют parent Ui с RAII clip, включая recovery
    после panic. AccessKit и editable тело сохраняют контейнеры. Каждая
    пропущенная ветка расходует тот же auto-ID slot, что и `new_child`:
    внешний TextEdit сохраняет ID/фокус/draft при переключении editable/AccessKit.
12. Уточнение packet consumer отделило отображение от канонических данных:
    общие `CellTextLayout`/`cell_display`/display spans используют фактическую
    видимую ширину, а copy/edit продолжают читать `cell`. Lazy custom hover UI
    запускается только при показе и заменяет автоматический truncation tooltip.
    Восемь Rig tests проверяют UTF-8/цвет, clip/icon/indent, raw copy/editor,
    невидимые строки, delay и FIFO-смену hovered identity. Совместимые paint
    helpers сохраняют прежние сигнатуры через wrappers. Packet format/storage,
    byte budget, lifecycle и обслуживание всех скрытых queues принадлежат хосту.

Исправления этих переходов проверяются отдельными тестами; они не заменяют
финальную сборку всех features и потребителя.

## Проверки корректности и совместимости

Финальный `bash scripts/check.sh` после native Copy, release metadata,
Ui scope/ID и generic display/hover hooks, без exclusions, завершился **`==> OK`**:
**1836 / 1758 / 1752 passed**, 26 / 25 / 25 ignored native/measurement tests,
129 / 128 / 128 test groups соответственно. Strict Clippy в трёх режимах,
rustdoc `-D warnings`, полная ThemeKit feature matrix и window persistence
также прошли. Изменённые core/rig/table/tree: **116 / 12 / 185 / 105** тестов
при all-features. Checks *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)* сохраняет source/test/config
hashes и hashes логов, включая отдельный профиль debug symbols для PDB oracle.

Повторный `cargo check --locked --offline -p vect-ui --all-targets` прошёл
через scratch-копию VectRE. Все 686 исходных Rust-файлов потребителя совпадают
с исходным inventory; чужие настройки и VECTRE-FEEDBACK сохранены.
Все пять standalone release стендов прошли locked build и Clippy `-D warnings`.
Полные source/paint/scroll oracles: **19 table + 4 tree** сценария, по 20
обновлений и отдельные fractional-deletion границы для таблицы.

Meaningful regression suites доступны в production crates:

- Table: modernization, lifecycle/key_remap, bulk_selection, shared_cells,
  numeric_state, row_accessibility, table_source/source_contract, streaming,
  stream_widget, stream_queue_concurrency, follow_append_input.
- Tree: modernization, bulk_selection, hostile_indent_font, numeric_state,
  row_accessibility, clipboard/DnD, tree_retention/tree_retention_batch,
  follow_append_input; unit tests panic/revisions/counters.
- Сохраненный audit stand позволяет отличать baseline RED от неверного oracle.
  В частности, filtered lazy control утверждает triangle/request поведение,
  а editor clip вычисляется по фактическому body, не угаданной константе.

Итоговые источники и стенды проверены независимо; изменения потребителя
и чужие настройки сохранены. Cargo clean удалил 21,1 GiB, target пуст.
Implementation commit `6d0794c21827b21762e45f0c4d615c3bfeece229` опубликован
в origin/master и проверен через ls-remote; delivery *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)*.
Change оставлен без автоматической архивации.

## Предварительная диагностика resource регрессии

Первый валидный ordinary old/current замер показал регрессию коротких сцен:
current/baseline CPU отношения примерно **1.6–1.8 для table** и **2.7–2.8
для tree**. Это факты первого снимка, а не итоговый verdict текущей правки.
Диагностика allocation traffic обнаружила создание UiStack для каждой
строки/ячейки: **26 / 74 новых блоков по 312 байт** соответственно в table/tree
кадре исследованных сцен. Эти числа описывают диагностическую нагрузку,
а не универсальное число аллокаций любого пользовательского кадра.

Минимальный candidate переиспользует body Ui с временным row clip и явными
interaction/editor IDs на обычном пути. При включённом AccessKit отдельные
row Ui сохраняют accessibility hierarchy. В tree также устранены лишние
cell Ui. Clipping/input/editor/a11y invariants остаются предметом реальных
регрессионных suites. Само уменьшение числа Ui не доказывает ускорение:
**fresh paired/control измерения опубликованы в итоговом отчёте**,
включая long-text сцены и неизменный наблюдатель в обеих ветвях.

Первый streaming timing run исключён из доказательств: reference сохранял
selection, но неверно сохранял viewport при prefix eviction в sorted/filter
сценах, поэтому arms рисовали разные верхние объекты. Reference теперь
восстанавливает surviving top object и дробный offset. Удалённый anchor
в sorted view сохраняет числовой display scroll, в filtered view переходит
к новому префиксу с прежним дробным offset; standalone `--oracle-only` проверяет все
19 сцен без timing. Отдельно исключены интервалы с обнаруженной посторонней
компиляцией. Невалидные run не используются для выбора winner или заявления
throughput; новые результаты должны пройти oracle и runner noise/CPU guards.

## План фактических измерений S08

Описание стенда (`benches/README.md`, удалён на этапе 2 аудита 2026-10-12; потоковые стенды живут как примеры `bench_stream` и `bench_tree_stream`), source и runner сохраняют полный
pipeline и correctness oracle отдельно от timing. Оба streaming arms используют
**текущий** renderer. Это не прямое измерение old/new виджета из исходного аудита.

Table candidate — StreamSource/FIFO; reference — общий RingBuffer плюс fresh
materialized Vec, explicit prefix remap и новая rows_version. В обоих arms
generation, bounded StreamQueue send, coalesced wake и drain входят в clock.
Reference корректен,
но намеренно дорог: его результаты не характеризуют все существующие adapters.
19 сцен: 100k/1m capacity ×1667/8333/16667 incoming ×focus/no-focus (12),
filtered/sorted/long Unicode при 100k ×focus/no-focus (6), bulk selection (1).
Batch названия соответствуют примерно 100k/500k/1m **offered** rows/s при
гипотетических 60 ticks/s; attained rows/s не измеряется этим synthetic clock.
Rows делят Arc text; per-row уникальная text generation не моделируется.

Tree candidate — пакетный admit_roots + apply_retention; reference — creation
FIFO root IDs и individual whole-root removal/remap. Четыре сцены 10k/100k
roots ×1/3 nodes/group, по 100 root groups/tick, actual focused Rig и renderer.
Начальные roots отсортированы наоборот, birth FIFO invariant проверяется
независимо. Generation/admission/removal/view/render/output Drop включены;
это whole-frame, не retention-only микроизмерение. Full rebuild может скрыть
пользу пакетного retention; ties/регрессии должны быть сохранены в выводе.

Оба стенда: 8 AB/BA repetitions, 16 individual CPU и 4 отдельных allocator
frames/arm; контроль reference/reference с тем же observer. Full identity,
content, selected keys и actual visible text сверяются до timing; повторные
полные membership checks — вне CPU/allocator интервалов. CPU summaries —
nearest-rank p50/p95/p99 по individual frames, не percentiles средних repetitions.
Raw repetitions нужны для парного вывода и оценки control noise.

Allocator считает gross requested alloc/alloc_zeroed/realloc traffic. Единственный
новый узкий unsafe — standalone allocator instrumentation, делегирующий System
с русским SAFETY; он не попадает в production crates. Traffic не равен retained
heap. 250ms Windows working-set sampling включает seed/oracles и не заменяет
retained Rust heap measurement. Отдельный `--memory` процесс считает net live
requested blocks и наблюдаемый quiescent peak, а не RSS или transient peak.
Ingress probe измеряет cold/steady/drain кадры и lag одного искусственного
burst; проверяет FIFO/Full/count budget, wake без ввода и однократное recovery
вытесненного editor draft. Это не реальный worker contention или attained
throughput. Deep-tree и native event-loop latency стендом не закрыты.

Runner валидирует scene/rep/arm/order/frame inventory, положительные конечные
CPU samples, source/copied-harness/lock/exe hashes до/после и наблюдает compiler
activity. Обнаруженная конкурирующая компиляция делает run невалидным.
Finite sampling не исключает каждую краткую внешнюю нагрузку. Различия внутри
reference/reference noise не объявляются победой.

Обычный renderer: 4 wins, 5 неразрешённых сравнений и 3 регрессии вне control noise. Максимальная разница средних в последних — 4.67 мкс на headless кадр. Длинный текст выигрывает за счёт bounded elision; короткий путь сохраняет allocation parity, но новые state/input/display инварианты имеют CPU стоимость. Универсального ускорения всех сцен нет.

## Winner, область и опровержение

FIFO source выбирается для неизменных retained rows и сертифицированного
append/prefix eviction: identity O(1), unchanged filter проверяет новый tail.
Парный материализованный reference корректен, но намеренно собирает retained
Vec заново; результаты не доказывают превосходство над каждым consumer adapter.
Sorted/context/mask changes используют полный rebuild; сортировка на каждом
поступлении остаётся узким местом, её стоимость видна в packet pilot.
Tree batch retention устраняет многократный remap отдельных удалений, но
не отменяет rebuild flat view. Tree policy выбрана ради атомарного
protected/FIFO admission и явного отчёта, а не как CPU winner этих
сцен. Для ручного lifecycle без этой политики обычные arena APIs
остаются доступными. Вне измеренных доменов победа не заявляется.

После оптимизации tree CPU ratios: 2.53×, 2.19×, 3.37×, 2.20×; наблюдаемый максимум
candidate кадра — 8.062 мс. Reverse UI order ставит victims
вблизи хвоста Vec, поэтому reference здесь удаляет их особенно дешёво;
кандидат дополнительно планирует атомарное admission и синхронизирует
cached view. Эти данные не доказывают универсального выигрыша batch.

Первый стресс выявил tree регрессию 5.1–8.5× и лишний root-sized scratch.
Первичные данные *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)*
сохранены отдельно с исходными hashes. Полный clone/sort заменён bounded
oldest heap; HashSet membership и один retain-pass сохраняют FIFO,
protected refusal, publish-before-Drop и scroll idempotence. Добавлены
5120 независимых protection/FIFO моделей и actual Rig regression.

Опровержение выбора: несовпадение FIFO/content/selection/viewport oracle,
потеря draft/ownership требуют пересмотра реализации. Отсутствие
выигрыша против корректного adapter опровергает performance claim
в этом профиле. Нельзя скрывать регрессию
средним по несопоставимым сценам либо заменять byte budget лимитом строк.

## Инженерная оценка после реализации

Шкала и смысл те же, что в исходном аудите: это оценки 0–10, не сертификат
и не замена измерений. Среднее не вычисляется; native QA не объявляется пройденной.

| Параметр | vtable | vtree | Основание и оставшийся предел |
|---|---:|---:|---|
| Архитектурная основа виртуализации | 9 | 9 | Borrowed dense source/FIFO certificates и iterative flat tree; arbitrary sort/filter используют полный rebuild. |
| Принадлежность редактора и состояния данным | 9 | 9 | Identity/provenance, lossless interruption, checked remap и explicit recovery; пользовательский callback/Drop не получает обещания rollback. |
| Актуальность фильтра/сортировки | 9 | 9 | Semantic/context revisions, certified FIFO и panic-safe retry; caller обязан сообщать изменение внешнего context. |
| Геометрия и маршрутизация ввода | 9 | 9 | Actual release, clipped/rounded input, native Copy и host-ID/focus oracles; native DPI/IME/screen-reader остаются. |
| Ресурсные границы | 8 | 8 | Bounded export/queue/retention, idle без polling; cap в элементах не ограничивает payload bytes/callback time и transient staging. |
| Измеренная производительность | 8 | 7 | Table FIFO/long-text выигрыши в своих доменах; короткий renderer и tree transactional policy имеют измеренную добавочную CPU стоимость. Sorted view — полный rebuild; native throughput не измерен. |
| Проверки и контракты | 9 | 9 | Reference/differential/Rig/release oracles, strict feature matrix и measured domains; native renderer не измерен. |
| Простота дальнейшего сопровождения | 8 | 8 | Shared cells/layout/paint/rig и documented migration; slice/FIFO/tree lifecycle намеренно имеют разные границы владения. |

Standalone `--layout` фиксирует стоимость новых инвариантов на Win64:
`TableState` 640→1056 байт, `TreeState` 560→760, arena node с измеренным payload
64→72. Birth stamp добавляет 8 байт на узел даже при выключенной retention.
Это `size_of`, не retained heap или RSS; dynamic caches, staging и payload
учитываются отдельно. Allocation parity idle read-only пути не означает
CPU parity или нулевых аллокаций всего egui кадра.

## Совместимость и оставшиеся пределы

Старые slice entry points и обычные arena add/remove остаются. Изменения требуют
review consumers: bool column setters ограничены 65 536 slots; выражения,
ожидавшие unit/fn-pointer прежнего типа, требуют адаптации. Новые public config,
theme/events fields влияют на полные struct literals. `CellKind::Meter` требует
новой ветки exhaustive matches. Defaults source/spans hooks сохраняют
обычное поведение; malformed identity не получает автоматического remap.

ThemeKit palette bridge и shared rich/meter rendering проверяются вместе с
обоими widgets. Библиотека не может ограничить произвольный application callback,
обещать zero allocation, фиксированный FPS или отсутствие transient memory peaks.
Native DPI/IME, screen reader navigation, compositor/tessellation/GPU и реальный
unfocused event-loop wake требуют отдельной QA; headless oracle их не заменяет.

Also: slice/FIFO/retention, editing/recovery, selection/copy, lazy/tree, numeric/rounded/a11y, callback/payload/resource ownership — учтены | Frame change: принадлежность intent и проверенный snapshot/FIFO certificate стали границей оптимизации; сертифицированный FIFO/batch и bounded elision приняты в измеренных доменах; короткие CPU регрессии и native пределы сохранены явно
