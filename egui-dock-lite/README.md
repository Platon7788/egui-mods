# egui-dock-lite

## Quality audit

The [2026-10-07 audit](docs/AUDIT-2026-10-07.md) documents confirmed input,
persistence and lifecycle gaps, reproduction probes, and an ordered improvement
plan. These findings are pending fixes; passing the existing tests does not
resolve them.

Floating windows retain their requested layout when the viewport temporarily
shrinks. Resize completion and cancellation emit one layout change event.
With `defer_close`, closing is a request to the application: rejecting it keeps
the window's geometry and collapsed state. Permanent UI removal frees the
window-owned state; partial transfers keep the remaining group's state.

Lightweight IDE-style (Visual Studio-like) panel docking for **egui 0.36**, built
from workspace components: tab groups are [`egui-tabs`](../egui-tabs/) strips,
floating windows are [`egui-window`](../egui-window/) windows.

- **Layout tree** — `DockState<T>`: binary splits (horizontal / vertical, with
  ratios) whose leaves are tab groups, plus floating windows that each hold a
  tab group.
- **Docking is off by default.** With `DockConfig::docking_enabled = false`
  the dock renders a fixed layout: splits and tabs, switching / closing /
  reordering tabs inside their own strip and resizing splitters still work,
  but panels cannot be dragged between groups, split, floated or re-docked.
  A panel can additionally deny docking for itself:
  `DockPanel::allow_docking(false)`, `allow_float(false)`, `closable(false)`.
- **Operations** (with the flag on):
  - drag a tab to another group (onto its tab strip or the center target);
  - split: drop onto the "compass" over a group (left / right / top / bottom /
    center) or onto the buttons at the edges of the whole area, with a
    preview of where the panel will land;
  - float out: drop a torn-off tab away from any target, or use the tab
    context menu;
  - re-dock: drag a floating window by its title bar onto a target, or use
    "dock back" in the tab menu (returns the panel to the group it came from);
  - close (tab ×, middle click, menu, window ×), with optional
    `defer_close` for your own confirmation;
  - resize splitters with minimum group sizes (double click resets to 50 %);
  - maximize a group (double click on a tab, or the menu).
- **Layout persistence** — `DockState::layout() -> DockLayout` with stable
  `PanelId`s; `from_layout` / `apply_layout` to restore. `serde` feature for
  (de)serialization. Panel data (`T`) is not serialized — you recreate
  panels by id.
- **Theming** — every color is in `DockTheme` (splitter states, focus bar,
  drop preview, drop target buttons, empty-dock text) plus nested
  `TabTheme` / `WindowTheme`. The workspace palette maps onto it through
  `egui_theme_kit::widgets::dock_theme(&palette)` (feature `dock`).
- **Accessibility** — AccessKit roles: `TabList`/`Tab` (strips), `TabPanel`
  (active panel body), `Splitter`, `Window` (floating windows).

## Usage

```rust
use egui_dock_lite::{dock_area, DockConfig, DockPanel, DockState, DockTheme, DropZone};
use egui_tabs::TabItem;

struct View { title: String }
impl TabItem for View {
    fn title(&self) -> &str { &self.title }
}

let view = |t: &str| View { title: t.to_owned() };
let mut dock = DockState::new([DockPanel::new("timeline", view("Timeline"))]);
let root = dock.root_group().unwrap();
dock.split(root, DropZone::Right, 0.3, [DockPanel::new("stats", view("Stats"))]);
dock.split(root, DropZone::Bottom, 0.3, [
    // Pinned in place even when docking is on, and cannot be closed.
    DockPanel::new("info", view("Info")).allow_docking(false).closable(false),
]);

// Docking must be enabled explicitly.
let config = DockConfig { docking_enabled: true, ..DockConfig::default() };
let theme = DockTheme::default();

# let ctx = egui::Context::default();
# let _ = ctx.run_ui(Default::default(), |ui| {
let events = dock_area(ui, "main-dock", &mut dock, &config, &theme, |ui, view, ctx| {
    // Body of the active panel of each visible group; `ui` is clipped to it.
    ui.label(format!("{} (floating: {})", view.title, ctx.floating));
});
for id in events.closed() { /* panel `id` was closed */ let _ = id; }
if events.layout_changed() {
    let _snapshot = dock.layout(); // save it (serde feature)
}
# });
```

