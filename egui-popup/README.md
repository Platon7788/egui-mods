# egui-popup

Popup panels and menus for [egui](https://github.com/emilk/egui) 0.38 in one shared skin
(`egui_mods_core::overlay::OverlaySkin`): a popup next to an anchor, a card in the corner of a
region, a stack of cards, a title bar with a close cross, and skinned menus (context menu, menu at
a point, drop-down under a button). The crate does not depend on `egui-theme`. Hover hints live in
the sibling crate `egui-hint`.

## Popup vs Card

| | `Popup` | `Card` |
|---|---|---|
| Built on | `egui::Popup` | `egui::Area` |
| Position | next to an anchor (rect / position / the point where it opened), tries alternative sides | top-right corner of a region, margin `OverlayMetrics::margin` |
| Constrained to | the screen (`egui::Popup` has no `constrain_to`) | any rect you pass (`region` / `constrain_to`) |
| Width (outer, frame included) | by content, or `width`; `card_width` with a title | `OverlayMetrics::card_width` |
| Layer | `show`: own layer; `show_in(ui)`: tied to `ui`'s layer like an egui menu | `show_in(ui)`: sublayer of `ui`'s layer; `show(ctx)`: `Order::Foreground` |
| Use for | small forms and detail panels opened by a click | goto / search / bookmark panels inside a view |

`CardStack` lays cards out vertically: every next card sits under the previous one plus
`OverlayMetrics::gap` (`push_in(ui, ..)` / `push(ctx, ..)`). Under an area shown elsewhere:
`next_y_in(ui, id, fallback)` for `show_in` cards, `next_y(ctx, ..)` (global) for `show`.

All overlay widths are **outer** widths (frame included): `Popup::width`,
`OverlayMetrics::card_width`, `OverlayMetrics::hint_max_width`. `OverlayMetrics::content_width` /
`outer_width` convert between the outer width and the content width inside the frame.

## Example

```rust
use egui::{Id, PopupCloseBehavior};
use egui_mods_core::overlay::OverlaySkin;
use egui_popup::{Card, CardStack, Popup, header, menu_below};

// `ui: &mut egui::Ui`, `open: &mut bool` (owned by your state).
let skin = OverlaySkin::from_style(ui.style());

// A panel under a button: the flag is reset when it closes (Esc, cross, ...).
let button = ui.button("Details");
if button.clicked() {
    *open = true;
}
let _ = Popup::for_response(&button, &skin)
    .title("Details")
    .close_texts("Close", "Close (Esc)")
    .open(open)
    .show(ui.ctx(), |ui| ui.label("body"));

// A drop-down under a chip.
let chip = ui.button("Sort ▾");
menu_below(&chip, PopupCloseBehavior::CloseOnClick, &skin, |ui| {
    let _ = ui.button("by name");
});

// Cards in the corner of the view, one under another, above the view's layer only.
let region = ui.max_rect();
let mut stack = CardStack::new(region.top() + 8.0, Default::default());
stack.push_in(ui, Card::new(Id::unique("goto"), &skin).region(region), |ui| {
    if header(ui, &skin, "Go to", "Close", "Close (Esc)") {
        // drop the panel from your state
    }
});
```

`id`s of `Popup::new`, `Card::new` and `menu_at` name a **role** ("search panel", "cell menu"),
never content (an address, a row number): egui never frees layers, so ids derived from data leak
one layer per value.

## Anchors

- `PopupAnchor::PointerFixed` (the default): the pointer position in the first frame the panel is
  shown, kept while it stays open (stored in egui memory by `id`, cleared on close). Without a
  pointer (keyboard, pointer outside the window) the screen centre is used. `egui::Popup` reads
  this point from its own popup memory, which only `open_memory` fills; `egui_popup::Popup` keeps
  its own, so the anchor works.
- `ParentRect` / `Position`: in the coordinates of `ui`'s layer for `show_in` (the layer transform
  of a scaled preview or a radial menu is applied) and global for `show`. `Popup::for_response`
  anchors to a widget, applies its layer transform and nests the panel under it for AccessKit.
- `Pointer`: the panel **follows the pointer every frame** and disappears without a pointer. Use
  it only for non-interactive content: the cross cannot be reached.

## Filling the skin

- with the theme bridge: `egui_theme_kit::widgets::overlay_skin(&palette)` (takes a `ThemePalette`);
- without a theme: `OverlaySkin::from_style(ui.style())` (colours from the current `Visuals`), or
  `OverlaySkin::dark()` / `OverlaySkin::light()`, or a struct literal. `OverlaySkin` is `Copy`.

The skin paints only the child `Ui` of the panel (`OverlaySkin::apply`) and its frame
(`OverlaySkin::frame_with`); the context `Style` is never changed.

## Closing rules

