# Модернизация egui-listing по аудиту

Основание: [аудит](AUDIT-2026-10-06.md), исходная версия `177fd51`.
Поручение пользователя от 6 октября 2026: последовательная автономная реализация,
после каждой задачи обязательное ревью и необходимые доисправления;
субагенты разрешены. Существующие посторонние правки сохраняются.

## Правила приемки

- Перед переходом к следующей задаче: проверка diff, независимое от автора ревью
  (root проверяет патч субагента; патч root проверяет субагент), регрессии и
  относящийся к изменению Clippy. Замечания закрываются, не переносятся молча.
- Для UI использовать только общий egui-test-rig. Не писать отдельный RawInput loop.
- Решения сверяются с oracle и инвариантами аудита по reframing-hard-problems;
  производительность не компенсирует неверный результат. Спорные широкие API
  сначала проверяются пилотом; отказ от расширения допустим только с доказательством.
- Документация и changelog обновляются вместе с поведением. Публичные изменения
  имеют совместимый fallback и MIGRATION. Без измеренной необходимости unsafe не добавляется.
- После всех задач: полный `bash scripts/check.sh`, release baseline/after,
  контроль diff/targets и итоговый отчет. Нативные GPU/a11y проверки отмечаются
  отдельно: headless не дает права заявлять их исполненными.
- Лимит собственных build artifacts — 35 ГиБ; размер проверяется между задачами.
  При достижении — cargo clean в окне без сборок. Для проверок отключены incremental
  и общие debug symbols; egui-prof сохраняет debug2 для PDB-dependent тестов.
  Debug assertions/overflow checks сохраняются.

## Последовательность

Статусы: ожидает → реализация → ревью/доисправления → проверено.
Каждая строка закрывается лишь после всех ворот выше.

| № | Аудит | Задача | Статус |
|---|---|---|---|
| T01 | A02 | Циклический поиск маркера без overflow на MAX | проверено |
| T02 | A17 | Полное имя goto до разбора арифметики | проверено |
| T03 | A03 | Конечный scroll_x до layout/hit-testing | проверено |
| T04 | A01 | Ограниченный и нормализованный публичный конфиг | проверено |
| T05 | A07 | Единая проверка разрешений редактирования | проверено |
| T06 | A08 | Selection::None во всех путях навигации | проверено |
| T07 | A18 | Реальные history_cap и highlight_locked | проверено |
| T08 | A24 | Диапазон всех видимых адресов | проверено |
| T09 | A16 | Корректная ширина колонок с первого кадра | проверено |
| T10 | A22 | Редактор не перехватывает внешний фокус | проверено |
| T11 | A05 | Перенос выделения интервалами без усечения | проверено |
| T12 | A21 | Явный reset/epoch при замене документа | проверено |
| T13 | A06 | Проверяемая идентичность редактора и конфликт черновика | проверено |
| T14 | A04 | Прокрутка внутри wrap-строки выше viewport | проверено |
| T15 | A10 | Виртуализация xrefs/bookmarks/marks panels | проверено |
| T16 | A11 | Бюджеты и прозрачный результат copy/mark | проверено |
| T17 | A09 | Событийное пробуждение и ограниченный progress repaint | проверено |
| T18 | A13 | Sticky header без повторного build в покое | проверено |
| T19 | A14 | Content keys без повторного хэширования текста | проверено |
| T20 | A15 | Пилот локальных revisions/damage и reuse scratch | проверено |
| T21 | A12 | Packing: oracle, худший случай, кэш/алгоритм по замеру | проверено |
| T22 | A19 | Loading/Ready/Error/Stale для xrefs | проверено |
| T23 | A20 | Консервативный Unicode lexer и точные register rules | проверено |
| T24 | A22 | Theme roles, аннотации, semantic/accessibility output | проверено |
| T25 | A23 | Docs/spec/MIGRATION, общая QA и итоговый benchmark | проверено |

## Журнал

### Подготовка

Исходный all/default workspace tests и fmt/Clippy всех трех режимов прошли.
No-default baseline остановлен из-за нового ограничения target: 47.3 ГиБ.
Ни прерванный этап, ни еще не выполненные rustdoc/matrix не считаются пройденными.
Итоговые проверки выполняются заново для исправленного кода.

### T01 — циклический поиск маркера

Решение: Excluded(addr)..Unbounded и прежний циклический fallback; арифметика
не нужна. Независимая отсортированная модель проверена в 40 случаях.
Ревью: root и listing_reviewer, блокеров нет; API и семантика сохранены.
Проверки: 3 marks unit-теста all-features, Clippy всех targets/all-features
egui-listing `-D warnings`, rustfmt/diff check — passed. Отдельный prev API
не добавлен: его не было. Основной target после задачи 0.71 ГиБ,
дополнительный диагностический target 1.23 ГиБ.

### T02 — точное имя goto

Полный trimmed query разрешается до разбора смещения; простой query делает
один resolve_symbol, выражение — whole затем base. Диапазон проверяется прежним
i128/try_from. Ревью root и listing_reviewer: блокеров нет; по рекомендации
добавлен Unicode offset и точная очередь resolver calls, повторное ревью passed.
Проверки: 7 popups unit-тестов all-features, Clippy всех targets/all-features
`-D warnings`, rustfmt/diff — passed. Новый expression parser не нужен.

### T03 — конечная горизонтальная прокрутка

До исправления новый headless-тест запаниковал в egui: `widget rect is NaN`.
Теперь non_negative_or применяется до геометрии/ввода, обычный clamp оставлен.
NaN/±∞/negative/MAX, enabled/disabled проверены; текст не исчезает, позиции
конечны, MAX при enabled достигает правого края. Ревью listing_reviewer passed;
предложенное усиление против вакуозного assert внесено и повторно проверено.
Два horizontal_scroll теста, Clippy всех targets/all-features — passed.

### T04 — ограниченный конфиг и публичные helpers

Config нормализуется на каждой публичной границе widget/cache; CodeText и
CopyWriter отдельно ограничивают искусственный padding, не исходный текст.
Ширины насыщают arithmetic; row_height защищает оба raw inputs; tooltip не
создает Duration вне ограниченного диапазона. Обычные поля/knowledge сохранены.
Ревью root/config_validation_review/listing_reviewer: блокеров нет; предложенные
проверки непустого вывода и уточнения документации внесены и прошли повторное ревью.
Сами величины верхних caps — инженерная политика, не измеренный optimum;
легитимный потребитель сверх них требует пересмотра с oracle/performance gates.
Проверки: all 91 unit +39 integration +2 doc; default/no-default 85 +37 +2;
Clippy all-targets во всех трех режимах, строгий package rustdoc, workspace fmt
и diff check — passed. Дальнейший full workspace gate остается T25.
Эти полные package-прогоны также проверяют ранее сохраненные T01–T03.