Programmatic API (independent of `docking_enabled` and panel flags — these
are the application's own decisions): `split`, `push`, `add_to_group`,
`add_floating`, `move_panel(id, DockTarget::…)`, `float_panel`,
`dock_panel_back`, `dock_floating`, `remove_panel`, `set_active`,
`set_maximized` / `toggle_maximize`, queries `panel` / `panel_mut` /
`panels`, `group_of`, `group_panels`, `active_panel`, `focused_panel`,
`group_rect` / `strip_rect` / `splitter_rects` (last frame).

### Restoring a layout

```rust,ignore
let saved: DockLayout = serde_json::from_str(&text)?;          // feature "serde"
let dock = DockState::from_layout(&saved, |id| make_panel(id)); // None = panel is gone
// or rearrange existing panels in place:
dock.apply_layout(&saved);
```

`PanelId::named("stats")` is an FNV-1a hash of the name — stable across runs
and compiler versions. Unknown ids are skipped, duplicate ids are taken once,
empty groups/splits collapse, NaN ratios and bad window geometry are
normalized.

Floating-window snapshots keep the **requested** position and size. A temporary
viewport shrink or collapsed title bar does not overwrite this geometry.
`layout_changed()` reports completion of a primary move/resize gesture;
the final pointer movement in its release frame is already in `layout()`.
Drawing and drop targets use the visible rectangle separately. Floating dock
groups keep a frameless, zero-margin body for their tab strip.

## Configuration

`DockConfig` (all numbers are sanitized every frame — NaN/∞ fall back to
defaults, negatives to zero):

| Field | Default | Meaning |
|---|---|---|
| `docking_enabled` | `false` | global docking flag |
| `resizable_splits` | `true` | splitters can be dragged (also without docking) |
| `splitter_width` | `4` | splitter thickness, px (grab zone ≥ 6 px) |
| `min_group_size` | `80×60` | a splitter never shrinks a group below this while there is room |
| `tear_off_distance` | `18` | how far the pointer must leave the strip before a tab tears off |
| `drop_target_size` | `30` | drop target button size |
| `edge_drop_fraction` / `group_drop_fraction` | `0.25` / `0.5` | share of the new part when splitting at the area edge / next to a group |
| `float_size` | `360×260` | size of a new floating window |
| `maximize_on_double_click` | `true` | double click on a docked tab maximizes its group |
| `defer_close` | `false` | emit `CloseRequested` instead of removing |
| `context_menu` | `true` | tab context menu (float / dock back / maximize / close) |
| `tabs` | `TabControlConfig::default()` | strip settings (`defer_close` is always on; `drag_reorder` is forced on while docking is enabled) |
| `labels` | Russian | menu items, splitter AccessKit label, empty-dock text |

## Features

| Feature | Enables |
|---|---|
| `serde` | `Serialize`/`Deserialize` for `DockLayout`, `LayoutNode`, `GroupLayout`, `FloatingLayout`, `PanelId`, `SplitAxis` (missing fields default) |

## Demo

```bash
cargo run -p egui-dock-lite --example dock-demo --release
```

IDE-like layout, "Docking" toggle (off by default), splitter-resize toggle,
save / restore layout, reopen closed panels, dark / light theme; the "Info"
panel denies docking and closing.

## Reliability and layout limits

Use `try_from_layout` / `try_apply_layout` to handle `LayoutError` explicitly.
The default restore budget is 128 levels, 4096 nodes and 100,000 panel
occurrences. Invalid `apply_layout` leaves existing owners unchanged;
invalid `from_layout` returns an empty dock. Bound raw serialized input before
deserialization. The factory must return the requested unique `PanelId`.

`try_split` returns rejected panels; legacy `split` consumes its input on
failure. Call `forget_ui_state(ui, salt)` before permanently disposing a dock
in the same UI namespace. Hidden docks should keep their state.
Programmatic removal retires floating-window state at the next `dock_area`.
Changing the active tab sets `layout_changed`, because it is part of the snapshot.

Implementation decisions and QA scope:
[modernization](docs/MODERNIZATION-2026-10-08.md).

## Tests

```bash
cargo test -p egui-dock-lite --all-features
```

Headless (`egui-test-rig`): disabled mode ignores drags, tab drag between
groups and onto a strip, split via compass and area-edge drop, float out and
re-dock by dragging the window title, context menu float / dock back,
splitter minimum sizes, NaN-safe config and layout, per-panel deny,
close / `defer_close`, maximize, frame-to-frame stability,
`apply_layout`, AccessKit roles, serde round-trip.
