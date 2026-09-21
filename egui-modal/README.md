# egui-modal

An elegant modal dialog for [egui](https://github.com/emilk/egui) 0.36.

The stock `egui::Modal` gets you a floating window with no shadow, no
symmetric button layout, and no icon slot. This crate gives you a card
with a shadow and rounded corners, a proper dim backdrop, an icon, a
button size of 75 × 24 (like the OS), and Enter/Esc hotkey bindings.

## Features

- Backdrop dim covers the entire viewport; the card is guaranteed to be
  drawn **above** it (single-`Area`, paint order is explicit).
- Icon slot: `Info` / `Success` / `Warning` / `Error` / `Question`, drawn
  as a colored circle glyph.
- Buttons via `mediator.button(ui, label, ButtonKind)` returning a handle
  that lets you mark the button as `.primary()` (Enter triggers it),
  `.cancel()` (Esc triggers it), or `.plain()`.
- `mediator.footer(ui, left, right)` splits the footer via `egui::Sides`
  so buttons sit symmetric distance from their respective edges.
- Uniform `75 × 24 px` button size (not "fills the row" like the stock
  ones).
- Close-on-backdrop click, gated by `.close_on_backdrop(bool)`.
- **Focus trap** — the card registers itself as egui's modal layer
  (`Memory::set_modal_layer`), so Tab and clicks stay inside it.
- **Keys are consumed, and only by the top modal.** Esc and Enter go
  through `InputState::consume_key`: a window behind the card never reacts
  to the same press. Esc is ignored while a popup is open, and can be
  turned off with `.close_on_escape(false)`.
- **Enter yields to text input.** With a `TextEdit` focused inside the
  card, Enter belongs to the field; `.enter_when_typing(true)` gives it
  back to the primary button.
- **Bounded height** — `.max_height(px)`, default "screen minus margins".
  Content that fills the available height (`ScrollArea::auto_shrink(false)`,
  `set_min_height(available)`) no longer grows the card frame by frame.
- `ModalOutcome::was_open` means "was open at the start of this frame";
  `still_open` means "open after it". Esc and a backdrop click also set
  `clicked_cancel`, even without a `.cancel()` button.

## Quick start

```rust
use egui_modal::{ButtonKind, Modal, ModalIcon};

let mut open = true;

// inside egui closure:
let out = Modal::new("confirm_delete")
    .title("Удалить проект?")
    .icon(ModalIcon::Question)
    .open(&mut open)
    .show(ctx, |ui, m| {
        ui.label("Это действие невозможно отменить.");
        m.footer(ui,
            |ui, s| { let _ = s.button(ui, "Отмена", ButtonKind::Default).cancel(); },
            |ui, s| { let _ = s.button(ui, "Удалить", ButtonKind::Danger).primary(); },
        );
    });

if out.clicked_primary { /* delete */ }
if out.clicked_cancel  { /* keep */ }
```

## API surface

- `Modal::new(id_salt)` — start.
- `.title(...)`, `.icon(...)`, `.width(f32)`, `.max_width(f32)`,
  `.open(&mut bool)`, `.close_on_backdrop(bool)`.
- `.show(ctx, |ui, m| { ... }) -> ModalOutcome<R>` with fields
  `was_open`, `clicked_primary`, `clicked_cancel`, `value: Option<R>`.
- Inside the closure: `m.button(...)`, `m.footer(...)`.

## Design notes

- **Backdrop-above-card bug** avoided by using a single `Area` and painting
  the backdrop, then the card frame, into its paint queue in order.
  Splitting the two into separate `ctx.layer_painter(...)` layers doesn't
  guarantee z-order within the same `Order`.
- **`75 × 24`** is what most desktop OSes use for standard dialog buttons.
  You get it by default; the label is centered by `Galley::mesh_bounds`,
  not the bounding box, so cap-only text ("Ок") lines up visually.

## Non-goals

- Not a general-purpose window — no drag, no resize. Use `egui::Window`
  for that.
- No animation. If you need a fade-in, consumer code can drive the alpha
  yourself.
