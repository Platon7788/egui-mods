# egui-icons

[Material Symbols Rounded](https://fonts.google.com/icons) icons (filled style)
for [egui](https://github.com/emilk/egui) 0.38: `ICON_*` constants for every
icon of the font, the font installed through egui's `FontProvider`, and icon
colours by the meaning of the action, taken from the theme.

Replaces the external `egui_material_icons` crate in the workspace's consumers:
the same font and the same constant names, but versioned with egui-custom-mods,
so an egui upgrade is never blocked on a third-party release.

## Quick start

```rust
use egui_icons::icons::{ICON_ADD, ICON_DELETE};

let ctx = egui::Context::default();
// Once per context, before or after the application's own fonts.
egui_icons::install(&ctx);
# let mut out = ctx.run_ui(Default::default(), |ui| {
ui.label(ICON_ADD.rich_text().size(18.0));
let _ = egui_icons::icon_button(ui, ICON_DELETE);
// Inline with text: the icon font is the last fallback of Proportional.
let _ = ui.button(format!("{} Save", egui_icons::icons::ICON_SAVE.codepoint));
# });
# out.textures_delta.clear();
```

## Font

- `install(ctx)` adds a `FontProvider` (egui 0.37). The font is the primary face
  of the `egui-icons` family (`Icon::family()`, used by `Icon::rich_text()`)
  and the last fallback of Proportional and Monospace, after the configured
  fonts — Latin, Cyrillic etc. still come from the application's fonts.
- The provider lives apart from `FontDefinitions`: a full `Context::set_fonts`
  keeps the icons, and the order of `install` and the application's own font
  setup does not matter. A second `install` on the same context is a no-op.
- The font (≈1.5 MB) is embedded and handed to egui as a static slice, never
  copied. `font_insert()` returns the same face as a `FontInsert` for code that
  builds its own `FontDefinitions`. No vertical tweak: in its own family the icon ink is
  centred on the row within half a pixel (`tests/centering.rs`; the +0.05 of
  `egui_material_icons` moved it down 2 px). Next to another text font, tune
  `font_insert().data.tweak.y_offset_factor` to that font's metrics.
- The constants are generated at build time (`build.rs`) from
  `assets/MaterialSymbolsRounded.codepoints`, which ships next to the font, so
  they cannot drift from it. Names follow Google Fonts: `ICON_ADD`,
  `ICON_DELETE`, `ICON_ARROW_DROP_DOWN`, …

## Roles and colours

`IconRole` gives an icon its meaning — `Create` (add, apply, run), `Edit`
(edit, link, copy, save), `Revert` (undo, redo, reset), `Danger` (delete,
unlink, stop); other icons are neutral. One icon means the same everywhere, so
a new button gets its colour without per-button markup.

When the table is not enough, set the role on the button. `IconButton` also
takes the size, a hint (shown on a disabled button too) and an accessible name
(the hint text by default):

```rust
use egui_icons::{IconButton, IconRole, icons::ICON_CREATE_NEW_FOLDER};

# egui::__run_test_ui(|ui| {
let button = IconButton::new(ICON_CREATE_NEW_FOLDER)
    .role(IconRole::Create)   // `role(None)` — neutral
    .size(16.0)
    .hint("New folder");
if ui.add(button).clicked() { /* ... */ }
# });
```

`IconTheme` holds the four colours; `IconTheme::install(ctx)` puts it into the
context, and `Icon::color(ctx)` / `icon_button` read it from there. With
`egui-theme-kit` feature `icons`, `ActiveTheme` installs the theme of the active
pack (create — `ok`, edit — `accent`, revert — `warn`, delete — `danger`) on
start, on every pack switch and after overrides
(`|_, w| w.icons.danger = …`). Without a theme, icons use the text colour.
`IconTheme::from_visuals` derives the colours from plain egui `Visuals`.

## Migration from `egui_material_icons` 0.8

| `egui_material_icons` | `egui-icons` |
|---|---|
| `egui_material_icons::initialize(ctx)` | `egui_icons::install(ctx)` |
| `icons::ICON_*` | `egui_icons::icons::ICON_*` (same names) |
| `MaterialIcon` (`.codepoint`, `.rich_text()`) | `Icon` (same field and method) |
| `FONT_FAMILY` / `MaterialIcon::font_family()` | `FONT_FAMILY` / `Icon::family()` |
| `font_insert()`, `icon_button(ui, icon)`, `icon_text(icon)` | `font_insert()`, `icon_button(ui, icon)`, `icon.rich_text()` |
| `.outlined()` / `.filled()`, feature `outline` | not provided: filled style only |

`icon_button` now also colours the icon by its role when a theme is installed.

## Licence

The font is Material Symbols Rounded by Google, Apache License 2.0
(`assets/LICENSE-MaterialSymbols`). The crate code: MIT OR Apache-2.0.
