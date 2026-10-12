//! Паритет `egui-vtree` с `egui-vtable` (аудит 23.09.2026): кэш по
//! экземпляру арены, сортировка/фильтр, Ctrl+A/C без `keyboard_nav`,
//! Shift-диапазон, ←/→, жизненный цикл редактора, `RowStyle`.

use std::cmp::Ordering;

use eframe::egui::{self, Color32, Event, Id, Key, Modifiers, Pos2, Shape, Vec2};
use egui_test_rig::ev;
use egui_vtable::{ColumnDef, RowStyle, TableTheme};
use egui_vtree::{NodeId, TreeArena, TreeConfig, TreeEvents, TreeNode, TreeState, virtual_tree};

#[derive(Clone)]
struct Item {
    name: String,
    size: u32,
    style: Option<RowStyle>,
}

impl TreeNode for Item {
    fn cell(&self, col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        match col {
            0 => out.push_str(&self.name),
            _ => {
                let _ = write!(out, "{}", self.size);
            }
        }
    }
    fn cell_editable(&self, col: usize) -> bool {
        col == 0
    }
    fn compare(&self, o: &Self, col: usize) -> Ordering {
        match col {
            0 => self.name.cmp(&o.name),
            _ => self.size.cmp(&o.size),
        }
    }
    fn matches(&self, needle: &str) -> bool {
        self.name.contains(needle)
    }
    fn row_style(&self) -> Option<RowStyle> {
        self.style
    }
}

fn item(name: &str, size: u32) -> Item {
    Item {
        name: name.to_owned(),
        size,
        style: None,
    }
}

fn cols() -> Vec<ColumnDef> {
    vec![
        ColumnDef::new("name").fixed(200.0),
        ColumnDef::new("size").fixed(80.0),
    ]
}

/// `a(3) [a1(30), a2(10)]`, `b(1) [b1(5)]`, `c(2)` — корни и дети
/// раскрыты.
fn sample() -> (TreeArena<Item>, Vec<NodeId>) {
    let mut t = TreeArena::new();
    let a = t.add_root(item("a", 3));
    let a1 = t.add_child(a, item("a1", 30)).unwrap();
    let a2 = t.add_child(a, item("a2", 10)).unwrap();
    let b = t.add_root(item("b", 1));
    let b1 = t.add_child(b, item("b1", 5)).unwrap();
    let c = t.add_root(item("c", 2));
    assert!(t.set_expanded(a, true) && t.set_expanded(b, true));
    (t, vec![a, a1, a2, b, b1, c])
}

/// Стенд 400×300: прогревочный кадр и часы по секунде на кадр.
struct Rig {
    rig: egui_test_rig::Rig,
}

struct Frame {
    ev: TreeEvents,
    copied: Option<String>,
    shapes: Vec<Shape>,
}

impl Rig {
    fn new() -> Self {
        Self {
            rig: egui_test_rig::Rig::new(Vec2::new(400.0, 300.0))
                .warmed_up()
                .dt(1.0),
        }
    }

    fn tree(
        &self,
        arena: &mut TreeArena<Item>,
        cfg: &TreeConfig,
        state: &mut TreeState,
        events: Vec<Event>,
    ) -> Frame {
        let theme = TableTheme::default();
        let cols = cols();
        let mut ev = TreeEvents::default();
        let mut copied = None;
        let out = self.rig.frame(events, |ui| {
            ev = virtual_tree(ui, Id::new("tree"), arena, &cols, cfg, &theme, state);
            copied = ui.ctx().output(|o| {
                o.commands.iter().find_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t.clone()),
                    _ => None,
                })
            });
        });
        Frame {
            ev,
            copied,
            shapes: out.flat(),
        }
    }
}

/// Центр строки `i` (заголовок 20 px, строка 20 px), колонка «size».
fn row_pos(i: usize) -> Pos2 {
    Pos2::new(250.0, 20.0 + 20.0 * i as f32 + 10.0)
}

/// `ModifiersChanged` + клик основной кнопкой.
fn click(pos: Pos2, modifiers: Modifiers) -> Vec<Event> {
    let mut v = vec![Event::ModifiersChanged(modifiers)];
    v.extend(ev::click(pos, modifiers));
    v
}

