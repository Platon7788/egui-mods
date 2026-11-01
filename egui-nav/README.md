# egui-nav

A navigation panel for [egui](https://github.com/emilk/egui) 0.37: `Sidebar`,
`Rail` and `Switcher` sharing one data model and one icon axis.

Work in progress: `Sidebar` is available (stage 1) in three modes (`Expanded`,
`Mini` icon rail, `Hidden`) with groups, nested items, badges, a pinned bottom
group, item shortcuts, a single-Tab-stop keyboard model and AccessKit. The theme
bridge (`egui-theme-kit`, feature `nav`) is there too. `Rail` (stage 2) has its
section rail; the tree panel of the active section comes next. `Switcher` lands
in stage 3.

Design rules: state changes recolour inside the widget shape (no accent fill,
no highlight outside the widget); keyboard focus is a 1 px ring inside the row;
icon centres sit on one vertical axis in every mode and at every depth; an idle
panel requests no repaints; every capability beyond the basics is off by
default.

Dependencies: `egui` and `egui-mods-core` only (`serde` behind a feature). The
demo is a dev-only example.

## Quick start

```rust
use egui_nav::{Badge, Glyph, Group, Header, Item, Nav, NavState, Sidebar};

#[derive(Clone, Debug, PartialEq)]
enum Page { Overview, Frames, Settings }

// The tree is data, not callbacks; build it every frame or keep it.
let nav = Nav::new()
    .group(
        Group::new("Analysis")
            .item(Item::new("Overview", Page::Overview).icon(Glyph::new("O")))
            .item(Item::new("Frames", Page::Frames).badge(Badge::count(1377))),
    )
    .pinned_bottom(Group::new("").item(Item::new("Settings", Page::Settings)));

// Keep `NavState` in your app state (serde-able with the `serde` feature).
let mut state = NavState::default();
let mut panel_width = 224.0_f32; // outer width of the panel, kept between frames

// In `eframe::App::ui` (egui 0.37):
let out = egui::Panel::left("nav")
    .resizable(false) // the sidebar owns resizing (`.resizable(true)`)
    .exact_size(panel_width) // outer width, margins included
    .show_separator_line(false)
    .frame(egui::Frame::NONE.fill(bg)) // margin-free frame: see "Panel width"
    .show(ui, |ui| {
        Sidebar::new("main")
            .header(Header::new("Session 14"))
            .collapsible(true)
            .show(ui, &nav, &mut state)
    })
    .inner;
panel_width = out.width; // feed it back every frame

if let Some(page) = out.action {
    // the item the user picked (click, Enter/Space or its shortcut)
}
```

### Panel width

`NavOutput::width` is the width the sidebar **wants** this frame, with the
mode-change animation applied (`Expanded`: the stored or `NavStyle::width`
value clamped to `min_width..=max_width`; `Mini`: `mini_width`; `Hidden`: 0, or
the 4 pt edge zone with `auto_hide`). It does not depend on the `Ui` the
sidebar was given, so feed it to your `Panel` every frame
(`Panel::exact_size(out.width)`, the width is outer) and the panel reaches the
target even when its inner `Ui` is narrower by frame margins. When the value
changes the sidebar asks for exactly one more frame so the panel can apply it;
a stable width costs no frames. `NavOutput::used_rect` is what was actually
drawn.

Use a **margin-free** panel frame (`Frame::NONE`, no stroke): rows span the
whole panel width, and `Hidden` with `auto_hide` has to keep a 4 pt zone at the
edge, which a framed panel would swallow.

## API

| Item | What it is |
|------|------------|
| `Nav<A>` | Tree: `.group(Group)`, `.pinned_bottom(Group)`, `find(&action) -> Option<NavId>`, `flatten() -> Vec<FlatItem>` (visible items with label paths: feed a command palette) |
| `Group<A>` | Title + items; `.item .icon .action .badge .collapsible .with_id`. An empty title (`Group::new("")`) has no header row and is always expanded (meant for `pinned_bottom`) |
| `Item<A>` | Label + action; `Item::container(label)` only expands. `.icon .badge .shortcut .tooltip .enabled .visible .child .with_id` |
| `Glyph` | Icon glyph text + optional `FontId` (`Glyph::MAX_SIZE` = 16 pt; larger is clamped) |
| `Badge`, `BadgeKind` | `Badge::count(n)` / `Badge::dot()` with `.warning()` / `.critical()` |
| `NavId` | Item identity: explicit `with_id`, or the label path (`Analysis/Frames`, repeats get `#1`, `#2`) |
| `NavState` | Selection, expanded items and groups, mode, width and active `Rail` section per view; `selected / select / select_none / is_open / set_open / is_group_open / set_group_open / mode / set_mode / width / set_width / section / set_section / clear_section` |
| `NavMode` | `Expanded` (default), `Mini`, `Hidden` |
| `NavStyle`, `Side` | Metrics and colours (`from_visuals`; every number is sanitised), `Left` / `Right` |
| `Sidebar` | The view: `Sidebar::new(id_salt)`, `show(ui, &nav, &mut state) -> NavOutput<A>` |
| `Rail` | Section rail: `Rail::new(id_salt)`, `show(ui, &nav, &mut state) -> NavOutput<A>` (see "`Rail`") |
| `NavOutput<A>` | `action`, `selected_changed`, `mode_changed`, `width`, `used_rect` |

### `Sidebar` builders

| Builder | Default | Effect |
|---------|---------|--------|
| `.style(NavStyle)` | `from_visuals` of the `Ui` | Metrics and colours; with themes use `egui_theme_kit::widgets::nav_theme(&palette)` (kit feature `nav`) |
| `.header(Header)` | none | Title + optional logo glyph on the icon axis |
| `.collapsible(bool)` | off | A header button toggles `Expanded` / `Mini` and sets `mode_changed` |
| `.toggle_labels(collapse, expand)` | «Свернуть панель» / «Развернуть панель» | Accessible names of that button |
| `.shortcuts(bool)` | **on** | Handle `Item::shortcut` (see notes) |
| `.side(Side)` | `Left` | Selection mark sits at the outer edge; collapse chevron points to it; resize edge and popups/tooltips swap sides (see "`Side::Right` and the icon axis") |
| `.resizable(bool)` | off | Drag the inner 4 pt edge in `Expanded`; width clamped to `min_width..=max_width`, stored in `NavState` (mouse only, not a Tab stop) |
| `.snap(Option<f32>)` | none | Width step while dragging (`None`, `0`, negative, `NaN`: no snapping) |
| `.auto_hide(bool)` | off | In `Hidden` a 4 pt edge zone brings back the last visible mode on hover |
| `.tooltips_in_mini(bool)` | off | Item name tooltip to the right of a rail row |

### `Rail`

A strip of section icons, `mini_width` wide, on the same icon axis as
`Sidebar`. Every (non-pinned) `Group` is a section: its `icon` (or the first
letter of its title), its `badge` as a dot, its `action`. Items of the pinned
bottom group are action buttons pinned to the bottom of the rail.

- **Click / Enter / Space on a section** makes it active
  (`NavState::section(view)`, stored per view key) and selects its first
  visible, enabled item with an action (pre-order), returning that action; a
  section without such items returns the group's own `action` and selects the
  group id. A section with no visible enabled item and no action is shown but
  disabled.
- **Active section when unset**: the section of the selected item, else the
  first enabled section. `set_section` with an id that is not an enabled
  section is ignored the same way; `clear_section` returns to the default.
- **Pinned buttons** select their item and return its action without changing
  the active section.
- **Selection mark** (2 px at the outer edge) sits on the section of the
  selected item, or on the pinned button; with no (or a stale) selection, on
  the active section.
- **Keyboard**: one Tab stop; Up/Down/Home/End over sections and pinned
  buttons; Enter/Space act like a click. Clicking while the keyboard focus is
  in the rail moves the focus to the clicked row.
- **Shortcuts** work like in `Sidebar`; a shortcut of an item in another
  section also makes that section active.
- **AccessKit**: sections are `Role::Tab` inside one `Role::TabList`
  (`selected` on the active one), pinned buttons are `Role::Button`.
- `NavOutput::width` is `mini_width` (the wanted width, independent of the
  `Ui`); `mode_changed` is always `false` for now. The rail does not read
  `NavMode` yet.

| Builder | Default | Effect |
|---------|---------|--------|
| `.style(NavStyle)` | `from_visuals` of the `Ui` | Metrics and colours |
| `.side(Side)` | `Left` | Selection mark at the outer edge; tooltips on the content side |
| `.shortcuts(bool)` | **on** | Handle `Item::shortcut` (one view per `Nav`) |
| `.tooltips(bool)` | off | Section / button name tooltip (own layer, no repaint requests while shown) |
| `.panel(bool)` | on | Tree panel of the active section — **not drawn yet** (next task); `panel(false)` is the complete rail-only mode |
| `.panel_collapsible(bool)` | off | Stored for the tree panel (next task) |
| `.resizable(bool)`, `.snap(Option<f32>)` | off, none | Stored for the tree panel edge (next task) |
| `.toggle_labels(collapse, expand)` | «Свернуть панель» / «Развернуть панель» | Stored for the panel collapse button (next task) |

## Behaviour

- **`Side::Right` and the icon axis.** The icon axis is always measured from
  the panel's **left** edge (`row.left() + mini_width / 2`), also on a
  right-docked panel; `Side::Right` only moves the selection mark, the
  collapse chevron, the resize edge and the popup/tooltip side to the outer
  (right) edge. Rows start at the panel's left edge, so on a right-docked
  panel the icons are at a fixed distance from the *left* edge: while the width
  animates (mode change, drag) they move on screen with that edge instead of
  staying next to the window border. At rest, in both `Expanded` and `Mini`,
  the icons are on the same axis relative to the panel. Known limitation: the
  axis is not mirrored for `Side::Right`; an optimisation review is planned.

- **Modes** are stored per view in `NavState` (`set_mode(view, mode)`; the view
  key is the `Sidebar::new` salt, `Sidebar::new("main")` is `"main"`). The width
  change between modes is animated and stops by itself.
- **Mini** keeps icons on the same axis as in `Expanded`; labels and numeric
  badges are hidden (a count becomes a dot), group headers become a thin
  separator, an item without an icon shows the first letter of its label, and a
  selected nested item marks its top-level ancestor. Children of an item open
  in an `egui::Popup` list (click, `Right`, `Enter`; `Esc` returns focus to the
  rail).
- **Shortcuts and two views.** `Item::shortcut` works globally, like a click:
  the item is selected and its action comes back in `NavOutput::action`. It
  fires in every mode (also `Mini` and `Hidden`) and for items in collapsed
  groups or branches; disabled and invisible items, and anything under a
  disabled or invisible parent, do not fire; a container is never selected and
  its shortcut is left to other widgets. Parsing is shared with `egui-menu`
  (`egui_mods_core::shortcut::consume_first`): more Alt/Shift first,
  `Ctrl+C/X/V` via `Event::Copy/Cut/Paste`, keys owned by a focused `TextEdit`
  and modifier-less shortcuts are left to the field. **One view per `Nav` owns
  the shortcuts:** when two views show the same `Nav`, give the second one
  `.shortcuts(false)`.
- **Ids.** Without `with_id` the id is the path of labels from the root, so
  inserting an unrelated sibling keeps selection and expansion. After a
  language change labels differ, so stored selection and expansion are lost:
  give items `with_id(NavId::new("frames"))` when the state is serialised or
  labels are localised. A duplicate id in one `Nav` panics in debug.
- **Stale selection** (the id of a removed, hidden or disabled item) is kept
  as is until the app resets it; nothing else is highlighted.
- **Hidden** draws nothing and reports zero width (4 pt with `auto_hide`).
- **Long labels** are cut with «…»; the pinned bottom group stays visible, the
  rest scrolls. Hostile numbers (`NaN`, infinities, negatives, `min > max`) in
  `NavStyle` do not break the geometry.
- **Opt-in capabilities.** `collapsible`, `resizable`, `snap`, `auto_hide`,
  `tooltips_in_mini` are off by default; with them off the panel behaves as if
  they did not exist.
- **Idle cost.** No repaint requests while idle; only `animate_*` while a
  value moves, plus one frame after the wanted width changes.

## What it looks like

Checked in a real release window (Night Rider, Day Rider and Slate Rider
packs): in `Expanded` rows are 28 pt high with a 16 pt icon, the label, an
optional right-aligned badge (`99+` for large counts, a coloured count for
warning/critical) and a chevron for items with children. The selected row gets
a slightly lighter fill and a thin mark at the outer edge, never an accent
fill; the icon centre is 24 pt from the panel edge. In `Mini` the same icons
stay at exactly the same x (measured: 24.0 pt from the panel edge in both
modes, for header logo, top-level items and the pinned group); badges turn
into small dots at the icon's top right corner. Keyboard focus is a 1 px
accent ring inside the row. The result is visible in
`cargo run --release -p egui-nav --example nav-demo`.

## Demo

```text
cargo run --release -p egui-nav --example nav-demo
```

Left or right `Sidebar` with the width fed back from `NavOutput::width`, mode
radio, toggles for every builder, a theme selector over the four packs through
`nav_theme`, buttons that toggle an item's `enabled`, add a badge and insert an
item before another (ids stay stable), and the `NavState` as JSON
(`serde`). Environment variables for reproducible screenshots:
`NAV_DEMO_PACK=<pack id>`, `NAV_DEMO_MODE=mini|hidden`, `NAV_DEMO_LONG=1`,
`NAV_DEMO_TOOLTIPS=1`.

## Features

Cargo feature `serde` derives `Serialize` / `Deserialize` for `NavState`,
`NavMode`, `NavId`, `NavStyle` and `Side`.
