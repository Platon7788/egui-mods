//! Перетаскивание узлов дерева — вторая заявка VectRE (2026-09-26): вето и
//! подсветка сброса в пустое место (`accepts_drop_empty`), свои узлы после
//! пересборки арены посреди drag (по `key`), подпись у указателя
//! (`drag_label`).
//!
//! Геометрия: дерево в `(0,0)–(300,300)`, шапка 20 px, строки по 20 px —
//! строка `i` занимает `y ∈ [20 + 20·i, 40 + 20·i)`. Все узлы раскрыты.

use eframe::egui::{Color32, CursorIcon, Event, Id, Modifiers, Pos2, Rect, UiBuilder};
use egui_test_rig::{FrameOutput, Rig, ev};
use egui_vtree::{
    ColumnDef, DropHover, DropPositions, NodeId, RowDragPayload, TableTheme, TreeArena, TreeConfig,
    TreeEvents, TreeNodeCtx, TreeState, virtual_tree_with,
};

/// Правила дерева — контекст `virtual_tree_with`.
#[derive(Default)]
struct Policy {
    deny_empty_from: Option<Id>,
    label: bool,
    keys: bool,
}

/// Узел: имя и устойчивый id модели.
struct N {
    name: &'static str,
    uid: u64,
    container: bool,
}

impl TreeNodeCtx<Policy> for N {
    fn cell(&self, _ctx: &Policy, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(self.name);
    }
    fn accepts_children(&self, _ctx: &Policy) -> bool {
        self.container
    }
    fn key(&self, ctx: &Policy) -> Option<u64> {
        ctx.keys.then_some(self.uid)
    }
    fn accepts_drop_empty(ctx: &Policy, payload: &RowDragPayload) -> bool {
        ctx.deny_empty_from != Some(payload.source)
    }
    fn drag_label(
        ctx: &Policy,
        payload: &RowDragPayload,
        hover: DropHover<'_, Self, NodeId>,
    ) -> Option<String> {
        if !ctx.label {
            return None;
        }
        Some(match (hover.allowed, hover.row) {
            (false, _) => "нельзя".to_owned(),
            (true, Some((n, _))) => format!("{} → {}", payload.len(), n.name),
            (true, None) => format!("{} → в корень", payload.len()),
        })
    }
}

const ID: &str = "dnd-ctx-tree";
const TREE: Rect = Rect {
    min: Pos2::new(0.0, 0.0),
    max: Pos2::new(300.0, 300.0),
};

fn row(i: usize) -> Pos2 {
    Pos2::new(150.0, 30.0 + 20.0 * i as f32)
}

