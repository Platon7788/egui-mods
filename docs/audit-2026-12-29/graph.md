# Audit of `egui-graph` (`egui-custom-mods-vectre`, 216f582)

I only read code; nothing was built or run. "CONFIRMED" means I traced the path in source. Any cost in milliseconds is still unmeasured.

## High

### 1. Edges vanish while scrolling with the wheel, and on the first frame. CONFIRMED
**Where:** `src/render/mod.rs:846-868`, `src/widget.rs:60,164,180`

- **Cause:** `collect_visible` skips duplicate edges using a stamp, `let stamp = galleys.frame`, and `if *st == stamp { continue; }`.
  - The frame number is incremented once per `graph_view`, but `collect_visible` runs twice whenever `camera_dirty` is set: before input and after it.
  - The first call stamps every edge in the overlapped bands. The second clears `visible_edges` and then skips all of them. Only edges in newly exposed bands survive.
- **When it happens:** in `Layered`, with no camera animation, no moved nodes and no pan drag:
  - every wheel-scroll frame in the default `Disassembler` preset;
  - arrow keys, key `0`, and minimap click or drag;
  - the first frame after the initial automatic fit, which is immediate and sets `camera_dirty`. If a background task triggered that frame, nothing in the widget requests another, so the graph can sit without edges until the next input.
- **Earlier misdiagnosis:** commit 435d882 saw this during pan inertia and blamed edge boxes leaving `bounds`.
  - That cannot be the reason, because `compute_bounds` includes every path box.
  - Its workaround (`camera_moving` forces a linear scan, lines 779-796) hides the bug only for drags and animations. It also turns culling off exactly when frames are being produced.
- **Fix:** use a separate counter incremented on each `collect_visible` call, then delete the `camera_moving` clause and its comment. A few lines, no API change.
- **Test:** compare `visible_edges` with a brute-force box scan on the first frame, on a wheel-scroll frame, on an arrow-key frame and on a minimap click. The existing `edges_stay_visible_during_pan_inertia` only checks `> 0` and never scrolls.

### 2. Shift+Tab goes forward instead of back. CONFIRMED
**Where:** `src/input.rs:455-456`

- **Cause:** `fwd = consume(ui, none, Key::Tab)` runs first. `consume_key` uses `matches_logically`, which ignores an extra Shift, so the "no modifiers" pattern also takes Shift+Tab. `back` can never be true.
- **Fix:** test Shift+Tab first. One line.
- **Test:** `keyboard_tab_fit_enter_delete_copy` covers only plain Tab; add the Shift case.

## Medium

### 3. Panning right after a wheel zoom is discarded. CONFIRMED
**Where:** `src/camera.rs:136-158, 346-348`

- **Cause:** `pan()` calls `interrupt()`, which clears `pivot` only if a fly-to animation is active. During smooth zoom the pivot stays, and the next `tick` overwrites the offset with `local - graph * zoom`.
- **Effect:** Ctrl+wheel followed at once by a drag leaves the graph stuck until the zoom settles, by my estimate about half a second at default smoothing. The lost movement is never recovered. `fling` has the same problem.
- **Fix:** shift the pivot's screen point by the pan delta, and by `velocity * dt` in `tick`. Two or three lines.
- **Test:** `zoom_by`, one `tick`, `pan(100, 0)`, then settle; compare with the expected offset.

### 4. Cancelling a node drag does not restore the edges. CONFIRMED
**Where:** `src/gesture.rs:124-150`

- **Cause:** `cancel` restores node positions but calls `reroute_incident`, which stores simplified routes in `path_overrides`, and it sets `nodes_moved = true`.
- **Effect:** after Esc, or loss of focus or permission, the incident edges lose their lane routing and may cross other nodes. Culling stays linear until the next relayout. README says cancellation restores the starting state.
- **Fix:** save the previous overrides and the `nodes_moved` flag at drag start and put them back. Small, internal.
- **Test:** drag, press Esc, compare drawn polylines with those before the drag.

### 5. Edge labels stay behind when a node moves. CONFIRMED
**Where:** `src/render/edges.rs:273-274`, `src/state.rs:286`

