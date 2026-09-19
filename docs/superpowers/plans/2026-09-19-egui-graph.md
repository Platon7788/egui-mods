# egui-graph Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Крейт `egui-graph` — универсальный движок графов (CFG сейчас, редактор потоков потом): Sugiyama-раскладка с ортогональным роутингом, камера с плавным zoom, выделение/перетаскивание, миникарта, LOD/кэш галлей, анимации, экспорт DOT/SVG.

**Architecture:** Данные у потребителя (`Graph<N>`), состояние у виджета (`GraphState`), события наружу (`GraphEvents`). Чистый модуль `layout/` (без egui) → `LayoutResult`; виджет измеряет узлы, кэширует раскладку по `graph.version()`, рисует O(видимых), кэширует галлеи по (slot, zoom-bucket).

**Tech Stack:** Rust 1.98 / edition 2024, egui/epaint/emath 0.36.2, smol_str, smallvec, foldhash, egui-mods-core; dev: eframe.

**Spec:** `docs/superpowers/specs/2026-09-19-egui-graph-design.md`

## Global Constraints

- `unsafe_code = deny`, `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` — зелёные перед каждым коммитом.
- Никаких egui-сигнатур по памяти — `grep -n "pub fn <name>"` в `~/.cargo/registry/src/index.crates.io-*/{egui,epaint,emath}-0.36.2/`.
- Комментарии/доки на русском; коммиты `feat(graph): …` + `Co-Authored-By: Claude Opus 5 <noreply@anthropic.com>` (сообщение через `git commit -F <file>`).
- Headless-тесты: `Context::run_ui`, забрать `shapes`, `drop_without_applying_deltas()`, потом `assert!`.
- Детерминизм раскладки: никаких `HashMap`-итераций; массивы по slot.
- Ноль аллокаций за кадр в стабильном состоянии (scratch-буферы в `GraphState`); допускается `Vec<Pos2>` на видимое ребро для `Shape::Path`.
- Каждый крейт — `README.md`, `CHANGELOG.md`, `examples/demo.rs`.

---

### Task 1: Каркас крейта, идентификаторы, граф, тело

**Files:**
- Create: `egui-graph/Cargo.toml`, `egui-graph/src/lib.rs`, `egui-graph/src/ids.rs`, `egui-graph/src/graph.rs`, `egui-graph/src/body.rs`, `egui-graph/README.md`, `egui-graph/CHANGELOG.md`
- Modify: `Cargo.toml` (workspace members += `"egui-graph"`)

**Interfaces:**
- Produces: `NodeId { slot: u32, gen: u32 }` (+ `slot()`), `EdgeId(u32)`, `Slab<T>` (`insert/remove/get/get_mut/iter/len/contains/clear`), `Graph<N>` (см. спека §2.1), `Node<N>`, `NodeKind`, `Edge`, `EdgeKind`, `NodeBuilder<'_, N>`, `Body`, `Span { bytes: (u32,u32), chars: (u32,u32), color, font: FontKind, key: u32 }`, `LineMeta { spans: (u32,u32), data: u64, dim: bool }`, `LineBuilder<'_>` (`span/mono/ui/bold/key/dim`), `LineRef<'_> { text: &str, spans: &[Span], data, dim }`, `Body::plain_text(&self, out: &mut String)`, `Body::hash()`.

- [ ] **Step 1: Cargo.toml + lib.rs** — зависимости `egui, epaint, emath, egui-mods-core, smol_str, smallvec, foldhash`; `[features] default=[]; listing=["dep:egui-listing"]`; dev-dep `eframe` (как у egui-listing); `[[example]] name="graph-demo" path="examples/demo.rs"`; `[lints] workspace = true`.
- [ ] **Step 2: ids.rs** — `Slab<T>`: `Vec<Entry<T> { gen: u32, value: Option<T> }>` + `free: Vec<u32>`; `NodeId::slot()`, `Display` = `n{slot}`; unit-тесты: insert/remove/reuse slot повышает gen, stale id → `None`.
- [ ] **Step 3: body.rs** — арена `text: String`; `Span` хранит и байтовый, и символьный диапазоны (для `Galley::pos_from_cursor`); `LineBuilder` пишет спаны; `Body::hash` — foldhash по `text` + `(color, font, key, bytes)` каждого спана, пересчитывается лениво (`hash: Cell<Option<u64>>` сбрасывается при мутации; `Body: Clone`). Тесты: builder даёт 2 строки/5 спанов, `plain_text` = `"a b\nc"`, hash меняется при смене цвета, `chars` корректны для кириллицы.
- [ ] **Step 4: graph.rs** — `Graph<N>` поверх `Slab<Node<N>>` + `Slab<Edge>`; `remove_node` удаляет инцидентные рёбра; `add_edge` возвращает `None`, если `from`/`to` не существуют; каждое изменение `version += 1`; `NodeBuilder` (`title/subtitle/kind/color/pos/ports/body(|b| ..)/finish`). Тесты: add/remove/version, удаление узла чистит рёбра, `find`, `entry` сбрасывается при удалении входа.
- [ ] **Step 5: lib.rs re-exports, README-заглушка (обновится в Task 12), CHANGELOG `## 0.1.0 — в работе`.**
- [ ] **Step 6: `cargo test -p egui-graph`, clippy, commit `feat(graph): каркас крейта — ids, Graph<N>, Body`.**

