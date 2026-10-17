//! Жизненный цикл дерева, паритет с `egui-vtable/tests/lifecycle.rs`:
//! инлайн-редактор, Shift-диапазон, identity строки при смене данных
//! между press/release, раскрытие/обход/перенос состояния по ключам.
use egui::{Event, Id, Key, Modifiers, Pos2, Vec2};
use egui_test_rig::ev;
use egui_vtree::{
    ColumnDef, NodeId, Selection, TableTheme, TreeArena, TreeConfig, TreeEvents, TreeNode,
    TreeState, virtual_tree,
};

/// Колонка 0 — имя (редактируемое); `key` — опциональный устойчивый ключ.
#[derive(Clone)]
struct Item {
    name: String,
    key: Option<u64>,
}

impl TreeNode for Item {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.name);
    }
    fn cell_editable(&self, _col: usize) -> bool {
        true
    }
    fn key(&self) -> Option<u64> {
        self.key
    }
}

fn item(i: u64, keyed: bool) -> Item {
    Item {
        name: format!("e{i:03}"),
        key: keyed.then_some(i),
    }
}

fn flat(n: u64, keyed: bool) -> TreeArena<Item> {
    let mut a = TreeArena::new();
    for i in 0..n {
        a.add_root(item(i, keyed));
    }
    a
}

fn cols() -> Vec<ColumnDef> {
    vec![ColumnDef::new("name").fixed(200.0)]
}

fn cfg() -> TreeConfig {
    TreeConfig {
        text_editable: true,
        selection: Selection::Multi,
        ..Default::default()
    }
}

struct TreeRig(egui_test_rig::Rig);

impl TreeRig {
    /// Часы по секунде на кадр: соседние клики не склеиваются в двойной.
    fn new(size: Vec2) -> Self {
        Self(egui_test_rig::Rig::new(size).warmed_up().dt(1.0))
    }
    /// Кадры по 1/60 с — для двойного клика.
    fn fast(size: Vec2) -> Self {
        let rig = egui_test_rig::Rig::new(size).warmed_up();
        rig.set_dt(1.0 / 60.0);
        Self(rig)
    }
    fn tree(
        &self,
        arena: &mut TreeArena<Item>,
        state: &mut TreeState,
        events: Vec<Event>,
    ) -> TreeEvents {
        let mut out = TreeEvents::default();
        let _ = self.0.frame(events, |ui| {
            out = virtual_tree(
                ui,
                Id::unique("t"),
                arena,
                &cols(),
                &cfg(),
                &TableTheme::default(),
                state,
            );
        });
        out
    }
}

fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        ev::key_event(key, true, modifiers),
    ]
}

/// Заголовок 20 px, строки 20 px: центр строки `i`.
fn row(i: usize) -> Pos2 {
    Pos2::new(60.0, 30.0 + i as f32 * 20.0)
}

/// Открыть редактор на первом корне и дописать `X`.
fn open_and_type(rig: &TreeRig, arena: &mut TreeArena<Item>, state: &mut TreeState) -> NodeId {
    let first = arena.roots()[0];
    assert!(state.start_editing(first, 0, "e000".into()));
    rig.tree(arena, state, vec![]);
    rig.tree(arena, state, vec![]);
    rig.tree(arena, state, vec![Event::Text("X".into())]);
    assert!(state.is_editing(), "редактор открыт");
    first
}

// ─── Редактор ──────────────────────────────────────────────────────────

#[test]
fn editor_commits_when_scrolled_out_of_view() {
    let rig = TreeRig::new(Vec2::new(400.0, 200.0));
    let mut arena = flat(200, false);
    let mut state = TreeState::new();
    let first = open_and_type(&rig, &mut arena, &mut state);
    state.scroll_to_node(arena.roots()[150]);
    let ev = rig.tree(&mut arena, &mut state, vec![]);
    assert!(!state.is_editing(), "редактор за экраном не висит");
    let (node, col, v) = ev.cell_edit_committed.expect("уход с экрана — коммит");
    assert_eq!((node, col), (first, 0));
    assert!(v.contains('X'), "{v:?}");
}

#[test]
fn clicking_another_row_commits_instead_of_cancelling() {
    let rig = TreeRig::new(Vec2::new(400.0, 200.0));
    let mut arena = flat(10, false);
    let mut state = TreeState::new();
    open_and_type(&rig, &mut arena, &mut state);
    let mut committed = None;
    for input in [ev::click(row(4), Modifiers::NONE), vec![], vec![]] {
        committed = committed.or(rig.tree(&mut arena, &mut state, input).cell_edit_committed);
    }
    assert!(!state.is_editing());
    let (_, _, v) = committed.expect("клик по другой строке — коммит, текст не теряется");
    assert!(v.contains('X'), "{v:?}");
    assert_eq!(state.selected().next(), Some(arena.roots()[4]));
}

