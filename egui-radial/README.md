# egui-radial

Radial and honeycomb panels for [egui](https://github.com/emilk/egui): orbit,
hex orbit, hex field, fan and wheel layouts built on one shared engine.

The crate is self-contained: it depends only on `egui` and `egui-mods-core` and
is independent of `egui-nav` (no direct dependency, no feature link). Theme
bridges live in `egui-theme-kit` behind the `radial` feature.

Status: stage 0/1 in progress. Only `RadialStyle` (metrics and colors) exists so
far; the widgets are not implemented yet.

Optional `serde` feature: `serde = ["dep:serde", "egui/serde"]`.
