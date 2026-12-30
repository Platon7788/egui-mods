# egui-host

`ViewportCommand::RequestPaste` reads text through the existing egui-winit
clipboard backend and queues `Event::Paste` for the next input frame. It uses
the same CRLF normalization as Ctrl+V; empty or unavailable text is a no-op.
Native clipboard smoke test (reads the current nonempty text clipboard without
changing it or logging its contents):
`cargo test -p egui-host --test clipboard -- --ignored`.

A shared **Windows host for egui 0.38**: a winit event loop, frame pacing,
rendering on wgpu (DX12 → WARP), a borderless window with a custom frame
(`chrome`), a tray icon, and waking the UI from any thread. The crate replaces
the applications' own `event_loop.rs` / `gpu.rs` / `tray.rs` / `pacing.rs` /
`chrome/` (E-NxT, VectRE) and `eframe` (Vectcore).

Windows only (`#![cfg(windows)]`). Edition 2024, Rust 1.100+.

The main idea: **idle costs 0 frames and 0 wakeups**. The host polls nothing
and keeps no "heartbeat" timers: a frame is painted only if somebody requested
it (input, animation, a wakeup from a thread, a `wake_after` deadline).

## Why: criteria K1–K14

"Auto" means proven by an automated test (`tests/` or a unit test);
"manual" means a measurement or a check on a live window (profiling with
`demo`, `startup`, a manual check on a machine).

