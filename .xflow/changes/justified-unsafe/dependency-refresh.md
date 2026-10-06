# Обновление зависимостей и Rust (2026-10-06)

Продолжение текущего изменения по запросу пользователя: проверить все внешние
зависимости, обновить до последних стабильных выпусков, перейти на Rust 1.99,
исправить ошибки Clippy и выполнить полную матрицу проверок.

Первый полный прогон после изменения правила unsafe: rustfmt и Clippy со всеми
фичами прошли; Clippy с фичами по умолчанию прерван ошибкой запуска rustc
STATUS_DLL_INIT_FAILED при сборке gpu-allocator. В path-зависимостях useful-lib
и xshm выявлены предупреждения об устаревшем Atomic::fetch_update.

Rust 1.99.0 уже установлен, stable указывает на него. Выпуск подтверждён:
https://blog.rust-lang.org/2026/10/01/Rust-1.99.0/ .

- [x] Проверить версии всех registry-зависимостей.
- [x] Обновить manifests, lockfile, toolchain и документацию.
- [x] Исправить выявленные проблемы API и Clippy.
- [ ] Выполнить полные проверки и описать ограничения upstream-зависимостей.

Проверены 432 имени (431 registry-пакет в lockfile и неиспользуемое объявление
egui_material_icons). Актуальны все 22 прямых объявления; 104 пакета сохраняют
старые транзитивные экземпляры из-за требований upstream — конкретные связи
из cargo metadata записаны в docs/DEPENDENCY-AUDIT.md.
Clippy workspace прошёл с all/default/no-default features; отдельные Clippy,
fmt, тесты и doctests prof-core/prof-symbols/prof-shm и тесты xshm прошли.
Кроме трёх замен fetch_update → try_update убраны два лишних must_use у
Capture::lanes и FrameSet::durations. API и поведение этих функций сохранены.

Отдельный cargo test --workspace --no-default-features --locked --offline
завершился успешно, включая doctests. Первый прогон all-features прошёл
нативные тесты, но doctest egui-host получил E0463 для prof_core: во время
прогона изменялся исходник path-зависимости и параллельно использовался тот
же target для другой конфигурации. Итоговая проверка запускается последовательно,
без изменений исходников и параллельных сборок в этом target.

До очистки сохранены результаты отдельных проверок: Clippy с -D warnings,
fmt, тесты и doctests prof-core/prof-symbols/prof-shm, а также xshm прошли.
Временный target/path-checks после этих проверок очищается для освобождения диска.
После успешного общего сценария пользователь поручил cargo clean, commit и push.

Последовательный прогон повторно прошёл rustfmt и три конфигурации Clippy,
но сборка тестов egui-prof остановилась с LNK1180: не хватило места на D.
Попытка определить Cargo для остановки безопасно прервалась, поскольку
к этому моменту процесс уже завершился; другие процессы не останавливались.
После завершения сборки удалён только target/debug/incremental; новый полный
прогон использует CARGO_BUILD_JOBS=1 и TEMP/TMP внутри target на D.

В этом прогоне прошли all/default features тесты и doctests; предыдущий отдельный
no-default прогон также прошёл. После расширения пользователем объёма на все
useful-lib/syscalls-rust/xshm оставшийся no-default прогон намеренно остановлен
для последовательного обновления библиотек. Первые защитные проверки PID ничего
не остановили (в момент проверки уже исполнялись тесты, а не rustc); Stop-Process
вернул внутреннюю ошибку PowerShell. taskkill с предварительно проверенным PID
завершил только наш Cargo. Итоговый scripts/check.sh ещё требуется повторить.

Перед новым обновлением выполнен cargo clean всех трёх библиотек, с проверкой
абсолютных target-путей из cargo metadata. Аудит useful-lib: 163 registry-имени,
29 прямых зависимостей; ron 0.11 → 0.12.2. Отдельный fuzz-workspace (61 registry-имя)
тоже включён в аудит. syscalls-rust: 5 registry-имён, regex 1.13.1; xshm:
6 registry-имён, thiserror 2.0.21. Изменения proc_enum/drv_enum и resolver=3 уже
существовали до задачи; пользователю перечислены отдельно, их готовность пока
не оценивалась. Коммитов/push ещё не было.

## Проверка перед публикацией (продолжение 2026-10-06)

Все 29 прямых зависимостей useful-lib обновлены; ron 0.12.2, отдельный
fuzz-workspace — libfuzzer-sys 0.4.13. После обновления 164 registry-имени
в useful-lib и 42 в fuzz. Проверка all-features обнаружила нестабильный
тест prof-alloc/events: 16 колец памяти по 4 МиБ с бэклогом переполняли
бюджет 64 МиБ; тест также ждал только allocs, не frees, и предыдущий тест
не снимал временный синк. Исправлены бюджет теста, ожидание обеих границ
и снятие синка; отдельно проверяются dropped_events/lost_blocks == 0.
Исправленный тест прошёл пять повторов; all/default tests+doctests прошли,
no-default и финальная документация/fuzz ещё выполняются.

