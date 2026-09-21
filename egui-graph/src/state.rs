//! Состояние виджета: камера, выделение, кэш раскладки, позиции, кэш
//! галлей, анимации, scratch-буферы.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use egui::{Galley, Mesh, Pos2, Rect, Vec2};

use crate::camera::Camera;
use crate::events::Hint;
use crate::ids::NodeId;
use crate::layout::{Csr, LayoutResult};

/// Счётчики для отладки/демо.
#[derive(Clone, Debug, Default)]
pub struct GraphStats {
    /// Сколько раз пересчитана раскладка.
    pub layouts: u64,
    /// Сколько галлей построено (строк текста).
    pub galleys_built: u64,
    pub nodes_visible: usize,
    pub edges_visible: usize,
    /// Время последней раскладки, мс.
    pub last_layout_ms: f32,
}

/// Кэш раскладки и производных структур по версии графа.
#[derive(Default)]
pub(crate) struct LayoutCache {
    /// Версия графа, для которой посчитано; `None` — ещё не считалось.
    pub version: Option<u64>,
    /// Экземпляр графа (`Graph::instance_id`) — другой граф с той же
    /// версией не должен рисоваться в старой раскладке.
    pub instance: u64,
    /// Поколение слота на момент раскладки (проверка устаревших `NodeId`).
    pub generations: Vec<u32>,
    /// Ключ конфигурации (шрифт, отступы, параметры раскладки, expanded).
    pub key: u64,
    pub result: LayoutResult,
    /// Исходящие/входящие рёбра по слоту узла (слоты рёбер).
    pub out_edges: Csr,
    pub in_edges: Csr,
    /// Концы рёбер по слоту ребра; мёртвые — `(MAX, MAX)`.
    pub edge_ends: Vec<(u32, u32)>,
    /// Индекс маршрута в `result.paths` по слоту ребра (`MAX` — нет).
    pub path_of_edge: Vec<u32>,
    /// Ширины строк тела (графовые единицы) — CSR по слоту.
    pub line_w_start: Vec<u32>,
    pub line_w: Vec<f32>,
    /// Сколько строк показано у узла (лимит `max_body_lines`).
    pub lines_shown: Vec<u32>,
    /// Узел обрезан (есть футер «… +N»).
    pub truncated: Vec<bool>,
    /// Флаг «миникарта пересобрать».
    pub minimap_dirty: bool,
    /// Индекс маршрутов рёбер по полосам главной оси (culling O(видимых)).
    pub edge_bands: Csr,
    pub band_origin: f32,
    pub band_size: f32,
}

impl LayoutCache {
    /// Живой ли `id` в этой раскладке (слот и поколение совпадают).
    pub(crate) fn is_live(&self, id: NodeId) -> bool {
        self.generations.get(id.slot() as usize) == Some(&id.generation())
    }

    pub(crate) fn line_widths(&self, slot: u32) -> &[f32] {
        let s = slot as usize;
        if s + 1 >= self.line_w_start.len() {
            return &[];
        }
        &self.line_w[self.line_w_start[s] as usize..self.line_w_start[s + 1] as usize]
    }
}

/// Галлеи одного узла при одном bucket.
pub(crate) struct CachedGalleys {
    pub generation: u32,
    pub hash: u64,
    pub title: Arc<Galley>,
    pub subtitle: Option<Arc<Galley>>,
    pub lines: Vec<Arc<Galley>>,
    pub footer: Option<Arc<Galley>>,
    pub last_used: u64,
}

/// Кэш галлей по `(slot, bucket)` с LRU-вытеснением.
#[derive(Default)]
pub(crate) struct GalleyCache {
    pub map: HashMap<(u32, u16), CachedGalleys, foldhash::fast::FixedState>,
    /// Bucket'ы, имеющиеся у слота (для «ближайшего» во время анимации).
    pub buckets_of: HashMap<u32, smallvec::SmallVec<[u16; 4]>, foldhash::fast::FixedState>,
    pub frame: u64,
    pub total_lines: usize,
}

impl GalleyCache {
    /// Ближайший имеющийся bucket у слота.
    pub(crate) fn nearest_bucket(&self, slot: u32, want: u16) -> Option<u16> {
        let list = self.buckets_of.get(&slot)?;
        list.iter()
            .copied()
            .min_by_key(|b| (i32::from(*b) - i32::from(want)).unsigned_abs())
    }

