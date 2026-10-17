//! Аудит 2026-10-12, этап 2: паритет `TreeState` с `TableState`, общий код
//! колонок/копирования/редактора и подписи AccessKit.
use std::sync::Arc;

use egui::{Id, Key, Modifiers, accesskit};
use egui_test_rig::{ModifierSync, Rig, ev};
use egui_vtable::{AccessLabels, CellEditInterruptionReason, ColumnDef, Selection, TableTheme};
use egui_vtree::{NodeId, TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree};

struct Row(&'static str, &'static str, Option<u64>);

impl TreeNode for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(if col == 0 { self.0 } else { self.1 });
    }
    fn cell_editable(&self, _col: usize) -> bool {
        true
    }
    fn key(&self) -> Option<u64> {
        self.2
    }
    fn matches(&self, needle: &str) -> bool {
        self.0.contains(needle)
    }
}

fn cols() -> Vec<ColumnDef> {
    vec![
        ColumnDef::new("a").fixed(120.0),
        ColumnDef::new("b").fixed(120.0),
    ]
}

fn flat_arena(n: usize) -> (TreeArena<Row>, Vec<NodeId>) {
    let mut arena = TreeArena::new();
    let ids = (0..n)
        .map(|_| arena.add_root(Row("a", "b", None)))
        .collect();
    (arena, ids)
}

fn draw(
    rig: &Rig,
    arena: &mut TreeArena<Row>,
    state: &mut TreeState,
    cfg: &TreeConfig,
) -> egui_test_rig::FrameOutput {
    let cols = cols();
    rig.frame(vec![], |ui| {
        virtual_tree(
            ui,
            Id::unique("stage2"),
            arena,
            &cols,
            cfg,
            &TableTheme::default(),
            state,
        );
    })
}

#[test]
fn scroll_row_is_a_real_roundtrip_and_rejects_nonfinite_values() {
    let mut state = TreeState::new();
    assert_eq!(state.scroll_row(), 0.0);
    state.set_scroll_row(12.5);
    assert_eq!(state.scroll_row(), 12.5);
    state.set_scroll_row(f64::NAN);
    assert_eq!(state.scroll_row(), 0.0);
    state.set_scroll_row(f64::INFINITY);
    assert_eq!(state.scroll_row(), 0.0);
}

#[test]
fn persisted_scroll_row_is_applied_and_clamped_by_the_widget() {
    let rig = Rig::new([300., 120.]).warmed_up();
    let (mut arena, _) = flat_arena(100);
    let mut state = TreeState::new();
    let cfg = TreeConfig::default();
    draw(&rig, &mut arena, &mut state, &cfg);
    state.set_scroll_row(40.0);
    draw(&rig, &mut arena, &mut state, &cfg);
    assert_eq!(state.scroll_row(), 40.0);
    state.set_scroll_row(1.0e9);
    draw(&rig, &mut arena, &mut state, &cfg);
    assert!(state.scroll_row() < 100.0, "зажат в допустимый диапазон");
}

#[test]
fn scroll_to_node_jump_is_reproducible() {
    let rig = Rig::new([300., 120.]).warmed_up();
    let (mut arena, ids) = flat_arena(100);
    let mut state = TreeState::new();
    let cfg = TreeConfig {
        snap_scroll: false,
        ..Default::default()
    };
    draw(&rig, &mut arena, &mut state, &cfg);
    state.scroll_to_node(ids[60]);
    draw(&rig, &mut arena, &mut state, &cfg);
    let by_node = state.scroll_row();
    assert!(by_node > 40.0, "{by_node}");
    state.set_scroll_row(0.0);
    state.scroll_to_node(ids[60]);
    draw(&rig, &mut arena, &mut state, &cfg);
    assert_eq!(state.scroll_row(), by_node);
}

