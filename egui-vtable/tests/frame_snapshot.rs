//! Снимки кадра таблицы: хеш всех фигур (с клипом) по сценариям шапки,
//! сетки, рамки, скроллбара, метки сброса, горячих клавиш и AccessKit.
//! Фиксируют каркас кадра перед и после его выноса в общий слой: любое
//! изменение геометрии/порядка отрисовки меняет хеш.
//!
//! Эталоны сняты до рефакторинга общего каркаса; расхождение — регрессия, а
//! не повод «обновить эталон».

use eframe::egui::{DragAndDrop, Event, Id, Key, Modifiers, Pos2, Rect, UiBuilder, Vec2};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use egui_vtable::{
    Borders, ColumnDef, DragItems, DropPosition, DropPositions, RowDragPayload, Selection,
    TableConfig, TableRow, TableState, TableTheme, virtual_table,
};
use std::cmp::Ordering;

struct R(u32, bool);
impl TableRow for R {
    fn cell(&self, col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "r{}c{}", self.0, col);
    }
    fn compare(&self, o: &Self, _: usize) -> Ordering {
        self.0.cmp(&o.0)
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn accepts_drop(&self, _: &RowDragPayload, _: DropPosition) -> bool {
        self.1
    }
}

const TABLE: Rect = Rect {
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
    rows: Vec<R>,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    state: TableState,
    theme: TableTheme,
}

