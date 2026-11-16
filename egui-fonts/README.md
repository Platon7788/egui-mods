# egui-fonts

Font manager for [egui](https://github.com/emilk/egui) 0.37: a catalog of fonts
embedded **only when you enable their cargo feature**, a `FontSet` builder and one
`install(&ctx, &set)` call.

`default = []`: with no features the crate embeds not a single byte of font
(`catalog()` is empty, `catalog_total_bytes() == 0`).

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
| `script-hebrew` `-arabic` `-devanagari` `-thai` `-armenian` `-georgian` `-bengali` `-tamil` | 0.13 / 0.54 / 0.53 / 0.14 / 0.07 / 0.08 / 0.17 / 0.11 | Noto Sans; glyphs and contextual shaping, **no bidi** |
| `cjk-sc` / `cjk-tc` / `cjk-jp` / `cjk-kr` | 1.83 / 1.63 / 1.78 / 1.68 | GB 2312 / Big5 L1 / JIS X 0208 / KS X 1001 subsets, one weight |
| `symbols` / `symbols2` / `math` / `nerd` | 0.25 / 1.18 / 0.97 / 0.60 | `nerd`: subset with MIT/OFL glyph sets only (no Font Awesome, Codicons, Material Design) |
| `emoji-mono` | 0.85 | tinted by the text colour |
| `emoji-color` / `emoji-color-flags` | 2.90 / 4.80 | COLRv1; enable `epaint/color_fonts` |
| `system-fonts`, `icons` | 0 | optional dependencies, no fonts |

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
far below one 60 Hz frame (16.7 ms) and below the 5 ms threshold, so there is no
warm-up call; a debug build of the demo shows 2-5 ms spikes in `FONTS_DEMO_TIMING=1`.
The probe measures the CPU side (parse, shaping, rasterisation into the atlas), not the
GPU upload of the atlas.

## Demo and screenshots

`cargo run -p egui-fonts --example fonts-demo --features demo --release` (the example
needs the `demo` feature, i.e. every font; without it `--all-targets` skips the demo).
Scenes: `FONTS_DEMO_SCENE=ui|mono|scripts|cjk|emoji|symbols|mixed|align|report`;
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

- **No bidirectional text (UAX #9) in egui 0.37.** The letters of one RTL word are
  shaped right to left (`שלום`, `مرحبا` with Arabic joining forms are correct), but words
  of a phrase and mixed RTL/LTR text are laid out left to right (`שלום עולם` shows
  `שלום` on the left), wrapping, alignment and the cursor are LTR. Fine for short
  one-word labels, not for an RTL interface. Test `rtl_order_without_bidi`.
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

## With `egui-host`

`egui-host` feature `fonts`: `HostConfig::new("app").fonts(FontSet::new().ui(UiFont::Inter))`
calls `install` once per context before `create` and the first frame; an install error is
logged (`tracing::error!`) and the window starts with egui's own fonts. The report or the
error reaches the application as `CreationContext::fonts()`, so an app that cannot run
without its font decides itself. The fonts themselves
are chosen by `egui-fonts` features that the application enables on its own dependency.
Do not combine `FontSet::system_fallback(true)` with `egui_host::fonts::install`: that
is two system providers (the host never installs system fonts itself).
