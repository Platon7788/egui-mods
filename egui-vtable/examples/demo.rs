//! Демо `egui-vtable`: 100 000 строк, сортировка, фильтр, ресайз колонок,
//! разные типы ячеек (Text / Icon / Checkbox / Button), измеритель FPS.
//!
//! Drag & drop (флажок «drag & drop», opt-in): строки — и мультивыделение
//! — перетаскиваются и вставляются «перед»/«после» строки-цели (линия
//! цвета `TableTheme::drop_target`), у краёв таблица прокручивается сама.

use std::cmp::Ordering;

use eframe::egui;
use egui::{Color32, FontId, Id};
use egui_icons::icons::{ICON_DOWNLOAD, ICON_UPLOAD};
use egui_vtable::{
    Align, CellKind, CellTextSpan, ColumnDef, DropPosition, MeterValue, RowStyle, Selection,
    Sizing, TableConfig, TableEvents, TableRow, TableState, TableTheme, virtual_table,
};

#[derive(Clone)]
struct Row {
    id: u64,
    name: String,
    size: u64,
    kind: &'static str,
    /// Пример пользовательского per-row цвета — раскрашиваем по типу.
    color_tag: Option<Color32>,
    /// Состояние чекбокса.
    selected: bool,
    /// Дробная метрика; у части строк неизвестна (`NaN`) — пример
    /// сортировки `f64` через `total_cmp`.
    ratio: f64,
}

impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => {
                let _ = write!(out, "{}", self.id);
            }
            1 => out.push_str(&self.name),
            2 => {
                let _ = write!(out, "{}", self.size);
            }
            3 => out.push_str(self.kind),
            4 => {} // checkbox — текст не нужен
            5 => match self.kind {
                "Function" => out.push('ƒ'),
                "Import" => out.push_str(ICON_DOWNLOAD.codepoint),
                "Export" => out.push_str(ICON_UPLOAD.codepoint),
                "Type" => out.push('τ'),
                _ => out.push('•'),
            },
            // Каждая третья подпись длиннее колонки: «…» внутри пилюли,
            // полный текст — в подсказке.
            6 => out.push_str(if self.id.is_multiple_of(3) {
                "Открыть в новой вкладке"
            } else {
                "Open"
            }),
            7 | 8 => {
                if self.ratio.is_nan() {
                    out.push('—');
                } else {
                    let _ = write!(out, "{:.1}%", self.ratio * 100.0);
                }
            }
            _ => {}
        }
    }

    fn cell_kind(&self, col: usize) -> CellKind {
        match col {
            4 => CellKind::Checkbox(self.selected),
            5 => CellKind::Icon,
            6 => CellKind::Button,
            7 | 8 => CellKind::Meter {
                value: if self.ratio.is_nan() {
                    MeterValue::Unknown
                } else {
                    MeterValue::Fraction(self.ratio)
                },
                glyph: (col == 8).then(|| {
                    egui_icons::icons::ICON_SQUARE
                        .codepoint
                        .chars()
                        .next()
                        .unwrap_or('#')
                }),
                colors: None,
            },
            _ => CellKind::Text,
        }
    }

    fn cell_spans(&self, col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
        if col == 1 {
            let prefix = self.name.find('_').map_or(self.name.len(), |i| i + 1);
            out.push(CellTextSpan {
                range: 0..prefix,
                color: Some(Color32::GOLD),
            });
            out.push(CellTextSpan {
                range: prefix..self.name.len(),
                color: self.color_tag,
            });
        }
    }

    fn cell_editable(&self, col: usize) -> bool {
        // Разрешаем править только имя (колонка 1).
        col == 1
    }

    fn row_style(&self) -> Option<RowStyle> {
        self.color_tag.map(|fg| RowStyle {
            bg: None,
            fg: Some(fg),
            weak: false,
        })
    }

    fn compare(&self, other: &Self, col: usize) -> Ordering {
        match col {
            0 => self.id.cmp(&other.id),
            1 => self.name.cmp(&other.name),
            2 => self.size.cmp(&other.size),
            3 => self.kind.cmp(other.kind),
            4 => self.selected.cmp(&other.selected),
            // `compare` обязан задавать ПОЛНЫЙ порядок: `partial_cmp().unwrap()`
            // паникует на NaN, а несогласованный порядок роняет `sort_by`
            // (Rust ≥ 1.81). `total_cmp` — полный порядок для f64 (NaN в конце).
            7 | 8 => self.ratio.total_cmp(&other.ratio),
            _ => Ordering::Equal,
        }
    }

    fn matches(&self, needle: &str) -> bool {
        let needle = needle.to_lowercase();
        self.name.to_lowercase().contains(&needle) || self.kind.to_lowercase().contains(&needle)
    }
}

