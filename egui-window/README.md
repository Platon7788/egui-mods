# egui-window

A well-behaved floating **tool window** for [egui](https://github.com/emilk/egui)
0.38. What `egui::Window` should have been for embedding real content:
proper title bar with icon, close-`×` and collapse-`▾` buttons, real
resize handles on every edge and corner, and a soft shadow.

Not a modal — no backdrop. Multiple windows coexist and get raised to the
top on click, each with its own position, size and collapsed state.

## Features

- **Draggable** — grab the title bar with the primary button (the middle
  button never moves the window). The cursor is `Grab` on hover and
  `Grabbing` while dragging. The window is pinned to the cursor (start
  position + total drag delta), so dragging past a screen edge and back has
  no dead zone.
- **Partially off-screen allowed** — a window may be pushed past the left,
  right or bottom edge of its area, but at least 96 px of the title bar
  (and the whole title bar vertically) always stays visible. The top edge
  never goes above the area. This clamp is the only source of truth (the
  underlying `egui::Area` runs with `constrain(false)`).
- **Area** — by default `ctx.content_rect()` (screen minus safe-area; it
  does **not** exclude panels). After your panels, pass
  what is left of the root `Ui` — `.constrain_to(ui.available_rect_before_wrap())`
  — to keep windows off them. The area drives clamping,
  centering, maximize and paint clipping.
- **Double-click on title bar** toggles collapse.
- **Resizable** from all four edges and all four corners; like dragging,
  resizing is computed from the rect at press time plus the total drag
  delta, so an edge that hit `min_size` / `max_size` / the screen edge is
  back under the cursor as soon as you return. The bottom-right corner
  carries the hatch-mark hint; **double-clicking it resets to
  `default_size`**. An axis with `min == max` gets no handle.
- **Maximize** (opt-in) — `.maximizable(true)` adds a "maximize / restore"
  button. A maximized window fills the area (and follows its size), can't be
  dragged or resized; the previous rect stays in `WindowState` and comes
  back on restore. Double-click on the title still collapses.
- **Snapping** (opt-in) — `.snap(8.0)`: while dragging, window edges stick
  to area edges and to edges of other visible `egui-window`s; while
  resizing, the dragged edge does. Closed windows are ignored.
- **Collapsible** — `▾` collapses to just the title bar, `▸` expands.
- **Closable** — a red `×`, shown only when `.open(&mut bool)` is bound.
- **`Esc` to close** (opt-in) — `.close_on_escape(true)` closes the top
  `egui-window`. A primary press before Escape in the same input batch
  targets the pressed window, independent of callback order. `Esc` is handled **after** the body, so a widget that
  consumes it (`consume_key` — cancel a search, a selection) wins. It does
  not close when a modal layer is open (`egui::Modal`, `egui-modal`), a
  popup is open, or a text edit had focus in the previous frame (the first
  `Esc` only leaves the field — egui drops focus on `Esc` before widgets
  run). One press closes one window.
- **Title bar** — icon slot, title truncated with `…` before the buttons,
  your own widgets via `.title_bar_extra(|ui| ...)` (laid out right to
  left, before the built-in buttons), and the title bar `Response` in
  `WindowResponse::title` (e.g. for `context_menu`). Title text is
  centered by font metrics, so titles with and without descenders share a
  baseline. A title bar too narrow for its buttons collapses them into one
  window-actions menu (`WindowLabels::overflow`).
- **Body** — clipped to the window; `.scroll(true)` wraps it in a
  `ScrollArea`; `.auto_height(true)` sizes the window to its content (the
  body is bounded by the bottom of the area, so `available_height()` is
  finite).
- **Optional workspace frame** — `.body_frame(true)` adds a separately
  themed inset frame below the title bar. The existing body margin remains
  additive; docking keeps the default frameless body and zero margin.
- **Theme and labels** — every color in `WindowTheme`, AccessKit labels in
  `WindowLabels` (Russian by default, like `egui-tabs`).
- **Accessibility** — the window is an AccessKit `Window` node named after
  the title; `×`, `▾/▸` and maximize are labeled buttons, reachable with
  Tab (focus ring drawn when keyboard-focused). Resize handles and the
  title bar are not focusable.
- **z-order** — pressing anywhere on the window raises it (done by
  `egui::Area` itself); `WindowPanel::bring_to_front(ctx, id)` raises it at
  its next show (a closed window does not come alive early).
- **Soft shadow** — one blurred epaint rect (`Shadow::as_shape`); opt out
  with `.shadow(false)`.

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
    .close_on_escape(true)
    .snap(8.0)
    .maximizable(true)
    .title_bar_extra(|ui| {
        if ui.small_button("⟳").clicked() { /* refresh */ }
    })
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut filter);
            if ui.button("Очистить").clicked() { filter.clear(); }
        });
        virtual_table(ui, /* ... */);
    });

