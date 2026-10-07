# Аудит зависимостей — 2026-10-06

Проверены все registry-пакеты из Cargo.lock по официальному sparse index crates.io: только стабильные, не yanked версии. Также проверены прямые объявления всех крейтов и неиспользуемое объявление egui_material_icons в workspace.

Rust 1.99.0 закреплён в rust-toolchain.toml, MSRV workspace — 1.99. Прямые зависимости обновлены до последних стабильных выпусков; semver-совместимые транзитивные обновлены через cargo update. Cargo.lock сохраняется для воспроизводимых сборок демо и prof-viewer; у path-потребителей свой lockfile.

Источники: [Rust 1.99.0](https://blog.rust-lang.org/2026/10/01/Rust-1.99.0/), [egui 0.36.2](https://github.com/emilk/egui/releases/tag/0.36.2), [официальный registry](https://index.crates.io/config.json).

## Ожидаемое upstream-исправление eframe/glow (2026-10-07)

[PR egui #8461](https://github.com/emilk/egui/pull/8461) слит 2026-10-06. Итоговый [commit `0ac5a6a`](https://github.com/emilk/egui/commit/0ac5a6a7faf0ac6c8907890e88a02fb9b647383b) отслеживает viewport, на поверхности которого GL-контекст действительно сделан current, и учитывает уничтожение поверхности. Первоначальная проверка количества viewports заменена этим решением: нельзя переносить в приложение только shortcut «одно окно».

На дату проверки последний stable — [0.36.2](https://github.com/emilk/egui/releases/tag/0.36.2), используемый в `Cargo.lock`. В [исходнике released eframe](https://github.com/emilk/egui/blob/0.36.2/crates/eframe/src/native/glow_integration.rs) `change_gl_context` запрещает early-out на Windows и не содержит нового отслеживания current viewport. Следовательно, исправление здесь **ещё не применено**.

Область действия: `prof-viewer` и демо с eframe feature `glow`, запускаемые через `eframe::run_native`. Собственного GL context workaround в mods нет; wrapper `egui-prof::show_viewport_immediate` управляет только profiler guards. `egui-host` и потребитель VectRE используют wgpu, поэтому этот GL-путь их не затрагивает. Обновление одного пакета `glow` не заменяет изменение eframe. Сохраняется политика released stable: git/main override и локальный patch не вводятся.

При следующем stable bump требуется:

- Проверить наличие итогового commit либо эквивалентного кода в исходнике конкретного релиза: actual current viewport и очистка/инвалидация tracking при уничтожении поверхности. Одной ссылки на merged PR недостаточно.
- Согласованно обновить объявления egui/eframe-семейства и `Cargo.lock`, проверить ограничения path-потребителей; выполнить `bash scripts/check.sh` с all/default/no-default feature gates.
- На Windows проверить настоящий eframe/glow host: одно и несколько окон, immediate/deferred viewports, закрытие и повторное открытие дочернего окна, доступные suspend/resume-переходы. Проверять корректность изображения и lifecycle, а CPU сравнивать парными замерами до/после в одинаковой фактической конфигурации renderer и окон. Если переход недоступен на тестовой платформе, явно отметить его непроверенным. Headless Rig не проверяет нативные GL context switches и не доказывает выигрыш CPU.

Acceptance будущего релиза с исправлением и native QA пока не выполнены; результаты полного gate от 2026-10-06 ниже относятся к прежнему dependency update.

2026-10-07 полный `bash scripts/check.sh` на текущем released стеке завершился с exit 0: fmt, Clippy `-D warnings` и тесты/doctests с all/default/no-default features, rustdoc `-D warnings`, матрица отдельных features theme-kit и обе persistence-конфигурации egui-window. Для тестов символизации, требующих локальных PDB, временная Bash-обёртка передавала каждому Cargo-вызову `--config 'profile.test.package.egui-prof.debug=2'`; остальные dev/test debug — 0, `CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=2`. Первичный debug=0 проход выявил отсутствие локальных символов (8 отказов в symbols); с корректным профилем symbols прошли 10/10 и затем завершился весь gate. Tracked/global Cargo config и тестовые оракулы не менялись. Условный шаг cargo-deny не запускался: в workspace отсутствует `deny.toml`. Лог полного прохода — `.git/upstream8461-check.log`; этот результат не означает применения unreleased GL-исправления или выполнения native CPU/lifecycle QA.

## Прямые зависимости

| Пакет | Актуальная версия |
|---|---|
| eframe | 0.36.2 |
| egui | 0.36.2 |
| egui_material_icons (объявлен, не используется) | 0.8.0 |
| egui-wgpu | 0.36.2 |
| egui-winit | 0.36.2 |
| emath | 0.36.2 |
| epaint | 0.36.2 |
| foldhash | 0.2.0 |
| ico | 0.5.0 |
| image | 0.25.10 |
| pollster | 1.0.1 |
| raw-window-handle | 0.6.2 |
| rfd | 0.17.2 |
| serde | 1.0.229 |
| serde_json | 1.0.151 |
| smallvec | 1.16.2 |
| smol_str | 0.3.6 |
| tracing | 0.1.44 |
| tray-icon | 0.26.0 |
| wgpu | 30.0.1 |
| windows-sys | 0.61.2 |
| winit | 0.30.13 |

## Ограничения транзитивных зависимостей

Ниже перечислены старые версии, которые остаются из-за требований уже актуальных upstream-пакетов. Колонка требований получена из cargo metadata --all-features. Эти несовместимые обновления требуют новых выпусков upstream; подмена версии через patch не обеспечивает совместимость API.

| Пакет | Остались версии | Последняя stable | Кто требует старую линию |
|---|---|---|---|
| accesskit | 0.24.1 | 0.25.1 | accesskit_atspi_common 0.18.1: ^0.24.0; accesskit_consumer 0.35.0: ^0.24.0; accesskit_consumer 0.36.0: ^0.24.0; accesskit_consumer 0.38.0: ^0.24.1; accesskit_macos 0.26.3: ^0.24.1; accesskit_unix 0.21.1: ^0.24.0; accesskit_windows 0.32.1: ^0.24.0; accesskit_winit 0.32.2: ^0.24.0; egui 0.36.2: ^0.24.1 |
| accesskit_atspi_common | 0.18.1 | 0.21.0 | accesskit_unix 0.21.1: ^0.18.1 |
| accesskit_consumer | 0.35.0, 0.36.0, 0.38.0 | 0.39.1 | accesskit_atspi_common 0.18.1: ^0.36.0; accesskit_macos 0.26.3: ^0.38.0; accesskit_windows 0.32.1: ^0.35.0 |
| accesskit_macos | 0.26.3 | 0.27.1 | accesskit_winit 0.32.2: ^0.26.0 |
| accesskit_unix | 0.21.1 | 0.24.0 | accesskit_winit 0.32.2: ^0.21.0 |
| accesskit_windows | 0.32.1 | 0.35.1 | accesskit_winit 0.32.2: ^0.32.1 |
| accesskit_winit | 0.32.2 | 0.34.1 | egui-winit 0.36.2: ^0.32.0 |
| allocator-api2 | 0.2.21 | 0.4.0 | hashbrown 0.16.1: ^0.2.9 |
| atspi | 0.29.0 | 0.30.0 | accesskit_unix 0.21.1: ^0.29 |
| atspi-common | 0.13.0 | 0.14.0 | accesskit_atspi_common 0.18.1: ^0.13; atspi 0.29.0: ^0.13.0; atspi-proxies 0.13.0: ^0.13.0 |
| atspi-proxies | 0.13.0 | 0.14.0 | atspi 0.29.0: ^0.13.0 |
| bit-set | 0.10.0 | 0.11.1 | naga 30.0.1: ^0.10; wgpu-core 30.0.1: ^0.10; wgpu-hal 30.0.1: ^0.10 |
| bit-vec | 0.9.1 | 0.10.1 | bit-set 0.10.0: ^0.9.1; wgpu-core 30.0.1: ^0.9.1 |
| bitflags | 1.3.2 | 2.13.2 | core-graphics 0.23.2: ^1.0; core-graphics-types 0.1.3: ^1.0; png 0.17.16: ^1.0; redox_syscall 0.4.1: ^1.1.0 |
| block2 | 0.5.1 | 0.6.2 | objc2-app-kit 0.2.2: ^0.5.1; objc2-cloud-kit 0.2.2: ^0.5.1; objc2-contacts 0.2.2: ^0.5.1; objc2-core-data 0.2.2: ^0.5.1; objc2-core-image 0.2.2: ^0.5.1; objc2-core-location 0.2.2: ^0.5.1; objc2-foundation 0.2.2: ^0.5.1; objc2-link-presentation 0.2.2: ^0.5.1; objc2-metal 0.2.2: ^0.5.1; objc2-quartz-core 0.2.2: ^0.5.1; objc2-ui-kit 0.2.2: ^0.5.1; objc2-uniform-type-identifiers 0.2.2: ^0.5.1; objc2-user-notifications 0.2.2: ^0.5.1; winit 0.30.13: ^0.5.1 |
| calloop | 0.13.0 | 0.14.5 | calloop-wayland-source 0.3.0: ^0.13.0; smithay-client-toolkit 0.19.2: ^0.13.0; winit 0.30.13: ^0.13.0 |
| calloop-wayland-source | 0.3.0 | 0.4.1 | smithay-client-toolkit 0.19.2: ^0.3.0 |
| core-foundation | 0.9.4 | 0.10.1 | core-graphics 0.23.2: ^0.9; core-graphics-types 0.1.3: ^0.9.4; winit 0.30.13: ^0.9.3 |
| core-graphics | 0.23.2 | 0.25.0 | winit 0.30.13: ^0.23.1 |
| core-graphics-types | 0.1.3 | 0.2.0 | core-graphics 0.23.2: ^0.1 |
| downcast-rs | 1.2.1 | 2.0.2 | wayland-backend 0.3.17: ^1.2 |
| fax | 0.2.7 | 0.3.0 | tiff 0.11.3: ^0.2.6 |
| fearless_simd | 0.4.1 | 1.0.0 | vello_common 0.1.0: ^0.4.0 |
| getrandom | 0.2.17, 0.3.4 | 0.4.3 | ahash 0.8.12: ^0.3.1; ring 0.17.14: ^0.2.10 |
| glifo | 0.2.0 | 0.4.0 | vello_cpu 0.1.0: ^0.2.0 |
| glow | 0.17.0 | 0.18.0 | eframe 0.36.2: ^0.17.0; egui_glow 0.36.2: ^0.17.0 |
| harfrust | 0.12.0 | 0.14.0 | epaint 0.36.2: ^0.12.0 |
| hashbrown | 0.16.1 | 0.17.1 | accesskit_consumer 0.35.0: ^0.16; accesskit_consumer 0.36.0: ^0.16; accesskit_consumer 0.38.0: ^0.16; accesskit_macos 0.26.3: ^0.16; accesskit_windows 0.32.1: ^0.16; gpu-allocator 0.28.0: ^0.16.0 |
| jni-sys | 0.3.1 | 0.4.1 | ndk 0.9.0: ^0.3; ndk-sys 0.6.0+11769913: ^0.3.0 |
| libloading | 0.8.9 | 0.9.0 | dlib 0.5.3: >=0.7, <0.9; glutin 0.32.3: ^0.8.0; wgpu-hal 30.0.1: ^0.8; x11rb 0.13.2: ^0.8.0 |
| linux-raw-sys | 0.4.15 | 0.12.1 | rustix 0.38.44: ^0.4.14 |
| miniz_oxide | 0.8.9 | 0.9.1 | png 0.17.16: ^0.8; png 0.18.1: ^0.8 |
| moxcms | 0.8.1 | 0.9.1 | image 0.25.10: ^0.8.0 |
| objc2 | 0.5.3 | 0.6.5 | accesskit_macos 0.26.3: ^0.5.1; block2 0.5.1: ^0.5.2; objc2-app-kit 0.2.2: ^0.5.2; objc2-cloud-kit 0.2.2: ^0.5.2; objc2-contacts 0.2.2: ^0.5.2; objc2-core-data 0.2.2: ^0.5.2; objc2-core-image 0.2.2: ^0.5.2; objc2-core-location 0.2.2: ^0.5.2; objc2-foundation 0.2.2: ^0.5.2; objc2-link-presentation 0.2.2: ^0.5.2; objc2-metal 0.2.2: ^0.5.2; objc2-quartz-core 0.2.2: ^0.5.2; objc2-symbols 0.2.2: ^0.5.2; objc2-ui-kit 0.2.2: ^0.5.2; objc2-uniform-type-identifiers 0.2.2: ^0.5.2; objc2-user-notifications 0.2.2: ^0.5.2; winit 0.30.13: ^0.5.2 |
| objc2-app-kit | 0.2.2 | 0.3.2 | accesskit_macos 0.26.3: ^0.2.0; objc2-link-presentation 0.2.2: ^0.2.2; winit 0.30.13: ^0.2.2 |
| objc2-cloud-kit | 0.2.2 | 0.3.2 | objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-contacts | 0.2.2 | 0.3.2 | objc2-core-location 0.2.2: ^0.2.2 |
| objc2-core-data | 0.2.2 | 0.3.2 | objc2-app-kit 0.2.2: ^0.2.2; objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-core-image | 0.2.2 | 0.3.2 | objc2-app-kit 0.2.2: ^0.2.2; objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-core-location | 0.2.2 | 0.3.2 | objc2-cloud-kit 0.2.2: ^0.2.2; objc2-ui-kit 0.2.2: ^0.2.2; objc2-user-notifications 0.2.2: ^0.2.2 |
| objc2-foundation | 0.2.2 | 0.3.2 | accesskit_macos 0.26.3: ^0.2.0; objc2-app-kit 0.2.2: ^0.2.2; objc2-cloud-kit 0.2.2: ^0.2.2; objc2-contacts 0.2.2: ^0.2.2; objc2-core-data 0.2.2: ^0.2.2; objc2-core-image 0.2.2: ^0.2.2; objc2-core-location 0.2.2: ^0.2.2; objc2-link-presentation 0.2.2: ^0.2.2; objc2-metal 0.2.2: ^0.2.2; objc2-quartz-core 0.2.2: ^0.2.2; objc2-symbols 0.2.2: ^0.2.2; objc2-ui-kit 0.2.2: ^0.2.2; objc2-uniform-type-identifiers 0.2.2: ^0.2.2; objc2-user-notifications 0.2.2: ^0.2.2; winit 0.30.13: ^0.2.2 |
| objc2-link-presentation | 0.2.2 | 0.3.2 | objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-metal | 0.2.2 | 0.3.2 | objc2-core-image 0.2.2: ^0.2.2; objc2-quartz-core 0.2.2: ^0.2.2 |
| objc2-quartz-core | 0.2.2 | 0.3.2 | objc2-app-kit 0.2.2: ^0.2.2; objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-symbols | 0.2.2 | 0.3.2 | objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-ui-kit | 0.2.2 | 0.3.2 | winit 0.30.13: ^0.2.2 |
| objc2-uniform-type-identifiers | 0.2.2 | 0.3.2 | objc2-ui-kit 0.2.2: ^0.2.2 |
| objc2-user-notifications | 0.2.2 | 0.3.2 | objc2-ui-kit 0.2.2: ^0.2.2 |
| orbclient | 0.3.55 | 0.4.6 | winit 0.30.13: ^0.3.47 |
| phf | 0.13.1 | 0.14.0 | accesskit_atspi_common 0.18.1: ^0.13.1 |
| phf_generator | 0.13.1 | 0.14.0 | phf_macros 0.13.1: ^0.13.1 |
| phf_macros | 0.13.1 | 0.14.0 | phf 0.13.1: ^0.13.1 |
| phf_shared | 0.13.1 | 0.14.0 | phf 0.13.1: ^0.13.1; phf_generator 0.13.1: ^0.13.1; phf_macros 0.13.1: ^0.13.1 |
| png | 0.17.16 | 0.18.1 | ico 0.5.0: ^0.17 |
| pollster | 0.4.0 | 1.0.1 | rfd 0.17.2: ^0.4 |
| quick-xml | 0.41.0 | 0.42.0 | wayland-scanner 0.31.11: ^0.41 |
| r-efi | 5.3.0, 6.0.0 | 7.1.0 | getrandom 0.3.4: ^5.1; getrandom 0.4.3: ^6 |
| read-fonts | 0.41.0 | 0.45.0 | harfrust 0.12.0: ^0.41.0; skrifa 0.44.0: ^0.41.0 |
| redox_syscall | 0.4.1, 0.5.18 | 0.9.4 | parking_lot_core 0.9.12: ^0.5; winit 0.30.13: ^0.4.1 |
| rustc-hash | 1.1.0 | 2.1.3 | naga 30.0.1: ^1.1; naga-types 30.0.1: ^1.1; wgpu-core 30.0.1: ^1.1 |
| rustix | 0.38.44 | 1.1.5 | calloop 0.13.0: ^0.38; calloop-wayland-source 0.3.0: ^0.38.4; smithay-client-toolkit 0.19.2: ^0.38.15; winit 0.30.13: ^0.38.4 |
| scroll | 0.12.0 | 0.13.0 | pdb2 0.10.2: ^0.12 |
| sctk-adwaita | 0.10.1 | 0.12.0 | winit 0.30.13: ^0.10.1 |
| skrifa | 0.44.0 | 0.48.0 | epaint 0.36.2: ^0.44.0; glifo 0.2.0: ^0.44.0 |
| smithay-client-toolkit | 0.19.2, 0.20.0 | 0.21.1 | sctk-adwaita 0.10.1: ^0.19.0; smithay-clipboard 0.7.3: ^0.20.0; winit 0.30.13: ^0.19.2 |
| smol_str | 0.2.2 | 0.3.6 | winit 0.30.13: ^0.2.0 |
| strict-num | 0.1.1 | 0.2.0 | tiny-skia-path 0.11.4: ^0.1 |
| syn | 2.0.119 | 3.0.6 | enumflags2_derive 0.7.12: ^2.0; enumn 0.1.14: ^2.0.46; jni-macros 0.22.4: ^2.0; jni-sys-macros 0.4.1: ^2; num_enum_derive 0.7.6: ^2; phf_macros 0.13.1: ^2; pin-project-internal 1.1.13: ^2.0.1; thiserror-impl 1.0.69: ^2.0.87; tracing-attributes 0.1.31: ^2.0; windows-implement 0.60.2: ^2.0; windows-interface 0.59.3: ^2.0; zbus-lockstep-macros 0.5.2: ^2.0; zerocopy-derive 0.8.60: ^2.0.46 |
| thiserror | 1.0.69 | 2.0.21 | calloop 0.13.0: ^1.0.7; ndk 0.9.0: ^1.0.23; smithay-client-toolkit 0.19.2: ^1.0.30 |
| thiserror-impl | 1.0.69 | 2.0.21 | thiserror 1.0.69: =1.0.69 |
| tiny-skia | 0.11.4 | 0.12.0 | sctk-adwaita 0.10.1: ^0.11 |
| tiny-skia-path | 0.11.4 | 0.12.0 | tiny-skia 0.11.4: ^0.11.4 |
| vello_common | 0.1.0 | 0.3.0 | glifo 0.2.0: ^0.1.0; vello_cpu 0.1.0: ^0.1.0 |
| vello_cpu | 0.1.0 | 0.3.0 | epaint 0.36.2: ^0.1.0 |
| wasi | 0.11.1+wasi-snapshot-preview1 | 0.14.7+wasi-0.2.4 | getrandom 0.2.17: ^0.11 |
| wasip2 | 1.0.4+wasi-0.2.12 | 2.0.1+wasi-0.2.12 | getrandom 0.3.4: ^1 |
| wayland-protocols-experimental | 20250721.0.1 | 20251230.0.3 | smithay-client-toolkit 0.20.0: ^20250721.0.1 |
| weezl | 0.1.12 | 0.2.1 | tiff 0.11.3: ^0.1.10 |
| windows_aarch64_gnullvm | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_aarch64_msvc | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_i686_gnu | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_i686_gnullvm | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_i686_msvc | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_x86_64_gnu | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_x86_64_gnullvm | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows_x86_64_msvc | 0.52.6 | 0.53.1 | windows-targets 0.52.6: ^0.52.6 |
| windows-collections | 0.3.2 | 0.100.0 | windows 0.62.2: ^0.3.2 |
| windows-core | 0.62.2 | 0.100.0 | accesskit_windows 0.32.1: ^0.62.0; wgpu-hal 30.0.1: ^0.62; windows 0.62.2: ^0.62.2; windows-collections 0.3.2: ^0.62.2; windows-future 0.3.2: ^0.62.2; windows-numerics 0.3.1: ^0.62.2 |
| windows-future | 0.3.2 | 0.100.0 | windows 0.62.2: ^0.3.2 |
| windows-implement | 0.60.2 | 0.100.0 | windows-core 0.62.2: ^0.60.2 |
| windows-interface | 0.59.3 | 0.100.0 | windows-core 0.62.2: ^0.59.3 |
| windows-link | 0.2.1 | 0.100.0 | generator 0.8.10: >=0.1, <=0.2; gethostname 1.1.0: ^0.2.1; jni 0.22.4: ^0.2; libloading 0.8.9: ^0.2; parking_lot_core 0.9.12: ^0.2.0; windows-core 0.62.2: ^0.2.1; windows-future 0.3.2: ^0.2.1; windows-numerics 0.3.1: ^0.2.1; windows-result 0.4.1: ^0.2.1; windows-strings 0.5.1: ^0.2.1; windows-sys 0.61.2: ^0.2.1; windows-targets 0.53.5: ^0.2.1; windows-threading 0.2.1: ^0.2.1 |
| windows-numerics | 0.3.1 | 0.100.0 | windows 0.62.2: ^0.3.1 |
| windows-result | 0.4.1 | 0.100.0 | generator 0.8.10: >=0.3.1, <=0.4; windows-core 0.62.2: ^0.4.1 |
| windows-strings | 0.5.1 | 0.100.0 | windows-core 0.62.2: ^0.5.1 |
| windows-sys | 0.52.0, 0.59.0, 0.60.2 | 0.61.2 | arboard 3.6.1: >=0.52.0, <0.61.0; glutin 0.32.3: ^0.52; glutin_egl_sys 0.7.1: ^0.52; ring 0.17.14: ^0.52; rustix 0.38.44: >=0.52, <=0.59; winit 0.30.13: ^0.52.0 |
| windows-targets | 0.52.6 | 0.53.5 | windows-sys 0.52.0: ^0.52.0; windows-sys 0.59.0: ^0.52.6 |
| windows-threading | 0.2.1 | 0.100.0 | windows-future 0.3.2: ^0.2.1 |
| wit-bindgen | 0.57.1 | 0.62.0 | wasip2 1.0.4+wasi-0.2.12: ^0.57.1 |
| x11rb | 0.13.2 | 0.14.0 | arboard 3.6.1: ^0.13; winit 0.30.13: ^0.13.0 |
| x11rb-protocol | 0.13.2 | 0.14.0 | x11rb 0.13.2: ^0.13.2 |
| xml-rs | 0.8.29 | 1.0.0 | gl_generator 0.14.0: ^0.8 |
| zbus-lockstep | 0.5.2 | 0.7.0 | atspi-common 0.13.0: ^0.5.1; zbus-lockstep-macros 0.5.2: ^0.5.2 |
| zbus-lockstep-macros | 0.5.2 | 0.7.0 | atspi-common 0.13.0: ^0.5.1 |

Проверено 432 имён пакетов (431 в lockfile, 22 прямых объявлений); 104 пакетов сохраняют старые транзитивные экземпляры.

## Воспроизведение

Новый аудит: ./scripts/audit-dependencies.ps1 -Refresh; результаты — target/dependency-audit/packages.json. Без -Refresh скрипт продолжает текущий снимок. Полная проверка: bash scripts/check.sh; она включает Clippy и тесты с all/default/no-default features, rustdoc, матрицу theme-kit и persistence окна.

## Итог проверки

2026-10-06, Windows x64/MSVC, Rust 1.99.0: полный `bash scripts/check.sh` завершился с кодом 0 и итоговым `OK`. Прошли fmt, Clippy всех targets с `-D warnings` и тесты/doctests с all/default/no-default features; rustdoc с `-D warnings`; базовая конфигурация и все отдельные features egui-theme-kit; egui-window с egui/persistence и serde,egui/persistence. Проверялись окончательные Cargo.lock и обновлённые path-зависимости, включая zeroize 1.9.1.

Ручные тесты и замеры, помеченные ignored, не запускались; другие платформы этим прогоном не проверялись. Результаты соседних библиотек и проверка публикуемого состава useful-lib описаны в [PATH-DEPENDENCY-AUDIT.md](PATH-DEPENDENCY-AUDIT.md).
