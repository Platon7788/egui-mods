# code-editor

A code editor for egui 0.37 built around `TextEdit`. It retains egui's
input, selection, clipboard, IME and undo machinery, adding syntax highlighting,
a fixed gutter, markers, navigation, and literal find/replace.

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
undo, markers, search and scroll. `mark_saved()` establishes an exact saved
baseline; undo back to that text clears the modified flag.

## Features

- Rust, Lua, Rhai, RON, JSON, TOML, SQL, YAML, XML/HTML, Markdown, x86 assembly,
  INI, Hex, Diff and Dockerfile, plus plain text.
- Stateful `SyntaxDefinition` for custom languages; multiline state propagates
  across lines. Invalid, overlapping, overflowing or non-UTF-8-boundary token
  ranges are skipped and counted in `EditorOutput::invalid_tokens`.
- Syntax results are cached until text, language, colors or font changes.
  An edit retokenizes only the window of changed lines (plus the tail until
  the carried line state converges), so the per-edit highlight cost follows the
  number of changed lines, not the document size. Mutable custom highlighters
  must call `invalidate_highlighting()`.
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
  `MarkerKind` and `KeyboardLayoutStatus` are `#[non_exhaustive]` (external
  `match` needs a wildcard arm). `CodeEditor` and `EditorOutput` implement
  `Debug` (the editor never prints the document text).

Markers use zero-based line numbers, not persistent text anchors. The host
must update them after edits. Cursor columns count Unicode scalars, not bytes
or grapheme clusters. Programmatic `goto()` clamps out-of-range positions.

## API

- Document: `text()`, `set_text()`, `edit()`, `mark_saved()`, `is_modified()`,
  `line_count()`, `revision()` (grows on every text change; a key for external
  caches), `highlight_builds()` (highlight rebuild counter, for idle diagnostics).
- Navigation and markers: `cursor()` (line, column), `goto(line, column)`,
  `selected_text()`, `set_markers(Vec<LineMarker { line, kind, message }>)`,
  `markers()`.
- Search: `editor.search` (`SearchState`: `query`, `replacement`, `options`,
  `max_matches`, `matches()`, `truncated()`), `SearchOptions { case_sensitive,
  whole_word }` (both off by default), `find_next(backwards)`,
  `replace_current()`, `replace_all()`, `refresh_search()` (recompute without
  a UI pass). `EditorConfig::search_enabled` (default `true`) turns the
  shortcuts and the built-in search bar on or off.
- Breakpoints: `EditorConfig::breakpoint_clicks` (default `false`); a gutter
  click is reported in `EditorOutput::breakpoint_clicked`.
- `EditorOutput`: `response`, `changed`, `cursor`, `text_rect`, `gutter_rect`,
  `visible_rows: Vec<GutterRow { line, continuation, rect }>`,
  `breakpoint_clicked`, `invalid_tokens`, `edit_refused`.
- Languages: `Language::builtins()` (menu order, without `Custom`), `name()`,
  `from_extension("rs")` (with or without the dot, case-insensitive),
  `from_path(..)` (also recognizes `Dockerfile`); `lang::tokenize_line(line,
  &language, state)` tokenizes one line outside the widget.
- Presets: `EditorTheme::dark()` (default) / `light()`, `EditorLabels::russian()`
  (English by default).

## Boundaries

Viewing does not normalize the document: CRLF and mixed line endings retain
their original bytes. Enter uses the native TextEdit LF behavior, so editing
a CRLF file can introduce LF. File encoding and explicit line-ending conversion
belong to the application; no conversion or data truncation happens silently.

This is not a virtualized large-file editor: the entire document has layout
geometry and TextEdit uses full-string undo snapshots. Unchanged frames reuse
the completed layout; a small egui font-cache probe detects when font/atlas
changes require new geometry. Edits reuse unchanged lines' tokens and layouts,
including shifted suffixes after line insertion/deletion; only the window of
changed lines is retokenized and re-laid out. What stays linear per edit:
comparing the new text with the cached one (a memcmp of the document),
assembling the combined `Galley` (`Galley::concat`, one `Arc` clone per row),
the line index rebuild, and egui's own `TextEdit` work (it copies the text for
its undo feed and keeps up to 100 full-text undo snapshots; a programmatic
edit also clones that history because egui exposes it only by value). Initial
layout of a large document remains expensive. A saved baseline is also retained
for exact dirty-state tracking. The search result cap is not a total RAM or
frame-time limit. Use `egui-listing` for large read-only views and measure real
editing workloads. A release harness for a ~1 MB / 24,000-line document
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
0.37.0 keeps its native composition purpose private, so upgrade reviews must verify this
adapter against the new input implementation. Unknown commands are handled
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

`TokenKind` selects configurable `SyntaxColors` fields. Custom parsers requiring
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

The demo supports `CODE_EDITOR_SCENE=dark|light|wrap|search|readonly|empty|scroll|lua|hex`.
Set `CODE_EDITOR_SHOT=<png-path>` to capture a native screenshot and exit.
Continuous repaint in this capture mode is deliberate and confined to the demo.

The language/token modules are adapted from the user's Dear ImGui implementation;
its license notice is retained in [NOTICE](NOTICE). Architecture and validation
are recorded in [docs/IMPLEMENTATION.md](docs/IMPLEMENTATION.md).

Optional `CodeEditor::set_admission(Some(Arc<dyn EditAdmission>))` validates proposed insertions and `edit` calls using UTF-8 byte ranges. A policy may accept a whole prefix of newly inserted text; zero nonempty insertion is a refusal. Search replacements require full acceptance. Policies stay outside syntax highlighting. `set_text` and Undo/Redo restore exact snapshots without applying admission; consumers must validate loaded documents before executing them.
