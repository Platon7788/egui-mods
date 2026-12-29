# egui-graph

A general-purpose graph engine for egui 0.38: layered (Sugiyama) layout with orthogonal edge
routing, a camera with smooth zoom towards the cursor, selection, node dragging, keyboard
navigation, a minimap, pixel-based LOD and crisp native-size text at any zoom, relayout and focus animations,
DOT/SVG export.

The first consumer is the disassembler's Graph (CFG) panel: node = basic block, body = listing lines
(the `egui-listing` adapter behind the `listing` feature). The second is a task-flow editor
(`LayoutKind::Manual` + `Direction::LeftRight`, input preset `Editor`). The crate **knows nothing
about disassemblers**: a node body is "rich lines" made of spans with a color, a font and a
highlight key.

This README is the current design description.

## Quick start

```rust
use egui::Color32;
use egui_graph::{Graph, GraphConfig, GraphState, GraphTheme, EdgeKind, NodeKind, graph_view};

// Keep `cfg`, `theme` and `state` in the app state.
let cfg = GraphConfig::default();
let theme = GraphTheme::dark();
let mut state = GraphState::new();

let (mn, p, imm) = (Color32::from_rgb(220, 200, 120), Color32::GRAY, Color32::from_rgb(180, 220, 140));
let mut g: Graph<u64> = Graph::new();            // payload: anything (an address, a task id)
let a = g.node_builder(0x401000)
    .title("sub_401000").subtitle("3 insn").kind(NodeKind::Entry)
    .body(|b| {
        b.line(0x401000).mono("mov", mn).mono("  rax, ", p).mono("[rsp+28h]", imm);
        b.line(0x401004).mono("test", mn).mono(" rax, rax", p).key(0x7A5); // highlight key
    })
    .finish();
let b = g.node_builder(0x401010).title("loc_401010").kind(NodeKind::Exit).finish();
g.connect(a, b, EdgeKind::True);

// Per frame (`ui: &mut egui::Ui`):
let events = graph_view(ui, egui::Id::unique("cfg"), &g, &cfg, &theme, &mut state);
if let Some((node, line, addr)) = events.line_clicked { /* jump to the listing at addr */ }
```

The state (`GraphState`) lives on your side between frames; the graph is your data, the widget does
not mutate it. Any change to the graph bumps `graph.version()` and the widget rebuilds the layout by
itself; swapping the graph for a different instance is detected too (`Graph::instance_id`). A clone
of a graph is a **new** instance (snapshot-based undo is safe: a restored snapshot never matches the
cache of foreign content), so hand the widget the graph itself, not a fresh clone every frame. To
edit only body text use `graph.node_body_mut(id)`: `content_version` grows, nodes are re-measured,
and if the sizes did not change the layout (ranks, order, coordinates, manual moves) is kept — only
the galleys are rebuilt. Batch removal — `remove_nodes(ids)` (one pass over the edges). When
switching to a different function call `state.reset()` (camera/selection) or `state.fit_all()`.

An edit that changes neither the structure nor any node size (a colour, a label, text of the same
width) keeps the layout as well, including nodes moved by hand; `state.invalidate_layout()` forces a
new one.

**Large graphs are laid out on a worker thread** (`Layered`, from 2,000 nodes + edges), so the window
keeps responding. Text is still measured on the UI thread. Until the result is ready the previous
picture stays without the nodes and edges that no longer exist, `state.is_layout_pending()` is `true`,
`position()` of a new node is `None`, and `fit_all` / `focus_node` wait for the new coordinates. The
finished job wakes the window itself; `GraphEvents::layout_rebuilt` marks the frame that shows it.
`cfg.background_layout` holds the threshold and the "laying out" text; set it to `None` when the very
first frame must be complete (screenshots, tests).

## Model

