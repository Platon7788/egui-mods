# egui-menu

A menu bar for [egui](https://github.com/emilk/egui) 0.38 built on top of the
stock `egui::Popup` / `SubMenuButton` — egui already provides drop-down menus,
submenus, arrow-key navigation inside a menu and AccessKit; this crate adds what
it lacks:

- **Data instead of callbacks.** A menu is a tree of `Menu` / `Entry` / `Item`
  carrying *your* action type `A`; `MenuBar::show` returns the chosen action
  (mouse, keyboard or shortcut). No boxed closures, nothing silently lost on
  `Clone`.
- **Overflow.** Menus that do not fit move into a `…` button; when not even one
  fits, into a hamburger. The layout is the pure function `fit` — checked
  against a brute-force oracle in the tests.
- **Windows-style keyboard (opt-in: `.alt_activation(true)`).** A tap on `Alt`
  (or a clean `F10`) activates the bar, `Down` / `Up` open the menu and enter
  its first / last item, `Left` / `Right` move between menus (wrapping, also
  from an item inside an open menu), `Esc` closes the menu and a second `Esc`
  gives the focus back to the widget that had it. `Alt+key`, `Alt+Shift`,
  `Alt+Tab`, `Alt+wheel`, `Ctrl+Alt` and `Shift+F10` do not activate the bar;
  moving the focus elsewhere (a click into a text field, `Tab`) ends the mode
  without stealing the focus back.
- **Shortcuts** fire whether or not the item is visible (it may sit in `…`),
  skip disabled items and menus and prefer the most specific modifiers
  (`Ctrl+Shift+S` is not eaten by `Ctrl+S`; declare them with
  `Modifiers::COMMAND`, which is what egui-winit reports). `Ctrl+C/X/V` are
  matched against `Event::Copy/Cut/Paste` (egui-winit sends no `Event::Key`
  for them). While a text field has the focus, modifier-less shortcuts and the
  keys the field owns (`Ctrl+Z/Y/A/C/X/V`, arrows, Home/End, Backspace/Delete,
  Enter, Tab …) are left to the field.
- **Rich items, all opt-in.** Check marks and radio dots, an icon, a counter
  with a warning / critical tone, a hover hint that also works on a disabled
  item (say *why* it is disabled), a custom key label, a key label that is shown
  but does not trigger. Labels line up as soon as one item of a menu has a mark
  or an icon; a menu without them has no extra column.
- **Overlay skin.** `MenuBar::skin(&OverlaySkin)` paints drop-downs, submenus
  and hints like the panels of `egui-popup` and `egui-hint`.
- **Idle costs nothing.** No timers or unconditional repaints; only egui's own
  colour fade (`animate_bool_with_time`) asks for frames, and stops by itself.

State changes are shown by text colour inside the button's shape — no accent
fill, no highlight outside the widget. A focused button gets a thin underline.

## Quick start

```rust,no_run
use egui::{Key, KeyboardShortcut, Modifiers};
use egui_menu::{Item, Menu, MenuBar};

#[derive(Clone, PartialEq)]
enum Act { Open, Quit }

fn menus() -> Vec<Menu<Act>> {
    vec![Menu::new("File")
        .item(Item::new("Open", Act::Open)
            .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::O)))
        .separator()
        .item(Item::new("Quit", Act::Quit))]
}

fn ui(ui: &mut egui::Ui, menus: &[Menu<Act>]) {
    if let Some(action) = MenuBar::new("main").show(ui, menus).action {
        match action {
            Act::Open => { /* ... */ }
            Act::Quit => { /* ... */ }
        }
    }
}
```

Keep the `Vec<Menu<A>>` in your app state (building it every frame also works,
it is just a few strings). `MenuBar::new(id_salt)` identifies the bar; the
keyboard state lives in egui memory under that id.

### In a title bar

The bar knows nothing about windows. Put it into any `Ui` — for a borderless
window, into the slot of `egui_host::chrome::title_bar_with`; see the
`egui-host` demo (`cargo run -p egui-host --example demo --release`). The bar is
no taller than the `Ui` gives it and no wider than `ui.available_width()`.

## API

| | |
|---|---|
| `Menu::new(label)` `.item(..)` `.submenu(..)` `.separator()` `.enabled(..)` `.with_id(..)` | the tree; submenus nest to any depth |
| `Item::new(label, action)` `.shortcut(..)` `.enabled(..)` | one entry |
| `Item` `.checked(bool)` `.radio(bool)` | a check mark / radio dot; the state is yours, choosing the item returns its action |
| `Item` `.icon(..)` `.badge(..)` `.hint(..)` | an icon (`RichText`, e.g. an `egui_icons::Icon`), a counter (`12` or `Badge::count(12).warning()`), a hover hint |
| `Item` `.shortcut_text(..)` `.shortcut_active(bool)` | a custom key label; `false` keeps the label but leaves the key to its current owner |
| `MenuBar::new(salt)` `.style(..)` `.skin(..)` `.alt_activation(bool)` `.shortcuts(bool)` `.overflow_label(..)` | the bar; `show` → `MenuOutput { action, used_width, overflow, active }` |
| `MenuStyle::from_visuals(..)` | colours (`fg`, `fg_hover`, `fg_disabled`) and metrics (`height`, `font_size`, `padding_x`, `gap`, `fade`) |
| `consume_shortcuts(ctx, &menus)` | shortcuts without a bar on screen |
| `fit(widths, gap, avail, overflow_w)` | the overflow layout, pure |
| `AltTracker` | the "Alt pressed and released with nothing in between" state machine |

`Alt` / `F10` activation is **off by default**: it is a global keyboard grab (Alt
is a gesture modifier in some apps, `F10` is "step over" in debuggers, and two
bars on one `Context` would both react to one tap). Turn it on with
`.alt_activation(true)` for the window's main menu.

## Notes

- egui 0.37 reports modifier keys as `Event::Key` (`AltLeft`, …) *and* as
  `ModifiersChanged`; the Alt tracker ignores the Alt key events themselves and
  treats every other key, text, or pointer press as "something in between".
- On `Esc` egui clears the focus at the start of the pass, so "the focus was on
  a bar button" is remembered from the previous frame.
- Menu ids come from the label (plus the repeat number) or `Menu::with_id`, not
  from the position: an open menu stays the same when menus are inserted before
  it. Two bars with the same `id_salt` in one `Context` (e.g. two viewports)
  would share state — give them different salts.
- Punctuation keys are labelled with the sign (`Ctrl+,`, not `Ctrl+Comma`);
  arrows and the rest stay words, as their symbols may be missing from a font.
- Not yet: mnemonics (`&File`, `Alt+F`).
