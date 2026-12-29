# egui-mods-core

Foundation shared by the widget crates of this workspace (`egui-vtable`,
`egui-vtree`, `egui-listing`, `egui-graph`, `egui-hex`, `egui-tabs`,
`egui-modal`, `egui-window`, `egui-docking`, `egui-toast`, `code-editor`,
`egui-prof`, `egui-host`, and `egui-theme-kit` for its `chrome` feature).

Contains only what has proven necessary in at least two consumers — no
premature abstractions. The crate uses `#![deny(unsafe_code)]`; justified local
exceptions must follow the workspace safety policy in `../AGENTS.md`.

## What's inside

### `input::filter_button_activation(&egui::Ui, &mut egui::Response)`

Filters only keyboard fake-clicks: a fresh, unmodified Enter/Space requires
native focus; an independent AccessKit Click remains valid. Repeats and
modified chords do not activate the button. Pointer clicks, logical focus
and input events remain unchanged. Without a fake-click flag, it does not
read input. Callers can enforce a stricter native-focus policy separately.

### `input::take_copy_request(&egui::Ui) -> bool`

Consumes native semantic `Event::Copy` (including menu requests without a
key event) and the Ctrl/Command+C fallback as one command. It also consumes
the fallback when both forms arrive together, preserving AltGr+C, ordinary C,
key releases and unrelated events. Call it only after permission, focus,
selection and active-editor ownership checks; a denied consumer should not
call it. The first eligible consumer owns the request. A second call cannot
repeat the same copy. Consumption uses one exact event scan without scratch
allocation or event cloning.

### `input::take_copy_request_with(&egui::Ui) -> Option<Modifiers>`

Same consumption as `take_copy_request`, but returns the command's modifiers
so a host can tell Ctrl+C from Ctrl+Shift+C. egui-winit turns Ctrl+C into a bare
`Event::Copy` without a key event (Ctrl+Shift+C stays a key event), so `Event::Copy` reports the modifiers held
right now (`InputState::modifiers`; a menu Copy with no keys held gives
`Modifiers::NONE`). A key chord gives its own modifiers, several commands merge
(`shift` wins). `take_copy_request` is `take_copy_request_with(ui).is_some()`.

### `input::consume_key_exact` / `input::consume_digit_exact`

`consume_key_exact(&mut InputState, modifiers, key) -> bool` consumes presses
whose modifiers match **exactly** (`Ctrl+Alt+1` is not `Ctrl+1`, unlike
`InputState::consume_key`); presses with other modifiers stay for neighbouring
widgets. The `Event::Text` right after the press (egui-winit sends `"1"` for
Alt+1, `"¡"` for Option+1) is consumed too. `consume_digit_exact` also matches
the **physical** key, so modifier+digit shortcuts work on AZERTY/QWERTZ.

### `filter_bar` — table/tree filter field

`filter_bar(ui, &mut text, FilterBarOptions::new(hint, shown, total)) →
Response`: vector magnifier, hint text, "N из M" inside the field while a
filter is set or rows are hidden, a clear button. Labels are not baked in:
`FilterBarLabels::RU` (default), `FilterBarLabels::EN` or your own
`count: fn(shown, total) -> String`. The field only edits the string; the
table/tree does the filtering. The cursor ends after the whole bar even in horizontal layouts; two bars in one `Ui` do not share ids; Esc clears the text (an empty field just loses focus); on narrow widths the count is hidden first, then the edit shrinks without overlapping the clear button; the count is exposed to screen readers as the bar's label, the clear button as a labeled button. Text and hint are vertically centered like the count and the clear button at any `interact_size.y`. `count: FilterCount` picks when the count is shown: `WhenFiltered` (default), `Always` (also for an empty filter with `shown == total`) or `Never`; it replaces the old free function `count_visible` (now `FilterCount::is_visible`). `char_limit: Some(n)` caps the string at `n` Unicode scalars like `TextEdit::char_limit` (typing and paste are cut at a char boundary). `width: Some(w)` fixes the field width (`None`, the default, takes the available width); `id_salt: Some(id)` gives the field a stable id (`None` derives it from the position). Nothing requests a repaint on its own. With `egui-vtable`, pass `state.visible_len()` as `shown`: the table requests one extra frame when that number changes, so the count catches up without host code.