---

### Task 2: Конфигурация, тема, события, view, камера

**Files:**
- Create: `egui-graph/src/config.rs`, `egui-graph/src/theme.rs`, `egui-graph/src/events.rs`, `egui-graph/src/view.rs`, `egui-graph/src/camera.rs`

**Interfaces:**
- Produces: все типы спеки §2.3–2.4 (`GraphConfig`, `LayoutConfig`, `InputConfig` (+`InputPreset::apply`), `LodConfig`, `MinimapConfig`, `GridStyle`, `Corner`, `Direction`, `LayoutKind`, `EdgeStyle`, `GraphTheme::{dark,light,edge_color,node_color}`, `GraphEvents`, `ContextTarget`, `Hint/HintLine/HintKind`, `GraphView<N>`, `NoView`).
- `Camera`:
  ```rust
  pub struct Camera { pub offset: Vec2, pub zoom: f32, zoom_target: f32, pivot: Option<(Pos2 /*local*/, Pos2 /*graph*/)>,
                      anim: Option<CamAnim>, pub touched: bool }
  impl Camera {
    pub fn to_screen(&self, canvas: Rect, p: Pos2) -> Pos2;          // canvas.min + offset + p*zoom
    pub fn to_graph(&self, canvas: Rect, p: Pos2) -> Pos2;
    pub fn visible_graph_rect(&self, canvas: Rect) -> Rect;
    pub fn pan(&mut self, delta_screen: Vec2);                          // отменяет anim
    pub fn zoom_by(&mut self, factor: f32, pivot_local: Pos2, min: f32, max: f32); // target *= factor, pivot фиксируется
    pub fn set_zoom_immediate(&mut self, zoom: f32, pivot_local: Pos2, min, max);
    pub fn fit(&mut self, bounds: Rect, canvas_size: Vec2, padding: f32, min, max, animate: bool, dur: f32);
    pub fn center_on(&mut self, graph_p: Pos2, canvas_size: Vec2, zoom: Option<f32>, animate: bool, dur: f32);
    pub fn tick(&mut self, dt: f32, smoothing: f32) -> bool;            // true = ещё анимируется
    pub fn is_animating(&self) -> bool;
  }
  ```
  Smooth zoom: `zoom += (target - zoom) * (1 - exp(-dt/smoothing))`; после шага `offset = pivot_local - pivot_graph*zoom`; когда `|target - zoom| < 1e-3` → `zoom = target; pivot = None`. Анимация: ease-out-cubic `1-(1-t)^3` по `offset` и `zoom` одновременно.

- [ ] **Step 1: config.rs / theme.rs / events.rs / view.rs** по спеке; `GraphTheme::dark()` — фон 24,26,32; узел 33,36,44; шапка 42,46,56; обводка 60,65,80; текст 215,220,230; entry = зелёный 80,200,120; exit = красный 220,90,90; block = 88,156,240 (accent); `edge_true` = зелёный, `edge_false` = красный, `edge_flow` = accent, `edge_back = Some(240,170,60)`; `selection` = accent; `highlight` = 88,156,240 α70; `minimap_view` = accent. `light()` — инверсия по образцу `ListingTheme::light`.
- [ ] **Step 2: camera.rs** + unit-тесты: roundtrip `to_screen/to_graph`; `zoom_by` держит точку под курсором после `tick` до сходимости (≤ 200 тиков по 1/60); `fit` без анимации помещает bounds внутрь canvas с padding; `center_on` с анимацией доходит за `dur`; `pan` отменяет анимацию.
- [ ] **Step 3: clippy/test, commit `feat(graph): config, theme, events, view-trait, camera`.**

---

### Task 3: Раскладка — компоненты, циклы, слои, dummy, порядок

**Files:**
- Create: `egui-graph/src/layout/mod.rs`, `components.rs`, `cycles.rs`, `rank.rs`, `order.rs`
- Test: `egui-graph/tests/layout.rs` (часть 1)

**Interfaces:**
- Produces (внутренние, `pub(crate)` кроме `LayoutInput/LayoutResult/EdgePath/Layer`):
  ```rust
  pub struct LayoutInput<'a> { pub sizes: &'a [Vec2], pub alive: &'a [bool], pub edges: &'a [LayoutEdge], pub entry: Option<u32>, pub cfg: &'a LayoutConfig, pub manual_pos: &'a [Option<Pos2>] }
  pub struct LayoutEdge { pub id: u32, pub from: u32, pub to: u32, pub from_port: u8, pub to_port: u8, pub order: u8 /* True=0, False=1, Flow=2, Custom=3+ */ }
  pub struct LayoutResult { pub rects: Vec<Rect>, pub paths: Vec<EdgePath>, pub points: Vec<Pos2>, pub bounds: Rect, pub layers: Vec<Layer>, pub order: Vec<u32> }
  pub struct EdgePath { pub edge: u32, pub points: (u32, u32), pub reversed: bool, pub self_loop: bool, pub arrow: (Pos2, Vec2), pub label_at: Pos2, pub bbox: Rect }
  pub struct Layer { pub y0: f32, pub y1: f32, pub nodes: (u32, u32) /* диапазон в order */ }
  pub fn layout(input: &LayoutInput<'_>) -> LayoutResult;
  ```
  Внутри `Layered`: `struct Lg { n: usize /* реальные */, dummies, layers: Vec<Vec<u32>> (vertex = slot | dummy id ≥ n), rank: Vec<u32>, pos: Vec<u32>, up: CSR, down: CSR, width: Vec<f32>, height: Vec<f32>, chains: Vec<Chain { edge, vertices: Range }>, reversed: Vec<bool>, self_loops: Vec<u32> }`.