### T05 — разрешения начала редактирования

Общий predicate для begin/menu/hotkey проверяет global editable, token role,
symbol/address и совместимый O(1) source hook can_edit_comment (включая &S).
Hovered readonly не перенаправляется; fallback выбирает разрешенный символ.
Регрессия проверяет matrix on/off, existing/new comments, readonly/mixed labels,
заимствованный источник и фактическое наведение через shared Rig.
Root и listing_reviewer: блокеров нет; MIGRATION дополнен по замечанию ревью.
All/default/no-default tests и all-targets Clippy, strict rustdoc, fmt/diff прошли.
All: 91 unit +40 integration +2 doc; default/no-default: 85 +38 +2.
Полный lifecycle A07 закрывается вместе с T13: изменение разрешений уже открытого
черновика здесь явно не решено. Артефакты 0.87+1.23 ГиБ, ниже лимита.

### T06 — режим строкового выделения

Центральная policy применяется к pending/follow/history/move; None очищает старое
множество до version remap. Cursor/copy доступны, char selection независима
по контракту core; переход завершает ее как раньше. Событие только при смене
множества. Альтернативы запрета навигации и позднего очищения не проходят oracle.
Root/listing_reviewer: блокеров нет; рекомендации repeated goto и одновременного
version/config switch проверены отдельными регрессиями. MIGRATION актуализирован.
All/default/no-default tests и Clippy all-targets, fmt/diff прошли:
91+42+2 / 85+40+2 / 85+40+2. Полный gate остается T25.

### T07 — история и роль подсветки

NavigationHistory::set_capacity удаляет дальний префикс каждого стека, не
теряет ближайшие точки/offsets и не требует новых bounds. Нормализованный
history_cap действует при входе в widget. Заливка получает пару key/color:
locked имеет приоритет и отдельную theme role; dim применяется к обоим цветам.
Unit oracle обоих направлений/zero/grow/generic и FrameOutput реальные fills
прошли. Root/config_validation_review/listing_reviewer, блокеров нет; документы
core/listing и MIGRATION актуальны. Полная матрица tests/Clippy трех режимов
обоих crates, strict rustdoc, workspace fmt/diff — passed. Listing 91+44+2
all / 85+42+2 default/no; core 105 unit во всех режимах. Target 1.09+1.23 ГиБ.

### T08 — адресный диапазон окна

Один проход min/max по построенным строкам вместо endpoint-only; источник не
вызывается дополнительно. Независимый sorted oracle проверяет middle extreme,
0/MAX, repeats и None; idle buildcount не растет. Диапазон консервативный, не
набор всех существующих адресов. Root/listing_reviewer: блокеров нет, README,
CHANGELOG/MIGRATION/rustdoc обновлены. Tests/Clippy all/default/no, strict rustdoc,
fmt/diff passed: listing 91+45+2 all / 85+43+2 default/no. Target 1.09+1.23 ГиБ.

### T09 — свежая измеренная ширина колонок

SegOffset шире минимальных digits сохраняет полный адрес; formatter заменяет
control chars сегмента. Fresh cache/sticky address galleys измеряются до
окончательной горизонтальной геометрии; pixel HWM и char HWM раздельны.
Width-only wrap и line_span используют актуальные Line без source rebuild.
Root/marks_boundary/listing_reviewer: блокеров нет; 24→9 font reset дополнительно
проверен реальными galley bounds. Первый/version кадр проверен с MAX/Unicode и
всеми форматами; width-only cache совпадает с fresh oracle и sourcecount.
All/default/no tests/Clippy, strict rustdoc, fmt/diff прошли: 93+46+2 /87+44+2.
Target 1.09+1.23 ГиБ. Нет утверждения об ускорении до T25 замеров.
Зависимости: T14 — corrected tail-limit/vertical origin при отключении wrap
на ширине <4 и повторный bounded tail probe вне viewport; T19 — устранение
повторного address hash. Optional sticky-long-address QA выполняется с T18.

### T10 — владение фокусом редактора

В egui 0.36 lost_focus учитывает два кадра, поэтому Enter проверяет актуального
владельца перед TextEdit, Escape — также строго прошлый кадр (early clear), оба
не перехватывают другого получателя. Общая потеря отменяет без request_focus.
Shared Rig проверяет external field до/после listing, Text/Enter/Escape следующего
кадра без hidden commit, own Enter/Escape и последующий ArrowDown. Root и
config_validation_review/listing_reviewer: блокеров нет; дополнительная Escape
регрессия и README/CHANGELOG/MIGRATION приняты. All/default/no tests+Clippy,
strict rustdoc, fmt/diff passed: 93+48+2 all /87+46+2 default/no.
Target 1.09+1.23 ГиБ. A22 theme/a11y остается T24, data/lifecycle — T13.

### T11 — интервалы вместо перечисления индексов

Core replace_ranges объединяет диапазоны O(k log k), возвращает actual change,
сохраняет anchor и прежний unconditional generation replace-контракт. Snapshot
использует ranges O(k), restore не ограничен export cap; Ctrl+A один интервал.
Endpoint-семантика не менялась. Core 1000 randomized union/model, MAX/large;
Rig 300k/disjoint500k/1mCtrlA, 24 permutation/delete union-oracles, manualgeneration
и swap-runs с неизменным union/eventfalse прошли. Sourcebuild bounds проверены.
Root/marks_boundary/listing_reviewer: блокеров нет; generation rustdoc уточнен
по замечанию ревью, новый Rust Clippy single-range Vec lint исправлен без allow.
Tests/Clippy обоих packages all/default/no, strict rustdoc, fmt/diff passed:
listing 93+50+2 all /87+48+2 default/no; core 107 unit. Target 1.09+1.23 ГиБ.
Export/copy/mark budgets остаются отдельной T16; speedup без T25 не заявлен.

### T12 — явная смена документа

reset_document возвращает draft, заменяет состояние свежим, сохраняет только
font/hidden columns и меняет namespace сессии редактора. Pointer/version эвристики
не нужны; контракт caller explicit before first newdoc frame или state-per-doc.
Private stale caches/requests/anchors/semantic unit и actual A→B same version,
size/addresses/config Rig проверяют свежие text/bytes/segment, cleared pending,
prefs/hidden output, returned draft и новый editor без старого cursor/undo.
Root/config_validation_review/listing_reviewer: блокеров нет. README/CHANGELOG,
MIGRATION/publicdoc актуальны. All/default/no tests/Clippy, strict rustdoc,
fmt/diff passed: 94+51+2 all /88+49+2 default/no. Target 1.09+1.23 ГиБ.
Глобальная память/фокус egui не очищаются, это явно заявлено в контракте.

