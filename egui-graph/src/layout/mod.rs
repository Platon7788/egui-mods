//! Раскладка графа — чистый модуль без egui.
//!
//! Вход: размеры узлов и рёбра (по слотам), выход: прямоугольники узлов,
//! маршруты рёбер, границы. `Layered` — Sugiyama: компоненты → удаление
//! циклов (DFS) → слои (longest path) → dummy-узлы → barycenter →
//! Brandes–Köpf → ортогональный роутинг по дорожкам. `Manual` — позиции
//! из `Node::pos`.
//!
//! Всё индексируется массивами по slot/локальному индексу — результат
//! детерминирован при одинаковом входе.

mod components;
mod coords;
mod cycles;
mod order;
mod rank;
mod route;

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Pos2, Rect, Vec2};

use crate::config::{Direction, EdgeStyle, LayoutConfig, LayoutKind};

/// Ребро для раскладки (слоты живых узлов).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LayoutEdge {
    /// Слот ребра в графе.
    pub id: u32,
    pub from: u32,
    pub to: u32,
    pub from_port: u8,
    pub to_port: u8,
    /// Порядок ветвей: `True`=0 < `False`=1 < `Flow`=2 < `Custom`.
    pub order: u8,
}

/// Вход раскладки.
pub struct LayoutInput<'a> {
    /// Размеры узлов по слоту (графовые единицы при zoom 1).
    pub sizes: &'a [Vec2],
    /// Живые слоты.
    pub alive: &'a [bool],
    pub edges: &'a [LayoutEdge],
    /// Входной узел (слот) — корень первой компоненты.
    pub entry: Option<u32>,
    pub cfg: &'a LayoutConfig,
    /// Позиции для `Manual` (по слоту).
    pub manual_pos: &'a [Option<Pos2>],
}

/// Маршрут ребра.
#[derive(Clone, Debug)]
pub struct EdgePath {
    /// Слот ребра.
    pub edge: u32,
    /// Диапазон в `LayoutResult::points`.
    pub points: (u32, u32),
    /// Обратное ребро (цикл).
    pub reversed: bool,
    pub self_loop: bool,
    /// Вершина стрелки и единичное направление.
    pub arrow: (Pos2, Vec2),
    /// Точка подписи.
    pub label_at: Pos2,
    pub bbox: Rect,
}

/// Слой (полоса) раскладки вдоль главной оси.
#[derive(Copy, Clone, Debug)]
pub struct Layer {
    /// Начало/конец полосы по главной оси (y при TopDown, x при LeftRight).
    pub lo: f32,
    pub hi: f32,
    /// Диапазон в `LayoutResult::order`.
    pub nodes: (u32, u32),
}

/// Результат раскладки.
#[derive(Clone, Debug)]
pub struct LayoutResult {
    /// Dummy-бюджет превышен: вся модель сохранена в grid/прямых маршрутах.
    pub budget_fallback: bool,
    /// Прямоугольники по слоту (мёртвые слоты — `Rect::NOTHING`).
    pub rects: Vec<Rect>,
    pub paths: Vec<EdgePath>,
    pub points: Vec<Pos2>,
    pub bounds: Rect,
    /// Слои в порядке главной оси.
    pub layers: Vec<Layer>,
    /// Слоты узлов в порядке обхода (слой за слоем, слева направо).
    pub order: Vec<u32>,
    /// Слой узла по слоту (`u32::MAX` — нет).
    pub layer_of: Vec<u32>,
}

impl Default for LayoutResult {
    fn default() -> Self {
        Self {
            budget_fallback: false,
            rects: Vec::new(),
            paths: Vec::new(),
            points: Vec::new(),
            bounds: Rect::NOTHING,
            layers: Vec::new(),
            order: Vec::new(),
            layer_of: Vec::new(),
        }
    }
}

impl LayoutResult {
    /// Точки маршрута.
    #[must_use]
    pub fn path_points(&self, p: &EdgePath) -> &[Pos2] {
        &self.points[p.points.0 as usize..p.points.1 as usize]
    }
}

