# egui-docking

IDE-style (Visual Studio-like) panel docking for **egui 0.38**, built
from workspace components: tab groups are [`egui-tabs`](../egui-tabs/) strips,
floating windows are [`egui-window`](../egui-window/) windows.

## Quality

Input, persistence, lifecycle and ownership contracts are covered by headless
regression tests in `tests/` (history in `CHANGELOG.md`). Native DPI, IME,
touch, screen readers and multiple viewports are not certified by these tests.

Floating windows retain their requested layout when the viewport temporarily
shrinks. Resize completion and cancellation emit one layout change event.
With `defer_close`, closing is a request to the application: rejecting it keeps
the window's geometry and collapsed state. Permanent UI removal frees the
window-owned state; partial transfers keep the remaining group's state.
The dock is event-driven: it requests no repaints while idle (also during a
stationary drag).

- **Layout tree** — `DockState<T>`: binary splits (horizontal / vertical, with
  ratios) whose leaves are tab groups, plus floating windows that each hold a
  tab group.
- **Docking is off by default.** With `DockConfig::docking_enabled = false`
  the dock renders a fixed layout: splits and tabs, switching / closing /
  reordering tabs inside their own strip and resizing splitters still work,
  but panels cannot be dragged between groups, split, floated or re-docked.
  A panel can additionally deny docking for itself:
  `DockPanel::allow_dock(false)`, `allow_float(false)`, `allow_close(false)`.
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
  - resize splitters with minimum group sizes (double click on a splitter
    resets it to 50 %, still honouring the minimum sizes);
  - maximize a group (double click on a tab with the opt-in
    `maximize_on_double_click`, or the menu).
- **Layout persistence** — `DockState::layout() -> DockLayout` with stable
  `PanelId`s, a format `version`, the collapsed state and "dock back" home of
  floating windows, and their stacking order. Four restore functions:
  `from_layout[_with]` (build a dock from panels you create by id) and
  `apply_layout[_with]` (rearrange existing panels). `serde` feature for
  (de)serialization; 0.1 snapshots still load. Panel data (`T`) is not
  serialized — you recreate panels by id.
- **Typed errors** — every programmatic operation returns `Result`:
  `DockError` (what went wrong) or `Rejected<T>` (the error **and** the
  panels you passed, so owners are never lost).
- **Custom tab menu items** — implement `DockViewer` and call
  `dock_area_with` to add your own items to the tab context menu.
- **Theming** — every color is in `DockTheme` (splitter states, the dimming of unfocused groups' tab accent,
  drop preview, drop target buttons, empty-dock text, the tab context-menu skin `overlay`) plus nested
  `TabTheme` / `WindowTheme`. The workspace palette maps onto it through
  `egui_theme_kit::widgets::dock_theme(&palette)` (feature `dock`).
- **Accessibility** — AccessKit roles: `TabList`/`Tab` (strips), `TabPanel`
  (active panel body), `Splitter`, `Window` (floating windows), `Group` (the
  dock area). Opt-in
  keyboard-resizable splitters (`DockConfig::keyboard_splitters`).

## Usage

```rust,no_run
use egui_docking::{dock_area, DockConfig, DockPanel, DockState, DockTheme, DropZone};
use egui_tabs::TabItem;

struct View { title: String }
impl TabItem for View {
    fn title(&self) -> &str { &self.title }
}

let view = |t: &str| View { title: t.to_owned() };
let mut dock = DockState::new([DockPanel::new("timeline", view("Timeline"))]);
let root = dock.root_group().unwrap();
dock.split(root, DropZone::Right, 0.3, [DockPanel::new("stats", view("Stats"))]).expect("split");
dock.split(root, DropZone::Bottom, 0.3, [
    // Pinned in place even when docking is on, and cannot be closed.
    DockPanel::new("info", view("Info")).allow_dock(false).allow_close(false),
]).expect("split");

// Docking must be enabled explicitly (same as `DockConfig::docking()`).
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

### Events

`dock_area` returns `DockEvents` for the frame: `events()` lists every
`DockEvent` in order; helpers `closed()`, `close_requested()`, `activated()`
(the last one), `layout_changed()` and `is_dragging()` (a panel or window is
being dragged over drop targets). `DockEvent` is `#[non_exhaustive]`:

