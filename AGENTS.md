# egui-custom-mods

## Stack
- Rust 1.99.0, edition 2024, resolver 3; `egui`/`epaint`/`emath` 0.37 (consumer VectRE pins `=0.37.0`).
- Windows-first; consumer VectRE uses these crates via `path`-deps (all crates `publish = false`).
- `unsafe_code = "deny"` workspace-wide; justified uses may opt in locally (see Rules).

## Build & test
- Before calling work done: `bash scripts/check.sh` (fmt, clippy `-D warnings` and tests with all/default/no-default features, rustdoc `-D warnings`, theme-kit feature matrix, egui-host `system-fonts` isolation, egui-window with `egui/persistence`). Fast loop: `bash scripts/check.sh --quick`.
- Disk budget: the drive is shared with other projects. `[profile.dev]` keeps `debug = "line-tables-only"` (deps: none) — every `tests/*.rs` is a separate exe, and full debuginfo made one gate ~55 GB (now ~30 GB from clean). `check.sh` runs with `CARGO_INCREMENTAL=0`, cleans `target` above `CHECK_TARGET_LIMIT_GB` (40: one full gate from clean is ~30 GB, so the next gate reuses it; stale artifacts then trigger a clean) and prints the final size. Prefer adding tests to an existing `tests/*.rs` over a new file; while iterating, run gate-shaped commands (`CARGO_INCREMENTAL=0 cargo test --workspace --all-features --test <name>`) so artifacts are reused by the gate instead of duplicated by a different feature set.
- Headless UI tests use the dev-only `egui-test-rig` (`Rig`: controllable clock, warm-up, modifier sync; `FrameOutput` queries; `ev::*` input builders). It clears texture deltas before returning, so asserts never panic inside `TexturesDelta::drop`. Don't write a new local `struct Rig`/`RawInput` loop — extend the rig if something is missing.

