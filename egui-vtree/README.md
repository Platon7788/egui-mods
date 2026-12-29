# egui-vtree

Virtual tree for [egui](https://github.com/emilk/egui) 0.38.

Built on [`egui-vtable`](../egui-vtable/) (everything except the per-cell
`cell_ui` / `cell_enabled` hooks, which are table-only) — same `CellKind`,
same header (sort, hide menu, resize), same scrollbar, same inline text
editing, same keyboard navigation, same filter/sort/selection API. The
painting code is literally shared (`egui_vtable::paint` / `layout`), not
copied, and the frame (geometry, scroll, header, grid, scrollbar, Ctrl+A/C
gates) is drawn through `egui_vtable::frame`. Only the first visible column
is different: it holds a depth-based indent and an expand/collapse triangle.

## Optional prepared visibility

For large trees, opt in with `TreeState::set_prepared_visibility(true)`.
Call `TreeArena::prepared_snapshot()` (requires `T: Clone`) once when topology
or data changes, then reuse the returned `PreparedTree` (an immutable Arc) and
pass it to the worker. Snapshot creation clones nodes, child lists and user
data on the thread that owns the arena: it costs O(N) and is not a per-frame
operation. Expansion changes have a separate revision and do not
invalidate this topology snapshot.

`state.flat_request(&arena, &columns, source_revision, context_revision)` binds
the arena using the widget's identity policy before capturing controls. It
preserves interrupted editor drafts, normalizes invalid sort columns and
captures immutable mask/expansion/collapse handles. Flag snapshots are O(1);
editing a shared flag copies one 256-slot generation-aware page and a page
pointer root. Root copying costs O(slot_count / 256), not O(number of collapsed
nodes). Filter strings are cached as Arc only when set_filter changes their contents;
request capture and steady freshness checks allocate no new filter string. Clearing the final flag owner can
release pages; it is not an unconditional constant-time operation.
These cheap request costs apply after binding the same arena. A cold arena
rebind clears prior selection/editor state and can cost O(selected nodes or
draft bytes). Existing dead-selection/collapse pruning after topology changes
can scan retained state; measure the complete widget frame separately. The
100k collapse-control pilot is not a 100k-selected-nodes promise.

In a worker, call `snapshot.prepare_flat(&request, &immutable_context, current)`.
It runs the same iterative DFS and stable sibling sorting as the synchronous
path. Cancellation is checked between nodes/phases and around sibling sorts;
one `sort_by` is not preemptible. A stale snapshot and cancellation are explicit
errors. User comparators retain their existing total-order contract.

On the UI thread, `adopt_prepared_flat` accepts only an exact match of arena
identity, topology/data/expansion, filter, mask Arc identity, sort/external-sort,
filtered-collapse, explicit view invalidation and caller source/context revisions.
It swaps the complete cache and returns `RetiredFlat` for bounded off-UI
retirement. Rejection returns the incoming `PreparedFlat` owner, also for
retirement. Do not silently drop either large owner in an interactive frame.
Selection, scrolling and editor state remain intact for the same arena.

While waiting, the opt-in widget renders its last accepted rows and performs no
synchronous visibility rebuild, including when a filter is cleared. The caller
must indicate pending/stale results (`prepared_flat_is_current` checks this).
When generic controls differ from the accepted result, row selection, collapse,
editing, keyboard commands, copy and row drag/drop are blocked; paint and safe
scrolling remain available. Header sort and triangle/keyboard expansion changes are checked in the same
frame; later keyboard/copy commands cannot reinterpret the accepted rows.
Call `set_prepared_interactions_ready(false)` while external source/context or a
not-yet-applied mask/query is pending: generic code cannot observe those external
changes. Set it back to true only for the accepted interpretation. This guard
has no effect on the default synchronous path.
A replacement arena renders no old rows until its result is accepted. The
default synchronous API remains available as the simple correctness oracle.

Caller revisions must be exact monotonic keys in their own source namespace,
not lossy hashes or pointer addresses. User data and context, including interior
mutability, must remain immutable for a task; bump the relevant data/context
revision before publishing changes. Rebuild masks after slot reuse/topology
changes: a bare `Arc<[bool]>` is an existing caller-owned slot mask, not an
independently validated generational model.

## Model

- `TreeArena<T>` — a generational-index arena. `NodeId = (index, generation)`;
  freed indices are reused with the generation bumped, so an old `NodeId`
  that pointed at a removed node **cannot** accidentally refer to a new
  one. A slot that reaches generation `u32::MAX` is retired forever (no
  wrap-around ABA). Same story as `slotmap`, without the extra dependency.
- Structure ops: `add_root`, `add_child`, `insert_at`, `remove`,
  `remove_many` (one pass per affected parent), `reparent` / `reparent_at`
  (reject cycles), `move_node` (drop-position semantics), `sort_children`,
  `clear`, `set_expanded`, `toggle_expand`, `set_expandable`. Data:
  `get_mut` / `update_data` / `invalidate_data`; `mask_where` builds a node
  mask for `TreeState::set_node_mask`. `len()` is O(1).
- Bulk expansion: `expand_all`, `collapse_all`, `set_subtree_expanded(id, on)`,
  `expand_ancestors(id)`. A few changes (up to 64, e.g. the path to one node)
  are journaled per node and the flat view is patched in place; a larger batch
  is one revision step and one rebuild. Only nodes with children are expanded: a lazy node
  (`set_expandable`) stays collapsed until the user opens it and
  `load_requested` fires. `TreeState::reveal_node(&mut arena, id)` expands the
  ancestors (also clearing their collapse in the filtered view) and scrolls to
  the node; a node hidden by the filter or mask stays hidden. While a filter is
  active the view expands matched ancestors itself, so arena-level
  `expand_all` / `collapse_all` show their effect after the filter is cleared.
- Traversal without recursion: `preorder()` (all nodes, structure order),
  `descendants(id)`, `ancestors(id)` (parent → root), `depth(id)`, `path(id)` /
  `node_at_path`. The rows as drawn — with view depth and effective expansion
  flags — are `TreeState::view_rows()` (`ViewRow`); `view()` gives node ids only. `topology_version()` (structure; expansion
  does not bump it) and `data_version()` (data semantics for filter/sort) are
  the revisions the caches key on.
- The widget renders from a **flat cache of visible rows**, rebuilt only
  when arena identity, structure/data revisions, filter, mask, sort or local
  filtered collapse changes, or after explicit invalidation. In the plain
  view (no filter or mask) the cache follows the arena's bounded edit
  journal in place: expand/collapse splices one node's visible subtree and
  appended roots/children are inserted at the end, so a single toggle or
  append at 1M rows costs the row lookup plus a tail memmove (about 2 ms)
  instead of a full walk; every other edit still rebuilds the cache. Every arena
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
  `header_align`, `min` / `max`, per-column `resizable`, `padding_x`, `mono`,
  `sortable`, `hideable`, `sort_external`). `header_align` moves only the
  header caption; `padding_x` also applies to the tree column before the
  depth indent and the triangle, and to the drop-line indent.