#[test]
fn replace_selection_matches_the_table_anchor_first_cursor_last() {
    let (_, ids) = flat_arena(5);
    let mut state = TreeState::new();
    state.select(ids[4]);
    state.replace_selection([ids[1], ids[3], ids[2]]);
    assert_eq!(state.selection_anchor(), Some(ids[1]));
    assert_eq!(state.cursor(), Some(ids[2]));
    assert_eq!(state.selection_len(), 3);
    assert!(state.has_selection());
    state.replace_selection([]);
    assert_eq!((state.selection_anchor(), state.cursor()), (None, None));
    assert!(!state.has_selection());
    // Якорь пользователя, попавший в новый набор, сохраняется (как у таблицы).
    state.select(ids[3]);
    state.replace_selection([ids[1], ids[3]]);
    assert_eq!(state.selection_anchor(), Some(ids[3]));
}

#[test]
fn range_select_to_follows_the_visible_order_from_the_anchor() {
    let rig = Rig::new([300., 200.]).warmed_up();
    let (mut arena, ids) = flat_arena(8);
    let mut state = TreeState::new();
    let cfg = TreeConfig::default();
    draw(&rig, &mut arena, &mut state, &cfg);
    state.select(ids[2]);
    assert!(state.range_select_to(ids[5]));
    let picked: Vec<_> = state.selected().collect();
    assert_eq!(picked, ids[2..=5]);
    assert_eq!(state.selection_anchor(), Some(ids[2]), "якорь прежний");
    assert_eq!(state.cursor(), Some(ids[5]));
    assert!(!state.range_select_to(ids[5]), "состав не изменился");
    // Назад от якоря.
    assert!(state.range_select_to(ids[0]));
    assert_eq!(state.selection_len(), 3);
    // Без якоря диапазон начинается с самого узла.
    state.clear_selection();
    assert!(state.range_select_to(ids[6]));
    assert_eq!(state.selected().collect::<Vec<_>>(), [ids[6]]);
    // Узел вне вида — ничего не меняется.
    let dead = {
        let id = arena.add_root(Row("x", "y", None));
        assert!(arena.remove(id));
        id
    };
    assert!(!state.range_select_to(dead));
}

#[test]
fn export_view_goes_stale_when_arena_filter_sort_columns_or_mask_change() {
    let (mut arena, ids) = flat_arena(4);
    let cols = cols();
    let mut state = TreeState::new();
    let view = state.export_view(&arena, &cols);
    assert_eq!(view.items.len(), 4);
    assert_eq!(view.columns, [0, 1]);
    assert!(!view.is_stale(&state, &arena, &cols));

    let _ = arena.add_child(ids[0], Row("c", "d", None));
    assert!(view.is_stale(&state, &arena, &cols), "структура арены");
    let view = state.export_view(&arena, &cols);
    assert_eq!(view.items.len(), 5);

    state.set_filter("a");
    state.set_sort(Some((0, true)));
    assert!(view.is_stale(&state, &arena, &cols), "фильтр и сортировка");
    let view = state.export_view(&arena, &cols);
    assert!(!view.is_stale(&state, &arena, &cols));

    assert!(state.set_column_hidden(1, true));
    assert!(view.is_stale(&state, &arena, &cols), "набор колонок");
    let view = state.export_view(&arena, &cols);
    assert_eq!(view.columns, [0]);

    state.set_node_mask(Some(Arc::from(vec![true; arena.slot_count()])));
    assert!(view.is_stale(&state, &arena, &cols), "маска узлов");
    let view = state.export_view(&arena, &cols);

    arena.update_data(ids[1], |r| r.0 = "changed");
    assert!(view.is_stale(&state, &arena, &cols), "данные узла");
    let view = state.export_view(&arena, &cols);
    state.invalidate_view();
    assert!(view.is_stale(&state, &arena, &cols), "явная инвалидация");
}

