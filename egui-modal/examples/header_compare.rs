//! Сравнение заголовков: окно `egui-window` и модалка одной темы.
//!
//! Аргумент: `card` (карточный заголовок), `window` (оконный заголовок,
//! по умолчанию), `scroll` (оконный заголовок и длинное тело с полосой
//! прокрутки). Затемнение выключено, чтобы заголовки сравнивались вплотную.

use eframe::egui::{self, Color32, FontId, Stroke};
use egui_modal::{ButtonKind, Modal, ModalTheme};
use egui_window::{WindowPanel, WindowTheme};

const TITLE_BG: Color32 = Color32::from_rgb(34, 38, 48);
const BODY: Color32 = Color32::from_rgb(24, 27, 34);
const HAIR: Color32 = Color32::from_rgb(58, 64, 78);
const INK: Color32 = Color32::from_rgb(222, 226, 234);
const DANGER: Color32 = Color32::from_rgb(220, 90, 90);

struct App {
    mode: String,
    open: bool,
}

fn window_theme() -> WindowTheme {
    let mut t = WindowTheme::DEFAULT;
    t.body_bg = Some(BODY);
    t.title_bg = Some(TITLE_BG);
    t.title_separator = Some(HAIR);
    t.border = Some(HAIR);
    t.text = Some(INK);
    t.close = DANGER;
    t
}

fn modal_theme(ctx: &egui::Context) -> ModalTheme {
    let mut t = ModalTheme::from_visuals(&ctx.global_style().visuals);
    t.backdrop = Color32::TRANSPARENT;
    t.card_fill = BODY;
    t.card_stroke = Stroke::new(1.0, HAIR);
    t.separator = HAIR;
    t.title_bg = TITLE_BG;
    t.title_color = INK;
    t.close = DANGER;
    t
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label("фон приложения");
        });
        let theme = window_theme();
        let _ = WindowPanel::new("cmp-window")
            .title("Настройки")
            .icon("★")
            .icon_font(FontId::proportional(14.0))
            .open(&mut true)
            .theme(&theme)
            .default_pos([24.0, 40.0])
            .default_size([380.0, 200.0])
            .show(&ctx, |ui| {
                ui.label("Окно egui-window");
            });

        let mtheme = modal_theme(&ctx);
        let mode = self.mode.clone();
        let mut m = Modal::new("cmp-modal")
            .title("Настройки")
            .theme(&mtheme)
            .decision_preset()
            .max_height(260.0)
            .open(&mut self.open);
        if mode != "card" {
            m = m
                .window_header(true)
                .title_icon("★", FontId::proportional(14.0));
        }
        let _ = m.show(&ctx, |ui, med| {
            if mode == "scroll" {
                for i in 0..14 {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(format!("Группа {i}"));
                    });
                }
            } else {
                ui.label("Модалка egui-modal");
            }
            med.footer(
                ui,
                |_, _| {},
                |ui, s| {
                    let _ = s.button(ui, "Ок", ButtonKind::Primary).primary();
                },
            );
        });
        self.open = true;
    }
}

fn main() -> eframe::Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "window".into());
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 380.0])
            .with_position([60.0, 60.0]),
        ..Default::default()
    };
    eframe::run_native(
        "modal-header-compare",
        opts,
        Box::new(move |_cc| {
            Ok(Box::new(App {
                mode: mode.clone(),
                open: true,
            }))
        }),
    )
}
