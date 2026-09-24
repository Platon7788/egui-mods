# egui-vtree

Virtual tree for [egui](https://github.com/emilk/egui) 0.36.

Feature parity with [`egui-vtable`](../egui-vtable/) — same `CellKind`,
same header (sort, hide menu, resize), same scrollbar, same inline text
editing, same keyboard navigation, same filter/sort/selection API. The
painting code is literally shared (`egui_vtable::paint` / `layout`), not
copied. Only the first visible column is different: it holds a
depth-based indent and an expand/collapse triangle.

## Model

- `TreeArena<T>` — a generational-index arena. `NodeId = (index, generation)`;
  freed indices are reused with the generation bumped, so an old `NodeId`
  that pointed at a removed node **cannot** accidentally refer to a new
  one. A slot that reaches generation `u32::MAX` is retired forever (no
  wrap-around ABA). Same story as `slotmap`, without the extra dependency.
- Structure ops: `add_root`, `add_child`, `insert_at`, `remove`,
  `remove_many` (one pass per affected parent), `reparent` (rejects
  cycles), `sort_children`, `clear`, `set_expanded`, `set_expandable`.
  `len()` is O(1).
- The widget renders from a **flat cache of visible rows**, rebuilt only
  when the key `(arena instance id, arena.version(), filter, mask, sort)`
  changes. Every arena (and every clone) gets a unique instance id, so
  swapping in another arena with an equal version can never show a stale
  structure. One steady-state frame is a single walk over the visible
  range.

## Features (mirrored from egui-vtable)

- Same `CellKind` (`Text` / `Icon` / `Arrow` / `Checkbox` / `Button` /
  `Badge { fg, bg, corner_radius }`) with the same events
  (`cell_clicked`, `checkbox_toggled`).
- **Sorting** — click a sortable header (or `state.set_sort(Some((col,
  asc)))`): siblings are sorted **within each parent**, stably, by
  `TreeNode::compare` / `compare_dir` (default: structure order);
  `TreeEvents::sort_changed` fires. `compare` must be a total order.
- **Filtering** — `state.set_filter("needle")` shows nodes whose
  `TreeNode::matches` is true plus all their ancestors, auto-expanded
  **without touching** the arena's `expanded` flags. Collapsing inside the
  filtered view is local and resets with the filter.
  `state.filtered_len(&arena, &cols)` gives the count for the current
  frame (shares the cache with the widget).
- **Node mask** — `state.set_node_mask(Some(Arc<[bool]>))` indexed by
  `NodeId::slot()` (length `arena.slot_count()`; build it with
  `arena.mask_where(|id, node| …)`): a node matches only if its slot is
  `true`, AND-ed with the text filter; matches keep their ancestors exactly
  like the text filter. Identified by the `Arc` pointer (same `Arc` — no
  rebuild; new one — rebuild and reset of local collapses). Slots are reused
  after removals, so rebuild the mask with the arena structure.
- **Tree context** — `TreeNodeCtx<C>` + `virtual_tree_with(…, &ctx, …)`
  (like `TableRowCtx` / `virtual_table_with`).
- **Inline text editing** — `TreeConfig::text_editable = true` +
  `TreeNode::cell_editable(col) = true`. F2 or double-click opens a
  `TextEdit`; Enter or losing focus → `TreeEvents::cell_edit_committed`,
  Esc cancels. An editor whose cell stops being drawn (parent collapsed,
  scrolled away, column hidden, filtered out) commits; a removed node
  cancels.
- **Multi-column** layout using the same `ColumnDef` re-exported from
  `egui-vtable` (`Fixed` / `Stretch(w)` / `Auto` / `Chars(n)`; `Align`,
  `min`, `mono`, `sortable`, `hideable`, `sort_external`).
- **Custom scrollbar** with hover focus effect; click on the track pages.
- **Row styling** — `RowStyle { bg, fg, weak }` and `CellStyle`.
- **Header** with resizable columns and hide/show context menu — same
  two-pass hit-test as vtable so `resize` never eats `click`.
- **Selection**: `None` / `Single` / `Multi` with Shift-range (over the
  flat view), Ctrl-toggle, Ctrl+A; `state.remap_selection(f)` after
  rebuilding the arena.
- **Keyboard**: ↑ ↓ Home End PgUp PgDn Enter F2, plus **←** (collapse, or
  jump to parent) and **→** (expand, or step into the first child). Gated
  by `TreeConfig::keyboard_nav`.
- **Ctrl+C** copies selected nodes (visible columns only) as TSV with
  indent-prefixed names — works regardless of `keyboard_nav`, gated by
  `TreeConfig::copy_to_clipboard`.
- **Lazy subtrees** — `arena.set_expandable(id, true)` shows the expand
  triangle for a node with no children yet; materialize them when
  `TreeEvents::toggled_expand` fires.
- **Same cells as `egui-vtable`** — `CellKind::{Text, Icon, Arrow, Checkbox,
  Button, Badge}`, `TreeNode::cell_texture(col)` for icon textures. The
  painting code is shared with the table crate, not copied.

## Quick start

```rust
use egui_vtable::{Align, ColumnDef, Selection, TableTheme};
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

- `row_h: 20.0`, `header: true`,
  `borders: Borders { outer: true, inner_h: false, inner_v: false }`,
  `row_bg: false`, `selection: Multi`, `resizable: true`, `hover: true`,
  `keyboard_nav: true`, `copy_to_clipboard: true`, `text_editable: false`,
  `auto_scroll_on_append: false`, `snap_scroll: true`,
  `columns_menu_title: "Колонки"`.

## Performance

- Flat cache rebuilds are proportional to expanded-visible node count, not
  total tree size (a non-empty filter or a node mask walks the whole tree
  once per key change). Work buffers are reused.
- The cursor position is searched only on navigation keys and cached.
- No per-cell allocations in the hot path — same buffer reuse rule as
  `egui-vtable`.
- The arena keeps a free-list so growing/shrinking a large tree does not
  allocate on average.

## Known limitations

- No horizontal scroll (same as `egui-vtable`): overflowing columns are
  clipped.
- A non-empty filter re-walks the whole tree on every structural change —
  fine for interactive trees, avoid for 100k-node trees mutated each frame.
