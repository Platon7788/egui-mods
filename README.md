# egui-custom-mods

Workspace of focused UI components for **[egui](https://github.com/emilk/egui) 0.38**,
ported and rearchitected from a Dear ImGui codebase for a reverse-engineering
tool (VectRE). Every crate has a README and a CHANGELOG; most widget crates also
have an `examples/` demo (`egui-menu` is shown in the `egui-host` demo, `egui-popup`
in the `egui-hint` overlay demo). Crates are pulled in via `path`-deps (all are
`publish = false`); a widget crate brings along only `egui-mods-core` plus the
few siblings it builds on (`egui-vtree` → `egui-vtable`;
`egui-docking` → `egui-tabs` + `egui-window` + `egui-popup`;
`egui-tabs` / `egui-modal` / `egui-graph` / `egui-listing` / `egui-hex` /
`egui-prof` → `egui-icons`; `egui-prof` → `egui-vtable` + `egui-vtree` +
`../useful-lib/prof-core` / `prof-symbols`; `egui-listing` / `egui-hex` /
`egui-graph` / `code-editor` → `egui-hint` (+ `egui-popup`, except `egui-graph`);
`egui-graph` → `egui-listing` only with its `listing` feature, `egui-listing` →
`../useful-lib/disasm-knowledge` only with its `knowledge` feature). The
dependency graph is generated from `cargo metadata` in
[docs/INVENTORY.md](docs/INVENTORY.md).

## Documentation

- [docs/INVENTORY.md](docs/INVENTORY.md) — logical inventory (in Russian): dependency graph,
  a card per crate (features, API, demos, limits), capability matrix, document map,
  discrepancies found.
- [docs/NEXT.md](docs/NEXT.md) — open items only; start here when resuming work.
- [AGENTS.md](AGENTS.md) — project rules and the crate layout for contributors and agents.

Layers (a group-level view of the same graph; an arrow means "depends on"). The
Theme ↔ Profiler loop exists only because the `prof-viewer` application uses
`egui-theme-kit`, which bridges to `egui-prof` behind a feature:

```mermaid
graph TD
  core["Core"]
  theme["Theme"]
  ovl["Overlays"]
  tbl["Tables and trees"]
  nav["Navigation"]
  win["Windows and host"]
  spec["Specialised widgets"]
  prof["Profiler"]
  ext["useful-lib (sibling repo)"]
  nav --> core
  ovl --> core
  tbl --> core
  win --> core
  win --> nav
  win --> ovl
  win --> ext
  spec --> core
  spec --> ovl
  spec --> ext
  prof --> core
  prof --> tbl
  prof --> nav
  prof --> win
  prof --> theme
  prof --> ext
  theme --> core
  theme --> ovl
  theme --> tbl
  theme --> nav
  theme --> win
  theme --> spec
  theme --> prof
```

All 29 crates (each links to its README):

| Layer | Crate | What it gives you |
|-------|-------|-------------------|
| Core | [`egui-mods-core`](egui-mods-core/README.md) | Foundation: virtual-row clipper, interval-based multi-selection with anchor, ring/retention buffers with eviction reports, history, bookmarks, TSV export, glyph-atlas probe, WCAG contrast and color mixing, the shared overlay skin (`OverlaySkin` / `OverlayMetrics`, plus `install` / `current` as a per-`Context` fallback), single-row text with ellipsis and vertical centering, number sanitizers, hex byte formatting, close-cross painter |
| Core | [`egui-test-rig`](egui-test-rig/README.md) | Dev-only headless test harness shared by all widget tests: context with a controllable clock, frames with synthetic input, flattened frame output queries |
| Core | [`egui-icons`](egui-icons/README.md) | Material Symbols Rounded icons: `ICON_*` constants for the whole font, font via egui `FontProvider` (survives `set_fonts`), icon colours by action role from the theme (`egui-theme-kit` feature `icons`) |
| Core | [`egui-fonts`](egui-fonts/README.md) | Font manager: catalog of embedded fonts **by cargo feature** (`default = []`: not a byte without a feature) — UI, monospace, scripts (Hebrew, Arabic, Devanagari, Thai, …), CJK subsets, symbols/math/Nerd, mono and colour emoji; `FontSet` + one `install(&ctx, &set)` through the egui `FontProvider` (fallbacks parsed on first use, survives `set_fonts`), system/file/bytes sources, `InstallReport`; optional `bidi` layer for displayed RTL text (egui has none); optional `egui-host` feature `fonts` (`HostConfig::fonts`); demo `fonts-demo` |
| Theme | [`egui-theme`](Theme/egui-theme/README.md) | Palette core: `ThemePalette` tokens, `ThemePack`, derived colors, `Canvas` backdrop (feature `canvas`), WCAG contrast check |
| Theme | [`egui-theme-night-rider`](Theme/NightRider/README.md) | Pack NightRider: dark, muted steel accent, hex-tile canvas |
| Theme | [`egui-theme-dark-outlet`](Theme/DarkOutlet/README.md) | Pack DarkOutlet: dark, vivid blue accent, charcoal micro-texture canvas |
| Theme | [`egui-theme-slate-rider`](Theme/SlateRider/README.md) | Pack SlateRider: dark, sky blue (the native NxT palette), dot-grid canvas |
| Theme | [`egui-theme-day-rider`](Theme/DayRider/README.md) | Pack DayRider: the light pack with a full-sheet hex-network canvas |
| Theme | [`egui-theme-kit`](Theme/egui-theme-kit/README.md) | Pack registry, `ActiveTheme`, and one feature-gated bridge per widget crate (`widgets::*_theme`, `overlay_skin`); see also the [Theme overview](Theme/README.md) |
| Overlays | [`egui-popup`](egui-popup/README.md) | Popups in the shared `OverlaySkin`: `Popup` (anchored panel on `egui::Popup`, title with close cross, Esc, opt-in outside-click dismissal), `context_menu` / `menu_at` / `menu_below`, `Card` / `CardStack` (corner panels clamped to a region), `header`; demo in `egui-hint/examples/overlay_demo.rs` |
| Overlays | [`egui-hint`](egui-hint/README.md) | Hints in the shared `OverlaySkin`: content as data (`Hint`: Title/Text/Dim/Warning/Kbd), `HintCache`, `Response::hint` on `egui::Tooltip`, manual `HintAt` at the pointer or a rect, `HoverDelay`, optional interactive (selectable) hint; no repaints while idle |
| Overlays | [`egui-modal`](egui-modal/README.md) | Modal dialog with backdrop, shadow, focus trap, Enter/Esc |
| Overlays | [`egui-toast`](egui-toast/README.md) | Toast notifications: queue, info/success/warning/error, action buttons, auto-expire with hover pause, anchor corner, theme, AccessKit; no repaints while idle |
| Tables and trees | [`egui-vtable`](egui-vtable/README.md) | Virtual table: 1M rows, sort/filter/resize, `CellKind` (text/icon/checkbox/button/badge/arrow), inline editing, streaming, same-frame `filtered_len` |
| Tables and trees | [`egui-vtree`](egui-vtree/README.md) | Virtual tree on a generational arena; feature parity with `egui-vtable` (sort, filter keeping ancestors, editing) plus nesting |
| Navigation | [`egui-tabs`](egui-tabs/README.md) | Tab strip: trapezoid tabs, drag-reorder, overflow dropdown, pinned tabs, badges, status dots, keyboard (Ctrl+Tab MRU), AccessKit |
| Navigation | [`egui-nav`](egui-nav/README.md) | Navigation panel: `Sidebar` (groups, `Expanded` / `Mini` / `Hidden`, shortcuts, resizable edge), `Rail` (section rail + tree panel), `Switcher` (filterable list, recent block, `Ctrl+K`), opt-in drag-and-drop reordering, AccessKit, theme bridge; feature `serde` |
| Navigation | [`egui-menu`](egui-menu/README.md) | Menu bar on stock egui popups: data instead of callbacks (typed actions), overflow into `…` / hamburger, Windows-style keyboard (Alt / F10 tap, Left/Right, Esc with focus return), global shortcuts; sits in the `egui-host` title bar slot |
| Navigation | [`egui-radial`](egui-radial/README.md) | Circular panels: `Orbit`, `Fan`, `HexOrbit`, `HexField`, `Wheel` with `show` / `show_in` / `show_hud` / `show_popup` placements, actions, switches, steppers, gauges, hold-to-confirm, single-Tab-stop keyboard, AccessKit, theme bridge, public `Arrangement` trait; independent of `egui-nav`; opt-in capabilities, no repaints while idle; feature `serde` |
| Windows and host | [`egui-window`](egui-window/README.md) | Floating tool window: drag, resize, collapse, snapping, themeable, persistable state (feature `serde`) |
| Windows and host | [`egui-docking`](egui-docking/README.md) | IDE-style docking on `egui-tabs` + `egui-window`: split tree with tab groups, floating windows, drag & drop with drop targets and preview, maximize, serializable layout (feature `serde`); docking is opt-in (off by default, per-panel deny) |
| Windows and host | [`egui-host`](egui-host/README.md) | Windows app host (winit + wgpu DX12 → WARP): event-driven loop with zero idle frames, frame pacing, borderless chrome, tray (`tray`, default), wakeups from any thread, opt-in system font fallbacks (`system-fonts`) |
| Specialised widgets | [`egui-listing`](egui-listing/README.md) | Disassembly listing for millions of lines: xref arrows, token-aware navigation, IDA hotkeys, wrapped comments, public token colors, optional x86 semantic layer (feature `knowledge`) |
| Specialised widgets | [`egui-graph`](egui-graph/README.md) | Graph engine: Sugiyama layout, orthogonal routing, camera, minimap, LOD, DOT/SVG export, `listing` bridge for CFG nodes |
| Specialised widgets | [`egui-hex`](egui-hex/README.md) | Hex viewer/editor: read-only source + patch overlay, holes, regions, overview, inspector, masked search, grouped undo, goto expressions (feature `serde`) |
| Specialised widgets | [`code-editor`](code-editor/README.md) | TextEdit-based code editor: 16 syntax languages (incl. C), custom highlighting, line numbers, markers, find/replace, checked edits, read-only selection, a virtualized read-only view for megabyte documents (`ViewMode::Virtual`), host symbol links (`SemanticSpan`, `EditorHooks`) with hints and events, occurrence highlight, decorations, inline text, gutter labels, `host_keys` and a theme bridge |
| Profiler | [`egui-prof`](egui-prof/README.md) | Instrumentation profiler panel over `useful-lib/prof-core`: LOD timeline for 10M+ zones, frame bar, minimap, stats, call tree, flame graph, messages, insights, find zone, compare, locks; event-driven live mode (`with_live`) |
| Profiler | [`prof-viewer`](prof-viewer/README.md) | Standalone profiler window: live sessions of other processes over shared memory (`prof-shm`), `.prof` files, tabs, theme packs |

Sibling repository: `egui-prof`, `prof-viewer` and `egui-host` (feature `prof`) take
path-dependencies on `../useful-lib` (`prof-core`, `prof-symbols`, `prof-shm`,
`prof-alloc`); `egui-listing` (feature `knowledge`) on `../useful-lib/disasm-knowledge`.
Check out `useful-lib` next to this repository.

## Stack

- Rust 1.100+ (edition 2024, resolver 3; Rust 1.101.0 is pinned in `rust-toolchain.toml`)
- `egui = "0.38.1"`, `epaint = "0.38.1"`, `emath = "0.38.1"` (a consumer pinned to `=0.38.0` must move to 0.38.1)
- `unsafe_code = "deny"` by default; narrowly scoped exceptions require a concrete
  benefit over a safe alternative and documented safety invariants (see `AGENTS.md`)

The workspace keeps `Cargo.lock` for reproducible demo and `prof-viewer` builds.
Applications using these libraries through path dependencies resolve their own lockfile.

## Build & check

```bash
bash scripts/check.sh          # fmt, clippy/tests (all/default/no-default features), rustdoc -D warnings,
                               # theme-kit feature matrix, egui-host system-fonts isolation,
                               # egui/persistence build
bash scripts/check.sh --quick  # fmt + clippy + tests
```

The gate needs the sibling `../useful-lib` checkout (profiler crates) and, for `prof-shm`,
the C core `xipc` 3.x (`XIPC_SOURCE_DIR` or `XIPC_SDK_PREFIX`; by default the script looks
for `../../VsProjects/xhook/ipc`). It also checks that `egui-radial` and `egui-nav`
stay independent of each other. `scripts/audit-dependencies.ps1` checks the registry dependencies against crates.io.
The disk is shared with other projects: the script cleans `target` above
`CHECK_TARGET_LIMIT_GB` (default 40); see `AGENTS.md` for the disk budget.

## Run demos

```bash
cargo run -p egui-vtable  --example vtable-demo  --release
cargo run -p egui-vtable  --example streaming    --release   # streaming source, 100k+ rows/s
cargo run -p egui-vtree   --example vtree-demo   --release
cargo run -p egui-listing --example listing-demo --release
cargo run -p egui-graph   --example graph-demo   --release
cargo run -p egui-hex     --example hex-demo     --release
cargo run -p code-editor  --example code-editor-demo --release   # CODE_EDITOR_SCENE=c-readonly: C viewer
cargo run -p code-editor  --example custom_highlighter --release
cargo run -p egui-hint    --example overlay-demo --release       # hints + popups, every theme pack
cargo run -p egui-fonts   --example fonts-demo --features demo --release   # FONTS_DEMO_SCENE=ui|mono|scripts|bidi|cjk|emoji|symbols|mixed|align|report
cargo run -p egui-tabs    --example tabs-demo    --release
cargo run -p egui-tabs    --example tabs-styles  --release
cargo run -p egui-nav     --example nav-demo     --release
cargo run -p egui-radial  --example radial-demo  --release
cargo run -p egui-modal   --example modal-demo   --release
cargo run -p egui-toast   --example toast-demo   --release
cargo run -p egui-window  --example window-demo  --release
cargo run -p egui-docking --example dock-demo  --release
cargo run -p egui-docking --example fixed_splitter --release   # standalone splitter, no dock
cargo run -p egui-host    --example demo         --release   # Windows host (needs default `tray`); egui-menu is shown here
cargo run -p egui-host    --example startup      --release   # cold-start timing (main → create → first frame)
cargo run -p egui-prof    --example prof-demo    --release
cargo run -p prof-viewer --release                       # external profiler window
cargo run -p egui-prof    --example prof-demo    --release -- --shm   # demo streaming into prof-viewer
cargo run -p egui-mods-core --example filter-bar-demo --release
cargo run -p egui-theme   --example theme-demo   --release
cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,widgets --release
```

Demos read optional environment variables (a screenshot path, a scene, a theme pack),
for example `CODE_EDITOR_SCENE`, `HEX_DEMO_SCENE`, `OVERLAY_DEMO_SCENE`, `GRAPH_DEMO_SCENE`,
`NAV_DEMO_*`, `RADIAL_DEMO_*`; they are listed in the README of each crate and in
[docs/INVENTORY.md](docs/INVENTORY.md). `egui-prof`, `prof-viewer` and part of `egui-host`
need the sibling `../useful-lib` checkout.

## Non-goals

- We do **not** wrap `egui_extras::TableBuilder`; it does not scale to 100k+
  rows and does not draw grid lines or a real scrollbar.
- We do **not** own row/tree/listing data — the consumer's storage is the
  source of truth. State the widget keeps (selection, sort, scroll, editing
  buffer) lives in a `*State` you own too, so it survives your app's own
  restructuring.

## License

The code is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Font files bundled in `egui-fonts` keep their own licences (OFL-1.1, Apache-2.0, MIT); see
[egui-fonts/NOTICE](egui-fonts/NOTICE).
