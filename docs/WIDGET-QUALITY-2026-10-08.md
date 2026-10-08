# Аудит и усиление качества виджетов

Проверены и исправлены egui-dock-lite, egui-graph, egui-modal, egui-host,
egui-mods-core, egui-tabs, egui-hex и Theme, включая четыре пака и theme-kit.
Исходное состояние для сравнений — `ab1c3753ab685509790eb62914cc7d1567c00b7a`.
Rust 1.99.0 и egui 0.36.2 сохранены: эта работа меняет реализацию и контракты,
а не подменяет зависимости экспериментальными версиями.

## Что изменилось

| Модуль | Подтверждённая слабость | Исправление и граница ответственности |
|---|---|---|
| Dock | Потеря владения жестом, неверная финальная позиция, повторные save-сигналы, дорогой обход дерева | Проверка владельца и release-события; сохранение splitter после завершения/отмены; кеш minimum extent; компактный Node; проверяемые лимиты раскладки до передачи панелей |
| Graph | Перенос на сменившуюся модель, устаревшие hints/bounds, неограниченные промежуточные данные и Copy | Замороженная identity/cohort с повторной проверкой разрешений; provenance кешей; ограниченные edge bands и общий dummy-бюджет; корректный полный fallback; атомарный Copy с лимитами |
| Modal | Повторные/модифицированные клавиши, focus и fade, пропущенный repaint при закрытии | Проверка native/UI/modal/popup состояния, точных свежих клавиш, нормализация fade и публикация закрытия |
| Host | Устаревший native metadata при пробуждении, переполнение deadlines, сообщения после shutdown, некорректная активация chrome | Снимок текущего viewport без потери очереди событий; checked deadlines; закрытие очереди под тем же mutex; освобождение payload вне lock; принадлежность ввода и числовые границы |
| Core | Неконечные параметры clipper и устаревшая forward-history | Нормализованный диапазон с независимым оракулом; инвалидация forward после нового push; общий фильтр fake button activation с поддержкой AccessKit |
| Tabs | Удержание отменённого drag, лишние repaint у границы, захват drag стрелок родителем, hover после release | Владение Primary и проверка финального события; repaint только при изменении scroll; собственный drag стрелок; пропуск autoscroll после release; callback-free drain и актуальность font cache |
| Theme | Фиксированный красный Close, неконечный canvas, зависимость UV от DPI, слишком большой PNG upload | Палитра danger для Close во всех соответствующих bridges; проверяемая геометрия и PPP; ограничения PNG до декодирования пикселей; chrome accessibility и безопасная активация |
| Hex | Незаметная потеря черновика при смене source, гонка read/commit, неверный keyboard owner, неограниченный search и unbalanced undo | Черновик с происхождением и явным interruption; проверка версии до commit; focus/layer ownership; конечные search bounds; RAII undo group и безопасная reversed Region |

Все исправления проходили локальное ревью; обнаруженные при повторном ревью
дефекты исправлялись с отдельными регрессиями. Для Host дополнительно проверено,
что явные заглушки вызывают runtime RED, а восстановленные исходники дают GREEN.
Ошибки компиляции и неверные тестовые предусловия не засчитывались как RED реализации.

## API и интеграция

- Dock: `LayoutLimits`, проверяемые операции `try_*`, возврат отклонённых панелей,
  явный `forget_ui_state`. Панели требуют уникальных PanelId; JSON ограничивает
  приложение до serde, пользовательские callbacks не получают временной гарантии.
- Graph: `GraphCopyLimits`, `CopyRejection`, diagnostic fallback и явная
  инвалидация hints для внешних данных GraphView. Raw LayoutInput требует
  согласованных индексов/длин; этот контракт документирован, а не скрыт.
  Лимит экспорта ограничивает узлы и байты результата, не RSS: retained scratch
  и копия clipboard требуют дополнительной памяти. Dummy/index budgets не
  ограничивают исходный прикладной граф и не задают жёсткий layout deadline.
- Tabs: `show_with_shortcut_owner` позволяет приложению определить владельца
  shortcuts. `take_all_items` передаёт владельцев без вызова callbacks.
- Hex: `HexEditDraft`, `DraftReadStatus` и interrupted edits позволяют приложению
  показать и сохранить незавершённый ввод. Cooperative search budget не может
  прервать пользовательский callback посередине.
  Разные источники с одинаковыми len/base/version приложение разделяет
  отдельными HexState или корректным versioning: адрес временной обёртки
  не считается устойчивой identity источника.
- Canvas: `uv_at_scale` учитывает PPP; прежний `uv` сохраняет контракт PPP=1.

Изменения потребителей внутри workspace проверяются общей матрицей. Внешние
VectRE/NxT не изменялись и не объявляются проверенными этой сборкой.

## Проверки

Отдельные проверки пакетов прошли: Dock 51, Graph 156, Tabs 116, Hex 197; совместный Host/Core/Modal — 468; ThemeKit с полными фичами — 49 успешных тестов, включая doctests там, где они присутствуют. Нативные/ручные и performance-пробы, помеченные ignored, не включены в число успешных тестов. После них выполняется общая матрица для проверки единого feature graph.

Полный `bash scripts/check.sh` прошёл без исключений и завершился `OK`:

| Режим тестов | Passed | Failed | Ignored |
|---|---:|---:|---:|
| Все фичи | 1989 | 0 | 28 |
| Стандартные фичи | 1896 | 0 | 27 |
| Без стандартных фич | 1890 | 0 | 27 |

