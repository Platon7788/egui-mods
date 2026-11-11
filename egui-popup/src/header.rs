//! Заголовок панели с крестиком «закрыть».

use egui::{Label, RichText, Role, Sense, Ui, Vec2, WidgetInfo};
use egui_mods_core::chrome::focus_ring;
use egui_mods_core::overlay::OverlaySkin;
use egui_mods_core::paint::cross;

/// Сторона кнопки-крестика, точки.
const CLOSE_SIDE: f32 = 18.0;
/// Половина диагонали крестика, точки.
const CLOSE_HALF: f32 = 4.0;

/// Заголовок панели: жирный `title` слева, крестик справа, под ним
/// разделитель. Не помещающийся заголовок обрезается многоточием (полный
/// текст — во всплывающей подсказке), крестик остаётся внутри панели. Возвращает `true`, когда панель нужно закрыть (клик или
/// Enter/Space по крестику с клавиатуры).
///
/// - `close_label` — подпись кнопки для скринридера (`WidgetInfo` роли
///   `Button`): сам глиф ничего не говорит;
/// - `close_hover` — подсказка при наведении (пустая — без подсказки).
///
/// Состояния кнопки: наведение — подложка [`OverlaySkin::hover_bg`] внутри
/// её прямоугольника, без акцентной заливки; фокус с клавиатуры — рамка 1 px
/// `StrokeKind::Inside`; крестик всегда цвета [`OverlaySkin::close`].
///
/// ```
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// if egui_popup::header(ui, &skin, "Search", "Close", "Close (Esc)") {
///     // убрать панель
/// }
/// # });
/// ```
pub fn header(
    ui: &mut Ui,
    skin: &OverlaySkin,
    title: &str,
    close_label: &str,
    close_hover: &str,
) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        // Длинный заголовок обрезается «…» (полный текст — в подсказке
        // egui при наведении), а не выталкивает крестик за край панели.
        let room = ui.available_width() - CLOSE_SIDE - ui.spacing().item_spacing.x;
        ui.scope(|ui| {
            ui.set_max_width(room.max(0.0));
            ui.add(Label::new(RichText::new(title).strong()).truncate());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(CLOSE_SIDE), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, close_label));
            if ui.is_rect_visible(rect) {
                let painter = ui.painter();
                if r.hovered() || r.is_pointer_button_down_on() {
                    painter.rect_filled(rect, 2.0, skin.hover_bg);
                }
                cross(painter, rect.center(), CLOSE_HALF, (1.5, skin.close));
                if r.has_focus() {
                    focus_ring(painter, rect, skin.accent);
                }
            }
            let r = if close_hover.is_empty() {
                r
            } else {
                r.on_hover_text(close_hover)
            };
            if r.clicked() {
                close = true;
            }
        });
    });
    ui.separator();
    close
}
