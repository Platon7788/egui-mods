# egui-tabs

Tab strip for [egui](https://github.com/emilk/egui) 0.36. Ported from a
Dear ImGui reverse-engineering tool, kept idiomatic for egui: the strip
is a widget that renders itself in one call, and the consumer keeps the
tab data.

## Shape

Trapezoidal tabs with a left-side diagonal skew and rounded right
corners — «купол» look, modern and readable at small sizes. Neighbours
overlap by a few pixels so the next tab's diagonal covers the previous
tab's straight edge; the active tab always renders on top (z-top) so
its full rounded silhouette stays intact. Under active is a thin
accent underline in the tab's own color.

## Features

- **Trapezoid form** — left skew (14 px default), rounded top-right
  (10 px) and bot-right (6 px) corners; drop-shadow 2 px, optional
  hairline. All numeric knobs live in `TabControlConfig`.
- **Per-tab color** — `TabItem::tab_color()` sets the active fill;
  inactive tabs are the same hue but desaturated + darkened via
  `TabTheme::inactive_saturation` / `inactive_darken`.
- **Gradient fill** — `GradientStyle::{Flat, Vertical, Diagonal}` gives
  a flat / top-lighter / diagonal-lighter look via per-vertex colors
  on a Mesh (no extra shape calls).
- **Point-in-trapezoid hit-test** — precise: clicks in the diagonal
  «hole» of a neighbour's rect don't register on it; active is always
  the top hit.
- **Drag-reorder** with a threshold + accent outline while dragging.
- **Overflow dropdown**: when tab widths sum > available strip width, a
  `▾` button on the right shows the hidden tabs.
- **Pinned tabs** sit on the left, are compact, never scroll out.
- **Add button** (`+`) — emits `TabAction::AddRequested`.
- **Status dots** per tab: `Active` (green) / `Inactive` (grey) /
  `Warning` (amber) / `Error` (red) / `Dirty` (cyan, replaces the close
  glyph) / `None` (hidden slot).
- **Badges** — small pill with text and color, drawn after the title.
- **Tooltips** — per-tab, plain text.
- **Close button** — 7 px cross that's always red; on hover, scales +20 %
  (no square background). Gated per-tab via `TabItem::is_closable` and
  globally via `TabControlConfig::closable`.
- **Confirm-close** dialog via `egui-modal` when `confirm_close = true`.

## Theming

Two ways to color the strip:

1. **Direct API.** Set `TabTheme` fields yourself (`strip_bg`,
   `tab_bg_hover`, `tab_bg_active`, `accent`, `separator`, `text`,
   `tab_shadow`, `inactive_saturation`, `inactive_darken`,
   `gradient_lighten`, dot colors).
2. **Workspace themes.** Use `egui_theme_kit::widgets::tab_theme(pack.palette)`
   — the palette drives every color in one call, coherent with the
   rest of the workspace widgets.

## Quick start

```rust
use egui_tabs::{TabControl, TabItem, TabAction};

struct DocTab { name: String }
impl TabItem for DocTab { fn title(&self) -> &str { &self.name } }

let mut tabs: TabControl<DocTab> = TabControl::new("main");
tabs.add(DocTab { name: "file 1".into() });
tabs.add(DocTab { name: "file 2".into() });

// inside egui closure:
match tabs.render(ui) {
    Some(TabAction::Closed(id))       => { /* remove your model row */ }
    Some(TabAction::Activated(id))    => { /* focus your view */ }
    Some(TabAction::DoubleClicked(id))=> { /* rename? */ }
    Some(TabAction::Reordered(id))    => { /* persist order */ }
    Some(TabAction::AddRequested)     => { tabs.add(DocTab { name: "new".into() }); }
    None                              => {}
}
```

## `TabControlConfig` (defaults)

| Field | Default | Meaning |
|-------|---------|---------|
| `tab_height`            | `24.0`      | strip height |
| `tab_min_width`         | `72.0`      | shrink limit for a tab |
| `tab_max_width`         | `240.0`     | grow limit for a tab |
| `pinned_tab_width`      | `40.0`      | width of a pinned tab (icon-only) |
| `tab_padding_h`         | `9.0`       | horizontal padding inside a tab |
| `close_btn_size`        | `7.0`       | visual size of the close cross |
| `close_btn_gap`         | `12.0`      | gap between title and close cross |
| `dot_size`              | `7.0`       | status dot diameter |
| `accent_bar_h`          | `2.0`       | underline height under the active tab |
| `drag_threshold`        | `4.0`       | move-before-drag threshold |
| `close_glyph`           | `Cross`     | `Cross` / `CrossBold` / `SquareX` / `CircleX` |
| `closable`              | `true`      | show close buttons at all |
| `show_add_button`       | `false`     | show `+` on the right |
| `overflow_dropdown`     | `true`      | show `▾` when tabs don't fit |
| `drag_reorder`          | `true`      | drag to reorder |
| `confirm_close`         | `false`     | show `egui-modal` confirmation on close |
| `defer_close`           | `false`     | emit `CloseRequested` instead of closing; consumer confirms and calls `remove` |
| `show_status_dot`       | `true`      | draw the per-tab status dot |
| `skew_px`               | `18.0`      | width of the left diagonal skew (px) |
| `overlap_px`            | `6.0`       | horizontal overlap between neighbouring tabs |
| `top_corner_radius`     | `6.0`       | radius of the right-top rounded corner |
| `bot_corner_radius`     | `4.0`       | radius of the right-bottom rounded corner |
| `left_corner_radius`    | `3.0`       | bezier softening of both diagonal corners |
| `gradient`              | `Flat`      | `Flat` / `Vertical` / `Diagonal` per-vertex fill |
| `show_active_underline` | `true`      | thin colored bar under the active tab |

## Interop with `egui-modal`

`confirm_close = true` opens an `egui-modal::Modal` with a symmetric
"Отмена / Закрыть" footer. That is the only place this crate depends on
`egui-modal`.

## Deferred close (external confirmation)

For consumers with their own confirmation dialog — custom i18n, a
project-wide modal manager, or logic like "warn only when the tab is
dirty" — set `defer_close = true`. The close button then emits
`TabAction::CloseRequested(TabId)` **without** removing the tab; the
widget waits for the consumer's decision.

```rust,ignore
let cfg = TabControlConfig { defer_close: true, ..Default::default() };
let mut tabs: TabControl<DocTab> = TabControl::with_config("main", cfg);

match tabs.render(ui) {
    Some(TabAction::CloseRequested(id)) => {
        if tab_needs_confirm(id) {
            open_my_modal(id); // your dialog, your i18n
        } else {
            tabs.remove(id);   // silent close — no follow-up event
        }
    }
    // ... after the modal returns "yes":
    // tabs.remove(confirmed_id);
    _ => {}
}
```

Priority: `defer_close` **overrides** `confirm_close`. `remove()` is a
silent mutation — no `TabAction::Closed` is emitted for it, symmetric to
`add()`. If the user clicks the cross while your modal is still open,
you'll get another `CloseRequested` with the same id — dedupe on your
side (e.g. skip when the modal for that id is already open).

## Consumer keys and reorder

- **Find a tab by consumer key.** `TabControl::find_id(|item| ...)` is a
  linear search that returns the matching `TabId` (or `None`). Use when
  your source of truth has its own id (`image_id: u64`, path, whatever)
  and you don't want a parallel `HashMap<K, TabId>`.
- **Read the current order.** `TabControl::order()` yields `TabId`s in
  strip order without allocating. After `TabAction::Reordered(id)` the
  iterator already reflects the new layout on the same frame — you can
  rebuild your parallel `Vec<T>` immediately.

## Non-goals

- Content area rendering is **not** part of the widget. Draw your content
  after `tabs.render(ui)` yourself, keyed by `tabs.active()`.
