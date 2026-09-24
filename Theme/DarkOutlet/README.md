# egui-theme-dark-outlet

**Dark Outlet** — a dark theme pack for egui 0.36: near-black industrial
chrome with a vivid blue accent `#3871B8`, deeper than Night Rider. The palette
is sampled from the VCL Style Viewer "Dark Outlet Media" reference
(`assets/reference.png`); text tokens are raised to WCAG AA (≥ 4.5:1 on
`ground` / `surface` / `well`).

```rust
egui_theme_dark_outlet::apply(&ctx);
// or via the descriptor / the egui-theme-kit registry:
egui_theme_dark_outlet::PACK.apply(&ctx);
```

- `PALETTE: ThemePalette`, `PACK: ThemePack` (`id = "dark-outlet"`), `NAME`,
  `apply(ctx)`; re-exports `egui_theme::apply` as `apply_palette` and
  `egui_theme::visuals`.
- `CANVAS_PNG` — seamless charcoal micro-texture (128×128 px),
  `assets/canvas.png`. The pack ships no generator script.

## Features

| Feature | Enables |
|---|---|
| `canvas` *(default)* | `CANVAS_PNG`; without it `PACK.canvas_png == None` |

The backdrop decoder (`egui_theme::Canvas`) lives in `egui-theme` /
`egui-theme-kit` behind their `canvas` feature.
