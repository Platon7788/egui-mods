# code-editor

A code editor for egui 0.38 built around `TextEdit`. It retains egui's
input, selection, clipboard, IME and undo machinery, adding syntax highlighting,
a fixed gutter, markers, navigation, and literal find/replace.

![C pseudocode in a Virtual read-only view: symbol links, occurrences, current-address marker, address column, inline notes, hint](docs/assets/c-readonly.png)

The shot above is `CODE_EDITOR_SCENE=c-readonly` (see "Demo and checks"): decompiler
pseudocode in `ViewMode::Virtual` with host-recoloured symbols, a hover hint, occurrence
highlight, a `▶` current-address marker (`MarkerKind::Custom`), an address column in the
gutter, inline notes and a selection.

The complete text viewport accepts clicks and typing, including blank space
to the right and below a short or empty document.

```rust
use code_editor::{CodeEditor, Language};

let mut editor = CodeEditor::new("fn main() {}\n");
editor.config.language = Language::Rust;
// Keep `editor` in application state. Inside the UI:
// let output = editor.show(ui, "my-source-document");
// if output.changed { /* update diagnostics or schedule a save */ }
```

Use a stable, unique salt for each editor inside its UI scope. Persist the
`CodeEditor` object between frames; `text()` borrows the current document
without allocating. `set_text()` loads a new document and resets cursor,
undo, markers, search and scroll. `load_text(text, LoadOptions)` and
`replace_text_keep_view(text)` load a new snapshot of the same document while
keeping the chosen view state (scroll, cursor by line/column, search,
markers) and re-highlight only the lines that differ. `mark_saved()`
establishes an exact saved baseline; undo back to that text clears the
modified flag.

## Features

- Rust, C, Lua, Rhai, RON, JSON, TOML, SQL, YAML, XML/HTML, Markdown, x86 assembly,
  INI, Hex, Diff and Dockerfile, plus plain text. `Language` is `#[non_exhaustive]`.
