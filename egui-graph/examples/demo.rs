//! Демо `egui-graph`: вкладка «CFG» — генератор функции с ветвлениями,
//! циклами и switch (тела — фейковый x86), вкладка «Flow» — редактор
//! потоков задач (Manual + LeftRight, перетаскивание). Тулбар переключает
//! направление, стиль рёбер, LOD, миникарту, анимации, пресет ввода, тему;
//! экспорт DOT/SVG — в буфер обмена.
//!
//! `cargo run -p egui-graph --example graph-demo --release`
//!
//! Отладочные переменные окружения:
//! - `GRAPH_DEMO_ZOOM=1.37` — стартовый zoom вкладки CFG (мгновенно, без
//!   анимации; входной узел в центре) — для снимков текста на заданном масштабе;
//! - `GRAPH_DEMO_FAUX=1` — не подключать жирный моноширинный шрифт: заголовки
//!   рисуются faux-bold (двойная отрисовка), как до появления реального;
//! - `GRAPH_DEMO_NOBIN=1` — моноширинные шрифты без субпиксельных корзин глифов
//!   (`FontTweak::subpixel_binning`) — сравнение чёткости;
//! - `GRAPH_DEMO_SHOT=<png>` / `GRAPH_DEMO_SCENE=…` — авто-снимок.

use std::collections::VecDeque;

use egui::{Color32, Pos2};
use egui_graph::config::{Direction, EdgeStyle, GridStyle, InputConfig, InputPreset, LayoutKind};
use egui_graph::{
    Body, ContextTarget, EdgeKind, Graph, GraphConfig, GraphState, GraphTheme, GraphView, Hint,
    NodeId, NodeKind, graph_view_with,
};

// ─── Генератор CFG ─────────────────────────────────────────────────────

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

/// Цвета токенов (как в тёмной теме листинга).
struct Pal {
    mnemonic: Color32,
    flow: Color32,
    register: Color32,
    immediate: Color32,
    address: Color32,
    symbol: Color32,
    punct: Color32,
    comment: Color32,
}

fn pal(dark: bool) -> Pal {
    if dark {
        Pal {
            mnemonic: Color32::from_rgb(220, 200, 120),
            flow: Color32::from_rgb(240, 150, 90),
            register: Color32::from_rgb(120, 190, 250),
            immediate: Color32::from_rgb(180, 220, 140),
            address: Color32::from_rgb(200, 160, 240),
            symbol: Color32::from_rgb(90, 200, 220),
            punct: Color32::from_rgb(150, 155, 170),
            comment: Color32::from_rgb(110, 130, 110),
        }
    } else {
        Pal {
            mnemonic: Color32::from_rgb(140, 100, 20),
            flow: Color32::from_rgb(200, 90, 30),
            register: Color32::from_rgb(30, 90, 190),
            immediate: Color32::from_rgb(40, 130, 60),
            address: Color32::from_rgb(120, 60, 180),
            symbol: Color32::from_rgb(20, 130, 150),
            punct: Color32::from_rgb(90, 95, 110),
            comment: Color32::from_rgb(100, 120, 100),
        }
    }
}

const REGS: &[&str] = &[
    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "r8", "r9", "eax", "ecx",
];

fn reg_key(r: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in r.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16777619);
    }
    h.max(1)
}

