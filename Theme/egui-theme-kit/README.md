# egui-theme-kit

Umbrella over the `egui-custom-mods` themes: a runtime pack registry,
"palette → widget theme" bridges and an optional borderless chrome.
Everything is behind features — pay only for what you use.

## Why a separate crate

```
egui-theme            core: Rgba8, ThemePalette, ThemePack, visuals/apply, Canvas
   ↑          ↑          ↑           ↑
NightRider  DarkOutlet  SlateRider  DayRider    packs: PALETTE, PACK, NAME, CANVAS_PNG, apply()
   ↑          ↑          ↑           ↑
            egui-theme-kit                registry + bridges + chrome
   ↑
application (VectRE, demos)
```

- The core cannot depend on the packs — that would be a cycle.
- Widget crates (`egui-hex`, `egui-listing`, `egui-graph`, `egui-vtable`,
  `egui-tabs`, `egui-window`, `egui-modal`, `egui-toast`, `egui-prof`,
  `egui-docking`, `code-editor`) deliberately know nothing about
  themes: the consumer fills their `*Theme`. The kit is the only place where
  these worlds meet.
- The window bridge also maps the optional workspace frame to palette `well`
  and `hair`. Applications enable the frame with `WindowPanel::body_frame(true)`.
- Bridges are free functions, not `impl From`: both the palette and e.g.
  `HexTheme` are foreign types for the kit (orphan rule).

The kit re-exports `Rgba8`, `ThemePack`, `ThemePalette`, `LogLevel`,
`SemanticTokens`, `apply`, `visuals`, `style`, `style_onto`, `preference` and
(with `canvas`) `Canvas` from `egui-theme`.

The shared table/tree meter bridge maps fill to `accent_fill()`, track to
`well`, filled text to `on_accent()`, unfilled text to `ink`, unknown to `muted`, and
invalid values to `danger`. All six `TableTheme::meter_*` roles remain
configurable; `MeterColors` can override a cell without changing its value
or canonical label.

## Active theme: pick, apply, switch — one object

`ActiveTheme` is the single path for an application: restore the saved
choice, apply it to the `egui::Context`, load the pack's canvas, build every
enabled widget theme from the **same** palette, and switch at runtime without
a restart. It needs only a `Context` — eframe or a custom winit + wgpu loop.

```rust
use egui_theme_kit::ActiveTheme;

// Startup: the id saved in settings (unknown or None -> default pack).
let mut theme = ActiveTheme::restore(ctx, settings.theme_id.as_deref());

// Theme switcher in a menu:
ui.menu_button("Theme", |ui| {
    if theme.picker(ui) {                       // one selectable_label per pack
        settings.theme_id = Some(theme.id().to_owned()); // persist the string id
    }
    ui.separator();
    if ui.button("Dark / light").clicked() {
        theme.toggle_dark_light(ui.ctx());     // first pack of the other lightness
    }
});

// Anywhere else (hotkey, settings file, IPC):
theme.switch_to_id(ctx, "slate-rider");        // false for an unknown id

// Every frame:
theme.paint_backdrop(ui.painter(), ui.max_rect()); // canvas 1:1, or ground
let w = theme.widgets();                        // WidgetThemes: w.table, w.tabs, w.window, ...
```

Switching to the pack that is already active does nothing (no style write,
no texture reload, no repaint). A real switch applies the palette, replaces
the canvas — the previous texture is freed together with its handle, so
switching back and forth does not grow the texture set (test
`repeated_switching_does_not_leak_textures`) — rebuilds `WidgetThemes` and
requests exactly one repaint. Hosts that own their `Style` can call
`egui_theme_kit::style(theme.palette())` after a switch and layer their tweaks
on top (see `egui-theme`).

`widgets::WidgetThemes::from_palette(p)` is also usable on its own: one call
builds all enabled bridges (fields exist per feature).

`egui_theme_kit::semantic_of(pack)` / `ActiveTheme::semantic()` return the pack's
explicit categorical + `special` tokens (or derive them for an unknown pack).