| Type | What it is |
|---|---|
| `Graph<N>` | slab of nodes and edges with generational `NodeId`/`EdgeId`; `entry` is the layout root; `version` |
| `Node<N>` | `payload`, `title`, `subtitle`, `kind` (`Block/Entry/Exit/Custom(u8)`), `color`, `body`, `pos` (for Manual), `ports_in/out` |
| `Edge` | `from/to`, `from_port/to_port`, `kind` (`Flow/True/False/Custom(u8)`), `label`, `color` |
| `Body` | one text arena + spans (`color`, `font: Mono/Ui/Bold`, `key`) + lines (`data: u64`, `dim`); `\t` expands to positions that are multiples of 4, other control characters become spaces; `Send + Sync` |
| `GraphView<N>` | hooks: `hint` (tooltip), `paint_extra` (extra painting on top of a node), `can_move`, `node_size_hint` |

A span's `key` means "same token": hovering a span highlights every span with the same key in all
visible nodes (IDA-style symbol highlight). A line's `data` is returned in
`line_clicked`/`hovered_line`.

## Layout (`LayoutKind::Layered`)

1. Connected components are laid out separately and packed left to right (`component_gap`).
2. Cycles: DFS from `entry`; edges to vertices on the stack are back edges; self-loops are handled
   separately.
3. Layers: longest path — both branches of a conditional jump go under their parent.
4. Dummy nodes for long edges; order within a layer: DFS stamps (`True` left of `False`) →
   barycenter sweeps + transpose, the best order is kept (`crossing_sweeps`).
5. X — Brandes–Köpf (4 alignments, balancing) aware of node widths: long edges are straight.
6. Routing: ports on the bottom/top face (by the x of the targets), horizontal segments go along
   **lanes** in the gaps between layers (greedy interval coloring, "left" above "right"), the gap
   grows with the number of lanes; **back edges** go in an outer channel on the left (as in IDA),
   self-loops to the right of the node; corners are rounded (`edge_radius`), `EdgeStyle::Curved` —
   maximum rounding, `Straight` — a straight segment.
7. `Direction::LeftRight` — the layout is transposed (ports on the side faces).

`LayoutKind::Manual` — positions from `Node::pos` (no position — grid), routes have three segments;
a target above its source is reached through a side corridor with fewer foreign nodes on the way.

5 000 nodes / 8 000 edges — ~50 ms in release (the benchmark test requires < 150 ms:
`cargo test -p egui-graph --release -- --ignored`).

## Input

Presets `InputConfig::preset(..)`:

| | Disassembler (default) | Editor |
|---|---|---|
| LMB-drag on the canvas | pan | marquee selection |
| Shift+LMB-drag | marquee | marquee |
| MMB / Space+LMB | pan | pan |
| wheel | scroll (Shift — along x) | zoom towards the cursor |
| Ctrl+wheel / pinch | zoom towards the cursor | zoom towards the cursor |

`pan_inertia` — inertia after release; `auto_focus` takes keyboard focus only if nothing else is
focused (`auto_focus_steal` — also take it from neighboring widgets on mouse movement, except text
fields); `fit_max_zoom` (1.0) — a small graph is not blown up on fit.

Node: click — select, Ctrl — toggle, Shift — add, drag — move the whole selection
(`snap_to_grid`), double click and RMB — events. Clicking the "… +N" footer expands a truncated body
(`max_body_lines`).

Keyboard when focused: `←↑→↓` pan (Shift ×5), `+`/`-`/`0` zoom, `F`/Home fit, Esc — clear the
selection, Ctrl+A, Tab/Shift+Tab — through nodes in layout order with focusing
(past the last or first node the focus leaves the graph), Alt+Down/Alt+Up — along an edge to the
next or previous node, Shift+F10 — context menu of the current node, Enter — `activated`,
Delete — `delete_requested`, Ctrl+C — text of the selected nodes to the clipboard.

Events `GraphEvents`: `clicked`, `double_clicked`, `activated`, `line_clicked`, `hovered`,
`hovered_line`, `context: (Node|Canvas, pos)`, `selection_changed`, `node_moved`,
`delete_requested`, `viewport_changed`, `layout_rebuilt`, `shown`, `copy_rejected`,
`layout_budget_exceeded` (both described below).