### T13 — проверяемая цель редактора и сохранение прерванного ввода

Приватный origin защищает role/address/symbol/old/line до remap и перед commit.
Optional стабильный LineId отличает замену строки; default None сохраняет
совместимость, но не доказывает идентичность одинаковых метаданных/текста.
Уникальный символ перемещается между токенами без потери ввода. Конфликт,
неоднозначность, отзыв разрешений, смена версии внутри кадра, исчезновение или
уход за viewport возвращают полный draft через edit_interrupted без mutation.
Публичный begin_edit требует свежего кэша и сохраняет активную сессию.
Ревью выявило подмену публичных полей, оставшийся origin после Escape и повторное
открытие после прерывания в одном кадре; все исправлены и покрыты регрессиями.
Root/marks_boundary/listing_reviewer: блокеров нет после повторного ревью.
README/CHANGELOG/MIGRATION актуальны. Tests/Clippy all/default/no, strict rustdoc,
fmt/diff passed: 100+57+2 all /94+55+2 default/no. Target 1.09+1.23 ГиБ.

### T14 — viewport внутри высокой строки

Weighted fraction сохраняет API: floor — logical anchor, fraction × span —
локальный visual offset. Контроллер local input ограничен 256 visual rows;
thumb приблизителен глобально, точен на endpoints. Tail обходится обратно
на высоту viewport без полного height index; кэш включает anchor целиком.
Final columns/reflow/viewport согласуются до paint в четырёх проходах, при
редком fallback используется консервативная width4/0 без потери текста.
Независимое ревью нашло скрытые goto/follow цели, wheel до finalwidth,
late at_bottom и snap half-boundary на 100m. Все устранены; прямой localoffset
и ULP tolerance не повторно кодируют малое смещение в большой индекс.
Exact endpoint/sub-row viewport имеют приоритет над snap; высокий sticky
не закрывает всё тело, sub-row goto/keyboard показывают центр первой строки.
Oracle: conceptual visual sequence 1m rows через oversized +14 ordinary,
forward/back hit tests и <256 builds; n1/n100 tail, полный glyph/thumb/end,
copy invariant, tiny wheel, version insert на 100m, same-frame address width
и wheel, row_h1000/sticky/goto/keyboard, Home/Up→append. 11 UI +2 unit прошли.
Root/marks_boundary/listing_reviewer, повторное ревью всех доисправлений: закрыто.
Tests/Clippy all/default/no, strict rustdoc, fmt/diff passed:
102+68+2 all /96+66+2 default/no. Target 1.09+1.23 ГиБ.
README/CHANGELOG/MIGRATION описывают visual history и его outside-cache/deep
continuation приближения, fallback, bounded input, ULP×span предел выбора.
T09 vertical same-frame debt закрыт. T20 остаётся reusable probe/scratch (в том
числе snap-carry raw anchor вне cache); speedup пока не заявлен. Полный height
index отвергнут из-за O(N) Source work; separate visual offset — кандидат при
потребности за пределами проверенной точности weighted координаты.

### T15 — виртуальные панели навигации

Stores Bookmarks/Marks владеют ленивым Arc-снимком отсортированных ключей;
изменение состава инвалидирует индекс, смена значения/слота читает свежий get.
Старые снимки неизменны; clone и whole-store replacement проверены моделью.
Xrefs используют арифметическую индексацию двух секций без flatten/skip/nth.
Все панели показывают только окно show_rows; строки фиксированной высоты,
control-символы заменены пробелами в превью, полный текст доступен по hover.
Индекс после структурного изменения строится O(N) и хранит N адресов;
повторный кадр обрабатывает O(V log N) entries, длина подписи не ограничена.

Ревью root + listing_reviewer выявило рассогласование horizontal minimum при
крупном interact_size. Исправлено единым шагом по interaction/Mono metrics и
точным delete control без intrinsic Button padding; повторное ревью без блокеров.
UI oracle: 1k/100k элементов всех трех панелей, реальные wheel/last page/goto,
обе xref секции, multiline/Unicode preview, custom 32px interaction/24px mono,
удаление с последней страницы, same-size replacement и value-only updates.
Сортированные store snapshots проверены всеми mutators и randomized моделью.

Gate core+listing all/default/no-default: tests/doctests, Clippy всех targets
-D warnings, строгий all-feature rustdoc, fmt/diff passed. Listing 105 unit +
70 UI + 2 doc all; 99 + 68 + 2 default/no; core 110 unit. Target 1.09 GiB,
probe target 1.23 GiB. Ускорение пока не объявляется: сравнение release в T25.

### T16 — кооперативные copy/mark и явные результаты

Выделение фиксируется capped диапазонами, без Vec всех индексов. Запрос хранит
version/count/config; каждый callback и порция проверяются повторно. Default
256 строк/cooperative 2ms/256 KiB порция, 64 MiB clipboard, 1m адресов/65536 ranges;
normalized caps описаны в BulkLimits. Source callback непрерываем; его Line уже
может владеть большой памятью. Проверка relevant input/text/spans идет до
дополнительной композиции, точный размер — до append; слишком большая строка
явно Refused/RowLimit, clipboard при любом отказе не меняется. Widget resume
не имеет старого 200k cap; CArray separators/counters переживают границы порций.
Полный String передается платформе без clone; standalone render_copy сообщает
accepted/truncated при прежнем legacy cap.

Mark gather использует optional mark_address (known-no-address отдельно от
fallback), dedup и ограниченный список. Применение emits адресные batches;
каждый changed адрес объявляется, shared label учитывается раз за payload.
Отмена после начала применения возвращает Partial/applied, без скрытого rollback.
Remove всегда доступен: отсутствующие marks — безопасный no-op, idle popup не
сканирует весь набор. Прямой oversized публичный popup отказан до TextEdit.
Reset/new request сохраняют terminal events в Vec, ничего не перетирается.

Ревью root + listing_reviewer выявило отмену после финальной порции: исправлен
порядок UI cancellation → run; actual last-batch cancel проверен для copy/mark.
Добавлен один terminal repaint для актуального окна/status, без idle loop.
Замечания shared label byte budget и unused Compact/Suffix segment закрыты.
Программный/реальный cancel, SourceChanged посреди callback, sparse snapshot,
range/output refusals, 200017 rows, все семь форматов/CArray boundary, dedup,
partial event union, address hook без build, direct popup/legacy cap покрыты.

