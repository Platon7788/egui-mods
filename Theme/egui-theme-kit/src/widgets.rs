//! Мосты «палитра → тема виджета».
//!
//! Принцип: **палитра управляет хромом** (фон, текст, линии, выделение,
//! акцент), **пресет крейта — семантикой** (цвета токенов листинга, категорий
//! байтов, рёбер графа). Поэтому каждая функция берёт за основу
//! `*Theme::dark()`/`light()` по `palette.is_dark` и переопределяет только
//! структурные цвета — смысловые остаются согласованными между собой.
//!
//! Мосты живут здесь, а не в виджетных крейтах, чтобы те ничего не знали о
//! темах; из-за orphan rule это свободные функции, а не `impl From`.

#![allow(dead_code)] // часть помощников используется только под фичами мостов

use egui_theme::{Rgba8, ThemePalette};

/// Цвет с заданной альфой.
#[inline]
fn a(c: Rgba8, alpha: u8) -> egui::Color32 {
    c.alpha(alpha).to_color32()
}

/// Полупрозрачная заливка выделения из акцента.
#[inline]
fn selection(p: &ThemePalette) -> egui::Color32 {
    a(p.accent, if p.is_dark { 70 } else { 60 })
}

/// Мягкая подсветка hover из ink.
#[inline]
fn hover(p: &ThemePalette) -> egui::Color32 {
    if p.is_dark {
        egui::Color32::from_white_alpha(14)
    } else {
        egui::Color32::from_black_alpha(10)
    }
}

#[cfg(feature = "hex")]
/// Тема `egui-hex` из палитры.
#[must_use]
pub fn hex_theme(p: &ThemePalette) -> egui_hex::HexTheme {
    let mut t = if p.is_dark {
        egui_hex::HexTheme::dark()
    } else {
        egui_hex::HexTheme::light()
    };
    t.bg = p.ground.to_color32();
    t.fg = p.ink.to_color32();
    t.fg_dim = p.ink_dim.to_color32();
    t.hair = p.hair.to_color32();
    t.accent = p.accent.to_color32();
    t.header_bg = p.surface.to_color32();
    t.header_fg = p.muted.to_color32();
    t.addr = p.muted.to_color32();
    t.selection = selection(p);
    t.selection_outline = a(p.accent, 200);
    t.cursor = a(p.accent, 150);
    t.cursor_inactive = a(p.accent, 60);
    t.hover = hover(p);
    t.text = p.ink.to_color32();
    t.overlay_bg = p.surface.to_color32();
    t.overlay_fg = p.ink.to_color32();
    t.overview_bg = p.well.to_color32();
    t.tooltip_warning = p.warn.to_color32();
    t.patched = p.warn.to_color32();
    t.hole = p.danger.to_color32();
    t.bookmark = p.warn.to_color32();
    t
}

#[cfg(feature = "listing")]
/// Тема `egui-listing` из палитры (цвета токенов — из пресета крейта).
#[must_use]
pub fn listing_theme(p: &ThemePalette) -> egui_listing::ListingTheme {
    let mut t = if p.is_dark {
        egui_listing::ListingTheme::dark()
    } else {
        egui_listing::ListingTheme::light()
    };
    t.bg = p.ground.to_color32();
    t.fg = p.ink.to_color32();
    t.fg_dim = p.ink_dim.to_color32();
    t.hair = p.hair.to_color32();
    t.accent = p.accent.to_color32();
    t.selection = selection(p);
    t.hover = hover(p);
    t.sticky_bg = p.surface.to_color32();
    t.addr = p.muted.to_color32();
    t.bytes = p.muted.to_color32();
    t.plain = p.ink.to_color32();
    t.arrow_active = p.accent.to_color32();
    t.progress = p.accent.to_color32();
    t.bookmark = p.warn.to_color32();
    t.tag_warning = p.danger.to_color32();
    t
}

#[cfg(feature = "graph")]
/// Тема `egui-graph` из палитры (цвета рёбер по смыслу — из пресета).
#[must_use]
pub fn graph_theme(p: &ThemePalette) -> egui_graph::GraphTheme {
    let mut t = if p.is_dark {
        egui_graph::GraphTheme::dark()
    } else {
        egui_graph::GraphTheme::light()
    };
    t.bg = p.ground.to_color32();
    t.node_bg = p.surface.to_color32();
    t.node_border = p.hair.to_color32();
    t.header_bg = p.well.to_color32();
    t.title = p.ink.to_color32();
    t.subtitle = p.ink_dim.to_color32();
    t.text = p.ink.to_color32();
    t.text_dim = p.muted.to_color32();
    t.selection = p.accent.to_color32();
    t.selection_glow = a(p.accent, 90);
    t.marquee = p.accent.to_color32();
    t.marquee_fill = a(p.accent, 30);
    t.minimap_bg = p.well.to_color32();
    t.minimap_border = p.hair.to_color32();
    t.overlay_bg = p.surface.to_color32();
    t.overlay_fg = p.ink_dim.to_color32();
    t.focus_ring = p.accent.to_color32();
    t.tooltip_warning = p.warn.to_color32();
    t.entry = p.ok.to_color32();
    t.exit = p.danger.to_color32();
    t.block = p.accent.to_color32();
    t
}