- C (`.c`, `.h`): C11 keywords and types, decompiler pseudocode extensions (`__int64`, `_DWORD`,
  `__fastcall`, ...), all number forms, string/char prefixes, `//`, `/* */`, preprocessor
  directives with `\` continuation, `Function` (identifier before `(`) and `Label` (`goto x`, `x:`)
  heuristics. Linear, CRLF = LF; see the module docs of `lang::c` for the limits.
- Stateful `SyntaxDefinition` for custom languages; multiline state propagates
  across lines. Invalid, overlapping, overflowing or non-UTF-8-boundary token
  ranges are skipped and counted in `EditorOutput::invalid_tokens`.
- Syntax results are cached until text, language, colors or font changes.
  An edit retokenizes only the window of changed lines (plus the tail until
  the carried line state converges), so the per-edit highlight cost follows the
  number of changed lines, not the document size. Mutable custom highlighters
  must call `invalidate_highlighting()`.
- Screen geometry of the visible lines (`geometry()` -> `EditorGeometry`):
  `pos_to_offset(Pos2)` (the byte a click would put the cursor at),
  `offset_to_rect(byte)` (character rectangle; zero-width at a line end),
  `range_rects`, `line_rect`, `line_at_y`, `visible_lines`, `text_clip`. It is
  a snapshot of the last `show` built from the existing layout (no extra
  layout work); non-finite points, the gutter, lines outside the viewport and
  offsets past the document return `None`.
- Host semantic layer (`set_spans(Vec<SemanticSpan>)`, off while empty): byte
  ranges of the document with an optional `SymbolId` (what is under the
  pointer), an optional `TokenKind` recolor on top of the lexer (so a C panel
  can mark imports, globals, locals and params from decompiler data) and a
  `link` flag. Ranges are sorted and validated (empty, outside the document,
  inside a UTF-8 character and overlapping ranges are dropped and counted in
  `EditorOutput::invalid_spans`); any text edit, `set_text` or `load_text`
  clears the layer (`EditorOutput::spans_cleared`) and the host re-supplies it
  by `revision()`. Both paths report `hovered_symbol`/`hovered_offset` (the
  character under the pointer), `symbol_clicked`, and `symbol_activated`
  (double-click on a link without selecting the word, or Enter with the caret
  in a link in read-only mode); a link shows the hand cursor and an underline
  (`EditorConfig::symbol_underline`, default on hover, colour
  `EditorTheme::symbol_link`). `show_with(ui, salt, &mut hooks)` adds
  `EditorHooks::symbol_hint` (a hint after `hint_delay`, built once per symbol
  and cached; the id is a role, not content) and `EditorHooks::context_menu`
  (right click, `EditorConfig::context_menu`; `EditorOutput::context` is
  reported either way). Hints and the menu use `EditorTheme::overlay`
  (`OverlaySkin`) through `egui-hint` and `egui-popup`; gutter marker hints
  use it too.
- Built-in context menu (`EditorConfig::context_menu`, off by default): "Copy"
  (enabled with a selection), "Copy line" (the line under the pointer, without
  its line break) and "Select all", then a separator and the host items from
  `EditorHooks::context_menu` (`EditorHooks::has_context_menu` returns `false`
  for hooks that add none, so the menu does not end with a separator). The
  labels come from `EditorLabels::copy/copy_line/select_all` (English by
  default, `EditorLabels::russian()`). A right click never changes the
  selection, so "Copy" works on what was selected. The menu also opens from
  the keyboard at the caret (Menu key or Shift+F10), which is the only way to
  reach it without a mouse in read-only mode.
- Host keys (`EditorConfig::host_keys`, empty by default): the listed
  shortcuts are absorbed before `TextEdit` or the viewer and reported in
  `EditorOutput::host_keys` as `HostKey { shortcut, cursor, offset, symbol }`
  (the caret position and the symbol under the caret at the start of the
  frame). They apply only while the editor has focus. Order: Esc closes an
  open search bar, then host keys (the most modifiers win, so Shift+N beats
  N), then the built-ins (Enter activation of a link, Ctrl+F/Ctrl+H/F3) - the
  host wins over them. Esc and Tab can be reserved: the editor sets the
  widget's focus filter, so egui neither drops nor moves focus (on the very
  first focused frame the editor takes focus back). A reserved shortcut
  without `ctrl`/`command`/`alt` also removes the `Event::Text` that follows
  it in the frame (matched by position, so it works for any keyboard layout).
  Guarantee: in read-only mode (both paths) keys the host did not reserve are
  left alone - letters and their `Text` are visible in `ctx.input` after
  `show`. Contract: in editable mode a reserved letter stops being typed;
  reserve `ctrl`/`command`/`alt` combinations there.
- Gutter line selection (`EditorConfig::gutter_line_select`, off by default):
  a click on a line number selects the whole line with its line break,
  Shift-click extends from the anchor line, dragging over the gutter selects
  a range (clamped to the visible lines, no autoscroll), and the editor gets
  focus. Copying such a selection copies whole lines. With
  `breakpoint_clicks` the left 14 px strip stays the breakpoint toggle and
  the rest of the gutter selects.
- Virtualized read-only view: `EditorConfig::view = ViewMode::Virtual`
  together with `read_only = true` lays out and paints only the visible lines
  (one galley per line, an evicting window) and lexes only up to the last
  visible line (sparse state checkpoints). A 4 MiB C document opens in ~12 ms
  with ~4 MiB of memory beyond the text instead of ~1.2 s and ~340 MiB on the
  `TextEdit` path. Selection and navigation match the read-only `TextEdit`
  path (tested against it as an oracle): click, Shift-click, drag with
  autoscroll past the edges, double-click (word) and triple-click (line),
  word/line drag, arrows with the remembered x, Ctrl+arrows, Home/End,
  Ctrl+Home/End, Ctrl+A, plus PageUp/PageDown (with Shift to extend).
  Copy (`Event::Copy`, also raw Ctrl+C / Ctrl+Insert) copies the original
  bytes of the selection, including a selection of the whole document, with
  one copy into the clipboard. The search bar, F3/Shift+F3 and match
  highlights work; on a large document the search runs in 512 KiB portions
  per frame (a spinner shows while it runs, `SearchState::in_progress()`),
  and a "find next" requested meanwhile is applied when the pass ends. Line
  numbers, markers, `scroll_to_line`, `geometry()` and `hint_text` work.
  Differences from `TextEdit`: Tab and Esc move/surrender focus (they are not
  captured), the caret does not blink (no repaints while idle, focused or
  not), screen readers get a read-only `Document` node with one `Label` node
  per visible line (up to 1024 characters) but no caret or selection, word
  wrap is ignored, and a single very long line is still laid out whole.
- Occurrence highlight (`EditorConfig::highlight_occurrences`, off by
  default; colour `EditorTheme::occurrence`): the host symbol (or, without
  one, the identifier word) under the pointer — and under the caret while the
  editor is focused and nothing is selected — is marked in the visible lines
  only (whole words, case-sensitive, at most 2048 per frame; the result is
  cached by key, document revision, layer revision and visible lines).
  Keywords, strings, comments and numbers are not keys; the match itself is
  textual, so the same word inside a string is marked too. Both paths.
- Host decorations, all paint-only and empty by default (the frame is
  bit-identical to before while they are empty): `set_line_highlights`
  (`LineHighlight { line, color }`, full text width, every wrapped row),
  `set_range_highlights` (`RangeHighlight { range, color }` in document bytes;
  validated like spans, overlaps allowed and drawn in order; cleared by edits
  and by `set_text`/`load_text`), `MarkerKind::Custom { glyph, color }` (a
  glyph, at most 13 pt, in the marker strip; a control or whitespace `char`
  becomes a dot; the hint is the marker message through the skin),
  `set_inline_suffix` (`InlineText { line, text, color }`: text after the last
  row of a line, not in the document — search, copy, caret and `text()` never
  see it, it is not exposed to screen readers, and the scroll width grows to
  fit the visible inline text, except with `word_wrap`) and `set_gutter_labels`
  (`GutterLabel { line, text }` in a column left of the line numbers; its
  width is the longest label or `gutter_label_min_chars`, so it does not jump
  while scrolling). Text is sanitized (first line, control characters become
  `U+FFFD`, 256 / 32 characters then `…`). Layers bottom to top: background,
  host line backgrounds, current line, host ranges, search matches,
  occurrences, selection, text, inline text, link underlines,
  `EditorHooks::paint_overlay(&Painter, &EditorGeometry)` (clipped to the text
  area, called once per frame in both paths, above the caret). Layers are
  indexed (binary search / block maxima), so a million-line layer costs the
  visible window per frame, not the document.
- Scrolling without moving the cursor: `scroll_to_line(line, LineAlign::{Top,
  Center, IfNeeded})`, `reveal_line(line)`; cursor, selection, focus and the
  horizontal scroll stay. `set_cursor(line, column)` and `select_range(bytes)`
  move the cursor without scrolling.
- Logical line numbers remain aligned with wrapped visual rows. The gutter
  stays fixed during horizontal scrolling; only visible gutter rows are drawn.
- Error, warning and breakpoint markers with tooltips. Breakpoint clicks are
  opt-in and return a host event; they do not run a debugger.
- Read-only mode keeps selection/copy and refuses typing, paste, cut,
  undo/redo changes and programmatic edits.
- Ctrl/Cmd+F, Ctrl/Cmd+H, F3, Shift+F3 and Escape, scoped to the focused
  editor/search fields. Literal case-sensitive or Unicode scalar lowercase
  search, whole-word mode, replacement of the selected match and replace all.
- Explicit result cap (`max_matches`, default 10,000) for display/navigation,
  with a `+` indicator and `truncated()`. Replace all processes the entire
  document in one undo operation, independently of that display cap.
- Optional auto-indent, Tab as spaces and Shift+Tab. Both auto-indent and
  space insertion default to off. Paste/IME contents are not transformed;
  mixed paste/IME/keyboard frames use the ordinary input path.
- Optional `uppercase: UppercaseMode::{Off, All, HexOnly}` for new keyboard
  input. `All` uses Unicode uppercase (ß becomes SS); `HexOnly` changes only
  ASCII a–f and only in `Language::Hex`. Loaded text, Paste, IME, programmatic
  edits and undo/redo retain exact bytes. Mixed Paste/IME frames disable the
  transformation for the whole frame. `uppercase_selection(hex_only)` is an
  explicit application command using the same checked edit/undo path.
- Optional `hex_auto_space` (off by default, only `Language::Hex`): splits the
  ASCII hex run touched by keyboard input into pairs, including insertions in
  the middle and replacement of selected digits. All nibbles retain their order;
  an odd last nibble stays visible and is never padded with zero. The cursor
  follows the inserted nibbles and crosses the pair separator. Existing
  whitespace/nonhex boundaries, repeated manual spaces and CRLF are preserved.
  Delete/Backspace never silently regroup adjacent bytes; the next hex input
  formats its affected run. Paste/IME/undo/programmatic edits bypass formatting,
  as do mixed Paste/IME frames and `//` comments. It does not distinguish
  offset/ASCII columns: enable it in a byte-input document/region. Explicitly
  typed spaces are preserved. Invariants and rejected alternatives:
  [docs/HEX-INPUT-DECISION.md](docs/HEX-INPUT-DECISION.md).
- Optional `english_layout_on_focus` (off by default): on Windows, temporarily
  activates an installed English layout on the UI thread. Prefers US English,
  falls back to another installed English layout; never installs a layout.
  Blur, hiding, disabled/read-only state, editor or Context removal restore the
  original layout if the user has not changed it manually. Focus transfers
  between opt-in editors retain the original baseline. Observe failures through
  `keyboard_layout_status()` after the UI pass; unavailable English and
  unsupported platforms are explicit statuses, not silent success.
  Enabling the option during an active IME composition defers activation until
  commit/cancel (`DeferredIme`); it does not interrupt preedit text.
- Checked `edit(byte_range, replacement)` for application commands. Multiple
  programmatic edits before `show()` form one undo operation. Invalid ranges
  and read-only edits return an explicit `EditError` without changing text.
- Optional `hint_text: Some(..)`: placeholder in an empty document (editor
  font, `weak_text_color`), like `TextEdit::hint_text`.
- Optional `max_len: Some(bytes)` (UTF-8 bytes). An edit that would make the
  document longer than the limit and longer than it was is refused whole, never
  truncated: typing, Paste, IME commit, Enter/Tab (the whole input frame),
  `edit` (`EditError::TooLong`), replace current/all. The refused text is never
  painted, cursor/selection stay as before the frame, over-limit text never
  enters the undo history, and `EditorOutput::edit_refused` reports it
  (`changed` stays false). A refused IME commit also drops the preedit text
  (the OS composition is over), which counts as a change. Undo/redo,
  `set_text` and shrinking edits of an over-limit document are not limited.
- Optional `reserve_marker_gutter`: keeps the 24 px marker gutter without line
  numbers or markers, so the first marker does not shift the text.
- Configurable `EditorTheme`, rounded frame, font size, wrapping and fixed height.
  `egui-theme-kit` feature `code-editor` provides `widgets::code_editor_theme`
  and `WidgetThemes::code_editor`. English/Russian search labels and custom
  labels: `EditorLabels` fields are `Cow<'static, str>` (runtime localization)
  and include the case-toggle label `case` ("Aa").
- `EditorConfig::height` is the **fixed** editor height (default 480 px,
  also for a one-line document), clamped to the height the parent offers minus
  the 14 px frame. It is not an upper bound the editor shrinks below.
- `Token` and `TokenKind` are re-exported at the crate root; `EditError`,
  `MarkerKind`, `KeyboardLayoutStatus`, `Language`, `LineAlign`, `ViewMode`,
  `Activation` and `UnderlineMode` are `#[non_exhaustive]` (external `match`
  needs a wildcard arm); `EditorOutput`, `LoadOptions`, `SymbolEvent`,
  `ContextTarget` and `HostKey` are `#[non_exhaustive]` structs (read the
  fields, build `LoadOptions` with its methods). `CodeEditor` and `EditorOutput` implement
  `Debug` (the editor never prints the document text).

Markers use zero-based line numbers, not persistent text anchors. The host
must update them after edits. Cursor columns count Unicode scalars, not bytes
or grapheme clusters. Programmatic `goto()` clamps out-of-range positions.

## API

- Document: `text()`, `set_text()`, `load_text(text, LoadOptions::new()
  .keep_scroll(..).keep_cursor(..).keep_search(..).keep_line_layers(..))`,
  `replace_text_keep_view()` (= `LoadOptions::keep_view()`), `edit()`,
  `mark_saved()`, `is_modified()`,
  `line_count()`, `revision()` (grows on every text change; a key for external
  caches), `highlight_builds()` (highlight rebuild counter, for idle diagnostics).
- Navigation and markers: `cursor()` (line, column), `goto(line, column)`
  (cursor + scroll to center), `set_cursor(line, column)` and
  `select_range(bytes)` (no scroll), `scroll_to_line(line, LineAlign)`,
  `reveal_line(line)`, `visible_line_range()`, `geometry()`,
  `selected_text()`, `set_markers(Vec<LineMarker { line, kind, message }>)`,
  `markers()`.
- Search: `editor.search` (`SearchState`: `query`, `replacement`, `options`,
  `max_matches`, `matches()`, `truncated()`), `SearchOptions { case_sensitive,
  whole_word }` (both off by default), `find_next(backwards)`,
  `replace_current()`, `replace_all()`, `refresh_search()` (recompute without
  a UI pass). `EditorConfig::search_enabled` (default `true`) turns the
  shortcuts and the built-in search bar on or off.
- Symbols: `set_spans()` (returns the dropped count), `spans()`,
  `spans_revision()`, `span_at(byte)`, `symbol_at_cursor()`, `show_with()` with
  `EditorHooks { symbol_hint(symbol, range, &mut Hint) -> bool,
  context_menu(ui, &ContextTarget) }` (`()` = no hooks). `SymbolEvent {
  symbol, range, modifiers, via: Activation }`, `ContextTarget { pos,
  offset, line, symbol, selection, in_gutter }`. `EditorConfig`:
  `symbol_underline` (`UnderlineMode`), `activate_on_double_click` (default
  `true`; on the `TextEdit` path the word may flash for one frame before the
  selection is restored), `hint_delay` (default 0.4 s), `context_menu`.
- Layers: `set_line_highlights()` / `line_highlights()`,
  `set_range_highlights()` (returns the dropped count) / `range_highlights()`,
  `set_inline_suffix()`, `set_gutter_labels()` / `gutter_labels()`,
  `MarkerKind::Custom { glyph, color }`, `EditorHooks::paint_overlay`.
  `EditorConfig`: `highlight_occurrences`, `gutter_label_min_chars` (≤ 32).
  `EditorTheme`: `occurrence`, `inline_text`, `gutter_label`. After changing a
  layer outside an event-driven frame, ask egui for a repaint.
- Breakpoints: `EditorConfig::breakpoint_clicks` (default `false`); a gutter
  click is reported in `EditorOutput::breakpoint_clicked`.
- Keys and selection: `EditorConfig::host_keys: Vec<egui::KeyboardShortcut>`,
  `EditorOutput::host_keys: Vec<HostKey>` (`#[non_exhaustive]`),
  `EditorConfig::gutter_line_select`, `EditorHooks::has_context_menu`,
  `EditorLabels::{copy, copy_line, select_all}`.
- Single-line field: `EditorConfig::single_line` (default `false`) — an address,
  bytes or expression box with the editor's highlighting: one row high, no
  gutter, wrap, search bar or scroll bars. Enter is not inserted but reported
  as `EditorOutput::submitted` (once per press; not for an Enter that ends an
  IME composition); Tab moves the focus on; line breaks in a paste become
  spaces, trailing ones are dropped. `set_text` / `edit` are not converted:
  pass a single line. For addresses keep `hex_auto_space` off (the default),
  so `6CD0000` is not split into byte pairs.
- `EditorOutput`: `response`, `changed`, `cursor`, `text_rect`, `gutter_rect`,
  `visible_rows: Vec<GutterRow { line, continuation, rect }>`,
  `visible_lines` (visible logical lines), `view` (the path actually used:
  `ViewMode::TextEdit` or `ViewMode::Virtual`),
  `breakpoint_clicked`, `invalid_tokens`, `edit_refused`, `hovered_symbol`,
  `hovered_offset` (only while the span layer is non-empty), `symbol_clicked`,
  `symbol_activated`, `context` (a right click or Menu/Shift+F10), `invalid_spans`,
  `spans_cleared`, `host_keys`, `submitted`. `changed` is
  also set in the first frame after `set_text`/`load_text`.
- Languages: `Language::builtins()` (menu order, without `Custom`), `name()`,
  `from_extension("rs")` (with or without the dot, case-insensitive),
  `from_path(..)` (also recognizes `Dockerfile`); `lang::tokenize_line(line,
  &language, state)` tokenizes one line outside the widget.
- Theme bridge: `egui_theme_kit::widgets::code_editor_theme(&palette)` (feature
  `code-editor`) fills the overlay skin, `occurrence`, `symbol_link`, `inline_text`,
  `gutter_label` and `syntax.dim` from the palette and lifts every token class to 4.5:1 on
  the pack background and on the occurrence / current-line tints (tested for all packs).
- Presets: `EditorTheme::dark()` (default) / `light()` (including `symbol_link`
  and `overlay`; `EditorTheme` stays `Eq`), `EditorLabels::russian()`
  (English by default).

### Breaking changes (unreleased)

- `Language` gained `C` and is `#[non_exhaustive]`; `TokenKind` gained
  `Function`, `Import`, `Global`, `Local`, `Param`, `Preprocessor`, `Label`, `Dim`.
- New public fields: struct literals of `SyntaxColors`, `EditorTheme`,
  `EditorConfig` and `EditorLabels` need `..preset` / `..Default::default()`
  (presets and the kit bridge are unaffected).
- `EditorOutput` is `#[non_exhaustive]`; `symbol_clicked` / `symbol_activated`
  carry a `SymbolEvent` (read `.symbol`), host keys arrive as
  `host_keys: Vec<HostKey>` (read `.shortcut`).
- Marker hints are drawn by `egui-hint` in the `EditorTheme::overlay` skin;
  `egui-hint` and `egui-popup` are new (path) dependencies.
- `set_inline_suffix` takes plain text (`InlineText`), not a `LayoutJob`.

## Boundaries

Viewing does not normalize the document: CRLF and mixed line endings retain
their original bytes. Enter uses the native TextEdit LF behavior, so editing
a CRLF file can introduce LF. File encoding and explicit line-ending conversion
belong to the application; no conversion or data truncation happens silently.

Outside `ViewMode::Virtual` this is not a virtualized large-file editor: the
entire document has layout geometry and TextEdit uses full-string undo
snapshots. Unchanged frames reuse
the completed layout; a small egui font-cache probe detects when font/atlas
changes require new geometry. Edits reuse unchanged lines' tokens and layouts,
including shifted suffixes after line insertion/deletion; only the window of
changed lines is retokenized and re-laid out. What stays linear per edit:
comparing the new text with the cached one (a memcmp of the document),
assembling the combined `Galley` (`Galley::concat`, one `Arc` clone per row),
the line index rebuild, and egui's own `TextEdit` work (it copies the text for
its undo feed and keeps up to 100 full-text undo snapshots; a programmatic
edit also clones that history because egui exposes it only by value). Initial
layout of a large document remains expensive. An editable document also retains
a saved baseline for exact dirty-state tracking (a read-only one does not; the
copy is made before the first edit after `read_only` is turned off). The search result cap is not a total RAM or
frame-time limit. For large read-only views use `ViewMode::Virtual` (see
"Virtual: замер" in [docs/IMPLEMENTATION.md](docs/IMPLEMENTATION.md) for the
release measurements and its limits: `f32` scrolling is exact up to ~10^6
lines, rows have a fixed height) and measure real editing workloads. A release harness for a ~1 MB / 24,000-line document
(`cargo test -p code-editor --release --test performance -- --ignored
--nocapture megabyte`) measured, before -> after the 2026-10-12 core audit:
cold first frame 1659 -> 731 ms, idle frame 2.06 -> 1.07 ms, keystroke frame
46.2 -> 7.4 ms, programmatic edit plus frame 77.9 -> 10.0 ms, `selected_text()`
+ `cursor()` 3.1 ms -> under 1 us per call (same host, same document). The
architecture behind these limits is in [docs/IMPLEMENTATION.md](docs/IMPLEMENTATION.md).

