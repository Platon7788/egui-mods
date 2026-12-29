//! Раскладка в рабочем потоке: окно не ждёт, старая картинка не врёт, готовый
//! расчёт сам будит окно, лишний — отбрасывается.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::gen_cfg;
use egui::{Id, Pos2};
use egui_graph::config::{BackgroundLayout, LayoutKind};
use egui_graph::{
    EdgeKind, Graph, GraphConfig, GraphEvents, GraphState, GraphTheme, NodeId, graph_view,
};
use egui_test_rig::Rig;

struct Stand {
    rig: Rig,
    cfg: GraphConfig,
    theme: GraphTheme,
}

impl Stand {
    /// `min_items = 0` — в потоке считается любой граф.
    fn new() -> Self {
        let mut cfg = GraphConfig::default();
        cfg.animate_layout = false;
        cfg.anim_duration = 0.0;
        cfg.zoom_smoothing = 0.0;
        cfg.background_layout = Some(BackgroundLayout {
            min_items: 0,
            ..Default::default()
        });
        Self {
            rig: Rig::new([900.0, 600.0]).warmed_up(),
            cfg,
            theme: GraphTheme::dark(),
        }
    }

    fn frame<N>(&self, g: &Graph<N>, st: &mut GraphState) -> GraphEvents {
        let mut ev = GraphEvents::default();
        self.rig.frame(vec![], |ui| {
            ev = graph_view(ui, Id::unique("bg"), g, &self.cfg, &self.theme, st);
        });
        ev
    }

