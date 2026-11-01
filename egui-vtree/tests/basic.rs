//! Headless-регрессии `egui-vtree` (из аудита egui-listing, 19.09.2026):
//! фокус держится между кадрами, Enter коммитит инлайн-правку.

use eframe::egui::{self, Id, Modifiers, Pos2, Vec2};
use egui_test_rig::{Rig, ev};
use egui_vtable::{ColumnDef, Selection, TableTheme};
use egui_vtree::{TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree};

struct Item(String);

impl TreeNode for Item {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0);
    }
    fn cell_editable(&self, _col: usize) -> bool {
        true
    }
}

/// Стенд: прогревочный кадр, кадры без времени (`RawInput::time = None`).
fn rig(size: Vec2) -> Rig {
    Rig::new(size).warmed_up().untimed()
}

fn click_at(pos: Pos2) -> Vec<egui::Event> {
    ev::click(pos, Modifiers::NONE)
}

fn key_press(key: egui::Key) -> Vec<egui::Event> {
    ev::key(key, Modifiers::NONE)
}

fn arena(n: usize) -> TreeArena<Item> {
    let mut a = TreeArena::new();
    for i in 0..n {
        a.add_root(Item(format!("node_{i}")));
    }
    a
}

#[test]
fn keyboard_nav_keeps_focus_across_frames() {
    let rig = rig(Vec2::new(400.0, 300.0));
    let mut arena = arena(30);
    let cols = vec![ColumnDef::new("name").fixed(200.0)];
    let cfg = TreeConfig {
        selection: Selection::Single,
        ..Default::default()
    };
    let theme = TableTheme::default();
    let mut state = TreeState::new();
    let roots: Vec<_> = arena.roots().to_vec();
    let run = |ev: Vec<egui::Event>, state: &mut TreeState, arena: &mut TreeArena<Item>| {
        rig.frame(ev, |ui| {
            let _ = virtual_tree(ui, Id::unique("k"), arena, &cols, &cfg, &theme, state);
        });
    };
    run(vec![], &mut state, &mut arena);
    // Заголовок 20 px, строки 20 px → строка 2 ≈ y 70.
    run(click_at(Pos2::new(100.0, 70.0)), &mut state, &mut arena);
    assert_eq!(state.selected().next(), Some(roots[2]));
    for _ in 0..3 {
        run(key_press(egui::Key::ArrowDown), &mut state, &mut arena);
    }
    assert_eq!(
        state.selected().next(),
        Some(roots[5]),
        "три ↓ подряд — три строки, фокус не потерян"
    );
}

#[test]
fn inline_edit_commits_on_enter() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let mut arena = arena(3);
    let cols = vec![ColumnDef::new("name").fixed(200.0)];
    let cfg = TreeConfig {
        selection: Selection::Single,
        text_editable: true,
        ..Default::default()
    };
    let theme = TableTheme::default();
    let mut state = TreeState::new();
    let mut last: Option<String> = None;
    let run = |ev: Vec<egui::Event>,
               state: &mut TreeState,
               arena: &mut TreeArena<Item>,
               last: &mut Option<String>| {
        rig.frame(ev, |ui| {
            let e = virtual_tree(ui, Id::unique("e"), arena, &cols, &cfg, &theme, state);
            if let Some((_, _, v)) = e.cell_edit_committed {
                *last = Some(v);
            }
        });
    };
    run(vec![], &mut state, &mut arena, &mut last);
    run(
        click_at(Pos2::new(100.0, 30.0)),
        &mut state,
        &mut arena,
        &mut last,
    );
    assert!(state.selected().next().is_some());
    run(key_press(egui::Key::F2), &mut state, &mut arena, &mut last);
    assert!(state.is_editing(), "F2 открывает редактор (фокус у дерева)");
    run(vec![], &mut state, &mut arena, &mut last);
    run(
        vec![egui::Event::Text("X".into())],
        &mut state,
        &mut arena,
        &mut last,
    );
    run(
        key_press(egui::Key::Enter),
        &mut state,
        &mut arena,
        &mut last,
    );
    assert!(!state.is_editing());
    let v = last.expect("Enter → cell_edit_committed");
    assert!(v.contains('X'), "{v:?}");
}

