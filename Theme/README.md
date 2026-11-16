# Theme

egui theme packs sampled from classic VCL Style Viewer references (plus Day Rider light and
Slate Rider — the native NxT palette from its Dear ImGui theme).

| Pack | Crate | Accent | Mode | Canvas |
|------|-------|--------|------|--------|
| **NightRider** | `egui-theme-night-rider` | muted steel `#476BA2` | dark | seamless pointy-top hex tile (`#3A4E68`, 96×56) |
| **DarkOutlet** | `egui-theme-dark-outlet` | vivid blue `#3871B8` | dark | seamless charcoal micro-texture (128×128) |
| **SlateRider** | `egui-theme-slate-rider` | sky blue `#5B9BD5` (native NxT) | dark | seamless dot grid in the `hair` tone (1 px / 8 px, plus every 64 px; 64×64) |
| **DayRider** | `egui-theme-day-rider` | sky blue `#3B7AB2` | light | full-sheet hex network (1920×1200, R=10), fixed 1:1 px |

Shared types / applicator: [`egui-theme`](./egui-theme) (`ThemePalette`, `ThemePack`, `Canvas`).
Runtime registry and widget bridges: [`egui-theme-kit`](./egui-theme-kit)
(borderless window chrome lives in [`egui-host`](../egui-host)).

```rust
// Straight from a pack:
egui_theme_night_rider::PACK.apply(&ctx);

// Or through the registry: the id is stored in settings, no per-crate match needed:
let pack = egui_theme_kit::by_id("day-rider").unwrap_or_else(egui_theme_kit::default_pack);
pack.apply(&ctx);

// Background: decode + LINEAR_REPEAT + UV = window_px / texture_px (1:1 cells).
// None: the pack has no canvas; Err: a broken PNG.
let canvas: Option<Result<egui_theme_kit::Canvas, String>> =
    egui_theme_kit::Canvas::from_pack(&ctx, pack);

// Widget themes from the same palette (kit bridge features: hex, listing, graph, vtable, tabs, window, modal, toast, nav, radial, prof, dock, code-editor, icons, overlay):
let hex_theme = egui_theme_kit::widgets::hex_theme(&pack.palette);
```

Night Rider / Dark Outlet keep `assets/reference.png` (VCL samples) plus production
`assets/canvas.png` (`CANVAS_PNG`). Day Rider and Slate Rider ship the production canvas only (Slate Rider
has no reference screenshot: its source is the NxT Dear ImGui theme code).

Regenerate canvases (every pack has a deterministic generator; Pillow):

```bash
python Theme/NightRider/scripts/gen_canvas.py
python Theme/DarkOutlet/scripts/gen_canvas.py
python Theme/SlateRider/scripts/gen_canvas.py
python Theme/DayRider/scripts/gen_canvas.py
```

## Demo

```bash
cargo run -p egui-theme --example theme-demo
# the whole set: pack switching, widgets in theme colors
cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,widgets --release
```

Switch Night Rider / Dark Outlet / Slate Rider / Day Rider. All canvases draw at **1:1 pixel
scale** with UV repeat so cell size does not change when the window is resized.
Text tokens of every pack meet WCAG AA (≥ 4.5:1 on ground/surface/well) —
see `egui-theme/tests/contrast.rs`. Canvas bytes are behind each pack's
`canvas` feature (default on; kit forwards its own `canvas` feature).
