//! Состояние виджета: камера, выделение, кэш раскладки, позиции, кэш
//! галлей, анимации, scratch-буферы.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use egui::{Galley, Mesh, Pos2, Rect, Vec2};

use crate::camera::Camera;
use crate::events::Hint;
use crate::gesture::OwnedDrag;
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
    /// Индекс полос превышает бюджет; culling рёбер выполняется линейно.
    pub edge_index_fallback: bool,
    /// Время последней раскладки, мс.
    pub last_layout_ms: f32,
}

/// Кэш раскладки и производных структур по версии графа.
#[derive(Default)]
pub(crate) struct LayoutCache {
    /// Версия графа, для которой посчитано; `None` — ещё не считалось.
    pub version: Option<u64>,
    /// `Graph::content_version`, для которой замерены тела.
    pub content: u64,
    /// Экземпляр графа (`Graph::instance_id`) — другой граф с той же
    /// версией не должен рисоваться в старой раскладке.
    pub instance: u64,
    /// Поколение слота на момент раскладки (проверка устаревших `NodeId`).
    pub generations: Vec<u32>,
    /// Ключ конфигурации (шрифт, отступы, параметры раскладки, expanded).
    pub key: u64,
    /// Счётчик `invalidate_layout`, при котором посчитано.
    pub epoch: u64,
    /// Входы раскладки: правка, которая их не меняет, её не пересобирает.
    pub inputs: Option<Arc<crate::job::Inputs>>,
    /// Поколения рёбер на момент раскладки, по слоту.
    pub edge_generations: Vec<u32>,
    pub result: LayoutResult,
    /// Исходящие/входящие рёбра по слоту узла (слоты рёбер).
    pub out_edges: Csr,
    pub in_edges: Csr,
    /// Концы рёбер по слоту ребра; мёртвые — `(MAX, MAX)`.
    pub edge_ends: Vec<(u32, u32)>,
    /// Индекс маршрута в `result.paths` по слоту ребра (`MAX` — нет).
    pub path_of_edge: Vec<u32>,
    /// Ширины *показанных* строк тела (графовые единицы) — CSR по слоту.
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
    /// Для чего посчитано; `None` — ещё не считалось.
    pub(crate) fn stamp(&self) -> Option<crate::job::Stamp> {
        Some(crate::job::Stamp {
            instance: self.instance,
            version: self.version?,
            content: self.content,
            key: self.key,
            epoch: self.epoch,
        })
    }

    pub(crate) fn set_stamp(&mut self, s: crate::job::Stamp) {
        self.instance = s.instance;
        self.version = Some(s.version);
        self.content = s.content;
        self.key = s.key;
        self.epoch = s.epoch;
    }

    pub(crate) fn set_lines(&mut self, l: crate::job::Lines) {
        self.line_w_start = l.w_start;
        self.line_w = l.w;
        self.lines_shown = l.shown;
        self.truncated = l.truncated;
    }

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

/// Галлеи одного узла при одном размере шрифта (физические px).
pub(crate) struct CachedGalleys {
    pub generation: u32,
    pub hash: u64,
    pub title: Arc<Galley>,
    pub subtitle: Option<Arc<Galley>>,
    pub lines: Vec<Arc<Galley>>,
    /// Faux-bold-оверлей строки (`FontKind::Bold` без `font_bold`);
    /// параллельно `lines`, `None` — жирных спанов нет.
    pub lines_bold: Vec<Option<Arc<Galley>>>,
    pub footer: Option<Arc<Galley>>,
    /// Ширина самой широкой из галлей заголовка/строк/футера (точки экрана
    /// при родном размере) — проверка «влезает в узел».
    pub max_w: f32,
    pub last_used: u64,
}

/// Максимум размеров шрифта на узел в кэше: лишние (давние) вытесняются
/// при вставке — число различных размеров, а с ним и рост атласа, ограничены.
const MAX_SIZES_PER_SLOT: usize = 6;

/// Кэш галлей по `(slot, px)` с LRU-вытеснением; `px` — размер шрифта в
/// физических пикселях (квантованный, см. `render::quantize_px`).
#[derive(Default)]
pub(crate) struct GalleyCache {
    pub map: HashMap<(u32, u16), CachedGalleys, foldhash::fast::FixedState>,
    /// Размеры (px), имеющиеся у слота.
    pub sizes_of: HashMap<u32, smallvec::SmallVec<[u16; 4]>, foldhash::fast::FixedState>,
    pub frame: u64,
    pub total_lines: usize,
    /// Сколько галлей собрано в этом кадре (бюджет анимации).
    pub frame_built: usize,
    /// Что реально нарисовано у слота в последний раз: `(px, масштаб)`.
    /// Не обязательно размер с наибольшим `last_used` (откат на меньший
    /// размер, растяжение) — hit-test обязан читать именно эту запись.
    pub painted: HashMap<u32, (u16, f32), foldhash::fast::FixedState>,
}

impl GalleyCache {
    /// Отметить запись `(slot, px)` использованной, если она валидна.
    pub(crate) fn touch_valid(&mut self, slot: u32, px: u16, generation: u32, hash: u64) -> bool {
        let frame = self.frame;
        match self.map.get_mut(&(slot, px)) {
            Some(c) if c.generation == generation && c.hash == hash => {
                c.last_used = frame;
                true
            }
            _ => false,
        }
    }

