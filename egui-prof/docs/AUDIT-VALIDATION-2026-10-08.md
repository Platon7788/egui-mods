# Проверки аудита профайлера — 08.10.2026

На этапе исходного аудита исполняемый Rust-код не менялся. Первые разделы ниже
относятся к baseline и сами по себе не доказывают исправление замечаний.
Последующая реализация C ведётся отдельно в ветке `feat/prof-investigation-c`;
её доказательства добавлены в конце, итоговый gate и нативная QA —
[implementation C](IMPLEMENTATION-C-2026-10-08.md). Документы отдельных ревью
описывают их статический метод; ниже исходный общий протокол root-аудита.

Базовые ревизии: egui-custom-mods `c8c939df1f0f1f9496d476e1217249c7ad950e19`,
useful-lib `001dbaf4b8c16b42fb66ffedf796c3c24250f2b8`,
xshm `fe0f4d0baf066d9faea8a137696d287c9826bc38`.
Рабочие пользовательские настройки/feedback не менялись этим аудитом.

## Тесты системы

1. `cargo test -p egui-prof -p prof-viewer --all-features` — **PASS**:
   216 passed, 0 failed, 8 ignored, 21 test-result suites, включая doctests.
2. В useful-lib:
   `cargo test -p prof-core -p prof-fast -p prof-alloc -p prof-stack -p prof-core-macros -p prof-shm -p prof-symbols -p prof-cli --all-features`
   — **PASS**: 503 passed, 0 failed, 8 ignored, 64 suites, включая doctests.

Ignored не объявляются пройденными stress/fuzz/benchmarks. Прогоны debug,
не являются актуальным release-performance сравнением. Запись 10 млн зон,
полная RAM всей цепочки и native input/render не измерены этим результатом.

Логи: `E:/codex-profiler-ui-audit-tests.log`,
`E:/codex-profiler-core-audit-tests.log`. Изолированные targets на E:
`codex-profiler-audit-target` и `codex-profiler-core-audit-target`.
После первичных тестов и repro суммарный объём файлов targets 14,53 GB
(13,53 GiB). В первом workspace gate временные артефакты линковки раздули
отдельный UI/workspace target выше лимита: удалено cargo clean 35,8 GiB;
в завершённом core target удалено 5,3 GiB. Логи и исходник repro сохранены.

## Воспроизведение новых замечаний

Отдельный mini-crate `E:/codex-profiler-repro`, без изменения исходников:

- DP01: после записей size=1, size=2, size=3 подпись зоны содержит
  `size=1 size=2 size=3`, а не последнее значение.
- DP02: два ProfLayer на одном registry вызывают panic
  `tracing-subscriber/extensions.rs:88`, перехваченный catch_unwind.
- Оба сценария выполнены дважды; assertions подтверждали дефект, поэтому
  exit 0 здесь означает успешное воспроизведение, не исправление.

Исходник/manifest/lock/output сохранены в mini-crate; подробный протокол
в [data-plane отчёте](audit-data-plane-2026-10-08.md).
Save race, malformed DATA и другие новые негативные сценарии пока имеют
доказательства по коду, не объявлены отдельными выполненными регрессиями.

## HTML

Самодостаточный file:// HTML, Playwright Chromium headless.
Свежая загрузка не выполняет внешних запросов. Скрипт макета проверен
`node --check`; браузерные pageerror отсутствуют.

Проверены 6 разделов, 4 сценария (live/file/gap/empty), ширины 1440/900/620:
маршрут медленного кадра, выбор зоны без смены вида, выбор строки мышью,
пустой поиск, независимость приёма и камеры, возврат следования к истории,
постоянное предупреждение неполноты, file capabilities, пустая область,
закрытие dialog по Escape, отсутствие горизонтального overflow всего body.
Дополнительно: правильная примерная цепочка BuildDrawList и пустое состояние
файла после очистки без обещания новых live-событий.
**PASS.** Независимое source-ревью исправлено до успешного прогона.

Скриншоты overview/CPU/memory/compact лежат рядом с HTML.
Overview и CPU осмотрены визуально; это проверка макета, не native egui.
Детальные данные фиксированы и это явно указано в UI; scope-контролы не
выдаются за реальный перерасчёт.

Лог/скрипт: `E:/codex-profiler-browser-smoke.log`,
`E:/codex-profiler-browser-smoke.cjs`.
Browser binaries и temporary files также размещены на E, без сборки на C.

## Четыре варианта и галерея