Полная pkg матрица all/default/no: tests/doctests и all-target Clippy -D warnings,
строгий all-feature rustdoc, fmt/diff passed после исправления manual_clamp и
Clippy single-range heuristic (используется once, не развертывание диапазона).
111 unit + 78 UI + 2 doc all; 105 + 76 + 2 default/no. Target 1.15 GiB +
probe 1.23 GiB. Throughput/max-frame latency будут измерены отдельно в T25;
нативная интерактивная проверка progress window не заявляется выполненной.

### T17 — wake/polling без progress idle-loop

Some(progress), включая paused/completed/zero total, больше не требует
немедленной перерисовки. Producer публикует данные с синхронизацией, затем
вызывает cloned Context.request_repaint. Источник без уведомлений может
включить source_poll_interval (None default; 16ms..60s), действующий и для
None progress/пустого документа. Demo будит следующий кадр только streaming,
включая явный start; самостоятельные host/widget анимации не запрещаются.

Ревью listing_reviewer обнаружило вычитание predicted_dt внутри egui delayed
scheduler: 16ms превращались в ZERO при 60Hz. Добавлена компенсация тем же
try_from_secs_f32/saturating arithmetic. Общий egui-test-rig расширен независимым
predicted_dt setter (default неизменен, resized копирует, hostile raw bits
передаются без нормализации); отдельный RawInput loop не создан. Настоящий idle
oracle отключает synthetic ModifierSync, который сам является input wake.
UI проверяет exact положительный normalized delay для ZERO/16/250/MAX при
60Hz/30Hz/250ms prediction, n0/n1 и None progress. Publish→callback wake→fresh
version без ввода→quiet подтвержден; thread synchronization/нативный restored
window/focus QA этим headless тестом не доказываются, требуют host проверки.

Root и independent reviewer закрыли найденный край и повторное ревью.
Gate listing+test-rig all/default/no tests/doctests, all-target Clippy -D warnings,
strict rustdoc, fmt/diff passed. Listing 112 unit + 79 UI + 2 doc all;
106 + 77 + 2 default/no. Rig 11 unit + 1 doc. Target 1.19 GiB + probe 1.23 GiB.

### T18 — разделение содержимого sticky и оформления

Source key Option<(version, header index)> отличает initial version 0 от
построенного заголовка; compose key зависит от layout, galley keys от стиля.
Неизменный sticky не повторяет build_line/compose; version/header lookup
остаются покадровыми. Пустые новые колонки очищают старые галлеи; dim применен
к address/bytes как в теле. Reset документа удаляет scratch без alias старой
версии. Альтернатива полного rebuild сохранена для смены source key; кешировать
сам header lookup без доказанного дорогого hook пока не требуется.

Root и listing_reviewer проверили invalidation, пустые колонки, actual sticky
address перед финализацией ширины. UI oracle: 20 idle frames без build, свежий
theme color, font/DPI/layout без build, version/header/document replacement,
длинный Unicode segment без overlap. Независимое ревью без блокеров.
Все три pkg feature modes tests/doctests/all-target Clippy -D warnings и
strict rustdoc прошли; общий fmt/diff и размер записаны gate helper.
Производительность frame latency подтверждается отдельно итоговым T25 замером;
это не утверждение о нулевых вызовах Source или нулевых allocations.

### T19 — content/style/semantic identity

Частные content fingerprints обновляются при source/compose/tag изменении,
реализованы синхронные переносы слотов. Idle сочетает scalar ключ со стилем;
адресная галлея и ключ передаются из prepass без повторного хэша. Unicode
address char count также сохраняется. Семантический LineContext использует
свои revisions, index, version и semantic config; смена только темы не запускает
tag callback. Public mutable LineCache::rebuild сохраняет defensive refresh;
trusted путь ограничен недоступным извне кешем ListingState.

Oracle старого полного хэша сохранен для классов эквивалентности (численные
значения не являются API). Проверены role/class/color/kind/dim, span boundaries,
empty sentinel, Source version 0, сдвиги/resize wrap против свежего кеша.
Счетчик доказывает ноль full content hashes на idle body/sticky/style пути;
same-text semantic hook зависит от index/prev/next/version и остается свежим.
Root UI проверяет actual colors/underline/tag/theme и Arc reuse длинного текста.
Ревью root/listing_reviewer без остаточных блокеров; найденный stale zero-key
body/tag переход к пустоте исправлен и проверен. Первый UI fixture не оставлял
места тегу после длинного текста: для tag-stage используется короткий текст.
Clippy manual_hash_one устранен hash_one, без allow.

Полный pkg gate all/default/no tests/doctests/all-target Clippy -D warnings,
strict doc/fmt/diff прошел. 117 unit + 81 UI + 2 doc all; 111 + 79 + 2
default/no. Target 1.19 GiB + probe 1.23 GiB. Выигрыш frame latency пока
provisional до interleaved T25; семантический revision не заменен render hash.

### T20 — пилот same-index certificates и scratch reuse

Optional row_revision (default None, forwarding &S) допускает reuse лишь по
прежнему индексу с equal Some revision и equal Option<LineId>. Контракт покрывает
всю Line и зависимости metadata/permission, не только code. Config/unknown/drift
дают conservative fallback. Advance идет до geometry/probe, dirty slot недоступен
через get/slot; cursor/selection/editor remap сохранен, hint/tag invalidation
консервативный. Sticky по-прежнему использует global version: широкая damage API
не добавлена. Scalar span memo(version,index,layout,width) не держит невидимую Line;
reset удаляет memo. Selection remap переиспользует Vec через mem::take.

Oracle: 49/50 кешированных строк сохранены при одном metadata-only изменении
и skipped versions, против полной пересборки при None. Проверены shift/insert/delete,
LineId Some↔None/different Some, count shrink, callback drift, config/reset,
семантические revisions и memo keys. Actual UI trace (позиции, тексты, sections),
полные Line/Code/tags совпадают с full fallback; changed neighbor tags и рост
wrapped comment свежие в том же кадре. Snap carry: 20 idle frames не строят raw
offscreen row, width change делает fresh probe. Root + listing_reviewer закрыли
review; scoped builder завершает Drop до чтения probe Line.

