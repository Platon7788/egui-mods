//! Демо `egui-vtree`: 500 корней × 3 уровня, мультиколонки, CellKind
//! (Text/Icon/Checkbox/Button), инлайн-редактирование имени, сортировка
//! братьев кликом по заголовку, фильтр с видимыми предками, FPS-метр.

use eframe::egui;
use eframe::egui::{Color32, FontId, Id};
use egui_vtable::{Align, CellKind, ColumnDef, Selection, Sizing, TableTheme};
use egui_vtree::{NodeId, TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree};

struct Item {
    name: String,
    size: u64,
    checked: bool,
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
            3 => out.push('⏵'),
            4 => out.push_str("Open"),
            _ => {}
        }
    }

    fn cell_kind(&self, col: usize) -> CellKind {
        match col {
            2 => CellKind::Checkbox(self.checked),
            3 => CellKind::Icon,
            4 => CellKind::Button,
            _ => CellKind::Text,
        }
    }

    fn cell_editable(&self, col: usize) -> bool {
        col == 0 // Name редактируется
    }

    // Сортировка кликом по заголовку: братья внутри каждого родителя.
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering {
        match col {
            0 => self.name.cmp(&other.name),
            1 => self.size.cmp(&other.size),
            2 => self.checked.cmp(&other.checked),
            _ => std::cmp::Ordering::Equal,
        }
    }

    // Фильтр: совпавшие узлы + их предки (раскрыты автоматически).
    fn matches(&self, needle: &str) -> bool {
        self.name.contains(needle)
    }
}

struct App {
    arena: TreeArena<Item>,
    cols: Vec<ColumnDef>,
    cfg: TreeConfig,
    theme: TableTheme,
    state: TreeState,
    frame_times: std::collections::VecDeque<f32>,
    last_click: Option<(NodeId, usize)>,
    filter: String,
}

impl App {
    fn new() -> Self {
        let mut arena: TreeArena<Item> = TreeArena::new();
        for i in 0..500 {
            let root = arena.add_root(Item {
                name: format!("module_{i:03}"),
                size: 0,
                checked: false,
            });
            for j in 0..8 {
                let sub = arena
                    .add_child(
                        root,
                        Item {
                            name: format!("class_{j:02}"),
                            size: (j * 100) as u64,
                            checked: false,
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
            ColumnDef::new("✓").fixed(36.0).align(Align::Center),
            ColumnDef::new("Kind").fixed(46.0).align(Align::Center),
            ColumnDef::new("Действие").fixed(80.0).align(Align::Center),
        ];
        let theme = TableTheme {
            font_ui: FontId::proportional(14.0),
            font_mono: FontId::monospace(13.0),
            ..TableTheme::default()
        };
        Self {
            arena,
            cols,
            cfg: TreeConfig {
                selection: Selection::Multi,
                text_editable: true,
                row_bg: true,
                ..Default::default()
            },
            theme,
            state: TreeState::new(),
            frame_times: std::collections::VecDeque::with_capacity(120),
            last_click: None,
            filter: String::new(),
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
        ui.ctx().request_repaint();
        let dt = ui.input(|i| i.unstable_dt);
        self.frame_times.push_back(dt);
        while self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        let avg_dt: f32 =
            self.frame_times.iter().sum::<f32>() / self.frame_times.len().max(1) as f32;
        let fps = if avg_dt > 0.0 { 1.0 / avg_dt } else { 0.0 };

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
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
                if let Some((nid, c)) = self.last_click {
                    ui.colored_label(Color32::GOLD, format!("btn node={:?} c={c}", nid.to_u64()));
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let ev = virtual_tree(
                ui,
                Id::new("demo_tree"),
                &mut self.arena,
                &self.cols,
                &self.cfg,
                &self.theme,
                &mut self.state,
            );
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
        });
    }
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
