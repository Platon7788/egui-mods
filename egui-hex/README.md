# egui-hex

Hex viewer and editor for egui 0.38: `address │ data │ text`, colored layers
(byte categories, consumer regions, auto-detected strings/pointers/entropy,
patches, search matches), an overview strip of the whole source, a data
inspector, goto/search with masks and a time budget, selection and 8 copy
formats, overwrite editing with undo/redo and a patch overlay, navigation
history, bookmarks. Sources up to 2⁶⁴ bytes: the scroll position is an exact
`u64` row plus a fraction, so wheel/goto/keyboard are exact over the whole length.

Design: [spec](../docs/superpowers/specs/2026-09-19-egui-hex-design.md). Source of ideas —
`hex_viewer` from `Dear-imgui-custom-mod` (the model, not the code).

For compact embedded views, set `HexConfig::address_width` to
`AddressWidth::Hidden` to remove the address column and reclaim its width.
Byte selection, navigation, and copy retain their original source offsets.

## Quick start

```rust
use egui_hex::{
    BytesSource, HexConfig, HexRegions, HexState, HexTheme, KeyMap, NoView, Region, RegionKind,
    hex_inspector, hex_view,
};

struct App {
    source: BytesSource,
    regions: HexRegions,
    state: HexState,
    cfg: HexConfig,
    theme: HexTheme,
    keymap: KeyMap,
}

impl App {
    fn new(bytes: Vec<u8>) -> Self {
        let mut regions = HexRegions::new();
        regions.add(
            Region::new(0x1000..0x2000, egui::Color32::LIGHT_BLUE, ".text")
                .kind(RegionKind::Section),
        );
        Self {
            source: BytesSource::new(bytes, 0x1_4000_0000),
            regions,
            state: HexState::new(),
            cfg: HexConfig::default(),
            theme: HexTheme::dark(),
            keymap: KeyMap::default(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let events = hex_view(
            ui,
            egui::Id::unique("hex"),
            &self.source,
            &self.regions,
            &self.cfg,
            &self.theme,
            &self.keymap,
            &mut self.state,
            &NoView,
        );
        if let Some(addr) = events.follow {
            self.state.goto_offset(addr.wrapping_sub(self.source.base));
        }
        if events.patches_changed {
            // Patches live in `self.state.patches()`; the source is untouched.
        }
        // The inspector is a separate widget on the same state; place it anywhere.
        let ie = hex_inspector(ui, egui::Id::unique("insp"), &self.source, &self.cfg, &self.theme, &mut self.state, &NoView);
        if let Some(addr) = ie.follow {
            self.state.goto_offset(addr.wrapping_sub(self.source.base));
        }
    }
}
```

## Model

- **`HexSource`** — read-only source: `len()`, `base()` (address of byte 0),
  `read(offset, out) -> usize` (number of **leading** bytes read; the widget retries a
  short read from `offset + n`, a read of `0` bytes is a hole), `next_readable(offset) -> Option<u64>`
  (where the hole ends; the default is `Some(offset)` inside the source — one `read` call per
  byte to walk a hole, so a live-memory source should answer with the start of the next region),
  `version()` (grows when the content changes). Implemented for `[u8]`, `Vec<u8>`, `&T`,
  `Box<T>`, `Arc<T>` (forwarding every method); `BytesSource` is `Arc<[u8]>` + base + version.
  Unread bytes show as `??`; search, overview entropy, copying, the inspector and the frame
  window skip holes via `next_readable`, and search and entropy check the frame budget inside
  a chunk too.
- **`HexRegions`** — consumer regions (`Region { start, end, color, label, layer, kind }`) with
  a lazy per-layer index (`partition_point`, `OnceLock` — the set is `Send + Sync`). A higher
  `layer` paints on top; regions of one layer do not overlap (on overlap the earlier `start`
  wins). A region reaching outside the source (including one starting below `base`) is
  clipped. `at`, `stack_at`, `next_boundary`/`prev_boundary`, `offsets_in`, `version()`.
