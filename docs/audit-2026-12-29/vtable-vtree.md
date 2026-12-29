# Audit of egui-vtable and egui-vtree

Audited checkout: `D:/GitHub/Rust_Projects/egui-custom-mods-vectre` at commit 216f582. I did not build, run or measure anything, and I edited nothing. `git status` is the same as before I started.

CONFIRMED means I traced the code path. It does not mean I reproduced it. Timings are quoted from the project's CHANGELOG.

**One slip:** a consumer search I launched scanned sibling repositories read-only for about two minutes on the busy machine. I stopped it.

Paths below are relative to that checkout: `vtable/` = `egui-vtable/src/`, `vtree/` = `egui-vtree/src/`.

## Findings, by importance

### 1. Rows without `key()` lose clicks while data is appended — high, CONFIRMED
- **Where:** `vtable/widget.rs:565`
- **Path:**
  - The row id is `id.with(("row", src_i, state.seen_version, state.index.generation()))`.
  - Every append bumps `generation`, even in the plain unsorted view (`vtable/index.rs:423-426`).
  - egui drops a pending click when its widget id disappears (`interaction.rs:118-122`).
- **Scenario:** a `Vec` log without `key()`, appended 20 times a second. Any append between press and release loses the row click, double-click or drag start. Cell buttons, checkboxes and `cell_ui` controls derive their ids from the same row id, so they break too. `StreamSource` is safe because it supplies keys.
- **Why the documented reason fails:** the README calls this "revision-sensitive click protection". Its own `rows_version` contract says a tail append never moves existing rows, and the tree deliberately keeps clicks across appends.
- **Fix:** small, no API break. Replace `generation()` with `view_epoch` and `shrink_epoch`, which already exist.
- **Proof:** press, push a row with the same version, release, expect `clicked`. Also check that truncate-then-append still cancels the click.

### 2. Tree with bounded retention rebuilds its whole flat view on every batch — high, CONFIRMED path
- **Where:** `vtree/arena.rs:1210-1243`, `vtree/state.rs:801-842`
- **Path:** at capacity, `detach_retention` calls `bump()`, which clears the edit journal. `apply_retention` then calls `invalidate_view()`, which drops the cache key. Either one alone forces a full rebuild.
- **Cost:** O(visible rows) per batch, plus sibling sorting if sorted. The CHANGELOG gives about 7 ms for a full 1M-row rebuild. The table handles the same first-in-first-out case incrementally.
- **Documented:** the CHANGELOG lists retention among the full-rebuild cases. It still matters because retention exists for streaming.
- **Fix:** medium, internal. Add a "removed roots" journal entry. `apply_retention` already filters the cached rows, so it could keep the cache valid.
- **Proof:** a `FlatStats` test at capacity, plus a 1M retention benchmark.

### 3. Tree falls back to a full rebuild when more than eight new parents arrive at once — medium, CONFIRMED
- **Where:** `vtree/state.rs:1443-1469`
- **Path:** the limit of 8 exists because each old parent needs a linear row search. New parents are counted too, although step 3 skips them (`pnode.birth > self.built_birth`, line 1571). Expansion changes on new nodes also count.
- **Scenario:** ten new "packet with fields" roots per frame rebuild the entire view.
- **Related:** `set_expandable(true)` on a new node also clears the journal (`arena.rs:1036-1044`), so one lazy node per batch does the same.
- **Fix:** small, internal. Do not count or search nodes born after the last build. Journal `set_expandable`.
- **Proof:** extend `flat_incremental_tests.rs` with 20 new roots with children and expect `full_rebuilds` unchanged.

### 4. Follow mode can swallow a normal wheel notch — medium, CONFIRMED path
- **Where:** `vtable/frame.rs:107` and `:181`, `vtable/widget.rs:190` and `:373`, `vtree/widget.rs:384`
- **Path:** the view counts as "at bottom" within 0.5 row. If rows arrived, the next frame snaps back to the end before applying the wheel.
- **Arithmetic:** egui spreads a 40 px notch over several frames, about 32% in the first frame at 60 Hz and 15% at 144 Hz.

| Refresh rate | First-frame movement | 20 px row, 10 px threshold |
|---|---|---|
| 60 Hz | 12.8 px | escapes |
| 144 Hz | 5.9 px | snaps back |

- **Scenario:** rows arrive every frame on a 144 Hz display, so a single notch never leaves the tail. Rows taller than about 25 px show it at 60 Hz, and slow trackpad scrolling at any rate.
- **Contradicts:** the README ("manual input wins") and MIGRATION.md:141.
- **Test gap:** both `follow_append_input.rs` tests use a 1-second frame and a 300 px wheel event, so smoothing never appears.
- **Fix:** small, no API break. Any upward user scroll releases follow until the user returns to the bottom.
- **Proof:** the same test at `dt = 1/144`, one 40 px notch, one append per frame.

