# egui-theme-night-rider

**Night Rider** — a dark theme pack for egui 0.36: dense charcoal chrome with a
muted steel-blue accent `#476BA2`. The palette is sampled from the VCL Style
Viewer reference (`assets/reference.png`); text tokens are raised to WCAG AA
(≥ 4.5:1 on `ground` / `surface` / `well`).

```rust
egui_theme_night_rider::PACK.apply(&ctx);
// or via the egui-theme-kit registry:
egui_theme_kit::by_id("night-rider").unwrap().apply(&ctx);
```

- `PALETTE: ThemePalette`, `SEMANTIC: SemanticTokens` (explicit categorical
  + `special` colors), `PACK: ThemePack` (`id = "night-rider"`; `PACK.name`, `PACK.apply(ctx)`).
- `CANVAS_PNG` — seamless pointy-top hex tile (lines `#3A4E68`, 96×56 px),
  `assets/canvas.png`; generator — `scripts/gen_canvas.py`.

## Features

| Feature | Enables |
|---|---|
| `canvas` *(default)* | `CANVAS_PNG`; without it `PACK.canvas_png == None` |

The backdrop decoder (`egui_theme::Canvas`) lives in `egui-theme` /
`egui-theme-kit` behind their `canvas` feature.
