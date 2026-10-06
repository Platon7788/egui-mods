# Аудит соседних библиотек — 2026-10-06

Охват: useful-lib (11 крейтов и отдельный prof-core/fuzz), syscalls-rust (2 крейта), xshm. До обновления выполнен cargo clean каждого репозитория и отдельного fuzz-workspace. Rust 1.99.0 закреплён в rust-toolchain.toml каждого репозитория; MSRV — 1.99. Проверка выполнялась на Windows x64 с MSVC.

Прямые registry-зависимости приведены к последним стабильным не yanked версиям официального sparse index crates.io на дату аудита. Совместимые транзитивные обновлены через cargo update, включая zeroize 1.9.1. Prerelease и несовместимые подмены через patch не используются.

Источники: [Rust 1.99.0](https://blog.rust-lang.org/2026/10/01/Rust-1.99.0/), [crates.io sparse index](https://index.crates.io/config.json). Аудит модов — [DEPENDENCY-AUDIT.md](DEPENDENCY-AUDIT.md).

## Прямые зависимости useful-lib

| Пакет | Последняя stable |
|---|---|
| addr2line | 0.27.1 |
| backtrace | 0.3.76 |
| clap | 4.6.7 |
| cpp_demangle | 0.5.1 |
| divan | 0.1.21 |
| foldhash | 0.2.0 |
| libc | 0.2.190 |
| loom | 0.7.2 |
| lz4_flex | 0.14.0 |
| msvc-demangler | 0.11.0 |
| object | 0.40.0 |
| pdb-addr2line | 0.12.1 |
| proc-macro2 | 1.0.107 |
| proptest | 1.11.0 |
| quote | 1.0.47 |
| ron | 0.12.2 |
| rustc-demangle | 0.1.28 |
| self_cell | 1.3.0 |
| serde | 1.0.229 |
| serde_json | 1.0.151 |
| stats_alloc | 0.1.10 |
| syn | 3.0.6 |
| thread-id | 5.1.0 |
| toml | 1.1.6+spec-1.1.0 |
| tracing | 0.1.44 |
| tracing-core | 0.1.36 |
| tracing-subscriber | 0.3.23 |
| ureq | 3.4.2 |
| windows-sys | 0.61.2 |

Fuzz: libfuzzer-sys 0.4.13. syscalls-standalone: regex 1.13.1; syscalls не имеет runtime-зависимостей. xshm: thiserror 2.0.21.

## Ограничения upstream

В useful-lib проверено 164 registry-имени, 29 прямых зависимостей. У 27 имён остались старые транзитивные экземпляры, иногда рядом с актуальным прямым. В отдельном fuzz-workspace — 42 имени, 3 старые транзитивные линии. В syscalls-rust — 5 имён, в xshm — 6; все registry-пакеты этих двух репозиториев актуальны.

| Пакет | Старые версии | Последняя stable | Требования родителей |
|---|---|---|---|
| addr2line | 0.25.1 | 0.27.1 | backtrace 0.3.76: ^0.25.0 |
| getrandom | 0.2.17, 0.3.4 | 0.4.3 | rand_core 0.9.5: ^0.3.0; ring 0.17.14: ^0.2.10 |
| gimli | 0.32.3 | 0.34.0 | addr2line 0.25.1: ^0.32.0 |
| miniz_oxide | 0.8.9 | 0.9.1 | backtrace 0.3.76: ^0.8 |
| object | 0.37.3 | 0.40.0 | backtrace 0.3.76: ^0.37.0 |
| r-efi | 5.3.0 | 7.1.0 | getrandom 0.3.4: ^5.1 |
| rand | 0.9.5 | 0.10.3 | proptest 1.11.0: ^0.9 |
| rand_chacha | 0.9.0 | 0.10.0 | proptest 1.11.0: ^0.9; rand 0.9.5: ^0.9.0 |
| rand_core | 0.9.5 | 0.10.1 | rand 0.9.5: ^0.9.0; rand_chacha 0.9.0: ^0.9.0; rand_xorshift 0.4.0: ^0.9.0 |
| rand_xorshift | 0.4.0 | 0.5.0 | proptest 1.11.0: ^0.4 |
| scroll | 0.12.0 | 0.13.0 | pdb2 0.10.2: ^0.12 |
| syn | 2.0.119 | 3.0.6 | divan-macros 0.1.21: ^2.0.18; tracing-attributes 0.1.31: ^2.0; zerocopy-derive 0.8.60: ^2.0.46 |
| wasi | 0.11.1+wasi-snapshot-preview1 | 0.14.7+wasi-0.2.4 | getrandom 0.2.17: ^0.11 |
| wasip2 | 1.0.4+wasi-0.2.12 | 2.0.1+wasi-0.2.12 | getrandom 0.3.4: ^1 |
| windows_aarch64_gnullvm | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_aarch64_msvc | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_i686_gnu | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_i686_gnullvm | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_i686_msvc | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_x86_64_gnu | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_x86_64_gnullvm | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_x86_64_msvc | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows-link | 0.2.1 | 0.100.0 | backtrace 0.3.76: ^0.2; generator 0.8.10: >=0.1, <=0.2; windows-result 0.4.1: ^0.2.1; windows-sys 0.61.2: ^0.2.1 |
| windows-result | 0.4.1 | 0.100.0 | generator 0.8.10: >=0.3.1, <=0.4 |
| windows-sys | 0.52.0 | 0.61.2 | ring 0.17.14: ^0.52 |
| windows-targets | 0.52.6 | 0.53.5 | windows-sys 0.52.0: ^0.52.0 |
| wit-bindgen | 0.57.1 | 0.62.0 | wasip2 1.0.4+wasi-0.2.12: ^0.57.1 |

Fuzz сохраняет r-efi 6.0.0 (latest 7.1.0), windows-link 0.2.1 (latest 0.100.0) и windows-result 0.4.1 (latest 0.100.0). Эти линии определяются зависимостями библиотек, а несовместимая замена версии не гарантирует совместимость API.

## Проверка и состав коммитов

- syscalls-rust: fmt, Clippy -D warnings, тесты/doctests all/default/no-default, rustdoc -D warnings, release build, генерация bundle и аудит — 513 уникальных хешей, 0 коллизий. Коммит d6e3554; после проверки выполнен cargo clean.
- xshm: fmt, Clippy -D warnings, тесты IPC/doctests all/default/no-default, rustdoc -D warnings. Коммит fe0f4d0; после проверки выполнен cargo clean.
- useful-lib: fmt, Clippy всех targets с -D warnings, тесты/doctests всего workspace с all/default/no-default и rustdoc с -D warnings прошли. После обновления zeroize до 1.9.1 повторены тесты затронутых prof-symbols/prof-cli во всех трёх режимах. После исправления комментариев rustdoc повторены Clippy всех трёх режимов, fmt и строгая сборка документации. Отдельный fuzz workspace прошёл cargo check всех targets/features, Clippy -D warnings и fmt на stable. Коммит 8529c59; после проверки выполнен cargo clean основного workspace, fuzz и временного проверочного снимка.

Исправлены устаревшие Atomic::fetch_update без изменения порядков памяти; два избыточных must_use; ссылки rustdoc. Тест prof-alloc на TLS получил бюджет для 16 колец по 4 МиБ и бэклога, корректное ожидание освобождений и очистку временного синка. Исправленный тест прошёл пять последовательных повторов с проверками отсутствия потерь событий и блоков.

На момент обновления зависимостей ранее существовавший рефакторинг proc_enum/drv_enum и смена resolver в useful-lib сохранялись вне коммита задачи. Публикуемый состав этих двух крейтов отдельно проверен через временный Git index: Clippy/тесты с all/default/no-default, rustdoc без предупреждений и fmt. Исправления ссылок документации включены также в публикуемые исходники до рефакторинга.

Тесты, помеченные ignored (ручные проверки/замеры), не считаются выполненными. Fuzz-сборка проверяется на stable, но длительный fuzzing в этот аудит не входит.

## Последующий аудит перечислителей

По отдельному поручению пользователя исходный рефакторинг proc_enum/drv_enum
полностью проверен и завершён вместе с resolver 3. Исправлены NT parsing,
PID reuse/bitness, полнота delta, SCM paging/строки/ошибки и x86 ABI;
сохранён публичный модуль core. Добавлены регрессионные тесты, MIGRATION,
актуальные README/CHANGELOG и измерения выделений памяти.

Два крейта прошли Clippy и тесты all/default/no-default на Windows x64 и
i686 под WoW64, строгий rustdoc и fmt. ARM64 Windows и Linux прошли
cross-Clippy всех targets трёх режимов; runtime там не проверялся.
Весь useful-lib дополнительно прошёл all-feature Clippy всех targets.
Подробности и ограничения: [отчёт аудита](../../useful-lib/docs/ENUMERATOR-AUDIT.md).

Коммит useful-lib `001dbaf` отправлен в origin/master. Рабочее дерево и
index useful-lib чистые; local/remote HEAD совпадают. Перед коммитом выполнен
cargo clean workspace и временных cross/release targets. Прежние незавершённые
правки теперь включены в проверенный коммит; отдельного остатка рефакторинга нет.