fn push_insn(b: &mut Body, addr: u64, rng: &mut Lcg, p: &Pal, kind: u8) {
    let mut l = b.line(addr);
    match kind {
        0 => {
            let r = rng.pick(REGS);
            let off = rng.below(0x80) * 8;
            l.mono("mov", p.mnemonic).mono("     ", p.punct);
            l.mono(r, p.register).key(reg_key(r));
            l.mono(", ", p.punct);
            l.mono("[rsp+", p.punct)
                .mono(&format!("{off:X}h"), p.immediate)
                .mono("]", p.punct);
        }
        1 => {
            let a = rng.pick(REGS);
            let bb = rng.pick(REGS);
            let m = *rng.pick(&["add", "sub", "xor", "and", "lea", "imul"]);
            l.mono(m, p.mnemonic)
                .mono(&" ".repeat(8 - m.len()), p.punct);
            l.mono(a, p.register).key(reg_key(a));
            l.mono(", ", p.punct);
            l.mono(bb, p.register).key(reg_key(bb));
        }
        2 => {
            let r = rng.pick(REGS);
            l.mono("cmp", p.mnemonic).mono("     ", p.punct);
            l.mono(r, p.register).key(reg_key(r));
            l.mono(", ", p.punct);
            l.mono(&format!("{}", rng.below(256)), p.immediate);
        }
        3 => {
            let target = 0x40_1000 + rng.below(0x4000) * 4;
            l.mono("call", p.flow).mono("    ", p.punct);
            l.mono(&format!("sub_{target:X}"), p.symbol)
                .key(reg_key(&format!("sub_{target:X}")));
            if rng.below(3) == 0 {
                l.mono("   ; ", p.punct).mono("вызов helper", p.comment);
            }
        }
        _ => {
            let r = rng.pick(REGS);
            l.mono("test", p.mnemonic).mono("    ", p.punct);
            l.mono(r, p.register).key(reg_key(r));
            l.mono(", ", p.punct);
            l.mono(r, p.register).key(reg_key(r));
        }
    }
}

/// CFG-подобный граф с ветвлениями, циклами и switch.
fn gen_cfg(n_blocks: usize, seed: u64, p: &Pal) -> Graph<u64> {
    let mut g: Graph<u64> = Graph::new();
    let mut rng = Lcg(seed);
    let mut ids: Vec<NodeId> = Vec::with_capacity(n_blocks);
    let mut addr = 0x40_1000u64;
    for i in 0..n_blocks {
        let lines = 1 + rng.below(7) as usize;
        let start = addr;
        let kind = if i == 0 {
            NodeKind::Entry
        } else {
            NodeKind::Block
        };
        let title = if i == 0 {
            "sub_401000".to_owned()
        } else {
            format!("loc_{start:X}")
        };
        let id = g
            .node_builder(start)
            .title(title)
            .subtitle(format!("{lines} insn"))
            .kind(kind)
            .body(|b| {
                for _ in 0..lines {
                    let k = rng.below(5) as u8;
                    push_insn(b, addr, &mut rng, p, k);
                    addr += 2 + rng.below(6);
                }
            })
            .finish();
        ids.push(id);
        addr += 8;
    }
    for i in 0..n_blocks {
        let r = rng.below(20);
        let next = i + 1;
        if r < 8 && next < n_blocks {
            g.connect(ids[i], ids[next], EdgeKind::Flow);
        } else if r < 14 && next < n_blocks {
            let far = (i + 2 + rng.below(6) as usize).min(n_blocks - 1);
            g.connect(ids[i], ids[far], EdgeKind::True);
            g.connect(ids[i], ids[next], EdgeKind::False);
        } else if r < 16 && i > 0 {
            let back = i - 1 - rng.below(i as u64) as usize;
            g.connect(ids[i], ids[back], EdgeKind::True);
            if next < n_blocks {
                g.connect(ids[i], ids[next], EdgeKind::False);
            }
        } else if r < 17 && next + 4 < n_blocks {
            // switch: 3–5 целей.
            let k = 3 + rng.below(3) as usize;
            for j in 0..k {
                g.connect(
                    ids[i],
                    ids[(next + j).min(n_blocks - 1)],
                    EdgeKind::Custom(j as u8),
                );
            }
        } else if r < 18 && next < n_blocks {
            g.connect(ids[i], ids[i], EdgeKind::Flow);
            g.connect(ids[i], ids[next], EdgeKind::Flow);
        } else if let Some(n) = g.node_mut(ids[i]) {
            n.kind = NodeKind::Exit;
            n.body.line(0).mono("ret", p.flow);
        }
    }
    g.set_entry(Some(ids[0]));
    g
}