- `PopupOutput::reason` tells why the panel closes this frame: `CloseReason::Escape`,
  `CloseButton`, `ClickOutside` or `Ui` (`ui.close()` from the content, including picking an item
  of a nested egui submenu). `closed == reason.is_some()`. With `open(&mut bool)` the flag is reset
  for you; otherwise stop calling `show`. Do not read `response.should_close()`: `egui::Popup`
  raises it on every Esc.
- **One Esc closes one layer** (`close_on_escape(true)` by default). A panel does not take Esc
  (and does not consume it) while an egui popup kept in egui memory is open (`ComboBox`, a menu, a
  context menu — inside the panel or elsewhere: Esc closes that one first), while a modal layer
  (`egui::Modal`, `egui-modal`) is above it, or while another `egui-popup` panel is above it. A
  taken Esc is consumed, so lower layers never see it.
- A click outside does **not** close a panel by default (unlike `egui::Popup`); opt in with
  `dismiss_on_outside_click(true)`. Clicks inside never close it; a click while an egui list is
  open (for example picking a `ComboBox` item inside the panel) closes only the list.
- `ui.menu_button(..)` inside a panel is an egui submenu (opens on hover) styled with
  `OverlaySkin::apply_menu` (frameless items); picking an item closes the submenu and the panel
  (`CloseReason::Ui`), like an egui menu chain. For a drop-down that leaves the panel open use
  `menu_below` or `egui::ComboBox`.
- `Popup::show` does not tie the panel to any application layer, so hover hints of the widgets
  below keep working while a persistent panel is open. `Popup::show_in(ui)` ties it to `ui`'s layer
  like an egui menu or `ComboBox`: egui then hides that layer's hints while it is open (use it for
  short-lived panels opened by a click).
- `Card` has no closing logic of its own: `header` returns `true` for the cross, the application
  decides.
- `header` truncates a title that does not fit with "…" (egui shows the full text on hover); the
  cross always stays inside the panel. The cross: colour `skin.close`; hover is a `hover_bg`
  backing inside the button rect (no accent fill); keyboard focus is a 1 px inside ring; the button
  carries `WidgetInfo` (`Role::Button`, `close_label`) for screen readers. A `Popup` title is also
  the panel's accessible name.

## Menus

- `context_menu(&response, &skin, ..)` — right click on a response.
- `menu_at(ui, id, pos, open, close, &skin, ..)` — a menu at a point, opened by a widget event
  with a position (a hex cell, a graph node, a table row): pass `Some(SetOpenCommand::Bool(true))`
  in the event frame, `None` afterwards; the point of the last open command is kept.
- `menu_below(&response, close, &skin, ..)` — a drop-down under a button (click toggles it).
- `SkinPopupExt` for `egui::Popup`: `.skin(&skin)` (frame + `apply`) and `.skin_menu(&skin)` (frame
  + `apply_menu` + `PopupKind::Menu` + `top_down_justified`) when you need egui's own constructors.

All menus apply the skin first and egui's `menu_style` second, so items stay frameless; nested
submenus inherit the same style.

## `Card` layers

`Card::show_in(ui, ..)` puts the card's `Area` on the parent's `Order` and registers it as an egui
sublayer of the parent layer (`Context::set_sublayer`): the card sits right above its view but
below windows lying above that view (floating windows of `egui-window` / `egui-docking`).
`Card::show(ctx, ..)` keeps the card on `Order::Foreground`, above everything.

## Demo

`cargo run -p egui-hint --example overlay-demo` shows `Popup` (with a `ComboBox` and a submenu
inside), `Card`/`CardStack`, `context_menu` and `menu_below` in every theme pack (see the
`egui-hint` README for the screenshot variables).

## Notes

- Numbers from `OverlayMetrics` pass through `sanitized()` (NaN / infinity / negative values fall
  back to defaults). A non-finite or inverted `Card` `region` / `constrain_to` falls back to the
  default region / the region, a non-finite `pos` to the region corner; a `Popup` with a
  non-finite anchor is not shown.
- A `Card` wider than its `constrain_to` rect keeps its left edge inside and overflows on the right
  (egui constrains the position, not the size).
- An idle open panel requests no repaint.

## Migration: API review (unreleased)

- `Popup::new` defaults to the open point (`PointerFixed`), not to `Pointer`: pass
  `.anchor(PopupAnchor::Pointer)` to keep the old following behaviour (non-interactive content
  only).
- `PopupOutput` gained `reason: Option<CloseReason>`; `CloseReason` is `#[non_exhaustive]`.
  `show` / `show_in` are `#[must_use]`: use `let _ =` or `.open(&mut flag)`.
- Esc no longer closes a panel together with an open `ComboBox` / menu / modal above it.
- Hex and listing cards now use `Card::show_in` (sublayer of the widget's layer); code that checked
  `Order::Foreground` for those layers must check the parent's order.