Release pilot — две стратегии в одной optimized thin-LTO сборке, отдельные
Rig/Context 1200×700, Source 1000 строк, warm5, 61 AB/BA frames, одна row12
metadata change/global+7, fixtures с 8/512 дополнительными Unicode characters.
Три корректных запуска (.git/listing-t20-release-pilot-{3,4,5}.log):

| Unicode suffix | full median, µs | opt-in median, µs | full p95, µs | opt-in p95, µs |
|---|---|---|---|---|
| 8 | 93.4–119.7 | 51.3–64.7 | 126.8–177.2 | 90.0–103.9 |
| 512 | 176.5–205.9 | 93.2–111.1 | 304.0–336.3 | 209.5–243.8 |

Build totals включают initial warm: 2356 full против 99 opt-in; измеряемые
updates — 2318 против 61, то есть 38→1 callback/кадр. Выбран opt-in certificate
с default fallback: paired median улучшился ~44–49%, выше межзапускового шума
этого workload. Не обещается такой выигрыш для любого Source, GPU/OS либо для
полной смены всех rows; если revisions дорогие/нечестные, opt-in следует отключить.

Первые logs1/2 исключены: один shared Context создавал взаимное вытеснение
font layout cache. Проверено по local epaint0.36.2 GalleyCache last_used/flush:
painting retained Arc не является layout lookup. После разделения Context
сравнение и независимое ревью стенда прошли; первоначальные большие цифры не
используются. Нативные ОС/GPU и производственные Source не измерены.

Повторная pkg матрица выявила старый T16 semantic-copy тест, ожидавший CopyText
в первом кадре при cooperative wall-clock slice. 8 прежних semantic tests теперь
используют существующий Rig.copy_frame до terminal CopyText, максимум128
continuation frames; failed/inactive job отказан явно. Budget/cancel/one-shot
тесты остаются покадровыми; финальный continuation также проверяется.

Итоговый gate t20-final3 после всех доисправлений: all/default/no
tests/doctests/all-target Clippy -D warnings, strict doc/fmt/diff passed.
122 unit + 83 UI + 2 doc all; 116 + 81 + 2 default/no; один ignored
release pilot явно выполнен трижды на корректном стенде. Target 1.68 GiB +
probe 1.23 GiB. Фоновая нагрузка хоста не исключена; AB/BA уменьшает дрейф,
но p95 не является обещанием latency на ненагруженной машине.

### T21 — exact packing, адаптивный поиск и чистый кеш

Oracle — буквальный прежний stable sort (span, lo) и first-fit по всем
занятым интервалам. Inclusive endpoints, направление, source-order ties,
max_lanes 0/255/MAX и принудительное переполнение последней дорожки сохранены.
Проверены randomized/структурированные наборы, reuse, границы 511/512/513,
forced promotion и скрытый длинный интервал overflow. Union объединяет
пересечения без арифметики hi+1; текущая стрелка после promotion ищется с lane0.

Рассмотрены три кандидата. Чистый BTree отклонен: mixed8k 590→990 µs,
dense8k 79→273 µs, хотя disjoint8k 13.8→1.6 ms. Первый budgeted hybrid
также отклонен: dense8k 116.7→167.3 µs и disjoint256/512 замедлялись.
Финальный путь оставляет literal linear до 512, первым конфликтом отсекает
плотные lanes без счетчика; хвосты ограничены budget32N. До promotion
не более (L+33)N сравнений, L≤255, затем union lookup O(L*N*log N).
Очистка узлов от предыдущего большого вызова зависит от прежнего peak,
а не только от текущего N. Scratch сохраняет peak capacity.

Два финальных release запуска одной сборки, warm scratch, 7 AB/BA batches,
equality вне таймера: disjoint8k old 14.0/33.6 ms против 1.82/3.46 ms;
unordered8k 14.8/31.3 против 2.39/4.05 ms; dense8k 87/217 против 82/173 µs.
Во втором, менее шумном запуске mixed8k 719→729 µs, mixed512 19.2→20.0 µs,
mixed64 1.918→2.020 µs, mixed8 109→117 ns. Малый overhead не скрывается:
это выбор ограниченного worst-case и кеша widget, не универсального ускорения.
Logs .git/listing-t21-packing-final-{1,2}.log. Cold API/full frame/GPU этим
microbenchmark не измерены; предыдущие отвергнутые runs не смешаны с финалом.

Widget кеширует только ordered endpoints + normalized lane limit. Kind,
direction, viewport и Source version не входят в чистую packing функцию:
Source arrows запрашиваются каждый кадр, geometry/color обновляются. UI
проверяет реальные strokes/reversal/scroll и счетчик запросов. Независимое
ревью listing_reviewer и root: блокеров нет; retention/cleanup оговорены.

Pkg gate t21-final all/default/no tests/doctests/all-target Clippy -D warnings,
strict doc/fmt/diff passed: 128 unit + 84 UI + 2 doc all; 122 + 82 + 2
default/no. Ignored release packing выполнен дважды; T20 pilot ранее выполнен.
Clippy в benchmark guard исправлен runtime black_box, без allow. Target
1.69 GiB + probe1.23 GiB, ниже 35 GiB.

### T22 — состояния и принадлежность асинхронного ответа

Oracle зафиксирован до реализации: синхронный empty ≠ Pending; Ready empty
обеих секций authoritative, Legacy сохраняет прежний token fallback.
Ответ допустим только текущему Loading request своего документа/pane,
адреса, поколения и coherent source version; close/reset/ABA/duplicate
должны отказать явно. Idle не вызывает data hooks и не повторяет запрос.

Простая проверка addr/version/generation отвергнута по cross-pane сценарию:
два State дают одинаковые численные triples первого запроса. Derived решение
использует private Arc allocation scope + checked local generation. Старый
token удерживает allocation, reset создает новую; никакой unsafe/глобальный
Atomic/dependency не нужен. Public XrefPopup literal совместим; sidecar private,
same-address direct replacement за пределами managed contract документирован.
Ready/Error/close/Stale отзывают token, full reply moves обе vectors.

Sourceavailability проверяется только open/Refresh. Pending emits tokenVec,
не data hooks; Ready явно пуст; Legacy compatibility сохранена. Version
drift после hooks дает Stale, не mixed Ready. Invalidator до раннего return
widget. Explicit Refresh и stable Area/ScrollArea IDs удерживают положение;
Loading/Error/Stale не выдают placeholder «никто» за готовый ответ.

Root review выявил refresh→begin→empty content, который мог сбросить deep
scroll до worker reply. Решение доисправлено in-place: прежние vectors
остаются явно Loading, затем заменяются authoritative reply. Реальное колесо,
same-address reply и уменьшение списка проверяются UI, не только Area position.
Native worker/network delivery не тестировались; consumer хранит original
token и вызывает repaint, coherent publication остается обязанностью Source.