/// Собрать арену: `(имя, uid, контейнер, родитель — индекс в списке)`.
fn build(spec: &[(&'static str, u64, bool, Option<usize>)]) -> (TreeArena<N>, Vec<NodeId>) {
    let mut arena = TreeArena::new();
    let mut ids: Vec<NodeId> = Vec::new();
    for &(name, uid, container, parent) in spec {
        let n = N {
            name,
            uid,
            container,
        };
        let id = match parent {
            None => arena.add_root(n),
            Some(p) => arena.add_child(ids[p], n).unwrap(),
        };
        ids.push(id);
    }
    for &id in &ids {
        let _ = arena.set_expanded(id, true);
    }
    (arena, ids)
}

/// Исходное дерево: `P0 { S0a, S0b }`, `P1 { S1a }`, `P2`.
const SPEC: &[(&str, u64, bool, Option<usize>)] = &[
    ("P0", 10, true, None),
    ("S0a", 11, false, Some(0)),
    ("S0b", 12, false, Some(0)),
    ("P1", 20, true, None),
    ("S1a", 21, false, Some(3)),
    ("P2", 30, true, None),
];

struct H {
    arena: TreeArena<N>,
    policy: Policy,
    cols: Vec<ColumnDef>,
    cfg: TreeConfig,
    theme: TableTheme,
    state: TreeState,
}

impl H {
    fn new() -> Self {
        Self {
            arena: build(SPEC).0,
            policy: Policy::default(),
            cols: vec![ColumnDef::new("name").fixed(200.0)],
            cfg: TreeConfig {
                drag_rows: true,
                accept_drops: true,
                drop_positions: DropPositions::INTO,
                ..TreeConfig::default()
            },
            theme: TableTheme {
                drop_target: Color32::from_rgb(250, 10, 200),
                drop_denied: Color32::from_rgb(255, 0, 1),
                ..TableTheme::default()
            },
            state: TreeState::new(),
        }
    }

    fn frame(&mut self, rig: &Rig, events: Vec<Event>) -> (FrameOutput, TreeEvents) {
        let mut e = TreeEvents::default();
        let out = rig.frame(events, |ui| {
            e = ui
                .scope_builder(UiBuilder::new().max_rect(TREE), |ui| {
                    virtual_tree_with(
                        ui,
                        Id::unique(ID),
                        &mut self.arena,
                        &self.policy,
                        &self.cols,
                        &self.cfg,
                        &self.theme,
                        &mut self.state,
                    )
                })
                .inner;
        });
        (out, e)
    }

    fn at(&mut self, rig: &Rig, p: Pos2) -> (FrameOutput, TreeEvents) {
        self.frame(rig, vec![Event::PointerMoved(p)])
    }

    fn start_drag(&mut self, rig: &Rig, from: Pos2, to: Pos2) -> Option<NodeId> {
        let _ = self.frame(rig, ev::press(from, Modifiers::NONE));
        let a = self.at(rig, from + (to - from) * 0.5).1;
        let b = self.at(rig, to).1;
        a.drag_started.or(b.drag_started)
    }

    fn release(&mut self, rig: &Rig, p: Pos2) -> TreeEvents {
        self.frame(rig, ev::release(p, Modifiers::NONE)).1
    }
}

fn rig() -> Rig {
    Rig::new([400.0, 320.0]).warmed_up()
}

fn stroked(out: &FrameOutput, c: Color32) -> Vec<Rect> {
    out.rects()
        .into_iter()
        .filter(|r| r.stroke.color == c)
        .map(|r| r.rect)
        .collect()
}

/// Имя узла `id` в арене `h`.
fn name(h: &H, id: NodeId) -> &'static str {
    h.arena.get(id).unwrap().data().name
}

// ─── Пустое место под строками ─────────────────────────────────────────

#[test]
fn empty_space_allowed_by_default_with_highlight() {
    let rig = rig();
    let mut h = H::new();
    h.frame(&rig, vec![]);
    h.start_drag(&rig, row(1), row(3));
    let empty = Pos2::new(150.0, 250.0);
    let (out, e) = h.at(&rig, empty);
    assert!(e.drop_allowed() && e.drop_hover.is_none());
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    let frames = stroked(&out, h.theme.drop_target);
    assert_eq!(frames.len(), 1, "{frames:?}");
    // Шесть строк: низ последней — y = 140.
    assert!(frames[0].top() >= 140.0 && frames[0].top() < 142.0);
    assert!(frames[0].bottom() > 297.0);
    let e = h.release(&rig, empty);
    assert!(e.dropped && e.dropped_on.is_none());
}

#[test]
fn empty_space_veto() {
    let rig = rig();
    let mut h = H::new();
    h.policy.deny_empty_from = Some(Id::unique(ID));
    h.frame(&rig, vec![]);
    h.start_drag(&rig, row(1), row(3));
    let empty = Pos2::new(150.0, 250.0);
    let (out, e) = h.at(&rig, empty);
    assert!(!e.drop_allowed() && e.drop_payload.is_none());
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    let denied = stroked(&out, h.theme.drop_denied);
    assert_eq!(denied.len(), 1);
    assert!(denied[0].top() >= 140.0);
    let e = h.release(&rig, empty);
    assert!(!e.dropped, "{e:?}");
}

// ─── Пересборка арены посреди drag ─────────────────────────────────────

/// Та же модель, собранная заново с новым узлом `X` под `P1` перед `S1a`:
/// `NodeId` прежнего `S1a` (5-й слот) в новой арене — у `X`.
const SPEC_X: &[(&str, u64, bool, Option<usize>)] = &[
    ("P0", 10, true, None),
    ("S0a", 11, false, Some(0)),
    ("S0b", 12, false, Some(0)),
    ("P1", 20, true, None),
    ("X", 22, false, Some(3)),
    ("S1a", 21, false, Some(3)),
    ("P2", 30, true, None),
];

#[test]
fn own_node_is_found_by_key_after_arena_rebuild() {
    let rig = rig();
    let mut h = H::new();
    h.policy.keys = true;
    h.cfg.drop_positions = DropPositions::BETWEEN;
    h.frame(&rig, vec![]);
    let dragged = h.start_drag(&rig, row(4), row(1)).unwrap();
    assert_eq!(name(&h, dragged), "S1a");

    let (arena, ids) = build(SPEC_X);
    assert_eq!(ids[4], dragged, "тот же NodeId — у другого узла (X)");
    h.arena = arena;
    // Плоский вид: P0, S0a, S0b, P1, X, S1a, P2.
    let (out, e) = h.at(&rig, row(4));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(ids[4]), "X — чужой: {e:?}");
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    let (out, e) = h.at(&rig, row(5));
    assert!(e.drop_hover.is_none(), "S1a — свой по ключу: {e:?}");
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    let e = h.release(&rig, row(4));
    assert_eq!(e.dropped_on, Some(ids[4]));
}