#[cfg(feature = "vtable")]
/// Тема `egui-vtable` (её же использует `egui-vtree`).
#[must_use]
pub fn table_theme(p: &ThemePalette) -> egui_vtable::TableTheme {
    let mut t = egui_vtable::TableTheme::default();
    t.bg = p.ground.to_color32();
    t.fg = p.ink.to_color32();
    t.fg_dim = p.muted.to_color32();
    t.hair = a(p.hair, 160);
    t.selection = selection(p);
    t.hover = hover(p);
    t.header_bg = p.surface.to_color32();
    t.accent = p.accent.to_color32();
    t
}

#[cfg(feature = "tabs")]
/// Тема `egui-tabs`.
///
/// Форма вкладок — трапеция со скосом слева. Заливка активной берётся
/// из `TabItem::tab_color()` или из `accent`; для неактивных — той же
/// палитры, но с приглушением через `inactive_saturation`/`_darken`.
/// `tab_bg` / `tab_bg_hover` — база для кнопок `+`/`▾` в strip'е.
#[must_use]
pub fn tab_theme(p: &ThemePalette) -> egui_tabs::TabTheme {
    let mut t = egui_tabs::TabTheme::default();
    t.strip_bg = p.ground.to_color32();
    t.tab_bg = p.surface.to_color32();
    t.tab_bg_hover = mix(p.surface, p.accent, if p.is_dark { 0.12 } else { 0.08 });
    t.separator = p.hair.to_color32();
    t.text = p.ink.to_color32();
    t.text_muted = p.muted.to_color32();
    t.accent = p.accent.to_color32();
    t.dot_active = p.ok.to_color32();
    t.dot_inactive = p.muted.to_color32();
    t.dot_warning = p.warn.to_color32();
    t.dot_error = p.danger.to_color32();
    t.dot_dirty = p.accent.to_color32();
    // Мягкая тень под трапецией — «наплыв» вкладок над контентом.
    t.tab_shadow = if p.is_dark {
        egui::Color32::from_black_alpha(80)
    } else {
        egui::Color32::from_black_alpha(45)
    };
    // «Мутность» неактивных зависит от темы: в тёмной паке нужен более
    // сильный контраст (сильнее desaturation), в светлой — мягче.
    t.inactive_saturation = if p.is_dark { 0.50 } else { 0.60 };
    t.inactive_darken = if p.is_dark { 0.40 } else { 0.20 };
    // Градиент осветляет верх на 20-30% — в тёмной теме заметнее.
    t.gradient_lighten = if p.is_dark { 0.28 } else { 0.20 };
    t
}

/// Смешать два токена (`t` — доля второго).
fn mix(x: Rgba8, y: Rgba8, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |a: u8, b: u8| (f32::from(a) * (1.0 - t) + f32::from(b) * t).round() as u8;
    egui::Color32::from_rgb(f(x.0, y.0), f(x.1, y.1), f(x.2, y.2))
}

#[cfg(test)]
mod tests {
    #![allow(unused_imports)]
    use super::*;

    #[cfg(feature = "packs")]
    fn each_palette(mut f: impl FnMut(&ThemePalette)) {
        for pack in crate::packs() {
            f(&pack.palette);
        }
    }

    #[cfg(all(feature = "hex", feature = "packs"))]
    #[test]
    fn hex_bridge_uses_palette_chrome() {
        each_palette(|p| {
            let t = hex_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.fg, p.ink.to_color32());
            assert_eq!(t.accent, p.accent.to_color32());
            // Семантика (категории байтов) остаётся из пресета крейта.
            let preset = if p.is_dark {
                egui_hex::HexTheme::dark()
            } else {
                egui_hex::HexTheme::light()
            };
            assert_eq!(t.cat_printable, preset.cat_printable);
            // Фон и текст различимы.
            assert_ne!(t.bg, t.fg);
        });
    }

    #[cfg(all(feature = "listing", feature = "packs"))]
    #[test]
    fn listing_bridge_keeps_token_colors() {
        each_palette(|p| {
            let t = listing_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            let preset = if p.is_dark {
                egui_listing::ListingTheme::dark()
            } else {
                egui_listing::ListingTheme::light()
            };
            assert_eq!(t.mnemonic, preset.mnemonic);
            assert_eq!(t.accent, p.accent.to_color32());
        });
    }

    #[cfg(all(feature = "graph", feature = "packs"))]
    #[test]
    fn graph_bridge_sets_chrome() {
        each_palette(|p| {
            let t = graph_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.node_bg, p.surface.to_color32());
            assert_eq!(t.entry, p.ok.to_color32());
        });
    }

    #[cfg(all(feature = "vtable", feature = "packs"))]
    #[test]
    fn table_bridge_sets_chrome() {
        each_palette(|p| {
            let t = table_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.header_bg, p.surface.to_color32());
            assert_ne!(t.hair, t.bg);
        });
    }

    #[cfg(all(feature = "tabs", feature = "packs"))]
    #[test]
    fn tab_bridge_distinguishes_states() {
        each_palette(|p| {
            let t = tab_theme(p);
            // Hover-состояние strip-кнопок отличается от базовой заливки.
            assert_ne!(t.tab_bg, t.tab_bg_hover);
            // Акцент палитры прокидывается как есть — это база активной
            // вкладки, когда `TabItem::tab_color()` = None.
            assert_eq!(t.accent, p.accent.to_color32());
        });
    }
}
