//! Снимки кадра дерева: хеш всех фигур (с клипом) по сценариям шапки,
//! сетки, рамки, скроллбара, метки сброса, горячих клавиш и AccessKit.
//! Парный файл к `egui-vtable/tests/frame_snapshot.rs`: фиксирует общий
//! каркас кадра до и после выноса в общий слой.
//!
//! Эталоны сняты до рефакторинга; расхождение — регрессия, а не повод
//! «обновить эталон».

use eframe::egui::{DragAndDrop, Event, Id, Key, Modifiers, Pos2, Rect, UiBuilder, Vec2};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use egui_vtree::{
    Borders, ColumnDef, DragItems, DropPosition, DropPositions, RowDragPayload, Selection,
    TableTheme, TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree,
};

struct N {
    name: String,
    container: bool,
    accepts: bool,
}

impl TreeNode for N {
    fn cell(&self, col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "{}c{col}", self.name);
    }
    fn accepts_children(&self) -> bool {
        self.container
    }
    fn accepts_drop(&self, _: &RowDragPayload, _: DropPosition) -> bool {
        self.accepts
    }
}

const TREE: Rect = Rect {
    min: Pos2::new(0.0, 0.0),
    max: Pos2::new(300.0, 200.0),
};
const ID: &str = "snap";

