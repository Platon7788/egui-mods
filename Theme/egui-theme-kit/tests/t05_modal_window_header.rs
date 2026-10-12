#![cfg(all(feature = "packs", feature = "window", feature = "modal"))]

//! Окно и модалка одной темы: оконный заголовок модалки
//! (`Modal::window_header`) берёт цвета из тех же токенов, что `window_theme`.

#[test]
fn t05_modal_window_header_uses_window_theme_tokens() {
    let palette = egui_theme_kit::default_pack().palette;
    let window = egui_theme_kit::widgets::window_theme(&palette);
    let modal = egui_theme_kit::widgets::modal_theme(&palette);
    assert_eq!(Some(modal.title_bg), window.title_bg);
    assert_eq!(Some(modal.separator), window.title_separator);
    assert_eq!(Some(modal.title_color), window.text);
    assert_eq!(modal.close, window.close);
    assert_eq!(modal.window_corner_radius, window.corner_radius);
    assert_eq!(
        modal.header,
        egui_modal::ModalHeader::Card,
        "умолчание не меняется"
    );
}
