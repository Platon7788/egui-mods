# prof-viewer

External viewer for `prof-core` recordings: live applications over shared
memory (`prof-shm`) and `.prof` files, every source in its own tab with the
full `egui-prof` panel.

The window runs on [`egui-host`](../egui-host): wgpu (DX12, falling back to
WARP, so it opens over RDP and in VMs without a GPU), event-driven frame
pacing (no frames while idle), skipping of unchanged frames, and the
`egui_host::chrome` title bar and resize edges (window button names follow the
viewer language).

```text
cargo run -p prof-viewer --release -- [--lobby NAME] [FILE.prof …]
```

Building needs the shared xipc C core 3.x under `xshm` 2.0 (via `prof-shm`):
set exactly one of `XIPC_SOURCE_DIR` (sources, `xhook/ipc`; CMake + MSVC)
or `XIPC_SDK_PREFIX` (an installed SDK), see `useful-lib/prof-shm/README.md`.
`scripts/check.sh` falls back to the sibling checkout
`../../VsProjects/xhook/ipc`. Only `prof-viewer` and the `egui-prof`
demo or tests need it — `egui-prof` itself does not depend on `prof-shm`.

## Live sessions

Start the viewer, then any application with

```rust
let _shm = prof_shm::ShmProducer::start(&profiler, prof_shm::ShmConfig::default())?;
```

appears as a tab by itself — with its recent history (the producer keeps
32 MiB by default), in any start order (the producer sleeps until a viewer
appears). The lobby name: `--lobby`, else
`PROF_SHM_LOBBY`, else `prof.lobby` (`Local\`; `Global\...` for another
session). Try it with the panel demo:
`cargo run -p egui-prof --example prof-demo --release -- --shm`.

**Update the viewer and the applications together.** A viewer built with
xshm 1.x and an application built with 2.0, or the other way round, do not
connect, and the viewer cannot tell: the tab just does not appear. A 2.0
application knows (`ShmProducer::last_error`: `VersionMismatch`), an older one
keeps waiting for a viewer.

The top bar tells the state of the lobby:

| Line | Meaning |
|---|---|
| "is starting…" | The lobby starts in the background. Right after a previous viewer was killed this takes up to 6.3 s; the window works meanwhile and can be closed |
| "apps N" | Works, N applications are streaming |
| "there was a fault: …; the lobby works" | The last fault it survived, no memory for the next application, say; new applications may have connected late. The line stays after everything works again |
| "did not start: …" | The name is taken by another viewer, held by a program with an older xshm or with other access rights, and so on. "Retry" next to it starts the lobby again. Files still open |
| "has stopped: …" | The transport failed: no new applications. Restart the viewer; the histories stay until you close it |

The tab dot: green — streaming, grey — the application exited, red — its
process died (noticed by xshm within milliseconds). The history of a
finished session stays for analysis and saving until the tab is closed.
"Do not record" / "Record 1 of 10" in a zone's context menu is sent to the
application (`prof_shm::Control`). The guided workspace controls receiving and following separately: pause stops ingesting into the viewer's history; stopping follow only freezes the picture. The producer's global instrumentation is managed by its application. Files open fitted to their whole history.
Callsite recording commands change the instrumented process immediately and
remain in effect after the viewer disconnects. Restore them explicitly with the
corresponding recording command; pausing reception does not undo them. The
recording buttons explain this in their context-menu tooltip.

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

- the top bar shows "symbols: loaded/total modules · without symbols N ·
  queued N" (in the UI language: «символы: …» in Russian), the tooltip lists every module with its source (PDB path,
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
  These local accounting guards end with their scope (the frame-tail guard
  closes at the next egui input pass). They do not restore remote callsite
  recording commands.

Settings persist in a small text file (`key = value`, lists repeat the
key): `%APPDATA%\prof-viewer\settings.txt`
(`$XDG_CONFIG_HOME/prof-viewer/…` elsewhere), or `PROF_VIEWER_SETTINGS`.
Changes apply to the interface immediately. A single background writer
persists them with one pending revision; rapid edits replace that pending
revision. Completion or failure arrives by event, without filesystem sync
in the UI frame. Writes use a unique temporary file, `sync`, and rename. A
settings file that exists but cannot be read (access denied, not UTF-8)
is not silently replaced: the viewer starts with defaults, shows the error
in the status line and in the dialog, and "Apply" first copies the
old file to `settings.txt.bak` (or a numbered sibling if that backup already
exists). Earlier backups are preserved. Settings files are limited to 1 MiB.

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
`egui_prof::ProfIo`: two workers, at most eight accepted operations including
unconsumed results. Full admission or an already busy destination returns
an explicit error. Saves use unique `create_new` temporary files and atomic
rename; one failed operation cannot delete another operation's temporary file.
Baseline loads use tickets: a newer accepted request supersedes the older
one, and a failed newest load preserves the previous baseline. The Operations
menu retains the last 32 messages, including errors followed by successes.
Header and journal previews and tooltips are bounded; their context menu copies
the full retained status/message or lobby name/error only on explicit request.

Default load limits are 256 MiB input and a 512 MiB decoded-model estimate.
For a larger trusted recording, set `PROF_VIEWER_MAX_INPUT_MIB` and
`PROF_VIEWER_MAX_MODEL_MIB` to positive integer MiB values before launch.
Invalid or overflowing values use the defaults. These are per-load budgets;
the model estimate is checked between blocks and after finalization, so a
single block or finalization can exceed it. This is not a hard process RSS cap.

Closing a tab removes its publication callback; disconnect, inbox cleanup,
history destruction and receive-thread join run on one release worker.
Its queue is bounded; saturation retains the tab and asks to retry closing.
Window exit hands the remaining sources and tabs to a reserved final batch.
After the native window and event loop close, `main` waits for accepted settings
writes, saves/exports and source teardown; late errors are reported to stderr.
Loads are cancelled cooperatively during shutdown. This final drain can wait for
a running worker or the filesystem;
interactive frames never wait for it. Forced process termination cannot provide
the same guarantee.

## Guided investigation

The standalone viewer uses the C investigation workspace: choose the question,
set the interval, inspect evidence, open object details, then verify a hypothesis.
The same `ProfState` backs the existing expert tools. The source identity,
integrity and receive status remain visible; SHM backlog completion and lost
message/block counters are shown separately. File and ended-session sources
do not expose live receive or clear commands. Pause means this viewer's history
reception, and does not globally disable instrumentation in the producer.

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
never touches strings). The choice is queued for background persistence right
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
(`Context::request_screenshot`, captured by egui-host from the frame it
renders), saves it as PNG and exits — used to verify
the live path end to end (demo with `--shm` + viewer). For example, the
Stack / Source view with names from the demo's PDB:

```text
set PROF_VIEWER_VIEW=source & set PROF_VIEWER_HOT_ZONE=checksum
set PROF_VIEWER_SCREENSHOT=target\prof-viewer-source.png & set PROF_VIEWER_SCREENSHOT_AFTER_MS=14000
target\release-pdb\prof-viewer.exe      (then: target\release-pdb\examples\prof-demo.exe --alloc --shm)
```

## Platforms

Live sessions — Windows (xshm); files work everywhere.