#[test]
fn escape_cancels_edit_without_event() {
    let rig = TreeRig::new(Vec2::new(400.0, 200.0));
    let mut arena = flat(10, false);
    let mut state = TreeState::new();
    open_and_type(&rig, &mut arena, &mut state);
    let ev = rig.tree(&mut arena, &mut state, key(Key::Escape, Modifiers::NONE));
    assert!(!state.is_editing());
    assert!(ev.cell_edit_committed.is_none());
}

#[test]
fn shift_arrow_extends_range_from_anchor() {
    let rig = TreeRig::new(Vec2::new(400.0, 300.0));
    let mut arena = flat(50, false);
    let roots = arena.roots().to_vec();
    let mut state = TreeState::new();
    rig.tree(&mut arena, &mut state, vec![]);
    rig.tree(&mut arena, &mut state, ev::click(row(2), Modifiers::NONE));
    for _ in 0..3 {
        rig.tree(
            &mut arena,
            &mut state,
            key(Key::ArrowDown, Modifiers::SHIFT),
        );
    }
    assert_eq!(state.selected().collect::<Vec<_>>(), roots[2..6].to_vec());
    assert_eq!(state.selection_anchor(), Some(roots[2]));
    assert_eq!(state.cursor(), Some(roots[5]));
}

// ─── Identity строки между press и release ─────────────────────────────

#[test]
fn append_between_press_and_release_keeps_click_and_double_click() {
    for keyed in [false, true] {
        let rig = TreeRig::fast(Vec2::new(400.0, 240.0));
        let mut arena = flat(2, keyed);
        let first = arena.roots()[0];
        let mut state = TreeState::new();
        rig.tree(&mut arena, &mut state, vec![]);
        rig.tree(&mut arena, &mut state, ev::press(row(0), Modifiers::NONE));
        arena.add_root(item(2, keyed));
        let ev = rig.tree(&mut arena, &mut state, ev::release(row(0), Modifiers::NONE));
        assert_eq!(
            ev.clicked,
            Some(first),
            "keyed={keyed}: append не отменяет клик"
        );
        rig.tree(&mut arena, &mut state, ev::press(row(0), Modifiers::NONE));
        arena.add_root(item(3, keyed));
        let ev = rig.tree(&mut arena, &mut state, ev::release(row(0), Modifiers::NONE));
        assert_eq!(ev.double_clicked, Some(first), "keyed={keyed}");
    }
}

#[test]
fn rebuilt_arena_keeps_press_only_for_keyed_nodes() {
    for keyed in [false, true] {
        let rig = TreeRig::fast(Vec2::new(400.0, 240.0));
        let mut arena = flat(3, keyed);
        let mut state = TreeState::new();
        rig.tree(&mut arena, &mut state, vec![]);
        rig.tree(&mut arena, &mut state, ev::press(row(1), Modifiers::NONE));
        // Хост пересобрал документ: новый экземпляр, те же данные.
        let mut rebuilt = flat(3, keyed);
        let ev = rig.tree(
            &mut rebuilt,
            &mut state,
            ev::release(row(1), Modifiers::NONE),
        );
        if keyed {
            assert_eq!(ev.clicked, Some(rebuilt.roots()[1]), "ключ — тот же узел");
        } else {
            assert_eq!(
                ev.clicked, None,
                "без ключа нажатие не переходит в новую арену"
            );
        }
    }
}

#[test]
fn node_taking_a_freed_slot_does_not_inherit_the_press() {
    for keyed in [false, true] {
        let rig = TreeRig::fast(Vec2::new(400.0, 240.0));
        let mut arena = TreeArena::new();
        let old = arena.add_root(item(1, keyed));
        let mut state = TreeState::new();
        rig.tree(&mut arena, &mut state, vec![]);
        rig.tree(&mut arena, &mut state, ev::press(row(0), Modifiers::NONE));
        assert!(arena.remove(old));
        let new = arena.add_root(item(2, keyed));
        assert_eq!(new.slot(), old.slot(), "слот переиспользован");
        let ev = rig.tree(&mut arena, &mut state, ev::release(row(0), Modifiers::NONE));
        assert_eq!(ev.clicked, None, "keyed={keyed}: другой узел — не тот клик");
    }
}

// ─── Раскрытие, обход, перенос по ключам ───────────────────────────────