### `visible_rows(scroll_y, viewport_h, row_h, total) → VisibleRange`

Virtual-row clipper. Turns a scroll offset + viewport height + fixed row
height into a half-open `[first, last)` index range you should render.
Guarantees `first <= last <= total`. Empty data, nonfinite/nonpositive row
or viewport heights return an empty range. NaN, negative infinity and
negative scroll offsets mean the beginning; positive infinity means the
end when the dimensions are valid. Huge finite values saturate to the data
bounds without reversing the range.

### `MultiSelection`

Multi-row selection over `usize` indices, stored as ordered disjoint
intervals — Shift+click or "select all" over a million rows costs O(1)
memory, `len()` is O(1), per-frame `retain_below(total)` is O(log k).
Iteration is ascending. Anchor tracked separately so Shift-drag has a stable
starting point independent of the current selection contents. `generation()`
tracks content changes; the `replace*` methods always advance it.

```rust
let mut s = MultiSelection::new();
s.single(3);            // click
s.range_to(7);          // Shift+click → {3, 4, 5, 6, 7}
s.toggle(1);            // Ctrl+click → adds/removes
s.replace_range(0..n);  // select all, O(1)
```

`replace_ranges` replaces the selection with the union of arbitrary half-open
ranges in O(k log k) time and O(k) memory, without enumerating their indices.
It preserves a valid anchor, otherwise uses the first selected index. Like
`replace`, it always advances the generation; its boolean result reports an
actual change of selected indices.

After the data store drops rows, keep indices glued to their data:
`retain_below(total)` after the tail shrinks, `retain_prefix_shift(count)` after a
FIFO eviction of `count` leading rows (one batch over the compressed
intervals, including large Ctrl+A selections).

### `Selection` enum

`None` / `Single` / `Multi`.

### `RingBuffer<T>`

Fixed-capacity FIFO ring for streaming tables (logs, ticks, packets). One
allocation in `new`, which clamps the capacity to
`[1, MAX_RING_CAPACITY]` (10 000 000); `push` is O(1) and never allocates, returning `true`
when the oldest element was evicted. `get` / `get_mut` / `iter` / `iter_mut`
by logical index (0 = oldest), `remove`, stable `sort_by` (temporary buffer)
and allocation-free `sort_unstable_by`. Built on a pre-sized `VecDeque`, no
`unsafe`; a panicking `Drop` of an element never causes a double drop.

### `NavigationHistory<A>` / `Anchor`

Back/forward navigation stack (Alt+← / Alt+→), generic over the anchor type
`A` (`push` needs `A: PartialEq` to drop consecutive duplicates; there is no
default parameter). `Anchor` is keyed by **address**, not row index, plus the
row offset inside the viewport — `NavigationHistory<Anchor>` is the
address-based history used by `egui-hex` / `egui-listing`; `egui-prof` stores
time windows. Both stacks are
capped; `peek_back` / `peek_forward` look without moving.
Every `push` starts a new branch and clears redo, including a duplicate
back-stack entry that is otherwise deduplicated.
`set_capacity` changes the limit in each direction (`0` becomes `1`). Shrinking
keeps the nearest back and forward destinations in their original order;
growing preserves the stored history without restoring discarded anchors.
`set_total_capacity(Some(n))` caps both directions together instead (off by
default; the farthest points of the longer side go first).
`retain(|a| …)` drops points from both directions — for example those of a
closed tab. `iter()` walks every point in visiting order, `iter_back()` /
`iter_forward()` start from the nearest one.
`back_resolved` / `forward_resolved` step to the nearest point that still
resolves. Skipped points move to the other side, so they come back when their
address does; when nothing resolves the history is left unchanged.

### `scroll` — wheel hand-off and autoscroll

