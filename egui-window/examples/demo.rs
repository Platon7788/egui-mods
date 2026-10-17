//! Демо `egui-window`: два плавающих окна.
//! - Левое — «Мониторинг процессов» с встроенной `egui-vtable`.
//! - Правое — простая форма, чтобы показать сворачивание и ресайз.
//!
//! Оба окна: перетаскиваются за title bar и прилипают к краям экрана и друг к
//! другу, ресайзятся за любую грань или угол, сворачиваются кнопкой ▾/▸,
//! закрываются крестиком или Esc (верхнее). Позиция и размер сохраняются
//! между кадрами.

use std::cmp::Ordering;

use eframe::egui;
use egui::{Color32, FontId, Id};
use egui_vtable::{
    Align, ColumnDef, RowStyle, Selection, Sizing, TableConfig, TableRow, TableState, TableTheme,
    virtual_table,
};
use egui_window::WindowPanel;

// ─── Данные для vtable ────────────────────────────────────────────────

#[derive(Clone)]
struct Proc {
    name: String,
    pid: u32,
    bits: &'static str,
    status: &'static str,
    row_bg: Option<Color32>,
}

impl TableRow for Proc {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => out.push_str(&self.name),
            1 => {
                let _ = write!(out, "{}", self.pid);
            }
            2 => out.push_str(self.bits),
            3 => out.push_str(self.status),
            _ => {}
        }
    }
    fn row_style(&self) -> Option<RowStyle> {
        self.row_bg.map(|bg| RowStyle {
            bg: Some(bg),
            fg: None,
            weak: false,
        })
    }
    fn compare(&self, o: &Self, col: usize) -> Ordering {
        match col {
            0 => self.name.cmp(&o.name),
            1 => self.pid.cmp(&o.pid),
            2 => self.bits.cmp(o.bits),
            3 => self.status.cmp(o.status),
            _ => Ordering::Equal,
        }
    }
    fn matches(&self, needle: &str) -> bool {
        let n = needle.to_lowercase();
        self.name.to_lowercase().contains(&n)
    }
}

fn make_procs() -> Vec<Proc> {
    let names = [
        "sleep.exe",
        "vex0r.exe",
        "smartscreen.exe",
        "RuntimeBroker.exe",
        "loader_parity_oracle-b4844968c545.exe",
        "backgroundTaskHost.exe",
        "cargo.exe",
        "python.exe",
        "chrome.exe",
        "code.exe",
        "explorer.exe",
        "svchost.exe",
    ];
    let mut out = Vec::new();
    for i in 0..80u32 {
        let name = names[i as usize % names.len()].to_owned();
        let bg = if name.starts_with("vex") {
            Some(Color32::from_rgba_unmultiplied(180, 60, 60, 90))
        } else if name.starts_with("background") && i % 3 == 0 {
            Some(Color32::from_rgba_unmultiplied(190, 130, 60, 90))
        } else {
            None
        };
        let status = if i % 17 == 0 {
            "Приостановлен"
        } else {
            "Выполняется"
        };
        out.push(Proc {
            name,
            pid: 10_000 + i * 137,
            bits: "x64",
            status,
            row_bg: bg,
        });
    }
    out
}

// ─── App ──────────────────────────────────────────────────────────────

struct App {
    procs: Vec<Proc>,
    version: u64,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    theme: TableTheme,
    state: TableState,
    filter: String,
    // Открытость окон.
    window_procs_open: bool,
    window_form_open: bool,
    // Форма.
    form_name: String,
    form_enable: bool,
    body_frame: bool,
}