| Event | When |
|---|---|
| `Activated(PanelId)` | the user activated a tab (click, keyboard, menu) |
| `Closed(PanelId)` | a panel was closed and removed |
| `CloseRequested(PanelId)` | close with `defer_close`: the panel stays, remove it yourself |
| `Moved(PanelId)` | moved to another group or a new split |
| `Floated(PanelId)` | moved out into a floating window |
| `Docked(PanelId)` | returned from a floating window into the tree |
| `MaximizeToggled(Option<GroupId>)` | the maximized group changed (`None` = restored) |
| `AddRequested(GroupId)` | `+` button or double click on empty strip space (`tabs.show_add_button` / `add_on_double_click`) |
| `FocusChanged(Option<PanelId>)` | the focused panel changed during the frame (last event, at most one; not a layout change) |

### Custom context-menu items

`dock_area` takes a closure. To also extend the tab context menu implement
`DockViewer` and use `dock_area_with`. The menu is shown by
`DockConfig::context_menu` (off by default; without it the viewer's items are not shown either); `context_menu` is called only while the menu of
that tab is open. Your items come first, followed by a separator (only if you
added something) and the built-in items. `panel` is mutable; call `ui.close()`
to close the menu after your item, or return a `TabMenuAction` to request a
built-in action (it is subject to the same rules as the built-in item:
docking enabled, `closable`, ...).

```rust,no_run
# use egui_docking::{DockConfig, DockPanel, DockState, DockTheme};
use egui_docking::{dock_area_with, DockViewer, PanelCtx, TabMenuAction};
# use egui_tabs::TabItem;
#
# struct View { title: String }
# impl TabItem for View { fn title(&self) -> &str { &self.title } }
# impl View { fn reset(&mut self) { self.title.clear(); } }

struct Viewer;
impl DockViewer<View> for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, view: &mut View, _ctx: &PanelCtx) {
        ui.label(&view.title);
    }
    fn context_menu(&mut self, ui: &mut egui::Ui, view: &mut View, _ctx: &PanelCtx)
        -> Option<TabMenuAction>
    {
        if ui.button("Reset").clicked() {
            view.reset();
            ui.close();
        }
        None // or Some(TabMenuAction::Close) to request a built-in action
    }
}

# fn frame(ui: &mut egui::Ui, dock: &mut DockState<View>) {
# let (config, theme) = (DockConfig::default(), DockTheme::default());
let events = dock_area_with(ui, "main-dock", dock, &config, &theme, &mut Viewer);
# let _ = events;
# }
# let _ = (frame, DockPanel::new("x", View { title: String::new() }));
```

### Keyboard

Tab strips take keyboard focus with `Tab` (a mouse click does not take it).
The strip that holds the keyboard focus always handles its keys (arrows,
`Home` / `End`, `Ctrl+W`, ...) and the dock's focused group follows it. With
`DockConfig::tabs.keyboard_shortcuts = true` the global shortcuts go to exactly
one group: the one clicked this frame, else the group whose strip has keyboard
focus, else the focused group, else the root. Text editing is never
interrupted.

Known edge case: when egui is configured to surrender focus on clicks
(`SurrenderFocusOn::Clicks`), `Ctrl+W` in the frame where another group's body
was clicked may still go to the previously focused strip (egui releases its
keyboard focus a frame later). Keyboard-only use and the default configuration
are not affected.

### Keyboard-resizable splitters (opt-in)

`DockConfig::keyboard_splitters = true` (default `false`) makes every splitter
a Tab stop. With the focus on a splitter:

| Key | Effect |
|---|---|
| `←` / `→` (vertical divider) or `↑` / `↓` (horizontal divider) | move by 10 px |
| `Shift` + the same arrows | move by 1 px |
| `Home` / `End` | to the minimum / maximum (honouring `min_group_size`) |

Each change of the ratio sets `layout_changed()` once (`Home` and `End` in
the same frame: `End` wins). The splitter's AccessKit node
(`Role::Splitter`) carries the ratio as a numeric value (0 – 100 %) and
supports `Increment` / `Decrement` (10 px) and `SetValue` (percent, clamped by
the minimum sizes), like `egui::Slider`. It needs `resizable_splits`. With the flag off the splitter is
not focusable at all and nothing else changes. No repaints are requested while
idle.

### Programmatic API

Independent of `docking_enabled` and the panel flags — these are the
application's own decisions. Programmatic operations never emit `DockEvent`s
(events come from user actions in `dock_area`), with one exception: when
`set_active` / `dock_panel_back` targets a group hidden behind another
maximized one, the layout is restored and the next frame reports
`MaximizeToggled(None)`. On failure the dock is left
unchanged.

| Operation | Returns |
|---|---|
| `split(group, zone, fraction, panels)` | `Result<GroupId, Rejected<T>>` |
| `add_to_group(group, panel)` | `Result<(), Rejected<T>>` |
| `push(panel)` / `new(panels)` | `GroupId` / `Self` (infallible) |
| `add_floating(panels, rect)` | `Result<GroupId, DockError>` |
| `move_panel(panel, target)` | `Result<(), DockError>` |
| `float_panel(panel, rect)` | `Result<GroupId, DockError>` (the new window) |
| `dock_floating(window, target)` | `Result<(), DockError>` |
| `dock_panel_back(panel)` | `Result<(), DockError>` |
| `set_active(panel)` | `Result<(), DockError>` (idempotent) |
| `set_maximized(Option<group>)` | `Result<(), DockError>` |
| `toggle_maximize(group)` | `Result<bool, DockError>` (new maximized state) |
| `remove_panel(panel)` | `Option<DockPanel<T>>` (take semantics) |

Queries: `panel` / `panel_mut` / `panels`, `group_of`, `active_panel`,
`focused_panel`, `root_group`, `is_floating`, `group_rect` / `strip_rect` /
`splitter_rects` (last frame), and the allocation-free iterators
`docked_groups()`, `floating_groups()` and `group_panels(group)`. Also:
`focused_group`, `maximized`, `area_rect` (last frame), `panel_count`,
`contains`, `is_empty`, `is_dragging`; per panel `can_dock` / `can_float` /
`can_close` and `set_allow_dock` / `set_allow_float` / `set_allow_close`.
The `targets` module exposes the drop-target geometry (`compass`,
`edge_buttons`) the dock uses for drawing and hit-testing.

#### Errors

`DockError` is `#[non_exhaustive]` (`Copy`, `Eq`, `Hash`, `Display`,
`std::error::Error`):

| Variant | When |
|---|---|
| `UnknownPanel(PanelId)` | no such panel |
| `UnknownGroup(GroupId)` | no such group (also as a target) |
| `NotDocked(GroupId)` | the operation needs a tree group, got a floating window (split, maximize) |
| `NotFloating(GroupId)` | the operation needs a floating window, got a tree group (`dock_floating`, `dock_panel_back`) |
| `InvalidTarget` | `Center` for a split, moving into the own group / window, `Float` as a dock-back target, window onto itself |
| `EmptyPanels` | an empty set where at least one panel is required |
| `SplitBudget` | the split would exceed the tree budget (128 levels / 4096 nodes) |

`Rejected<T>` carries the `DockError` plus **every panel you passed**:
`error()`, `panels()`, `into_panels()`, `into_parts()`; `Error::source()` is
the `DockError`. Nothing is dropped on failure and `T` needs no bounds.

```rust,no_run
# use egui_docking::{DockError, DockPanel, DockState, DropZone};
# use egui_tabs::TabItem;
# struct View;
# impl TabItem for View { fn title(&self) -> &str { "v" } }
# let mut dock = DockState::new([DockPanel::new("a", View)]);
# let root = dock.root_group().unwrap();
match dock.split(root, DropZone::Right, 0.3, [DockPanel::new("b", View)]) {
    Ok(new_group) => { let _ = new_group; }
    Err(rejected) => {
        // The panel is handed back, e.g. to retry elsewhere.
        let _reason: DockError = rejected.error();
        let panels = rejected.into_panels();
        let _ = panels;
    }
}
```

### Restoring a layout

```rust,no_run
# use egui_docking::{DockLayout, DockPanel, DockState, PanelId};
# use egui_tabs::TabItem;
# struct View(&'static str);
# impl TabItem for View { fn title(&self) -> &str { self.0 } }
# fn make_panel(id: PanelId) -> Option<DockPanel<View>> { Some(DockPanel::new(id, View("restored"))) }
# let mut dock = DockState::new([DockPanel::new("a", View("a"))]);
let saved: DockLayout = dock.layout(); // with feature "serde": serde_json::from_str(&text)?
// Build a dock; `None` from the factory = the panel no longer exists (skipped).
let restored = DockState::from_layout(&saved, make_panel).expect("layout within limits");
// or rearrange the existing panels in place (state untouched on error):
dock.apply_layout(&saved).expect("layout within limits");
# let _ = restored;
```

| Function | Purpose |
|---|---|
| `DockState::from_layout(&layout, make)` | new dock, default limits -> `Result<Self, RestoreError<T>>` |
| `DockState::from_layout_with(&layout, limits, make)` | same with your `LayoutLimits` |
| `dock.apply_layout(&layout)` | rearrange existing panels -> `Result<(), LayoutError>` |
| `dock.apply_layout_with(&layout, limits)` | same with your `LayoutLimits` |

`PanelId::named("stats")` is an FNV-1a hash of the name — stable across runs
and compiler versions. Unknown ids are skipped, duplicate ids are taken once,
empty groups/splits collapse, NaN ratios and bad window geometry are
normalized.

`LayoutLimits` and `LayoutError` are `#[non_exhaustive]` (construct limits with
`default()` / `new()` and the setters). `from_layout[_with]` is two-phase (the
factory runs for every id first, the tree is built afterwards). If the factory
returns a panel whose id differs from the requested one it fails with
`LayoutError::FactoryIdMismatch` (no duplicate `PanelId` can appear) and
returns `Err(RestoreError<T>)`: `error()` is the cause, `into_panels()` hands
back **every panel the factory made** (including the mismatched one) so nothing
is dropped. A version or budget error happens before the first factory call.

#### Snapshot format and versions

`DockLayout`, `GroupLayout`, `FloatingLayout` and `LayoutNode` are
`#[non_exhaustive]`; build them in code with
`DockLayout::new(root, floating).with_maximized(panel)`,
`LayoutNode::split(axis, ratio, a, b)`, `GroupLayout::new(panels).with_active(id)`
and `FloatingLayout::new(rect, group).with_collapsed(true).with_home(anchor)`
(layout setters are `with_*`; the fields stay public).

Only format `2` (`DockLayout::VERSION`) is supported: `version`, `root`,
`floating` (group, geometry, `collapsed`, `home`; saved back-to-front) and
`maximized`. `version` is required; optional fields default when absent. Any
version other than `DockLayout::VERSION` (including `1` and `0`) is rejected
with `LayoutError::UnsupportedVersion(v)` by every restore function.
`layout.validate(limits)` runs the same version and budget check without
restoring.

* `collapsed` restores the collapsed state of the floating window.
* `home` is an *anchor panel* that lived in the group the window was floated
  from. After a restore "dock back" goes to the **current** group of that
  anchor panel; if it is gone, to the first group (the documented fallback).
* Floating windows are saved from back to front (the egui layer order of the
  last frame; in storage order before the first frame) and restored in that
  order, raising them one per frame so the stacking matches. Raising a window
  is a layout change (`layout_changed()`), like collapsing it; egui applies a
  raise at the end of a pass, so the dock asks for exactly one extra frame
  after a raise (no repaint loop, nothing while idle).

Floating-window snapshots keep the **requested** position and size. A temporary
viewport shrink or collapsed title bar does not overwrite this geometry.
`layout_changed()` reports completion of a primary move/resize gesture;
the final pointer movement in its release frame is already in `layout()`.
Drawing and drop targets use the visible rectangle separately. Drop targets
(edge buttons, compass, previews) exist only in the part of the dock that is
visible: the dock area intersected with the clip rectangle of the `Ui` (a dock
inside a `ScrollArea` cannot receive a drop into the invisible part). A single
tab dragged out of a floating window has no target under its own window; a
whole-window drag still passes through its own window. Floating dock
groups keep a frameless, zero-margin body for their tab strip.

## Migration: overlay skin

`DockTheme::overlay: egui_mods_core::overlay::OverlaySkin` is a required field (the tab
context-menu skin). Fill it from a palette with `egui_theme_kit::widgets::dock_theme(&palette)`
(feature `dock` enables `overlay`), or with `OverlaySkin::from_style(ctx.style().as_ref())` /
`OverlaySkin::dark()` / `light()`; a `DockTheme { .. }` literal without
`..DockTheme::dark()` must add it.

## Configuration

`DockConfig` (all numbers are sanitized every frame — NaN/∞ fall back to
defaults, negatives to zero). `DockConfig`, `DockLabels` and `DockTheme` keep
public fields and are **not** `#[non_exhaustive]`: use struct-update syntax
(`DockConfig { docking_enabled: true, ..Default::default() }`). New fields will
only ever be added with a default that keeps the old behaviour.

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
| `maximize_on_double_click` | `false` | double click on a docked tab maximizes its group |
| `defer_close` | `false` | emit `CloseRequested` instead of removing |
| `context_menu` | `false` | tab context menu (float / dock back / maximize / close) |
| `keyboard_splitters` | `false` | splitters are Tab stops and move with the arrow keys, `Home` / `End` |
| `tabs` | `TabControlConfig::default()` | strip settings (`defer_close` is always on; `drag_reorder` is on by default and forced on while docking is enabled) |
| `labels` | Russian (`DockLabels::english()` is ready) | menu items, splitter AccessKit label, empty-dock text |

## Features

| Feature | Enables |
|---|---|
| `serde` | `Serialize`/`Deserialize` for `DockLayout`, `LayoutNode`, `GroupLayout`, `FloatingLayout`, `PanelId`, `SplitAxis` (missing fields default; a missing `version` means 1) |

## Demo

```bash
cargo run -p egui-docking --example dock-demo --release
```

IDE-like layout, "Docking" toggle (off by default), splitter-resize and
keyboard-splitter toggles, save / restore layout, reopen closed panels, dark /
light theme; the "Info" panel denies docking and closing.

## Reliability and layout limits

Use the `Result` of `from_layout[_with]` / `apply_layout[_with]` to handle
`LayoutError` explicitly. The default restore budget is 128 levels, 4096 nodes
and 100,000 panel occurrences. A rejected `apply_layout` leaves existing owners
unchanged; a rejected `from_layout` hands the factory's panels back. Bound raw
serialized input before deserialization. The factory must return the requested
unique `PanelId` (otherwise `FactoryIdMismatch`).

Call `dock.forget_ui_state(ui, salt)` (same `Ui` and `id_salt` as
`dock_area`) before permanently disposing a dock in the same UI namespace. Hidden docks should keep their state. Programmatic removal
retires floating-window state at the next `dock_area`. Changing the active tab,
collapsing a window or raising it sets `layout_changed`, because they are part
of the snapshot.

Changes from 0.1 (`egui-dock-lite`): see the 0.2.0 section of `CHANGELOG.md`.

## Tests

```bash
cargo test -p egui-docking --all-features
```

Headless (`egui-test-rig`), `tests/dock.rs`: disabled mode ignores drags, tab
drag between groups and onto a strip, split via compass and area-edge drop,
float out and re-dock by dragging the window title, context menu float / dock
back, splitter minimum sizes and double-click reset, NaN-safe config and
layout, per-panel deny, close / `defer_close`, maximize, frame-to-frame
stability, `apply_layout`, AccessKit roles, serde round-trip, keyboard focus
in the second / floating strip, drop targets under a clip rectangle, single
tab dragged over its own window, custom `DockViewer` menu items, restore
limits and factory id mismatch.

- `tests/api.rs` — every `DockError` path, `Rejected`, no-op successes, query
  iterators, snapshot versions (v1 JSON), collapsed / home / stacking order.
- `tests/keyboard_splitters.rs` — Tab focus, arrows, `Shift`, `Home` / `End`,
  minima, vertical splits, AccessKit value, off by default.

- `tests/ownership.rs` — a `Drop`-counting panel type: no operation drops a
  panel except an explicitly removed / closed one; `PanelId`s stay unique.
- `tests/idle_cost.rs` — idle and stationary-drag frames request no repaint
  and report nothing (plus an ignored CPU probe).
- `tests/window_contract.rs` — floating window geometry and lifecycle.
- `tests/splitter.rs` — the standalone `splitter` (below): drag, commit and
  cancel, clamping, keyboard and AccessKit.

### Standalone splitter for fixed layouts

`splitter` works without a `DockState`, tab strips or floating windows. Sizes
are **logical egui pixels (points)**; they remain pixel anchors when the window
resizes. The application owns both panel rectangles and persists the size.
`SplitterConfig::resizable` and `keyboard_splitters` are opt-in, both off by
default. `SplitAxis::Horizontal` changes width; `Vertical` changes height.

```rust
# fn fixed_layout(ui: &mut egui::Ui, column_width: &mut f32) {
use egui_docking::{splitter, SplitAxis, SplitterConfig, DockTheme};
let area = ui.available_rect_before_wrap();
let gap = 8.0;
let config = SplitterConfig {
    min: 140.0, // left panel minimum
    max: (area.width() - gap - 200.0).max(0.0), // right panel minimum
    default_size: 240.0,
    resizable: true,
    keyboard_splitters: true,
    ..Default::default()
};
let bar = egui::Rect::from_center_size(
    egui::pos2(area.left() + *column_width + gap * 0.5, area.center().y),
    egui::vec2(gap, area.height()),
);
let out = splitter(ui, ui.id().with("main-column"), SplitAxis::Horizontal,
    column_width, bar, &config, &DockTheme::dark());
if out.committed {
    // Persist *column_width here.
}
// Build both panel rectangles using the UPDATED *column_width.
// Leave the gap free of child widgets and clip each panel to its own rectangle.
# }
```

Call the splitter before drawing adjacent panels, so a release coordinate is
applied before their layout in the same frame. `bar` describes the incoming
size; the painted line shifts to the updated position. Use unique stable IDs.
Each instance has its own `min`, `max`, double-click `default_size`, visible
`width` / `active_width` and independent `splitter_hit` grab width. If the
container is too small (`max < min`), `max` wins. NaN/infinite/negative config
values are sanitized. A caller can derive a ratio as `size / available_extent`;
the widget itself stores and reports pixel sizes.

`changed` reports per-frame size changes, including clamping. `committed` fires
once when a changed Primary drag ends (also on Escape, focus loss, disabled
input or modal blocking), or on an effective keyboard/AccessKit/reset change.
Cancellation preserves the last applied size and does not resume a held drag.
A Secondary release cannot finish a Primary gesture. Double-click restores the
bounded default. Keyboard mode adds a Tab stop, arrows (10 px), Shift+arrows
(1 px), Home/End, and an AccessKit `Role::Splitter` with values/actions in px.
Idle, including keyboard focus and stationary hover, requests no repaint.

Colors come from `DockTheme::{splitter, splitter_hover, splitter_active}`.
`egui_theme_kit::widgets::splitter_colors` provides these palette colors even
without the theme-kit `dock` feature.

Try `cargo run -p egui-docking --example fixed_splitter` for a two-axis fixed
Segments / Functions / Listing layout. `--light`, `--seconds 10` and
`--capture frame.ppm` support reproducible native validation.