#[test]
fn own_subtree_is_found_by_key_after_arena_rebuild() {
    let rig = rig();
    let mut h = H::new();
    h.policy.keys = true;
    h.cfg.drop_positions = DropPositions::BETWEEN;
    h.frame(&rig, vec![]);
    // Тащим P1 (4-й слот) вместе с поддеревом.
    let dragged = h.start_drag(&rig, row(3), row(0)).unwrap();
    assert_eq!(name(&h, dragged), "P1");
    // Новая арена: новый корень Z в начале — все слоты сдвинулись, слот
    // прежнего P1 теперь у S0b.
    let spec: Vec<_> = std::iter::once(("Z", 99, true, None))
        .chain(
            SPEC.iter()
                .map(|&(n, u, c, p)| (n, u, c, p.map(|i: usize| i + 1))),
        )
        .collect();
    let (arena, _) = build(&spec);
    assert_eq!(name_in(&arena, dragged), "S0b");
    h.arena = arena;
    // Плоский вид: Z, P0, S0a, S0b, P1, S1a, P2.
    for (i, own) in [
        (0, false),
        (1, false),
        (3, false),
        (4, true),
        (5, true),
        (6, false),
    ] {
        let (_, e) = h.at(&rig, row(i));
        assert_eq!(e.drop_hover.is_none(), own, "строка {i}: {e:?}");
    }
    h.release(&rig, row(6));
}

fn name_in(arena: &TreeArena<N>, id: NodeId) -> &'static str {
    arena.get(id).unwrap().data().name
}

#[test]
fn without_keys_arena_rebuild_forgets_own_nodes() {
    let rig = rig();
    let mut h = H::new();
    h.cfg.drop_positions = DropPositions::BETWEEN;
    h.frame(&rig, vec![]);
    let dragged = h.start_drag(&rig, row(4), row(1)).unwrap();
    let (arena, ids) = build(SPEC_X);
    assert_eq!(ids[4], dragged);
    h.arena = arena;
    // Ключей нет: X с тем же NodeId больше не считается своим.
    let (_, e) = h.at(&rig, row(4));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(ids[4]));
    h.release(&rig, row(4));
}

