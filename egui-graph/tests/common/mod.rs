//! Общие хелперы тестов: генератор CFG-подобных графов, LCG.
#![allow(dead_code)]

use egui::Color32;
use egui_graph::{EdgeKind, Graph, NodeId, NodeKind};

/// Детерминированный генератор.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
}

/// CFG-подобный граф: цепочка блоков с ветвлениями (`True`/`False`),
/// переходами вперёд, циклами назад и `ret`-блоками. `payload` — адрес.
pub fn gen_cfg(n_blocks: usize, seed: u64) -> Graph<u64> {
    let mut g: Graph<u64> = Graph::new();
    let mut rng = Lcg(seed);
    let mut ids: Vec<NodeId> = Vec::with_capacity(n_blocks);
    for i in 0..n_blocks {
        let addr = 0x40_1000 + (i as u64) * 0x20;
        let lines = 1 + rng.below(6) as usize;
        let kind = if i == 0 {
            NodeKind::Entry
        } else {
            NodeKind::Block
        };
        let id = g
            .node_builder(addr)
            .title(format!("loc_{addr:X}"))
            .kind(kind)
            .body(|b| {
                for k in 0..lines {
                    let a = addr + k as u64 * 4;
                    b.line(a)
                        .mono("mov", Color32::from_rgb(200, 200, 100))
                        .mono(" ", Color32::GRAY)
                        .mono("rax", Color32::from_rgb(120, 180, 240))
                        .key(1)
                        .mono(", ", Color32::GRAY)
                        .mono("[rsp+28h]", Color32::from_rgb(180, 180, 180));
                }
            })
            .finish();
        ids.push(id);
    }
    for i in 0..n_blocks {
        let r = rng.below(10);
        let next = i + 1;
        if r < 5 && next < n_blocks {
            g.connect(ids[i], ids[next], EdgeKind::Flow);
        } else if r < 8 && next < n_blocks {
            let far = (i + 2 + rng.below(6) as usize).min(n_blocks - 1);
            g.connect(ids[i], ids[far], EdgeKind::True);
            g.connect(ids[i], ids[next], EdgeKind::False);
        } else if r < 9 && i > 0 {
            let back = i - 1 - rng.below(i as u64) as usize;
            g.connect(ids[i], ids[back], EdgeKind::True);
            if next < n_blocks {
                g.connect(ids[i], ids[next], EdgeKind::False);
            }
        } else {
            // ret
            if let Some(n) = g.node_mut(ids[i]) {
                n.kind = NodeKind::Exit;
            }
        }
    }
    g.set_entry(Some(ids[0]));
    g
}