- [ ] **Step 1: components.rs** — union-find по живым slot; компонент с `entry` первым, остальные по минимальному slot; функция возвращает `Vec<Vec<u32>>`.
- [ ] **Step 2: cycles.rs** — итеративный DFS (стек), корень = entry (если в компоненте) иначе минимальный slot без входящих, иначе минимальный; исходящие рёбра обходятся отсортированными по `(from_port, order, to slot)`; `on_stack` → `reversed[e] = true`; `from == to` → self-loop (исключается). Тест: `a→b→c→a` даёт ровно одно reversed ребро `c→a`; DAG — ноль.
- [ ] **Step 3: rank.rs** — топологический порядок (Kahn по прямым рёбрам, детерминированно), `rank[v] = max(rank[pred]) + 1`, корни 0. Тест: ромб — `b,c` на слое 1, `d` на 2; цепочка — ранги 0..n.
- [ ] **Step 4: order.rs** —
  - dummy: для каждого прямого ребра с `rank(to) − rank(from) > 1` создать `k−1` dummy, `width = track_gap, height = 0`; `Chain { edge, vertices }`.
  - начальный порядок слоёв: DFS-preorder (тот же порядок исходящих, что в cycles) — вершины добавляются в свой слой при первом посещении; dummy добавляются вслед за их цепочкой (при посещении ребра).
  - `up`/`down` CSR (соседи в соседних слоях, включая dummy).
  - barycenter: `sweep_down(i)`: `bary[v] = mean(pos[u] for u in up[v])` (нет соседей → `pos[v]` как f32), сортировка стабильная по `(bary, pos)`; `sweep_up` симметрично по `down`.
  - crossings между слоями `i, i+1` (Barth–Jünger–Mutzel): рёбра `(pos_u, pos_v)` сортируются по `(pos_u, pos_v)`, accumulator tree по `pos_v` — O(E log V).
  - цикл `crossing_sweeps`: down по всем слоям, up по всем; после каждого прохода `total = Σ crossings`; лучший порядок сохраняется; выход при отсутствии улучшения два прохода подряд.
  Тесты: crossings для `{(0,1),(1,0)}` = 1, для `{(0,0),(1,1)}` = 0; «крест» `a→d, b→c` (a,b слой 0; c,d слой 1) после свипов → 0 пересечений; True левее False в ромбе.
- [ ] **Step 5: mod.rs** — `layout()` для `Layered` пока возвращает `rects` с x = pos × (width+gap) (временная сетка) — чтобы тесты слоёв работали до Task 4; `Manual` — из `manual_pos` (None → сетка по slot: колонка `slot % 8`).
- [ ] **Step 6: tests/layout.rs (часть 1)**: empty → пустой результат; один узел; self-loop не ломает; ромб (слои, порядок True/False); цикл (reversed); детерминизм (два вызова равны). Commit `feat(graph): раскладка — компоненты, циклы, ранги, порядок (barycenter)`.

---

### Task 4: Раскладка — координаты (Brandes–Köpf) и Y

**Files:**
- Create: `egui-graph/src/layout/coords.rs`
- Modify: `egui-graph/src/layout/mod.rs`
- Test: `egui-graph/tests/layout.rs` (часть 2)

**Interfaces:**
- Produces: `pub(crate) fn assign_x(lg: &Lg, cfg: &LayoutConfig) -> Vec<f32>` (центры вершин, включая dummy); `pub(crate) fn assign_y(lg: &Lg, tracks_per_gap: &[u32], cfg) -> Vec<(f32 /*y0*/, f32 /*y1*/)>` по слоям.

