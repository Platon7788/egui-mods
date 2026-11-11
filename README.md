# egui-custom-mods

Workspace of focused UI components for **[egui](https://github.com/emilk/egui) 0.37**,
ported and rearchitected from a Dear ImGui codebase for a reverse-engineering
tool (VectRE). Every crate has a README and a CHANGELOG; every widget crate
also has an `examples/` demo. Crates are pulled in via `path`-deps (all are
`publish = false`); a widget crate brings along only `egui-mods-core` plus the
few siblings it builds on (`egui-vtree` → `egui-vtable`, `egui-tabs` →
`egui-modal`, `egui-docking` → `egui-tabs` + `egui-window`, `egui-prof` →
`egui-vtable` + `egui-vtree` + `egui-tabs` + `../useful-lib/prof-core` /
`prof-symbols`; `egui-graph` → `egui-listing` only with its `listing` feature,
`egui-listing` → `../useful-lib/disasm-knowledge` only with its `knowledge`
feature).

| Crate | What it gives you |
|-------|-------------------|
| [`egui-mods-core`](egui-mods-core/) | Foundation: virtual-row clipper, interval-based multi-selection with anchor, ring/retention buffers with eviction reports, history, bookmarks, TSV export, glyph-atlas probe, WCAG contrast and color mixing, the shared overlay skin (`OverlaySkin` / `OverlayMetrics`), single-row text with ellipsis and vertical centering, number sanitizers, hex byte formatting, close-cross painter |
| [`egui-test-rig`](egui-test-rig/) | Dev-only headless test harness shared by all widget tests: context with a controllable clock, frames with synthetic input, flattened frame output queries |
| [`egui-vtable`](egui-vtable/) | Virtual table: 1M rows, sort/filter/resize, `CellKind` (text/icon/checkbox/button/badge/arrow), inline editing, same-frame `filtered_len` |
| [`egui-vtree`](egui-vtree/) | Virtual tree on a generational arena; feature parity with `egui-vtable` (sort, filter keeping ancestors, editing) plus nesting |
| [`egui-listing`](egui-listing/) | Disassembly listing for millions of lines: xref arrows, token-aware navigation, IDA hotkeys, wrapped comments, public token colors |
| [`egui-graph`](egui-graph/) | Graph engine: Sugiyama layout, orthogonal routing, camera, minimap, LOD, DOT/SVG export, `listing` bridge for CFG nodes |
| [`egui-popup`](egui-popup/) | Popups in the shared `OverlaySkin`: `Popup` (anchored panel on `egui::Popup`, title with close cross, Esc, opt-in outside-click dismissal), `context_menu`, `Card` / `CardStack` (corner panels clamped to a region), `header`; demo in `egui-hint/examples/overlay_demo.rs` |
| [`egui-hint`](egui-hint/) | Hints in the shared `OverlaySkin`: content as data (`Hint`: Title/Text/Dim/Warning/Kbd), `HintCache`, `Response::hint` on `egui::Tooltip`, manual `HintAt` at the pointer or a rect, optional interactive (selectable) hint; no repaints while idle |
| [`egui-hex`](egui-hex/) | Hex viewer/editor: read-only source + patch overlay, holes, regions, overview, inspector, masked search, grouped undo, goto expressions |
| [`code-editor`](code-editor/) | TextEdit-based code editor: 16 syntax languages (incl. C), custom highlighting, line numbers, markers, find/replace, checked edits, read-only selection, a virtualized read-only view for megabyte documents (`ViewMode::Virtual`), host symbol links with hints and events, occurrence highlight, decorations, inline text, gutter labels, host keys and a theme bridge |
| [`egui-modal`](egui-modal/) | Modal dialog with backdrop, shadow, focus trap, Enter/Esc |
| [`egui-toast`](egui-toast/) | Toast notifications: queue, info/success/warning/error, action buttons, auto-expire with hover pause, anchor corner, theme, AccessKit; no repaints while idle |
| [`egui-menu`](egui-menu/) | Menu bar on stock egui popups: data instead of callbacks (typed actions), overflow into `…` / hamburger, Windows-style keyboard (Alt / F10 tap, Left/Right, Esc with focus return), global shortcuts; sits in the `egui-host` title bar slot |
| [`egui-nav`](egui-nav/) | Navigation panel: `Sidebar` with groups, nested items, badges, pinned bottom group, `Expanded` / `Mini` (icon rail on the same axis) / `Hidden` modes, item shortcuts, resizable edge, single-Tab-stop keyboard, AccessKit, theme bridge; `Rail` (section rail + tree panel of the active section); `Switcher` (flat filterable item list with a recent block, hint bar and `Ctrl+K`); drag-and-drop reordering; opt-in capabilities, no repaints while idle |
| [`egui-radial`](egui-radial/) | Circular panels: `Orbit` (ring of nodes around a hub) with `show`, `show_in`, `show_hud` (permanent layer over a live world: empty space passes clicks, drags and the wheel through, movable, host frame, pinning to anchors) and `show_popup` (palette at a point); actions, switches, steppers, gauges, hold-to-confirm, live badges/progress, size classes (`Full`/`Compact`/`Tiny`/`Hub`), single-Tab-stop keyboard, AccessKit, theme bridge; independent of `egui-nav`; honeycomb views `HexOrbit` (12 cells around a hub card) and `HexField` (up to 37 cells with magnifier lens, parallax, opt-in drag-to-pan and free slots); the `Fan` view (faceted cells fanned out of a corner hub, children as plates or a second row), the public `Arrangement` trait (`egui_radial::arrange`) and the `Wheel` view (octagonal pie menu opened by an application command, with a press-swipe-release gesture, click mode, children as tiles; built, reviewed, stress-tested and accepted in a real window, without a mock-up comparison); opt-in capabilities, no repaints while idle |
| [`egui-icons`](egui-icons/) | Material Symbols Rounded icons: `ICON_*` constants for the whole font, font via egui `FontProvider` (survives `set_fonts`), icon colours by action role from the theme (`egui-theme-kit` feature `icons`) |
| [`egui-tabs`](egui-tabs/) | Tab strip: trapezoid tabs, drag-reorder, overflow dropdown, pinned tabs, badges, status dots, keyboard (Ctrl+Tab MRU), AccessKit |
| [`egui-window`](egui-window/) | Floating tool window: drag, resize, collapse, snapping, themeable, persistable state |
| [`egui-docking`](egui-docking/) | IDE-style docking on `egui-tabs` + `egui-window`: split tree with tab groups, floating windows, drag & drop with drop targets and preview, maximize, serializable layout; docking is opt-in (off by default, per-panel deny) |
| [`egui-host`](egui-host/) | Windows app host (winit + wgpu DX12 → WARP): event-driven loop with zero idle frames, frame pacing, borderless chrome, tray (`tray`, default), wakeups from any thread, opt-in system font fallbacks (`system-fonts`) |
| [`egui-prof`](egui-prof/) | Instrumentation profiler panel over `useful-lib/prof-core`: LOD timeline for 10M+ zones, frame bar, minimap, stats, call tree, flame graph, messages, insights, find zone, compare, locks; event-driven live mode (`with_live`) |
| [`prof-viewer`](prof-viewer/) | Standalone profiler window: live sessions of other processes over shared memory (`prof-shm`), `.prof` files, tabs, theme packs |
| [`Theme/`](Theme/) | `egui-theme` palette core + `egui-theme-kit` (registry, widget bridges) + packs NightRider / DarkOutlet / SlateRider / DayRider (WCAG AA text contrast, tested) |

## Stack

- Rust 1.99.0 (edition 2024, resolver 3; pinned in `rust-toolchain.toml`)
- `egui = "0.37.0"`, `epaint = "0.37.0"`, `emath = "0.37.0"` (consumer pins `=0.37.0`)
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

## Run demos

```bash
cargo run -p egui-vtable  --example vtable-demo  --release
cargo run -p egui-vtree   --example vtree-demo   --release
cargo run -p egui-listing --example listing-demo --release
cargo run -p egui-graph   --example graph-demo   --release
cargo run -p egui-hex     --example hex-demo     --release
cargo run -p code-editor --example code-editor-demo --release
cargo run -p egui-tabs    --example tabs-demo    --release
cargo run -p egui-modal   --example modal-demo   --release
cargo run -p egui-toast   --example toast-demo   --release
cargo run -p egui-window  --example window-demo  --release
cargo run -p egui-docking --example dock-demo  --release
cargo run -p egui-docking --example fixed_splitter --release   # standalone splitter, no dock
cargo run -p egui-host    --example demo         --release   # Windows host (needs default `tray`)
cargo run -p egui-prof    --example prof-demo    --release
cargo run -p prof-viewer --release                       # external profiler window
cargo run -p egui-prof    --example prof-demo    --release -- --shm   # demo streaming into prof-viewer
cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,widgets --release
```

## Non-goals

- We do **not** wrap `egui_extras::TableBuilder`; it does not scale to 100k+
  rows and does not draw grid lines or a real scrollbar.
- We do **not** own row/tree/listing data — the consumer's storage is the
  source of truth. State the widget keeps (selection, sort, scroll, editing
  buffer) lives in a `*State` you own too, so it survives your app's own
  restructuring.