if let Some(title) = &response.title {
    title.context_menu(|ui| { /* ... */ });
}
```

## Builder API

| Method | Default | Effect |
|--------|---------|--------|
| `.new(id_salt)`         | —          | unique key for the stored state |
| `.title(..)`            | `""`       | `&str` / `String` / `Cow<str>`; truncated with `…` |
| `.icon(..)`             | none       | glyph / emoji, width auto-measured |
| `.title_font(FontId)`   | `proportional(13.5)` | title font |
| `.icon_font(FontId)`    | `proportional(15)` | icon font (icon fonts in a named family) |
| `.open(&mut bool)`      | none       | hides window when `false`; enables `×` and `Esc` |
| `.theme(&WindowTheme)`  | `WindowTheme::DEFAULT` | frame colors |
| `.labels(&WindowLabels)`| `WindowLabels::DEFAULT` | AccessKit labels (`WindowLabels::ENGLISH` is ready) |
| `.title_bar_extra(f)`   | none       | your widgets in the title bar |
| `.auto_height(bool)`    | `false`    | height follows content; vertical resize off |
| `.scroll(bool)`         | `false`    | body inside a `ScrollArea` (both axes) |
| `.open_expanded(bool)`  | `true`     | a window closed while collapsed reopens expanded |
| `.close_on_escape(bool)`| `false`    | `Esc` closes the top window |
| `.snap(px)`             | `0` (off)  | snap while dragging / resizing |
| `.maximizable(bool)`    | `false`    | maximize / restore button |
| `.constrain_to(Rect)`   | `ctx.content_rect()` | area for clamp, centering, maximize, clipping |
| `.draggable(bool)`      | `true`     | title-bar drag |
| `.resizable(bool)`      | `true`     | resize handles |
| `.collapsible(bool)`    | `true`     | `▾` button + double-click toggle |
| `.closable(bool)`       | `true`     | `×` button (needs `.open`) |
| `.default_size([w, h])` | `480×360`  | first size; grip double-click returns to it |
| `.default_pos([x, y])`  | `(120, 100)` | first position |
| `.default_pos_centered()` | off      | first show centered in the area |
| `.min_size([w, h])`     | `180×66`   | resize floor |
| `.max_size([w, h])`     | none       | resize ceiling |
| `.shadow(bool)`         | `true`     | soft shadow |
| `.body_margin(Margin)`  | `10×8`     | inner margin of the body; `Margin::ZERO` puts content flush with the frame (e.g. a tab strip) |
| `.body_frame(bool)`     | `false`    | themed inset workspace frame below the title bar |
| `.fit_restored(bool)`   | `false`    | a window restored by `set_state` is moved (and shrunk if needed) fully inside the area |

Limits are normalized at `show`, so builder order does not matter:
negative `min_size` → 0, `min_size.y` is at least title bar + 1 px,
non-finite `min_size` → the default, `max_size` below `min_size` is raised
to it, `NaN` in `max_size` means "no limit", a non-finite or non-positive
`default_size` → `480×360`.

Title and icon font sizes are normalized to `1..=128` logical points;
invalid sizes use their defaults. Their font family is preserved and must
be registered with egui by the application.

Static helpers (all take the same `id_salt` as `WindowPanel::new`):

| Function | Effect |
|----------|--------|
| `WindowPanel::state(ctx, id) -> Option<WindowState>` | snapshot for saving a layout |
| `WindowPanel::set_state(ctx, id, WindowState)` | restore a layout, collapse or expand from outside (next frame; also cancels an active gesture) |
| `WindowPanel::close_button_rect(ctx, id) -> Option<Rect>` | the × hit rect from the last drawn frame (what is painted and clicked; for app tests, like `Modal::close_button_rect`); `None` when the window was not drawn, is hidden, has no × (`closable(false)` / no `open`) or the header collapsed into the overflow menu |
| `WindowPanel::bring_to_front(ctx, id)` | raise at the next show |
| `WindowPanel::drawn_rect(ctx, id) -> Option<Rect>` | the drawn rect from the last show; `None` before the first show or after `forget` |
| `WindowPanel::layer_id(ctx, id) -> LayerId` | the window's layer in the current viewport (for `Memory` queries) |
| `WindowPanel::forget(ctx, id) -> Option<WindowState>` | return and remove the current viewport's window state when its owner permanently disposes of it |

## Response

```rust
#[non_exhaustive]
pub struct WindowResponse<R> {
    pub still_open: bool,  // false if × / Esc closed it this frame
    pub collapsed:  bool,  // collapsed after this frame
    pub maximized:  bool,  // maximized after this frame
    pub rect:       Rect,  // drawn rect this frame
    pub requested_state: WindowState, // requested layout, independent of viewport clipping
    pub dragged:    bool,  // user is dragging the title bar this frame
    pub resized:    bool,  // user is dragging a resize handle this frame
    pub drag_finished: bool, // primary release; final position already applied
    pub resize_finished: bool, // primary release; final size already applied
    pub drag_cancelled: bool, // interruption; retain the latest applied position
    pub resize_cancelled: bool, // interruption; retain the latest applied size
    pub layout_changed: bool, // finish/cancel/collapse/maximize/close — save point
    pub hovered:    bool,  // pointer is over the window (not covered)
    pub is_top:     bool,  // top-most visible egui-window
    pub title:      Option<Response>, // title bar response (None if not drawn)
    pub inner:      Option<R>, // value returned by the content closure
}
```

`is_top` only considers `egui-window`s: plain `egui::Area`s (HUDs,
toolbars) and `egui::Window`s on `Order::Middle` are ignored.
It observes physical layer order at callback time. egui applies pending
`move_to_top` requests at end-pass; this field does not predict later callbacks.
Escape routing is separate and respects the input event order.

Save `requested_state` on completion or cancellation, rather than using
`rect` as a layout snapshot. An idle frame does not report a completed gesture.

## Contracts

### Geometry and lifecycle

`WindowResponse::rect` is the outer frame that was actually drawn — use it for
hit-testing, context menus and drop targets. `requested_state` is the
snapshot to persist: a temporary viewport shrink, collapse and maximize do not
replace the restore size with a clipped one.

`dragged` / `resized` mean an active primary gesture. To save when it ends use
`drag_finished` / `resize_finished`; the final pointer move on release is
already part of the snapshot. Cancellation is reported separately
(`drag_cancelled` / `resize_cancelled`, no success finish) and keeps the last
applied geometry, so an app that saves only on events must handle
cancellation too. Events are not repeated while idle.

A `move + primary release + later hover move` frame uses the release position
as the end of the gesture. Middle / secondary buttons never change the
geometry. Disabling a capability, hiding the window or losing focus ends a
transient gesture instead of resuming it on the next open.

The window's own x / Esc marks the close at once: `open_expanded(true)` applies
on reopen even without a `show(open = false)` frame in between. An external
false -> true that was never passed to `show` cannot be observed.

### Viewports and state

The window key (and its layer) is qualified by the viewport everywhere, ROOT
included; state, registry, focus trace and transient gestures are separate per
viewport because egui keeps Areas and passes per viewport. `id_salt` must stay
stable between frames. To move a window between viewports take
`WindowPanel::state` in the source viewport and pass it to
`WindowPanel::set_state` in the target one.

Title-extra and body have separate, stable explicit `Ui` ids, so adding
optional controls does not change the auto-ids of the content. Keep your own
long-lived history (cursor, undo, scroll) under explicit stable widget ids.

### Workspace body frame

`.body_frame(true)` adds an inset frame below the title bar (off by default,
so the plain look and zero-margin docking stay). `WindowState` describes the
outer frame; content, clip and scrolling share one inner area, `auto_height`
accounts for the frame and padding, collapse hides the body. Theme fields:
`body_frame_fill`, `body_frame_stroke`, `body_frame_corner_radius`,
`body_frame_inset` (outer gap inside the body) and `body_frame_padding`
(extra inner padding on top of `body_margin`). For a body without margin use
`Margin::ZERO` and the frame padding you need. Numbers are normalized and
insets are limited by the available geometry. The palette comes from
`egui_theme_kit::widgets::window_theme`; the widget is not tied to theme packs.
Prefer `..WindowTheme::DEFAULT` / `..WindowLabels::default()` in struct
literals.

### Font sizes

Title and icon `FontId::size` is normalized: non-positive or non-finite sizes
get the matching default, finite ones are clamped to `1..=128` logical points
(a resource bound for the short title strip). The `FontFamily` is kept and
must be registered by the app in egui; normalization does not install fonts.

### Escape and layer order

A primary press on a visible window before a plain Escape in the same input
batch addresses the Escape to that window regardless of callback order. A later
hover does not change the target; a press after Escape and a secondary press do
not redirect it. The same logical-modifier predicate as `consume_key` is used.
The target is fixed before the close / hide, so the event never moves to a
neighbouring window. Body handling, an editor's focus, modals and real popups
keep priority; a forced-open popup is read through `Context`, not only
`Memory`.

## Theme

`Option` fields fall back to the app's `egui::Visuals` when `None`
(`blend_opaque` is `egui_mods_core::color::blend_opaque`: an opaque mix of
the overlay into the base by the overlay's alpha):

| Field | Default |
|-------|---------|
| `corner_radius`     | `6` (`egui_window::CORNER_RADIUS`); window frame, title bar and shadow, capped at 13 |
| `body_bg`           | `None` → `blend_opaque(window_fill, white_alpha(14))` |
| `body_frame_fill`   | `None` → body background |
| `body_frame_stroke` | `None` → 1 pt stroke using the resolved window border color |
| `body_frame_corner_radius` | `4` |
| `body_frame_inset`  | `6` pt |
| `body_frame_padding` | `6` pt, added to `body_margin` |
| `title_bg`          | `None` → `blend_opaque(body_bg, white_alpha(24))` |
| `title_separator`   | `None` → `blend_opaque(body_bg, black_alpha(80))` |
| `border`            | `None` → `widgets.noninteractive.bg_stroke.color` |
| `text`              | `None` → `visuals.text_color()` |
| `shadow`            | `black_alpha(80)` — color of the blurred shadow |
| `shadow_offset`     | `[0, 4]` |
| `shadow_blur`       | `12` |
| `close`             | `rgb(220, 90, 90)` (same as `egui-tabs`) |
| `collapse`          | `None` → text color |
| `collapse_hover`    | `rgb(80, 200, 120)` |
| `maximize`          | `None` → text color |
| `maximize_hover`    | `rgb(88, 156, 240)` |
| `focus`             | `None` → `visuals.selection.stroke.color` |
| `resize_grip`       | `None` → text color at alpha 120 |
| `resize_grip_hover` | `None` → text color |

`WindowLabels` defaults: `close` "Закрыть", `collapse` "Свернуть",
`expand` "Развернуть", `maximize` "Во весь экран", `restore`
"Восстановить размер", and `overflow` "Действия окна" for the compact
menu used when the title bar cannot fit the individual controls.

## State and persistence

State (position, size, collapsed, maximized, "was closed") is kept in
`ctx.data` under a viewport-qualified window key (every viewport, ROOT
included). The stored size is the **requested**
one: clamping to the area happens only while drawing, so a window first
shown on a small screen (or pushed off-screen by a shrinking viewport) gets
its full size and position back when there is room again. Dragging stores
only the position, a user resize stores only the axes of the dragged edges
(the other axis keeps its requested size), `auto_height` stores the height —
and the position, when content growth pushes the window past the bottom edge:
it moves up by the overflow (never more than the growth, so a window dragged
partly off-screen stays there) and comes back when the content shrinks. State is written only when it changes.

A window that is closed from the very first frame stores only its "closed"
flag — its default position is computed when it is first opened, in the
area of that moment.

Hidden windows retain their layout. For permanently disposed dynamic windows,
`WindowPanel::forget` returns the last snapshot and removes window-owned state
in the current viewport, including pending gestures and front requests. It
does not erase application-owned child widget state or another viewport's layout.
It is not a general egui memory collector: egui retains its own Area records.
Use stable IDs or a bounded ID pool for continually changing entities.

**Without the `serde` feature the state lives for the session only.**

### Recommended: persist snapshots yourself

Take `WindowPanel::state(ctx, id)` snapshots, store them under your own
stable keys (e.g. in your app config) and restore with
`WindowPanel::set_state`. Invalid geometry (non-finite coordinates,
non-positive size) is treated as unset.

This is more robust than relying on egui's own persistence: egui keys
persisted `ctx.data` entries by a hash that includes the Rust `TypeId`, and
`TypeId` values may change between compiler versions — after a toolchain
upgrade egui silently drops such entries.

**Save point.** `WindowResponse::layout_changed` is `true` on the frame where
a layout gesture finished or was cancelled (`drag_finished`, `resize_finished`,
`drag_cancelled`, `resize_cancelled`), or the user collapsed / expanded /
maximized / restored the window, reset its size, or closed it (× / Esc).
It is the one place to
write your snapshot: `if resp.layout_changed { save(WindowPanel::state(..)) }`.
Applying `set_state` and intermediate drag frames never raise it.

**Restoring on a smaller screen.** By default a restored position is clamped
softly (the title bar and at least 96 px of it stay visible), so a snapshot
from a larger monitor may leave the window mostly off-screen. Opt in with
`.fit_restored(true)`: after `set_state` the window is moved fully inside the
constrain area (and shrunk only if it is larger than the area) until the user
moves or resizes it. The stored requested state is not overwritten, and no
repaints are requested. `WindowPanel::drawn_rect(ctx, id)` and
`WindowPanel::layer_id(ctx, id)` expose the drawn rectangle and the layer
outside `show` (for tests and screenshots).

### `serde` feature

```toml
egui-window = { path = "...", features = ["serde"] }
```

- `WindowState`, `WindowTheme` and `WindowLabels` derive `Serialize` /
  `Deserialize` with `#[serde(default)]` — snapshots written before a new
  field was added still load.