// ─── Flow-граф (задачи) ────────────────────────────────────────────────

fn gen_flow(p: &Pal) -> Graph<u64> {
    let mut g: Graph<u64> = Graph::new();
    let tasks: &[(&str, &str, NodeKind, Pos2)] = &[
        (
            "Trigger",
            "cron 0 9 * * *",
            NodeKind::Entry,
            Pos2::new(40.0, 120.0),
        ),
        (
            "Fetch API",
            "GET /orders",
            NodeKind::Block,
            Pos2::new(260.0, 60.0),
        ),
        (
            "Filter",
            "status == new",
            NodeKind::Custom(1),
            Pos2::new(260.0, 200.0),
        ),
        (
            "Transform",
            "lua: map()",
            NodeKind::Custom(0),
            Pos2::new(500.0, 120.0),
        ),
        (
            "Notify",
            "slack #ops",
            NodeKind::Custom(2),
            Pos2::new(760.0, 40.0),
        ),
        (
            "Store",
            "sqlite orders.db",
            NodeKind::Exit,
            Pos2::new(760.0, 200.0),
        ),
    ];
    let mut ids = Vec::new();
    for (title, sub, kind, pos) in tasks {
        let id = g
            .node_builder(0)
            .title(*title)
            .subtitle(*sub)
            .kind(*kind)
            .pos(*pos)
            .body(|b| {
                b.line(1).ui("status: ", p.punct).ui("ok", p.immediate);
                b.line(2)
                    .ui("last run: ", p.punct)
                    .ui("09:00:03", p.address);
                b.line(3).mono("retries = ", p.punct).mono("3", p.immediate);
            })
            .finish();
        ids.push(id);
    }
    g.connect(ids[0], ids[1], EdgeKind::Flow);
    g.connect(ids[0], ids[2], EdgeKind::Flow);
    g.connect(ids[1], ids[3], EdgeKind::True);
    g.connect(ids[2], ids[3], EdgeKind::False);
    g.connect(ids[3], ids[4], EdgeKind::Flow);
    g.connect(ids[3], ids[5], EdgeKind::Flow);
    g.connect(ids[5], ids[2], EdgeKind::Custom(3));
    g.set_entry(Some(ids[0]));
    g
}

// ─── Приложение ────────────────────────────────────────────────────────

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Cfg,
    Flow,
}

struct Hints;
impl GraphView<u64> for Hints {
    fn hint(&self, node: &egui_graph::Node<u64>, line: Option<usize>, out: &mut Hint) -> bool {
        out.title(node.title.as_str());
        match line {
            Some(l) => {
                if let Some(lr) = node.body.line_ref(l) {
                    out.text(format!("{:#X}: {}", lr.meta.data, lr.text));
                    out.dim("клик — перейти в листинг");
                }
            }
            None => {
                out.text(format!("{} строк", node.body.line_count()));
                if let Some(s) = &node.subtitle {
                    out.dim(s.as_str());
                }
            }
        }
        true
    }
}

struct App {
    tab: Tab,
    cfg_graph: Graph<u64>,
    flow_graph: Graph<u64>,
    cfg_state: GraphState,
    flow_state: GraphState,
    cfg: GraphConfig,
    flow_cfg: GraphConfig,
    /// Выбранные раскладки ввода (в `InputConfig` их больше не хранится).
    cfg_preset: InputPreset,
    flow_preset: InputPreset,
    theme: GraphTheme,
    dark: bool,
    seed: u64,
    blocks: usize,
    frame_times: VecDeque<f32>,
    status: String,
    context: Option<(ContextTarget, Pos2)>,
    /// Авто-снимок (env `GRAPH_DEMO_SHOT=<png>`, `GRAPH_DEMO_SCENE=cfg|zoom|select|flow|light`).
    shot: Option<Shot>,
    /// Подключён реальный жирный моноширинный шрифт (иначе faux-bold).
    real_bold: bool,
    /// Стартовый zoom из `GRAPH_DEMO_ZOOM` (применяется один раз).
    zoom_env: Option<f32>,
    frames: u32,
}

