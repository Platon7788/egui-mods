# egui-window

A well-behaved floating **tool window** for [egui](https://github.com/emilk/egui)
0.36. What `egui::Window` should have been for embedding real content:
proper title bar with icon, close-`×` and collapse-`▾` buttons, real
resize handles on every edge and corner, and a soft multi-layer shadow.

Not a modal — no backdrop. Multiple windows coexist and get raised to the
top on click, each with its own persistent position, size and collapsed
state.

## Features

- **Draggable** — grab the title bar. Cursor changes to `Grab` on hover,
  but not when hovering the close / collapse buttons.
- **Double-click on title bar** toggles collapse — the standard Windows /
  Aqua pattern.
- **Resizable** from all four edges and all four corners; the bottom-right
  corner carries the classic hatch-mark hint. `.min_size` / `.max_size`
  clamp, and dragging the left or top edge anchors the opposite edge — at
  minimum width the window stops instead of sliding sideways. An axis with
  `min == max` gets no handle and no resize cursor.
- **`.default_pos_centered()`** — first show lands in the middle of the
  viewport (computed from `.default_size`, so set the size first); after
  that the stored position wins.
- **Viewport-safe** — position and size are always kept inside the current
  viewport, so a resolution change or an over-drag can never lose the
  window off-screen.
- **Collapsible** — one click on `▾` collapses to just the title bar
  (rounded on all four corners in this state), `▸` expands.
- **Closable** — a red `×` in the top-right; sets your `&mut bool` to
  `false`. The `×` is drawn without a background square; on hover it
  scales `+22 %` — same visual language as `egui-tabs`.
- **Icon slot** in the title bar (any string — an emoji, a single glyph).
- **Custom title font** — `.title_font(FontId::monospace(14.0))`.
- **z-order** — clicking anywhere on the window raises it above other
  `egui-window` instances via `ctx.move_to_top`.
- **Persistent state** — position, size, and collapsed flag are saved in
  `ctx.data`, keyed by the id passed to `WindowPanel::new`.
- **Multi-layer shadow** — six low-alpha rects for a real feeling of
  depth; opt-out via `.shadow(false)`.
- **Any content** — `content: FnOnce(&mut Ui)` — put your `egui-vtable`,
  `egui-vtree`, a form, a chart, whatever.

## Quick start

```rust
use egui_window::WindowPanel;

let mut open = true;

let response = WindowPanel::new("procmon")
    .title("Мониторинг процессов")
    .icon("🖥")
    .open(&mut open)
    .default_size([560.0, 480.0])
    .default_pos([80.0, 80.0])
    .min_size([300.0, 200.0])
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut filter);
            if ui.button("Очистить").clicked() { filter.clear(); }
        });
        virtual_table(ui, /* ... */);
    });

if response.dragged { /* user is moving the window this frame */ }
if response.resized { /* user is resizing it this frame */ }
```

## Builder API

| Method | Default | Effect |
|--------|---------|--------|
| `.new(id_salt)`         | —          | unique key for persistence |
| `.title(&str)`          | `""`       | text next to the icon |
| `.icon(&str)`           | none       | glyph / emoji, width auto-measured |
| `.title_font(FontId)`   | `proportional(13.5)` | override title font |
| `.icon_font(FontId)`    | `proportional(15)` | font for the icon glyph (icon fonts in a named family) |
| `.open(&mut bool)`      | none       | binds close button + hides window when `false` |
| `.collapsed(&mut bool)` | none       | app-controlled collapse (hotkeys); read before, written after the frame |
| `.auto_height(bool)`    | `false`    | height follows content (HUD, dialogs); vertical resize off |
| `.open_expanded(bool)`  | `true`     | a window closed while collapsed reopens expanded |
| `.draggable(bool)`      | `true`     | gate title-bar drag |
| `.resizable(bool)`      | `true`     | gate all resize handles |
| `.collapsible(bool)`    | `true`     | gate `▾` button + double-click toggle |
| `.closable(bool)`       | `true`     | gate `×` button |
| `.default_size([w, h])` | `480×360`  | starting size when no persisted state |
| `.default_pos([x, y])`  | `(120, 100)` | starting position |
| `.min_size([w, h])`     | `180×66`   | resize floor |
| `.max_size([w, h])`     | none       | resize ceiling |
| `.shadow(bool)`         | `true`     | multi-layer soft shadow |

Static helpers: `WindowPanel::set_collapsed(ctx, id_salt, bool)` and
`WindowPanel::is_collapsed(ctx, id_salt)` — for hotkeys (F3/F6) without
holding a `&mut bool`.

Resize handles exist only on free axes: `min_size.x == max_size.x` removes
the right edge, `auto_height` / `min.y == max.y` removes the bottom edge,
the corner needs both.

Body content is clipped to the window body (a wide table or long lines
never spill over neighbouring panels).

## Response

```rust
pub struct WindowResponse<R> {
    pub still_open: bool,  // false if × was clicked this frame
    pub collapsed:  bool,  // collapsed after this frame
    pub rect:       Rect,  // current position / size
    pub dragged:    bool,  // user is dragging the title bar this frame
    pub resized:    bool,  // user is dragging a resize handle this frame
    pub inner:      Option<R>, // value returned by the content closure
}
```

## First frame (headless tests)

A new `egui::Area` does a sizing pass (an empty frame) and fades in over
~0.1 s: shape colors of the first frames carry an alpha factor. When
asserting on colors in headless tests, drive `RawInput.time` forward (one
second per frame is plenty) and check from the second frame on.

## Persistence

State (position, size, collapsed) is stored via `ctx.data_mut` under the
window's `id`, so the window reappears exactly where the user left it.
Reset by calling with a different `id_salt` or clearing `ctx.data`.

State survives:
- Frame boundaries (obviously).
- Toggle of the `open` flag (close-and-reopen keeps the same position).
- Viewport / DPI changes — the window is clamped back inside the viewport
  before it renders, so nothing gets stuck off-screen.

The stored size is the **requested** one. Clamping to the viewport happens
only while drawing, so a window first shown on a small screen gets its
full size back on a bigger one; a resize by the user stores what the user
saw.

## Visual language (shared across crates)

- Close `×`: `rgb(220, 90, 90)`, 6.8 px base, `+22 %` on hover, **no
  background square**. Identical to `egui-tabs`.
- Collapse `▾/▸`: theme text color base, `rgb(80, 200, 120)` + `+22 %` on
  hover.
- Title bar background: `blend(window_fill, white_alpha(24))` — always
  visibly distinct from body regardless of the app theme.
- Body background: `blend(window_fill, white_alpha(14))` — the window is
  a shade lighter than the app form so it reads as a component in the
  same color family.

Change the constants at the top of `src/lib.rs` if you want a different
palette; the design is deliberately not exposed as public knobs — the goal
is *consistency across the workspace*, not per-window customization.

## Performance notes

- One `layout_no_wrap` per frame for the title and (optionally) the icon.
  egui's font cache dedupes across frames, so the cost is a `String`
  clone per glyph, not a full layout.
- Shadow: 6 rounded rects per frame with `shadow = true`. Cheap; each is
  a single quad in the tessellator.
- No allocations in the resize / drag hot path — everything reuses local
  `Vec2` deltas.
- State load / store: two `ctx.data_mut` calls per frame — negligible
  compared to layout.

## Known limitations (design decisions)

- **No resize from top / left edges.** Would require moving the position
  as well as changing the size — doable, deliberately skipped for MVP
  simplicity. The bottom-right corner covers 90 % of resize needs.
- **No snap-to-edges or docking.** These are a separate crate's problem;
  windows here float free.
- **No maximize button.** Utility tool windows rarely need it. If you do,
  set `state.size = viewport_size` from the outside via `ctx.data_mut`.
- **`Order::Middle`.** All windows live on the same egui order layer.
  Click-to-raise reorders them relative to each other but does not push
  them above `Order::Foreground` popups (correct behavior for tooltips
  and menus).

See [`egui-modal`](../egui-modal/) for the blocking card-dialog variant
with symmetric buttons and Enter/Esc hotkeys.