- **Cause:** `PathOverride` has no label position, so the label is drawn at the original `path.label_at`.
- **Effect:** visible in the flow editor during a drag, and in `Layered` until the next relayout.
- **Fix:** add `label_at` to `PathOverride` and compute it in `simple_route`. Small, internal.

### 6. A few hundred long edges collapse the whole layout into a grid. CONFIRMED mechanism; frequency PLAUSIBLE
**Where:** `src/layout/mod.rs:302-327`, `src/layout/order.rs:19-32`

- **Cause:** each edge costs one dummy vertex per layer crossed, with a shared budget of 262,144. About 525 "jump to common exit" edges averaging 500 layers exceed it.
- **Effect:** the result is an eight-column grid with straight lines and no control-flow structure. This is documented, but large functions with a shared epilogue are a main use of this tool.
- **Fix:** route edges above a span threshold through an outer channel, as back edges already are, and keep the grid as a last resort. Medium size, no API change.
- **Measure:** the budget-fallback rate over real functions with more than 1,000 blocks.
- **Test gap:** `bench_5000_nodes` uses forward jumps of at most 7 blocks, so its "~50 ms" says nothing about dummy-heavy graphs.

### 7. "Fit" does not fit large graphs. CONFIRMED
**Where:** `src/camera.rs:247-249`, `src/config.rs:395`

- **Cause:** zoom is clamped to `zoom_min` (0.05). A 900 px canvas can show about 17,000 graph units, roughly 85 layers of 200 units.
- **Effect:** for anything taller, the first view and `F` show the middle of the graph as coloured rectangles, with the entry block off screen.
- **Fix:** when the clamp applies, align to the entry node or the top. An `initial_view: Fit | Entry` option would suit a disassembler better. Small and additive.

### 8. Animations are skipped after an idle period. CONFIRMED
**Where:** `src/widget.rs:92-161`

- **Cause:** `dt` is the time since the last frame, capped at 0.25 s, and it is applied in the same frame that starts an animation. The default duration is also 0.25 s.
- **Effect:** if the graph changes, or the host calls `focus_node`/`fit_all`, after 0.25 s of idle, progress reaches 1.0 at once and the user sees a jump.
- **Fix:** do not advance an animation on the frame it starts. `InputState::stable_dt` exists for this case, but used alone it would tick twice in a multi-pass frame.
- **Test:** the existing animation test always steps 1/60 s. Add a one-second gap before the change.

### 9. No accessibility output, and Tab cannot leave the widget. CONFIRMED
**Where:** `src/widget.rs:56`, `src/input.rs:128-140, 397-410`

- The crate never calls `widget_info` or any AccessKit API, so a screen reader gets no role, name, selected node or actions.
- With `tab_navigation` on (the default), Tab wraps forever and Esc is captured too, so there is no keyboard exit.
- Arrows only pan. No key follows an edge to a successor or predecessor, and there is no keyboard context menu.
- **Fix:** expose the canvas plus the current node; release Tab at the ends of the order; add successor/predecessor keys. Medium, additive.

### 10. Colour or title changes force a full relayout. CONFIRMED
**Where:** `src/graph.rs:289,333,345`, `src/render/mod.rs:537-575`

- **Cause:** `node_mut`, `nodes_mut` and `edge_mut` all raise `version`. The "same sizes, keep the layout" shortcut applies only to `node_body_mut`.
- **Effect:** colouring blocks by coverage reruns the synchronous layout and discards manual moves.
- **Related:** `node_body_mut` on one node still re-measures every line of every node. Non-ASCII comments and lines over 160 characters each need a text layout.
- **Fix:** skip layout when sizes, edges and entry are unchanged, and cache measurements per node by body hash. Medium, no API break. Optional appearance-only setters would be additive.

### 11. Quadratic work on hub nodes. CONFIRMED complexity; impact PLAUSIBLE
**Where:** `src/layout/order.rs:184-234`

- **Cause:** `pair_crossings` costs degree(v) × degree(w), up to 8 times per layer in each of up to 8 sweeps. Two adjacent merge blocks with thousands of incoming edges could mean billions of comparisons on the UI thread.
- **Fix:** sort neighbours by position and count with a linear merge. Small, same result.
- **Measure:** two adjacent nodes with 5,000 predecessors each.

