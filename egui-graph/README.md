# egui-graph

Универсальный движок графов для egui 0.36: слоистая раскладка (Sugiyama) с ортогональным
роутингом рёбер, камера с плавным zoom к курсору, выделение, перетаскивание узлов, клавиатурная
навигация, миникарта, LOD и кэш галлей по ступеням zoom, анимации перестроения и фокусировки,
экспорт DOT/SVG.

Первый потребитель — панель Graph (CFG) дизассемблера: узел = базовый блок, тело — строки листинга
(адаптер `egui-listing` под фичей `listing`). Второй — редактор потоков задач
(`LayoutKind::Manual` + `Direction::LeftRight`, пресет ввода `Editor`). Крейт **ничего не знает о
дизассемблере**: тело узла — «богатые строки» из спанов с цветом, шрифтом и ключом подсветки.

Дизайн: `docs/superpowers/specs/2026-09-19-egui-graph-design.md`.

## Быстрый старт

```rust
use egui_graph::{Graph, GraphConfig, GraphState, GraphTheme, EdgeKind, NodeKind, graph_view};

let mut g: Graph<u64> = Graph::new();            // payload — что угодно (адрес, id задачи)
let a = g.node_builder(0x401000)
    .title("sub_401000").subtitle("3 insn").kind(NodeKind::Entry)
    .body(|b| {
        b.line(0x401000).mono("mov", mn).mono("  rax, ", p).mono("[rsp+28h]", imm);
        b.line(0x401004).mono("test", mn).mono(" rax, rax", p).key(0x7A5); // ключ подсветки
    })
    .finish();
let b = g.node_builder(0x401010).title("loc_401010").kind(NodeKind::Exit).finish();
g.connect(a, b, EdgeKind::True);

// В кадре:
let events = graph_view(ui, egui::Id::new("cfg"), &g, &cfg, &theme, &mut state);
if let Some((node, line, addr)) = events.line_clicked { /* переход в листинг по addr */ }
```

Состояние (`GraphState`) живёт у вас между кадрами; граф — ваши данные, виджет его не мутирует.
Любое изменение графа увеличивает `graph.version()` — виджет пересобирает раскладку сам.

## Модель

| Тип | Что это |
|---|---|
| `Graph<N>` | slab узлов и рёбер с генерационными `NodeId`/`EdgeId`; `entry` — корень раскладки; `version` |
| `Node<N>` | `payload`, `title`, `subtitle`, `kind` (`Block/Entry/Exit/Custom(u8)`), `color`, `body`, `pos` (для Manual), `ports_in/out` |
| `Edge` | `from/to`, `from_port/to_port`, `kind` (`Flow/True/False/Custom(u8)`), `label`, `color` |
| `Body` | одна текстовая арена + спаны (`color`, `font: Mono/Ui/Bold`, `key`) + строки (`data: u64`, `dim`) |
| `GraphView<N>` | хуки: `hint` (tooltip), `paint_extra` (дорисовка поверх узла), `can_move`, `node_size_hint` |

`key` спана — «одинаковые токены»: наведение на спан подсвечивает все спаны с тем же ключом во всех
видимых узлах (symbol-highlight IDA). `data` строки возвращается в `line_clicked`/`hovered_line`.

## Раскладка (`LayoutKind::Layered`)

1. Компоненты связности — отдельно, упаковка слева направо (`component_gap`).
2. Циклы: DFS от `entry`; рёбра к вершинам на стеке — обратные; петли — отдельно.
3. Слои: longest path — обе ветви условного перехода под родителем.
4. Dummy-узлы для длинных рёбер; порядок в слое: DFS-штампы (`True` левее `False`) →
   barycenter-свипы + transpose, лучший порядок сохраняется (`crossing_sweeps`).
5. X — Brandes–Köpf (4 выравнивания, балансировка) с учётом ширин: длинные рёбра прямые.
6. Роутинг: порты по нижней/верхней грани (по x целей), горизонтальные сегменты — по **дорожкам**
   в зазорах между слоями (жадная раскраска интервалов, «влево» выше «вправо»), зазор растёт на число
   дорожек; **обратные рёбра** — во внешнем канале слева (как в IDA), петли — справа от узла;
   углы скруглены (`edge_radius`), `EdgeStyle::Curved` — максимальное скругление, `Straight` — отрезок.
7. `Direction::LeftRight` — раскладка транспонируется (порты на боковых гранях).

`LayoutKind::Manual` — позиции из `Node::pos` (нет позиции — сетка), маршруты — трёхсегментные;
цель выше источника — обход боковым коридором с меньшим числом чужих узлов на пути.

5 000 узлов / 8 000 рёбер — < 60 мс в release (`cargo test --release -- --ignored`).

## Ввод

Пресеты `InputConfig::preset(..)`:

| | Disassembler (по умолчанию) | Editor |
|---|---|---|
| LMB-drag по холсту | pan | рамка выделения |
| Shift+LMB-drag | рамка | рамка |
| MMB / Space+LMB | pan | pan |
| колесо | скролл (Shift — по x) | zoom к курсору |
| Ctrl+колесо / пинч | zoom к курсору | zoom к курсору |

Узел: клик — выбор, Ctrl — toggle, Shift — добавить, drag — перемещение всей выборки
(`snap_to_grid`), двойной клик и ПКМ — события. Клик по футеру «… +N» раскрывает обрезанное тело
(`max_body_lines`).

