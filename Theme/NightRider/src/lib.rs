//! **Night Rider** — dense charcoal chrome with a muted steel-blue accent.
//!
//! Palette sampled from the VCL Style Viewer "Night Rider" reference in
//! `assets/reference.png`.
//!
//! Tileable backdrop: [`CANVAS_PNG`] (`assets/canvas.png`) — pointy-top hex
//! grid in muted steel (`#3A4E68`), regenerated via `scripts/gen_canvas.py`.

use egui_theme::{Rgba8, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Display name for theme pickers.
pub const NAME: &str = "Night Rider";

/// Tileable canvas PNG bytes (`assets/canvas.png`).
///
/// Load with any PNG decoder, then upload with
/// `TextureOptions::LINEAR_REPEAT` so the hex grid wraps seamlessly.
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

/// Night Rider semantic palette.
///
/// Ground/surface sit in the `#20`–`#38` charcoal band; accent is the progress /
/// active steel blue (`#476BA2`) from the reference.
pub const PALETTE: ThemePalette = ThemePalette {
    ground: Rgba8::rgb(0x20, 0x20, 0x20),
    surface: Rgba8::rgb(0x30, 0x30, 0x30),
    well: Rgba8::rgb(0x1A, 0x1A, 0x1A),
    hair: Rgba8::rgb(0x48, 0x48, 0x48),
    ink: Rgba8::rgb(0xC0, 0xC0, 0xC0),
    ink_dim: Rgba8::rgb(0xA8, 0xA8, 0xA8),
    muted: Rgba8::rgb(0x78, 0x78, 0x78),
    accent: Rgba8::rgb(0x47, 0x6B, 0xA2),
    cta: Rgba8::rgb(0x47, 0x6B, 0xA2),
    cta_ink: Rgba8::rgb(0xF0, 0xF0, 0xF0),
    ok: Rgba8::rgb(0x6B, 0xB8, 0x8A),
    warn: Rgba8::rgb(0xC8, 0xA8, 0x50),
    danger: Rgba8::rgb(0xC0, 0x60, 0x58),
    corner: 2.0,
    is_dark: true,
};

/// Pack descriptor for runtime pickers and settings (`id = "night-rider"`).
pub static PACK: ThemePack = ThemePack {
    id: "night-rider",
    name: NAME,
    palette: PALETTE,
    canvas_png: Some(CANVAS_PNG),
};

/// Apply Night Rider visuals to an egui context.
pub fn apply(ctx: &egui::Context) {
    egui_theme::apply(ctx, &PALETTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_is_steel_blue() {
        assert_eq!(PALETTE.accent, Rgba8::rgb(0x47, 0x6B, 0xA2));
    }

    #[test]
    fn canvas_is_png() {
        assert!(CANVAS_PNG.len() > 32);
        assert_eq!(&CANVAS_PNG[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn ground_matches_canvas_intent() {
        // Canvas generator fills with Night Rider ground `#202020`.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x20, 0x20, 0x20));
    }
}
