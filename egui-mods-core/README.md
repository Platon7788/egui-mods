# egui-mods-core

Fundament for `egui-vtable`, `egui-vtree`, `egui-hex` etc.

Contains only what has proven necessary in at least two consumers — no
premature abstractions.

## What's inside

### `visible_rows(scroll_y, viewport_h, row_h, total) → VisibleRange`

Virtual-row clipper. Turns a scroll offset + viewport height + fixed row
height into a half-open `[first, last)` index range you should render.
Guarantees: never returns rows out of `[0, total)`, safe on `total = 0` and
`row_h ≤ 0`.

### `MultiSelection`

Multi-row selection over `usize` indices. `BTreeSet` inside so iteration is
ordered. Anchor tracked separately so Shift-drag has a stable starting
point independent of the current selection contents.

```rust
let mut s = MultiSelection::new();
s.single(3);            // click
s.range_to(7);          // Shift+click → {3, 4, 5, 6, 7}
s.toggle(1);            // Ctrl+click → adds/removes
```

### `Selection` enum

`None` / `Single` / `Multi`.

### `tsv::write_tsv`

`\t`-separated, `\n`-terminated text ready for the clipboard. `\t`, `\n`,
`\r` inside cells are collapsed to spaces so Excel/Numbers keep column
alignment.

## Non-goals

- Not tied to egui at the API level — types don't depend on egui — but the
  crate depends on `egui` transitively via workspace conventions.
- No fonts, no colors, no widgets — that all lives in the concrete crates.

## Version

`0.1.0` — early. API may change between minor versions until a `1.0` is
tagged.
