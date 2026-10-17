//! Демо `egui-vtree`: 500 корней × 3 уровня, мультиколонки, CellKind
//! (Text/Icon/Checkbox/Button), инлайн-редактирование имени, сортировка
//! братьев кликом по заголовку, фильтр с видимыми предками, FPS-метр.
//!
//! Drag & drop (флажок «drag & drop»): узлы переносятся внутри дерева
//! (перед/внутрь/после, «внутрь» — только в модули и классы) и в таблицу
//! «Свободные» справа и обратно — через общий payload `RowDragPayload`,
//! без посредника между виджетами.

use eframe::egui;
use eframe::egui::{Color32, FontId, Id};
use egui_vtable::{
    Align, CellKind, CellTextSpan, ColumnDef, DropPosition, MeterValue, RowDragPayload, Selection,
    Sizing, TableConfig, TableRow, TableState, TableTheme, virtual_table,
};
use egui_vtree::{NodeId, TreeArena, TreeConfig, TreeNode, TreeState, dragged_nodes, virtual_tree};

const TREE_ID: &str = "demo_tree";
const FREE_ID: &str = "demo_free";

struct Item {
    name: String,
    size: u64,
    checked: bool,
    /// Модуль/класс — принимает детей сбросом «внутрь»; метод — лист.
    container: bool,
}

impl TreeNode for Item {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => out.push_str(&self.name),
            1 => {
                let _ = write!(out, "{}", self.size);
            }
            2 => {} // checkbox — текст не нужен
            3 => out.push_str(egui_icons::icons::ICON_PLAY_ARROW.codepoint),
            4 => out.push_str("Open"),
            5 => {
                let _ = write!(out, "{:.1}%", self.size as f64 / 7.0);
            }
            _ => {}
        }
    }

    fn cell_kind(&self, col: usize) -> CellKind {
        match col {
            2 => CellKind::Checkbox(self.checked),
            3 => CellKind::Icon,
            4 => CellKind::Button,
            5 => CellKind::Meter {
                value: MeterValue::Range {
                    value: self.size as f64,
                    min: 0.0,
                    max: 700.0,
                },
                glyph: None,
                colors: None,
            },
            _ => CellKind::Text,
        }
    }

    fn cell_spans(&self, col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
        if col == 0 {
            let prefix = self.name.find('_').map_or(self.name.len(), |i| i + 1);
            out.push(CellTextSpan {
                range: 0..prefix,
                color: Some(Color32::GOLD),
            });
            out.push(CellTextSpan {
                range: prefix..self.name.len(),
                color: Some(Color32::LIGHT_BLUE),
            });
        }
    }

    fn cell_editable(&self, col: usize) -> bool {
        col == 0 // Name редактируется
    }

    // Сортировка кликом по заголовку: братья внутри каждого родителя.
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering {
        match col {
            0 => self.name.cmp(&other.name),
            1 | 5 => self.size.cmp(&other.size),
            2 => self.checked.cmp(&other.checked),
            _ => std::cmp::Ordering::Equal,
        }
    }

    // Фильтр: совпавшие узлы + их предки (раскрыты автоматически).
    fn matches(&self, needle: &str) -> bool {
        self.name.contains(needle)
    }

    // «Внутрь» — только в контейнеры (у листа середина строки делится на
    // «перед»/«после»).
    fn accepts_children(&self) -> bool {
        self.container
    }
}

/// Строка таблицы «Свободные» — узлы, вынесенные из дерева.
struct Free {
    name: String,
    size: u64,
}

impl TableRow for Free {
    fn cell(&self, col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        match col {
            0 => out.push_str(&self.name),
            _ => {
                let _ = write!(out, "{}", self.size);
            }
        }
    }
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering {
        match col {
            0 => self.name.cmp(&other.name),
            _ => self.size.cmp(&other.size),
        }
    }
    fn matches(&self, needle: &str) -> bool {
        self.name.contains(needle)
    }
}