#[test]
fn owned_copy_column_set_replaces_the_static_one_without_box_leak() {
    let rig = Rig::new([400., 200.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let (mut arena, ids) = flat_arena(3);
    let mut state = TreeState::new();
    state.select(ids[1]);
    let cfg = TreeConfig::default();
    let id = Id::unique("stage2");
    let mods = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    let copy = |state: &mut TreeState, arena: &mut TreeArena<Row>| {
        draw(&rig, arena, state, &cfg);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![ev::key_event(Key::C, false, mods)], |ui| {
            virtual_tree(ui, id, arena, &cols(), &cfg, &TableTheme::default(), state);
        });
        rig.frame(ev::key(Key::C, mods), |ui| {
            virtual_tree(ui, id, arena, &cols(), &cfg, &TableTheme::default(), state);
        })
        .copied_text()
    };
    assert_eq!(copy(&mut state, &mut arena).as_deref(), Some("a\tb\n"));
    // Набор из состояния: порядок задан, индекс вне `cols` — пустая ячейка.
    state.set_copy_columns(Some(Arc::from(vec![1, 0, 9])));
    assert_eq!(copy(&mut state, &mut arena).as_deref(), Some("b\ta\t\n"));
    state.set_copy_columns(None);
    assert_eq!(copy(&mut state, &mut arena).as_deref(), Some("a\tb\n"));
}

#[test]
fn triangle_accessibility_name_comes_from_the_labels_in_the_config() {
    let rig = Rig::new([400., 200.]).with_accesskit().warmed_up();
    let mut arena = TreeArena::new();
    let parent = arena.add_root(Row("parent", "", None));
    let _ = arena.add_child(parent, Row("child", "", None));
    assert!(arena.set_expanded(parent, true));
    let mut state = TreeState::new();
    for (labels, expected) in [
        (AccessLabels::EN, "Collapse"),
        (AccessLabels::RU, "Свернуть"),
    ] {
        let cfg = TreeConfig {
            access_labels: labels,
            ..Default::default()
        };
        draw(&rig, &mut arena, &mut state, &cfg);
        let out = draw(&rig, &mut arena, &mut state, &cfg);
        let found = out
            .accesskit_update()
            .expect("AccessKit включён")
            .nodes
            .iter()
            .any(|(_, n)| {
                n.role() == accesskit::Role::DisclosureTriangle && n.label() == Some(expected)
            });
        assert!(found, "треугольник должен называться {expected:?}");
    }
}

#[test]
fn editor_row_label_is_the_current_draft_like_the_table() {
    let rig = Rig::new([400., 200.]).with_accesskit().warmed_up();
    let (mut arena, ids) = flat_arena(1);
    let mut state = TreeState::new();
    let cfg = TreeConfig {
        text_editable: true,
        selection: Selection::Single,
        ..Default::default()
    };
    draw(&rig, &mut arena, &mut state, &cfg);
    assert!(state.start_editing(ids[0], 0, "typed draft".into()));
    draw(&rig, &mut arena, &mut state, &cfg);
    let out = draw(&rig, &mut arena, &mut state, &cfg);
    // Исходное значение узла — «a»; метка строки при правке — черновик.
    let labels: Vec<_> = out
        .accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Row)
        .filter_map(|(_, n)| n.label().map(str::to_owned))
        .collect();
    assert!(
        labels.iter().any(|l| l == "typed draft"),
        "метки строк: {labels:?}"
    );
}

#[test]
fn duplicate_key_refuses_a_public_start_editing_with_ambiguous_identity() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut arena = TreeArena::new();
    let a = arena.add_root(Row("a", "", Some(5)));
    let _ = arena.add_root(Row("b", "", Some(5)));
    let mut state = TreeState::new();
    let cfg = TreeConfig {
        text_editable: true,
        ..Default::default()
    };
    draw(&rig, &mut arena, &mut state, &cfg);
    assert!(state.start_editing(a, 0, "a".into()));
    let mut event = None;
    let cols = cols();
    for _ in 0..2 {
        rig.frame(vec![], |ui| {
            let ev = virtual_tree(
                ui,
                Id::unique("stage2"),
                &mut arena,
                &cols,
                &cfg,
                &TableTheme::default(),
                &mut state,
            );
            event = event.take().or(ev.cell_edit_interrupted);
        });
    }
    let interrupted = event.expect("правка прервана");
    assert_eq!(
        interrupted.reason,
        CellEditInterruptionReason::AmbiguousIdentity
    );
    assert_eq!(interrupted.draft, "a");
    assert!(!state.is_editing());
    assert!(state.take_edit_draft().is_some(), "draft остался в слоте");
}