- [ ] **Step 1: type-1 конфликты** (dagre `findType1Conflicts`): для слоёв `i, i+1`: сканирование `L[i+1]`, `k0 = 0, scan_pos = 0`; для `l1`, если `v` последний или `v` — dummy с верхним соседом-dummy: `k1 = pos(верхний dummy-сосед)` или `|L[i]|−1`; для `w` в `L[i+1][scan_pos..=l1]` для каждого `u ∈ up[w]`: если `pos[u] < k0 || pos[u] > k1` (и ребро не inner) → `conflict.insert((u,w))`; `k0 = k1`.
- [ ] **Step 2: vertical alignment** для 4 вариантов (`vert ∈ {Down, Up}`, `horiz ∈ {Left, Right}`): слои в порядке `vert`, соседи `up`/`down`, `pos` при `Right` — зеркальный (`len−1−pos`); медианы `m ∈ {floor((d−1)/2), ceil((d−1)/2)}`; `align/root` как в статье.
- [ ] **Step 3: horizontal compaction** (dagre-стиль): block-graph по корням — для соседей `u, w` в слое ребро `root[u] → root[w]` с весом `sep = (width[u]+width[w])/2 + node_gap` (max при дубликатах); pass1 — longest path (x = max(x[pred] + w)); pass2 — подтянуть к min(x[succ] − w) если конечно; `x[v] = x[root[v]]`. При `Right` — результат зеркалится (`x = −x`).
- [ ] **Step 4: balance** — ширина каждого из 4: `max(x+w/2) − min(x−w/2)`; выровнять все по самому узкому (сдвиг по min для Left-вариантов, по max для Right); `x[v] = (sorted[1] + sorted[2]) / 2`.
- [ ] **Step 5: assign_y** — `y0(0) = 0`; `y0(i+1) = y1(i) + layer_gap + tracks(i) × track_gap` (`tracks` из Task 5, здесь параметр); `y1(i) = y0(i) + max height`.
- [ ] **Step 6: тесты**: случайный DAG 300 узлов (seeded LCG `x = x*6364136223846793005 + 1442695040888963407`) — никакие два rect не пересекаются (с учётом `node_gap/2`); длинное ребро `a→e` через 3 слоя при других узлах — все dummy на одной x (после Task 5 проверяется по точкам маршрута: вертикальный участок без горизонтальных отрезков); ромб: `x(b) < x(c)` и `|x(a) − (x(b)+x(c))/2| < 1`. Commit `feat(graph): координаты Brandes–Köpf и слои по Y`.

---

### Task 5: Раскладка — роутинг рёбер, транспонирование, Manual

**Files:**
- Create: `egui-graph/src/layout/route.rs`
- Modify: `egui-graph/src/layout/mod.rs`
- Test: `egui-graph/tests/layout.rs` (часть 3)

**Interfaces:**
- Produces: `pub(crate) fn route(lg: &Lg, x: &[f32], cfg) -> (Vec<u32> tracks_per_gap, Routed)`; `pub(crate) fn finish(routed, y_layers, cfg) -> (paths, points)`; `pub(crate) fn round_corners(points: &[Pos2], radius: f32, out: &mut Vec<Pos2>)`; `pub(crate) fn transpose(result: &mut LayoutResult)`.

- [ ] **Step 1: порты** — для каждой реальной вершины: исходящие сегменты (первый сегмент каждой цепочки + обратные рёбра + self-loop не считается) сортируются по x «следующей точки» (dummy x или центр цели); `k` портов: `px_j = cx + (j − (k−1)/2) × s`, `s = min(port_spacing, (w − 2·pad) / max(k−1,1))`; входящие аналогично по x предыдущей точки. Порт dummy = его x.
- [ ] **Step 2: сегменты зазора** `gap i` (между слоями i и i+1): для каждого сегмента цепочки `(a→b)`: `x0 = port_out(a), x1 = port_in(b)`; если `|x0−x1| < 0.5` → прямой (без дорожки); иначе интервал `[min,max]`, `dir = Left|Right`. Обратные рёбра добавляют: в зазор под `from` интервал `[channel_x, port_out]` (Left), в зазор над `to` интервал `[channel_x, port_in]` (Right). Канал обратного ребра `u→v`: `channel_x = min over layers rank(v)..=rank(u) of (x − w/2) − channel_gap × (k+1)`, где `k` — порядковый номер среди обратных рёбер с пересекающимся диапазоном слоёв, отсортированных по длине диапазона (короткие ближе к узлам).
- [ ] **Step 3: дорожки** — на каждый зазор: Left-сегменты по возрастанию `min x`, затем Right по убыванию `max x`; `t = 1 + max(track of earlier overlapping same-dir)` (или 0), затем `while occupied(t, interval + track_gap/2) { t += 1 }`; `tracks(gap) = max t + 1` (0, если нет сегментов).
- [ ] **Step 4: точки** (после `assign_y`): `y_track(gap, t) = y1(i) + layer_gap/2 + (t − (tracks−1)/2) × track_gap` (центрируем набор дорожек в зазоре — зазор растёт на `tracks × track_gap`). Прямое ребро: `(px, y1(a))` → `(px, y_t)` → `(x1, y_t)` → `(x1, y0(b))` … через dummy: `(dx, y0(d))` → `(dx, y1(d))` (dummy height 0 → точка) → следующий сегмент. Коллинеарные точки схлопываются. Конец: `arrow = (последняя точка, dir)`, полилиния укорачивается на `arrow_len = 8`. Обратное: `(px, y1(u))` → `(px, y_t1)` → `(cx, y_t1)` → `(cx, y_t2)` (над v) → `(qx, y_t2)` → `(qx, y0(v))`. Self-loop: см. спека §3.8 (ширина узла для B-K заранее увеличена на `channel_gap + 4`, см. Task 3 Step 4 — учесть).
- [ ] **Step 5: round_corners** — для каждого внутреннего угла с поворотом: `r = min(radius, |seg_in|/2, |seg_out|/2)`; точки: `p − dir_in·r`, затем 3 точки на четверти окружности (углы 22.5°, 45°, 67.5°), затем `p + dir_out·r`. `EdgeStyle::Curved` → `radius = f32::INFINITY` (→ клампится половинами сегментов); `Straight` → две точки центр-порт→центр-порт без дорожек.
- [ ] **Step 6: label_at** — `(px + 4, y1(u) + 6)` первого сегмента; `bbox` — по точкам.
- [ ] **Step 7: transpose** — при `Direction::LeftRight` `layout()` подаёт `sizes` как `(h, w)`, а на выходе меняет `x↔y` у rects/points/arrow dir/label_at/bounds/layers.
- [ ] **Step 8: Manual** — `rects` из `manual_pos`; рёбра: `bottom-center(from)` → вниз `layer_gap/2` → по x → вниз → `top-center(to)`; если `to.top < from.bottom + layer_gap`: обход — вниз `layer_gap/2`, влево до `min(left(from), left(to)) − channel_gap`, вверх до `top(to) − layer_gap/2`, вправо, вниз; скругление тем же `round_corners`.
- [ ] **Step 9: тесты**: цикл `a→b→c→a` — маршрут `c→a` имеет точку с `x < min(rect.min.x)`; ромб — рёбра `a→b`, `a→c` стартуют из разных портов (`points[0].x` различны) и `a→b` левее; длинное ребро — все точки между слоями на одной x (после схлопывания ≤ 4 точек без скруглений: проверить `radius = 0`); нет наложений на 500 случайных; LeftRight: `rect(b).min.x > rect(a).max.x` для `a→b`; компоненты: `bounds` двух компонент не пересекаются; `#[ignore]`-бенч 5000 узлов < 150 мс. Commit `feat(graph): ортогональный роутинг, обратные рёбра, скругления, LeftRight, Manual`.

