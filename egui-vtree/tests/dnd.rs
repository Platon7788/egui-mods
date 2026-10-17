//! Перетаскивание узлов дерева и перенос дерево ↔ таблица (заявка VectRE
//! 2026-09-25): opt-in флаги, зоны Before/Into/After, «внутрь» только у
//! контейнеров, защита от циклов, фильтр источников, мультивыделение,
//! подсветка с отступом, `double_click_toggles`, автопрокрутка, Esc.
//!
//! Геометрия: дерево в `(0,0)–(300,300)`, таблица в `(320,0)–(620,300)`;
//! у обоих шапка 20 px и строки по 20 px — строка `i` занимает
//! `y ∈ [20 + 20·i, 40 + 20·i)`.
//!
//! Дерево (все раскрыты): `P0 { S0a, S0b }`, `P1 { S1a }`, `P2` (пустой
//! проект — `accepts_children`), плоские строки 0…5.

use std::cmp::Ordering;
use std::time::Duration;

use eframe::egui::{
    Color32, CursorIcon, DragAndDrop, Event, Id, Key, Modifiers, Pos2, Rect, Ui, UiBuilder,
};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use egui_vtable::{CELL_PAD_X, TableConfig, TableEvents, TableRow, TableState, virtual_table};
use egui_vtree::{
    ColumnDef, DragItems, DropPosition, DropPositions, NodeId, RowDragPayload, TableTheme,
    TreeArena, TreeConfig, TreeEvents, TreeNode, TreeState, dragged_nodes, virtual_tree,
};

struct N {
    name: String,
    container: bool,
    draggable: bool,
    only_from: Option<Id>,
}

impl N {
    fn new(name: &str, container: bool) -> Self {
        Self {
            name: name.to_owned(),
            container,
            draggable: true,
            only_from: None,
        }
    }
}

impl TreeNode for N {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.name);
    }
    fn draggable(&self) -> bool {
        self.draggable
    }
    fn accepts_children(&self) -> bool {
        self.container
    }
    fn accepts_drop(&self, payload: &RowDragPayload, _pos: DropPosition) -> bool {
        self.only_from.is_none_or(|s| s == payload.source)
    }
}

struct Sample(u32);

impl TableRow for Sample {
    fn cell(&self, _col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "s{}", self.0);
    }
    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, _needle: &str) -> bool {
        true
    }
}

const TREE_ID: &str = "projects";
const TABLE_ID: &str = "free-samples";
const TREE: Rect = Rect {
    min: Pos2::new(0.0, 0.0),
    max: Pos2::new(300.0, 300.0),
};
const TABLE: Rect = Rect {
    min: Pos2::new(320.0, 0.0),
    max: Pos2::new(620.0, 300.0),
};

/// Точка на доле `f` высоты строки `i` дерева.
fn tree_at(i: usize, f: f32) -> Pos2 {
    Pos2::new(150.0, 20.0 + 20.0 * i as f32 + 20.0 * f)
}

fn tree_row(i: usize) -> Pos2 {
    tree_at(i, 0.5)
}

fn table_row(i: usize) -> Pos2 {
    Pos2::new(450.0, 30.0 + 20.0 * i as f32)
}

struct Ids {
    p0: NodeId,
    s0a: NodeId,
    s0b: NodeId,
    p1: NodeId,
    s1a: NodeId,
    p2: NodeId,
}

struct H {
    arena: TreeArena<N>,
    ids: Ids,
    tcols: Vec<ColumnDef>,
    tcfg: TreeConfig,
    tstate: TreeState,
    samples: Vec<Sample>,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    state: TableState,
    theme: TableTheme,
    /// Рисовать таблицу рядом с деревом.
    with_table: bool,
}

