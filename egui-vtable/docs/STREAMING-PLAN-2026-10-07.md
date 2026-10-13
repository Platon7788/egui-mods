# Прямое потоковое отображение: решение и план доработки

Реализованный выбор — единый индексный источник таблицы, safe RingBuffer
на VecDeque, отдельные identity источника и последовательный диапазон строк,
пакетные изменения между кадрами и инкрементальный FIFO view. Это использует
локальность FIFO: при переполнении исчезает префикс и появляется хвост;
сохранившиеся объекты не меняют identity, хотя логические индексы сдвигаются.
Выбор проверен пилотом S02/S03 и парными S08 в опубликованных доменах;
универсального выигрыша над всеми adapters нет. Нельзя обещать O(1) полную обработку кадра под сортировкой,
массовым выделением или изменившимся фильтром.

## Проверенные исходники и границы текущей реализации

Исходный аудит обнаружил slice-only renderer и отсутствие retention policy
дерева. В этой сессии добавлены `TableSource`, `StreamSource`, sequence FIFO
view, `StreamQueue` и opt-in `TreeRetention`. Safe RingBuffer остаётся на
VecDeque. Пилот, парные замеры и финальный correctness/consumer gate завершены;
поставка отражена в checks.delivery.

Dear-imgui table имеет ring и slice/lookup пути, дерево — generational arena
с opt-in root-subtree retention. Наша арена тоже generational. MaybeUninit
принадлежит reference; unsafe rewrite нашего хранения не обоснован.

## Эталон качества до сравнения вариантов

Oracle — простая Vec-модель с явным удалением префикса и полным пересчётом
view. Она медленная, но проверяет порядок строк, identity, фильтр, сортировку,
маску, выделение, курсор, anchor, pending scroll, editor и canonical copy.
Дерево сравнивается с простой моделью parent/children и живых stable IDs.
Перформанс оценивается только после совпадения с oracle.

Обязательные инварианты:

- Источник неизменен на время вызова UI. `len/get` и revisions принадлежат
  одному snapshot; UI не держит mutex очереди producer во время paint/copy.
- Stable identity = source-instance + sequence/key. Индекс, физический slot
  или адрес памяти не идентифицирует строку. Sequence overflow не wrap:
  явная новая эпоха/reset с восстановлением черновика.
- Нельзя применять commit к вытесненной/заменённой строке. Draft сохраняется
  с причиной; одна операция не перезаписывает уже ожидающий recovery.
- Один batch применяется ровно один раз, включая remap selection/cursor/
  editor/scroll/drag/mask. Потерянная либо повторная delta вызывает явный
  проверяемый rebuild/reset, а не тихий неверный fast-path.
- Пустой источник, known-zero capacity policy, rejected oversized capacity,
  dropped producer items, hidden/evicted rows и pending update различаются.
- В steady unsorted/unfiltered path работа render зависит от visible cells,
  не от retained N; нет сбора N строк, clones R или make_contiguous в кадре.
- После append/eviction filter callbacks касаются только нового хвоста при
  неизменных filter/context/маске; physical compaction выполняется редко
  с амортизированным учётом, а не перед каждым кадром.
- Все queue/storage limits конечны и явны. Отказ/overflow наблюдаем через
  отчёт; синхронные row callbacks должны ограничиваться самим потребителем.
- Idle не просит repaint; приход batch будит UI без mouse events. Wake
  не теряется между drain и переходом event loop к ожиданию.

Inputs: пусто, capacity=1, границы wrap, 100k/1M retained rows; короткий/
длинный Unicode и дорогие callbacks; append без/с eviction; burst больше
capacity; sorted/filtered/row-mask; sparse и Ctrl+A selection; активный edit,
hidden anchor, frozen DnD; focus/unfocused; context update; source replacement;
пропущенные/повторные/неупорядоченные deltas и overflow sequence.