### 12. Edges have no level of detail. CONFIRMED path; cost PLAUSIBLE
**Where:** `src/render/edges.rs:157-207`

- **Cause:** at any zoom, each edge whose bounding box touches the view is copied to a new `Vec` and tessellated with all its rounded corners. Long back edges have huge boxes, so many are submitted with no visible segment.
- **Fix:** at low zoom draw unrounded polylines in one shared mesh; test segments, not only boxes. Medium, internal.
- **Measure:** frame time at zoom 0.05 with 8,000 edges.

## Low (all CONFIRMED)

| Where | Problem | Fix |
|---|---|---|
| `render/minimap.rs:100-104` | The mesh key is only (rect, bounds), so a theme switch or toggling `minimap.edges` leaves old colours or edges | Add colours and flags to the key |
| `state.rs:473-494` | `reset()` keeps `edge_pulses`. New graphs reuse slot 0, generation 1, so unrelated edges pulse | Clear both maps |
| `input.rs:438` | Esc is consumed even with nothing to cancel, so UI drawn later never sees it | Consume only when acting |
| `input.rs:296-312` | Right-click on the minimap selects the node hidden beneath it | Check `over_minimap` |
| `input.rs:274` | The footer click has no `body_visible` check, so a click near a block's bottom edge at far zoom expands it and relayouts | Add the check |
| `gesture.rs:225-226` | Wheel pan or zoom during a node drag separates the node from the cursor, because the start point and zoom are frozen in screen space | Store the grab point in graph units |
| `gesture.rs:253-254` | Hold still, then release: inertia still throws the view with leftover speed (`pan_inertia` is off by default) | Use egui's `pointer.velocity()` |
| `camera.rs:44-45, 336` | Writing the public `camera_mut().zoom` animates back to the old `zoom_target` | Private field plus a setter (breaking), or sync the target |
| `input.rs:144`, `gesture.rs:153-185` | Hover and drag use global pointer positions while clicks use layer-local ones; wrong inside a transformed layer such as `Scene` | Apply the layer transform |
| `widget.rs:366`, `minimap.rs:162` | After Ctrl+A, every frame walks all nodes and edges and adds one minimap shape per node | Cache by selection revision; one mesh |
| `layout/route.rs:641-656` | `Manual`: each upward edge scans all nodes, O(E × N) per layout | Spatial index |

**Precision (PLAUSIBLE):** `to_screen` adds two large, opposite `f32` values. At 10⁶ graph units and zoom 4 the step is 0.25-0.5 px, so text may jitter and small pans may be lost. Check at the bottom of a very tall graph.

## Checked and sound
- Layout is deterministic: indices with explicit tie-breaks and fixed hash seeds.
- I found no idle repaint loop. Pulses request frames only while visible.
- The galley cache is bounded, and entries used in the current frame are never evicted.
- Stale ids and graph swaps during a drag are handled and tested.

## Coverage
- **Read completely:** all non-test code in `src/`, except the `light()` palette at the end of `theme.rs`.
- **Read in part:** README, CHANGELOG, `tests/widget.rs`, `layout.rs`, `gestures.rs`, and the egui input, response and interaction sources.
- **Read in full among tests:** `numerics.rs`, `resources.rs`, `idle_cost.rs`, `common/mod.rs`.
- **Names only or not opened:** the other test files, `examples/demo.rs`, the design spec.

## Larger redesigns to consider
1. **Layout on a worker thread.** Split measuring (UI thread) from `layout()`, which is already pure, and keep the old picture until the result arrives. Removes UI stalls. Costs a "pending" state, cancellation and versioned results.
2. **Bundled long and shared-target edges.** Edges to the same target would share a lane or channel. Today each overlapping edge takes its own 10-unit lane and each overlapping back edge its own 16-unit channel, so 3,000 loop-backs to one dispatcher are about 48,000 units wide. Improves flattened functions most and largely removes finding 6. Costs a substantial routing rewrite and new visual rules.
3. **Retained edge geometry with zoom-based detail.** Build meshes per band and detail level, and rebuild only on layout or style change. Makes panning cheap on huge graphs. Costs cache invalidation for hover, dimming and theme.

**Suggested order:** 1, 2 and 3 first (a few lines each), then 4, 5, 7 and 8.
