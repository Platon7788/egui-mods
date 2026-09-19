# egui-graph — универсальный движок графов для egui 0.36

Дата: 2026-09-19. Статус: утверждён (вариант A). Потребитель № 1 — панель Graph (CFG) в VectRE;
потребитель № 2 (следующая итерация) — редактор потоков задач (n8n-подобный, Lua-автоматизация).

Источник идей — `Dear-imgui-custom-mod/crate/src/{node_graph,force_graph}` (viewport, rect-select,
миникарта с прицелом, frustum-culling, `Camera` с `animate_to`/`fit_to_bounds`, `export_dot`).
Как и в остальных крейтах — **перенос модели и дизайна, не кода**.

## 1. Цели и границы

Цели v1:

- отрисовать CFG функции на уровне IDA / Binary Ninja: слоистая раскладка (Sugiyama), ортогональные
  рёбра с дорожками и скруглениями, обратные рёбра во внешних каналах, цвета `True/False/Flow`;
- pan/zoom к курсору с плавностью, выделение (клик/Ctrl/Shift/рамка), перетаскивание узлов,
  клавиатурная навигация, миникарта с прямоугольником viewport'а, экспорт DOT и SVG;
- тело узла — «богатые строки» (спаны с цветом/шрифтом/ключом подсветки), общая подсветка
  одинаковых спанов во всех видимых узлах, клик по строке отдаёт `data` (адрес);
- LOD по zoom, кэш галлей по ступеням zoom, анимации перестроения и фокусировки;
- крейт ничего не знает о дизассемблере: адаптер `egui-listing` — только под фичей `listing`.

Вне v1 (модель это допускает, реализация — следующая итерация «редактор»): пины и drag-соединение,
палитра узлов, undo/redo, силовая раскладка, группы/комментарии.

## 2. Публичный API

### 2.1. Идентификаторы и граф

```rust
#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct NodeId { slot: u32, gen: u32 }     // генерационный slab, как NodeId в egui-vtree
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct EdgeId(u32);                        // индекс в slab рёбер (тоже с free-list)

pub struct Graph<N = ()> { /* nodes: Vec<Slot<Node<N>>>, free, edges: Vec<Option<Edge>>, version, entry */ }

impl<N> Graph<N> {
    pub fn new() -> Self;
    pub fn add_node(&mut self, node: Node<N>) -> NodeId;                 // version += 1
    pub fn remove_node(&mut self, id: NodeId) -> Option<Node<N>>;        // + инцидентные рёбра
    pub fn node(&self, id: NodeId) -> Option<&Node<N>>;
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node<N>>;      // version += 1
    pub fn add_edge(&mut self, edge: Edge) -> Option<EdgeId>;            // None, если узлов нет
    pub fn remove_edge(&mut self, id: EdgeId) -> Option<Edge>;
    pub fn edge(&self, id: EdgeId) -> Option<&Edge>;
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node<N>)>;    // в порядке slot
    pub fn edges(&self) -> impl Iterator<Item = (EdgeId, &Edge)>;
    pub fn node_count(&self) -> usize; pub fn edge_count(&self) -> usize; pub fn is_empty(&self) -> bool;
    pub fn contains(&self, id: NodeId) -> bool;
    pub fn clear(&mut self);
    pub fn set_entry(&mut self, id: Option<NodeId>); pub fn entry(&self) -> Option<NodeId>;
    pub fn version(&self) -> u64; pub fn bump_version(&mut self);
    pub fn find(&self, pred: impl FnMut(&Node<N>) -> bool) -> Option<NodeId>;
    pub fn node_builder(&mut self, payload: N) -> NodeBuilder<'_, N>;   // .title().subtitle().kind().body(|b|..).pos().finish() -> NodeId
}
```

Все изменяющие методы увеличивают `version`; виджет по нему перестраивает раскладку и кэши.
Итерация — в порядке слотов, без `HashMap`: раскладка детерминирована.

### 2.2. Узел, ребро, тело