struct App {
    /// Непрерывная перерисовка разрешена только в явном режиме замеров.
    benchmark: bool,
    /// Явно подтверждаемое восстановление прерванной правки.
    recovery: Option<(String, String)>,
    copy_status: Option<String>,
    arena: TreeArena<Item>,
    cols: Vec<ColumnDef>,
    cfg: TreeConfig,
    theme: TableTheme,
    state: TreeState,
    frame_times: std::collections::VecDeque<f32>,
    last_click: Option<(NodeId, usize)>,
    filter: String,
    /// Таблица «Свободные» — вторая сторона переноса.
    free: Vec<Free>,
    free_version: u64,
    free_cols: Vec<ColumnDef>,
    free_cfg: TableConfig,
    free_state: TableState,
    /// Drag & drop включён (оба виджета — источник и цель).
    dnd: bool,
}

impl App {
    fn new() -> Self {
        let mut arena: TreeArena<Item> = TreeArena::new();
        for i in 0..500 {
            let root = arena.add_root(Item {
                name: format!("module_{i:03}"),
                size: 0,
                checked: false,
                container: true,
            });
            for j in 0..8 {
                let sub = arena
                    .add_child(
                        root,
                        Item {
                            name: format!("class_{j:02}"),
                            size: (j * 100) as u64,
                            checked: false,
                            container: true,
                        },
                    )
                    .unwrap();
                for k in 0..3 {
                    let _leaf = arena
                        .add_child(
                            sub,
                            Item {
                                name: format!("method_{k}"),
                                size: (k * 10) as u64,
                                checked: false,
                                container: false,
                            },
                        )
                        .unwrap();
                }
            }
        }
        let cols = vec![
            ColumnDef::new("Name").sizing(Sizing::Stretch(3.0)),
            ColumnDef::new("Size")
                .fixed(80.0)
                .mono(true)
                .align(Align::Right),
            ColumnDef::new("Вкл").fixed(36.0).align(Align::Center),
            ColumnDef::new("Kind").fixed(46.0).align(Align::Center),
            ColumnDef::new("Действие").fixed(80.0).align(Align::Center),
            ColumnDef::new("Load").fixed(120.0).mono(true),
        ];
        let theme = TableTheme {
            font_ui: FontId::proportional(14.0),
            font_mono: FontId::monospace(13.0),
            ..TableTheme::default()
        };
        Self {
            benchmark: false,
            recovery: None,
            copy_status: None,
            arena,
            cols,
            cfg: TreeConfig {
                selection: Selection::Multi,
                text_editable: true,
                row_bg: true,
                corner_radius: 8.0,
                ..Default::default()
            },
            theme,
            state: TreeState::new(),
            frame_times: std::collections::VecDeque::with_capacity(120),
            last_click: None,
            filter: String::new(),
            free: (0..5)
                .map(|i| Free {
                    name: format!("loose_{i}"),
                    size: i * 7,
                })
                .collect(),
            free_version: 0,
            free_cols: vec![
                ColumnDef::new("Свободные").sizing(Sizing::Stretch(1.0)),
                ColumnDef::new("Size")
                    .fixed(70.0)
                    .mono(true)
                    .align(Align::Right),
            ],
            free_cfg: TableConfig::default(),
            free_state: TableState::new(),
            dnd: false,
        }
    }
}

