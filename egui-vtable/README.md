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
  - `CellKind::Icon` — a single glyph, centered by `mesh_bounds`
  - `CellKind::Checkbox(bool)` — 14 px checkbox with hover/click; state lives in your data
  - `CellKind::Button` — 14 px pill with label; click emits `TableEvents::cell_clicked`
- **Inline text editing** — set `TableConfig::text_editable = true` and
  override `TableRow::cell_editable(col)`. Double-click or F2 opens a
  `TextEdit`; Enter commits via `TableEvents::cell_edit_committed`.
- **Row & cell styling** — per-row `RowStyle` (`bg`, `fg`, `weak`) and
  per-cell `CellStyle` (`bg`, `fg`); each overrides the theme.
- **Vertical centering by `Galley::mesh_bounds`** — glyphs are centered
  visually, not by full leading + descender.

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

## Events (`TableEvents`)

Indices are **always** in the original `rows[]` order, not the sorted view.

- `clicked / double_clicked / activated / context / sort_changed / selection_changed`
- `cell_clicked: Option<(row, col)>` — for `Button` / `Checkbox`
- `checkbox_toggled: Option<(row, col)>` — you own the `bool`
- `cell_edit_committed: Option<(row, col, String)>` — apply to your model

## Performance notes

- Zero allocation per cell text: `cell(col, &mut String)` writes into a
  buffer the widget reuses across cells.
- Index cache (filter+sort) rebuilds only on key change
  `(rows.len(), rows_version, filter, sort)`. Between changes, zero sorts.
- Truncated text: binary search over char boundaries; O(log n) layout calls
  vs. the naive linear approach.
- Per-cell `ui.interact` is only allocated for **interactive** cells
  (Checkbox, Button) or for hovered-and-truncated tooltips.

## Known limitations

- No horizontal scroll — over-wide `Fixed` columns get clipped instead.
  Fine for VectRE-style layouts where columns are managed; call
  `state.set_column_hidden(col, true)` when the user opts out.
- `text_editable` uses `egui::TextEdit::singleline` — no rich text, no
  multiline (yet).

See [`docs/PORTING-PLAN.md`](../docs/PORTING-PLAN.md) for the original
spec against Dear ImGui's `virtual_table`.
