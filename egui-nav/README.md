# egui-nav

A navigation panel for [egui](https://github.com/emilk/egui) 0.37: `Sidebar`,
`Rail` and `Switcher` sharing one data model and one icon axis.

Work in progress: `Sidebar` is available (rows, groups, selection, keyboard
with a single Tab stop, AccessKit, scrolling with a pinned bottom group) in
three modes: `Expanded`, `Mini` (an icon rail) and `Hidden`, with item
shortcuts. The theme bridge, `Rail` and `Switcher` land in the following
stages.

- Item shortcuts (`Item::shortcut`) work globally, like a click: the item is
  selected and its action comes back in `NavOutput::action`. They fire in every
  mode (also `Mini` and `Hidden`) and for items inside collapsed groups or
  branches; disabled and invisible items, and anything under a disabled or
  invisible parent, do not fire; a container (`Item::container`) is never
  selected and its shortcut is left to other widgets. The parsing policy is
  shared with `egui-menu` (`egui_mods_core::shortcut::consume_first`): more
  Alt/Shift first, `Ctrl+C/X/V` via `Event::Copy/Cut/Paste`, keys owned by a
  focused `TextEdit` and modifier-less shortcuts are left to the field.
  **One view per `Nav` owns the shortcuts:** when two views show the same
  `Nav`, give the second one `.shortcuts(false)` (on by default); otherwise
  whichever view is drawn first in the frame takes the shortcut.

- Modes are stored per view in `NavState` (`set_mode(view, mode)`); the width
  change between modes is animated with `animate_value_with_time` and stops
  by itself. `NavOutput::width` is the width the sidebar wants this frame,
  independent of the `Ui` it was given: feed it to your panel every frame
  (`Panel::exact_width(out.width)`), and it reaches its target even when the
  panel's inner `Ui` is narrower by the frame margins. When it changes, the
  sidebar requests a frame so the panel can apply it; a stable width costs no
  frames. `NavOutput::used_rect` is what was actually drawn.
- In `Mini` icons stay on the same axis as in `Expanded`; labels and numeric
  badges are hidden (a count becomes a dot), group headers become a thin
  separator, an item without an icon shows the first letter of its label, and
  a selected nested item marks its top-level ancestor. Children of an item
  open in an `egui::Popup` list (click, `Right`, `Enter`; `Esc` returns focus
  to the rail).
- `Hidden` draws nothing and reports zero width.
- Opt-in builders (all off by default): `.collapsible(true)` — a header button
  toggles `Expanded`/`Mini` and sets `NavOutput::mode_changed` (its
  accessible names default to Russian «Свернуть панель» / «Развернуть
  панель»; set your own with `.toggle_labels(collapse, expand)`);
  `.tooltips_in_mini(true)` — item names next to rail rows;
  `.resizable(true)` with `.snap(Some(step))` — drag the inner 4 pt edge; the
  width is clamped to `min_width..=max_width` and stored in `NavState` (the
  edge is mouse-only and is not a Tab stop);
  `.auto_hide(true)` — in `Hidden` a 4 pt zone at the edge brings back the
  last visible mode on hover.

- Icon centres sit on one vertical axis in every mode and at every depth.
- All numeric style fields are sanitised: `NaN`, infinities and negatives do
  not break the geometry.
- Optional capabilities are off by default.
- A group with an empty title (`Group::new("")`) has no header row and is
  always expanded; it is meant for `Nav::pinned_bottom`. Such a group's
  `Group::action` is unreachable in `Sidebar`.

Cargo feature `serde` derives `Serialize` / `Deserialize` for the style types.
