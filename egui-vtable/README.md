# egui-vtable

Virtual table for [egui](https://github.com/emilk/egui) 0.36 — the widget
`egui_extras::TableBuilder` should have been for large datasets.

## Features

- **100 000+ rows** at 60 FPS: only visible rows are rendered per frame,
  index cache is rebuilt only when the sort/filter/rows-version key changes.
- **Columns**: `Fixed(px)` / `Stretch(weight)` / `Auto` / `Chars(n)`; per-column
  `Align::{Left, Right, Center}`, `min` width, `mono` font, sortable,
  hideable.
- **Sort/filter**: click header to sort/toggle; right-click header for
  show/hide menu; call `state.set_filter(...)` for regex-free needle search.
- **External row mask**: `state.set_row_mask(Some(Arc<[bool]>))` shows only
  rows with `mask[i] == true` (rows past the end are hidden), AND-ed with the
  text filter and compatible with sorting — for filters the rows cannot
  express through `matches` (search over another index, level/kind checkboxes).
  The mask is immutable and identified by its `Arc` pointer: passing the same
  `Arc` again is a cache hit, a new `Arc` is a new mask. A new mask that
  extends the old one (old is its prefix) re-checks only the newly covered
  rows when there is no sort, so streaming with a mask stays O(Δ).
- **Selection**: `None` / `Single` / `Multi` with Shift-range and
  Ctrl-toggle, Ctrl+A for all, Ctrl+C to copy as TSV.
- **Custom scrollbar** in its own strip (never overlaps text), with a
  hover-scale focus effect.
- **Keyboard nav**: ↑ ↓ PgUp PgDn Home End Enter — gated by
  `TableConfig::keyboard_nav`.
- **Cell types** — trait method `TableRow::cell_kind(col)` picks:
  - `CellKind::Text` (default) — flat text with truncation + `…` tooltip on hover
  - `CellKind::Icon` — a single glyph, centered by `mesh_bounds`, or the
    texture from `TableRow::cell_texture(col)` when there is one
  - `CellKind::Arrow(Dir)` — a vector arrow (`Up`/`Down`/`Left`/`Right`).
    Not a text `"↑"`: UI fonts without that glyph render tofu boxes.
  - `CellKind::Checkbox(bool)` — 14 px checkbox with hover/click; state lives in your data
  - `CellKind::Button` — 14 px pill with label; click emits `TableEvents::cell_clicked`
  - `CellKind::Badge { fg, bg, corner_radius }` — status pill (`INFO`/`WARN`/`ERR`,
    `OK`/`FAIL`, chip strips) with explicit colors, hug-width by text (no
    min unlike `Button`), aligned by `col.align`, non-clickable.
    `corner_radius: None` = pill (`height/2`); `Some(r)` = a fixed radius.
- **Cell icons** — `TableRow::cell_texture(col) -> Option<TextureId>` paints
  a square icon (exe icon, thumbnail) sized to the row, left of the text in
  a `Text` cell or in place of the glyph in an `Icon` cell. A column too
  narrow for it simply gets no icon — it never spills into its neighbour.
- **Inline text editing** — set `TableConfig::text_editable = true` and
  override `TableRow::cell_editable(col)`. Double-click or F2 opens a
  `TextEdit`; Enter **or losing focus** (clicking another row, Tab) commits
  via `TableEvents::cell_edit_committed`, Esc cancels. An editor that stops
  being drawn (scrolled away, column hidden, row filtered out) commits too;
  a vanished row cancels. `state.start_editing(row, col, text)` on an
  off-screen row scrolls to it.
- **Row & cell styling** — per-row `RowStyle` (`bg`, `fg`, `weak`) and
  per-cell `CellStyle` (`bg`, `fg`); each overrides the theme.
- **Vertical centering by `Galley::mesh_bounds`** — glyphs are centered
  visually, not by full leading + descender (shared helper
  `egui_mods_core::text::ink_center_y`; a galley without visible glyphs
  falls back to the row-box center instead of `NaN`).
- **Shared painting** — `draw_arrow`, `draw_checkbox`,
  `draw_leading_texture`, `draw_icon_texture`, `arrow_size`, `arrow_center`,
  `checkbox_center`, `cell_icon_size`, `blend` (premultiplied "over"),
  `contrast_ink` (re-export of `egui_mods_core::color::contrast_ink`) are
  public; header, cells, editor, grid and
  scrollbar live in `paint`/`layout` (`#[doc(hidden)]`) and are used by
  `egui-vtree` as is, so table and tree can not drift apart.

## Quick start

```rust
use egui_vtable::{
    Align, ColumnDef, Selection, TableConfig, TableRow, TableState, TableTheme,
    virtual_table,
};

struct Row { id: u64, name: String }

impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => { let _ = write!(out, "{}", self.id); }
            1 => out.push_str(&self.name),
            _ => {}
        }
    }
    fn compare(&self, o: &Self, col: usize) -> std::cmp::Ordering {
        match col { 0 => self.id.cmp(&o.id), _ => self.name.cmp(&o.name) }
    }
    fn matches(&self, needle: &str) -> bool {
        self.name.to_lowercase().contains(&needle.to_lowercase())
    }
}

let rows: Vec<Row> = /* your data */;
let cols = vec![
    ColumnDef::new("ID").fixed(90.0).mono(true).align(Align::Right),
    ColumnDef::new("Name").sortable(true),
];
let cfg = TableConfig { selection: Selection::Multi, ..Default::default() };
let theme = TableTheme::default();
let mut state = TableState::new();

// inside egui closure:
let ev = virtual_table(ui, egui::Id::new("t"), &rows, /* rows_version */ 1,
                       &cols, &cfg, &theme, &mut state);
if let Some(i) = ev.clicked { println!("clicked row {i}"); }
```

## `TableConfig` flags

| Field | Default | Meaning |
|-------|---------|---------|
| `row_h`             | `20.0`  | fixed row height (px) |
| `header`            | `true`  | draw column titles + sort/hide interactions |
| `borders`           | outer+inner-h | which grid lines to draw |
| `row_bg`            | `false` | zebra background alternation |
| `selection`         | `Multi` | selection mode |
| `resizable`         | `true`  | drag column dividers |
| `hover`             | `true`  | subtle blue-tinted hover fill |
| `keyboard_nav`      | `true`  | arrow-key navigation |
| `copy_to_clipboard` | `true`  | Ctrl+C → TSV |
| `text_editable`     | `false` | enable inline `TextEdit` on cells whose `cell_editable(col)` returns `true` |
| `snap_scroll`       | `true`  | draw on whole rows (wheel still accumulates fractionally) — crisp text, IDA-like |
| `auto_scroll_on_append` | `false` | follow the tail while the user stays at the bottom |
| `columns_menu_title`| `"Колонки"` | header context-menu title; the menu appears only if some column is `hideable` |
| `drag_rows`         | `false` | rows are a drag source (see [Drag & drop](#drag--drop)) |
| `accept_drops`      | `false` | the table is a drop target |
| `drop_positions`    | `DropPositions::BETWEEN` | allowed drop positions: before / into / after |
| `drop_highlight`    | `true`  | paint the drop target (`TableTheme::drop_target`) and the "no drop" mark (`drop_denied`) |

## Rows with a table context (`TableRowCtx<C>` + `virtual_table_with`)

When cells need per-table data (image bitness for VA width, locale, value
formatting), implement `TableRowCtx<C>` instead of `TableRow` and call
`virtual_table_with(ui, id, &rows, &ctx, …)` — every method gets
`ctx: &C`. Any `TableRow` is automatically a `TableRowCtx<()>`.

Row-level hooks (both traits):

- `compare(other, col)` — **must be a total order** (like `Ord`). For
  `f64` use `a.total_cmp(&b)`, not `partial_cmp().unwrap()`: an
  inconsistent comparator may make `sort_by` panic (Rust ≥ 1.81). See the
  `Ratio` column (with `NaN`s) in `examples/demo.rs`.
- `compare_dir(other, col, asc)` — direction-aware ordering; override to
  keep "unknown" (`None`) values last in both directions.
- `key()` — stable row key (id, address): when `rows_version` changes the
  selection and the cursor are re-resolved by key, so collapsing a group or
  an external filter never moves the selection to a foreign row.
  `TableState::remap_selection(f)` does it manually for any mapping. The
  same key recognises the table's own dragged rows if `rows_version`
  changes mid-drag (see [Drag & drop](#drag--drop)).
- `hover_text(col)` — tooltip for a cell; `TableEvents::hovered` reports
  the `(row, col)` under the pointer either way.

Columns: `Sizing::Chars(n)` (`ColumnDef::chars(16)`) sizes a column to `n`
monospace glyphs + padding + sort arrow; `sort_external(true)` makes the
header toggle `state.sort` and emit `sort_changed` while the widget keeps
the source order (grouped lists, server-side sort). The header label always
uses `font_ui`, so Cyrillic titles of mono columns render properly.

Filter count **for the current frame**, before drawing (no one-frame lag on
filter change): `state.filtered_len(&rows, rows_version, &cols)` (or
`filtered_len_with` for `TableRowCtx`). It shares the index cache with the
widget, so the following `virtual_table` call does no second pass.

Read-only views as of the last drawn frame: `state.visible_len()`, `state.view()`
(display → source indices as drawn; without filter and sort the widget keeps
no array at all, so the first `view()` call materializes `0..n` once),
`state.cursor()`, `state.selection_anchor()`, `TableEvents::shown`. Layout constants `CELL_PAD_X`, `HEADER_PAD_X`,
`SORT_ARROW_W`, `SCROLLBAR_W` are public.

## Events (`TableEvents`)

Indices are **always** in the original `rows[]` order, not the sorted view.

- `clicked / double_clicked / activated / context / sort_changed / selection_changed`
- `cell_clicked: Option<(row, col)>` — for `Button` / `Checkbox`
- `checkbox_toggled: Option<(row, col)>` — you own the `bool`
- `cell_edit_committed: Option<(row, col, String)>` — apply to your model
- `hovered: Option<(row, col)>` — cell under the pointer
- `shown: usize` — rows that passed the filter ("shown N of M")
- drag & drop: `drag_started`, `dragging`, `drop_hover`, `dropped_on`,
  `drop_position`, `drop_over`, `dropped`, `drop_payload` — see below

## Drag & drop

Opt-in, like inline editing: with `drag_rows` and `accept_drops` off (the
default) the table behaves and costs exactly as before — no extra
hit-tests, no payload, no repaints. Both sides use one typed payload in
`egui::DragAndDrop`, so dragging **between widgets** (table ↔ table,
`egui-vtree` ↔ table) needs no glue code.

| Option | Default | Meaning |
|--------|---------|---------|
| `TableConfig::drag_rows` | `false` | pressing a row and moving past egui's drag threshold starts a drag of that row — or of the whole selection if the row is selected |
| `TableConfig::accept_drops` | `false` | the table reacts to any `RowDragPayload` (from itself, another table, a tree or your own code) |
| `TableConfig::drop_positions` | `BETWEEN` | `DropPositions { before, into, after }`; zones: with `into` + neighbours — top quarter *before*, bottom quarter *after*, middle *into*; without `into` — top/bottom half |
| `TableConfig::drop_highlight` | `true` | insertion line / target frame in `TableTheme::drop_target`, forbidden row frame in `TableTheme::drop_denied` |
| `TableRow::draggable()` | `true` | per-row veto for starting a drag |
| `TableRow::accepts_drop(payload, pos)` | `true` | per-row veto for a drop; the place to filter sources by `payload.source` |
| `TableRow::accepts_drop_empty(payload)` | `true` | veto for a drop into the **empty space below the rows** (an associated fn — there is no row; `TableRowCtx` gets `ctx`) |
| `TableRow::drag_label(payload, hover)` | `None` | text next to the pointer while dragging over this table (off by default) |

Payload: `RowDragPayload { source: Id, items: DragItems }`, where `source`
is the `id` passed to `virtual_table` / `virtual_tree` and `items` is
`DragItems::Rows(Vec<usize>)` (source indices, in display order) or
`DragItems::Nodes(Vec<u64>)` (tree `NodeId::to_u64()`; convert back with
`egui_vtree::dragged_nodes`).

Events (`TableEvents`):

- `drag_started: Option<usize>` — one frame, when the drag begins. A press
  on the scrollbar, the header or a column resizer never starts a row drag;
  neither does a row being edited inline.
- `dragging: bool` — a drag started by this table is in progress (button
  held, not cancelled by Esc).
- `drop_hover: Option<(usize, Rect)>` + `drop_position:
  Option<DropPosition>` — allowed target row under the pointer during any
  `RowDragPayload` drag, with its screen rect and `Before` / `Into` /
  `After`.
- `dropped_on: Option<usize>` — released over an allowed row (same frame
  as `drop_position`); `dropped: bool` — released over an allowed place in
  the table body (a row, or the empty space below the rows — then
  `dropped_on == None`).
- `drop_over: bool` — a drop is possible here (e.g. to highlight the whole
  panel); `drop_payload: Option<Arc<RowDragPayload>>` — the payload during
  `drop_over` / `dropped`.

Built-in rules: a row that is being dragged by this very table is never a
target; a row whose `accepts_drop` says `false` shows the "no drop" frame,
the `NoDrop` cursor and never yields `dropped_on`. Esc cancels the drag (no
drop). Near the top/bottom edge of the body the table autoscrolls (faster
closer to the edge); it requests frames only while it actually scrolls, and
not a single extra frame after the drag ends.

**Empty space below the rows** (or the whole body of an empty table) is a
target of its own, ruled by `accepts_drop_empty(payload)` (in
`TableRowCtx<C>` — `accepts_drop_empty(ctx, payload)`; an associated
function, since there is no row there):

- `true` (the default) — the empty zone, from the bottom of the last row to
  the bottom of the body, gets the `drop_target` frame (with
  `drop_highlight`), the cursor is `Grabbing`, `drop_over` is set and a
  release gives `dropped` with `dropped_on == None`;
- `false` — the zone gets the `drop_denied` frame, the cursor is `NoDrop`,
  and neither `drop_over` nor `dropped` is reported.

The default is "allowed" on purpose: that is how the empty space behaved
before the hook existed, and consumers already handle `dropped` with
`dropped_on == None` as "append to the end". A "denied" default would
silently turn those drops into no-ops; the widget cannot know the rule, so
the veto is the consumer's opt-out.

**Rebuilding `rows` during a drag.** The table remembers where its own drag
came from (a single row index or "the selection") together with the
`rows_version` at drag start and the `key()`s of the dragged rows. While
`rows_version` is unchanged, own rows are recognised by that origin (O(1)).
Once `rows_version` changes (the rows were rebuilt, indices may now point to
other rows), own rows are recognised **by key**: a row is "own" iff its
`key()` is among the keys captured at drag start. Rows without `key()` can't
be recognised after a rebuild — no row is rejected as "own" then, and
`accepts_drop` decides. Note that the payload (`DragItems::Rows`) still
holds the indices of the rows **at drag start**; if you rebuild during a
drag, map them through your own model (e.g. capture ids on
`drag_started`).

**Label next to the pointer** — `drag_label(payload, hover) ->
Option<String>` (`TableRowCtx`: `drag_label(ctx, payload, hover)`), `None`
by default. `hover: DropHover<'_, Self, usize>` tells what is under the
pointer: `row: Option<(&row, index)>` (`None` — the empty space),
`position: Option<DropPosition>` and `allowed: bool`. The label is painted
by the target table on the `Tooltip` layer, below-right of the pointer and
kept inside the window: background `TableTheme::bg`, text
`TableTheme::fg` in `font_ui`, border `drop_target` / `drop_denied` by
`allowed` — no new theme colors. It is shown only while the button is held
over the table body.

```rust
fn drag_label(ctx: &Hub, p: &RowDragPayload, hover: DropHover<'_, Self, usize>) -> Option<String> {
    Some(match (hover.allowed, hover.row) {
        (false, _) => "can't drop here".into(),
        (true, Some((row, _))) => format!("{} → {}", p.len(), row.name(ctx)),
        (true, None) => format!("{} → free samples", p.len()),
    })
}
```

**Known platform limitation — files from the OS file manager.** egui's
`hovered_files` / `dropped_files` are not routed through this machinery:
on Windows winit sends no `CursorMoved` during an OLE drag, so the row under
the pointer is unknown while files hover over the window. Handle external
files yourself (e.g. drop into the selected row).

```rust
// Only samples dragged from the "projects" tree may be dropped here.
impl TableRow for Sample {
    // …
    fn accepts_drop(&self, p: &RowDragPayload, _pos: DropPosition) -> bool {
        p.source == egui::Id::new("projects")
    }
}

let cfg = TableConfig { drag_rows: true, accept_drops: true, ..Default::default() };
let ev = virtual_table(ui, egui::Id::new("free-samples"), &rows, ver, &cols, &cfg, &theme, &mut st);
if ev.dropped
    && let Some(p) = &ev.drop_payload
    && let Some(nodes) = egui_vtree::dragged_nodes(p)
{
    // move `nodes` out of the tree into the table at `ev.dropped_on` / `ev.drop_position`
}
```

`examples/demo.rs` has a "drag & drop" toggle (reordering rows, including a
multi-selection); `egui-vtree/examples/demo.rs` shows tree ↔ table.

## Performance notes

- Zero allocation per cell text: `cell(col, &mut String)` writes into a
  buffer the widget reuses across cells.
- Index cache (filter+sort) rebuilds only on key change
  `(rows.len(), rows_version, filter, sort, mask)`. Between changes, zero sorts,
  and the view is borrowed, never copied, per frame.
- **Identity view**: with `filter == ""` and `sort == None` the display
  order is `0..n` stored as a single number — growth/shrink is O(1), no
  array at all.
- **Streaming with a filter** (no sort): appended rows are filtered
  incrementally (O(Δ)); truncation cuts the tail without a pass. The same holds
  for a row mask, including a mask that grows by extension.
- The cursor's display position is looked up only on navigation keys and
  cached; Ctrl+A on the identity view is a single interval.
- Truncated text: binary search over char boundaries; O(log n) layout calls
  vs. the naive linear approach. The `…` is part of the galley text and the
  "truncated" flag drives the tooltip — which is why cells do not use egui's
  own elision (`TextWrapping::overflow_character`).
- Per-cell `ui.interact` is only allocated for **interactive** cells
  (Checkbox, Button) or for hovered-and-truncated tooltips.

## Streaming (logs / packets / ticks — 100k+ per second)

There are **two storage primitives** in `egui-mods-core` designed for
different intensities:

| Primitive | Best for | Push cost | Eviction |
|---|---|---|---|
| `RingBuffer<T>` | Fixed cap, uniform data (single ring, all rows equal) | **O(1)**, no allocation after `new` (pre-sized `VecDeque`) | 1 oldest per push at cap |
| `RetentionBuffer<T, P>` | Configurable cap + batch drop + **pluggable policy** (per-bucket quotas, custom rules) | O(1) when below cap; one O(len) compaction pass per eviction batch | `batch_size` per event, chosen by `EvictionPolicy` |

### `RetentionBuffer` — default 1 M rows, batch 10 k

Defaults tuned for network / high-volume streaming:

```rust
use egui_mods_core::{RetentionBuffer, FifoOldest};

// 1_000_000 capacity, 10_000 batch drop, oldest-first FIFO. All from defaults.
let mut buf: RetentionBuffer<Packet> = RetentionBuffer::new();
// or configure explicitly:
let mut buf = RetentionBuffer::<Packet>::builder(500_000, 5_000, FifoOldest);

// Push at line rate.
let report = buf.push(pkt);
// If capacity was hit → report.victims() names sorted-ascending indices
// that got dropped. Apply the same shift to UI-state:
state.apply_eviction(&report);
```

### Custom policy — per-direction quotas for network capture

```rust
use egui_mods_core::{RetentionBuffer, BucketedFifo};

struct Pkt { dir: &'static str, /* … */ }

// Каждая сторона (in/out/lo) держит до 300_000; когда переполняется,
// самая «перекормленная» отдаёт свои старые записи первой.
let mut buf = RetentionBuffer::<Pkt, _>::builder(
    1_000_000, 10_000,
    BucketedFifo::new(300_000, |p: &Pkt| p.dir),
);
```

You can plug in `Custom::new(|items, target| { /* your indices */ })` for
arbitrary rules — drop by severity, expiry timestamp, whatever.

### The eviction report → UI state remap

`RetentionBuffer::push` returns an [`EvictionReport`] with sorted victim
indices. Feed it into the table:

```rust
let report = buf.push(item);
state.apply_eviction(&report); // remaps selection (+anchor), cursor, editing, scroll_to, scroll position
```

The remap is O(log |victims|) per tracked index via `partition_point` and
handles arbitrary non-contiguous victim sets (e.g. bucketed drops mixing
IN and OUT positions).

### `RingBuffer` — dumb fixed-cap, absolute minimum overhead

If you only need FIFO and don't care about buckets:

```rust
use egui_mods_core::RingBuffer;

let mut ring: RingBuffer<Packet> = RingBuffer::new(100_000);
let evicted = ring.push(pkt);
if evicted {
    state.shift_indices_for_eviction(); // slide-by-1 fast-path
}
```

### Key rules for stable high throughput

- **Do not bump `rows_version` on every push.** Streaming append does not
  change the semantic meaning of existing indices. Bump only on structural
  changes (user swapped the buffer, changed sort column, etc.).
- **Do not enable `sort` on streaming tables** unless you can afford
  O(n log n) per frame. Use insertion order — the buffer already gives you
  "newest at bottom".
- **`config.auto_scroll_on_append = true`** to follow the tail; as soon as
  the user scrolls up, follow-mode releases until they return to bottom.
- **Always feed the eviction report/flag back into the table state.**
  Otherwise a selection pinned to a row drifts onto whatever new packet
  takes its slot.

## Known limitations

- No horizontal scroll — column widths may sum to more than the table
  width (fixed widths and `min` never shrink); the overflow is clipped.
  Fine for VectRE-style layouts where columns are managed; call
  `state.set_column_hidden(col, true)` when the user opts out.
- `text_editable` uses `egui::TextEdit::singleline` — no rich text, no
  multiline (yet).

See [`docs/PORTING-PLAN.md`](../docs/PORTING-PLAN.md) for the original
spec against Dear ImGui's `virtual_table`.