Consumer tweaks that must survive a pack switch go into one function:
`ActiveTheme::restore(ctx, id).with_overrides(f)` with
`f: impl Fn(&ThemePalette, &mut WidgetThemes) + Send + Sync + 'static`. It runs right away and after every
rebuild of `WidgetThemes` (`switch`, `switch_to_id`, `toggle_dark_light`,
`picker`); a no-op switch to the same pack does not rebuild. `Visuals` are
not touched.

## Pack registry

```rust
// Settings store a string id, not an enum over crates.
let mut pack = egui_theme_kit::by_id_or_default(settings.theme_id.as_deref());
pack.apply(ctx);

// Theme switcher from the list, no match over crates:
for p in egui_theme_kit::packs() {
    if ui.selectable_label(p.id == pack.id, p.name).clicked() {
        pack = p;
        pack.apply(ctx);
    }
}

// Follow the system theme:
let pack = egui_theme_kit::for_theme(ctx.theme()).unwrap_or_else(egui_theme_kit::default_pack);
```

`packs()` lists the packs compiled in, in a stable order: dark first, then
light (`night-rider`, `dark-outlet`, `slate-rider`, `day-rider`); `by_id`
finds one, `by_id_or_default` restores a saved id with a fallback.
`first_dark()` / `first_light()` pick by lightness, `opposite(pack)` gives
the first pack of the other lightness. Pack ids are stable kebab-case strings
— persist them as plain strings. `default_pack()` panics when the crate is
built without any pack feature.

## Widget bridges

The optional `code-editor` feature adds `widgets::code_editor_theme(p)` and
`WidgetThemes::code_editor` for `code-editor`. It is also part of `widgets`.

```rust
use egui_theme_kit::widgets;

let p = &pack.palette;
let hex_theme     = widgets::hex_theme(p);      // feature "hex"
let listing_theme = widgets::listing_theme(p);  // feature "listing"
let graph_theme   = widgets::graph_theme(p);    // feature "graph"
let table_theme   = widgets::table_theme(p);    // feature "vtable" (egui-vtable and egui-vtree)
let tab_theme     = widgets::tab_theme(p);      // feature "tabs"
let tab_for_cfg   = widgets::tab_theme_for(p, &cfg); // feature "tabs": pair for a TabControlConfig
let window_theme  = widgets::window_theme(p);   // feature "window": WindowPanel::theme(&window_theme)
let modal_theme   = widgets::modal_theme(p);    // feature "modal": Modal::new(..).theme(&modal_theme)
let toast_theme   = widgets::toast_theme(p);    // feature "toast": Toasts::new().theme(&toast_theme)
let prof_theme    = widgets::prof_theme(p);     // feature "prof" (+ vtable, tabs): prof_view(.., &prof_theme, ..)
let dock_theme    = widgets::dock_theme(p);     // feature "dock" (+ tabs, window): dock_area(.., &dock_theme, ..)
```

`tab_theme` is the pair of the surface presets (`default` / `ide`: seam `hair`,
`dirty` dot = accent); it matches `tab_theme_for(surface)` when the accent
already reads on the surfaces (otherwise `tab_theme_for` shifts the dot). With
the colored fill (`TabControlConfig::compact()`,
`classic()`) use `tab_theme_for(p, &cfg)`: the seam is transparent and
`dot_dirty` is `cta_ink` shifted to >= 3:1 (WCAG 1.4.11) on the active and
inactive tab fills (incl. hover); for `Surface` it is the accent shifted to
3:1 on the surfaces. A per-tab `TabItem::tab_color` is unknown to the bridge. The 3:1 guarantee is
verified on the shipped packs only; a custom palette may need its own check.
The fills are computed with `egui_tabs::TabTheme::colored_fill` (the same
function the tab strip paints with).

### Host overrides

`ActiveTheme::with_overrides(|p, w| ..)` takes any `Fn + Send + Sync + 'static`
closure; it runs right away and after every rebuild of `WidgetThemes`
(`switch*`, `toggle_dark_light`, `picker`). `set_overrides` replaces it in
place, `refresh_widgets()` re-runs rebuild + overrides when a host setting the
closure reads has changed. `WidgetThemes` builds `w.tabs` with `tab_theme`, and
the dock and profiler themes embed their own copies (`w.dock.tabs`,
`w.prof.tabs`), so a host using `TabControlConfig::compact()` must override
all of them:

