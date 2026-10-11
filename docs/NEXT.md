# Что дальше (передача работы, 26.09.2026)

## DOCK-1 / HOST-1 для VectRE (2026-10-11)

Публичный standalone splitter в логических px, пределы экземпляра, opt-in
клавиатура/AccessKit и palette colors без dock; системные fallback fonts
хоста — отдельная opt-in фича `system-fonts`. Контракт интеграции и QA:
[VECTRE-DOCK-HOST](VECTRE-DOCK-HOST-2026-10-11.md).
Аудит современного хоста, HiDPI/герцовки и интеграции потребителя:
[HOST-DISPLAY-AUDIT](HOST-DISPLAY-AUDIT-2026-10-11.md).

## code-editor: редактор поверх TextEdit (2026-10-08)

По поручению пользователя реализована первая версия редактора; имя Cargo
package и каталога — `code-editor`, Rust import — `code_editor`.
Архитектура, парный пилот и границы —
[IMPLEMENTATION](../code-editor/docs/IMPLEMENTATION.md), API —
[README](../code-editor/README.md). Демо:
`cargo run -p code-editor --example code-editor-demo`.

Перенесены 14 языков + plain/custom; добавлен Lua 5.5. Реализованы gutter/маркеры, поиск/замена,
навигация, проверенные программные правки, read-only, saved/modified,
opt-in отступы и theme-kit bridge. Кеш готовой Galley/строк устраняет дорогую
перераскладку неизменённого текста; полная геометрия, сборка после правок
и undo snapshots остаются затратами больших документов. Это не
виртуализированный редактор и не полный parity с ImGui EditorConfig.
Добавлены `uppercase` Off/All/HexOnly и `english_layout_on_focus` с Windows
coordinator и восстановлением; `hex_auto_space` локально форматирует ввод,
сохраняя порядок nibble и manual boundaries. HEX-подсветка не
означает бинарное редактирование. Решение, ограничения и аудит:
[INPUT-LUA-AUDIT](../code-editor/docs/INPUT-LUA-AUDIT.md).

Глубокий аудит закрыл stale redo, IME/viewport failure paths, UTF-8 panic
при malformed XML/Lua quote state и алгоритмические слабости лексеров.
Отчёт с оценкой 8/10, ограничениями и дальнейшими направлениями —
[DEEP-AUDIT](../code-editor/docs/DEEP-AUDIT.md). Детерминированный стресс —
140 800 вызовов плюс матрица всех quote bytes; редактор — 323 passing tests.
К семи первоначальным native captures добавлены Lua/HEX: exit 0, PNG просмотрены.
Реальный Windows HKL focus/hide/drop test прошёл отдельно; custom highlighter
example exit 0. Парные debug UI и оптимизированные lexer-only AB/BA замеры
с их ограничениями сохранены в
[validation](../code-editor/docs/validation/README.md).
Полный workspace gate после окончательного source freeze завершён exit 0:
all 2402 pass / 35 ignored, default 2309 / 34, no-default 2303 / 34;
failures 0. Прошли fmt,
три strict Clippy, rustdoc, theme feature matrix и window persistence.
Логи и воспроизводимые параметры — в validation. Для экономии артефактов
использован debug=0 с отдельным debug=2 для test package egui-prof: его
symbol/source tests требуют PDB. Проверки и debug assertions не ослаблялись.
Native IME/DPI и production release performance acceptance отдельно не
заявляются. Задачи реализации завершены; изменение xflow остаётся открытым
для архивирования человеком.

## Системный аудит профайлера и предложение UI (2026-10-08)

Пользователь просит переорганизовать непонятный UI после полного аудита.
Проверены egui-prof/prof-viewer и связанные prof-*. Пользователь выбрал C;
реализация проверена; по явному поручению пользователя 2026-10-08 она
согласованно перенесена fast-forward в `master` обоих исходных репозиториев D:.
Коммиты реализации: egui-custom-mods `645a650`, useful-lib `fbaf184`.
Замечания и исходные оценки —
[системный отчёт](../egui-prof/docs/SYSTEM-AUDIT-2026-10-08.md).
Варианты/миграция — [предложение](../egui-prof/docs/UI-PROPOSAL-2026-10-08.md),
для просмотра — [четыре HTML-варианта и сравнение](../egui-prof/docs/ui-variants-2026-10-08.html).
Архитектура, проверки и ограничения реализации —
[implementation C](../egui-prof/docs/IMPLEMENTATION-C-2026-10-08.md).
Обязательный полный `bash scripts/check.sh` завершён exit 0: all 2078 pass /
33 ignored, default 1985 / 32, no-default 1979 / 32; failures 0. Прошли fmt,
три strict Clippy, rustdoc, theme feature matrix и window persistence.
Production viewer пересобран: пять EN/RU native сценариев завершились exit 0,
все PNG просмотрены; [снимки и ограничения](../egui-prof/docs/IMPLEMENTATION-C-2026-10-08.md).
Логи, исходники парных пилотов, CSV и нативные снимки сохранены в
[архиве доказательств](../egui-prof/docs/validation/profiler-c-20261008/README.md).