/// Слоистый граф одной компоненты (внутреннее представление).
pub(crate) struct Lg {
    /// Реальных вершин (локальные индексы `0..n`).
    pub n: usize,
    /// Всего вершин, включая dummy (`n..m`).
    pub m: usize,
    /// Локальный индекс → слот (для реальных).
    pub slot: Vec<u32>,
    pub width: Vec<f32>,
    pub height: Vec<f32>,
    pub rank: Vec<u32>,
    pub layers: Vec<Vec<u32>>,
    pub pos: Vec<u32>,
    /// Соседи в слое выше / ниже (сегменты цепочек).
    pub up: Csr,
    pub down: Csr,
    /// Прямые рёбра как цепочки вершин `[from, d1.., to]`.
    pub chains: Vec<Chain>,
    pub chain_verts: Vec<u32>,
    /// Обратные рёбра `(edge index, from, to)`.
    /// и прямые, ушедшие во внешний канал из-за длины.
    pub back: Vec<(usize, u32, u32)>,
    /// По индексу в `back`: у чьего ребра взять канал, вход и дорожку входа
    /// (`u32::MAX` или нет записи — свои).
    pub bundle: Vec<u32>,
    /// Петли (индексы рёбер).
    pub self_loops: Vec<(usize, u32)>,
    /// Есть ли у вершины петля (расширяет ширину на канал).
    pub has_loop: Vec<bool>,
    /// Рёбра компоненты с локальными индексами вершин.
    pub ledges: Vec<LayoutEdge>,
    /// Прямые рёбра (до вставки dummy).
    pub fwd: Vec<Fwd>,
    /// Штамп DFS-обхода вершины (начальный порядок в слое); dummy — штамп
    /// ребра.
    pub stamp: Vec<f32>,
}

/// Прямое ребро до вставки dummy-узлов.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fwd {
    pub edge: usize,
    pub from: u32,
    pub to: u32,
    pub stamp: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Chain {
    pub edge: usize,
    pub verts: (u32, u32),
}

/// Компактный список смежности.
#[derive(Clone, Debug, Default)]
pub(crate) struct Csr {
    pub start: Vec<u32>,
    pub items: Vec<u32>,
}

impl Csr {
    pub(crate) fn build(n: usize, pairs: impl Iterator<Item = (u32, u32)> + Clone) -> Self {
        let mut count = vec![0u32; n + 1];
        for (a, _) in pairs.clone() {
            count[a as usize + 1] += 1;
        }
        for i in 0..n {
            count[i + 1] += count[i];
        }
        let mut fill = count.clone();
        let mut items = vec![0u32; count[n] as usize];
        for (a, b) in pairs {
            let k = &mut fill[a as usize];
            items[*k as usize] = b;
            *k += 1;
        }
        Self {
            start: count,
            items,
        }
    }

    #[inline]
    pub(crate) fn of(&self, v: u32) -> &[u32] {
        &self.items[self.start[v as usize] as usize..self.start[v as usize + 1] as usize]
    }
}

/// Выполнить раскладку.
///
/// # Panics
///
/// Паникует на несогласованном входе:
/// - `input.alive.len() != input.sizes.len()`;
/// - `input.manual_pos.len() != input.sizes.len()`;
/// - `input.edges[i].from` или `.to` вне диапазона `0..sizes.len()`.
///
/// Виджет строит `LayoutInput` сам и все инварианты держит; функция
/// экспортирована для потребителей, которым нужна raw-раскладка (`layout`
/// используется в тестах и в `export`).
#[must_use]
pub fn layout(input: &LayoutInput<'_>) -> LayoutResult {
    layout_cancellable(input, &AtomicBool::new(false)).unwrap_or_default()
}

/// [`layout`] с отменой: `None` — `cancel` выставлен до конца расчёта.
pub(crate) fn layout_cancellable(
    input: &LayoutInput<'_>,
    cancel: &AtomicBool,
) -> Option<LayoutResult> {
    let n_slots = input.sizes.len();
    assert_eq!(
        input.alive.len(),
        n_slots,
        "LayoutInput: alive.len() != sizes.len()"
    );
    assert_eq!(
        input.manual_pos.len(),
        n_slots,
        "LayoutInput: manual_pos.len() != sizes.len()"
    );
    if let Some(e) = input
        .edges
        .iter()
        .find(|e| e.from as usize >= n_slots || e.to as usize >= n_slots)
    {
        panic!(
            "LayoutInput: ребро {} ссылается на слот вне диапазона ({} → {}, слотов {n_slots})",
            e.id, e.from, e.to
        );
    }
    // Raw API сохраняет исходные поля владельца и нормальные размеры без
    // копии массива. Нечисловая/экстремальная геометрия не отравляет bounds.
    let cfg = input.cfg.normalized();
    let sizes: std::borrow::Cow<'_, [Vec2]> = if input
        .sizes
        .iter()
        .any(|s| !s.is_finite() || s.x <= 0.0 || s.y <= 0.0 || s.x > 1e9 || s.y > 1e9)
    {
        std::borrow::Cow::Owned(
            input
                .sizes
                .iter()
                .map(|s| {
                    Vec2::new(
                        egui_mods_core::sanitize::positive_or(s.x, 1.0).min(1e9),
                        egui_mods_core::sanitize::positive_or(s.y, 1.0).min(1e9),
                    )
                })
                .collect(),
        )
    } else {
        std::borrow::Cow::Borrowed(input.sizes)
    };
    let input = &LayoutInput {
        sizes: &sizes,
        alive: input.alive,
        edges: input.edges,
        entry: input.entry,
        cfg: &cfg,
        manual_pos: input.manual_pos,
    };
    let mut res = LayoutResult {
        rects: vec![Rect::NOTHING; n_slots],
        layer_of: vec![u32::MAX; n_slots],
        ..Default::default()
    };
    let alive_count = input.alive.iter().filter(|a| **a).count();
    if alive_count == 0 {
        res.bounds = Rect::NOTHING;
        return Some(res);
    }
    let transpose = input.cfg.direction == Direction::LeftRight;
    match input.cfg.kind {
        LayoutKind::Manual => route::manual(input, &mut res),
        LayoutKind::Layered => layered(input, transpose, &mut res, cancel),
    }
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    if transpose {
        transpose_result(&mut res);
    }
    res.bounds = compute_bounds(&res);
    Some(res)
}

