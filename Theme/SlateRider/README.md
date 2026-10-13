# egui-theme-slate-rider

**Slate Rider** — a dark theme pack for egui 0.36: the native NxT palette,
slate grey-blue chrome with a sky-blue accent `#5B9BD5`. Backgrounds and the
accent are kept exactly as in the original (NxT identity); text tokens that
fell short are raised to WCAG AA (≥ 4.5:1 on `ground` / `surface` / `well`)
in the same hue, lighter.

```rust
egui_theme_slate_rider::apply(&ctx);
// or via the descriptor / the egui-theme-kit registry:
egui_theme_kit::by_id("slate-rider").unwrap().apply(&ctx);
```

- `PALETTE: ThemePalette`, `SEMANTIC: SemanticTokens` (explicit categorical
  + `special` colors), `PACK: ThemePack` (`id = "slate-rider"`),
  `NAME = "Slate Rider"`, `apply(ctx)`; re-exports `egui_theme::apply` as
  `apply_palette` and `egui_theme::visuals`.
- `CANVAS_PNG` — seamless dot-grid tile (64×64 px), `assets/canvas.png`;
  generator — `scripts/gen_canvas.py`.

## Where the palette comes from

The live Dear ImGui theme of the original NxT —
`Dear-imgui-custom-mod/crate/src/theme/dark.rs` (values checked against the
source; requested by E-NxT, `docs/E-NXT-FEEDBACK.md`, item 1). No reference
screenshot ships with the pack.

| Token | Value | Original constant |
|---|---|---|
| `ground` | `#2F343E` | `BG` (WindowBg) |
| `surface` | `#31353D` | `BG_CHILD` / `BG_POPUP` / `TITLE_BG` |
| `well` | `#2B2F38` | `STATUSBAR_BG` (status bar, nav rail) |
| `hair` | `#3F4654` | `BORDER` |
| `ink` | `#E0E4EA` | `FG` |
| `ink_dim` | `#A9B6C4` | — (E-NxT's middle text level) |
| `muted` | `#979FAC` | `FG_MUTED #8A92A1`, raised |
| `accent` | `#5B9BD5` | `ACCENT` |
| `selection_ink` | `#E0E4EA` | `FG` |
| `cta` | `#3078BA` | `ACCENT`, darkened (same hue) |
| `cta_ink` | `#FFFFFF` | — (original: `FG`) |
| `ok` | `#5FB870` | `SUCCESS` |
| `warn` | `#D9A643` | `WARNING` |
| `danger` | `#E78282` | `DANGER #E06060`, raised |
| `corner` | `6.0` | E-NxT radius |

## Contrast (WCAG 2.x, `egui_theme::contrast_ratio`)

| Token | on ground | on surface | on well |
|---|---|---|---|
| `ink` | 9.79 | 9.64 | 10.50 |
| `ink_dim` | 6.05 | 5.96 | 6.50 |
| `muted` `#979FAC` (was `#8A92A1`: 3.99 / 3.93 / 4.28) | 4.68 | 4.61 | 5.02 |
| `ok` | 5.10 | 5.02 | 5.48 |
| `warn` | 5.64 | 5.56 | 6.06 |
| `danger` `#E78282` (was `#E06060`: 3.57 / 3.52 / 3.84) | 4.71 | 4.64 | 5.05 |
| `accent` as text | 4.22 | 4.16 | 4.53 |

`accent` is a fill, not a text color: links go through
`ThemePalette::link()`, which lifts it to ≥ 4.5:1 on all three backgrounds.

**CTA.** The original draws `FG` on `ACCENT` — 2.32:1 (white: 2.96:1). As in
Night Rider and Dark Outlet, the pack keeps light ink on a blue button: `cta`
is the accent hue darkened past `ACCENT_ACTIVE #4A8AC4` to `#3078BA`, and
`cta_ink = #FFFFFF` gives **4.64:1**. `accent` itself stays untouched for
selection, progress and active chrome.

The pack passes every contrast test of `egui-theme` (`tests/contrast.rs`) and
of the `egui-theme-kit` bridges (tables, tabs, window, modal, profiler, dock…).

## Canvas

A barely visible dot grid in the `hair` tone over `ground`:

- tile 64×64 px, hard pixels (no anti-aliasing), meant for 1:1 drawing with
  `TextureOptions::LINEAR_REPEAT`;
- a 1 px dot every 8 px (lattice `x % 8 == 0`, `y % 8 == 0`), color `#3B424E`
  (ground→hair at 75 %, ΔL\* ≈ 6);
- one 5×5 px plus per tile (every 64 px) at node (32, 32), color `#474F5F`
  (ground→hair extrapolated to 150 %, ΔL\* ≈ 12);
- seamless: the step across the seam is the same 8 px (dot column 56 → next
  tile's column 0), and the plus never touches the edge. Tests check the
  size, every pixel's class and the seam.

```bash
python Theme/SlateRider/scripts/gen_canvas.py   # deterministic, needs Pillow
```

## Features

| Feature | Enables |
|---|---|
| `canvas` *(default)* | `CANVAS_PNG`; without it `PACK.canvas_png == None` |

The backdrop decoder (`egui_theme::Canvas`) lives in `egui-theme` /
`egui-theme-kit` behind their `canvas` feature.