Свежий аудит выявил zeroize 1.9.1; lockfiles модов и useful-lib обновлены.
После завершения текущего прогона потребуется перепроверить затронутые
prof-symbols/prof-cli во всех конфигурациях с этим финальным патчем.

Для own-коммита useful-lib подготовлен отдельный Git index:
useful-lib/.git/codex-own-dependencies.index. Публикуемый состав proc_enum
и drv_enum без ранее существовавшего рефакторинга отдельно прошёл
fmt/Clippy/тесты с all/default/no-default. Исправлены ссылки rustdoc
на приватные элементы и одна неразрешимая ссылка; rustdoc -D warnings
после исправления прошёл. Снимок расположен в соседнем
useful-lib-publication-check; его target нужно очистить после проверки.
Исходный index useful-lib сохраняет четыре подготовленных переименования.

syscalls-rust: fmt, Clippy, тесты/doctests all/default/no-default,
rustdoc -D warnings, release build, генерация bundle и аудит 513 уникальных
хешей без коллизий прошли. Исправлены два фрагмента комментариев rustdoc
генератора; lib.rs/ASM/hash-seed не менялись. Cargo clean выполнен;
коммит d6e3554 (master), push пока не выполнен.

xshm: fmt, Clippy, тесты/doctests all/default/no-default и rustdoc прошли.
Cargo clean выполнен; коммит fe0f4d0 (master), push пока не выполнен.
Оба репозитория чистые. Итоговый bash scripts/check.sh модов ещё идёт:
fmt и три конфигурации Clippy уже прошли.

Финальная проверка useful-lib завершена: тесты/doctests all/default/no-default,
Clippy трёх режимов на окончательных исходниках, fmt и rustdoc -D warnings
прошли. После zeroize 1.9.1 повторены тесты затронутых prof-symbols/prof-cli
во всех режимах. Fuzz workspace прошёл stable check/Clippy/fmt; длительная
fuzz-кампания не запускалась. Выполнен cargo clean workspace, fuzz и снимка.
Коммит 8529c59 сохранён через отдельный index. Хеши 15 посторонних рабочих
файлов до/после совпадают; исходный index снова содержит только четыре
R100-переименования. Полная проверка модов продолжается.

2026-10-06 21:24: полный bash scripts/check.sh модов завершился exit 0 / OK.
Прошли fmt, Clippy all/default/no-default -D warnings; native tests и doctests
трёх режимов; rustdoc -D warnings; все отдельные features theme-kit;
egui-window с egui/persistence и serde,egui/persistence. Проверка использует
окончательный lockfile и обновлённые path-зависимости. Ручные ignored tests
и другие платформы не проверялись. Далее финальный cargo clean и публикация.

Финальный cargo clean модов завершился успешно: удалено 47131 файлов / 57.6 GiB.
После проверки useful-lib очищено 15.5 GiB, его fuzz и проверочный снимок
также очищены. Все три соседних коммита отправлены в origin/master;
локальные HEAD и remote-tracking HEAD совпали. Основной коммит модов
подготовлен по 57 явным путям без посторонних конфигураций и VectRE feedback.

Публикация завершена: useful-lib 8529c59, syscalls-rust d6e3554, xshm fe0f4d0,
egui-custom-mods f52ab56 — все четыре origin/master совпали с локальными HEAD.
В модах вместе с новым коммитом обычным push отправлены 71 ранее существовавший
локальный коммит; force не использовался. Изменения задачи не захватывают
прежний рефакторинг useful-lib и его четыре подготовленных переименования,
конфигурации .codex/.xflow и docs/VECTRE-FEEDBACK.md модов. Change не архивирован.

Последующий аудит proc_enum/drv_enum завершён по отдельному поручению пользователя.
Незакоммиченность прежних правок не считалась доказательством незавершённости:
проверены исходники, API, ABI, парсеры, caches/delta, SCM и живые snapshots.
Подтверждённые проблемы исправлены; добавлены регрессии, MIGRATION, документация
и воспроизводимый замер. См. useful-lib/docs/ENUMERATOR-AUDIT.md.

Проверки окончательных исходников: Windows x64 и i686 под WoW64 — Clippy
all targets -D warnings и тесты/doctests all/default/no-default; ARM64 Windows
и Linux — cross-Clippy всех targets трёх режимов, без runtime-проверки.
Строгий rustdoc и fmt прошли; весь useful-lib дополнительно прошёл all-feature
Clippy всех targets. Последний fmt выявил только отступ комментария, исправленный
с повторным успешным fmt check. Остальные крейты и моды не меняли исходники;
их ранее выполненные полные проверки не объявляются новым повторным прогоном.

Cargo clean workspace, cross target и обоих release-замеров завершился успешно:
9160 файлов, около 1.33 GiB. Снимок прежних правок и логи сохранены в useful-lib/.git.
Коммит 001dbaf отправлен в origin/master; useful-lib полностью чистый, HEAD совпали.
Рефакторинг и resolver 3 теперь сохранены вместе с исправлениями. Все задачи
текущего contract выполнены; change оставлен открытым для человека.