trait ColumnDefExt {
    fn sizing(self, s: Sizing) -> Self;
}
impl ColumnDefExt for ColumnDef {
    fn sizing(mut self, s: Sizing) -> Self {
        self.sizing = s;
        self
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.benchmark {
            ui.ctx().request_repaint();
        }
        let dt = ui.input(|i| i.unstable_dt);
        self.frame_times.push_back(dt);
        while self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        let avg_dt: f32 =
            self.frame_times.iter().sum::<f32>() / self.frame_times.len().max(1) as f32;
        let fps = if avg_dt > 0.0 { 1.0 / avg_dt } else { 0.0 };

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Узлов: {}", self.arena.len()));
                ui.label("Фильтр:");
                if ui.text_edit_singleline(&mut self.filter).changed() {
                    self.state.set_filter(&self.filter);
                }
                // «Показано N» для текущего кадра — тот же кэш, что у виджета.
                let shown = self.state.filtered_len(&self.arena, &self.cols);
                ui.label(format!("Показано: {shown}"));
                ui.label(format!("Выделено: {}", self.state.selected().count()));
                ui.separator();
                ui.checkbox(&mut self.benchmark, "benchmark FPS");
                if self.benchmark {
                    ui.colored_label(
                        if fps > 55.0 {
                            Color32::LIGHT_GREEN
                        } else if fps > 30.0 {
                            Color32::YELLOW
                        } else {
                            Color32::LIGHT_RED
                        },
                        format!("{fps:.1} FPS ({:.2} ms)", avg_dt * 1000.0),
                    );
                } else {
                    ui.label("reactive mode");
                }
                ui.add(
                    egui::DragValue::new(&mut self.cfg.corner_radius)
                        .range(0.0..=32.0)
                        .prefix("radius "),
                );
                let mut flat = self.cfg.copy_format == egui_vtree::TreeCopyFormat::Flat;
                if ui.checkbox(&mut flat, "flat copy").changed() {
                    self.cfg.copy_format = if flat {
                        egui_vtree::TreeCopyFormat::Flat
                    } else {
                        egui_vtree::TreeCopyFormat::Indented
                    };
                }
                let mut label_only =
                    self.cfg.copy_columns == egui_vtable::CopyColumns::FirstVisible;
                if ui.checkbox(&mut label_only, "copy label only").changed() {
                    self.cfg.copy_columns = if label_only {
                        egui_vtable::CopyColumns::FirstVisible
                    } else {
                        egui_vtable::CopyColumns::Visible
                    };
                }
                if let Some((reason, draft)) = &self.recovery {
                    ui.label(reason);
                    if ui.button("Copy draft").clicked() {
                        ui.ctx().copy_text(draft.clone());
                    }
                    if ui.button("Discard recovered draft").clicked() {
                        self.state.take_edit_draft();
                        self.recovery = None;
                    }
                }
                if let Some(status) = &self.copy_status {
                    ui.label(status);
                }
                ui.separator();
                if ui.button("Развернуть корни").clicked() {
                    for r in self.arena.roots().to_vec() {
                        let _ = self.arena.set_expanded(r, true);
                    }
                }
                if ui.button("Свернуть всё").clicked() {
                    let ids = collect_all(&self.arena);
                    for id in ids {
                        let _ = self.arena.set_expanded(id, false);
                    }
                }
                ui.separator();
                // Drag & drop — opt-in: оба виджета и источник, и цель.
                if ui.checkbox(&mut self.dnd, "drag & drop").changed() {
                    self.cfg.drag_rows = self.dnd;
                    self.cfg.accept_drops = self.dnd;
                    self.free_cfg.drag_rows = self.dnd;
                    self.free_cfg.accept_drops = self.dnd;
                }
                ui.checkbox(
                    &mut self.cfg.double_click_toggles,
                    "двойной клик раскрывает",
                );
                if let Some((nid, c)) = self.last_click {
                    ui.colored_label(Color32::GOLD, format!("btn node={:?} c={c}", nid.to_u64()));
                }
            });
        });
        let free_ev = egui::Panel::right("free")
            .default_size(280.0)
            .show(ui, |ui| {
                virtual_table(
                    ui,
                    Id::unique(FREE_ID),
                    &self.free,
                    self.free_version,
                    &self.free_cols,
                    &self.free_cfg,
                    &self.theme,
                    &mut self.free_state,
                )
            })
            .inner;
        if free_ev.dropped
            && let Some(p) = &free_ev.drop_payload
        {
            drop_on_free(self, p, free_ev.dropped_on, free_ev.drop_position);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let ev = virtual_tree(
                ui,
                Id::unique(TREE_ID),
                &mut self.arena,
                &self.cols,
                &self.cfg,
                &self.theme,
                &mut self.state,
            );
            if let Some(interrupted) = &ev.cell_edit_interrupted {
                self.recovery = Some((
                    format!("Edit interrupted: {:?}", interrupted.reason),
                    interrupted.draft.clone(),
                ));
            }
            if let Some(rejected) = ev.copy_rejected {
                self.copy_status = Some(format!(
                    "Copy refused: {:?}, limit {}",
                    rejected.reason, rejected.limit
                ));
            }
            if let Some((nid, _c)) = ev.checkbox_toggled {
                if let Some(node) = self.arena.get_mut(nid) {
                    node.data_mut().checked = !node.data().checked;
                }
            }
            if let Some((nid, c)) = ev.cell_clicked {
                if c == 4 {
                    self.last_click = Some((nid, c));
                }
            }
            if let Some((nid, _c, new_val)) = ev.cell_edit_committed {
                if let Some(node) = self.arena.get_mut(nid) {
                    node.data_mut().name = new_val;
                }
            }
            if ev.dropped
                && let Some(p) = &ev.drop_payload
            {
                drop_on_tree(self, p, ev.dropped_on, ev.drop_position);
            }
        });
    }
}