impl H {
    fn new() -> Self {
        let mut arena = TreeArena::new();
        let p0 = arena.add_root(N::new("P0", true));
        let s0a = arena.add_child(p0, N::new("S0a", false)).unwrap();
        let s0b = arena.add_child(p0, N::new("S0b", false)).unwrap();
        let p1 = arena.add_root(N::new("P1", true));
        let s1a = arena.add_child(p1, N::new("S1a", false)).unwrap();
        let p2 = arena.add_root(N::new("P2", true));
        assert!(arena.set_expanded(p0, true) && arena.set_expanded(p1, true));
        Self {
            arena,
            ids: Ids {
                p0,
                s0a,
                s0b,
                p1,
                s1a,
                p2,
            },
            tcols: vec![ColumnDef::new("name").fixed(200.0)],
            tcfg: TreeConfig {
                drag_rows: true,
                accept_drops: true,
                ..TreeConfig::default()
            },
            tstate: TreeState::new(),
            samples: (0..5).map(Sample).collect(),
            cols: vec![ColumnDef::new("sample").fixed(200.0)],
            cfg: TableConfig {
                drag_rows: true,
                accept_drops: true,
                drop_positions: DropPositions::INTO,
                ..TableConfig::default()
            },
            state: TableState::new(),
            theme: TableTheme::default(),
            with_table: true,
        }
    }

    fn frame(&mut self, rig: &Rig, events: Vec<Event>) -> (FrameOutput, TreeEvents, TableEvents) {
        let mut te = TreeEvents::default();
        let mut be = TableEvents::default();
        let out = rig.frame(events, |ui: &mut Ui| {
            te = ui
                .scope_builder(UiBuilder::new().max_rect(TREE), |ui| {
                    virtual_tree(
                        ui,
                        Id::unique(TREE_ID),
                        &mut self.arena,
                        &self.tcols,
                        &self.tcfg,
                        &self.theme,
                        &mut self.tstate,
                    )
                })
                .inner;
            if self.with_table {
                be = ui
                    .scope_builder(UiBuilder::new().max_rect(TABLE), |ui| {
                        virtual_table(
                            ui,
                            Id::unique(TABLE_ID),
                            &self.samples,
                            0,
                            &self.cols,
                            &self.cfg,
                            &self.theme,
                            &mut self.state,
                        )
                    })
                    .inner;
            }
        });
        (out, te, be)
    }

    fn tree(&mut self, rig: &Rig, events: Vec<Event>) -> TreeEvents {
        self.frame(rig, events).1
    }

    fn moved(&mut self, rig: &Rig, p: Pos2) -> (TreeEvents, TableEvents) {
        let (_, t, b) = self.frame(rig, vec![Event::PointerMoved(p)]);
        (t, b)
    }

    /// Нажать в `from`, сдвинуть за порог к `to` (два кадра движения).
    /// Возвращает `drag_started` дерева и таблицы за эти кадры.
    fn start_drag(&mut self, rig: &Rig, from: Pos2, to: Pos2) -> (Option<NodeId>, Option<usize>) {
        let _ = self.frame(rig, ev::press(from, Modifiers::NONE));
        let (ta, ba) = self.moved(rig, from + (to - from) * 0.5);
        let (tb, bb) = self.moved(rig, to);
        (
            ta.drag_started.or(tb.drag_started),
            ba.drag_started.or(bb.drag_started),
        )
    }

    fn release(&mut self, rig: &Rig, p: Pos2) -> (TreeEvents, TableEvents) {
        let (_, t, b) = self.frame(rig, ev::release(p, Modifiers::NONE));
        (t, b)
    }
}

fn rig() -> Rig {
    Rig::new([640.0, 320.0]).warmed_up()
}

fn payload(rig: &Rig) -> Option<RowDragPayload> {
    DragAndDrop::payload::<RowDragPayload>(rig.ctx()).map(|p| (*p).clone())
}

fn no_dnd(e: &TreeEvents) -> bool {
    e.drag_started.is_none()
        && !e.dragging
        && e.drop_hover.is_none()
        && e.dropped_on.is_none()
        && e.drop_position.is_none()
        && !e.drop_allowed()
        && !e.dropped
        && e.drop_payload.is_none()
}

#[test]
fn defaults_are_off() {
    let cfg = TreeConfig::default();
    assert!(!cfg.drag_rows && !cfg.accept_drops);
    assert_eq!(cfg.drop_positions, DropPositions::ALL);
    assert!(cfg.drop_highlight && cfg.double_click_toggles);
}