`GraphState`: `select/select_only/toggle/clear_selection/selected`, `focus_node` (animated),
`fit_all`, `position/set_position`, `expand`, `invalidate_layout`, `layout_bounds`, `layout_order`,
`screen_to_graph/graph_to_screen`, `camera()/camera_mut()` (public `Camera`), `stats()`, `reset()`.

`Graph` helpers: `find(|node| ..)` (first matching `NodeId`), `set_entry(Some(id))` (layout root),
`bump_version()` (re-read the graph after changes it cannot see; to force a relayout use
`GraphState::invalidate_layout()`).

## Config & theme

`GraphConfig::default()` besides `layout` / `lod` / `input` / `copy_limits` / `pulse`:

- `grid: GridStyle` (`Dots` by default, `Lines`, `None`) with `grid_step` (24 graph units);
- `stats_overlay` (off) — statistics pill in a corner;
- `tooltips` (on), `tooltip_delay` (0.4 s) — `GraphView::hint` tooltips, drawn by `egui-hint`
  in the `GraphTheme::overlay` skin (monospace title, warning icon) with egui's grace time when
  moving between nodes;
- `fit_on_change` (off) — fit on the first layout and every relayout; `fit_padding` (24 px);
- `tab_navigation` (on) — Tab/Shift+Tab through nodes;
- `edge_labels` (off) — `T`/`F` labels on conditional edges;
- `empty_text` («Граф пуст», "Graph is empty") — placeholder for an empty graph;
- `labels: GraphLabels` (`russian()` by default, `english()`) — the statistics pill and the names a
  screen reader gets. `GraphConfig::english()` is the default config with every text in English,
  including `empty_text` and `BackgroundLayout::text`;
- `minimap: MinimapConfig` — `show` (on), `corner` (`BottomRight`), `size` (220×150), `margin` (8),
  `auto_hide_when_fits` (on), `edges` (on), `max_edges` (3000; more — edges are not drawn).

`InputConfig` flags (on in both presets): `keyboard`, `context_menu`, `copy_to_clipboard`.
`node_drag` is **opt-in** (off in both presets; per-node veto — `GraphView::can_move`): set
`cfg.input.node_drag = true` to let nodes be dragged. The preset itself is not stored in
`InputConfig` — it only seeds `pan_lmb` / `marquee_lmb` / `wheel_zooms`.

Theme: `GraphTheme::dark()` / `light()`; from a workspace palette —
`egui_theme_kit::widgets::graph_theme(&palette)` (theme-kit feature `graph`); `round_corners(points, radius, &mut out)` is the public polyline-rounding helper used by edge routing.

## Painting, LOD, cache

Public numeric configuration is normalized before layout and font-atlas access.
Base fonts use 1–128 points, line heights 1–1024, zoom 0.001–64,
layout distances at most 65,536 points, and animation/tooltip times at most
60 seconds. Inverted zoom bounds collapse to the normalized lower bound.
Text is rasterized at most at `lod.max_text_px` (96, clamped to 8–512) physical pixels; larger display
zoom scales the galley.
Camera offsets are bounded to ±10¹² screen points. Font families must be
registered in the egui context. These limits do not cap the graph's node/edge
count or replace the caller's data-retention policy.

Hints are cached by graph instance, structural/content revisions and hovered
node/line. When external `GraphView` metadata changes independently, call
`GraphState::invalidate_hints()` (`invalidate_layout()` also clears hints).
Moving nodes updates the current node/route bounds used by fit and the minimap;
the bounds scan runs on geometry changes, not idle frames. Focused selection
copy accepts native `Event::Copy` and Ctrl/Command+C as one semantic request.

The dense edge-band index is limited to 65,536 bands and 1,048,576
memberships. Larger world spans use linear edge culling; all routes remain.
`GraphStats::edge_index_fallback` exposes this choice. Layered layout shares
a global budget of 262,144 dummy vertices across all components. Exceeding
that limit rebuilds the entire result as a deterministic eight-column grid
(explicit node positions remain supported) with straight edges and loop
routes. `LayoutResult::budget_fallback` and the rebuild frame's
`GraphEvents::layout_budget_exceeded` report that fallback;
`GraphState::layout_budget_fallback()` keeps reporting it until the next layout
(for a persistent "layout simplified" banner). No node or edge
is silently truncated. Slot mapping scratch is shared across components;
there is no per-component initialization over all preceding graph slots.

