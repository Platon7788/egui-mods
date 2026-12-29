//! Стенд на 1 млн узлов (`cargo test -p egui-vtree --release --lib --
//! --ignored --nocapture perf_1m`): плоский вид (раскрытие/дописывание) и
//! выделение (Ctrl+A, Shift+click). Числа — в CHANGELOG, этап 3 аудита.

use crate::{NodeId, TreeArena, TreeNode, TreeState};
use egui_vtable::ColumnDef;
use std::time::Instant;

struct N(u32);
impl TreeNode for N {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0.to_string());
    }
    fn compare(&self, o: &Self, _c: usize) -> std::cmp::Ordering {
        self.0.cmp(&o.0)
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn timed<R>(f: impl FnOnce() -> R) -> (f64, R) {
    let t = Instant::now();
    let r = f();
    (t.elapsed().as_secs_f64() * 1000.0, r)
}

const ROWS: usize = 1_000_000;

fn build() -> (TreeArena<N>, Vec<NodeId>, Vec<ColumnDef>) {
    let mut a = TreeArena::new();
    let ids: Vec<NodeId> = (0..ROWS as u32).map(|i| a.add_root(N(i))).collect();
    // У каждого 1000-го корня — по 10 детей (свёрнутых).
    for &r in ids.iter().step_by(1000) {
        for k in 0..10 {
            let _ = a.add_child(r, N(k)).unwrap();
        }
    }
    (a, ids, vec![ColumnDef::new("n")])
}

#[test]
#[ignore = "стенд: cargo test -p egui-vtree --release --lib -- --ignored --nocapture perf_1m"]
fn perf_1m() {
    let (mut a, ids, cols) = build();
    let mut st = TreeState::new();
    let (t, n) = timed(|| st.filtered_len(&a, &cols));
    println!("perf_1m: first full build             {t:9.3} ms ({n} rows)");

    // Раскрыть/свернуть один узел посреди.
    let mid = ids[500_000];
    let mut ex = Vec::new();
    let mut co = Vec::new();
    for _ in 0..7 {
        let _ = a.toggle_expand(mid);
        ex.push(timed(|| st.filtered_len(&a, &cols)).0);
        let _ = a.toggle_expand(mid);
        co.push(timed(|| st.filtered_len(&a, &cols)).0);
    }
    println!(
        "perf_1m: expand one node (median)     {:9.3} ms",
        median(ex)
    );
    println!(
        "perf_1m: collapse one node (median)   {:9.3} ms",
        median(co)
    );

    // Дописывание корня в конец.
    let mut ap = Vec::new();
    for i in 0..7 {
        let _ = a.add_root(N(ROWS as u32 + i));
        ap.push(timed(|| st.filtered_len(&a, &cols)).0);
    }
    println!(
        "perf_1m: append one root (median)     {:9.3} ms",
        median(ap)
    );

    // Ctrl+A: заменить выделение всем видом (как виджет).
    let mut ca = Vec::new();
    for _ in 0..5 {
        st.clear_selection();
        let (t, ()) = timed(|| {
            let all: Vec<NodeId> = st.view().collect();
            let changed =
                st.selection_len() != all.len() || all.iter().any(|&n| !st.is_selected(n));
            if changed {
                st.replace_selection(all);
            }
        });
        ca.push(t);
    }
    println!(
        "perf_1m: Ctrl+A over 1M (median)      {:9.3} ms (selected {})",
        median(ca),
        st.selection_len()
    );

    // Shift+click: малый диапазон при огромном виде.
    let mut sc = Vec::new();
    for i in 0..7usize {
        st.select(ids[500_000 + i]);
        sc.push(timed(|| st.range_select_to(ids[500_050 + i])).0);
    }
    println!(
        "perf_1m: Shift+click, 50 rows (median) {:9.3} ms (selected {})",
        median(sc),
        st.selection_len()
    );
    // Shift+click: почти весь вид.
    let mut sb = Vec::new();
    for _ in 0..3 {
        st.select(ids[10]);
        sb.push(timed(|| st.range_select_to(ids[900_000])).0);
    }
    println!(
        "perf_1m: Shift+click, 900k rows (med)  {:9.3} ms (selected {})",
        median(sb),
        st.selection_len()
    );
    // Итерация и очистка.
    let (t, c) = timed(|| st.selected().count());
    println!("perf_1m: selected().count() {c}        {t:9.3} ms");
    let (t, ()) = timed(|| st.clear_selection());
    println!("perf_1m: clear_selection              {t:9.3} ms");
}

/// Пути виджета (клик знает позицию строки; якорь — из кэша): то, что
/// реально выполняет Shift+click и Ctrl+A.
#[test]
#[ignore = "стенд: cargo test -p egui-vtree --release --lib -- --ignored --nocapture perf_1m_widget"]
fn perf_1m_widget_paths() {
    let (a, ids, cols) = build();
    let mut st = TreeState::new();
    let _ = st.filtered_len(&a, &cols);
    let flat = std::mem::take(&mut st.flat.rows);

    let mut ca = Vec::new();
    for _ in 0..5 {
        st.clear_selection();
        ca.push(timed(|| st.select_all_in(&flat)).0);
    }
    println!(
        "perf_1m: Ctrl+A (widget path)          {:9.3} ms (selected {})",
        median(ca),
        st.selection_len()
    );

    // Первый Shift+click после пересборки вида ищет якорь O(n), дальше кэш.
    st.select(ids[500_000]);
    let (t, _) = timed(|| st.anchor_position(&flat, ids[500_000]));
    println!("perf_1m: anchor search after rebuild   {t:9.3} ms");
    let mut sc = Vec::new();
    for i in 0..7usize {
        st.select(ids[500_000]);
        st.remember_anchor_position(ids[500_000], 500_000);
        sc.push(
            timed(|| {
                let from = st.anchor_position(&flat, ids[500_000]).unwrap();
                st.range_select_positions(&flat, from, 500_050 + i, false)
            })
            .0,
        );
    }
    println!(
        "perf_1m: Shift+click 50 rows (widget)  {:9.3} ms (selected {})",
        median(sc),
        st.selection_len()
    );
    let mut sb = Vec::new();
    for _ in 0..3 {
        st.select(ids[10]);
        st.remember_anchor_position(ids[10], 10);
        sb.push(
            timed(|| {
                let from = st.anchor_position(&flat, ids[10]).unwrap();
                st.range_select_positions(&flat, from, 900_000, false)
            })
            .0,
        );
    }
    println!(
        "perf_1m: Shift+click 900k rows (widget){:9.3} ms (selected {})",
        median(sb),
        st.selection_len()
    );
    st.flat.rows = flat;
}

/// Поток у лимита, дописывание под сортировкой и сворачивание под фильтром.
#[test]
#[ignore = "стенд: cargo test -p egui-vtree --release --lib -- --ignored --nocapture perf_1m"]
fn perf_1m_streaming() {
    for sort in [None, Some((0, false))] {
        let (mut a, _, cols) = build();
        let keep = crate::TreeRetention::with_capacity(a.len());
        let mut st = TreeState::new();
        st.set_sort(sort);
        let _ = st.filtered_len(&a, &cols);
        let (mut admit, mut view, mut append) = (vec![], vec![], vec![]);
        for k in 0..15u32 {
            let batch = (0..20)
                .map(|i| crate::TreeSubtree::new(N(k * 977 + i)))
                .collect();
            let (t, done) = timed(|| keep.admit_roots(&mut a, batch, &[]).ok().unwrap());
            admit.push(t);
            view.push(
                timed(|| {
                    assert!(st.apply_retention(&done.retention));
                    st.filtered_len(&a, &cols)
                })
                .0,
            );
        }
        for k in 0..7u32 {
            for i in 0..20 {
                let _ = a.add_root(N(k * 31_337 + i));
            }
            append.push(timed(|| st.filtered_len(&a, &cols)).0);
        }
        println!(
            "perf_1m: sort {sort:?}: admit 20 at the limit {:.3} ms, view {:.3} ms, append 20 {:.3} ms",
            median(admit),
            median(view),
            median(append)
        );
    }
    let (a, ids, cols) = build();
    let mut st = TreeState::new();
    st.set_filter("1");
    let _ = st.filtered_len(&a, &cols);
    let mut fold = vec![];
    for _ in 0..7 {
        let _ = st.toggle_filter_collapse(ids[1000]);
        fold.push(timed(|| st.filtered_len(&a, &cols)).0);
    }
    println!("perf_1m: collapse under a filter {:.3} ms", median(fold));
}