/// a → (a0 → a00, a1), b (ленивый, без детей).
fn sample(keyed: bool) -> (TreeArena<Item>, [NodeId; 5]) {
    let mut t = TreeArena::new();
    let a = t.add_root(item(0, keyed));
    let a0 = t.add_child(a, item(1, keyed)).unwrap();
    let a00 = t.add_child(a0, item(2, keyed)).unwrap();
    let a1 = t.add_child(a, item(3, keyed)).unwrap();
    let b = t.add_root(item(4, keyed));
    assert!(t.set_expandable(b, true));
    (t, [a, a0, a00, a1, b])
}

#[test]
fn traversal_reports_preorder_ancestors_and_depth() {
    let (t, [a, a0, a00, a1, b]) = sample(false);
    assert_eq!(t.preorder().collect::<Vec<_>>(), [a, a0, a00, a1, b]);
    assert_eq!(t.descendants(a).collect::<Vec<_>>(), [a0, a00, a1]);
    assert_eq!(t.descendants(a00).count(), 0);
    assert_eq!(t.ancestors(a00).collect::<Vec<_>>(), [a0, a]);
    assert_eq!(
        (t.depth(a), t.depth(a00), t.depth(b)),
        (Some(0), Some(2), Some(0))
    );
    let mut dead = t.clone();
    assert!(dead.remove(a0));
    assert_eq!(dead.depth(a00), None);
    assert_eq!(dead.ancestors(a00).count(), 0);
}

#[test]
fn bulk_expansion_skips_lazy_leaves_and_large_batches_are_one_version_step() {
    let (mut t, [a, a0, a00, _, b]) = sample(false);
    let v = t.version();
    assert_eq!(t.expand_all(), 2, "a и a0; ленивый b и листья — нет");
    assert_eq!(t.version(), v + 2, "мелкая правка — запись журнала на узел");
    assert!(!t.get(b).unwrap().expanded());
    assert_eq!(t.expand_all(), 0);
    assert_eq!(t.version(), v + 2, "без изменений версия стоит");
    assert_eq!(t.collapse_all(), 2);
    assert!(t.set_subtree_expanded(a0, true));
    assert!(t.get(a0).unwrap().expanded() && !t.get(a).unwrap().expanded());
    assert!(t.expand_ancestors(a00));
    assert!(t.get(a).unwrap().expanded());
    let mut dead = t.clone();
    assert!(dead.remove(a));
    assert!(!dead.expand_ancestors(a00) && !dead.set_subtree_expanded(a, true));

    let mut big = TreeArena::new();
    for i in 0..100 {
        let r = big.add_root(item(i, false));
        big.add_child(r, item(1000 + i, false)).unwrap();
    }
    let v = big.version();
    assert_eq!(big.expand_all(), 100);
    assert_eq!(big.version(), v + 1, "крупная правка — одна версия");
    assert_eq!(big.collapse_all(), 100);
    assert_eq!(big.version(), v + 2);
}

#[test]
fn reveal_node_expands_ancestors_scrolls_and_view_rows_report_depth() {
    let rig = TreeRig::new(Vec2::new(400.0, 200.0));
    let mut arena = flat(100, false);
    let last = *arena.roots().last().unwrap();
    let mid = arena.add_child(last, item(500, false)).unwrap();
    let deep = arena.add_child(mid, item(501, false)).unwrap();
    let mut state = TreeState::new();
    rig.tree(&mut arena, &mut state, vec![]);
    assert!(!state.view().any(|n| n == deep));
    assert!(state.reveal_node(&mut arena, deep));
    rig.tree(&mut arena, &mut state, vec![]);
    let row = state
        .view_rows()
        .iter()
        .find(|r| r.node == deep)
        .copied()
        .expect("узел в виде");
    assert_eq!(row.depth, 2);
    assert!(!row.expandable && !row.expanded);
    let parent = state.view_rows().iter().find(|r| r.node == mid).unwrap();
    assert!(parent.expandable && parent.expanded);
    assert!(state.scroll_row() > 90.0, "прокручено к узлу");
    let mut dead = arena.clone();
    assert!(dead.remove(deep));
    assert!(!state.reveal_node(&mut dead, deep));
}

