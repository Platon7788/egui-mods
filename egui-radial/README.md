# egui-radial

Radial and honeycomb panels for [egui](https://github.com/emilk/egui): orbit,
hex orbit, hex field, fan and wheel layouts built on one shared engine.

The crate is self-contained: it depends only on `egui` and `egui-mods-core` and
is independent of `egui-nav` (no direct dependency, no feature link). Theme
bridges live in `egui-theme-kit` behind the `radial` feature.

Status: stage 0/1 in progress. Only `RadialStyle` (metrics and colors) exists so
far; the widgets are not implemented yet.

Optional `serde` feature: `serde = ["dep:serde", "egui/serde"]`.

## Demo

```text
cargo run --release -p egui-radial --example radial-demo
```

## Animation speed

`RadialStyle::anim_speed` (default `1.0`, clamped to `0.1..=5`; NaN, infinity,
zero or negative fall back to `1.0`) and the per-instance builder
`Orbit::animation_speed(f32)` divide every animation duration and delay:
expand/collapse, node stagger, comet, chips, live-value sweeps and badge bump,
popup open/close. Semantic durations are not affected: `hold_to_confirm` stays
real time and the AccessKit confirmation window stays 3 s. `animate(false)` and
`anim_secs == 0` remain instant; idle behaviour is unchanged (no repaints once
an animation ends).

## HUD host, placement and pinning

`Orbit::show_hud` lives in a *host* frame: `Host::Screen` (default,
`ctx.content_rect()`) or `Host::Rect(rect)` given by the app every frame
before `show_hud` (a tab body, a dock panel). The panel is clipped to the host,
dragging and clamping stay inside it, and a tab-scoped host defaults to
`Order::Middle` (`Foreground` for the screen; `order()` overrides). A hidden
tab simply does not call `show_hud`; its `RadialState` is kept (give each tab
its own `hud_id`).

The position is stored host-relative in `RadialState::placement`
(`Option<Placement>`, serde): `Floating { frac, offset }` (fraction of the free
travel plus a pixel offset) or `Pinned { anchor, margin }` (one of nine
`Anchor`s). Resizing the host keeps a floating panel at the same fraction and a
pinned one at its corner/edge. `Orbit::placement` sets the initial position.

Pinning is opt-in (`Orbit::pinning`, needs `movable(true)`):
`Pinning::snap()` draws ghost outlines at the allowed anchors while the hub is
dragged, snaps within `threshold` (28 pt), emits `RadialEvent::Pinned(anchor)`
on release and `RadialEvent::Unpinned` once a pinned panel is dragged farther
than `unpin_distance` (40 pt). `Pinning::Grid { step }` snaps the square's
corner to a grid. `Moved(pos)` reports the centre in host coordinates.
`Orbit::dock_request_key(Some(shortcut))` emits `RadialEvent::DockRequested`
(the app picks the slot). Ghosts and the magnet exist only during the drag and
never request frames. The pure math is public in `egui_radial::pin`.