- **Custom scrollbar** with hover focus effect; click on the track pages.
- **Row styling** — `RowStyle { bg, fg, weak }` and `CellStyle`.
- **Header** with resizable columns and hide/show context menu — same
  two-pass hit-test as vtable so `resize` never eats `click`.
- **Selection**: `None` / `Single` / `Multi` with Shift-range (over the
  flat view), Ctrl-toggle and additive Ctrl+Shift ranges. Ctrl+A replaces
  with the current view, including offscreen nodes but excluding collapsed
  and filter-hidden nodes; hidden selection otherwise remains retained.
  Hidden Shift anchors resolve to visible ancestors. `replace_selection`
  keeps the previous anchor if it is in the new set, otherwise takes the
  first incoming node; the cursor is the last one (same as `TableState`); `has_selection()` and `range_select_to(id)` (a range in the
  last drawn view, from the anchor) mirror the table. Ctrl and platform
  Command work. The selection is a dense per-slot array: `contains` /
  `insert` / `len` are O(1), Ctrl+A over 1M rows takes a few ms and a
  Shift+click costs the size of its range (the clicked row and the cached
  anchor position come without scanning the view).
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
  `copy_columns: CopyColumns::Set(&[..])` and `copy_overflow:
  CopyOverflow::Truncate` (event `copy_truncated`) work as in `egui-vtable`.