/// Снимок изнутри приложения — без активации окна (GL-контент перекрытого
/// окна не попадает на экран). PNG пишется мини-энкодером без зависимостей.
struct Shot {
    path: String,
    scene: String,
    frame: u32,
    requested: bool,
}

impl App {
    /// `GRAPH_DEMO_ZOOM`: через несколько кадров (раскладка готова) ставит
    /// камеру CFG на заданный zoom с входным узлом в центре — без анимации.
    fn apply_zoom_env(&mut self) {
        self.frames += 1;
        if self.frames < 40 {
            return;
        }
        let Some(zoom) = self.zoom_env.take() else {
            return;
        };
        let Some(entry) = self.cfg_graph.entry() else {
            return;
        };
        let Some(r) = self.cfg_state.position(entry) else {
            return;
        };
        let local = self.cfg_state.canvas().size() * 0.5;
        let offset = local - r.center().to_vec2() * zoom;
        self.cfg_state.camera_mut().set(offset, zoom);
    }

    fn shot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else {
            return;
        };
        shot.frame += 1;
        if shot.frame == 2 {
            match shot.scene.as_str() {
                "flow" => self.tab = Tab::Flow,
                "light" => {
                    self.dark = false;
                    self.theme = make_theme(false, self.real_bold);
                    let p = pal(false);
                    self.cfg_graph = gen_cfg(self.blocks, self.seed, &p);
                    self.flow_graph = gen_flow(&p);
                }
                _ => {}
            }
        }
        if shot.frame == 20 && shot.scene == "zoom" {
            // Крупный план на входном узле.
            if let Some(e) = self.cfg_graph.entry() {
                self.cfg_state.focus_node(e);
                self.cfg_state.camera_mut().set_zoom_immediate(
                    1.0,
                    Pos2::new(700.0, 400.0),
                    0.05,
                    4.0,
                );
            }
        }
        if shot.frame == 20 && shot.scene == "select" {
            // Выделение + фокус на узле: свечение и подсветка инцидентных рёбер.
            let ids: Vec<NodeId> = self.cfg_graph.nodes().map(|(id, _)| id).collect();
            if let Some(id) = ids.get(5) {
                self.cfg_state.focus_node(*id);
                self.cfg_state.camera_mut().set_zoom_immediate(
                    0.8,
                    Pos2::new(700.0, 400.0),
                    0.05,
                    4.0,
                );
            }
        }
        // Снимок по времени (демо идёт на сотнях FPS): даём анимациям
        // доехать.
        if shot.frame > 60 && ctx.input(|i| i.time) > 1.5 && !shot.requested {
            shot.requested = true;
            let (path, done) = (shot.path.clone(), ctx.clone());
            ctx.request_screenshot(move |img| {
                let png = encode_png(img.width(), img.height(), img.as_raw());
                match std::fs::write(&path, png) {
                    Ok(()) => eprintln!("screenshot saved: {path}"),
                    Err(e) => eprintln!("screenshot failed: {e}"),
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
        }
    }

    fn new(real_bold: bool) -> Self {
        let p = pal(true);
        let mut cfg = GraphConfig::default();
        cfg.stats_overlay = true;
        cfg.edge_labels = true;
        // Колесо в CFG зумит (как в Flow). MMB-drag панит. Классический
        // Disassembler-preset (IDA/Binary Ninja) оставляет колесо для
        // вертикального скролла — здесь этого не хочется, ставим явно.
        cfg.input.wheel_zooms = true;
        // Демо показывает перетаскивание узлов (в библиотеке — opt-in).
        cfg.input.node_drag = true;
        let mut flow_cfg = GraphConfig::default();
        flow_cfg.layout.kind = LayoutKind::Manual;
        flow_cfg.layout.direction = Direction::LeftRight;
        flow_cfg.layout.edge_style = EdgeStyle::Curved;
        flow_cfg.input = InputConfig::preset(InputPreset::Editor);
        flow_cfg.input.node_drag = true;
        flow_cfg.input.snap_to_grid = Some(8.0);
        flow_cfg.grid = GridStyle::Lines;
        flow_cfg.minimap.show = false;
        Self {
            tab: Tab::Cfg,
            cfg_graph: gen_cfg(120, 7, &p),
            flow_graph: gen_flow(&p),
            cfg_state: GraphState::new(),
            flow_state: GraphState::new(),
            cfg,
            flow_cfg,
            cfg_preset: InputPreset::Disassembler,
            flow_preset: InputPreset::Editor,
            theme: make_theme(true, real_bold),
            dark: true,
            seed: 7,
            blocks: 120,
            frame_times: VecDeque::new(),
            status: String::new(),
            context: None,
            shot: std::env::var("GRAPH_DEMO_SHOT").ok().map(|path| Shot {
                path,
                scene: std::env::var("GRAPH_DEMO_SCENE").unwrap_or_default(),
                frame: 0,
                requested: false,
            }),
            real_bold,
            zoom_env: std::env::var("GRAPH_DEMO_ZOOM")
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|z| z.is_finite() && *z > 0.0),
            frames: 0,
        }
    }

    fn regenerate(&mut self) {
        self.cfg_graph = gen_cfg(self.blocks, self.seed, &pal(self.dark));
        self.cfg_state.reset();
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Cfg, "CFG");
            ui.selectable_value(&mut self.tab, Tab::Flow, "Flow");
            ui.separator();
            let is_cfg = self.tab == Tab::Cfg;
            let mut regen = false;
            if is_cfg {
                ui.label("блоков:");
                let mut b = self.blocks as u32;
                if ui
                    .add(egui::DragValue::new(&mut b).range(1..=5000).speed(5))
                    .changed()
                {
                    self.blocks = b as usize;
                }
                ui.label("seed:");
                ui.add(egui::DragValue::new(&mut self.seed).speed(1));
                if ui
                    .button(format!(
                        "{} перегенерировать",
                        egui_icons::icons::ICON_REFRESH.codepoint
                    ))
                    .clicked()
                {
                    regen = true;
                }
                ui.separator();
            }
            if regen {
                self.regenerate();
            }
            let (cfg, preset) = if is_cfg {
                (&mut self.cfg, &mut self.cfg_preset)
            } else {
                (&mut self.flow_cfg, &mut self.flow_preset)
            };
            if ui
                .button(format!(
                    "{} Fit (F)",
                    egui_icons::icons::ICON_FIT_SCREEN.codepoint
                ))
                .clicked()
            {
                if is_cfg {
                    self.cfg_state.fit_all();
                } else {
                    self.flow_state.fit_all();
                }
            }
            egui::ComboBox::from_label("направление")
                .selected_text(direction_label(cfg.layout.direction))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut cfg.layout.direction,
                        Direction::TopDown,
                        direction_label(Direction::TopDown),
                    );
                    ui.selectable_value(
                        &mut cfg.layout.direction,
                        Direction::LeftRight,
                        direction_label(Direction::LeftRight),
                    );
                });
            egui::ComboBox::from_label("рёбра")
                .selected_text(format!("{:?}", cfg.layout.edge_style))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut cfg.layout.edge_style,
                        EdgeStyle::Orthogonal,
                        "Orthogonal",
                    );
                    ui.selectable_value(&mut cfg.layout.edge_style, EdgeStyle::Curved, "Curved");
                    ui.selectable_value(
                        &mut cfg.layout.edge_style,
                        EdgeStyle::Straight,
                        "Straight",
                    );
                });
            egui::ComboBox::from_label("ввод")
                .selected_text(format!("{preset:?}"))
                .show_ui(ui, |ui| {
                    for (p, label) in [
                        (InputPreset::Disassembler, "Disassembler"),
                        (InputPreset::Editor, "Editor"),
                    ] {
                        if ui.selectable_label(*preset == p, label).clicked() {
                            *preset = p;
                            cfg.input = InputConfig::preset(p);
                            cfg.input.node_drag = true;
                        }
                    }
                });
            ui.checkbox(&mut cfg.minimap.show, "миникарта");
            ui.checkbox(&mut cfg.animate_layout, "анимации");
            ui.checkbox(&mut cfg.dim_unrelated, "приглушать");
            ui.checkbox(&mut cfg.edge_labels, "T/F");
            ui.checkbox(&mut cfg.stats_overlay, "статистика");
            // Пульсация: чекбокс включает/выключает `cfg.pulse_all` +
            // подтягивает `PulseConfig::default()` в кадре без него.
            let mut pulse = cfg.pulse.is_some() && cfg.pulse_all;
            if ui.checkbox(&mut pulse, "пульс").changed() {
                cfg.pulse = pulse.then(egui_graph::PulseConfig::default);
                cfg.pulse_all = pulse;
            }
            let lod_default = egui_graph::config::LodConfig::default();
            let mut lod = cfg.lod.text_min_px > 0.0;
            if ui.checkbox(&mut lod, "LOD").changed() {
                cfg.lod.text_min_px = if lod { lod_default.text_min_px } else { 0.0 };
                cfg.lod.header_min_px = if lod { lod_default.header_min_px } else { 0.0 };
            }
            let mut limit = cfg.layout.max_body_lines.is_some();
            if ui.checkbox(&mut limit, "лимит строк").changed() {
                cfg.layout.max_body_lines = limit.then_some(4);
            }
            if ui.checkbox(&mut self.dark, "тёмная").changed() {
                self.theme = make_theme(self.dark, self.real_bold);
                let p = pal(self.dark);
                self.cfg_graph = gen_cfg(self.blocks, self.seed, &p);
                self.flow_graph = gen_flow(&p);
            }
            ui.separator();
            if ui.button("Копировать DOT").clicked() {
                let (g, st, c) = if is_cfg {
                    (&self.cfg_graph, &self.cfg_state, &self.cfg)
                } else {
                    (&self.flow_graph, &self.flow_state, &self.flow_cfg)
                };
                let s = egui_graph::export_dot(g, Some(st), c, &self.theme, &Default::default());
                ui.ctx().copy_text(s);
                self.status = "DOT скопирован".into();
            }
            if ui.button("Копировать SVG").clicked() {
                let (g, st, c) = if is_cfg {
                    (&self.cfg_graph, &self.cfg_state, &self.cfg)
                } else {
                    (&self.flow_graph, &self.flow_state, &self.flow_cfg)
                };
                let s = egui_graph::export_svg(g, st, c, &self.theme);
                ui.ctx().copy_text(s);
                self.status = "SVG скопирован".into();
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint();
        self.apply_zoom_env();
        self.shot_tick(ui.ctx());
        let dt = ui.input(|i| i.unstable_dt);
        self.frame_times.push_back(dt);
        while self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        let avg = self.frame_times.iter().sum::<f32>() / self.frame_times.len().max(1) as f32;
        let fps = if avg > 0.0 { 1.0 / avg } else { 0.0 };

        egui::Panel::top("tb").show(ui, |ui| {
            self.toolbar(ui);
        });
        egui::Panel::bottom("sb").show(ui, |ui| {
            ui.horizontal(|ui| {
                let st = if self.tab == Tab::Cfg {
                    &self.cfg_state
                } else {
                    &self.flow_state
                };
                let s = st.stats();
                ui.label(format!(
                    "{fps:.0} FPS · раскладка {:.1} мс · галлей {} · видно {} узлов / {} рёбер",
                    s.last_layout_ms, s.galleys_built, s.nodes_visible, s.edges_visible
                ));
                ui.separator();
                ui.label(
                    "LMB-drag — pan · Shift+LMB — рамка · Ctrl+колесо — zoom · Tab — по узлам · F — fit · Ctrl+C — копия",
                );
                ui.separator();
                ui.label(&self.status);
            });
        });
        let events = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| match self.tab {
                Tab::Cfg => graph_view_with(
                    ui,
                    egui::Id::unique("cfg"),
                    &self.cfg_graph,
                    &Hints,
                    &self.cfg,
                    &self.theme,
                    &mut self.cfg_state,
                ),
                Tab::Flow => graph_view_with(
                    ui,
                    egui::Id::unique("flow"),
                    &self.flow_graph,
                    &Hints,
                    &self.flow_cfg,
                    &self.theme,
                    &mut self.flow_state,
                ),
            })
            .inner;

        if let Some((id, line, data)) = events.line_clicked {
            self.status = format!("строка {line} узла {id}: {data:#X}");
        } else if let Some(id) = events.double_clicked {
            self.status = format!("двойной клик: {id}");
        } else if let Some(id) = events.activated {
            self.status = format!("Enter: {id}");
        }
        if events.delete_requested {
            self.status = "Delete: удаление — на стороне приложения".into();
        }
        for (id, pos) in &events.node_moved {
            if self.tab == Tab::Flow
                && let Some(n) = self.flow_graph.node_mut(*id)
            {
                n.pos = Some(*pos);
            }
        }
        if let Some(c) = events.context {
            self.context = Some(c);
        }
        if let Some((target, pos)) = self.context {
            let mut open = true;
            egui::Area::new(egui::Id::unique("ctx"))
                .fixed_pos(pos)
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        match target {
                            ContextTarget::Node(id) => {
                                ui.label(format!("Узел {id}"));
                                if ui.button("Фокус").clicked() {
                                    if self.tab == Tab::Cfg {
                                        self.cfg_state.focus_node(id);
                                    } else {
                                        self.flow_state.focus_node(id);
                                    }
                                    open = false;
                                }
                            }
                            ContextTarget::Canvas => {
                                ui.label("Холст");
                                if ui.button("Fit").clicked() {
                                    self.cfg_state.fit_all();
                                    self.flow_state.fit_all();
                                    open = false;
                                }
                            }
                        }
                        if ui.button("Закрыть").clicked() {
                            open = false;
                        }
                    });
                });
            // Закрыть: кнопка, Esc или клик вне попапа.
            let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                && !ui
                    .ctx()
                    .read_response(egui::Id::unique("ctx"))
                    .is_some_and(|r| r.contains_pointer());
            if !open || ui.input(|i| i.key_pressed(egui::Key::Escape)) || clicked_outside {
                self.context = None;
            }
        }
    }
}