`wheel_leftover` / `wheel_rest` compute how much of the wheel delta a virtual
list leaves to an outer `ScrollArea` (nothing inside its range, the unscrolled
rest at an edge); `leave_wheel_y` / `leave_wheel_x` store it back.
`autoscroll_rows(ui, rows_per_sec)` is the drag-autoscroll step for this frame:
time-based, so the speed does not depend on the frame rate.

### `Bookmarks` / `BookmarkEntry`

Address-ordered bookmarks with optional unique quick slots `0–9` and cyclic
`next_after(addr)`.
`indexed_addresses()` shares an immutable sorted `Arc<[u64]>` snapshot:
O(N) construction after a key change, O(1) sharing on subsequent requests.
Slot and value changes keep the index; read current entries through `get`.
Previously returned snapshots remain unchanged after store mutation.

### `tsv` — bounded atomic copy

Tab-separated, newline-terminated text ready for the clipboard; tabs, newlines
and carriage returns inside cells are collapsed to spaces so Excel/Numbers keep
column alignment. For large table/tree selections:

- `CopyLimits { max_rows, max_bytes, max_cells, max_scan_rows }` — budget
  (defaults 100 000 rows, 8 MiB, 1 000 000 cells, 1 000 000 scanned rows; `0`
  forbids the resource).
- `BoundedTsv::new(limits)` — `scan_row()` per inspected view row,
  `push_row(columns, indent, |col, buf| ..)` per copied row; after the first
  overrun no callback runs again. `finish()` returns only a complete text
  (otherwise `CopyRejection { reason: CopyLimitKind, limit, required_at_least }`);
  `finish_partial()` returns the prefix up to the last full row.
- `CopyOverflow::Refuse` (default: clipboard unchanged) or `Truncate` (prefix
  copied, reported as `CopyTruncated { copied, total, reason }`; `total` is
  `None` when the scan budget stopped the copy).
- `publish(ui, writer, run, overflow, total)` — the shared ending for tables
  and trees: runs `run`, then copies to the clipboard or rejects.
- `bounded_count(flags, limit)` — counts `true` flags inspecting at most
  `limit` items; `None` when the budget ran out.

### `nav` — keyboard navigation over a row list

Works on positions in **display order** (`0..n`); cursor storage and selection
stay with the widget.

- `NAV_KEYS` — ↑ ↓ PgUp PgDn Home End.
- `nav_target(input, current, n, page_rows) -> Option<usize>` — target after
  this frame's keys (`None` cursor: the first key goes to row 0); `None` when
  no navigation key was pressed or there are no rows; the result is always `< n`.
- `ensure_visible(&mut scroll_row, disp, page_rows, max_scroll_row)` — scrolls
  the minimum needed to show row `disp`.
- `PositionCache<K>` / `cached_position(cache, key, generation, still_there,
  find)` — remembers the cursor's display position so the O(n) lookup under
  sorting runs only when the key or view generation changes.
- `first_editable_column(vis_cols, editable)` — first column eligible for F2
  editing.

### `pointer` — first button release of the frame

`first_release(input)` / `first_release_in(events)` return the button and
position of the **first** `PointerButton { pressed: false }` event; its
position is authoritative even if hover moves later in the same frame.
`PrimaryRelease::of(input)` splits it into `primary: Option<Pos2>` and
`other: bool` (another button released first cancels the primary gesture).
Shared by drag-and-drop, column resizing and drop targets.

### `mask` — external row masks

`same_mask(a, b)` compares `Option<&Arc<[bool]>>` by pointer.
`MaskIdentity::new(&mask)` holds the `Arc` inside a staleness stamp, so the
address cannot be reused by another mask (no ABA); equality is `Arc::ptr_eq`.

### `color` — WCAG contrast and color mixing

- Contrast: `relative_luminance`, `contrast_ratio`, `best_ink(bg, candidates)`,
  `best_ink_on(bgs, candidates)` (best *worst-case* contrast over several fills —
  rest/hover), `contrast_ink(bg)` (dark or white ink by **maximum contrast**, not
  a luminance threshold), `readable_on`, constants `DARK_INK` / `LIGHT_INK` /
  `AA_TEXT` / `AA_NON_TEXT`.
