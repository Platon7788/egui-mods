# egui-nav

A navigation panel for [egui](https://github.com/emilk/egui) 0.38: `Sidebar`,
`Rail` and `Switcher` sharing one data model and one icon axis.

Work in progress: `Sidebar` (stage 1) has three modes (`Expanded`, `Mini` icon
rail, `Hidden`), groups, nested items, badges, a pinned bottom group, item
shortcuts, a single-Tab-stop keyboard model and AccessKit. `Rail` (stage 2) is a
section rail with the tree panel of the active section; both views can reorder
`draggable` items and groups by drag-and-drop (opt-in; the app applies the
order). Both run on the same `Nav` and `NavState`, so you can switch the view
without losing selection or expansion. The theme bridge (`egui-theme-kit`,
feature `nav`) covers both. `Switcher` (stage 3) is a flat,
filterable list of the same items with a recent block, a hint bar and a
`Ctrl+K` focus shortcut (see "`Switcher`"); it shares the `Nav` and `NavState`
with the other two views.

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
| `Group<A>` | Title + items; `.item .icon .action .badge .collapsible .with_id .draggable`. An empty title (`Group::new("")`) has no header row and is always expanded (meant for `pinned_bottom`) |
| `Item<A>` | Label + action; `Item::container(label)` only expands. `.icon .badge .shortcut .selectable .enabled .visible .child .with_id .draggable .accepts_drop`. A rail tooltip shows the label (there is no separate tooltip text). `.selectable(false)` makes it a button: the action comes back, the selection and its mark stay where they were |
| `Glyph` | Icon glyph text + optional `FontId` (`Glyph::MAX_SIZE` = 16 pt; larger is clamped) and optional `.color(..)` — a tint at rest and when selected; hover and disabled keep the style colours |
| `Badge`, `BadgeKind` | `Badge::count(n)` / `Badge::dot()` with `.warning()` / `.critical()` |
| `NavId` | Item identity: explicit `with_id`, or the label path (`Analysis/Frames`, repeats get `#1`, `#2`; see "Ids") |
| `NavState` | Selection, expanded items and groups, mode, width and active `Rail` section per view, `Switcher` recent items; `selected / select / select_none / is_open / set_open / is_group_open / set_group_open / mode / set_mode / width / set_width / section / set_section / clear_section / recent / push_recent / clear_recent`. `set_width` ignores `NaN`, infinities and negatives |
| `NavMode` | `Expanded` (default), `Mini`, `Hidden` |
| `NavStyle`, `Side` | Metrics and colours (`from_visuals`; every number is sanitised; `corner_radius` of rows/buttons/field/tooltip, `marker_width` of the selection mark — `0` hides it; `bg_opacity` — panel background opacity `0..=1`, icons/text/rows stay opaque, default `1`), `Left` / `Right`. `NavStyle` is `#[non_exhaustive]`: start from `from_visuals` (or `nav_theme`) and assign fields |
| `Sidebar` | The view: `Sidebar::new(id_salt)`, `show(ui, &nav, &mut state) -> NavOutput<A>` |
| `Rail` | Section rail: `Rail::new(id_salt)`, `show(ui, &nav, &mut state) -> NavOutput<A>` (see "`Rail`") |
| `Switcher` | Flat filterable list: `Switcher::new(id_salt)`, `show(ui, &nav, &mut state) -> NavOutput<A>` (see "`Switcher`") |
| `NavOutput<A>` | `action`, `selected_changed`, `mode_changed`, `width`, `used_rect`, `reorder`, `dismissed` (`#[non_exhaustive]`: read the fields, only the views build it) |
| `Reorder`, `DropPosition` | A dropped move: `moved`, `target`, `position` (`Before` / `After` / `Into`); see "Reordering" |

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
| `.auto_hide(bool)` | off | In `Hidden` a 4 pt edge zone brings back the last visible mode on hover; it does not hide again — the app sets `Hidden` |
| `.tooltips_in_mini(bool)` | off | Item name tooltip on the content side of a rail row |
| `.reorder(bool)` | off | Drag-and-drop reordering of `draggable` items and groups, reported in `NavOutput::reorder` (see "Reordering") |

### `Rail`

A strip of section icons, `mini_width` wide, on the same icon axis as
`Sidebar`, plus the tree panel of the active section next to it. Every
(non-pinned) `Group` is a section: its `icon` (or the first letter of its
title), its `badge` as a dot, its `action`. Items of the pinned bottom group
are action buttons pinned to the bottom of the rail. The rail sits at the
outer edge (`side`), the panel on the content side; with `Side::Right` the
view is aligned to the right edge of its `Ui`.

- **Click / Enter / Space on a section** makes it active
  (`NavState::section(view)`, stored per view key) and selects its first
  visible, enabled item with an action (pre-order), returning that action; a
  section without such items returns the group's own `action` and selects the
  group id. If the selected item already lies in that section, the selection
  is kept and no action is returned (re-clicking a section does not reset the
  choice made in its tree). A section with no visible enabled item and no
  action is shown but disabled.
- **Active section when unset**: the section of the selected item, else the
  first enabled section. `set_section` with an id that is not an enabled
  section is ignored the same way; `clear_section` returns to the default.
- **Pinned buttons** select their item and return its action without changing
  the active section; a pinned item without an action (a container) is
  disabled.
- **Selection mark** (2 px at the outer edge) sits on the section of the
  selected item (also when another section is active), or on the pinned
  button; with no (or a stale) selection, on the active section. The selected
  row in the panel has its own mark.
- **Tree panel** (`panel(true)`, the default, in `Expanded`): a header with
  the section title, then the section's children of any depth — no group
  header row, expanded by click and arrows. Expansion lives in
  `NavState::open`, so it survives switching sections and is shared with a
  `Sidebar` on the same state. Selection, actions and keys work as in
  `Sidebar`. With a panel the rail has a `header_height` cell on top, level
  with the panel header.
- **Modes** (`NavState::mode(view)`): `Expanded` is rail + panel, `Mini` is
  the rail only, `Hidden` draws nothing (a 4 pt zone with `auto_hide`). With
  `panel(false)` `Expanded` is the rail only too. Mode changes animate the
  width like `Sidebar`.
- **Keyboard**: the rail and the panel are two Tab stops (rail first; the
  panel collapse button, if any, is its own stop like in `Sidebar`). Tab
  lands on the rail row with the selection mark, else the active section; in
  the panel on the selected row, else the first one. Up/Down/Home/End and
  Enter/Space inside each; Left/Right in the panel collapse/expand and go to
  the parent. `Right` on the rail moves into the panel; `Left` on a top-level
  panel row with nothing to collapse, and `Esc` in the panel, return to the
  marked rail row. If the panel disappears with the focus inside, the focus
  moves to the rail; if the focused panel row disappears otherwise (hidden,
  collapsed by the app, another section made active by a shortcut or the
  app), the focus moves to its nearest visible ancestor, else to the panel's
  Tab stop. Clicking while the focus is in the view moves the focus to the
  clicked row.
- **Shortcuts** work like in `Sidebar`, in every mode; a shortcut of an item
  in another section also makes that section active.
- **AccessKit**: sections are `Role::Tab` inside one `Role::TabList`
  (`selected` on the active one), pinned buttons are `Role::Button` (no
  `selected`), panel rows are `Role::TreeItem` inside a `Role::Tree` named
  after the section.
- **Width**: `NavState::width(view)` is the **panel** width (without the
  rail), clamped to `min_width..=max_width` at read time (default
  `NavStyle::width`). `NavOutput::width` is the total wanted width:
  `mini_width + panel width` in `Expanded`, `mini_width` in `Mini`, 0 (or the
  4 pt zone) in `Hidden` — independent of the `Ui`, feed it back to your
  `Panel` exactly as with `Sidebar`.

| Builder | Default | Effect |
|---------|---------|--------|
| `.style(NavStyle)` | `from_visuals` of the `Ui` | Metrics and colours |
| `.side(Side)` | `Left` | Rail and selection mark at the outer edge; panel and tooltips on the content side |
| `.shortcuts(bool)` | **on** | Handle `Item::shortcut` (one view per `Nav`) |
| `.tooltips(bool)` | off | Section / button name tooltip (own layer, no repaint requests while shown) |
| `.panel(bool)` | on | Tree panel of the active section; `false` is the rail-only view |
| `.panel_collapsible(bool)` | off | A panel header button collapses the panel to the rail (`Expanded → Mini`), a button in the rail's top cell expands it; sets `mode_changed` |
| `.toggle_labels(collapse, expand)` | «Свернуть панель» / «Развернуть панель» | Accessible names of that button |
| `.resizable(bool)` | off | Drag the 4 pt outer edge of the panel in `Expanded`; the panel width is stored in `NavState` (mouse only, not a Tab stop) |
| `.snap(Option<f32>)` | none | Panel width step while dragging |
| `.auto_hide(bool)` | off | In `Hidden` a 4 pt edge zone brings back the last visible mode on hover; it does not hide again — the app sets `Hidden` |
| `.reorder(bool)` | off | Drag `draggable` sections among sections and `draggable` panel items within the tree or onto a section (see "Reordering") |

### `Switcher`

A search field on top and a flat list of the items **with an action** below
it, filling the given `Ui` (it does not own a `Panel`). Same `Nav`, same
`NavState`: the selection is shared with `Sidebar` / `Rail`.

- **Without a query** every visible item with an action is listed in source
  order; group titles and containers are dim captions (not selectable, not
  list options).
- **With a query** only matches are listed, without captions; each row shows
  the item's ancestor path (group, containers, joined by ` / `) dimmed after
  the label. Matching is case-insensitive per character (full Unicode
  lowercase of each `char`, so highlight ranges stay on the original
  characters), on the label and on the path; every whitespace-separated word
  must match (AND). Order is deterministic: a label match at the start of the
  label or of a word first, then by match position, then source order. The
  matched characters of the label are drawn in the `accent` **text** colour —
  no fill. An empty or whitespace-only query lists everything.
- **Disabled items** (and items under a disabled parent) are listed dimmed,
  are not selectable and are skipped by the cursor.
- **Selecting**: click a row, or `Enter` in the field, selects the item and
  returns its action (`NavOutput::action`). The selected item keeps its fill
  and 2 px mark; filtering never changes the selection.
- **Keyboard**: the field is the only Tab stop; the list is one cursor (1 px
  accent ring inside the row, shown while the field has focus). In the field:
  `Up`/`Down` move the cursor (it stops at the ends), `Ctrl+Home`/`Ctrl+End`
  jump to the first/last selectable item (plain `Home`/`End` stay with the
  text), `Enter` selects (focus and query stay), `Esc` clears the query and a
  second `Esc` leaves the field and sets `NavOutput::dismissed` for that frame
  (close the palette on it). When the query changes the cursor goes to the
  first selectable match; with an empty query it starts on the selected item.
  The cursor row is scrolled into view.
- **No result**: a dim message, `Enter` does nothing.
- **Focus shortcut**: `Ctrl+K` (`Cmd+K` on macOS) focuses the field from
  anywhere, also while another text field has focus (the shared
  `consume_first` policy: `Ctrl` shortcuts the field does not need and function
  keys fire there, typing keys do not). It is checked before the item shortcuts. Change it with
  `.focus_shortcut(Some(..))`, turn it off with `.focus_shortcut(None)`.
- **Focus from the app**: `switcher.request_focus(&ctx)`, also before the
  first `show`. In the pass that opens a window or a modal card egui measures
  the content disabled and drops the focus, so the request (and the focus
  shortcut) waits for the first pass in which the view is enabled.
  `switcher.field_id()` is the `Id` of the text field.
- **Recent**: selecting an item by click or `Enter` puts it first in
  `NavState::recent()` (no duplicates, trimmed to `recent_limit`; the app can
  also call `push_recent` / `clear_recent`, and the list is serialised with the
  state — older saved states without it load with an empty list). While the
  query is empty a "Недавние" block above the full list shows the recent items
  that are still in the `Nav`, visible and enabled; the full list below is
  unchanged, so an item can appear in both. The cursor moves through the block
  like through any rows; the selection mark is shown only in the full list.
  `.recent_limit(0)` turns the feature off (nothing is recorded, no block).
  Stale ids are not pruned from the state; with the default limit they take
  slots until pushed out by new selections.
- **Cost**: only the visible rows are laid out (the list is virtualised). The
  filter is linear in the total label length and its result is cached in egui
  memory, recomputed only when the query text, the item ids / paths / action
  presence (a hash of them is checked every frame) or the shown recent items
  change, so a changed `Nav` never shows a stale list. Every frame the
  switcher draws (hover, typing) walks the `Nav` exactly once, O(items) (see
  "Cost per frame").
- **AccessKit**: the field is a `TextInput` named by the placeholder, with
  `active_descendant` on the cursor row; the list is a `ListBox` of
  `ListBoxOption`s (`selected`, disabled); the empty-result message is a
  `Label`. Rows scrolled out of view are not in the tree.
- **Idle**: no repaint requests, also while the field has focus: the switcher
  draws a steady (non-blinking) text cursor, because egui's blinking cursor
  wakes the app twice a second, so a focused palette costs zero frames at idle.

| Builder | Default | Effect |
|---------|---------|--------|
| `.style(NavStyle)` | `from_visuals` of the `Ui` | Metrics and colours (`row_height` for the field and rows, icon axis as everywhere) |
| `.placeholder(text)` | «Перейти…» | Hint in the empty field, also its accessible name |
| `.empty_label(text)` | «Нет совпадений «{}»» | No-result message; the first `{}` is replaced by the trimmed query |
| `.shortcuts(bool)` | **on** | Handle `Item::shortcut` (one view per `Nav`) |
| `.hint_bar(bool)` | off | A bottom bar with key hints |
| `.hint_label(text)` | «Up/Down: выбор   Enter: открыть   Esc: сброс» + «Ctrl+K: поиск» if a focus shortcut is set | Text of that bar (keep to glyphs your fonts have); `{shortcut}` becomes the focus shortcut |
| `.focus_shortcut(Option<KeyboardShortcut>)` | `Ctrl+K` | Shortcut that focuses the field; `None` — none |
| `.recent_limit(usize)` | 5 | Size of the "Recent" block; `0` turns it off |
| `.recent_label(text)` | «Недавние» | Title of that block |

`NavOutput::width` is the width of the `Ui` the switcher filled (no
animation, no repaint requests); `mode_changed` is always `false`.

## Behaviour

- **`Side::Right` and the icon axis.** The icon axis is always measured from
  the panel's **left** edge (`row.left() + mini_width / 2`), also on a
  right-docked panel; `Side::Right` moves the selection mark, the collapse
  chevron, the resize edge and the popup/tooltip side to the outer (right)
  edge. While the `Sidebar` width animates, rows are laid out at the target
  width anchored to the outer edge and cut at the inner one (like the `Rail`
  panel), so the selection mark, badges and chevrons stay visible; the icons
  then move with the inner edge. At rest, in both `Expanded` and `Mini`, the
  icons are on the same axis relative to the panel. Known limitation: the
  axis is not mirrored for `Side::Right`.

- **Modes** are stored per view in `NavState` (`set_mode(view, mode)`; the view
  key is the `Sidebar::new` salt, `Sidebar::new("main")` is `"main"`). The width
  change between modes is animated and stops by itself.
- **Mini** keeps icons on the same axis as in `Expanded`; labels and numeric
  badges are hidden (a count becomes a dot), group headers become a thin
  separator, an item without an icon shows the first letter of its label, and a
  selected nested item marks its top-level ancestor. Children of an item open
  in an `egui::Popup` list (click, `Right`, `Enter`; `Esc` returns focus to the
  rail). `Left`/`Right` never change the panel width: in `Mini` `Right`
  (or `Enter`) opens the children list and `Left` closes it; an item without
  children does nothing on `Right`.
- **Keyboard focus survives vanishing rows.** If the focused row disappears
  without a key (the app hides the item, collapses its group or branch, or
  switches to `Mini` while the focus is on a nested row), the focus moves to
  the nearest visible ancestor row, else to the panel's Tab stop — it is not
  lost until the next click. A focus elsewhere in the window is never pulled
  back.
- **Shortcuts and two views.** `Item::shortcut` works globally, like a click:
  the item is selected and its action comes back in `NavOutput::action`. It
  fires in every mode (also `Mini` and `Hidden`) and for items in collapsed
  groups or branches; disabled and invisible items, and anything under a
  disabled or invisible parent, do not fire; a container is never selected and
  its shortcut is left to other widgets. Parsing is shared with `egui-menu`
  (`egui_mods_core::shortcut::consume_first`): more Alt/Shift first,
  `Ctrl+C/X/V` via `Event::Copy/Cut/Paste`, a focused `TextEdit` keeps
  the keys it needs (typing, editing, cursor movement) while function keys such
  as `F5` still fire. A shortcut also closes an
  open `Mini` children list. A shortcut can select an item inside a collapsed
  group or branch: the selection is stored, but in `Expanded` no row shows the
  mark until the branch is opened (in `Mini` the top-level ancestor is
  marked). **One view per `Nav` owns the shortcuts:** when two views show the
  same `Nav`, give the second one `.shortcuts(false)`; otherwise the view
  drawn first in the frame takes the shortcut (it fires once, never twice).
- **Ids.** Without `with_id` the id is the path of labels from the root, so
  inserting an unrelated sibling keeps selection and expansion. Within a
  label `\`, `/` and `#` are escaped (`\\`, `\/`, `\#`), so a group `A/B` and
  item `B` of group `A`, or a label `Files#1` and the second `Files`, never
  share an id; the repeat number of a parent stays in its children's ids
  (`A#1/Files`). After a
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
  `tooltips_in_mini`, `reorder` are off by default; with them off the panel
  behaves as if they did not exist. The same holds for `Rail`'s
  `panel_collapsible`, `resizable`, `snap`, `auto_hide`, `tooltips` and
  `reorder`.
- **Idle cost.** No repaint requests while idle; only `animate_*` while a
  value moves, plus one frame after the wanted width changes. A mouse button
  held still over a rail row schedules no tooltip wake-ups.
- **Cost per frame.** Every view walks the `Nav` once per drawn frame
  (O(items + label length); repeat numbers of long sibling lists use a hash
  map, the duplicate-id check runs only in debug builds); item shortcuts,
  keyboard, clicks and drag-and-drop reuse that walk, and a `Sidebar` in
  `Hidden` walks only on frames with a key press. Frames without a key press
  do not even collect shortcut candidates. Measured in a debug build, 320×400
  window: 1000 items (10 groups) — `Sidebar` ≈ 9 ms (draws every row), `Rail`
  ≈ 3 ms, `Switcher` ≈ 2.5 ms per frame; 10 000 siblings in one group —
  `Sidebar`/`Rail` ≈ 95 ms, `Switcher` ≈ 23 ms (before: 0.75–1.5 s).

### Reordering

Off by default, and opt-in twice: the view needs `.reorder(true)` **and**
each node its own flag — `Item::draggable(true)` / `Group::draggable(true)`
(both default `false`). Without `.reorder(true)` the flags do nothing: rows
get no drag sense, no state is kept and nothing extra is drawn.

- **The crate never changes your `Nav`.** A drop is reported once, in
  `NavOutput::reorder` of the release frame, as
  `Reorder { moved, target, position }`; apply it to your model yourself.
  Selection, expansion and the active `Rail` section are not touched. Ids
  without `with_id` are label paths, so moving an item to another group
  changes its id (and the selected/expanded state stored under the old one):
  give draggable items `with_id` if that matters.
- **Gesture.** Press on a draggable row and move past egui's drag threshold;
  below it the press is an ordinary click (selects, expands). While dragging
  the dragged row is dimmed, the cursor is `Grabbing`, and the drop place is
  marked in `NavStyle::accent` without any fill: a 2 px line inside the target
  row band (`Before` at its top, `After` at its bottom) or a 1 px outline
  inside the row (`Into`); while a drag is in progress the keyboard focus ring
  is hidden, so the drop mark is unambiguous. `Esc` cancels; releasing over no valid target, a
  secondary-button release or the window losing focus report nothing; if the
  dragged node disappears from `Nav` mid-drag the drag is cancelled silently.
  Near the top/bottom edge of a scrolling list the list scrolls (faster
  closer to the edge; no repaint requests at the scroll limit).
- **Items** move within their group, across groups and into containers. On an
  item row: a container (`Item::container` or an item with children) splits
  into top quarter `Before`, middle `Into`, bottom quarter `After`; other
  items split into halves `Before` / `After`. On a group row (a `Sidebar`
  group header, a `Rail` section) the whole row is `Into` that group (where
  among its items is your choice — typically the end). Not targets: the item
  itself and its subtree, disabled rows, items with `accepts_drop(false)` (no
  `Before`/`After` either). `Before`/`After` that would not change the order
  (e.g. right after the previous sibling) are still reported.
- **Groups** (`Group::draggable`) move among groups: over any row of another
  group (in `Rail` only over the section rail), `Before` in the upper half of
  that group's band, `After` in the lower half; never `Into`.
- **Pinned bottom group** never moves and by default takes no part: its items
  are neither dragged nor targets. `Group::draggable(true)` on the pinned
  group lets its items join (sources with `Item::draggable`, targets by
  `accepts_drop`).
- **Empty `Rail` section.** A section whose last item was moved out has no
  enabled item, so it is disabled and is not an `Into` target: an item cannot
  be dragged back into it (the app can still move one in through its model).
- **Not covered:** items inside the `Mini` children popup are not draggable;
  dragging between different views/panels is not supported; keyboard-only
  reordering is not implemented (possible opt-in future work).

#### Applying a reorder

The crate only reports the drop. A typical app keeps the order in its own data
(a list of ids per section) and rebuilds the `Nav` from it every frame, with
`with_id` on every reorderable node so selection and expansion survive a move:

```rust
let out = Rail::new("main").reorder(true).show(ui, &nav, &mut state);
if let Some(Reorder { moved, target, position }) = out.reorder {
    // Remove `moved` from its place in your model, then put it
    // before / after / inside `target`.
    model.move_node(&moved, &target, position);
}
// next frame: nav = model.nav()  (Item::new(..).with_id(..).draggable(true))
```

`examples/demo/model.rs` is a complete implementation (items inside groups and
containers, whole sections).

### One state, two views

`Sidebar` and `Rail` read the same `NavState` (selection, expansion; mode and
width per view key). Showing `Sidebar::new("main")` or `Rail::new("main")` on
the same `Nav` and `NavState` switches the view without losing the selection
or the opened items. Note the width meaning differs: `NavState::width` is the
whole sidebar for `Sidebar` but only the panel for `Rail`; the panel width
fed back from `NavOutput::width` is the total in both.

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

A view selector (`Sidebar` | `Rail` | `Switcher`) on one `Nav` and one `NavState`, left or
right, with the width fed back from `NavOutput::width` into a margin-free
`Panel`; mode radio, toggles for every builder (`Rail`: `panel`,
`panel_collapsible`, `tooltips`; shared: `reorder`, `resizable`, `snap`,
`auto_hide`, `shortcuts`; `Switcher`: `hint_bar`, recent on/off and a button
that clears them), a theme selector over the four packs through
`nav_theme`, buttons that toggle an item's `enabled`, add a badge and insert an
item before another (ids stay stable), and the `NavState` as JSON (`serde`).
With `reorder` on, some items and two sections are `draggable`, others are
fixed (per-node control), items with children ("Файлы" and the container
"Архив") take items inside; "Сбросить порядок" restores only the order; the
app applies each `NavOutput::reorder` to its own model and shows the last
event. The code is split into `examples/demo/{main,app,model}.rs`.
Environment variables for reproducible screenshots: `NAV_DEMO_PACK=<pack id>`,
`NAV_DEMO_VIEW=rail|switcher`, `NAV_DEMO_MODE=mini|hidden`, `NAV_DEMO_SIDE=right`,
`NAV_DEMO_REORDER=1`, `NAV_DEMO_COLLAPSIBLE=1` (`Rail` `panel_collapsible`),
`NAV_DEMO_LONG=1`, `NAV_DEMO_TOOLTIPS=1`.

## Features

Cargo feature `serde` derives `Serialize` / `Deserialize` for `NavState`,
`NavMode`, `NavId`, `NavStyle` and `Side`.