Также прошли fmt, три Clippy с `-D warnings`, rustdoc с `-D warnings`,
каждая фича ThemeKit отдельно, Window с persistence и
`cargo build --workspace --examples`. Ignored — явные ручные/native или
performance-тесты, а не успешно выполненные проверки.

Для ограничения размера артефактов использовались process-only dev/test
debug=0 и `profile.test.package.egui-prof.debug=2` для PDB-оракула,
`CARGO_INCREMENTAL=0`, jobs=2. Зависимости и feature matrix сохранены.
Локальные полные журналы: `.git/dock-lite-audit/final-full-check.log` и
`final-examples.log`; краткое свидетельство — [checks](quality-probes/checks.txt).

## Стоимость кадров

Парные release-пробы выполнены на Intel Core i7-11700 (8 cores/16 threads).
Использованы одинаковые feature/profile настройки и три чередующихся раунда,
без Cargo/rustc/link между контрольными проверками начала и конца каждого
запуска. Медианы трёх p50 ниже приведены для focused-сцен, в микросекундах:

Dock измеряет до Drop FrameOutput, Graph включает его Drop. Сравнение
before/after внутри модуля использует одинаковую границу тайминга.

| Сцена | До | После |
|---|---:|---:|
| Dock, 1 группа, balanced, пустое содержимое | 7.2 | 6.4 |
| Dock, 10 групп, balanced, пустое содержимое | 37.6 | 36.1 |
| Dock, 50 групп, balanced, пустое содержимое | 179.1 | 171.7 |
| Dock, 50 групп, skewed, пустое содержимое | 202.9 | 192.4 |
| Graph, 1 узел | 14.3 | 14.9 |
| Graph, 100 узлов | 137.2 | 134.4 |

По всем 24 сценам Dock локальное изменение p50 — от −0.8% до −11.9%;
idle repaint counter равен нулю до и после. Graph: от −3.1% до +4.2%,
layouts/galleys/число показанных узлов не изменяются. Убедительное ускорение
Graph этими данными **не подтверждается**. P95/P99 меняются в обе стороны;
общего улучшения хвостовых задержек не заявляем. Три раунда на одной машине
не дают универсальной гарантии производительности.

Все 168 строк, включая менее удачные сцены и разброс, сохранены в
[CSV](quality-probes/idle-cost.csv); [метод и идентификаторы executable](quality-probes/METHOD.md).
Замер характеризует построение headless кадра Rig с указанной границей Drop;
GPU presentation, native FPS и RSS не измерялись.
Тяжёлые fallback/copy/search случаи проверены функциональными бюджетными
оракулами; их скорость этим idle-замером не характеризуется.

## Сохранение и артефакты

После всех проверок выполнен `cargo clean`: удалено 20 442 файла, 28.8 GiB.
Контрольный размер перед очисткой — 28.79 GiB, ниже лимита 35 GiB.
Для сборки временно использовался отдельный target на E: через junction;
после очистки junction удалён, workspace `target` на D: — обычный пустой каталог.
Журналы и измеренные executable сохранены отдельно в `.git`.

Код сохранён отдельными логическими коммитами:

| Область | Коммит |
|---|---|
| Core / Modal | d12ccf7 |
| Tabs / Dock | f74626b |
| Graph | ca8c2dd |
| Hex | b34ee4f |
| Host / Theme / согласованный lockfile | fd38a86 |

Изменения `.codex/config.toml`, `.xflow/xflow.toml`,
`docs/VECTRE-FEEDBACK.md` и чужие brain packets сохранены отдельно.
Xflow change оставлен открытым; архивирование выполняет человек.

## Оценка и оставшиеся проверки

Инженерная оценка после исправлений — **8/10** для проверенного headless пути.
Это экспертная оценка покрытия контрактов, сохранности состояния и ограниченности
расходов, а не вычисленный benchmark score. Сильная сторона — независимые оракулы
и отказ без потери владельцев/данных; ограничение — неполное native UX покрытие.

Windows DPI/IME, touch, screen reader, multi-viewport и реальные GPU frame times
ещё требуют интерактивной проверки. Keyboard-only docking — отдельное расширение.
OOM, panic пользовательских callbacks и неограниченные прикладные payloads
не превращаются в гарантии библиотеки. Обнаруженные в этом аудите подтверждённые
дефекты закрыты; утверждения об отсутствии любых возможных дефектов нет.

Подробности: [Dock](../egui-dock-lite/docs/MODERNIZATION-2026-10-08.md),
[Graph](../egui-graph/docs/MODERNIZATION-PLAN-2026-10-08.md),
[Modal](../egui-modal/docs/MODERNIZATION-2026-10-08.md),
[Host](../egui-host/docs/MODERNIZATION-2026-10-08.md),
[Tabs](../egui-tabs/docs/MODERNIZATION-GESTURES-2026-10-08.md),
[Theme](../Theme/egui-theme-kit/docs/MODERNIZATION-2026-10-08.md),
[Hex](../egui-hex/docs/MODERNIZATION-2026-10-08.md).

Also: модели/владельцы, native/UI focus, callbacks, serde, clipboard, palettes,
source revisions и workspace consumers — учтены; native QA и внешние приложения
не объявляются проверенными | Frame change: локальные provenance, bounded work
и ownership сохранены по оракулам; общий rewrite отклонён без доказанной необходимости.