Root + listing_reviewer ревью закрыто после in-place fix. Дополнительный
version hook теперь вызывается только при managed sidecar: не меняет legacy
кадр без панели. UI scroll oracle исключает duplicate hover tooltip через
unique labels, но сохраняет end999/not0 и shrink3 проверки. Gate t22-final:
all/default/no tests/doctests/all-target Clippy -D warnings, strict doc/fmt/diff
passed; all 135 unit + 87 UI + 2 doc, default/no 129 + 85 + 2; прежние два
release pilots ignored в обычной матрице и выполнены отдельно ранее.
Targets 1.69 + 1.23 GiB.

### T23 — консервативный Unicode lexer и register catalog

Oracle до кандидата: исходный text восстанавливается, control characters
имеют прежнюю builder sanitization; resolver получает цельное имя,
quoted content не имеет register/number/link semantics. Existing ASCII
fixture сохраняет прежние классы. UTF8 generated atoms задают resolver
queue независимо от scanner; arbitrary UTF8 включает escapes/unclosed quote.

Выбран char_indices state machine без Unicode dependency/нормализации:
Unicode whitespace разделяет runs; combining/ZWJ/decorated identifiers целые.
Quotes single/double, backslash/doubling и dangling escape сохраняют slices.
XID/category parser отклонен: новый grammar contract и dependency не нужны
для сохранения неизвестных имен, combining без полного identifier parsing
рискует стать ложным фрагментом регистра. Неоднозначный run получает resolver
или Plain; полный assembler parser и downstream detector grammar не заявлены.

Catalog проверяется по полному ASCII name: GPR, segments, SIMD0..31,
mm/st/k0..7 и barestTOS. Canonical suffix исключает empty/leadingzero/
Unicode digits/overflow/trailing decoration. Ревью root/listing_reviewer
выявило потерю прежнего barest; исправлено отдельным exact alias, valid
case oracle обновлен. Невалидные st8/st01/st999 остаются resolver.
6 новых unit проверяют reconstruction/resolver/quotes/catalog boundaries,
включая 160 generated atom cases и arbitrary sanitized UTF8. Расширение
APX/control/tile не заявлено; false register на них консервативно исключен.

Ревью после barest fix закрыто, gate t23 all/default/no tests/doctests/
all-target Clippy -D warnings и strict doc/fmt/diff passed. All141 unit +
87 UI +2doc; default/no129 +85 +2. Target1.69 +probe1.23 GiB.


### T24 — локальная тема, ограниченные аннотации и semantic output

Oracle: popup использует локальные роли без изменения глобального Style;
палитра picker совпадает с фактически примененным цветом. Label-only edit
сохраняет исходный цвет даже после смены темы, явный выбор меняет его.
Длинный preview не перекрывает code, исходный текст доступен без потери;
readonly a11y ограничен видимыми строками и не повторяет sticky header.

Derived вариант: использовать уже готовые cache rows для a11y и свободный
хвост actual galley для аннотаций. Полное accessibility дерево миллиона строк
и новые Source/layout callbacks внутри Context lock отвергнуты. Ручное
отдельное дерево действий не требуется для readonly contract: Role Label,
value/bounds, listing Id + index; text строится только при включенном AccessKit.
Max1024 Unicode chars, metadata64; clipped partially visible wrap дает один node.
Нативная Windows доставка и screen reader actions этим gate не доказываются.

Пилюли/теги имеют singleline preview256+ellipsis, control→space; оригинал
хранится и раскрывается по hover. Width входит в galley key; нет места —
полоса метки/гаттер сохраняют доступ. Ревью обнаружило повтор pill A/B/A,
потерю скрытого tag и недостаточный AA soft ink на gray120: исправлены
HashSet адресов, gutter fallback и readable_on по реальной alpha композиции
фонов. AA гарантируется только при opaque theme.bg, внешний transparent host
неизвестен. Wrap сам по себе не означает отсутствие свободного хвоста:
fixture исправлен на actual galley +16px и clip oracle, без запрета валидной pill.

Popup/context/progress используют scoped Style, новые close/error/mark_palette;
theme-kit close/error→danger, категориальная палитра остается preset.
Apply фиксирует цвет один раз для всех порций. Managed provenance хранит
исходные color/index; explicit swatch и raw public index change, включая
5→usizeMAX до clamp, выбирают текущую палитру. Same-value direct assignment
неотличимо от отсутствия изменения; граница документирована в MIGRATION.

Root/marks_boundary независимое ревью, доисправления выше; config agent
проверил docs и source. UI Area warm-up поправлен по реальному fade-in,
PLACEHOLDER text учитывает TextShape fallback; expected colors не ослаблены.
Targeted6 a11y +5 theme +3 annotation tests пройдены до последнего raw-index fix.
Полная трехрежимная проверка и закрытие ревью записываются ниже после выполнения.


Дополнительное ревью T24 выявило sticky-covered строку, занимавшую dedup slot
до фактического рисования pill. Body rows теперь отсечены rows_rect; адрес
добавляется только после положительного painted pill rect. Wrapped continuation
также не подавляет нижний повтор, если первая visual-row закрыта header.
Регрессия использует документ больше viewport и проверяет фактический scroll,
а не задаёт неработающую позицию в коротком документе.
Manual token/annotation tooltips тоже получают локальные Frame/Style до show;
Title/Text/Dim/Warning и полный оригинал проверяются на контрастной host theme.
Старый navigation panel oracle отделяет text clip фактической Area от body pills:
предел24, sanitization/scroll/actions сохранены. Clippy single_range_in_vec_init
устранён использованием replace_range, без allow и без перечисления индексов.


Финальное независимое ревью T24 после raw-index/sticky/tooltip доисправлений
закрыто (root, marks_boundary, listing_reviewer). Gate t24-closed passed:
listing + theme-kit all/default/no tests/doctests/all-target Clippy -D warnings,
strict all-feature rustdoc -D warnings, fmt/diff. Listing all144 unit +91 basic
+6 a11y +6 theme +2doc; default/no132 +89 +6 +6 +2. Два release pilots ignored
в этой матрице, выполнены отдельно в T20/T21. Theme-kit all31unit/4doc,
default/no14unit/2doc. Targets2.85 +probe1.23 GiB.


### T25 — согласованный контракт, итоговая проверка и измерения

