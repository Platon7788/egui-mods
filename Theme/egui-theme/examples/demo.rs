//! Theme pack demo: switch Night Rider / Dark Outlet / Slate Rider / Day Rider and preview canvases.
//!
//! ```text
//! cargo run -p egui-theme --example theme-demo
//! ```

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use image::ImageReader;
use std::io::Cursor;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pack {
    NightRider,
    DarkOutlet,
    SlateRider,
    DayRider,
}

impl Pack {
    fn name(self) -> &'static str {
        match self {
            Self::NightRider => egui_theme_night_rider::NAME,
            Self::DarkOutlet => egui_theme_dark_outlet::NAME,
            Self::SlateRider => egui_theme_slate_rider::NAME,
            Self::DayRider => egui_theme_day_rider::NAME,
        }
    }

    fn apply(self, ctx: &egui::Context) {
        match self {
            Self::NightRider => egui_theme_night_rider::apply(ctx),
            Self::DarkOutlet => egui_theme_dark_outlet::apply(ctx),
            Self::SlateRider => egui_theme_slate_rider::apply(ctx),
            Self::DayRider => egui_theme_day_rider::apply(ctx),
        }
    }

    fn canvas_png(self) -> &'static [u8] {
        match self {
            Self::NightRider => egui_theme_night_rider::CANVAS_PNG,
            Self::DarkOutlet => egui_theme_dark_outlet::CANVAS_PNG,
            Self::SlateRider => egui_theme_slate_rider::CANVAS_PNG,
            Self::DayRider => egui_theme_day_rider::CANVAS_PNG,
        }
    }
}

struct App {
    pack: Pack,
    night_tex: Option<TextureHandle>,
    outlet_tex: Option<TextureHandle>,
    slate_tex: Option<TextureHandle>,
    day_tex: Option<TextureHandle>,
    name: String,
    volume: f32,
    show_canvas: bool,
    load_error: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let pack = Pack::DayRider;
        pack.apply(&cc.egui_ctx);

        let night = load_canvas(&cc.egui_ctx, "night-rider-canvas", Pack::NightRider);
        let outlet = load_canvas(&cc.egui_ctx, "dark-outlet-canvas", Pack::DarkOutlet);
        let slate = load_canvas(&cc.egui_ctx, "slate-rider-canvas", Pack::SlateRider);
        let day = load_canvas(&cc.egui_ctx, "day-rider-canvas", Pack::DayRider);

        let (night_tex, outlet_tex, slate_tex, day_tex, load_error) =
            match (night, outlet, slate, day) {
                (Ok(n), Ok(o), Ok(s), Ok(d)) => (Some(n), Some(o), Some(s), Some(d), None),
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => {
                    (None, None, None, None, Some(e))
                }
            };

        Self {
            pack,
            night_tex,
            outlet_tex,
            slate_tex,
            day_tex,
            name: pack.name().to_owned(),
            volume: 0.65,
            show_canvas: true,
            load_error,
        }
    }

    fn texture(&self) -> Option<&TextureHandle> {
        match self.pack {
            Pack::NightRider => self.night_tex.as_ref(),
            Pack::DarkOutlet => self.outlet_tex.as_ref(),
            Pack::SlateRider => self.slate_tex.as_ref(),
            Pack::DayRider => self.day_tex.as_ref(),
        }
    }
}

fn load_canvas(ctx: &egui::Context, id: &str, pack: Pack) -> Result<TextureHandle, String> {
    let img = ImageReader::new(Cursor::new(pack.canvas_png()))
        .with_guessed_format()
        .map_err(|e| format!("{id}: format: {e}"))?
        .decode()
        .map_err(|e| format!("{id}: decode: {e}"))?
        .into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    // UV repeat at 1:1 pixels — cell size stays fixed when the window resizes.
    let opts = TextureOptions::LINEAR_REPEAT;
    Ok(ctx.load_texture(id, color, opts))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        egui::Panel::top("theme_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Theme:");
                let mut changed = false;
                changed |= ui
                    .selectable_value(&mut self.pack, Pack::NightRider, Pack::NightRider.name())
                    .changed();
                changed |= ui
                    .selectable_value(&mut self.pack, Pack::DarkOutlet, Pack::DarkOutlet.name())
                    .changed();
                changed |= ui
                    .selectable_value(&mut self.pack, Pack::SlateRider, Pack::SlateRider.name())
                    .changed();
                changed |= ui
                    .selectable_value(&mut self.pack, Pack::DayRider, Pack::DayRider.name())
                    .changed();
                if changed {
                    self.pack.apply(&ctx);
                    self.name = self.pack.name().to_owned();
                }
                ui.separator();
                if let Some(tex) = self.texture() {
                    ui.monospace(format!("canvas {}x{}", tex.size()[0], tex.size()[1]));
                } else if let Some(err) = &self.load_error {
                    ui.colored_label(egui::Color32::from_rgb(0xC8, 0x4A, 0x4A), err);
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            let rect = ui.max_rect();
            if self.show_canvas {
                if let Some(tex) = self.texture() {
                    let tw = tex.size()[0] as f32;
                    let th = tex.size()[1] as f32;
                    // 1:1 pixels: UV grows with the window, cell size stays fixed.
                    let uv = egui::Rect::from_min_max(
                        egui::pos2(0.0, 0.0),
                        egui::pos2(rect.width() / tw, rect.height() / th),
                    );
                    ui.painter().image(tex.id(), rect, uv, egui::Color32::WHITE);
                }
            }

            egui::Window::new(format!("{} — preview", self.pack.name()))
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
                    if let Some(tex) = self.texture() {
                        ui.monospace(format!(
                            "pack={}, canvas={}x{}, png={} bytes",
                            self.pack.name(),
                            tex.size()[0],
                            tex.size()[1],
                            self.pack.canvas_png().len()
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