Copy is atomic: `GraphConfig::copy_limits` defaults to 4,096 selected nodes
and 8 MiB of UTF-8 output, including separators. `GraphEvents::copy_rejected`
reports `NodeLimit` or `ByteLimit`; no partial clipboard command is sent.
Zero denies that export, and callers can explicitly raise the limits.
Preflight reads immutable source lengths before allocating the library output.
The limits cover that output, not application-side graph construction or
the platform's clipboard work.

From a host menu use `egui_graph::copy_text(graph, state, cfg)` (the exact Ctrl+C
text and budget, nothing is written to the clipboard; before the first frame nodes fall back
to `NodeId` order, so `Ok("")` always means "nothing to copy"; an empty string never reaches the
clipboard) or `GraphState::request_copy()`
(copies on the next frame, no focus needed; refusals arrive as `copy_rejected`).

Raw `layout(&LayoutInput)` also normalizes its borrowed configuration without
mutating the caller. Invalid dimensions fall back to one graph unit; positive
dimensions are capped at 10⁹ and ordinary subpoint values remain unchanged.
Invalid Manual positions use the automatic grid; finite coordinates are
bounded to ±10¹². Invalid size hints fall back to measured content.

Node dragging freezes the movable members of the selected group. Selected members rejected by
`GraphView::can_move` stay selected and stationary. The widget rechecks permissions, graph instance,
structural version and generational identities while dragging. Native or widget focus loss,
revoked permission, disabling node dragging, Escape, or a changed graph/layout cancels the gesture
without `node_moved`. Cancellation restores starting positions only while the original model/layout
still matches; a changed model keeps its freshly computed geometry. Body-only changes through
`node_body_mut` preserve the gesture. Releasing the initiating pointer button applies its event
position once; later hover or another button's release does not change that result.

- Node: a rounded rectangle, a header with a kind/color stripe, `title` (bold), `subtitle` on the
  right, body lines; line hover, key highlight, "… +N" footer; a selected node gets a frame + glow;
  on hover the incident edges get thicker with a glow and everything else is dimmed
  (`dim_unrelated`).
- Text is crisp at any zoom: glyphs are rendered at their **native pixel size**, never stretched.
  The font size is `px = floor(font_size × zoom × pixels_per_point)` physical pixels, quantized
  (step 1 px up to 24, 2 px up to 48, 4 px up to `lod.max_text_px`), the galley is built with
  `px / pixels_per_point` points and painted without any transform, its origin snapped to physical
  pixels. Node geometry stays in graph units. Rounding is *down*, so the text is never wider than the
  width reserved by the layout and all nodes share one size at a given zoom; only in the rare case
  that a galley would still overflow the node (hinting) the next smaller size is used for that node. Above `max_text_px` the galley of that size is scaled (big text tolerates
  it). The set of distinct sizes — and so glyph-atlas growth — is bounded (≤ 6 sizes per node in the
  cache).
- Galleys are cached per `(node, px)`, validated against the body, the headers and a fingerprint of
  the theme's fonts/colors/`pixels_per_point`; at LOD 1 only headers are built. LRU eviction
  (180 frames / 8 192 lines); anything used in the current frame is never evicted.
- During a camera animation a cached galley within ±4 % of the wanted size may be reused (stretched
  by a transform) instead of rebuilding; otherwise exact galleys are built under a per-frame budget
  (`lod.text_build_budget`: 64 galleys of a node's lines per frame, checked before building a node;
  a node larger than the budget is still built when nothing else was built; `0` = unlimited), the rest of the frame uses the nearest
  cached size (or line bars) (titles are always built; edge labels share the budget and use a bounded LRU). The budget only applies while the camera animates, which itself keeps frames coming. When the
  animation ends all visible text is native in that very frame — no pop, and no repaints when idle.