/// При отмене выходит с неполным `res`: его отбрасывает вызывающий.
fn layered(input: &LayoutInput<'_>, transpose: bool, res: &mut LayoutResult, cancel: &AtomicBool) {
    let cfg = input.cfg;
    // Размеры в абстрактных осях: при LeftRight ширина ↔ высота.
    let size_of = |slot: u32| -> Vec2 {
        let s = input.sizes[slot as usize];
        if transpose { Vec2::new(s.y, s.x) } else { s }
    };
    let comps = components::split(input);
    let mut x_cursor = 0.0f32;
    let mut order_all: Vec<u32> = Vec::new();
    let mut layers_all: Vec<Layer> = Vec::new();
    let mut local = vec![u32::MAX; input.alive.len()];
    let mut remaining_dummy = 262_144;
    for comp in &comps {
        let mut lg = cycles::build_with_map(input, comp, &size_of, &mut local);
        rank::assign(&mut lg);
        if !order::build_layers_with_budget(&mut lg, cfg, &mut remaining_dummy) {
            // Не оставляем частично уложенные компоненты и не режем рёбра.
            *res = LayoutResult {
                rects: vec![Rect::NOTHING; input.sizes.len()],
                layer_of: vec![u32::MAX; input.sizes.len()],
                budget_fallback: true,
                ..Default::default()
            };
            let mut fallback = cfg.clone();
            fallback.kind = LayoutKind::Manual;
            fallback.edge_style = EdgeStyle::Straight;
            let fallback_input = LayoutInput {
                sizes: input.sizes,
                alive: input.alive,
                edges: input.edges,
                entry: input.entry,
                cfg: &fallback,
                manual_pos: input.manual_pos,
            };
            route::manual(&fallback_input, res);
            return;
        }
        order::minimize_crossings(&mut lg, cfg, cancel);
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let x = coords::assign_x(&lg, cfg);
        let mut routed = route::route(&lg, &x, cfg);
        let ys = coords::assign_y(&lg, &routed.tracks_per_gap, cfg);
        route::finish(&lg, &x, &ys, &mut routed, cfg, input, res);
        // Компонента → смещение по x (упаковка слева направо).
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        for &slot in &comp.nodes {
            let r = res.rects[slot as usize];
            min_x = min_x.min(r.min.x);
            max_x = max_x.max(r.max.x);
        }
        for p in &res.points[routed.points_start..] {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
        }
        let shift = x_cursor - min_x;
        for &slot in &comp.nodes {
            res.rects[slot as usize] = res.rects[slot as usize].translate(Vec2::new(shift, 0.0));
        }
        for p in &mut res.points[routed.points_start..] {
            p.x += shift;
        }
        for path in &mut res.paths[routed.paths_start..] {
            path.arrow.0.x += shift;
            path.label_at.x += shift;
            path.bbox = path.bbox.translate(Vec2::new(shift, 0.0));
        }
        x_cursor += (max_x - min_x) + cfg.component_gap;
        // Слои компоненты: сливаем со слоями предыдущих по рангу.
        for (li, layer) in lg.layers.iter().enumerate() {
            let (lo, hi) = ys.layers[li];
            if li >= layers_all.len() {
                layers_all.push(Layer {
                    lo,
                    hi,
                    nodes: (0, 0),
                });
            } else {
                layers_all[li].lo = layers_all[li].lo.min(lo);
                layers_all[li].hi = layers_all[li].hi.max(hi);
            }
            for &v in layer {
                if (v as usize) < lg.n {
                    res.layer_of[lg.slot[v as usize] as usize] = li as u32;
                }
            }
        }
    }
    // Слои разных компонент слиты по рангу: `hi` делаем неубывающим
    // (префикс-максимум), иначе бинарный поиск culling по `hi` пропускает
    // слои (высокая компонента с малым числом слоёв + низкая с большим).
    // `lo` монотонен сам: минимум неубывающих последовательностей.
    for i in 1..layers_all.len() {
        let prev = layers_all[i - 1].hi;
        if layers_all[i].hi < prev {
            layers_all[i].hi = prev;
        }
    }
    // `order`: слой за слоем, внутри слоя — по x.
    let mut per_layer: Vec<Vec<u32>> = vec![Vec::new(); layers_all.len()];
    for (slot, &li) in res.layer_of.iter().enumerate() {
        if li != u32::MAX {
            per_layer[li as usize].push(slot as u32);
        }
    }
    for (li, list) in per_layer.iter_mut().enumerate() {
        list.sort_by(|a, b| {
            res.rects[*a as usize]
                .min
                .x
                .total_cmp(&res.rects[*b as usize].min.x)
                .then(a.cmp(b))
        });
        let start = order_all.len() as u32;
        order_all.extend_from_slice(list);
        layers_all[li].nodes = (start, order_all.len() as u32);
    }
    res.order = order_all;
    res.layers = layers_all;
}

