//! **Dark Outlet** — near-black industrial chrome with a vivid blue accent.
//!
//! Palette sampled from the VCL Style Viewer "Dark Outlet Media" reference in
//! `assets/reference.png`. Deeper than Night Rider; selection/CTA blue is
//! brighter (`#3871B8`).
//!
//! Tileable backdrop: [`CANVAS_PNG`] (`assets/canvas.png`) — subtle charcoal
//! micro-texture.

use egui_theme::{Rgba8, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Display name for theme pickers.
pub const NAME: &str = "Dark Outlet";

/// Tileable canvas PNG bytes (`assets/canvas.png`).
///
/// Upload with `TextureOptions::LINEAR_REPEAT`.
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

/// Dark Outlet Media semantic palette.
pub const PALETTE: ThemePalette = ThemePalette {
    ground: Rgba8::rgb(0x14, 0x14, 0x14),
    surface: Rgba8::rgb(0x24, 0x24, 0x24),
    well: Rgba8::rgb(0x10, 0x10, 0x10),
    hair: Rgba8::rgb(0x30, 0x30, 0x30),
    ink: Rgba8::rgb(0xF0, 0xF0, 0xF0),
    ink_dim: Rgba8::rgb(0x8C, 0x8C, 0x8C),
    muted: Rgba8::rgb(0x68, 0x68, 0x68),
    accent: Rgba8::rgb(0x38, 0x71, 0xB8),
    cta: Rgba8::rgb(0x38, 0x71, 0xB8),
    cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    ok: Rgba8::rgb(0x5C, 0xC0, 0x8A),
    warn: Rgba8::rgb(0xD0, 0xB0, 0x48),
    danger: Rgba8::rgb(0xC8, 0x4A, 0x4A),
    corner: 2.0,
    is_dark: true,
};

/// Pack descriptor for runtime pickers and settings (`id = "dark-outlet"`).
pub static PACK: ThemePack = ThemePack {
    id: "dark-outlet",
    name: NAME,
    palette: PALETTE,
    canvas_png: Some(CANVAS_PNG),
};

/// Apply Dark Outlet visuals to an egui context.
pub fn apply(ctx: &egui::Context) {
    egui_theme::apply(ctx, &PALETTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deeper_than_night_rider_ground() {
        // Dark Outlet ground channel is darker than Night Rider's `#202020`.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x14, 0x14, 0x14));
    }

    #[test]
    fn accent_is_vivid_blue() {
        assert_eq!(PALETTE.accent, Rgba8::rgb(0x38, 0x71, 0xB8));
        assert_eq!(PALETTE.cta, PALETTE.accent);
    }

    #[test]
    fn canvas_is_png() {
        assert!(CANVAS_PNG.len() > 32);
        assert_eq!(&CANVAS_PNG[..8], b"\x89PNG\r\n\x1a\n");
    }
}
