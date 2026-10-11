//! Общий источник цветов доступен при отключённых bridges и packs.
use egui_theme::{Rgba8, ThemePalette};

#[test]
fn splitter_colors_are_available_without_dock_and_track_custom_palette() {
    let c = Rgba8::rgb(10, 20, 30);
    let p = ThemePalette {
        ground: c,
        surface: c,
        well: c,
        hair: Rgba8::rgb(37, 59, 83),
        ink: c,
        ink_dim: c,
        muted: c,
        accent: Rgba8::rgb(173, 211, 239),
        selection_ink: c,
        cta: c,
        cta_ink: c,
        ok: c,
        warn: c,
        danger: c,
        corner: 4.0,
        is_dark: true,
    };
    let colors = egui_theme_kit::widgets::splitter_colors(&p);
    assert_eq!(
        colors,
        [
            egui_theme::readable_on(p.hair, &[p.ground, p.surface, p.well], 3.0).to_color32(),
            egui_theme::mix(
                egui_theme::readable_on(p.hair, &[p.ground, p.surface, p.well], 3.0),
                p.accent,
                0.5
            ),
            p.accent.to_color32()
        ]
    );
    #[cfg(feature = "dock")]
    {
        let theme = egui_theme_kit::widgets::dock_theme(&p);
        assert_eq!(
            colors,
            [theme.splitter, theme.splitter_hover, theme.splitter_active]
        );
    }
}

#[test]
fn resting_splitter_has_graphical_contrast_on_all_panel_backgrounds() {
    let c = Rgba8::rgb(24, 30, 40);
    let p = ThemePalette {
        ground: c,
        surface: c,
        well: c,
        hair: c,
        ink: c,
        ink_dim: c,
        muted: c,
        accent: Rgba8::rgb(100, 180, 255),
        selection_ink: c,
        cta: c,
        cta_ink: c,
        ok: c,
        warn: c,
        danger: c,
        corner: 4.0,
        is_dark: true,
    };
    let color = egui_theme_kit::widgets::splitter_colors(&p)[0];
    let rest = Rgba8::rgb(color.r(), color.g(), color.b());
    for bg in [p.ground, p.surface, p.well] {
        assert!(egui_theme::contrast_ratio(rest, bg) >= 3.0);
    }
}

#[test]
fn shipped_packs_keep_resting_splitter_visible() {
    for pack in egui_theme_kit::packs() {
        let p = &pack.palette;
        let color = egui_theme_kit::widgets::splitter_colors(p)[0];
        let rest = Rgba8::rgb(color.r(), color.g(), color.b());
        for bg in [p.ground, p.surface, p.well] {
            assert!(egui_theme::contrast_ratio(rest, bg) >= 3.0, "{}", pack.id);
        }
    }
}
