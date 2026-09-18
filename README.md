# egui-custom-mods

Workspace with five focused UI components for **[egui](https://github.com/emilk/egui) 0.36**,
ported and rearchitected from a Dear ImGui codebase for a reverse-engineering
tool (VectRE). Each crate is independent, has an `examples/demo.rs`, and can
be pulled in via a `path`-dep without dragging the others along.

| Crate | What it gives you |
|-------|-------------------|
| [`egui-mods-core`](egui-mods-core/) | Foundation: virtual-row clipper, multi-selection with anchor, TSV export |
| [`egui-vtable`](egui-vtable/) | Virtual table: 100k+ rows, sort/filter/resize, `CellKind` (text/icon/checkbox/button), inline text editing |
| [`egui-vtree`](egui-vtree/) | Virtual tree on a generational arena; same `CellKind` and editing story as `egui-vtable`, plus indent + expand triangle |
| [`egui-modal`](egui-modal/) | Elegant modal dialog with backdrop, shadow, symmetric buttons |
| [`egui-tabs`](egui-tabs/) | Tab strip: drag-reorder, overflow dropdown, pinned tabs, badges, status dots, confirm-close |
| [`egui-window`](egui-window/) | Floating tool window: draggable, resizable, collapsible, hosts arbitrary content (e.g. `egui-vtable` inside) |

## Stack

- Rust stable 1.98 (edition 2024, resolver 3)
- `egui = "0.36"`, `epaint = "0.36"`, `emath = "0.36"`
- `#![forbid(unsafe_code)]` in every crate

## Build

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Run demos

```bash
cargo run -p egui-vtable --example vtable-demo --release   # 100k rows, sort/filter/edit
cargo run -p egui-vtree  --example vtree-demo  --release   # tree with checkboxes / buttons / edit
cargo run -p egui-tabs   --example tabs-demo   --release   # drag-reorder, badges, confirm-close
cargo run -p egui-modal  --example modal-demo  --release   # info / confirm / danger dialogs
cargo run -p egui-window --example window-demo --release   # two floating windows, one hosts vtable
```

## Non-goals

- We do **not** wrap `egui_extras::TableBuilder`; it does not scale to 100k+
  rows and does not draw grid lines or a real scrollbar.
- We do **not** own row/tree data — the consumer's `Vec<Row>` /
  `TreeArena<T>` is the source of truth. State the widget keeps
  (selection, sort, scroll, editing buffer) is stored in a `TableState` /
  `TreeState` you own too, so it survives your app's own restructuring.