```rust
pub struct Node<N> {
    pub payload: N,
    pub title: SmolStr,
    pub subtitle: Option<SmolStr>,
    pub kind: NodeKind,                 // Block | Entry | Exit | Custom(u8)
    pub color: Option<Color32>,         // тонировка шапки, перекрывает kind
    pub body: Body,
    pub pos: Option<Pos2>,              // Layout::Manual: позиция левого-верхнего угла в графовых единицах
    pub ports_in: u8, pub ports_out: u8,// 0 → «сколько нужно» (по рёбрам)
}

pub enum EdgeKind { Flow, True, False, Custom(u8) }
pub struct Edge { pub from: NodeId, pub to: NodeId, pub from_port: u8, pub to_port: u8,
                  pub kind: EdgeKind, pub label: Option<SmolStr>, pub color: Option<Color32> }

pub enum FontKind { Mono, Ui, Bold }    // Bold = mono strong
pub struct Span { pub bytes: (u32, u32) /* абсолютно в арене */, pub chars: (u32, u32) /* от начала строки */,
                  pub color: Color32, pub font: FontKind, pub key: u32 } // key 0 = нет
pub struct LineMeta { pub bytes: (u32, u32), pub spans: (u32, u32), pub chars: u32, pub data: u64, pub dim: bool }
pub struct Body { text: String, spans: Vec<Span>, lines: Vec<LineMeta>, hash: u64 }

impl Body {
    pub fn new() -> Self; pub fn clear(&mut self);
    pub fn line(&mut self, data: u64) -> LineBuilder<'_>;   // .span(text, color, font) .mono(..) .ui(..) .bold(..) .key(u32) .dim()
    pub fn line_count(&self) -> usize; pub fn line_ref(&self, i) -> Option<LineRef<'_>>; // text, spans, meta
    pub fn plain_text(&self, out: &mut String);           // строки через '\n' (копирование, DOT, SVG)
    pub fn hash(&self) -> u64;                              // foldhash по text+spans; считается при изменении
}
```

Ключ `key` — «одинаковые спаны»: при hover спана с `key != 0` все спаны с тем же ключом во всех
видимых узлах получают фон `theme.highlight` (symbol-highlight IDA). `dim` — приглушённая строка.

### 2.3. Вызов, состояние, события

```rust
pub fn graph_view<N>(ui: &mut Ui, id: Id, graph: &Graph<N>, cfg: &GraphConfig, theme: &GraphTheme,
                     state: &mut GraphState) -> GraphEvents;
pub fn graph_view_with<N>(ui, id, graph, view: &dyn GraphView<N>, cfg, theme, state) -> GraphEvents;

pub trait GraphView<N> {
    fn hint(&self, node: &Node<N>, line: Option<usize>, out: &mut Hint) -> bool { false } // tooltip
    fn paint_extra(&self, node: &Node<N>, painter: &Painter, rect: Rect, zoom: f32) {}     // поверх тела
    fn can_move(&self, node: &Node<N>) -> bool { true }
    fn node_size_hint(&self, node: &Node<N>) -> Option<Vec2> { None }                       // минимум
}
pub struct NoView;  impl<N> GraphView<N> for NoView {}

pub struct Hint { pub lines: Vec<HintLine> }  pub struct HintLine { pub kind: HintKind, pub text: String }
pub enum HintKind { Title, Text, Dim, Warning }   // как в egui-listing (адаптер конвертирует)

pub struct GraphState { /* camera, selection: BTreeSet<NodeId>, anchor, hover, layout: LayoutCache,
                          positions, galleys: GalleyCache, anim, expanded: BTreeSet<NodeId>, focus, scratch */ }
impl GraphState {
    pub fn new() -> Self;
    pub fn camera(&self) -> &Camera; pub fn camera_mut(&mut self) -> &mut Camera;
    pub fn select(&mut self, id: NodeId); pub fn select_only(&mut self, id); pub fn toggle(&mut self, id);
    pub fn clear_selection(&mut self); pub fn selected(&self) -> impl Iterator<Item = NodeId> + '_;
    pub fn is_selected(&self, id) -> bool; pub fn selection_len(&self) -> usize;
    pub fn focus_node(&mut self, id: NodeId);          // анимированно центрировать (+ выбрать)
    pub fn fit_all(&mut self);                         // выполнится на ближайшем кадре (нужен rect)
    pub fn position(&self, id: NodeId) -> Option<Rect>;// графовые координаты
    pub fn set_position(&mut self, id: NodeId, pos: Pos2);
    pub fn hovered(&self) -> Option<NodeId>;
    pub fn expand(&mut self, id: NodeId, expanded: bool);
    pub fn invalidate_layout(&mut self);               // принудительная перераскладка
    pub fn layout_bounds(&self) -> Option<Rect>;
    pub fn screen_to_graph(&self, p: Pos2) -> Pos2; pub fn graph_to_screen(&self, p: Pos2) -> Pos2;
}

#[derive(Default)]
pub struct GraphEvents {
    pub clicked: Option<NodeId>, pub double_clicked: Option<NodeId>, pub activated: Option<NodeId>,
    pub line_clicked: Option<(NodeId, usize, u64)>,   // (узел, строка, data)
    pub hovered: Option<NodeId>, pub hovered_line: Option<(NodeId, usize, u64)>,
    pub context: Option<(ContextTarget, Pos2)>,       // ContextTarget::{Node(NodeId), Canvas}
    pub selection_changed: bool,
    pub node_moved: SmallVec<[(NodeId, Pos2); 4]>,    // конец перетаскивания
    pub delete_requested: bool,                       // Delete при непустом выделении
    pub viewport_changed: bool,
    pub layout_rebuilt: bool,
    pub shown: usize,                                 // узлов нарисовано (после culling)
}
```