| # | Scenario | Requirement | Proven by |
|---|----------|-------------|-----------|
| K1 | Idle focused / in the background | 0 frames, 0 timer wakeups | auto: `idle_focused_and_background_paint_nothing` (Harness); `idle_window_paints_nothing` (a real window, `#[ignore]` rig); manual: CPU measurement with `demo --scenario idle` |
| K2 | Minimized / in the tray / session locked / display off | 0 frames; messages and background work only on a wakeup or an application deadline | auto: `minimized_paints_nothing_but_handles_messages`, `hidden_wake_after_runs_background_on_time`; manual: Win+L, turning the display off, tray |
| K3 | Restore from minimized | exactly 1 frame | auto: `restore_paints_exactly_once` (including a "Windows-style" minimize) |
| K4 | Animation in focus | monitor rate (≥ 95 % of refresh) | manual: `demo --scenario anim`, `frames / run_s` against `refresh_us` |
| K5 | Animation in the background | no more often than `1 / background_interval` (30 fps) | auto: `background_animation_is_capped` |
| K6 | A thread publishes 1000 times/s | ≤ 1 frame per interval; ≤ 1 posted message before processing; the latest value is on screen | auto: `publisher_at_1khz_costs_at_most_one_frame_per_interval`, the `wake` tests; manual: `demo --scenario data` |
| K7 | Input → frame | one frame swap (`desired_maximum_frame_latency = 1`) | by construction (`render`); manual latency measurement |
| K8 | Panic in `ui` / `on_message` / `background` | the process stays alive, frames stop, exit without confirmation | auto: `panic_in_ui_stops_painting`, `message_panic_poisons_everything`, `background_panic_with_unknown_payload`, `device_lost_panic_poisons` (the first is in `tests/driver.rs`, the rest are in the `tests` module of `src/driver.rs`) |
| K9 | No GPU / RDP / a VM without 3D | the window opens (DX12 → WARP), otherwise `Err`, not a panic | auto: the order of the adapter chain (`tier_order`); manual: RDP, a VM |
| K10 | Cold start | the phases are measured | manual: `examples/startup.rs` |
| K11 | Window at startup | is shown even if the first frame failed | auto: `start_hidden_is_not_shown_after_first_paint` (the `show_after_first_paint` decision in `host.rs`: the window is shown after the first frame attempt whatever its outcome, except "hidden to the tray" and "exit"); separately `exit_from_first_ui_draws_one_frame` (an `#[ignore]` rig with a window) proves only that exiting from the first frame paints exactly one frame; manual: `startup --shown` |
| K12 | Transparent window | a rounded backdrop over a transparent background on DX12 and WARP | manual: `demo --transparent` |
| K13 | Persistent surface error / device loss | does not spin frames: recovery or parking until a window event | auto: `device_lost_after_two_timeouts_recreates_instead_of_breaking`, `successful_acquire_clears_the_recreation_budget` (`render.rs`, `SurfaceHealth` escalation); `broken_ignores_requests_until_cleared`, `hidden_wins_over_broken` (`pacing.rs`); live window (`tests/gpu_fault.rs`): a real `RemoveDevice`, a surface that fails to configure once, twice and three times in a row |
| K14 | Accessibility (feature `accesskit`) | Narrator/UIA sees the egui tree; UIA actions reach widgets; a hidden window does not wake up for requests; an action request while the window is not painting (hidden, tray, minimized) is not passed to egui (it would otherwise run after the show against a changed UI) | auto: `accesskit_reaction_follows_eframe` (`host.rs`, the reaction matches eframe's `on_accesskit_window_event`); manual: Narrator (Win+Ctrl+Enter) reads the demo buttons, `--features accesskit` |

## Quick start

```rust,no_run
use egui_host::{Frame, Host, HostApp, HostConfig, Published};

struct App {
    status: Published<String>, // written by a background thread, read by the UI
}

impl HostApp for App {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let text = self.status.read(frame, |s| s.clone());
        ui.label(text);
    }
}

fn main() -> Result<(), String> {
    let host = Host::<()>::new().map_err(|e| e.to_string())?;
    let waker = host.waker(); // handed to threads before the window is created
    let _tx = host.sender(); // messages to `HostApp::on_message`

    let config = HostConfig::new("My app");
    host.run(config, move |_cc| App {
        status: Published::new("ready".into(), waker),
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}
```

`Host::new` is called once per process (a second call returns
`HostError::AlreadyRan`). `create` receives a `CreationContext` (the egui
context, `waker`, `sender`, `gpu`, `native_window()`) when the window and the GPU
are ready but the first frame has not been painted yet; messages sent before
that are delivered right after `create`. `run` returns `Box<A>` — the
application after `on_exit`. From the moment `create` returns, the host keeps the
application in a `Box` and never moves it around the stack, so the size of `A`
does not depend on the stack (in a debug build a large `A` easily eats a megabyte
of the main thread's stack on copies). One or two instances remain in the frame
of your `create` (it returns `A` by value) and as many more in the frame of the
host closure around the `create` call under `catch_unwind` (the return slot and
the argument of `Box::new`): these are temporary copies for the duration of the
call, no more. Keep anything larger than a few hundred kilobytes in a `Box`
inside `A` itself. `HostError::Panicked { app }` carries an `Option<Box<A>>`.

`create` **cannot return an error** (as in eframe, but without a `Result`): a
panic in it is `HostError::Panicked { app: None }`, not `Boot` (there is no
application, but this is not "no window/GPU" either: the windowless fallback mode
does not fit here). If application initialization may fail (parsing a
configuration, a licence), `create` returns the application in an error state and
`ui` shows the error to the user.

The `HostApp` contract (all methods are called on the loop thread, never in
parallel):

| Method | When |
|--------|------|
| `ui(ui, frame)` | a frame; not called for a hidden window |
| `on_message(msg, win)` | for every `Sender` message, in order, including while the window is hidden |
| `background(ctx, win)` | while the window is not painting (hidden / rendering broken): on a wakeup and on `wake_after` |
| `animation() -> Option<Duration>` | after every frame: the period of a continuous animation |
| `on_close_requested(win)` | `Close` or `Pending` (a confirmed exit is `WindowCtl::exit`) |
| `on_presence(presence, win)` | the presence changed (`Focused` / `Background` / `Hidden` / `Broken`): one call per change, before the next frame, `background()` and message delivery; changes between two loop passes are merged, a return to the previous value is not reported; the initial presence is not reported. Stop polling on `Hidden`, resume on show |
| `on_volume(change, win)` | a volume (logical drive) arrived, is about to be removed or was removed (`VolumeChange { kind: Arrived / RemovePending / RemoveCancelled / Removed, drives, network }`): one call per system message, in order, without merging, before the frame, `background()` and messages (after `on_presence`), including while the window is hidden. Details and limits are in "Volumes and devices" below |
| `on_device_lost(ctx)` | the GPU device was recreated: create your own `TextureHandle`s again |
| `on_exit()` | the last call. Also on sign-out, restart and shutdown (`WM_ENDSESSION`): it runs before the host replies to Windows, which allows about 5 s, and `on_close_requested` is not asked |

A panic in any method poisons the host: frames are not painted, background work
does not run, closing goes through without asking, and `run` returns
`HostError::Panicked`. The same goes for a panic in your paint callback
(`egui_wgpu::CallbackTrait`), unless wgpu reported an error at that moment: then it
is treated as a GPU failure and the device is recreated. A panic inside the host
itself also runs `on_exit` and returns the app. None of this works with
`panic = "abort"`.

## Configuration (`HostConfig`)

`HostConfig::new(title)` gives the defaults below; every field has a builder of
the same name (`.size(..)`, `.tray(..)` …), and the fields are public.

| Field | Default | Meaning |
|-------|---------|---------|
| `title` | from `new` | window title |
| `icon` | `None` | window and tray icon (`Icon`) |
| `size` | 480×360 | initial client-area size, logical pixels |
| `min_size` | `None` | minimum client-area size |
| `resizable` | `true` | whether the size can be changed |
| `transparent` | `false` | transparent background via DirectComposition (see "Transparent window") |
| `clear_color` | `rgb(12, 16, 22)` | frame clear color |
| `chrome` | `ChromeConfig { shadow, dark_mode, round_corners }`, all `true` | shadow, dark mode and frame rounding via DWM |
| `tray` | `None` | tray icon (`TrayConfig`, see "Tray") |
| `pacing` | `PacingConfig { background_interval: 33.3 ms }` | background frame rate |
| `gpu` | `GpuConfig { power: LowPower, allow_warp: true }` | adapter selection (see "GPU") |
| `fonts` (feature `fonts`) | `None` | the `egui_fonts::FontSet` font set: installed before `create` and the first frame (see "Fonts" → "The egui-fonts font set") |

Icon: `Icon::from_rgba(rgba, w, h)` (a buffer of exactly `w*h*4`) or
`Icon::from_ico(bytes)` (the frame of the largest area with a side up to 256).
The error is `IconError::{BadSize, Decode(String), Empty}`.

## The wakeup rule

Any data change that the UI must see has to wake the loop. **Never share state
through a bare `Arc<Mutex<T>>` without a wakeup:** the host sleeps and will not
see the change.

| Primitive | Purpose |
|-----------|---------|
| `ctx.request_repaint()` / `request_repaint_after(d)` from **any thread** | the host installs an egui observer (`set_repaint_observer`, egui 0.37) before `create`: it sees **every** request, not only a nearer deadline, so a root-window request from a thread that is not the loop thread wakes the loop like `Waker::wake()` (for `d > 0`, like `wake_after(d)`; the continuation is then scheduled by egui's `repaint_delay`). Requests from the loop thread **inside an egui pass** (`ui`, `background`) are ignored by the observer: the host reads the deadline from the pass result. A request from the loop thread outside a pass (`on_message`, `animation`, `on_exit`) takes the usual path (`wake` / `wake_after`). A request outside a pass — including one from a screenshot callback — is not lost for a hidden window either (the former `set_request_repaint_callback` filtered requests by the accumulated `repaint_delay`, and the host had to run empty egui passes). It is merged with the other wakeups (K6). Application code does not need to change; **do not install your own** `set_repaint_observer` — it would replace the host's |
| `Waker` | `wake()` — a frame as soon as possible; `wake_after(d)` — no later than after `d` (of several deadlines the nearest remains). Cheap to clone, `Send + Sync` |
| `Sender<M>` | messages to `HostApp::on_message`; `Err(Closed(msg))` is returned from the moment the exit is **decided** (before `on_exit`). The "checked → sent" race remains: a concurrent `send` may return `Ok` and the message may never be delivered; guaranteed delivery is only through an application-level acknowledgement |
| `Published<T>` | a value that a thread publishes for the UI: `set` / `update` wake the loop only if the value has not been announced since the last read (otherwise a wakeup is already queued); `peek` reads without a wakeup, `read(frame, ..)` reads inside a frame |
| `Interest` | observers of frequently changing data (logs, a console): wakes only while somebody is watching, and no more often than once per `coalesce` |

Merging: however many times `wake`, `send` or `set` is called before the loop has
processed the previous one, **one** message reaches the Win32 queue (K6).

The order that must not be broken (the guarantee that "no wakeup is lost" rests
on it):

- **`Published::read` clears the "awaiting read" flag BEFORE reading.** A write
  that arrives in between wakes the loop again. That is why `read` takes
  `&Frame`: it can be read only inside a frame; from other threads use `peek`.
- **`Interest::observe` arms the interest BEFORE reading the data.** The first
  `notify` after `observe` wakes the loop (through `coalesce`), the following ones
  do not until there is a new `observe`. Without an observer `notify` does
  nothing.
- **`Interest::disarm()`** clears the arming (the console was closed): the next
  `notify` does not wake the loop until there is a new `observe`. Ordering:
  `disarm` reads nothing, so a `Release` store without a `SeqCst` fence is
  enough for it; a `notify` that has already seen the arming wakes the loop once
  needlessly, while a `notify` after `disarm` returns (in happens-before) stays
  silent.
- **Producer: FIRST write the data, THEN `notify()`** (for `Published` the write
  and the wakeup are done by `set` / `update` itself).
- Reentrancy (`set` inside `peek` / `read` / `update`) is a deadlock.

## Frame pacing

A frame is scheduled by the `Pacer`; it decides only how soon a frame may happen.

| Presence | Pacing |
|----------|--------|
| `Focused` | monitor rate; the real rate is set by vsync (`Fifo`), the host's floor is ¾ of the refresh interval |
| `Background` (visible, without focus) | no more often than `max(background_interval, refresh)`; by default `background_interval` = 33.3 ms (~30 fps) |
| `Hidden` | no frames: minimized, in the tray, session locked, display off. Requests are remembered, and one frame is painted on show. User input (`KeyboardInput`, `MouseInput`, `CursorMoved`) and `Focused(true)` clear "locked / display off" (see "Known limitations") |
| `Broken` | no frames: rendering is faulty (visible window only); a frame comes at once on a window event (`Resized`, `Focused`, `RedrawRequested`), and also on **data**: a wakeup while `Broken` starts a recovery attempt (the failure ladder anew, a `Retry` frame) no more often than the backoff 1, 2, 4, 8, 16, 30, 30 … s. Data inside the backoff window is not lost: the attempt happens at the deadline (`WaitUntil`, not polling). A successful acquire resets the backoff. Without data the loop sleeps |

Priority: **`Hidden` outranks `Broken`** (a minimized window with a broken
surface does not paint in either case, and `background()` must keep working).

Idle (egui reported `repaint_delay == MAX`, `animation()` returned `None`) parks
in any state. Deferred deadlines (`wake_after`, egui's `request_repaint_after`)
obey the frame floor: a visible window gets a frame on time, but no more often
than the floor.

**Pacing is tied to the schedule.** A frame issued at a deadline counts the next
floor from that deadline, not from the actual start of the frame: wakeup delay and
timer error do not accumulate (the background holds 30 fps, not ~26). Being late
by an interval or more (a long pause) rebinds the count to the current moment;
there is no burst of catch-up frames. A frame without a deadline (input,
`RedrawRequested`) is tied to its own start.

**`wake_after` survives minimizing:** a deadline set while the window was visible
fires for the hidden one too (like `background()`), and a deadline still in the
future at the time of showing becomes a frame. **Background work while the window
is hidden is not limited by the frame floor:** `background()` runs exactly on
time, and the application chooses the rate (a `wake_after` in every `background()`
will spin the background often, but no frames are painted meanwhile).

The host sets egui's `predicted_dt` itself: `refresh` in focus,
`max(background_interval, refresh)` in the background. This keeps egui's
`stable_dt` and animations accurate; there is no need to zero `predicted_dt` and
compute your own `dt` (the Vectcore workaround).

## Throttling in application code

- Declare a continuous animation through `HostApp::animation()`
  (`Some(Duration::ZERO)` means "as often as possible, subject to the floor"), not
  through `ctx.request_repaint()` in every frame.
- One-off deferred tasks: `Waker::wake_after`.
- egui's alarm (`request_repaint_after`) arrives at the deadline since 0.37
  (earlier egui subtracted `predicted_dt` and woke a frame early). Compare your
  own throttles (`if now - last < interval`) with a small tolerance for OS timer
  jitter (on the order of 2 ms); otherwise a frame fired by the alarm may see
  "too early" and go into an empty delay of a whole interval.

## Borderless window (`chrome`)

The `egui_host::chrome` module only paints and puts commands into a `Frame`; it
does not touch the OS window.

- `chrome::title_bar(ui, frame, &TitleBar { title, icon, style, minimize, labels })` —
  the title bar: icon, title, "minimize / maximize / close" buttons; dragging and
  a double click on the empty part. `TitleBar` has no `Default`: all five fields
  are required; `TitleBar::new(title, style)` sets the rest to defaults (no icon,
  plain "minimize", Russian labels; `ChromeLabels::ENGLISH` is ready).
- `chrome::resize_zones(ui, frame, window_rect, &style)` — resize zones along the
  edges and corners.
- `ChromeStyle::from_visuals(ui.visuals())` — a style from egui's visuals
  (height 28, button 46, edge 6, corner 14); the fields are public.

```rust,no_run
use egui_host::chrome::{self, ChromeLabels, ChromeStyle, MinimizeAction, TitleBar};

fn header(ui: &mut egui::Ui, frame: &mut egui_host::Frame) {
    let style = ChromeStyle::from_visuals(ui.visuals());
    chrome::title_bar(ui, frame, &TitleBar {
        title: "My app",
        icon: None,
        style: &style,
        minimize: MinimizeAction::HideToTray,
        labels: ChromeLabels::default(),
    });
}
```

Call order: `title_bar` at the start of the frame, **`resize_zones` after all the
other content** (the cursor is set through `set_cursor_icon`, the last write
wins). If the title is put into a `Panel::top`, the container needs
`Frame::NONE`, otherwise a two-color edge appears around the bar. The "minimize"
button does what `TitleBar::minimize` says: `MinimizeAction::Minimize` (the
default — `minimize()`) or `MinimizeAction::HideToTray` (`hide_to_tray()`;
without a tray the host minimizes the window the usual way). This way E-NxT,
whose "minimize" hides to the tray, does not need to intercept the button.

### Title-bar slots: menu, right-side icons, button set (`title_bar_with`)

`chrome::title_bar_with(ui, frame, &bar, TitleLayout, |slots| { .. })` — the same
title bar, but the application decides what it contains. Without slots and with
`TitleLayout::default()` it behaves like `title_bar`.

| What | How | Default |
|---|---|---|
| A menu to the right of the title | `slots.menu(\|ui\| { .. })` — a child `Ui` left to right, as wide as the remainder; usually an [`egui-menu`](../egui-menu/) bar that hides its items into "…" / a hamburger itself | none |
| Icons and buttons on the right, before the system buttons | `slots.trailing(\|ui\| { .. })` — a **right-to-left** `Ui`, flush (the first one is the rightmost); a ready-made button is `IconButton` | none |
| The set of system buttons | `TitleLayout::buttons: WindowButtons { minimize, maximize, close }` (`ALL`, `CLOSE_ONLY`, `NONE`); a disabled one is not painted and takes no room | all three |
| Double click on an empty spot | `TitleLayout::double_click_maximize`: `None` — like the "maximize" button (for a dialog without one it does not maximize) | `None` |
| Share of space for the title when there is a menu | `TitleLayout::title_share` (0.4); `gap` (6) — the gap | — |

The order of `menu` / `trailing` calls in the closure does not matter. The right
slot outranks the menu: when space is short the menu shrinks (it knows how to
collapse into "…"), and the title and the menu always keep a minimum — a square
of the bar height.

An area occupied by slots does not drag the window and does not maximize it on
double click — the clicks go to the slots; the title on the left and the gap
between the menu and the icons drag the window as before. A slot must take its
space (`ui.allocate_*`, `ui.add`): widgets placed through `interact` / `put`
without allocating space would be overlapped by the drag zone.

`IconButton::new(glyph, label).font(..).enabled(..).show(ui, &style)` — a button
in the style of the system buttons: the full bar height, hover and focus by a
color change inside the shape (no fill), focus is an underline, `label` is the
accessible name (AccessKit) and the tooltip. The glyph is 16 pt by default and
**no larger than 16** (`IconButton::MAX_GLYPH_SIZE`; a larger size is clamped).
`egui-icons` icons: `.font(FontId::new(16.0, Icon::family()))` and
`ICON_*.codepoint`. Idle is 0 frames.

- `egui-host` does not depend on `egui-menu` and `egui-icons` (they are
  dev-dependencies of the demo): a slot accepts any `Ui` code.

```rust,no_run
use egui_host::chrome::{self, ChromeStyle, IconButton, TitleBar, TitleLayout, WindowButtons};
use egui_menu::{Item, Menu, MenuBar, MenuStyle};

#[derive(Clone)]
enum Act { Quit, Settings }

fn header(ui: &mut egui::Ui, frame: &mut egui_host::Frame, menus: &[Menu<Act>]) {
    let style = ChromeStyle::from_visuals(ui.visuals());
    // Slots are two closures: each has its own result variable.
    let (mut from_menu, mut from_icon) = (None, None);
    chrome::title_bar_with(
        ui,
        frame,
        &TitleBar::new("My app", &style),
        TitleLayout {
            // Without "maximize": a fixed-size window.
            buttons: WindowButtons { maximize: false, ..WindowButtons::ALL },
            ..TitleLayout::default()
        },
        |slots| {
            slots.menu(|ui| {
                let menu_style = MenuStyle { fg_hover: style.hover, ..MenuStyle::from_visuals(ui.visuals()) };
                from_menu = MenuBar::new("main").style(menu_style).show(ui, menus).action;
            });
            slots.trailing(|ui| {
                if IconButton::new("?", "Help").show(ui, &style).clicked() {
                    from_icon = Some(Act::Settings);
                }
            });
        },
    );
    if let Some(Act::Quit) = from_menu.or(from_icon) {
        frame.close();
    }
}
```

Menu keyboard handling (Alt / F10 via `.alt_activation(true)`, Left/Right, Esc)
and key shortcuts live in `egui-menu`; on a real Windows window, tapping Alt and
F10 does not drop into the window's system menu (verified: `GUI_INMENUMODE` is not
set, the host loop is not blocked).

`ChromeConfig` (`shadow`, `dark_mode`, `round_corners`) configures the shadow,
dark mode and frame rounding via DWM.

## Window commands (`WindowCtl` / `Frame`)

`WindowCtl` is passed to `on_message`, `background`, `on_close_requested` and the
other hooks; the `Frame` in `ui` is a `WindowCtl` (through `Deref`) plus frame
operations. Commands are queued and executed after the call; of several commands
of the same kind the last one remains, and `exit` absorbs `close`.

| Method | Action |
|--------|--------|
| `focused()`, `maximized()`, `presence()`, `gpu()`, `stats()` | window state, `GpuInfo`, `HostStats` |
| `show()` / `restore()` / `focus()` | show / show, restore from minimized and give focus / bring to the foreground |
| `minimize()` / `hide_to_tray()` | minimize / hide to the tray (without a tray — a plain minimize) |
| `set_maximized(bool)` | maximize or return to the normal size |
| `request_attention()` | ask the OS to draw attention to the window |
| `close()` | a close request through `on_close_requested` (like Alt+F4) |
| `exit()` | a confirmed exit without asking |
| `resize_to(size, center)`, `set_min_size(Option<Vec2>)` | window size, minimum size |
| `set_clear_color(c)`, `set_title(t)`, `set_tray_labels(restore, quit)` | clear color, title, tray-menu labels |
| `Frame::begin_drag()`, `begin_resize(ResizeDir)`, `toggle_maximize()` | inside a frame only: dragging, resizing by an edge/corner, toggling maximize |

`ctx.send_viewport_cmd(..)` works too: the host translates `Close`,
`StartDrag`, `Visible(true/false)` (show / to the tray), `Minimized(true/false)`
(minimize / restore), `Maximized`, `Focus`, `Title` and
`RequestUserAttention` into these commands, `Screenshot`
(`ctx.request_screenshot`) is executed as a frame snapshot, and
`RequestPaintWhileHidden` as a one-off frame of a hidden window; the others are
written to the log at debug level and ignored.

For a hidden window (minimized, in the tray, display off) `ui` is not built —
except for one frame per `RequestPaintWhileHidden` (inspectors such as
`egui_inspection` / MCP that need a UI pass) and for a pending screenshot. Such a
frame is laid out at the size of the last visible window (for one that was never
shown, at the surface size), applies the output (commands, clipboard, cursor,
texture deltas) and does not touch the surface: the snapshot is painted into a
capture texture without it. It does not change the pacing of visible frames. A
command sent from outside gives a frame immediately; a command from the hidden
frame itself gives the next frame by the pass's `repaint_delay`, but no more often
than the background rate (`PacingConfig::background_interval`).

### `Frame` outside the loop: tests and offscreen snapshots

`Frame::detached(focused, maximized)` builds a frame without a host so that
`HostApp::ui`, `chrome::title_bar` and `chrome::resize_zones` can be drawn on a
bare `egui::Context` (`ctx.run_ui`) — in layout tests and in snapshots with your
own renderer. `Frame::commands()` returns the accumulated commands
(`egui_host::Command`, `#[non_exhaustive]`) in the form the host would have
received them, and does not drain the queue.

```rust
use egui_host::{Command, Frame};

let mut frame = Frame::detached(true, false);
frame.toggle_maximize();
frame.close();
assert_eq!(frame.commands(), vec![Command::ToggleMaximize, Command::Close]);
```

## Transparent window

`HostConfig::transparent(true)`: the swapchain is created through
**DirectComposition** (`DxgiFromVisual`, `PreMultiplied`), and a rounded backdrop
can be drawn under the UI over a transparent background (K12). The system DWM
shadow of a transparent window is **not enabled** (`chrome.shadow` is ignored) —
if a shadow is needed, the application paints it. If `PreMultiplied` is not
supported, the window stays opaque (one warning in the log). The fallback can be
detected: `GpuInfo::transparent` (`CreationContext::gpu`, `WindowCtl::gpu()`) is
`true` only if the window is really composited with premultiplied alpha. With
`false` the application, for example, stops drawing the rounded corners of the
backdrop over black. The frame clear color is `clear_color`.

## Tray

```rust,ignore
let config = HostConfig::new("App")
    .tray(TrayConfig::new(TrayMode::OnHide, "My app"));
```

- `TrayMode::Always` — the icon is always visible; `OnHide` — only while the
  window is hidden by the `hide_to_tray()` command.
- `TrayConfig::icon(Icon)` overrides the window icon for the tray only; omitted,
  it falls back to `HostConfig::icon`. A tray icon can be supplied without a window
  icon. `WindowCtl::set_tray_icon(Icon)` (also available on `Frame`) queues a
  runtime replacement, keeping only the last update per frame. Hidden `OnHide`
  trays retain it until the next hide. Without a configured tray/the `tray`
  feature the command is ignored. Native update failures are logged.
- Menu: "Show" / "Quit" (the labels come from `TrayConfig` or
  `set_tray_labels`; the defaults are Russian). Menu events with foreign ids are
  dropped.
- "Quit" by default (`quit_confirms: true`) restores the window and asks
  `on_close_requested`. `TrayConfig::quit_confirms(false)` exits at once, without
  showing the window and without `on_close_requested` (`on_exit` is called, the
  exit order is the usual one). With `false`, "Quit" also fires while a close
  confirmation is open (`Pending`): the confirmation is discarded, `on_exit` is
  called.
- **The host owns the process-wide handlers** of `TrayIconEvent` and `MenuEvent`
  (a `OnceCell` in `tray-icon`; in `muda` 0.22 a replaceable `Mutex`, so a foreign
  `MenuEvent::set_event_handler` silently replaces the host's). The application
  **must not** install its own handlers, poll `receiver()` or create its own `muda` icons and menus before
  `Host::new`. All of your own tray code has to be removed (see MIGRATION.md).
- **Registration probe.** `TrayIcon::new` does not report that the shell did not
  accept the icon (for example, Explorer is not running yet), so at the moment of
  deciding to hide, the host issues `NIM_MODIFY` (`set_tooltip`). On failure
  `OnHide` discards the icon and the window is minimized the usual way (otherwise
  it would become unreachable); `Always` keeps the icon, and it appears together
  with the shell.
- Minimizing a **borderless** window is detected by `is_minimized`: Windows sends
  `Resized(160×28)`, not `(0, 0)`.
- The `tray` feature is enabled by default.

## GPU

The chain: DX12 on a hardware adapter → DX12 WARP (`GpuConfig::allow_warp`);
otherwise `HostError::Boot`, not a panic. `GpuPower::LowPower` is the default (it
does not wake a laptop's discrete card and does not bloat the cold start);
`HighPerformance` is on request. The chosen adapter is `GpuInfo { backend,
adapter, tier, init, prewarm_ms, transparent }` (`#[non_exhaustive]`) in
`CreationContext::gpu` and `WindowCtl::gpu()`.

**Cold start (12f).** The GPU is brought up starting at `Host::new`, in the
`egui-host-gpu` worker thread: the instance, the first adapter enumeration (it
pays for loading the driver and a probe `D3D12CreateDevice`), then, once
`Host::run` reports `GpuConfig` and transparency, adapter selection, the device
and the egui renderer. Everything the application does between `new` and `run`
(and window creation) runs in parallel. `run` waits for the ready GPU with a
single blocking `join`; there is no polling. If the warm-up failed or its adapter
does not present to the window, the host builds the GPU the usual way: the
"hardware → WARP" chain does not change.

- **Cold-start numbers (RTX 3060, driver already cached).** Loading the driver
  and enumerating adapters takes about 210 ms; the device, queue and egui
  renderer about 70 ms. `Host::new` overlaps only the first part (enumeration)
  with application preparation; `Host::with_gpu` overlaps the second as well (the
  device and renderer). On a cold driver (the first launch after boot) the
  numbers are larger. The gain is visible only when the application has its own
  work of comparable length between creating the host and `run`.
- `GpuInfo::init` is the GPU wait time from the `Host::run` call to a ready
  surface, on any path (including a fallback from the warm-up). The count starts
  before the window is created (about 10 ms), so the number is not directly
  comparable with versions before 12f.
- **`Host::with_gpu(gpu, transparent)` (12j).** Before `run`, `new` manages only
  to load the driver and enumerate adapters (about 210 ms): the device and queue
  (about 70 ms) wait for `GpuConfig` and transparency from `run`. `with_gpu`
  receives them in advance and builds everything at once: the instance (with
  `DxgiFromVisual` for a transparent window), adapter, device, queue and the egui
  renderer for the `WARM_FORMAT` format (with a different surface format the
  renderer is rebuilt). The gain depends on the duration of the application's own
  work between creating the host and `run` (the whole chain is about 280 ms on an
  RTX 3060): **up to ~210 ms there is no gain** (`new` manages no worse);
  **between ~210 and ~280 ms the overlap is partial**; **from ~280 ms it is
  complete** (measured: 300 ms of preparation gave a `gpu_init` of 13 ms). The
  medians of measurements at 0/100/200 ms are determined by noise, not by a
  difference between the paths. `prewarm_ms` survives device recreation (it is
  the warm-up duration at startup). `run` takes the warm-up only if `config.gpu`
  and `config.transparent` match the passed ones; otherwise the warm-up is
  discarded (a bounded wait for the thread, a record in the debug log) and the GPU
  is built the usual way. `GpuInfo::init` waits only for the remainder (a warm-up
  that finished before `run` gives about 0), while `GpuInfo::prewarm_ms` is the
  honest own duration of the warm-up. `startup --shown --with-gpu
  --pre-delay-ms=N` compares the paths.
- It is better to create the `Host` **after** early exits (`--help`, argument
  validation): until `run` it holds one probe `ID3D12Device` per adapter
  (otherwise the driver would be unloaded). A `Host` dropped without `run` waits
  once for the worker thread (hundreds of ms on a cold driver) so that the process
  exit does not catch the driver in the middle of initialization.
- **Descriptor budget.** `max_non_sampler_bindings` is reduced to 65 536:
  wgpu-hal creates a shader-visible heap from it (about 32 B per descriptor: 2 MB
  instead of 32 MB). One descriptor is spent per live egui texture plus the
  `Shape::Callback` bindings. On exhaustion wgpu writes "Unable to allocate
  descriptors" to `log`, answers OutOfMemory and loses the device (recreation,
  then `Broken`). The host warns (`tracing::warn!`) once at 80 % of the budget and,
  on a device loss for that reason, writes `tracing::error!` with a hint.
- Diagnostics: `EGUI_HOST_FORCE_WARP=1` skips the hardware adapter (with
  `allow_warp`) and exercises the fallback path; the host writes
  `tracing::warn!` once. While the variable is set, a WARP failure is a `Boot`
  error without a retry on hardware, including during device recreation.

Frame acquisition happens after the UI pass and only for frames that will be shown
(see "When input is sampled"); the end-of-frame order is `submit →
free → present`. A device loss always recreates the device; the host restores
egui's font atlas itself and calls `HostApp::on_device_lost(ctx)` — the
application creates its `TextureHandle`s and paint-callback resources again.
The old device is released before the new one is created: D3D12 keeps one device
per adapter while anything references it. Do not keep clones of `wgpu::Device`,
`Queue` or GPU resources outside `CallbackResources`: they pin the lost device,
and the window then moves to another adapter or fails to recover.
Repeated recreations without success (> 2 in a row) move the window to `Broken`;
the counter is reset by an external window event that **leads out of `Broken`**
(`Focused(true)`, `Resized`, a foreign `RedrawRequested`): in a healthy window a
stream of `Resized` does not reset the recovery ladder. If recreating the device
failed, the device stays "dead": every next acquire failure leads straight to a
new `RecreateDevice` (within the same budget) rather than to retries on an unfit
device.

## When input is sampled

Input is sampled and `run_ui` is executed BEFORE waiting for vsync (surface
acquisition happens only for frames that will be shown). This is the ordinary
"input → render → present" loop (eframe, the dear-imgui loop on DX11) and the
price of unchanged frames not reaching the GPU at all: acquiring without
presenting on DX12 eats a waitable-object slot. The input of a presented frame
may be older by no more than the vsync wait (up to one monitor interval). After
an unchanged pass the floor of the next one is a full monitor interval (after a
presented one, ¾), so a stream of unchanged frames does not outrun the monitor.
The worst case for input after an unchanged pass: input waits at most refresh/4
longer than usual (the floor was ¾, became 1); from the start of the last pass to
the next one is at most one monitor interval.

## Diagnostics: `HostStats`

`WindowCtl::stats()` / `Harness::stats()`:

| Field | Meaning |
|-------|---------|
| `frames` | UI passes (frames built). Invariant: `frames == presents + unchanged + skipped` (every pass falls into exactly one bucket; `skipped` — a frame not presented because of a surface error or the absence of a renderer; a `Harness` frame counts as presented) |
| `presents` | frames presented on screen (GPU work done, `present` called) |
| `unchanged` | passes skipped as indistinguishable from the already presented frame: no tessellation, no buffers, no `submit`, no `present`. Platform output, commands, schedule, causes and statistics are handled as for a normal frame. A frame with a `Shape::Callback`, a non-empty `TexturesDelta`, a different `pixels_per_point`/size/clear color/egui tessellation options (anti-aliasing, etc.), the first frame, and a frame after a show/resize/recreation of the surface or device/`Occluded`/a failure are never skipped ("when in doubt, draw") |
| `drawn` | the last pass reached the GPU; `false` for an unchanged frame: its `acquire`/`tessellate`/`gpu` are zero and are not included in the averages |
| `frames_by_cause: FrameCauses` | frames by the cause **determined at the moment the deadline fired** (`input`, `wake`, `egui_repaint`, `animation`, `os_redraw`, `resize`, `focus`, `show`, `retry`, `other`); the sum equals `frames`. If a frame was requested for several causes (including a forced `os_redraw`), the strongest wins: `show > resize > focus > input > os_redraw > wake > retry > animation > egui_repaint > other` |
| `events` | winit window events other than `RedrawRequested`. Grows when somebody touches the window (including a cursor over the window) — frames on such events are legitimate |
| `wakes` | wakeup batches processed |
| `posted` | Win32 messages posted (because of merging, orders of magnitude fewer than the number of `wake()` calls) |
| `timer_wakes` | **idle** deadline wakeups: the deadline fired, but there was no frame and no background work. Must be 0 at idle |
| `skipped` | passes not brought to presentation: a surface error (acquire or `present`) or the absence of a renderer; included in the `frames` invariant |
| `background_runs` | `background()` runs |
| `acquire` / `ui` / `tessellate` / `gpu` | phases of the last frame |
| `first_frame: PhaseTimes` | phases of the very first frame (building the font atlas makes it several times more expensive). Compute the average and maximum per phase **without it**: `demo` skips the first frame and the first frame after device recreation (`phases_outlier == true` for the last frame) and prints the first one separately (`first_ui_us`, `first_tess_us`, `first_gpu_us`) |
| `presence`, `refresh` | the current presence, the monitor refresh period |

## Volumes and devices (`on_volume`)

The host catches `WM_DEVICECHANGE` in a window subclass (`platform/win32.rs`) and
hands the application changes of **volumes**; the subclass receiver only records
the event and wakes the loop, and the hook runs on the next pass — events, like
everything else, are without polling and without timers.

What is delivered (per Microsoft documentation):

| System event | `VolumeKind` | Arrives without registration |
|--------------|--------------|------------------------------|
| `DBT_DEVICEARRIVAL` (`DBT_DEVTYP_VOLUME`) | `Arrived` | yes: top-level windows receive the volume broadcast on their own |
| `DBT_DEVICEREMOVECOMPLETE` | `Removed` | yes |
| `DBT_DEVICEQUERYREMOVE`, `DBT_DEVICEREMOVEPENDING` | `RemovePending` | **not promised** for a volume (see below) |
| `DBT_DEVICEQUERYREMOVEFAILED` | `RemoveCancelled` | **not promised** for a volume |

- `RemovePending` combines `DBT_DEVICEQUERYREMOVE` (a cancellable query: a
  `RemoveCancelled` may follow) and `DBT_DEVICEREMOVEPENDING` (final): they cannot
  be told apart by value. After `RemovePending` a `RemoveCancelled` or a `Removed`
  may arrive; `Removed` also occurs without it (the system may remove a device
  without a query). `VolumeChange` and `VolumeKind` are `#[non_exhaustive]`: a
  `match` needs a `_` arm, tests need `VolumeChange::new`.
- `drives` are the letters from `dbcv_unitmask` (one message may carry several);
  the host skips a message with an empty mask (the documentation does not promise
  that a volume without a letter is broadcast at all).
- `network == true` is `DBTF_NET`: a network drive. Microsoft: messages about
  network drives are sent when a connection disappears or appears because of a
  **hardware** event, not on every `net use` command.
- Media (CD/DVD) — `DBTF_MEDIA` — are not delivered to windows in a remote session
  (only the active console session). There is no separate field: a media change is
  also `Arrived`/`Removed` with the same letters.
- One event may arrive several times ("several subsystems may independently send
  messages for volumes"): the hook must be idempotent.
- **The hook has no synchronous reply.** A removal query
  (`DBT_DEVICEQUERYREMOVE`) is handled in the window procedure: the host replies
  "agreed" immediately (unless the subclass chain refused it itself) and does not
  wait for the hook, which runs on the next loop pass. So handles must not be
  closed "on request" from `on_volume`: by the time of the hook the query is
  already decided. The documented path for handles is
  `RegisterDeviceNotification(DBT_DEVTYP_HANDLE)` on the application's own handle
  (the `DBT_DEVICEQUERYREMOVE` event arrives precisely through such a registration,
  and "Windows may remove a device without it"); the host does **not** do this
  (out of scope). A consequence for applications: do not keep directories of
  removable/network volumes open longer than necessary (a `ReadDirectoryChangesW`
  watcher holds a handle), or close it on `Removed` and open it again on
  `Arrived`.
- The system message must be handled quickly (a Microsoft requirement); the host
  blocks nothing: the decision is deferred to the loop.
- Application tests: `testing::Harness::volume_change(change)`; changes are
  delivered on the nearest `advance`, each separately, in call order.

## Known limitations

- **Display state and RDP.** The "display off" hiding is taken from
  `GUID_SESSION_DISPLAY_STATUS` (`RegisterPowerSettingNotification`, Windows 8+):
  per Microsoft documentation this is the display of the **application's
  session**, and "all applications of an interactive session should use exactly
  it" (the console `GUID_CONSOLE_DISPLAY_STATE` describes the console's monitor;
  before 12h the host listened to it and, for RDP's sake, suppressed it with a
  console-session filter). Values: 0 — off (hiding), 1 — on, 2 — dimmed (the
  window is visible, frames continue). The console/RDP filter is gone
  (`ProcessIdToSessionId`, `WTSGetActiveConsoleSessionId`, `SM_REMOTESESSION` were
  removed). **Manual verification of the behavior in RDP was not performed**: it
  rests on the documentation, not on an experiment. Lock/unlock is
  `WTS_SESSION_LOCK/UNLOCK`; `WTS_CONSOLE_CONNECT`/`WTS_REMOTE_CONNECT` reset a
  stale "display off". Self-correction: when the loop falls asleep after a wakeup
  (`Waker`, `Sender`, `Published`, `Interest`, a request from a thread) while the
  session is considered **locked**, the host checks the lock against the system
  (`WTSQuerySessionInformationW(WTSSessionInfoEx)`) and clears the hiding if it is
  false (a show frame). **No more than once a second**: with a fast source on a
  locked session there are not thousands of queries. A skipped check leaves one
  background deadline (`request_background`), so a single event will not leave a
  false hiding; the deadline wakes the loop once and runs `background()`. No
  periodic timers. A hiding caused by the display being off alone is not
  re-checked: the display state cannot be queried, and re-registering just to get
  the current value outside a session connection is not done (the documentation
  does not promise a notification on registration); what remains against a missed
  `DisplayOn` is the input guard (`KeyboardInput`, `MouseInput`, `CursorMoved`,
  `Focused(true)`). Every wakeup with a really locked session costs one query to
  the session manager. **Residual case:** a false display hiding (`DisplayOff`
  after a session connect, or a lost `DisplayOn`) is cleared only by input. The
  "as far as possible" mitigation: on `WTS_CONSOLE_CONNECT`/`WTS_REMOTE_CONNECT`
  the host registers `GUID_SESSION_DISPLAY_STATUS` again (event-driven, no
  timers); Windows usually sends the current value right after registration, but
  this is **observed behavior, not a documentation guarantee**.
  `WTS_REMOTE_DISCONNECT` is not handled: recovery goes through `Broken` and the
  OS `WM_PAINT` on reconnect.
- A `Resized` frame is painted immediately, so each size costs an additional
  frame; `Occluded` is counted as a surface failure (DX12 does not report it).

## `demo` as a profiling tool

```text
cargo run -p egui-host --release --all-features --example demo -- [options]
  --scenario <idle|anim|anim-every|data|table|interactive>   (default: interactive)
  --seconds <N>          exit by itself after N seconds
  --transparent          a transparent window with a rounded backdrop
  --tray                 tray icon (TrayMode::OnHide)
  --minimize-after <S>   minimize the window at second S
  --tray-after <S>       hide to the tray at second S
  --restore-after <S>    restore the window at second S
  --no-panel             without the statistics panel
  --prof <FILE>          write a prof-core profile to FILE (only with `--features prof`)
```

`--prof` without `--features prof` is rejected with an error. With it the demo
installs the prof-core profiler (a background collector, writing to a `.prof`
file, the footer is written before exit) and the `prof-alloc` allocator, so the
recording has per-frame allocation counters. Frame zones: `input`, `acquire`,
`ui`, `platform_output`, `tessellate`, `gpu` (inside it — `textures`, `buffers`,
`encode`, `submit`, `present`); in the loop — `wake` and `background`. Analysis:
`prof stats FILE` (`prof-cli` from useful-lib); the names `textures` and
`platform_output` occur twice (different call sites), so sum them by name. The
`acquire` zone in the recording belongs to the PREVIOUS frame: the frame mark is
placed after the texture is acquired (a failed acquire creates no frame), and
prof-core has no zones with explicit timestamps to attribute it to its own frame.

```text
cargo run -p egui-host --example demo --release --features prof -- --scenario anim --seconds 5 --prof a.prof
prof stats a.prof
```

Scenarios: `idle` (nothing changes), `anim` (continuous animation), `anim-every`
(`animation()` with a 100 ms period), `data` (a thread publishes a counter through
`Published` once a millisecond), `table` (a thread feeds a ring of rows through
`Published`, ~200 rows/s), `interactive` (a panel with toggles). On stdout, in
machine-readable form:

- `DEMO pid=.. scenario=.. backend=.. tier=.. adapter=.. init_ms=..` — at startup;
- `ACTION t_ms=.. act=.. presence=..` — every scenario action;
- `STATS status=ok scenario=.. frames=.. presents=.. unchanged=.. cause_*=.. timer_wakes=.. hidden_ms=..
  frames_while_hidden=.. run_s=.. ...` — at exit: the `HostStats` fields, frame
  causes, phases (last / average / maximum value excluding the first frame,
  `first_*_us` separately), publication rates.

`examples/startup.rs` prints `STARTUP phase=create|first_frame|shown ms=..` and
exits from the first frame (`--shown` also measures showing the window,
`--with-gpu` builds the host through `Host::with_gpu`, `--pre-delay-ms=N`
simulates application preparation before `run`, `--transparent` enables a
transparent window).

### CPU measurement

CPU from outside by PID (it is printed in the `DEMO` line), without `unsafe` in
the example:

```powershell
$p = Get-Process <exe>; $a = $p.CPU; Start-Sleep 10; $p.Refresh(); "{0:N2}% CPU" -f (($p.CPU - $a) / 10 / [Environment]::ProcessorCount * 100)
```

Measure three states: focused, in the background (without focus), minimized / in
the tray. Expectation: ≈ 0 % at idle and with a hidden window.

## Tests

- `cargo test -p egui-host --all-features` — unit tests (`pacing`, `ctl`, `wake`,
  `render`, `tray`, `config`) and Harness tests on a virtual clock. Tests with a
  real window (`tests/window.rs`, `exit_first.rs`, `create_panic.rs`,
  `early_wake.rs`, `early_wake_thread.rs`, `exit_hidden.rs`,
  `exit_hidden_tray.rs`, `unchanged.rs`) are marked `#[ignore]` and are **not run**
  by this command.
- The `accesskit` feature (off by default) enables UI Automation through AccessKit: enable it in an application that needs accessibility (K14).
- The `testing` feature exposes `egui_host::testing::Harness`: a real `HostApp`
  through the `Pacer`, `wake` and `egui::Context` on a virtual clock, without a
  window or GPU (creation: `new`, `early(..).create(..)` — threads get the
  `Waker` / `Sender` before the application; input and window: `advance`,
  `input`, `set_focused`, `minimize`, `minimize_like_windows`,
  `restore_same_size`, `volume_change`, `close`, `set_gpu_info`; checks: `stats`,
  `frames`, `floor`, `app`, `poisoned`, `waker`, `sender`).
- Tests with a real window are marked `#[ignore]` and run manually one file at a
  time, for example:
  `cargo test -p egui-host --all-features --test window -- --ignored --test-threads=1`
  (likewise `--test exit_first`, `create_panic`, `early_wake` and the others from
  the list above).
- Manual checks (Win+L, turning the display off, RDP, `--transparent` on WARP)
  require a live window.

## Window metadata in background logic

`background` receives current native window
metadata (`raw.focused` and viewport info), including changes since the last
UI frame. Pending keyboard, text and viewport events stay with the backend
for the next UI frame. As defined by egui `run_logic`, other `InputState`
values and editor state still describe the last UI pass; use `raw.focused`
or `WindowCtl::focused()` for current native focus during background work.
The testing Harness starts focused and reproduces focus loss and same-size
restore in both `Frame` and the next UI input. These headless checks do not
replace native DPI, IME, RDP or session-restoration tests.

## Numeric and shutdown boundaries

An unrepresentable background frame floor, such as `Duration::MAX`, parks
future painting after the last frame. It never becomes an immediate retry.
An absolute deferred deadline remains available when focus restores a
representable floor. Background application deadlines remain separate.

Closing or dropping the message receiver releases accepted but undelivered
payloads even if external `Sender` clones survive. Concurrent delivery at
shutdown still requires application acknowledgements; a rejected send
returns ownership in `Closed<M>`. The live queue has no payload cap or
backpressure policy: producers must bound outstanding work themselves.

`ChromeStyle::normalized()` keeps ordinary values and colors; nonfinite
values use defaults, negative values become zero. Sizes are capped at 4096
points, hover fade at 10 seconds and hover zoom at 16. Drawing additionally
fits system buttons, icons and resize zones to their available geometry.
Resize uses the initiating primary press position; cursor hover uses the
latest position separately.
System buttons retain logical focus across native blur but ignore the
unfocused Enter/Space fake click; independent pointer and AccessKit clicks
remain valid.
Modified or repeated Enter/Space does not activate the focused button;
these input events remain available to other handlers.

The idle/wake checks for these contracts use virtual time and logical
counters; they do not claim CPU/RSS measurements or native DPI/IME
certification.

## Non-goals

- Not a cross-platform host: Windows only.
- No glow backend and no eframe-compatible API.
- One main window: no multiple windows or viewports.
- No own "heartbeat" timer and no polling: whoever wants periodicity asks for it
  through `animation()` / `wake_after`.
- It does not work around a Windows limitation: the OS does not report a window
  that is focused but completely covered by another — with an animation it paints
  in vain (without an animation — 0 frames).
- It does not draw the shadow of a transparent window and does not own the
  contents of the backdrop.

## WARP rendering cost

The software adapter retains the previous image and rasterizes a conservative
damage rectangle when only part of the UI changes. It redraws all overlapping
layers inside that rectangle, then copies the complete retained image to the
swapchain. Swapchain contents are never assumed to survive Present.
Shaders, dithering, resolution and frame pacing remain unchanged. Hardware
adapters continue using the direct rendering path. This requires surface
`COPY_DST` support and uses two additional four-byte-per-pixel textures.

Texture changes, callbacks, changed shape counts or clips, custom tessellation,
uncertain bounds and changes to the frame key require a full redraw.
Invalidation, resize and recovery release the retained textures. The benefit
depends on the changed area; continuously changing the entire window still
costs a full software render. The native pixel oracle (2026-10-11) matched a
full render byte for byte.

## Native dialog ownership

CreationContext::native_window() returns a cloneable owned window handle
implementing HasWindowHandle and HasDisplayHandle. Keep it alive while a
worker displays a parented native dialog; release it when the worker stops.

## Fonts

`default_fonts` (on by default, like eframe) enables egui's built-in fonts:
Latin, Cyrillic, Greek and the emoji/icon font. Since egui 0.37 they are no
longer part of egui's own default features, so a consumer with
`default-features = false` that does not install its own fonts must list
`default_fonts` or text renders as tofu.

### The egui-fonts font set (feature `fonts`)

The `fonts` feature pulls in `egui-fonts` (the embedded-font manager) and the
`HostConfig::fonts` field:

```rust,ignore
use egui_fonts::{FontSet, MonoFont, UiFont};
let config = egui_host::HostConfig::new("app")
    .fonts(FontSet::new().ui(UiFont::Inter).mono(MonoFont::JetBrains));
```

`Host::run` calls `egui_fonts::install` once per context, before `create` and the
first frame (in tests `testing::HarnessBuilder::fonts` does the same). Which fonts
are embedded into the binary at all is decided by the `egui-fonts` cargo features
that the application enables on its dependency (`default = []`: without features
there are no fonts). An installation error (a file was not read, a font was not
compiled in) does not stop startup: the message goes to `tracing::error!`, and the
window works with egui's default fonts. The result — an `InstallReport` or a
`FontError` — is received by `create`: `CreationContext::fonts()` (`None` if no
set was given). An application for which a font is mandatory decides itself:
show a message or terminate. A repeated `egui_fonts::install` of the same set
changes nothing and allocates no memory.

**System fonts.** The host does not install system fonts itself.
`FontSet::system_fallback(true)` (the `system-fonts` feature of `egui-fonts`) and
`egui_host::fonts::install` are two different system providers; choose one way.
Without the `fonts` feature the behavior, the dependency graph and the binary size
do not change (`scripts/check.sh` verifies that `egui-fonts` is not in the
`egui-host` graph).

### Optional system fonts on demand

Enable `system-fonts` explicitly:

```toml
egui-host = { path = "../egui-custom-mods/egui-host", default-features = false, features = ["default_fonts", "system-fonts"] }
```

`fonts::install(ctx)` adds egui 0.37's `FontProvider` from
`egui_system_font_provider` (fontique, the OS's own fallback — DirectWrite on
Windows). For a character no installed font has (CJK, Arabic, Devanagari, …)
egui asks the OS and appends the found font to that family's fallback chain.
fontique looks fonts up by script; characters of the `Common` script (CJK
compatibility forms U+FE30–FE4F, box drawing, symbols) and emoji it may miss,
so on a miss the host also tries `fonts::FALLBACK_FAMILIES` (Segoe UI Emoji,
Segoe UI Symbol, Microsoft YaHei, …) by cmap: a face is taken when it maps the
character to a glyph epaint can draw (outline, COLR or bitmap). Colour emoji
render in colour (epaint `color_fonts`, enabled by the provider).
Primary, icon and named families stay intact. The provider lives apart from
`FontDefinitions`, so a full `Context::set_fonts` keeps it. System fonts are
enumerated on a background thread from the call; the first lookup of a missing
character waits for it. Font files are memory-mapped, not copied. Call it once
per context; `fonts::install_provider` takes a `SystemFontProvider` built with
`with_locale` to choose between fonts of one script (Simplified/Traditional Han).

The host never installs system fonts by itself. Without the feature the
`fonts` module and the provider are absent from the dependency graph. The
provider parses with epaint's own `skrifa` 0.44 / `read-fonts` 0.41:
`cargo tree -d -e normal -p egui-host --features system-fonts` lists no
`skrifa` or `read-fonts`; `scripts/check.sh` enforces this. Verified on
Windows 11 with `cargo run -p egui-host --example demo --features
system-fonts -- --fonts --shot out.ppm`.

```rust,no_run
# #[cfg(feature = "system-fonts")]
# {
let ctx = egui::Context::default();
// Application and icon fonts can be set before or after this call.
egui_host::fonts::install(&ctx);
# }
```

Live check in a real window: `cargo run -p egui-host --release --example fonts_live --features fonts,egui-fonts/ui-inter,egui-fonts/scripts-non-cjk,egui-fonts/cjk-all,egui-fonts/emoji-color-flags` (`FONTS_LIVE_PPP`, `FONTS_LIVE_SHOT=<png>`; prints `FONTS_LIVE ... tofu=N`).

## Display quality and localized chrome

Focused frame pacing follows the current monitor refresh rate (10–1000 Hz),
with presentation synchronized by the backend. Background pacing has a separate
configurable interval. No timer runs just to produce idle frames. Monitor moves,
display mode changes and DPI events update the corresponding host state.
Fractional DPI remains floating point until physical clipping/pixel snapping;
WARP damage is compared byte for byte with a full render, including live scale
changes. This verifies rendering logic, not every physical monitor or driver.

Use the `TitleBar::labels` field (borrowed `chrome::ChromeLabels`) for
application-language accessibility names. `ChromeLabels::default()` is Russian;
button IDs, commands and focus behavior do not depend on the labels:

```rust
let labels = egui_host::chrome::ChromeLabels {
    minimize: "Minimize", maximize: "Maximize",
    restore: "Restore", close: "Close window",
};
// chrome::title_bar(ui, frame, &TitleBar { labels, ..TitleBar::new(title, &style) });
```

Architecture, consumer integration and the limits of native validation:
[display audit](../docs/HOST-DISPLAY-AUDIT-2026-10-11.md).

## Fair message delivery

Lossless `Sender` commands preserve FIFO ordering. A wake delivers up to 256
messages, with a cooperative budget of the smaller of one quarter of the monitor
interval and 2 ms. Unprocessed messages remain ahead of newer publications and
rearm the event loop. Shutdown releases the entire tail even with live senders.
An individual callback cannot be preempted, so keep `on_message` short.

Use `Published` for latest progress/state snapshots and `Interest` for worker
interest, rather than queueing every intermediate snapshot as a command. The
lossless queue is not a bounded-memory transport; the delivery budget protects
turn length, not producer admission.

WARP clips shapes before tessellation so epaint coarse culling can avoid geometry
outside damage. Full damage renders directly into the saved texture and copies
once to the surface; partial damage uses the scratch texture and preserves all
intersecting layers. The final native oracle retains exact pixel equivalence.