**PASS:** пять HTML-файлов; синтаксис inline JS; сценарии live/file/gap/empty;
три ширины 1440/900/620; выбор зоны; сохранение клавиатурного фокуса B;
шаги C, итог выбранной зоны и сохранение вопроса памяти при экспертном выборе;
пресеты/сброс D; переключение и сравнение двух iframe галереи.
Ошибок pageerror и горизонтального переполнения body нет.

Независимое ревью вариантов выполнено другими агентами. Исправлены потеря
фокуса B, несовпадение fixture, жёстко заданный итог и скрытая смена вопроса C,
шкала памяти без знаменателя и конфликт follow/закрепления D.
После исправлений сценарный прогон повторён успешно. Итоговые скриншоты A/B/C/D
и галереи лежат рядом; каждый стартовый экран осмотрен визуально.
После предпочтения C дополнительно осмотрены его этапы выбранного объекта
и проверки гипотезы (`ui-variant-c-object-2026-10-08.png`,
`ui-variant-c-check-2026-10-08.png`); скрипт `E:/codex-profiler-c-visual.cjs`.
Данные синтетические, HiDPI/native egui и реальный backend этим не проверены.

Скрипт/лог: `E:/codex-profiler-variants-smoke.cjs`,
`E:/codex-profiler-variants-smoke.log`.

## Обязательный workspace gate

Первый прогон прошёл fmt и три clippy-конфигурации; остановлен root на
компиляции all-features тестов из-за превышения дискового бюджета, не
выдаётся за успешный полный gate. Лог сохранён как
`E:/codex-profiler-workspace-gate-interrupted.log`.