Открытые границы: metadata COW/последние pending owners, общий RSS и весь UI
frame не имеют жёсткого cap; большие Unicode inputs сохраняют измеренные
хвосты. CLI auto-hot Source может сохранить шаг Scope при корректном expert
Source (ограниченный P2). Полные PDB/live SHM/IME/DPI/multi-viewport acceptance
нужны отдельно. Исторические audit-оценки не являются обещанием «10/10».

Слияние и push в оба `origin/master` выполнены по поручению пользователя.
Временные worktree и тестовые каталоги E: удалены после сохранения доказательств.
Посторонние незавершённые правки D: сохранены; прежние audit-документы дополнительно
защищены scoped stash `3a05ef0` (не применять поверх новых отчётов без сравнения).
Изменение xflow остаётся открытым: архивирование выполняет пользователь.
Исторические указания о неслитых prof-alloc/prof-symbols ниже устарели:
они уже присутствуют в текущем master; не начинать повторное слияние по ним.

## Общая модернизация виджетов (2026-10-08)

Отчёт: [`AUDIT-2026-10-07.md`](../egui-docking/docs/AUDIT-2026-10-07.md).
Исходная оценка dock 7/10 относится к состоянию до исправлений.
Dock D01–D12 реализованы: ownership/focus/release, save-сигналы, Z-order,
callback-free transfer, cleanup, bounds и компактное дерево.
Результаты и API — [dock modernization](../egui-docking/docs/MODERNIZATION-2026-10-08.md).
В этой же работе проверены и усилены Graph, Modal, Host, Core, Tabs,
Theme и Hex: числовые границы, принадлежность ввода, lifecycle и расходы.
Полный gate, все examples, парные CPU-пробы и независимое ревью прошли.
Итог, API и ограничения: [общий отчёт](WIDGET-QUALITY-2026-10-08.md).
Native DPI/IME/touch/screen-reader/multi-viewport QA остаётся отдельной проверкой.

## Обновление стека (2026-10-06)

Rust 1.99.0 закреплён в `rust-toolchain.toml`; MSRV — 1.99.
Актуальные прямые зависимости, ограничения транзитивных версий и способ
повторить аудит — [`DEPENDENCY-AUDIT.md`](DEPENDENCY-AUDIT.md).
Все крейты соседних библиотек и их проверки —
[`PATH-DEPENDENCY-AUDIT.md`](PATH-DEPENDENCY-AUDIT.md).
`Cargo.lock` сохраняется для воспроизводимой сборки workspace.
Правило `unsafe` — обоснованные локальные исключения под `deny`, см. `AGENTS.md`.

## eframe/glow: принять stable, содержащий PR #8461 (2026-10-07)

