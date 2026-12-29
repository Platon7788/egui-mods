# Audit: egui-mods-core, egui-modal, egui-menu, egui-popup

I audited `D:/GitHub/Rust_Projects/egui-custom-mods-vectre` at commit 216f582 against the egui, epaint and egui-winit 0.38.1 sources. It was read-only: no cargo and no tests were run, and I changed nothing.

`CONFIRMED` means the code path was traced by reading, not reproduced. Every "proof" below is a test still to be written. Paths are relative to the checkout above.

## Findings, most important first

### 1. Esc does nothing in a modal while an `egui-popup` panel is open underneath
`egui-modal/src/lib.rs:509, 555-559` with `egui-popup/src/popup.rs:331-336`. **Medium, CONFIRMED.**

- **Scenario:** a details panel (`egui_popup::Popup`) is open and drawn before an `egui_modal::Modal`. The user presses Esc and neither closes, on every press.
- **Cause in the modal:** it refuses Esc if `ctx.any_popup_open()`. In egui (`context.rs:3547`) that is true for any non-tooltip popup registered this pass, in any layer. Every open panel registers itself that way.
- **Cause in the panel:** it refuses Esc because `is_above_modal_layer(area_layer)` is false.
- If the panel is drawn after the modal, the modal does get Esc, so behaviour depends on call order.
- **Documented rule with a hole:** the modal CHANGELOG says the first Esc must not close a modal "под открытым popup" (under an open popup). The code also applies this to popups below the modal.
- **Why tests miss it:** `escape_belongs_to_the_modal_above_the_popup` (`egui-popup/tests/popup.rs`) uses `egui::Modal`, not this crate's modal.
- **Fix (small to moderate, no API break):** yield Esc only to popups above the card.
  - egui's per-layer popup registry and `compare_order` are `pub(crate)`. The public pieces are `Areas::visible_layer_ids`, `visible_last_frame` and `Memory::is_above_modal_layer`.
  - A popup that first appears this pass must count as "above", or `m01_forced_popup_before_modal_owns_first_escape` (`egui-modal/src/tests.rs:1707`) will probably fail.
  - Other foreground areas, such as toasts, must not count as popups.
- **Proof:** the existing popup test scene with `egui_modal::Modal`, in both draw orders.

### 2. Drawing in two windows clears the text caches on every pass
`egui-mods-core/src/glyphs.rs:43`. **Medium, CONFIRMED mechanism; cost not measured.**

- **Scenario:** two viewports show hex, listing or graph widgets with the same font, and both repaint (animation, or an immediate child viewport).
- **Cause:** `atlas_probe` stores its last probe under `Id::unique((MEMO_SALT, font))`, shared by all viewports, and compares it with `Arc::ptr_eq`. epaint 0.38.1 keeps a separate layout cache per viewport (`text/fonts.rs:87`), so the two windows always hold different `Arc`s.
- **Effect:** the generation changes on each alternation. These callers then drop their caches:
  - `egui-hex/src/glyphs.rs:134`
  - `egui-listing/src/widget.rs:344`
  - `egui-graph/src/widget.rs:102`
- None of those three paths requests a repaint, so this is wasted layout work, not an endless repaint loop.
- **Fix:** add `ctx.viewport_id()` to the id. One line, no API break.
- **Proof:** alternate two viewports and assert that each one's value stays constant. Measure layouts per frame before and after.

### 3. Function-key shortcuts are dead while a text field has focus
`egui-mods-core/src/shortcut.rs:102`. **Medium, CONFIRMED.** Affects egui-menu, egui-nav and egui-radial.

- **Scenario:** with the cursor in any `TextEdit`, F5 (Refresh) or F1 (Help) from the menu does nothing.
- **Cause:** `if typing && (sc.modifiers.is_none() || text_edit_owns(sc.logical_key)) { continue; }`.
- **This is documented and tested.** The stated reason is that the item would take input, undo or selection from the field. That does not hold for function keys, which insert no text.
- **The same rule is also:**
  - **too strict:** keys such as Enter, Tab and C are blocked with any modifiers, so Ctrl+Enter and Ctrl+Shift+C never fire while typing;
  - **too loose:** a Shift-only shortcut on a printable key outside the list (Shift+S) fires while typing.
- **Fix (small, no signature change, but a behaviour change):** allow function keys, block printable keys with no modifier or only Shift, and match field-owned keys by exact chord.
- **Risk to check:** find bars use F3 themselves (`egui-hex/src/popups.rs:422`), so an application-wide F3 could take it first.
- **Proof:** change the F5 assertions in the core test `text_edit_blocks_bare_and_owned_keys` and in `egui-menu/tests/bar.rs:505`. Add Ctrl+Enter and Shift+S cases.

### 4. Closing a dialog does not return keyboard focus
`egui-modal/src/lib.rs:885-898, 1334-1346`. **Medium (accessibility), CONFIRMED.**

