# egui-fonts

Font manager for [egui](https://github.com/emilk/egui) 0.38: a catalog of fonts
embedded **only when you enable their cargo feature**, a `FontSet` builder and one
`install(&ctx, &set)` call.

`default = []`: with no features the crate embeds not a single byte of font
(`catalog()` is empty, `catalog_total_bytes() == 0`). The optional feature `bidi` adds a
UAX #9 layer: `bidi::layout` lays out logical text with epaint and reorders each wrapped row
(editable in a `TextEdit`, right-aligned RTL paragraphs), `bidi::visual` turns a string into
one egui draws in visual order (see "Bidirectional text"; egui 0.38 has no bidi of its own).

```rust,ignore
use egui_fonts::{FontSet, UiFont, MonoFont, Script, Cjk, Emoji, install};

let report = install(&ctx, &FontSet::new()
    .ui(UiFont::Inter)            // compile error unless feature `ui-inter` is on
    .mono(MonoFont::JetBrains)
    .scripts([Script::Hebrew, Script::Arabic])
    .cjk(Cjk::Jp)
    .emoji(Emoji::Color))?;
println!("{} bytes embedded", report.embedded_bytes);
```

## How fonts reach egui

- **UI and monospace fonts** go first into `Proportional` / `Monospace`
  (`Context::add_font`, `FontPriority::Highest`), before egui's own defaults.
  Bold, medium and italic faces are separate named families (`ui_family(Style::Bold)`,
  `mono_family(..)`); `heading_family()` is the family for headings (assign it to
  `TextStyle::Heading` yourself — `install` never touches the style).
- **Scripts, CJK, symbols, emoji** are fallbacks served by one `FontProvider`:
  egui asks only for a character no earlier face has, the provider looks at the
  `cmap` of the selected faces (via `skrifa`, already in the tree) and egui parses
  that file on first use. Order: your own fallback fonts, scripts, CJK, characters
  that Unicode presents as emoji by default (U+1F000+ and the 60 BMP code points with
  `Emoji_Presentation=Yes`, such as `⚡ ⭐ ✅`), symbols, then the remaining emoji
  codepoints (never Latin-1: emoji fonts contain digits and `#`/`*`). This order
  decides the *first* discovery only: egui appends a discovered face to the family
  chain, and later characters are answered by any face already in the chain
  (see Limits).
- `Context::set_fonts` wipes `FontDefinitions`, so it also removes the UI and
  monospace fonts; the provider (fallbacks, named families) survives. To replace the
  definitions and keep the primary faces use
  `egui_fonts::set_fonts(&ctx, &set, definitions)` (one step, no duplicate names).
  A plain `ctx.set_fonts` followed by `install` in a frame where text was already laid
  out loses the primary faces until the next `install`: egui applies the new
  definitions only at the start of the next pass. `FontSet::apply_to` fills your own
  `FontDefinitions` when there is no `Context` yet.
- `install` is atomic (files are read and validated first, an error leaves the
  context untouched), idempotent and asks for at most one repaint, when the provider
  is added. Installing a different set replaces the provider answers; the previous
  primary font stays behind the new one (`add_font` cannot remove).

## Caching

Calling `install` every frame with the same set is cheap: the set is compared by
pointer (a clone of a `FontSet` shares its `Arc`) or by value without allocating, the
primary faces are checked by name in egui's definitions, and the report comes back
as a clone of `Arc` slices. Measured by `repeated_install_of_the_same_set_does_not_allocate`
(debug build): 0 allocations and about 3 µs per call (was 18 allocations, 18 µs).

- Embedded faces are built once per **process** (`LazyLock`), shared by every
  context, window and set; the font bytes are the `&'static` data of `include_bytes!`
  and reach egui as a clone of one `Arc`, never copied.
- The cmap of each face is prepared once (a ready `Charmap` over the static bytes, an
  index of the chosen subtable for application bytes): a provider request is a lookup
  without allocations. egui itself asks at most once per (family, character) and
  remembers misses. Worst case, a character no face has, over all 31 fallback entries
  of the `demo` features: about 15 µs in release, the same as before within noise; in a
  debug build 136 µs, was 754 µs.
- `FontSource::File` is read and validated once per **context**; switching sets back
  and forth does not touch the disk. The file is re-read only when its size or
  modification time changed, and only when a set is (re)built: re-installing the same
  set never stats the file. For an explicit reload, install a set with the new bytes
  (`FontSource::Bytes`). A cached file whose bytes nobody uses any more (not in the current
  set, not in egui's definitions) is dropped on the next cache miss, so browsing many font files
  does not keep them all in memory. Paths that are not regular files, and files over 4 GiB
  (OpenType offsets are 32-bit), are refused with `FontError::Io` before reading. Share one file between several contexts by reading it
  yourself into an `Arc<[u8]>` (`FontSet::bytes`).
- `FontSet` and `InstallReport` are `Send + Sync`; the provider reads its
  configuration through an atomic generation check and an `Arc`, with no locks on the
  request path; there is no global mutable state (the only statics are the immutable
  catalog and its faces).

## Sources

`FontSource`: `Embedded(id)` (the typed enums produce it), `File(path)` (read
synchronously in `install`), `Bytes(Arc<[u8]>)`, `Static(&'static [u8])`.
`FontSet::file/bytes/static_bytes(Role, ..)`. Errors are values (`FontError`:
`NotCompiledIn`, `Io`, `Parse`). Feature `system-fonts` adds
`FontSet::system_fallback(true)` (`egui_system_font_provider`, same versions as
`egui-host`; do not combine with `egui_host::fonts::install`); feature `icons`
adds `FontSet::icons(true)` (the `egui-icons` provider, its font is not duplicated).

## Features and sizes

Sizes are the font files embedded by the feature (MiB, from `assets/CATALOG.md`);
the release-binary delta is in "Measured binary size" below. Nothing is enabled by default and
there is deliberately no "everything" feature (all fonts: 28.1 MiB).

| Feature | MiB | Notes |
|---|---|---|
| `ui-inter` / `ui-roboto` / `ui-plex-sans` / `ui-noto-sans` | 1.59 / 1.14 / 0.58 / 1.59 | Regular, Medium, Bold (+ Italic for Inter) |
| `mono-jetbrains` / `mono-fira-code` / `mono-plex` / `mono-source-code` / `mono-cascadia` | 0.53 / 0.58 / 0.33 / 0.40 / 1.15 | Regular + Bold; Fira Code and Cascadia have ligatures |
| `script-hebrew` `-arabic` `-devanagari` `-thai` `-armenian` `-georgian` `-bengali` `-tamil` | 0.13 / 0.54 / 0.53 / 0.14 / 0.07 / 0.08 / 0.17 / 0.11 | Noto Sans; glyphs and contextual shaping; word order of RTL text: feature `bidi` |
| `cjk-sc` / `cjk-tc` / `cjk-jp` / `cjk-kr` | 1.83 / 1.63 / 1.78 / 1.68 | GB 2312 / Big5 L1 / JIS X 0208 / KS X 1001 subsets, one weight |
| `symbols` / `symbols2` / `math` / `nerd` | 0.25 / 1.18 / 0.97 / 0.60 | `nerd`: subset with MIT/OFL glyph sets only (no Font Awesome, Codicons, Material Design) |
| `emoji-mono` | 0.85 | tinted by the text colour |
| `emoji-color` / `emoji-color-flags` | 2.90 / 4.80 | COLRv1; enable `epaint/color_fonts` |
| `system-fonts`, `icons` | 0 | optional dependencies, no fonts |
| `bidi` | 0 | `egui_fonts::bidi`: UAX #9 (`unicode-bidi`, Unicode 16.0), a bracket-mirroring table, `layout`/`layouter` on `Galley` and `visual` on strings; not in `default`: without it no dependency and no code |

Group aliases (not in `default`): `recommended` = `ui-inter` + `mono-jetbrains`
(2.12 MiB); `scripts-non-cjk` = the eight Noto scripts (1.77 MiB); `cjk-all` = four
regions (6.92 MiB); `symbols-all` = four symbol fonts (3.00 MiB).

Several CJK regions share Han ideographs: pick the region with `FontSet::han(Cjk)`;
without it the first in catalog order (sc, tc, jp, kr) wins and
`InstallReport::warnings` says so. Kana always comes from `cjk-jp` when present.

## Measured binary size

`cargo build --release -p egui-fonts --example size-probe --features ...` (workspace
release profile: thin LTO, `strip = "symbols"`), the size of
`target/release/examples/size-probe.exe` on Windows; the probe installs one UI font,
one monospace font and everything else the features provide. The baseline is egui
without any `egui-fonts` font feature (it still carries egui's own default fonts, which
the dev-dependency `eframe` turns on; the same in every row, so the deltas are clean).
Delta = the difference of two builds.

| Build (`--features`) | exe, bytes | exe, MiB | delta, bytes | delta, MiB | against |
|---|---:|---:|---:|---:|---|
| baseline (none) | 4 321 792 | 4.12 | | | |
| `recommended` | 6 544 896 | 6.24 | 2 223 104 | 2.12 | baseline |
| `recommended,scripts-non-cjk` | 8 406 016 | 8.02 | 1 861 120 | 1.77 | `recommended` |
| `recommended,cjk-all` | 13 801 984 | 13.16 | 7 257 088 | 6.92 | `recommended` |
| `recommended,emoji-color-flags` | 12 098 560 | 11.54 | 5 553 664 | 5.30 | `recommended` |
| `demo` (every font)¹ | 34 337 792 | 32.75 | 29 997 568 | 28.61 | baseline¹ |

¹ Re-measured after the review removed Material Design Icons from the `nerd` subset
(1.87 → 0.60 MiB), against a baseline rebuilt at the same time: 4 340 224 bytes (the
code of the cached install path is about 18 KB bigger). The other rows predate that
change and do not contain `nerd`.

The deltas match the font files in the table above to within the code size, except
colour emoji: the COLRv1 font is 4.80 MiB, the group costs 5.30 MiB, because
`epaint/color_fonts` pulls in `vello_cpu` and `png` (about 0.5 MiB of code). The
`system-fonts` source adds fontique and the OS provider but no fonts.

First-use cost of a big face, measured by the same probe (release, one UI thread, the
first frame that lays out and tessellates the text, then the same frame again; three
runs): `你好世界 漢字 かな 한글` 0.7-1.5 ms (three CJK faces parsed) against 0.02-0.04 ms
afterwards; `😀🚀🎉` in colour 1.3-1.7 ms against 0.02-0.03 ms afterwards. This is
far below one 60 Hz frame (16.7 ms). The probe measures the CPU side (parse, shaping,
rasterisation into the atlas), not the GPU upload of the atlas.

**Warm-up: measured, no API.** Would a splash-screen warm-up (one character of every
selected face laid out before the first real frame) help? `size-probe [mode]` compares, in
release (five runs each, medians, `recommended,scripts-non-cjk,cjk-all,emoji-color-flags`,
first frame after the install settled):

| Before the frame | cost of the warm-up | first CJK frame | first emoji frame |
|---|---:|---:|---:|
| nothing (`cold`) | | 0.93 ms | 1.21 ms |
| `has_glyph` of one character per face, `Proportional` | 0.43 ms | 0.69 ms | 0.72 ms |
| the same in `Proportional` and `Monospace` | 0.83 ms | 0.67 ms | 0.90 ms |
| `layout_no_wrap` of one character per face | 1.24 ms | 0.64 ms | 0.87 ms |
| `layout_no_wrap` of the very strings of the frame (ceiling) | 1.22 ms | 0.24 ms | 0.35 ms |

Parsing a face is cheap in release (about 0.1 ms each); most of the first-use cost is shaping
and rasterising the *glyphs* of the actual text, which a one-character warm-up cannot take
over (0.2-0.5 ms gained of about 1 ms), and even the ceiling only moves 0.7-0.9 ms out of a
frame while paying 1.2 ms elsewhere. Debug builds show 8-19 ms first-use frames, and a
one-character warm-up leaves them within noise (6-21 ms after it). So `egui-fonts` has no
`warm_up`. An app that still sees a hitch (debug builds, slow software rendering) can warm
its **own** strings once, which is what actually helps:

```rust,ignore
// After the first frame (Fonts exist) and the first frame after `install` (the provider is live):
ctx.fonts_mut(|f| {
    f.layout_no_wrap("你好世界".into(), egui::FontId::proportional(14.0), egui::Color32::WHITE)
});
```

Side finding: the `Monospace` family names its faces differently from `Proportional`
(`...:m` / `...:u`, different `y_offset_factor`), so egui parses the bytes of a fallback face
again for the first character used in `Monospace`.

## Bidirectional text (feature `bidi`)

egui 0.38 (epaint) has no UAX #9. It cuts the text into runs **by font face**, shapes each
run with `harfrust` in the direction of the run's first script letter (Hebrew/Arabic: right
to left, everything else: left to right) and places the runs left to right. So the letters
of one RTL word come out right, but the words of a phrase, digits, brackets and mixed
RTL/LTR lines do not (test `rtl_order_without_bidi`). `egui_fonts::bidi` has two paths.

| | `bidi::layout` / `bidi::layouter` (**preferred**) | `bidi::visual` / `visual_in` |
|---|---|---|
| level | `Galley`, *after* layout | string, *before* layout |
| wrapping | logical text is wrapped by epaint, then each row is reordered (UAX #9 L1/L2 act on lines) | wrong: the paragraph is reordered whole, then wrapped |
| `TextEdit` | yes: the buffer stays logical, cursor/typing/keys work | no |
| RTL alignment | built in (`align_rtl_paragraphs`) | by hand |
| primary font with Hebrew/Arabic | refuses lines whose first letter is RTL (one RTL run), never garbles (oracle-checked) | garbles (warning at `install`) |
| refusals | explicit (`Outcome::Refused(Refusal)`, egui's own layout is returned) | none |

### `bidi::layout` (Galley layer)

```rust,ignore
use egui_fonts::bidi::{self, BidiOptions, Outcome};

// Label / painter: a ready Arc<Galley>.
let laid = bidi::layout(ctx, egui::text::LayoutJob::simple(text, font, color, wrap_width),
                        &BidiOptions::default());      // base: Auto, align_rtl_paragraphs: true
ui.label(laid.galley);
if let Outcome::Refused(why) = &laid.outcome { /* egui's own layout was used: `why` says why */ }

// TextEdit: the buffer is the logical string.
let mut layouter = bidi::layouter(BidiOptions::default(), egui::FontId::proportional(16.0), color);
ui.add(egui::TextEdit::multiline(&mut text).layouter(&mut layouter));

// Single-line field: `layouter` would wrap (TextEdit passes a finite width even here).
let mut single = bidi::singleline_layouter(BidiOptions::default(), egui::FontId::proportional(16.0), color);
let align = if bidi::base_direction(&name) == bidi::Direction::Rtl { egui::Align::RIGHT } else { egui::Align::LEFT };
ui.add(egui::TextEdit::singleline(&mut name).layouter(&mut single).horizontal_align(align));
```

How it works (measured, Ruling B8 in `.xflow/changes/egui-fonts-bidi-galley/design.md`):

1. The `LayoutJob` goes to epaint as is: wrapping, shaping and kerning are epaint's, and
   `job.text` stays logical, so every cursor, selection and buffer index of `TextEdit` is a
   logical one.
2. epaint 0.37 does **not** give one `Glyph` per `char` for RTL runs: the glyphs of an RTL run
   come in visual order and `layout_shaped_run` appends zero-width duplicate glyphs after the
   run (`glyphs.len() > chars().count()`; e.g. `abc שלום עולם def` has 17 chars and 23 glyphs).
   The layer reads that structure back from the text (checking itself), rebuilds every `Row`
   with exactly **one glyph per character in logical order** (what `TextEdit` assumes) and
   moves the quads of the baked row mesh (all four vertices of a glyph: italic, colour emoji
   and mark glyphs included) to the visual order of each wrapped row.
3. Levels are UAX #9 X1-I2 per paragraph, L1 (trailing spaces of a line) and L2 per row;
   grapheme clusters and ligatures (`لا`) move whole. Mirrored characters (brackets) take the
   quad of their mirror glyph from a probe layout in the same format.
4. An RTL paragraph is right-aligned (`PlacedRow::pos.x`, `Galley::rect`/`mesh_bounds`
   recomputed): to the wrap width, or without wrapping to the widest row.
5. The result is cached per `Context` (64 entries, keyed by epaint's own cached `Arc<Galley>`
   plus the options, so a repeat call does no work of its own and a changed atlas/ppp/fonts/text
   misses). An entry whose epaint galley epaint has already evicted is dropped on the next miss,
   so typing in a large `TextEdit` does not pin old layouts of the whole document. Text with no
   RTL character, no explicit control and `Base != Rtl` returns epaint's `Arc<Galley>` untouched
   (`Outcome::Unchanged`); in mixed text, paragraphs without RTL keep epaint's `Arc<Row>`.
6. `pixels_per_point` other than 1: quads move by whole physical pixels (the sub-pixel phase of
   every quad equals epaint's own), right-aligned rows sit on the pixel grid (test at 1.25, 1.5,
   2).

Cursor, selection and mouse - what is exact, what is approximate, what is wrong:

- **Exact:** the caret drawn for a logical index (`Row::x_offset(i)` is the boundary before
  character `i`: the left edge of an LTR character, the right edge of an RTL one); typing,
  Backspace, Home/End (logical start/end of the row; for RTL right/left), Shift+arrows;
  the colour of selected text (per logical glyph); the selection rectangle in a purely LTR or a
  purely RTL row.
- **Approximate:** in a mixed row the selection is **one** rectangle between the two end
  boundaries (egui paints one rectangle), not the set of visual segments; test
  `bidi_textedit_selection_in_a_mixed_row_is_one_rectangle`.
- **Arrow keys move the logical index** (egui: Left = index - 1), so in an RTL row Left moves
  the caret to the visual right. Visual arrow movement needs egui.
- **Wrong in RTL (cannot be fixed outside egui):** mouse hit-testing and **Up/Down arrows**.
  Both go through `Row::char_at`, which returns the first glyph whose centre is right of the
  pointer: for any glyph positions and widths it is monotone in x, while in RTL text the
  logical index *decreases* to the right (glyph order must stay logical for the caret and
  typing). A click in an RTL word lands on a word boundary (measured: the logical start of the
  row), dragging a selection through RTL text is coarse, and Up/Down from the middle of an RTL
  word land on a boundary (tests `bidi_textedit_pointer_behavior_is_recorded`,
  `bidi_textedit_vertical_arrows_share_the_hit_test_limit` record it and fail if egui ever
  fixes it). Patching the selection after `TextEdit::show` does not help: egui has already
  painted its own hit and repeats it every frame of a drag (proof: Ruling B9). Clicks and
  vertical arrows in LTR text are as usual.
- The caret at the very end of an RTL row is drawn at the right edge (`x_offset(len)` is
  `row.size.x`), visually the start of an RTL line.
- Delete, Shift+End, copy (a logical substring) and IME preedit/commit work on logical
  indices (`bidi_textedit_delete_copy_ime_and_accesskit`).
- AccessKit: each `TextRun` value is the logical text of the row and the selection uses logical
  indices, so a screen reader reads logical order. egui always declares the run left-to-right
  and takes character positions from `Glyph::pos.x`, which for an RTL character is its right
  edge, so per-character boxes (magnifier highlight) are shifted by one glyph width.

Refusals (`Outcome::Refused(Refusal)`; the returned galley is epaint's own layout and
`Refusal` implements `Display`): `max_rows` elision, `justify`, `halign` other than left,
section background / underline / strikethrough (drawn from logical glyph positions, not
moved), `leading_space`, `break_on_newline = false`, paragraph separators other than `\n`,
and `GlyphStructure` - the glyphs of a row do not match the text, or cannot be moved into a
correct picture. The common causes: a word wider than the wrap width is broken by epaint in
the middle of an RTL run; the primary font contains Hebrew/Arabic and epaint joins several
words into one run (embedded `mono-cascadia`, system Arial); Hebrew letters touching Arabic
ones with no separator; a combining mark after a space; a ZWJ inside an Arabic word; an LTR
ligature on an RTL level (`שלום -> עולם`: Inter draws `->` as one arrow glyph, and moving it
would show the arrow pointing the wrong way; in LTR text the arrow stays), and likewise the
`calt` ligatures of programming fonts on an RTL level (Cascadia Code, Fira Code, JetBrains
Mono: `<$`, `=>` are an empty spacer glyph plus one glyph drawn over both cells). ZWNJ inside a
Persian word (`می‌خواهم`) is handled. Measured with Cascadia: `abc שלום def` is reordered
correctly (the run starts with Latin, so epaint lays the Hebrew out as characters), while
`שלום עולם` and `שלום abc עולם` are refused - epaint then draws a pure RTL phrase right on
its own, but a mixed one wrongly. On dense random strings (every hard class mixed together,
1-3 sections, Inter and monospace, three base directions, two widths) 55% of layouts are
reordered and 42% refused; on a corpus of real phrases only the classes above are refused.

### `bidi::visual` (string layer)

```rust,ignore
use egui_fonts::bidi::{self, Direction};

ui.label(bidi::visual("שלום עולם"));                  // Cow<str>: draw this, not the logical string
ui.label(bidi::visual_in("Hello!", Direction::Rtl));  // force the direction (an RTL interface)
let dir = bidi::base_direction("مرحبا");               // Direction::Rtl: align the paragraph yourself
```

- `visual(&str) -> Cow<str>` works per paragraph (split at `\n`, `\r`, U+2029, ...); the base
  direction is the first strong character (P2-P3). A string without any R/AL/AN character,
  any character of an RTL block (Persian digits `۱۲۳` are shaped right to left by egui even in
  LTR text) or explicit control comes back as `Cow::Borrowed` after one cheap scan, no
  allocation.
  `visual_in(text, Direction)` forces the direction of every paragraph, `base_direction(text)`
  tells the first paragraph's direction (for alignment).
- Levels follow UAX #9 through `unicode-bidi` 0.3.18 (Unicode 16.0): explicit embeddings,
  overrides and isolates (LRE RLE LRO RLO PDF LRI RLI FSI PDI, LRM RLM ALM), numbers inside
  RTL, punctuation, bracket pairs (BD16). Reordering (L1/L2) is implemented here; brackets and
  other mirrored characters are mirrored (L4) from `Bidi_Mirroring_Glyph` (BidiMirroring.txt
  16.0, 428 pairs, generated by `tools/gen_bidi_mirror.py`). The bidi control characters are
  dropped from the result: they draw nothing.
- **Why the result is not a plain visual-order string.** egui already shapes a run of RTL
  letters right to left, so in the result every group of RTL letters of one script keeps its
  **logical** letter order and only the order of the groups (words, digits, spaces, brackets)
  is the visual one: egui reverses each RTL run, `visual` reverses the runs. This is right when
  the RTL letters live in another face than spaces, digits, punctuation and Latin letters:
  true for every embedded UI font and egui's own defaults (the scripts arrive as fallback
  faces, `script-hebrew`, `script-arabic`). A group made only of Common-script characters of an
  RTL block (`،؟`, tatweel, Siyaq numbers) is shaped left to right by `harfrust` and is not
  reversed. A grapheme cluster (a base with marks, `👍🏽`, `❤️`, a ZWJ sequence) stays whole
  and in logical order at any level (L3), because epaint splits text by clusters.
- Honest limits of the string layer: no editing (character indices are not the logical ones),
  wrapping is wrong (the *visual* string is wrapped, so a wrapped RTL paragraph gets the end of
  the text on its first row), alignment is yours, and a primary font that itself contains
  Hebrew/Arabic (a system Arial, the embedded `mono-cascadia`) makes the result wrong - with the
  `bidi` feature `install` says so in `InstallReport::warnings` (role and font named). For all
  of this use `bidi::layout`.

### Conformance and safety

- `bidi_character_test` checks the character order (levels, L1, L2) against the official
  `BidiCharacterTest.txt` of Unicode 16.0. A sample of 1835 of its 91 707 lines is in
  `tests/data/` and always runs; `BIDI_CHARACTER_TEST=<path>` runs the whole file (it passes,
  91 707 of 91 707). `bidi_visual_matches_glyph_positions_in_galley` (string layer) and
  `bidi_layout_matches_expected_visual_order` (Galley layer) check real glyph positions of an
  egui `Galley` on Hebrew and Arabic phrases, digits, Arabic-Indic digits, brackets,
  punctuation and Hebrew next to Arabic. `bidi_layout_order_matches_an_independent_oracle`
  checks every reordered layout of random multi-section jobs against an independent oracle:
  the order of `unicode-bidi`'s own per-line reordering, with each quad identified by its
  texture coordinates in epaint's layout (not by the layer's own glyph characters):
  0 mismatches on 8 487 reordered layouts with Inter and 787 with Cascadia Code as the primary
  monospace font (`BIDI_FUZZ_N=8000`, 16 000 jobs each; 300 jobs by default), and
  `bidi_layout_realistic_corpus_matches_the_oracle` does the same on real phrases.
- Safety: time and memory are linear (the algorithm caps explicit nesting at 125 levels and the
  bracket stack at 63), and there are no panics on 30 000 random strings (string layer) and
  800 random layouts with controls, marks, brackets, emoji and newlines (Galley layer; tests
  `random_strings_never_panic_and_keep_characters`, `bidi_layout_random_strings_never_panic`,
  `bidi_layout_hostile_input_is_safe`).

![bidi scene: the logical string as egui draws it, bidi::visual, bidi::layout; narrow-column wrapping; an editable RTL field](docs/assets/bidi.png)

Other limits:

- **Hebrew touching Arabic without a separator** is two groups only when the two scripts live
  in different faces (string layer; the Galley layer refuses a row it cannot match).
- Not checked: a system font as `Role::Ui` other than Arial, a real IME and a real screen
  reader (only `Ime` events through the test rig and the AccessKit tree update), a live window
  of `egui-host` (the demo scene was checked on `eframe` screenshots only).

## Sharpness

`FontSet::sharpness(Role, Sharpness)` picks how hard glyphs are fitted to the
pixel grid, separately for `Role::Ui`, `Role::Mono` and `Role::Heading`:

| Mode | Stems | Cost |
|---|---|---|
| `Egui` (default) | the font's own instructions, fractional glyph positions | soft vertical stems at 100 % |
| `Crisp` | auto-hinter, both axes, whole-pixel positions | thinner stems, uneven gaps in proportional text, weights may diverge at 125 % |
| `Soft` | no hinting | true shapes, softest edges |

Most bundled fonts carry ttfautohint instructions, which fit vertically only:
for them `SmoothHinting::preserve_linear_metrics` changes nothing, so `Crisp`
hands them to the auto-hinter. Call `install` again with a changed set to
switch at run time (a setting, a new screen scale); it applies to the whole
`Context`. Compare modes on your own fonts, without a window:
`cargo run -p egui-fonts --example sharpness-probe -- <out dir> <ui.ttf> <mono.ttf>`.

## Demo and screenshots

`cargo run -p egui-fonts --example fonts-demo --features demo --release` (the example
needs the `demo` feature, i.e. every font; without it `--all-targets` skips the demo).
Scenes: `FONTS_DEMO_SCENE=ui|mono|scripts|bidi|cjk|emoji|symbols|mixed|align|report`;
`FONTS_DEMO_SHOT=<png>` saves the window and exits; `FONTS_DEMO_EMOJI=off|mono|color|flags`,
`FONTS_DEMO_HAN=sc|tc|jp|kr`, `FONTS_DEMO_NODEFAULTS=1` (drop egui's own fonts),
`FONTS_DEMO_PPP=<scale>`. The toolbar switches UI/mono fonts, the Han region, emoji
and symbol sets and applies the new set with `egui_fonts::set_fonts`.

![scripts](docs/assets/scripts.png)

![emoji](docs/assets/emoji.png)

![vertical alignment: HxH + a sample of each group, red lines = cap height and baseline of H](docs/assets/alignment.png)

What the screenshots show (checked by eye and by pixel rows): every script of the table
draws real glyphs (no tofu); within one RTL word the letters run right to left; colour
emoji keep their colours under a red text colour while monochrome ones are tinted; the
fallback faces sit on the baseline of the primary one within about 1 px at 26 px, so the
starting `FontTweak::y_offset_factor` values were kept.

## Limits

- **No bidirectional text (UAX #9) in egui 0.38.** The letters of one RTL word are
  shaped right to left (`שלום`, `مرحبا` with Arabic joining forms are correct), but words
  of a phrase and mixed RTL/LTR text are laid out left to right (`שלום עולם` shows
  `שלום` on the left), wrapping, alignment and the cursor are LTR. Test
  `rtl_order_without_bidi`. The feature `bidi` fixes this: `bidi::layout` reorders the rows after
  wrapping (editable, right-aligned RTL paragraphs; see "Bidirectional text" for what stays
  approximate: mouse hit-testing in RTL text, selection in mixed rows).
- **Colour emoji:** drawn in colour only with `epaint/color_fonts` (the `emoji-color*`
  features enable it); test `color_emoji_glyphs_are_color`. Characters with
  `Emoji_Presentation=Yes` (`⚡ ⭐ ✅`, everything from U+1F000) go to the emoji font
  first; text-default characters (`❤ ⚠ ↔ ☀`) go to `symbols`/`symbols2` when those
  are enabled, as Unicode prescribes without U+FE0F. U+FE0F itself cannot be honoured:
  egui asks the provider once per (family, first character) and caches the answer.
  The family
  sequence `👨‍👩‍👧` with `emoji-color*` draws as a boxed glyph (a COLRv1 rendering
  defect of the current `vello_cpu`, open in `docs/NEXT.md`); `emoji-mono` draws it
  correctly.
- **Characters that the primary font itself has win.** Inter, Fira Code, JetBrains Mono
  and Source Code Pro carry their own Private Use glyphs in U+E0A0..U+E0B3 (powerline
  arrows); `nerd` only answers for what the primary face lacks. For the powerline set
  use a monospace primary font and look at the `align` scene.
- **The first discovered face wins later characters too.** egui appends a face found
  by the provider to the family chain and looks there first next time, so once, say,
  `symbols2` joined the chain for `⠁`, a later `⚡` is drawn by `symbols2` if it has the
  glyph, even though the provider would answer with the emoji font. The provider order
  above decides only characters that no face in the chain has. To pin a character to a
  face, put that face first (`Role::Fallback`, your own file) or leave the competing set
  out.
- **`icons` together with `nerd`:** the egui-icons font (Material Symbols) and the Nerd
  subset share Private Use code points (1053 of the 1560 Nerd code points, including the
  powerline arrows). The icons provider puts its font into `Proportional`/`Monospace` up
  front, so there those Nerd glyphs are shadowed; `InstallReport::warnings` says so.
- **egui's own fonts** (`default_fonts`: Ubuntu-Light, Hack, emoji icons) stay in
  `FontDefinitions` behind ours. To drop them:
  `egui_fonts::set_fonts(&ctx, &set, FontDefinitions::empty())`; the demo's "no egui
  fonts" checkbox does exactly this.
- Vertical alignment of mixed faces uses starting `FontTweak::y_offset_factor` values
  (`start_tweak(id)`), confirmed on the `align` scene: Hebrew, Arabic, Thai, Armenian,
  Georgian, Han/Kana/Hangul and the symbol sets sit within 1 px of the baseline at 26 px
  for both Inter and JetBrains Mono; powerline arrows are taller than the line by design.
- Licences: code MIT OR Apache-2.0; fonts keep their own (OFL-1.1; the `nerd` subset is
  `MIT AND OFL-1.1`) — see `NOTICE` and `assets/<family>/LICENSE*`. The test
  `notice_matches_every_font_file_by_size_and_sha256` checks every font file against its
  `NOTICE` row (size, SHA-256) and that every family has a licence file.

## Updating bundled fonts

Binary fonts under `assets/` change in git only for a real upstream version update:
every re-commit of a font file adds roughly its size to the repository history for good
(re-subsetting or re-instancing without an upstream change counts as one too). To update a font:

1. Replace the file under `assets/<family>/` (and, if the licence text changed, its
   `LICENSE*`).
2. Recompute its SHA-256 (and size) and update the matching row in `NOTICE`, including the
   upstream version in the row.
3. Update `assets/CATALOG.md` and `assets/SUBSETS.md` (sizes, code-point counts, the
   `Modifications:` description) and, if the file size changed, the size rows in this README
   and the corresponding entries in `src/catalog.rs`.
4. Run `cargo test -p egui-fonts`; the test
   `notice_matches_every_font_file_by_size_and_sha256` must pass (every font file matches its
   `NOTICE` row by size and SHA-256, every family has a licence file).
5. State the upstream version in the commit message and in `CHANGELOG.md`.

## With `egui-host`

`egui-host` feature `fonts`: `HostConfig::new("app").fonts(FontSet::new().ui(UiFont::Inter))`
calls `install` once per context before `create` and the first frame; an install error is
logged (`tracing::error!`) and the window starts with egui's own fonts. The report or the
error reaches the application as `CreationContext::fonts()`, so an app that cannot run
without its font decides itself. The fonts themselves
are chosen by `egui-fonts` features that the application enables on its own dependency.
Do not combine `FontSet::system_fallback(true)` with `egui_host::fonts::install`: that
is two system providers (the host never installs system fonts itself).

Live check in a real host window (`egui-host/examples/fonts_live.rs`, Windows, DX12/WARP;
`FONTS_LIVE_PPP`, `FONTS_LIVE_SHOT=<png>`):

```text
cargo run -p egui-host --release --example fonts_live --features fonts,egui-fonts/ui-inter,egui-fonts/mono-jetbrains,egui-fonts/scripts-non-cjk,egui-fonts/cjk-all,egui-fonts/emoji-color-flags,egui-fonts/symbols-all
```

At `pixels_per_point` 1.0, 1.5 and 2.0 every one of the 306 sample characters finds a face (the
example prints `tofu=0`; its probe also reports the missing glyph of a feature that was left
out), the text is sharp, and the Latin, Hebrew, Arabic, CJK, symbol and emoji glyphs of one line
share a baseline within about 1 px (screenshots checked by eye and in 2-3x crops).

![egui-host window at pixels_per_point 1.5](docs/assets/host-live-1.5.png)