// ── Аудит: panic-guards ───────────────────────────────────────────────

#[test]
fn zero_or_nan_row_h_does_not_produce_nan_scroll() {
    // `cfg.row_h == 0.0` даёт `dy / 0 = inf/NaN`, `NaN.clamp = NaN` —
    // без sanity-check `scroll_row` заражался NaN навсегда.
    let rig = rig(Vec2::new(400.0, 300.0));
    let mut arena = arena(20);
    let cols = vec![ColumnDef::new("name").fixed(200.0)];
    let mut cfg = TreeConfig::default();
    cfg.row_h = 0.0;
    let theme = TableTheme::default();
    let mut state = TreeState::new();
    // Кадр с колесом (dy != 0).
    rig.frame(
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, -3.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        }],
        |ui| {
            let _ = virtual_tree(
                ui,
                Id::unique("nan"),
                &mut arena,
                &cols,
                &cfg,
                &theme,
                &mut state,
            );
        },
    );
    // scroll_row финитный.
    assert!(
        state.scroll_row().is_finite(),
        "scroll_row не должен становиться NaN: {}",
        state.scroll_row()
    );
    // NaN row_h — тоже.
    cfg.row_h = f32::NAN;
    rig.frame(vec![], |ui| {
        let _ = virtual_tree(
            ui,
            Id::unique("nan"),
            &mut arena,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    assert!(state.scroll_row().is_finite());
}

#[test]
fn deep_tree_does_not_stack_overflow() {
    // Регрессия: `push_subtree` был рекурсивным. Глубина 5000 обычному
    // потоку падала бы в SO.
    use egui_vtree::TreeArena;
    let mut a: TreeArena<Item> = TreeArena::new();
    let root = a.add_root(Item("root".to_owned()));
    let mut cur = root;
    for i in 0..5000 {
        cur = a.add_child(cur, Item(format!("l{i}"))).expect("живой");
    }
    // Раскроем всю цепочку.
    let mut id = root;
    loop {
        let expandable = a.get(id).map(|n| !n.children().is_empty()).unwrap_or(false);
        if !expandable {
            break;
        }
        let _ = a.set_expanded(id, true);
        id = a.get(id).unwrap().children()[0];
    }
    // Один кадр — если push_subtree был бы рекурсивным, здесь SO.
    let rig = rig(Vec2::new(500.0, 400.0));
    let cols = vec![ColumnDef::new("name").fixed(300.0)];
    let cfg = TreeConfig::default();
    let theme = TableTheme::default();
    let mut state = TreeState::new();
    rig.frame(vec![], |ui| {
        let _ = virtual_tree(
            ui,
            Id::unique("deep"),
            &mut a,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
}

/// Узел-номер: без строки на узел, чтобы миллионы узлов не стоили памяти.
struct Num(u32);

impl TreeNode for Num {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        let _ = write!(out, "{:08}", self.0);
    }
}

/// Регрессия (VECTRE-FEEDBACK 2026-09-24, та же в egui-listing): Y строки
/// считался в f32 в пикселях всего плоского вида (`i * row_h - scroll_y`),
/// и на миллионах узлов шаг f32 сдвигал строки на пиксели, а дальше клал
/// их группами на один Y. Каждая видимая строка — на своём Y ровно через
/// `row_h`, номера подряд, цель прокрутки нарисована.
#[test]
fn huge_tree_far_scroll_paints_one_row_per_y() {
    const N: u32 = 3_000_000;
    let mut arena = TreeArena::new();
    for i in 0..N {
        arena.add_root(Num(i));
    }
    let roots: Vec<_> = arena.roots().to_vec();
    let cols = vec![ColumnDef::new("n").fixed(200.0)];
    // 18 px, как в отчёте: при 20 px Y кратны шагу f32 и ошибка не видна.
    let cfg = TreeConfig {
        row_h: 18.0,
        ..Default::default()
    };
    let row_h = cfg.row_h;
    let theme = TableTheme::default();
    let rig = rig(Vec2::new(400.0, 400.0));
    for target in [2_987_654u32, N - 3, 1_000_003] {
        let mut state = TreeState::new();
        state.scroll_to_node(roots[target as usize]);
        let mut out = None;
        for _ in 0..2 {
            out = Some(rig.frame(vec![], |ui| {
                let _ = virtual_tree(
                    ui,
                    Id::unique("huge"),
                    &mut arena,
                    &cols,
                    &cfg,
                    &theme,
                    &mut state,
                );
            }));
        }
        let mut painted: Vec<(f32, u32)> = out
            .unwrap()
            .text_hits()
            .into_iter()
            .filter_map(|t| Some((t.pos.y, t.text.parse().ok()?)))
            .collect();
        painted.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(
            painted.len() > 10,
            "{target}: мало строк: {}",
            painted.len()
        );
        for w in painted.windows(2) {
            assert!(
                (w[1].0 - w[0].0 - row_h).abs() < 0.01 && w[1].1 == w[0].1 + 1,
                "{target}: строки {:?} и {:?} — шаг {} px, ждали {row_h}",
                w[0],
                w[1],
                w[1].0 - w[0].0
            );
        }
        assert!(
            painted.iter().any(|&(_, v)| v == target),
            "{target}: цель не нарисована"
        );
    }
}

/// Подсказки не теряются под интерактивным контролом или выделяемой строкой.
#[test]
fn cell_tooltips_follow_real_controls_for_text_and_rich_content() {
    struct HintCell {
        kind: egui_vtable::CellKind,
        rich: bool,
    }
    impl TreeNode for HintCell {
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
            out.push_str("Long action label that is clipped");
        }
        fn cell_kind(&self, _: usize) -> egui_vtable::CellKind {
            self.kind
        }
        fn hover_text(&self, _: usize) -> Option<String> {
            (!self.rich).then(|| "control hint".into())
        }
        fn has_hover_ui(&self, _: usize) -> bool {
            self.rich
        }
        fn hover_ui(&self, _: usize, ui: &mut egui::Ui) {
            ui.label("rich control hint");
        }
    }
    for rich in [false, true] {
        for kind in [
            egui_vtable::CellKind::Text,
            egui_vtable::CellKind::Icon,
            egui_vtable::CellKind::Button,
            egui_vtable::CellKind::Checkbox(true),
        ] {
            let rig = Rig::new([300.0, 160.0]).warmed_up().dt(1.0);
            let mut rows = TreeArena::new();
            rows.add_root(HintCell { kind, rich });
            let mut state = TreeState::new();
            let cols = [ColumnDef::new("Action")
                .fixed(100.0)
                .align(egui_vtable::Align::Center)];
            let mut seen = false;
            for frame in 0..8 {
                let events = if frame == 2 {
                    vec![egui::Event::PointerMoved(Pos2::new(50.0, 42.0))]
                } else {
                    vec![]
                };
                let output = rig.frame(events, |ui| {
                    virtual_tree(
                        ui,
                        Id::unique("control-hint"),
                        &mut rows,
                        &cols,
                        &TreeConfig {
                            row_h: 28.0,
                            selection: Selection::Single,
                            ..Default::default()
                        },
                        &TableTheme::default(),
                        &mut state,
                    );
                });
                seen |= frame > 2
                    && output.has_text(if rich {
                        "rich control hint"
                    } else {
                        "control hint"
                    });
            }
            assert!(seen, "kind={kind:?}, rich={rich}");
        }
    }
}
