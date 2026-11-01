# egui-nav

A navigation panel for [egui](https://github.com/emilk/egui) 0.37: `Sidebar`,
`Rail` and `Switcher` sharing one data model and one icon axis.

Work in progress: `Sidebar` is available in its expanded mode (rows, groups,
selection, keyboard with a single Tab stop, AccessKit, scrolling with a pinned
bottom group). Collapsing to a rail, shortcuts, `Rail` and `Switcher` land in
the following stages.

- Icon centres sit on one vertical axis in every mode and at every depth.
- All numeric style fields are sanitised: `NaN`, infinities and negatives do
  not break the geometry.
- Optional capabilities are off by default.

Cargo feature `serde` derives `Serialize` / `Deserialize` for the style types.