#[test]
fn wheel_in_the_cut_corner_of_a_rounded_tree_is_ignored_like_in_the_table() {
    use egui::{Pos2, Vec2};
    let rig = Rig::new([300., 200.]).warmed_up().dt(1.0);
    let (mut arena, _) = flat_arena(100);
    let mut state = TreeState::new();
    let cfg = TreeConfig {
        corner_radius: 40.0,
        ..Default::default()
    };
    // Левый нижний угол внешней рамки: внутри прямоугольника, но за скруглением.
    let corner = Pos2::new(2.0, 197.0);
    let wheel = || vec![ev::wheel(Vec2::new(0.0, -60.0), Modifiers::NONE)];
    let frame =
        |rig: &Rig, arena: &mut TreeArena<Row>, state: &mut TreeState, ev: Vec<egui::Event>| {
            let cols = cols();
            rig.frame(ev, |ui| {
                virtual_tree(
                    ui,
                    Id::unique("stage2"),
                    arena,
                    &cols,
                    &cfg,
                    &TableTheme::default(),
                    state,
                );
            });
        };
    frame(
        &rig,
        &mut arena,
        &mut state,
        vec![egui::Event::PointerMoved(corner)],
    );
    frame(&rig, &mut arena, &mut state, wheel());
    frame(&rig, &mut arena, &mut state, vec![]);
    assert_eq!(
        state.scroll_row(),
        0.0,
        "колесо в срезанном углу игнорируется"
    );
    // Контроль: то же колесо в середине тела прокручивает.
    frame(
        &rig,
        &mut arena,
        &mut state,
        vec![egui::Event::PointerMoved(Pos2::new(150.0, 100.0))],
    );
    frame(&rig, &mut arena, &mut state, wheel());
    frame(&rig, &mut arena, &mut state, vec![]);
    assert!(state.scroll_row() > 0.0, "в теле колесо работает");
}

#[test]
fn export_view_data_stale_ignores_view_changes() {
    let (mut arena, ids) = flat_arena(4);
    let cols = cols();
    let mut state = TreeState::new();
    let view = state.export_view(&arena, &cols);
    assert!(!view.data_stale(&state, &arena));
    assert!(!view.view_changed(&state, &cols));

    // Представление: экспорт по захваченным items/columns не портится.
    state.set_filter("a");
    state.set_sort(Some((0, true)));
    assert!(state.set_column_hidden(1, true));
    state.set_node_mask(Some(Arc::from(vec![true; arena.slot_count()])));
    assert!(!view.data_stale(&state, &arena), "представление ≠ данные");
    assert!(view.view_changed(&state, &cols));
    assert!(view.is_stale(&state, &arena, &cols));

    // Раскрытие/сворачивание — не данные: `items` включают потомков свёрнутых.
    let _ = arena.add_child(ids[0], Row("c", "d", None));
    assert!(state.set_column_hidden(1, false));
    let view = state.export_view(&arena, &cols);
    assert_eq!(view.columns, [0, 1]);
    assert!(arena.set_expanded(ids[0], true));
    assert!(arena.set_expanded(ids[0], false));
    assert!(arena.set_expanded(ids[0], true));
    assert!(!view.data_stale(&state, &arena), "раскрытие ≠ данные");
    assert_eq!(state.export_view(&arena, &cols).items, view.items);

    // Колонки: захваченные индексы должны оставаться в `cols`.
    assert!(view.columns_valid(&cols));
    assert!(
        !view.columns_valid(&cols[..1]),
        "определения колонок сократились"
    );

    // Данные: структура, узел, явная инвалидация.
    let view = state.export_view(&arena, &cols);
    let _ = arena.add_child(ids[0], Row("c", "d", None));
    assert!(view.data_stale(&state, &arena), "структура арены");
    let view = state.export_view(&arena, &cols);
    arena.update_data(ids[1], |r| r.0 = "changed");
    assert!(view.data_stale(&state, &arena), "данные узла");
    let view = state.export_view(&arena, &cols);
    state.invalidate_view();
    assert!(view.data_stale(&state, &arena), "invalidate_view");
}