### 2.4. Конфигурация и тема

```rust
pub enum LayoutKind { Layered, Manual }
pub enum Direction { TopDown, LeftRight }
pub enum EdgeStyle { Orthogonal, Curved, Straight }
pub enum InputPreset { Disassembler, Editor }
pub enum GridStyle { None, Dots, Lines }
pub enum Corner { TopLeft, TopRight, BottomLeft, BottomRight }

pub struct LayoutConfig { pub kind: LayoutKind, pub direction: Direction, pub node_gap: f32 /*24*/,
    pub layer_gap: f32 /*40*/, pub track_gap: f32 /*10*/, pub channel_gap: f32 /*16*/,
    pub edge_style: EdgeStyle, pub edge_radius: f32 /*6*/, pub port_spacing: f32 /*14*/,
    pub crossing_sweeps: u8 /*8*/, pub component_gap: f32 /*60*/, pub max_body_lines: Option<usize> /*Some(60)*/ }

pub struct InputConfig { pub preset: InputPreset, pub pan_lmb: bool, pub marquee_lmb: bool,
    pub wheel_zooms: bool, pub pan_inertia: bool /* false */, pub snap_to_grid: Option<f32>,
    pub auto_focus: bool /* брать фокус, если никто не в фокусе */, pub auto_focus_steal: bool /* false: не отбирать у листинга/таблицы при движении мыши */,
    pub node_drag: bool, pub keyboard: bool, pub context_menu: bool, pub copy_to_clipboard: bool }

pub struct LodConfig { pub text_min_zoom: f32 /*0.35*/, pub header_min_zoom: f32 /*0.18*/,
    pub arrows_min_zoom: f32 /*0.25*/, pub zoom_buckets: u16 /*16 на единицу zoom*/ }

pub struct MinimapConfig { pub show: bool, pub corner: Corner, pub size: Vec2 /*220×150*/, pub margin: f32,
    pub auto_hide_when_fits: bool, pub edges: bool, pub max_edges: usize /*3000*/ }

pub struct GraphConfig { pub layout: LayoutConfig, pub input: InputConfig, pub lod: LodConfig,
    pub minimap: MinimapConfig, pub grid: GridStyle, pub grid_step: f32 /*24*/, pub font_size: f32 /*12*/, pub line_h: Option<f32>,
    pub node_padding: Vec2 /*(8,4)*/, pub zoom_min: f32 /*0.05*/, pub zoom_max: f32 /*4*/,
    pub zoom_smoothing: f32 /*0.08 с*/, pub anim_duration: f32 /*0.25 с*/, pub animate_layout: bool,
    pub dim_unrelated: bool, pub edge_labels: bool, pub stats_overlay: bool, pub tooltips: bool,
    pub tooltip_delay: f32, pub empty_text: &'static str, pub tab_navigation: bool,
    pub fit_on_change: bool /*false*/, pub fit_padding: f32 /*24*/, pub fit_max_zoom: f32 /*1.0*/ }
// Размер виджета — всегда `ui.available_size_before_wrap()`; ограничивайте снаружи (`allocate_ui`).

pub struct GraphTheme { pub bg, pub grid, pub node_bg, pub node_border, pub node_border_hover,
    pub header_bg, pub title, pub subtitle, pub text, pub text_dim, pub line_hover, pub highlight,
    pub selection, pub selection_glow, pub marquee, pub entry, pub exit, pub block, pub custom: [Color32; 8],
    pub edge_flow, pub edge_true, pub edge_false, pub edge_back: Option<Color32>, pub edge_custom: [Color32; 8],
    pub edge_dim_alpha: u8, pub minimap_bg, pub minimap_border, pub minimap_view, pub overlay_bg, pub overlay_fg,
    pub font_family: FontFamily, pub font_ui: FontFamily, pub node_radius: f32 }
impl GraphTheme { pub fn dark() -> Self; pub fn light() -> Self; pub fn edge_color(&self, kind) -> Color32;
                  pub fn node_color(&self, kind) -> Color32; }
```