- **Scenario:** a keyboard user opens a dialog from a button or field and closes it. Nothing has focus, so they must Tab from the start.
- **Cause:** `trap_focus` surrenders the outside widget's focus, and `ModalState` has no field for the previous focus. egui-menu does restore focus (`prev_focus`).
- **Fix (small to moderate, additive):** remember focus on opening. On close, restore it only if focus is empty or still inside the card. For stacked modals, the lower card must get its own focus back.
- **Proof:** open from a focused button, press Esc, assert focus is on that button. Repeat with two modals.

### 5. Font zoom depends on frame rate and can ignore the wheel
`egui-mods-core/src/text.rs:158-164`. **Medium/low, CONFIRMED by arithmetic.**

- **Cause:** egui spreads one wheel notch over several frames. This function rounds to 0.5 px on every frame, and hex and listing store the rounded value, so small steps are lost.
- **One Ctrl+wheel notch at 13 px (exact result about 15.9 px):**

| Case | Result |
|---|---|
| 60 Hz | about 15.5 px |
| 240 Hz, host sets `predicted_dt` to about 1/240 (`egui-host/src/host.rs:1130` sets it from its frame pacer) | first step is 13.24, rounds back to 13.0, **no zoom at all** |
| 240 Hz, default `predicted_dt` of 1/60 | about 14 px, then stalls |

- Slow pinch gestures are lost the same way.
- **Fix (small to moderate):** the 0.5 px step is deliberate, to avoid drift and extra layouts. Keep it for the displayed size, but accumulate the unrounded size in widget state. This needs a new helper and two callers changed; the old function can stay.
- **Proof:** split the same total zoom into 1, 6 and 24 frames and expect the same size.

### 6. `Modal::close` can be lost, or hit a later opening, across windows
`egui-modal/src/lib.rs:244-251, 451-456`. **Medium/low, CONFIRMED.**

- **Scenario:** code running in window A closes a modal shown in window B.
- **Cause:** the request stores window A's `cumulative_frame_nr()`, and `show` checks `f + 1 >= now` with window B's counter. These counters are per viewport.
- **Effect:** if A's counter is lower, the request is dropped. If it is higher, an old request can close a later opening. `request_repaint()` also wakes only the current viewport.
- **Fix (small, no API break):** use a request marker that does not depend on viewport counters, and repaint the viewport that shows the modal.
- **Proof:** a two-viewport test with different frame counts.

### 7. Submenus are identified by position
`egui-menu/src/bar.rs:544-560`, and the "…" menu at 355-376. **Low/medium, CONFIRMED.**

- **Scenario:** a submenu is open and the application inserts an item above it, or a resize changes which menus are hidden under "…". The open submenu closes or a different one opens, and keyboard focus moves.
- **Cause:** `SubMenuButton` takes its id from `ui.next_auto_id()`, and an explicit `Menu::id` is ignored for submenus. Top-level menus already use label-based ids for this reason.
- **Fix (small, no API break):** wrap each entry in an id scope made from the explicit id, or the label plus a repeat number.
- **Proof:** a submenu version of `open_menu_stays_the_same_when_a_menu_is_inserted_before_it`.

### 8. Tall menus are cut off
`egui-menu/src/bar.rs` (`entries_ui`). **Low/medium, CONFIRMED that there is no scrolling.**

- **Scenario:** a menu with more entries than fit in a small window (recent files, for example). The lower entries cannot be seen or clicked. egui's own menus do not scroll either.
- **Fix (moderate):** a vertical `ScrollArea` limited to the available height. Check submenu hover and arrow keys inside it.
- **Proof:** 60 items in a 300 px window, with the last one reachable by wheel and keyboard.

### 9. Esc closes a popup panel while the user is typing in it
`egui-popup/src/popup.rs:331-336`. **Low/medium, CONFIRMED.**

- **Scenario:** a panel contains the shared `filter_bar`, whose documentation says Esc clears the text. Esc closes the whole panel instead, because it is consumed before the content is drawn. egui-modal protects typing by default.
- **Fix (small):** add an `esc_when_typing` option like the modal's. Adding it is not a break; changing the default is a behaviour change.
- **Proof:** Esc with focus in the field clears or leaves the field, and a second Esc closes the panel.

### 10. Low-severity items
All **CONFIRMED**. None breaks public API.

- **Popup stacking across windows** (`egui-popup/src/popup.rs:457-495`): the open-panel list has one global key but compares per-viewport pass numbers. With panels open in two windows, Esc can close a lower panel first. One-line fix: add the viewport id to the key.
- **Ctrl+V shortcut with an image on the clipboard** (`shortcut.rs:43-73`): egui-winit sends `Event::PasteImage`, but only `Event::Paste` is matched. Match both. With an empty clipboard egui-winit sends nothing, which cannot be fixed here.
- **Shift range after rows are evicted** (`selection.rs:296-299`):
  - With an empty selection, `retain_prefix_shift` drops the anchor even if that row survives. In a streaming `egui-vtable`, deselecting the only row and then using Shift+arrow after an eviction selects one row instead of a range (`egui-vtable/src/navigation.rs:16`).
  - Shift the anchor instead of clearing it. The reference model in the same file (lines 710-713) has the same branch and must change too.