Folding, multicursor, LSP, regex search, annotation strips, automatic bracket
closing and bracket matching are not
implemented. Language metadata for future code actions is retained, but its
presence does not mean those actions are implemented.

`Language::Hex` highlights textual byte dumps, including separate colors for
`00`, `FF` and printable bytes. It does not restrict input or
convert text into a binary buffer. For editing actual binary data,
use `egui-hex`. Latin and other Unicode text are accepted through normal egui
input. Automatic layout changes require the opt-in setting above. Keep all UI
passes and editor/Context destruction on the same UI thread. Wrong-thread
restoration is refused rather than changing an unrelated thread's layout;
restoration failures are retried in subsequent passes. Process termination
cannot run cleanup. The coordinator owns one active editor per Context; hosts
with independent Contexts sharing an OS UI thread should coordinate layout
policy at the host level. The crate does not force English back after a manual
layout change during the same focus session.
Background viewport passes do not release another viewport's active lease.
IME tracking follows accepted input/selection transitions (including egui
0.37 middle-click PRIMARY paste and AccessKit `ReplaceSelectedText`); egui
keeps its native composition purpose private (still `pub(crate)` in 0.38.1), so upgrade
reviews must verify this adapter against the new input implementation. Reviewed for
0.38.1 (its `TextEdit` is the same as in 0.38.0): `TextEdit` now also calls `Memory::interrupt_ime` on a new primary press/click
and after a middle-click paste — the same transitions this adapter already treats as
the end of a composition. Unknown commands are handled
conservatively without guessing that composition ended.