#[test]
fn same_arena_edits_keep_origin() {
    // Правки той же арены (добавление узла) — `NodeId` генерационные,
    // происхождение остаётся верным и без ключей.
    let rig = rig();
    let mut h = H::new();
    h.cfg.drop_positions = DropPositions::BETWEEN;
    h.frame(&rig, vec![]);
    let dragged = h.start_drag(&rig, row(4), row(1)).unwrap();
    let p1 = h.arena.roots()[1];
    let x = h
        .arena
        .insert_at(
            Some(p1),
            0,
            N {
                name: "X",
                uid: 22,
                container: false,
            },
        )
        .unwrap();
    // Плоский вид: P0, S0a, S0b, P1, X, S1a, P2.
    let (_, e) = h.at(&rig, row(4));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(x));
    let (_, e) = h.at(&rig, row(5));
    assert!(e.drop_hover.is_none(), "S1a ({dragged:?}) — свой");
    h.release(&rig, row(4));
}

// ─── Подпись у указателя ───────────────────────────────────────────────

#[test]
fn drag_label_in_tree() {
    let rig = rig();
    let mut h = H::new();
    h.frame(&rig, vec![]);
    h.start_drag(&rig, row(1), row(3));
    let (out, _) = h.at(&rig, row(3));
    assert!(
        out.texts().iter().all(|t| !t.contains('→')),
        "по умолчанию выключено"
    );

    h.policy.label = true;
    let (out, _) = h.at(&rig, row(3));
    assert!(out.has_text("1 → P1"), "{:?}", out.texts());
    let (out, _) = h.at(&rig, row(1));
    assert!(out.has_text("нельзя"), "свой узел");
    assert!(
        out.rects()
            .iter()
            .any(|r| r.fill == h.theme.bg && r.stroke.color == h.theme.drop_denied)
    );
    let (out, _) = h.at(&rig, Pos2::new(150.0, 250.0));
    assert!(out.has_text("1 → в корень"));
    h.release(&rig, Pos2::new(150.0, 250.0));
}

// ─── Шапка — зона «нельзя», drop_hovering (RV-H H5) ────────────────────

#[test]
fn header_is_a_denied_zone_and_hovering_reports_zone() {
    let rig = rig();
    let mut h = H::new();
    h.policy.label = true;
    let (_, idle) = h.frame(&rig, vec![]);
    assert_eq!(idle.drop_hovering, None);
    let body = idle.body_rect.expect("прямоугольник тела");
    assert_eq!(body.top(), 20.0);
    h.start_drag(&rig, row(1), row(3));

    // Над шапкой: «нельзя», NoDrop, Some(false), сброса нет.
    let p = Pos2::new(150.0, 10.0);
    let (out, e) = h.at(&rig, p);
    assert!(out.has_text("нельзя"), "{:?}", out.texts());
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    assert_eq!(e.drop_hovering, Some(false));
    assert!(!e.drop_allowed() && e.drop_hover.is_none());
    let e = h.release(&rig, p);
    assert!(!e.dropped && e.dropped_on.is_none());

    // Над телом: можно — Some(true); свой узел — Some(false).
    h.start_drag(&rig, row(1), row(3));
    let (_, e) = h.at(&rig, row(3));
    assert_eq!((e.drop_hovering, e.drop_allowed()), (Some(true), true));
    let (_, e) = h.at(&rig, row(1));
    assert_eq!((e.drop_hovering, e.drop_allowed()), (Some(false), false));
    // Вне дерева — ничего.
    let (_, e) = h.at(&rig, Pos2::new(150.0, 310.0));
    assert_eq!(e.drop_hovering, None);
    h.release(&rig, Pos2::new(150.0, 310.0));
}

#[test]
fn no_header_zone_without_accept_drops() {
    let rig = rig();
    let mut h = H::new();
    h.policy.label = true;
    h.frame(&rig, vec![]);
    h.start_drag(&rig, row(1), row(3));
    h.cfg.accept_drops = false;
    let (out, e) = h.at(&rig, Pos2::new(150.0, 10.0));
    assert!(!out.has_text("нельзя") && e.drop_hovering.is_none());
    h.release(&rig, Pos2::new(150.0, 10.0));
}
