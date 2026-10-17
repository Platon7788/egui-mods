//! Демо набора тем: переключение паков в рантайме и все
//! виджеты workspace, окрашенные из одной палитры.
//!
//! ```text
//! cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,widgets
//! ```
//!
//! Снимок изнутри приложения (окно может быть перекрыто — PrintWindow не
//! годится): `THEME_DEMO_SHOT=<png> THEME_DEMO_PACK=<id>`.

use eframe::egui::{self, Color32, Id, Vec2};
use egui_theme_kit::ActiveTheme;

/// Вкладка демо.
struct DemoTab {
    name: String,
}

impl egui_tabs::TabItem for DemoTab {
    fn title(&self) -> &str {
        &self.name
    }
    fn is_closable(&self) -> bool {
        false
    }
}

struct Shot {
    path: String,
    frame: u32,
    requested: bool,
}

struct App {
    /// Пак + холст + темы виджетов — один объект, переключение на лету.
    theme: ActiveTheme,
    show_canvas: bool,
    // Данные демо-виджетов.
    hex: egui_hex::HexState,
    hex_src: egui_hex::BytesSource,
    hex_regions: egui_hex::HexRegions,
    hex_keymap: egui_hex::KeyMap,
    hex_cfg: egui_hex::HexConfig,
    tabs: egui_tabs::TabControl<DemoTab>,
    active_tab: usize,
    name: String,
    volume: f32,
    shot: Option<Shot>,
}

fn demo_bytes() -> Vec<u8> {
    let mut v: Vec<u8> = (0..4096u32)
        .map(|i| (i.wrapping_mul(37) >> 3) as u8)
        .collect();
    v[0x40..0x4C].copy_from_slice(b"egui-hex 0.1");
    v[0x80..0x88].copy_from_slice(&0x1000u64.to_le_bytes());
    v
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Как id из настроек: неизвестный или отсутствующий — пак по умолчанию.
        let wanted = std::env::var("THEME_DEMO_PACK").ok();
        let theme = ActiveTheme::restore(&cc.egui_ctx, wanted.as_deref());
        // Значки: шрифт через провайдер, цвета ролей кладёт `ActiveTheme`.
        egui_icons::install(&cc.egui_ctx);

        let mut hex_regions = egui_hex::HexRegions::new();
        hex_regions.add(
            egui_hex::Region::new(0x40..0x4C, Color32::from_rgb(206, 145, 120), "строка")
                .kind(egui_hex::RegionKind::String),
        );
        hex_regions.add(
            egui_hex::Region::new(0x0..0x40, Color32::from_rgb(120, 200, 140), "заголовок")
                .kind(egui_hex::RegionKind::Section),
        );

        let mut hex_cfg = egui_hex::HexConfig::default();
        hex_cfg.bytes_per_row = egui_hex::BytesPerRow::Fixed(16);
        hex_cfg.overview = egui_hex::OverviewMode::Regions;

        Self {
            theme,
            show_canvas: true,
            hex: egui_hex::HexState::new(),
            hex_src: egui_hex::BytesSource::new(demo_bytes(), 0x1_4000_0000),
            hex_regions,
            hex_keymap: egui_hex::KeyMap::default(),
            hex_cfg,
            tabs: {
                let mut t: egui_tabs::TabControl<DemoTab> = egui_tabs::TabControl::new("tabs");
                t.config.drag_reorder = true;
                for name in ["Hex", "Образец"] {
                    t.add(DemoTab { name: name.into() });
                }
                t
            },
            active_tab: 0,
            name: "Oleksandr".to_owned(),
            volume: 0.65,
            shot: std::env::var("THEME_DEMO_SHOT").ok().map(|path| Shot {
                path,
                frame: 0,
                requested: false,
            }),
        }
    }

    fn shot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        shot.frame += 1;
        if shot.frame > 40 && ctx.input(|i| i.time) > 1.0 && !shot.requested {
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
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let g = self
            .theme
            .palette()
            .ground
            .to_color32()
            .to_normalized_gamma_f32();
        [g[0], g[1], g[2], 1.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Событийно: перерисовка только по вводу/анимации egui. Непрерывно —
        // лишь в режиме снимка (ждём кадр со скриншотом).
        if self.shot.is_some() {
            ui.ctx().request_repaint();
        }
        self.shot_tick(ui.ctx());
        let p = *self.theme.palette();

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Тема:");
                // Переключатель из реестра; в настройки ушёл бы `theme.id()`.
                self.theme.picker(ui);
                if ui
                    .button(format!(
                        "тёмная {} светлая",
                        egui_icons::icons::ICON_SWAP_HORIZ.codepoint
                    ))
                    .clicked()
                {
                    self.theme.toggle_dark_light(ui.ctx());
                }
                ui.separator();
                ui.checkbox(&mut self.show_canvas, "фон-канвас");
                if let Some(c) = self.theme.canvas() {
                    ui.weak(format!("{}×{}", c.size()[0], c.size()[1]));
                } else if let Some(e) = self.theme.canvas_error() {
                    ui.colored_label(p.danger.to_color32(), e);
                }
                ui.separator();
                // Значки `egui-icons`: цвет — по роли действия из палитры.
                use egui_icons::icons::*;
                for icon in [ICON_ADD, ICON_SAVE, ICON_UNDO, ICON_DELETE, ICON_SETTINGS] {
                    let _ = egui_icons::icon_button(ui, icon);
                }
                let _ = ui.button(egui::RichText::new(format!(
                    "{} Сохранить",
                    ICON_SAVE.codepoint
                )));
            });
        });

        // Вкладки — тема из той же палитры.
        self.tabs.theme = self.theme.widgets().tabs.clone();
        egui::Panel::top("tabs").show(ui, |ui| {
            // Действия вкладок демо не нужны — важен только внешний вид.
            let _ = self.tabs.show(ui);
            self.active_tab = self
                .tabs
                .active()
                .and_then(|id| self.tabs.iter().position(|(i, _)| i == id))
                .unwrap_or(0);
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                if self.show_canvas {
                    self.theme.paint_backdrop(ui.painter(), rect);
                }
                match self.active_tab {
                    0 => {
                        egui_hex::hex_view(
                            ui,
                            Id::unique("hex"),
                            &self.hex_src,
                            &self.hex_regions,
                            &self.hex_cfg,
                            &self.theme.widgets().hex,
                            &self.hex_keymap,
                            &mut self.hex,
                            &egui_hex::NoView,
                        );
                    }
                    _ => {
                        egui::Window::new("Образец")
                            .default_pos(rect.left_top() + Vec2::new(40.0, 40.0))
                            .default_size([420.0, 260.0])
                            .show(ui.ctx(), |ui| {
                                ui.label("Все элементы — из палитры темы.");
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Имя");
                                    ui.text_edit_singleline(&mut self.name);
                                });
                                ui.add(
                                    egui::Slider::new(&mut self.volume, 0.0..=1.0)
                                        .text("Громкость"),
                                );
                                ui.horizontal(|ui| {
                                    let _ = ui.button("Основное");
                                    let _ = ui.button("Второе");
                                    ui.add_enabled(false, egui::Button::new("Недоступно"));
                                });
                                ui.add(egui::ProgressBar::new(self.volume).show_percentage());
                                ui.weak("приглушённый текст (weak)");
                                ui.label("обычный текст (ink)");
                            });
                    }
                }
            });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-theme-kit demo",
        opts,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

// ─── PNG без зависимостей (для снимка) ────────────────────────────────

fn encode_png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w * 4..(y + 1) * w * 4]);
    }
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

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