## Layout
- `egui-mods-core` — shared foundation (clipper, interval selection, ring/retention buffers, history, bookmarks, TSV incl. the bounded atomic `BoundedTsv`, glyph-atlas probe) plus small shared helpers: `nav` (list keyboard navigation), `pointer` (first release of the frame), `mask` (pointer-equal row/node masks), `color` (WCAG contrast, `blend_opaque`/`with_alpha`/`mix_toward`), `text` (`elided_job`, ink/line vertical centering, font zoom step), `sanitize` (`finite_or`/`non_negative_or`/`positive_or`/`clamp_or`, `f32`+`f64`), `fmt` (hex bytes), `paint` (`cross`), `chrome` (shared title-bar metrics/painting for `egui-window` and `egui-modal`), `input` (`filter_button_activation` — keyboard fake-click filter), `filter_bar` (table/tree filter field), `shortcut` (`consume_first` — the shared global item-shortcut policy of `egui-menu`/`egui-nav`). Depends only on `egui` (+ `smol_str`).
- `egui-test-rig` — dev-only headless test harness used by every widget crate's tests (`[dev-dependencies]` only).
- `code-editor` (Rust import `code_editor`) — TextEdit-based editor, 15 syntax languages + plain/custom, retained line/layout cache, gutter/markers and literal find/replace; `egui-theme-kit` feature `code-editor` provides its theme bridge. Whole-document layout/undo are not virtualized.
- `egui-vtable`, `egui-vtree` (parity + nesting; shares paint/layout via `egui_vtable::paint`/`layout`), `egui-listing`, `egui-graph` (`listing` feature bridge reuses the listing's public token colors `token_color`/`gap_color`/`token_underline`), `egui-hex`, `egui-tabs`, `egui-modal`, `egui-toast`, `egui-window`, `egui-menu` (полоса меню: данные вместо колбэков, переполнение в «…», Alt/F10, сочетания; слот `egui_host::chrome::title_bar_with`), `egui-icons` (значки Material Symbols — вместо внешнего `egui_material_icons`), `egui-nav` (панели навигации: `Sidebar` — группы, режимы `Expanded`/`Mini`/`Hidden`, сочетания клавиш, ширина `Panel` из `NavOutput::width`; `Rail` — рейка разделов и панель дерева раздела; перетаскивание порядка (opt-in, порядок применяет приложение); `Switcher` — плоский список пунктов с фильтром, «Недавние», `Ctrl+K`; мост темы `nav` в `egui-theme-kit`; подключение в Vailcore — `docs/NAV-VAILCORE-INTEGRATION.md`).
- `egui-radial` — круговые панели на общем движке; самостоятелен (зависит только от `egui`, `egui-mods-core`, `smallvec`; от `egui-nav` не зависит). Этапы 1–4 готовы: виды `Orbit`, `Fan` (этап 3: огранённые ячейки веером из угла, хаб-восьмиугольник, карточка, дети плашками или вторым рядом, авто-угол по хабу, перенос и закрепление), `HexOrbit` (12 сот вокруг карточки хаба) и `HexField` (до 37 сот: лупа, параллакс, opt-in тяга `pan` и слоты `slots`/`SlotRequested`) и размещения `show`/`show_in`/`show_hud`/`show_popup` (HUD над живым миром: пустое место пропускает ввод, рамка `Host`, закрепление `Pinning`), узлы-действия/переключатели/шаги/индикаторы, `hold_to_confirm`, живые значения, клавиатура и AccessKit, мост темы `radial` в `egui-theme-kit`. Ревью этапа 3 (Task 10) и публикация `Arrangement` (Task 12: модуль `egui_radial::arrange`, `CustomView` не публикуется) выполнены. Колесо (этап 4: вид `Wheel`, открытие командой `show_popup`, жест «нажал — смахнул — отпустил», режим «щелчком», дети плитками или выносками, клавиатура; ревью Task 21 выполнено). Приёмка веера и колеса в реальном окне проведена (Task 9, Task 20; сценарии съёмки — `scripts/radial-acceptance/`, двигают настоящую мышь), стресс 10⁶ в release пройден, подложка колеса `Wheel::plate` и `FocusLoss` для popup, правки по ручной проверке демо (09.11.2026: отметка переключателя и значение индикатора в секторе колеса, карточка короткой страницы веера) внесены; аудит надёжности и отзывчивости (09.11.2026: подложка колеса в `show_in` и при раскрытии, горячий сектор при смене состава, враждебные прогоны в `tests/stress.rs`) проведён. Открыто — `docs/NEXT.md` (раздел egui-radial): касание на железе, DPI 125/150 % в реальном окне (проверено только `RADIAL_DEMO_PPP`), Narrator, замеры CPU окна на свободной машине; вид v7 веера в узких панелях и `FAN_BASE` — решения пользователя, не менять; план — `docs/superpowers/plans/2026-11-03-egui-radial-stage34.md` (задачи 1–22 выполнены). Справка: `egui-radial/README.md`, сценарии и Vailcore — `docs/RADIAL-INTEGRATION.md`, спека — `docs/superpowers/specs/2026-11-01-egui-radial-design.md`.
- `egui-host` — Windows app host (winit + wgpu DX12 → WARP, event-driven loop, pacing, borderless chrome, tray; opt-in `system-fonts`); README in Russian.
- `egui-docking` — IDE-style docking on `egui-tabs` + `egui-window` (split tree of tab groups, floating windows, drop targets, `DockLayout` serde); docking is opt-in (`DockConfig::docking_enabled`, off by default; panels can deny it). Hooks it relies on: `TabControl::drag_source`/`cancel_drag`, `WindowPanel::body_margin`.
- `egui-prof` — profiler panel over `../useful-lib/prof-core` (views, background analysis jobs, event-driven `with_live`).
- `prof-viewer` — standalone profiler app: `prof-shm` live sessions (Windows) + `.prof` files, tabs (`egui-tabs`), theme packs.
- `Theme/egui-theme` palette core; `Theme/egui-theme-kit` registry + widget-theme bridges (`widgets::*_theme`; borderless window chrome is `egui-host::chrome`); packs `NightRider`, `DarkOutlet`, `SlateRider`, `DayRider`.
- `docs/NEXT.md` — **start here when resuming**: open items only (profiler: call graph, viewer docking; eframe/glow #8461; native QA; consumer adoption) and links to the profiler spec in `../useful-lib/prof-core/docs/`.
- `docs` — `LISTING-SPEC.md`, the graph/hex design specs (`docs/superpowers/specs/`), the VectRE DOCK-1/HOST-1 contract and host audit, and consumer feedback files `*-FEEDBACK.md` (edited by the consumer side too; never `git add -A` them blindly).

## Rules
- `unsafe` is permitted when it is genuinely useful and demonstrably better and more correct for the specific case than a safe alternative. Explain the benefit (measure performance claims), keep the unsafe scope minimal, and document the safety invariants and why they hold in a Russian `// SAFETY:` comment. Use narrowly scoped `#[allow(unsafe_code)]`; do not enable it across a whole crate. Document safety requirements of public unsafe APIs with `# Safety`.
- Every crate keeps an accurate `README.md` and a `CHANGELOG.md` (section «Не выпущено», Russian).
- Colors are configurable through the crate's theme struct (`TabTheme`, `WindowTheme`, …); palette mapping lives in `egui-theme-kit` bridges, not in widget crates.
- Code comments/docs in Russian; READMEs in English.
- Text vertical centering: `egui_mods_core::text` — by ink (`ink_center_y`, `Galley::mesh_bounds`) for single glyphs/icons/text in a closed frame; by row metrics (`line_center_y`, `Galley::rect`) for titles/labels that must share a baseline.
- Numbers from public config/theme/state fields go through `egui_mods_core::sanitize` (NaN/∞/negative); a helper moves to `egui-mods-core` only once it is duplicated in ≥ 2 crates.

## This project has an xflow brain

These blocks may be injected above your prompt. They are not decoration:

- **`## Learned rules`** — standing instructions this workspace accumulated from actual corrections. Treat them as the user's own words unless the user says otherwise in this session.
- **`## Recalled memory`** — facts remembered from earlier sessions. They were true when written. If one names a file, symbol or flag, confirm it still exists before acting on it; **the code wins over the memory**, and a memory that turns out wrong is worth saying so.
- **`## Active change`** — the open contract for this workspace, if any. Work that change; do not start a parallel plan. It is an agreement, not a memory: the code is not true until the change is archived.

None of these blocks means the topic is settled — they are a head start, not a verdict.

A sessionStart brief that already showed `## Learned rules` or `## Active change` is orientation, not the packet for this task. Call `mcp_xflow_recall` or `xflow_recall` once with the user's current task when that tool exists; otherwise run `xflow context`. If neither the tool nor the command returns a packet, work without the brain. At the end of a turn that resolved something non-obvious, call `xflow_learn` or `mcp_xflow_learn` unless a Stop hook already ran.

A task that spans several steps, or that another harness will continue, needs an open change: `xflow change new <id>`, write the markdown, tick `tasks.md` yourself. Do not run `xflow change archive` — ask the human.

`/xflow` shows the current brain state. `xflow doctor` checks this project's wiring and reports what is stale.

<!-- Regenerated by `xflow doctor --fix` while the stamp below matches this file.
Edit anything above and the file becomes yours — xflow stops touching it. -->
<!-- xflow-generated: 66bbf136f72a2c9f -->
