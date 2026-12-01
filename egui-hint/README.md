# egui-hint

Hints (tooltips) for [egui](https://github.com/emilk/egui) 0.38 in one shared
skin (`egui_mods_core::overlay::OverlaySkin`), built on `egui::Tooltip`. The
crate depends on `egui` and `egui-mods-core` only (no `egui-theme`, no
`egui-popup`, no icon crate).

## Content is data (and a reusable buffer)

`Hint` methods take `&mut self` and return `&mut Self` (like `std::process::Command`): chain them
on a temporary, fill a buffer from a callback (`fn hint(.., out: &mut Hint)`), or keep it in a
cache. `clear()` drops the lines but keeps the font and the warning prefix; `take()` moves the
hint out of a chain when you need an owned value.

```rust
use egui_hint::{Hint, HintFont, HintKind};

let hint = Hint::new()
    .font(HintFont::MonoTitle)   // monospace title only (Proportional / MonoTitle / Mono)
    .warning_prefix("!")         // glyph in front of Warning lines added after this call
    .title("Save")               // bold, skin.fg
    .text("Writes the file")     // skin.fg
    .dim("Last saved 2 min ago") // skin.fg_dim
    .warning("Unsaved changes")  // skin.warn, stored as "! Unsaved changes"
    .kbd("Ctrl+S")               // key cap: skin.border frame, skin.field_bg fill
    .take();

let mut buf = Hint::new();
buf.push(HintKind::Text, "filled by a callback");
assert_eq!(buf.lines[0].text, "filled by a callback");
```

`Kbd` is drawn as a small key cap entirely inside its own rect. The warning icon is not bundled:
pass a glyph with `warning_prefix` (it is prepended once when the line is pushed, not every frame),
or rely on the colour alone. `HintKind`, `HintFont` and `HintLine` are `#[non_exhaustive]`.
`egui-hex`, `egui-listing` and `egui-graph` re-export this `Hint` as their own hint type.

## `Response::hint` vs `HintAt`

| | `response.hint(&skin, &hint)` | `HintAt::pointer(id)` / `HintAt::rect(id, rect, align)` |
|---|---|---|
| Opens when | the widget is hovered, after `style.interaction.tooltip_delay` (egui's own logic: one tooltip per layer, grace time, hidden while a popup is open) | whenever you call `.show(..)` ("always open"); pair it with `HoverDelay` |
| Use for | buttons, labels, any widget | hover decided by you (a table cell, a hex byte, a listing token) |
| Content | `Hint`, `hint_text(..)`, or `hint_ui(&skin, ui_closure)` | `Hint`, or `show_with(..)` |

`HintExt` chains like `on_hover_ui`: `hint`, `hint_opts`, `hint_text`, `hint_ui`, `hint_ui_opts`
return the `Response`, so `ui.button("Save").hint(..).clicked()` works. The low-level
`show_hint` / `show_hint_ui` return the hint's `Option<InnerResponse<R>>`.

```rust
use egui_hint::{Hint, HintAt, HintExt, HoverDelay};
use egui_mods_core::overlay::OverlaySkin;

// `ui: &mut egui::Ui`, `cell: Option<(usize, egui::Rect)>`, `delay: &mut HoverDelay<usize>`.
let skin = OverlaySkin::from_style(ui.style());

// On a widget.
if ui.button("Run").hint(&skin, Hint::new().title("Run").kbd("F5")).clicked() {
    // run
}
ui.button("Open").hint_text(&skin, "Open a file");

// By hand: you decide what is hovered, `HoverDelay` decides when.
if delay.update(ui.ctx(), cell.map(|(i, _)| i))
    && let Some((_, rect)) = cell
{
    HintAt::rect(egui::Id::unique("cell-hint"), rect, egui::RectAlign::BOTTOM_START)
        .max_text_width(320.0)
        .show(ui.ctx(), ui.layer_id(), &skin, Hint::new().text("cell"));
}
```

`HintAt`'s `id` names a **role** ("cell hint"), never content (an address, a row number): egui
creates a tooltip layer per id and never frees it. `HintAt::rect` takes the rect in the owner
layer's coordinates; the layer transform (a scaled preview, a radial menu) is applied.

## Hover delay

`HoverDelay<K: PartialEq>` tracks the hovered key (cell, token, node) and reports when the same
key has been hovered for the delay: `style.interaction.tooltip_delay` by default, or your own via
`with_delay` / `set_delay` (non-finite or negative values fall back to the style). Switching keys
within `style.interaction.tooltip_grace_time` of the last egui tooltip shows the next hint at once.
While waiting it schedules exactly one `request_repaint_after` for the rest of the delay; a ready
hint or "nothing hovered" requests none.

## Cache

`HintCache<K: PartialEq>` is owned by the caller and rebuilds only when the key changes, so
formatting runs once per hovered item instead of every frame: `get_or_build`, `get`, `insert`,
`clear`.

```rust
use egui_hint::{Hint, HintCache};

let mut cache: HintCache<u64> = HintCache::new();
let hint = cache.get_or_build(offset, || Hint::new().text(format!("{offset:#x}")).take());
```

## Options (`HintOptions`, or the same methods on `HintAt`)

- `max_width(w)` - **outer** width limit incl. frame (like every overlay width); default
  `OverlayMetrics::hint_max_width` (460).
- `max_text_width(w)` - width limit of the text inside the frame (the outer width adds padding
  and the 1 px stroke); the last of the two calls wins.
- `when(HintWhen)` - `Enabled` (default, like `on_hover_ui`), `Disabled` (explain why a widget is
  unavailable, like `on_disabled_hover_ui`) or `Always`. Ignored by `HintAt`.
- `on_focus(bool)` - also show the hint while the widget has **keyboard** focus (focus not gained by a
  pointer press) after the style's `tooltip_delay`, below the widget (`BOTTOM_START`, fallback above);
  same tooltip area as hover, so hover + focus never give two hints. Typing, any key except
  `Tab`/arrows or a pointer press dismisses it until focus is gained again; not shown while an egui
  popup is open. Default `false`; ignored by `HintAt`.
- `suppress_while_pressed(bool)` - no hint while any pointer button is down; default `true`.
- `interactive(bool)` - the pointer may enter the hint to select/copy text or press a button in
  it; default `false`. A press that starts inside an open interactive hint does not hide it
  (`suppress_while_pressed` only reacts to presses outside).
- `metrics(OverlayMetrics)` - frame padding and default width.

## Getting a skin

- with the theme bridge: `egui_theme_kit::widgets::overlay_skin(&palette)`;
- without a theme: `OverlaySkin::from_style(ui.style())`, `OverlaySkin::dark()` / `light()`, or a
  struct literal.

The skin paints only the child `Ui` of the hint (`OverlaySkin::apply`) and its frame
(`frame_with`); the context `Style` is never changed.

## Demo

`cargo run -p egui-hint --example overlay-demo` (the same example shows `egui-popup`): pick any
theme pack (dark and light), hover buttons (Title/Text/Dim/Warning/Kbd, monospace title,
selectable `interactive(true)`, a disabled button with `HintWhen::Disabled`), a `HintAt::pointer`
+ `HoverDelay` + `HintCache` area, an anchored `Popup` (close cross, Esc, outside-click toggle, a
`ComboBox` and a submenu inside), a `CardStack` of three cards, a context menu and a drop-down.
Screenshots from inside the app: `OVERLAY_DEMO_SHOT=<png>
OVERLAY_DEMO_SCENE=hint:0..5|popup|cards|menu|all OVERLAY_DEMO_PACK=<pack id>` (the `hint:N` and
`menu` scenes inject real pointer events).

## Notes

- Event-driven: `HintExt` has no own timers (egui schedules one repaint while the pointer waits
  for the delay); `HoverDelay` schedules one; an open hint on an idle screen requests none.
- Numbers from `OverlayMetrics`, `max_width` and `max_text_width` pass through `sanitize`; a
  `HintAt::rect` with a non-finite rect shows nothing.
- egui runs an invisible sizing pass when a hint opens, so its first frame paints nothing.
- Users in the workspace: `egui-hex` (byte hint), `egui-listing` (token and annotation hints) and
  `egui-graph` (node hint, `GraphTheme::overlay`), all on `HintAt` + `HoverDelay`.
- Not covered on purpose: `egui-tabs` tab previews are a live, scaled copy of the tab body on
  their own `Order::Tooltip` layer with their own repaint modes, not a hint; they stay in
  `egui-tabs`.

## Migration: API review (unreleased)

- `HintExt::hint(&self, ..) -> Option<InnerResponse<()>>` became chaining:
  `hint(self, &skin, &Hint) -> Response`; `hint_with` → `hint_ui`, `hint_with_opts` →
  `hint_ui_opts` (content returns `()`); the old return value is `show_hint` / `show_hint_ui`.
- `Hint` builders take `&mut self`: `let h = Hint::new().title("x")` no longer compiles — append
  `.take()`, or pass the chain straight as an argument (`&mut Hint` coerces to `&Hint`).
- `Hint::monospace(bool)` → `font(HintFont::Mono)` (`MonoTitle` for a monospace title only).
- `warning_prefix` applies to warnings pushed **after** it, and the stored line text includes the
  prefix.
- `HintKind` / `HintLine` are `#[non_exhaustive]`: add a `_` arm to matches.
