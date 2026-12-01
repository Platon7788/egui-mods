# egui-test-rig

Headless test harness shared by the widget crates of this workspace. **Dev-only**:
add it to `[dev-dependencies]`, never to `[dependencies]`.

It replaces the per-crate copies of `struct Rig` that every test file used to
carry (context + `RawInput` + `run_ui` + `drop_without_applying_deltas` +
`Shape::Vec` flattening + click/key event literals). The small differences
between those copies — clock step, warm-up frame, modifier synchronization —
are explicit options here.

Depends on `egui` only, so any crate (including `egui-mods-core`) can use it
without a dependency cycle.

## Usage

```rust
use egui_test_rig::{ModifierSync, Rig, ev};
use egui::Modifiers;

let rig = Rig::new([400.0, 300.0])            // screen size in points
    .warmed_up()                               // one untimed empty frame first
    .dt(1.0)                                   // clock step per frame, seconds
    .sync_modifiers(ModifierSync::FromKeys);   // ModifiersChanged like a real backend

let mut rect = egui::Rect::NOTHING;
rig.frame(vec![], |ui| rect = ui.button("OK").rect);   // layout frame
let out = rig.frame(ev::click(rect.center(), Modifiers::NONE), |ui| {
    let _ = ui.button("OK");
});
assert!(out.has_text("OK"));
```

## `Rig`

| Builder | Effect |
|---|---|
| `Rig::new(size)` | fresh `egui::Context`; clock starts at 0 with step `DEFAULT_DT` (1/60 s); no warm-up; `ModifierSync::Off` |
| `Rig::with_context(ctx, size)` | same over an existing context |
| `.dt(secs)` | clock step per frame (long steps let tooltips / fade-ins finish in one frame; double-click needs < 0.3 s) |
| `.untimed()` | frames carry `RawInput::time = None` (egui advances its own clock by `predicted_dt`) |
| `.warmed_up()` | runs one untimed empty frame now so the context knows the screen and style |
| `.sync_modifiers(m)` | `Off`, `FromKeys` or `FromKeysAndPointer`: prepend `ModifiersChanged` taken from the first key (or pointer-button) event |
| `.with_accesskit()` | `Context::enable_accesskit` — `FrameOutput::accesskit_update` becomes `Some` |
| `.instant_animations()` / `set_instant_animations()` | `Style::animation_time = 0` in every theme of the context. For stands that check "the panel went quiet" with a frozen clock or within a couple of frames: since egui 0.38 hovering a `ScrollArea` or a resize line fades its highlight in by input time (`Ui::delayed_highlight`), which never finishes on a frozen clock. Prove separately, with the default style and a ticking clock, that the fade settles |
| `rig.resized(size)` | another rig over the same context with a copy of the clock and options |

Frames — every one returns a `FrameOutput`:

- `frame(events, |ui| ..)` — advance the clock by the current step;
- `frame_dt(dt, events, ..)` — one-off step (the default step stays);
- `frame_untimed(events, ..)` — `time = None`, clock not advanced;
- `settle(n, ..)` — `n` empty frames, output of the last one;
- `drag(from, to, steps, modifiers, ..)` — press frame, `steps` move frames
  (`ModifiersChanged` + `PointerMoved`), release frame;
- `fling(from, velocity, steps, modifiers, ..)` — a throw: press frame,
  `steps` frames moving at a constant `velocity` (points per second of the
  rig clock), then a release frame that still moves, so
  `PointerState::velocity` at release equals `velocity` (kinetic panning
  tests);
- `run(raw_input, ..)` / `input_at(time, events)` — full control over
  `RawInput`;
- free function `run_frame(&ctx, raw_input, ..)` for tests that own a bare
  `Context`.

Other accessors: `ctx()`, `size()` / `set_size()`, `screen_rect()`, `time()`,
`dt_secs()` / `set_dt()`, `predicted_dt()` / `set_predicted_dt()`,
`set_focused(bool)`.

`rig.set_focused(false)` keeps input unfocused across frames: it updates
`RawInput` focus without injecting pointer or key events.

`set_predicted_dt(seconds)` controls `RawInput::predicted_dt` independently
of the clock step, allowing repaint scheduling tests at 60 Hz, 30 Hz or slow
frame rates. The default remains `RawInput`'s 1/60 second. `input_at` and
generated frames use this value; `run` preserves the supplied raw input.
`resized` copies it independently. Values are deliberately passed through
without sanitizing NaN, infinity, zero or negative inputs, so tests can probe
invalid backend input.

**Texture deltas are cleared before a frame returns.** `TexturesDelta` panics
in `Drop` when unapplied; a failing `assert!` after `run_ui` used to turn
into a panic inside the panic. `FrameOutput` does not contain the deltas at
all.

## `FrameOutput`

Public fields `shapes`, `platform_output`, `viewport_output`,
`pixels_per_point`, plus queries:

- `flat()` / `flat_clipped()` — shapes with `Shape::Vec` expanded (with clip
  rects);
- `text_hits()` — `Vec<TextHit>` with public `text`, `pos`, `clip`, `color`
  (fallback color) and `galley`; `texts()`,
  `galleys()`, `find_text(s)`, `has_text(s)`;
- `rects()`, `rects_with_fill(color)`, `paths()`, `clip_rects()`;
- `commands()`, `copied_text()`, `cursor_icon()`, `accesskit_update()`,
  `repaint_delay()`.

## `ev` — synthetic input

`click`, `click_button`, `right_click`, `double_click` (two clicks in one
frame), `press`, `release`, `key` (press + release), `text`; single events
`pointer_button`, `key_event`, `wheel`.

## Notes on egui input

- Hover and clicks are computed against the **previous** frame's rectangles:
  run a layout frame before clicking something drawn for the first time.
- `InputState::modifiers` changes only on `Event::ModifiersChanged`; the
  modifiers inside key / pointer events do not update it.

See [CHANGELOG.md](CHANGELOG.md).
