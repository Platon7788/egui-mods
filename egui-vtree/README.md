# egui-vtree

Virtual tree for [egui](https://github.com/emilk/egui) 0.36.

Feature parity with [`egui-vtable`](../egui-vtable/) — same `CellKind`,
same header, same sort of scrollbar, same inline text editing, same
keyboard navigation. Only the first column is different: it holds a
depth-based indent and an expand/collapse triangle when the node has
children.

## Model

- `TreeArena<T>` — a generational-index arena. `NodeId = (index, generation)`;
  freed indices are reused with the generation bumped, so an old `NodeId`
  that pointed at a removed node **cannot** accidentally refer to a new
  one. Same story as `slotmap`, without the extra dependency.
- The widget renders from a **flat cache of visible rows**, rebuilt only
  when `arena.version()` moves forward (i.e. after
  `add_root` / `add_child` / `remove` / `toggle_expand`). No expand — no
  rebuild — one steady-state frame is a single walk over the visible range.

## Features (mirrored from egui-vtable)

- Same `CellKind` (`Text` / `Icon` / `Arrow` / `Checkbox` / `Button` /
  `Badge { fg, bg, corner_radius }`) with the same events
  (`cell_clicked`, `checkbox_toggled`).
- **Inline text editing** — `TreeConfig::text_editable = true` +
  `TreeNode::cell_editable(col) = true`. F2 or double-click opens a
  `TextEdit`; Enter → `TreeEvents::cell_edit_committed`.
- **Multi-column** layout using the same `ColumnDef` re-exported from
  `egui-vtable` (`Fixed` / `Stretch(w)` / `Auto`; `Align`, `min`, `mono`,
  `sortable`, `hideable`).
- **Custom scrollbar** with hover focus effect (thumb scales on hover).
- **Header** with resizable columns and hide/show context menu — same
  two-pass hit-test as vtable so `resize` never eats `click`.
- **Selection**: `None` / `Single` / `Multi` with Shift-range (over the
  flat view) and Ctrl-toggle.
- **Keyboard**: ↑ ↓ Home End PgUp PgDn Enter, plus **←/→** to collapse
  (or jump to parent when already collapsed) and expand. Gated by
  `TreeConfig::keyboard_nav`.
- **Ctrl+C** copies selected nodes as TSV with indent-prefixed names.
  Gated by `TreeConfig::copy_to_clipboard`.
- **Lazy subtrees** — `arena.set_expandable(id, true)` shows the expand
  triangle for a node with no children yet; materialize them when
  `TreeEvents::toggled_expand` fires.
- **Same cells as `egui-vtable`** — `CellKind::{Text, Icon, Arrow, Checkbox,
  Button, Badge}`, `TreeNode::cell_texture(col)` for icon textures. The
  painting code is shared with the table crate, not copied.

## Quick start

```rust
use egui_vtable::{Align, ColumnDef, Selection, Sizing, TableTheme};
use egui_vtree::{TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree};

struct Item { name: String, size: u64 }
impl TreeNode for Item {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => out.push_str(&self.name),
            1 => { let _ = write!(out, "{}", self.size); }
            _ => {}
        }
    }
    fn cell_editable(&self, col: usize) -> bool { col == 0 }
}

let mut arena: TreeArena<Item> = TreeArena::new();
let root = arena.add_root(Item { name: "root".into(), size: 0 });
let _ = arena.add_child(root, Item { name: "child".into(), size: 10 });

let cols = vec![
    ColumnDef::new("Name").sortable(false),
    ColumnDef::new("Size").fixed(80.0).mono(true).align(Align::Right),
];
let cfg = TreeConfig { selection: Selection::Multi, text_editable: true, ..Default::default() };
let theme = TableTheme::default();
let mut state = TreeState::new();

// inside egui closure:
let ev = virtual_tree(ui, egui::Id::new("tree"),
                      &mut arena, &cols, &cfg, &theme, &mut state);
if let Some(id) = ev.toggled_expand { let _ = id; }
```

## `TreeConfig` flags

Same defaults as `TableConfig` where applicable:

- `row_h: 20.0`, `header: true`, `borders_outer: true`, `borders_inner_h: false`,
  `row_bg: false`, `selection: Multi`, `resizable: true`, `hover: true`,
  `keyboard_nav: true`, `copy_to_clipboard: true`, `text_editable: false`.

## Performance

- Flat cache rebuilds are proportional to expanded-visible node count, not
  total tree size.
- No per-cell allocations in the hot path — same buffer reuse rule as
  `egui-vtable`.
- The arena keeps a free-list so growing/shrinking a large tree does not
  allocate on average.

## Known limitations

- Sorting siblings inside a level is **not** built in yet. Structure = order.
  If you need sort, sort your children when you build the arena.
- Filtering hides text but not nodes; expected behavior for tree data is
  either "keep parent chain visible" or "show only matched", which is an
  application-specific decision and is left to the consumer.