#[test]
fn flags_off_change_nothing() {
    let rig = rig();
    let mut h = H::new();
    h.tcfg = TreeConfig::default();
    h.with_table = false;
    h.tree(&rig, vec![]);
    h.tree(&rig, ev::press(tree_row(1), Modifiers::NONE));
    for p in [tree_row(2), tree_row(4)] {
        let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(p)]);
        assert!(no_dnd(&e), "{e:?}");
        assert_ne!(out.cursor_icon(), CursorIcon::NoDrop);
    }
    assert!(payload(&rig).is_none());
    let (e, _) = h.release(&rig, tree_row(4));
    assert!(no_dnd(&e));
    let e = h.tree(&rig, ev::click(tree_row(3), Modifiers::NONE));
    assert_eq!(e.clicked, Some(h.ids.p1));
}

#[test]
fn drag_started_after_threshold_with_node_payload() {
    let rig = rig();
    let mut h = H::new();
    h.tree(&rig, vec![]);
    let from = tree_row(1);
    let e = h.tree(&rig, ev::press(from, Modifiers::NONE));
    assert!(e.drag_started.is_none());
    let (e, _) = h.moved(&rig, from + eframe::egui::Vec2::new(3.0, 0.0));
    assert!(e.drag_started.is_none() && !e.dragging, "в пределах порога");
    let (e, _) = h.moved(&rig, tree_row(3));
    assert_eq!(e.drag_started, Some(h.ids.s0a));
    assert!(e.dragging);
    let p = payload(&rig).unwrap();
    assert_eq!(p.source, Id::unique(TREE_ID));
    assert_eq!(dragged_nodes(&p), Some(vec![h.ids.s0a]));
    h.release(&rig, tree_row(3));
    assert!(payload(&rig).is_none());
}

#[test]
fn non_draggable_node_does_not_start_drag() {
    let rig = rig();
    let mut h = H::new();
    h.arena.get_mut(h.ids.p2).unwrap().data_mut().draggable = false;
    h.tree(&rig, vec![]);
    let (t, _) = h.start_drag(&rig, tree_row(5), tree_row(2));
    assert!(t.is_none());
    assert!(payload(&rig).is_none());
    h.release(&rig, tree_row(2));
}

#[test]
fn positions_before_into_after_and_leaf_has_no_into() {
    let rig = rig();
    let mut h = H::new();
    h.with_table = false;
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(4), tree_row(2)); // тащим S1a
    use DropPosition::{After, Before, Into};
    // P0 — контейнер с детьми: три зоны.
    for (f, want) in [(0.1, Before), (0.5, Into), (0.9, After)] {
        let (e, _) = h.moved(&rig, tree_at(0, f));
        assert_eq!(e.drop_hover.map(|x| x.0), Some(h.ids.p0));
        assert_eq!(e.drop_position, Some(want), "P0, доля {f}");
    }
    // S0a — лист: «внутрь» нельзя, середина делится на «перед»/«после».
    for (f, want) in [(0.1, Before), (0.45, Before), (0.55, After), (0.9, After)] {
        let (e, _) = h.moved(&rig, tree_at(1, f));
        assert_eq!(e.drop_hover.map(|x| x.0), Some(h.ids.s0a));
        assert_eq!(e.drop_position, Some(want), "S0a, доля {f}");
    }
    // P2 — пустой, но `accepts_children`: «внутрь» можно.
    let (e, _) = h.moved(&rig, tree_row(5));
    assert_eq!(e.drop_position, Some(Into));
    let (e, _) = h.release(&rig, tree_row(5));
    assert_eq!(e.dropped_on, Some(h.ids.p2));
    assert_eq!(e.drop_position, Some(Into));
    assert_eq!(
        e.drop_payload.as_deref().and_then(dragged_nodes),
        Some(vec![h.ids.s1a])
    );

    // Только «внутрь»: у листа позиций нет — «нельзя».
    h.tcfg.drop_positions = DropPositions::INTO;
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(4), tree_row(2));
    let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(tree_row(1))]);
    assert!(e.drop_hover.is_none());
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    let (e, _) = h.moved(&rig, tree_row(3));
    assert_eq!(e.drop_position, Some(Into));
    h.release(&rig, tree_row(3));
}