fn fnv(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn digest(out: &FrameOutput) -> u64 {
    fnv(&format!("{:?}", out.flat_clipped()))
}

struct H {
    rig: Rig,
    arena: TreeArena<N>,
    cols: Vec<ColumnDef>,
    cfg: TreeConfig,
    state: TreeState,
    theme: TableTheme,
}

impl H {
    /// `roots` корней по 3 потомка, всё раскрыто: `4 * roots` строк.
    fn new(roots: usize, rig: Rig) -> Self {
        let mut arena = TreeArena::new();
        for r in 0..roots {
            let root = arena.add_root(N {
                name: format!("p{r}"),
                container: true,
                accepts: r % 3 != 2,
            });
            for c in 0..3 {
                arena
                    .add_child(
                        root,
                        N {
                            name: format!("p{r}s{c}"),
                            container: false,
                            accepts: true,
                        },
                    )
                    .unwrap();
            }
            let _ = arena.set_expanded(root, true);
        }
        Self {
            rig,
            arena,
            cols: vec![
                ColumnDef::new("a").fixed(120.0),
                ColumnDef::new("b").fixed(80.0),
                ColumnDef::new("c"),
            ],
            cfg: TreeConfig::default(),
            state: TreeState::new(),
            theme: TableTheme::default(),
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| {
            ui.scope_builder(UiBuilder::new().max_rect(TREE), |ui| {
                virtual_tree(
                    ui,
                    Id::unique(ID),
                    &mut self.arena,
                    &self.cols,
                    &self.cfg,
                    &self.theme,
                    &mut self.state,
                );
            });
        })
    }
    fn settle(&mut self) -> FrameOutput {
        self.frame(vec![]);
        self.frame(vec![])
    }
}

fn rig() -> Rig {
    Rig::new([400.0, 300.0])
        .warmed_up()
        .sync_modifiers(ModifierSync::FromKeysAndPointer)
}

fn all_borders() -> Borders {
    Borders {
        outer: true,
        inner_h: true,
        inner_v: true,
    }
}

fn foreign(rig: &Rig) {
    DragAndDrop::set_payload(
        rig.ctx(),
        RowDragPayload {
            source: Id::unique("other"),
            items: DragItems::Rows(vec![0]),
        },
    );
}

fn scenarios() -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = Vec::new();
    let mut put = |name: &str, h: u64| v.push((name.to_owned(), h));

    let mut h = H::new(50, rig());
    put("plain", digest(&h.settle()));

    let mut h = H::new(50, rig());
    h.cfg.borders = all_borders();
    h.cfg.corner_radius = 8.0;
    h.cfg.row_bg = true;
    h.cfg.snap_scroll = false;
    h.settle();
    let o = h.frame(vec![
        Event::PointerMoved(Pos2::new(100.0, 100.0)),
        ev::wheel(Vec2::new(0.0, -73.0), Modifiers::NONE),
    ]);
    put("radius_grid_wheel", digest(&o));
    put("radius_grid_wheel_idle", digest(&h.frame(vec![])));

    let mut h = H::new(1, rig());
    h.cfg.header = false;
    h.cfg.borders = all_borders();
    put("no_header_no_bar", digest(&h.settle()));

    let mut h = H::new(1, rig());
    h.cfg.borders = all_borders();
    h.cfg.corner_radius = 12.0;
    put("short_radius", digest(&h.settle()));

    let mut h = H::new(50, rig());
    h.settle();
    h.frame(ev::click(Pos2::new(40.0, 10.0), Modifiers::NONE));
    put("header_sort", digest(&h.settle()));
    let _ = h.state.set_column_hidden(1, true);
    put("hidden_col", digest(&h.settle()));

    // Скроллбар: ползунок тащим вниз.
    let mut h = H::new(50, rig());
    h.settle();
    h.frame(ev::press(Pos2::new(295.0, 30.0), Modifiers::NONE));
    let o = h.frame(vec![Event::PointerMoved(Pos2::new(295.0, 90.0))]);
    put("scrollbar_drag", digest(&o));
    put("scrollbar_drag_row", h.state.scroll_row().to_bits());

    // Метка сброса: между строками, внутрь, запрет, пустое место, шапка.
    for (label, pos, positions) in [
        (
            "drop_between",
            Pos2::new(100.0, 20.0 + 20.0 * 4.0 + 3.0),
            DropPositions::BETWEEN,
        ),
        (
            "drop_into",
            Pos2::new(100.0, 20.0 + 20.0 * 4.0 + 10.0),
            DropPositions::INTO,
        ),
        (
            "drop_all_child",
            Pos2::new(100.0, 20.0 + 20.0 * 5.0 + 10.0),
            DropPositions::ALL,
        ),
        (
            "drop_denied",
            Pos2::new(100.0, 20.0 + 20.0 * 8.0 + 10.0),
            DropPositions::ALL,
        ),
        ("drop_header", Pos2::new(40.0, 10.0), DropPositions::ALL),
        (
            "drop_empty_below",
            Pos2::new(100.0, 195.0),
            DropPositions::BETWEEN,
        ),
    ] {
        for (tag, roots, radius) in [("", 50, 0.0), ("_r", 2, 10.0)] {
            let mut h = H::new(roots, rig());
            h.cfg.accept_drops = true;
            h.cfg.drop_positions = positions;
            h.cfg.corner_radius = radius;
            h.settle();
            foreign(&h.rig);
            h.frame(ev::press(Pos2::new(100.0, 190.0), Modifiers::NONE));
            let o = h.frame(vec![Event::PointerMoved(pos)]);
            put(&format!("{label}{tag}"), digest(&o));
            let o = h.frame(vec![Event::PointerMoved(pos + Vec2::new(1.0, 0.0))]);
            put(&format!("{label}{tag}_2"), digest(&o));
            let o = h.frame(ev::release(pos, Modifiers::NONE));
            put(&format!("{label}{tag}_rel"), digest(&o));
        }
    }

    // Автопрокрутка у нижнего края во время перетаскивания.
    let mut h = H::new(50, rig());
    h.cfg.accept_drops = true;
    h.settle();
    foreign(&h.rig);
    h.frame(ev::press(Pos2::new(100.0, 100.0), Modifiers::NONE));
    for _ in 0..4 {
        h.frame(vec![Event::PointerMoved(Pos2::new(100.0, 197.0))]);
    }
    put("autoscroll_row", h.state.scroll_row().to_bits());
    put("autoscroll", digest(&h.frame(vec![])));

    // Ctrl+A и Ctrl+C.
    let mut h = H::new(10, rig());
    h.cfg.selection = Selection::Multi;
    h.settle();
    h.frame(ev::click(Pos2::new(100.0, 70.0), Modifiers::NONE));
    let o = h.frame(ev::key(Key::A, Modifiers::COMMAND));
    put("ctrl_a", digest(&o));
    put("ctrl_a_len", h.state.selection_len() as u64);
    let o = h.frame(ev::key(Key::C, Modifiers::COMMAND));
    put("ctrl_c", digest(&o));
    put(
        "ctrl_c_text",
        fnv(&o.copied_text().unwrap_or_else(|| "<none>".into())),
    );
    // Ctrl+C при выключенной навигации — по-прежнему копирует.
    let mut h = H::new(10, rig());
    h.cfg.keyboard_nav = false;
    h.settle();
    h.frame(ev::click(Pos2::new(100.0, 70.0), Modifiers::NONE));
    let o = h.frame(ev::key(Key::C, Modifiers::COMMAND));
    put(
        "ctrl_c_nonav_text",
        fnv(&o.copied_text().unwrap_or_else(|| "<none>".into())),
    );

    // AccessKit.
    let mut h = H::new(50, rig().with_accesskit());
    h.cfg.borders = all_borders();
    put("accesskit", digest(&h.settle()));

    v
}