Пресеты `InputPreset::Disassembler` (по умолчанию): LMB-drag по холсту = pan, Shift+LMB = рамка,
MMB = pan, колесо = скролл (Shift — горизонтально), Ctrl+колесо/пинч = zoom к курсору.
`InputPreset::Editor`: колесо = zoom, LMB-drag = рамка, Space+LMB/MMB = pan. Пресет заполняет
`pan_lmb/marquee_lmb/wheel_zooms`, остальные поля переопределяются вручную.

### 2.5. Экспорт и адаптер листинга

```rust
pub struct DotOptions { pub body: bool, pub positions: bool, pub rankdir_from_direction: bool }
pub fn export_dot<N>(graph: &Graph<N>, state: Option<&GraphState>, cfg: &GraphConfig, theme: &GraphTheme, opts: &DotOptions) -> String;
pub fn export_svg<N>(graph: &Graph<N>, state: &GraphState, cfg: &GraphConfig, theme: &GraphTheme) -> String;
// feature = "listing"
impl Body { pub fn push_listing_line(&mut self, line: &egui_listing::Line, theme: &egui_listing::ListingTheme, cfg: &egui_listing::ListingConfig); }
impl From<&egui_listing::Hint> for Hint;  impl GraphTheme { pub fn from_listing(t: &egui_listing::ListingTheme) -> Self; }
```

## 3. Раскладка (`layout/`, чистый модуль без egui)

Вход `LayoutInput { sizes: &[Vec2] (по slot, в графовых единицах при zoom 1), edges: &[(from_slot, to_slot, from_port, to_port, kind)], entry: Option<slot>, cfg: &LayoutConfig }`.
Выход `LayoutResult { rects: Vec<Rect> (по slot), paths: Vec<EdgePath>, points: Vec<Pos2> (общий буфер),
bounds: Rect, layers: Vec<Layer { y0, y1, nodes: Range }> (в порядке слоёв), order: Vec<slot> (для Tab) }`,
`EdgePath { edge: EdgeId-slot, points: Range<u32>, reversed: bool, arrow: (Pos2, dir), label_at: Pos2, bbox: Rect }`.

Шаги `Layered`:

1. **Компоненты**: слабосвязные компоненты; компонент с `entry` первый, далее по минимальному slot.
   Каждый раскладывается отдельно, затем упаковываются по горизонтали с `component_gap`.
