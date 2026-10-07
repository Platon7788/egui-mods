# egui-vtree

Virtual tree for [egui](https://github.com/emilk/egui) 0.36.

Feature parity with [`egui-vtable`](../egui-vtable/) — same `CellKind`,
same header (sort, hide menu, resize), same scrollbar, same inline text
editing, same keyboard navigation, same filter/sort/selection API. The
painting code is literally shared (`egui_vtable::paint` / `layout`), not
copied. Only the first visible column is different: it holds a
depth-based indent and an expand/collapse triangle.

## Joint architecture audit

The [2026-10-07 audit](../egui-vtable/docs/AUDIT-2026-10-07.md) covers the
shared rendering architecture and the tree's identity, arena and cache
contracts. It includes reproducible defect probes and a prioritized
modernization plan; the probes deliberately fail on the audited baseline.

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
  when arena identity, structure/data revisions, filter, mask, sort or local
  filtered collapse changes, or after explicit invalidation. Every arena
  (and every clone) gets a unique instance id, so
  swapping in another arena with an equal version can never show a stale
  structure. Rendering visits viewport rows; retained selection validation and consumer
  callbacks have their own cost.

## Features (mirrored from egui-vtable)

- Same `CellKind` (`Text` / `Icon` / `Arrow` / `Checkbox` / `Button` /
  `Badge { fg, bg, corner_radius }` / `Meter { value, glyph, colors }`) with the same events
  (`cell_clicked`, `checkbox_toggled`).
- **Load/progress meters, multicolor Unicode text and rounded frames** use
  the shared table renderer. `TreeConfig::corner_radius` defaults to zero;
  `cell_spans` colors UTF-8 byte ranges without changing canonical copy/edit text.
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
  returns a recoverable interruption. Identity/original contents are validated
  before commit; see [migration](../egui-vtable/docs/MIGRATION.md).
- **Multi-column** layout using the same `ColumnDef` re-exported from
  `egui-vtable` (`Fixed` / `Stretch(w)` / `Auto` / `Chars(n)`; `Align`,
  `min`, `mono`, `sortable`, `hideable`, `sort_external`).
- **Custom scrollbar** with hover focus effect; click on the track pages.
- **Row styling** — `RowStyle { bg, fg, weak }` and `CellStyle`.
- **Header** with resizable columns and hide/show context menu — same
  two-pass hit-test as vtable so `resize` never eats `click`.
- **Selection**: `None` / `Single` / `Multi` with Shift-range (over the
  flat view), Ctrl-toggle and additive Ctrl+Shift ranges. Ctrl+A replaces
  with the current view, including offscreen nodes but excluding collapsed
  and filter-hidden nodes; hidden selection otherwise remains retained.
  Hidden Shift anchors resolve to visible ancestors. `replace_selection`
  uses the first incoming node as anchor. Ctrl and platform Command work.
- **Keyboard**: ↑ ↓ Home End PgUp PgDn Enter F2, plus **←** (collapse, or
  jump to parent) and **→** (expand, or step into the first child). Gated
  by `TreeConfig::keyboard_nav`.
- **Ctrl+C** copies selected nodes (visible columns only) as TSV with
  indent-prefixed names by default (`TreeCopyFormat::Indented`). `Flat`
  removes indentation; `CopyColumns::FirstVisible` exports only the first
  visible column. Copy follows selected nodes of the current view, without
  implicit ancestors/descendants, regardless of `keyboard_nav`, gated by
  `copy_to_clipboard`. `copy_limits` bounds rows, bytes, cell callbacks and
  scanned rows; `copy_rejected` leaves the clipboard unchanged on refusal.
  Consumer callbacks must independently bound their own work/allocations.
- **Lazy subtrees** — `arena.set_expandable(id, true)` shows the expand
  triangle for a node with no children yet; materialize them when
  `TreeEvents::load_requested` fires, including under a filter.
  `toggled_expand` separately reports arena expansion changes.
- **Same cells as `egui-vtable`** — `CellKind::{Text, Icon, Arrow, Checkbox,
  Button, Badge, Meter}`, `TreeNode::cell_texture(col)` for icon textures. The
  painting code is shared with the table crate, not copied.

## Identity and recovery

Local `NodeId` values belong to an arena instance. Replacing or cloning an
arena clears stale document references and preserves preferences. Bind the
new arena before assigning its selection, or use `remap_selection_to` for
an intentional identity transfer. `get_mut` advances semantic revision;
`update_data` and `invalidate_data` cover explicit/interior mutation.
Context-dependent filter/sort changes require `state.invalidate_view()`.

`cell_edit_interrupted` is reported once and retained until `take_edit_draft()`.
`start_editing` returns false while active/recovery text occupies the slot;
`stop_editing` discards only an active edit. Hosts must save or present drafts.
See [migration](../egui-vtable/docs/MIGRATION.md).

`set_column_hidden` / `set_column_width` return acceptance as `bool`; indices
must be below 65,536. Widths are sanitized and bounded. `corner_radius`
defaults to zero and clips content/input near rounded corners.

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
- `double_click_toggles: true` — a double click on an expandable node
  toggles it; with `false` it only reports `double_clicked` (double click =
  "open"), the triangle and ←/→ still toggle.
- Drag & drop (off by default): `drag_rows: false`, `accept_drops: false`,
  `drop_positions: DropPositions::ALL`, `drop_highlight: true`.

## Drag & drop

Same model as in `egui-vtable` (see its README): opt-in, one typed payload
`RowDragPayload` in `egui::DragAndDrop`, so tree ↔ table and tree ↔ tree
work without glue code.

| Option | Default | Meaning |
|--------|---------|---------|
| `TreeConfig::drag_rows` | `false` | nodes are a drag source (the selection if the pressed node is selected); payload `DragItems::Nodes`, in flat-view order |
| `TreeConfig::accept_drops` | `false` | the tree is a drop target for any `RowDragPayload` |
| `TreeConfig::drop_positions` | `ALL` | `before` / `into` / `after`; the before/after line starts at the node's indent |
| `TreeConfig::drop_highlight` | `true` | target frame / line in `TableTheme::drop_target`, forbidden node in `drop_denied` |
| `TreeNode::draggable()` | `true` | per-node veto for starting a drag |
| `TreeNode::accepts_children()` | `false` | a non-expandable node may still take *into* drops (an empty container) |
| `TreeNode::accepts_drop(payload, pos)` | `true` | per-node veto; filter sources by `payload.source` |
| `TreeNode::accepts_drop_empty(payload)` | `true` | veto for a drop into the empty space below the rows (associated fn; `TreeNodeCtx` gets `ctx`) |
| `TreeNode::key()` | `None` | stable model id; recognises the tree's own dragged nodes after the arena is rebuilt mid-drag |
| `TreeNode::drag_label(payload, hover)` | `None` | text next to the pointer while dragging over this tree (off by default) |

Built-in rules: *into* is offered only for expandable nodes (children or
`set_expandable(true)`) or `accepts_children()` — on a leaf the row is split
into *before* / *after* halves; a node can never be dropped on itself or
inside its own subtree (cycle); Esc cancels. Autoscroll near the edges,
`NoDrop` cursor on forbidden nodes, no frames after the drag ends.

Empty space below the rows and the pointer label work exactly as in
`egui-vtable` (see its README): `accepts_drop_empty` defaults to "allowed"
(the pre-existing behaviour — `dropped` with `dropped_on == None`), the
allowed zone gets the `drop_target` frame, a vetoed one the `drop_denied`
frame, the `NoDrop` cursor and no `drop_over` / `dropped`. `drag_label` gets
`DropHover<'_, Self, NodeId>` and is painted on the `Tooltip` layer in
`TableTheme` colors (`bg`, `fg`, border `drop_target` /
`drop_denied`).

**Rebuilding the arena during a drag.** `NodeId`s are generational, so
edits of the *same* arena (add, remove, move, `clear()`) never make a
foreign node look like a dragged one — the drag origin stays valid. A
**new** arena (a fresh `TreeArena` or a clone — a new `instance_id()`)
reuses the same `NodeId`s for other nodes; the tree detects the instance
change and from then on recognises its own dragged nodes (and their
subtrees, for the cycle rule) **by `key()`**, captured at drag start. Nodes
without `key()` can't be recognised after such a rebuild — none is rejected
as "own", `accepts_drop` decides. The payload (`DragItems::Nodes`) keeps
the `NodeId`s of the arena **at drag start**; if you rebuild mid-drag, map
them through your own model (e.g. capture ids on `drag_started`).

Files dragged from the OS file manager are not handled here (on Windows
winit sends no `CursorMoved` during an OLE drag, so the node under the
pointer is unknown) — see the `egui-vtable` README.

Events (`TreeEvents`): `drag_started: Option<NodeId>`, `dragging`,
`drop_hover: Option<(NodeId, Rect)>`, `drop_position`, `dropped_on:
Option<NodeId>`, `drop_over`, `dropped`, `drop_payload`. Applying a drop is
one call — `TreeArena::move_node(id, target, pos)` (before/after = sibling,
into = last child; refuses cycles); `TreeArena::reparent_at(id, parent,
index)` for arbitrary positions. `dragged_nodes(&payload)` turns the
payload back into `NodeId`s.

```rust
// Tree of projects ↔ table of free samples. Projects take samples only.
impl TreeNode for Entry {
    // …
    fn accepts_children(&self) -> bool { self.is_project() }      // empty projects too
    fn draggable(&self) -> bool { !self.is_project() }            // only samples move
}

let cfg = TreeConfig { drag_rows: true, accept_drops: true, double_click_toggles: false, ..Default::default() };
let ev = virtual_tree(ui, egui::Id::new("projects"), &mut arena, &cols, &cfg, &theme, &mut st);
if let (Some(target), Some(pos), Some(p)) = (ev.dropped_on, ev.drop_position, &ev.drop_payload) {
    if let Some(nodes) = dragged_nodes(p) {
        for n in nodes { let _ = arena.move_node(n, target, pos); }
    } else if let Some(rows) = p.rows() {
        // samples from the free table → new nodes under/around `target`
    }
}
```

`examples/demo.rs` — toggle "drag & drop": move nodes inside the tree and
to/from the "Свободные" table on the right.

## Performance

`TreeRetention` is an explicit opt-in controller, disabled by default.
Stage a complete root in `TreeSubtree<T>` and call `admit_root`, or prefer
`admit_roots(Vec<TreeSubtree<T>>)` for a producer batch. The total incoming
node count must fit the cap; refusal returns every staged subtree in order,
before any eviction. FIFO victims are whole roots by arrival age, unaffected
by sorting. Protected root IDs can be skipped; insufficient space is explicit.
Ordinary arena methods never evict. Capacity decreases use `enforce_capacity`;
an empty admission batch does nothing. Apply the resulting report to
`TreeState::apply_retention` to retire selection/cursor/scroll references and
recover an evicted editor draft. Slot masks and lazy worker requests remain
the host's responsibility and must follow the removed IDs/arena instance.

Batch admission plans and detaches victims once. Preflight costs
expected O(R log(K + 1) + P + D + I), where R is retained roots, P protected
IDs, D removed nodes, I incoming nodes and K is the smaller of R and the node
deficit. A bounded heap selects the oldest unprotected candidates without
copying and sorting every root on each small admission. Scratch is O(K + P + D),
and can still reach O(R) for a large deficit. State synchronization uses one
pass over cached visible rows. Staging/mappings/retired data also consume memory. It is not O(1) per
packet or a measured throughput guarantee. Each arena node has an arrival
stamp; arbitrary payload destructors may panic after the entire incoming
batch has been published. Structural consistency survives that unwind;
rollback or a returned success report after a destructor panic is not promised.

- Flat cache rebuilds are proportional to expanded-visible node count, not
  total tree size (a non-empty filter or a node mask walks the whole tree
  once per key change). Work buffers are reused.
- The cursor position is searched only on navigation keys and cached.
- Text/span scratch is reused; layouts, interactions and consumer callbacks
  can allocate. There is no general zero-allocation frame guarantee.
- The arena reuses freed slots; growth beyond retained capacity can allocate.
- `release_cached_memory()` drops derived buffers on a cold path, preserving
  settings, selection, active/recovery edits and drag provenance.

## Known limitations

- No horizontal scroll (same as `egui-vtable`): overflowing columns are
  clipped.
- A non-empty filter re-walks the whole tree on every structural change —
  fine for interactive trees, avoid for 100k-node trees mutated each frame.

## Display previews and custom tooltips

The same `CellTextLayout`, `cell_display`/`cell_display_spans` and
`has_hover_ui`/`hover_ui` hooks are available on `TreeNode` and `TreeNodeCtx`.
Visible text width excludes tree indentation, the triangle, leading texture,
padding and clip. Copy/edit keep the canonical `cell`; display spans and the
first-column accessibility label describe the preview. Rich tooltip content is
created only inside egui's actual tooltip callback and replaces the automatic
truncation tooltip. Packet storage, payload formats and memory budgets belong
to the integrating application. See the table's
[shared contract](../egui-vtable/docs/MIGRATION.md).
