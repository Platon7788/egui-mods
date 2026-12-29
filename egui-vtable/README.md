# egui-vtable

Virtual table for [egui](https://github.com/emilk/egui) 0.38 — the widget
`egui_extras::TableBuilder` should have been for large datasets.

Rows with a stable, unique `TableRow::key` preserve click/double-click identity
across source revisions. Replacing a row must use a new key; unkeyed rows
retain revision-sensitive click protection.

## Examples & benchmarks

The opt-in native [streaming demo](examples/streaming.rs) starts **paused**:
`cargo run -p egui-vtable --example streaming`. Resume offers batches of 2,000
items every 50 ms (a 40,000 items/s target, not measured achieved throughput).
It uses a bounded `StreamQueue`, a reusable drain buffer and `StreamSource`
with 100,000 retained rows. Queue arrival wakes the UI without mouse input;
paused idle has no polling repaint loop. Copy refusals and interrupted drafts
are visible. `virtual_table` reads borrowed rows directly; `StreamSource`
handles FIFO sequence identity automatically. Clearing retained rows starts a new source
identity; queued incoming items are retained for the next drain.

The two streaming benchmarks are examples:
`cargo run --release -p egui-vtable --example bench_stream -- --list`
(and `egui-vtree --example bench_tree_stream`).

## Features

- **Action presentation**: `TableTheme::button_height = Some(28.0)` opts into
  taller cell buttons (clamped to the row); `header_separators = false` removes
  header vertical lines. Defaults retain the original compact rendering.
  `CellKind::ActionLink` is a keyboard-focusable text action with hover feedback,
  no idle frame, and the same click/tooltip routing as `Button`.

- **Virtualized large sources**: only visible rows are rendered per frame.
  Index rebuilds depend on sort/filter/source revisions and explicit invalidation.
  Actual frame cost depends on visible cells, text and consumer callbacks.
- **Columns**: `Fixed(px)` / `Stretch(weight)` / `Auto` / `Chars(n)`; per-column
  `Align::{Left, Right, Center}`, `min` / `max` widths, `mono` font, sortable,
  hideable. `header_align(Align::Center)` centers only the header; body alignment
  stays unchanged. `resizable(false)` locks a column while other columns can resize.
  `padding_x(1.0)` supports compact byte columns; the default remains 6 px.
  Width limits apply to layout, drag-resize and state overrides (a conflicting
  maximum is raised to the minimum). Capped stretch columns may leave spare space.
  A nonsortable header does not reserve room for a sort arrow.
  The header column popup is compact, left-aligned and shows a visible/total count.
  Append-follow keeps the tail visible when the viewport height changes; manual input wins.
  `TableState::is_at_bottom()` reports the last painted viewport for host-managed retention batches.
- **Sort/filter**: click header to sort/toggle; right-click header for
  show/hide menu; call `state.set_filter(...)` for regex-free needle search.
- **External row mask**: `state.set_row_mask(Some(Arc<[bool]>))` shows only
  rows with `mask[i] == true` (rows past the end are hidden), AND-ed with the
  text filter and compatible with sorting — for filters the rows cannot
  express through `matches` (search over another index, level/kind checkboxes).
  The mask is immutable and identified by its `Arc` pointer: passing the same
  `Arc` again is a cache hit, a new `Arc` is a new mask. A new mask that
  extends the old one (old is its prefix) re-checks only the newly covered
  rows when there is no sort. Prefix validation still scans the existing mask
  in the worst case; constructing the new immutable mask also has its own cost.
- **Selection**: `None` / `Single` / `Multi` with Shift-range and
  Ctrl-toggle and additive Ctrl+Shift ranges. UI ranges follow display order;
  programmatic `range_select_to` retains source-index semantics.
  `replace_selection` keeps the previous anchor if it is in the new set,
  otherwise takes the first incoming row; the cursor is the last one (same as
  `TreeState`). Ctrl+A
  replaces with the current view, including offscreen rows and excluding
  filter-hidden rows. Ctrl and platform Command work.
- **Scroll persistence**: `state.scroll_row()` / `set_scroll_row(f64)` read and
  restore the top visible row (display positions); `scroll_to_row(source_index)`
  jumps to a source row.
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
  - `CellKind::Button` — 14 px pill with label; click emits `TableEvents::cell_clicked`.
    A label wider than the pill (cell width − 2·8 px) is elided with `…` like `Text`;
    the full label stays in the hover tooltip and the AccessKit name.
  - `CellKind::Badge { fg, bg, corner_radius }` — status pill (`INFO`/`WARN`/`ERR`,
    `OK`/`FAIL`, chip strips) with explicit colors, hug-width by text (no
    min unlike `Button`), aligned by `col.align`, non-clickable. A label wider
    than the pill is elided with `…` (full text in the hover tooltip).
    `corner_radius: None` = pill (`height/2`); `Some(r)` = a fixed radius.
  - `CellKind::Meter { value, glyph, colors }` — static load/progress scale,
    with a canonical text label, optional repeated glyph and color overrides.
    `MeterValue` supports fractions, ranges and unknown values. Invalid numbers
    get a distinct marker rather than a misleading zero. No idle animation.
- **Multicolor Unicode text** — `cell_spans(col, out)` adds foreground colors
  to UTF-8 byte ranges in the canonical `cell()` text. Invalid or overlapping
  ranges are ignored; text remains intact. Copy/edit use the original text.
- **Rounded frames** — `TableConfig::corner_radius` (default `0`) rounds the
  outer frame. The tree uses the same geometry and painting rules.
- **Cell icons** — `TableRow::cell_texture(col) -> Option<TextureId>` paints
  a square icon (exe icon, thumbnail) sized to the row, left of the text in
  a `Text` cell or in place of the glyph in an `Icon` cell. A column too
  narrow for it simply gets no icon — it never spills into its neighbour.
- **Inline text editing** — set `TableConfig::text_editable = true` and
  override `TableRow::cell_editable(col)`. Double-click or F2 opens a
  `TextEdit`; Enter **or losing focus** (clicking another row, Tab) commits
  via `TableEvents::cell_edit_committed`, Esc cancels. An editor that stops
  being drawn (scrolled away, column hidden, row filtered out) commits too;
  commit requires validated identity and unchanged original contents. A vanished,
  ambiguous or changed object returns a recoverable interruption instead of
  applying the draft to another row. See [migration](docs/MIGRATION.md).
  `state.start_editing(row, col, text)` on an off-screen row scrolls to it.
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
  public. The header,
  cell, editor, grid and scrollbar internals of the public `paint`/`layout`
  modules are `#[doc(hidden)]` items, and the per-frame skeleton (geometry,
  scroll, header, grid/frame/drop mark, scrollbar, Ctrl+A/C gates) is the
  `#[doc(hidden)]` `frame` module; `egui-vtree` draws through them as is, so
  table and tree can not drift apart. The row traits stay separate on purpose
  (a shared supertrait would break every `impl TableRow for X`).

## Copy, recovery and cache controls

Ctrl+C emits canonical TSV for selected rows of the current view, in display
order. `CopyColumns::Visible` (default) exports every visible column;
`FirstVisible` only the first. Hidden selection is retained but not silently
exported. Cell tabs/newlines become spaces. `copy_limits` bounds rows, bytes,
cell callbacks and scanned rows; `copy_rejected` leaves the clipboard
unchanged on refusal. Callbacks still need their own allocation/time bounds.

`CopyColumns::Set(&[2, 0])` exports exactly those columns in that order
(regardless of hiding; still the canonical `cell` text). A set built at run time
needs no `Box::leak`: `state.set_copy_columns(Some(Arc<[usize]>))` overrides the
config until reset with `None`. With
`copy_overflow: CopyOverflow::Truncate` an over-limit copy puts the head
(whole rows up to the first overflow) on the clipboard and reports
`copy_truncated: Some(CopyTruncated { copied, total, reason })` — "copied N of
M" (`total` is `None` when the scan budget `max_scan_rows` stopped the copy;
counting stays within that budget); out-of-range `Set` indices give empty cells
and never reach `cell`; if not even the first row fits it is a plain `copy_rejected`. The default
`Refuse` is unchanged. `BoundedTsv::finish_partial()` is the same thing for
hand-rolled exports.