README, root docs/LISTING-SPEC и Source/Builder/types rustdoc сверены с
физическим API. filled_count означает все valid slots, не новые builds.
Полный текст source не ограничивается display caps; row_revision opt-in
должен удостоверять same-index Line/metadata/permissions между любыми
версиями, default None остается полным rebuild. Новые events/API не означают
автоматическую адаптацию VectRE. Независимое docs ревью marks_boundary/root
закрыто после уточнения Legacy fallback и одноразового выбора цвета Apply.

Probe фиксирует прежние 900×500/1m/5 warm/51 samples с rotating order,
median/p95; старый executable сохранен неизменным. Новая Copy50k метрика
измеряет dispatch, max отдельного Rig кадра, TOTAL до единственного CopyText,
число кадров и полный payload. Независимый oracle проверяет все2399999bytes:
hex address +27spaces +call    target и49999newlines. Публикация одноразовая.
Same-version document replacement маркирован without-reset и отдельно проверен
после reset_document; старый defect не выдается за нарушение нового контракта.
Root/config agent review probe закрыто; panic hook восстановлен после двух
ожидаемых overflow catches, ошибки полной проверки имеют видимый diagnostic.

Первый полный scripts/check.sh был остановлен на egui-prof/tests/symbols:
настройка root debug=0 не генерировала локальную PDB информацию, необходимую
тестам имен/исходных строк. Это ошибка окружения проверки, не пропущенный gate.
Проверка повторяется полностью с прежними debug0/incremental0/jobs4 для других
packages и package overrides egui-prof debug2 в dev/test. Целевой symbols run:
10/10 passed. Временный .git/listing-symbols-profile.toml, абсолютный config
передается всем Cargo командам через exported bash function; wrapper выполняет
тот же bash scripts/check.sh без CHECK_EXCLUDE. Конфигурация независимо проверена
marks_boundary; test assertions/overflow checks и все feature modes сохранены.

Второй полный прогон прошел все all-feature tests/doctests и три Clippy режима,
но default остановился на старом `mark_via_m_and_enter`: тест требовал окончания
Gather в том же кадре, хотя cooperative deadline разрешает продолжение.
Production budget не ослаблялся. Тест теперь принудительно использует одну строку
на кадр, однократно посылает M/Enter и ограниченно продолжает пустыми кадрами.
Независимый oracle требует точные три адреса, три одиночных Apply batches,
один Gather Completed и один Apply Completed, отсутствие writes при Gather
и повторных событий в idle/focus кадре. Ревью marks_boundary/root закрыто после
добавления проверки ранее проигнорированного focus кадра и Gather kind.
Целевые all/default/no-default проверки прошли; окончательная версия также
проверяется полным gate ниже. Отдельный release probe и его Clippy -D warnings passed.

### T25 — парные release-измерения

Windows x64, Intel Core i7-11700 (8 cores/16 threads, 2.5 GHz), RAM64 GiB,
Rust1.99.0, egui0.36.2. Сохраненный baseline executable из исходного аудита:
SHA256 `E6C15AA607C41D7024628BDAA80266513F1345ABC4497CE9D7426A49120958CC`;
финальный probe: `C7FE34A03BAD67AA7B3E3896937CA8781FD556EAFB7BB2FA56702300E82B3B57`.
Baseline hash совпал до/после; три пары запускались old/new, new/old, old/new,
без параллельного Cargo. Logs: `.git/listing-audit-interleaved-{before,after}-{1,2,3}.log`.
Кадровые сценарии: прежние900×500, миллион строк,5warm-up,51rotating frame samples;
copy использует прежний viewport900×300 и источник100000строк.
таблица показывает диапазон трех run medians и sample p95, не доверительный интервал.
Это end-to-end сравнение разных версий; same-binary kernel pilots T20/T21
описаны отдельно. Независимый пересчет config_validation_review/root совпал.

| Сценарий | Median до → после, µs | Sample p95 до → после, µs | Вывод |
|---|---|---|---|
| Static | 11–12 → 10 | 22–26 → 11–23 | Существенное ускорение не установлено |
| Version, без opt-in revisions | 26–27 → 27–28 | 40–60 → 30–66 | Median немного выше, p95 смешанный |
| Sticky | 10–11 → 10 | 16–26 → 10–25 | Существенное ускорение не установлено |
| Knowledge | 9 → 9 | 13–14 → 9–25 | Median одинаковый, p95 смешанный |
| 1000 маркеров | 1866–1903 → 56 | 2245–2396 → 71–118 | Парное ускорение median33.3–34.0× |

Микросекундное округление и системная нагрузка особенно значимы для коротких
кадров. Исторические baseline68µs из аудита не смешиваются с этими парами;
универсальное ускорение обычного листинга не заявляется. GPU/tessellation,
нативная event loop, screen reader и пользовательская задержка в эти таймеры не входят.

Packing disjoint intervals, median до → после:1000 —173→143–145µs;
2000 —670–701→304–316µs;4000 —2673–2840→640–667µs;
8000 —11084–11344→1369–1406µs (парное8.06–8.10×).
Same-binary T21 pilot отдельно подтверждает adversarial/unordered gains и
небольшую цену mixed/small inputs; ускорения любого распределения не обещаем.
Дерево выделяет память, scratch хранит peak capacity. T20 opt-in row revisions
в своем same-binary пилоте уменьшили builds38→1 и median44–49%; текущий
реальный VectRE не предоставляет этот сертификат, поэтому такой выигрыш ему не приписывается.

Copy50k до:9.288–10.504ms одним кадром. После: dispatch=max observed frame
0.460–0.539ms, total18.495–19.731ms elapsed до публикации за196 headless кадров.
Парное сокращение максимального кадра18.25–21.05× ценой увеличения total1.76–2.09×.
Это обмен throughput на отзывчивость, не общий выигрыш скорости экспорта.
Instant измеряет elapsed (включая preemption), не process CPU time.
Таймер total захватывает continuously driven Rig, не реальную wall latency
при host scheduling. Full independent oracle проверил все2399999bytes,
49999newlines, каждый адрес/полный текст и одноразовый CopyText; результат не усечен.
Source callback по-прежнему не прерывается: медленное build_line одного огромного
ряда может превысить cooperative budget и требует изменения самого источника.

### T25 — проверка реального потребителя

`cargo check --manifest-path ../VectRE/Cargo.toml -p vect-ui --all-targets --locked
--target-dir D:/GitHub/Rust_Projects/egui-custom-mods/target` passed на Rust1.99.0,
без warnings (log `.git/listing-t25-consumer.log`). Проверялись реальные path deps,
test/example targets, Legacy Source implementations, theme bridge и существующие
popup/config literals. VectRE код, manifest, lockfile и посторонние документы
этой работой не изменялись. Это compile compatibility, не запуск/тесты всего приложения.