/// Подпись направления раскладки: стрелка — значок egui-icons.
fn direction_label(d: Direction) -> String {
    use egui_icons::icons::{ICON_ARROW_DOWNWARD, ICON_ARROW_FORWARD};
    match d {
        Direction::TopDown => format!("{} сверху вниз", ICON_ARROW_DOWNWARD.codepoint),
        Direction::LeftRight => format!("{} слева направо", ICON_ARROW_FORWARD.codepoint),
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1400.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-graph demo",
        opts,
        Box::new(|cc| {
            let real_bold =
                install_system_fonts(&cc.egui_ctx) && std::env::var_os("GRAPH_DEMO_FAUX").is_none();
            egui_icons::install(&cc.egui_ctx);
            Ok(Box::new(App::new(real_bold)))
        }),
    )
}

/// Имя семейства жирного моноширинного шрифта демо.
const BOLD_FAMILY: &str = "graph_mono_bold";

/// Тема демо; `real_bold` — заголовки реальным жирным шрифтом, а не faux-bold.
fn make_theme(dark: bool, real_bold: bool) -> GraphTheme {
    let mut t = if dark {
        GraphTheme::dark()
    } else {
        GraphTheme::light()
    };
    if real_bold {
        t.font_bold = Some(egui::FontFamily::Name(BOLD_FAMILY.into()));
    }
    t
}

