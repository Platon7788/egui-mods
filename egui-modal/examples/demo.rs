//! Демо `egui-modal`. Кнопки открывают разные варианты модалок:
//! info/warning/error/danger. Enter — primary, Esc — cancel.

use eframe::egui;
use egui_modal::{ButtonKind, Modal, ModalAction, ModalIcon};

#[derive(Default)]
struct App {
    show_info: bool,
    show_confirm: bool,
    show_danger: bool,
    last: String,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("egui-modal — demo");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Info").clicked() {
                    self.show_info = true;
                }
                if ui.button("Confirm").clicked() {
                    self.show_confirm = true;
                }
                if ui.button("Danger").clicked() {
                    self.show_danger = true;
                }
            });
            ui.add_space(20.0);
            if !self.last.is_empty() {
                ui.label(format!("Последний результат: {}", self.last));
            }
        });

        let ctx = ui.ctx().clone();
        if self.show_info {
            let out = Modal::new("info")
                .title("К сведению")
                .icon(ModalIcon::Info)
                .open(&mut self.show_info)
                .show(&ctx, |ui, m| {
                    ui.label("Файл проекта сохранён в новой ревизии.");
                    m.footer(
                        |_ui, _s| {},
                        |ui, s| {
                            let _ = s.button(ui, "Ок", ButtonKind::Primary).primary();
                        },
                    );
                });
            if out.action == Some(ModalAction::Primary) {
                self.last = "info: Ok".into();
            }
        }
        if self.show_confirm {
            let out = Modal::new("confirm")
                .title("Перегруппировать окна?")
                .icon(ModalIcon::Question)
                .close_button(true)
                .open(&mut self.show_confirm)
                .show(&ctx, |ui, m| {
                    ui.label("Текущая раскладка будет сброшена к стандартной.");
                    m.footer(
                        |ui, s| {
                            let _ = s.button(ui, "Отмена", ButtonKind::Default).cancel();
                        },
                        |ui, s| {
                            let _ = s.button(ui, "Сбросить", ButtonKind::Primary).primary();
                        },
                    );
                });
            if out.action == Some(ModalAction::Primary) {
                self.last = "confirm: сброшено".into();
            } else if out.action.is_some_and(ModalAction::is_cancel) {
                self.last = "confirm: отмена".into();
            }
        }
        if self.show_danger {
            let out = Modal::new("danger")
                .title("Удалить проект?")
                .icon(ModalIcon::Error)
                .close_button(true)
                .open(&mut self.show_danger)
                .show(&ctx, |ui, m| {
                    ui.label(
                        "Это действие невозможно отменить. Все распакованные образы будут потеряны.",
                    );
                    m.footer(
                        |ui, s| {
                            let _ = s.button(ui, "Оставить", ButtonKind::Default).cancel();
                        },
                        |ui, s| {
                            let _ = s.button(ui, "Удалить", ButtonKind::Danger).primary();
                        },
                    );
                });
            if out.action == Some(ModalAction::Primary) {
                self.last = "danger: удалили".into();
            } else if out.action.is_some_and(ModalAction::is_cancel) {
                self.last = "danger: оставили".into();
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-modal demo",
        opts,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}