---

### Task 6: Состояние, измерение, каркас виджета (узлы + рёбра, без ввода)

**Files:**
- Create: `egui-graph/src/state.rs`, `egui-graph/src/render/mod.rs`, `render/nodes.rs`, `render/edges.rs`, `render/grid.rs`, `egui-graph/src/widget.rs`
- Test: `egui-graph/tests/widget.rs` (Rig + первые тесты)

**Interfaces:**
- `GraphState` (спека §2.3) + `pub fn stats(&self) -> &GraphStats { pub layouts: u64, pub galleys_built: u64, pub nodes_visible: usize, pub edges_visible: usize, pub last_layout_ms: f32 }`.
- Внутренние: `LayoutCache { version: u64, result: LayoutResult, slot_of_order, adjacency: Csr { out_edges, in_edges }, edge_slot_index, bbox_sorted }`, `GalleyCache` (`HashMap<(u32,u16), Cached>` foldhash + `frame: u64`), `Measure { advance_mono: f32, fingerprint: u64 }`, `NodeGeom { header_h, line_h, pad }`.
- `widget.rs`: `graph_view` / `graph_view_with` — оркестрация кадра (спека §4).

- [ ] **Step 1: state.rs** — поля, конструктор, публичные методы (selection в `BTreeSet<NodeId>`, `anchor`, `expanded`, `pending_fit`, `pending_focus`, `rects: Vec<Rect>`, `drag_paths: Vec<(u32, Vec<Pos2>)>`), `screen_to_graph/graph_to_screen` через `camera` + `last_canvas`.
- [ ] **Step 2: измерение** (`render/mod.rs::measure`): `advance_mono` из `painter.layout_no_wrap("0")` при `FontId::new(font_size, font_family)`; для каждого живого узла: `header_w = chars(title)×adv×1.0 (Bold = mono) + (subtitle? chars×adv + 12)`; `line_w = Σ mono/bold chars×adv + Σ ui: layout_no_wrap width`; `lines_shown = min(lines, max_body_lines)` (+1 футер, если обрезано и не `expanded`); `w = max(header_w, max line_w, 80) + 2·pad.x`; `h = header_h + lines_shown × line_h + 2·pad.y` (тело пустое → `header_h + pad.y`). `ensure_layout`: при смене `version` или `invalidate` → measure → `LayoutInput` → `layout()` → `rects`, `layers`, `order`, CSR, чистка `selection/expanded/hover` от мёртвых id, `prev_rects` для анимации (Task 8), `stats.layouts += 1`, `events.layout_rebuilt`.
- [ ] **Step 3: culling** — `visible_graph = camera.visible_graph_rect(canvas)`; Layered: бинарный поиск по `layers[].y0/y1` (при LeftRight слои по x — хранить `layers` уже транспонированными: `Layer` получает `axis` min/max); собрать `scratch.visible_nodes: Vec<u32>` с проверкой `rects[i].intersects`; рёбра — `scratch.visible_edges` по `bbox`.
- [ ] **Step 4: render/edges.rs** — `paint_edges(ctx: &PaintCtx, pass: Dim|Normal|Highlight)`: полилиния в экранных координатах в `scratch.pts: Vec<Pos2>` → `Shape::Path` (`PathShape::line(pts.clone(), stroke)` — единственная аллокация на ребро); толщина `clamp(1.5×zoom, 1.0, 2.5)`; стрелка `convex_polygon` (длина `clamp(8×zoom, 4, 10)`, ширина ×0.6) если `zoom ≥ arrows_min_zoom`; цвет `edge.color.unwrap_or(theme.edge_color(kind))`, обратное — `edge_back` если задан; подпись `T/F` (`cfg.edge_labels`, только `True/False`, при `zoom ≥ text_min_zoom`).
- [ ] **Step 5: render/nodes.rs** — `paint_node(ctx, slot, rect_screen, style: NodeStyle { selected, hovered, dimmed, alpha })`: фон/обводка/шапка/полоса kind/заголовок/подзаголовок; тело по LOD: `zoom ≥ text_min_zoom` → галлеи из `GalleyCache::get_or_build(slot, bucket, …)` (при `camera.is_animating()` — ближайший bucket + `TextShape::transform(TSTransform::from_translation_and_scale)`); иначе полоски `text_dim` α60 шириной `line_w × zoom` (нужен `line_widths` из measure — хранить `Vec<f32>` по строкам в `LayoutCache::line_widths` CSR); ниже `header_min_zoom` — только заливка `node_color(kind)` α140. Футер «… +N строк» цветом `subtitle`. `paint_extra` из view поверх. Клип: `painter.with_clip_rect(rect ∩ canvas)` для тела.
- [ ] **Step 6: render/grid.rs** — mesh точек/линий с шагом `24` графовых единиц, видимость при `24×zoom ≥ 8`, alpha `theme.grid` × clamp((24×zoom − 8)/16).
- [ ] **Step 7: widget.rs** — `graph_view_with`: rect, `interact`, painter, фон, `ensure_layout`, `camera.set_canvas/tick`, `pending_fit/focus`, culling, paint (grid → edges dim → edges → nodes → …), `stats`, `request_repaint` если анимация; пустой граф → `empty_text` по центру. Пока без ввода (Task 7).
- [ ] **Step 8: tests/widget.rs** — `Rig { ctx, size, cfg, theme, time }` как у листинга; хелперы `frame(graph, state, events) -> (GraphEvents, Vec<Shape> flattened)`, `rect_shapes`, `text_shapes`, `make_cfg(n_blocks, seed) -> Graph<u64>` (генератор: цепочка с ветвлениями/циклами). Тесты: (1) 3 000 узлов → `events.shown ≤ 80` и число `Shape::Rect` с размером узла ≤ 200; (2) ни один rect/текст не выходит за canvas (для Text — `pos` внутри); (3) пустой граф — есть текст `empty_text`; (4) LOD: `state.camera_mut().set_zoom_immediate(0.2, …)` → ни одного `Shape::Text` тела (только заголовки? при 0.2 ≥ header_min → заголовки есть; проверить, что число текстов ≤ shown); (5) `stats.layouts == 1` после 5 кадров без изменений, `== 2` после `graph.node_mut(..)`. Commit `feat(graph): состояние, измерение, отрисовка узлов/рёбер, LOD, culling`.