Built-ins are lexical highlighters, not compiler parsers or semantic analyzers.
Lua follows the 5.5 lexical grammar (including `global`), with common 5.4 syntax,
long strings/comments of arbitrary bracket level, escaped newline/`\z`, numeric
hexadecimal exponents and Lua operators. Standard-library names can be shadowed
and are not labeled as reserved words. Lua 5.4 code using `global` as an ordinary
identifier gets the 5.5 keyword color. Syntax validity, escapes and symbol
resolution belong to diagnostics supplied by the application. JSON also accepts
comments for JSONC; the `.json5` mapping is approximate, not a complete JSON5
implementation. XML/HTML raw script/style bodies are not nested JS/CSS parsers.

## Custom highlighting

Implement `SyntaxDefinition`, return ordered UTF-8 byte ranges for each line and
carry a compact state through `LineState::Custom(u64)`. The initial state is
`Code`. Keep tokenization deterministic with respect to its inputs; unchanged
lines can be reused without a callback. A callable example is
[examples/custom_highlighter.rs](examples/custom_highlighter.rs):

```rust
use std::sync::Arc;
use code_editor::{CodeEditor, Language, lang::lua::LuaLang};
let mut editor = CodeEditor::new("local x = 1");
editor.config.language = Language::Custom(Arc::new(LuaLang));
```

