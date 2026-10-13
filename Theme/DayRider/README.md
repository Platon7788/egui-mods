# egui-theme-day-rider

**Day Rider** — a light theme pack for egui 0.36, companion of Night Rider:
soft "paper" panels and a sky-steel accent `#3B7AB2`. Text tokens meet WCAG AA
(≥ 4.5:1 on `ground` / `surface` / `well`).

```rust
egui_theme_day_rider::apply(&ctx);
// or via the descriptor / the egui-theme-kit registry:
egui_theme_day_rider::PACK.apply(&ctx);
```

- `PALETTE: ThemePalette`, `SEMANTIC: SemanticTokens` (explicit categorical
  + `special` colors), `PACK: ThemePack` (`id = "day-rider"`), `NAME`,
  `apply(ctx)`; re-exports `egui_theme::apply` as `apply_palette` and
  `egui_theme::visuals`.
- `CANVAS_PNG` — full-sheet hex network (1920×1200 px, `R = 10`, ~2.3 MB),
  painted 1:1 in pixels with `LINEAR_REPEAT`; generator —
  `scripts/gen_canvas.py` (the design is locked: do not change `R` or the
  sheet size without approval).

## Features

| Feature | Enables |
|---|---|
| `canvas` *(default)* | `CANVAS_PNG`; without it `PACK.canvas_png == None` and the ~2.3 MB PNG stays out of the binary |

Through `egui-theme-kit`, the kit's own `canvas` feature enables the pack's.