`input::take_copy_request_with` (in `egui-mods-core`) tells Ctrl+C from
Ctrl+Shift+C for hosts that handle copy themselves. A shared filter field
(`filter_bar(ui, &mut text, FilterBarOptions::new(hint, shown, total))`:
magnifier, hint, "N из M" inside the field, clear button, localizable
`FilterBarLabels`) is re-exported here.

**Export order.** `state.export_order(&rows, version, &cols)` returns an
`ExportView { order, columns, stamp }` — display order after filter/sort/mask
and the visible columns. While exporting in budgeted slices call
`view.data_stale(&state, &rows, version)` and `view.columns_valid(&cols)`
before each slice and abort when `data_stale || !columns_valid`: the export
writes by the captured `order` / `columns`, so a filter, sort, mask or
column-visibility change does not hurt it (`view.view_changed(&state, &cols)`
reports those, e.g. to offer a re-export), while `columns_valid` is `false`
once the column definitions shrink below a captured index. `data_stale` turns
`true` on a new `source_id`, a new `rows_version`, `invalidate_view()`
(conservatively: same-length data may have changed silently), a moved FIFO
head or `content_revision`, a **shorter** source, or a source that any widget
frame (or `filtered_len` / `export_order` call) saw shorter since the snapshot,
even if it has regrown since. Pure growth (append at the tail with everything
else unchanged) is *not* stale: captured indexes stay valid and the rows that
arrived later are simply not exported (`view.source_len()` vs `rows.len()`
tells). `view.is_stale(&state, &rows, version, &cols)` is
`data_stale || view_changed`. Comparing `view.stamp` with
`state.export_stamp(..)` directly is strict (any length change, growth
included, is "not equal"); use the methods above for export decisions.