2. **Циклы** (`cycles.rs`): DFS от корня компонента (entry или минимальный slot без входящих, иначе
   минимальный slot); ребро к узлу на стеке — `reversed`; self-loop — `SelfLoop` (петля справа от узла,
   без участия в слоях). Неотмеченные (недостижимые) узлы — новые DFS от них же.
3. **Слои** (`rank.rs`): longest-path по прямым рёбрам (`rank(v) = max(rank(u)) + 1`), топологический
   порядок из DFS. Компактность не нужна: CFG-читаемость важнее.
4. **Dummy** (`order.rs`): для ребра через `k > 1` слоёв — `k − 1` dummy-узлов шириной `track_gap`;
   сегменты ребра идут по цепочке.
5. **Порядок в слое**: начальный — обход DFS (успехи по `from_port`: `True` левее `False`); затем
   barycenter-свипы вниз/вверх (`crossing_sweeps`), после каждого — подсчёт пересечений (accumulator
   tree, O(E log V)); хранится лучший порядок. Стабильность сортировки: ничья — по прежнему индексу.
6. **X** (`coords.rs`): Brandes–Köpf: разметка type-1 конфликтов, 4 вертикальных выравнивания
   (↓←, ↓→, ↑←, ↑→), горизонтальная компактация с сепарацией `(w_u + w_v)/2 + node_gap`,
   балансировка — медиана четырёх. Dummy-цепочки выравниваются приоритетно → длинные рёбра прямые.
7. **Y**: `y(layer) = Σ(высота слоёв выше + layer_gap + tracks(gap) × track_gap)`; узел центрируется
   по верхнему краю слоя (top-aligned — как в IDA).
8. **Роутинг** (`route.rs`), `EdgeStyle::Orthogonal`:
   - порты: выходы узла по нижней грани, отсортированы по x цели (первый сегмент), расставлены с шагом
     `port_spacing` вокруг центра (сжимается, если не влезает); входы аналогично по верхней грани;
   - прямое ребро: `(px, bottom)` → вниз до дорожки `t` в зазоре → горизонтально до x следующей
     колонки (dummy или порт цели) → вниз … → `(qx, top)` цели, стрелка;
   - дорожки: сегменты зазора — интервалы `[x0, x1]`; жадная раскраска по левой границе, сегменты
     «влево» получают дорожки выше, «вправо» — ниже (меньше пересечений с вертикалями); число дорожек
     задаёт высоту зазора (шаг 7 выполняется после раскладки дорожек — два прохода);
   - обратное ребро: `(px, bottom)` → дорожка вниз → влево во внешний канал
     `x = min(min_x(слои from..=to), каналы уже размещённых рёбер с пересекающимся диапазоном слоёв) − channel_gap`
     (короткие рёбра размещаются первыми — ближе к узлам) → вверх до дорожки над целью → вправо → `(qx, top)`, стрелка;
   - self-loop: `(right, y0 + h/3)` → вправо `channel_gap` → вниз → влево `(right, y0 + 2h/3)`;
   - скругления: каждый угол заменяется дугой радиуса `min(edge_radius, len/2)` из 4 точек;
   - `label_at` — точка на первом вертикальном сегменте (для `T`/`F`).
   `Curved`: те же маршруты по дорожкам с максимальным скруглением (радиус = половина меньшего
   сегмента) — плавные кривые, которые по-прежнему не идут сквозь узлы. `Straight`: отрезок порт→порт.
9. **Транспонирование**: при `Direction::LeftRight` раскладка считается на транспонированных размерах
   `(h, w)` и результат транспонируется (`x ↔ y`, порты на боковых гранях, стрелки соответственно).

`Manual`: `rects` из `node.pos` (отсутствие — упаковка в сетку по slot), роутинг `Curved` по умолчанию;
`Orthogonal` в Manual — трёхсегментный маршрут без дорожек.

