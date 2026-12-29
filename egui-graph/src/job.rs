//! Расчёт раскладки отдельно от виджета: чистая функция замеров и структуры
//! графа. Небольшой граф считается на месте, крупный — в рабочем потоке
//! ([`Job`]), чтобы окно не замирало.
//!
//! Замер текста остаётся в потоке UI (нужны шрифты egui), всё остальное — здесь.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Pos2, Rect, Vec2};

use crate::config::{Direction, LayoutConfig, LayoutKind};
use crate::graph::Graph;
use crate::layout::{Csr, LayoutEdge, LayoutInput, LayoutResult, layout_cancellable};
use crate::render::{EDGE_BAND, Measured};

/// Для какого состояния графа и настроек посчитано.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stamp {
    pub instance: u64,
    pub version: u64,
    pub content: u64,
    pub key: u64,
    pub epoch: u64,
}

/// Всё, от чего зависит раскладка: равные входы дают равный результат.
#[derive(Debug)]
pub(crate) struct Inputs {
    pub sizes: Vec<Vec2>,
    pub alive: Vec<bool>,
    pub edges: Vec<LayoutEdge>,
    pub entry: Option<u32>,
    pub manual_pos: Vec<Option<Pos2>>,
    pub edge_slots: usize,
    pub cfg: LayoutConfig,
}

impl Inputs {
    /// Та же раскладка при тех же настройках (их сравнивает [`Stamp::key`]).
    pub fn same_structure(&self, o: &Self) -> bool {
        self.entry == o.entry
            && self.edge_slots == o.edge_slots
            && self.sizes == o.sizes
            && self.alive == o.alive
            && self.edges == o.edges
    }
}

/// Сведения о модели на момент замера: по ним готовая раскладка сверяется с
/// графом, который за время расчёта мог измениться.
#[derive(Debug, Default)]
pub(crate) struct Meta {
    /// Поколения узлов и рёбер по слоту.
    pub generations: Vec<u32>,
    pub edge_generations: Vec<u32>,
    /// Концы рёбер по слоту ребра; мёртвые — `(MAX, MAX)`.
    pub edge_ends: Vec<(u32, u32)>,
}

/// Результат расчёта вместе с индексами, которым не нужен UI.
pub(crate) struct Computed {
    pub result: LayoutResult,
    pub out_edges: Csr,
    pub in_edges: Csr,
    pub path_of_edge: Vec<u32>,
    pub edge_bands: Csr,
    pub band_origin: f32,
    pub edge_index_fallback: bool,
    /// Время расчёта, мс.
    pub ms: f32,
}

/// Считает раскладку и индексы. `None` — отменено.
pub(crate) fn compute(input: &Inputs, cancel: &AtomicBool) -> Option<Computed> {
    let t0 = std::time::Instant::now();
    let result = layout_cancellable(
        &LayoutInput {
            sizes: &input.sizes,
            alive: &input.alive,
            edges: &input.edges,
            entry: input.entry,
            cfg: &input.cfg,
            manual_pos: &input.manual_pos,
        },
        cancel,
    )?;
    let n_slots = input.sizes.len();
    let out_edges = Csr::build(n_slots, input.edges.iter().map(|e| (e.from, e.id)));
    let in_edges = Csr::build(n_slots, input.edges.iter().map(|e| (e.to, e.id)));
    let mut path_of_edge = vec![u32::MAX; input.edge_slots];
    for (i, p) in result.paths.iter().enumerate() {
        if let Some(slot) = path_of_edge.get_mut(p.edge as usize) {
            *slot = i as u32;
        }
    }
    // Индекс маршрутов по полосам главной оси.
    let main = |r: &Rect| -> (f32, f32) {
        match input.cfg.direction {
            Direction::TopDown => (r.min.y, r.max.y),
            Direction::LeftRight => (r.min.x, r.max.x),
        }
    };
    let empty = result.bounds == Rect::NOTHING;
    let band_origin = if empty { 0.0 } else { main(&result.bounds).0 };
    let band_of = |v: f32| -> u32 { ((v - band_origin) / EDGE_BAND).floor().max(0.0) as u32 };
    let n_bands = if empty {
        0
    } else {
        (band_of(main(&result.bounds).1) as usize).saturating_add(1)
    };
    let last = n_bands.saturating_sub(1) as u32;
    let bands = |r: &Rect| {
        let (lo, hi) = main(r);
        band_of(lo)..=band_of(hi).min(last)
    };
    let routed = || {
        result
            .paths
            .iter()
            .enumerate()
            .filter(|(_, p)| p.bbox != Rect::NOTHING)
    };
    let mut memberships = (n_bands <= 65_536).then_some(0_usize);
    for (_, p) in routed() {
        let r = bands(&p.bbox);
        let count = (*r.end() as usize + 1).saturating_sub(*r.start() as usize);
        memberships = memberships
            .and_then(|n| n.checked_add(count))
            .filter(|n| *n <= 1_048_576);
        if memberships.is_none() {
            break;
        }
    }
    let edge_bands = memberships.map(|count| {
        let mut pairs: Vec<(u32, u32)> = Vec::with_capacity(count);
        for (i, p) in routed() {
            pairs.extend(bands(&p.bbox).map(|b| (b, i as u32)));
        }
        Csr::build(n_bands, pairs.iter().copied())
    });
    Some(Computed {
        out_edges,
        in_edges,
        path_of_edge,
        edge_index_fallback: edge_bands.is_none(),
        edge_bands: edge_bands.unwrap_or_default(),
        band_origin,
        result,
        ms: t0.elapsed().as_secs_f32() * 1000.0,
    })
}