После cargo clean повторно запущен весь `bash scripts/check.sh`:
`CARGO_TARGET_DIR=E:/codex-profiler-audit-target`,
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_INCREMENTAL=0`.
Этот профиль оказался непригоден для полного gate: 8 tests/symbols требуют
PDB/строк самого exe. Прогон остановился на них; не считается PASS.
Лог сохранён как `E:/codex-profiler-workspace-gate-no-symbols.log`.

Корректировка: `CARGO_PROFILE_TEST_DEBUG=1` (limited symbols), dev=0,
incremental=0, build jobs=4. Отдельный `cargo test -p egui-prof --test symbols --all-features`
в этом профиле — **10 passed, 0 failed**; источник/строки работают.
Лог: `E:/codex-profiler-symbols-limited.log`.
После этого весь script запущен заново. Debug assertions и все проверки
остаются включены; это не release-бенчмарк. Результат полного набора — **PASS, поэтапно после контроля диска**.
All-features — 1989 passed/0 failed/28 ignored (149 suites);
default — 1896 passed/0 failed/27 ignored (148 suites).
No-default после clean — 1890 passed/0 failed/27 ignored (148 suites).
Сумма не является числом уникальных тестов: варианты повторяют многие сценарии.
Лог `E:/codex-profiler-workspace-gate-before-budget-clean.log`.
Третий полный запуск завершил fmt, три clippy, all-features и default, но при
сборке no-default target достиг 36,87 ГиБ. Остановлен только принадлежащий
этому запуску rustup/cargo процесс; тестовых падений до остановки не было.
После проверки абсолютного пути выполнен cargo clean изолированного target:
14237 файлов, 36,9 ГиБ. Успешные этапы сохранены, незавершённый no-default
не объявляется успешным.

Оставшаяся часть **дословно извлечена из scripts/check.sh**, начиная с
no-default tests, далее rustdoc/матрица/theme/window/опциональный cargo-deny.
Запущена в очищенном target с тем же limited test-debug профилем.
Лог `E:/codex-profiler-workspace-gate-remaining.log`, временный скрипт
`E:/codex-profiler-gate-remaining.sh`. Остаточный скрипт завершён `==> OK`, exit 0. Rustdoc `-D warnings`, 17
конфигураций theme-kit (без фич + 16 отдельных) и обе проверки window/persistence
прошли. Опциональный cargo-deny не выполнялся: маркера его этапа в логе нет.
Итоговый target — 11,77 ГиБ; обычный workspace target пуст.

Весь обязательный набор проверок scripts/check.sh пройден, без исключения крейтов
или тестовых конфигураций. Это **поэтапный PASS набора**, не непрерывный успешный
запуск check.sh: остановки по лимиту и непригодный debug=0 сохранены выше.

## Что осталось проверить

- Пилот понятности с пользователем на настоящем захвате.
- Парные release-замеры CPU/RAM для proposed backend исправлений.
- Новые негативные регрессии concurrent saves, DATA parser, stale search,
  range job failure, tracing composition и memory saturation policies.
- Невалидные публичные theme fonts и admission/cancellation анализов;
  учёт pinned snapshots при быстрой смене selection/query.
- Windows native lifecycle, unfocused updates без мыши, HiDPI/IME,
  accessibility и renderer/viewport поведение.
- Согласование API/capability и migration map с embedded-потребителями.


## Backend C: целевые регрессии и пилот после реализации (2026-10-08)

Это отдельная проверка новой реализации в изолированном worktree; описанный
выше исторический workspace PASS не заменяет финальный gate этой версии.
`egui-prof --lib`: 55 passed, 1 ignored; `workspace`: 15 passed;
`strings`: 5 passed; clippy all-targets/all-features `-D warnings`: PASS.
Дополнительно ignored `calltree::pilot_tests::tree_postprocessing_pilot`: PASS.

Проверены bounded producer replacement и round-robin, терминальные panic/spawn
failures и retry, source reset без UI join/приёма старого результата, точный
History+thread oracle, count search при новых зонах того же callsite и lane mask,
асинхронная навигация с wrap. Контролируемые barriers подтверждают, что atomic
cancel-and-take запрещает late publication старого Tree, забирает максимум два
prepared payload (local ready + mailbox ready), а gated retirement разрушает их
в существующем worker. Rig regression проверяет NoSelection во время занятого
retirement: старое дерево скрыто, accepted context отсутствует, итоговый
History/bottom-up автоматически принимается после wake без мыши.

Условия пилота: Windows MSVC, dev/test debug=1, incremental=0, jobs=4;
Rig 1200×800, три warm-up кадра, восемь смен предвычисленной location mask
(каждый третий location), затем восемь кадров без изменения маски/арены.
В таблице максимум каждой серии последнего запуска, миллисекунды. Frame time
включает работу Rig и уничтожение FrameOutput; это headless CPU frame, без
native GPU presentation, не release benchmark и не SLA.

| Арена / направление | Mask build UI | Frame после новой маски | Frame неизменной маски |
|---|---:|---:|---:|
| 64 / top-down | 0,016 | 1,299 | 0,747 |
| 64 / bottom-up | 0,005 | 1,237 | 1,070 |
| flat 25 000 / top-down | 0,688 | 5,025 | 1,553 |
| flat 25 000 / bottom-up | 0,749 | 4,602 | 1,217 |
| nested 25 000 / top-down | 1,097 | 7,155 | 2,379 |
| nested 37 500 / bottom-up | 1,031 | 7,231 | 2,421 |

В другом прогретом запуске mask build достигал 1,783 мс, changed filtered frame
12,106 мс на 37 500 узлах. При неизменной маске кэш работает: 12 мс не является
стоимостью каждого steady кадра. Mask build остался ниже принятого порога
2 мс; новый mask worker не добавлен. UI принятие подготовленной арены
(старый payload передаётся background retirement, не уничтожается внутри
замера) — 0,5–6,3 мкс в последнем запуске. Запрос дерева и его подготовка
занимали 8,9–10,3 и 12,4–62,5 мс соответственно на больших fixture, но в worker.

Остаточные ограничения: occasional filter/visibility rebuild O(nodes),
непрерываемые внутри core query и сортировка сообщений, а также редкий
source/reset Drop крупных кэшей на вызывающем потоке. Bounded количество
request/result не означает строгий byte budget процесса: accepted MessageIndex
держит один Capture snapshot ради стабильных индексов сообщений/текста и может
pin старые unrelated zone chunks до следующей замены индекса. Память этих
снимков должна учитываться отдельно от retention budget текущего Capture.
Hash identity раскрытия дерева сохранена совместимой с прежней реализацией;
она не заявляется точным collision-free идентификатором пути.


### Регрессия initial Stats refilter, найденная финальным gate

All-features gate обнаружил `views::stats_are_throttled_and_keyed`: при
неизменном query key счётчик row rebuild был 2 вместо 1. Причиной был не второй
запрос: до асинхронного ответа первоначальная маска запускала фильтрацию
placeholder-пустого `raw`, а принятие результата запускало настоящую
фильтрацию. Контролируемый barrier-тест воспроизвёл RED без зависимости от
скорости worker (initial rebuild 1 вместо 0). Маска теперь пересобирает строки
только при наличии принятого result context; успешный Output по-прежнему
всегда инициирует фильтрацию, даже если валидный результат пуст. Исходный
oracle «один rebuild при одном ключе» не ослаблен.
