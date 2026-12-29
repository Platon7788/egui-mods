# Audit: `egui-tabs` and `egui-window`

Repository `egui-custom-mods-vectre`, commit 216f582. I only read code: nothing was built, run or changed. "CONFIRMED" means I traced the path through the source, not that I reproduced it. The advisor review timed out, so nobody has cross-checked these findings.

## Summary
- The reported stray diagonal at the start of the strip **can still happen**, but only while a tab is being dragged (finding 3). The static case is fixed and tested.
- The most visible defect is finding 1: a newly added and activated tab stays off-screen when the strip already overflows. `prof-viewer` and docking both hit this path.
- Two of the new pieces have a bug or a gap: Shift+F10 (finding 5) and auto-height lifting (finding 6). `fit_restored` also has a bug that comes from the per-axis resize change in 4f4b68f (finding 4).

## Findings, by importance

### 1. A new active tab stays hidden in an overflowing strip: high, CONFIRMED
`egui-tabs/src/widget.rs:909-920`, `1500-1506`, `1525-1535`

**Scenario:** the strip already overflows and the app calls `let id = tabs.add(..); tabs.set_active(id);`. `animate_open` is on by default.
- On the first frame the new tab has `anim = 0`, so `total_regular` leaves out its width.
- `pending_scroll.take()` uses up the request. It computes the right target from the natural `e.f.width`, but the next line cuts it down: `self.scroll_target = self.scroll_target.clamp(0.0, max_scroll)`.
- `max_scroll` then grows with the animation, but nothing asks for the scroll again.
- The viewport ends exactly at the new tab's left edge, so `build_hits` skips the tab and it is not drawn at all.

**Callers:** `prof-viewer/src/main.rs:1365` and `:1469`, `egui-docking/src/ops.rs:365-367`.

**Fix:** keep `pending_scroll` until the target tab reaches `anim >= 1`, or compute the limit from final widths. About 5 lines, no API change.

**Test:** 10 tabs in 300 px, show, add and `set_active`, settle, then assert that the title is inside the region. `set_active_scrolls_hidden_tab_into_view` only covers tabs that already exist.

### 2. Auto-scroll during a drag pulls the tab away from the cursor, then hides it: high where reordering is on, CONFIRMED
`widget.rs:887-907`, `1038-1044`, `1625-1645`, `1562-1569`

**Scenario:** drag the first tab to the right edge and hold it there.
- The offset is `position.x - drag.origin_x` in screen coordinates, while the base is `region.left() + de.f.x - self.scroll`. As the scroll grows, the tab moves left, away from the cursor.
- The insertion slot does not advance either. `scroll` cancels out of the comparison `c < center`, until the tab is clamped at the left edge of the region.
- Once the tab's original place leaves the region, `build_hits` skips it, so the dragged tab is no longer painted.
- On release it lands near the left edge of the strip, not under the cursor.

Reordering is on in `prof-viewer` and in docking. The README promises that "the dragged tab follows the cursor".

**Fix:** store the grab point in content coordinates (add the scroll at press) and always create a hit row for the dragged tab. About 15 lines, no API change.

**Test:** 20 tabs, hold at the right edge until the scroll ends, then check the painted position and the final order. Current auto-scroll tests cover the left limit, cancellation and release, not the tab's position.

### 3. Stray diagonal at the start of the strip: medium, CONFIRMED
`widget.rs:2263`: `seam: i > 0 && self.hits[i - 1].pinned == h.pinned`

- **At rest it is correct.** The first visible tab has `i == 0`, and `seam_line_is_drawn_per_inactive_tab_only_when_set` checks this.
- **During a drag it is wrong.** The check uses storage order, not the position on screen. Drag the first tab to the right: the second one slides to the start, still has `i == 1`, and draws the 1 px seam with nothing on its left. The tab to the right of the gap also gets a seam against empty strip.

The default theme has the seam enabled. The tab shadow is not a second source: its diagonal falls inside the tab.

**Fix:** find the left neighbour among non-dragged tabs, and draw no seam at the open slot or on the dragged tab. About 10 lines.

**Test:** the existing seam test with the first tab held to the right, expecting no seam at the start of the strip.

### 4. `fit_restored`: resizing one edge makes the window jump: medium (opt-in feature), CONFIRMED
`egui-window/src/show.rs:670-684`