/// `ModifiersChanged` + нажатие клавиши (без отпускания).
fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        ev::key_event(key, true, modifiers),
    ]
}

const CMD: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: false,
    mac_cmd: false,
    command: true,
};

fn names(arena: &TreeArena<Item>, state: &TreeState) -> Vec<String> {
    state
        .view()
        .map(|id| arena.get(id).unwrap().data().name.clone())
        .collect()
}

// ─── Кэш плоского вида ─────────────────────────────────────────────────

#[test]
fn swapped_arena_with_equal_version_rebuilds_flat_cache() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let (mut a, _) = sample();
    rig.tree(&mut a, &cfg, &mut state, vec![]);
    assert_eq!(state.visible_len(), 6);
    // Другая арена с той же версией: 6 плоских корней → версия совпадает.
    let mut b: TreeArena<Item> = TreeArena::new();
    while b.version() < a.version() {
        b.add_root(item(&format!("r{}", b.len()), 0));
    }
    assert_eq!(b.version(), a.version());
    let f = rig.tree(&mut b, &cfg, &mut state, vec![]);
    assert_eq!(f.ev.shown, b.len(), "кэш собран заново по новой арене");
    assert_eq!(names(&b, &state)[0], "r0");
    // Клон — тоже новый экземпляр.
    let mut c = b.clone();
    let _ = c
        .get_mut(c.roots()[0])
        .map(|n| n.data_mut().name = "clone".into());
    rig.tree(&mut c, &cfg, &mut state, vec![]);
    assert_eq!(names(&c, &state)[0], "clone");
}

// ─── Сортировка и фильтр ───────────────────────────────────────────────

#[test]
fn header_click_sorts_siblings_within_each_parent() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let (mut t, _) = sample();
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    // Клик по заголовку «size».
    let f = rig.tree(
        &mut t,
        &cfg,
        &mut state,
        click(Pos2::new(250.0, 10.0), Modifiers::NONE),
    );
    assert!(f.ev.sort_changed);
    assert_eq!(state.sort(), Some((1, true)));
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["b", "b1", "c", "a", "a2", "a1"]);
    // Второй клик — по убыванию; иерархия сохраняется.
    rig.tree(
        &mut t,
        &cfg,
        &mut state,
        click(Pos2::new(250.0, 10.0), Modifiers::NONE),
    );
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a", "a1", "a2", "c", "b", "b1"]);
}

#[test]
fn sort_external_keeps_structure_order() {
    let mut state = TreeState::new();
    let (t, _) = sample();
    let mut cols = cols();
    cols[1].sort_external = true;
    state.set_sort(Some((1, true)));
    let _ = state.filtered_len(&t, &cols);
    assert_eq!(names(&t, &state), ["a", "a1", "a2", "b", "b1", "c"]);
}

#[test]
fn filter_keeps_ancestors_visible_without_touching_expansion() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let (mut t, ids) = sample();
    let a = ids[0];
    assert!(t.set_expanded(a, false));
    let v = t.version();
    state.set_filter("a2");
    assert_eq!(
        state.filtered_len(&t, &cols()),
        2,
        "a (предок, раскрыт) + a2"
    );
    assert_eq!(names(&t, &state), ["a", "a2"]);
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert!(!t.get(a).unwrap().expanded(), "флаг арены не тронут");
    assert_eq!(t.version(), v);
    // Сворачивание в фильтре — локальное, без `toggled_expand`.
    let tri = Pos2::new(6.0 + 7.0, 30.0);
    let f = rig.tree(&mut t, &cfg, &mut state, click(tri, Modifiers::NONE));
    assert!(f.ev.toggled_expand.is_none());
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a"]);
    assert_eq!(t.version(), v, "арена не менялась");
    // Смена фильтра сбрасывает локальные сворачивания; пустой — обычный вид.
    state.set_filter("1");
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a", "a1", "b", "b1"]);
    state.set_filter("");
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a", "b", "b1", "c"]);
}

