# egui-prof

> **Status:** phases 3 (full panel), 4 (external [`prof-viewer`](../prof-viewer)) and 5a (locks) done; remaining — call graph, panel debts (SPEC §14), call stacks (5b) — see [`docs/NEXT.md`](../docs/NEXT.md), [`prof-core/docs/NEXT.md`](../../useful-lib/prof-core/docs/NEXT.md) and the spec [`prof-core/docs/SPEC.md`](../../useful-lib/prof-core/docs/SPEC.md).

Profiler panel for [egui](https://github.com/emilk/egui) 0.36 on top of the
headless [`prof-core`](../../useful-lib/prof-core): thread timeline with
level-of-detail rendering, frame bar, history minimap, stats table, call
tree, flame graph, message log and analysis views (insights, find zone,
compare with a baseline, locks). Recording and analysis live in
`prof-core`; this crate only draws a `prof_core::Capture`.

Built for VectRE-sized loads (100k–1M zones/s, many threads): per-frame
work is bounded by pixels, not by zones.

## Requirements

- Rust 1.98+, edition 2024, egui 0.36.
- **Sibling checkout**: `prof-core` is a path dependency
  (`../../useful-lib/prof-core`), so `useful-lib` must sit next to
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

### Pause

Pause = `Collector::set_paused(true)`: the collector keeps draining the
profiler (producer buffers never fill, memory does not grow) and discards
the data; the history and the view freeze; the panel stops requesting
repaints. Retention (`Collector::set_retention`) is the collector's job —
the view never drops data.

## Views

A segmented tab strip (`egui-tabs`, `TabControlConfig::segmented()`; ← / →
when it has keyboard focus) switches the lower view; the timeline stays on
top (split ratio `ProfConfig::timeline_fraction`, draggable splitter):

| View | What |
|------|------|
| Timeline | Thread lanes only, full height |
| Flame graph | Icicle of the window's merged call stacks (`CallTree`); click = focus, double-click = go to source, right-click menu |
| Stats | `egui-vtable`: name, count, total, self, % self, mean, min, max, p95 — window or whole history, all threads or one; sortable |
| Call tree | `egui-vtree`: top-down / bottom-up; expansion survives rebuilds (keyed by call-path hash); search filters by a node mask (`TreeState::set_node_mask`), matches keep their ancestors |
| Messages | `egui-vtable`: time, thread, level badge, text; click centers the window on the message |
| Insights | rule results of `prof_core::insights` (`ProfState::set_budgets`): severity badge, rule, title; the selected row shows the detail and evidence links (frame / window / call site / zone / thread) that jump on the timeline |
| Find zone | every instance of the selected call site (or of names containing a substring), window or whole history, per thread: summary with p50/p90/p95/p99, log-scale duration histogram (drag selects a range, click clears), instance table (click → zone), ◀ / ▶ previous / next instance around the window centre |
| Compare | history vs a baseline: frame line (mean, p95, hitches) and a call-site table (base, now, Δ, Δ %, Δ calls, verdict badge). Baseline — a loaded capture (`ProfEvents::baseline_requested` → `ProfState::set_baseline`) or **the current history in one click** (snapshots are cheap), so before / after works inside a live session |
| Locks | `prof_core::sync::{Mutex, RwLock}` summary (`analysis::lock_report`), window or whole history, by name or per instance: acquisitions, contended (%), wait Σ / max, hold Σ / max; the selected row shows the worst wait (who waited, who held, where — a link to the timeline), the longest hold, acquiring call sites and blocking threads |

The analysis views (Insights, Find zone, Compare, Locks) compute **in the background** on a snapshot of
the history (`Capture::clone` shares the immutable zone chunks — 0.7–4.6 ms
for 10 M zones) in an `egui-prof-jobs` thread: only the latest request of
each kind is computed, the UI is woken when a result lands, live data is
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
auto mode).