/// Сброс на дерево: узлы дерева — перенос `TreeArena::move_node`
/// (цепочкой, чтобы пачка сохранила порядок); строки «Свободных» —
/// новые узлы в той же позиции. Пустое место — в конец корней.
fn drop_on_tree(
    app: &mut App,
    p: &RowDragPayload,
    target: Option<NodeId>,
    pos: Option<DropPosition>,
) {
    if let Some(nodes) = dragged_nodes(p) {
        let (mut anchor, pos) = match (target, pos) {
            (Some(t), Some(pos)) => (Some(t), pos),
            _ => (None, DropPosition::After),
        };
        for n in nodes {
            let moved = match anchor {
                Some(a) => app.arena.move_node(n, a, pos),
                None => app.arena.reparent(n, None),
            };
            // «После» — следующий встаёт за только что перенесённым; «перед»
            // и «внутрь» сохраняют порядок пачки сами.
            if moved && pos == DropPosition::After {
                anchor = Some(n);
            }
        }
    } else if let Some(rows) = p.rows_iter() {
        let mut rows: Vec<usize> = rows.collect();
        for &r in &rows {
            let Some(f) = app.free.get(r) else { continue };
            let item = Item {
                name: f.name.clone(),
                size: f.size,
                checked: false,
                container: false,
            };
            let id = app.arena.add_root(item);
            if let (Some(t), Some(pos)) = (target, pos) {
                let _ = app.arena.move_node(id, t, pos);
            }
        }
        rows.sort_unstable_by(|a, b| b.cmp(a));
        for r in rows {
            if r < app.free.len() {
                app.free.remove(r);
            }
        }
        app.free_state.clear_selection();
        app.free_version += 1;
    }
}

/// Сброс на «Свободные»: узлы дерева уходят из арены в таблицу; свои
/// строки — переупорядочивание «перед»/«после».
fn drop_on_free(
    app: &mut App,
    p: &RowDragPayload,
    target: Option<usize>,
    pos: Option<DropPosition>,
) {
    let at = match (target, pos) {
        (Some(t), Some(DropPosition::After)) => t + 1,
        (Some(t), _) => t,
        (None, _) => app.free.len(),
    };
    let mut taken: Vec<Free> = Vec::new();
    let mut at = at;
    if let Some(nodes) = dragged_nodes(p) {
        for n in nodes {
            if let Some(node) = app.arena.get(n) {
                taken.push(Free {
                    name: node.data().name.clone(),
                    size: node.data().size,
                });
            }
        }
        app.arena.remove_many(dragged_nodes(p).unwrap_or_default());
        app.state.clear_selection();
    } else if let Some(rows) = p.rows_iter() {
        let mut rows: Vec<usize> = rows.collect();
        rows.sort_unstable();
        for &r in rows.iter().rev() {
            if r < app.free.len() {
                taken.push(app.free.remove(r));
                if r < at {
                    at -= 1;
                }
            }
        }
        taken.reverse();
        app.free_state.clear_selection();
    }
    let at = at.min(app.free.len());
    app.free.splice(at..at, taken);
    app.free_version += 1;
}

fn collect_all(arena: &TreeArena<Item>) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = arena.roots().to_vec();
    while let Some(id) = stack.pop() {
        if let Some(n) = arena.get(id) {
            stack.extend(n.children().iter().copied());
        }
        out.push(id);
    }
    out
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1080.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-vtree demo",
        opts,
        Box::new(|cc| {
            install_system_fonts(&cc.egui_ctx);
            egui_icons::install(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

fn install_system_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    let prop: &[(&str, &str)] = &[
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
    ];
    let mono: &[(&str, &str)] = &[
        ("consolas", "C:/Windows/Fonts/consola.ttf"),
        ("cascadia", "C:/Windows/Fonts/CascadiaCode.ttf"),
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
    for (name, path) in mono {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                (*name).to_owned(),
                Arc::new(egui::FontData::from_owned(data)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, (*name).to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}