    /// Валидный размер слота, ближайший к `target_px` (по отношению);
    /// `tolerance` — максимально допустимое `|px / target − 1|`.
    pub(crate) fn nearest_valid(
        &self,
        slot: u32,
        target_px: f32,
        generation: u32,
        hash: u64,
        tolerance: Option<f32>,
    ) -> Option<u16> {
        let list = self.sizes_of.get(&slot)?;
        let target = target_px.max(1e-3);
        let ratio = |px: u16| (f32::from(px) / target).ln().abs();
        let best = list
            .iter()
            .copied()
            .filter(|px| {
                self.map
                    .get(&(slot, *px))
                    .is_some_and(|c| c.generation == generation && c.hash == hash)
            })
            .min_by(|a, b| ratio(*a).total_cmp(&ratio(*b)))?;
        match tolerance {
            Some(t) if (f32::from(best) / target - 1.0).abs() > t => None,
            _ => Some(best),
        }
    }

    /// Запись слота, нарисованная в последний раз, и масштаб её рисования
    /// (для hit-test).
    pub(crate) fn painted_of(&self, slot: u32) -> Option<(&CachedGalleys, f32)> {
        let (px, scale) = *self.painted.get(&slot)?;
        Some((self.map.get(&(slot, px))?, scale))
    }

    pub(crate) fn insert(&mut self, slot: u32, px: u16, g: CachedGalleys) {
        self.total_lines += g.lines.len() + 1;
        if let Some(old) = self.map.insert((slot, px), g) {
            self.total_lines = self.total_lines.saturating_sub(old.lines.len() + 1);
            return;
        }
        let frame = self.frame;
        let list = self.sizes_of.entry(slot).or_default();
        list.push(px);
        // Размеров на узел не больше лимита: вытесняем самый давний, кроме
        // только что вставленного и использованных в этом кадре.
        while list.len() > MAX_SIZES_PER_SLOT {
            let victim = list
                .iter()
                .copied()
                .filter(|p| *p != px)
                .filter_map(|p| self.map.get(&(slot, p)).map(|c| (p, c.last_used)))
                .filter(|(_, used)| *used != frame)
                .min_by_key(|(_, used)| *used)
                .map(|(p, _)| p);
            let Some(victim) = victim else { break };
            list.retain(|p| *p != victim);
            if let Some(v) = self.map.remove(&(slot, victim)) {
                self.total_lines = self.total_lines.saturating_sub(v.lines.len() + 1);
            }
        }
    }

