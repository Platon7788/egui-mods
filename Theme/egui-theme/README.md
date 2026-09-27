# egui-theme

Theme core of `egui-custom-mods` for egui 0.36: palette tokens, the pack
descriptor and the palette → `egui::Visuals` applicator. The packs
(`egui-theme-night-rider`, `egui-theme-dark-outlet`, `egui-theme-slate-rider`,
`egui-theme-day-rider`)
publish `PALETTE` and `PACK`; the runtime registry, widget-theme bridges and
chrome live in [`egui-theme-kit`](../egui-theme-kit).

## What's inside

- `Rgba8` — color token (alpha **not** premultiplied): `rgb`, `alpha`,
  `to_color32`, `lerp`, `over` (source-over onto an opaque background),
  `relative_luminance` (WCAG 2.x).
- `ThemePalette` — semantic tokens: `ground`, `surface`, `well`, `hair`,
  `ink`, `ink_dim`, `muted`, `accent`, `selection_ink`, `cta`, `cta_ink`,
  `ok`, `warn`, `danger`, `corner`, `is_dark`.
- Derived colors — the single source for `Visuals` and the kit bridges:
  `selection_alpha()`, `selection_fill()`, `hover_mix()`, `hover_fill()`,
  `hover_overlay()`, `active_mix()`, `active_fill()`, `link()`.
- `ThemePack` — `id`, `name`, `palette`, `canvas_png`; methods `apply(ctx)`,
  `visuals()`, `is_dark()`.
- `visuals(&palette)` builds an `egui::Visuals`; `apply(ctx, &palette)`
  applies it (only `Style::visuals` changes — the consumer's fonts, spacing
  and interaction settings are kept).
- `compact_spacing(&mut Style)` — the packs' dense spacing, opt-in.
- `contrast_ratio`, `readable_on`, `mix` — color utilities.
- `Canvas` (feature `canvas`, on by default) — decode a pack's PNG backdrop
  and paint it 1:1 with `LINEAR_REPEAT`: `Canvas::load`, `Canvas::from_pack`
  (`None` when the pack ships no canvas), `paint`, `paint_tinted`, `uv`,
  `size`, `texture`; plus `canvas::decode_png`.

```rust
let pack = &egui_theme_night_rider::PACK;
pack.apply(ctx);
ctx.all_styles_mut(egui_theme::compact_spacing); // optional
```

## Contrast

Text tokens (`ink`, `ink_dim`, `muted`, `warn`, `danger`) and the link color
(`link()`) of every pack keep ≥ 4.5:1 (WCAG AA) on `ground`, `surface` and
`well`; so do the text on a selection (`selection_ink` over `selection_fill`
on each of those backgrounds) and `cta_ink` on `cta`. The text slots of the
resulting `Visuals` (widget text on its own fill in rest/hover/active, weak
text, hyperlink, warn/error) are checked too. `ok` (marks, not text) keeps
≥ 3:1 on `ground` and `surface`. Covered by `tests/contrast.rs`.

`Visuals::selection.stroke` is the color of **text** on a selection (egui also
uses it for the focused text-edit frame), so it gets `selection_ink`, not the
accent.

## Features

| Feature | Enables |
|---|---|
| `canvas` *(default)* | `Canvas` (the `image` crate, PNG only) |

## Demo

```
cargo run -p egui-theme --example theme-demo
```

The example needs the `canvas` feature (default).
