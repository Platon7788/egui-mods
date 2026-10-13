# egui-prof

> **Status:** phases 3 (full panel), 4 (external [`prof-viewer`](../prof-viewer)), 5a (locks), 5b (call stacks with symbols, Stack / Source view) and 6 (memory view) done; remaining — call graph, panel debts (SPEC §14) — see [`docs/NEXT.md`](../docs/NEXT.md), [`prof-core/docs/NEXT.md`](../../useful-lib/prof-core/docs/NEXT.md) and the spec [`prof-core/docs/SPEC.md`](../../useful-lib/prof-core/docs/SPEC.md).

Profiler panel for [egui](https://github.com/emilk/egui) 0.36 on top of the
headless [`prof-core`](../../useful-lib/prof-core): thread timeline with
level-of-detail rendering, frame bar, history minimap, stats table, call
tree, flame graph, message log and analysis views (insights, find zone,
compare with a baseline, locks, memory, call stack / source with symbols),
plus an opt-in guided layout over the same tools
([Guided investigation](#guided-investigation-variant-c)).
Recording and analysis live in `prof-core`; this crate only draws a
`prof_core::Capture`; stack symbolization (PDB / DWARF / exports) runs in
the background through [`prof-symbols`](../../useful-lib/prof-symbols).

Built for VectRE-sized loads (100k–1M zones/s, many threads): the timeline
uses pixel-bounded LOD queries. Aggregate queries, message indexing, search
navigation and call-tree preparation run in bounded background workers.
This does not make every interaction pixel-bounded: location/filter masks
and source replacement can still cost linear work, and pinned result snapshots
are outside a strict total RAM cap. See [Known limitations](#known-limitations).

## Requirements

- Rust 1.99+, edition 2024, egui 0.36.
- **Sibling checkout**: `prof-core` and `prof-symbols` are path
  dependencies (`../../useful-lib/…`), so `useful-lib` must sit next to
  `egui-custom-mods`:

  ```text
  Rust_Projects/
  ├── egui-custom-mods/egui-prof   ← this crate
  └── useful-lib/prof-core
  ```

- Workspace components used: `egui-mods-core` (text elision, WCAG ink,
  sanitizers, navigation history), `egui-vtable` (stats, messages),
  `egui-vtree` (call tree), `egui-tabs` (view switcher).

## Quick start

The application owns one `Collector` (a sink of the profiler: `update()`
once per frame takes what was drained — by the background collector
thread if it runs, otherwise `update()` drains itself); any number of
panels read its `&Capture`.

```rust
use egui_prof::{ProfConfig, ProfState, ProfTheme, prof_view};
use prof_core::{Collector, Profiler, install, profile_scope};

let profiler = Profiler::new();
profiler.set_enabled(true);
let profiler = install(profiler).expect("once per process");
let mut collector = Collector::new(profiler.clone());
let mut state = ProfState::new();

// every frame:
fn frame(ui: &mut egui::Ui, collector: &mut Collector, state: &mut ProfState) {
    collector.update();
    let ev = prof_view(
        ui,
        egui::Id::new("profiler"),   // explicit, global: two panels never collide
        collector.capture(),
        &ProfConfig::default(),
        &ProfTheme::dark(),
        state,
    );
    if let Some(paused) = ev.pause_requested { collector.set_paused(paused); }
    if ev.clear_requested { collector.clear(); }
    if let Some(src) = ev.go_to_source { /* open src.file:src.line */ }
}
```

One-liner: `ProfPanel::new(id).with_collector(Collector::new(p))` and
`panel.show(ui)` — it updates the collector and executes pause / clear
itself. `ProfPanel::show_capture(ui, &capture)` draws a shared or loaded
capture.

**Event-driven (recommended for dense recording):**
`ProfPanel::new(id).with_live(LiveCollector::new(p)?)` — ingest runs in the
`prof-ingest` thread, the frame only reads an immutable snapshot
(`LiveCollector::read` → `Arc<Capture>`, never waits for ingest), and the
panel repaints **only** when a snapshot is published (`set_on_change`, at
most `repaint_fps`): idle or paused — zero frames, no timers.
`ProfPanel::live()` gives the collector (pause, retention, stats). The
synchronous `with_collector` path is event-driven too: the panel
subscribes to `Collector::set_on_data` — `update` drains everything and
the profiler's collector goes to sleep without a timer; the first record
written after that (by any thread except the UI thread) requests a frame.
The tail after recording is switched off (ends of open zones) and
recording switched on from code arrive the same way — no polling, zero
frames when idle. Records of the panel's own UI thread never request a
frame (`set_ignore_thread`): an app that profiles its own frame
(`profile_frame!` in `App::ui`) would otherwise repaint itself forever.
Repaints go to the panel's viewport (`request_repaint_after_for`), not the
root one. An external window instead of an in-app panel: `prof-shm`
(`ShmProducer`) + [`prof-viewer`](../prof-viewer).

**Hide the panel without losing the history:** `panel.set_visible(false)`
(with `with_live`) detaches the history from the profiler
(`LiveCollector::detach`): the history stays (it can still be shown and
saved), the profiler stops writing into it (an `on_demand` profiler with no
other sink stops recording; `prof-shm` keeps receiving), and neither the
ingest thread nor the UI wake up. `set_visible(true)` reattaches; the gap
is marked on purpose — no lost blocks, no dangling zones, no false leaks —
and shown on the timeline as a dimmed "history detached" band.
`show` does not change the state; a hidden panel that is drawn anyway shows
the frozen history with a "hidden: not recording" note. `is_visible()`;
`set_visible` returns `false` (and does nothing) without a live collector.

**Save / export / baseline in the background:** `panel.save_to(path)`
(`.prof`), `panel.export_chrome_trace(path)` and `panel.load_baseline(path)`
(becomes the comparison baseline by itself) run on a `prof-io` thread and
return an `IoTicket`; the result (`IoDone { ticket, op, path, result }`)
arrives in `ProfEvents::io` of the frame that the finished operation
requested — no polling. The app only picks a path:

```rust,no_run
# fn pick() -> Option<std::path::PathBuf> { None }
# fn demo(ui: &mut egui::Ui, panel: &mut egui_prof::ProfPanel) {
let ev = panel.show(ui);
if ev.save_requested && let Some(path) = pick() {
    let _ = panel.save_to(path);
}
if ev.export_requested && let Some(path) = pick() {
    let _ = panel.export_chrome_trace(path);
}
if ev.baseline_requested && let Some(path) = pick() {
    let _ = panel.load_baseline(path);
}
for done in &ev.io {
    if let Some(e) = done.error() {
        eprintln!("{}: {e}", done.path.display());
    }
}
# }
```

Writes use unique `create_new` temporary files, sync and rename over the target,
so a failed save keeps the previous file. Without `ProfPanel` (several tabs, your own
captures) use `ProfIo<T>` directly: `save` / `export_chrome_trace` / `load`
with a caller tag `T`, `set_repaint(ctx, viewport)` (or `set_on_done`) for
the completion event, `take_done()` in the frame, `busy()`, `cancel(ticket)`.

- `ProfIo::with_config(ProfIoConfig { workers, max_operations,
  max_input_bytes, max_model_bytes })` — defaults: 2 workers (1…8, at most
  `max_operations`), 8 admitted operations (1…64; running, pending and
  finished-but-not-taken results all count — a full queue returns
  `ErrorKind::WouldBlock`), load limits 256 MiB of input and 512 MiB of
  estimated decoded model (`prof_core::export::LoadLimits`). The model
  limit is an estimate checked between blocks, not an RSS cap.
  `ProfIo::config()` returns the normalized values.
- Shutdown: dropping a `ProfIo` cancels its operations without waiting;
  `finish_writes_on_drop()` lets accepted saves / exports complete instead
  (loads are still cancelled). `shutdown_handle() -> ProfIoShutdown`, and
  after the `ProfIo` is dropped, outside the UI (e.g. once the event loop
  has closed), `ProfIoShutdown::wait()` blocks until its workers finish.
  Never call it from a worker or an `on_done` hook.
- `write_atomically(path, |w| …)` — the same unique-tempfile + rename
  writer for app-owned files; synchronous, call it from a worker thread.

`ProfIo::load` promotes decoded lanes and call-site accumulators to shared
storage with `Capture::snapshot()` on its existing worker before publishing
the immutable capture. Later analysis clones still cost O(lanes + call-sites)
reference work, but do not repeat owned accumulator/histogram copies. This
publication policy matches `LiveCapture`; arbitrary captures supplied directly
by callers and the synchronous `Collector` are separate domains. Cancellation is checked
before and after promotion; a promotion itself is not preemptible. Existing
load limits and bounded admission remain in force.

### Stop recording

"Stop recording" (`ProfEvents::pause_requested`, `ProfState::is_paused`)
= `Collector::set_paused(true)`: the collector keeps draining the
profiler (producer buffers never fill, memory does not grow) and discards
the data; the history and the view freeze; the panel stops requesting
repaints. Retention (`Collector::set_retention`) is the collector's job —
the view never drops data. To freeze the *picture* without losing data,
detach the live view (below).

### Live view: nothing slips away

While recording, the view is in one of three states
(`ProfState::live_view() -> LiveView`, change events
`ProfEvents::live_view_changed`); recording goes on in all of them:

| State | Window | Enters |
|-------|--------|--------|
| `Following` | right edge = the recording's tail | start; "● Live" button, `End`, the "Go live" pill, `ProfState::go_live()` |
| `Held` | stays while the pointer is over the timeline or the frame bar — the zone under a still pointer and its tooltip do not change | hovering (`ProfConfig::live_hold_on_hover`, default `true`); leaving returns to `Following` in the same frame |
| `Detached` | stays until you go live | any deliberate action on the view: zoom, pan, clicking a zone (`detach_on_select`, default `true`), a frame, the minimap, a message, jumps from views, "Whole history", `set_window`, "● Live" pressed while following ("freeze the view") |

- The toolbar's "● Live" toggle shows the state (lit while following or
  held) and freezes / resumes the view; in `Detached` a pill "Go live +Δ"
  in the timeline's top-right corner says how far the recording has run
  ahead and goes live on click; `Held` shows "Live — held". `End` over the
  timeline goes live too. Going live with the pointer over the timeline
  does not re-hold until the pointer leaves.
- When retention drops the data under a stopped window (or it is panned
  outside the history), a banner "The window is outside the stored
  history" offers "Go live" and "Whole history"
  (`ProfState::window_evicted()`).
- **Frame bar bound to frame numbers.** A column is a range of frame
  *numbers* (`FrameSet::frame_number`), not "the n-th slice of whatever is
  stored": frames narrower than a pixel are packed `2^k` per column
  (column = `number / frames_per_column`, max of the column). Columns are
  anchored to numbers, so new frames append on the right and never move
  the bars or change which frame is under the pointer. Until you touch
  the bar, while following (and for files) it fits the whole stored
  history (level 0 = one frame per `frame_bar_px`; the level grows at once
  when the history doubles, drops only with room to spare); held or
  detached it stays put. The bar has its own camera (see «Camera»); when
  the timeline window is moved entirely off the bar by a user action, the
  bar glides to it. The timeline window is outlined on the bar.
- **Stable Y scales.** Memory lanes, plot/counter lanes and the frame bar
  (`FrameBarScale::Auto`) use 1-2-5 "nice" bounds that grow at once and
  shrink only after the data stays below 40 % of the scale for
  `axis_shrink_ms` (2 s); shrinking happens on frames that are drawn
  anyway (no timer). Axes are labelled (memory: scale top; plots: top and
  bottom; frame bar: budget and scale top) with faint grid lines. The
  frame bar defaults to a fixed scale of 2 × budget
  (`FrameBarScale::Budget(2.0)`): a longer frame is drawn to the top with
  a "clipped" notch (`frame_clipped`), its duration is in the tooltip.
  Plots default to the window's values (`PlotScale::Window`); an outlier
  outside the window no longer flattens the line.
- **Files open fitted** to the whole history, not following
  (`fit_on_open`, only for `live == false`).
- **Views below do not churn.** Flame graph, call tree, stats (window
  scope) and the window-scoped analysis views (find zone, locks, memory,
  hot stacks) are keyed by the *window's* data generation: a stopped
  window whose data has settled (`Capture::settle_ns` past its end, not
  being evicted) is not recomputed by recording beyond its edge.

**Changed defaults — each one is a single field away from the old
behaviour:**

| Default | Old behaviour |
|---------|---------------|
| hover holds the live window | `live_hold_on_hover: false` |
| clicking a zone detaches | `detach_on_select: false` |
| frame bar scale 2 × budget | `frame_bar_scale: FrameBarScale::Auto` |
| plot scale by window | `plot_scale: PlotScale::History` |
| files open fitted | `fit_on_open: false` |

Frame bar columns now start at the left edge (by frame number) instead of
being right-aligned — there is no switch for the old, shifting layout.
The "Follow" toggle became "● Live"; the pause button reads "Stop
recording" / "Resume recording" (`ProfStrings::pause` / `resume`).

### Camera: smooth zoom and pan everywhere

Every horizontal axis — the timeline (with memory and plot lanes), the
frame bar (domain: frame numbers), the Memory view's churn chart and
size histogram, the Find zone histogram (log of the duration) — is driven
by one axis camera:

- **Zoom to the cursor without drift.** The wheel (default
  `WheelMode::Zoom`), Ctrl+wheel and pinch accumulate factors into a
  target; the camera approaches it exponentially (`zoom_anim_ms`, 70 ms)
  keeping the invariant «time under the cursor, fraction of the window» —
  the point under the cursor stays put on **every** animation frame, and
  the result does not depend on the frame rate or on how the scroll was
  split into events (raw wheel events, smoothed by the camera only).
- **Pan** by dragging, 1:1 with the pointer; Shift+wheel and horizontal
  trackpad scroll pan too (a wheel notch — animated, trackpad —
  immediate).
- **Inertia.** Released above 300 px/s, the view keeps moving and decays
  (`fling_decay_ms`, 250 ms: the whole throw is `v · τ`); a press catches
  it at once; stopping before release throws nothing.
- **Animated transitions** — fit a zone / run / frame / message / memory
  moment / whole history, window history (Alt+←/→), `set_window_animated`,
  "Go live" — take `fit_anim_ms` (250 ms) with an ease-out around the
  fixed point of the old → new window map: both edges arrive together,
  exactly on time.
- **Soft bounds.** User panning never goes more than half a window past
  the data; after a release or a throw the view glides back to the data's
  edge (no spring while dragging).
- **Minimap brush.** The window frame on the minimap can be dragged
  (moves the window), its edges resized (the other edge stays), a click
  outside glides the window there, double-click shows the whole history,
  the wheel zooms the timeline window.
- **Frame bar, churn, histograms.** Wheel zooms around the item under the
  cursor, drag pans (frame bar: `frame_bar_drag`, default `Pan`;
  Shift+drag selects a frame range — `FrameBarDrag::Select` swaps them;
  Find zone: drag selects a duration range, middle drag / Shift+wheel
  pan), double-click returns to «everything». A zoomed frame bar keeps
  riding the last frame while following only if its right edge is at the
  last frame. The Find zone range and zoom survive recomputation.
- **Toolbar:** `−` / `+` (zoom ×1.5 around the centre,
  `ProfState::zoom_out` / `zoom_in`), "Fit zone", and the window length
  indicator ("Window 12.4 ms") — click for presets 1 ms … 10 s
  (`set_window_len`; while following, the right edge stays at the tail).
- **Keys** (timeline hovered or focused): W / S zoom, A / D pan with
  acceleration (×1 → ×4 over half a second of holding), ← / → pan 10 %,
  ↑ / ↓ zoom — animated steps.
- **Live view:** any camera action detaches (`LiveView::Detached`);
  "Go live" / `End` is an animated transition to the tail that keeps
  tracking the tail while it runs.
- **Event-driven.** An animation or a throw is the only source of frames
  without input: `request_repaint` only while something moves
  (`ProfState::is_animating`, `ProfEvents::window_animating`); when it
  ends — not a single frame (`repaint_delay() == MAX`, tested).
  Analysis views keyed by the window wait for the animation to end, like
  for a drag.

**Changed defaults — each one is a single field away from the old
behaviour:**

| Default | Old behaviour |
|---------|---------------|
| plain wheel zooms the timeline (`WheelMode::Zoom`) | `wheel_mode: WheelMode::ScrollLanes` |
| zoom, wheel pan and transitions are animated | `animate: false` |
| thrown views keep moving | `fling: false` |
| dragging the frame bar pans (Shift+drag — range) | `frame_bar_drag: FrameBarDrag::Select` |

`ProfEvents::window_changed` reports where the camera is going
(`ProfState::window_target`); during an animation `ProfState::window` /
`window_f64` / `time_at_x` / `x_at_time` describe the intermediate window
of the current frame.

### Selection, measurement and navigation

- **Range selection with measurement.** Shift+drag over the lanes or a
  plain drag on the ruler selects a time range (`range_select`): a
  translucent band over the lanes, the ruler, the frame bar and the
  minimap, and a pill with the duration, start – end (in the ruler's
  time) and the number of zones and frames that intersect it
  (`O(threads × depths × log n)`). Esc or the menu clears it; in the live
  view selecting detaches. API: `ProfState::selection` /
  `set_selection` / `fit_selection`, `ProfEvents::selection_changed`.
- **Zoom box.** Middle-button drag or Ctrl+drag draws a box; on release
  the window becomes the box (animated, the previous window goes to the
  history) — `zoom_box`.
- **Double click:** on a zone — fit the zone; inside the selection —
  fit the selection; on empty space or the ruler — zoom out ×4 around the
  cursor. `F` fits the selected zone, otherwise the selection; the
  toolbar shows "Fit selection" while there is one; the ruler / empty
  space context menu has "Zoom to selection", "Statistics / Flame graph /
  Call tree of the selection" and "Clear selection".
- **Views of the selection.** Statistics (Window / **Selection** /
  History), the flame graph and the call tree (Window / **Selection** /
  History) can be computed over the selected range (`ViewScope`,
  `ProfState::set_stats_scope` / `set_flame_scope` / `set_tree_scope`).
  A selection may cover millions of zones, so it is computed on a
  background thread (`egui-prof-range`, a cheap `Capture` snapshot, only
  the latest request per view): UI frames never wait for it (measured:
  `tests/perf.rs`), the header says "computing…" meanwhile, and the
  previous rows stay until the result arrives. Without a selection the
  view says how to make one.
- **Shared time cursor.** A thin vertical line under the pointer runs
  through the timeline (lanes, plots, memory lanes), the frame bar and
  the minimap — wherever the pointer is — with the time on the ruler
  (`ProfState::hover_time`, theme `cursor_line`). It is computed at the
  start of the frame from the previous frame's rectangles, so every view
  draws it in the same frame; it adds no frames of its own — only pointer
  motion repaints (tested: `repaint_delay() == MAX` once the pointer
  stops).
- **Absolute ruler.** Tick labels show the time since the start of the
  recording (the capture's time zero) with precision following the tick
  step (`1.25 s`, `250 ms`); a tick keeps its label while you pan. The
  ruler's context menu switches between "Time since recording start",
  "Wall clock" (`14:03:12.25`, from the stream's wall time plus
  `wall_clock_utc_offset_min`) and the old "Offsets from a mark"
  (`ruler_mode`, `ProfState::set_ruler_mode`).
- **Window history** records camera steps too: wheel, drag, W/S/A/D and
  arrow steps closer than `coalesce_history_ms` (400 ms) merge into one
  entry, so Alt+← returns to the view before a zoom gesture. Toolbar
  ◀ ▶ buttons; `ProfState::can_navigate`, `navigate`.
- **Frames and ends.** `[` / `]` — previous / next frame of the selected
  frame set (window = frame; from a window that is not a frame — the frame
  under its centre); `Home` — start of the history; `End` — go live (a
  file: end of the history); `Z` — whole history.
- **Search: next / previous match.** Enter / Shift+Enter in the search
  field, F3 / Shift+F3 over the timeline, or ▲ ▼ next to the field walk
  the matching zones in time order (start, thread, depth; wrapping around)
  over the visible lanes: the zone is selected, the window glides to it
  (same length if it fits), the lane scrolls into view, the live view
  detaches. The counter "k/N" is counted in the background
  (`ProfState::search_step`, `search_counter`). The walk only reads the
  zones between the current match and the next one.
- **Flags.** `M` drops a flag at the cursor (or the window centre); flags
  are drawn on the ruler with their labels and as lines through the
  lanes; clicking a flag on the ruler centres the window on it; the
  "Flags (N)" menu lists them with editable labels, "Go to" and
  "Remove". Flags live in `ProfState` (the panel has no persistence of its
  own): `flags`, `add_flag`, `remove_flag`, `rename_flag`, `set_flags`
  (restore), `go_to_flag`; `ProfEvents::flags_changed` tells you when to
  save them. They are not written to `.prof`.
- **Help.** `?` over the panel (or the "?" button) opens an overlay with
  every gesture and key in the current language
  (`ProfStrings::help_rows`); `?`, Esc or "Close" hide it
  (`ProfState::help_open` / `set_help_open`).

While the timeline has keyboard focus the arrow keys pan and zoom instead
of moving egui's focus to neighbouring buttons.

**Changed defaults — each one is a single field away from the old
behaviour:**

| Default | Old behaviour |
|---------|---------------|
| Shift+drag and a drag on the ruler select a range | `range_select: false` (both pan) |
| middle-button drag and Ctrl+drag draw a zoom box | `zoom_box: false` (both pan) |
| ruler labels are absolute (time since start) | `ruler_mode: RulerMode::Offsets` |
| wheel / drag / key steps are recorded in the window history (merged) | `coalesce_history_ms: 0.0` |

New gestures on previously unused input (double click on empty space,
`[` `]` `Home` `Z` `M` `F3` `?`) need no switch.

### Polish: plots, labels, density and lanes

- **Plots and counters on the core envelope.** A plot lane asks
  `prof_core::Series::envelope_into` for one bucket per pixel: min, max,
  first and last point of each bucket, from the series' min/max pyramid
  (`O(pixels × log n)`, however many samples the window holds;
  `DebugStats::plot_buckets`). Buckets sit on a fixed time grid (a
  power-of-two width), so a one-sample spike is drawn at any pan and zoom
  and the line does not flicker while the window scrolls. The line is one
  `PathShape` clipped at the lane edges; bucket ranges and the fill under
  the line go into the frame mesh; a standing window reuses its envelope.
  Memory lanes use the same grid (`MemSeries::envelope_aligned_into`).
- **Value under the cursor** on plot lanes: a dot on the line and a
  tooltip "name: value, time". The lane menu switches its Y scale between
  the window and the whole history (`ProfState::plot_scale_of` /
  `set_plot_scale`); the whole-history range is exact after retention.
- **Duration in zone labels**: "name  1.23 ms" when the whole name and
  the duration fit, otherwise the name alone (elided if needed) —
  `zone_duration_labels`. Duration galleys are cached by the value rounded
  to three significant digits.
- **Rounded zones**: `ProfTheme::bar_rounding` (2) is now used — zones
  wider than 32 px get chamfered corners, selection / hover outlines the
  same radius; narrow zones and merged LOD runs stay rectangles.
- **Row density**: `ProfConfig::density` — `Density::Compact` (rows 14 px,
  headers 16 px, labels 1 px smaller), `Normal` (the config's own sizes,
  default), `Comfortable` (22 / 24 px, labels 1 px larger); the timeline's
  empty-space menu switches the panel's density (`ProfState::set_density`).
- **Lane height animation**: collapsing / expanding a lane, a new nesting
  depth or a density change move the lanes below smoothly over
  `lane_anim_ms` (120) instead of jumping; frames are requested only while
  it runs (`DebugStats::lanes_animating`).
- **Lane order**: the Threads menu has a name filter, "Collapse all /
  Expand all" and ▲ ▼ per lane; the lane menu — "Move up / Move down" and
  "Collapse all / Expand all" (`ProfState::move_lane`, `move_lane_to`,
  `set_all_lanes_collapsed`). Dragging a lane header to reorder is opt-in
  (`lane_drag`; by default a drag on a header pans, as before).
- **Wheel over a lane header** scrolls the lanes in any wheel scheme, like
  the scrollbar (`header_wheel_scrolls`).
- **Window handles on the frame bar**: small tabs at the top of the frame
  bar mark the timeline window's edges; dragging one moves the window's
  start or end (the previous window goes to the history); below the tabs
  a drag still pans the bar (`frame_bar_handles`).
- **Axes of the Memory and Find zone charts**: churn per frame, the size
  histogram and the Find zone histogram get a stable Y scale (nice bounds,
  grows at once, shrinks after `axis_shrink_ms`) over the visible bars with
  the top labelled; the Find zone histogram also labels durations on X and
  has a "Linear axis" toggle (logarithmic by default;
  `ProfState::set_find_hist_linear`).
- **Find zone in the selection**: a "Selection" scope next to "Window" /
  "Whole history" and the selection menu item "Find zone in the selection"
  (`ProfState::find_scope` / `set_find_scope`).
- **Keys**: Shift+Z — previous window; Ctrl+F over the panel — focus the
  search field; double click on a merged run — fit the run. Z and M react
  only when pressed without modifiers.
- **Smooth following** (opt-in): `follow_smooth_ms` lets the live window
  glide after each portion of data instead of stepping; it costs frames
  between data portions, hence off by default.
- **Throttles without idle spinning**: the minimap, statistics, flame
  graph, call tree, messages and background analyses treat a deadline less
  than a frame away as reached (egui wakes a frame early:
  `request_repaint_after` subtracts the predicted frame time) — no burst of
  zero-delay frames after data stops.

**Changed defaults — each one is a single field away from the old
behaviour:**

| Default | Old behaviour |
|---------|---------------|
| zone labels show the duration when it fits | `zone_duration_labels: false` |
| lane heights animate (120 ms) | `lane_anim_ms: 0.0` (or `animate: false`) |
| wheel over a lane header scrolls lanes | `header_wheel_scrolls: false` |
| frame bar has draggable window-edge tabs | `frame_bar_handles: false` |
| wide zones have rounded corners | `ProfTheme { bar_rounding: 0, .. }` |

## Guided investigation (variant C)

`ProfPanel::show_guided` and `show_guided_capture` lay the panel out as
question → scope → evidence → object → check. `prof_workspace` is the
free-function equivalent for applications that own a `ProfState` (pass your
own `ProfWorkspace`). It is a shell over the same `ProfState` and the same
analysis as the classic layout, not a second renderer: all eleven expert
tools stay reachable at any step, and the timeline is not mandatory.
`prof_view`, `ProfPanel::show` and `show_capture` keep the classic layout.

```rust,no_run
use egui_prof::{ProfPanel, SourceInfo, SourceKind};
# fn demo(ui: &mut egui::Ui, panel: &mut ProfPanel, capture: &prof_core::Capture, path: &str) {
// One id per opened file / attached process, not per snapshot.
let mut source = SourceInfo::new(path, path, SourceKind::File);
source.capabilities.write = false; // narrow further if needed
panel.workspace.set_source(source);
let ev = panel.show_guided_capture(ui, capture);
# let _ = ev;
# }
```

### Guided API

- `ProfWorkspace` (`ProfPanel::workspace`, a public field) holds only the
  guided state; data and results belong to `ProfState`. `question()` /
  `set_question(q, &mut state)`: `InvestigationQuestion::{Execution
  (default), Memory, Waits, Changes}` picks the starting tool and jumps
  to Evidence; it does not restrict the other tools. `step()` /
  `set_step`: `InvestigationStep::{Scope (default), Evidence, Object,
  Check}`. `scope()` / `set_scope` applies one `ViewScope` explicitly to
  the CPU aggregates (Stats, Flame, Call tree) and Find zone only. Memory,
  Locks, Compare and the other views keep their own rules and get no
  implied shared range. `open_view(view, &mut state)` and `back(&mut
  state)` work on a route history of at most 32 entries that holds no
  snapshots. A jump to Stack / Source from any tool enters the route as
  the Object step.
- `SourceInfo { id, label, kind, capabilities }`, built with
  `SourceInfo::new(id, label, kind)`. `id` is the **session**: keep it
  across the snapshots of one session and change it for a new file or
  process even if the generation is the same. `SourceKind::{External
  (default), Live, File, Empty}`. Defaults of `new`: `receiving` and
  `clear` only for `Live`; `write` for everything but `Empty`;
  `memory_accounting` and `in_process` off (`with_collector` / `with_live`
  set `in_process`).
- `SourceCapabilities` (`#[non_exhaustive]`: start from `SourceInfo::new`
  or `SourceCapabilities::default()` and assign fields): `receiving`,
  `clear` (asks for confirmation), `write`, `memory_accounting` (an
  "Enable memory accounting" button in the Memory question when the
  capture has no memory events → `ProfEvents::memory_accounting_requested`),
  `in_process` (process-wide counters such as "stack table full" apply to
  this history). They are permitted UI intents; the source owner performs
  the action from the returned events.
- A new source id clears the old selections, analysis results and the
  comparison baseline (reopen it explicitly); view, symbolization, path
  remapping, density and analysis budgets are kept. A late baseline load
  of the previous session is not applied, though its `IoDone` still
  reports the file operation; a failed load within the same session keeps
  the current baseline.
- `SourceNotice { text, error }`: the outcome of the last `save_to` /
  `export_chrome_trace` / `load_baseline` (or IDE launch) in the source
  card, muted on success, accented on error, dismissible; it lives until
  the next operation or session change, no timers (`ProfWorkspace::notice`
  / `set_notice`). `ProfEvents::io` is still delivered.
- `ProfPanel::with_source_label(label)` names a live source (the session id
  does not change). `show_guided_with(ui, |ui| …)`,
  `show_guided_capture_with` and `prof_workspace_with(…, Some(&mut slot))`
  draw app-owned controls in the source card row next to Pause.
- `ProfWorkspace::analysis_context(&capture, &state) -> AnalysisContext`
  describes the current **request** (source, generation, view, scope,
  range, thread, zone instance, call site). It is not proof that a result
  is fresh: the accepted result's context is
  `ProfState::analysis_result_context(view)`.
- `ProfPanel::with_ide_command(Some("code -g {file}:{line}:{column}".into()))`
  (opt-in) makes "Open in IDE" launch the editor itself: no shell,
  placeholders substituted in one left-to-right pass, existing absolute
  local files only. The path check and spawn run on the background thread
  `prof-ide` (`IdeLauncher`), which also `wait()`s the child, so the frame
  never waits; the thread requests the repaint that shows the result
  (errors go to the source card, strings in `ProfStrings`). On Windows a
  bare program name (`code`) that is not found is retried as `<name>.cmd`
  (VS Code ships `code.cmd`), and no console window is created.

### Design rules

- The oracle is the real `Capture` and the existing expert tools: the same
  query gives the same facts in both layouts. Data safety, explicit
  incompleteness and the result's version are hard requirements, not
  trade-offs against looks or speed.
- In the Scope step the timeline keeps the frame bar and the minimap;
  camera, search, threads, frame sets, flags and help sit in a collapsible
  navigation block (Ctrl+F opens it and focuses search).
- Wording stays honest: self / inclusive time is not called CPU load,
  allocator accounting is not called RSS, a wait is not called a proven
  cause, and an unknown amount is never shown as zero.
- Pausing the panel's intake is separate from the application's recording.
  Call-site recording commands from the zone menu change the process-wide
  call-site state; disconnecting a viewer does not roll them back.
- The guided shell would be reconsidered if it lost functions or context,
  or if its cost became significant next to the tool it wraps.

### Migrating to the guided layout and background search

- Exhaustive struct literals: `ProfStrings` gained the guided, status and
  command labels, so build translations on top of `..ProfStrings::ru()` /
  `..ProfStrings::en()`. `prof_core::Integrity` gained
  `text_storage_losses`: use `..Default::default()`, and do not add it to
  lost transport blocks as a count of lost events.
- Search is asynchronous: `search()` is the requested string,
  `applied_search()` the accepted normalized one; `set_search()` no longer
  means the mask is applied on the next frame. Check
  `search_mask_pending()` / `search_error()` and keep showing the previous
  result with its context until the new one is accepted. A terminal error
  needs an explicit new request, not a timer that repeats it.
- Worker completion wakes the viewport that submitted the job; do not add
  a polling timer for freshness. `analysis_busy()` and
  `analysis_quiescent()` tell running work from a finished wake-up; neither
  promises a result within a fixed number of frames. Headless tests wait
  for readiness with a deadline (`egui-test-rig`).
- `StackSubject::MessageInstance(MessageRef)` names one exact message; an
  exhaustive `match` on `StackSubject` needs the new arm. The old
  `Message { .. }` variant stays, but a timestamp alone does not tell
  apart several messages of one tick. An evicted `MessageRef` resolves to
  nothing; it is never replaced by the next message with the same time.
- `TextStatus` tells available-but-empty text from unavailable and
  truncated text. Do not replace "unavailable" with an empty string in
  your UI or export. Previews are bounded; the full stored text is in the
  details and on copy.

## Views

A segmented tab strip (`egui-tabs`, `TabControlConfig::segmented()`; ← / →
when it has keyboard focus) switches the lower view; the timeline stays on
top (split ratio `ProfConfig::timeline_fraction`, draggable splitter):

| View | What |
|------|------|
| Timeline | Thread lanes only, full height |
| Flame graph | Icicle of the window's merged call stacks (`CallTree`); click = focus, double-click = go to source, right-click menu |
| Stats | `egui-vtable`: name, count, total, self, % self, mean, min, max, p95 — window, selection or whole history, all threads or one; sortable |
| Call tree | `egui-vtree`: top-down / bottom-up; expansion survives rebuilds (keyed by call-path hash); search filters by a node mask (`TreeState::set_node_mask`), matches keep their ancestors |
| Messages | `egui-vtable`: time, thread, level badge, text; click centers the window on the message |
| Insights | rule results of `prof_core::insights` (`ProfState::set_budgets`): severity badge, rule, title; the selected row shows the detail and evidence links (frame / window / call site / zone / thread) that jump on the timeline |
| Find zone | every instance of the selected call site (or of names containing a substring), window or whole history, per thread: summary with p50/p90/p95/p99, log-scale duration histogram (drag selects a range, click clears), instance table (click → zone), ◀ / ▶ previous / next instance around the window centre |
| Compare | history vs a baseline: frame line (mean, p95, hitches) and a call-site table (base, now, Δ, Δ %, Δ calls, verdict badge). Baseline — a loaded capture (`ProfEvents::baseline_requested` → `ProfState::set_baseline`) or **the current history in one click** (snapshots are cheap), so before / after works inside a live session |
| Locks | `prof_core::sync::{Mutex, RwLock}` summary (`analysis::lock_report`), window or whole history, by name or per instance: acquisitions, contended (%), wait Σ / max, hold Σ / max; the selected row shows the worst wait (who waited, who held, where — a link to the timeline), the longest hold, acquiring call sites and blocking threads |
| Memory | memory accounting of `prof_core::mem` / `prof-alloc` (`analysis::memory_report`), window or whole history, all pools or one, all threads or one — see below |
| Stack / Source | the call stack of the selected object (zone, message, lock wait, allocation, leak group) with function names, `file:line` and inline frames; hot stacks of a call site / messages / lock waits; the source file from disk with the frame's line highlighted and per-line counters — see [Call stacks and source](#call-stacks-and-source) |

### Memory view

Needs memory records in the capture (`prof_alloc::ProfAlloc` as
`#[global_allocator]`, or manual pools `prof_core::pool!`); otherwise it
shows how to enable them and computes nothing.

- **Summary**: in use at the end of the window (and at its start), the
  window peak and the all-time peak — links that move the timeline to the
  frame holding the peak; allocations / frees / reallocations and bytes;
  allocations per frame (mean / p95 / max — a link to the worst frame);
  growth without return ("floor" of the last 120 frames) — a link to the
  run; "unknown fate", "unknown because of losses" (blocks of a thread
  that lost events — neither leaks nor live memory), byte sampling and
  integrity notes when present. When memory events were lost (a thread's
  ring overflowed, blocks lost in transport) a prominent warning heads the
  summary and the Leaks tab — "Recording incomplete — events lost: N ·
  leaks and totals are inaccurate" (hover: why and how to enlarge the
  ring). Frees without a recorded allocation are
  split in two:
  - "freed, allocated before accounting started" (small, neutral,
    `MemIntegrity::pre_start_frees`) — blocks allocated before `install`,
    during a pause of accounting or before the start of the received
    history (window, fonts, the profiler's own startup state) and freed
    later. Not an error; their size is unknown, so they are skipped;
  - "frees without an allocation" (warning color,
    `MemIntegrity::unknown_frees`) — an anomaly: the address was already
    seen after accounting started, so the block was allocated while
    accounting was on and its allocation is missing (or the free is a
    double free). A thread that lost events counts separately ("frees
    without an allocation after losses").
  The split follows the address history (SPEC §5.6): a block alive when
  accounting starts occupies its address until its free, so before that
  free the address is never seen; a never-seen address can therefore not
  prove an anomaly and is counted as "before start" (no false anomalies).
- **Zones** (`egui-vtable`, sortable): per call site — allocations,
  allocated, frees, freed, net (colored by sign), live count and bytes at
  the end of the window, max allocations in one frame. The selected row
  offers "Find zone" (also double-click / Enter), "Select call site"
  (outlined on the timeline) and "Go to source".
- **Leaks**: allocations of the window still live at its end, or the
  growth-without-return run; grouped by call stack (function names with
  `ProfSymbols`, otherwise `module+0xoffset`) or by allocating zone. The bar shows the full
  totals before the group limit: "N groups, X — first K shown". The
  selected group
  shows its stack one frame per line with **Copy stack**, a link to its
  allocations on the timeline and "Find zone".
- **Frames**: allocations per frame of the chosen frame set as bars (max
  per pixel column), frames of the current window highlighted, the worst
  frame marked, the mean as a line; click — window on that frame (the
  frame bar selects it too).
- **Stacks**: the allocation stack tree (`egui-vtree`) — top-down (root
  is the outermost frame, leaves are allocation sites) or bottom-up, all
  allocations of the window or only those live at its end; per node:
  allocated, count, live bytes, net, self and share; the hot path (a child
  holding at least half of its parent) is expanded by default, expansion
  and selection survive recomputation (keyed by the frame path). Built in
  the background from deduplicated stacks (`StackTree::build`,
  `O(stacks × depth)`).
- **Allocations**: individual allocations of the window in a virtual
  table (`egui-vtable`) over event indices of the snapshot — time, thread,
  zone, pool, size, address, stack (top frame), state (live / freed /
  unknown fate) and lifetime; filters "live only" and minimum size (plus
  the view's pool and thread). A frame formats only the visible rows
  (`DebugStats::mem_list_cells`); no sorting or text search (millions of
  rows). The selected allocation shows its stack with **Copy stack**,
  **Go to moment** (timeline window on the allocation, also double-click
  / Enter), a link to the free and **Stack in tree** (opens Stacks with
  that path expanded and selected).
- **Sizes**: power-of-two size histogram, by count or by bytes.
- **Pools**: in use at the end / start, window and all-time peaks,
  allocations, unknown fate; double-click (or the button) filters the
  view by the pool.

`Evidence::Callstack` of `alloc.*` insights is a link: it opens the Memory
view on the leak group with that stack. Selections are keyed (call site,
leak group `(stack | zone, pool)`, pool) and survive recomputation. Public
state: `ProfState::memory_report`, `memory_tab` / `set_memory_tab`
(`MemoryTab`), `memory_pool` / `set_memory_pool`, `memory_window_only` /
`set_memory_window_only`, `selected_memory_callsite`,
`selected_memory_leak_stack`, `show_memory_stack`, `memory_stack_tree`,
`memory_alloc_count`, `memory_cache_stats`, `set_memory_stacks_bottom_up`,
`set_memory_stacks_live`, `set_memory_allocs_live`,
`set_memory_allocs_min_size`, `show_memory_stack_in_tree`.

The report is recomputed **incrementally**: the background job thread
keeps `prof_core::analysis::MemoryReportCache`, so a refresh during a live
recording only scans the new events (and subtracts what retention cut) —
≈ 0.1 ms instead of ≈ 50 ms for 2M events. The stack tree and the
allocation list are computed only for the open section.

**Memory lanes** on the timeline (`ProfConfig::show_memory`, on by default,
drawn only when the capture has memory records): one lane per pool plus
"all memory" when there are several, `memory_h` high: the envelope of the
usage series — min…max per pixel column over a fill — from
`MemSeries::envelope_into` (one bucket per pixel, `O(log n)` each on the
series' min/max pyramid), scaled to the window, the all-time peak as a
marker; hover — value at the cursor and the peak; right-click — "Open
Memory for this pool", "all-time peak". Cost is O(pixels), not O(events)
(`ProfState::debug().mem_buckets`).

**Self-profiling**: the panel's own allocations never enter the
application's memory record — a `prof_view` frame (and `ProfPanel::show`,
including its collector drain) runs under `prof_core::mem::quiet()`, and
the `egui-prof-jobs` thread is registered as internal
(`prof_core::mem::register_internal_thread`) and quiet from its first
allocation (`tests/quiet.rs`).

The analysis views (Insights, Find zone, Compare, Locks, Memory) compute **in the background** on a snapshot of
the history (`Capture::clone` shares the immutable zone chunks — 0.7–4.6 ms
for 10 M zones) in an `egui-prof-jobs` thread: each kind has one replaceable pending request and one ready result, plus
one running request per worker. Superseded results are rejected, the UI is
woken when a result lands, and live data is
recomputed at most every `ProfConfig::analysis_refresh_ms` (a changed query
recomputes at once). `ProfState::analysis_busy()` tells if a job runs.
The result wakes the viewport the job was submitted from. A failed job
(a panic in the analysis) is reported in the view's header — over the
previous result it is marked "result is stale" — and cleared as soon as a
new job of that view is submitted. `set_budgets` with unchanged budgets is
a no-op, so it can be called every frame. The Insights selection is keyed
by `prof_core::insights::Insight::key` (rule + subject, no measured
numbers) and survives recomputation (`ProfState::selected_insight`; Locks
— `ProfState::selected_lock`). "Clear" and `ProfState::invalidate` drop
results, requests and selections of the analysis views but keep their
settings (Find zone text / mode / scope / thread, Locks grouping, Insights
auto mode, Memory scope / pool / thread / section / grouping).

Zone context menu: "Find all instances" (opens Find zone), and — for live
in-process data (`ProfConfig::live`) — "Do not record" / "Record 1 of 10" /
"Record" for the call site: `ProfEvents::callsite_state`, applied by
`ProfPanel` (or the app) with `prof_core::set_callsite_state`.

Above the tabs: toolbar (pause, clear, "● Live", fit all, search, frame set,
thread menu, save/export requests, summary), **frame bar** (frame times of
`main_frames()` or a chosen set, max per pixel column, budget line; click
= fit frame, drag = frame range) and **minimap** (thread activity over the
whole history, window rectangle; click/drag moves the window).

Timeline: lanes in stable first-seen order (pinned first), height from
`Lane::max_depth()` (never jumps), header with name and zone count
(click = collapse; right-click: collapse / pin / hide; "Threads" menu to
show again), open zones extend to `capture.end_ns()` with a marker, frame
markers (LOD-thinned, labelled when wide), message markers colored by
level, plot/counter lanes (min/max per pixel, step lines for counters),
memory lanes (see "Memory view").
Lock waits of a thread are a 3 px band (`ProfTheme::lock_wait`) at the
bottom of its lane header: hover — lock, duration, holder, acquiring call
site; click — window on the wait (or on a merged run). The band costs
O(pixels), not O(waits): it walks the per-thread wait index of `prof-core`
(`Capture::thread_waits`, `ThreadWaits::runs`) with jumps — each run grows
by one binary search for the last wait starting within `lod_px` of its
end, so steps ≈ `width / lod_px` per lane however many waits the window
holds (tested with 1M waits on one thread: ~600 steps per frame at
1200 px; `ProfState::debug().lock_wait_steps`).

**Recording restrictions** (SPEC §4.6, read by `prof-core` from the
stream): call sites the producer switched off or samples (by API, a name
rule or auto-mute) and leaf zones dropped by `min_zone_ns` are not errors,
but their counts are partial on purpose. The panel says so where you look:
the toolbar summary adds "N restricted · filtered M" with a hover listing
each call site (state, reason, rate and mean for auto-mute) and the
filtered zones (count, total, max, threshold); stats rows of such call
sites use `ProfTheme::restricted` and carry "· sampled 1/N" / "· off"
after the name (hover: details); a zone tooltip adds the same note.

Selection is synchronized: click a bar → its call site is highlighted on
all bars, the stats row is selected and scrolled to, the tree node too;
click a stats row / tree node / flame node → bars of that call site are
outlined.

## Call stacks and source

Stacks come from `prof-core` phase 5b: zones of call sites with a stack
(`profile_scope!("…", callstack)`, `#[profile(callstack)]`,
`set_callsite_stack*`), messages from a level and lock waits
(`CallstackConfig`), allocations (`prof-alloc`). All of them share one
process stack table (`DefCallstack`) and the module list (`DefModule`).

**Symbols are opt-in** (they cost a thread, file I/O and memory): without
them frames read `module+0xoffset`. Turn them on with one shared
`ProfSymbols` (any number of panels / tabs):

```rust
use std::sync::Arc;
use egui_prof::{ProfPanel, ProfSymbols};
use egui_prof::prof_symbols::SymbolConfig;

let symbols = Arc::new(ProfSymbols::new(SymbolConfig::new().with_env())?); // or ProfSymbols::local()
state.set_symbols(Some(Arc::clone(&symbols)));             // ProfState
let panel = ProfPanel::new(id).with_symbols(symbols);     // or the panel
```

- **Event-driven, never blocking the frame.** The frame asks only the
  symbol cache or queues the address (`SymbolService::lookup`, priority
  «visible»): pending frames show `module+0xoffset`; the background thread
  `prof-symbols` (internal to memory accounting — its allocations are not
  the application's) resolves batches and fires «symbols ready», which
  requests a repaint of the viewport where the panel was drawn
  (`request_repaint_of`). No timers: idle — zero frames
  (`tests/symbols.rs`).
- **Where names appear**: Memory (stack tree, allocation list, leak table
  and details, copied stacks — `function (full/path.rs:line)  module+0x…`,
  inline frames marked), zone tooltips on the timeline (top frame + «N
  more»), lock-wait tooltips and the Locks view (worst wait's stack),
  Messages (details of the selected message when the capture has stacks),
  Insights (`Evidence::Callstack` labels + «Stack / Source» button). Compact
  one-line labels name the **physical** function (for inlined code — the
  call site in the program's code); inline chains are separate rows in
  Stack / Source and in tooltips. Frames without symbols stay
  `module+0xoffset` in a muted color with the reason on hover («PDB not
  found», «PDB does not match the module», «module file not found»…).
- **Stack / Source view** (`ProfView::Source`): `ProfState::show_stack(StackSubject::{Zone, Message,
  LockWait, Stack})` or the menus («Zone stack», «Call stacks…» on a zone;
  «Message stack» / «Message stacks…», «Wait stack» / «Wait stacks…» on
  lane markers; buttons in Messages, Locks, Memory, Insights; double click
  on a stack-tree node). Frames table (`#`, function, `file:line`, module;
  inline rows first, then their physical frame); a click opens the source
  of that frame; the first physical frame with a file opens by default.
- **Profiler-internal frames are hidden by default** — the zone / stack
  capture code inlined into the program's function, the accounting
  allocator (`prof_alloc`), the `__rust_alloc` shims
  (`prof_symbols::is_internal_function`): leading internal physical
  frames are cut and leading internal inline frames are skipped in every
  view (Stack / Source, Memory — stack tree, allocations, leaks —
  tooltips, copied stacks). In the bottom-up stack tree the cut roots'
  callers take their place (equal paths merge, bytes add up); top-down,
  cut tails become the parent's «self». A stack made only of internal
  frames stays as is. The «Show internal» checkbox (Stack / Source
  header, Memory tabs row; `ProfState::set_show_internal_frames`) switches
  instantly — it filters the already-known symbols, no re-symbolization.
- **Hot stacks** (`ProfState::show_hot_stacks(HotStacksQuery::{Zone,
  Messages, LockWaits})`): `analysis::zone_stacks` / `message_stacks` /
  `lock_wait_stacks` in the background job thread, window or whole
  history; table stack (place and nearest callers) → events, total, max,
  threads, share; a click shows that stack; the object's own group is
  preselected. Lock waits «by name» merge every instance of the lock.
  Per-line counters use the 4096 groups with the most events (they count
  events); when some groups are left out the header says so — «counted N
  of M groups · X % of events».
- **Source**: read from disk by its own reader thread per file (at most
  4 at once), not by the analysis job thread — a file on an unreachable
  disk or host never stalls the other views. Candidates: prefix remapping
  `ProfState::set_source_path_map(vec![(from, to)])` for builds from
  another machine (component boundary, `\` = `/`, case-insensitive on
  Windows; the remainder after the prefix may not contain `..`, `.` or
  `:`), then the path as recorded. A path **from the capture's data** that
  is a network (UNC) path or a device is not opened at all (merely opening
  the view must not talk SMB / leak NTLM or hang on a dead host) unless
  `ProfState::set_allow_remote_sources(true)`; remapped targets are the
  user's own choice and are always read. The size limit (64 MiB) is
  checked on the opened handle and enforced while reading, lines are
  indexed by offsets in one pass, the cache of read files is bounded by
  bytes. Virtualized table (`egui-vtable`, O(visible rows)) with line
  numbers, monospace text (tabs expanded), very long lines cut for
  display (full length on hover), the frame's line highlighted
  (`source_line_bg`) and scrolled to the centre; per-line counters — how
  many events of the selected hot stacks have that `file:line` in their
  stack (once per stack: recursion does not multiply), computed with the
  symbols in the job thread; otherwise occurrences in the shown stack.
  File not found — a placeholder with every path tried and the remap hint.
- **IDE**: double click on a frame or a source line, «Open in IDE» →
  `ProfEvents::source_jump: Option<SourceJump { file, line, column }>` —
  only for a file found on disk: `file` is the canonical path of a regular
  file (local; a network path only with `set_allow_remote_sources`); the
  path as recorded in the symbols never leaves the panel. Opt-in
  `ProfPanel::with_ide_command(Some("code -g {file}:{line}:{column}".into()))`
  makes the panel spawn the command itself (split into argv, no shell; the
  frame never waits — the `prof-ide` thread checks the path, spawns and
  `wait()`s the child; a failure is shown in the source card) and consume
  the event.
  `prof-viewer`
  runs a configurable command (`code -g {file}:{line}:{column}`) or the
  system association for source extensions only.
- Network: only with the crate feature `symbol-server` **and** a
  non-empty `SymbolConfig::servers` (and a cache dir) — off by default.

## Memory of the panel itself (frame tail)

The panel's own frame runs under `prof_core::mem::quiet()` and its
background threads are internal, but egui tessellates and paints the frame
**after** the pass (eframe calls `Context::tessellate` after `run_ui`) —
with tens of thousands of shapes that is tens of MiB of
`epaint::tessellator` allocations per minute. The egui plugin
`FrameTailPlugin` (registered by the first `prof_view`) covers that tail:
its `output_hook` (end of the pass, before tessellation) opens a guard when
the panel was drawn in that viewport's pass; the `input_hook` of the next
pass closes it.

- `ProfConfig::own_viewport = true` — the panel is the only content of its
  viewport (a profiler window, an external viewer): the tail is the
  profiler's work and is not recorded (`quiet`).
- `own_viewport = false` (default, embedded panel) — the application's UI
  is tessellated in the same mesh, hiding it silently would be dishonest:
  the tail goes to the separate pool **`egui-frame`**
  (`EGUI_FRAME_POOL`), visible and filterable in Memory (pool filter,
  Pools tab).
- **For exact numbers of the application's memory keep the panel in its
  own viewport.**
- Immediate viewports: egui does not report the return to the parent's
  code, so an immediate viewport's tail is covered only when it is shown
  through `egui_prof::show_viewport_immediate` (closes its guards on
  return); a plain `Context::show_viewport_immediate` leaves it recorded.
- Between passes eframe also handles window events and swaps buffers —
  that lands under the same guard (it is UI frame work too). A minimized
  window gets `App::logic` without a pass: an app doing real work there
  calls `egui_prof::close_frame_tail()` first.

## Controls

| Input | Action |
|-------|--------|
| Wheel | Zoom time around the cursor, animated (`WheelMode::Zoom`, default) |
| Ctrl+wheel, pinch | Zoom time around the cursor (both schemes) |
| Shift+wheel, trackpad horizontal | Pan time |
| Alt+wheel, wheel over the lane scrollbar or a lane header | Scroll lanes vertically (`header_wheel_scrolls`) |
| `WheelMode::ScrollLanes` | Old scheme: plain wheel scrolls lanes |
| Drag | Pan time and lanes; a throw keeps moving (`fling`) |
| Shift+drag, drag on the ruler | Select a time range and measure it (`range_select`) |
| Middle-button drag, Ctrl+drag | Zoom box (`zoom_box`) |
| Hover (live) | Hold the live window (`live_hold_on_hover`) |
| Hover anywhere on the timeline / frame bar / minimap | Shared time cursor with the time on the ruler |
| Click | Select zone (and its call site; detaches the live view); click on empty space clears |
| Click on a flag on the ruler | Centre the window on it |
| Right click on the ruler | Ruler labels (since start / wall clock / offsets), flag here, selection actions |
| Home / End | Start of the history / go live (a file: end of the history) |
| Double-click | Zone — fit; selection — fit; empty space — zoom out ×4 |
| F | Fit the selected zone, otherwise the selected range |
| Z / Shift+Z | Whole history / previous window |
| Ctrl+F (pointer over the panel) | Focus the search field |
| Drag a lane header (`lane_drag`) | Reorder lanes (by default: pan) |
| Right click on empty space | Row density, selection actions |
| Hover a plot lane | Value under the cursor (dot and tooltip) |
| `[` / `]` | Previous / next frame |
| M | Flag at the cursor |
| Enter / Shift+Enter (search field), F3 / Shift+F3, ▲ ▼ | Next / previous search match |
| ? | Controls help overlay |
| Click or double click on a merged run | Zoom to the run |
| W / S, A / D | Zoom / pan (continuous, accelerating ×1 → ×4) |
| ← / →, ↑ / ↓ | Pan 10 % / zoom (animated) |
| Frame bar: wheel / drag / Shift+drag / double-click | Zoom / pan / select frames / whole history |
| Frame bar: drag a window tab (top edge) | Move the window's start / end (`frame_bar_handles`) |
| Minimap: drag the frame / its edges / click / wheel | Move / resize the window / glide there / zoom |
| Alt+← / Alt+→, mouse back/forward, ◀ ▶ | Window history (jumps, and camera steps merged by `coalesce_history_ms`) |
| Esc | Clear the zone and range selection |

The wheel over the timeline is consumed like `ScrollArea` does
(`smooth_scroll_delta` is zeroed), so a parent `ScrollArea` does not
scroll. Zoom factor is `exp(-dy·k)` per raw wheel point (Ctrl+wheel: egui's
`scroll_zoom_speed`; pinch: `1/zoom`) — frame-rate independent — and
anchored exactly at the cursor on every animation frame.

## Performance

- **Indexed reads**: per lane and depth, `Lane::zone_range` (binary search)
  to the window; zones narrower than `lod_px` start a merged run that
  `Lane::skip_until` extends with one galloping search per `lod_px`, so
  visited zones ≈ `width / lod_px × depths` (tested with 1M zones;
  `ProfState::debug().visited_zones`). Runs are capped at 24 px, have a
  tooltip ("N zones, sum X") and zoom on click.
- **Memory view** (`tests/perf.rs`, release, 1080p, 2.0M memory events,
  289k live): `memory_report` over the whole history 55 ms in the
  background (the UI keeps drawing), a Memory view frame 0.5 ms in every
  section, the timeline with memory lanes 0.48 ms (whole history) /
  0.26 ms (1 % pan), 1912 envelope buckets per frame. Allocations section
  with 1.15M rows: the list is built in the background in ≈ 0.2 s
  together with the report, a frame formats 108 cells (12 visible rows ×
  9 columns); Stacks: tree with the report ≈ 20 ms in the background.
- **LOD pyramid** (`Lane::lod_runs` in `prof-core`): at coarse zoom the
  lane reads precomputed merged runs (levels 1 µs · 4^k) sequentially
  instead of jumping through hundreds of megabytes of zones; the zones of
  the hovered run chunk are looked up lazily, once per frame. Measured
  (`tests/perf.rs`, release, 1080p): 10.8M zones in 16 busy threads —
  0.5 ms per frame for the whole history, 0.5 ms while panning a 1 %
  window; 10M zones in one thread — 0.05 ms. History memory is
  36–38 bytes/zone (chunked storage: no copy on growth, retention drops
  whole chunks). Run: `cargo test -p egui-prof --release --test perf --
  --ignored --nocapture`.
- **Throttled analysis**: stats, call tree, flame graph, messages and the
  minimap rebuild only when their key `(generation, window, thread,
  search mask)` changes, at most every `stats_throttle_ms` (user-driven key
  changes rebuild immediately); only the visible view computes. A deadline
  less than a frame away counts as reached, so the one wake-up at the end
  of a throttle is one frame, not a burst (`tests/polish.rs`).
- **Plots** (`tests/perf.rs`, release, 1080p, 5 series, 10.2M samples):
  the whole history 0.93 ms per frame (envelope reused while the
  window stands), 3.4–3.6 ms when every frame recomputes the envelope of
  the whole history, 0.8 ms while panning a 1 % window, 0.27 ms for a
  200 µs window; ≤ width + 3 buckets per lane. The core envelope of a
  2.5M-sample series on 1908 buckets takes 224 µs
  (`prof-core` bench `series_envelope_2_5m`).
- **Ruler**: a tick label is one cached galley keyed by the tick number;
  a new one is assembled from per-character galleys without text layout
  (numbers written with integer math), so a jumping window costs no text
  layout at all. Ruler per frame (10M zones, one thread, 1080p): standing
  3.5 µs, panning 1 % 11.3 µs, a 1 ms window moving 10 µs per frame
  4.6 µs — as before the absolute ruler (3.3 / 11.8 / 4.2 µs), where
  stage 3 had cost 3.7 / 17.5 / 15 µs.
- **No per-frame allocation on hot paths**: bars are one `Mesh` per frame
  whose `Arc` is reclaimed from egui; zone labels are cached galleys keyed
  by `(location, width bucket)` and invalidated on atlas rebuild / font /
  scale change; lane headers, ruler labels, frame labels are cached;
  table cells are written into the table's buffer; search is a per-call-site
  mask refreshed when the needle or the exact definition revision changes.
- **Repaint**: `ProfPanel::with_live` — only on the snapshot-publish
  event, `ProfPanel::with_collector` — only on the "new data" event
  (`Collector::set_on_data`); both at most `repaint_fps`, to the panel's
  viewport, never for the UI thread's own records, and set
  `poll_repaint = false`: zero frames idle (recording on or off) and
  paused (`tests/panel_events.rs`). Polling (`poll_repaint`, default
  `true`) is left only for a bare `prof_view` with `live` fed by app code:
  while not paused and new data is visible (the live view is following, or
  the stopped window still touches the tail), `request_repaint_after(1/fps)`
  (30 fps default); after `idle_after_ms` without new data, a slow poll
  (`idle_repaint_ms`); paused, `live = false` or a held / detached window
  in the past — none. A frozen live view with a collector repaints only on
  the collector's data events (the "Go live +Δ" pill, the minimap and the
  toolbar count show the new data) and goes quiet after them
  (`tests/live_view.rs`).
- **Background analysis** wakes the UI when a result lands; a data change
  within `analysis_refresh_ms` schedules exactly one wake-up at the end of
  the throttle (never a timer loop). A panic inside an analysis is caught:
  the view shows the error instead of "computing" forever.

## Language

UI strings live in `ProfStrings` (`ProfTheme::strings`), a Russian set
`ProfStrings::ru()` (default) and a complete English one
`ProfStrings::en()`: `ProfTheme::dark().english()` or
`theme.with_strings(ProfStrings::en())`. Every field is a
`Cow<'static, str>` (own translations:
`ProfStrings { save: "Speichern…".into(), ..ProfStrings::en() }`); numbers,
names and separators are inserted by the panel, names are quoted with the
set's `quote_open` / `quote_close` (`quoted`). One macro declares each
string with both translations, so a string without a translation does not
compile; `ProfStrings::iter()` lists `(field, text)`. The palette bridge
`egui_theme_kit::widgets::prof_theme` does not touch the strings. Tests:
the English set has no Cyrillic, every view of the English panel paints no
Cyrillic, and the crate's UI code has no Cyrillic literals outside the set
(`tests/strings.rs`).

**Migration:** the former `ProfTheme::s_*` fields moved to
`ProfTheme::strings` without the prefix (`theme.s_save` →
`theme.strings.save`; `s_self` → `strings.self_time`).

## Theming

`ProfTheme::dark()` / `ProfTheme::light()`. All colors and fonts are
fields (UI strings — `strings: ProfStrings`, see «Language»), grouped into chrome (`bg`,
`strip_bg`, `lane_*`, `text*`, `grid`, `separator`, `ruler_*`, `scroll_*`,
`splitter`, `accent`, `range_fill`) and semantics (bar palette parameters
`bar_saturation` / `bar_lightness` / `bar_lightness_jitter`, `bar_unknown`,
`bar_merged`, label inks `text_on_light` / `text_on_dark`, outlines,
`open_marker`, `restricted`, `lock_wait`, `search_dim`, frame colors,
minimap (`minimap_handle` — the window frame's edge handles, ≥ 3:1 on the
minimap and on the frame bar, where it marks the window tabs), plots
(`plot_line`, `counter_line` ≥ 3:1 on the lanes; `plot_fill`), message
levels,
live view and axes: `live_badge` / `live_badge_ink` (the "● Live" dot,
"Go live" / "held" pills; ink is AA on the badge), `axis_text` (readable
axis labels), `axis_grid`, `frame_clipped` (frame bar "clipped" notch),
selection and navigation: `selection_fill` (translucent range / zoom box
fill), `selection_edge` and `cursor_line` (range edges and the shared time
cursor, ≥ 3:1 on the lane, frame bar and minimap backgrounds), `flag`
(flags on the ruler, readable text),
memory: `mem_line` / `mem_fill` (lanes), `mem_peak`, `mem_leak`, `mem_free`,
`mem_live`, `mem_unknown` (readable text), `mem_alloc` (bars), `mem_pools`
(six lane colors, cycled by `pool_color`); stacks and source:
`stack_inline`, `stack_unresolved`, `source_count` (readable text),
`source_line_bg` (highlighted source line; table text reads on it)),
plus nested `table: TableTheme` and `tabs: TabTheme`. Call-site colors:
explicit `Location::color` wins; otherwise a stable FNV hash of the name
(or of the category, when set — same hue per category, lightness jitters
by name) → hue, with the theme's saturation/lightness. Label ink is chosen
by WCAG contrast (the duration in a zone label uses the same ink).
`bar_rounding` rounds zones wider than 32 px (0 — square). Palette bridging
belongs to `egui-theme-kit`.

## Config (`ProfConfig`, all sanitized)

Heights (`row_h` 18, `lane_header_h` 20, `lane_gap` 4, `plot_h` 44,
`ruler_h` 22, `frame_bar_h` 56, `minimap_h` 26), `timeline_fraction` 0.6,
`lod_px` 2, `min_label_px` 28, `min_tick_px` 80, spans (`min_span_ns` 100,
`max_span_ns` 1 h, `default_span_ns` 100 ms), `wheel_mode`,
`wheel_zoom_speed` 0.004, `key_zoom_rate` 3/s, `key_pan_rate` 1/s,
`repaint_fps` 30, `idle_after_ms` 1000, `idle_repaint_ms` 250,
`stats_throttle_ms` 150, `analysis_refresh_ms` 2000 (insights / find /
compare / locks / memory recompute on new data at most this often),
`frame_budget_ms` 16.67, `frame_bar_px` 3, `show_plots`, `show_messages`,
`show_memory` (true; lanes only when the capture has memory), `memory_h` 52,
`live`, `poll_repaint` (true; `with_live` turns it off),
`max_label_cache` 4096, `own_viewport` (false; see «Memory of the panel
itself»), live view: `live_hold_on_hover` (true), `detach_on_select`
(true), `frame_bar_scale` (`FrameBarScale::Budget(2.0)` — multiplier
clamped to 1…100; `Auto`), `plot_scale` (`PlotScale::Window`; `History`,
`Fixed(min, max)` — an invalid range falls back to `Window`),
`fit_on_open` (true, files only), `axis_shrink_ms` 2000, camera:
`animate` (true), `zoom_anim_ms` 70 (time constant of the wheel zoom /
pan approach), `fit_anim_ms` 250 (duration of transitions), `fling`
(true), `fling_decay_ms` 250, `frame_bar_drag` (`FrameBarDrag::Pan`;
`Select`), selection and navigation: `range_select` (true), `zoom_box`
(true), `ruler_mode` (`RulerMode::FromStart`; `WallClock`, `Offsets`),
`wall_clock_utc_offset_min` 0 (clamped to ±1440), `coalesce_history_ms`
400 (0 — camera steps are not recorded), polish: `density`
(`Density::Normal`; `Compact` / `Comfortable` override `row_h`,
`lane_header_h`, `lane_gap`, `plot_h`, `memory_h` and the zone label font),
`zone_duration_labels` (true), `lane_anim_ms` 120 (0 — instant),
`lane_drag` (false), `header_wheel_scrolls` (true), `frame_bar_handles`
(true), `follow_smooth_ms` 0 (off). NaN and ±∞ fall back to defaults;
finite values are clamped into each field's range (`row_h = -5` gives 4,
not 18; `lane_gap`, `frame_bar_h` and `minimap_h` accept 0); the spans are
ordered so that `min_span ≤ default_span ≤ max_span`.

## Events (`ProfEvents`, `#[must_use]`, `#[non_exhaustive]`)

`ProfEvents` is `#[non_exhaustive]`: read its fields, do not build it with a
literal (`ProfEvents::default()` works). `zone_selection_changed`, `location_selection_changed`, `go_to_source`
(`SourceLink { location, file, line, function }`), `source_jump`
(`SourceJump { file, line, column }` — open in an IDE), `window_changed`,
`pause_requested`, `clear_requested`, `save_requested`
(`ProfPanel::save_to`, or `prof_core::export::save_capture`),
`export_requested` (`ProfPanel::export_chrome_trace`), `view_changed`,
`frame_selected`, `baseline_requested` (`ProfPanel::load_baseline`, or load
a file → `ProfState::set_baseline`), `memory_accounting_requested` (the
guided Memory question's "Enable memory accounting" button, only with
`SourceCapabilities::memory_accounting`; the app turns accounting on),
`callsite_state` (call-site control
from the zone menu while live), `io` (finished background save / export /
baseline load of `ProfPanel`), `live_view_changed` (`Some(LiveView)` when
the live view changed; only while `live`), `window_animating` (the window
or frame bar camera is still moving; the panel requests frames itself),
`selection_changed` (`Some(Option<TimeRange>)` — the time range selection
changed), `flags_changed` (flags added, removed or renamed).

## Demo

```bash
cargo run -p egui-prof --example prof-demo --release
cargo run -p egui-prof --example prof-demo --profile release-pdb -- --alloc   # release + PDB: names in stacks
```

Worker pool with recursion, arguments, categories and explicit colors,
200 tiny zones per job (LOD), plots, counters, messages of every level,
two frame sets; dark/light switch, RU/EN switch (`ProfStrings`) and
"Hide" (`ProfPanel::set_visible`: the history is detached, the gap shows as
a band); save, Chrome Trace export and baseline load through the panel's
background helpers into / from the temp directory. Runs the guided (C)
panel (`ProfPanel::show_guided`) with `LiveCollector` (event-driven). `-- --shm` also
streams the recording to `prof-viewer` over shared memory. `-- --alloc`
turns on memory accounting (`prof_alloc::ProfAlloc` is the demo's global
allocator with 12-frame stacks; without the flag each allocation costs one
flag load): workers produce churn (strings per job), a leak (a 4 KiB
"cache insert" every 16 jobs, capped at 64 MiB) and a `textures` pool —
see the Memory view and the memory lanes. Call stacks: zones `checksum`
(`profile_scope!(…, callstack)`) and `compress_block`
(`#[profile(callstack)]`), `Warn`+ messages and waits on the contended
`shared_cache` lock carry stacks (`CallstackConfig`); symbols —
`ProfSymbols::local()`, in `dev` and in the workspace profile
`release-pdb` (release + debug info, no strip). Right-click a `checksum`
zone → «Call stacks…».

## Tests

`cargo test -p egui-prof`: headless (`egui-test-rig`) — zoom keeps the time
under the cursor, frame-rate independent zoom, wheel consumed inside a
parent `ScrollArea`, hit-test excludes the ruler, LOD visits bounded for
1M zones (and a time smoke bound), merged-run tooltip/click, search dims
in the same frame while paused, open zones reach capture end, empty
capture, tiny / zero-size `Ui`, stable lane order and height, keyboard,
two panels with different ids, stats ↔ timeline selection sync, throttled
stats, frame bar click/drag, minimap, window history, paused collector
does not grow, repaint policy, flame / tree / messages, toolbar requests,
live view (`tests/live_view.rs`: the audit's proof tests inverted — a
clicked zone stays in view while recording, a still pointer keeps its
zone while data arrives and leaving resumes following, the frame bar does
not shift under the pointer (also compressed to 3000 frames), a file
opens fitted, zoom detaches with a "Go live +Δ" pill and the pill / `End`
/ "● Live" go live; the evicted-window banner; no polling for a window in
the past; views below do not rebuild for a frozen window; a frozen panel
with a collector repaints only on data events and goes quiet; memory lane
scale stable under pan, grows at once, shrinks after the hold; frame bar
2 × budget ignores outliers; plot scale by window vs `History` /
`Fixed`), camera (`tests/camera.rs`: the audit's `d3` inverted — the plain
wheel zooms by default, `ScrollLanes` keeps the old scheme; Alt+wheel and
the scrollbar scroll lanes, Shift+wheel pans; the point under the cursor
stays put on every animation frame and the result is the same at
30 / 60 / 144 Hz and for any split of the scroll; animations finish in a
bounded number of frames and then the panel requests none (checked by
egui's repaint causes); a throw travels `v·τ` ±10 % and decays, a press
catches it, a stop before release throws nothing, `fling: false`; soft
bounds — at most half a window past the data, then back to the edge;
frame bar zoom around the frame under the cursor, pan, double-click fit,
a zoomed bar stays away from the edge while following and rides it at
the edge; minimap brush edges / body / click / double-click; churn and
size histograms zoom / pan / fit; the Find zone range and zoom survive a
recompute; every camera action detaches, "Go live" is animated and keeps
following; toolbar `−` / `+` / "Fit zone" / window length, glyphs present
in the font), selection and navigation (`tests/selection.rs`: Shift+drag
selects exactly the range under the pointer with a duration pill and
Esc clears, `range_select: false` pans; a drag on the ruler selects and
detaches the live view; middle / Ctrl zoom box with a history entry,
`zoom_box: false` pans; double click on empty space zooms out ×4 around
the cursor, on the selection fits it; statistics of the selection equal
`Capture::stats(range)` and are computed in the background, flame graph
and call tree follow the selection; the shared time cursor is drawn on the
timeline, frame bar and minimap and the panel goes quiet once the pointer
stops; absolute ruler labels stay put while panning, `Offsets` and the
menu override; Enter walks search matches in time with a "k/N" counter,
Shift+Enter / F3; ten wheel steps make one history entry, a pause makes
two, `coalesce_history_ms: 0` none; `[` / `]` / Home / End; `M` flags,
click on a flag; `?` help in both languages), polish (`tests/polish.rs`: a
one-sample plot spike is drawn at 72 shifts on three zoom levels and does
not move in y, the line is one `PathShape`, buckets ≤ width + 3; the value
dot under the cursor and the per-lane scale; duration in labels exactly
when it fits, elided names; density presets and the panel override;
rounded zones; lane height animation — an intermediate height, ≤ 10
frames, then `repaint_delay == MAX` with no repaint cause from the panel,
`animate: false` instant; lane order by API and by header drag with
`lane_drag` (a pan without it); wheel over a header; Z / Shift+Z / mouse
buttons 4 / 5; W/S/A/D acceleration; Ctrl+F; freezing the live view while
recording continues; "Find zone in the selection" from the menu and the
histogram axes; frame bar window tabs; Memory chart axes; the minimap while
recording and after it (at most three wake-ups, then quiet); tabular
digits; smooth following),
AccessKit, recording restrictions (toolbar summary and its hover, stats
row mark, zone tooltip); analysis views (`tests/analysis_views.rs`:
background jobs, evidence links, find / compare, throttle wake-up,
`invalidate`), locks (`tests/locks.rs`: real contention on
`prof_core::sync::Mutex` — lane band, Locks view, links), live panel and
event-driven repaint (`tests/views.rs`), recording restrictions
(`tests/recording.rs`), memory (`tests/memory.rs`: the view computes in
the background and goes idle — `repaint_delay == MAX`; summary, zones,
leak stacks as `module+offset` with copy, pool filter, peak → window,
zone → Find zone, frame bar → window, `Evidence::Callstack` → Memory view,
memory lanes O(pixels) and opt-out), self-profiling (`tests/quiet.rs`:
with `prof_alloc::ProfAlloc` as the global allocator, panel frames and the
jobs thread write no memory events, while the app's own allocations do);
measurements `tests/perf.rs` (`--ignored`); unit tests for duration and
byte formatting, ruler steps, config sanitization, call-site and memory
colors (contrast), job panic / cancel. Symbols and source
(`tests/symbols.rs`, Windows MSVC — a real recording of this process with
zone / message / lock-wait stacks, symbolized from the test exe's PDB):
placeholders are replaced on the «symbols ready» event (a frame is
requested, then `repaint_delay == MAX`, including an idle panel woken by
the event); Stack / Source shows the test function's name and line, opens
this very file with the line highlighted; `source_path_map`;
`SourceJump` (double click, button); hot stacks of a call site (background
job, table, per-line counters, navigation); message and lock-wait stacks;
missing file placeholder; no symbols → `module+offset`; internal frames
hidden by default and shown instantly (list and copied stack, same symbol
generation); recursion counts a source line once per event.
`tests/symbols_memory.rs` (with `prof_alloc::ProfAlloc`): a leak's stack
is named in the copied stack and in the stack tree, and symbolization
writes no memory events (panel frames, `prof-symbols`, jobs threads).
`tests/frame_tail.rs` (with `prof_alloc::ProfAlloc`): tessellation after
the pass of an embedded panel lands in the `egui-frame` pool, of a panel
in its own viewport is not recorded, the application's allocations of the
next pass stay in the heap pool. Unit tests: source reading (size limit on
the open handle, UNC / device paths from data never opened, remap cannot
escape its directory, reader threads, byte-bounded cache, long lines cut,
request cleared by error and reset), stack-tree cut of internal frames
(bottom-up merge, top-down fold into «self»).
Guided layout: `tests/workspace.rs` (routes and Back, source identity —
a new session drops selection and baseline, a late baseline of the
previous source is not applied — capabilities, clear confirmation, all
expert tools reachable, no idle polling) and `tests/guided_extras.rs`
(the app slot, the memory accounting button, source-card notices, the
source label). The basic timeline checks at the top of this section live
in `tests/timeline.rs`; formatting, ruler steps, config sanitization and
theme contrast in `tests/units.rs`.

## Known limitations

- Following the tail steps with each portion of data by default; smooth
  following (`follow_smooth_ms`) is opt-in because it requests frames
  between data portions (the "Go live" transition is always animated).
- Flags live in `ProfState` and are not written to `.prof` (the core has
  no annotation section for them yet).
- Chart cameras of the analysis views (churn, sizes, Find zone) animate
  only while their view is shown; they are not part of
  `ProfState::is_animating`.
- Stats, Call tree and Flame support Window, Selection and History scopes.
  Their aggregation runs in a bounded background worker. Building the
  requested Call tree orientation also runs there; replacing an accepted
  arena and discarding obsolete prepared results uses the same worker's
  bounded retirement gate. Definition normalization and query masks run
  in that worker, with exact definition revisions and one shared immutable
  mask. Tree visibility is prepared from a sealed immutable topology and
  validated against current controls before adoption; pending filters/sorts
  keep the accepted rows visible while disabling incompatible row actions.
  Location colors are cached lazily for visible call sites.
- Messages filtering and sorting run in the background. Queued/running
  requests and accepted indexes own only a `MessageSnapshot` (messages,
  their text and lane metadata), so they do not pin unrelated zones or
  memory events. Exact `MessageRef` identity keeps same-timestamp messages
  distinct through retention. Cell previews have a fixed character budget;
  original bytes remain available for explicit details and clipboard copy.
  Replacing an accepted journal transfers its previous rows and text owner
  to the shared bounded retirement worker; a busy retirement slot defers
  dispatch/adoption and resumes the latest request on completion.
- Publish `Capture::snapshot()` before passing large captures to the UI.
  Preparing publication belongs on the ingest/load worker: cloning an
  unpublished, owned capture may otherwise copy large analysis structures
  during a query submission. Live capture and `ProfIo::load` publish shared
  snapshots; direct `prof_view(&Capture, ...)` callers retain this ownership
  responsibility. A shared snapshot is not a total RAM budget.
- Bounded requests/results do not bound whole-process memory. Cold
  normalization temporarily holds raw location definitions; appending while
  those definitions are shared can copy the core's complete location table.
  Replacing/cancelling a queued raw-definition request can destroy its last
  owner on the calling thread. Capture/source reset, invalidation and
  cancellation/replacement of queued or ready message projections can still
  destroy large cached payloads there; accepted-journal retirement is the
  explicitly covered path.
  Normalized search strings themselves are owned and released by the worker.
  Core aggregation calls and standard message sorting are not cooperatively
  interruptible inside their loops; superseded results are rejected after
  those operations finish. These limits are distinct from pixel-bounded
  rendering and from the prepared tree's bounded request/adoption path.
- PDB has no columns (`SourceJump::column` is `None` for PDB builds);
  Rust type names from PDB are MSVC-style (`impl$4`, `closure$0`).
- Per-line counters of hot stacks use the 4096 groups with the most
  events (the header says when groups are left out); without symbols
  there are no counters for hot stacks.
- Internal frames are recognized by name (`prof_core::`, `prof_alloc::`,
  `prof_stack::`, `prof_fast::`, `prof_shm::`, allocator shims): a frame
  whose symbol is not known yet stops the cut until the name arrives.
- Source remapping is by prefix; relative `file!()` paths of call sites
  (`SourceLink`) are the application's to resolve.
- Frees of blocks allocated before accounting started cannot be sized
  (the allocation was never recorded): they are counted
  (`pre_start_frees`) and skipped. An anomaly at an address never seen
  since the start (an allocation lost the very first time its address is
  used) is indistinguishable from them and is counted there too.
  (Blocks of the quiet panel frame are internal: their frees on any
  thread are silent, and application blocks freed inside the frame are
  recorded — `tests/quiet.rs`.)
