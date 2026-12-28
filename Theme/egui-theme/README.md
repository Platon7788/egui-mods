# egui-theme

Theme core of `egui-custom-mods` for egui 0.38: palette tokens, the pack
descriptor and the palette → `egui::Visuals` applicator. The packs
(`egui-theme-night-rider`, `egui-theme-dark-outlet`, `egui-theme-slate-rider`,
`egui-theme-day-rider`)
publish `PALETTE` and `PACK`; the runtime registry and widget-theme bridges
live in [`egui-theme-kit`](../egui-theme-kit) (borderless window chrome — `egui-host`).

## What's inside

- `Rgba8` — color token (alpha **not** premultiplied): `rgb`, `alpha`,
  `to_color32`, `lerp`, `over` (source-over onto an opaque background),
  `relative_luminance` (WCAG 2.x).
- `ThemePalette` — semantic tokens: `ground`, `surface`, `well`, `hair`,
  `ink`, `ink_dim`, `muted`, `accent`, `selection_ink`, `cta`, `cta_ink`,
  `ok`, `warn`, `danger`, `corner`, `is_dark` (fields unchanged: struct
  literals keep working).
- Derived colors — the single source for `Visuals` and the kit bridges:
  `selection_alpha()`, `selection_fill()`, `hover_mix()`,
  `hover_overlay()`, `active_mix()`, `link()` (accent text, 4.5:1
  also on the hover/pressed fills).
- Fills under text and widget-state colors: `accent_fill()` / `on_accent()`
  (`cta`/`cta_ink`, else the accent darkened until white reaches 4.5:1),
  `status_fill(Status::{Ok, Warn, Danger})` (ink: `on_accent()`) / `solid_fill(c)`
  (status colors shifted toward black until the ink reaches 4.5:1),
  `widget_hover_fill()` (surface +6 % toward the light pole), `widget_pressed_fill()`
  (surface +12 % toward black), `outline()` (`hair` raised to 3:1). `visuals()` follows the
  state rule: hover/pressed = no accent fill, 1 px accent stroke, hover text `link()`,
  pressed text `ink` (egui's `strong_text_color()` is the pressed text, so `ui.strong(..)`
  stays `ink`), `expansion` 0.
- Consumer semantic tokens `SemanticTokens { categorical: [Rgba8; 8], special }`
  (agents, tags, series; magenta "packed" role of IDA/x64dbg): every pack crate
  exports explicit `SEMANTIC`; `SemanticTokens::derive(&palette)` derives them
  from any palette
  (`derive_categorical(&bgs, is_dark)` / `derive_special(&bgs, is_dark)` for
  custom backgrounds). `ThemePalette::level_tint(LogLevel) -> (bg, fg)` gives
  log-row colors (status tint over `surface`, ink at >= 4.5:1). `delta_e` is
  the CIE76 color distance used to check the set.
- `ThemePack` — `id`, `name`, `palette`, `canvas_png`; methods `apply(ctx)`,
  `visuals()`, `style()`, `is_dark()`.
- `visuals(&palette)` builds an `egui::Visuals`; `apply(ctx, &palette)`
  applies it (only `Style::visuals` changes — the consumer's fonts, spacing
  and interaction settings are kept).
  Popups drawn by egui itself (`ComboBox`, menus, `on_hover_text`) get the
  frame of the kit's `overlay_skin`: `surface` fill, `hair` stroke, the same
  shadow and corner. `egui::Window` shares that fill (`window_fill`).
- `style(&palette)` — a ready `egui::Style` (`Style::default()` with the
  palette's visuals: fills, corner radii, strokes and text of every widget
  state) for hosts that own their style; `style_onto(&mut style, &palette)`
  swaps only the visuals of an existing style (what `apply` does to each
  context style); `preference(&palette)` — the matching `ThemePreference`.
- `compact_spacing(&mut Style)` — the packs' dense spacing, opt-in.
- `contrast_ratio`, `readable_on`, `mix` — color utilities.
- `Canvas` (feature `canvas`, on by default) — decode a pack's PNG backdrop
  and paint it at one physical pixel per texel with `LINEAR_REPEAT`, including
  non-unit pixels-per-point: `Canvas::load`, `Canvas::from_pack`
  (`None` when the pack ships no canvas), `paint`, `paint_tinted`,
  `uv_at_scale`, `size`, `texture`. `uv_at_scale` takes the PPP explicitly. Invalid geometry or scaled extents return empty UV and are not
  painted. Loading rejects dimensions above the current backend texture limit
  before decoding pixels. Decoder limits do not cap combined CPU/GPU memory;
  texture names are diagnostic labels rather than cache keys.

```rust
let pack = &egui_theme_night_rider::PACK;
pack.apply(ctx);
ctx.all_styles_mut(egui_theme::compact_spacing); // optional
```

A host with its own `Style` (e.g. a custom winit + wgpu loop) takes the ready
style and layers its tweaks on top — no need to repeat the widget layout.
Re-run it on every theme switch: the palette replaces `Style::visuals`
wholesale, including `visuals.text_options`.

```rust
fn host_style(palette: &egui_theme::ThemePalette) -> egui::Style {
    let mut style = egui_theme::style(palette);
    style.visuals.text_options.subpixel_binning = false; // lives in Visuals
    style.interaction.tooltip_delay = 0.3;
    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style
}

ctx.set_theme(egui_theme::preference(palette));
let style = host_style(palette);
ctx.all_styles_mut(|s| *s = style.clone());
```

## Contrast

Text tokens (`ink`, `ink_dim`, `muted`, `warn`, `danger`) and the link color
(`link()`) of every pack keep ≥ 4.5:1 (WCAG AA) on `ground`, `surface` and
`well`; so do the text on a selection (`selection_ink` over `selection_fill`
on each of those backgrounds) and `cta_ink` on `cta`. The text slots of the
resulting `Visuals` (widget text on its own fill in rest/hover/active, weak
text, hyperlink, warn/error) are checked too. `ok` (marks, not text) keeps
≥ 3:1 on `ground` and `surface`. Covered by `tests/contrast.rs`.

Consumer tokens (`tests/semantic.rs`): every `categorical` color and `special`
keeps >= 3:1 (WCAG 1.4.11) on `ground`/`surface`/`well`; all nine are pairwise
distinct, CIE76 dE >= 18 (`CATEGORICAL_MIN_DELTA_E`); `level_tint` ink is >= 4.5:1
on its tint for trace/debug/info/warn/error.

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
