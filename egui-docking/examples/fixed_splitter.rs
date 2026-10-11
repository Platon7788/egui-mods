//! Фиксированная раскладка без вкладок; `--seconds 10` для нативной проверки.
use egui::{Rect, UiBuilder, pos2, vec2};
use egui_docking::{DockTheme, SplitAxis, SplitterConfig, splitter};

struct Demo {
    width: f32,
    height: f32,
    keyboard: bool,
    dark: bool,
    saves: usize,
    started: std::time::Instant,
    seconds: Option<f32>,
    capture: Option<std::path::PathBuf>,
    frames: usize,
}

impl eframe::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let _ = frame;
        self.frames += 1;
        if self.capture.is_some() {
            if self.frames < 3 {
                ui.ctx().request_repaint();
            }
            if self.frames == 3 {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let images = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            });
            for image in images {
                use std::io::Write;
                let path = self.capture.take().expect("один снимок");
                let mut file =
                    std::io::BufWriter::new(std::fs::File::create(path).expect("файл снимка"));
                writeln!(file, "P6\n{} {}\n255", image.width(), image.height()).unwrap();
                for p in &image.pixels {
                    file.write_all(&[p.r(), p.g(), p.b()]).unwrap();
                }
            }
        }
        if let Some(seconds) = self.seconds {
            let remaining = seconds - self.started.elapsed().as_secs_f32();
            if remaining <= 0.0 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f32(remaining));
            }
        }
        ui.ctx().set_visuals(if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        ui.set_style(ui.ctx().style_of(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        }));
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut self.keyboard,
                "Keyboard resize (Tab / arrows / Shift / Home / End)",
            );
            ui.checkbox(&mut self.dark, "Dark");
            ui.label(format!("Committed changes: {}", self.saves));
        });
        let theme = if self.dark {
            DockTheme::dark()
        } else {
            DockTheme::light()
        };
        let rect = ui.available_rect_before_wrap();
        let gap = 8.0;
        let config = SplitterConfig {
            min: 140.0,
            max: (rect.width() - gap - 200.0).max(0.0),
            default_size: 240.0,
            resizable: true,
            keyboard_splitters: self.keyboard,
            ..Default::default()
        };
        let bar = Rect::from_center_size(
            pos2(rect.left() + self.width + gap * 0.5, rect.center().y),
            vec2(gap, rect.height()),
        );
        let out = splitter(
            ui,
            ui.id().with("column"),
            SplitAxis::Horizontal,
            &mut self.width,
            bar,
            &config,
            &theme,
        );
        self.saves += usize::from(out.committed);
        let config = SplitterConfig {
            min: 80.0,
            max: (rect.height() - gap - 100.0).max(0.0),
            default_size: 170.0,
            label: "Segments / Functions".into(),
            ..config
        };
        let bar = Rect::from_center_size(
            pos2(
                rect.left() + self.width * 0.5,
                rect.top() + self.height + gap * 0.5,
            ),
            vec2(self.width, gap),
        );
        let out = splitter(
            ui,
            ui.id().with("rows"),
            SplitAxis::Vertical,
            &mut self.height,
            bar,
            &config,
            &theme,
        );
        self.saves += usize::from(out.committed);
        let left = Rect::from_min_size(rect.min, vec2(self.width, rect.height()));
        let upper = Rect::from_min_max(left.min, pos2(left.right(), left.top() + self.height));
        let lower = Rect::from_min_max(pos2(left.left(), upper.bottom() + gap), left.max);
        let right = Rect::from_min_max(pos2(left.right() + gap, rect.top()), rect.max);
        for (area, title, lines) in [
            (upper, "Segments", 5),
            (lower, "Functions", 8),
            (right, "Listing", 18),
        ] {
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.set_clip_rect(area.intersect(rect));
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_size((area.size() - vec2(16.0, 16.0)).max(vec2(0.0, 0.0)));
                    ui.heading(title);
                    for i in 0..lines {
                        ui.monospace(format!("{:08X}   {} {i}", 0x140001000_u64 + i * 16, title));
                    }
                });
            });
        }
        ui.allocate_rect(rect, egui::Sense::hover());
    }
}

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args().collect();
    let seconds = args
        .windows(2)
        .find(|a| a[0] == "--seconds")
        .and_then(|a| a[1].parse::<f32>().ok())
        .filter(|s| s.is_finite() && *s > 0.0);
    let capture = args
        .windows(2)
        .find(|a| a[0] == "--capture")
        .map(|a| std::path::PathBuf::from(&a[1]));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Standalone splitters",
        options,
        Box::new(move |_| {
            Ok(Box::new(Demo {
                width: 240.0,
                height: 170.0,
                keyboard: true,
                dark: !args.iter().any(|a| a == "--light"),
                saves: 0,
                started: std::time::Instant::now(),
                seconds,
                capture,
                frames: 0,
            }))
        }),
    )
}
