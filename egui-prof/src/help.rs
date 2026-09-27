//! Окно справки по управлению («?»): все жесты и клавиши панели в две
//! колонки «жест — действие» строками [`crate::ProfStrings::help_rows`]
//! (язык — набор строк темы). Открывается клавишей «?» над панелью или
//! кнопкой «?» панели; закрывается ими же, Esc или кнопкой «Закрыть».

use egui::{Align2, Id, Key, Modifiers, Rect, RichText, Ui};

use crate::state::ProfState;
use crate::theme::ProfTheme;

/// Клавиши справки кадра: «?» над панелью (не в поле ввода) —
/// открыть/закрыть, Esc при открытой — закрыть (и не снимать выделение
/// таймлайна).
pub(crate) fn keys(ui: &Ui, rect: Rect, st: &mut ProfState) {
    let ctx = ui.ctx();
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let over = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| rect.contains(p));
    let question = ui.input(|i| {
        i.key_pressed(Key::Questionmark)
            || i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Text(t) if t == "?"))
    });
    if question && (over || st.help_open) {
        st.help_open = !st.help_open;
    }
    if st.help_open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        st.help_open = false;
    }
}

/// Окно справки поверх панели `rect`.
pub(crate) fn show(ui: &Ui, id: Id, rect: Rect, theme: &ProfTheme, st: &mut ProfState) {
    if !st.help_open {
        return;
    }
    let mut close = false;
    egui::Area::new(id.with("help"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_CENTER)
        .fixed_pos(rect.center())
        .constrain_to(rect)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(theme.lane_header_bg)
                .stroke(egui::Stroke::new(1.0, theme.separator))
                .corner_radius(6.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(theme.strings.help_title.as_ref())
                                .strong()
                                .color(theme.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui.button(theme.strings.help_close.as_ref()).clicked();
                        });
                    });
                    ui.separator();
                    egui::Grid::new(id.with("help-grid"))
                        .num_columns(2)
                        .spacing([18.0, 4.0])
                        .show(ui, |ui| {
                            for row in theme.strings.help_rows() {
                                let (gesture, action) = row.split_once('\t').unwrap_or((row, ""));
                                ui.label(RichText::new(gesture).color(theme.text));
                                ui.label(RichText::new(action).color(theme.text_weak));
                                ui.end_row();
                            }
                        });
                });
        });
    if close {
        st.help_open = false;
    }
}