fn make_rows(n: usize) -> Vec<Row> {
    let kinds = ["Function", "Import", "Export", "Type", "Segment"];
    (0..n)
        .map(|i| {
            let k = kinds[i % kinds.len()];
            let tag = match k {
                "Function" => Some(Color32::from_rgb(120, 220, 160)),
                "Import" => Some(Color32::from_rgb(160, 200, 255)),
                "Export" => Some(Color32::from_rgb(255, 220, 120)),
                _ => None,
            };
            Row {
                id: i as u64,
                name: format!("sym_{i:07x}"),
                size: ((i as u64).wrapping_mul(2_654_435_761)) & 0xFFFF,
                kind: k,
                color_tag: tag,
                selected: false,
                ratio: if i % 13 == 0 {
                    f64::NAN
                } else {
                    (i as f64 * 0.618_033_988_75).fract()
                },
            }
        })
        .collect()
}

struct App {
    /// Непрерывная перерисовка включается только явно для замеров.
    benchmark: bool,
    /// Слот восстановления не заменяется, пока потребитель его не подтвердил.
    recovery: Option<(String, String)>,
    copy_status: Option<String>,
    rows: Vec<Row>,
    version: u64,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    theme: TableTheme,
    state: TableState,
    filter: String,
    last: Option<TableEvents>,
    frame_times: std::collections::VecDeque<f32>,
    last_button_click: Option<(usize, usize)>,
}

