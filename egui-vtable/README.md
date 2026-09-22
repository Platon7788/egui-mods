# egui-vtable

Virtual table for [egui](https://github.com/emilk/egui) 0.36 — the widget
`egui_extras::TableBuilder` should have been for large datasets.

## Features

- **100 000+ rows** at 60 FPS: only visible rows are rendered per frame,
  index cache is rebuilt only when the sort/filter/rows-version key changes.
- **Columns**: `Fixed(px)` / `Stretch(weight)` / `Auto`; per-column
  `Align::{Left, Right, Center}`, `min` width, `mono` font, sortable,
  hideable.
- **Sort/filter**: click header to sort/toggle; right-click header for
  show/hide menu; call `state.set_filter(...)` for regex-free needle search.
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
  `TextEdit`; Enter commits via `TableEvents::cell_edit_committed`.
- **Row & cell styling** — per-row `RowStyle` (`bg`, `fg`, `weak`) and
  per-cell `CellStyle` (`bg`, `fg`); each overrides the theme.
- **Vertical centering by `Galley::mesh_bounds`** — glyphs are centered
  visually, not by full leading + descender.
- **Shared cell painting** — `draw_arrow`, `draw_checkbox`,
  `draw_leading_texture`, `draw_icon_texture`, `blend`, `contrast_ink` are
  public and used by `egui-vtree` too, so table and tree can not drift
  apart visually.

## Quick start

```rust
use egui_vtable::{
    Align, ColumnDef, Selection, Sizing, TableConfig, TableRow, TableState,
    TableTheme, virtual_table,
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
| `columns_menu_title`| `"Колонки"` | header context-menu title; the menu appears only if some column is `hideable` |

## Rows with a table context (`TableRowCtx<C>` + `virtual_table_with`)

When cells need per-table data (image bitness for VA width, locale, value
formatting), implement `TableRowCtx<C>` instead of `TableRow` and call
`virtual_table_with(ui, id, &rows, &ctx, …)` — every method gets
`ctx: &C`. Any `TableRow` is automatically a `TableRowCtx<()>`.

Row-level hooks (both traits):

- `compare_dir(other, col, asc)` — direction-aware ordering; override to
  keep "unknown" (`None`) values last in both directions.
- `key()` — stable row key (id, address): when `rows_version` changes the
  selection and the cursor are re-resolved by key, so collapsing a group or
  an external filter never moves the selection to a foreign row.
  `TableState::remap_selection(f)` does it manually for any mapping.
- `hover_text(col)` — tooltip for a cell; `TableEvents::hovered` reports
  the `(row, col)` under the pointer either way.

Columns: `Sizing::Chars(n)` (`ColumnDef::chars(16)`) sizes a column to `n`
monospace glyphs + padding + sort arrow; `sort_external(true)` makes the
header toggle `state.sort` and emit `sort_changed` while the widget keeps
the source order (grouped lists, server-side sort). The header label always
uses `font_ui`, so Cyrillic titles of mono columns render properly.

Read-only views of the frame: `state.visible_len()`, `state.view()`
(display → source indices as drawn), `state.cursor()`,
`TableEvents::shown`. Layout constants `CELL_PAD_X`, `HEADER_PAD_X`,
`SORT_ARROW_W`, `SCROLLBAR_W` are public.

## Events (`TableEvents`)

Indices are **always** in the original `rows[]` order, not the sorted view.

- `clicked / double_clicked / activated / context / sort_changed / selection_changed`
- `cell_clicked: Option<(row, col)>` — for `Button` / `Checkbox`
- `checkbox_toggled: Option<(row, col)>` — you own the `bool`
- `cell_edit_committed: Option<(row, col, String)>` — apply to your model
- `hovered: Option<(row, col)>` — cell under the pointer
- `shown: usize` — rows that passed the filter ("shown N of M")

## Performance notes

- Zero allocation per cell text: `cell(col, &mut String)` writes into a
  buffer the widget reuses across cells.
- Index cache (filter+sort) rebuilds only on key change
  `(rows.len(), rows_version, filter, sort)`. Between changes, zero sorts.
- **Streaming fast-path**: when `filter == ""` and `sort == None`, the index
  cache runs an incremental `view.extend(old_len..new_len)` on growth (or
  `truncate(new_len)` on shrink) — no full rebuild. Combined with a fixed
  `RingBuffer<R>` where `len` stays at capacity, updating the view costs
  **zero** work per frame.
- Truncated text: binary search over char boundaries; O(log n) layout calls
  vs. the naive linear approach.
- Per-cell `ui.interact` is only allocated for **interactive** cells
  (Checkbox, Button) or for hovered-and-truncated tooltips.

## Streaming (logs / packets / ticks — 100k+ per second)

There are **two storage primitives** in `egui-mods-core` designed for
different intensities:

| Primitive | Best for | Push cost | Eviction |
|---|---|---|---|
| `RingBuffer<T>` | Fixed cap, uniform data (single ring, all rows equal) | **O(1)**, zero-alloc via `MaybeUninit<T>` | 1 oldest per push at cap |
| `RetentionBuffer<T, P>` | Configurable cap + batch drop + **pluggable policy** (per-bucket quotas, custom rules) | O(1) when below cap; O(len − batch) memmove at eviction | `batch_size` per event, chosen by `EvictionPolicy` |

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
state.apply_eviction(&report); // remaps selection, cursor, editing, scroll_to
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

- No horizontal scroll — over-wide `Fixed` columns get clipped instead.
  Fine for VectRE-style layouts where columns are managed; call
  `state.set_column_hidden(col, true)` when the user opts out.
- `text_editable` uses `egui::TextEdit::singleline` — no rich text, no
  multiline (yet).

See [`docs/PORTING-PLAN.md`](../docs/PORTING-PLAN.md) for the original
spec against Dear ImGui's `virtual_table`.