---

### Task 7: Ввод — hit-test, выделение, перетаскивание, pan/zoom, рамка, клавиатура, фокус

**Files:**
- Create: `egui-graph/src/input.rs`
- Modify: `egui-graph/src/widget.rs`, `state.rs`
- Test: `egui-graph/tests/widget.rs`

**Interfaces:**
- `pub(crate) fn handle_input(ui, id, resp: &Response, graph, view, cfg, theme, state, events)`; `pub(crate) fn hit_node(state, p_graph) -> Option<u32>` (по `visible_nodes` в обратном порядке); `pub(crate) fn hit_line(state, slot, p_graph, geom) -> Option<usize>`; `pub(crate) fn hit_span(...) -> Option<u32 key>`.
- `state.drag: Option<Drag { kind: Node { primary: u32, start: Vec<(u32, Pos2)> } | Pan | Marquee { start: Pos2 } , moved: bool }>`.

- [ ] **Step 1: фокус** — по образцу листинга: клик внутри rect → `request_focus(id)`; `auto_focus` при hover без `text_edit_focused()`; при фокусе `set_focus_lock_filter(id, EventFilter { tab: cfg.tab_navigation, horizontal_arrows: true, vertical_arrows: true, escape: true })`; focus-ring 1 px `selection` α120.
- [ ] **Step 2: указатель** — `hover = hit_node`; `hovered_line/span`; `resp.clicked()`: узел → select (Ctrl toggle / Shift add / иначе only) + `clicked` + `line_clicked`, если строка; пусто → `clear_selection` (без Ctrl); `double_clicked` → событие; `secondary_clicked` → `context`. Drag: `drag_started` → `Drag::Node` (если `node_drag && view.can_move`; узел не выбран → выбрать only), иначе `Marquee` (Shift или `marquee_lmb`) или `Pan` (`pan_lmb`); MMB — всегда Pan. `dragged`: Node → `rects[i].min += delta/zoom` для всех выбранных (snap при `snap_to_grid`), `drag_paths` для инцидентных рёбер (Manual-роутинг из Task 5 Step 8 по паре rect'ов); Pan → `camera.pan`; Marquee → `state.marquee = Some(rect)`. `drag_stopped`: Node → `node_moved` (все сдвинутые); Marquee → выделить пересекающиеся (Ctrl — добавить).
- [ ] **Step 3: колесо/пинч** — при `resp.hovered()`: `zoom_delta = ui.input(|i| i.zoom_delta())` ≠ 1 → `camera.zoom_by(zoom_delta, pointer_local)`; `smooth_scroll_delta` → `wheel_zooms` ? `zoom_by(1.0015^dy)` : `pan(delta)` (Shift → по x); потом `ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO)` чтобы родительский ScrollArea не крутился.
- [ ] **Step 4: клавиатура** (при фокусе; `consume_key`): стрелки pan (Shift ×5), `+`/`=`/`-`/`0`, `F`/Home fit, Esc, Ctrl+A, Tab/Shift+Tab по `order` (текущий = anchor или первый выбранный), Enter `activated` (anchor), Delete `delete_requested`, Ctrl+C копия (`copy_to_clipboard`; `ctx.copy_text`).
- [ ] **Step 5: тесты**: клик по узлу → `clicked`, `is_selected`; Ctrl+клик toggle; Shift+drag рамка выбирает 2 узла; LMB-drag по пустому месту сдвигает `camera.offset` на дельту; `zoom_delta` (Event::Zoom) — точка под курсором неизменна после 60 кадров; Tab выбирает `order[1]`; `F` → все rects внутри canvas; Enter → `activated`; клик по строке → `line_clicked` с `data`; drag узла в Manual → `node_moved` и `position(id)` сдвинулась; Delete → `delete_requested`; Ctrl+C → `OutputCommand::CopyText` содержит заголовок. Commit `feat(graph): ввод — выделение, перетаскивание, pan/zoom, рамка, клавиатура`.

---

### Task 8: Подсветка связей, ключей, анимации, tooltip

**Files:**
- Modify: `render/nodes.rs`, `render/edges.rs`, `widget.rs`, `state.rs`
- Create: `egui-graph/src/anim.rs`
- Test: `tests/widget.rs`

- [ ] **Step 1: активный набор** — `active = hovered ∪ selected`; `related_nodes` (соседи по CSR), `related_edges` (инцидентные) в scratch-битсетах (`Vec<bool>` по slot / по edge slot). При `dim_unrelated` и непустом `active`: остальные узлы α45 %, рёбра `edge_dim_alpha`; инцидентные рёбра — второй проход поверх: glow (ширина ×3, α40) + основной штрих ×1.4.
- [ ] **Step 2: ключи** — `state.active_key = hovered span key`; в `paint_node` для видимых: спаны с `key == active_key` → фон `highlight` по `pos_from_cursor(chars)`; события `hovered_line`.
- [ ] **Step 3: anim.rs** — `LayoutAnim { from: Vec<Rect>, t, dur, new_nodes: bitset }`, `ease_out_cubic`; `drawn_rect(i)`; рёбра α `clamp((t−0.4)/0.6)`; новые узлы — α и scale `0.96 + 0.04·e`. Hover-alpha через `ctx.animate_value_with_time(id.with(("hov", slot)), target, 0.12)` только для `active ∪ related` (ограничить 64 узлами, иначе без анимации).
- [ ] **Step 4: tooltip** — по образцу `egui-listing::show_tooltip` (hover_track, `tooltip_delay`, `Tooltip::always_open(..., PopupAnchor::Pointer)`, max width 460, стили HintKind).
- [ ] **Step 5: тесты**: hover узла → `hovered`, соседнее ребро рисуется толще (сравнить `stroke.width` Path-фигур до/после); hover спана с key → в другом узле появился rect цвета `highlight`; `animate_layout`: после смены графа на кадре 1 rect узла ≠ финальному, через `anim_duration` + 1 кадр — равен; tooltip: `GraphView::hint` → текст появляется после задержки. Commit `feat(graph): подсветка связей и ключей, анимации, tooltip`.

---

### Task 9: Миникарта, overlay статистики

**Files:**
- Create: `render/minimap.rs`, `render/overlay.rs`
- Modify: `widget.rs`, `input.rs`
- Test: `tests/widget.rs`

- [ ] **Step 1: minimap.rs** — `rect_of(cfg, canvas) -> Rect`; масштаб по `bounds` с отступом 6 px; `Arc<Mesh>` в state: `Arc::make_mut` → `clear` → квады узлов (`node_color(kind)` α180; выбранные — `selection`), рёбра — отрезки центр→центр как тонкие квады (1 px) если `cfg.minimap.edges && edge_count ≤ max_edges`; viewport-прямоугольник (`minimap_view` α40 fill + 1 px stroke); скрыть при `auto_hide_when_fits` и `visible_graph ⊇ bounds`. Ввод: `ui.interact(mm_rect, id.with("mm"), click_and_drag)` **до** основного interact (чтобы перехватить); клик/drag → `camera.center_on(point, animate=false)`.
- [ ] **Step 2: overlay.rs** — пилюля сверху-слева: «{n} узлов · {m} рёбер · zoom {z} % · показано {k}» (`fmt_buf` в state); `overlay_bg` α200, `overlay_fg`.
- [ ] **Step 3: тесты**: миникарта рисуется (rect в углу нужного размера); клик по миникарте центрирует камеру на точке (проверить `visible_graph_rect().center()` ≈ точке); `auto_hide` — при fit-е миникарты нет. Commit `feat(graph): миникарта и overlay`.

---

### Task 10: Экспорт DOT и SVG

**Files:**
- Create: `egui-graph/src/export.rs`
- Test: unit-тесты внутри + `tests/widget.rs` (экспорт после кадра с позициями)

- [ ] **Step 1: export_dot** — по спеке §5; `escape_dot` (`"`→`\"`, `\`→`\\`, `\n`→`\l`); `pos` из `state.position(id)` (центр, y инвертирован); цвета `#rrggbb`.
- [ ] **Step 2: export_svg** — `<defs>` маркеры по kind; узлы, шапки, строки (`<tspan>` по спанам, `escape_xml`), рёбра `<path>`.
- [ ] **Step 3: тесты**: DOT содержит `n0 -> n1`, экранирует `"`, пустой граф → `digraph G {\n}`; SVG начинается с `<svg`, содержит `<path` на ребро и `<text` на строку. Commit `feat(graph): экспорт DOT/SVG`.

---

### Task 11: Адаптер egui-listing (feature `listing`)

**Files:**
- Create: `egui-graph/src/listing.rs`
- Modify: `Cargo.toml` (optional dep), `lib.rs`

- [ ] **Step 1**: `Body::push_listing_line(&mut self, line: &Line, theme: &ListingTheme, cfg: &ListingConfig)`: `compose_code(line, cfg, &mut CodeText)` → текст + `TokenSpan`ы (`class`, `token`) → `span(text, theme.color_for(class))`, `key = (highlight_key_of(token) as u32) ^ ((k >> 32) as u32)` для highlightable-токенов, `data = line.addr`; `From<&egui_listing::Hint> for Hint`; `GraphTheme::from_listing(&ListingTheme)` (bg/fg/accent/highlight/font_family/mono).
- [ ] **Step 2**: тест под `#[cfg(feature = "listing")]`: строка `mov rax, rbx` даёт ≥ 3 спана с цветами `register`/`mnemonic`, `data == addr`. `cargo test -p egui-graph --features listing`. Commit `feat(graph): адаптер egui-listing`.

---

### Task 12: Демо, README, CHANGELOG, план портирования, память

**Files:**
- Create: `egui-graph/examples/demo.rs`
- Modify: `egui-graph/README.md`, `egui-graph/CHANGELOG.md`, `docs/PORTING-PLAN.md` (строка 7 → сделано), память проекта.

- [ ] **Step 1: demo.rs** — eframe; вкладки: «CFG» (генератор функции: `n` блоков с if/loop/switch, тела — фейковый x86 через `Body` с цветами темы, entry/exit kinds, edges True/False/Flow; кнопки: перегенерировать (seed), Fit, Direction, EdgeStyle, LOD toggle, миникарта, анимации, пресет ввода, `max_body_lines`, экспорт DOT/SVG в буфер) и «Flow» (Manual + LeftRight: 8 узлов-«задач» с подзаголовками-статусами и портами, drag). Overlay FPS через `request_repaint`.
- [ ] **Step 2: визуальная проверка** — `cargo run -p egui-graph --example graph-demo --release` в фоне, скриншот окна по HWND (как раньше, без SendKeys/AppActivate), проверить: ветви под родителем, цвета рёбер, обратное ребро слева, миникарта, шапки.
- [ ] **Step 3: README** — назначение, быстрый старт (10 строк), модель, пресеты ввода, клавиатура, LOD/кэш, раскладка (шаги), экспорт, фича `listing`, ограничения/решения (§9 спеки). CHANGELOG 0.1.0. PORTING-PLAN: строка 7 → «сделано 19.09.2026». Память: строка про egui-graph.
- [ ] **Step 4: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (и `--features listing`)**; commit `docs(graph): демо, README, changelog`.

---

### Task 13: Аудит свежим взглядом и финальные правки

- [ ] **Step 1**: субагент (fresh) читает спеку и крейт, ищет: несоответствия спеке, паники на краевых случаях (пустые слои, узлы без рёбер, dangling id, zoom на границах, огромные тела), аллокации в горячем кадре, `unwrap` в проде, отсутствие `request_repaint` при анимациях, конфликты фокуса/скролла с родителем, API-шероховатости, пробелы документации. Формат — список с файлом/строкой и приоритетом.
- [ ] **Step 2**: исправить всё A/B, документировать C как решения в README §«Решения».
- [ ] **Step 3**: прогнать полный gate, ff-merge `feat/egui-graph` → `master`, `xflow_learn`, обновить память.