    /// Кадры до готовой раскладки; возвращает события кадра с ней.
    fn settle<N>(&self, g: &Graph<N>, st: &mut GraphState) -> GraphEvents {
        let t0 = Instant::now();
        loop {
            let ev = self.frame(g, st);
            if !st.is_layout_pending() {
                return ev;
            }
            assert!(ev.layout_pending);
            assert!(t0.elapsed() < Duration::from_secs(60), "расчёт завис");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn rects<N>(g: &Graph<N>, st: &GraphState) -> Vec<Option<egui::Rect>> {
    g.nodes().map(|(id, _)| st.position(id)).collect()
}

fn chain(n: usize) -> (Graph<u64>, Vec<NodeId>) {
    let mut g = Graph::new();
    let ids: Vec<_> = (0..n)
        .map(|i| g.node_builder(i as u64).title(format!("n{i}")).finish())
        .collect();
    for w in ids.windows(2) {
        g.connect(w[0], w[1], EdgeKind::Flow);
    }
    (g, ids)
}

#[test]
fn background_result_equals_inline_result() {
    let g = gen_cfg(400, 3);
    let mut s = Stand::new();
    let mut a = GraphState::new();
    let first = s.frame(&g, &mut a);
    assert!(first.layout_pending && !first.layout_rebuilt);
    assert!(a.is_layout_pending());
    assert!(rects(&g, &a).iter().all(Option::is_none));
    let ev = s.settle(&g, &mut a);
    assert!(ev.layout_rebuilt && !ev.layout_pending);

    s.cfg.background_layout = None;
    let mut b = GraphState::new();
    assert!(s.frame(&g, &mut b).layout_rebuilt);
    assert_eq!(rects(&g, &a), rects(&g, &b));
    assert_eq!(a.layout_order(), b.layout_order());
    assert_eq!(a.layout_bounds(), b.layout_bounds());
}

#[test]
fn small_and_manual_graphs_are_laid_out_in_the_same_frame() {
    let g = gen_cfg(100, 3);
    let mut s = Stand::new();
    s.cfg.background_layout = Some(BackgroundLayout::default());
    assert!(s.frame(&g, &mut GraphState::new()).layout_rebuilt);
    s.cfg.background_layout = Some(BackgroundLayout {
        min_items: 0,
        ..Default::default()
    });
    s.cfg.layout.kind = LayoutKind::Manual;
    assert!(s.frame(&g, &mut GraphState::new()).layout_rebuilt);
}

/// Пока новая раскладка считается, удалённый узел не виден и не доступен, а
/// узел, занявший его слот, не выдаёт себя за него.
#[test]
fn stale_picture_drops_removed_nodes_and_reused_slots() {
    let (mut g, ids) = chain(6);
    let s = Stand::new();
    let mut st = GraphState::new();
    s.settle(&g, &mut st);
    st.select_only(ids[2]);
    let kept = st.position(ids[4]).unwrap();

    g.remove_node(ids[2]);
    let new = g.node_builder(99).title("new").finish();
    assert_eq!(
        new.slot(),
        ids[2].slot(),
        "тест про переиспользованный слот"
    );
    let ev = s.frame(&g, &mut st);
    assert!(ev.layout_pending);
    assert_eq!(st.position(ids[2]), None);
    assert_eq!(st.position(new), None, "у нового узла ещё нет места");
    assert_eq!(
        st.position(ids[4]),
        Some(kept),
        "остальные на прежних местах"
    );
    assert_eq!(ev.shown, 5);
    assert!(st.selection_len() == 0);

    assert!(s.settle(&g, &mut st).layout_rebuilt);
    assert!(st.position(new).is_some());
}

/// Поток правок не оставляет пользователя без раскладки: начатый расчёт
/// доводится до конца, затем считается последнее состояние.
#[test]
fn edits_during_a_job_do_not_starve_it() {
    let (mut g, mut ids) = chain(50);
    let s = Stand::new();
    let mut st = GraphState::new();
    let mut rebuilt = 0;
    for i in 0..400 {
        let id = g.node_builder(1000 + i).title("more").finish();
        g.connect(*ids.last().unwrap(), id, EdgeKind::Flow);
        ids.push(id);
        rebuilt += u32::from(s.frame(&g, &mut st).layout_rebuilt);
        std::thread::sleep(Duration::from_micros(200));
    }
    assert!(rebuilt > 0, "за 400 правок ни одной раскладки");
    s.settle(&g, &mut st);
    assert!(rects(&g, &st).iter().all(Option::is_some));
}

/// Другой граф в том же состоянии: старая картинка и старый расчёт исчезают.
#[test]
fn switching_the_graph_drops_the_old_job_and_picture() {
    let a = gen_cfg(3000, 5);
    let (b, ids) = chain(4);
    let s = Stand::new();
    let mut st = GraphState::new();
    s.frame(&a, &mut st);
    let ev = s.frame(&b, &mut st);
    assert_eq!(ev.shown, 0);
    s.settle(&b, &mut st);
    assert_eq!(st.layout_order().len(), 4);
    assert!(st.position(ids[3]).is_some());
}

/// Готовый расчёт сам просит кадр, а в покое кадров нет.
#[test]
fn finished_job_wakes_the_window_once() {
    let g = gen_cfg(3000, 9);
    let s = Stand::new();
    let wakes = Arc::new(AtomicUsize::new(0));
    let mut st = GraphState::new();
    let seen = Arc::clone(&wakes);
    s.rig.ctx().set_request_repaint_callback(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    // Первый кадр сам просит следующий; побудка потока — уже после них.
    for _ in 0..3 {
        s.frame(&g, &mut st);
    }
    let before = wakes.load(Ordering::SeqCst);
    let t0 = Instant::now();
    while wakes.load(Ordering::SeqCst) == before {
        assert!(t0.elapsed() < Duration::from_secs(30), "окно не разбужено");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(s.frame(&g, &mut st).layout_rebuilt);
    s.frame(&g, &mut st);
    let quiet = wakes.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(wakes.load(Ordering::SeqCst), quiet);
}

/// `focus_node` во время расчёта ждёт новых координат.
#[test]
fn focus_waits_for_the_new_layout() {
    let (g, ids) = chain(30);
    let s = Stand::new();
    let mut st = GraphState::new();
    s.frame(&g, &mut st);
    st.focus_node(ids[29]);
    s.settle(&g, &mut st);
    let at = st.graph_to_screen(st.position(ids[29]).unwrap().center());
    assert!((at - st.canvas().center()).length() < 1.0, "{at:?}");
}

/// Цвет и текст того же размера раскладку не пересчитывают: сдвинутый узел
/// остаётся, где его оставили.
#[test]
fn recolouring_keeps_the_layout() {
    let (mut g, ids) = chain(5);
    let s = Stand::new();
    let mut st = GraphState::new();
    s.settle(&g, &mut st);
    let layouts = st.stats().layouts;
    let moved = Pos2::new(700.0, 300.0);
    st.set_position(ids[1], moved);
    g.node_mut(ids[1]).unwrap().color = Some(egui::Color32::RED);
    let ev = s.frame(&g, &mut st);
    assert!(!ev.layout_pending && !ev.layout_rebuilt);
    assert_eq!(st.stats().layouts, layouts);
    assert_eq!(st.position(ids[1]).unwrap().min, moved);
    // Явная просьба по-прежнему пересчитывает.
    st.invalidate_layout();
    assert!(s.settle(&g, &mut st).layout_rebuilt);
    assert_ne!(st.position(ids[1]).unwrap().min, moved);
}

/// Замер: кадр, в котором меняется крупный граф, не ждёт раскладку.
#[test]
#[ignore = "замер, запускать в release"]
fn bench_frame_with_a_large_graph() {
    for n in [3_000, 10_000, 30_000] {
        let g = gen_cfg(n, 11);
        for bg in [false, true] {
            let mut s = Stand::new();
            if !bg {
                s.cfg.background_layout = None;
            }
            let mut st = GraphState::new();
            let t0 = Instant::now();
            s.frame(&g, &mut st);
            let first = t0.elapsed().as_secs_f64() * 1e3;
            s.settle(&g, &mut st);
            println!(
                "n={n} bg={bg} first_frame_ms={first:.1} ready_ms={:.1} layout_ms={:.1}",
                t0.elapsed().as_secs_f64() * 1e3,
                st.stats().last_layout_ms
            );
        }
    }
}

/// Кадр с тессляцией при общем виде и вблизи (`--release -- --ignored`).
#[test]
#[ignore = "замер"]
fn bench_edges_far_and_near() {
    let g = gen_cfg(6_000, 11);
    let mut s = Stand::new();
    s.cfg.background_layout = None;
    let mut st = GraphState::new();
    s.frame(&g, &mut st);
    let edges = g.edges().count();
    for zoom in [0.05, 0.2, 1.0] {
        st.camera_mut().zoom = zoom;
        let (mut cpu, mut paths, mut vertices) = (Vec::new(), 0, 0);
        for _ in 0..30 {
            let t0 = Instant::now();
            let out = s.rig.frame(vec![], |ui| {
                let _ = graph_view(ui, Id::unique("bg"), &g, &s.cfg, &s.theme, &mut st);
            });
            let count = out.paths().len();
            let meshes = s.rig.ctx().tessellate(out.shapes.clone(), 1.0);
            cpu.push(t0.elapsed());
            paths = count;
            vertices = meshes
                .iter()
                .map(|m| match &m.primitive {
                    egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                    _ => 0,
                })
                .sum();
        }
        cpu.sort();
        println!(
            "edges={edges} zoom={zoom} frame={:?} paths={paths} vertices={vertices}",
            cpu[15]
        );
    }
}

/// Раскладка `Manual`, где половина рёбер ведёт вверх (`--release -- --ignored`).
#[test]
#[ignore = "замер"]
fn bench_manual_layout_with_upward_edges() {
    for n in [2_000_usize, 10_000] {
        let mut g: Graph<u64> = Graph::new();
        let ids: Vec<_> = (0..n)
            .map(|i| {
                let id = g.node_builder(i as u64).title(format!("n{i}")).finish();
                let at = Pos2::new((i % 40) as f32 * 200.0, (i / 40) as f32 * 120.0);
                g.node_mut(id).unwrap().pos = Some(at);
                id
            })
            .collect();
        for i in 40..n {
            g.connect(ids[i], ids[i - 40], EdgeKind::Flow);
            g.connect(ids[i - 40], ids[i], EdgeKind::Flow);
        }
        let mut s = Stand::new();
        s.cfg.layout.kind = LayoutKind::Manual;
        let mut st = GraphState::new();
        s.frame(&g, &mut st);
        println!("manual n={n} layout_ms={:.2}", st.stats().last_layout_ms);
    }
}