[PR #8461](https://github.com/emilk/egui/pull/8461) уже merged; итоговый
[commit `0ac5a6a`](https://github.com/emilk/egui/commit/0ac5a6a7faf0ac6c8907890e88a02fb9b647383b)
отслеживает actual current viewport и lifecycle его GL-поверхности.
Наш released `eframe 0.36.2` ещё не содержит исправления. Оно применимо к
`prof-viewer` и glow-демо; `egui-host` и VectRE на wgpu этим PR не затронуты.
Сейчас код и зависимости не подменяются git/main или локальным patch.

Следующее действие — найти stable-релиз, содержащий final tracking, подтвердить его в
исходнике, согласовать bump egui/eframe и lockfile с потребителями, пройти
all/default/no-default gates и native Windows single/multi-viewport QA
(immediate/deferred, close/reopen, доступные suspend/resume), затем парные
CPU-замеры на actual renderer/config. Headless не заменяет native QA.
Доказательства отсутствия фикса и критерии принятия —
[dependency audit](DEPENDENCY-AUDIT.md#ожидаемое-upstream-исправление-eframeglow-2026-10-07).
Статус: **не применено; acceptance ожидает релиза и проверок**.

## egui-listing: модернизация по аудиту (2026-10-07)

T01–T25 завершены с ревью, полным workspace gate и парными release-замерами.
Результаты, оценки и пределы — [итоговый отчет](../egui-listing/docs/MODERNIZATION-2026-10-06.md);
новые контракты — [MIGRATION](../egui-listing/docs/MIGRATION.md).
Следующая отдельная работа: native multi-DPI/screen-reader QA и внедрение в VectRE
сохранения bulk marks, восстановления interrupted draft, optional LineId/revisions
и managed xrefs. Проверенная compile compatibility сама этого не внедряет.

## egui-listing: повторный аудит (2026-10-07)

Исправлены 9 групп подтвержденных дефектов с независимым ревью и red→green
oracles: logical char-copy origin, editor clip/focus, popup confirmation,
clipboard policy/budgets/lifecycle, visible geometry и unsigned cache/anchors.
Окончательный полный workspace gate прошел. Оценки, измерения, неудачные
промежуточные попытки и честные пределы —
[отчет повторного аудита](../egui-listing/docs/RE-AUDIT-2026-10-07.md).
Native multi-DPI/IME/screen reader QA и consumer event adoption остаются.

При модернизации table/tree обнаружен отдельный integration пробел listing:
`input::pressed` проверяет только `consume_shortcut`, а egui-winit 0.36.2
заменяет Ctrl+C (включая Shift) на `Event::Copy` и не публикует `Key::C`.
До следующего native acceptance нужно согласовать semantic Copy с настраиваемым
`KeyMap`, copy-as и ownership редактора; raw-Key headless тест этого не проверяет.
В table/tree semantic Copy уже исправлен в текущей модернизации.

## egui-window: модернизация после аудита (2026-10-07)

Исходные замечания — [аудит](../egui-window/docs/AUDIT-2026-10-07.md).
Исправлены primary-жесты, snapshot/completion docking, stable content IDs,
close/reopen, viewport isolation, font inputs и узкий header. Добавлена
опциональная внутренняя рамка рабочей области по примеру пользователя.
Контракты — [MIGRATION](../egui-window/docs/MIGRATION.md), доказательства и
итоги замеров и успешного полного workspace gate —
[отчет](../egui-window/docs/MODERNIZATION-2026-10-07.md).
Поиск верхнего окна ускорен локально; общего выигрыша CPU/памяти не заявляем.
Полная hidden-очистка дешевле промежуточного корректного варианта, но дороже
старого неполного пути. Измерения и границы результата сохранены в отчете.
Native multi-DPI/IME/accessibility и измерения consumer renderer остаются
отдельным этапом; headless проверка их не заменяет.

## egui-vtable / egui-vtree: модернизация (2026-10-07)

Исходный [совместный аудит](../egui-vtable/docs/AUDIT-2026-10-07.md) сохранён
как baseline. Текущие исправления и ограничения —
[отчёт модернизации](../egui-vtable/docs/MODERNIZATION-2026-10-07.md),
[миграция](../egui-vtable/docs/MIGRATION.md) и обязательный для этой сессии
[потоковый план S01–S09](../egui-vtable/docs/STREAMING-PLAN-2026-10-07.md).
Добавлены Meter/colored spans/rounded frames, bulk selection/copy/recovery,
borrowed FIFO source, bounded reactive ingress и opt-in whole-root retention.
Корректность/consumer gate и 41 валидный измерительный run записаны в отчёт;
основной packet stress выполнен на одном источнике (22k/100k), без 100 вкладок.
Фактическая поставка отмечена в checks.delivery. CPU регрессии коротких сцен
и стоимость полной сортировки сохранены в выводах.
Native DPI/IME/GPU/screen-reader QA остаётся отдельной проверкой потребителя.

## Профайлер (главная незавершённая работа)

Полная замена puffin + Tracy: ядро в соседнем репозитории `../useful-lib` (`prof-core`, `prof-fast`,
`prof-cli`, `prof-shm`), UI — здесь (`egui-prof`, `prof-viewer`).

- **Точка входа:** [`../useful-lib/prof-core/docs/NEXT.md`](../../useful-lib/prof-core/docs/NEXT.md) — что готово, порядок фаз, как проверять.
- **Нормативный спек:** [`../useful-lib/prof-core/docs/SPEC.md`](../../useful-lib/prof-core/docs/SPEC.md) — решения пользователя §13 обязательны, долги §14.

Готово здесь (ветка `feat/prof-phase3`, запушена в `origin`; useful-lib и xshm — локальные ветки
`feat/prof-phase3` / `feat/beacon`, в `master` не слиты):

- `egui-prof`: таймлайн по LOD-пирамиде (10 млн зон — 0,5 мс/кадр), полоса кадров, миникарта,
  статистика, дерево вызовов, флейм, сообщения; виды «Выводы», «Найти зону», «Сравнение»,
  «Блокировки» (расчёт в фоне на снимках, паника анализа — ошибка в виде); полоса ожиданий
  блокировок в заголовке дорожки; ограничения записи и управление колсайтами; событийный живой
  режим `ProfPanel::with_live` (ноль кадров в простое).
- `prof-viewer`: живые сессии других процессов по `prof-shm`, файлы `.prof`, вкладки, паки тем;
  перерисовка только от видимой вкладки.
- Мост `widgets::prof_theme` (в т. ч. `restricted`, `lock_wait` с проверкой контраста AA).
- Фаза 6, этап 2 (ветка `feat/prof-alloc` здесь и в useful-lib, в `master` не слита): вид
  «Память» (`ProfView::Memory`: сводка с пиками, зоны, утечки со стеками `модуль+смещение` и
  копированием, churn по кадрам, размеры, пулы; переходы на таймлайн, в «Найти зону», из
  `Evidence::Callstack` «Выводов»), дорожки памяти на таймлайне (`show_memory`, `O(пикселей)`),
  самопрофилирование без записи собственных выделений панели (`mem::quiet`, поток анализа —
  внутренний), цвета памяти в `ProfTheme` и мосте `prof_theme` (контраст), демо `--alloc`,
  `PROF_VIEWER_VIEW` во вьюере. Итог и замеры — SPEC §14 «Фаза 6 — итог».
- Аудит фазы 6 и паритет с Tracy (26.09.2026, та же ветка): в виде «Память» — разделы «Стеки»
  (дерево стеков выделений сверху вниз / снизу вверх, все / живые) и «Выделения» (виртуальная
  таблица отдельных выделений по индексам событий, фильтры, переходы к моменту и к стеку),
  досчёт отчёта при живой записи (`MemoryReportCache` в потоке задач), итоги утечек до
  усечения, «неизвестно из-за потерь», «Прирост» вместо «Net», флак «будильник 0ns»
  закрыт; `PROF_VIEWER_MEMORY_TAB` во вьюере. SPEC §14 «Аудит фазы 6: анализ памяти…».
- Фаза 5b, этап C (26.09.2026, ветка `feat/prof-symbols` здесь и в useful-lib, в `master` не
  слита): символы стеков в UI — `ProfSymbols` (фоновая символизация `prof-symbols`, событие
  «символы готовы» → кадр, без таймеров; opt-in `ProfState::set_symbols` /
  `ProfPanel::with_symbols`), имена функций во «Памяти», подсказках таймлайна, «Сообщениях»,
  «Блокировках», «Выводах»; вид **«Стек / Исходник»** (`ProfView::Source`: кадры со встроенными,
  горячие стеки колсайта / сообщений / ожиданий в фоне, исходник с диска с подсветкой строки,
  счётчиками и `source_path_map`, `ProfEvents::source_jump`); `prof-viewer` — символы по
  умолчанию, строка статуса модулей, диалог «Пути символов…» (сохраняется, применяется без
  перезапуска), команда IDE; мост темы (цвета стеков и исходника, контраст); демо — зоны,
  сообщения и ожидания со стеком, профиль `release-pdb`. SPEC §14 «Фаза 5b — этап C».

Осталось здесь:

| Шаг | Крейт | Суть |
|---|---|---|
| Фаза 3, хвост | `egui-prof` | граф вызовов на `egui-graph`; дерево вызовов по всей истории (`history_tree_into`) |
| Вьюер | `prof-viewer` | докинг на `egui-docking`, сохранение раскладки |
| Фаза 6, слияние | оба репозитория | слить `feat/prof-alloc` в `master` (useful-lib и здесь) — делает координатор |
| Фаза 5b, слияние | оба репозитория | слить `feat/prof-symbols` в `master` (useful-lib и здесь) — делает координатор |
| Стеки, развитие | `egui-prof` | горячие стеки в флейм-графе («откуда вызывается» деревом), символы в экспорте Chrome, предзагрузка модулей захвата в фоне (`preload_capture`) при открытии файла |

## VectRE

Миграция VectRE на текущий `master` — чек-лист в конце [`VECTRE-FEEDBACK.md`](VECTRE-FEEDBACK.md)
(раздел «2026-09-24 · Слито в `master`»). Выполняет агент VectRE.

## Перед любой новой работой

`bash scripts/check.sh` (и матрица проверок useful-lib из её `NEXT.md`); правила — [`../AGENTS.md`](../AGENTS.md).