#[test]
fn remap_by_key_carries_selection_expansion_and_scroll_to_rebuilt_arena() {
    let rig = TreeRig::new(Vec2::new(400.0, 200.0));
    let (mut old, [a, a0, a00, _, _]) = sample(true);
    assert!(old.set_expanded(a, true) && old.set_expanded(a0, true));
    for i in 10..60 {
        old.add_root(item(i, true));
    }
    let tail = *old.roots().last().unwrap();
    let mut state = TreeState::new();
    rig.tree(&mut old, &mut state, vec![]);
    state.replace_selection([a0, tail]);
    state.set_scroll_row(20.0);
    rig.tree(&mut old, &mut state, vec![]);
    let scroll = state.scroll_row();

    // Пересборка из модели: те же ключи, всё свёрнуто, a00 нет.
    let mut new = TreeArena::new();
    // Лишний корень впереди сдвигает слоты: id выделения действительно другие.
    new.add_root(item(999, true));
    let na = new.add_root(item(0, true));
    let na0 = new.add_child(na, item(1, true)).unwrap();
    new.add_child(na, item(3, true)).unwrap();
    new.add_root(item(4, true));
    for i in 10..60 {
        new.add_root(item(i, true));
    }
    let ntail = *new.roots().last().unwrap();
    assert!(
        state.remap_by_key(&old, &mut new),
        "id выделения сменились вместе с ареной"
    );
    assert_eq!(state.selected().collect::<Vec<_>>(), [na0, ntail]);
    assert_ne!(na0, a0, "другой слот");
    assert!(
        state.cursor().is_some_and(|c| new.contains(c)),
        "курсор перенесён"
    );
    assert!(new.get(na).unwrap().expanded(), "раскрытие перенесено");
    assert!(
        !new.get(na0).unwrap().expanded(),
        "a0 без детей в новой арене"
    );
    let _ = a00;
    rig.tree(&mut new, &mut state, vec![]);
    assert_eq!(state.scroll_row(), scroll, "прокрутка не сброшена");
    assert_eq!(state.selection_len(), 2, "выделение пережило кадр");
}

#[test]
fn remap_selection_by_key_leaves_the_rebuilt_expansion_alone() {
    let rig = TreeRig::new(Vec2::new(400.0, 200.0));
    // Старая арена: a раскрыт, b свёрнут.
    let mut old = TreeArena::new();
    let a = old.add_root(item(0, true));
    let a0 = old.add_child(a, item(1, true)).unwrap();
    let b = old.add_root(item(2, true));
    old.add_child(b, item(3, true)).unwrap();
    assert!(old.set_expanded(a, true));
    let mut state = TreeState::new();
    rig.tree(&mut old, &mut state, vec![]);
    state.replace_selection([a0]);
    rig.tree(&mut old, &mut state, vec![]);

    // Модель решила иначе: a свёрнут, b раскрыт.
    let mut new = TreeArena::new();
    new.add_root(item(999, true));
    let na = new.add_root(item(0, true));
    let na0 = new.add_child(na, item(1, true)).unwrap();
    let nb = new.add_root(item(2, true));
    new.add_child(nb, item(3, true)).unwrap();
    assert!(new.set_expanded(nb, true));
    let _ = state.remap_selection_by_key(&old, &mut new);
    assert_eq!(
        state.selected().collect::<Vec<_>>(),
        [na0],
        "выделение перенесено"
    );
    assert!(
        !new.get(na).unwrap().expanded(),
        "раскрытие из старой арены не пришло"
    );
    assert!(
        new.get(nb).unwrap().expanded(),
        "раскрытие модели сохранено"
    );

    // Обычный remap_by_key на тех же данных переносит раскрытие — разница видна.
    let mut copy = TreeArena::new();
    copy.add_root(item(999, true));
    let ca = copy.add_root(item(0, true));
    copy.add_child(ca, item(1, true)).unwrap();
    let cb = copy.add_root(item(2, true));
    copy.add_child(cb, item(3, true)).unwrap();
    assert!(copy.set_expanded(cb, true));
    let mut state2 = TreeState::new();
    rig.tree(&mut old, &mut state2, vec![]);
    let _ = state2.remap_by_key(&old, &mut copy);
    assert!(copy.get(ca).unwrap().expanded() && !copy.get(cb).unwrap().expanded());
}

#[test]
fn duplicate_keys_do_not_clash_and_each_row_gets_its_own_click() {
    let rig = TreeRig::fast(Vec2::new(400.0, 240.0));
    let mut arena = TreeArena::new();
    let first = arena.add_root(item(7, true));
    let second = arena.add_root(item(7, true));
    let mut state = TreeState::new();
    rig.tree(&mut arena, &mut state, vec![]);
    for (i, node) in [(0, first), (1, second)] {
        rig.tree(&mut arena, &mut state, ev::press(row(i), Modifiers::NONE));
        let ev = rig.tree(&mut arena, &mut state, ev::release(row(i), Modifiers::NONE));
        assert_eq!(ev.clicked, Some(node), "строка {i}: повтор ключа — свой id");
    }
}
