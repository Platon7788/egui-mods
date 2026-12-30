# egui-radial

Circular and honeycomb panels for [egui](https://github.com/emilk/egui): a ring
of round nodes around a hub, a HUD that floats over a live world without
stealing its input, a popup palette at the pointer.

Stages 1 to 4 deliver **`Orbit`** (the ring layout), the honeycomb views
**`HexOrbit`** and **`HexField`**, the **`Fan`** (faceted cells fanned out
of a corner hub) and the **`Wheel`** (an octagonal pie menu with a swipe
gesture), all with the same four placements and the same engine, model, input
and accessibility code:

| Stage | View | State |
|-------|------|-------|
| 1 | `Orbit` (ring of nodes around a hub) | done |
| 2 | `HexOrbit` / `HexField` (honeycomb ring and pannable field) | done |
| 3 | `Fan` (faceted cells fanned out of a corner hub) | done: built, accepted in a real window and reviewed; the `Arrangement` trait is public (see [Arrangement extension](#arrangement-extension)) |
| 4 | `Wheel` (octagonal pie menu with a swipe gesture) | built, idle / pass-through tables, stress, profile and review done (see [Wheel view](#wheel-view-wheel)); accepted in a real window (dark and light theme, filter, small window, HUD) and compared with the v7 mock-up, including the underlay (plate) |

Open work (details in [Known limits](#known-limits) and `docs/NEXT.md`): touch
is only tested headless (not claimed), real Windows 125 / 150 % scaling, Narrator,
a few visual notes (see the `Wheel` list in Known limits) and the fan items from
stage 3.

The crate is self-contained: it depends only on `egui`, `egui-mods-core` and
`smallvec`. It is **independent of `egui-nav`** (no dependency in either
direction, no feature link) - use both side by side. The theme bridge lives in
`egui-theme-kit` behind its `radial` feature. Optional `serde` feature:
`serde = ["dep:serde", "egui/serde"]` (makes `RadialState` and its parts
serializable).

Specification: `docs/superpowers/specs/2026-11-01-egui-radial-design.md`.
Integration recipes for application scenarios (in Russian):
`docs/RADIAL-INTEGRATION.md`.

## Quick start

Every placement takes a `Radial` model that you build **each frame** from your
own data, and a `RadialState` that **you own** (selection, open node, page,
collapsed flag, HUD placement). The panel returns a `RadialOutput` whose
`events` you handle.

```rust
use egui_radial::{Node, Orbit, Radial, RadialEvent, RadialState};

#[derive(Clone)]
enum Act { Overview, Map }

# fn f(ui: &mut egui::Ui, state: &mut RadialState) {
let radial = Radial::new()
    .node(Node::new("Overview", Act::Overview).id("overview"))
    .node(Node::new("Map", Act::Map).id("map"));

let out = Orbit::new("nav").capacity(8).show(ui, &radial, state);
for event in out.events {
    match event {
        RadialEvent::Action(Act::Overview) => { /* switch view */ }
        RadialEvent::Action(Act::Map) => {}
        _ => {} // RadialEvent is #[non_exhaustive]
    }
}
# }
```

### `show` - in the layout flow

Allocates a square (by `Size` and `align`) in the available area of the `Ui`.
Use it for a tab body, a side column, a dock panel (scenarios U1, U2, U7).

```rust
use egui_radial::{Labels, Node, Orbit, Radial, RadialState, Selection, Size};

# fn f(ui: &mut egui::Ui, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("One", 1).id("one"));
let out = Orbit::new(("tab_nav", 3)) // salt; instance Id = ui.scope_id().with_salt(..)
    .size(Size::Fit { min: 160.0, max: 480.0 })
    .selection(Selection::Persistent)
    .labels(Labels::Auto)
    .show(ui, &radial, state);
# let _ = out;
# }
```

### `show_in` - over a rectangle, allocating nothing

Draws and registers the nodes in `rect` of the same `Ui`, but does **not**
allocate or move the cursor. Use it over your own content in the same layer
(a radar inside a dock panel).

`show` and `show_in` panels lying entirely outside their `Ui`'s clip rect (a
scrolled `ScrollArea`) draw nothing: the engine, shortcuts, keyboard focus
(the hub stays a Tab stop) and the AccessKit tree work as for a visible panel,
only painting is skipped, and without AccessKit only the hub is registered.
Live values and the selection comet that changed while hidden are shown at
their final value when the panel scrolls back in, like on a first show. 50
`show_in` panels with 49 scrolled out cost ~11x one visible panel (`Orbit`;
`Wheel` ~14x) instead of ~54x.

```rust
use egui_radial::{Node, Orbit, Radial, RadialState, Size};

# fn f(ui: &mut egui::Ui, rect: egui::Rect, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("One", 1).id("one"));
let out = Orbit::new("overlay")
    .size(Size::Fixed(320.0))
    .show_in(ui, rect, &radial, state);
# let _ = out;
# }
```

### `show_hud` - a permanent panel above the world

Lives in its own layer, allocates no space, moves with the pointer when
`movable(true)`, and lets clicks, drags and the wheel pass through its empty
space. The `Id` you pass is the instance id **and** the egui layer id
(`LayerId::new(order, hud_id)`, so a layer transform can be set before the first
show). egui 0.38 never frees a layer once used: every distinct `hud_id` keeps an
`Areas` entry for the life of the context and makes every later pass a little
slower (measured headless: one HUD frame 95 us after 0 other ids, 134 us after
1 000, 1.7 ms after 10 000). So give each **slot** where a HUD can be visible a
constant id (one per simultaneously visible panel, e.g. per dock pane), keep
the per-session `RadialState` yourself and pass the session (tab, document) as
`.session(key)`: when the key changes, the crate resets the slot's transient
state by itself (see [Tabs and documents](#tabs-and-documents)). A debug build
logs one `log::warn!` per viewport once it holds more than 256 egui layers. The
same applies to `show_popup` (its layer id is the instance id).

```rust
use egui_radial::{Focus, Host, Node, Orbit, Pinning, Radial, RadialState, Selection};

# fn f(ctx: &egui::Context, radar: egui::Rect, session_id: u64, state: &mut RadialState) {
// One constant id per HUD slot, not per session; the session is the key.
let hud_id = egui::Id::unique("autobattle");
let radial: Radial<'_, u8> = Radial::new()
    .node(Node::toggle("Auto", true).id("auto"))
    .node(Node::gauge("Target", 0.4).id("target"));

let out = Orbit::new("autobattle")
    .selection(Selection::None)
    .focus(Focus::Off) // the default of show_hud; shown for clarity
    .movable(true)
    .host(Host::Rect(radar)) // given every frame, before show_hud
    .pinning(Pinning::snap())
    .session(session_id) // `state` is this session's
    .show_hud(ctx, hud_id, &radial, state);

if out.pointer_over {
    // the pointer is over a node or hub: the world must not react to it
}
# }
```

### `show_popup` - a palette at a point

Call it **every frame**; `open` drives the open/close animation. A closed popup
that finished animating draws nothing, holds no layer and requests no frames.
`RadialEvent::Closed` is a *request*: the app answers by passing `open = false`.

```rust
use egui_radial::{Node, Orbit, Radial, RadialEvent, RadialState, Selection};

# fn f(ctx: &egui::Context, open: &mut bool, at: egui::Pos2, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Go", 1).id("go"));
let out = Orbit::new("palette")
    .selection(Selection::Momentary)
    .show_popup(ctx, at, *open, &radial, state);
for event in &out.events {
    if matches!(event, RadialEvent::Closed) {
        *open = false;
    }
}
# }
```

| Method | Allocates space | Layer | Closes | Focus default | For |
|--------|-----------------|-------|--------|---------------|-----|
| `show(ui, ..)` | yes, a square | the `Ui` layer | no | `Tab` | tab, nav column, dock panel |
| `show_in(ui, rect, ..)` | **no** | the `Ui` layer | no | `Tab` | overlay in the same layer |
| `show_hud(ctx, hud_id, ..)` | **no** | own layer | no (permanent) | `Off` | game HUD, quick actions |
| `show_popup(ctx, anchor, open, ..)` | **no** | own layer, above HUDs | Esc, outside click, action; window focus loss with `on_focus_loss` | `Manual` | palette at the pointer |

**Window focus loss** (Alt+Tab, a click into another window) is set by the core
builder `on_focus_loss(FocusLoss)`: `KeepOpen` (default, the popup stays open),
`CloseMidGesture` (close only when focus is lost in the middle of a `Wheel`
press-swipe-release gesture; a wheel opened by a click and the popups of the
other views stay open) or `Close` (close always, like a Windows context menu).
Closing is a `RadialEvent::Closed` and **never** fires a command; an in-flight
wheel gesture and a `hold_to_confirm` hold are cancelled with every value. It
reacts to the transition "focused -> not focused" while the popup is open, so a
popup opened in an unfocused window is not closed at once. `show`, `show_in` and
`show_hud` have nothing to close: the gesture is cancelled, nothing else changes.

## Tabs and documents

An app with many tabs or documents (say 100 tabs with one or two radial
controls each, created and closed all day) has two different things that a
naive design folds into one `Id`:

- **The place on screen.** A HUD or popup is an egui layer
  (`LayerId::new(order, id)`), and egui 0.38 never frees a layer. The place is
  the *role* of the control in a visible slot: "the wheel of the editor pane",
  "the HUD of the radar". Only the visible tab draws it, so it needs **one
  constant id per role and visible slot**, not one per tab.
- **The data of a tab.** Selection, open node, page, collapsed flag, HUD
  position and pinning, field offset and slots are `RadialState`, owned by the
  app: keep one per tab, next to the tab's other data (and the popup's `open`
  flag, which is yours too).

The crate's **transient** state of a place (hover, focus ring, an in-flight
press, drag, `hold_to_confirm` or wheel gesture, the hot wheel sector, the open
or closing popup, animations, the HUD drag grab) belongs to whatever the place
showed last. `.session(key)` (a core builder of every view; `key` is anything
`Hash + Debug`, like the salt of `new(..)`: the tab's `u64`, an `Id`, a path,
a `(document, pane)` tuple) tells the crate which tab the place shows now:

```rust
use egui_radial::{Host, Node, Orbit, Radial, RadialEvent, RadialState, Wheel};

struct Tab {
    id: u64,
    hud: RadialState,
    wheel: RadialState,
    wheel_open: bool,
    wheel_at: egui::Pos2,
}

# fn f(ctx: &egui::Context, body: egui::Rect, tab: &mut Tab) {
let hud_model: Radial<'_, u8> = Radial::new().node(Node::new("Grid", 1).id("grid"));
let wheel_model: Radial<'_, u8> = Radial::new().node(Node::new("Export", 2).id("export"));

// The place: constant ids per role. The tab: its key and its states.
let out = Orbit::new("editor.hud")
    .host(Host::Rect(body))
    .session(tab.id)
    .show_hud(ctx, egui::Id::unique("editor.hud"), &hud_model, &mut tab.hud);
# let _ = out;
let out = Wheel::new("editor.wheel")
    .session(tab.id)
    .show_popup(ctx, tab.wheel_at, tab.wheel_open, &wheel_model, &mut tab.wheel);
if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
    tab.wheel_open = false;
}
# }
```

When the key of the same place changes between two shows, the transient state
is reset **before** the engine runs, silently: no `Closed`, no
`HoldCancelled`, no action, nothing fires. The new tab is drawn in its resting
pose at once (its open chips stand still instead of flying out again; an open
popup of the new tab - its `open` is `true` - is shown open without the
opening animation and without grabbing keyboard focus; a closed one draws
nothing even if the old tab's popup was open or still closing). The switch
frame requests no repaint of its own. The ids of the panel's widgets depend on
the key (`RadialOutput::widgets`): egui's keyboard focus, press capture and drag
stay with the old tab's widgets, which are gone (focus on the old hub is
released in the switch frame), so a press started in tab A and released in tab
B is not a click in B, and a hold or gesture of A never completes in B. Text
layout caches are kept (they are keyed by content). The first show of a place,
shows without `.session`, and shows with the same key behave exactly as
before; the cost is one read of the instance record per show, no allocation.

What `.session` changes in numbers (`tests/stress.rs`, 6 000 steps of 100-150
tabs, about 675 created and closed, 1 923 switches, a wheel popup, a fan HUD and
an inline orbit per tab): with constant role ids and `.session(tab.id)` the
window holds 3 egui layers and 3 instance records from the first frame to the
last; with a fresh id per tab (the anti-pattern) it reached 521 layers and 656
instance records after 3 000 steps, and a frame keeps getting slower with every
layer (95 us -> 1.5 ms per frame at 0 -> 10 000 layers headless, see
`docs/RADIAL-PERF.md` section 15).

**Closing a tab** frees nothing and needs nothing: the place is shared, the
tab's `RadialState` goes away with the tab. `Orbit::forget(ctx, id)` (the same
function on every view, for any view's instance) is for a *place* that
disappears (a removed pane, a closed dock window): it drops every crate-side
record of the instance at once (engine and input memory with its text cache,
the HUD and popup memory; the registry entry goes on the next sweep) instead
of waiting for `memory_ttl`. It cannot free the egui layer entry - egui 0.38
has no API for that - which is why constant ids are the real fix and `forget`
is not.

**Several panes at once** (a dock, split editors): the place key is the
**pane or slot**, not the tab - two panes visible at the same time need two
places, and moving a tab to another pane is just a different key in that
pane. With `egui-docking` the visible tab of each group is the place's
session and the group is the slot; groups come and go (splits, floating
windows, `from_layout` gives new `GroupId`s), so map each live group to a
small reusable slot number instead of putting the `GroupId` into the id:

```rust
use std::collections::HashMap;
use egui_radial::{Host, Orbit, Radial, RadialState};

/// Slot numbers for live dock groups, reused when a group goes away.
#[derive(Default)]
struct Slots {
    of_group: HashMap<u64, usize>,
    free: Vec<usize>,
    next: usize,
}

impl Slots {
    fn slot(&mut self, group: u64) -> usize {
        if let Some(&s) = self.of_group.get(&group) {
            return s;
        }
        let s = self.free.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        self.of_group.insert(group, s);
        s
    }

    /// Call when the dock reports a group gone.
    fn release(&mut self, group: u64) {
        if let Some(s) = self.of_group.remove(&group) {
            self.free.push(s);
        }
    }
}

// In the dock viewer's `ui(ui, view, ctx)`: `ctx.group.get()`, `ctx.panel`
// and `ctx.rect` of `egui_docking::PanelCtx`.
# fn pane(ui: &mut egui::Ui, slots: &mut Slots, group: u64, panel: u64,
#         body: egui::Rect, model: &Radial<'_, u8>, state: &mut RadialState) {
let slot = slots.slot(group);
let _ = Orbit::new("pane.hud")
    .host(Host::Rect(body))
    .session(panel) // the tab shown in this pane
    .show_hud(ui.ctx(), egui::Id::unique(("pane.hud", slot)), model, state);
# }
```

With `egui-tabs` alone (one strip, one body) there is one slot: a constant id
and `.session(active_tab_id)`.

**Diagnostics.** `egui_radial::stats(ctx) -> Stats` is a read-only snapshot:
`instances` (instance records, all viewports), `huds`, `popups`, `registered`
(registry entries of this viewport), `viewports`, and `egui_layers` (all egui
layers of this viewport, the app's own included - the number that only grows).
It walks `ctx.data` (O(entries)): fine for a debug readout or a test assertion
like "layers did not grow after the first frame", not for a hot path. The demo
tab "Вкладки" shows it live while it creates, closes and switches tabs every
frame.

Limits: a click pressed **and** released in the very frame of a switch goes to
nobody (egui hit-tests against the previous frame's widgets, which belonged to
the old tab); the next click works. In a debug build egui itself keeps a
string for every distinct `Id` ever created (`id_source::SOURCE_MAP`, debug
only), and every new tab key means new widget ids, about 9 KB per tab with
three panels; release builds have no such map.

## Honeycomb views: `HexOrbit` and `HexField`

Two more views over the same engine, model, state, output, size classes,
focus, AccessKit and the four placements (`show`, `show_in`, `show_hud`,
`show_popup`). They have **the same core builders as `Orbit`** (`style`, `size`,
`selection`, `labels`, `capacity`, `filter`, `animate`, `hub`, `focus`, `host`,
`movable`, `pinning`, ... and `forget`) and a few of their own. Cells are
regular hexagons, point up; hit-testing is exact on the hexagon.

| | `HexOrbit` | `HexField` |
|---|---|---|
| Layout | 12 cells around a hexagonal hub card | up to 37 cells, `ring(0..=3)` from the centre |
| Hub | the card: glyph, title and hint of the hovered / selected node; a collapsed panel is one card with the `Hub` status | none: the centre cell is the first node |
| Own builders | `slots(bool)` | `slots(bool)`, `pan(bool)`, `lens(bool)`, `parallax(bool)` |
| Title and hint | in the hub card | status line at the bottom, like `Orbit` |
| Keys | arrows walk the ring, like `Orbit` | arrows move to the neighbour in that direction |

```rust
use egui_radial::{HexField, Node, Radial, RadialEvent, RadialId, RadialState};

# fn f(ui: &mut egui::Ui, state: &mut RadialState, names: &[&str], added: &mut Vec<usize>) {
let mut radial: Radial<'_, usize> = Radial::new();
for (i, name) in names.iter().enumerate() {
    radial.push(Node::new(*name, i).id(("tool", i)));
}

let out = HexField::new("tools")
    .slots(true) // free cells become buttons
    .pan(true)   // drag the field (off by default)
    .show(ui, &radial, state);

for event in out.events {
    match event {
        RadialEvent::Action(_tool) => { /* run it */ }
        RadialEvent::SlotRequested(k) => {
            // the app adds a node and pins it to position k
            let new_index = names.len() + added.len();
            added.push(new_index);
            if state.slots.len() <= k {
                state.slots.resize(k + 1, None);
            }
            state.slots[k] = Some(RadialId::new(("tool", new_index)).value());
        }
        _ => {}
    }
}
# }
```

`HexOrbit` is used the same way (`HexOrbit::new("tools").slots(true)`); it has
no `pan`, `lens` or `parallax`.

**Positions and slots.** A cell position is its fixed index: `HexOrbit` 0..12
on `ring(2)` from the top clockwise; `HexField` 0..37 - the centre, then
`ring(1)`, `ring(2)`, `ring(3)` from the top clockwise. Nodes fill positions in
order; with pages the cycling "More" node takes position `capacity - 1`.
`RadialState::slots[k] = Some(id)` pins a node to position `k` (this works with
or without `slots(true)`; unknown ids become empty slots). Empty positions are
drawn as dashed placeholders. Without `slots(true)` they are decoration and
pass input to the world; with `slots(true)` each empty position below
`capacity` is a target: a press, Enter or an AccessKit click sends
`RadialEvent::SlotRequested(k)` (role `Button`, "Free slot"), and the app adds
the node and writes `state.slots[k]`. The field shows as many rings as fit the
diameter: 37 cells from 220 pt, 19 at 160, 7 at 100.

**Lens and parallax (`HexField`, on by default).** While the pointer is over a
cell of the field, the picture of the cells near the pointer grows by up to
55 % and is pushed away from the pointer, nearby cells show their labels, the
dimming of far cells is lifted for the raised ones, and the whole field leans
slightly towards the pointer (parallax: 7 % of the pointer's offset from the
field centre, capped at 3 pt at 480; the cell under the pointer barely moves).
Both effects are local: their strength is multiplied by `w = 1 − smoothstep(d /
12 pt)` (at 480), where `d` is the distance from the pointer to the nearest
content cell (a node, the cycling node, a free slot with `slots(true)`). Over
content `w = 1`; over empty pan area farther than 12 pt from content the field
does not float at all. Lens and parallax fade in and out in 0.2 s, ask for
frames only while that runs (a still pointer over the field costs 0 frames) and
**never change hit-testing**: a click always goes to the cell under the point by
its resting shape, and at full strength the drawn cell under the pointer
contains the pointer (near a cell edge the picture is nudged, by a fraction of a
pixel, to the nearest centre that keeps the pointer inside). `lens(false)` and
`parallax(false)`
switch them off independently (parallax keeps the lens strength as its
envelope). There is no lens over chips, the hub, the `Tiny` list, another layer
covering the field, or in a disabled panel.

**Panning (`pan(true)`, off by default).** The field can be dragged from empty
space, a cell, the cycling node or a free slot (not from a chip or a list row).
The drag starts when the pointer moves farther from the press than egui's
`InputOptions::max_click_dist`; a smaller movement is a click, and a long still
press is not a drag. The field follows the hand from the press point.
`RadialState::pan` holds the offset in points of the 480 pt scale (on screen
`pan * diameter / 480`), clamped to 92. A drag does not run the cell's action,
cancels a `hold_to_confirm` (`HoldCancelled`) and, while it lasts, there is no
lens and no hover highlight. A double click on empty space and Home return the
field to zero with a 0.5 s animation (curve `cubic-bezier(.2,.8,.2,1)`, divided
by the animation speed); changing `state.pan` from the app is animated the same
way. Moving the focus with arrows to a cell outside the square pans the field
just enough to show it. A **filter** also shifts the field towards the first
match (0.6 of its offset, even with `pan(false)`) and returns it when the filter
is cleared, if the field has not been touched since.

**With `pan(true)` the whole square is a drawn element**: it absorbs presses,
drags and the wheel (the wheel over a stepper with `wheel_step` still steps),
`RadialOutput::pointer_over` is `true` over it, and there is **no pass-through
to the world under the empty part of the field**. In `show` / `show_in` the
panel strips the frame's `MouseWheel` events there; an `egui::Scene` that
contains the panel reads the wheel before the panel does, and that cannot be
undone. A click on the empty part closes chips; a drag does not.

**Ignored by `HexField`:** there is no hub, so `collapsed`, `movable` and
`pinning` do nothing (also in the `Hub` size class). A field is not moved by
the user: its place and size come from the application (the `show_in`
rectangle, a dock pane or a `Host::Rect` frame), and `pan(true)` moves the
cells inside it. A drag handle on the frame or a modifier drag was considered
and not added (the whole square already belongs to selection and `pan`, a
modifier drag cannot be discovered and has no touch equivalent). Keyboard entry is an
invisible focus anchor on the centre cell: `Sense::focusable_noninteractive()`
with an empty hit rectangle, so the mouse never sees it and egui makes no fake
click from it; Tab focuses it, Enter/Space act on the roving cell exactly once
(including `hold_to_confirm`), AccessKit offers `Focus` but no `Click`. This
relies on egui 0.38 behaviour; `tests/hex.rs::hexfield_focus_anchor_compat` is
the first test to check after an egui upgrade. A collapsed HUD
occupies the layout hub of its view. The `Hub` size class draws one hexagonal
hub button (`HubClicked`). The field is clipped to the square: a cell outside
it is neither drawn nor registered.

**Keyboard.** `HexOrbit`: Left/Up and Right/Down walk the ring, Home/End jump
to the ends, Enter/Space choose or open, Esc closes chips - as for `Orbit`.
`HexField`: each arrow moves to the nearest cell in that direction (within about
+-63 degrees; ties go to the cell nearer the remembered column, then to the
right). Left / Right go along the row, Up / Down zigzag along a column, so all
six neighbours are reachable. Home goes to the centre cell (and returns the
field to zero), End to the last position. Enter / Space choose; on a free slot
with `slots(true)` they send `SlotRequested`.

**Looks.** Labels are inside the cell, under the glyph (shortened with an
ellipsis, dropped when they do not fit; the full title is in the status line or
the hub card). A badge sits inside the cell; progress and the indicator run
along the cell outline (2 pt, from the top vertex clockwise); `hold_to_confirm`
replaces it while holding. Far cells (more than ~150 pt from the centre at 480)
are smaller and paler in glyph and label, but keep fill and outline. Chips of a
`HexOrbit` open on an arc of radius 194 pt (at 480) around the centre; chips of a
`HexField` on a circle of `|c| + 80` around the shifted field centre, and move
with the field.

**Chamfered chips.** Chips of both honeycomb views are chamfered pills: a
rectangle as tall as the `Orbit` pill (`chip_h`) whose four corners are cut at
45° (each leg 0.3 of the height, the same cut at any width), with straight
vertical ends. The width follows the content - label (an indicator is sized for
"100 %"), glyph or switch mark, badge - between 2.5 and 6 heights; a longer label
gets an ellipsis and its full title stays in the status line or hub card. A
stepper keeps the fixed `chip_w` (its value changes on every step, the chip must
not move under the pointer). Neighbours on the arc never overlap: each next chip
takes the smallest step of at least `chip_spread_deg` that clears the previous
one, so wide chips at the top and bottom of the arc spread further apart.
Everything stays inside the cuts (ink at least 1.5 pt from the outline); the
badge sits inside the top-right corner; progress, the indicator value and
`hold_to_confirm` run along the outline (from the middle of the top edge,
clockwise, 2.75 pt inside the edge, like the cells); focus is a 1 px ring inside;
nothing - no filter halo either - is drawn outside the shape. The hit area is the
exact shape: the cut corners of the bounding box do not trigger the chip (a cell
under them gets the press, empty space absorbs it, as the corners of a round
node's square do). Chips of `Orbit` and the `Tiny` list rows are unchanged.

**Selection, progress and focus.** Progress (or a gauge) above zero is the only
accent line of a node, cell or chip: a selected or filter-matched one then shows
the accent glyph and a calm neutral outline (`line` mixed with `fg` at 35 %);
without progress the selection is the accent outline as before. Focus is always
its own 1 px ring at the edge; the progress ring of round nodes and of the hub
sits 1.75 pt inside the edge (like the cells), so outline and focus stay
visible and nothing is drawn outside the shape. Stepper signs are strokes
(half length `max(3, 4.5k)` pt, width `max(1 px, 1.25k)` rounded to pixels), the
value is at least 10 pt; when it does not fit between the signs the signs are
left out and the value uses the whole shape (long values are shortened, the
full value is in the status line). The `Tiny` list fades its overflowing edge
with one gradient (`0.92 → 0` over `min(20, H/4)` pt). The field's status line
moves to the top when cells cover its bottom band and back once they are 2 pt
(at 480, at least 1 px) clear of it, or when the field is back at rest.

The progress ring of round `Orbit` nodes follows the same speed
law since stage 2: the fill speed is constant, so the duration is proportional
to the change (about 1.2 s for a full circle, clamped to 0.12..1.2 s) and a new
target continues from the value currently shown.

**Do not overwrite the state every frame.** The panel clamps `state.pan` (and
`selected`, `open`, `page`, `slots`) to what is valid and asks for a frame when
it had to change it. An app that writes garbage into them **every** frame, or
copies them back from a source that is not updated from `state`, makes an
endless clamp-and-repaint loop. Write the state only when your data changes.

## Fan view: `Fan`

A third view over the same engine, model, state, output, size classes, focus,
AccessKit and the four placements (`show`, `show_in`, `show_hud`,
`show_popup`). It has **the same core builders as `Orbit`** (`style`, `size`,
`selection`, `labels`, `capacity`, `filter`, `animate`, `hub`, `focus`, `host`,
`movable`, `pinning`, ... and `forget`) and two of its own:

| Builder | Values | Default |
|---|---|---|
| `Fan::corner(Corner)` | `TopLeft`, `TopRight`, `BottomLeft`, `BottomRight`, `Auto` | `Auto` |
| `Fan::children(FanChildren)` | `Plates` (a column of bevelled plates at the side), `Row` (a second row of trapezoids over the cell), `Auto` (by rules) | `Plates` |

Cell captions use the existing `Labels` (`Auto` by default). `Fan::new(id)`
has capacity 7 (`capacity` is clamped to 3..=7 and to what fits).

```rust
use egui_radial::{Corner, Fan, FanChildren, Node, Radial, RadialState};

# fn f(ui: &mut egui::Ui, rect: egui::Rect, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new()
    .node(Node::new("Scan", 1).id("scan"))
    .node(Node::new("Mark", 2).id("mark"))
    .node(Node::toggle("Auto", true).id("auto"));

let out = Fan::new("tools")
    .corner(Corner::BottomRight) // the fan opens from this corner of `rect`
    .children(FanChildren::Row)  // children of an opened cell: a second row
    .show_in(ui, rect, &radial, state);
# let _ = out;
# }
```

```rust
use egui_radial::{Fan, Host, Node, Pinning, Radial, RadialEvent, RadialState};

# fn f(ctx: &egui::Context, radar: egui::Rect, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Scan", 1).id("scan"));

// A HUD: the corner follows the hub (Corner::Auto), the hub is the handle.
let out = Fan::new("fan")
    .movable(true)
    .pinning(Pinning::snap())
    .host(Host::Rect(radar)) // given every frame, before show_hud
    .show_hud(ctx, egui::Id::new("fan-hud"), &radial, state);
for event in &out.events {
    if let RadialEvent::Moved(_hub_pos) = event {
        // the position of the HUB in host coordinates, not of the square
    }
}
# }
```

**Geometry.** The fan is built in a local quarter and mirrored (`Facing`), so
all four corners are one code path. Cells are four-sided trapezoids on rays
from the corner vertex (parallel sides, two straight chords, no corner cuts);
the backing plate is an offset polygon with straight edges and an even margin
(6 px from every cell vertex); the hub is a regular octagon in the
corner. The name and hint of the hovered node sit on a card in the notch near
the hub (when it does not fit, in the status line on the side opposite the
fan). No arcs and no circles anywhere; hover, focus, selection and filter
match are a colour change inside the shape plus a 1 px inner outline.
`Shape::Poly` (convex, up to 8 vertices) and the 24-point `Plate` contour are
the engine's new shape types; `Shape::Sector` is gone. The backing plate is
tessellated by the crate itself (feather only on contour edges, shared strip
vertices): `epaint`'s `Path::fill` leaves seams (0.826 coverage) and spills
past the contour.

**Corner and orientation.**
`Corner::Auto` with `show` / `show_in` picks the corner nearest to
`anchor`, else by `align` (`LEFT` / `TOP` mean left / top, otherwise right /
bottom; `CENTER_CENTER` is bottom-right). In `show_hud` the panel is placed by
its **hub**: `anchor` and the stored `RadialState::placement` are the hub
position, the square shifts to fit the host. `Auto` there depends on where the
hub is relative to the centre of the host (left of centre: the fan opens to
the right; above: down) with a 16 pt hysteresis. Dragging the hub
(`movable(true)`) turns an explicit corner into `Auto` (the placement becomes
`Floating`) and the hub stays under the pointer when the orientation flips.
Pinning (`pinning`) to a corner anchor fixes that corner; mid-side and centre
anchors give `Auto`. Pinning ghosts are the outlines of the hub and the plate
in the orientation of their anchor. A collapsed HUD is only the hub. `Moved`
reports the **hub** position in host coordinates. In `show_popup` the hub is at
the opening point and the fan opens toward the larger free space on each axis.
A HUD anchor moved far outside its frame (+-1e4) is clamped to the frame, as
in every view (covered by a test).

**Children.** `Plates` are bevelled plates beside the opened cell (small cut
of 3 px, a straight pointer line); when the column does not fit in the frame
the fan falls back to a second row. `Row` is a second row of trapezoids over
the cell, one caption mode for the whole row. `Auto` picks a row for up to 4
children without steppers or toggles when the captions fit, plates for more
than 4 children, long names, a stepper or a toggle, and otherwise a row (with
icons only when the captions do not fit; abbreviations are not drawn, see
Known limits). More than 6 children are paged (a
"more..." cell, from 7). The fan's square includes the second row even in
`Plates` mode (see Known limits).

**Keyboard.** Arrows walk the arc (the direction follows the fan); an arrow
pointing outward goes into the children of the opened cell (from a cell an
inward arrow does nothing). Inside a row the arrows follow the row and the
radius (inward goes back to the parent cell); inside a column of plates they
follow the column, the arrow toward the parent cell goes back to it and the
arrow away from it steps along the column; on a focused stepper Left / Right
change its value; there is no choice of a child by angle. Home / End are
the ends.

**Sizes.** The square is 304 pt at scale 1 (`FAN_BASE` = 303.96) and
shrinks with the area (`k` = side / 304). The size class is taken from `480 * k`,
as for the other views: `Full` from `k` 0.75, `Compact` below it; for `k` below
0.5 the class is at most `Tiny` (children as a list) and the smallest square
is `Hub`. The demo has a `fan` tab with every corner, both children modes,
HUD, pinning, hub drag and popup (see the variable list below).

## Wheel view: `Wheel`

A fourth view over the same engine, model, state, output, size classes, focus,
AccessKit and the four placements. The children of a sector are always
**tiles**: quadrilaterals over the sector, in a band outside the wheel (there
is no other children style). It has **the same core builders as `Orbit`** and
these of its own:

| Builder | Values | Default |
|---|---|---|
| `Wheel::plate(bool)` | the underlay under the sectors (approved v7 look): a 6 pt offset around the centre and the filled sectors with the "even margin" bevel, plus a step over the open tiles; `false` - no underlay | on |
| `Wheel::hub_radius(f32)` | size of the centre: the apothem of the centre octagon, pt at scale 1; clamped to `40..=R1 - 52` (up to 80 with the default tiles) | 54 |
| `Wheel::tile_depth(f32)` | radial depth of the child tiles, pt at scale 1; clamped to `30..=82` | 42 |

**Proportions (`hub_radius`, `tile_depth`).** They divide a fixed footprint:
the outer chord of the tiles (178 pt), the 364 pt view square, the scale `k`
and the clamp squares do not change, so `Size` still sets the whole wheel. A
bigger centre takes depth from the sectors (their inner chord stays 4 pt away
from the centre); deeper tiles grow inward, also taking depth from the sectors.
A sector never gets shallower than 48 pt (icon over caption): the tiles are
clamped first, then the centre yields. `NaN` and infinities fall back to the
default, negative values to the minimum; the builder order does not matter.
Everything follows the chords: the hit areas and the drawn shapes, the
centre's name card, badge and progress, the underlay, the AccessKit bounds,
the collapsed HUD footprint, the gesture threshold (8 pt inside the sectors'
inner chord), the child threshold, sector switch and hysteresis (at their old
distances from the sectors' outer chord). Captions are
fitted to the new shapes as before. The values scale with the wheel like the
rest of its geometry. `Fan` has no such builders: its v7 cells and hub are an
approved design, only `Size` changes it.

**Underlay (plate).** The gaps between sectors show the underlay colour instead
of the world. Its tone is the fan's (`bg` moved 0.45 toward `node_bg`, opacity
`0.78 * fill_opacity`, a 1 px `line` outline inside), so the `radial` theme
bridge covers it with no new field. The underlay follows the filled positions:
an empty position (fewer than 8 nodes) keeps only the 6 pt offset of the centre
and still passes input to the world. The step over the open tiles is the same
6 pt from every tile (tiles over a neighbour sector make extra steps); over an
empty position the step joins the centre with a straight wedge. A press on the underlay is absorbed: it is
not a command, not a popup's "click outside", and in a HUD the world does not
get it (beyond the underlay's edge it does); `RadialOutput::pointer_over` is
true over it. Hit testing of sectors and tiles is unchanged. The fill and the
outline share the pixel-grid snapping of axis-aligned edges. While the wheel
opens or closes the underlay follows the slowest sector (it is scaled by the
smallest flight extent of the sector poses, spring overshoot included) and fades
with the opening, so it never sticks out of the flying sectors by more than its
margin. A popup or HUD clamps the wheel so the underlay with its step stays inside
the window or `Host` frame (at scale 1 the clamp square is 387 pt instead of the
364 pt view square). In `show` / `show_in` the wheel is scaled down so
that the underlay with its step (or, with `plate(false)`, the tiles) fits the
placement square: scale 1 needs a 387 pt square, a smaller square gives a
slightly smaller wheel than `square / 364` would.

For a gesture the place of the children never changes in the middle of an
interaction: they are always tiles over their sector. Captions use
`Labels` (`Auto` by default). `Wheel::new(id)` has capacity 8 (clamped to 8;
with pages position 7 is "More").

```rust
use egui_radial::{Node, Radial, RadialState, Wheel};

# fn f(ctx: &egui::Context, at: egui::Pos2, open: bool, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new()
    .node(Node::new("Select", 1).id("select"))
    .node(Node::new("Brush", 2).id("brush"));

// "Open by an application command" is `show_popup`: `at` is the centre of the
// wheel (the square is clamped to the window), the frame in which `open`
// turns true is the moment of opening.
let out = Wheel::new("tools").show_popup(ctx, at, open, &radial, state);
# let _ = out;
# }
```

**Placements.** All four work, but `Wheel` is meant for `show_popup`:

- `show_popup(ctx, at, open, ..)` - `at` is the **centre** of the wheel, clamped
  so that the whole square lies in the window (in a `Host` frame for the HUD);
  the frame in which `open` turns `false -> true` is the moment of opening.
  There is no separate `open_at` method (it would duplicate `show_popup`). The
  centre button closes the popup (a cross), `Closed` comes also from Esc, a
  click outside (`close_on_click_outside`) and a picked action
  (`close_on_action`).
- `show_hud` - a permanent wheel in its own layer over the world; empty space
  passes input through, the sectors, tiles, the centre and the underlay do not.
  A short press on the centre collapses and expands it like an orbit
  (`Collapsed`); with `movable(true)` a drag that starts on the centre moves the
  wheel (`Moved`, `RadialState::placement`) instead of starting a gesture, and
  `pinning` snaps it to the frame's anchors (`Pinned`). Gesture and click mode
  start from a press on the wheel's own sector or tile.
- `show` / `show_in` - the wheel is always open: click mode, plus a gesture
  from a press on its own sector.

```rust
use egui_radial::{Node, Radial, RadialEvent, RadialState, Wheel};

# fn f(ctx: &egui::Context, world: &egui::Response, open: &mut bool, at: &mut egui::Pos2, state: &mut RadialState) {
// The application owns the flag and the point. A press on the world opens the wheel at the
// pointer; the button is still down in that frame, so the gesture starts.
let press = ctx.input(|i| i.pointer.primary_pressed());
if world.hovered() && press && !*open {
    *open = true;
    *at = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
}
let radial: Radial<'_, u8> = Radial::new()
    .node(Node::new("Select", 1).id("select"))
    .node(Node::new("Brush", 2).id("brush"));

let out = Wheel::new("tools").show_popup(ctx, *at, *open, &radial, state);

for event in &out.events {
    match event {
        RadialEvent::Action(_value) => { /* the picked node or child */ }
        RadialEvent::Closed => *open = false,
        _ => {}
    }
}
// The world handles its input AFTER the wheel and ignores a click while the
// wheel owns the pointer (rule R-W9 below).
let world_may_click = !out.pointer_over;
# let _ = world_may_click;
# }
```

**Wheel on screen: HUD instead of popup.** A popup wheel is a gesture: it is
opened by a command, does not collapse and closes on a pick, Esc or a click
outside. To "pin the open wheel on screen" the application stops calling
`show_popup` and, from the same frame, shows `show_hud` with **the same**
`RadialState` (selection and page are kept) and `anchor` at the opening point;
unpinning is the reverse. There is no event or method for it: the decision and
the trigger (a button, a key, a node) belong to the application. While a popup
is shown (including its closing animation) it resets `RadialState::collapsed`,
and a HUD keeps its collapsed flag and position there, so the two are not shown
with one state at the same time. The demo's Wheel tab has "Pin on screen".

**Geometry.** Eight sectors of 45 degrees, position 0 on top, clockwise. A
sector is a plain quadrilateral between two regular octagons (apothems 58 and
132 at scale 1 by default, see `hub_radius` / `tile_depth`), its sides lie on the rays at +-22.5 degrees and are pulled in
by half the gap (4 px, 3 px in a small window), the hit area is the whole cell
(no dead gaps). The centre is a regular octagon with a card for the name and
the hint of the target under the pointer; in a popup it shows a cross when
nothing is hovered. Tiles are quadrilaterals of a wedge that grows with the
number of children (41.8 to 86.8 degrees); a caption is an icon plus an
abbreviation of at least three letters, otherwise only the icon. A toggle
sector shows its mark left of the caption (under the icon without a caption),
and a gauge sector shows its value ("42 %", or "-" without a value) as a line
under the caption, else in place of the caption, else in place of the icon;
nothing overlaps. No arcs and no circles; states are a
colour change inside the shape plus a 1 px inner outline; progress runs along
the perimeter. The square of the wheel is 364 pt at scale 1 (with the tile
band) and shrinks with the area; the class follows the common threshold, so the wheel becomes `Hub` (a
lone centre) only below `480 * k < 160` (k < 1/3).

**Hot sector.** The children of the sector under the pointer (or in the roving
focus) are shown. `RadialState::open` is not written and there is no
`Opened` event: hovering must not spam events. The hot sector holds while the
pointer is within 222 pt of the centre (hysteresis).

**Size classes.** The class comes from the common thresholds (`Class`), the
wheel shrinks with the area (`k`). Below `480 * k < 160` (k < 1/3) the class
is `Hub` (a lone centre: a click is `HubClicked`, the sectors are not
registered; tested at a 120 pt `Fixed` size). The plan's earlier rule "`Hub`
below k = 0.6" was not adopted: acceptance draws the wheel smaller than that
(fonts and icons keep a floor of scale 0.6, captions are fitted to the
sector), and `Hub` at 0.6 would hide a working wheel whose square is 121-218 pt.
The wheel's tables cover `Full` and `Hub` and a tiny
`Host` frame (no NaN, the square stays inside); `Compact` and the `Tiny`
children list of the other views are not specially tuned or accepted for the
wheel. A popup or a HUD never leaves its window or `Host` frame (a frame smaller
than the square centres the wheel on that axis).

**Keyboard.** Digits `1`-`8` pick a sector, left / right walk the ring, up
goes into the children and on to the next child, down goes back, Enter and
Space pick, Esc leaves the children and then closes a popup (the arrows
inside the children go +-1 around the tiles; there is no choice of a child by
angle on the keyboard). Home / End go to the first / last sector (inside the
children - the first / last child); on a focused stepper sector left / right
change its value. Digits work only while the panel has the focus.

**The swipe gesture.** When the application opens the wheel by a *press* and
the button is still down in the opening frame (`show_popup` with `open` rising
in that frame), the gesture "press, swipe, release" starts: the wheel takes
over the drag (`Context::set_dragged_id`, so the world under it does not pan),
input becomes passive (egui hover is not used, the target is chosen by angle
and radius; a swipe past the rim picks a child without an upper radius limit)
and the highlight shows exactly what the release will pick. Release after a
movement longer than 50 pt over a target picks it (`Action` of the node or
child, and `Closed` for a popup by `close_on_action`); release without movement
leaves the wheel open in the *click mode* (hover, click, digits, arrows);
release over the centre after a swipe cancels the gesture (a popup gets
`Closed`). Esc, a lost window focus, the pointer leaving the window and a pass
in which the wheel is not shown (a hidden tab or dock pane; the release it
never saw picks nothing when it comes back) cancel the gesture without an action (whether a popup then stays open is
`on_focus_loss`, see [`show_popup`](#show_popup---a-palette-at-a-point)). A press on a sector, tile or the centre followed
by a drag starts the same gesture in click mode. A node with
`hold_to_confirm` is not fired by a release, and neither is a sector with
children when the release is on the sector itself rather than on one of its
tiles (R-W7): the wheel stays open, and such a parent is picked by a click or
the keyboard.

**The world click after a still release (R-W9).** egui decides a click before
the wheel's code runs and the crate cannot change it: if the application opened
the wheel with a press on its canvas and the button is released **without a
move** (not farther than egui's `max_click_dist`, 6 pt), the canvas receives
`clicked()` of that button. The world must handle input after the UI and ignore
the click while `RadialOutput::pointer_over` is true (it is also true in the
frame of the gesture's release). A move beyond `max_click_dist` gives the
world no click.

## Arrangement extension

`egui_radial::arrange` publishes the layout trait that every built-in view is
made of: `Arrangement` (a pure function without `Ui`: slot shapes, label and
chip anchors, traversal order, keyboard neighbours, hub decor, backdrop, child
layout) and the types of its signatures (`Params`, `Slot`, `Decor`, `HubKind`,
`Nav`, `NavHint`, `Dir`, `LabelAnchor`, `ChipAnchor`, `Shape`, `Poly`, `Plate`,
`Backdrop`, `ChildIn`, `ChildDeco`, `ChildMode`, `ChildKind`, `Fold`,
`Quadrant`) plus the helper layouts `layout_chips`, `layout_chamfer_chips`,
`ring_neighbor` and `scaled_style`.

**Rendering custom arrangements is not exposed yet.** There is no public view
that draws a user `Arrangement` (no `CustomView`); it will be added on a real
need, without breaking this API. For now an application can implement the trait
and unit-test its layout, neighbours and decor (`Params::new` builds the input),
but cannot show it with `show` / `show_in` / `show_hud` / `show_popup`.

Stability rules: enums and structs are `#[non_exhaustive]` (no struct literals,
`match` needs a wildcard arm); `Params` is built by the crate and is read-only;
`Slot::new(..)` / `Decor::new(..)` with builders construct the rest; **new trait
methods are only ever added with a default body**, so an existing implementation
keeps compiling. Hooks that need private types (field drag, lens, gesture, fan
orientation) are not part of the trait.

## Model

`Radial<'a, A>` holds top-level `Node<'a, A>`; a node may have `Child<'a, A>`
children (exactly two levels, enforced by the type: `Child` has no `child`).
Labels are `Cow<'a, str>`, so borrowed text costs no allocation. `A: Clone` is
your action type.

| Constructor | Kind | Event |
|-------------|------|-------|
| `Node::new(label, action)` | action (the only kind that can be *selected*) | `Action(A)` |
| `Node::toggle(label, checked)` | switch; the app owns the state | `Toggled { id, on }` |
| `Node::stepper(label, value, range, step)` | value stepper | `Stepped { id, value }` |
| `Node::gauge(label, 0.0..=1.0)` | read-only indicator (absorbs presses, no events) | - |
| `Node::container(label)` | only opens its children | `Opened(id)` |

`Child` has the same constructors except `container`. Modifiers shared by
`Node` and `Child`: `id`, `glyph`, `badge`, `progress`, `checked`, `hint`,
`shortcut`, `enabled`, `visible`, `hold_to_confirm`, `wheel_step`. Numbers are
sanitized at build time (NaN, infinities, inverted ranges never panic).

The hub is described by `Hub::new().glyph(..).badge(..).progress(..)`; in a
collapsed panel it shows that "status".

### `.id(..)` rules

A node is identified by a `RadialId`, a portable 64-bit hash (stable across
platforms, builds and egui versions, so it is safe to persist).

- With `.id(key)` the id is the hash of `key` (`&str`, integers, tuples of
  those; `derive(Hash)` over enums is fine too). Different nodes of one panel
  must not repeat an id - that is a panic in debug builds.
- Without `.id(..)` the id is derived from the label path. A label that changes
  with data ("Downloads (3)") or language changes the id, and the node loses its
  selection, open state and animation memory.
- **With `serde` or with live labels `.id(..)` is mandatory.** `RadialState`
  stores ids as `u64` (`RadialId::value`); an unknown id is dropped by
  `RadialState::clamp_to`.

### Reusing the node buffer (no per-frame allocation)

```rust
use egui_radial::{Node, Orbit, Radial, RadialBuffer, RadialState};

struct Panel { buffer: RadialBuffer<u8> }

impl Panel {
    fn frame(&mut self, ui: &mut egui::Ui, state: &mut RadialState, names: &[String]) {
        let mut radial = Radial::with_buffer(std::mem::take(&mut self.buffer));
        for (i, name) in names.iter().enumerate() {
            radial.push(Node::new(name.as_str(), i as u8).id(i));
        }
        let _out = Orbit::new("list").show(ui, &radial, state);
        self.buffer = radial.into_buffer();
    }
}
```

## Events and output

`RadialOutput<A>` (`#[non_exhaustive]`): `events`, `first_match`,
`pointer_over`, `used_rect`, `class`, `focused`, `layer` (own layer of a HUD or
popup), `instance`, `widgets` (base of the widget ids, `RadialId::egui_id(out.widgets)`;
equal to `instance` without `.session`), `bad_transform` (pointer input refused because the layer
transform is invalid, see [Input rules](#input-rules-what-absorbs-what-passes-through))
and the helpers `has_events()` and `bring_to_front(ctx)`.
`RadialEvent<A>` (`#[non_exhaustive]`, always keep a `_ => {}` arm):

| Event | When |
|-------|------|
| `Action(A)` | an action node or child was chosen |
| `Toggled { id, on }` | a switch asks for a new state (the app applies it) |
| `Stepped { id, value }` | a stepper asks for a new value (already clamped to the range) |
| `Selected(id)` | selection changed (`Persistent`) or an action was chosen (`Momentary`); never with `Selection::None` |
| `Opened(id)` | a node opened its children |
| `PageChanged(page)` | page cycled or the filter jumped to another page |
| `Collapsed(bool)` | the panel was collapsed to / expanded from the hub |
| `HubClicked` | the hub was pressed in the `Hub` size class |
| `Closed` | popup wants to close (Esc, outside press, action) |
| `Moved(pos)` | a HUD was dragged and released; centre in host coordinates |
| `Pinned(anchor)` / `Unpinned` | HUD snapped to / left an anchor |
| `DockRequested` | the `dock_request_key` shortcut was pressed |
| `HoldProgress { id, t }` / `HoldCancelled { id }` | `hold_to_confirm` progress and cancel |
| `SlotRequested(n)` | a free cell at position `n` was pressed (`HexOrbit` / `HexField` with `slots(true)`); see [Honeycomb views](#honeycomb-views-hexorbit-and-hexfield) |

Events carry `RadialId`, not `u64`; `RadialState` stores `u64`.

## State

`RadialState` (`Clone`, `Default`) is owned by the app, one per instance:
`selected`, `open`, `page`, `collapsed`, `pan`, `slots`, `placement`. Helpers:
`select`, `select_none`, `set_open`, `set_page`, `selected_id`, `open_id`,
`clamp_to`. The engine clamps it to the current model every frame, so removing a
node cannot leave a dangling selection. With the `serde` feature every field is
`#[serde(default)]`, so older saved states still load. Animations, hover, the
"previous values" of live badges and so on live in egui `Memory` under the
instance `Id`, not in `RadialState`.

That instance memory is collected automatically. An instance that was not shown
for **both** `passes` egui passes of its viewport **and** `after` seconds of
`input.time` (default 1024 passes and 30 s, `Orbit::memory_ttl(passes, after)`)
is dropped while another panel of the same viewport is being shown: each show
checks a few registry entries round-robin (O(1) per show, no allocation in the
steady state, no timers, no repaint requests). Both conditions matter: an idle
event-driven app makes zero passes, so a tab hidden overnight keeps its memory,
and busy frames of other panels do not drop a panel hidden for a second. A
panel that comes back after collection behaves exactly like its first show:
`RadialState` (selection, open node, page, placement) is intact, no events are
emitted, an interrupted press or hold is simply forgotten. Call
`Orbit::forget(ctx, out.instance)` (for a HUD: its `hud_id`) to drop it at once
when the app knows a place (a pane, a dock window) is gone; a tab shown in a
shared place needs no `forget` (see [Tabs and documents](#tabs-and-documents)). Instances shown in a viewport that
egui has since closed (its parent stopped showing it) are collected by the next
show in any other viewport, one closed viewport per pass.

```rust
# fn f(ui: &mut egui::Ui, radial: &egui_radial::Radial<'_, u32>, state: &mut egui_radial::RadialState, closed: bool) {
use std::time::Duration;
use egui_radial::Orbit;

let out = Orbit::new("session-7")
    .memory_ttl(4096, Duration::from_secs(120)) // keep longer than the default
    .show(ui, radial, state);
if closed {
    Orbit::forget(ui.ctx(), out.instance);
}
# }
```

```rust
# #[cfg(feature = "serde")]
# fn f() -> serde_json::Result<()> {
use egui_radial::RadialState;

let state = RadialState::default();
let saved = serde_json::to_string(&state)?;
let restored: RadialState = serde_json::from_str(&saved)?;
# let _ = restored;
# Ok(())
# }
```

## Size and degradation classes

`Size::Fixed(d)` is a square of fixed diameter. `Size::Fit { min, max }` (the
default is `160..640`) takes the smaller finite side of the available area,
clamped **only from above** (`<= max`); below `min` the class is `Hub` and the
square equals the available size. Infinite or NaN sides (a vertical
`ScrollArea`) are ignored.

| `Class` | Diameter | What is drawn |
|---------|----------|---------------|
| `Full` | >= 360 pt | as designed: labels, chips on an arc, status line |
| `Compact` | 220..360 | labels only for `Labels::Auto`, shorter status line |
| `Tiny` | 160..220 | no labels, nodes never smaller than 28 pt (the rest go to pages); children open as a **list** next to the node (see below) |
| `Hub` | < 160 | only the hub; a press yields `RadialEvent::HubClicked` |

The class is reported in `RadialOutput::class` and has +-8 pt hysteresis, so it
does not flicker at a boundary. Selection and page survive a class change.

## Selection, labels, pages, filter

- `Selection::Persistent` (default): the panel keeps `selected` and moves the
  comet to it. `Momentary`: no selected node, choosing is only an event. `None`:
  display only; marks come from you (`Node::checked`).
- `Labels::Auto` (default; hovered, focused, selected and filter-matching nodes),
  `Always`, `None`. The status line in the middle always shows the title and a
  live part (switch state, stepper value, gauge, hint, "Nothing found"). With
  nothing hovered it describes the selected node; while a filter is active and
  the selected node is not on the current page, it describes the first match
  instead.
- Chips (the children of the open node) close on Esc while the panel has focus
  and on a primary press outside the panel (`Orbit::close_chips_on_click_outside`,
  default on; "outside" is the same rule as for the popup: a press that no panel
  widget received). A chip shows its child's data like a node does, in pill
  form: glyph and switch mark on the left, the stepper value with "-"/"+", the
  gauge value as "NN %" instead of the label, a bottom bar for progress and
  gauge, the badge at the right end.
- **`Tiny` child list.** In the `Tiny` class the children of the open node are
  not chips on an arc but a menu-like list next to the node: the same pill rows
  at scale 1 (26 pt rows, 176 pt wide card) on an opaque card, in **its own
  layer** (`Order::Tooltip`, raised every frame). It sits beyond the panel's
  square on the side of the node (the ring stays visible), flips to the other
  side and then hugs the node when there is no room, and always stays inside the
  window (`show`, `show_in`, popup) or the HUD's `Host` frame - a narrow dock
  panel does not clip it. At most 12 rows are visible; the rest scrolls with the
  wheel over the card (a stepper row with `wheel_step` under the pointer steps
  instead) and follows the keyboard (Up/Down, Home/End scroll the focused row
  into view). The card absorbs presses, the space around it passes them to the
  world. Rows have full chip parity (glyph and switch mark, stepper "-"/"+",
  "NN %", badge, progress bar, `hold_to_confirm`, live values, disabled) because
  they are the engine's own chip targets registered in the list layer: focus,
  AccessKit (a `Menu` under the open node, rows are menu items; up to 64 rows
  are all in the tree), hold and wheel are shared with chips. The list closes
  like chips (press outside, Esc with panel focus, page change), on
  `WindowFocused(false)` and when keyboard focus moves from the panel to another
  widget; it closes instantly, like a menu, and opens with a stagger of the
  visible rows. No builder is needed. An open list does **not** claim Esc: while
  the panel has no keyboard focus (always with `Focus::Off`, the HUD default)
  Esc stays with the world, so a game's Esc keeps working. If your app wants a
  menu-like Esc without focus, do it yourself:
  `if esc && out.class == Class::Tiny { state.set_open(None) }`.
- Pages: with more nodes than `capacity` (default 8) the ring shows
  `capacity - 1` nodes plus one cycling node ("More" / "Back to start").
  `RadialEvent::PageChanged` reports changes.
- Filter is **app-owned**: you keep the text field, pass `.filter(&query)`
  (case-insensitive substring over labels and children). Non-matching nodes are
  dimmed, matching ones get an outline, the page jumps to the first match, and
  `RadialOutput::first_match` tells you which node it is.

## Texts and language

The crate does not choose a language: node labels come from the model, and
everything the panel writes on its own ("More", "Choose an item", "On" / "Off",
screen-reader names) comes from the application as a `RadialTexts`.

```rust,no_run
use egui_radial::{Orbit, RadialTexts};

// Once, next to the application state:
let texts = RadialTexts {
    more: "Mehr".into(),
    kids_page: "S. {page} von {pages}".into(),
    percent: "{value} %".into(),
    ..RadialTexts::english()
};
# fn f(ui: &mut egui::Ui, radial: &egui_radial::Radial<'_, u32>, state: &mut egui_radial::RadialState, texts: &RadialTexts) {
// Every frame (the set is borrowed, nothing is copied):
Orbit::new("nav").texts(texts).show(ui, radial, state);
# }
```

- `RadialTexts::russian()` (the default) and `RadialTexts::english()` are ready
  sets. Starting from one of them means a field added later does not break the
  build: it shows the ready text until you translate it.
- `{key}` is replaced with a value, so the word order belongs to the text.
- The set can change at any time. If node labels change with the language, give
  the nodes an [explicit id](#id-rules).
- Not configurable, because they are not words: the dash for an unknown value,
  "99+" on a badge and "!" on a warning.

**Values.** A stepper shows a number with a decimal point, a gauge shows percent.
`Node::value_text` / `Child::value_text` replaces that with your own text -
units, a decimal comma, a named level ("2,5x", "50 ms", "High") - on screen and
for the screen reader. The value and `Stepped` events do not change.

**Shortcuts in the status line.** `Orbit::shortcut_hints(true)` adds the node's
shortcut after its hint ("to a file · Ctrl+S"). Only a shortcut that works is
shown: `shortcuts(true)` is on and the node has no `hold_to_confirm`.

## Keyboard, focus and AccessKit

`Focus` is a builder choice:

- `Focus::Tab` (default for `show`/`show_in`): the hub is the **single Tab stop**.
  Inside, focus is *roving* (the engine's own): Left/Up and Right/Down walk the
  ring, Home/End jump to the ends, Enter/Space choose (on a node with children
  they open it and move to the first chip), Esc closes chips and goes back to the
  parent, a second Esc hands focus back. On a stepper Left/Right change the value.
- `Focus::Manual` (default for `show_popup`): focus only on
  `Orbit::request_focus(true)`, passed in the frame of an app shortcut.
- `Focus::Off` (default for `show_hud`): the panel never takes focus and gives
  it back after a click. It never claims Esc either (not even with open chips
  or a `Tiny` list, nor in the frame the mode switches to `Off`); only
  `show_popup` keeps its own rule and closes on Esc without focus.

**Why a HUD uses `Focus::Off`:** while any widget has egui focus,
`egui_wants_keyboard_input()` is `true` and a game stops receiving WASD; arrows
would also start egui's spatial navigation and Esc would drop focus before the
engine sees it. With `Off` the world keeps its keyboard.

Node shortcuts are opt-in: `Orbit::shortcuts(true)` plus `Node::shortcut(..)`.
They act while the instance is shown and enabled, independent of collapsing and
the page; if two instances share a shortcut the one called first in the frame
wins; they are not taken from a focused text field.

AccessKit tree (nodes are real child widgets, so the tree is valid):

| Element | Role | Actions |
|---------|------|---------|
| panel root | `Navigation` (`show`, `show_in`), `Toolbar` (`show_hud`), `Menu` (`show_popup`) | - |
| action | `Button` (`MenuItem` in a popup); `RadioButton` (`MenuItemRadio`) when `checked` | `Click`, `Focus` |
| switch | `CheckBox` (`MenuItemCheckBox` in a popup) | `Click` |
| stepper | `SpinButton` with value and range | `Increment`, `Decrement` |
| gauge | `ProgressIndicator` | - |
| container / node with children | `MenuItem` with `expanded` | `Expand`, `Collapse` |
| chip | its kind's role, in a nested group under the open node | as its kind |
| `Tiny` list row | menu item of its kind (`MenuItem`, `MenuItemCheckBox`, `MenuItemRadio`; stepper - `SpinButton`) under a `Menu` whose parent is the open node | as its kind |
| hub | the focusable element, sets `active_descendant`; "k of n" positions; description = hub status (`Hub` badge and progress, e.g. "Счётчик: 3, Прогресс: 45 %") | `Click` |

A node's description holds what the screen shows only on hover or by color: its
hint, a badge without a number (or a number, when the value is taken by the
stepper), progress, and a note that the node needs confirmation. The shortcut
is reported when `shortcuts(true)` is on. `Orbit::name("Sections")` names the
panel itself - set it when a window has several panels.

`hold_to_confirm` through AccessKit `Click` needs two clicks within 3 s (the
first one arms it and the description asks for confirmation).

## Input rules (what absorbs, what passes through)

- **Empty space passes through.** A click, a drag and the wheel over the empty
  part of the square go to whatever is under the panel. No widget is created
  there.
- **Everything drawn absorbs.** Nodes, chips, the hub and its card, gauges,
  disabled nodes and the optional backdrop swallow the press (a press on an
  indicator or a disabled node does nothing and does not reach the world). The
  press is hit-tested on the exact shape; the corner of a circle's square is
  absorbed without an action. A node that received the press stays registered
  until release.
- **Hits follow what is shown.** During the open, page and chip animations a
  target is registered with its *shown* (flying, scaled) shape, computed by the
  same function that paints it; a target that is not shown yet does not absorb
  and gets no click. The press, hover, hold and stepper half are resolved on
  the image of the **previous pass** - what the user saw when pressing - so a
  node that disappeared never hands its click to a neighbour.
- **Leaving is drawn, so it absorbs.** A chip that is fading out after the open
  node changed and a node collapsing back into the hub absorb a press **without
  an action** while they are visible (the price: a click into the world during
  those ~0.2-0.5 s of animation is swallowed); once faded out they are gone and
  presses pass through.
- **A drag started on a node does not pan the world** (nodes register
  `Sense::CLICK | Sense::DRAG`, without `FOCUSABLE`, so they never become Tab stops).
- **The wheel** over any drawn element is swallowed (`smooth_scroll_delta` is
  zeroed and the frame's `MouseWheel` events are removed); it changes a stepper
  only with `Orbit::wheel_step(true)` (or `Node::wheel_step`). Over empty space
  it goes to the world.
- `RadialOutput::pointer_over` is the reliable "the pointer is over a node or
  the hub" signal for a host that handles its own input (a game world not drawn
  by egui). For HUD and popup the layer is also kept in `Areas::order` with the
  rectangle of the shown target under the pointer (from geometry, not from
  egui's hover; or an empty one), so `ctx.is_pointer_over_egui()` and
  `egui_wants_pointer_input()` read **after** the panel call are `true` only
  over what is drawn and the draw order matches the hit order. Read before the
  call they still see the previous pass - handle the world after the UI.
- **Layer transforms** (`ctx.set_transform_layer`): pointer points are mapped
  into each surface's own layer - the panel layer for nodes and the hub, the
  `Tiny` list's own layer for its rows (the list is a screen menu with an
  unchanged font next to the *transformed* node); dragging a HUD keeps the
  grabbed point under the pointer at any scale, also when the transform
  changes mid-drag. An invalid transform (a non-finite translation on either
  axis, a zero, negative or non-finite scale) refuses pointer input safely:
  presses are absorbed without actions, the HUD does not move and
  `RadialOutput::bad_transform` is `true`.
- `Orbit::backdrop(true)` (default off) paints a disk under the ring, which then
  **absorbs** presses too.
- A parent `Ui` that is disabled dims the panel and turns commands off.

## `hold_to_confirm`

`Node::hold_to_confirm(duration)` (off by default): a click or a shortcut does
not run the action; holding the mouse button, or Enter/Space on the roving node,
does. A ring (a bar for an `Orbit` chip, the outline for a honeycomb chip) fills
inside the shape; `HoldProgress` is sent in steps of 1/20, and at the end
`HoldProgress { t: 1.0 }` and the action. It is
cancelled (`HoldCancelled`) by release (checked before the time runs out: a
button released in the frame the time is up does not fire), window focus loss,
the pointer leaving the window or the shape, Esc, disabling, collapsing, a page
change, popup close, focus moving away, or a **skipped frame**: if the panel was
not shown in some pass between two hold frames (a hidden tab, a HUD hidden by a
hotkey), the hold is cancelled when it comes back, whatever the button does.
Frames are requested only while holding, plus one frame after a hold that fired
(so the app shows a switched toggle even without input). It uses real time and
is not affected by `animation_speed`.

## Host, placement, pinning, movable (HUD)

`Orbit::host(Host::Screen)` (default, `ctx.content_rect()`) or
`Host::Rect(rect)`: the frame the app supplies **every frame, before
`show_hud`** (a tab body, a dock panel). The panel is clipped to the host, and
dragging and clamping stay inside it. A rect-hosted HUD defaults to
`Order::Middle`, a screen-hosted one to `Order::Foreground`; `order()` overrides.
A hidden tab simply does not call `show_hud`; its `RadialState` is kept by the
app. Tabs shown one at a time in the same place share the place's `hud_id` and
differ by `.session(tab_id)` (see [Tabs and documents](#tabs-and-documents)).

The position is stored host-relative in `RadialState::placement`
(`Option<Placement>`, serde): `Floating { frac, offset }` (a fraction of the free
travel plus a pixel offset) or `Pinned { anchor, margin }` (one of nine
`Anchor`s). Resizing the host keeps a floating panel at the same fraction and a
pinned one at its corner or edge. While `placement` is `None` the initial place
comes from `Orbit::placement`, else `Orbit::anchor`, else `align` in the host
(plus `offset`). A **collapsed** HUD occupies only its hub: placement, clamping,
dragging and pinning use the hub's size, so a collapsed panel pinned to a corner
sits in that corner (with the margin); expanding re-places the full square by
the same fraction or anchor.

`Orbit::movable(true)` (off by default): a drag started on the hub moves the
panel right under the pointer; a drag from a node does not. `Moved(pos)` is sent
on release. Pinning is opt-in (needs `movable`): `Pinning::snap()` draws ghost
outlines at the allowed anchors during the drag, snaps within `threshold`
(28 pt), sends `Pinned(anchor)` on release and `Unpinned` once a pinned panel is
dragged farther than `unpin_distance` (40 pt; raised to at least
`threshold + pin::UNPIN_HYSTERESIS` so the magnet cannot pull a just-unpinned
panel back to the same anchor); `Pinning::Grid { step }` snaps
the square's corner to a grid. `Orbit::dock_request_key(Some(shortcut))` sends
`DockRequested` (the app picks the slot and switches to `show`). A ghost has
the shape of the view's own layout: `Orbit` - the hub circle (plus the outer
circle of the nodes when expanded), `HexOrbit` - the drawn hexagonal hub card
(plus, when expanded, a flat-top hexagon around its 12 cells), `Fan` - the hub
octagon and the backing plate in the orientation of that anchor; a collapsed HUD's
ghost is exactly its footprint. The outline is one physical pixel and its
anti-aliased outer edge is the edge of the shape. Ghosts and the
magnet exist only during a drag and never request frames. The pure geometry is
public in `egui_radial::pin`.

Two HUDs overlap in order of first show; `RadialOutput::bring_to_front(ctx)`
raises one (drawing and hit order change together). A popup raises itself every
shown frame, so it is above HUDs of the same `Order`.

## Animation

Expanding/collapsing, node stagger, the comet, chips, live-value sweeps, the
badge bump, the lens and parallax strength, the HUD glide and popup open/close
are transitions kept in the panel's own instance memory (the same laws as
egui's `animate_value_with_time` / `animate_bool_with_time`, but no records in
egui's animation manager, which never frees them) and request frames only while
they run. `Orbit::animate(false)` (or
`RadialStyle::anim_secs == 0`) draws the result in the same frame.
`RadialStyle::anim_speed` (default `1.0`, clamped to `0.1..=5`; NaN, infinity,
zero and negative fall back to `1.0`) and the per-instance builder
`Orbit::animation_speed(f32)` divide every animation duration and delay. 5x can
look choppy at 60 Hz. `RadialStyle::stagger_ms == 0` means no stagger (all nodes
fly out together). Font sizes are quantised to half points and capped at 96 pt,
so animated scales and the badge bump do not grow egui's glyph atlas and a huge
panel does not overflow it (egui clears an atlas over 80 % full every pass). Egui does not report the OS "reduce motion" setting; wire
`animate(false)` to your own switch.

Chips are transitioned **per key** (`RadialId`): when the open node changes,
even mid-flight and in a fast A -> B -> C sequence, every leaving chip freezes at
the pose it was shown with at that moment (centre, size, opacity) and fades in
place over 0.18 s / speed (smoothstep `3v^2 - 2v^3`); a chip whose key comes back
is the same record and returns from its shown pose - no ghost copy. At most 64
chips may be leaving at once per panel; beyond that the oldest finish early (an
animation-quality limit, not a correctness one). The `Tiny` list still closes
instantly, like a menu.

Live values (badge, progress ring, gauge, hub status, even of a collapsed panel)
animate **only when the data changes**: a ring sweeps to the new value, a badge
bumps once. The first sight of a node and a "no value -> value" transition draw
the final state immediately; changes under 1/1000 of a circle are noise and wake
no frame. A count above 99 is drawn "99+" (the full number goes to AccessKit).

## Sizes

The lengths of `RadialStyle` are in pt for a 480 x 480 area and scale with the
panel (`Size`). Which view reads which length:

| Field | Read by | Notes |
|---|---|---|
| `hub_size` | `Orbit` | hub diameter; at least 28 (hit target) and at most the node ring minus a 10 pt gap (`2 * (ring_radius - node_size / 2 - 10)`, 178 by default), so a big hub with its badge never covers the nodes |
| `node_size`, `ring_radius`, `chip_radius` | `Orbit` | `node_size` at least 28; many nodes shrink to the ring chord |
| `hex_size` | `HexOrbit`, `HexField` | cell side, limited by the diameter; the `HexOrbit` centre card is 1.75 cells and grows with the cells (no separate size: ring 1 around it is the gap to ring 2) |
| `chip_w`, `chip_h`, `chip_spread_deg` | `Orbit`, `HexOrbit`, `HexField` chips | honeycomb chips take their width from the text, `chip_w` is the fallback |
| `icon_size` | `Orbit`, `HexOrbit`, `HexField`, chips | at most 22; `Fan` and `Wheel` use their v7 sizes |
| `anim_secs`, `stagger_ms`, `anim_speed` | all views | see [Animation](#animation) |

`Fan` cells, hub and card are the approved v7 design: only `Size` changes
them. The wheel's centre and tiles are `Wheel::hub_radius` and
`Wheel::tile_depth` (see [Wheel view](#wheel-view-wheel)).

## Theme

`RadialStyle::from_visuals(&Visuals)` is the default. The bridge for the theme
registry is in `egui-theme-kit` behind the `radial` feature (also part of
`widgets`). `RadialStyle::fill_opacity` makes backgrounds translucent (not icons
or text); `track_color` / `track_opacity` tune the outer track. Contrast (WCAG
3:1 for the icon on a node, 4.5:1 for the label) is tested against every pack.

```rust
# fn f() {
let pack = egui_theme_kit::default_pack();
let style = egui_theme_kit::widgets::radial_theme(&pack.palette);
let orbit = egui_radial::Orbit::new("themed").style(style);
# let _ = orbit;
# }
```

## Idle guarantee

An idle panel costs zero frames: `repaint_delay == Duration::MAX` after any
trigger event. Without animation the panel is idle no later than the second
frame after an event (egui itself serves every input and every repaint request
with two frames); with animation, after the animation the trigger starts plus
those two frames, with a per-row budget. `tests/idle.rs` is a table over all
triggers (expanding, collapsing, selection, chips open/closed by click, Esc and
a click outside, filter, page, badge/progress, comet, hold completion and every
cancel including Esc and window focus loss, popup open/close by Esc and by a
click outside, focus return, HUD drag, collapse, pin and unpin, size-class
change, Tab focus, roving, shortcut, stepper click and wheel, a wheel over a
non-stepper node, switch, AccessKit `Click`, `Expand` and `Focus`), plus a
`Tiny` list table (open, close by a click outside, wheel scroll, Esc, page
change with the list open, stepper input in a row, Down with scroll-into-view;
the frames after a wheel are egui's own scroll smoothing - exactly as many as
after a wheel over the empty world, `wheel_frames_are_eguis_own`). There is no
infinite animation anywhere. Pinning ghosts and the magnet exist only during a
drag. `tests/stress.rs` drives all four placements with a deterministic random
event and data generator (hostile numbers, membership changes, resizes) and
checks for panics, non-finite shapes and growth of live memory.

## Known limits

- **Leaving elements absorb.** A chip fading out and a node collapsing into the
  hub are no targets, but while visible they swallow a press without an action
  (see [Input rules](#input-rules-what-absorbs-what-passes-through)).
- **Wheel in the same layer.** A canvas in the *same* layer as a `show_in` panel
  that reads `smooth_scroll_delta` **before** `show_in` still gets the wheel
  (egui offers no way to take it back). Read it after, or put the world in a
  lower layer.
- **Ctrl+wheel zoom delta.** Over a node the panel zeroes `smooth_scroll_delta`
  and removes `MouseWheel` events, but egui 0.38 keeps the Ctrl+wheel zoom factor
  in a private field: a reader of `zoom_delta()` after the panel that does not
  check hover still gets it.
- **Residual popup-order risk.** A HUD shown for the first time while a foreign
  egui `Popup` is already open is drawn above it until the next click or
  re-opening of that popup. The panel's own popup raises itself every frame and
  is not affected.
- **One-frame lag.** egui hit-tests with the rectangles of the *previous* pass.
  `ctx.is_pointer_over_egui()` can lag one frame after a pointer jump or a
  layout change, and read **before** the panel is called it cannot be fixed
  from inside the crate; the panel registers every visible node as a separate
  widget so a click on the first frame of a press still lands. Decide "panel or
  world" with `RadialOutput::pointer_over` and handle the world's input
  **after** the panels' UI (see `docs/RADIAL-INTEGRATION.md`).
- **Idle needs a quiet app.** Rewriting the state with garbage every frame is
  fine (one sync frame, then idle - the panel compares *effective* states), but
  an app that changes valid state every frame or requests repaints itself is
  not idle; the crate only guarantees it has no loop of its own.
- **Touch is not claimed.** Taps and the wheel gesture are covered by headless
  tests that replay the `egui-winit` event sequence (`Event::Touch`,
  `PointerMoved` + press; release + `PointerGone` in one frame), but touch has
  not been tested on a device and is not part of the contract.
- **No debug warning for a changed id.** Duplicate explicit ids panic in debug,
  but a changed id of the selected/open node is silently dropped by `clamp_to`.
- **egui's own per-id bookkeeping is not collected.** The panel's instance
  memory is (see [State](#state)), and the panel creates no egui animation
  records at all, but egui keeps the `Areas` entry of every HUD/popup/list
  layer forever, with no API to drop it, and every pass sorts and scans all of
  them. A fresh `hud_id` per session therefore leaks inside egui and slows
  every later frame (1.7 ms per frame after 10 000 ids, headless); give each
  HUD slot a constant id and pass the tab or session as `.session(key)` (see
  [Tabs and documents](#tabs-and-documents)). The layer id is
  derived from the instance id on purpose (public contract, transforms can be
  set before the first show), so the crate does not pool layer ids.
- **Rendering a custom `Arrangement`** is not exposed (see
  [Arrangement extension](#arrangement-extension)).
- `Wheel` (see [its section](#wheel-view-wheel)):
  - **Mock-up comparison.** The release demo was compared with the v7 mock-up
    (claude.ai artifact `5tC1qqCmZRMZBBnn2hRrBe`; the table is in the spec,
    section 9.5), including the underlay in dark and light themes, tiles,
    popup and HUD, at 1 / 1.25 / 1.5 pixels per point
    (`RADIAL_DEMO_PPP`); the v5 mock-up was not compared. The underlay tone
    follows the fan (rule R-F13), so on a dark theme it is a little lighter than
    the world, while the mock-up's is about the world's own tone.
  - **Visual notes left open.** The 1 px outline now snaps axis-aligned edges
    to the physical pixel grid (headless tests at 1 / 1.25 / 1.5 / 2 / 2.5
    pixels per point; vertices move by at most half a pixel per axis); in a
    window it was checked by eye at `RADIAL_DEMO_PPP` 1, 1.25 and 1.5 (real
    Windows 125 / 150 % scaling was not tried). The fan
    and wheel underlays snap the same axis-aligned edges as their outline, so
    the fill and the line do not drift apart. A tile with no room for a badge
    draws no badge. A child without a glyph shows its first
    letter in a tile. The underlay is translucent (opacity 0.78), so busy
    content under a popup still shows through it faintly; `plate(false)` brings
    back transparent gaps.
  - **Touch is not claimed.** Headless tests replay the `egui-winit` sequence
    (`Event::Touch`, `PointerMoved` + press; release + `PointerGone` in one
    frame) for the wheel gesture (popup and HUD) and taps on `Wheel`, `Fan`,
    `Orbit`, popup and HUD; a real device and long touch were not tried.
  - **The world click after a still release** (R-W9) is the application's job.
- Fan items from the stage-3 list below remain open.
- Honeycomb views (see [their section](#honeycomb-views-hexorbit-and-hexfield)):
  a hovered placeholder costs one
  allocation per frame with `lens(false)`; with `pan(true)` hovering the empty
  part of the square shifts the field by up to ~14 pt (lens and parallax work
  over the whole square) and the parallax stays on while dragging.
- `Orbit::movable`, `host`, `placement`, `pinning` and `dock_request_key` apply to `show_hud` only.
- `Fan` (see [its section](#fan-view-fan)):
  - **Square size (`FAN_BASE`, open decision).** The square includes the second
    row of children even in `Plates` mode, so that the fall-back plates -> row
    at an edge fits the frame and the size does not jump when a node opens. In
    frames narrower than 304 pt the fan is smaller than in the v7 mock-up
    (300 x 260: k = 0.855 against 1.0; 220 x 480: 0.72 against 0.85), and the
    card in 220 gives way to the status line. Rejected: a base by children mode
    (breaks the fall-back), shrinking only on fall-back (the fan jumps under the
    pointer), a base by model (changes the trait before it is published). A
    complaint from a consumer with a narrow dock panel in `Plates` would
    reopen it.
  - **`show_in` absorption share** ("absorbed outside the shape") is 4.6 %
    (exact oracle; earlier estimate 4.8 %) against a 5 % tolerance: 0.4 points
    of slack, a geometry change can make that test flaky.
  - **Narrow frames.** Below k = 0.75 (class `Compact`) cell badges disappear
    (the icon does not shrink); in a 220 pt panel the children row is larger
    than its parents; in `Tiny` the status line moves to the corner opposite the
    fan.
  - **Captions.** `Labels::Always` shows cell captions only if they fit in
    *all* cells (otherwise icons only, as in v7); "Profiler" does not fit even
    at k = 1. There is no "icon + abbreviation" mode in the cells or the
    children row (`Auto`'s "row with abbreviations" draws icons only): the
    wheel's abbreviation rule would change the approved v7 row at k >= 0.75
    (long names in `Row`), so it was not adopted. Cell badges below k = 0.75
    and the row size in narrow panels (above) stay for the same reason.
  - **Pages of children** ("more...") have not been checked in a live window
    (the demo has no node with more than 6 children); covered by the test
    `kid_pages_follow_filter`.
  - **Arrows.** Inside a row or plates the arrows follow their geometry
    (`Arrangement::chip_neighbor_in`); there is no child choice by angle.
    "Right" on cell 0 for bottom-right is a radial move inward and does nothing
    (R-F9).
  - **Pinning ghosts.** The tone in the dark theme was tuned by eye (line,
    shifted 0.3 towards `fg_dim`); the nine ghosts on the radar overlap (a ghost
    is the whole occupied shape); the active (magnet) ghost is hidden by the fan
    itself; mid-side ghosts change orientation as the drag goes (correct by
    R-F6, but surprising).
  - **Seam raster at fractional `ppp` 1.25 / 1.5** has not been checked on a real
    build (only a rasteriser model; orientations other than bottom-right are
    checked by the mirror formulas); the seam of the row step at the concave
    vertex runs along the bisector and has not been checked on a real GPU.
  - **A page of one or two cells** (the last "more..." page) keeps the card
    inside the narrower backing plate; when it does not fit, the status line
    goes to the corner opposite the fan (R-F8).
  - **Tones.** Fan plates use `node_bg` / `node_bg_hover` (as cells, mock-up
    v7), honeycomb chips are unchanged; the backing plate is `bg` shifted 0.45
    towards `node_bg`, opacity 0.78, a 1 px inner outline (`line` x 0.55) -
    still faint on a very light or very dark radar background.
  - **Corner punch in the HUD** (stage-3 step F1: corners of rectangles pass
    input to the world) concerns the honeycombs too.
- **Inherited from stages 1-2**, in one place: egui never frees `Areas` entries
  by `Id` (constant id per HUD slot, `forget` on a session change); `is_pointer_over_egui` lags a frame (read
  `RadialOutput::pointer_over` after the panel); `Scene` reads the wheel before
  the panel; the caption-galley cache of cells under the lens; touch has not
  been tested; the CPU of the window on an idle machine has not been
  re-measured; a native check in Vailcore has not been done.
- **From the task reports (stage 3).** The demo's p99 frame in a window on
  long runs is about 975 us (the panel p99 is <= 0.29 ms; the budget is
  counted on the stand without a window); one 10-minute `fanhud` run stopped
  (a repeat without a stop; the cause is unknown, put down to the
  environment); the weak spot of the "click in the frame of fly-out" test was
  strengthened in `e4202e4`; in Task 5 the tests were written after the code
  and checked by mutations.

## Performance budget

Measured in release (median of three runs, Windows 11, 16 logical cores,
120 Hz); method and full tables in
[`docs/RADIAL-PERF.md`](../docs/RADIAL-PERF.md) (Russian). Benchmarks:
`cargo test --release -p egui-radial --test budget -- --ignored --nocapture --test-threads=1`
and `cargo test --release -p egui-radial --lib engine_frame_budget -- --ignored --nocapture`.

| What (64 nodes) | Budget | Measured |
|---|---|---|
| Model build on the previous frame's buffer, explicit ids / no `.id` (p50) | ≤ 0.3 ms | 4.1 µs / 5.2 µs |
| Allocations while building the model | 0 per node | 0 |
| Engine frame `Engine::run` (p50 / p99) | ≤ 0.3 ms | 5.1 µs / 15 µs |
| Panel frame `show_in`, expand animation (p50 / p95) | — | 9.6 µs / 11.8 µs |
| Allocations per panel frame, steady state | 0 per node | 1 per frame, independent of node and arc count ¹ |
| Whole egui frame with the panel, animating (`run_ui` + `tessellate`, p50) | ≤ 1 ms | 75 µs |
| Frames requested while idle | 0 | 0 |
| Idle CPU of the real window, % of all cores | ≈ 0 | 0.000 |
| Panel time in the real window at 120 fps (p50) | — | 22–30 µs per frame (≈ 0.02 % of all cores) |
| Live memory growth over 36 000 frames of open/close/filter/page cycles | 0 | 0 |
| Whole egui frame with an open `Tiny` list of 32 children (p50) | ≤ 1 ms | 46.5 µs |
| Panel allocations with the list open, 8 vs 32 rows | 0 per row | 2 vs 2 |
| `ctx.data` entries after 10 000 distinct ids in a row | bounded | ≤ 300 (TTL 16 passes) |
| 50 `show_in` panels, 49 outside the clip rect, vs one visible (p50) | far below 50× | 10.6× (`Orbit`), 14× (`Wheel`); 54× before |
| Whole egui frame with one HUD after 0 / 1 000 / 10 000 distinct `hud_id`s (p50) | — | 95 µs / 134 µs / 1.7 ms (egui keeps every layer; use a constant id per slot) |
| Whole egui frame, HUD + wheel popup of the visible tab, after 0 / 200 tabs shown with `.session` (p50) | — | 111–123 µs / 108–112 µs, 3 egui layers both; a fresh id per tab: 133–138 µs and 268 layers after 200 tabs (`tabs_session_frame_cost`) |

¹ The remaining one is egui's `Ui::new_child` (`Arc<UiStack>` of the panel's
child `Ui` carrying the AccessKit role). Progress, gauge and hold arcs are
tessellated into pooled meshes (one connected stroke per arc, reused buffers),
so they no longer allocate. Texts are cached per instance (`Arc<Galley>` keyed by
text, font and truncation width, reset together with egui's own galley cache),
numbers are formatted into a reused buffer.

### Cells (stage 2: `HexOrbit`, `HexField`)

Same machine and method; benches: `cargo test --release -p egui-radial --test budget hex_ -- --ignored --nocapture --test-threads=1`
and `cargo test --release -p egui-radial --lib hex_engine_frame_budget -- --ignored --nocapture`.
Details and the full tables are in section 8 of `docs/RADIAL-PERF.md`.

| What | Budget | Measured |
|---|---|---|
| Engine frame `Engine::run`, `HexField` 37 cells on 37 / 128 nodes (p50 / p99) | ≤ 0.3 ms | 4.0 / 8.1 µs and 8.8 / 16.7 µs |
| Engine frame, `HexOrbit` 12 cells (p50 / p99) | ≤ 0.3 ms | 0.9 / 1.5 µs |
| Whole egui frame, `HexField` 37 cells: rest / lens / drag / filter shift (p50) | ≤ 1 ms | 108 / 143 / 151 / 114 µs (p99 ≤ 0.52 ms in every scenario) |
| Whole egui frame, `HexOrbit`: rest / hover / expand (p50) | ≤ 1 ms | 43 / 44 / 41 µs |
| Panel call `show_in`, `HexField` 37: rest / lens / drag (p50) | — | 53 / 77 / 90 µs |
| Allocations per panel call, 7 → 19 → 37 cells, every scenario | no growth | 1 → 1 → 1 |
| Frames requested while idle on the cell tabs; CPU of the real window, % of all cores | 0; ≈ 0 | 0; 0.000–0.019 |
| Real window, lens moved across the field: frame p50 / p95 / p99 | ≤ 1 ms | 311 / 452 / 538 µs (panel 89 / 136 / 170 µs) |
| Real window, drag: frame p50 / p95 / p99 | ≤ 1 ms | 319 / 470 / 575 µs (panel p50 100 µs) |
| Live memory, stress with random pan / slots / lens / parallax, 10⁶ frames | bounded | plateau (font atlas excluded) |
| 10 minutes of lens / drag / filter / slot clicks in the real window | 0 growth | +2.2 MB working set, the demo's own timing buffers |

### Fan (stage 3: `Fan`)

Same machine and method; benches: `cargo test --release -p egui-radial --test budget fan_ -- --ignored --nocapture --test-threads=1`
and `cargo test --release -p egui-radial --lib fan_engine_frame_budget -- --ignored --nocapture`.
Details, the profile and the before/after tables are in section 13 of `docs/RADIAL-PERF.md`.

| What | Budget | Measured |
|---|---|---|
| Engine frame `Engine::run`, 7 cells, plates / row, 7 and 64 nodes (p50 / p99) | ≤ 0.3 ms | 42 / 60, 14.5 / 20 and 20 / 36, 14.5 / 26 µs |
| Whole egui frame, `Fan` 7 cells and 5 children: rest / hover / row / plates / hub drag (p50) | ≤ 1 ms | 74 / 73 / 100 / 112 / 77 µs (p99 ≤ 0.18 ms in every scenario) |
| Panel call, 7 cells: rest / row / plates / hub drag (p50) | — | 56 / 82 / 97 / 62 µs (was 439 / 502 / 488 / 379 µs before the card search fix) |
| Allocations per panel call, 3 → 5 → 7 cells, 1 → 6 children | no growth | 1 → 1 → 1, 1 → 1 (HUD: 2) |
| Frames requested while idle on the fan tab and the fan HUD; CPU of the real window, % of all cores | 0; ≈ 0 | 0; 0.000–0.019 |
| Real window, pointer sweep over the cells: frame p50 / p95 / p99 | ≤ 1 ms | 372 / 624 / 701 µs (panel 103 / 167 / 193 µs) |
| Real window, HUD sweep + hub drag + clicks: frame p50 / p95 / p99 | ≤ 1 ms | 412 / 649 / 747 µs (panel 110 / 176 / 216 µs) |
| Live memory, stress with random corner / children / placement / hub drag, 10⁶ frames | bounded | plateau (font atlas excluded) |
| 10 minutes of sweep / hub drag / clicks / collapse in the real window | 0 growth | +2.4 MB working set, the demo's own timing buffers |

### Wheel (stage 4: `Wheel`)

Same machine and method; benches: `cargo test --release -p egui-radial --test budget wheel_ -- --ignored --nocapture --test-threads=1`
and `cargo test --release -p egui-radial --lib wheel_engine_frame_budget -- --ignored --nocapture`.
Details, the profile and the stress table are in section 14 of `docs/RADIAL-PERF.md`.

| What | Budget | Measured |
|---|---|---|
| Engine frame `Engine::run`, `Wheel` 8 / 64 nodes (p50 / p99) | ≤ 0.3 ms | 4.0 / 6.1, 5.3 / 10.1 µs |
| Whole egui frame, `Wheel` (8 sectors, 10 children on one node): rest / hover / tiles / gesture running (p50) | ≤ 1 ms | 38 / 37 / 54 / 48 µs; p99 of the worst scenario 86 µs (measured before the second children style was removed) |
| Panel call, tiles: rest / hover / tiles / gesture (p50) | - | 29 / 28 / 39 / 33 µs |
| Panel allocations per frame, 1 / 4 / 7 children | 0 per tile | 2 / 2 / 2 (the popup layer `Ui` and the panel's child `Ui`; the "3" measured earlier was the benchmark reading an environment variable inside the timed call; 20 / 26 / 32 before the caption fix) |
| Panel call per wheel, three plated HUD wheels of two scales plus one moving (p50), vs one wheel | ≤ 1.2× | 0.99–1.01× (1.42× before the plate memo became centre-independent) |
| Frames requested after any `Wheel` trigger (50-row idle table, popup / HUD / `show_in`, animation on and off) | 0 | 0 |
| Live memory, stress with 9 panels incl. a `Wheel` popup, 10⁶ frames (release) | bounded | ok, 170 s; gesture running in 7.0 % of frames, a release pick in 0.06 %; re-run after the review and acceptance fixes (both seeds, 10⁶ frames each): ok, 314.8 s in parallel, after fixing a NaN mesh from a vanishingly small arc |

The real window was measured with `scripts/radial-acceptance/perf.ps1` on a
busy host (section 14.7 of `docs/RADIAL-PERF.md`); a 10-minute `wheelsoak` with
memory sampled every 60 s shows a plateau (private bytes -0.22 MB over the
second half, section 15.3). CPU of an idle window on a free machine is still to
be re-measured. The default (debug) stress run uses `RADIAL_STRESS_FRAMES=5000`.

## Demo

```text
cargo run --release -p egui-radial --example radial-demo
```

Tabs: orbit navigation (U1/U2), honeycomb ring and field (`hexorbit`,
`hexfield`), the fan (`fan`), the wheel (`wheel`: a popup opened by a press on
the tab's canvas, the gesture and the click mode), two HUDs over a radar (U8), a palette on Ctrl+Space (U3), a narrow
dock panel with all size classes (U7), panels in a host tab with movable
pinned positions, and "Вкладки" (`tabs`: up to 200 document tabs, each with a
wheel popup and a HUD on constant role ids + `.session(tab_id)`, create / close
buttons, a churn toggle that creates, closes and switches tabs every frame, and
a live `egui_radial::stats` readout; the "anti-pattern" toggle gives every tab
its own id to show the layers growing). The left panel's "Размеры и состояние"
group edits the `RadialStyle` lengths, the wheel's `hub_radius` / `tile_depth`
and the current tab's `RadialState::collapsed` live (rows the current tab does
not read are greyed out, each row has a tooltip); "HUD и палитра" switches
`movable` / `pinning` for every HUD, the popup closing rules and
`bring_to_front`; the Wheel tab can pin the popup wheel on screen as a HUD.
The demo requests no frames of its own
(the frame counter stands still while idle). Environment variables for
reproducible screenshots: the table lists the main ones; the full list (also
the fan and wheel showcase, capacities, children counts, focus-loss policy,
underlay, trace and measurement output) is the header of
`examples/demo/main.rs`.

| Variable | Meaning |
|----------|---------|
| `RADIAL_DEMO_TAB=hexorbit\|hexfield\|hud\|popup\|dock\|host\|tabs` | start tab (default: orbit) |
| `RADIAL_DEMO_TABS_N=<1..200>`, `RADIAL_DEMO_TABS_CHURN=1`, `RADIAL_DEMO_TABS_OPEN=1`, `RADIAL_DEMO_TABS_ANTI=1` | "Вкладки" tab: tab count, churn, wheel open in every third tab, anti-pattern (own id per tab) |
| `RADIAL_DEMO_PACK=<id>`, `RADIAL_DEMO_LIGHT=1` | theme pack / first light pack |
| `RADIAL_DEMO_EN=1` | the panels' own texts in English |
| `RADIAL_DEMO_FILTER=<text>` | filter string |
| `RADIAL_DEMO_COLLAPSED=1`, `RADIAL_DEMO_HUD_COLLAPSED=1` | collapsed orbit / HUD |
| `RADIAL_DEMO_OPEN=<node id>`, `RADIAL_DEMO_HUD_OPEN=<node id>`, `RADIAL_DEMO_SELECT=<node id>` | open chips / select (e.g. `memory`, `b.mode`) |
| `RADIAL_DEMO_SIZE=<pt>`, `RADIAL_DEMO_DOCK=<pt>` | orbit / dock panel size |
| `RADIAL_DEMO_LABELS=always\|none`, `RADIAL_DEMO_CAPACITY=<n>` | labels, ring capacity |
| `RADIAL_DEMO_OPACITY=<0..1>`, `RADIAL_DEMO_BACKDROP=1` | fill opacity, backdrop |
| `RADIAL_DEMO_NOANIM=1`, `RADIAL_DEMO_SPEED=<0.25..4>`, `RADIAL_DEMO_SLOW=1` | animation off / speed / x0.25 |
| `RADIAL_DEMO_POPUP=1` | palette open |
| `RADIAL_DEMO_WHEEL_HUB=<pt>`, `RADIAL_DEMO_WHEEL_TILE=<pt>`, `RADIAL_DEMO_WHEEL_PIN=1` | wheel centre apothem / tile depth (pt at scale 1), Wheel tab's wheel pinned on screen as a HUD |
| `RADIAL_DEMO_BATTLE=1` | autobattle running |
| `RADIAL_DEMO_HOST_W=<0.3..1>`, `RADIAL_DEMO_HOST_H=<0.3..1>`, `RADIAL_DEMO_INNER=2` | host-tab frame size / second inner tab |
| `RADIAL_DEMO_PINMODE=off\|corners\|grid` | pinning mode (default: nine anchors) |
| `RADIAL_DEMO_DOCK_OPEN=q.bag`, `RADIAL_DEMO_TAB_OPEN=q.bag` | open the "Bag" (14 children; a list in the `Tiny` class) in the dock / host tab |
| `RADIAL_DEMO_TAB_D=<pt>`, `RADIAL_DEMO_TAB_PIN=tl\|tr\|bl\|br`, `RADIAL_DEMO_HUD_D=<pt>` | host-tab HUD size and corner, autobattle HUD size (180 / 190 - `Tiny`) |
| `RADIAL_DEMO_SLOTS=1`, `RADIAL_DEMO_PAN=1`, `RADIAL_DEMO_LENS=0`, `RADIAL_DEMO_PARALLAX=0` | honeycomb tabs: free slots / field drag on, lens / parallax off |
| `RADIAL_DEMO_HEX_CAPACITY=<1..12>`, `RADIAL_DEMO_FIELD_CAPACITY=<1..37>`, `RADIAL_DEMO_HEX_PAN=x,y` | honeycomb capacity, initial field offset (pt at 480) |
| `RADIAL_DEMO_HEX_OPEN`, `RADIAL_DEMO_HEX_SELECT`, `RADIAL_DEMO_FIELD_OPEN`, `RADIAL_DEMO_FIELD_SELECT` | open / select a node in `HexOrbit` / `HexField` |
| `RADIAL_DEMO_HUD_HEX=1`, `RADIAL_DEMO_DOCK_VIEW=hexorbit\|hexfield\|fan\|wheel` | the autobattle HUD as honeycomb / the view of the dock panel |
| `RADIAL_DEMO_TAB=fan`, `RADIAL_DEMO_CORNER=tl\|tr\|bl\|br\|auto`, `RADIAL_DEMO_FAN_KIDS=row\|plates\|auto` | fan tab, its corner, children mode |
| `RADIAL_DEMO_FAN_MANY`, `RADIAL_DEMO_FAN_HUD`, `RADIAL_DEMO_FAN_PIN`, `RADIAL_DEMO_FAN_MOVE`, `RADIAL_DEMO_FAN_AT` | many children / the fan as the autobattle HUD / pinning / hub drag / hub position |
| `RADIAL_DEMO_POPUP_FAN`, `RADIAL_DEMO_POPUP_AT` | the popup palette as a fan, and its point |
| `RADIAL_DEMO_TAB=wheel`, `RADIAL_DEMO_WHEEL_AT=x,y`, `RADIAL_DEMO_WHEEL_MANY=1`, `RADIAL_DEMO_WHEEL_HUD=1` | wheel tab, open at once at a window point, 7 children on the profiler node, a HUD wheel over the radar of the `hud` tab |
| `RADIAL_DEMO_PPP=<0.5..4>` | fractional pixels-per-point (e.g. `1.25`, `1.5`) to check 1 px outlines and fan-underlay seams |
| `RADIAL_DEMO_PERF=idle\|hud\|hover\|anim\|filter\|soak\|hexhover\|hexpan\|hexsoak\|fanhover\|fansoak\|fanhud\|wheelhover\|wheelsoak\|wheelhud`, `RADIAL_DEMO_PERF_NOPANEL` | measurement scenarios (`scripts/radial-acceptance/perf.ps1`); the second variable runs them without the panel (baseline) |

The README snippets are compile-checked as doc-tests of the crate
(`cargo test -p egui-radial --all-features --doc`).
