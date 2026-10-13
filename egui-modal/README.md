# egui-modal

A clean modal dialog for [egui](https://github.com/emilk/egui) 0.36.

The built-in `egui::Modal` is a bare frame: no icon, no button set, no
hotkeys. This crate gives you a card with shadow and rounded corners, a dimmed
backdrop, an icon, buttons with Enter/Esc, a focus trap, scrolling of tall
content with an always-visible footer, a theme, and accessibility.

## Quick start

```rust
use egui_modal::{ButtonKind, Modal, ModalAction, ModalIcon};

let out = Modal::new("confirm_delete")
    .title("Удалить проект?")
    .icon(ModalIcon::Question)
    .open(&mut open)
    .show(ctx, |ui, m| {
        ui.label("Это действие невозможно отменить.");
        m.footer(
            ui,
            |ui, s| { let _ = s.button(ui, "Отмена", ButtonKind::Default).cancel(); },
            |ui, s| { let _ = s.button(ui, "Удалить", ButtonKind::Danger).primary(); },
        );
    });

match out.action {
    Some(ModalAction::Primary) => { /* удалить */ }
    Some(ModalAction::Cancel | ModalAction::Dismissed(_)) => { /* оставить */ }
    None => {}
}
```

> **The name `Modal` clashes with `egui::Modal`.** `use egui::*;` together
> with `use egui_modal::*;` fails with E0659 (ambiguous name). Import
> explicitly: `use egui_modal::{Modal, …};` — an explicit import shadows the
> glob.

## Features

- **Card and backdrop** in a single `Area`: the backdrop is guaranteed to be
  under the card. With several modals open, only the topmost one dims.
- **Buttons**: `m.button(ui, label, kind)` / `s.button(..)` in the footer →
  `.primary()` (Enter), `.cancel()`, `.plain()`; `.enabled(bool)` goes before
  the marker (validation: a disabled primary cannot be clicked and does not
  react to Enter). Width follows the text, at least 75 px; height 24 px.
- **Footer** `m.footer(ui, left, right)` — a symmetric layout
  (`egui::Sides`) that **does not scroll**: wherever it is called, the footer
  sits below the body. `s.dont_ask_again(ui, &mut flag, "Больше не спрашивать")`
  — a checkbox in the footer.
- **Height**: `.max_height(px)`, default "screen minus margins". A tall body
  scrolls (`ScrollArea`); the title and footer stay visible. NaN/∞/negative
  values are neutralized. Width is limited by the screen.
- **A long title** wraps to the card width in the card header; in the window
  header it is elided with `…`.
- **Window-style header** `.window_header(true)` (or `ModalTheme::header =
  ModalHeader::Window`): a compact 26 pt bar identical to the `egui-window`
  title bar (fill `ModalTheme::title_bg`, separator, 13.5 pt font, the same ✕),
  built from the shared `egui_mods_core::chrome` metrics. `.title_icon(glyph,
  FontId)` puts an icon-font glyph before the title in either header style.
  The default (`ModalHeader::Card`) is unchanged.
- **Scrollbar** of a scrolling body never overlaps content: the right padding
  lives inside the `ScrollArea` and is at least the bar footprint when the body
  scrolls; a body that does not scroll keeps the 16 pt padding.
- **Keys**:
  - Enter presses `.primary()` if focus is not on a widget of the card (a
    focused button handles Enter/Space itself: Tab to "Cancel" + Enter
    cancels), not in a text field (`.enter_when_typing(true)` allows it), and
    the primary is not `Danger` (`.enter_confirms_danger(true)` allows it). No
    suitable primary — Enter is not consumed.
  - Esc cancels (`.close_on_escape(false)` disables it). It first closes a
    popup open inside the card; with focus in a text field, the first Esc
    only drops the focus (`.esc_when_typing(true)` closes right away).
  - Keys of the opening frame and auto-repeat are ignored: the Enter that
    opened a dialog does not confirm it, and a held Enter does not run
    through a chain of dialogs.
  - Focused modal buttons accept fresh unmodified Enter/Space. Modified or
    repeated keys remain available to the host; pointer and accessibility
    clicks work independently of those keys.
  - Unmodified Enter/Esc go to the topmost modal only; modified chords remain
    available to the host. Native focus is required for modal keyboard actions.
    Button focus survives native blur/refocus; disabled content cannot become
    an Enter target.
- **Focus trap**: Tab/Shift+Tab cycle through the card's buttons and fields
  only (neither the backdrop nor the card itself takes focus); the topmost
  modal takes focus away from widgets below it. Focus the app requested for a
  field in the card before the first show is kept.
- **Initial focus** `.initial_focus(InitialFocus::…)`: by default "Cancel" if
  the primary is `Danger`. The focused button is outlined by a ring.
- **Outcome** `ModalOutcome`: `action: Option<ModalAction>` — one action per
  frame (`Primary`, `Cancel`, `Dismissed(Escape | Backdrop | CloseButton |
  Programmatic)`); when cancel and primary happen together, cancel wins; the
  flags `clicked_primary` / `clicked_cancel` are consistent and never both
  `true`; `was_open`, `still_open`, `value`.
- **Decision dialogs**: `close_on_backdrop` defaults to `true` (compatibility),
  so a click outside the card reads as Cancel. **For dialogs that carry a
  decision, turn it off** — a mis-click must not lose the choice. The preset
  `Modal::decision(id)` / `.decision_preset()` does
  `close_on_backdrop(false).close_button(true)`.
- **Closing**: a close cross `.close_button(true)` (theme color, default
  `rgb(220, 90, 90)`, 7 px, +20 % on hover), a click on the backdrop
  (`.close_on_backdrop`), programmatically `Modal::close(ctx, id_salt)`.
  Programmatic close requests repaint to wake an idle reactive event loop.
- **"Busy"** `.busy(true)`: a spinner in the title, buttons disabled; Esc,
  backdrop, cross and Enter do nothing.
- **Animation**: fade in and out (`.fade(bool)`, `ModalTheme::fade_time`).
  Negative durations disable animation; NaN/infinite durations use the default
  0.12 seconds. Native focus handling of custom modal button responses follows
  the workspace's pinned egui 0.36.2 response semantics.
  The fade-out is visible if `show` keeps being called after closing
  (`open(&mut false)`); the content is then drawn without input.
- **Theme** `ModalTheme` (`.theme(&t)`): backdrop, shadow, card, radii, fonts,
  button and icon colors, close cross, focus ring. Default —
  `ModalTheme::from_visuals` of the active style; from a theme palette —
  `egui_theme_kit::widgets::modal_theme` (feature `modal`). Button and glyph
  ink is chosen by maximum WCAG contrast (`egui_mods_core::color`); hover
  never drops contrast below 4.5:1.
- **Accessibility**: an AccessKit node with role `Dialog`, the modal flag and
  a label taken from the title.

## Paint order and app hotkeys

egui hands out input in paint order: code painted **before** the modal in the
same frame sees its Enter/Esc. Either paint modals at the start of the frame,
or mute your own hotkeys while a dialog is open:

```rust
if !egui_modal::is_blocking(ctx) {
    handle_app_shortcuts(ctx);
}
```

## API

Focused buttons use the shared core fake-click filter: only fresh, unmodified
Enter/Space activates them; rejected chords and repeats remain in input.
The modal additionally requires native focus for all button actions, including
pointer and AccessKit clicks, while preserving remembered logical focus.

- `Modal::new(id_salt)`, `.title`, `.icon`, `.width`, `.max_width`,
  `.max_height`, `.open(&mut bool)`, `.close_on_backdrop`,
  `.close_on_escape`, `.enter_when_typing`, `.esc_when_typing`,
  `.enter_confirms_danger`, `.close_button`, `.busy`, `.fade`,
  `.initial_focus`, `.window_header`, `.title_icon`, `.theme`, `.show(ctx, |ui, m| …) -> ModalOutcome<R>`.
- `Modal::close(ctx, id_salt)`, `is_blocking(ctx)`.
- `Modal::decision(id_salt)`, `.decision_preset()`; for app tests
  `Modal::close_button_id(id_salt)`, `Modal::close_button_rect(ctx, id_salt)`,
  `Modal::card_rect(ctx, id_salt)`.
- Inside the closure: `m.button`, `m.footer`, `m.is_busy()`; in the footer —
  `s.button`, `s.dont_ask_again`.
- `ModalTheme::from_visuals`, `ModalTheme::button_colors`
  (→ `ButtonColors`), `ModalTheme::icon_colors`; `CLOSE_RED` — the default
  close-cross color.
- Types: `ModalHeader` (`Card`, `Window`), `ModalOutcome`, `ModalAction`, `DismissReason`, `ModalIcon`,
  `ButtonKind`, `InitialFocus`, `ButtonHandle` (`.enabled`, `.primary`,
  `.cancel`, `.plain`), `FooterButtonHandle` (alias of `ButtonHandle`),
  `ModalMediator`, `FooterSide`.

## Demos

`cargo run -p egui-modal --example modal-demo`;
`cargo run -p egui-modal --example modal-header-compare [card|window|scroll]` —
the modal header next to an `egui-window` of the same theme.

## Non-goals

- Not a general-purpose window — no dragging or resizing (use
  `egui::Window` / `egui-window` for that).
- No mnemonics and no prebuilt button sets.
