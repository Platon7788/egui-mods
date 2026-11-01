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
