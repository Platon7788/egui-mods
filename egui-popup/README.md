# egui-popup

Popup panels for [egui](https://github.com/emilk/egui) 0.37 in one shared skin
(`egui_mods_core::overlay::OverlaySkin`): a popup next to an anchor, a card in
the corner of a region, a stack of cards, a title bar with a close cross and a
skinned context menu. The crate does not depend on `egui-theme`.

## Popup vs Card

| | `Popup` | `Card` |
|---|---|---|
| Built on | `egui::Popup` | `egui::Area` |
| Position | next to an anchor (rect / position / pointer), tries alternative sides | top-right corner of a region, margin `OverlayMetrics::margin` |
| Constrained to | the screen (`egui::Popup` has no `constrain_to`) | any rect you pass (`region` / `constrain_to`) |
| Width | by content, or `width`; `card_width` with a title | `OverlayMetrics::card_width` |
| Use for | hints, small forms, menus | goto / search / bookmark panels inside a view |

`CardStack` lays cards out vertically: every next card sits under the previous
one plus `OverlayMetrics::gap`.

## Example

```rust
use egui::{Id, PopupAnchor};
use egui_mods_core::overlay::OverlaySkin;
use egui_popup::{Card, CardStack, Popup, header};

// `ui: &mut egui::Ui`, `open: &mut bool`, `anchor: egui::Rect`.
let skin = OverlaySkin::from_style(ui.style());

// Popup next to an anchor: closes on Esc and on the cross.
if *open {
    if let Some(out) = Popup::new(Id::unique("hint"), &skin)
        .anchor(PopupAnchor::ParentRect(anchor))
        .title("Details")
        .close_texts("Close", "Close (Esc)")
        .show(ui.ctx(), |ui| ui.label("body"))
    {
        *open = !out.closed;
    }
}

// Cards in the corner of the view, one under another.
let region = ui.max_rect();
let mut stack = CardStack::new(region.top() + 8.0, Default::default());
stack.push(ui.ctx(), Card::new(Id::unique("goto"), &skin).region(region), |ui| {
    if header(ui, &skin, "Go to", "Close", "Close (Esc)") {
        // drop the panel from your state
    }
});
```

## Filling the skin

- with the theme bridge: `egui_theme_kit::widgets::overlay_skin(&palette)` (takes a `ThemePalette`);
- without a theme: `OverlaySkin::from_style(ui.style())` (colours from the
  current `Visuals`), or `OverlaySkin::dark()` / `OverlaySkin::light()`, or a
  struct literal.

The skin paints only the child `Ui` of the panel (`OverlaySkin::apply`) and its
frame (`OverlaySkin::frame_with`); the context `Style` is never changed.

## Closing rules

- Esc and the cross of the title bar close a `Popup`; `PopupOutput::closed`
  reports it, the caller stops calling `show`.
- A click outside does **not** close it by default (unlike `egui::Popup`);
  opt in with `dismiss_on_outside_click(true)`. Clicks inside never close it.
- `Popup::show` does not tie the panel to any application layer, so hover hints of the widgets
  below keep working while a persistent panel is open. `Popup::show_in(ui)` ties it to `ui`'s
  layer like an egui menu or `ComboBox`: egui then hides that layer's hints while it is open
  (use it for short-lived panels opened by a click).
- `Card` has no closing logic of its own: `header` returns `true` for the
  cross, the application decides.
- `header` truncates a title that does not fit with "…" (egui shows the full text on hover); the
  cross always stays inside the panel.
- `header` cross: colour `skin.close`; hover is a `hover_bg` backing inside the
  button rect (no accent fill); keyboard focus is a 1 px inside ring; the
  button carries `WidgetInfo` (`Role::Button`, `close_label`) for screen
  readers.

- `context_menu` applies the skin first and egui's `menu_style` second, so menu items stay
  frameless (the skin's border would otherwise outline every item).

## Demo

`cargo run -p egui-hint --example overlay-demo` shows `Popup`, `Card`/`CardStack` and
`context_menu` in every theme pack (see the `egui-hint` README for the screenshot variables).

## Notes

- Numbers from `OverlayMetrics` pass through `sanitized()` (NaN / infinity /
  negative values fall back to defaults). A non-finite or inverted `Card`
  `region` / `constrain_to` falls back to the screen / the region, a non-finite
  `pos` to the region corner; a `Popup` with a non-finite anchor is not shown.
- A `Card` wider than its `constrain_to` rect keeps its left edge inside and
  overflows on the right (egui constrains the position, not the size).
- An idle open panel requests no repaint.
