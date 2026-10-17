#![cfg(all(feature = "icons", feature = "night-rider", feature = "day-rider"))]

use egui_icons::IconTheme;
use egui_icons::icons::{ICON_ADD, ICON_CLOSE, ICON_DELETE, ICON_SAVE, ICON_UNDO};
use egui_theme_kit::{ActiveTheme, widgets::icon_theme};

fn pack(id: &str) -> &'static egui_theme::ThemePack {
    egui_theme_kit::by_id(id).expect("пак в сборке")
}

#[test]
fn t07_bridge_maps_roles_to_palette() {
    for p in egui_theme_kit::packs() {
        let t = icon_theme(&p.palette);
        assert_eq!(t.create, p.palette.ok.to_color32());
        assert_eq!(t.edit, p.palette.accent.to_color32());
        assert_eq!(t.revert, p.palette.warn.to_color32());
        assert_eq!(t.danger, p.palette.danger.to_color32());
    }
}

#[test]
fn t07_active_theme_puts_icon_colors_into_the_context_and_follows_switch() {
    let ctx = egui::Context::default();
    let night = pack("night-rider");
    let day = pack("day-rider");
    let mut theme = ActiveTheme::new(&ctx, night);
    assert_eq!(IconTheme::get(&ctx), Some(icon_theme(&night.palette)));
    assert_eq!(
        ICON_DELETE.color(&ctx),
        Some(night.palette.danger.to_color32())
    );
    assert_eq!(ICON_ADD.color(&ctx), Some(night.palette.ok.to_color32()));
    assert_eq!(
        ICON_SAVE.color(&ctx),
        Some(night.palette.accent.to_color32())
    );
    assert_eq!(ICON_UNDO.color(&ctx), Some(night.palette.warn.to_color32()));
    assert_eq!(ICON_CLOSE.color(&ctx), None, "нейтральный значок");

    assert!(theme.switch(&ctx, day));
    assert_eq!(
        ICON_DELETE.color(&ctx),
        Some(day.palette.danger.to_color32())
    );
}

#[test]
fn t07_overrides_reach_the_context() {
    let ctx = egui::Context::default();
    let theme = ActiveTheme::new(&ctx, pack("night-rider"))
        .with_overrides(|_, w| w.icons.danger = egui::Color32::from_rgb(1, 2, 3));
    assert_eq!(
        ICON_DELETE.color(&ctx),
        Some(egui::Color32::from_rgb(1, 2, 3))
    );
    assert_eq!(
        theme.widgets().icons.danger,
        egui::Color32::from_rgb(1, 2, 3)
    );
}
