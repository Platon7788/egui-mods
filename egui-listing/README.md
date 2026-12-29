# egui-listing

Disassembly listing widget for [egui](https://github.com/emilk/egui) 0.38 —
the IDA/Ghidra-style code view: virtualized over millions of lines,
xref arrows, token-aware navigation, inline comment/rename editing,
bookmarks, marks, and an IDA-compatible key map.

The widget **does not own the data**: implement `ListingSource`, build
lines through the reusable `LineBuilder`. Normal rendering caches a bounded
window; sticky headers, wrapping probes and explicit export/edit operations can
request additional rows (see [Performance](#performance)).

## Features

- **Millions of lines**: normal rendering reuses a bounded row window; line
  scratch buffers (`SmallVec` + `SmolStr`) are reused, the code part of a
  line is one `LayoutJob` galley (address and bytes have their own).
- **Columns**: gutter (bookmarks, source marks) · xref arrow lanes ·
  address (`AddrFormat`: `Compact`, `SegOffset { hex_digits }`, `Suffix`) ·
  bytes (overflow → `+`) · code (mnemonic
  padded to a column, operands, `; comment` at a fixed column).
- **Xref arrows** in the margin with greedy lane packing (short jumps
  inner, long outer), conditional / direct / loop colors, active arrow
  highlighted when the cursor is on either end, off-screen ends clipped.
- **Tokens**: 12 classes with theme colors (`Prefix Mnemonic Register
  Immediate Address Symbol Label String Keyword Punct Comment Plain`), links
  (`Address / Symbol / XrefList / StringLit`), editable roles, symbol ids.
- **Symbol highlight**: hover any `rax` → every `rax` on screen lights up;
  `Shift+H` locks it.
- **Selection**: click / Shift / Ctrl for lines, drag across rows for a
  range (auto-scroll at the edges), drag inside a row for a character
  range, `Ctrl+A`.
- **Copy** in seven formats (`Ctrl+C` default, `Ctrl+Shift+C` menu): line,
  address, bytes, C array, code, IDA tab-separated line, assembly only.
- **Navigation**: double-click / Enter / Space follows the token link,
  address-anchored history (`Esc`, `Backspace`, `Alt+←/→`), `Ctrl+G`
  goto (`0x…`, `…h`, `name`, `name+0x30`). Exact names, including operators
  and hyphens, take precedence over offset expressions.
- **Xrefs panel** (`X`): "to this address" and "from this line"
  sections; stays open while you navigate through it.
  Navigation panels render a fixed-height visible window, including long
  labels (single-line preview, full text on hover). Marks and bookmarks build
  a sorted address snapshot once after structural changes; subsequent frames
  read visible entries directly. The first snapshot costs O(N) time and memory;
  visible label processing still depends on the label length.
- **Editing** (v1, opt-in via `ListingConfig::editable`): comment (`;`),
  symbol rename (`N`) — on definitions and references; events go to your
  source, the next frame shows the result. Off by default: no hotkeys, menu
  entries or programmatic `begin_edit`.
- **Bookmarks** (`Ctrl+B`, list `Ctrl+K`, slots `Ctrl+Alt+1..9` set /
  `Alt+1..9` goto) and **marks** (`M`: palette color + label on the cursor
  line or the whole selection, list `Ctrl+M`) — both by address, both
  survive re-analysis.
- **Streaming**: bump `version()` (even every frame) and the widget
  re-anchors the cursor, the top line, the selection and an open inline
  editor by address; `auto_scroll_on_append` follows the tail;
  `analysis_progress()` draws a progress bar.
- **Long lines**: horizontal scroll of the code column (Shift+wheel or
  the slim bar at the bottom) — nothing is silently clipped.
- **Sticky function header**, basic-block striping, `Ctrl+wheel` font
  zoom (`Ctrl+0` reset), gutter marks from the source (breakpoints…),
  context menu, three themes (`dark`, `light`, `ida`).
- **Instruction prefixes have their own token** — `LineBuilder::prefix("rep")`
  renders inside the mnemonic column but keeps `Line::mnemonic_str()` clean
  (`movsb`), so mnemonic lookups and `Knowledge` see the real opcode.
- **`LineBuilder::space()`** — an explicit separator token. The builder
  never inserts spaces on its own, so a token's span always equals its own
  text and a click on a word cannot land in the padding.
- **Dimmed lines** — `LineBuilder::dim()` blends every token of the line
  towards the background by `ListingTheme::dim_mix`, keeping the token
  colors distinct. For linear-sweep code versus code inside a known
  function.

## Semantic layer (`knowledge` feature)

`disasm-knowledge` (sibling repo `useful-lib`) is a headless x86 catalogue:
mnemonic explanations with anti-RE "gotchas", idiom / function
boundary / anti-disasm / compiler-pattern detectors, ABI register roles,
a structured operand parser, EN/RU, three verbosity tiers. With
`--features knowledge` and `cfg.knowledge = Some(Knowledge { .. })` the
widget adds, without any work in your source:

- **tooltips** on hover (delay `cfg.tooltip_delay`): mnemonic description
  and category, register role under the ABI (`rcx = argument #1`),
  memory operand explanation (`[rsp+28h]` → shadow space), branch
  direction and distance, detector findings, gotcha warnings;
- **inlay tags** at the right edge of a line: `prologue`, `PEB access`,
  `⚠ opaque predicate` (`TagKind::{Info, Boundary, Warning}` colors);
- **control-flow mnemonics** in `theme.mnemonic_flow`;
- `Knowledge::operands(builder, "qword ptr [rsp+28h], rax", resolver)` —
  a tokenizer for sources that keep operands as text; identifiers go
  through your resolver (`Resolved::{Symbol, Label, StringLit, Address, Plain}`);
- `Knowledge::arrow_kind(mnemonic, from, to)`.

Your own knowledge plugs in through `ListingSource::hint` / `line_tag`
(the source's lines come first). Without the feature these hooks still
work; the widget just knows nothing about x86.

## Quick start

```rust
use egui_listing::{
    KeyMap, LineBuilder, LineKind, ListingConfig, ListingSource, ListingState,
    ListingTheme, SymbolId, listing,
};

struct MyDb { /* your analysis database */ }

impl ListingSource for MyDb {
    fn line_count(&self) -> usize { /* … */ 0 }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        // out is already cleared; nothing here allocates for short tokens.
        out.address(0x1400_0100_0)
            .segment(".text")
            .bytes(&[0xE8, 0x17, 0, 0, 0])
            .mnemonic("call")
            .symbol_ref("sub_140001020", SymbolId(7), Some(0x1400_0102_0))
            .comment("init");
        let _ = index;
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> { /* binary search */ let _ = addr; None }
    fn version(&self) -> u64 { 1 }
    // Optional: resolve_symbol, xrefs_to, xrefs_from, line_arrows,
    // function_header_line, analysis_progress, line_mark.
}

let db = MyDb {};
let cfg = ListingConfig::default();
let theme = ListingTheme::dark();
let keymap = KeyMap::default();
let mut state = ListingState::new();

// inside your egui closure:
let ev = listing(ui, egui::Id::unique("asm"), &db, &cfg, &theme, &keymap, &mut state);
if let Some(c) = ev.comment_edited { /* store c.text at c.address */ }
if let Some(r) = ev.symbol_renamed { /* rename r.symbol → r.new */ }
if let Some(m) = ev.mark_changed { /* persist m.addresses / m.mark */ }
```

Run the demo: `cargo run -p egui-listing --example listing-demo --features knowledge --release`
(100 000 synthetic lines, streaming mode, breakpoints, marks).

## `ListingSource`

| Method | Required | Purpose |
|--------|----------|---------|
| `line_count` | yes | total lines |
| `build_line(index, &mut LineBuilder)` | yes | fill one line; cached rendering window plus bounded probes/sticky content and explicit operations |
| `find_by_address(addr)` | yes | line index for goto / links / history — O(log n) expected |
| `version` | yes | bump on **any** visible change (lines, names, comments, token colors, tags, hints); the widget re-anchors cursor/scroll/selection/editor by address |
| `resolve_symbol(name)` | | `Ctrl+G` by name, `LinkTarget::Symbol` |
| `xrefs_to(addr, out)` | | "to" section of the `X` panel |
| `xrefs_from(addr, out)` | | "from" section (outgoing references of the row); default: empty |
| `xrefs_availability(addr)` | | O(1) Pending/Ready; Pending emits a managed request, Ready is authoritative (empty = none); default `Ready` |
| `mark_address(index)` | | optional cheap bulk-mark address: `MarkAddress::Unknown` builds a row, `NoAddress` confirms none, `At(addr)` |
| `line_arrows(&VisibleLines, out)` | | jump arrows touching the visible window (`visible.lines` indices, `visible.addresses` range) |
| `function_header_line(line)` | | sticky header |
| `analysis_progress()` | | progress bar while analysis runs |
| `lines_built(range)` | | `false` while a streaming source has not built these lines yet; defaults to `true` (see selection by addresses) |
| `line_size(index)` | | exact address size of a row for range ends; defaults to `None` |
| `line_mark(index)` | | gutter mark (breakpoint, coverage…) |
| `can_edit_comment(index)` | | O(1) permission for new/existing comments; defaults to `true` for compatibility |
| `line_id(index)` | | optional O(1) stable `LineId`, unique within a document; defaults to `None` |
| `row_revision(index)` | | optional O(1) full row revision; equal values at the same index permit reuse across global versions; defaults to `None` (full rebuild) |
| `line_tag(ctx)` | | inlay tag for a line (prev/line/next context) |
| `hint(ctx, out)` | | tooltip lines for a hovered token/line; the title is monospace unless the source calls `out.font(HintFont::Proportional)` (`HintFont` is in `egui-hint`) |

`Selection::None` disables row selection in all navigation paths and clears
previous row selection on the next frame. Cursor navigation and copying its row
remain available. Character selection is independent of the row selection mode;
navigation ends it as before. `selection_changed` reports a change of selected
rows, so repeated navigation to the same selected row does not emit it.

`history_cap` applies to existing state on every frame, keeping the nearest
anchors in each direction when reduced. History steps skip addresses the source
no longer resolves and keep them for later; when none resolves the history stays
put and `follow_failed` reports the nearest one. `state.history.retain(|a| …)`
drops points, for example those of a closed tab. Locked symbol highlighting uses
`ListingTheme::highlight_locked` and takes priority over hover highlighting;
both colors respect the row's dim state.

`VisibleLines::addresses` is the inclusive minimum/maximum of all addressed
rows in the requested window, including nonmonotonic address order. With no
addresses it is `None`, and `contains_address` conservatively accepts any address.

Address columns use fresh measured galleys on the first frame, including Unicode
segment names. `SegOffset.hex_digits` is a minimum width; larger addresses retain
all digits. Segment control characters become spaces even when using `line_mut()`.
Column width stays at its high-water mark while scrolling and is reconsidered
when address format or font metrics change. Wrapping after a width correction
reuses cached source rows.

Inline editors return focus to the listing after their own Enter/Escape. Moving
focus to another field cancels the draft and preserves the new focus owner;
that field's Enter does not confirm the listing's draft.

Use one `ListingState` per document, or call `state.reset_document()` before
reusing it for a different document, even when versions match. The reset keeps
font size and column visibility, clears document data and returns any open draft
for the application to handle. Recreating a source wrapper for the same document
does not require a reset; normal version bumps still re-anchor that document.

Editors verify their original target, current permissions and text before
applying changes. A unique symbol may move within a row; a conflicting or
ambiguous target interrupts the session. Handle `events.edit_interrupted` to
retain the complete draft and its reason. Scrolling an editor offscreen also
interrupts it instead of automatically committing. Escape and external focus
transfer remain explicit cancellation actions.

For programmatic editing, use `state.begin_edit(source, cfg, line, role, token)`
after rendering a fresh cached row. It refuses an active draft or stale/missing
cache. It requires `ListingConfig::editable: true`. The open session is read
through `state.edit_context()`; the only host mutation is the draft text
(`state.edit_buffer_mut()`); `state.cancel_edit()` / `state.take_edit()` close it
without applying (`take_edit` returns the draft). Provide stable `line_id` values to detect replacements of otherwise identical
rows. The compatible `None` fallback verifies address/kind/symbol/text but cannot
distinguish replacements with identical metadata and content.

## `ListingConfig`

| Field | Default | Meaning |
|-------|---------|---------|
| `row_h` | `0` (auto = font + 6) | row height |
| `font_size` | `13` | base mono size; `state.font_size` (Ctrl+wheel) overrides |
| `arrow_lanes` / `arrow_lane_w` | `4` / `5.0` | xref margin |
| `addr_format` | `Compact` | `Compact` `0x140001000` · `SegOffset { hex_digits }` `.text:0000000140001000` (width 1..=16; `AddrFormat::seg_offset()` = 16, `seg_offset_bits(32)` = 8) · `Suffix` `140001000h` |
| `bytes_max` | `8` | bytes shown before `+` |
| `mnemonic_width` / `comment_column` | `8` / `40` | code layout in characters |
| `selection` | `Multi` | `None` / `Single` / `Multi` |
| `editable` | `false` | opt-in: enable `;` and `N` |
| `copy_to_clipboard` / `default_copy` | `true` / `Line` | `Ctrl+C` |
| `copy_formats` | `CopyFormat::ALL` | items of the "Copy as…" menu; formats with bytes (`Bytes`, `CArray`, `IdaLine`) are hidden automatically when `bytes_max == 0` |
| `auto_scroll_on_append` | `false` | follow the tail while streaming |
| `block_striping` / `sticky_header` | `true` | visuals |
| `font_zoom` | `true` | `Ctrl+wheel`, `Ctrl+0` |
| `follow_on_double_click` | `true` | |
| `history_cap` | `100` | |
| `show_gutter_marks` / `hover` | `true` | |
| `auto_focus` | `true` | hotkeys work as soon as the mouse moves over the listing, unless a text field has focus |
| `context_menu` | `true` | `false` — only the `context` event, draw your own menu |
| `horizontal_scroll` | `true` | Shift+wheel / bottom bar when lines are wider than the view |
| `keyboard_nav` | `true` | `false` disables **all** hotkeys, including copy — use `KeyMap` to rebind instead of disabling |
| `line_tags` / `tooltips` / `tooltip_delay` | `true` / `true` / `0.4` | inlay tags and hover hints (source hooks and/or `knowledge`) |
| `snap_scroll` | `true` | draw on whole visual rows (wheel accumulates fractionally) — crisp text. The wheel reaches an outer `ScrollArea` only when the listing stands at its edge |
| `wrap_comments` | `false` | wrap long `LineKind::Comment` lines at word boundaries with a `; ` continuation (variable row heights) |
| `bulk_limits` | `BulkLimits::default()` | budgets of bounded copy/mark commands (see Bulk actions) |
| `labels` | `ListingLabels::russian()` | every text of the panels, menus and bulk messages, and the row names a screen reader gets; `ListingLabels::english()` is ready to use, single fields can be replaced (`{n}`-style keys are filled in) |
| `knowledge` (feature) | `None` | `Some(Knowledge { locale, verbosity, abi, gotchas })` |

With wrapping, `floor(state.scroll_row)` is the top logical row; its fraction
is the proportion of that row's visual height. Wheel, Ctrl+arrows and drag
autoscroll traverse continuations, including a single comment taller than the
viewport. Local input steps are capped at 256 visual rows; use goto or the thumb
for larger jumps. The scrollbar has an approximate logical scale with exact
start/end viewports. Resize and live remapping preserve the proportion within
the row; history records a visual screen offset in its existing integer field.
Goto/follow expose the target, and Ctrl+Home/End reach the document endpoints.
See [MIGRATION](docs/MIGRATION.md)
for precision and compatibility limits. Copy always uses the logical text.

## Token colors (for bridges)

The widget paints the code column with the public functions in
`egui_listing::color`. Bridges (e.g. `egui-graph` node bodies) should call
them too, so their colors match the listing exactly:

```rust
pub fn token_color(line: &Line, token: TokenRef, theme: &ListingTheme, cfg: &ListingConfig) -> Color32;
pub fn gap_color(line: &Line, theme: &ListingTheme) -> Color32;          // padding, `; ----` separator
pub fn dim_color(color: Color32, line: &Line, theme: &ListingTheme) -> Color32; // `Line::dim` mixing
pub fn token_underline(line: &Line, token: TokenRef, theme: &ListingTheme) -> Option<Stroke>;
```

`token_color` applies these rules, highest priority first: explicit
`Token::color` → mnemonic color by category (`knowledge`, `mnemonic_flow`)
→ function-header name (`function`) → block-label name (`label`) → class
color. Line dimming is already applied.

With `wrap_comments`, `CodeText::text` is the *displayed* text: `\n; ` is
inserted at each break. Use `CodeText::unwrapped()` or
`logical_slice_chars()` for the logical text. The widget copies that
logical text, so copies don't depend on the window width.

## Hotkeys (default `KeyMap`, all rebindable)

| Action | Keys |
|--------|------|
| goto | `Ctrl+G`, `G` |
| follow link | `Enter`, `Space`, double-click |
| history back / forward | `Esc`, `Backspace`, `Alt+←` / `Alt+→` |
| rename symbol | `N` |
| edit comment | `;`, `:` |
| xrefs panel | `X` |
| lock symbol highlight | `Shift+H` |
| find / next / prev (events) | `Ctrl+F` / `F3` / `Shift+F3` |
| select all | `Ctrl+A` |
| copy / copy as… | `Ctrl+C` / `Ctrl+Shift+C` |
| bookmark / list / slots | `Ctrl+B` / `Ctrl+K` / `Ctrl+Alt+1..9` set, `Alt+1..9` goto |
| mark / list | `M` / `Ctrl+M` |
| navigation | `↑ ↓ PgUp PgDn Home End`, `Ctrl+Home/End`, `Shift+…` extend, `Ctrl+↑/↓` scroll |
| font | `Ctrl+wheel`, `Ctrl+0` |

`Esc` closes an open overlay first, then goes back in history.

## Events (`ListingEvents`)

`cursor_moved`, `selection_changed`, `clicked`, `double_clicked`,
`navigated(addr)`, `follow_failed(target)`, `comment_edited`,
`symbol_renamed`, `bookmark_toggled`, `bookmark_changes` (persist these: every
user change of a bookmark with its label and slot, `entry: None` = removed),
`mark_changed`, `find_requested`,
`view_changed` (the user zoomed the font or toggled a column — persist
`font_size`, `hide_addr`, `hide_bytes`),
`find_next_requested`, `find_prev_requested`, `copied(format)`, `context(line, pos)`, `context_action(id, ContextInfo)`,
`xrefs_shown(addr)`, `xrefs_requested` (managed xref tokens),
`edit_interrupted` (draft + reason), `bulk_completed` (terminal bulk statuses),
`hovered_token(line, TokenRef)` — resolve it with
`state.visible_line(line)` to show your own tooltips (the demo shows
string contents and xref counts this way).

## `ListingState` API

- Navigation (applied on the next frame): `goto_address(addr)` (records
  history), `scroll_to_line(line)` (moves the cursor), `reveal_line(line)`,
  `open_goto()`, `close_overlays()`.
- Queries: `cursor_line()`, `cursor_address()`, `is_selected(line)`,
  `cached_lines()`, `visible_range()`, `visible_line(line)`,
  `visible_tag(line)`, `visual_rows_of(line)` (visual rows with
  `wrap_comments`), `overlay_open()`, `panel_open()`.
- Document lifecycle: `reset_document()` (returns an open draft),
  `begin_edit(..)`, `edit_context()` / `edit_buffer_mut()` / `take_edit()` /
  `cancel_edit()`, `set_char_selection(..)` / `char_selection()`,
  `mark_popup()` / `open_mark_popup_for(..)` / `set_mark_popup_label(..)` /
  `select_mark_popup_color(..)`.
- Bulk: `bulk_status`, `cancel_bulk()`.
- Xrefs: `open_xrefs(addr)` (panel filled from the source hooks); `xrefs_popup()` reads it;
  `begin_xrefs_request(addr, title, source_version)` /
  `refresh_xrefs_request(source_version)` return a token,
  `apply_xrefs_reply(&token, current_version, reply)` fills the panel,
  `set_xrefs_ready`, `invalidate_xrefs`, `xrefs_request()`, `xrefs_status()`,
  `close_xrefs()`. Details in [migration notes](docs/MIGRATION.md).
- Selection by addresses: see below.

## Host-facing helpers

- **Host items in the context menu** — `listing_with_menu(ui, id, source, cfg,
  theme, keymap, state, &mut |ui, info: &ContextInfo| -> Option<u64>)`. The
  closure draws its widgets after the built-in items (behind a separator) and
  returns an action id when one was clicked; the id arrives as
  `ListingEvents::context_action: Option<(u64, ContextInfo)>` and the menu
  closes. `ContextInfo` = `target` (`ContextTarget`), `line`, `address`, and for
  a click on a token `token`/`text`/`symbol`/`link`. A separate function (not a
  `ListingConfig` field) keeps the config `Clone + 'static`; `listing(..)` is
  unchanged. The closure runs only while the menu is open.
- **Per-token font** — `Token::font_family: Option<FontFamily>`
  (`Token::with_font_family`, `LineBuilder::font_family_last`). Only the
  glyphs of that token use the family (same galley, one `LayoutJob` section)
  at the same font size. A wider family shifts the later tokens and the
  comment column of that row; columns stay put only for a same-width family.
  A family not registered in egui's fonts is ignored (main family is used).
- **`LineKind::Text`** — non-assembler text (C source and the like): tokens are
  laid out back-to-back without the mnemonic column; inlay tags (`line_tag`,
  `knowledge`), `knowledge` hints and the `knowledge` mnemonic color skip it.
  Arrows come from `ListingSource::line_arrows` only.
- **`ListingState::reveal_line(line)`** — scroll only if the line is outside
  the viewport (minimal shift nearby, upper third when far); cursor, selection
  and events are untouched.
- **Selection by addresses** — `selected_address_ranges(&source) ->
  Result<Vec<Range<u64>>, SelectionUnresolved>` (one range per contiguous
  selected run; unaddressed rows use the nearest addressed ones; `Err` when
  `ListingSource::lines_built(range)` says the run reaches unbuilt chunks, with
  the other runs in `resolved`) and `select_addresses(ranges, scroll)` (ranges
  whose rows do not exist yet are applied when the source version changes; a
  user selection change cancels the wait, the widget's own selection remap on
  a version bump does not; ranges with no addressed row are dropped once
  the source is fully built; `has_pending_address_selection`,
  `cancel_select_addresses`). Ranges are sorted and merged; addresses are
  assumed to grow with line order inside a run (C pseudo-code may break this).
  Optional `ListingSource::line_size(index) -> Option<u64>` (default `None`)
  gives exact row sizes for range ends; unknown sizes use `Line::bytes`
  capped by the next addressed row.
- **`ListingState::open_xrefs(addr)`** — open the `X` panel for `addr` on the
  next frame: the title and the "from this line" section come from the row's
  tokens (even if the row is outside the cached window). Does not toggle.

## Source updates and wake-up

After publishing new data or analysis progress, the producer must notify the
UI with its cloned `egui::Context::request_repaint()`. Publish and synchronize
the data before waking the UI. A stationary progress bar does not request
continuous frames. The demo requests further frames only while streaming.

The listing never schedules frames on a timer: a source without notifications
must be woken by its producer.
This controls requests from the listing,
while the host and other widgets can schedule their own frames.

## Bulk actions

Copy and mark commands run in bounded portions on the UI thread. Small
commands can finish in the initiating frame; larger requests continue in
later frames with progress and cancellation. `config.bulk_limits` controls
rows, cooperative time, bytes per portion, total clipboard bytes, addresses,
and selection ranges. Mark batches charge the shared label once, together
with the address payload; collection overhead is also bounded by the address
limit. The default budgets are 256 rows, 2 ms, 256 KiB per
portion and 64 MiB for the complete clipboard result.

`state.bulk_status` reports progress. Handle every `events.bulk_completed`
entry and use `state.cancel_bulk()` for programmatic cancellation. Copy
publishes `CopyText` and `copied` only after complete success; cancellation,
data changes and resource refusal leave the clipboard unchanged. Selection
ranges and source version/count are captured when the request starts.
The widget no longer truncates copy at 200,000 rows.

Mark address gathering deduplicates targets. Applying/removing marks emits
`mark_changed` batches; persist every batch, then inspect the final status.
Cancellation after application starts can leave an explicitly reported
`Partial` result, with `applied` counting changed addresses. Cancellation
while gathering changes no marks. The Remove action also works when some
targets are unmarked; those targets are harmless no-ops.

Time limits are cooperative: the widget cannot interrupt a slow source
callback. A row exceeding the portion budget is explicitly refused rather
than split or silently shortened. A source-owned `Line` can already contain
large allocations before the widget checks it. `mark_address(index)` lets
sources return an address without constructing a complete row.

Standalone `CopyWriter` is unbounded; budgets apply only to the widget's bulk
copy. `render_copy` returns the number of rows accepted.

## Placement

The widget fills the space it is given (`available_size_before_wrap`).
Put it in a panel or a fixed-size container; inside an unbounded
`ScrollArea` it would grow to the content height and lose
virtualization — the same rule as `egui-vtable`.

## Performance

Numeric configuration is normalized on entry to the widget and public line
cache; `config.normalized()` exposes the effective values. Defaults and ordinary
values are preserved. Extreme values now have explicit resource limits:

| Parameter | Effective range |
|---|---|
| `font_size` | 9–24; non-finite values become 13 |
| `row_h` | 0–4096; zero/non-finite means auto |
| `arrow_lanes` / `arrow_lane_w` | 1–255 / 0–256 egui points |
| `bytes_max` | 0–256 display bytes |
| `mnemonic_width` / `comment_column` | 0–4096 characters |
| `tooltip_delay` | 0–86400 seconds; non-finite becomes 0.4 |
| `history_cap` | 1–16384 in the normalized configuration |

These limits bound generated padding and scheduling. Source text remains intact;
generic `format_bytes` keeps the caller's requested limit. `CopyWriter` bounds
only artificial column padding to 4096 characters, preserving longer actual text.
See [migration notes](docs/MIGRATION.md) for behavior changes.

`LineCache` retains filled slots and moves them on scroll. Unchanged warmed
frames normally make no `build_line` calls, but cheap source hooks such as
version, progress and arrow queries still run. Sticky content is reused while
its source version and header index match. Wrapped geometry can probe additional
rows, including the document tail; edit validation, synchronous xrefs and bulk
commands can request rows outside the viewport.

Default `row_revision: None` rebuilds the cached window after a source version
change. Strict opt-in revisions can retain unchanged rows at the same index;
the certificate covers the full row and its metadata dependencies across skipped
versions, with matching optional `LineId`. Width/layout/style changes refresh
the affected composition or presentation. Keep `version()` current on every
visible or permission change. `LineCache::filled_count()` counts all valid filled
slots, including reused rows; it is not a count of source builds in the last frame.

- Code/address/bytes galleys travel with their slots. Private content keys avoid
  rehashing unchanged cached text; semantic tag keys also track index, source
  version and neighboring rows. Public cache rebuilds validate public content.
  Capacity reuse reduces allocations, but long source strings, new composition,
  galleys, annotations, enabled accessibility and auxiliary panels can allocate.
- Token hit-test: `Galley::cursor_from_pos` → `partition_point` over the
  token spans — Unicode-correct, no per-glyph math in the widget.
- One interaction covers the body; sticky header, scrollbars and overlays have
  their own controls. Read-only accessibility rows add no pointer/focus actions.
- Address→line lookup lives in your source. Explicit bulk operations enumerate
  their requested selection under cooperative budgets.
- Widget copy uses bounded jobs rather than a 200,000-row truncation; the
  standalone `CopyWriter` is unbounded. `Ctrl+A` selects the whole document as one interval.
  Version remapping snapshots endpoints per interval and restores their union
  without enumerating selected indices.

## Design decisions / non-goals (v1)

Popup panels (goto, xrefs, bookmarks, marks, copy-as) are `egui_popup` cards; they, the context menu, the hover hints and
the progress strip are painted with the shared `ListingTheme::overlay` skin
(`egui_mods_core::overlay::OverlaySkin`: background, text, `close`, `danger`, `warn`, ...; hover hints
are shown with `egui_hint::HintAt`) plus
the six-entry `mark_palette`, without changing global styles. Panels opened together stack under
each other (`CardStack`). `egui_theme_kit::widgets::overlay_skin` builds the skin from a palette.
Editing an existing mark's label preserves its original color across theme changes;
an explicit swatch selection recolors it. Full theme literals need the `overlay` field.

Mark pills and tags use a bounded single-line preview in the free code tail.
Resizing refreshes the preview layout. Full originals remain available on hover,
including omitted annotations through the mark edge or gutter. Pill text meets AA
against the composited row and mark when the theme background is opaque; a
transparent host background requires host-specific verification.

When AccessKit is enabled, cached visible rows emit bounded read-only Label nodes
with text, address and row status. Covered sticky content is not duplicated, and
disabled accessibility does not construct those strings. Screen reader actions and
native Windows delivery are outside the headless tests. See [migration notes](docs/MIGRATION.md).

The optional knowledge operand lexer preserves Unicode identifiers and treats
quoted strings as complete String tokens; it never resolves names or registers
inside quotes. Register families have explicit bounds and canonical decimal
suffixes. Unknown identifiers reach your resolver unchanged. It is a conservative
lexer, not a full assembler grammar; the builder still replaces control characters
with spaces. See [migration notes](docs/MIGRATION.md) for the supported register set.

Xref sources can opt into `xrefs_availability`: `Pending` emits a scoped
`xrefs_requested` token without calling data hooks; `Ready` (the default) treats empty lists
as authoritative. Apply the original token with `apply_xrefs_reply`, then wake
egui. Managed panels distinguish Loading, Ready, Error and Stale; version
changes retire requests, and refresh is explicit. The panel is owned by
`ListingState` (read it with `xrefs_popup()` / `xrefs_status()`); the outgoing
section comes from `xrefs_from`, not from the row's tokens. See
[migration notes](docs/MIGRATION.md).

Arrow lane packing preserves stable first-fit order and inclusive endpoint
conflicts. Small inputs use the previous linear algorithm; larger inputs switch
to interval unions when a bounded scan budget is exhausted. The widget reuses
lanes for an unchanged ordered endpoint sequence and lane limit, while querying
and painting fresh arrows each frame. `LaneScratch` retains peak capacity; tree
nodes require allocation and cleanup. This is not an allocation-free API.

See the [current specification](../docs/LISTING-SPEC.md). Not in v1: fold/unfold, operand format
override, minimap, built-in find bar (events only), peek definition,
split view, register value hints, diff mode, draggable column widths
(widths derive from the address/bytes format), `catch_unwind` around
the source, debugger overlays (use `line_mark`), decompiler UI.

## Character selection & copy guarantees

Character selections retain logical UTF-8 boundaries across scrolling and
comment rewrapping. Copy rebuilds an evicted selected row only on request;
unknown or stale selection origins fail explicitly through `bulk_completed`
with `SelectionUnavailable`, `SourceChanged`, or `ConfigChanged`. Use
`ListingState::set_char_selection` for a new programmatic intent, including
reassigning the same value, after rendering the current source/configuration;
read it with `char_selection()`.

Wrapped highlight/selection rectangles cover only the visible viewport.
A lazily built prefix index costs one `usize` per galley row; subsequent draws
visit the selection/viewport intersection. The complete source text remains
available. Popup confirmation respects field focus, and token menu copy follows
`copy_to_clipboard`. Token Copy also enforces output/portion byte budgets and
reports a terminal bulk outcome; bounded menu previews preserve the full literal
payload and link target. See [migration notes](docs/MIGRATION.md) for
integration limits.