    pub(crate) fn insert(&mut self, slot: u32, bucket: u16, g: CachedGalleys) {
        self.total_lines += g.lines.len() + 1;
        if let Some(old) = self.map.insert((slot, bucket), g) {
            self.total_lines = self.total_lines.saturating_sub(old.lines.len() + 1);
        } else {
            let list = self.buckets_of.entry(slot).or_default();
            if !list.contains(&bucket) {
                list.push(bucket);
            }
        }
    }

    /// Вытеснить старое: не использованные `max_age` кадров, и пока строк
    /// больше `max_lines` — самые давние. Записи, использованные в этом
    /// кадре, не трогаются никогда — иначе при видимом наборе больше лимита
    /// кэш перестраивался бы каждый кадр.
    pub(crate) fn evict(&mut self, max_lines: usize, max_age: u64) {
        let frame = self.frame;
        let mut removed: Vec<(u32, u16)> = Vec::new();
        for (k, v) in &self.map {
            if frame.saturating_sub(v.last_used) > max_age {
                removed.push(*k);
            }
        }
        if self.total_lines > max_lines {
            let mut all: Vec<((u32, u16), u64, usize)> = self
                .map
                .iter()
                .filter(|(_, v)| v.last_used != frame)
                .map(|(k, v)| (*k, v.last_used, v.lines.len() + 1))
                .collect();
            all.sort_by_key(|e| e.1);
            let mut lines = self.total_lines;
            for (k, _, n) in all {
                if lines <= max_lines {
                    break;
                }
                if !removed.contains(&k) {
                    removed.push(k);
                    lines -= n;
                }
            }
        }
        for k in removed {
            if let Some(v) = self.map.remove(&k) {
                self.total_lines = self.total_lines.saturating_sub(v.lines.len() + 1);
                if let Some(list) = self.buckets_of.get_mut(&k.0) {
                    list.retain(|b| *b != k.1);
                    if list.is_empty() {
                        self.buckets_of.remove(&k.0);
                    }
                }
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.buckets_of.clear();
        self.total_lines = 0;
    }
}

/// Анимация перестроения раскладки.
pub(crate) struct LayoutAnim {
    /// Откуда едут узлы (по слоту; `Rect::NOTHING` — новый узел).
    pub from: Vec<Rect>,
    pub t: f32,
    pub dur: f32,
}

/// Текущее перетаскивание.
pub(crate) enum Drag {
    /// Перетаскивание узлов: первичный и стартовые позиции всех выбранных.
    Node {
        start: Vec<(NodeId, Pos2)>,
        moved: bool,
        /// Накопленная экранная дельта.
        accum: Vec2,
    },
    Pan,
    /// Перетаскивание по миникарте — центрирование до отпускания.
    Minimap,
    Marquee {
        start: Pos2,
        add: bool,
    },
}

/// Переопределённый маршрут ребра после перетаскивания узла.
pub(crate) struct PathOverride {
    pub points: Vec<Pos2>,
    pub arrow: (Pos2, Vec2),
    pub bbox: Rect,
}

/// Scratch-буферы кадра (без аллокаций в стабильном состоянии).
#[derive(Default)]
pub(crate) struct Scratch {
    pub visible_nodes: Vec<u32>,
    pub visible_edges: Vec<u32>,
    /// Штамп кадра по маршруту — дедупликация при обходе полос.
    pub edge_stamp: Vec<u64>,
    pub pts: Vec<Pos2>,
    pub related_nodes: Vec<bool>,
    pub related_edges: Vec<bool>,
    /// Что помечено в этом кадре (снимаем только их — без O(N+E) resize).
    pub marked_nodes: Vec<u32>,
    pub marked_edges: Vec<u32>,
    /// Стрелки рёбер одним mesh на проход.
    pub arrows_mesh: Arc<Mesh>,
    /// Галлеи подписей рёбер по `(слот ребра, bucket)`.
    pub label_galleys: HashMap<(u32, u16), Arc<Galley>, foldhash::fast::FixedState>,
    pub fmt: String,
    pub minimap_mesh: Arc<Mesh>,
    /// Ключ последней сборки mesh миникарты: `(rect миникарты, bounds)`.
    pub minimap_key: Option<(Rect, Rect)>,
    pub grid_mesh: Arc<Mesh>,
    pub copy: String,
}

/// Состояние виджета между кадрами.
pub struct GraphState {
    pub(crate) camera: Camera,
    pub(crate) selection: BTreeSet<NodeId>,
    pub(crate) anchor: Option<NodeId>,
    pub(crate) hovered: Option<NodeId>,
    pub(crate) hovered_line: Option<(NodeId, usize)>,
    pub(crate) active_key: u32,
    pub(crate) layout: LayoutCache,
    /// Текущие прямоугольники узлов (после перетаскиваний), по слоту.
    pub(crate) rects: Vec<Rect>,
    /// Маршруты рёбер, перерисованные после перетаскивания (по слоту ребра).
    pub(crate) path_overrides: HashMap<u32, PathOverride, foldhash::fast::FixedState>,
    pub(crate) galleys: GalleyCache,
    pub(crate) anim: Option<LayoutAnim>,
    pub(crate) expanded: BTreeSet<NodeId>,
    pub(crate) expanded_gen: u64,
    pub(crate) pending_fit: bool,
    pub(crate) pending_focus: Option<NodeId>,
    pub(crate) invalidated: bool,
    pub(crate) last_canvas: Rect,
    pub(crate) last_time: Option<f64>,
    pub(crate) drag: Option<Drag>,
    pub(crate) marquee: Option<Rect>,
    pub(crate) hover_track: Option<(NodeId, Option<usize>, f64)>,
    pub(crate) hint_for: Option<(NodeId, Option<usize>)>,
    pub(crate) hint_buf: Hint,
    pub(crate) stats: GraphStats,
    pub(crate) scratch: Scratch,
    /// Камера двигалась в этом кадре (для `viewport_changed`).
    pub(crate) camera_dirty: bool,
    /// Была ли уже первая раскладка (для авто-fit).
    pub(crate) had_layout: bool,
    /// Параметры для перемаршрутизации после перетаскивания.
    pub(crate) reroute_cfg: crate::render::edges::RerouteCfg,
    /// Узлы двигали после раскладки — полосы слоёв недостоверны, culling
    /// линейный до следующей перераскладки.
    pub(crate) nodes_moved: bool,
    /// Отпечаток атласа глифов прошлого кадра (сброс галлей при пересоздании).
    pub(crate) atlas_fp: u64,
    /// Скорость последнего pan-жеста (px/с) для инерции.
    pub(crate) pan_velocity: Vec2,
    /// Рёбра, помеченные для пульсации, — по слоту `EdgeId`. Слоты, а не
    /// `EdgeId`, потому что при удалении/переиспользовании ребра пульс
    /// должен уйти — а слот у нового ребра совпадёт, поколение — нет.
    /// Мёртвые слоты чистятся в `sweep_edge_pulses`.
    pub(crate) edge_pulses: HashSet<u32, foldhash::fast::FixedState>,
    /// Поколения рёбер, для которых включена пульсация, — параллельно
    /// `edge_pulses`. Пульсация сохраняется, пока ребро живо; если слот
    /// пересоздан для нового ребра, флаг снимается.
    pub(crate) edge_pulse_gen: HashMap<u32, u32, foldhash::fast::FixedState>,
}

impl std::fmt::Debug for GraphState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphState")
            .field("camera", &self.camera)
            .field("selection", &self.selection)
            .field("anchor", &self.anchor)
            .field("hovered", &self.hovered)
            .field("layout_version", &self.layout.version)
            .field("nodes", &self.rects.len())
            .field("galleys", &self.galleys.map.len())
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl Default for GraphState {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            camera: Camera::new(),
            selection: BTreeSet::new(),
            anchor: None,
            hovered: None,
            hovered_line: None,
            active_key: 0,
            layout: LayoutCache::default(),
            rects: Vec::new(),
            path_overrides: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(3)),
            galleys: GalleyCache {
                map: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(5)),
                buckets_of: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(7)),
                frame: 0,
                total_lines: 0,
            },
            anim: None,
            expanded: BTreeSet::new(),
            expanded_gen: 0,
            pending_fit: false,
            pending_focus: None,
            invalidated: false,
            last_canvas: Rect::NOTHING,
            last_time: None,
            drag: None,
            marquee: None,
            hover_track: None,
            hint_for: None,
            hint_buf: Hint::default(),
            stats: GraphStats::default(),
            scratch: Scratch::default(),
            camera_dirty: false,
            had_layout: false,
            reroute_cfg: crate::render::edges::RerouteCfg::default(),
            nodes_moved: false,
            atlas_fp: 0,
            pan_velocity: Vec2::ZERO,
            edge_pulses: HashSet::with_hasher(foldhash::fast::FixedState::with_seed(11)),
            edge_pulse_gen: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(13)),
        }
    }

    // ── Камера ──────────────────────────────────────────────────────────

    #[must_use]
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    /// Изменяемый доступ к камере. Считается действием пользователя:
    /// авто-fit при следующей смене графа не сработает (`fit_all()` — явно).
    pub fn camera_mut(&mut self) -> &mut Camera {
        self.camera_dirty = true;
        self.camera.touched = true;
        &mut self.camera
    }

    /// Вписать весь граф на ближайшем кадре (анимированно).
    pub fn fit_all(&mut self) {
        self.pending_fit = true;
    }

    /// Центрировать узел на ближайшем кадре (анимированно) и выбрать его.
    pub fn focus_node(&mut self, id: NodeId) {
        self.pending_focus = Some(id);
    }

    /// Сбросить камеру/выделение/анимации (новый граф).
    pub fn reset(&mut self) {
        self.camera = Camera::new();
        self.selection.clear();
        self.anchor = None;
        self.hovered = None;
        self.hovered_line = None;
        self.active_key = 0;
        self.anim = None;
        self.expanded.clear();
        self.path_overrides.clear();
        self.drag = None;
        self.marquee = None;
        self.had_layout = false;
        self.pending_fit = false;
        self.pending_focus = None;
        self.galleys.clear();
        self.scratch.label_galleys.clear();
        self.nodes_moved = false;
        self.invalidated = true;
    }

    /// Экранная точка → графовая (по последнему кадру).
    #[must_use]
    pub fn screen_to_graph(&self, p: Pos2) -> Pos2 {
        self.camera.to_graph(self.last_canvas, p)
    }

    /// Графовая точка → экранная (по последнему кадру).
    #[must_use]
    pub fn graph_to_screen(&self, p: Pos2) -> Pos2 {
        self.camera.to_screen(self.last_canvas, p)
    }

    // ── Выделение ───────────────────────────────────────────────────────

    /// Добавить к выделению.
    pub fn select(&mut self, id: NodeId) {
        self.selection.insert(id);
        self.anchor = Some(id);
    }

    /// Выделить только этот узел.
    pub fn select_only(&mut self, id: NodeId) {
        self.selection.clear();
        self.selection.insert(id);
        self.anchor = Some(id);
    }

    pub fn toggle(&mut self, id: NodeId) {
        if !self.selection.remove(&id) {
            self.selection.insert(id);
            self.anchor = Some(id);
        } else if self.anchor == Some(id) {
            self.anchor = self.selection.iter().next_back().copied();
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
    }

    pub fn selected(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.selection.iter().copied()
    }

    #[must_use]
    pub fn is_selected(&self, id: NodeId) -> bool {
        self.selection.contains(&id)
    }

    #[must_use]
    pub fn selection_len(&self) -> usize {
        self.selection.len()
    }

    /// Узел-якорь (последний выбранный) — цель Enter/Tab.
    #[must_use]
    pub fn anchor(&self) -> Option<NodeId> {
        self.anchor
    }

    #[must_use]
    pub fn hovered(&self) -> Option<NodeId> {
        self.hovered
    }

    // ── Позиции / раскладка ─────────────────────────────────────────────

    /// Прямоугольник узла в графовых координатах (текущий, после
    /// перетаскиваний).
    #[must_use]
    pub fn position(&self, id: NodeId) -> Option<Rect> {
        if !self.layout.is_live(id) {
            return None;
        }
        let r = *self.rects.get(id.slot() as usize)?;
        (r != Rect::NOTHING).then_some(r)
    }

    /// Переместить узел (левый-верхний угол). Действует до следующей
    /// перераскладки в `Layered`.
    pub fn set_position(&mut self, id: NodeId, pos: Pos2) {
        if !self.layout.is_live(id) {
            return;
        }
        if let Some(r) = self.rects.get_mut(id.slot() as usize)
            && *r != Rect::NOTHING
        {
            *r = Rect::from_min_size(pos, r.size());
            self.layout.minimap_dirty = true;
            self.nodes_moved = true;
            self.reroute_incident(id.slot());
        }
    }

    /// Раскрыть/свернуть тело узла сверх `max_body_lines`.
    pub fn expand(&mut self, id: NodeId, expanded: bool) {
        let changed = if expanded {
            self.expanded.insert(id)
        } else {
            self.expanded.remove(&id)
        };
        if changed {
            self.expanded_gen += 1;
        }
    }

    #[must_use]
    pub fn is_expanded(&self, id: NodeId) -> bool {
        self.expanded.contains(&id)
    }

    /// Принудительно пересчитать раскладку на ближайшем кадре.
    pub fn invalidate_layout(&mut self) {
        self.invalidated = true;
    }

    // ── Пульсация рёбер ─────────────────────────────────────────────────

    /// Включить/выключить пульсацию для конкретного ребра.
    ///
    /// Требует `GraphConfig::pulse: Some(..)` — без неё вызов сохраняется,
    /// но ничего не рисуется. При удалении ребра или переиспользовании
    /// его слота новым ребром пульсация автоматически снимается (см.
    /// [`Self::edge_pulse_count`] и очистку в `paint`).
    pub fn set_edge_pulse(&mut self, id: crate::ids::EdgeId, on: bool) {
        if on {
            self.edge_pulses.insert(id.slot());
            self.edge_pulse_gen.insert(id.slot(), id.generation());
        } else {
            self.edge_pulses.remove(&id.slot());
            self.edge_pulse_gen.remove(&id.slot());
        }
    }

    /// Установлена ли пульсация у ребра прямо сейчас (живое ребро с
    /// совпадающим поколением).
    #[must_use]
    pub fn is_edge_pulsed(&self, id: crate::ids::EdgeId) -> bool {
        self.edge_pulse_gen.get(&id.slot()) == Some(&id.generation())
            && self.edge_pulses.contains(&id.slot())
    }

    /// Убрать пульсацию со всех рёбер.
    pub fn clear_edge_pulses(&mut self) {
        self.edge_pulses.clear();
        self.edge_pulse_gen.clear();
    }

    /// Сколько рёбер помечено к пульсации (живых и нет; для тестов и UI).
    #[must_use]
    pub fn edge_pulse_count(&self) -> usize {
        self.edge_pulses.len()
    }

    /// Убрать помеченные пульсации у мёртвых слотов и слотов, чьё
    /// поколение уехало вперёд (ребро удалено и слот пересоздан). Вызвано
    /// виджетом каждый кадр перед рендером — линейно по числу помеченных,
    /// что заведомо на порядок меньше числа рёбер графа.
    pub(crate) fn sweep_edge_pulses<N>(&mut self, graph: &crate::graph::Graph<N>) {
        if self.edge_pulses.is_empty() {
            return;
        }
        let alive_gen =
            |slot: u32| -> Option<u32> { graph.edge_id_of_slot(slot).map(|id| id.generation()) };
        self.edge_pulses.retain(|&slot| match alive_gen(slot) {
            Some(g) => self.edge_pulse_gen.get(&slot) == Some(&g),
            None => false,
        });
        self.edge_pulse_gen
            .retain(|slot, _| self.edge_pulses.contains(slot));
    }

    /// Границы раскладки (графовые координаты).
    #[must_use]
    pub fn layout_bounds(&self) -> Option<Rect> {
        let b = self.layout.result.bounds;
        (b != Rect::NOTHING && b.is_finite()).then_some(b)
    }

    /// Слоты узлов в порядке раскладки (слой за слоем).
    #[must_use]
    pub fn layout_order(&self) -> &[u32] {
        &self.layout.result.order
    }

    #[must_use]
    pub fn stats(&self) -> &GraphStats {
        &self.stats
    }

    /// Прямоугольник холста последнего кадра.
    #[must_use]
    pub fn canvas(&self) -> Rect {
        self.last_canvas
    }

    /// Прямоугольник узла с учётом анимации перестроения.
    pub(crate) fn drawn_rect(&self, slot: u32) -> Rect {
        let r = self
            .rects
            .get(slot as usize)
            .copied()
            .unwrap_or(Rect::NOTHING);
        if let Some(a) = &self.anim
            && let Some(from) = a.from.get(slot as usize)
            && *from != Rect::NOTHING
            && r != Rect::NOTHING
        {
            let e = crate::camera::ease_out_cubic(a.t);
            return Rect::from_min_size(from.min + (r.min - from.min) * e, r.size());
        }
        r
    }

    /// Пересчитать маршруты рёбер узла после его перемещения (простой
    /// ортогональный маршрут без дорожек).
    pub(crate) fn reroute_incident(&mut self, slot: u32) {
        let lc = &self.layout;
        if (slot as usize) >= lc.out_edges.start.len().saturating_sub(1) {
            return;
        }
        let mut edges: smallvec::SmallVec<[u32; 16]> = smallvec::SmallVec::new();
        edges.extend_from_slice(lc.out_edges.of(slot));
        edges.extend_from_slice(lc.in_edges.of(slot));
        for e in edges {
            let (a, b) = lc.edge_ends[e as usize];
            if a == u32::MAX {
                continue;
            }
            let ra = self.rects[a as usize];
            let rb = self.rects[b as usize];
            let ov = crate::render::edges::simple_route(ra, rb, a == b, &self.reroute_cfg);
            self.path_overrides.insert(e, ov);
        }
    }
}