Нижняя граница: новый фильтр требует Ω(N) проверки произвольного matches;
отрисовка V видимых ячеек требует Ω(V); экспорт B байт требует Ω(B).
Общая произвольная compare сортировка не становится O(1) из-за кольца.
Числа packet/sec, FPS и p95 не назначаются победителю до измерений.

## Кандидаты: одинаковые gates, затем ресурсы и стоимость поддержки

| Вариант | Корректность и границы | Решение до измерений |
|---|---|---|
| Собирать Vec из ring на кадр | Может быть корректен; O(N) копирования/аллокаций | Только oracle, production hot path отвергнут по требованию отсутствия полной материализации |
| make_contiguous/as_slice | Без clones возможен, но wrap требует O(N) движения; у текущего RingBuffer API нет такого slice | Не hot path; сравнить как экспериментальный baseline при редком wrap |
| Отдельный renderer ring/lookup рядом со slice | Может пройти gates, но дублирует editor/copy/selection/geometry | Runner-up: узкий адаптер допустим; отдельная копия движка не выбрана |
| Общий TableSource len/get + slice/ring adapters | Заимствованное чтение, одна логика UI; revision/delta контракт обязателен | Предварительно выбран |
| Переписать ring на MaybeUninit/unsafe | Теоретически уменьшает get overhead; добавляет Drop/panic/ZST/aliasing риск | Отложен; принять только при воспроизводимом преимуществе сверх шума и доказанных safety invariants |
| Producer-prepared snapshot/view | Снимает дорогое preprocessing с UI; snapshots и cancellation имеют стоимость | Hybrid для сложной сортировки/дорогого фильтра; не требуется для простого FIFO |

Лучший аргумент за runner-up: trait abstraction может разрастись и увеличить
монорморфизацию/compile time. Поэтому сначала минимальный прототип с одним
borrowed `get(index)` и существующими traits строк, без object-safe engine и
без shared generic table/tree orchestration. Проверяется binary size и обычный
slice путь. Если generic slice заметно хуже сверх control noise или API
не может обеспечить snapshot consistency, выбор пересматривается.

## Проектируемый контракт

Новый источник не хранит второй набор строк. Sketch: associated Row,
`len`, `get(index)->Option<&Row>`, source identity и snapshot revision.
Slice API остаётся thin adapter и сохраняет действующие вызовы. Результат get
за пределами должен быть None; исчезновение допустимого индекса внутри
immutable snapshot — нарушение dense-контракта; iterator диагностирует panic.
Это не допустимое изменение данных между двумя get и не повод коммитить draft.
Точная сигнатура выбирается пилотом, а не фиксируется без компиляции.

Отдельно: content/filter revision, structural identity epoch и FIFO window
`[first_sequence, next_sequence)`; append-only не означает arbitrary reorder.
Один consolidated batch описывает append count, prefix eviction count,
source epoch, before/after window/revision и причину reset. Consumer не
вызывает shift-by-one K раз за большой burst. Старый manual eviction API
сохраняется, но адаптер явно исключает двойное применение отчёта.

Identity view хранится O(1). Filter-only FIFO view хранит sequence IDs в
упорядоченном окне с head cursor/редкой compaction; ушедший префикс удаляется
без переписывания всех retained logical indices. Public source-index APIs
переводятся через актуальное окно, не меняют молча семантику. Legacy row mask
после prefix eviction fail-closed до свежего set_row_mask; для streaming требуется sequence-keyed mask либо
явный remap/rebuild. Нельзя выдавать slot маску за stable row identity.

Sorted view сначала использует безопасный checked rebuild. Incremental
insertion/external index — отдельный кандидат после измерений реального
compare. Context/filter change явно invalidates всё нужное; stale callback
результаты запрещены. Background worker optional: immutable snapshots,
generation cancellation, latest-only publish; без request_repaint spin.

Producer queue — opt-in consumer integration: bounded transport, drain по
count budget (callback time ограничивает caller), coalesced wake, повторное scheduling пока очередь непуста.
Transport overflow имеет политику/счётчик и не равен retention eviction.
Кольцо не становится межпоточным lock-free объектом от наличия TableSource.