- **Filter counts and export.** `state.filtered_len()` counts the rows of the
  view (matches *with* their ancestors; visible rows without a filter);
  `state.matched_len(&arena)` counts the matching nodes only, independent of
  expansion (cached per arena version/filter/mask) — use it for "N of M".
  `state.filtered_preorder(&arena, &cols)` iterates every node under the
  filter (matches and their ancestors, including children of collapsed
  nodes) in display order; `filtered_preorder_items` adds depth and the arena
  sibling index per node (`item.apply(&mut path)` maintains the
  "root/child/…" path in O(1) per node). `arena.path(id)` gives the same
  position for a single lookup (O(depth × siblings); do not call it for every
  node of an export; `node_at_path` is the inverse). `matched_len` is O(1)
  without a filter or mask. `state.export_view(&arena, &cols)` returns a
  `TreeExportView { items, columns, stamp }` (the `filtered_preorder_items`
  order plus visible columns); while exporting in budgeted slices call
  `view.data_stale(&state, &arena)` and `view.columns_valid(&cols)`, aborting
  when `data_stale || !columns_valid` (arena topology or node data,
  `invalidate_view()`, or column definitions shrunk below the captured
  indexes); filter, mask, sort, visible-column and expand/collapse changes do
  not hurt a running export (`items` include descendants of collapsed nodes;
  `view.view_changed(&state, &cols)` reports view changes; `is_stale` is
  `data_stale || view_changed`), like `ExportView` of the table. The tree has
  no "pure growth" exception: the topology version cannot tell appending from
  removing or moving, so any structural edit is data. The shared
  `filter_bar` field is re-exported.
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
new arena (`state.bind_arena(&arena)`; the widget also binds on its next frame)
before assigning its selection, or move the selection across with
`state.remap_selection(&arena, f)` (`f: old id -> Option<new id>`), which also
binds the state to `arena` without a reset; `bind_arena` alone is for a new
document that keeps column settings and drops the selection. A host that
rebuilds the arena from its model calls `state.remap_by_key(&old, &mut new)`
(`remap_by_key_with` for `TreeNodeCtx`): selection, anchor, cursor, pending
scroll target, edited cell **and expansion** move over by `TreeNode::key`, and
the scroll position is kept. Keys must be unique within the tree. A tree that
owns its expansion (a set of expanded ids in the model, a filter rule) calls
`state.remap_selection_by_key(&old, &mut new)` (`remap_selection_by_key_with`)
instead: the same move without expansion and filtered collapse, so the rebuilt
arena keeps the expansion the model gave it.

Row interaction identity follows the same rule. A node with a `key()` keeps its
pointer identity across an arena rebuild, so a press before the rebuild still
completes as click / double-click on the node with that key. Without a key the
identity is the generational `NodeId` inside its arena: appending nodes does not
cancel a click, while a rebuilt arena or a node that reuses a freed slot never
inherits the press. `get_mut` advances semantic revision;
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
use egui_vtree::{
    Align, ColumnDef, Selection, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState,
    virtual_tree,
};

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
let ev = virtual_tree(ui, egui::Id::unique("tree"),
                      &mut arena, &cols, &cfg, &theme, &mut state);