Физическое чтение `listing_pane::on_listing_frame` и `app/tool_windows::on_c_frame`
подтверждает: новые `bulk_completed`, `mark_changed`, `edit_interrupted` пока
не подключены к app persistence/recovery; адаптеры не предоставляют LineId/
row_revision. Новые возможности не считаются автоматически внедренными.
Особенно важно отдельно подключить сохранение marks и возврат interrupted draft
в VectRE перед обещанием end-to-end persistence/recovery пользователю приложения.
Legacy xrefs по-прежнему поддерживаются; managed request tokens — opt-in.
Декларируемый rust-version потребителя1.98 ниже нового floor path deps1.99;
проверенный toolchain stable сейчас1.99. Согласование app floor — отдельная задача
потребителя, не замена чужого manifest в рамках модернизации библиотеки.

### T25 — окончательная приемка, 7 октября 2026

Полный `bash scripts/check.sh` завершился `==> OK`, exit0, без исключения
packages, с package debug2 exception для egui-prof, описанным выше.
Log: `.git/listing-t25-workspace-final3.log`. Пройдены:

- Workspace rustfmt; Clippy all-targets -D warnings all/default/no-default.
- Workspace tests/doctests all/default/no-default: соответственно1597/1520/1514
  успешных исполнений,0failures. Это повторные исполнения между режимами,
  не число уникальных тестов. Штатно ignored25/24/24; их нельзя считать исполненными.
- Listing all144unit +91basic +6a11y +6theme +2doc; default/no132 +89 +6 +6 +2.
  Два listing release pilots ignored в обычной матрице выполнены отдельно T20/T21.
  Исправленный mark_via_m_and_enter прошел во всех трех workspace режимах.
- Strict workspace rustdoc all-features `RUSTDOCFLAGS=-D warnings`.
- Theme-kit no-default base и16отдельных feature configurations.
- egui-window с egui/persistence, затем serde+egui/persistence.
- Standalone probe rustfmt check и Clippy -D warnings; paired release oracle;
  locked реальный vect-ui all-targets check, указанные выше.

Независимое review каждой задачи и доисправления записаны в журнале.
T25 docs/probe/numerical review: root, listing_reviewer, config_validation_review,
marks_boundary; все замечания закрыты. Скрипт условно запускает cargo-deny,
только если он установлен; в этом окружении дополнительного deny stage не было.
Native host lifecycle tests реально исполнены в workspace, но ручная native
проверка именно листинга ими не заменяется.

После завершения всех root Cargo sessions и подтверждения отсутствия agent
writers выполнен cargo clean двух собственных targets по проверенным абсолютным
путям. Перед clean: основной18.030GiB, probe1.355GiB, суммарно19.385GiB<35.
После clean оба target directory отсутствуют, build artifacts0bytes.
Исторический baseline executable и диагностические logs вне target сохранены.
Foreign config/feedback/memory и VectRE edits не включаются в коммит задачи.

## Итоговая оценка и границы решения

Оценки ниже — инженерное суждение по воспроизведенным регрессиям, review,
измерениям и контрактам; не процент покрытия, не доказательство отсутствия всех
дефектов и не усредненный балл. Исходный аудит остается историческим документом.

| Область | До → после /10 | Основание и оставшаяся граница |
|---|---|---|
| Архитектура | 8 → 8 | Source/viewport/shared Rig сохранены; публичный state по-прежнему сложен |
| Корректность | 5.5 → 8.5 | Адреса, permissions, selection union, wrap, editor identity проверяются oracle; identity зависит от честного Source |
| Надежность | 5 → 8.5 | Конфиг нормализуется, draft/conflict/reset и terminal outcomes явные; callback источника не изолирован |
| Производительность | 6 → 8 | Большие панели/packing и порционные команды улучшены по замерам; обычный кадр без доказанного общего ускорения |
| API и интеграция | 6 → 8 | Совместимые fallback и явные wake/revision/xrefs/bulk/edit контракты; потребителю требуется внедрить новые события |
| Тестирование | 7 → 8.5 | Adversarial/numeric/Unicode/oracle/headless regression coverage; native multi-DPI/screen-reader QA остается |
| Документация | 5.5 → 8.5 | README/spec/rustdoc/MIGRATION согласованы; resource limits и throughput tradeoff обозначены |

Все24 находки аудита получили реализацию либо явно ограниченный новый контракт
с регрессией и ревью в T01–T25. Неизмененная архитектура выдержала пилот identity
и variable-height scrolling, поэтому оснований для полной переписи не появилось.
Оптимизации используют свойства задачи: интервалы вместо enumeration выделения,
reuse неизменных данных, математический cache arrows, visible-only panels,
разделение работы по времени для bulk, scoped identity для async reply.
Полные модели retained как test oracles, консервативные fallback — в production;
неизмеренный unsafe и новый crate-wide allow не добавлялись.

Вывод требует пересмотра при нарушении exact oracle или валидного опубликованного
контракта на реальном Source. Первое наблюдение о неверном edit target,
пропущенном bulk адресе либо stale row при корректном row_revision опровергнет
приемку соответствующего решения; скорость не компенсирует эту ошибку.
Caps являются инженерной политикой: легитимный сценарий выше пределов требует
отдельного пересмотра, измерения и теста. Выигрыш revisions не существует без
честного полного same-index сертификата; низкая задержка bulk не гарантируется
для одного блокирующего/огромного callback. Same-version document replacement
требует reset_document, managed async требует publish-then-wake.

Не проверены вручную listing demo/native focus recovery/multi-DPI/Windows
screen-reader delivery. Workspace host lifecycle tests и headless AccessKit
не заменяют эти проверки. Transparent host AA требует проверки фона приложения.
Read-only Label nodes не обещают keyboard/screen-reader actions. Worker xrefs
должен соблюдать токен и wake; app persistence/recovery остается ответственностью
VectRE. Эти границы не выдаются за закрытые end-to-end задачи приложения.

Also: Source/пустые и измененные строки/большие выборки/конфликт draft/Legacy и managed xrefs — served;
egui-graph/theme-kit и compile compatibility VectRE — served;
native screen-reader delivery, transparent-host AA и автоматическая миграция app persistence — refused как непроверенные |
Frame change: поэтапная модернизация с oracle, bounded work и совместимыми fallback — kept;
полная перепись и обещание универсального ускорения — отвергнуты по результатам пилотов и парных замеров.