**Scenario:** using the numbers from the existing tests, an 800×600 area with a restored window at (700, 500), size 300×200. It is drawn fitted at (496, 396). The user drags the right edge.
- Only the X axis is saved (`if fx.moved || fx.resized_axes[axis]`), but the fit marker is removed completely.
- The stored Y is still 500. After release the window jumps down by 104 px and hangs off the bottom.
- Edge handles only sense drags, and egui starts those on press, so a plain click on an edge is enough.

**Fix:** while the fit is active, save both position axes from `draw.pos`. Leave the size as it is now. One condition, no API change.

**Test:** restore, drag the right edge, release, add one idle frame, and assert that `rect.top()` is unchanged. The current test only moves the window.

### 5. Shift+F10 / Menu key does nothing if the active tab is scrolled out: medium, CONFIRMED (new code)
`widget.rs:1071`

The condition needs `self.hits.iter().find(|h| h.id == id ...)`, but `build_hits` leaves out tabs that are fully outside the region. The fallback marked "Вкладка прокручена за край — у начала ленты" (line 1082) is therefore unreachable in that case. The key is not consumed either, so the app may react to it.

The focus ring has the same gap: it is drawn only on a visible active tab, so a focused strip can show no focus.

**Fix:** use `region` as the anchor when there is no hit row, and scroll the active tab into view when the strip gains focus. About 8 lines.

**Test:** focus the strip, scroll the active tab away with the wheel, press the Menu key.

### 6. Auto-height: a window that opens past the bottom is only partly lifted: medium, CONFIRMED (new code)
`show.rs:699-705`, `state.rs:118-140`

The lift is limited to the growth since the previous height. On first show that "previous" height is `default_size`, which means nothing here. With a 600 px screen, position y = 400 and the default height of 360:

| Real height | Lift | Left below the edge |
|---|---|---|
| 300 | 0 px | 104 px |
| 380 | 20 px | 164 px |

Related gaps, also from reading:
- Narrowing the window re-wraps its text and makes it taller, but that frame counts as a user change, so there is no lift.
- Maximise and restore can shift a window that the user had deliberately placed partly off-screen.
- When content grows, the lift is applied one frame late.

**Fix:** on the first measured show, fit the window fully inside the area. Skip the lift on the frame that restores from maximised. About 15 lines.

**Test:** first show near the bottom with content both smaller and larger than `default_size`. The current helper uses a default height of 80, which hides the problem.

### 7. Escape during a window drag also closes the window: medium with `close_on_escape`, CONFIRMED
`gesture.rs:151-158`, `show.rs:652-654`

egui stops a drag on Escape (`egui/src/interaction.rs:137`), and the crate reports `drag_cancelled`. The same key press then passes `escape_requested`, which does not look at the gesture, so the window closes.

**Fix:** if a gesture was cancelled in this frame, consume Escape and do not close. About 4 lines.

**Test:** press, move, Escape, and assert `still_open`.

### 8. Pinned tabs that do not fit are unreachable by mouse: medium, CONFIRMED
`widget.rs:750-764`

`overflow` only looks at `total_regular`. If all tabs are pinned and wider than the strip, there is no `▾` button and no scrolling. If regular tabs exist too, the buttons are drawn over the pinned ones. About 20 pinned tabs (51 px each by default) need 1,020 px, so a narrow dock group can hit this.

**Fix:** include `pinned_total` in the overflow test and reserve space for the button. About 10 lines. Scrolling the pinned group would be a larger change.

### 9. Touch: tapping an invisible close button closes the tab: medium on touch, CONFIRMED
`widget.rs:954-960`

By default the cross is hidden on inactive tabs, but its hit zone still works. A mouse always hovers first; a finger does not. A tap near the right end of an inactive tab closes it instead of activating it.

**Fix:** for touch input, accept the close zone only if the cross was visible before the press. About 8 lines.

Also, a finger cannot scroll the strip, because scrolling only comes from the wheel, buttons and drag auto-scroll.

### 10. Screen readers do not hear which tab is current in a focused strip: medium, CONFIRMED
`widget.rs:717-719`