Гарантии (тестируются): без наложений узлов; `rank(to) > rank(from)` для прямых рёбер; детерминизм;
пустой граф → пустой результат; один узел; self-loop; несвязный граф; 5 000 узлов/8 000 рёбер —
< 150 мс в release.

## 4. Виджет: кадр

1. `rect = ui.available_rect_before_wrap()` (или `cfg.size`), `ui.interact(rect, id, click_and_drag)`
   — регистрация фокуса; painter с clip; фон `theme.bg`.
2. Если `state.layout.version != graph.version()` (или `invalidate_layout`): измерение узлов
   (mono-спаны — по числу символов × advance «0» при `cfg.font_size`; `Ui`/`Bold` — `layout_no_wrap`),
   `max_body_lines`/`expanded` → высота, раскладка, `positions`, CSR-смежность, порядок Tab, mesh
   миникарты, чистка выделения от удалённых id, `prev_positions` → запуск анимации перестроения
   (если `animate_layout` и раскладка была). `events.layout_rebuilt = true`.
3. Камера: `dt` из `ui.input(|i| i.time)` − `state.last_time`; плавный zoom, `focus/fit`-анимации;
   `fit_all` на первом кадре после раскладки, если камера ещё «не тронута».
4. Ввод (до отрисовки): hit-test по видимым узлам (обратный порядок отрисовки), строки — по y внутри
   тела; hover спана → `key`; события клика/двойного/ПКМ; drag узла (дельта в графовых единицах,
   snap), рамка, pan; колесо/пинч; клавиатура при фокусе (см. § 2.4) с `set_focus_lock_filter`.
5. Culling: видимый прямоугольник в графовых координатах; `Layered` — бинарный поиск диапазона слоёв
   по `y`; `Manual` — линейный проход по `rects`. Рёбра — по `bbox`.
6. Отрисовка: сетка → рёбра приглушённые → рёбра подсвеченные (инцидентные hovered/selected: толще,
   «glow» широким полупрозрачным штрихом) → стрелки (`convex_polygon`) → подписи рёбер → узлы →
   рамка выделения → миникарта → overlay статистики → пустой текст → focus-ring.
7. Tooltip: после `tooltip_delay` неподвижного курсора — `view.hint(...)`; `Tooltip::always_open`.
8. `request_repaint` пока идёт любая анимация.

### 4.1. Узел

Скруглённый прямоугольник `node_radius`, `node_bg`, обводка 1 px `node_border` (hover —
`node_border_hover`; выбран — 2 px `selection` + `RectShape.blur_width` `selection_glow`).
Шапка: высота `line_h + 6`, фон `header_bg`, слева полоса 3 px цвета `kind` (`entry` зелёный,
`exit` красный, `block` — `block`), заголовок `Bold` цветом `title`, `subtitle` справа `subtitle`.
Тело: строки высотой `line_h` (по умолчанию `font_size + 4`), spans — по кэшированной галлее строки;
hover строки — `line_hover`; ключ-подсветка — скруглённый фон `highlight` под спанами (x из
`Galley::pos_from_cursor`); `dim` — 55 % alpha. Футер «… +N строк» при `max_body_lines`, клик —
`expand`. Приглушение неинцидентных узлов (`dim_unrelated`) — alpha 45 % при hover (выбор только
подсвечивает свои рёбра, не приглушая остальное — иначе выбранный узел «гасил» бы весь граф).

### 4.2. Текст и LOD

Галлеи кэшируются по ключу `(slot, bucket)` с проверкой `gen`, `body.hash`, заголовков и отпечатка
шрифтов/цветов темы; `bucket = round(zoom × zoom_buckets)`; шрифт `font_size × bucket / zoom_buckets`.
Пока камера анимируется — берётся **ближайший** имеющийся bucket и масштабируется через
`TextShape::transform` (без перевёрстки); при остановке — точный bucket. На LOD 1 строятся только
галлеи заголовка. Вытеснение: записи, не использованные 180 кадров, и превышение `8 192` строк — LRU
по `last_used`, но записи, использованные в текущем кадре, не вытесняются никогда. Ниже
`text_min_zoom` тело рисуется полосками-строками (`text_dim` alpha 60, ширина по измеренной строке),
подписи рёбер скрыты; ниже `header_min_zoom` — только заливка `kind`; ниже `arrows_min_zoom` — рёбра
без стрелок.

