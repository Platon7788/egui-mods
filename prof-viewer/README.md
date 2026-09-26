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
application (`prof_shm::Control`); pause / clear act on the session's history.

Memory accounting of the application (`prof_alloc::ProfAlloc` as its
global allocator, or `prof_core::pool!` pools) arrives in the same data
blocks; call stacks and modules come as definitions in `DEFS` (all of
them, from the start — also for a viewer that connects late), so the
Memory view and the memory lanes of the panel work for live sessions and
files alike: `cargo run -p egui-prof --example prof-demo --release --
--alloc --shm`. The viewer's own frame runs under
`prof_core::mem::quiet()` (a viewer built with `prof-alloc` does not
record itself).

## Files

"Open…" (native dialog, `rfd`) or file arguments; loading runs in the
background. "Save…" writes the active tab's history as `.prof`, "Chrome
Trace…" as JSON for Perfetto / chrome://tracing — both from a snapshot in
the background. The Compare view's "Load baseline…" opens a file as the
baseline of the active tab.

## Event-driven

A frame is drawn only when something happened: a session appeared or
changed state (`ShmServer::set_on_change`), a snapshot was published
(`LiveCapture::set_on_change`, at most 30 per second), a background load or
save finished, or input arrived. Idle — no frames at all.

## Themes

Theme packs of `egui-theme-kit` (Night Rider, Dark Outlet, Day Rider) in the
top bar; the panel and the tab strip use the kit's bridges (`prof_theme`,
`tab_theme`).

## Views of new tabs

`PROF_VIEWER_VIEW` opens new tabs in a view: `timeline` (default),
`flame`, `stats`, `tree`, `messages`, `insights`, `find`, `compare`,
`locks`, `memory` — handy together with the screenshot below.
`PROF_VIEWER_MEMORY_TAB` picks the section of the Memory view:
`callsites`, `leaks`, `stacks`, `allocations`, `frames`, `sizes`,
`pools`.

## Checking without a human

`PROF_VIEWER_SCREENSHOT=out.png` (and `PROF_VIEWER_SCREENSHOT_AFTER_MS`,
default 3000): the viewer takes a screenshot of its own window through egui
(`ViewportCommand::Screenshot`), saves it as PNG and exits — used to verify
the live path end to end (demo with `--shm` + viewer).

## Platforms

Live sessions — Windows (xshm); files work everywhere.
