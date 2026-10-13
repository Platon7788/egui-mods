#![cfg(all(
    feature = "packs",
    feature = "tabs",
    feature = "window",
    feature = "modal",
    feature = "listing"
))]

#[test]
fn t03_all_chrome_close_bridges_follow_custom_danger() {
    let mut palette = egui_theme_kit::default_pack().palette;
    palette.danger = egui_theme::Rgba8::rgb(13, 197, 109);
    let danger = palette.danger.to_color32();
    let colors = [
        (
            "tabs",
            egui_theme_kit::widgets::tab_theme_for(
                &palette,
                &egui_tabs::TabControlConfig::default(),
            )
            .close,
        ),
        (
            "window",
            egui_theme_kit::widgets::window_theme(&palette).close,
        ),
        (
            "modal",
            egui_theme_kit::widgets::modal_theme(&palette).close,
        ),
        (
            "listing",
            egui_theme_kit::widgets::listing_theme(&palette).close,
        ),
    ];
    let wrong: Vec<_> = colors
        .into_iter()
        .filter(|(_, color)| *color != danger)
        .collect();
    assert!(
        wrong.is_empty(),
        "custom danger must reach all Close roles: {wrong:?}"
    );
}