Focus is on the `TabList` node. It has no name and no `active_descendant`, so ← / → change the tab without moving the accessible focus. Tabs scrolled out of view have no nodes, and position and count are not reported. AccessKit 0.25.2 has `set_active_descendant`, `set_size_of_set` and `set_position_in_set`.

**Fix:** about 10 lines plus a label field in the config. A new public field breaks struct literals written without `..Default`.

### 11. Cost with hundreds of tabs: low to medium, CONFIRMED in code, not measured
- **Overflow menu while open** (`widget.rs:1222-1239`): each id is looked up again with a linear search, so 500 tabs cost up to 250,000 comparisons per frame, plus a widget for every tab. `visual_entries()` already exists and removes the search. `ScrollArea::show_rows` would limit the rows.
- **Every frame, all tabs** (`:1432`, `:1498`): `badge()` (usually a `String` allocation), a content hash, and an egui animation call even for tabs that finished animating. A "settled" flag removes the last one.
- **Slow memory growth** (`:1664`): every drag uses new animation ids (`drag_gen`), and egui's `AnimationManager` has no per-id cleanup. Tab ids are never reused either.

Text layout is fine: titles are measured only when their content changes, and only visible tabs are painted.

### 12. Smaller items: low, CONFIRMED
- **Closing animation** (`widget.rs:1937-1962`, `:1875`): the successor may itself be closing, which gives `Activated(B)` followed by `Closed(B)`. Ctrl+Tab can also pick a closing tab. Only with `animate_close`.
- **Segmented strip with dragging** (`:1630`): uses the raw `overlap_px` instead of the sanitised `g.overlap`, which is 0. Neighbours slide 6 px short with the preset, or 11 px short with the default config.
- **Narrowing the strip** can push the active tab out of view, because nothing scrolls back to it.
- **Keyboard menu:** after choosing an item with Enter, focus is lost. Only Escape returns it to the strip.
- **`menu_focus::enter`** sets `anchor_widget` only on the opening passes, so the menu's accessibility parent changes right after opening. The rest of the module holds up, including menus with no enabled items.
- **Clicking a resize edge** on a small screen saves the clipped size for that axis.
- **Dead code:** `ResizeInput` and everything computed for it (`resize.rs:130-199`); the caller ignores the result.
- **Outdated text:** `egui-window/README.md:4` and several comments still say egui 0.37.

## Checked, no problem found
- **Fractional DPI:** tab shapes snap to physical pixels, and I found no rounding defect in the window code.
- **Windows:** z-order, modal blocking, per-viewport state, NaN handling and the pop-up versus Escape order.
- **egui overlap:** `menu_focus` is still needed; I found no keyboard opening of context menus in egui 0.38.1.
- **Idle repaints:** the only continuous ones I found are documented (pulsing status dots at 30 Hz, preview modes).

## Coverage
- **Read completely:** in tabs, `widget.rs`, `paint.rs`, `menu_focus.rs`, `preview_impl.rs`, `t02_contracts.rs`; in window, `show.rs`, `state.rs`, `gesture.rs`, `geom.rs`, `header.rs`, `paint.rs`, `resize.rs`, `snap.rs`, `lib.rs`.
- **Read in part:** tabs `geom.rs`, `layout.rs`, `response.rs`, `types.rs`; window `theme.rs`; both READMEs and CHANGELOGs; the tests of both crates (all names, bodies only where relevant); the call sites in docking and `prof-viewer`; the egui sources for areas, pop-ups, menus, focus, interaction and animation.
- **Not read:** tabs `theme.rs` and `preview.rs`, the examples, and the `egui-mods-core` helpers.

## Larger redesigns to consider
1. **One layout model for tabs in content coordinates**, with a visual order that includes the drag slot. It would fix 1, 2 and 3 at the root and help docking. Cost: rewriting layout, hits and drag inside `widget.rs`; the public API can stay.
2. **Separate "requested" from "placed" window geometry**, with one placement function covering clamp, fit, lift and maximise. It replaces the separate fit and lift markers behind 4 and 6. Cost: moderate, and the saved state format can stay.
3. **Real focus on individual tabs** instead of one focus for the strip. It gives screen readers and keyboard users standard behaviour. Cost: `strip_id()` and docking's shortcut ownership depend on the current model, so this would probably break the API. The `active_descendant` fix in 10 gives most of the benefit for much less.