fn transpose_result(res: &mut LayoutResult) {
    let t = |p: Pos2| Pos2::new(p.y, p.x);
    for r in &mut res.rects {
        if *r != Rect::NOTHING {
            *r = Rect::from_min_max(t(r.min), t(r.max));
        }
    }
    for p in &mut res.points {
        *p = t(*p);
    }
    for path in &mut res.paths {
        path.arrow = (t(path.arrow.0), Vec2::new(path.arrow.1.y, path.arrow.1.x));
        path.label_at = t(path.label_at);
        path.bbox = Rect::from_min_max(t(path.bbox.min), t(path.bbox.max));
    }
}

fn compute_bounds(res: &LayoutResult) -> Rect {
    let mut b = Rect::NOTHING;
    for r in &res.rects {
        if *r != Rect::NOTHING {
            b = b.union(*r);
        }
    }
    for p in &res.paths {
        b = b.union(p.bbox);
    }
    b
}

/// Скругление углов ортогональной полилинии. `radius = INFINITY` — максимум
/// (половина меньшего из смежных сегментов). Коллинеарные точки схлопываются.
pub fn round_corners(points: &[Pos2], radius: f32, out: &mut Vec<Pos2>) {
    out.clear();
    if points.len() < 3 || radius <= 0.0 {
        out.extend_from_slice(points);
        return;
    }
    out.push(points[0]);
    for i in 1..points.len() - 1 {
        let p = points[i];
        let a = points[i - 1];
        let b = points[i + 1];
        let din = p - a;
        let dout = b - p;
        let lin = din.length();
        let lout = dout.length();
        if lin < 1e-3 || lout < 1e-3 {
            continue;
        }
        let uin = din / lin;
        let uout = dout / lout;
        // Коллинеарно — угол не нужен.
        if (uin.x * uout.y - uin.y * uout.x).abs() < 1e-4 && uin.dot(uout) > 0.0 {
            continue;
        }
        let r = radius.min(lin * 0.5).min(lout * 0.5);
        if r < 0.5 {
            out.push(p);
            continue;
        }
        let start = p - uin * r;
        let end = p + uout * r;
        out.push(start);
        // Квадратичная Безье по трём промежуточным точкам — гладкая дуга.
        for k in 1..4 {
            let t = k as f32 / 4.0;
            let u = 1.0 - t;
            let q = Pos2::new(
                u * u * start.x + 2.0 * u * t * p.x + t * t * end.x,
                u * u * start.y + 2.0 * u * t * p.y + t * t * end.y,
            );
            out.push(q);
        }
        out.push(end);
    }
    out.push(points[points.len() - 1]);
}

/// Радиус скругления для стиля.
pub(crate) fn radius_for(style: EdgeStyle, radius: f32) -> f32 {
    match style {
        EdgeStyle::Orthogonal => radius,
        EdgeStyle::Curved => f32::INFINITY,
        EdgeStyle::Straight => 0.0,
    }
}