impl App {
    fn new() -> Self {
        let rows = make_rows(100_000);
        let cols = vec![
            ColumnDef::new("ID")
                .fixed(90.0)
                .mono(true)
                .align(Align::Right),
            ColumnDef::new("Name")
                .sizing(Sizing::Stretch(2.0))
                .mono(true),
            ColumnDef::new("Size")
                .fixed(80.0)
                .mono(true)
                .align(Align::Right),
            ColumnDef::new("Kind").sizing(Sizing::Stretch(1.0)),
            // Чекбокс — центрирован, ширина под 16 px + padding.
            ColumnDef::new("Вкл")
                .fixed(36.0)
                .align(Align::Center)
                .sortable(true),
            // Иконка типа — моноширинный шрифт (для однородной ширины глифов).
            ColumnDef::new("Icon")
                .fixed(50.0)
                .align(Align::Center)
                .mono(true)
                .sortable(false),
            // Кнопка «Open» — событие возвращается через TableEvents::cell_clicked.
            ColumnDef::new("Действие")
                .fixed(80.0)
                .align(Align::Center)
                .sortable(false),
            ColumnDef::new("Load")
                .fixed(110.0)
                .mono(true)
                .align(Align::Right),
            ColumnDef::new("Glyph load").fixed(120.0).mono(true),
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
            rows,
            version: 1,
            cols,
            cfg: TableConfig {
                selection: Selection::Multi,
                row_bg: true,
                row_h: 20.0,
                text_editable: true,
                corner_radius: 8.0,
                ..Default::default()
            },
            theme,
            state: TableState::new(),
            filter: String::new(),
            last: None,
            frame_times: std::collections::VecDeque::with_capacity(120),
            last_button_click: None,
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
        shot_tick(ui.ctx());
        // Неподвижное демо не требует кадров; FPS имеет смысл только в benchmark.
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
                ui.label("Фильтр:");
                if ui.text_edit_singleline(&mut self.filter).changed() {
                    self.state.set_filter(&self.filter);
                }
                ui.label(format!("Строк: {}", self.rows.len()));
                ui.label(format!("Выделено: {}", self.state.selection_len()));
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
                let mut first_only =
                    self.cfg.copy_columns == egui_vtable::CopyColumns::FirstVisible;
                if ui
                    .checkbox(&mut first_only, "copy first column only")
                    .changed()
                {
                    self.cfg.copy_columns = if first_only {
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
                ui.checkbox(&mut self.cfg.header, "header");
                ui.checkbox(&mut self.cfg.resizable, "resize");
                ui.checkbox(&mut self.cfg.hover, "hover");
                ui.checkbox(&mut self.cfg.row_bg, "zebra");
                // Перетаскивание — opt-in: источник и цель включаются вместе.
                let mut dnd = self.cfg.drag_rows;
                if ui.checkbox(&mut dnd, "drag & drop").changed() {
                    self.cfg.drag_rows = dnd;
                    self.cfg.accept_drops = dnd;
                }
                if let Some(ev) = &self.last {
                    if let Some(i) = ev.clicked {
                        ui.colored_label(Color32::LIGHT_BLUE, format!("click #{i}"));
                    }
                    if let Some(i) = ev.activated {
                        ui.colored_label(Color32::LIGHT_GREEN, format!("enter #{i}"));
                    }
                }
                if let Some((r, c)) = self.last_button_click {
                    ui.colored_label(Color32::GOLD, format!("btn r={r} c={c}"));
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let ev = virtual_table(
                ui,
                Id::unique("demo_table"),
                &self.rows,
                self.version,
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
            // Обработать события интерактивных ячеек.
            if let Some((r, _c)) = ev.checkbox_toggled {
                if let Some(row) = self.rows.get_mut(r) {
                    row.selected = !row.selected;
                    self.version = self.version.wrapping_add(1);
                }
            }
            if let Some((r, c)) = ev.cell_clicked {
                if c == 6 {
                    self.last_button_click = Some((r, c));
                }
            }
            if let Some((r, _c, new_val)) = &ev.cell_edit_committed {
                if let Some(row) = self.rows.get_mut(*r) {
                    row.name = new_val.clone();
                    self.version = self.version.wrapping_add(1);
                }
            }
            // Сброс своих строк: перенос пачки перед/после цели (пустое
            // место под строками — в конец).
            if ev.dropped
                && let Some(moved) = ev
                    .drop_payload
                    .as_deref()
                    .and_then(|p| p.rows_iter())
                    .map(|it| it.collect::<Vec<usize>>())
            {
                let at = match (ev.dropped_on, ev.drop_position) {
                    (Some(t), Some(DropPosition::After)) => t + 1,
                    (Some(t), _) => t,
                    (None, _) => self.rows.len(),
                };
                move_rows(&mut self.rows, &moved, at);
                self.state.clear_selection();
                self.version = self.version.wrapping_add(1);
            }
            self.last = Some(ev);
        });
    }
}

/// Перенести строки `moved` (индексы источника, в порядке пачки) на
/// место перед исходной строкой `at` (`at == len` — в конец).
fn move_rows(rows: &mut Vec<Row>, moved: &[usize], at: usize) {
    let mut take: Vec<usize> = moved.iter().copied().filter(|&i| i < rows.len()).collect();
    take.sort_unstable();
    take.dedup();
    // Место вставки после изъятия: минус изъятые строки выше `at`.
    let at = at.min(rows.len()) - take.iter().filter(|&&i| i < at).count();
    let mut block: Vec<(usize, Row)> = Vec::with_capacity(take.len());
    for &i in take.iter().rev() {
        block.push((i, rows.remove(i)));
    }
    // Порядок пачки — как в payload (порядок отображения).
    block.sort_by_key(|(i, _)| moved.iter().position(|m| m == i));
    let at = at.min(rows.len());
    rows.splice(at..at, block.into_iter().map(|(_, r)| r));
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-vtable demo",
        opts,
        Box::new(|cc| {
            install_system_fonts(&cc.egui_ctx);
            egui_icons::install(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

/// Segoe UI + Consolas вместо штатных Ubuntu-Light / Hack.
pub fn install_system_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    let proportional: &[(&str, &str)] = &[
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
        ("tahoma", "C:/Windows/Fonts/tahoma.ttf"),
    ];
    let monospace: &[(&str, &str)] = &[
        ("consolas", "C:/Windows/Fonts/consola.ttf"),
        ("cascadia", "C:/Windows/Fonts/CascadiaCode.ttf"),
    ];
    if let Some((name, data)) = load_first(proportional) {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(data)));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name.to_owned());
    }
    if let Some((name, data)) = load_first(monospace) {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(data)));
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, name.to_owned());
    }
    ctx.set_fonts(fonts);
}

fn load_first(candidates: &[(&str, &str)]) -> Option<(String, Vec<u8>)> {
    for &(name, path) in candidates {
        if let Ok(data) = std::fs::read(path) {
            return Some((name.to_owned(), data));
        }
    }
    None
}

// ─── Скриншот: VTABLE_DEMO_SHOT=<png> ──────────────────────────────────

fn shot_tick(ctx: &egui::Context) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static FRAME: AtomicU32 = AtomicU32::new(0);
    let Ok(path) = std::env::var("VTABLE_DEMO_SHOT") else {
        return;
    };
    let frame = FRAME.fetch_add(1, Ordering::Relaxed);
    ctx.request_repaint();
    if frame == 30 {
        let done = ctx.clone();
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

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn encode_png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w * 4..(y + 1) * w * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let (mut a, mut b) = (1_u32, 0_u32);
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
    for (kind, data) in [(b"IHDR", ihdr.as_slice()), (b"IDAT", &z), (b"IEND", &[])] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    out
}
