# egui-tabs

Tab strip for [egui](https://github.com/emilk/egui) 0.36. Ported from a
Dear ImGui reverse-engineering tool, kept idiomatic for egui: the strip
is a widget that renders itself in one call, and the consumer keeps the
tab data.

## Features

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
- **Single-pass hit-test** — one `interact` per tab, plus overflow /
  add / close.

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
| `tab_height`        | `24.0` | strip height |
| `tab_min_width`     | `72.0` | shrink limit for a tab |
| `tab_max_width`     | `240.0`| grow limit for a tab |
| `pinned_tab_width`  | `40.0` | width of a pinned tab (icon-only) |
| `tab_padding_h`     | `9.0`  | horizontal padding inside a tab |
| `close_btn_size`    | `7.0`  | visual size of the close cross |
| `close_btn_gap`     | `12.0` | gap between title and close cross |
| `corner_radius`     | `5.0`  | tab corner rounding (top-only) |
| `dot_size`          | `7.0`  | status dot diameter |
| `accent_bar_h`      | `2.0`  | top accent bar on the active tab |
| `drag_threshold`    | `4.0`  | move-before-drag threshold |
| `close_glyph`       | `Cross`| `Cross` / `CrossBold` / `SquareX` / `CircleX` |
| `closable`          | `true` | show close buttons at all |
| `show_add_button`   | `false`| show `+` on the right |
| `overflow_dropdown` | `true` | show `▾` when tabs don't fit |
| `drag_reorder`      | `true` | drag to reorder |
| `confirm_close`     | `false`| show `egui-modal` confirmation on close |
| `show_status_dot`   | `true` | draw the per-tab status dot |

## Interop with `egui-modal`

`confirm_close = true` opens an `egui-modal::Modal` with a symmetric
"Отмена / Закрыть" footer. That is the only place this crate depends on
`egui-modal`.

## Non-goals

- Content area rendering is **not** part of the widget. Draw your content
  after `tabs.render(ui)` yourself, keyed by `tabs.active()`.
