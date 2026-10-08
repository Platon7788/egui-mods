# code-editor

A code editor for egui 0.36.2 built around `TextEdit`. It retains egui's
input, selection, clipboard, IME and undo machinery, adding syntax highlighting,
a fixed gutter, markers, navigation, and literal find/replace.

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

- Rust, Rhai, RON, JSON, TOML, SQL, YAML, XML/HTML, Markdown, x86 assembly,
  INI, Hex, Diff and Dockerfile, plus plain text.
- Stateful `SyntaxDefinition` for custom languages; multiline state propagates
  across lines. Invalid, overlapping, overflowing or non-UTF-8-boundary token
  ranges are skipped and counted in `EditorOutput::invalid_tokens`.
- Syntax results are cached until text, language, colors or font changes.
  Mutable custom highlighters must call `invalidate_highlighting()`.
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
- Checked `edit(byte_range, replacement)` for application commands. Multiple
  programmatic edits before `show()` form one undo operation. Invalid ranges
  and read-only edits return an explicit `EditError` without changing text.
- Configurable `EditorTheme`, rounded frame, font size, wrapping and height.
  `egui-theme-kit` feature `code-editor` provides `widgets::code_editor_theme`
  and `WidgetThemes::code_editor`. English/Russian search labels and custom labels.

Markers use zero-based line numbers, not persistent text anchors. The host
must update them after edits. Cursor columns count Unicode scalars, not bytes
or grapheme clusters. Programmatic `goto()` clamps out-of-range positions.

## Boundaries

Viewing does not normalize the document: CRLF and mixed line endings retain
their original bytes. Enter uses the native TextEdit LF behavior, so editing
a CRLF file can introduce LF. File encoding and explicit line-ending conversion
belong to the application; no conversion or data truncation happens silently.

This is not a virtualized large-file editor: the entire document has layout
geometry and TextEdit uses full-string undo snapshots. Unchanged frames reuse
the completed layout; a small egui font-cache probe detects when font/atlas
changes require new geometry. Edits reuse unchanged lines' tokens and layouts,
including shifted suffixes after line insertion/deletion. Scanning the document
and assembling the combined layout after edits still take linear work. Initial
layout of a large document remains expensive. A saved baseline is also retained
for exact dirty-state tracking. The search result cap is not a total RAM or
frame-time limit. Use `egui-listing` for large read-only views and measure real
editing workloads. See the paired pilot and its limits in
[docs/IMPLEMENTATION.md](docs/IMPLEMENTATION.md).

Folding, multicursor, LSP, regex search, annotation strips, automatic bracket
closing, bracket matching and automatic OS keyboard-layout changes are not
implemented. Language metadata for future code actions is retained, but its
presence does not mean those actions are implemented.

`Language::Hex` highlights textual byte dumps, including separate colors for
`00`, `FF` and printable bytes. It does not restrict input, uppercase digits,
insert spaces after bytes, or convert text into a binary buffer. The source
editor's `hex_auto_uppercase`, `hex_auto_space` and `force_english_on_focus`
options are not part of this initial port. For editing actual binary data,
use `egui-hex`. Latin and other Unicode text are accepted through normal egui
input; switching the operating system keyboard layout belongs to an explicit
platform integration.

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

The demo supports `CODE_EDITOR_SCENE=dark|light|wrap|search|readonly|empty|scroll`.
Set `CODE_EDITOR_SHOT=<png-path>` to capture a native screenshot and exit.
Continuous repaint in this capture mode is deliberate and confined to the demo.

The language/token modules are adapted from the user's Dear ImGui implementation;
its license notice is retained in [NOTICE](NOTICE). Architecture and validation
are recorded in [docs/IMPLEMENTATION.md](docs/IMPLEMENTATION.md).