- A node's width is measured with the same text that is painted: monospace printable ASCII —
  `chars × advance`, everything else (UI font, `font_bold`, non-ASCII: emoji, fallback glyphs) — with
  a galley when the layout is rebuilt (not per frame). A line longer than `layout.max_line_chars`
  (160) is cut with "…" — bodies do not wrap, and a single long comment would otherwise stretch the
  node across the whole graph. The text indent (kind stripe + `node_padding.x`) is the same in
  layout, painting and hit-testing at any zoom.
- LOD is measured in **physical pixels of the font size** (`font_size × zoom × pixels_per_point`),
  not in zoom: below `lod.text_min_px` (6) the body becomes line bars and edge labels disappear, below
  `lod.header_min_px` (5) — a fill in the kind color; below `arrows_min_zoom` (zoom) — no arrowheads.
  `lod.zoom_buckets`, `text_min_zoom` and `header_min_zoom` were removed.
- Culling: nodes — binary search over layer bands on the main axis, edges — an index over bands of
  512 graph units; during drags/animations — a linear pass. A frame is O(visible) in the steady state
  (arrowheads in one mesh, labels from the cache).
- Animations: relayout (nodes travel, edges fade in), `focus_node`/`fit_all` (ease-out), smooth zoom
  (`zoom_smoothing`). Everything is turned off with `anim_duration = 0` / `animate_layout = false`.
- Minimap: nodes in one mesh (rebuilt only when the layout changes), edges, a viewport frame,
  click/drag to navigate; hidden when the whole graph fits.
- **Edge pulses** (optional). `GraphConfig::pulse = Some(PulseConfig { period, dots, dot_radius,
  color, brightness, min_zoom, jitter })` enables a pass in which small dots run along every marked
  edge from `from` to `to`; `GraphState::set_edge_pulse(id, on)` / `clear_edge_pulses()` manage the
  list, `cfg.pulse_all = true` turns it on for everything visible (n8n-style "data flow" mode). The
  dot radius is in screen pixels (does not grow with zoom), each edge's phase has a random offset by
  slot (neighbors do not blink in sync). Below `pulse.min_zoom` the pass is off. Removing an edge or
  reusing its slot clears its pulse. With `pulse = None` the cost is zero (the edge list is empty,
  the pass does not run, no `request_repaint`).

## Export

`export_dot(graph, Some(&state), &cfg, &theme, &DotOptions::default())` — Graphviz with `rankdir`,
theme colors, node bodies (`\l`) and `pos="x,y!"`; `export_svg(graph, &state, &cfg, &theme)` — nodes,
lines with spans (`<tspan>`, `Bold` — `font-weight="bold"`, `Ui` — `sans-serif`, `dim` —
`opacity`, cut at `max_line_chars`), edge routes as `<path>`, arrowheads. Control characters that are
invalid in XML 1.0 are replaced with `U+FFFD`; `\t`/`\n`/`\r` become character references.

## Feature `listing`

```toml
egui-graph = { path = "../egui-custom-mods/egui-graph", features = ["listing"] }
```

`Body::push_listing_line(&line, &listing_theme, &listing_cfg, &mut scratch)` — a listing line with the
mnemonic/comment padding from `compose_code`, colors exactly as the listing paints them
(`egui_listing::token_color` / `gap_color`; a token the listing underlines is bold in the node), token
highlight keys, and `NO_DATA` as `data` for lines without an address; `egui_listing::Hint` and
`egui_graph::Hint` are the same type (`egui_hint::Hint`), no conversion needed. Theming from a palette goes through
`egui_theme_kit::widgets::graph_theme`.

## Demo

`cargo run -p egui-graph --example graph-demo --release` — tabs CFG (a function generator with
branches, loops, switch, self-loops; up to 5 000 blocks) and Flow (tasks, Manual + LeftRight, drag).
Toolbar: direction, edge style, input preset, minimap, animations, dimming, T/F, LOD, line limit,
theme, export to the clipboard. `GRAPH_DEMO_SHOT=<png> GRAPH_DEMO_SCENE=cfg|zoom|select|flow|light` —
a screenshot taken from inside the app (without activating the window).

## Tests

