# egui-hint

Hints (tooltips) for [egui](https://github.com/emilk/egui) 0.37 in one shared
skin (`egui_mods_core::overlay::OverlaySkin`), built on `egui::Tooltip`. The
crate depends on `egui` and `egui-mods-core` only (no `egui-theme`, no
`egui-popup`, no icon crate).

## Content is data

```rust
use egui_hint::Hint;

let hint = Hint::new()
    .title("Save")               // bold, skin.fg
    .text("Writes the file")     // skin.fg
    .dim("Last saved 2 min ago") // skin.fg_dim
    .warning("Unsaved changes")  // skin.warn
    .kbd("Ctrl+S")               // key cap: skin.border frame, skin.field_bg fill
    .monospace(true)             // Title/Text in a monospace font
    .warning_prefix("!");        // optional glyph in front of Warning lines
```

`Kbd` is drawn as a small key cap entirely inside its own rect. The warning
icon is not bundled: pass a glyph with `warning_prefix`, or rely on the colour
alone.

## `Response::hint` vs `HintAt`

| | `response.hint(&skin, &hint)` | `HintAt::pointer(id)` / `HintAt::rect(id, rect, align)` |
|---|---|---|
| Opens when | the widget is hovered, after `style.interaction.tooltip_delay` (egui's own logic: one tooltip per layer, grace time, hidden while a popup is open) | whenever you call `.show(..)` ("always open") |
| Use for | buttons, labels, any widget | hover decided by you (a table cell, a hex byte, a listing token) |
| Content | `Hint`, or `hint_with(&skin, ui_closure)` | `Hint`, or `show_with(..)` |

```rust
use egui_hint::{Hint, HintAt, HintExt};
use egui_mods_core::overlay::OverlaySkin;

// `ui: &mut egui::Ui`, `cell_rect: egui::Rect`, `hover_ready: bool`.
let skin = OverlaySkin::from_style(ui.style());
let hint = Hint::new().title("Run").kbd("F5");

// On a widget.
ui.button("Run").hint(&skin, &hint);

// By hand: you decide when (own delay, own hit-testing).
if hover_ready {
    HintAt::rect(egui::Id::unique("cell"), cell_rect, egui::RectAlign::BOTTOM_START)
        .max_width(320.0)
        .show(ui.ctx(), ui.layer_id(), &skin, &hint);
}
```

## Cache

`HintCache<K: PartialEq>` is owned by the caller and rebuilds only when the key
changes, so formatting runs once per hovered item instead of every frame:

```rust
use egui_hint::{Hint, HintCache};

let mut cache: HintCache<u64> = HintCache::new();
let hint = cache.get_or_build(offset, || Hint::new().text(format!("{offset:#x}")));
```

## Options (`HintOptions`, or the same methods on `HintAt`)

- `max_width(w)` - outer width limit incl. frame; default `OverlayMetrics::hint_max_width` (460).
- `suppress_while_pressed(bool)` - no hint while any pointer button is down; default `true`.
- `interactive(bool)` - the pointer may enter the hint to select/copy text or press a button
  in it; default `false`. A press that starts inside an open interactive hint does not hide it
  (`suppress_while_pressed` only reacts to presses outside).
- `metrics(OverlayMetrics)` - frame padding and default width.

Use `hint_opts` / `hint_with_opts` on a `Response` to pass options.

## Getting a skin

- with the theme bridge: `egui_theme_kit::widgets::overlay_skin(&palette)`;
- without a theme: `OverlaySkin::from_style(ui.style())`, `OverlaySkin::dark()` /
  `light()`, or a struct literal.

The skin paints only the child `Ui` of the hint (`OverlaySkin::apply`) and its
frame (`frame_with`); the context `Style` is never changed.

## Demo

`cargo run -p egui-hint --example overlay-demo` (the same example shows `egui-popup`): pick any
theme pack (dark and light), hover buttons (Title/Text/Dim/Warning/Kbd, monospace, selectable
`interactive(true)`), a `HintAt::pointer` + `HintCache` area, an anchored `Popup` (close cross,
Esc, outside-click toggle), a `CardStack` of three cards and a context menu. Screenshots from
inside the app: `OVERLAY_DEMO_SHOT=<png> OVERLAY_DEMO_SCENE=hint:0..5|popup|cards|menu|all
OVERLAY_DEMO_PACK=<pack id>` (the `hint:N` and `menu` scenes inject real pointer events).

## Notes

- Event-driven: no own timers and no `request_repaint*`. While the pointer
  waits for the delay egui schedules one repaint; an open hint on an idle
  screen requests none.
- Numbers from `OverlayMetrics` and `max_width` pass through `sanitize`; a
  `HintAt::rect` with a non-finite rect shows nothing.
- egui runs an invisible sizing pass when a hint opens, so its first frame
  paints nothing.
- Users in the workspace: `egui-hex` (byte hint, `Hint` + `HintCache`) and `egui-listing`
  (token and annotation hints through `HintAt::show_with`: the listing keeps its own line look).
- Not covered on purpose: `egui-tabs` tab previews are a live, scaled copy of the tab body on
  their own `Order::Tooltip` layer with their own repaint modes, not a hint; they stay in
  `egui-tabs`.