#[test]
fn node_cannot_be_dropped_into_itself_or_descendants() {
    let rig = rig();
    let mut h = H::new();
    h.with_table = false;
    h.tree(&rig, vec![]);
    let (t, _) = h.start_drag(&rig, tree_row(0), tree_row(3)); // тащим P0
    assert_eq!(t, Some(h.ids.p0));
    for (i, what) in [(0, "сам"), (1, "ребёнок"), (2, "ребёнок")] {
        let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(tree_row(i))]);
        assert!(e.drop_hover.is_none() && !e.drop_allowed(), "{what}");
        assert_eq!(out.cursor_icon(), CursorIcon::NoDrop, "{what}");
    }
    let (e, _) = h.release(&rig, tree_row(2));
    assert!(
        e.dropped_on.is_none() && !e.dropped,
        "в своё поддерево — нет"
    );
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(0), tree_row(3));
    let (e, _) = h.moved(&rig, tree_row(4));
    assert_eq!(
        e.drop_hover.map(|x| x.0),
        Some(h.ids.s1a),
        "чужое поддерево — можно"
    );
    h.release(&rig, tree_row(4));
}

#[test]
fn accepts_drop_filters_sources() {
    let rig = rig();
    let mut h = H::new();
    // P1 принимает только из таблицы свободных семплов.
    h.arena.get_mut(h.ids.p1).unwrap().data_mut().only_from = Some(Id::unique(TABLE_ID));
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(1), tree_row(2)); // S0a из дерева
    let (e, _) = h.moved(&rig, tree_row(3));
    assert!(e.drop_hover.is_none(), "из дерева в P1 — нельзя");
    let (e, _) = h.release(&rig, tree_row(3));
    assert!(e.dropped_on.is_none());
    h.tree(&rig, vec![]);

    let (_, b) = h.start_drag(&rig, table_row(1), table_row(3));
    assert_eq!(b, Some(1));
    let (e, _) = h.moved(&rig, tree_row(3));
    assert_eq!(
        e.drop_hover.map(|x| x.0),
        Some(h.ids.p1),
        "из таблицы — можно"
    );
    let (e, _) = h.release(&rig, tree_row(3));
    assert_eq!(e.dropped_on, Some(h.ids.p1));
}

#[test]
fn tree_to_table_and_table_to_tree() {
    let rig = rig();
    let mut h = H::new();
    h.tree(&rig, vec![]);

    // Дерево → таблица.
    let (t, _) = h.start_drag(&rig, tree_row(2), tree_row(4));
    assert_eq!(t, Some(h.ids.s0b));
    let (te, be) = h.moved(&rig, table_row(2));
    assert!(te.dragging, "источник видит свой drag");
    assert_eq!(be.drop_hover.map(|x| x.0), Some(2));
    assert_eq!(be.drop_position, Some(DropPosition::Into));
    assert!(te.drop_hover.is_none(), "дерево — не под указателем");
    let (te, be) = h.release(&rig, table_row(2));
    assert!(!te.dragging);
    assert_eq!(be.dropped_on, Some(2));
    let p = be.drop_payload.expect("payload в событии");
    assert_eq!(p.source, Id::unique(TREE_ID));
    assert_eq!(dragged_nodes(&p), Some(vec![h.ids.s0b]));
    assert!(p.rows_iter().is_none());
    h.tree(&rig, vec![]);

    // Таблица → дерево.
    let (_, b) = h.start_drag(&rig, table_row(3), table_row(4));
    assert_eq!(b, Some(3));
    let (te, be) = h.moved(&rig, tree_row(3));
    assert!(be.dragging);
    assert_eq!(te.drop_hover.map(|x| x.0), Some(h.ids.p1));
    assert_eq!(te.drop_position, Some(DropPosition::Into));
    let (te, _) = h.release(&rig, tree_row(3));
    assert_eq!(te.dropped_on, Some(h.ids.p1));
    let p = te.drop_payload.expect("payload в событии");
    assert_eq!(p.source, Id::unique(TABLE_ID));
    assert_eq!(p.items, DragItems::Rows(vec![3]));
    assert!(dragged_nodes(&p).is_none());
}