/// В sfnt есть таблица `fvar` (шрифт с переменными осями, напр. Cascadia).
fn has_fvar(data: &[u8]) -> bool {
    let Some(n) = data
        .get(4..6)
        .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
    else {
        return false;
    };
    (0..n).any(|i| data.get(12 + i * 16..16 + i * 16) == Some(b"fvar".as_slice()))
}

/// Системные шрифты Windows: Segoe UI + Cascadia Mono/Consolas. Возвращает
/// `true`, если удалось подключить реальный жирный моноширинный шрифт
/// (семейство [`BOLD_FAMILY`]): та же переменная гарнитура с `wght=700` либо
/// парный `consolab.ttf`. Нет файлов — умолчания egui и faux-bold; демо
/// остаётся рабочим на любой системе.
fn install_system_fonts(ctx: &egui::Context) -> bool {
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    let prop: &[(&str, &str)] = &[
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
    ];
    // (имя, регулярный файл, парный жирный файл).
    let mono: &[(&str, &str, Option<&str>)] = &[
        ("cascadia", "C:/Windows/Fonts/CascadiaMono.ttf", None),
        (
            "consolas",
            "C:/Windows/Fonts/consola.ttf",
            Some("C:/Windows/Fonts/consolab.ttf"),
        ),
    ];
    for (name, path) in prop {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                (*name).to_owned(),
                Arc::new(egui::FontData::from_owned(data)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, (*name).to_owned());
            break;
        }
    }
    let mut real_bold = false;
    // `GRAPH_DEMO_NOBIN=1`: без субпиксельных корзин позиций глифов (каждый
    // глиф ложится на целый пиксель) — для сравнения чёткости.
    let base_tweak = egui::FontTweak {
        subpixel_binning: std::env::var_os("GRAPH_DEMO_NOBIN").map(|_| false),
        ..Default::default()
    };
    for (name, path, bold_path) in mono {
        let Ok(data) = std::fs::read(path) else {
            continue;
        };
        let bold = if has_fvar(&data) {
            // Переменный шрифт: жирное начертание — ось `wght`.
            let tweak = egui::FontTweak {
                coords: egui::epaint::text::VariationCoords::new([(b"wght", 700.0)]),
                ..base_tweak.clone()
            };
            Some(egui::FontData::from_owned(data.clone()).tweak(tweak))
        } else {
            bold_path
                .and_then(|p| std::fs::read(p).ok())
                .map(|d| egui::FontData::from_owned(d).tweak(base_tweak.clone()))
        };
        fonts.font_data.insert(
            (*name).to_owned(),
            Arc::new(egui::FontData::from_owned(data).tweak(base_tweak.clone())),
        );
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, (*name).to_owned());
        if let Some(bold) = bold {
            let bold_name = format!("{name}_bold");
            fonts.font_data.insert(bold_name.clone(), Arc::new(bold));
            // Запасные — всё моноширинное семейство (регулярный Cascadia/
            // Consolas, затем умолчания egui: Hack, эмодзи и т.д.), чтобы
            // глифы вне жирного шрифта не пропадали в заголовках.
            let mut family = vec![bold_name];
            family.extend(
                fonts
                    .families
                    .get(&egui::FontFamily::Monospace)
                    .cloned()
                    .unwrap_or_default(),
            );
            fonts
                .families
                .insert(egui::FontFamily::Name(BOLD_FAMILY.into()), family);
            real_bold = true;
        }
        break;
    }
    ctx.set_fonts(fonts);
    real_bold
}

// ─── Мини-PNG (RGBA8, zlib stored) — только для авто-снимков ───────────

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

fn encode_png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    // Скан-линии с фильтром 0.
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w * 4..(y + 1) * w * 4]);
    }
    // zlib: stored-блоки по 65535 байт.
    let mut z = vec![0x78, 0x01];
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        z.push(u8::from(i + 1 == chunks.len()));
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &z);
    png_chunk(&mut out, b"IEND", &[]);
    out
}