if let Some(id) = ev.toggled_expand { let _ = id; }
```

## `TreeConfig` flags

Same defaults as `TableConfig` where applicable, with two deliberate
differences: `borders.inner_h` is `false` (the table draws row separators by
default) and `drop_positions` is `DropPositions::ALL` (a tree also accepts
drops *into* a node; the table defaults to `BETWEEN`).

- `row_h: 20.0`, `header: true`,
  `borders: Borders { outer: true, inner_h: false, inner_v: false }`,
  `row_bg: false`, `selection: Multi`, `resizable: true`, `hover: true`,
  `keyboard_nav: true`, `copy_to_clipboard: true`, `text_editable: false`,
  `auto_scroll_on_append: false`, `snap_scroll: true`,
  `columns_menu_title: "Колонки"` (a title built at run time:
  `state.set_columns_menu_title(Some(Arc<str>))`, no `Box::leak`),
  `access_labels: AccessLabels::EN` (AccessKit names of the expand/collapse
  triangle and the meter state suffixes; `AccessLabels::RU` is ready-made),
  `corner_radius: 0.0` (rounded outer frame).
- Copy: `copy_format: TreeCopyFormat::Indented` (`Flat` drops the indent),
  `copy_limits: CopyLimits::default()`, `copy_columns: CopyColumns::Visible`,
  `copy_overflow: CopyOverflow::Refuse` — see Ctrl+C above.
- **Scroll persistence**: `state.scroll_row()` / `set_scroll_row(f64)` read and
  restore the top visible row of the flat view; `scroll_to_node(id)` jumps to a
  node (`reveal_node` also expands its ancestors); `is_at_bottom()` reports
  whether the last painted viewport was at the end (keep follow across a batch
  replacement of the same length).
- A dynamic copy column set: `state.set_copy_columns(Some(Arc<[usize]>))`
  overrides `copy_columns`.
- `double_click_toggles: true` — a double click on an expandable node
  toggles it; with `false` it only reports `double_clicked` (double click =
  "open"), the triangle and ←/→ still toggle.
- Drag & drop (off by default): `drag_rows: false`, `accept_drops: false`,
  `drop_positions: DropPositions::ALL`, `drop_highlight: true`.

## Events (`TreeEvents`)

Nodes are reported as `NodeId` of the arena passed to the widget.

- `clicked / double_clicked / activated: Option<NodeId>`,
  `context: Option<(NodeId, Pos2)>`, `sort_changed`, `selection_changed`
- `columns_changed` — the user hid/showed a column in the header menu or finished
  a resize (once, on release): the moment to save the layout
- `toggled_expand: Option<NodeId>` — arena expansion changed (triangle,
  double click, ←/→; local collapse in a filtered view reports nothing);
  `load_requested: Option<NodeId>` — materialize a lazy node
- `cell_clicked` / `checkbox_toggled: Option<(NodeId, col)>`
- `cell_edit_committed: Option<(NodeId, col, String)>`,
  `cell_edit_interrupted: Option<CellEditInterrupted<NodeId>>`
- `copy_rejected` / `copy_truncated` — refused / head-only Ctrl+C
- `hovered: Option<(NodeId, col)>`, `shown: usize` — rows of the flat view
- drag & drop: `drag_started`, `dragging`, `drop_hover`, `dropped_on`,
  `drop_position`, `drop_hovering` (`drop_allowed()`), `body_rect`, `dropped`,
  `drop_payload` — see below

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
| `TreeNode::key()` | `None` | stable, tree-unique model id; recognises the tree's own dragged nodes after the arena is rebuilt mid-drag (also row identity, `CellEditInterrupted::key`, `remap_by_key`) |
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
frame, the `NoDrop` cursor and no `drop_allowed()` / `dropped`. `drag_label` gets
`DropHover<'_, Self, NodeId>` and is painted on the `Tooltip` layer in
`TableTheme` colors (`bg`, `fg`, border `drop_target` /
`drop_denied`). The column header is a "can't drop" zone while a payload
is dragged over it (label with `row: None, allowed: false`, `NoDrop`);
`events.drop_hovering` is `Some(allowed)` over the body or header and
`events.body_rect` is the body rectangle. A host hint outside the widget:
`theme.paint_drag_label(ctx, id, pointer, text, allowed)`.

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
Option<NodeId>`, `dropped`, `drop_payload` (`drop_allowed()` tells whether a drop is possible here). Applying a drop is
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
let ev = virtual_tree(ui, egui::Id::unique("projects"), &mut arena, &cols, &cfg, &theme, &mut st);
if let (Some(target), Some(pos), Some(p)) = (ev.dropped_on, ev.drop_position, &ev.drop_payload) {
    if let Some(nodes) = dragged_nodes(p) {
        for n in nodes { let _ = arena.move_node(n, target, pos); }
    } else if let Some(rows) = p.rows_iter() {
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
Ordinary arena methods never evict. `preview(&arena, incoming, protected)`
plans the victims without touching the arena; `set_capacity(Option<usize>)`
only changes the policy, and capacity decreases use `enforce_capacity`;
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

Cell `hover_text` and `hover_ui` hints also work over buttons and checkboxes in selectable rows; hover alone never activates a control.
