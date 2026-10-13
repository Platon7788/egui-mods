//! Theme pack demo: switch Night Rider / Dark Outlet / Slate Rider / Day Rider and preview canvases.
//!
//! ```text
//! cargo run -p egui-theme --example theme-demo
//! ```

use eframe::egui::{self, Vec2};
use egui_theme::{Canvas, ThemePack};

const PACKS: [&ThemePack; 4] = [
    &egui_theme_night_rider::PACK,
    &egui_theme_dark_outlet::PACK,
    &egui_theme_slate_rider::PACK,
    &egui_theme_day_rider::PACK,
];

struct App {
    pack: usize,
    /// Холст каждого пака (по индексу `PACKS`).
    canvases: Vec<Option<Canvas>>,
    name: String,
    volume: f32,
    show_canvas: bool,
    load_error: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let pack = 3;
        PACKS[pack].apply(&cc.egui_ctx);

        let mut load_error = None;
        let canvases = PACKS
            .iter()
            .map(|p| match Canvas::from_pack(&cc.egui_ctx, p) {
                Some(Ok(c)) => Some(c),
                Some(Err(e)) => {
                    load_error = Some(e);
                    None
                }
                None => None,
            })
            .collect();

        Self {
            pack,
            canvases,
            name: PACKS[pack].name.to_owned(),
            volume: 0.65,
            show_canvas: true,
            load_error,
        }
    }

    fn canvas(&self) -> Option<&Canvas> {
        self.canvases[self.pack].as_ref()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        egui::Panel::top("theme_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Theme:");
                let mut changed = false;
                for (i, p) in PACKS.iter().enumerate() {
                    changed |= ui.selectable_value(&mut self.pack, i, p.name).changed();
                }
                if changed {
                    PACKS[self.pack].apply(&ctx);
                    self.name = PACKS[self.pack].name.to_owned();
                }
                ui.separator();
                if let Some(c) = self.canvas() {
                    ui.monospace(format!("canvas {}x{}", c.size()[0], c.size()[1]));
                } else if let Some(err) = &self.load_error {
                    ui.colored_label(egui::Color32::from_rgb(0xC8, 0x4A, 0x4A), err);
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            let rect = ui.max_rect();
            if self.show_canvas
                && let Some(c) = self.canvas()
            {
                // 1:1 pixels: UV grows with the window, cell size stays fixed.
                c.paint(ui.painter(), rect);
            }

            let pack = PACKS[self.pack];
            egui::Window::new(format!("{} — preview", pack.name))
                .default_pos(rect.left_top() + Vec2::new(24.0, 24.0))
                .default_size([380.0, 300.0])
                .resizable(true)
                .show(&ctx, |ui| {
                    ui.label("Sample chrome over the 1:1 canvas backdrop.");
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(&mut self.name);
                    });
                    ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).text("Volume"));
                    ui.checkbox(&mut self.show_canvas, "Show canvas backdrop");
                    ui.horizontal(|ui| {
                        let _ = ui.button("Primary");
                        let _ = ui.button("Secondary");
                        ui.add_enabled(false, egui::Button::new("Disabled"));
                    });
                    ui.add(egui::ProgressBar::new(self.volume).show_percentage());
                    ui.separator();
                    if let (Some(c), Some(png)) = (self.canvas(), pack.canvas_png) {
                        ui.monospace(format!(
                            "pack={}, canvas={}x{}, png={} bytes",
                            pack.name,
                            c.size()[0],
                            c.size()[1],
                            png.len()
                        ));
                    }
                });
        });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-theme demo",
        opts,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