- Mixing: `blend_opaque(base, over)` (opaque result, `over`'s alpha as the
  mix share), `with_alpha(c, a)` (same sRGB color, new alpha),
  `mix_toward(c, target, t)` (per-channel move towards `target`, keeps `c`'s
  alpha; `t ≤ 0` / NaN → unchanged, `t > 1` → 1), `brighten(c, factor)`
  (multiplies channels with saturation).

### `text` — single-row text

- `elided_job(text, format, max_width)` — one-row `LayoutJob` that egui
  elides with `…` when it does not fit (`Galley::elided` is set).
  `max_width = ∞` measures without eliding.
- `fill(template, args)` — replaces `{key}` in a label template in one pass, so
  each language picks its own word order; unknown keys stay as they are.
- Vertical centering, two conventions (the module docs explain when to use
  which):
  - by **ink** — `ink_center_y(galley)` / `ink_centered(center, galley,
    pixels_per_point)`:
    center of `Galley::mesh_bounds`; for single glyphs, icons and text in a
    closed frame (button, pill, glyph-exact cells). A galley without visible
    glyphs falls back to the row center instead of NaN;
  - by **row metrics** — `line_center_y(galley)` / `line_centered(center,
    galley, pixels_per_point)`: center of `Galley::rect`; for titles and labels
    that must share a baseline whether or not they have descenders.
  - by **capitals** — `caps_centered(painter, center, galley)`: the ink center
    of a reference `H` in the galley's font; for button labels, so neighbouring
    buttons share a baseline and the label sits optically centered regardless
    of descenders and of the font's row metrics.
  - All `*_centered` return an origin snapped to the physical pixel grid: the
    galley's glyphs are already pixel-aligned relative to its origin, so a
    fractional origin would shift the whole text by part of a pixel (a full
    physical pixel off-center at 125 % and 150 %).
- `zoomed_font_size(current, zoom_delta, min, max)` — Ctrl+wheel font zoom
  step: rounded to 0.5 px, clamped, `None` when there is no zoom or the result
  is not a number.
- Galley-cache notes: the cache key is the whole `LayoutJob` including section
  colors and wrap width — lay out with `Color32::PLACEHOLDER` and reuse the same
  job for measuring and painting.

### `sanitize` — numbers from public fields

Generic over `f32` / `f64` (sealed `Real` trait):

| function | finite `v` | NaN / ±∞ |
|---|---|---|
| `finite_or(v, d)` | `v` | `d` |
| `non_negative_or(v, d)` | `max(v, 0)` | `d` |
| `positive_or(v, d)` | `v` if `v > 0`, else `d` | `d` |
| `clamp_or(v, lo, hi, d)` | `clamp(v, lo, hi)` | `d` |

plus `is_positive_size(Vec2)` (both axes finite and `> 0`). The default is
returned as is — it is the caller's constant.

### `fmt` — hex bytes

`push_hex_byte(out, b, upper)` and `push_hex_bytes(out, bytes, sep, upper)` —
two hex digits per byte, byte-for-byte identical to `{b:02X}` / `{b:02x}`,
without `fmt::Write`. Shared by `egui-hex` copy formats and `egui-listing`'s
bytes column / copy.

### `chrome` — window title-bar metrics

`TITLE_H` (26), `TITLE_PAD_X`, `ICON_GAP`, `BTN_HIT`, `BTN_GAP`,
`CORNER_RADIUS`, `MAX_CORNER_RADIUS` (half the title height),
`TITLE_FONT_SIZE` (13.5), `glyph_size(base, hover)`, `close_rect`,
`text_left`, `close_btn`, `focus_ring` (1 px Inside), `paint_title_bar`: the
single source for the title bar of `egui-window` and of `egui-modal`'s
window-style header.

### `shortcut::consume_first(&Context, &[(KeyboardShortcut, T)]) -> Option<T>`