#[test]
fn node_mask_keeps_ancestors_like_text_filter_and_combines_with_it() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let (mut t, ids) = sample();
    let a = ids[0];
    assert!(t.set_expanded(a, false));
    let v = t.version();
    // Маска «размер ≥ 10»: a1 (30), a2 (10) → предок a раскрыт авто.
    let big = t.mask_where(|_, it| it.size >= 10);
    assert_eq!(big.len(), t.slot_count());
    assert!(big[ids[1].slot()] && !big[ids[3].slot()]);
    state.set_node_mask(Some(big.clone()));
    assert_eq!(state.filtered_len(&t, &cols()), 3, "в том же кадре");
    assert_eq!(names(&t, &state), ["a", "a1", "a2"]);
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert!(!t.get(a).unwrap().expanded(), "флаг арены не тронут");
    assert_eq!(t.version(), v);
    // Сворачивание в отфильтрованном виде — локальное, как у фильтра.
    let tri = Pos2::new(6.0 + 7.0, 30.0);
    let f = rig.tree(&mut t, &cfg, &mut state, click(tri, Modifiers::NONE));
    assert!(f.ev.toggled_expand.is_none());
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a"]);
    // Тот же `Arc` — сворачивание живёт; маска ∧ строковый фильтр.
    state.set_node_mask(Some(big.clone()));
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a"]);
    state.set_filter("2");
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a", "a2"], "a1 отсеян фильтром");
    // Новая маска сбрасывает локальные сворачивания; короткая маска —
    // слоты за концом не совпадают.
    state.set_filter("");
    state.set_node_mask(Some(std::sync::Arc::from(
        &[false, false, false, false, true][..],
    )));
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["b", "b1"]);
    state.set_node_mask(None);
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert_eq!(names(&t, &state), ["a", "b", "b1", "c"]);
}

// ─── Выделение и клавиатура ────────────────────────────────────────────

#[test]
fn shift_click_selects_flat_range_from_anchor() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let (mut t, ids) = sample();
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    rig.tree(&mut t, &cfg, &mut state, click(row_pos(1), Modifiers::NONE)); // a1
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let f = rig.tree(&mut t, &cfg, &mut state, click(row_pos(4), shift)); // b1
    assert!(f.ev.selection_changed);
    let sel: Vec<NodeId> = state.selected().collect();
    let mut want = vec![ids[1], ids[2], ids[3], ids[4]];
    want.sort();
    assert_eq!(sel, want);
    assert_eq!(state.selection_anchor(), Some(ids[1]));
    // Shift+↑ от курсора сужает диапазон.
    rig.tree(&mut t, &cfg, &mut state, key(Key::ArrowUp, shift));
    assert_eq!(state.selection_len(), 3);
    assert_eq!(state.cursor(), Some(ids[3]));
}

#[test]
fn arrow_left_right_collapse_expand_and_walk_hierarchy() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let (mut t, ids) = sample();
    let (a, a1) = (ids[0], ids[1]);
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    rig.tree(&mut t, &cfg, &mut state, click(row_pos(1), Modifiers::NONE)); // a1
    // ← на листе — к родителю.
    rig.tree(
        &mut t,
        &cfg,
        &mut state,
        key(Key::ArrowLeft, Modifiers::NONE),
    );
    assert_eq!(state.cursor(), Some(a));
    // ← на раскрытом — свернуть.
    let f = rig.tree(
        &mut t,
        &cfg,
        &mut state,
        key(Key::ArrowLeft, Modifiers::NONE),
    );
    assert_eq!(f.ev.toggled_expand, Some(a));
    assert!(!t.get(a).unwrap().expanded());
    // → на свёрнутом — раскрыть, ещё → — к первому ребёнку.
    let f = rig.tree(
        &mut t,
        &cfg,
        &mut state,
        key(Key::ArrowRight, Modifiers::NONE),
    );
    assert_eq!(f.ev.toggled_expand, Some(a));
    assert!(t.get(a).unwrap().expanded());
    rig.tree(
        &mut t,
        &cfg,
        &mut state,
        key(Key::ArrowRight, Modifiers::NONE),
    );
    assert_eq!(state.cursor(), Some(a1));
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![a1]);
}