Клавиатура при фокусе: `←↑→↓` pan (Shift ×5), `+`/`-`/`0` zoom, `F`/Home fit, Esc — снять выделение,
Ctrl+A, Tab/Shift+Tab — по узлам в порядке раскладки с фокусировкой, Enter — `activated`,
Delete — `delete_requested`, Ctrl+C — текст выбранных узлов в буфер.

События `GraphEvents`: `clicked`, `double_clicked`, `activated`, `line_clicked`, `hovered`,
`hovered_line`, `context: (Node|Canvas, pos)`, `selection_changed`, `node_moved`,
`delete_requested`, `viewport_changed`, `layout_rebuilt`, `shown`.

`GraphState`: `select/select_only/toggle/clear_selection/selected`, `focus_node` (анимированно),
`fit_all`, `position/set_position`, `expand`, `invalidate_layout`, `layout_bounds`, `layout_order`,
`screen_to_graph/graph_to_screen`, `camera()/camera_mut()`, `stats()`, `reset()`.

## Отрисовка, LOD, кэш

- Узел: скруглённый прямоугольник, шапка с полосой вида/цвета, `title` (bold), `subtitle` справа,
  строки тела; hover строки, подсветка ключей, футер «… +N»; выбранный — рамка + свечение;
  при наведении инцидентные рёбра толще со свечением, остальное приглушается (`dim_unrelated`).
- Галлеи кэшируются по `(узел, bucket zoom)` (`lod.zoom_buckets` = 16 ступеней на единицу zoom),
  во время анимации камеры берётся ближайший имеющийся bucket и масштабируется трансформом —
  перевёрстки на каждый кадр нет. Вытеснение LRU (180 кадров / 8 192 строк).
- LOD: ниже `text_min_zoom` тело — полоски-строки, ниже `header_min_zoom` — заливка цветом вида,
  ниже `arrows_min_zoom` — без стрелок/подписей.
- Culling: слои — бинарный поиск по главной оси; рёбра — по bbox. Кадр — O(видимых).
- Анимации: перестроение (узлы едут, рёбра проявляются), `focus_node`/`fit_all` (ease-out),
  плавный zoom (`zoom_smoothing`). Всё отключается `anim_duration = 0` / `animate_layout = false`.
- Миникарта: узлы одним mesh (пересборка только при смене раскладки), рёбра, viewport-рамка,
  клик/drag — переход; скрывается, когда граф помещается целиком.

## Экспорт

`export_dot(graph, Some(&state), &cfg, &theme, &DotOptions::default())` — Graphviz с `rankdir`,
цветами темы, телами узлов (`\l`) и `pos="x,y!"`; `export_svg(graph, &state, &cfg, &theme)` — узлы,
строки со спанами (`<tspan>`), маршруты рёбер как `<path>`, стрелки.

## Фича `listing`

```toml
egui-graph = { path = "../egui-custom-mods/egui-graph", features = ["listing"] }
```

`Body::push_listing_line(&line, &listing_theme, &listing_cfg, &mut scratch)` — строка листинга с
паддингом мнемоники/комментария из `compose_code`, цветами `ListingTheme::color_for` и ключами
подсветки токенов; `From<&egui_listing::Hint> for Hint`; `GraphTheme::from_listing(&ListingTheme)`.

## Демо

`cargo run -p egui-graph --example graph-demo --release` — вкладки CFG (генератор функции с
ветвлениями, циклами, switch, петлями; до 5 000 блоков) и Flow (задачи, Manual + LeftRight, drag).
Тулбар: направление, стиль рёбер, пресет ввода, миникарта, анимации, приглушение, T/F, LOD, лимит
строк, тема, экспорт в буфер. `GRAPH_DEMO_SHOT=<png> GRAPH_DEMO_SCENE=cfg|zoom|select|flow|light` —
снимок изнутри приложения (без активации окна).

## Тесты

`tests/layout.rs` — чистая раскладка: пустой/один/петля, ромб (True левее False, один слой,
родитель по центру), цикл (обратное ребро во внешнем канале), длинное ребро (dummy прямые, не сквозь
узлы), без наложений на 300 случайных, детерминизм, LeftRight, компоненты, Manual, удалённые узлы,
бенч 5 000 (`--ignored`). `tests/widget.rs` — headless-кадры: culling, clip, LOD, кэш галлей и
раскладки, клики/Ctrl/Shift, строки и `data`, pan/рамка, zoom к курсору, клавиатура (Tab/F/Enter/
Delete/Ctrl+C/Esc), drag узла, ПКМ/двойной клик, подсветка рёбер и ключей, анимация перестроения,
tooltip, миникарта, пресет Editor, экспорт, `focus_node`.

## Решения и ограничения (v1)

- Раскладка синхронная при смене версии (5k узлов — десятки мс); асинхронный режим — когда появится
  граф, где это мешает; API не изменится (`layout_rebuilt`, `invalidate_layout`).
- Перетаскивание узла в `Layered` живёт до следующей смены версии (как в IDA); инцидентные рёбра
  перерисовываются простым маршрутом без дорожек.
- Рёбра не интерактивны (нет hover/клика по ребру) — подсветка идёт от узлов.
- `Bold` без зарегистрированного `theme.font_bold` — faux-bold (двойная отрисовка) только в
  заголовке; в теле рисуется как `Mono`.
- `Body` — одна арена: изменение одной строки = пересборка тела узла (`node_mut`), это дёшево.
- Пины/именованные порты и drag-соединение — итерация «редактор»; модель (`ports_in/out`,
  `from_port/to_port`) уже совместима.
- `Shape::Path` требует `Vec<Pos2>` — одна аллокация на видимое ребро за кадр (остальной кадр без
  аллокаций).