- **`Patches`** — overlay stored as segments `start → (originals, new)` (a 16 MiB paste is one
  segment, not 16 million nodes); `get/original/set`, block `splice`, `revert`/`revert_range`,
  `segments(range)`, `runs()`, `apply_to()`, `iter()`, `covers`, `changes_since(version)`
  (log of changed ranges for incremental caches), `refresh_originals(source)`.
  An entry with `new == orig` is removed.
- **`UndoStack`** — typing coalescing (adjacent bytes of the same kind within 1 s — one
  entry), groups (`begin_group`/`end_group`: non-adjacent edits — one entry), limits by
  entry count (`cfg.undo_depth`) and by memory (`cfg.undo_bytes`; the most recent entry is
  always kept).
- **`HexView`** — hooks: `hint` (hover hint lines), `format_address` (`module+off` instead of hex),
  `resolve_pointer` (target name), `is_pointer_candidate` (detection), `resolve_symbol` (goto by
  name), `version` (grows when hook answers change — the key of the detection and hint caches),
  `rva_base` (image base for the inspector's "RVA → VA" when the source is a slice).

Addresses in the public API are absolute (`base + offset`); methods with the `_offset`
suffix work with offsets.

## Widget

`hex_view(ui, id, source, regions, cfg, theme, keymap, state, view) -> HexEvents`.

Columns: `[gutter: bookmarks/entropy] │ address │ data │ [text] │ [overview] │ scrollbar`.
Frame: geometry → visible rows → one read of the window (+ margin) with patches and holes →
detection → per-byte styles → painting → input → overlays → budgeted jobs → events.

- **Column labels** — `cfg.labels` (`ColumnLabels::default()` — «Адрес»/«Текст»,
  `ColumnLabels::english()` — "Address"/"Text", or your own): the crate does not impose a UI
  language.
- **UI texts** — `cfg.texts` (`HexLabels::russian()` by default, `HexLabels::english()`, or
  your own fields): copy-format names (`CopyFormat::label_in(&labels)`; the Russian
  `label()` of `CopyFormat`/`RegionKind`/`ByteCategory` is gone), window titles, goto/search errors and hints, tooltips, the bookmarks hint (rendered
  from the actual `KeyMap`), the screen-reader summary. Templates use `{addr}`-style
  placeholders. Goto errors (`eval_goto` returns `GotoError`; `GotoError::message(&labels)`), `Pattern` errors
  (`Pattern::from_query` returns `PatternError`; `PatternError::message`), `FillError::message`, `RegionKind::label_in`,
  `ByteCategory::label_in` and the inspector captions are covered too. `HexLabels` is
  `#[non_exhaustive]`: start from `russian()`/`english()` and assign fields (a struct literal or
  `..Default::default()` does not compile outside the crate). Bump `revision` when you edit
  fields in place; the hover tooltip cache also hashes the tooltip strings.
- **Collapse holes** — `cfg.collapse_holes` (off by default): rows only for readable ranges of
  the source (`HexSource::next_readable` + the new `HexSource::readable_end`; a source without
  `readable_end` counts as contiguous), one separator row with the gap size between ranges,
  addresses stay real. The source is walked **in slices** (≤ 4096 calls / 3 ms per frame, a
  repaint is requested only while building) and the readable ranges are cached under
  `(len, base, HexSource::holes_version())`: a data `version()` bump or a `bpr` change (Auto
  while resizing) does not touch the source again — runs are rebuilt from the cached ranges
  (pure CPU). Bump `holes_version()` when regions appear/disappear/move. A source that answers
  nonsense (`readable_end <= offset`, endless pages) or has > 1M ranges makes the widget fall
  back to the plain grid and set `HexEvents::collapse_incomplete` once. The scrollbar is
  decided by the collapsed row count; `HexState::visible_pieces()` gives the drawn byte
  ranges (`viewport_offsets()` spans hidden gaps). Scrolling, goto (a hole snaps to the nearest readable row), keyboard
  (arrows/PgUp/PgDn step over gaps), selection, search and bookmarks work across gaps.
- **Data**: radix `Hex/Dec/Oct/Bin` × unit `u8/u16/u32/u64` × LE/BE; grouping;
  `BytesPerRow::Auto` (by width, a multiple of the group) or `Fixed`. Text:
  `ASCII/Latin-1/UTF-8/UTF-16LE/UTF-16BE` (a multi-byte character sits in its first cell,
  continuations show `·`); the column is right-aligned (`TextAlign::Right`, like HxD/010/IDA) —
  spare room goes between data and text.
- **Whole rows**: `snap_scroll` (on by default) draws the frame from the rounded row while
  keeping the fractional position inside — smooth wheel without half rows at the top.
- **Layers** (in order): category (`00`/control/printable/high/`FF`) → region
  (`Band`/`Ink`/`Both`, rounded caps at the boundaries) → detection (ASCII/UTF-16 strings,
  underlined pointers) → linked range (`set_linked_offsets` — sync with a listing without
  rebuilding regions) → search → patch (color + underline) → hole `??` → occurrences of the
  selection → selection (single outline) → cursor/hover (mirrored in both columns).
- **Input**: click/Shift/drag — selection with an anchor; double click — region or group (with
  `Explicit` — enters editing); triple click — row; right click — `HexEvents::context` (outside the
  selection it also drops the selection); wheel (the unscrolled rest at an edge goes to an outer `ScrollArea`);
  Ctrl+wheel — font zoom; scrollbar (drag, click on the track); overview (click/drag).
- **Keyboard** (`KeyMap`, everything rebindable): arrows/PgUp/PgDn/Home/End/Ctrl+Home/End
  (+Shift — select), Ctrl+A, Ctrl+C, Ctrl+Shift+C (copy as…), Ctrl+V (overwrite), Ctrl+G,
  Ctrl+F, F3/Shift+F3, Ctrl+Z, Ctrl+Y/Ctrl+Shift+Z, Alt+←/→ (history), F2 (edit), Enter
  (`activated` + follow pointer), Tab (column), Backspace/Delete (revert the byte or all
  patches of the selection — one undo entry), Ctrl+B/K (bookmark/list), Alt+1…9 (go to
  slot), Ctrl+Alt+1…9 (set slot), Alt+↑/↓ (region boundaries), Ctrl+0 (reset font zoom),
  Esc. Ctrl means `Modifiers::COMMAND` (Cmd on macOS).
- **Goto** (`Ctrl+G`; `eval_goto` + `GotoEnv` are public for the consumer too): numbers (bare —
  hex, `#`/`0n` — decimal, `0x`/`h`), names via `resolve_symbol`, `+ - *`, parentheses, `$`
  (cursor), `$start`/`$end` (selection), `$base`, a leading `+N`/`-N` — relative to the cursor.
  Clear errors ("no selection", "missing closing parenthesis", "address below zero", overflow).
- **Editing**: `EditMode::{ReadOnly, Explicit, Direct}`; by nibbles in data (`Hex/u8`) and by
  characters in text (`ASCII/Latin-1`); leaving with one nibble typed commits the high one (goto, F3, bookmarks and history included; Ctrl+Z
  drops just that nibble);
  everything goes to `Patches` + undo. API: `write_byte(s)`, `fill_offsets`/`fill_selection`
  (repeated pattern, one entry), `begin_undo_group`/`end_undo_group`/`with_undo_group`,
  `replace_patches`, `refresh_originals` (or `cfg.refresh_originals` — automatic when the
  source version changes).
- **Paste** (Ctrl+V) is column-aware: in data — hex text (otherwise text in the encoding); in
  text — always characters ("Cafe" is 4 bytes, not `CA FE`). More than `cfg.paste_limit` or
  an unrepresentable character — rejected as a whole (`HexEvents::paste_rejected`).
- **Copy** — at most `cfg.copy_limit` (4 MiB by default); truncation is reported via
  `HexEvents::copy_truncated`. From a host menu: `HexState::copy_as(source, cfg, fmt) ->
  Result<CopyOutcome, CopyRejection>` (the text, nothing is written anywhere) or
  `HexState::request_copy(fmt)` (the widget copies next frame via the same path, with the usual
  `copied` / `copy_truncated`, no focus needed). Unreadable bytes (source holes without a patch)
  are written as `??` by the hex formats (spaced / compact / dump; `CopyOutcome::had_holes`,
  `HexEvents::copy_had_holes`); the other formats (arrays, Python, Base64, text) refuse
  (`CopyRejection::Holes`, `HexEvents::copy_rejected`) instead of inventing zero bytes.
- **Clicks** — `HexEvents::clicked: Option<(addr, Column)>` is set by a primary mouse click on a
  byte (not by keyboard moves, unlike `cursor_moved`). `egui_hex::SmolStr` is re-exported.
- **Search**: `SearchQuery::{Hex("4D 5A ?? 4?"), Text{encoding, ignore_case}, Integer{value, width,
  endian}}`; `SearchJob` is a budgeted state machine (`cfg.search.budget_ms` per frame, checked
  inside a chunk too), overlapping chunks, patches are honored, holes skipped, results ≤
  `max_results` + a total counter. `SearchScope`: range (in the overlay — "in selection"),
  backwards, `first_only` (`SearchScope::next_after` / `prev_before` — "find next/previous"
  without scanning the whole source); `HexState::find_scoped`. A character that cannot be
  represented in a single-byte encoding is a query error, not `?`.
- **Overview**: a map of the source by regions and/or entropy (incremental; an edit recomputes
  only the touched buckets, previous values are drawn until then — no flicker), viewport
  indicator, ticks for matches and bookmarks.
- **Inspector** (`hex_inspector`): u8…u64/i8…i64, u24/i24, u128/i128 (dec/hex),
  f16/bf16/f32/f64, characters, pointer (name via the hook, a go-to button), RVA→VA (base —
  `HexView::rva_base`), unix32/64, FILETIME, DOS date/time, GUID, LEB128; for a selection —
  length, sum, CRC-32, entropy (up to 1 MiB). Bytes under the cursor come from the frame window.
- **Events** (`HexEvents`, addresses absolute): `interrupted_edits` (drafts invalidated by a
  source/permission change — keep them, emitted once), `cursor_moved`, `selection_changed`,
  `patches_changed`, `activated` (Enter), `clicked`/`double_clicked: Option<(addr, Column)>`,
  `hovered`, `context: Option<(HexTarget, Pos2)>`, `follow` (pointer follow request),
  `goto_out_of_range`, `navigated`, `viewport_changed: Option<Range<u64>>` (newly visible
  addresses — reverse sync with a listing), `search_finished`, `copied`, `copy_truncated`,
  `copy_had_holes`, `copy_rejected: Option<CopyRejection>`, `collapse_incomplete`,
  `paste_rejected`, `bookmarks_changed`, `view_changed` (the user zoomed or reset the font),
  `shown_rows`. `goto_out_of_range` also reports a history step when no point on that side
  resolves; otherwise unreachable points are skipped and kept. `hex_inspector` returns
  `InspectorEvents { follow, copied }` — handle its `follow` like the widget's.
- **Accessibility**: the main widget reports an AccessKit description (`WidgetInfo`: size,
  cursor address, the byte under it); overlay buttons with glyphs ("×", "↑/↓") are labeled
  with words.
- **`serde`** (crate feature): `HexConfig` and nested types (`#[serde(default)]` — old files
  still load), `Patches` (as a list of segments, validated), bookmarks — the `serde_bookmarks`
  module for `#[serde(with = …)]` (`Bookmarks` lives in `egui-mods-core`).

`HexState` API: `goto_offset`, `scroll_to_offset(…, ScrollAlign)`, `set_cursor_offset`,
`select_offsets`, `selection_offsets`, `set_linked_offsets`, `viewport_offsets`,
`scroll_position`, `request_goto`, `request_search`, `find`, `find_scoped`, `search`,
`undo/redo(source)`, `write_byte(s)`, `fill_offsets`, `fill_selection`, `with_undo_group`,
`read_patched`, `byte_at`, `patches`, `take_patches`, `replace_patches`, `clear_patches`,
`refresh_originals`, `bookmarks` / `bookmarks_mut`, `history` / `history_mut`, `set_font_size`, `overlay_open`, `close_overlays`.

### Geometry

`state.geometry()` returns the column geometry of the last frame (`egui_hex::layout::Geometry`,
logical points; `None` before the first frame) and `state.drawn_scroll()` the `(first_row, frac)`
the frame was drawn from. Together they place host overlays (markers, popups) over a byte or
hit-test a pointer; the values are stable within a frame and change with font size, width or
config. `state.glyph_layouts()` / `state.window_reads()` are diagnostic counters (they do not grow
on an idle frame).

```rust,ignore
let g = state.geometry().unwrap();
let (first, frac) = state.drawn_scroll();
let row = offset / g.bpr as u64;
let cell = (offset % g.bpr as u64) as usize / g.unit_bytes;
let rect = g.cell_rect(g.row_y(first, frac, row), cell); // data cell of `offset`
let hit = g.hit(pointer, first, frac, source.len());     // `Hit::Cell { offset, column, .. }`
```

## `HexConfig`

| Field | Default | Meaning |
|-------|---------|---------|
| `bytes_per_row` / `group_bytes` | `Auto` / `4` | row width (by available width, multiple of the group) and group size (`0` — no groups) |
| `radix` / `unit` / `endian` | `Hex` / `U8` / `Little` | data column format |
| `text_column` / `text_align` / `text_encoding` | `true` / `Right` / `Ascii` | text column |
| `uppercase` / `address_width` | `true` / `Auto` | hex case; address digits (`Auto` — by max address, ≥ 8) |
| `header` / `labels` / `texts` | `true` / `ColumnLabels::default()` / `HexLabels::default()` | header row, column captions, UI texts (Russian) |
| `dividers` / `group_dividers` | `true` / `false` | column separators, dashed group guides |
| `categories` / `dim_zeros` | `true` / `true` | color by byte category, dimmed `00` |
| `regions` | `Band` | region style: `Band` / `Ink` / `Both` |
| `detect` | strings ≥ 5 (UTF-16 too), pointers 8 B aligned 4, entropy off | auto-detection layer |
| `edit` | `ReadOnly` | `ReadOnly` / `Explicit` (F2 or double click) / `Direct`; editing is opt-in |
| `overview` / `overview_width` | `Regions` / `28.0` | overview strip (`Off`/`Regions`/`Entropy`/`Both`), width 8–512 px |
| `search` | 4 ms per frame, 256 KiB chunk, 100 000 results | `SearchConfig { budget_ms, chunk, max_results }` |
| `font_size` / `font_zoom` | `13.0` / `true` | base mono size; Ctrl+wheel zoom |
| `auto_focus` | `true` | take focus on hover when no text field has it |
| `smooth_scroll` / `snap_scroll` | `true` / `true` | animate jumps such as goto (up to 2000 rows); draw whole rows only |
| `flash_on_goto` | `true` | flash the target after goto |
| `gutter` | `true` | bookmarks + entropy gutter |
| `link_columns` | `true` | mirror cursor/hover in both columns |
| `highlight_selection` | `true` | highlight occurrences of the selection (≤ 64 bytes) in the window |
| `copy_format` | `HexSpaced` | `Ctrl+C` format |
| `enter_follows_pointer` | `true` | Enter on a detected pointer emits `follow` |
| `undo_depth` / `undo_bytes` | `256` / `DEFAULT_UNDO_BYTES` (64 MiB) | undo limits, applied every frame |
| `copy_limit` / `paste_limit` | 4 MiB / 16 MiB | clipboard caps |
| `refresh_originals` | `false` | refresh patch originals when `version()` changes (live memory) |
| `collapse_holes` | `false` | rows only for readable ranges (see Collapse holes) |

## Edit, input and search guarantees

Native `Event::Copy` and the configured keyboard copy binding export one
command. Native blur, disabled UI and modal-blocked widgets do not apply input.
Goto/search Enter requires ownership of the editor before it loses focus.

`with_undo_group` closes its own scope even if the callback unwinds, preserving
already committed edits; nested outer groups remain open. This is cleanup,
not rollback. Manually reversed public `Region` ranges have empty length.
Search-overlay F3/Shift+F3 requires focus owned by that specific overlay
(query editor or chrome) and consumes only the owned fresh shortcut. Submitting
with Enter restores the query editor's focus for the next search command.

Draft reads and Hex commits optimistically check source metadata before and
after reading. A publication detected inside a callback interrupts the edit
before patch/undo mutation. `DraftReadStatus::Raced` distinguishes unknown
provenance from an ordinary source hole; `low_nibble` preserves the second
typed nibble if confirmation was interrupted. Retain the returned draft/event
in the application before changing its source model. These checks neither lock
external memory nor provide a coherent full-source snapshot; live-source
adapters must provide appropriate snapshots/versioning for that guarantee.

Search uses a cooperative time budget, with a maximum one-second step budget.
`HexSource::read` and one bounded scan cannot be preempted; this is not a hard
latency deadline. Chunk sizes clamp to 4 KiB–1 MiB. Patterns are limited to
64 KiB (`MAX_SEARCH_PATTERN_BYTES`); larger or malformed patterns produce
`SearchJob::error()` / `SearchState::error`, never silent truncation. Scratch
for input chunks is bounded by `MAX_SEARCH_CHUNK_BYTES` plus pattern overlap;
retained result memory remains controlled by the configured result cap.

UI `ReadOnly` mode blocks undo/redo and pending nibble commits as well as
new edits. Programmatic `HexState` mutation methods remain owned by the app.
An unfinished nibble carries its offset, source length/base/version and
previous byte. Source changes or revoked editing permissions interrupt that
draft and return it in `HexEvents::interrupted_edits`; retain these records in
the host if recovery is needed. They are emitted once, without a cross-frame
queue or automatic reapplication to a new source. `HexState::edit_draft()`
lets the app snapshot a draft before its own cursor/reset operations.

Sources must advance `version()` when content changes. Replacing a source
with an unrelated object carrying the same length/base/version requires
app-managed state separation; object addresses are not source identities.

## Performance

- Cell text comes from a galley table with `TextShape::override_text_color`; in `Hex/u8` a
  stable frame lays out no galley and does not read the source (tested). Backgrounds of one
  row are merged into runs of the same color.
- The galley cache is reset when the font changes and when epaint recreates the glyph atlas
  (a UV probe — otherwise old galleys draw foreign glyphs; test
  `glyph_cache_survives_font_atlas_recreation`).
- Scrolling is an exact `u64` row + an `f64` fraction; only the scrollbar ratio is converted to
  `f64` over the whole length. A `u64::MAX`-byte source: goto to the end/middle keeps the cursor
  visible, the wheel moves exactly N rows (tested).
- The frame window keeps the raw source bytes separately from the patched view: an edit rebuilds
  the view without reading the source, and `byte_at`/undo/a repeated edit within one frame see
  the true original.
- Regions: the window in O(layers × (log n + k)); overview O(regions + buckets).

## Demo

```
cargo run -p egui-hex --example hex-demo --release
```

Tabs «Образ» ("Image"; a synthetic 4 MiB PE-like image: sections/functions/strings/imports as regions,
a pointer table), «Память (1 ТиБ)» ("Memory (1 TiB)"; a virtual 1 TiB source with holes) and «Разреженный» ("Sparse")
(sparse: a few readable ranges with holes folded by `collapse_holes`). The toolbar has every mode;
the inspector is on the right; right click opens the consumer's context menu. In-app
screenshot: `HEX_DEMO_SHOT=<png> HEX_DEMO_SCENE=image|memory|sparse|light|search|edit|pack:<id>`.

## Tests

```
cargo test -p egui-hex
```

Unit tests of the modules (source with holes and `next_readable`, regions, patches against a
per-byte model, undo with groups and a memory limit, forward/backward/ranged search, goto
expressions, scrolling at 2⁶⁴, detection, styles, galley cache, geometry with hit-test
round-trips over the radix×unit×bpr×group grid, inspector, serde) and headless widget tests
(`tests/widget.rs`, harness — `egui-test-rig` via `tests/common`): only the visible part, nothing
outside the rect, a stable frame without layouts and reads, a 2⁴⁰ source, holes,
selection/keyboard/double clicks/context, editing in every mode, paste, copy, regions and
Alt+↑/↓, detection and hints, search across frames and F3, overlays, overview, bookmarks and
history, Auto bpr, source version change, atlas recreation, a `u64::MAX` source, undo + typing
in one frame, column-aware paste, copy/paste limits, AccessKit.

## Migration: hint model and cards (API review)

- `egui_hex::{Hint, HintKind, HintLine}` are now re-exports of `egui_hint`'s types: the same
  `&mut` builders (`title`, `text`, `dim`, `warning`, `push`, `clear`) and the public `lines`
  field, plus `kbd` and `font`. `HintKind` / `HintLine` are `#[non_exhaustive]`: matches need a
  `_` arm, `HintLine { .. }` literals are replaced by `Hint::push`. The hint draws `Title` and
  `Text` monospace (`HintFont::Mono`) with the warning icon prepended when a line is pushed.
- The cell hint waits for `HexConfig::tooltip_delay` (0.4 s, like the listing and the graph;
  previously it popped up at once), with egui's grace time when moving between cells.
- Overlay cards (goto, search, copy-as, bookmarks) use `Card::show_in`: a sublayer of the widget's
  layer instead of `Order::Foreground`, so they no longer cover floating windows above the view.

## Migration: overlay skin

`HexTheme::overlay_bg`, `overlay_fg` and `tooltip_warning` were replaced by one field,
`HexTheme::overlay: egui_mods_core::overlay::OverlaySkin`
(`overlay_bg` -> `overlay.bg`, `overlay_fg` -> `overlay.fg`, `tooltip_warning` -> `overlay.warn`).
Fill it from a palette with `egui_theme_kit::widgets::hex_theme(&palette)` (feature `hex` enables
`overlay`, the skin is `overlay_skin(&palette)`), or without the theme crate with
`OverlaySkin::from_style(ctx.style().as_ref())` / `OverlaySkin::dark()` / `light()`. A full
`HexTheme { .. }` literal must name `overlay`; `HexTheme::dark()` / `light()` already carry one.

## Decisions and limitations (v1)

- Overwrite only; inserting/deleting bytes is not in v1 (region offsets stay stable).
- Editing a byte inside a hole is allowed: the original is unknown, `0x00` is assumed — revert
  removes the patch and the byte shows as `??` again (writing exactly `0x00` into a hole is a
  no-op).
- Data editing only in `Hex/u8`; text editing only in `ASCII/Latin-1`.
- Regions of one layer do not overlap; on violation the earlier `start` wins.
- Search and overview entropy run on the UI thread with a budget. `SearchJob` is a public
  state machine the consumer can drive itself; overview entropy is computed inside the widget.
- Case-insensitive search covers ASCII letters only (mask `0xDF`).
- Search results are not recomputed automatically after an edit/source change — the overlay
  shows "stale", F3 walks the old ones.
- Undo depth is `cfg.undo_depth`, applied every frame; lowering it drops old entries.
- Swapping the source for one with the same length and version goes unnoticed by the window —
  bump `version()`.
- The inspector is built from standard egui widgets and paints its own `theme.bg` background;
  overlay panels (goto, search, copy-as, bookmarks) are `egui_popup` cards (sublayers of the
  widget's layer, `Card::show_in`) and the hover hint is an `egui_hint` hint (after
  `HexConfig::tooltip_delay`), painted with the
  shared `theme.overlay` skin (`OverlaySkin`; `egui_theme_kit::widgets::overlay_skin` builds it
  from a palette), so colors do not depend on the host's `egui::Visuals`.
- The inspector never widens its container: long values (u64, GUID, FILETIME) are elided with
  the full text in a tooltip — otherwise a side panel would grow and squeeze the hex widget.
- Copy is capped at `cfg.copy_limit` (4 MiB), paste at `cfg.paste_limit` (16 MiB), fill at
  `HexState::MAX_FILL` (64 MiB).
- The selection summary (CRC/entropy, up to 1 MiB) is computed synchronously; on a source
  without `next_readable` a large hole in the selection costs one `read` call per byte.
- UTF-16 string detection is LE only (UTF-16BE exists in the text column, copy and search).
- `collapse_holes`: a selection outline crossing a gap is drawn per visible range (edges cut by
  a piece boundary stay open); hover hints and pointer follow work for every visible range; a
  source with `readable_end` returning `None` is treated as contiguous; an unknown
  `next_readable` is stepped by pages and, if it keeps answering nonsense, collapse is turned off
  (`collapse_incomplete`).
- A mode comparing two sources (diff) is not implemented yet; planned.