#[test]
fn multi_selection_of_nodes_is_dragged_in_flat_order() {
    let rig = rig().sync_modifiers(ModifierSync::FromKeysAndPointer);
    let mut h = H::new();
    h.with_table = false;
    h.tree(&rig, vec![]);
    h.tree(&rig, ev::click(tree_row(4), Modifiers::NONE));
    h.tree(&rig, ev::click(tree_row(1), Modifiers::CTRL));
    assert_eq!(h.tstate.selection_len(), 2);
    let (t, _) = h.start_drag(&rig, tree_row(4), tree_row(5));
    assert_eq!(t, Some(h.ids.s1a));
    assert_eq!(
        payload(&rig).as_ref().and_then(dragged_nodes),
        Some(vec![h.ids.s0a, h.ids.s1a]),
        "порядок плоского вида"
    );
    let (e, _) = h.moved(&rig, tree_row(1));
    assert!(e.drop_hover.is_none(), "выделенный узел тоже тащится");
    let (e, _) = h.moved(&rig, tree_row(2));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(h.ids.s0b));
    h.release(&rig, tree_row(2));
    assert_eq!(h.tstate.selection_len(), 2, "выделение не тронуто");
}

#[test]
fn between_line_starts_at_node_indent() {
    let rig = rig();
    let mut h = H::new();
    h.with_table = false;
    h.theme.drop_target = Color32::from_rgb(1, 250, 3);
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(4), tree_row(3));
    let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(tree_at(1, 0.1))]);
    assert_eq!(e.drop_position, Some(DropPosition::Before));
    let lines = out.rects_with_fill(h.theme.drop_target);
    assert_eq!(lines.len(), 1);
    // S0a на глубине 1: линия от отступа (16 px на уровень).
    assert!((lines[0].rect.left() - (CELL_PAD_X + 16.0)).abs() < 0.01);
    assert!((lines[0].rect.center().y - 40.0).abs() < 0.01);
    // «Внутрь» P1 — рамка на всю строку.
    let (out, _, _) = h.frame(&rig, vec![Event::PointerMoved(tree_row(3))]);
    let frame: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == h.theme.drop_target)
        .collect();
    assert_eq!(frame.len(), 1);
    assert!(frame[0].rect.left() < 2.0 && frame[0].rect.width() > 250.0);
    h.release(&rig, tree_row(3));
}

#[test]
fn between_line_follows_first_column_padding() {
    let rig = rig();
    let mut h = H::new();
    h.with_table = false;
    h.tcols = vec![ColumnDef::new("name").fixed(200.0).padding_x(1.0)];
    h.theme.drop_target = Color32::from_rgb(1, 250, 3);
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(4), tree_row(3));
    // S0a (глубина 1): линия от плотного отступа колонки, а не от CELL_PAD_X.
    let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(tree_at(1, 0.1))]);
    assert_eq!(e.drop_position, Some(DropPosition::Before));
    let lines = out.rects_with_fill(h.theme.drop_target);
    assert_eq!(lines.len(), 1);
    assert!(
        (lines[0].rect.left() - (1.0 + 16.0)).abs() < 0.01,
        "{:?}",
        lines[0].rect
    );
    // Корень P1 (глубина 0): линия от самого отступа колонки.
    let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(tree_at(3, 0.1))]);
    assert_eq!(e.drop_position, Some(DropPosition::Before));
    let lines = out.rects_with_fill(h.theme.drop_target);
    assert_eq!(lines.len(), 1);
    assert!(
        (lines[0].rect.left() - 1.0).abs() < 0.01,
        "{:?}",
        lines[0].rect
    );
    h.release(&rig, tree_at(3, 0.1));
}