`TokenKind` selects configurable `SyntaxColors` fields. Besides the syntax classes it has
`Function`, `Import`, `Global`, `Local`, `Param`, `Preprocessor`, `Label` and `Dim`
(`SyntaxColors::function/import/global/local/param/preprocessor/label/dim`); the presets take
their values from `egui_listing::ListingTheme` so a C pane matches a listing, and `dim` keeps
>= 3:1 contrast to the background. Custom parsers requiring
a richer state can intern immutable states behind their own `SyntaxDefinition`
and use the u64 as a handle; the application owns that cache and its retention.
Invalid callback ranges are counted and ignored. Callback panics are not caught.

UI wake-up follows egui: the application must call `ctx.request_repaint()`
when it changes a hidden editor from a worker or external event. An unfocused,
unchanged editor does not continually request repaint; focused cursor blinking
uses egui's scheduling.

## Demo and checks

```bash
cargo run -p code-editor --example code-editor-demo
cargo test -p code-editor
bash scripts/check.sh
```

The demo supports `CODE_EDITOR_SCENE=dark|light|wrap|search|readonly|empty|scroll|lua|hex|c-readonly`.
`c-readonly` is a decompiler-style C viewer: `ViewMode::Virtual`, `Function`/`Import`/
`Global`/`Local`/`Param` recolouring through the span layer, hover hint and underline,
occurrence highlight, a `▶` current-address marker with a line tint, an address column
and inline notes, host keys (`N` next address, `X` xrefs, `;` toggle a note, `Esc` clear)
with the last event in the status line, the context menu, copy and search.
`CODE_EDITOR_THEME=<pack id>` (for example `day-rider`) picks a theme pack.
Set `CODE_EDITOR_SHOT=<png-path>` to capture a native screenshot and exit.
Continuous repaint in this capture mode is deliberate and confined to the demo.

The language/token modules are adapted from the user's Dear ImGui implementation;
its license notice is retained in [NOTICE](NOTICE). Architecture and validation
are recorded in [docs/IMPLEMENTATION.md](docs/IMPLEMENTATION.md).

Optional `CodeEditor::set_admission(Some(Arc<dyn EditAdmission>))` validates proposed insertions and `edit` calls using UTF-8 byte ranges. A policy may accept a whole prefix of newly inserted text; zero nonempty insertion is a refusal. Search replacements require full acceptance. Policies stay outside syntax highlighting. `set_text` and Undo/Redo restore exact snapshots without applying admission; consumers must validate loaded documents before executing them.