The one policy for global item shortcuts (`egui-menu`, `egui-nav`): consumes
the first shortcut pressed this frame and returns its value (`T: Copy`,
usually an index into the caller's list). Shortcuts with more Alt/Shift are
tried first (egui forgives extra Shift/Alt, so `Ctrl+Shift+S` must win over
`Ctrl+S`; Ctrl/Command do not count), ties keep declaration order.
`Ctrl+C/X/V` also match `Event::Copy/Cut/Paste` (egui-winit sends no key
event for them), and the matched event is removed. While a `TextEdit` has
focus, shortcuts without modifiers and keys the field owns (`A C V X Y Z`,
arrows, Home/End, PageUp/PageDown, Backspace/Delete, Insert, Enter, Tab) are
left to the field. Filtering out disabled or hidden items is up to the caller.

`format_shortcut(&Context, &KeyboardShortcut) -> String` is the matching label:
egui's own format, but punctuation keys show their sign (`Ctrl+,`, not
`Ctrl+Comma`).

### `overlay` — one skin for hints and panels

`OverlaySkin` is plain data (`bg`, `fg`, `fg_dim`, `border`, `accent`,
`selection_bg/fg`, `field_bg`, `hover_bg`, `warn`, `danger`, `close`, `shadow`,
`corner`, `is_dark`); build it with `dark()`, `light()`, `from_style(&Style)`
or a struct literal (e.g. from the `egui-theme-kit` bridge). `apply(&mut Style)`
paints the **local** style of a child `Ui` (fonts and spacing untouched,
idempotent). Button states: hover = `hover_bg` + accent text, no accent fill,
`expansion = 0`; pressed and keyboard focus (one `active` state in egui) =
slightly darker + accent text + a 1 px accent ring inside the rect, never an
accent fill. `frame()` / `frame_with(&OverlayMetrics)` give the panel frame.
`OverlayMetrics` (`padding`, `gap`, `card_width`, `hint_max_width`, `margin`)
is read through `sanitized()`; `card_width` and `hint_max_width` are **outer** widths (frame
included), `content_width(outer)` / `outer_width(content)` convert between the outer width and
the content width inside `frame_with`. `OverlaySkin` is `Copy`.

Fallback for code that has no widget theme (a host, an external overlay):
`OverlaySkin::install(&ctx, skin)` keeps one skin per `Context` in its temporary memory (never
persisted), `installed(&ctx)` reads it, `current(&ctx)` returns it or `from_style(&ctx.global_style())`,
`uninstall(&ctx)` removes it. Widgets of this repository never read it implicitly - their only
source is the `overlay` field of their theme. Do not call these inside `ctx.input(..)` /
`ctx.memory(..)` closures (the context lock is not re-entrant).

### `paint` — tiny painters

`cross(painter, center, half, stroke)` — the "close" cross as two diagonals
(same segment order everywhere). Sizes, stroke widths and colors stay with the
calling crate.

### `atlas_probe(painter, font) → u64`

Opaque generation marker for retained text caches. Compare it between frames;
a change invalidates saved `Arc<Galley>` values. A held probe `Arc<Galley>`
detects font/atlas recreation even when the same Latin glyphs receive identical
UV coordinates again. Generations also differ between contexts. The value is
not a UV hash or a persistent identifier.

Call it every pass that uses the retained cache. Context memory memoizes the
result per font, pass, viewport and scale; repeated calls do not lay out text.
Skipping passes may cause conservative invalidation if egui evicts the probe.
The previous Arc remains alive until comparison, preventing address reuse.

## Dependencies

Only `egui` (and `smol_str` for bookmark labels). The crate depends on no
other workspace crate at runtime, so every widget crate can use it without cycles.
Headless regression tests use the dev-only `egui-test-rig`.

## Non-goals

- No widgets, no themes, no fonts: `color`, `text` and `paint` are small
  building blocks; styling decisions (sizes, colors, which centering
  convention) stay in the concrete crates.
- Nothing speculative: a helper lands here only after it was duplicated in at
  least two crates.

## Version

`0.1.0` — early. API may change between minor versions until a `1.0` is
tagged. See [CHANGELOG.md](CHANGELOG.md).