**`rows_version` contract.** Bump it whenever row content is replaced or
reordered, including `clear()` followed by a refill. Only appending at the
tail and truncating the tail are allowed without a bump. A truncate + regrow
with no frame in between (e.g. `clear()` and refill in one handler) is
invisible to a source without `source_id` / FIFO window — neither the
table index nor `data_stale` can detect it.

`cell_edit_interrupted` is reported once; recovery remains until
`take_edit_draft()`. `start_editing` returns false if active/recovery text
would be overwritten. `stop_editing` discards only an active edit.
Unique stable keys and `rows_version` allow editors to follow reorders;
no-key transfers require explicit remap.

Call `invalidate_view()` when filter/sort context changes without a revision.
Eviction helpers invalidate even same-length storage. `release_cached_memory()`
frees derived buffers on a cold path, preserving preferences, selection,
edits and drag intent. The next frame rebuilds the view.
`set_column_hidden` / `set_column_width` return `bool`, reject indices at or
above 65,536 and sanitize widths.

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
let ev = virtual_table(ui, egui::Id::unique("t"), &rows, /* rows_version */ 1,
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
| `copy_limits`       | `CopyLimits::default()` | copy budget: rows, bytes, cell callbacks, scanned rows (see [Copy](#copy-recovery-and-cache-controls)) |
| `copy_columns`      | `CopyColumns::Visible` | which columns Ctrl+C exports: `Visible` / `FirstVisible` / `Set(&[..])` |
| `copy_overflow`     | `CopyOverflow::Refuse` | over-limit copy: refuse (`copy_rejected`) or `Truncate` to the head (`copy_truncated`) |
| `corner_radius`     | `0.0`   | rounded outer frame (px) |
| `text_editable`     | `false` | enable inline `TextEdit` on cells whose `cell_editable(col)` returns `true` |
| `snap_scroll`       | `true`  | draw on whole rows (wheel still accumulates fractionally) — crisp text, IDA-like |
| `auto_scroll_on_append` | `false` | follow the tail while the user stays at the bottom |
| `columns_menu_title`| `"Колонки"` | header context-menu title; the menu appears only if some column is `hideable`. A title built at run time (no `Box::leak`) goes through `state.set_columns_menu_title(Some(Arc<str>))` |
| `access_labels`     | `AccessLabels::EN` | AccessKit texts the widget builds itself (meter ` (unknown)` / ` (invalid)` suffixes); `AccessLabels::RU` is ready-made |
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

When the number of visible rows changes (filter, rows, mask), the widget
requests one more frame: a count drawn **before** the table from
`state.visible_len()` (e.g. `filter_bar`'s "N of M") catches up on its own,
without host code and without waiting for input. Idle frames request nothing.

Read-only views as of the last drawn frame: `state.visible_len()`, `state.view()`
(display → source indices as drawn; without filter and sort the widget keeps
no array at all, so the first `view()` call materializes `0..n` once),
`state.cursor()`, `state.selection_anchor()`, `TableEvents::shown`. Layout constants `CELL_PAD_X`, `HEADER_PAD_X`,
`SORT_ARROW_W`, `SCROLLBAR_W`, `ICON_GAP` are public.

## Events (`TableEvents`)

Indices are **always** in the original `rows[]` order, not the sorted view.

- `clicked / double_clicked / activated / context / sort_changed / selection_changed`
- `columns_changed` — the user hid/showed a column in the header menu or finished
  a resize (once, on release): the moment to save the layout
- `cell_clicked: Option<(row, col)>` — for `Button` / `Checkbox`
- `checkbox_toggled: Option<(row, col)>` — you own the `bool`
- `cell_edit_committed: Option<(row, col, String)>` — apply to your model
- `cell_edit_interrupted: Option<CellEditInterrupted<usize>>` — an edit that
  could not be committed safely; the draft waits in `take_edit_draft()`
- `source_sync: Option<SourceSync>` — FIFO delta (`Fifo { appended, evicted,
  mask_requires_remap }`) or `Reset(reason)` applied this frame
  (`virtual_table[_with]`)
- `hovered: Option<(row, col)>` — cell under the pointer
- `shown: usize` — rows that passed the filter ("shown N of M")
- `copy_rejected` / `copy_truncated` — refused / head-only copy (see above)
- drag & drop: `drag_started`, `dragging`, `drop_hover`, `dropped_on`,
  `drop_position`, `dropped`, `drop_payload`, `drop_hovering`,
  `body_rect` — see below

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
`DragItems::Rows(Vec<usize>)` (source indices, in display order),
`DragItems::RowRanges(RowRanges)` (the same indices as ranges: the table
uses it for selections of 4096+ rows over an unfiltered, unsorted view, so
dragging a million rows allocates nothing per row) or
`DragItems::Nodes(Vec<u64>)` (tree `NodeId::to_u64()`; convert back with
`egui_vtree::dragged_nodes`). Read a table payload with `rows_iter()`,
`contains_row(i)` or `row_ranges()`; collect `rows_iter()` when you need an
owned list.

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
- `drop_allowed()` — a drop is possible here (e.g. to highlight the whole
  panel; same as `drop_hovering == Some(true)`);
  `drop_payload: Option<Arc<RowDragPayload>>` — the payload during
  `drop_allowed()` / `dropped`.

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
  `drop_highlight`), the cursor is `Grabbing`, `drop_allowed()` is true and a
  release gives `dropped` with `dropped_on == None`;
- `false` — the zone gets the `drop_denied` frame, the cursor is `NoDrop`,
  and neither `drop_allowed()` nor `dropped` is reported.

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
`allowed` — no new theme colors. It is shown while the button is held over
the table body, and over the column header as a "can't drop" zone
(`row: None`, `allowed: false`, `NoDrop` cursor, no `drop_allowed()`).

`events.drop_hovering` is `Some(allowed)` while a payload is over the body or
the header (`None` otherwise) and `events.body_rect` is the body rectangle, so
a host can draw its own hint outside the widget. To make that hint look like
the widget's, call `theme.paint_drag_label(ctx, id, pointer, text, allowed)`
(low-level: `dnd::paint_drag_label`).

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
        p.source == egui::Id::unique("projects")
    }
}

let cfg = TableConfig { drag_rows: true, accept_drops: true, ..Default::default() };
let ev = virtual_table(ui, egui::Id::unique("free-samples"), &rows, ver, &cols, &cfg, &theme, &mut st);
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

- Text/span scratch buffers are reused. Layouts, interactions and consumer
  callbacks may allocate; this is not a zero-allocation frame guarantee.
- Index cache (filter+sort) rebuilds only on key change
  `(rows.len(), rows_version, filter, sort, mask)`. Between changes, zero sorts,
  and the view is borrowed, never copied, per frame.
- **Identity view**: with `filter == ""` and `sort == None` the display
  order is `0..n` stored as a single number — growth/shrink is O(1), no
  array at all.
- **Streaming with a filter** (no sort): appended rows are filtered
  incrementally (O(Δ) `get` calls on `Vec`, slices and `StreamSource`); truncation
  cuts the tail without a pass. The same holds
  for a row mask, including a mask that grows by extension; checking that
  the old mask is a prefix can still scan its existing entries.
- **Streaming under a sort**: appended rows are sorted separately and merged
  into the ordered index (O(Δ log n) compares, no full re-sort; rows edited in
  place need a `rows_version` bump to be re-sorted); a certified
  `FifoWindow` also drops evicted rows with one pass and no compares.
- The cursor's display position is looked up only on navigation keys and
  cached; Ctrl+A on the identity view is a single interval.
- Truncated text uses one shared elided layout job with egui's native
  overflow character; `Galley::elided` drives the automatic tooltip. This
  avoids repeated prefix layouts. Canonical copy/edit text is preserved.
  Opt-in `cell_display` can bound preview formatting to the available width;
  its callback cost remains the consumer's responsibility.
- Cell interactions and tooltip/accessibility paths register egui responses;
  their cost depends on visible cell kinds and host features.

## Streaming (logs / packets / ticks — 100k+ per second)

**Recommended model: `StreamSource<Row>` (a certified `FifoWindow`) fed through
a `StreamQueue` and rendered with `virtual_table[_with]`** — see
[Direct FIFO rendering](#direct-fifo-rendering). The widget synchronizes
selection, cursor, editor, drag and scrolling by itself, filtered/sorted views
are updated incrementally, and nothing has to be remapped by hand.

`RingBuffer<T>` (`egui-mods-core`) is the plain fixed-capacity storage that
`StreamSource` wraps: O(1) `push`, no allocation after `new`, one oldest row
evicted per push at capacity. Hosts that own their storage should move it to a
`StreamSource` so the widget can keep UI state in sync.

### Direct FIFO rendering

Use `StreamSource<Row>` with `virtual_table[_with]` for a borrowed
ring path. No full-source Vec or row cloning is needed for rendering.

- `StreamSource::new(capacity, max_batch)` — retained FIFO window; `push(row)`,
  `push_batch(vec)`, `push_batch_from(&mut vec)` (refusal returns/keeps the
  rows), `clear()` (new source identity), `get_mut(i)` (bumps the content
  revision).
- `StreamQueue::new(ctx, capacity)` — bounded producer → UI queue (cloneable
  handle): `send(item)` wakes the UI (`Full` / `Poisoned` refusals return the
  item), `drain_into(max_items, &mut out)` moves at most `max_items`,
  `pending()` reads the length.

```rust
use egui_vtable::{ColumnDef, StreamQueue, StreamSource, TableConfig, TableState, TableTheme,
                  virtual_table};

// setup (once): the producer thread gets `queue.clone()` and calls `send(row)`
let queue: StreamQueue<Row> = StreamQueue::new(ctx.clone(), 100_000);
let mut source: StreamSource<Row> = StreamSource::new(100_000, 2_000);
let mut scratch: Vec<Row> = Vec::new();

// every frame, before the table: drain with a budget, then publish the batch
if scratch.is_empty() {
    let _ = queue.drain_into(2_000, &mut scratch);
}
if !scratch.is_empty() && source.push_batch_from(&mut scratch).is_err() {
    // refused: `scratch` still holds the rows — retry later or report
}
let ev = virtual_table(ui, egui::Id::unique("log"), &source, 0, &cols,
                              &TableConfig { auto_scroll_on_append: true, ..Default::default() },
                              &TableTheme::default(), &mut state);
```

See `examples/streaming.rs` for the full producer/pause/recovery loop.
`push_batch_from(&mut batch)` reuses producer storage; refusals preserve the
batch. UI synchronizes selection, cursor, editor and scrolling automatically.

Slices and `Vec` are `TableSource`s without identity (the caller's
`rows_version` contract applies); FIFO streams use `StreamSource`. Custom
sources must provide a dense, immutable snapshot for the entire widget call.

An unchanged filter-only FIFO view tests only the newly retained tail.
Sorting, changed context and positional masks use full rebuilds. Update
`rows_version` or call `invalidate_view()` after context changes. After
FIFO eviction, a positional mask is cleared until a fresh `set_row_mask`;
`source_sync` reports `mask_requires_remap`.

Own index-based drags are cancelled on eviction or source replacement.
Synchronize a changed source before consuming its drop events. Interrupted
edit drafts remain recoverable. `auto_scroll_on_append` follows the tail until
explicit user scrolling releases it.

`StreamQueue` bounds queued item count and coalesces repaint wakeups. Drain
before painting, with a finite count budget; do not hold the queue mutex in
row callbacks. Item size and callback duration need their own host bounds.
For multiple tabs, drain all live sources outside rendering with a shared work
budget; render only visible tables. Hidden state synchronizes on its next widget
or `filtered_len` call: do not use stale positional selection against an
updated source. The latter call also rebuilds the view when required. Count
limits do not bound packet payload bytes; shared `Arc` data stays alive until
its last owner is dropped. Closing a tab must explicitly stop its producer and
release queue handles. At 100 tabs × 100,000 rows, plan for 10 million retained
records plus queues and view indices, with an application-wide memory budget.
See [migration notes](docs/MIGRATION.md) for detailed lifecycle contracts.

### Display previews and custom tooltips

`cell_display(col, layout, out)` can format only the text that fits the visible
cell. `layout.available_width` excludes padding, a leading texture and clipping;
the tree also excludes indentation and its triangle. `layout.glyph_width(ch)`
measures the renderer's normalized font only when requested. For monospace hex,
derive a bounded byte count from that advance; shaping of general text still
belongs to egui. The default calls `cell`, preserving existing implementations.

`cell` remains the canonical copy/edit text. Override `cell_display_spans` when
the preview differs: its UTF-8 ranges must refer to the displayed text, while
`cell_spans` remains canonical. Accessibility row labels describe the displayed
first column. These hooks do not retain or modify source data.

For a rich tooltip, return `true` from the cheap `has_hover_ui(col)` query and
draw content in `hover_ui(col, ui)`. The latter runs inside egui's actual tooltip
closure, after its hover policy permits opening; it replaces the automatic
truncation tooltip. Existing `hover_text` remains the compatible simple-text
fallback. Keep tooltip work bounded or virtualized; payload caching and packet
formatting are consumer responsibilities. Context-aware rows have the same hooks.

## Known limitations

- No horizontal scroll — column widths may sum to more than the table
  width (fixed widths and `min` never shrink); the overflow is clipped.
  Fine for VectRE-style layouts where columns are managed; call
  `state.set_column_hidden(col, true)` when the user opts out.
- `text_editable` uses `egui::TextEdit::singleline` — no rich text, no
  multiline (yet).

## Guarding externally prepared row order

For an externally filtered/sorted worker result, keep columns `sort_external(true)`
and call `state.set_accepted_external_sort(actual_worker_sort)` after publishing
its accepted rows. `None` means an accepted unsorted order; this method opts in
to the guard. Header sort changes are compared with the accepted sort in the
same frame, before any row, keyboard or clipboard action can be emitted.
Use `set_prepared_interactions_ready(false)` while the requested query, mask,
source or context differs from the accepted result; set true only when those
external keys match. Generic code cannot observe their revisions itself.

Pending rows retain paint, tooltips, header controls, wheel and scrollbar;
selection, activation, editing, row drag/drop, buttons/checkbox events and copy
are blocked. Existing editor drafts remain until readiness resumes. This guard
does not prepare an index or move default filtering/sorting to a worker: the
caller owns accepted row order, identity and bounded worker/retirement policy.
`clear_accepted_external_sort()` turns the guard off (default synchronous policy). Without
opting in, existing synchronous behavior is unchanged.

Cell `hover_text` and `hover_ui` hints also work over buttons and checkboxes in selectable rows; hover alone never activates a control.

Per-cell controls can be disabled through `TableRow::cell_enabled` (or
`TableRowCtx::cell_enabled`). Geometry and IDs remain stable; disabled controls
are dimmed and do not accept pointer or keyboard activation. Row selection and
reason tooltips remain available. The default is `true`.


### Custom egui controls in cells

`TableRow::cell_ui(col, ui) -> bool` (or `TableRowCtx::cell_ui(ctx, col, ui)`)
can place a real `egui::ComboBox`, slider or other control inside a visible cell.
Return `true` to replace the default cell renderer, input, tooltip and inline editor.
Return `false` without constructing widgets or mutating the UI to keep existing behavior.
The child UI has the full column content rectangle (with column padding), clipped to
its visible portion, and a stable row/column ID. Supply a stable `key()` for identity
across reorder/filter/version changes. Fully clipped rows/columns are not called.
Return `false` from `has_cell_ui(col)` for text-only columns: the table then skips the
child `Ui` it would otherwise build for every visible cell.
`cell_enabled` also disables custom controls. Row selection, navigation and canonical
`cell` text for clipboard export remain available in the other cells.

```rust,ignore
fn cell_ui(&self, ctx: &PolicyContext, col: usize, ui: &mut egui::Ui) -> bool {
    if col != 2 { return false; }
    let mut policy = ctx.policy_for(self.key);
    egui::ComboBox::from_id_salt("policy")
        .selected_text(policy.label())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut policy, Policy::Direct, "Direct");
            ui.selectable_value(&mut policy, Policy::Tunnel(1), "Tunnel 1");
        });
    ctx.queue_policy(self.key, policy); // apply model changes after virtual_table_with
    true
}
```

The callback receives `&self`: stage actions through the context/interior mutability
rather than changing the source snapshot during painting. Popups and their input are
owned by the real egui control, not by a table-level overlay.