impl App {
    fn new() -> Self {
        let cols = vec![
            ColumnDef::new("Имя процесса").sizing(Sizing::Stretch(3.0)),
            ColumnDef::new("PID")
                .fixed(70.0)
                .mono(true)
                .align(Align::Right),
            ColumnDef::new("Разрядность")
                .fixed(90.0)
                .align(Align::Center),
            ColumnDef::new("Статус").fixed(100.0),
        ];
        let theme = TableTheme {
            font_ui: FontId::proportional(13.0),
            font_mono: FontId::monospace(12.5),
            ..TableTheme::default()
        };
        Self {
            procs: make_procs(),
            version: 1,
            cols,
            cfg: TableConfig {
                selection: Selection::Multi,
                row_h: 20.0,
                row_bg: false,
                ..Default::default()
            },
            theme,
            state: TableState::new(),
            filter: String::new(),
            window_procs_open: true,
            window_form_open: true,
            form_name: "New Task".into(),
            form_enable: true,
            body_frame: false,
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
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.body_frame, "Внутренняя рамка рабочего поля");
                if !self.window_procs_open && ui.button(format!("{} открыть «Мониторинг процессов»", egui_icons::icons::ICON_REFRESH.codepoint)).clicked() {
                    self.window_procs_open = true;
                }
                if !self.window_form_open && ui.button(format!("{} открыть «Форма»", egui_icons::icons::ICON_REFRESH.codepoint)).clicked() {
                    self.window_form_open = true;
                }
                ui.label(format!(
                    "Перетащите окна за title bar (края липнут). Грани и углы — ресайз, двойной клик по штриховке — исходный размер. {} — свернуть, × или Esc — закрыть.",
                    egui_icons::icons::ICON_ARROW_DROP_DOWN.codepoint
                ));
            });
        });

        let ctx = ui.ctx().clone();

        // ── Окно 1: мониторинг процессов с vtable ────────────────
        let mut refresh = false;
        WindowPanel::new("procmon")
            .body_frame(self.body_frame)
            .title("Мониторинг процессов")
            .icon(egui_icons::icons::ICON_DESKTOP_WINDOWS.codepoint)
            .open(&mut self.window_procs_open)
            .default_size([560.0, 480.0])
            .default_pos([80.0, 80.0])
            .min_size([300.0, 200.0])
            // Esc закрывает верхнее окно; края липнут к экрану и соседу.
            .close_on_escape(true)
            .snap(8.0)
            // Кнопка «во весь экран» и своя кнопка в заголовке.
            .maximizable(true)
            .title_bar_extra(|ui| {
                refresh |= ui
                    .small_button(egui_icons::icons::ICON_REFRESH.rich_text())
                    .on_hover_text("Обновить")
                    .clicked();
            })
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("Поиск процесса…")
                            .desired_width(220.0),
                    );
                    if ui.button("Очистить").clicked() {
                        self.filter.clear();
                    }
                    self.state.set_filter(&self.filter);
                });
                ui.add_space(4.0);
                let _ = virtual_table(
                    ui,
                    Id::unique("procmon_table"),
                    &self.procs,
                    self.version,
                    &self.cols,
                    &self.cfg,
                    &self.theme,
                    &mut self.state,
                );
            });
        if refresh {
            self.version += 1;
        }

        // ── Окно 2: простая форма, чтобы показать collapse + resize ─
        WindowPanel::new("form")
            .body_frame(self.body_frame)
            .title("Настройки задачи")
            .icon(egui_icons::icons::ICON_SETTINGS.codepoint)
            .open(&mut self.window_form_open)
            .default_size([320.0, 200.0])
            .default_pos([700.0, 100.0])
            .close_on_escape(true)
            .snap(8.0)
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Имя:");
                    ui.add(egui::TextEdit::singleline(&mut self.form_name));
                });
                ui.checkbox(&mut self.form_enable, "включить");
                ui.add_space(8.0);
                ui.label(
                    "Внутрь окна можно положить что угодно: формы, чарты, \
                     `egui-vtable`, `egui-vtree`, свои виджеты.",
                );
            });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1200.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-window demo",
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
    for (name, path) in &[
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
    ] {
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
    for (name, path) in &[("consolas", "C:/Windows/Fonts/consola.ttf")] {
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