### 4.3. Анимации

- Перестроение: `t ∈ [0, 1]` за `anim_duration`, ease-out-cubic; узлы `lerp(prev, new)`, новые узлы —
  fade, рёбра — alpha `0` при `t < 0.4`, затем ease до 1 на финальных маршрутах.
- Инерция панорамы (`input.pan_inertia`): скорость последнего жеста, экспоненциальное затухание.
- Прерывание перелёта (`focus_node`/`fit`) pan-ом или колесом фиксирует текущий zoom как цель —
  камера не «доезжает» по zoom без pivot.
- Камера: `focus_node`/`fit_all` — ease-out-cubic по `offset` и `zoom`; колесо — экспоненциальная
  интерполяция к `zoom_target` (`zoom_smoothing`), точка под курсором неподвижна.
- Hover/выбор: без отдельной анимации alpha (решение v1: мгновенная подсветка читается чётче в CFG;
  fade добавляется, если потребуется).

### 4.4. Миникарта

Угол `corner`, размер `size`, фон `minimap_bg` (alpha), обводка. Масштаб — по `bounds` раскладки с
отступом. Узлы — один `Shape::Mesh` (по layout-версии: квады цветом `kind`), рёбра — отрезки
центр→центр в том же mesh (если `edges` и число рёбер ≤ `max_edges`), выбранные — поверх отдельными
квадами `selection`. Прямоугольник viewport'а — заливка `minimap_view` 15 % + обводка. Клик/drag —
центр камеры в точку (без анимации во время drag). Скрывается, если весь граф помещается
(`auto_hide_when_fits`).

### 4.5. Клавиатура (при фокусе)

`←↑→↓` pan на 40 px (Shift — 200), `+`/`=`/`-` zoom ×1.2 к центру, `0` zoom 1, `F`/`Home` fit,
`Esc` снять выделение/отменить рамку, `Ctrl+A`, `Tab`/`Shift+Tab` следующий/предыдущий узел по
`order` (выбор + `focus_node`), `Enter` `activated`, `Delete` `delete_requested`, `Ctrl+C` — текст тел
выбранных узлов (`title` + строки) через `ctx.copy_text`. Фокус: `interact` каждый кадр, запрос по клику
внутри `rect`, `auto_focus` при hover, если `!ctx.text_edit_focused()`; `EventFilter { arrows, tab: true, escape: true }`.

## 5. Экспорт

`export_dot`: `digraph G { rankdir=TB|LR; node [shape=box fontname="monospace" style="filled,rounded"]; … }`,
узлы `n<slot> [label="<title>\l<строки>\l" fillcolor="#rrggbb" color="#rrggbb" (pos="x,y!" при positions)]`,
рёбра `n1 -> n2 [color="#rrggbb" (label="…")]`; экранирование `"`, `\`, переводов строк.
`export_svg`: `viewBox` по `bounds`, узлы (rect + шапка + строки `<text>` mono), рёбра — `<path>` по
точкам маршрута с маркером-стрелкой, цвета из темы. Пустой граф — валидный пустой документ.

## 6. Производительность

- За кадр: ноль аллокаций в стабильном состоянии (scratch-буферы в `GraphState`), O(видимых узлов +
  видимых рёбер) фигур, hit-test по видимым.
- Раскладка — синхронно при смене версии (5k узлов < 150 мс release); минимап-mesh — раз на раскладку.
- Галлеи — только для видимых узлов и только при смене bucket/тела.
- Цель демо: 3 000 узлов / 4 500 рёбер, 60 FPS при pan/zoom (release).

## 7. Тесты

`tests/layout.rs` (чистые): пустой/один узел/self-loop; ромб `a→{b,c}→d` — `b` левее `c` при
`True/False`, оба на одном слое; цикл `a→b→c→a` — ребро `c→a` reversed, маршрут левее `min_x`;
длинное ребро через 3 слоя — dummy-точки на одной x; нет наложений на случайном графе 500 узлов
(seeded LCG); детерминизм (два запуска — равные результаты); LeftRight — транспонирование
(`rect(b).min.x > rect(a).max.x`); компоненты не пересекаются; 5 000 узлов < 150 мс (release-only,
`#[ignore]` в debug).