### 5. Esc during a column resize or scrollbar drag causes a jump on release — medium, CONFIRMED
- **Where:** `vtable/pointer_gesture.rs:47-63`, used by `header_paint.rs:147` and `paint.rs` (`draw_scrollbar`)
- **Path:** on Esc, egui ends the drag, so live updates stop. The gesture stays stored with `active = true` and a frozen `last`. The release branch accepts `release.is_some()` without `dragged()` and applies all movement since Esc at once.
- **Scenario:** drag a column edge, press Esc, move 200 px away, release. The column jumps by 200 px. Shared code, so both crates are affected.
- **Fix:** small. Drop the gesture when it was active and is no longer dragged without a release. Ideally also restore the starting width.
- **Proof:** add an Esc step to `gesture_threshold.rs`. No current test covers it.

### 6. A table in an unfocused window cancels a drag from another window — medium, code path CONFIRMED, visible effect PLAUSIBLE
- **Where:** `vtable/dnd.rs:854-867`, called from `vtable/widget.rs:295` and `vtree/widget.rs:503`
- **Path:** `primary_hold` clears the shared drag payload when `!i.focused`. egui's `input()` is per window, but the payload is stored once for the whole context.
- **Scenario:** window A is focused and dragging. A streaming table with `drag_rows` repaints in detached window B and clears A's drag.
- **Fix:** small. Clear only when the payload's source is this widget, and otherwise just return `false`.
- **Proof:** a two-viewport test, then a manual check with a detached panel.

### 7. `StreamQueue` wakes the wrong window — medium, CONFIRMED path
- **Where:** `vtable/stream_queue.rs`, `send`
- **Path:** it calls `ctx.request_repaint()`, which targets the current viewport. On a producer thread with no pass running, that is the root window.
- **Scenario:** the table and its drain live in a deferred child window. The root repaints and the child does not. `scheduled` stays `true`, so later sends do not wake anyone until something else repaints the child.
- **Fix:** small, additive. Store a `ViewportId` (new constructor) and call `request_repaint_of`.
- **Proof:** send from a thread and check which viewport the repaint callback names.

### 8. Opening a lazy node under a filter marks it collapsed — medium, CONFIRMED
- **Where:** `vtree/widget.rs:1173-1188`
- **Path:** a lazy node without children shows as not expanded. Clicking the triangle or pressing → emits `load_requested` and also calls `toggle_filter_collapse`, which *adds* it to the collapsed set. When children arrive, the node stays closed and needs a second click.
- **Second bug, same function:** outside a filter, clicking to *collapse* an expanded lazy node that is still loading emits `load_requested` again. The check only excludes `Some(false)`, and a click passes `None`. A host may then load the children twice.
- **Fix:** small. Work out the target state first. Request a load only when opening, and never record a childless node as collapsed.
- **Proof:** extend `matching_lazy_filter_requests_load_without_mutating_expansion`, which stops before the children arrive.

### 9. Collapsing one node under a filter re-tests every node — medium, CONFIRMED complexity
- **Where:** `vtree/state.rs:1302-1312` and `:1625-1727`
- **Path:** the local-collapse counter is part of the cache key, so each click walks the whole tree and calls `matches()` on every unmatched node. The set of kept nodes cannot have changed.
- **Related:** the filtered cache and `matched_len` key on `arena.version()`, which expansion also bumps. The `matched_len` docs say expansion does not affect the count, yet it recounts.
- **Fix:** medium, internal. Cache the `keep` array under topology, data, filter and mask, and redo only the final walk.
- **Proof:** count `matches()` calls after one collapse and expect zero.

### 10. The table builds a child `Ui` for every visible cell, used or not — medium, CONFIRMED work, cost PLAUSIBLE
- **Where:** `vtable/widget.rs:700-710`
- **Path:** the child is created before `cell_ui` is asked, and the default answer is `false`. Each one clones a painter, allocates a `UiStack`, and registers its widget rectangle twice (creation and `Drop`).
- **Scenario:** 50 rows by 12 columns is 600 unused `Ui`s per frame. The same file avoids a per-row `Ui` for exactly this reason.
- **Fix:** small. Add `has_cell_ui(col)`. Defaulting it to `false` silently disables existing `cell_ui` implementations, but `cell_ui` is still in the unreleased CHANGELOG section, so now is the cheap time.
- **Proof:** frame time and allocations before and after on a 50 x 12 text table.

### 11. Every `rows_version` bump sorts from scratch — medium, PLAUSIBLE
- **Where:** `vtable/index.rs:553-581`
- **Path:** the index is reset to `0..n` and sorted, discarding the previous, usually almost correct, order. Editing one row per frame in a sorted 1M table costs O(n log n) comparisons each frame.
- **Fix:** small, internal. Start from the old order when the length and filter allow it, and use the run-adaptive stable `sort_by`. Ties break by index, so the result is identical.
- **Related, low:** truncating a sorted table also re-sorts (line 455), where a `retain` would do.
- **Proof:** count comparisons and time for 1M rows with 0, 1 and 1% changed.

