# egui-listing

Disassembly listing widget for [egui](https://github.com/emilk/egui) 0.36 —
the IDA/Ghidra-style code view: virtualized over millions of lines,
xref arrows, token-aware navigation, inline comment/rename editing,
bookmarks, marks, and an IDA-compatible key map.

The widget **does not own the data**: implement `ListingSource`, build
lines through the zero-allocation `LineBuilder`, and the widget asks only
for the ~50 lines that are visible.

## Features

- **Millions of lines** at 120 FPS: only visible lines are built per frame,
  line scratch buffers (`SmallVec` + `SmolStr`) are reused, one
  `LayoutJob` galley per line.
- **Columns**: gutter (bookmarks, source marks) · xref arrow lanes ·
  `seg:addr` (three formats) · bytes (overflow → `+`) · code (mnemonic
  padded to a column, operands, `; comment` at a fixed column).
- **Xref arrows** in the margin with greedy lane packing (short jumps
  inner, long outer), conditional / direct / loop colors, active arrow
  highlighted when the cursor is on either end, off-screen ends clipped.
- **Tokens**: 11 classes with theme colors (`Mnemonic Register Immediate
  Address Symbol Label String Keyword Punct Comment Plain`), links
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
  goto (`0x…`, `…h`, `name`, `name+0x30`).
- **Xrefs panel** (`X`): "to this address" and "from this line"
  sections; stays open while you navigate through it.
- **Editing** (v1): comment (`;`), symbol rename (`N`) — on definitions
  and references; events go to your source, the next frame shows the
  result.
- **Bookmarks** (`Ctrl+B`, list `Ctrl+K`, slots `Ctrl+Alt+1..9` /
  `Ctrl+1..9`) and **marks** (`M`: palette color + label on the cursor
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
~126 mnemonic explanations with anti-RE "gotchas", idiom / function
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
let ev = listing(ui, egui::Id::new("asm"), &db, &cfg, &theme, &keymap, &mut state);
if let Some(c) = ev.comment_edited { /* store c.text at c.address */ }
if let Some(r) = ev.symbol_renamed { /* rename r.symbol → r.new */ }
if let Some(m) = ev.mark_changed { /* persist m.addresses / m.mark */ }
```

Run the demo: `cargo run -p egui-listing --example listing-demo --release`
(100 000 synthetic lines, streaming mode, breakpoints, marks).

## `ListingSource`

| Method | Required | Purpose |
|--------|----------|---------|
| `line_count` | yes | total lines |
| `build_line(index, &mut LineBuilder)` | yes | fill one line (only visible ones are asked) |
| `find_by_address(addr)` | yes | line index for goto / links / history — O(log n) expected |
| `version` | yes | bump on any structural change; the widget re-anchors by address |
| `resolve_symbol(name)` | | `Ctrl+G` by name, `LinkTarget::Symbol` |
| `xrefs_to(addr, out)` | | "to" section of the `X` panel |
| `xrefs_from(addr, out)` | | "from" section; default: derived from the line's linked tokens |
| `line_arrows(range, out)` | | jump arrows touching the visible range |
| `function_header_line(line)` | | sticky header |
| `analysis_progress()` | | progress bar while analysis runs |
| `line_mark(index)` | | gutter mark (breakpoint, coverage…) |
| `line_tag(ctx)` | | inlay tag for a line (prev/line/next context) |
| `hint(ctx, out)` | | tooltip lines for a hovered token/line |

## `ListingConfig`

| Field | Default | Meaning |
|-------|---------|---------|
| `row_h` | `0` (auto = font + 6) | row height |
| `font_size` | `13` | base mono size; `state.font_size` (Ctrl+wheel) overrides |
| `arrow_lanes` / `arrow_lane_w` | `4` / `5.0` | xref margin |
| `addr_format` | `Compact` | `0x140001000` · `.text:0000000140001000` · `140001000h` |
| `bytes_max` | `8` | bytes shown before `+` |
| `mnemonic_width` / `comment_column` | `8` / `40` | code layout in characters |
| `selection` | `Multi` | `None` / `Single` / `Multi` |
| `editable` | `true` | enable `;` and `N` |
| `copy_to_clipboard` / `default_copy` | `true` / `Line` | `Ctrl+C` |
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
| `snap_scroll` | `true` | draw on whole rows (wheel accumulates fractionally) — crisp text |
| `knowledge` (feature) | `None` | `Some(Knowledge { locale, verbosity, abi, gotchas })` |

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
| find / find next (events) | `Ctrl+F` / `F3` |
| select all | `Ctrl+A` |
| copy / copy as… | `Ctrl+C` / `Ctrl+Shift+C` |
| bookmark / list / slots | `Ctrl+B` / `Ctrl+K` / `Ctrl+Alt+1..9` set, `Ctrl+1..9` goto |
| mark / list | `M` / `Ctrl+M` |
| navigation | `↑ ↓ PgUp PgDn Home End`, `Ctrl+Home/End`, `Shift+…` extend, `Ctrl+↑/↓` scroll |
| font | `Ctrl+wheel`, `Ctrl+0` |

`Esc` closes an open overlay first, then goes back in history.

## Events (`ListingEvents`)

`cursor_moved`, `selection_changed`, `clicked`, `double_clicked`,
`navigated(addr)`, `follow_failed(target)`, `comment_edited`,
`symbol_renamed`, `bookmark_toggled`, `mark_changed`, `find_requested`,
`find_next_requested`, `copied(format)`, `context(line, pos)`,
`xrefs_shown(addr)`, `hovered_token(line, TokenRef)` — resolve it with
`state.visible_line(line)` to show your own tooltips (the demo shows
string contents and xref counts this way).

## Placement

The widget fills the space it is given (`available_size_before_wrap`).
Put it in a panel or a fixed-size container; inside an unbounded
`ScrollArea` it would grow to the content height and lose
virtualization — the same rule as `egui-vtable`.

## Performance

Lines are built **once**, not once per frame: `LineCache` keeps what it
built, moves the slots on scroll and only calls `build_line` for the rows
that entered the window. A still frame asks the source for nothing. The
cache is dropped when `ListingSource::version()` changes or when a layout
field of `ListingConfig` does — which is why `version()` must move on
*any* visible change (a renamed symbol, an edited comment), not only when
line indices shift.

- Per frame: `build_line` only for lines that just entered the window
  (zero on a still frame). The three galleys of each line are cached by a
  key (text + token classes + font + theme) and travel with their line
  when you scroll, so a static or scrolling frame allocates nothing for
  text.
- Token hit-test: `Galley::cursor_from_pos` → `partition_point` over the
  token spans — Unicode-correct, no per-glyph math in the widget.
- One `ui.interact` for the whole body; scrollbar and popups are the only
  extra interactions.
- Address→line lookup lives in your source; the widget never scans.
- Selection of 1 000 000 lines is capped for copy (`MAX_COPY_LINES`),
  `Ctrl+A` above that selects the visible range.

## Design decisions / non-goals (v1)

See `docs/LISTING-SPEC.md`. Not in v1: fold/unfold, operand format
override, minimap, built-in find bar (events only), peek definition,
split view, register value hints, diff mode, draggable column widths
(widths derive from the address/bytes format), `catch_unwind` around
the source, debugger overlays (use `line_mark`), decompiler UI.