const GOLDEN: &[(&str, u64)] = &[
    ("plain", 0xdfa1b8043b85acbf),
    ("radius_grid_wheel", 0xe4f9394bca99544e),
    ("radius_grid_wheel_idle", 0x551a4a4a6a04d1f4),
    ("no_header_no_bar", 0x1f1e596080d34657),
    ("short_radius", 0xbf4a3fbeb0f0848f),
    ("header_sort", 0x21a66468380313aa),
    ("hidden_col", 0x190e6a63bbedc55d),
    ("scrollbar_drag", 0xd0c31c3089171c07),
    ("scrollbar_drag_row", 0x40525d89d89d89d9),
    ("drop_between", 0x1891a412a3ad896c),
    ("drop_between_2", 0x1891a412a3ad896c),
    ("drop_between_rel", 0x1891a412a3ad896c),
    ("drop_between_r", 0xc75853a1c0ee201b),
    ("drop_between_r_2", 0xc75853a1c0ee201b),
    ("drop_between_r_rel", 0xc75853a1c0ee201b),
    ("drop_into", 0x2ddef14d4fbb0ec1),
    ("drop_into_2", 0x2ddef14d4fbb0ec1),
    ("drop_into_rel", 0x2ddef14d4fbb0ec1),
    ("drop_into_r", 0xdfe7eddc7b6ce051),
    ("drop_into_r_2", 0xdfe7eddc7b6ce051),
    ("drop_into_r_rel", 0xdfe7eddc7b6ce051),
    ("drop_all_child", 0x3b62816126237be9),
    ("drop_all_child_2", 0x3b62816126237be9),
    ("drop_all_child_rel", 0x3b62816126237be9),
    ("drop_all_child_r", 0x97baf19066bdac8e),
    ("drop_all_child_r_2", 0x97baf19066bdac8e),
    ("drop_all_child_r_rel", 0x97baf19066bdac8e),
    ("drop_denied", 0x9663aee6d05ed9d0),
    ("drop_denied_2", 0x84957b10d2a8c04e),
    ("drop_denied_rel", 0x84957b10d2a8c04e),
    ("drop_denied_r", 0x3e5a9c5f42897abc),
    ("drop_denied_r_2", 0x3e5a9c5f42897abc),
    ("drop_denied_r_rel", 0x3e5a9c5f42897abc),
    ("drop_header", 0x631b5514b8b75761),
    ("drop_header_2", 0x631b5514b8b75761),
    ("drop_header_rel", 0x631b5514b8b75761),
    ("drop_header_r", 0xe2df1559363a867e),
    ("drop_header_r_2", 0xe2df1559363a867e),
    ("drop_header_r_rel", 0xe2df1559363a867e),
    ("drop_empty_below", 0x9663aee6d05ed9d0),
    ("drop_empty_below_2", 0xba4852d627821e36),
    ("drop_empty_below_rel", 0xba4852d627821e36),
    ("drop_empty_below_r", 0x3e5a9c5f42897abc),
    ("drop_empty_below_r_2", 0x3e5a9c5f42897abc),
    ("drop_empty_below_r_rel", 0x3e5a9c5f42897abc),
    ("autoscroll_row", 0x3ffd3a06e21b4e78),
    ("autoscroll", 0x3002eb7d785a4820),
    ("ctrl_a", 0x1acecba3f018ddff),
    ("ctrl_a_len", 0x28),
    ("ctrl_c", 0xc124d414fbb88421),
    ("ctrl_c_text", 0x419860870a5c6b11),
    ("ctrl_c_nonav_text", 0xce9b3433af29c009),
    ("accesskit", 0x882bdfa49406f495),
];

#[test]
fn frame_snapshots_match_golden() {
    let got = scenarios();
    if GOLDEN.is_empty() {
        for (n, h) in &got {
            println!("    (\"{n}\", {h:#x}),");
        }
        panic!("эталон не снят");
    }
    assert_eq!(got.len(), GOLDEN.len(), "число сценариев");
    for ((n, h), (gn, gh)) in got.iter().zip(GOLDEN) {
        assert_eq!(n, gn);
        assert_eq!(h, gh, "{n}: кадр изменился");
    }
}

#[test]
fn frame_snapshots_are_deterministic() {
    assert_eq!(scenarios(), scenarios());
}

/// Стоимость кадра на 100k строк: `cargo test -p egui-vtree --release
/// --test frame_snapshot frame_cost -- --ignored --nocapture`.
#[test]
#[ignore = "замер, не проверка"]
fn frame_cost_100k() {
    let mut h = H::new(25_000, rig());
    h.cfg.borders = all_borders();
    h.cfg.accept_drops = true;
    h.settle();
    for scenario in ["idle", "wheel"] {
        let mut samples = Vec::new();
        for i in 0..400 {
            let events = if scenario == "wheel" {
                let dy = if i % 2 == 0 { -37.0 } else { 37.0 };
                vec![
                    Event::PointerMoved(Pos2::new(100.0, 100.0)),
                    ev::wheel(Vec2::new(0.0, dy), Modifiers::NONE),
                ]
            } else {
                vec![]
            };
            let t = std::time::Instant::now();
            h.frame(events);
            samples.push(t.elapsed().as_secs_f64() * 1e6);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "vtree {scenario}: median {:.0} us, p90 {:.0} us",
            samples[200], samples[360]
        );
    }
}