```rust
let cfg = egui_tabs::TabControlConfig::compact();
let theme = ActiveTheme::restore(ctx, saved_id).with_overrides(move |p, w| {
    let t = widgets::tab_theme_for(p, &cfg);
    w.tabs = t.clone();
    w.dock.tabs = t.clone(); // feature "dock"
    w.prof.tabs = t;         // feature "prof"
});
```

`semantic_of(pack)` is the canonical source of the pack's semantic tokens (the
pack's `SEMANTIC` constant is a cache verified against
`palette.derived_semantic()` by tests).

Principle: **the palette drives the chrome** (backgrounds, text, lines,
selection, accent), **the crate preset drives semantics** (listing token
colors, byte categories, graph edge kinds). Bridges for crates with
dark/light presets (`hex`, `listing`, `graph`) start from
`*Theme::dark()`/`light()` by `palette.is_dark`; the others start from the
crate's default (`TableTheme::default()`, `TabTheme::default()`,
`WindowTheme::DEFAULT`, `ModalTheme::from_visuals` of the palette's
`Visuals`). Only structural colors are overridden — semantic ones stay
consistent with each other.

The listing bridge maps popup close/error roles to `palette.danger`. Its six
named mark colors stay categorical preset colors; consumers can customize
`ListingTheme::mark_palette`. Existing marks retain their stored color.
Tabs, Window and Modal Close roles also follow `palette.danger`; nested
Dock/Prof themes inherit these bridges. This intentionally changes the former
fixed red Close color, while callers retain explicit theme-field overrides.

The profiler bridge (`prof_theme`) maps colors only: the panel's UI strings
(`ProfTheme::strings`, the language) are not part of the palette and are left
at their default (Russian). Pick the language in the app:
`prof_theme(p).with_strings(egui_prof::ProfStrings::en())` (or `.english()`).

The profiler bridge (`prof_theme`) also maps status semantics that read as
text or thin lines on the panel, lifting them to a minimum contrast on
`ground` / `surface` with `readable_on`: `lock_wait` and the memory
colors `mem_leak` (`danger`), `mem_peak` (`warn`), `mem_free` (`ok`) —
WCAG AA 4.5:1 as text; memory lanes `mem_line` (`accent`) and the six
`mem_pools` (`accent`, `ok`, `warn`, `danger` and two mixes) — 3:1 as
graphics; `mem_alloc` bars — `accent`; call stacks and source —
`stack_inline` (`accent`↔`ok`), `stack_unresolved` (`ink_dim`),
`source_count` (`warn`) as AA text on the panel and table backgrounds,
`source_line_bg` (`ground`↔`warn` 22 %, the table text reads on it). The
test checks every pack.

Selection, hover and mixing come from the core
(`ThemePalette::selection_fill`, `hover_overlay`, `egui_theme::mix`) — the
same values as in `egui::Visuals`. Text: `ink` — primary, `ink_dim` —
secondary (column headers), `muted` — dimmed; all ≥ 4.5:1 on the pack
backgrounds (test `packs_meet_wcag_text_contrast`). Table/tree row
drag & drop: `drop_target` — `accent`, `drop_denied` — `danger`, both
≥ 3:1 on the table background (test `table_bridge_drop_colors_are_visible`).

## Backdrop canvas

```rust
let canvas = egui_theme_kit::Canvas::from_pack(ctx, pack).transpose()?;
if let Some(c) = &canvas {
    c.paint(ui.painter(), ui.max_rect()); // 1:1 pixels, LINEAR_REPEAT
}
```

Canvas painting accounts for the painter's pixels-per-point to keep one
physical pixel per texel. `uv(rect)` remains the PPP=1 calculation;
`uv_at_scale(rect, ppp)` provides explicit scaling. Invalid geometry is not
painted, and PNG dimensions exceeding the current backend texture limit are
rejected before pixel decoding. This is not a combined CPU/GPU memory cap.
Texture names are diagnostic labels; retain the Canvas handle to reuse it.