### 12. Tree appends under a sort re-sort every expanded parent — medium, CONFIRMED
- **Where:** `vtree/state.rs:1465-1469`
- **Detail:** documented as a fallback and fixed in place by a test. The table merges the sorted tail instead.
- **Fix:** medium. Binary-insert the new children among their siblings.
- **Proof:** the existing test `append_under_internal_sort_rebuilds_but_expand_splices` with the expectation reversed.

### 13. Screen readers cannot follow the keyboard cursor or read most columns — medium, CONFIRMED absences
- **Where:** `vtable/paint.rs:1275-1339`, `vtable/header_paint.rs:58`
- **Missing:**
  - Focus stays on the table while arrows move, and no active descendant is set.
  - The row label contains only the first visible column, and plain text cells have no node.
  - Multi-select is not declared.
  - Headers are plain buttons without sort direction.
- **Fix:** small to medium, no API break. accesskit 0.25.2 has `set_active_descendant`, `set_multiselectable`, `set_sort_direction` and `Role::ColumnHeader`. Set the active descendant only when the cursor row is drawn.
- **Proof:** extend both `row_accessibility.rs` files, then try a real screen reader.

### 14. The crates have drifted apart — low, CONFIRMED
- `cell_ui` and `cell_enabled` exist only on `TableRow`, while the tree README claims "Feature parity".
- Duplicated logic that could be shared:
  - the tooltip-target block in both `widget.rs` files
  - the `note_drawn_len` body, inlined at `vtree/widget.rs:300-303`
  - most of the editor open, validate and finish flow
- **Fix:** medium. Adding the hooks is additive.

### 15. Small items — low, CONFIRMED
- **README on dragging:** it says dragging a million rows "allocates nothing per row". With keyed rows, `DragKeys::collect` (`vtable/widget.rs:948`) gathers every key.
- **README on sorting:** one passage says FIFO sorting uses full rebuilds, but the code and a later passage merge incrementally. The comment at `index.rs:413` is stale too.
- **Public enums:** `CellKind`, `StreamRefusal` and `TreeRetentionError` lack `#[non_exhaustive]`, so a new variant breaks consumers. Adding it is itself a breaking change. Do not add it to the config structs, because it would block `..Default::default()`.

## Checked and found sound
- **Scroll precision:** position is `f64`, and rows are drawn relative to an integer origin (`frame.rs:226`, `widget.rs:545`, tree `widget.rs:629`). Tens of millions of rows are fine.
- **Clicking inside the open cell editor:** the table briefly takes focus, but `TextEdit` takes it back in the same frame, so there is no false commit.
- **Selection:** the table stores intervals, and the tree uses a dense per-slot array.

## Coverage
- **Read completely:**
  - Table: README and all non-test source files.
  - Tree: README, `widget`, `prepared`, `editor`, `navigation`, `copy`, `flags`, `node_set`, `retention`, `lib`, `perf_1m`, `flat_incremental_tests`.
  - Shared core: `clipper`, `scroll`, `mask`, `nav`, `pointer`.
  - Tests: the table's `follow_append_input`, `gesture_threshold` and `row_accessibility`.
- **Read in part:** `vtree/arena.rs` (tail tests skipped), `vtree/state.rs` (a short gap in the rebuild docs), `selection.rs`, both CHANGELOGs, MIGRATION.md, table tests `lifecycle` and `basic`, tree tests `modernization`, `follow_append_input` and `row_accessibility`, and the egui and accesskit sources needed above.
- **Not read:** the other integration tests (names or searches only), `index_fifo_tests`, `paint_tests`, `row_metadata_tests`, `selection_tests`, examples, Cargo manifests, and core `tsv`, `sanitize`, `text` and `filter_bar`.

## Larger redesigns
1. **Change log for table rows** (`changed`, `inserted`, `removed` ranges instead of one version number).
   - Buys: sorted and filtered updates proportional to the change, and no full key remap.
   - Costs: a new optional source API and a large randomized test suite.
2. **Indexed flat view for the tree** (subtree sizes or a chunked list with node-to-row lookup).
   - Buys: fast lookup, expand, removal and sorted insert, replacing findings 2, 3 and 12 with one mechanism.
   - Costs: a rewrite of the cache, more memory per row, and `view_rows() -> &[ViewRow]` could no longer return a plain slice.
3. **One shared row and cell renderer** for both crates (cell hooks, editor, tooltip, accessibility).
   - Buys: parity by construction and one place for findings 10, 13 and 14.
   - Costs: a wide internal refactor. The traits must stay separate, as `hooks.rs` explains, so it needs an internal adapter.