/// Замеры и структура графа, готовые к расчёту.
pub(crate) struct Prepared {
    pub stamp: Stamp,
    pub inputs: Arc<Inputs>,
    pub meta: Meta,
    pub lines: Lines,
}

/// Данные строк тел: нужны рисованию, на раскладку не влияют.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lines {
    pub w_start: Vec<u32>,
    pub w: Vec<f32>,
    pub shown: Vec<u32>,
    pub truncated: Vec<bool>,
}

impl Prepared {
    /// Заглушка на место вынутого из [`Job`].
    pub fn empty(stamp: Stamp) -> Self {
        Self {
            stamp,
            inputs: Arc::new(Inputs {
                sizes: Vec::new(),
                alive: Vec::new(),
                edges: Vec::new(),
                entry: None,
                manual_pos: Vec::new(),
                edge_slots: 0,
                cfg: LayoutConfig::default(),
            }),
            meta: Meta::default(),
            lines: Lines::default(),
        }
    }

    pub fn collect<N>(graph: &Graph<N>, stamp: Stamp, m: Measured, cfg: &LayoutConfig) -> Self {
        let edge_slots = graph.edge_slots();
        let mut edges: Vec<LayoutEdge> = Vec::with_capacity(graph.edge_count());
        let mut edge_ends = vec![(u32::MAX, u32::MAX); edge_slots];
        let mut edge_generations = vec![u32::MAX; edge_slots];
        for (eid, e) in graph.edges() {
            if !graph.contains(e.from) || !graph.contains(e.to) {
                continue;
            }
            edges.push(LayoutEdge {
                id: eid.slot(),
                from: e.from.slot(),
                to: e.to.slot(),
                from_port: e.from_port,
                to_port: e.to_port,
                order: e.kind.order(),
            });
            edge_ends[eid.slot() as usize] = (e.from.slot(), e.to.slot());
            edge_generations[eid.slot() as usize] = eid.generation();
        }
        Self {
            stamp,
            meta: Meta {
                generations: (0..graph.node_slots() as u32)
                    .map(|s| graph.node_id_of_slot(s).map_or(0, |id| id.generation()))
                    .collect(),
                edge_generations,
                edge_ends,
            },
            inputs: Arc::new(Inputs {
                sizes: m.sizes,
                alive: m.alive,
                edges,
                entry: graph.entry().map(|e| e.slot()),
                manual_pos: m.manual_pos,
                edge_slots,
                cfg: cfg.clone(),
            }),
            lines: Lines {
                w_start: m.line_w_start,
                w: m.line_w,
                shown: m.lines_shown,
                truncated: m.truncated,
            },
        }
    }

    /// Стоит ли считать в рабочем потоке.
    pub fn is_large(&self, min_items: usize) -> bool {
        self.inputs.cfg.kind == LayoutKind::Layered
            && self.inputs.alive.iter().filter(|a| **a).count() + self.inputs.edges.len()
                >= min_items
    }
}

/// Чем кончилась проверка потока.
pub(crate) enum Poll {
    Pending,
    Ready(Box<Computed>),
    /// Поток не дал результата (паника или отказ ОС создать поток).
    Failed,
}

/// Расчёт в рабочем потоке. `Drop` отменяет его: поток выйдет сам на ближайшей
/// проверке, ждать его не нужно.
pub(crate) struct Job {
    pub prepared: Prepared,
    rx: Receiver<Computed>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    /// Запускает расчёт; готовый результат будит окно `viewport` (без опроса).
    pub fn spawn(prepared: Prepared, ctx: egui::Context, viewport: egui::ViewportId) -> Self {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (inputs, stop) = (Arc::clone(&prepared.inputs), Arc::clone(&cancel));
        let spawned = std::thread::Builder::new()
            .name("egui-graph layout".to_owned())
            .spawn(move || {
                let r = catch_unwind(AssertUnwindSafe(|| compute(&inputs, &stop)));
                if let Ok(Some(c)) = r {
                    let _ = tx.send(c);
                }
                // До побудки: иначе UI увидел бы ещё живой канал без результата
                // и уснул бы навсегда.
                drop(tx);
                if !stop.load(Ordering::Acquire) {
                    ctx.request_repaint_of(viewport);
                }
            });
        // Поток не создан — канал уже закрыт, `poll` ответит `Failed`.
        drop(spawned);
        Self {
            prepared,
            rx,
            cancel,
        }
    }

    pub fn poll(&self) -> Poll {
        match self.rx.try_recv() {
            Ok(c) => Poll::Ready(Box::new(c)),
            Err(TryRecvError::Empty) => Poll::Pending,
            Err(TryRecvError::Disconnected) => Poll::Failed,
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