## Chrome (borderless) — a preset, not a layer

A theme is data; a borderless window is behavior and platform. Whoever needs
only colors does not enable `chrome` and does not pull the window code.

```rust
// main:
let opts = eframe::NativeOptions {
    viewport: egui_theme_kit::chrome::viewport(egui::ViewportBuilder::default())
        .with_inner_size([1280.0, 800.0]),
    ..Default::default()
};

// in the frame:
let r = chrome::title_bar(ui, &pack.palette, &chrome::TitleBar::new("VectRE"));
if r.close_clicked {
    // closing is the application's decision (unsaved data, confirmation)
}
```

`viewport` makes the window borderless but resizable. `title_bar` drags the
window (`ViewportCommand::StartDrag`) from empty space only, maximizes on
double click (`TitleBar::double_click_maximizes`), has minimize / maximize /
close buttons (`TitleBar::plain` — no buttons). Close is only reported
(`TitleBarResponse::close_clicked`); minimize and maximize are executed right
away (`minimize_clicked`, `maximize_toggled`), `dragging` reports an active
  drag.

The title bar normalizes its public height at draw time to 16–4096 points;
NaN and infinity use the default 32 points. Window buttons expose named
accessibility button roles and hover hints. `TitleBar::labels` accepts localized
action names; its default `Cow` strings borrow static English labels without
extra allocations. Changing labels preserves button identity and behavior.
Close uses the palette's `danger` color. Native focus loss prevents keyboard
fake-click activation while preserving logical button focus, pointer clicks,
and independent AccessKit Click actions.
Modified or repeated Enter/Space does not activate a focused button;
the shared filter leaves those input events available to other consumers.

## Features

| Feature | Enables |
|---|---|
| `packs` *(default)* | `night-rider` + `dark-outlet` + `slate-rider` + `day-rider` |
| `night-rider` / `dark-outlet` / `slate-rider` / `day-rider` | a single pack |
| `canvas` *(default)* | `Canvas` (PNG decode + tiling, `egui-theme/canvas`) and the PNG bytes of the enabled packs; without it `canvas_png == None` |
| `hex` / `code-editor` / `listing` / `graph` / `vtable` / `tabs` / `window` / `modal` / `toast` / `prof` / `dock` | the bridge into that widget crate's theme (`prof` also enables `vtable` + `tabs`, `dock` — `tabs` + `window`) |
| `widgets` | all bridges |
| `chrome` | the borderless title bar |

```toml
# palettes only:
egui-theme-kit = { path = "../egui-custom-mods/Theme/egui-theme-kit", default-features = false, features = ["packs"] }
# everything:
egui-theme-kit = { path = "../egui-custom-mods/Theme/egui-theme-kit", features = ["widgets", "chrome"] }
```

`scripts/check.sh` builds the kit with no default features and with each
feature separately.

## Demo

```
cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,chrome,widgets --release
```

(`required-features` of the example.) Borderless window, runtime pack
switching, tabs and `egui-hex` in the selected theme's colors. In-app
screenshot: `THEME_DEMO_SHOT=<png> THEME_DEMO_PACK=night-rider|dark-outlet|slate-rider|day-rider`.

## Tests

```
cargo test -p egui-theme-kit --features widgets,chrome
```

Registry (unique kebab-case ids, dark/light, `for_theme`, empty registry
without packs), bridges (chrome from the palette, semantics from the preset,
distinguishable states, selection/hover shared with `Visuals`, WCAG of modal
buttons), chrome (borderless viewport, button clicks, `StartDrag` only on
empty space, close not executed by itself).


## Splitter colors

`widgets::splitter_colors(&palette) -> [Color32; 3]` is always available,
including with `default-features = false`, so no docking dependency is needed.
It returns idle, hover and active colors: idle is
`readable_on(hair, [ground, surface, well], 3.0)` (`hair` lifted toward a
readable pole to reach 3:1 where the palette allows it), hover is that idle
color mixed with `accent` at 50%, active is `accent`. `dock_theme` uses the
same function. Widget themes can still supply explicit application colors.