Для дерева — separate opt-in retention policy целых root subtrees, quota
по live nodes, атомарное admission subtree и отчёт removed stable NodeIds.
По умолчанию ничего не вытесняется. Нельзя удалять произвольный slot FIFO,
оставляя dangling parent/child links. Protected/edited roots, oversized
subtree, decreasing cap и lazy loaders имеют явные отказ/preview правила;
планирование жертв до mutation и lossless editor interruption обязательны.

## Последовательные задачи доработки

Пользователь включил этот этап в текущую сессию модернизации. Пункты ниже
выполняются до финального gate/clean/commit/push; ещё не выполненные пункты
не входят в заявления о прошедших production тестах.
После каждого пункта — отдельный review и исправления перед следующим.

- [x] S01. Зафиксировать модель/source/delta semantics и oracle сценарии;
  counts/лимиты, compatibility и диагностические события. RED тесты wrap,
  stale edit, duplicate delta, hidden selected, source replacement.
- [x] S02. Минимальный общий borrowed TableSource + slice adapter. Провести
  весь существующий UI suite и compile consumer; доказать отсутствие clones.
- [x] S03. Safe RingBuffer adapter с sequence/epoch и batch append/eviction.
  Randomized differential tests против Vec oracle, panic-Drop/ZST/overflow.
- [x] S04. Атомарное применение batch ко всем UI intents и recovery; compressed
  selection, frozen drag provenance, follow-tail и scroll anchor tests.
- [x] S05. Filter FIFO window + редкая compaction; masks/context invalidation,
  checked sorted fallback; callback counters исключают скрытые O(N) idle/wrap.
- [x] S06. Ограниченный ingestion/wake пример: unfocused producer, queue burst,
  no mouse, потерянное пробуждение, overload refusal и спокойный idle.
- [x] S07. Optional tree root-subtree retention policy с admission/report и
  reference-model tests, lazy/collapse/editor/selection/cache согласованностью.
- [x] S08. Парные release end-to-end замеры против slice и materialized oracle:
  push+drain+delta+view+UI, capacity100k/1M, rates100k/500k/1M items/s как
  предложенные нагрузки (не обещанный результат). CPU, batch p50/p95/p99,
  allocation traffic, retained heap, queue lag, lost items, worst-case frame;
  cold/steady, focus/unfocused, filtered/sorted, edit, burst. Warm-up,
  AB/BA, baseline/baseline noise, hashes/lockgraph, no competing compilation.
  Уточнение пользователя: основные single-source stress pilots рабочих 22k
  и 100k metadata rows, плюс 22k полных payload 1/64 KiB, без 100-tab test; paint одной видимой таблицы,
  lazy state catch-up скрытых вкладок. Компактный synthetic payload и виртуальные
  ticks не доказывают native/network throughput. Проверить общий work budget,
  retained bytes/ownership и overload accounting на уровне приложения.
- [x] S09. Зафиксировать measured winner/domain/falsifier, обновить README/
  CHANGELOG/MIGRATION/demo, полный scripts/check.sh без exclusions; target
  ≤35GiB, cargo clean, scoped commit/push. Native consumer QA отдельно.

S08 measurements и полный S09 correctness/consumer gate выполнены.
Данные: [парные сцены](MEASUREMENTS-2026-10-07.md),
[основной packet pilot](SCALE-MEASUREMENTS-2026-10-07.md),
checks/delivery *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)*. Native event-loop wake,
реальные capture/parsing и application byte/time budgets проверяет consumer.
Sorted view остаётся полным rebuild, универсального FPS обещания нет.

Also: slice/ring/retention/live producer — учтены; table/editor/copy/selection — сохранены; tree/lazy — отдельная политика; empty/wrap/overflow/hidden/pending — явные состояния | Frame change: общий источник + FIFO delta — предварительно выбран по локальности, пилот и парные результаты сохраняют измеренные выигрыши/регрессии и границы full rebuild