`tests/layout.rs` — pure layout: empty/single/self-loop, diamond (True left of False, one layer,
parent centered), cycle (back edge in the outer channel), long edge (dummies straight, not through
nodes), no overlaps on a random CFG of 300 blocks, determinism, LeftRight, components, Manual,
removed nodes, multi-edges and double self-loops, back-edge channels and same-lane segments do not
intersect (40 random graphs), component order, entry invariants, 5 000-node benchmark
(`--ignored`).
`tests/text_quality.rs` — native-size pixel-snapped text at zooms 0.35–4 and ppp 1–2 (no transform, integer
font size × ppp), faux-bold offset of exactly one physical pixel, hit-test on painted glyphs at fractional
zoom, galley fits the node, edge-label size, bounded sizes/atlas over a zoom sweep, animation build budget
and idle (no repaints, native text after settling).
`tests/widget.rs` — headless frames on the shared `egui-test-rig` harness: culling (including merged
component layers and LeftRight), clip, LOD, galley and layout cache (limit, theme/font change,
LOD 1), clicks/Ctrl/Shift, lines and `data`, pan/marquee/Esc, zoom towards the cursor and clamps,
interrupting a fly-to, inertia, keyboard, node drag, RMB/double click, edge and key highlight,
relayout animation, tooltip, minimap (click, drag), Editor preset, `GraphView` hooks, disabled input
flags, stale `NodeId`s, graph swap, `fit_max_zoom`, footer/expand, export, degenerate configs,
snapshot undo, body edits without relayout, stale layout cache, width of bold/non-ASCII/tabs,
truncation of long lines, faux-bold bodies, hit-test at zoom < 1/3, SVG validity.

## Decisions and limitations (v1)

- Layout is synchronous on a version change (5k nodes — tens of ms); an async mode will come when a
  graph shows up where this hurts; the API will not change (`layout_rebuilt`, `invalidate_layout`).
- A node drag in `Layered` lives until the next version change (as in IDA); incident edges are
  redrawn with a simple route without lanes; while moved nodes exist, culling is linear.
- Hover highlight has no fade animation (instant reads more clearly); selection highlights its own
  edges but does not dim the rest of the graph — dimming comes only from hover.
- Edges are not interactive (no hover/click on an edge) — highlighting comes from nodes.
- `Bold` without a registered `theme.font_bold` — faux bold (double painting) both in the header and
  in the body (a second galley of the line, other spans transparent). The copy is shifted by exactly
  one **physical** pixel at any zoom and pan (so the stroke weight never flips between 1 and 2 px),
  but it is only a fallback: register a real bold monospace family in `theme.font_bold` for the best
  result (the demo does this with the Windows fonts, if present).
- `Body` is one arena: changing one line = rebuilding the node body (`node_body_mut`), which is
  cheap.
- `Graph::remove_node` is O(E): the graph keeps no adjacency lists (`edge_mut` is allowed to rewrite
  edge endpoints); for batches use `remove_nodes`. Lane assignment within one gap is O(k²) in its
  segments (k — edges between two adjacent layers, units to tens in a CFG).
- Pins/named ports and drag-to-connect — the "editor" iteration; the model (`ports_in/out`,
  `from_port/to_port`) is already compatible.
- `Shape::Path` requires a `Vec<Pos2>` — one allocation per visible edge per frame (the rest of the
  frame is allocation-free).

## Migration: hint skin (API review)

- `GraphTheme::tooltip_warning` was removed; the node hint uses
  `GraphTheme::overlay: egui_mods_core::overlay::OverlaySkin` (`tooltip_warning` -> `overlay.warn`;
  the title is `overlay.fg` instead of `title`). `egui_theme_kit::widgets::graph_theme` fills it
  from `overlay_skin(&palette)` (feature `graph` now enables `overlay`). A full `GraphTheme { .. }`
  literal must name `overlay`; `dark()` / `light()` carry one.
- `egui_graph::{Hint, HintKind, HintLine}` are re-exports of `egui_hint`'s types
  (`#[non_exhaustive]` kinds and lines); `From<&egui_listing::Hint> for Hint` is gone (same type).