#[test]
fn double_click_toggles_flag() {
    let rig = rig().dt(0.05);
    let mut h = H::new();
    h.with_table = false;
    h.tree(&rig, vec![]);
    let e = h.tree(&rig, ev::double_click(tree_row(0), Modifiers::NONE));
    assert_eq!(e.double_clicked, Some(h.ids.p0));
    assert_eq!(e.toggled_expand, Some(h.ids.p0));
    assert!(
        !h.arena.get(h.ids.p0).unwrap().expanded(),
        "по умолчанию сворачивает"
    );

    h.tcfg.double_click_toggles = false;
    rig.set_dt(1.0);
    h.tree(&rig, vec![]);
    rig.set_dt(0.05);
    let e = h.tree(&rig, ev::double_click(tree_row(0), Modifiers::NONE));
    assert_eq!(e.double_clicked, Some(h.ids.p0), "событие есть");
    assert_eq!(e.toggled_expand, None);
    assert!(
        !h.arena.get(h.ids.p0).unwrap().expanded(),
        "раскрытие не тронуто"
    );
    // Треугольник по-прежнему раскрывает.
    let e = h.tree(
        &rig,
        ev::click(Pos2::new(CELL_PAD_X + 7.0, 30.0), Modifiers::NONE),
    );
    assert_eq!(e.toggled_expand, Some(h.ids.p0));
}

#[test]
fn tree_autoscroll_and_escape() {
    let rig = rig();
    let mut h = H::new();
    h.with_table = false;
    for i in 0..60 {
        h.arena.add_root(N::new(&format!("X{i}"), false));
    }
    h.tree(&rig, vec![]);
    h.start_drag(&rig, tree_row(1), tree_row(3));
    h.moved(&rig, Pos2::new(150.0, 297.0));
    let (out, _, _) = h.frame(&rig, vec![]);
    assert!(h.tstate.scroll_row() > 0.0, "у нижней кромки дерево едет");
    assert_eq!(out.repaint_delay(), Duration::ZERO);
    let e = h.tree(&rig, ev::key(Key::Escape, Modifiers::NONE));
    assert!(!e.dragging && e.drop_hover.is_none(), "Esc отменил drag");
    let (e, _) = h.release(&rig, Pos2::new(150.0, 297.0));
    assert!(no_dnd(&e), "после Esc сброса нет");
    let (out, e, _) = h.frame(&rig, vec![]);
    assert!(no_dnd(&e));
    let _ = out;
    let (out, _, _) = h.frame(&rig, vec![]);
    assert_eq!(out.repaint_delay(), Duration::MAX, "после drag — тишина");
}

// ─── B10: подсветка цели не заходит на шапку ───────────────────────────

#[test]
fn drop_highlight_is_clipped_to_the_body_below_the_header() {
    let rig = rig();
    let mut h = H::new();
    h.with_table = false;
    h.tcfg.snap_scroll = false;
    h.theme.drop_target = Color32::from_rgb(1, 250, 3);
    for i in 0..20 {
        h.arena.add_root(N::new(&format!("extra{i}"), false));
    }
    h.tree(&rig, vec![Event::PointerMoved(tree_row(3))]);
    h.tree(
        &rig,
        vec![ev::wheel(
            eframe::egui::Vec2::new(0.0, -10.0),
            Modifiers::NONE,
        )],
    );
    for _ in 0..8 {
        h.tree(&rig, vec![]);
    }
    h.start_drag(&rig, tree_row(5), tree_row(3));
    // Верхняя строка уехала под шапку на 10 px; указатель — на её видимой части.
    let (out, e, _) = h.frame(&rig, vec![Event::PointerMoved(Pos2::new(150.0, 24.0))]);
    assert!(e.drop_hover.is_some(), "цель под указателем");
    let marks: Vec<_> = out
        .flat_clipped()
        .into_iter()
        .filter(|(_, s)| match s {
            eframe::egui::Shape::Rect(r) => {
                r.stroke.color == h.theme.drop_target || r.fill == h.theme.drop_target
            }
            _ => false,
        })
        .collect();
    assert!(!marks.is_empty(), "подсветка нарисована");
    for (clip, _) in &marks {
        assert!(
            clip.top() >= 20.0 - 0.01,
            "подсветка зашла на шапку: {clip:?}"
        );
    }
    h.release(&rig, Pos2::new(150.0, 24.0));
}