- **Filter clear button** (`filter_bar.rs:166-181`): it accepts keyboard focus but shows no focus state.
- **Wrong README statement** (`egui-mods-core/README.md:35-37`): it says egui-winit turns both Ctrl+C and Ctrl+Shift+C into `Event::Copy`. Only Ctrl+C is converted (`is_copy_command` requires `command_only()`). The comment in `input.rs` is correct.

## Checked, no problem found

- **Modal stacking:** only the top modal takes keys and dims the screen; tested.
- **Focus trap:** Tab and arrows cannot reach widgets under the modal.
- **Outside click:** off by default, and clicks on the card do not reach the backdrop; both tested.
- **Tall modal content:** the body scrolls and the footer stays visible; tested.
- **Small windows:** the card has a 120 x 64 minimum, so it overflows only in windows under about 152 x 96. I saw no test for this and don't consider it worth fixing.
- **Menu rebuild cost:** each frame does a few short allocations and cached label layouts, and drop-down contents are built only when open. I would not optimise this without a profile.
- **Skins:** they reach drop-downs and submenus; tested.
- **AltGr on Windows:** it does not trigger Ctrl shortcuts.
- **Core helpers:** no bugs found in the non-test code of `history`, `ring`, `tsv`, `sanitize`, `bookmarks`, `mask`, `pointer` and `fmt`.

**Not verified:** submenu placement near screen edges. It is left to egui's popup alignment, and I found no test for it here.

**Possible precision limit (PLAUSIBLE):** `visible_rows` takes `f32` pixels, which lose whole-pixel precision past about 840,000 rows at 20 px. I did not check the callers; test with a million-row source.

## Duplicates and unused helpers

- **Colour interpolation** exists in `egui-hex/src/theme.rs:223` and `egui-tabs/src/paint.rs:68`. They differ (unmultiplied versus premultiplied), so merging could change translucent colours. Core's `mix_toward` keeps the first colour's alpha and is not a direct replacement.
- **Hex digits:** `egui-hex/src/glyphs.rs:234` overlaps core's `push_hex_byte`. Minor.
- **Leave alone:** the ellipsis code in egui-nav (highlighted ranges) and egui-radial (multi-row, centred) does more than core's `elided_job`.
- **No in-repo user outside core:** `take_copy_request_with`, `best_ink_on` and `OverlaySkin::install`. The first was added on request and the last is a documented hook for host applications, so I would not remove either.

## Coverage

- **Read completely:** `egui-menu/src`, `egui-popup/src`, `egui-modal/src/lib.rs` and `theme.rs`; core `chrome`, `clipper`, `filter_bar`, `fmt`, `glyphs`, `lib`, `mask`, `nav`, `paint`, `pointer`, `sanitize`, `scroll`, `shortcut`, `text`; the four READMEs; the menu and popup CHANGELOGs.
- **Read in part:**
  - core `selection`, `history`, `ring`, `tsv`, `input`, `bookmarks`, `color`, `overlay`: all non-test code, but not all test modules
  - core and modal CHANGELOGs: excerpts and keyword search
  - `egui-modal/src/tests.rs`, `egui-popup/tests/popup.rs`, `egui-menu/tests/bar.rs`: selected tests plus names
  - `egui-modal/src/tests/chrome.rs` and `focus.rs`: names only
  - sister crates: only the lines that call core or came up in searches
- **Not read:** `egui-mods-core/tests`, examples, Cargo.toml files.

## Larger redesigns to consider

1. **One shared overlay stack in core, per viewport,** where modals, popups and menus register their layer, Esc rule and previous focus.
   - **Buys:** fixes 1, 4, 9 and the popup stacking item with one rule, independent of draw order.
   - **Costs:** changes three crates, and plain egui popups still need a bridge because their registry is private.
2. **An explicit typing policy per shortcut** (`Always`, `NotWhileTyping`, `Auto`) instead of a fixed key list.
   - **Buys:** settles finding 3 and lets applications decide cases like F3.
   - **Costs:** new API in core, menu, nav and radial.
3. **Build the menu bar's top level on egui 0.38's `MenuBar` and `MenuButton`,** keeping only the data model, overflow, Alt/F10 and shortcuts.
   - **Buys:** less custom hover and keyboard code to maintain.
   - **Costs:** risk to stable ids, "pointer must move" hover switching and focus restoration, all of which have tests today. I would do this last, if at all.