Zone context menu: "Find all instances" (opens Find zone), and — for live
in-process data (`ProfConfig::live`) — "Do not record" / "Record 1 of 10" /
"Record" for the call site: `ProfEvents::callsite_state`, applied by
`ProfPanel` (or the app) with `prof_core::set_callsite_state`.

Above the tabs: toolbar (pause, clear, follow, fit all, search, frame set,
thread menu, save/export requests, summary), **frame bar** (frame times of
`main_frames()` or a chosen set, max per pixel column, budget line; click
= fit frame, drag = frame range) and **minimap** (thread activity over the
whole history, window rectangle; click/drag moves the window).

Timeline: lanes in stable first-seen order (pinned first), height from
`Lane::max_depth()` (never jumps), header with name and zone count
(click = collapse; right-click: collapse / pin / hide; "Threads" menu to
show again), open zones extend to `capture.end_ns()` with a marker, frame
markers (LOD-thinned, labelled when wide), message markers colored by
level, plot/counter lanes (min/max per pixel, step lines for counters).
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

## Controls

| Input | Action |
|-------|--------|
| Wheel | Scroll lanes vertically (`WheelMode::ScrollLanes`, default) |
| Shift+wheel, trackpad horizontal | Pan time |
| Ctrl+wheel, pinch (`zoom_delta`) | Zoom time around the cursor |
| `WheelMode::Zoom` | Tracy-like: plain wheel zooms |
| Drag (left/middle) | Pan time and lanes |
| Click | Select zone (and its call site); click on empty space clears |
| Double-click / F | Zoom to zone |
| Click on a merged run | Zoom to the run |
| W / S, A / D | Zoom / pan (continuous, rate per second) |
| ← / →, ↑ / ↓ | Pan 10 % / zoom |
| Alt+← / Alt+→, mouse back/forward | Window history (every jump is recorded) |
| Esc | Clear selection |

The wheel over the timeline is consumed like `ScrollArea` does
(`smooth_scroll_delta` is zeroed), so a parent `ScrollArea` does not
scroll. Zoom factor is `exp(-dy·k)` / `1/zoom_delta` — frame-rate
independent — and anchored exactly at the cursor.

## Performance

- **Indexed reads**: per lane and depth, `Lane::zone_range` (binary search)
  to the window; zones narrower than `lod_px` start a merged run that
  `Lane::skip_until` extends with one galloping search per `lod_px`, so
  visited zones ≈ `width / lod_px × depths` (tested with 1M zones;
  `ProfState::debug().visited_zones`). Runs are capped at 24 px, have a
  tooltip ("N zones, sum X") and zoom on click.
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
  changes rebuild immediately); only the visible view computes.
- **No per-frame allocation on hot paths**: bars are one `Mesh` per frame
  whose `Arc` is reclaimed from egui; zone labels are cached galleys keyed
  by `(location, width bucket)` and invalidated on atlas rebuild / font /
  scale change; lane headers, ruler labels, frame labels are cached;
  table cells are written into the table's buffer; search is a per-call-site
  mask rebuilt only when the needle or the call-site count changes.
- **Repaint**: `ProfPanel::with_live` — only on the snapshot-publish
  event, `ProfPanel::with_collector` — only on the "new data" event
  (`Collector::set_on_data`); both at most `repaint_fps`, to the panel's
  viewport, never for the UI thread's own records, and set
  `poll_repaint = false`: zero frames idle (recording on or off) and
  paused (`tests/panel_events.rs`). Polling (`poll_repaint`, default
  `true`) is left only for a bare `prof_view` with `live` fed by app code:
  while not paused, `request_repaint_after(1/fps)` (30 fps default); after
  `idle_after_ms` without new data, a slow poll (`idle_repaint_ms`);
  paused or `live = false` — none.
- **Background analysis** wakes the UI when a result lands; a data change
  within `analysis_refresh_ms` schedules exactly one wake-up at the end of
  the throttle (never a timer loop). A panic inside an analysis is caught:
  the view shows the error instead of "computing" forever.

## Theming