    /// Вытеснить старое: не использованные `max_age` кадров, и пока строк
    /// больше `max_lines` — самые давние. Записи, использованные в этом
    /// кадре, не трогаются никогда — иначе при видимом наборе больше лимита
    /// кэш перестраивался бы каждый кадр.
    pub(crate) fn evict(&mut self, max_lines: usize, max_age: u64) {
        let frame = self.frame;
        let aged = |v: &CachedGalleys| frame.saturating_sub(v.last_used) > max_age;
        let mut removed: Vec<(u32, u16)> = Vec::new();
        // Строк останется после вытеснения по возрасту.
        let mut lines = self.total_lines;
        for (k, v) in &self.map {
            if aged(v) {
                removed.push(*k);
                lines = lines.saturating_sub(v.lines.len() + 1);
            }
        }
        if lines > max_lines {
            // Кандидаты LRU — только не устаревшие (те уже в `removed`) и не
            // использованные в этом кадре: O(n log n), без
            // `removed.contains` в цикле.
            let mut all: Vec<((u32, u16), u64, usize)> = self
                .map
                .iter()
                .filter(|(_, v)| v.last_used != frame && !aged(v))
                .map(|(k, v)| (*k, v.last_used, v.lines.len() + 1))
                .collect();
            all.sort_unstable_by_key(|e| (e.1, e.0));
            for (k, _, n) in all {
                if lines <= max_lines {
                    break;
                }
                removed.push(k);
                lines = lines.saturating_sub(n);
            }
        }
        for k in removed {
            if let Some(v) = self.map.remove(&k) {
                self.total_lines = self.total_lines.saturating_sub(v.lines.len() + 1);
                if let Some(list) = self.sizes_of.get_mut(&k.0) {
                    list.retain(|b| *b != k.1);
                    if list.is_empty() {
                        self.sizes_of.remove(&k.0);
                    }
                }
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.sizes_of.clear();
        self.painted.clear();
        self.total_lines = 0;
    }
}

impl Scratch {
    /// Вытеснить галлеи подписей: не использованные `max_age` кадров, затем
    /// самые давние сверх `max`. Использованные в этом кадре не трогаются.
    pub(crate) fn evict_labels(&mut self, frame: u64, max: usize, max_age: u64) {
        self.label_galleys
            .retain(|_, (_, used)| frame.saturating_sub(*used) <= max_age);
        if self.label_galleys.len() > max {
            let mut all: Vec<((u32, u16), u64)> = self
                .label_galleys
                .iter()
                .filter(|(_, (_, used))| *used != frame)
                .map(|(k, (_, used))| (*k, *used))
                .collect();
            all.sort_unstable_by_key(|e| (e.1, e.0));
            let excess = self.label_galleys.len() - max;
            for (k, _) in all.into_iter().take(excess) {
                self.label_galleys.remove(&k);
            }
        }
    }
}

/// Анимация перестроения раскладки.
pub(crate) struct LayoutAnim {
    /// Откуда едут узлы (по слоту; `Rect::NOTHING` — новый узел).
    pub from: Vec<Rect>,
    pub t: f32,
    pub dur: f32,
}

/// Переопределённый маршрут ребра после перетаскивания узла.
#[derive(Clone)]
pub(crate) struct PathOverride {
    pub points: Vec<Pos2>,
    pub arrow: (Pos2, Vec2),
    /// Место подписи: едет вместе с ребром.
    pub label_at: Pos2,
    pub bbox: Rect,
}

/// Scratch-буферы кадра (без аллокаций в стабильном состоянии).
#[derive(Default)]
pub(crate) struct Scratch {
    pub visible_nodes: Vec<u32>,
    pub visible_edges: Vec<u32>,
    /// Штамп кадра по маршруту — дедупликация при обходе полос.
    pub edge_stamp: Vec<u64>,
    /// Номер прохода отбора рёбер — значение для `edge_stamp`.
    pub edge_pass: u64,
    pub pts: Vec<Pos2>,
    pub related_nodes: Vec<bool>,
    pub related_edges: Vec<bool>,
    /// Что помечено в этом кадре (снимаем только их — без O(N+E) resize).
    pub marked_nodes: Vec<u32>,
    pub marked_edges: Vec<u32>,
    /// Стрелки рёбер одним mesh на проход.
    pub arrows_mesh: Arc<Mesh>,
    /// Галлеи подписей рёбер по `(слот ребра, px)` и кадр последнего
    /// использования (LRU).
    pub label_galleys: HashMap<(u32, u16), (Arc<Galley>, u64), foldhash::fast::FixedState>,
    /// Растянутые копии галлей `(указатель, биты масштаба)` → `(оригинал,
    /// копия)`: `TextShape::transform` глубоко копирует галлею, поэтому
    /// масштабированный вариант строится один раз, а не каждый кадр.
    pub scaled: crate::render::ScaledCache,
    pub fmt: String,
    pub minimap_mesh: Arc<Mesh>,
    /// Ключ последней сборки mesh миникарты: `(rect миникарты, bounds)`.
    /// Место, границы графа и отпечаток цветов, с которыми собран mesh.
    pub minimap_key: Option<(Rect, Rect, u64)>,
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
    /// Копирование выделения, запрошенное из кода: исполняется на ближайшем кадре.
    pub(crate) pending_copy: bool,
    pub(crate) pending_focus: Option<NodeId>,
    /// Растёт с каждым `invalidate_layout`.
    pub(crate) layout_epoch: u64,
    /// Раскладка крупного графа, считающаяся в рабочем потоке.
    pub(crate) job: Option<crate::job::Job>,
    /// Для какого состояния графа обновлены строки тел и убраны удалённые узлы,
    /// пока считается новая раскладка.
    pub(crate) pruned_for: Option<crate::job::Stamp>,
    pub(crate) last_canvas: Rect,
    pub(crate) last_time: Option<f64>,
    pub(crate) drag: Option<OwnedDrag>,
    pub(crate) marquee: Option<Rect>,
    /// Задержка подсказки: ключ — (узел, строка).
    pub(crate) hover_track: egui_hint::HoverDelay<(NodeId, Option<usize>)>,
    pub(crate) hint_for: Option<(u64, u64, u64, NodeId, Option<usize>)>,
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
    /// На прошлом кадре что-то двигалось. Анимация, начатая после покоя, не
    /// должна съесть время простоя первым же шагом.
    pub(crate) was_animating: bool,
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
                sizes_of: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(7)),
                frame: 0,
                total_lines: 0,
                frame_built: 0,
                painted: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(9)),
            },
            anim: None,
            expanded: BTreeSet::new(),
            expanded_gen: 0,
            pending_fit: false,
            pending_copy: false,
            pending_focus: None,
            layout_epoch: 0,
            job: None,
            pruned_for: None,
            last_canvas: Rect::NOTHING,
            last_time: None,
            drag: None,
            marquee: None,
            hover_track: egui_hint::HoverDelay::new(),
            hint_for: None,
            hint_buf: Hint::default(),
            stats: GraphStats::default(),
            scratch: Scratch::default(),
            camera_dirty: false,
            had_layout: false,
            reroute_cfg: crate::render::edges::RerouteCfg::default(),
            nodes_moved: false,
            was_animating: false,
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
        // Слоты нового графа те же: чужая пульсация перешла бы на его рёбра.
        self.clear_edge_pulses();
        self.drag = None;
        self.marquee = None;
        self.had_layout = false;
        self.pending_fit = false;
        self.pending_copy = false;
        self.pending_focus = None;
        self.galleys.clear();
        self.scratch.label_galleys.clear();
        self.scratch.scaled.clear();
        self.nodes_moved = false;
        self.job = None;
        self.layout_epoch += 1;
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
    /// перераскладки в `Layered` (правка цвета или текста без изменения
    /// размеров её не вызывает).
    pub fn set_position(&mut self, id: NodeId, pos: Pos2) {
        if !pos.is_finite() || !self.layout.is_live(id) {
            return;
        }
        if let Some(r) = self.rects.get_mut(id.slot() as usize)
            && *r != Rect::NOTHING
            && r.min != pos
        {
            *r = Rect::from_min_size(pos, r.size());
            self.layout.minimap_dirty = true;
            self.nodes_moved = true;
            self.reroute_incident(id.slot());
            self.refresh_bounds();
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
        self.layout_epoch += 1;
        self.invalidate_hints();
    }

    /// Обновить подсказку после изменения внешних данных `GraphView`.
    /// Модель Graph инвалидирует её автоматически по instance и ревизиям.
    pub fn invalidate_hints(&mut self) {
        self.hint_for = None;
    }

    /// Только после записи геометрии: никакого полного прохода в idle.
    pub(crate) fn refresh_bounds(&mut self) {
        let mut bounds = Rect::NOTHING;
        for &slot in &self.layout.result.order {
            if let Some(&rect) = self.rects.get(slot as usize)
                && rect != Rect::NOTHING
                && rect.is_finite()
            {
                bounds = bounds.union(rect);
            }
        }
        for path in &self.layout.result.paths {
            let rect = self
                .path_overrides
                .get(&path.edge)
                .map_or(path.bbox, |p| p.bbox);
            if rect != Rect::NOTHING && rect.is_finite() {
                bounds = bounds.union(rect);
            }
        }
        self.layout.result.bounds = bounds;
        self.layout.minimap_dirty = true;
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

    /// Новая раскладка считается в рабочем потоке
    /// ([`crate::GraphConfig::background_layout`]). Пока `true`, виден прежний
    /// граф без удалённого, а [`Self::position`] новых узлов — `None`. Готовая
    /// раскладка сама вызовет кадр с `GraphEvents::layout_rebuilt`.
    #[must_use]
    pub fn is_layout_pending(&self) -> bool {
        self.job.is_some()
    }

    /// Границы раскладки (графовые координаты).
    #[must_use]
    pub fn layout_bounds(&self) -> Option<Rect> {
        let b = self.layout.result.bounds;
        (b != Rect::NOTHING && b.is_finite()).then_some(b)
    }

    /// Раскладка последнего кадра упрощена бюджетом dummy-узлов (grid /
    /// прямые маршруты вместо Layered). Живёт, пока не пересчитана раскладка:
    /// в отличие от одноразового `GraphEvents::layout_budget_exceeded`
    /// остаётся `true` на всех кадрах до следующей перераскладки. До первой
    /// раскладки — `false`.
    #[must_use]
    pub fn layout_budget_fallback(&self) -> bool {
        self.layout.result.budget_fallback
    }

    /// Скопировать выделенные узлы в буфер обмена на ближайшем кадре — тем
    /// же путём и под тем же бюджетом, что Ctrl+C (формат узла, порядок
    /// раскладки, `GraphCopyLimits`). Отказ по бюджету приходит как
    /// `GraphEvents::copy_rejected`. Работает без фокуса виджета и не
    /// зависит от `InputConfig::copy_to_clipboard`. Вызов обычно идёт из
    /// клика по меню (кадр перерисуется сам); из фонового кода — вместе с
    /// `ctx.request_repaint()`. Текст без записи в буфер даёт [`crate::copy_text`].
    pub fn request_copy(&mut self) {
        self.pending_copy = true;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn galley() -> Arc<Galley> {
        let ctx = egui::Context::default();
        let mut g = None;
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            g = Some(ui.painter().layout_no_wrap(
                "x".to_owned(),
                egui::FontId::monospace(12.0),
                egui::Color32::WHITE,
            ));
        });
        out.drop_without_applying_deltas();
        g.expect("галлея")
    }

    fn entry(g: &Arc<Galley>, lines: usize, last_used: u64) -> CachedGalleys {
        CachedGalleys {
            generation: 1,
            hash: 0,
            title: g.clone(),
            subtitle: None,
            lines: vec![g.clone(); lines],
            lines_bold: vec![None; lines],
            footer: None,
            max_w: 0.0,
            last_used,
        }
    }

    fn cache() -> GalleyCache {
        GalleyCache {
            map: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(5)),
            sizes_of: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(7)),
            frame: 0,
            total_lines: 0,
            frame_built: 0,
            painted: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(9)),
        }
    }

    /// M1: hit-test читает нарисованную запись, а не «последнюю по кадру»:
    /// при равном `last_used` (откат 13 → 12) выбор не должен зависеть от
    /// порядка.
    #[test]
    fn painted_record_wins_over_last_used_ties() {
        let g = galley();
        let mut c = cache();
        c.frame = 5;
        c.insert(0, 12, entry(&g, 1, 5));
        c.insert(0, 13, entry(&g, 2, 5));
        assert!(c.painted_of(0).is_none());
        c.painted.insert(0, (12, 1.0));
        let (e, s) = c.painted_of(0).expect("запись");
        assert_eq!((e.lines.len(), s), (1, 1.0));
        c.painted.insert(0, (13, 1.04));
        let (e, s) = c.painted_of(0).expect("запись");
        assert_eq!((e.lines.len(), s), (2, 1.04));
    }

    /// m5: подписи вытесняются по возрасту и LRU без полного сброса.
    #[test]
    fn labels_evict_lru_without_full_clear() {
        let g = galley();
        let mut s = Scratch::default();
        for i in 0..10u32 {
            s.label_galleys.insert((i, 9), (g.clone(), u64::from(i)));
        }
        s.evict_labels(10, 6, 180);
        assert_eq!(s.label_galleys.len(), 6);
        assert!(s.label_galleys.contains_key(&(9, 9)), "свежие остаются");
        assert!(!s.label_galleys.contains_key(&(0, 9)), "давние уходят");
        s.evict_labels(1000, 6, 180);
        assert!(s.label_galleys.is_empty(), "по возрасту");
    }

    #[test]
    fn evict_counts_aged_once_and_trims_lru_to_limit() {
        let g = galley();
        let mut c = cache();
        c.frame = 1000;
        // Устаревшая (9 строк + заголовок = 10), две LRU по 10 и текущая.
        c.insert(0, 16, entry(&g, 9, 1));
        c.insert(1, 16, entry(&g, 9, 900));
        c.insert(2, 16, entry(&g, 9, 950));
        c.insert(3, 16, entry(&g, 9, 1000));
        assert_eq!(c.total_lines, 40);
        // Лимит 20: устаревшая уходит по возрасту (−10 → 30), затем
        // самая давняя из свежих (−10 → 20) — и всё, не больше.
        c.evict(20, 180);
        assert_eq!(c.total_lines, 20);
        assert!(!c.map.contains_key(&(0, 16)), "устаревшая вытеснена");
        assert!(!c.map.contains_key(&(1, 16)), "LRU вытеснена");
        assert!(c.map.contains_key(&(2, 16)), "лишнего не вытеснено");
        assert!(c.map.contains_key(&(3, 16)));
        assert!(!c.sizes_of.contains_key(&0));
        // Использованное в кадре не трогается даже сверх лимита.
        c.evict(0, 180);
        assert!(c.map.contains_key(&(3, 16)));
        assert_eq!(c.total_lines, 10);
    }
}