`tests/widget.rs` (headless `Rig` с часами): рисуются только видимые (3 000 узлов, ≤ 80 rect'ов
узлов); ничего за пределами rect; клик → `clicked` + выделение; Ctrl+клик toggle; Shift+drag рамка;
LMB-drag по холсту двигает камеру; Ctrl+колесо — точка под курсором неподвижна; `focus_node` доезжает
за `anim_duration`; Tab выбирает следующий по `order`; `F` fit → все узлы внутри rect; клик по строке
→ `line_clicked` с `data`; hover спана с `key` → фон подсветки в другом узле; LOD: zoom 0.2 — ни одного
`Shape::Text` тела; галлеи не перевёрстываются без смены bucket (счётчик `#[cfg(test)]`); миникарта:
клик центрирует; DOT содержит все узлы/рёбра и экранирует кавычки; SVG начинается с `<svg`; Manual:
drag узла → `node_moved`; `max_body_lines` — футер и `expand`; удаление узла из графа чистит выделение.

Unit: `Camera` (roundtrip, zoom_at, fit), `Body` (builder, hash меняется, plain_text), `cycles`,
`crossings`.

## 8. Файлы

```
egui-graph/Cargo.toml, README.md, CHANGELOG.md
src/lib.rs            — доки, re-export
src/ids.rs            — NodeId/EdgeId, Slab
src/graph.rs          — Graph<N>, Node<N>, Edge, NodeKind, EdgeKind, NodeBuilder
src/body.rs           — Body, Span, LineMeta, LineBuilder, FontKind, hash
src/config.rs         — GraphConfig + вложенные, пресеты
src/theme.rs          — GraphTheme dark/light
src/camera.rs         — Camera (чистая)
src/state.rs          — GraphState, LayoutCache, GalleyCache, Anim, scratch
src/events.rs         — GraphEvents, ContextTarget, Hint*
src/view.rs           — GraphView<N>, NoView
src/layout/{mod,components,cycles,rank,order,coords,route}.rs
src/render/{mod,nodes,edges,grid,minimap,overlay}.rs
src/input.rs          — указатель/клавиатура/hit-test
src/export.rs         — DOT, SVG
src/listing.rs        — feature "listing"
examples/demo.rs      — CFG-демо (генератор функций с циклами/switch) + вкладка «Flow» (Manual, LeftRight)
tests/layout.rs, tests/widget.rs
```

Зависимости: `egui`, `epaint`, `emath`, `egui-mods-core`, `smol_str`, `smallvec`, `foldhash`;
опционально `egui-listing` (фича `listing`). Dev: `eframe`.

## 9. Решения, зафиксированные сознательно

- Раскладка синхронная — асинхронность (поток + «раскладываю…») добавим, когда появится граф, где
  150 мс мешают; API это не меняет (`layout_rebuilt`/`invalidate_layout`).
- Перетаскивание узла в `Layered` живёт до следующей смены версии (как в IDA); инцидентные рёбра
  перерисовываются трёхсегментным маршрутом без дорожек.
- Рёбра не интерактивны (нет hover/клика по ребру) — подсветка идёт от узлов; hit-test рёбер отложен
  до появления потребности.
- `Body` не хранит `Vec<String>` — одна арена; консьюмер, который хочет менять одну строку, пересобирает
  тело узла (`node_mut`), это дёшево.
- Пины/порты рисуются только как точки выхода рёбер; именованные порты и drag-соединение — итерация
  «редактор» (модель `ports_in/ports_out`, `from_port/to_port` уже совместима).
