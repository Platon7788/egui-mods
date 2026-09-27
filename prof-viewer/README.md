# prof-viewer

External viewer for `prof-core` recordings: live applications over shared
memory (`prof-shm`) and `.prof` files, every source in its own tab with the
full `egui-prof` panel.

```text
cargo run -p prof-viewer --release -- [--lobby NAME] [FILE.prof …]
```

## Live sessions

Start the viewer, then any application with

```rust
let _shm = prof_shm::ShmProducer::start(&profiler, prof_shm::ShmConfig::default())?;
```

appears as a tab by itself — with its recent history (the producer keeps
32 MiB by default), in any start order (the producer sleeps on the lobby
beacon until a viewer exists). The lobby name: `--lobby`, else
`PROF_SHM_LOBBY`, else `prof.lobby` (`Local\`; `Global\...` for another
session). Try it with the panel demo:
`cargo run -p egui-prof --example prof-demo --release -- --shm`.

The tab dot: green — streaming, grey — the application exited, red — its
process died (noticed by xshm within milliseconds). The history of a
finished session stays for analysis and saving until the tab is closed.
"Do not record" / "Record 1 of 10" in a zone's context menu is sent to the
application (`prof_shm::Control`); "Stop recording" / "Clear" act on the session's history, while the panel's live view ("● Live", `End`, hover hold, detaching on zoom / selection) freezes only the picture — the session keeps recording. Files open fitted to their whole history.

Memory accounting of the application (`prof_alloc::ProfAlloc` as its
global allocator, or `prof_core::pool!` pools) arrives in the same data
blocks; call stacks and modules come as definitions in `DEFS` (all of
them, from the start — also for a viewer that connects late), so the
Memory view and the memory lanes of the panel work for live sessions and
files alike: `cargo run -p egui-prof --example prof-demo --release --
--alloc --shm`. The viewer's own frame runs under
`prof_core::mem::quiet()` (a viewer built with `prof-alloc` does not
record itself).

## Symbols and source

Stack symbolization is **on by default** — one background
`egui_prof::ProfSymbols` for all tabs: frames of zones, messages, lock
waits and allocations read `function (file:line)` with inline frames
instead of `module+0xoffset` (Memory, Stack / Source, tooltips, Locks,
Messages, Insights). Live sessions run on the same machine, so module
paths from `DefModule` point at the real binaries and their PDBs (the
path recorded in the module, next to it); files `.prof` from another
machine need symbol directories. Only local files by default:

- the top bar shows «символы: loaded/total modules · without symbols N ·
  queued N», the tooltip lists every module with its source (PDB path,
  exports only) or the reason (PDB not found / does not match, module
  not found);
- **«Пути символов…»** (symbol paths dialog): symbol directories (flat or
  symbol-store layout), a cache directory, local directories from
  `_NT_SYMBOL_PATH`, symbol server (off; available only in a build with
  the `symbol-server` feature — then the servers download PDBs into the
  cache), source path remapping for builds from another machine
  (`C:\agent\build → D:\src`), the IDE command, and the module list
  with reasons. «Применить» rebuilds the symbolizer and hands it to every
  tab without a restart (the old symbolizer is released on a background
  thread — the frame never waits for its thread to stop); «Сбросить кэш
  символов» forgets resolved frames.
- Double click on a frame or a source line / «Открыть в IDE» runs the
  IDE command — `code -g {file}:{line}:{column}` (quotes group
  arguments; `{column}` is 1 when unknown), empty — the system file
  association. **Only a file found on disk** is opened: an absolute local
  path of an existing regular file (the panel hands out its canonical
  path; a network path, a relative path or a directory is refused). A path
  starting with `-` is never substituted into the command (an IDE would
  read it as an option — VS Code `--extensionDevelopmentPath` runs code).
  The system association is used only for source extensions (`rs`, `c`,
  `cc`, `cpp`, `cxx`, `h`, `hpp`, `hxx`, `inl`, `cs`, `go`, `zig`, `swift`,
  `java`, `kt`, …); scripts that the association *executes* (`py`, `js`,
  `vbs`, `bat`, `ps1`), `exe`, `lnk`, `url` and anything else need an IDE
  command.
- Profiler-internal frames (zone capture, the accounting allocator) are
  hidden in every view; «Показать служебные» shows them instantly.
- The viewer's panels are the whole window (`ProfConfig::own_viewport`):
  if the viewer itself is built with `prof-alloc`, its frame tail
  (tessellation, painting) is not recorded either.

Settings persist in a small text file (`key = value`, lists repeat the
key): `%APPDATA%\prof-viewer\settings.txt`
(`$XDG_CONFIG_HOME/prof-viewer/…` elsewhere), or `PROF_VIEWER_SETTINGS`.
Writes are atomic (a temporary file next to it, `sync`, rename over). A
settings file that exists but cannot be read (access denied, not UTF-8)
is not silently replaced: the viewer starts with defaults, shows the error
in the status line and in the dialog, and "Apply" first copies the
old file to `settings.txt.bak`.

```text
cargo run -p prof-viewer --release --features symbol-server   # allow symbol servers
cargo run -p egui-prof --example prof-demo --profile release-pdb -- --alloc --shm
```

## Files

"Open…" (native dialog, `rfd`) or file arguments; loading runs in the
background. Every file / folder dialog (open, save, baseline, symbol and
cache directories) runs on its own thread — the UI frame keeps drawing
while it is open, one dialog at a time. "Save…" writes the active tab's history as `.prof`, "Chrome
Trace…" as JSON for Perfetto / chrome://tracing — both from a snapshot in
the background. The Compare view's "Load baseline…" opens a file as the
baseline of the active tab. Loading, saving and exporting go through
`egui_prof::ProfIo` (one background thread per operation, the result
arrives as an event; saves write `<file>.part` and rename it over).

## Event-driven

A frame is drawn only when something happened: a session appeared or
changed state (`ShmServer::set_on_change`), a snapshot was published
(`LiveCapture::set_on_change`, at most 30 per second), a background load or
save finished, or input arrived. Idle — no frames at all.

## Language

The RU / EN switch in the top bar changes the whole interface at once:
the viewer's own strings (buttons, status line, the "Symbol paths"
dialog, symbol failure reasons) and the panel's (`egui_prof::ProfStrings`,
set with `ProfTheme::with_strings` — the palette bridge `prof_theme`
never touches strings). The choice is saved to the settings file right
away as `language = ru|en` (default `ru`; an unknown value reads as
`ru`). Every English string is checked at build time for Cyrillic
(`tr!` macro).

## Themes

Theme packs of `egui-theme-kit` (Night Rider, Dark Outlet, Slate Rider, Day Rider) in the
top bar; the panel and the tab strip use the kit's bridges (`prof_theme`,
`tab_theme`) through `egui_theme_kit::ActiveTheme`. The chosen pack is
saved in the settings file as `theme = <pack id>` and restored on the next
start (missing or unknown id — the kit's default pack).

## Views of new tabs

`PROF_VIEWER_VIEW` opens new tabs in a view: `timeline` (default),
`flame`, `stats`, `tree`, `messages`, `insights`, `find`, `compare`,
`locks`, `memory`, `source` — handy together with the screenshot below.
`PROF_VIEWER_MEMORY_TAB` picks the section of the Memory view:
`callsites`, `leaks`, `stacks`, `allocations`, `frames`, `sizes`,
`pools`. `PROF_VIEWER_HOT_ZONE=name` opens Stack / Source with the hot
stacks of that call site as soon as one of its zones has a stack.

## Checking without a human

`PROF_VIEWER_SCREENSHOT=out.png` (and `PROF_VIEWER_SCREENSHOT_AFTER_MS`,
default 3000): the viewer takes a screenshot of its own window through egui
(`ViewportCommand::Screenshot`), saves it as PNG and exits — used to verify
the live path end to end (demo with `--shm` + viewer). For example, the
Stack / Source view with names from the demo's PDB:

```text
set PROF_VIEWER_VIEW=source & set PROF_VIEWER_HOT_ZONE=checksum
set PROF_VIEWER_SCREENSHOT=target\prof-viewer-source.png & set PROF_VIEWER_SCREENSHOT_AFTER_MS=14000
target\release-pdb\prof-viewer.exe      (then: target\release-pdb\examples\prof-demo.exe --alloc --shm)
```

## Platforms

Live sessions — Windows (xshm); files work everywhere.