`ProfTheme::dark()` / `ProfTheme::light()`. All colors, fonts and UI
strings (`Cow<'static, str>`) are fields, grouped into chrome (`bg`,
`strip_bg`, `lane_*`, `text*`, `grid`, `separator`, `ruler_*`, `scroll_*`,
`splitter`, `accent`, `range_fill`) and semantics (bar palette parameters
`bar_saturation` / `bar_lightness` / `bar_lightness_jitter`, `bar_unknown`,
`bar_merged`, label inks `text_on_light` / `text_on_dark`, outlines,
`open_marker`, `restricted`, `lock_wait`, `search_dim`, frame colors, minimap, plots, message levels),
plus nested `table: TableTheme` and `tabs: TabTheme`. Call-site colors:
explicit `Location::color` wins; otherwise a stable FNV hash of the name
(or of the category, when set — same hue per category, lightness jitters
by name) → hue, with the theme's saturation/lightness. Label ink is chosen
by WCAG contrast. Palette bridging belongs to `egui-theme-kit`.

## Config (`ProfConfig`, all sanitized)

Heights (`row_h` 18, `lane_header_h` 20, `lane_gap` 4, `plot_h` 44,
`ruler_h` 22, `frame_bar_h` 56, `minimap_h` 26), `timeline_fraction` 0.6,
`lod_px` 2, `min_label_px` 28, `min_tick_px` 80, spans (`min_span_ns` 100,
`max_span_ns` 1 h, `default_span_ns` 100 ms), `wheel_mode`,
`wheel_zoom_speed` 0.004, `key_zoom_rate` 3/s, `key_pan_rate` 1/s,
`repaint_fps` 30, `idle_after_ms` 1000, `idle_repaint_ms` 250,
`stats_throttle_ms` 150, `analysis_refresh_ms` 2000 (insights / find /
compare / locks recompute on new data at most this often),
`frame_budget_ms` 16.67, `frame_bar_px` 3, `show_plots`, `show_messages`,
`live`, `poll_repaint` (true; `with_live` turns it off),
`max_label_cache` 4096. NaN, ±∞,
zero and negative values fall back to defaults; limits are ordered.

## Events (`ProfEvents`, `#[must_use]`)

`zone_selection_changed`, `location_selection_changed`, `go_to_source`
(`SourceLink { location, file, line, function }`), `window_changed`,
`pause_requested`, `clear_requested`, `save_requested`
(`prof_core::export::save_capture`), `export_requested`
(`write_chrome_trace`), `view_changed`, `frame_selected`,
`baseline_requested` (load a file → `ProfState::set_baseline`),
`callsite_state` (call-site control from the zone menu while live).

## Demo

```bash
cargo run -p egui-prof --example prof-demo --release
```

Worker pool with recursion, arguments, categories and explicit colors,
200 tiny zones per job (LOD), plots, counters, messages of every level,
two frame sets; dark/light switch; save and Chrome Trace export into the
temp directory. Runs on `LiveCollector` (event-driven). `-- --shm` also
streams the recording to `prof-viewer` over shared memory.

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
AccessKit, recording restrictions (toolbar summary and its hover, stats
row mark, zone tooltip); analysis views (`tests/analysis_views.rs`:
background jobs, evidence links, find / compare, throttle wake-up,
`invalidate`), locks (`tests/locks.rs`: real contention on
`prof_core::sync::Mutex` — lane band, Locks view, links), live panel and
event-driven repaint (`tests/views.rs`), recording restrictions
(`tests/recording.rs`); measurements `tests/perf.rs` (`--ignored`); unit
tests for duration formatting, ruler steps, config sanitization, call-site
colors, job panic / cancel.

## Known limitations

- Plot lanes sample at most 16 points per pixel column when the window
  holds far more points (min/max then approximate).
- Call tree shows the window only (`Capture::history_tree_into` in
  `prof-core` is ready; the view is not wired to it yet).
- `ProfPanel::with_collector` polls while recording (synchronous drain has
  no event); use `with_live` for zero idle frames.