impl H {
    fn new(n: u32, rig: Rig) -> Self {
        Self {
            rig,
            rows: (0..n).map(|i| R(i, i % 3 != 2)).collect(),
            cols: vec![
                ColumnDef::new("a").fixed(80.0),
                ColumnDef::new("b").fixed(120.0),
                ColumnDef::new("c"),
            ],
            cfg: TableConfig::default(),
            state: TableState::new(),
            theme: TableTheme::default(),
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| {
            ui.scope_builder(UiBuilder::new().max_rect(TABLE), |ui| {
                virtual_table(
                    ui,
                    Id::unique(ID),
                    &self.rows,
                    0,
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

    let mut h = H::new(200, rig());
    put("plain", digest(&h.settle()));

    let mut h = H::new(200, rig());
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

    let mut h = H::new(5, rig());
    h.cfg.header = false;
    h.cfg.borders = all_borders();
    put("no_header_no_bar", digest(&h.settle()));

    let mut h = H::new(5, rig());
    h.cfg.borders = all_borders();
    h.cfg.corner_radius = 12.0;
    put("short_radius", digest(&h.settle()));

    let mut h = H::new(200, rig());
    h.settle();
    h.frame(ev::click(Pos2::new(40.0, 10.0), Modifiers::NONE));
    put("header_sort", digest(&h.settle()));
    let _ = h.state.set_column_hidden(1, true);
    put("hidden_col", digest(&h.settle()));

    // Скроллбар: ползунок тащим вниз.
    let mut h = H::new(200, rig());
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
            "drop_denied",
            Pos2::new(100.0, 20.0 + 20.0 * 2.0 + 10.0),
            DropPositions::ALL,
        ),
        ("drop_header", Pos2::new(40.0, 10.0), DropPositions::ALL),
        (
            "drop_empty_below",
            Pos2::new(100.0, 195.0),
            DropPositions::BETWEEN,
        ),
    ] {
        for (tag, rows_n, radius) in [("", 200, 0.0), ("_r", 6, 10.0)] {
            let mut h = H::new(rows_n, rig());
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
    let mut h = H::new(200, rig());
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
    let mut h = H::new(30, rig());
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
    let mut h = H::new(30, rig());
    h.cfg.keyboard_nav = false;
    h.settle();
    h.frame(ev::click(Pos2::new(100.0, 70.0), Modifiers::NONE));
    let o = h.frame(ev::key(Key::C, Modifiers::COMMAND));
    put(
        "ctrl_c_nonav_text",
        fnv(&o.copied_text().unwrap_or_else(|| "<none>".into())),
    );

    // AccessKit.
    let mut h = H::new(200, rig().with_accesskit());
    h.cfg.borders = all_borders();
    put("accesskit", digest(&h.settle()));

    v
}

// Переснят 01.12.2026 при переходе на egui 0.38 — не регрессия: хеш берётся с
// `Debug` фигур, а epaint 0.38 добавил в него поля (`LayoutSection::wrap_indent`,
// `TextFormat::background_margin`/`background_corner_radius`/`background_stroke`).
// Без этих полей текст каждого кадра совпал с egui 0.37 символ в символ (сверено
// дампом против HEAD e13223c); значения не от `Debug` (строки, копии) не менялись.
const GOLDEN: &[(&str, u64)] = &[
    ("plain", 0x6e154bbd69246dec),
    ("radius_grid_wheel", 0xc8d28c0749dac0a),
    ("radius_grid_wheel_idle", 0x27833f91a70a5d42),
    ("no_header_no_bar", 0x65911694beb434f1),
    ("short_radius", 0x82b2ec2ec6ebfbc3),
    ("header_sort", 0x81a2956667d93fc0),
    ("hidden_col", 0x95f8f07cdc629575),
    ("scrollbar_drag", 0xded6a1c0c3526858),
    ("scrollbar_drag_row", 0x40525d89d89d89d9),
    ("drop_between", 0xed62bcb2674ed92f),
    ("drop_between_2", 0xed62bcb2674ed92f),
    ("drop_between_rel", 0xed62bcb2674ed92f),
    ("drop_between_r", 0xca2210857ad1e372),
    ("drop_between_r_2", 0xca2210857ad1e372),
    ("drop_between_r_rel", 0xca2210857ad1e372),
    ("drop_into", 0x71b2eac24dab0038),
    ("drop_into_2", 0x71b2eac24dab0038),
    ("drop_into_rel", 0x71b2eac24dab0038),
    ("drop_into_r", 0xa63608dd52cbf42),
    ("drop_into_r_2", 0xa63608dd52cbf42),
    ("drop_into_r_rel", 0xa63608dd52cbf42),
    ("drop_denied", 0x265c8a69b6a8d738),
    ("drop_denied_2", 0x265c8a69b6a8d738),
    ("drop_denied_rel", 0x265c8a69b6a8d738),
    ("drop_denied_r", 0xb99f7c4c6c021dc0),
    ("drop_denied_r_2", 0xb99f7c4c6c021dc0),
    ("drop_denied_r_rel", 0xb99f7c4c6c021dc0),
    ("drop_header", 0x72a93fca477b25ae),
    ("drop_header_2", 0x72a93fca477b25ae),
    ("drop_header_rel", 0x72a93fca477b25ae),
    ("drop_header_r", 0xd03d337c3527ce1d),
    ("drop_header_r_2", 0xd03d337c3527ce1d),
    ("drop_header_r_rel", 0xd03d337c3527ce1d),
    ("drop_empty_below", 0xf9cd3e2f4707883e),
    ("drop_empty_below_2", 0x283936415dbc7a04),
    ("drop_empty_below_rel", 0x283936415dbc7a04),
    ("drop_empty_below_r", 0xc562aa9de5332e29),
    ("drop_empty_below_r_2", 0xc562aa9de5332e29),
    ("drop_empty_below_r_rel", 0xc562aa9de5332e29),
    ("autoscroll_row", 0x3ffd3a06e21b4e78),
    ("autoscroll", 0xa3bc678366f771f2),
    ("ctrl_a", 0xdcd72133e58f33c6),
    ("ctrl_a_len", 0x1e),
    ("ctrl_c", 0x85fd3ec968381ad8),
    ("ctrl_c_text", 0xdba75339a3f97c3a),
    ("ctrl_c_nonav_text", 0x739639f7bcf604dd),
    ("accesskit", 0xf013ca815879997c),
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

/// Стоимость кадра на 100k строк: `cargo test -p egui-vtable --release
/// --test frame_snapshot frame_cost -- --ignored --nocapture`.
#[test]
#[ignore = "замер, не проверка"]
fn frame_cost_100k() {
    let mut h = H::new(100_000, rig());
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
            "vtable {scenario}: median {:.0} us, p90 {:.0} us",
            samples[200], samples[360]
        );
    }
}