#[test]
fn ctrl_a_and_ctrl_c_work_without_keyboard_nav() {
    let rig = Rig::new();
    let cfg = TreeConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    let mut state = TreeState::new();
    let (mut t, ids) = sample();
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    rig.tree(&mut t, &cfg, &mut state, click(row_pos(4), Modifiers::NONE)); // b1
    let f = rig.tree(&mut t, &cfg, &mut state, key(Key::C, CMD));
    assert_eq!(
        f.copied.as_deref(),
        Some("  b1\t5\n"),
        "отступ глубины, TSV"
    );
    // Скрытая колонка не копируется.
    let _ = state.set_column_hidden(1, true);
    state.replace_selection([ids[0], ids[5]]);
    let f = rig.tree(&mut t, &cfg, &mut state, key(Key::C, CMD));
    assert_eq!(f.copied.as_deref(), Some("a\nc\n"));
    let f = rig.tree(&mut t, &cfg, &mut state, key(Key::A, CMD));
    assert!(f.ev.selection_changed);
    assert_eq!(state.selection_len(), 6);
}

// ─── Редактор ──────────────────────────────────────────────────────────

#[test]
fn editor_commits_when_parent_collapsed() {
    let rig = Rig::new();
    let cfg = TreeConfig {
        text_editable: true,
        ..Default::default()
    };
    let mut state = TreeState::new();
    let (mut t, ids) = sample();
    let (a, a1) = (ids[0], ids[1]);
    let _ = state.start_editing(a1, 0, "a1".into());
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    rig.tree(&mut t, &cfg, &mut state, vec![Event::Text("Z".into())]);
    assert!(state.is_editing());
    assert!(t.set_expanded(a, false));
    let f = rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert!(!state.is_editing(), "редактор свёрнутого узла не висит");
    let (node, col, v) = f.ev.cell_edit_committed.expect("коммит");
    assert_eq!((node, col), (a1, 0));
    assert!(v.contains('Z'), "{v:?}");
    // Удалённый узел — отмена без события.
    let _ = state.start_editing(ids[5], 0, "c".into());
    rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert!(t.remove(ids[5]));
    let f = rig.tree(&mut t, &cfg, &mut state, vec![]);
    assert!(!state.is_editing());
    assert!(f.ev.cell_edit_committed.is_none());
}

// ─── Стиль строки ──────────────────────────────────────────────────────

#[test]
fn row_style_bg_and_weak_are_applied() {
    let rig = Rig::new();
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let theme = TableTheme::default();
    let bg = Color32::from_rgb(90, 10, 10);
    let mut t: TreeArena<Item> = TreeArena::new();
    let _ = t.add_root(Item {
        name: "styled".into(),
        size: 1,
        style: Some(RowStyle {
            bg: Some(bg),
            fg: None,
            weak: true,
        }),
    });
    let f = rig.tree(&mut t, &cfg, &mut state, vec![]);
    let has_bg = f
        .shapes
        .iter()
        .any(|s| matches!(s, Shape::Rect(r) if r.fill == bg));
    assert!(has_bg, "RowStyle::bg закрашивает строку");
    let weak_text = f.shapes.iter().any(|s| match s {
        Shape::Text(ts) => ts.galley.text() == "styled" && ts.fallback_color == theme.fg_dim,
        _ => false,
    });
    assert!(weak_text, "RowStyle::weak приглушает текст до fg_dim");
}

// ─── API состояния ─────────────────────────────────────────────────────

#[test]
fn remap_selection_moves_all_node_references() {
    let (t, ids) = sample();
    let mut state = TreeState::new();
    state.select(ids[1]);
    state.scroll_to_node(ids[1]);
    let cloned = state.clone();
    let _ = format!("{cloned:?}");
    let changed = state.remap_selection(|id| (id == ids[1]).then_some(ids[2]));
    assert!(changed);
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![ids[2]]);
    assert_eq!(state.selection_anchor(), Some(ids[2]));
    assert_eq!(state.cursor(), Some(ids[2]));
    let _ = t;
}
