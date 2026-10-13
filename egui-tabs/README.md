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
its full rounded silhouette stays intact. (Classic look: under the active tab runs an
accent bar (`accent_bar_h` tall) in the tab's own color, and the strip
separator is interrupted there, so the active tab visually flows into
the content below.)

### Visual style options and presets

**The default look is "IDE + seam"**: neutral surface tabs, a 2 px accent
line along the top of the active tab, 22 px height, skew and overlap 11 px,
soft 1.5 px edges, a thin seam between inactive tabs (`TabTheme::seam`).
The old look: `TabControlConfig::classic()` + `TabTheme::classic()`.
The options below are what the presets are made of.

- `fill: TabFill` — `Surface` (default) or `Colored`: neutral IDE-like
  surfaces (`TabTheme::active_bg` / `inactive_bg`, hover moves the
  inactive one halfway to the active one, `TabTheme::tint` mixes the
  item's `tab_color` into the fill).
- `accent_line: AccentLine` — `Top` (default) / `Bottom` (a band of
  `accent_bar_h` *inside* the tab shape, it follows the skew and rounding),
  `Underline` (separate bar, classic), or `None`. Anything but `Underline`
  makes the active tab reach the strip bottom (it "opens" into the
  content). `TabTheme::inactive_accent_alpha` adds a faint line on
  inactive tabs; `TabTheme::active_accent_alpha` (default `1`) dims the
  active one (containers use it for unfocused groups).
- Note: the *enum* defaults `TabFill::default()` / `AccentLine::default()`
  are the classic `Colored` / `Underline`; `TabControlConfig::default()`
  sets `Surface` / `Top` explicitly.
- `strip_padding_top` — gap above the tabs; the strip grows by it.
- `edge_feather` — AA edge width in physical px (`1.0` = egui default;
  the presets use `1.5` for a softer diagonal at 100 % scale).
- `TabTheme::seam` — optional 1 px line along the left diagonal of
  inactive tabs (transparent = off). With `overlap_px >= skew_px`
  neighbours leave no wedge-shaped gaps.
- Presets: `TabControlConfig::default()` = `ide()` (Surface + Top line, 22 px,
  skew and overlap 11 px), `classic()` (the old default) and `compact()`
  (Colored, no line, 22 px). Compare everything side by side, in a dark and a light pack:
  `cargo run --release -p egui-tabs --example tabs-styles`.

`egui_theme_kit::widgets::tab_theme` sets `active_bg` to the dock content
background (`dock_theme().content_bg` is taken from it).
`egui_theme_kit::widgets::tab_theme_for(&palette, &cfg)` additionally
adjusts the theme to `cfg.fill` (with `Colored`: no seam, the `Dirty` dot
shifted to 3:1 contrast on the fills).

### Segmented style (view switcher)

`TabControlConfig::segmented()` (or `style: TabStyle::Segmented`) turns the
strip into a compact segmented control for switching views: flat
rectangular segments of equal height placed edge to edge, one outer frame
and dividers (`TabTheme::segment_border`), rounded outer corners on the
first and last segment (`top_corner_radius`), no skew, overlap or close
buttons (closing from the UI is off regardless of `closable`). The active
segment is filled like a tab (`tab_color` or `accent`), inactive ones use
`segment_bg` / `segment_bg_hover`; content is centered when a segment is
wider than it (`tab_min_width`). When the strip has keyboard focus a
`focus_ring` outlines the active segment (1 px, exactly on the segment; trapezoid
strips outline the active tab, and `+`/`▾`/`‹`/`›` show the same ring when focused). The preset also disables `+`,
drag-reorder, middle-click close, the grow-in animation and the accent bar;
override any field after calling it. Everything else — badges, status
dots, pinned segments, keyboard, AccessKit `TabList` / `Tab` roles, overflow
dropdown — works the same.

```rust,ignore
let mut views: TabControl<ViewTab> =
    TabControl::with_config("views", TabControlConfig::segmented());
```

## Features

- **Trapezoid form** — left skew (11 px default; `classic()` — 18), rounded
  top-right / bottom-right corners and softened diagonal corners (4 / 0 /
  2 px; `classic()` — 6 / 4 / 3), 2 px drop shadow (none under the active
  tab in `Surface` / `Underline` modes). Edges are anti-aliased (`convex_polygon`
  for flat fills, a feathered mesh for gradients). All numeric knobs
  live in `TabControlConfig` and are sanitized every frame (NaN / ∞ /
  negative values never panic; `tab_max_width` is raised to
  `tab_min_width` if needed).
- **Per-tab color** — with `fill = Colored` (`classic()` / `compact()`)
  `TabItem::tab_color()` is the fill of the whole tab; inactive tabs are
  the same hue desaturated + darkened via `TabTheme::inactive_saturation` /
  `inactive_darken` (the formula is public: `TabTheme::colored_fill`).
  With the default `Surface` it only tints the neutral fill
  (`TabTheme::tint`) and colors the accent line.
- **Readable titles** — with `TabTheme::auto_contrast_text` (default
  on) a title whose theme color has poor contrast on the fill (e.g.
  light text on a yellow tab) switches to `text_on_light` /
  `text_on_dark`. Titles that don't fit are elided with `…`.
- **Gradient fill** — `GradientStyle::{Flat, Vertical, Diagonal}`.
- **Point-in-trapezoid hit-test** — all clicks, drags and hovers are
  routed through one strip `Response` and resolved against the visible
  trapezoids (active on top), so overlap zones have no dead spots.
- **Live drag-reorder** — the dragged tab follows the cursor (accent
  outline), neighbours slide apart with an animation, auto-scroll near
  the edges, release anywhere ends the drag; dropping past the last tab
  moves it to the end. One `Reordered` per completed drag (no event spam
  while dragging). Pinned tabs don't take part. The primary release event
  supplies the final position; later hover and unrelated releases cannot
  finish it. Native blur, disabled/modal-blocked UI, lost drag ownership,
  or an unavailable tab cancel without `Reordered`. A stationary held drag
  has no repaint timer after animations settle. Edge autoscroll and held
  scroll arrows also stop requesting frames when the scroll limit is
  reached. Scroll arrows retain their own pointer ownership during long
  holds; they do not turn into a strip reorder gesture.
- **Animations** — smooth hover background, new tabs grow in
  (`animate_open`), optional close animation (`animate_close`, then
  `Closed` arrives after it), exponential smooth scrolling, pulsing
  `Warning` / `Error` dots (`pulse_status`; repaints only while visible).
- **Hover preview of tab content** — see [Tab preview](#tab-preview).
- **Overflow dropdown**: when tabs don't fit, a `▾` button lists
  **all** tabs in visual order (hidden ones in italics); selecting one
  activates it and scrolls it into view. The button (and its space)
  only appears when needed and `overflow_dropdown = true`. The mouse
  wheel scrolls the strip and is consumed only when the strip actually
  scrolled, so a parent `ScrollArea` keeps working.
- **Pinned tabs** sit on the left, are compact (icon or first letter +
  status dot), never scroll out and are never covered by scrolled tabs;
  a thin separator divides them from regular tabs.
- **Scroll buttons** `‹ ›` (`scroll_buttons`, hold to scroll at
  `scroll_speed`) in addition to the wheel.
- **Add button** (`+`) and double-click on empty strip space
  (`add_on_double_click`) — emit `TabAction::AddRequested`.
- **Status dots** per tab (`TabItem::status`, default `None` = no dot):
  `Active` (green) / `Inactive` (grey) / `Warning` (amber) / `Error`
  (red) / `Dirty` (cyan). A closable `Dirty` tab shows its dot in the
  close slot only; it turns into the cross while the tab is hovered.
- **Badges** — pill after the title: `Badge::label`/`Badge::count`
  (opaque pill, white text) or `Badge::styled(text, fill, text_color)` —
  `fill` honours alpha (`TRANSPARENT` = text only). `TabTheme::tag(text)`
  builds a soft tag from the theme preset (`tag_fill` / `tag_text`).
- **Tooltips** — per tab, plain text, shown for the top tab only.
- **Close** — 7 px cross, always red, +20 % on hover. With
  `close_on_hover_only` (default) it is visible on the active and the
  hovered tab (~70 %) and fully opaque over the cross itself. Middle click
  (`middle_click_close`) and Ctrl+W close too. Gated per tab via
  `TabItem::is_closable` and globally via `TabControlConfig::closable`.
  Closing the active tab activates the MRU tab (or the visual neighbour,
  `close_activation`) and reports it with `TabAction::Activated`.
- **Confirm-close** dialog via `egui-modal` (`confirm_close`), or
  external confirmation (`defer_close`).
- **Keyboard** — Ctrl+Tab / Ctrl+Shift+Tab (MRU, cycles deeper while
  Ctrl is held), Ctrl+PgUp / Ctrl+PgDn (visual order), Ctrl+1…8 (n-th
  tab), Ctrl+9 (last tab), Ctrl+W (close), Ctrl+T (`AddRequested`); digits,
  Ctrl+W and Ctrl+T fire only with *exact* modifiers (Ctrl+Alt+1 is left for
  bookmark slots, Ctrl+Shift+1 / Ctrl+Shift+W / Ctrl+Shift+T for the app;
  digits also match by physical key on AZERTY/QWERTZ), digits can be turned off with
  `digit_shortcuts = false`. Active
  when the strip has keyboard focus, or globally with
  `keyboard_shortcuts = true` (off by default; ignored while a
  `TextEdit` is focused). With strip focus only: ← / → (neighbour in
  visual order, wrapping) and Home / End (first / last); the focused strip
  keeps ← / → from moving egui focus. Focus comes from Tab or
  `request_focus()` — a mouse click does not take it, so neighbouring
  widgets with hover-driven keys keep working; `TabResponse::has_focus()`
  reports it.
- **Long-hover activation** (`hover_activate_secs`, off by default).
- **Context menu** — `TabResponse::context_menu_requested()` or the
  built-in `show_with_context_menu` (`show_with_context_menu_and_owner`
  assigns the shortcut owner), plus helpers `close_others` / `close_to_right`
  and their query-only twins `others_closable` / `to_right_closable`. The
  menu closure receives a `Copy` snapshot `TabMenuInfo { id, index, closable,
  others_closable, to_right_closable }` (counts, no allocation, computed only
  while the menu is open; also available as `TabControl::menu_info(id)`), so
  "Close others" / "Close to the right" can be disabled at zero.
- **AccessKit** — the strip is a `TabList`, tabs are `Tab` nodes with
  their title and selected state; close / `+` / `▾` buttons are labelled.

## Theming

Two ways to color the strip:

1. **Direct API.** Set `TabTheme` fields yourself (`strip_bg`, `tab_bg`,
   `tab_bg_hover`, `accent`, `separator`, `text`, `text_muted`, `close`,
   `tab_shadow`, dot colors, `tag_fill` / `tag_text`,
   `inactive_saturation`, `inactive_darken`, `gradient_lighten`,
   `auto_contrast_text`, `min_text_contrast`, `text_on_light`,
   `text_on_dark`, `preview_bg`, `preview_border`, `preview_border_width`,
   `preview_rounding`, `preview_shadow`, `preview_padding`; for the
   segmented style `segment_bg`, `segment_bg_hover`, `segment_border`,
   `focus_ring`).
2. **Workspace themes.** Use `egui_theme_kit::widgets::tab_theme(&pack.palette)`
   — the palette drives every color in one call, coherent with the
   rest of the workspace widgets.

## Quick start

```rust,ignore
use egui_tabs::{TabControl, TabItem, TabAction};

struct DocTab { name: String }
impl TabItem for DocTab { fn title(&self) -> &str { &self.name } }

let mut tabs: TabControl<DocTab> = TabControl::new("main");
tabs.add(DocTab { name: "file 1".into() });
tabs.add(DocTab { name: "file 2".into() });

// inside egui closure — every action of the frame:
let resp = tabs.show(ui);
for &action in resp.actions() {
    match action {
        TabAction::Closed(id)        => { /* drop your model row */ }
        TabAction::Activated(id)     => { /* focus your view */ }
        TabAction::DoubleClicked(id) => { /* rename? */ }
        TabAction::Reordered(id)     => { /* persist tabs.order() */ }
        TabAction::CloseRequested(id)=> { /* only with defer_close */ }
        TabAction::AddRequested      => { tabs.add(DocTab { name: "new".into() }); }
    }
}
```

`tabs.render(ui) -> Option<TabAction>` is kept for compatibility and
returns the most significant action of the frame
(`Closed` > `CloseRequested` > `Reordered` > `Activated` >
`DoubleClicked` > `AddRequested`). Use `show` when you need all of them
(e.g. `Closed` + `Activated` of the successor).

`TabResponse` also carries `activated()` (last tab activated this frame),
`closed()` (iterator of closed ids), `primary_action()` (what `render`
returns), `deactivated()`, `hovered()`, `dragging()`, `preview()`,
`context_menu_requested()` and `strip_rect()`.

Hooks for external drag and drop (used by `egui-docking` to tear a tab
off the strip): `tabs.drag_source()` is the tab under an ongoing mouse drag
— also before `drag_threshold` and for purely vertical movement, when
`dragging()` is still `None`; `tabs.cancel_drag()` aborts the drag without a
`Reordered` (a new drag needs a new press).

To let the widget draw the body too (and get the hover preview for
free), use `show_with_content`:

```rust,ignore
let resp = tabs.show_with_content(ui, |ui, id, item, cx| {
    // cx.preview == true -> drawn as a thumbnail (input disabled)
    draw_my_document(ui, item, cx);
});
```

With no tabs the body shows `empty_text` («Нет вкладок»).

## Tab preview

`TabControlConfig::preview = Some(PreviewConfig { .. })` shows a live
thumbnail of an **inactive** tab's content after hovering it for
`delay_secs` (Windows-taskbar style), without switching tabs.

How it works: the content is drawn by the same callback as the body, in
its real layout, into a separate `Order::Tooltip` layer that is scaled
with `Context::set_transform_layer` — vector shapes are scaled at
tessellation time, **no render-to-texture** (portable across backends).
The layer is not interactable (`Area::interactable(false)`), the `Ui` is
disabled (no focus, no wheel) and hidden from AccessKit. Body and
preview share `content_id(tab)`, so the thumbnail shows the real scroll
position and collapsing state. A nested `TabControl` inside a preview
turns its own hover / preview / drag off.

Modes (`PreviewConfig::mode`):

| Mode | Cost |
|------|------|
| `Live` | content callback every frame while visible (animations are live) |
| `Throttled` (default) | callback at most `fps` times a second; cached shapes are replayed in between |
| `Snapshot` | callback once; the cached shapes are reused |

Placement: scale = `min(max_size / content, max_scale)`, at least
`min_scale`; the frame sits under the strip aligned with the hovered
tab (flips above if there is no room) and is clamped to the screen.
It never shows for the active tab, a tab with `show_preview() == false`,
while dragging or pressing a mouse button (after a press on a tab it
stays hidden until the pointer leaves that tab), while a popup / modal /
the close confirmation is open, right after scrolling, or on a key
press. The tab tooltip is suppressed while the preview is visible.

Use `ContentCtx::preview` to render cheaper / read-only content and to
skip raw `ui.input()` hotkeys (a disabled `Ui` doesn't block them).
Limitations: a tab can't be drawn twice in one frame (shared ids);
content that uses global `Id::new(..)` is not isolated; text becomes
blurry below a scale of ~0.3. Low-level API: `preview_ui(ui, rect, f)`
after `show()`, `preview_layer_id()`, `invalidate_preview()`.

## `TabControlConfig` (defaults)

| Field | Default | Meaning |
|-------|---------|---------|
| `style`                 | `Trapezoid` | `Trapezoid` / `Segmented` (see [Segmented style](#segmented-style-view-switcher)) |
| `fill` / `accent_line`  | `Surface` / `Top` | see [style options](#visual-style-options-and-presets); `classic()` = `Colored` / `Underline` |
| `strip_padding_top`     | `2.0`       | gap above the tabs |
| `edge_feather`          | `1.5`       | AA edge width, physical px (`1.0` = egui default) |
| `tab_height`            | `22.0`      | trapezoid height (the strip adds the accent bar + 1 px separator) |
| `tab_min_width`         | `72.0`      | shrink limit for a tab |
| `tab_max_width`         | `240.0`     | grow limit for a tab (titles beyond it are elided with `…`) |
| `pinned_tab_width`      | `40.0`      | min width of a pinned tab, excluding the skew |
| `tab_padding_h`         | `9.0`       | horizontal padding inside a tab |
| `close_btn_size`        | `7.0`       | visual size of the close cross |
| `close_btn_gap`         | `12.0`      | gap between title/badge and close cross |
| `dot_size`              | `7.0`       | status dot diameter |
| `accent_bar_h`          | `2.0`       | height of the bar under the active tab |
| `drag_threshold`        | `4.0`       | move-before-drag threshold (on top of egui's click distance) |
| `close_glyph`           | `Cross`     | `Cross` / `CrossBold` / `SquareX` / `CircleX` |
| `closable`              | `true`      | allow closing at all |
| `show_add_button`       | `false`     | show `+` on the right |
| `overflow_dropdown`     | `true`      | show `▾` when tabs don't fit |
| `drag_reorder`          | `true`      | drag to reorder |
| `confirm_close`         | `false`     | show `egui-modal` confirmation on close |
| `defer_close`           | `false`     | emit `CloseRequested` instead of closing; consumer confirms and calls `remove` |
| `show_status_dot`       | `true`      | draw the per-tab status dot (when status ≠ `None`) |
| `skew_px`               | `11.0`      | width of the left diagonal skew (px) |
| `overlap_px`            | `11.0`      | horizontal overlap between neighbouring tabs |
| `top_corner_radius`     | `4.0`       | radius of the right-top rounded corner |
| `bot_corner_radius`     | `0.0`       | radius of the right-bottom rounded corner |
| `left_corner_radius`    | `2.0`       | bezier softening of both diagonal corners |
| `gradient`              | `Flat`      | `Flat` / `Vertical` / `Diagonal` |
| `show_active_underline` | `false`     | accent bar under the active tab |
| `title_font`            | proportional 12.5 | title / icon font |
| `badge_font`            | proportional 11 | badge font |
| `keyboard_shortcuts`    | `false`     | handle Ctrl+Tab / Ctrl+PgUp/PgDn / Ctrl+W without strip focus |
| `digit_shortcuts`       | `true`      | Ctrl+1…8 select the n-th tab, Ctrl+9 the last (exact modifiers); `false` leaves them to the app |
| `middle_click_close`    | `true`      | middle click closes a tab |
| `add_on_double_click`   | `false`     | double click on empty strip → `AddRequested` (always on with `show_add_button`) |
| `close_activation`      | `Mru`       | successor of a closed active tab: `Mru` / `Neighbor` |
| `confirm_title`, `confirm_text`, `confirm_ok`, `confirm_cancel` | Russian | built-in modal texts (`{title}` is substituted) |
| `close_label`, `add_label`, `overflow_label` | Russian | AccessKit labels (and `+` / `▾` tooltips) |
| `confirm_text_dirty`    | Russian     | modal text for a `Dirty` tab |
| `preview`               | `None`      | hover preview (`PreviewConfig`: `delay_secs` 0.5, `max_size` 370×250, `max_scale` 0.5, `min_scale` 0.2, `mode` Throttled, `fps` 10, `fade_secs` 0.12, `gap` 6) |
| `pulse_status`          | `true`      | pulse `Warning` / `Error` dots |
| `close_on_hover_only`   | `true`      | cross only on active / hovered tabs |
| `scroll_buttons`        | `false`     | `‹ ›` buttons on overflow |
| `scroll_speed`          | `600.0`     | hold-to-scroll speed, px/s |
| `animate_open`          | `true`      | new tabs grow in |
| `open_anim_secs`        | `0.12`      | grow-in duration |
| `animate_close`         | `false`     | closing animation (delays `Closed`) |
| `close_anim_secs`       | `0.15`      | closing duration |
| `hover_activate_secs`   | `None`      | activate a tab after hovering it that long |
| `empty_text`            | «Нет вкладок» | body placeholder in `show_with_content` |

## Interop with `egui-modal`

`confirm_close = true` opens an `egui-modal::Modal` with a symmetric
cancel / close footer (texts from the config). That is the only place
this crate depends on `egui-modal`.

## Deferred close (external confirmation)

For consumers with their own confirmation dialog — custom i18n, a
project-wide modal manager, or logic like "warn only when the tab is
dirty" — set `defer_close = true`. Close requests (cross, middle click,
Ctrl+W) then emit `TabAction::CloseRequested(TabId)` **without**
removing the tab; the widget waits for the consumer's decision.

```rust,ignore
let cfg = TabControlConfig { defer_close: true, ..Default::default() };
let mut tabs: TabControl<DocTab> = TabControl::with_config("main", cfg);

for &action in tabs.show(ui).actions() {
    if let TabAction::CloseRequested(id) = action {
        if tab_needs_confirm(id) {
            open_my_modal(id); // your dialog, your i18n
        } else {
            tabs.remove(id);   // silent close — no follow-up event
        }
    }
}
// ... after the modal returns "yes":
// tabs.remove(confirmed_id);
```

Priority: `defer_close` **overrides** `confirm_close`. `remove()` is a
silent mutation — no `TabAction` is emitted for it, symmetric to
`add()`; if the removed tab was active, the successor is chosen by
`close_activation` — read `active()` afterwards. If the user clicks the
cross while your modal is still open, you'll get another
`CloseRequested` with the same id — dedupe on your side.

## Consumer keys, order and state

- **Find a tab by consumer key.** `find_id(|item| ...)` returns the
  matching `TabId`; `get(id)` / `is_pinned(id)` read one tab.
- **Change settings on the fly.** `TabControl::config` and `theme` are
  public fields — assign between frames. `strip_id()` is the strip's focus
  `Id` (`None` before the first show). `context_tab` / `open_context_menu`
  are public too (the last right-clicked tab, and "open your menu now").
- **Per-tab hooks.** `TabItem` has one required method (`title`) and
  optional ones with defaults: `icon`, `badge`, `status`, `tooltip`,
  `tab_color` (fill of the whole tab), `dot_color` / `text_color`
  (override the theme color of the status dot / title), `is_closable`,
  `is_pinned`, `show_preview`.
- **Mutate freely.** Changes made through `get_mut` / `iter_mut` (title,
  icon, badge, status, pinned, closable) are picked up on the next frame:
  every tab carries a cheap content signature, only changed tabs are
  re-measured. `force_invalidate()` re-measures every tab on the next
  frame (normally not needed).
- **Order.** `order()` yields `TabId`s in storage order (use it to
  persist); `visual_order()` puts pinned tabs first; `mru_order()` is
  the most-recently-used order. Restore with `reorder_to(&saved)`, pin
  with `set_pinned(id, bool)` (overrides `TabItem::is_pinned`; the tab
  moves to the end of the pinned group / start of the regular group).
  `move_tab(id, index)` takes a **visual** index clamped to the tab's
  group, so pinned tabs stay a prefix. `clear()` removes everything.
- **Focus a tab.** `set_active(id)` (silent) and `scroll_to(id)` bring
  the tab into view on the next frame. `request_focus()` gives the strip
  keyboard focus on the next frame.
- **Debug.** `TabControl<T>` implements `Debug` without `T: Debug`: ids
  and titles in storage order, active tab, MRU, style, drag / pending
  close / context tab.
- **Bulk close.** `close_others(id)` / `close_to_right(id)` remove the
  closable, non-pinned tabs silently and return their ids.
  `others_closable(id)` / `to_right_closable(id)` return exactly that list
  without removing anything — use them with `defer_close` to confirm a bulk
  close in one dialog.

## Embedding and cached measurements

Containers can call `show_with_shortcut_owner(ui, owns_shortcuts)` to assign
one keyboard owner; `false` also suppresses an older focused strip.
Disabled, native-unfocused and modal-blocked strips preserve shortcut events.
`take_all_items()` moves items in storage order without invoking `TabItem`
callbacks and preserves the monotonically increasing IDs and configuration.
Font-family or immutable font-data replacement invalidates cached widths,
including changes affecting only badge text.

Geometry helpers are public: `point_in_trapezoid`, `trapezoid_perimeter`
/ `trapezoid_perimeter_into`, and `PREVIEW_TAG` (the `UiStack` tag of the
preview layer, so nested widgets can detect it).

## Non-goals

- By default the widget draws only the strip: draw your content after
  `tabs.show(ui)` yourself, keyed by `tabs.active()`. The body (and the
  hover preview) is opt-in via `show_with_content`.
- Rename-in-place is not built in (use `DoubleClicked` + your own editor).