- Window state is stored in `ctx.data` as *persisted*, so with egui's
  `persistence` feature (e.g. eframe `persistence`) it survives restarts
  (with the `TypeId` caveat above).

The crate builds whether or not `egui/persistence` is enabled elsewhere in
the dependency tree: without the `serde` feature the state is stored as
temp data, which has no `Serialize` requirement.

## First frame (headless tests)

A new `egui::Area` does a sizing pass (an empty frame) and fades in over
~0.1 s: shape colors of the first frames carry an alpha factor. When
asserting on colors in headless tests, drive `RawInput.time` forward (one
second per frame is plenty) and check from the second frame on. Clicks and
double-clicks need shorter frame steps (< 0.3 s). The crate's own tests do
this with the workspace's dev-only [`egui-test-rig`](../egui-test-rig/)
(`Rig::new(size).dt(1.0).warmed_up()`, `set_dt(0.05)` for clicks).

## Performance notes

- Title and icon: one layout per frame each (egui's galley cache dedupes
  across frames). egui's layout API takes an owned `String`, so a `&str`
  title / icon is copied once per frame; an owned `String` / `Cow::Owned`
  is moved in without a copy.
- Shadow: one blurred rect.
- The collapse arrow is a filled 3-point polygon; filled epaint shapes own
  their point `Vec`, so that one small allocation is inherent to epaint.
  Close and maximize glyphs are strokes only.
- The window registry (for snapping and `is_top`) is a hash map pruned of
  stale ids every 120 passes; snapping reuses a scratch buffer.
- State is read once per frame and written only on change.

## Known limitations (design decisions)

- **No docking** (see `egui-docking`), **no collapse animation.**
- **`Order::Middle`.** All windows live on the same egui order layer.
  Click-to-raise reorders them relative to each other but does not push
  them above `Order::Foreground` popups and modals.

See [`egui-modal`](../egui-modal/) for the blocking card-dialog variant
with symmetric buttons and Enter/Esc hotkeys.
