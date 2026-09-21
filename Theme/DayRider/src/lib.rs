//! **Day Rider** — light chrome companion to Night Rider.
//!
//! Soft paper panels with a steel-sky accent (`#3D7EB8`). Backdrop
//! [`CANVAS_PNG`] is a continuous pointy-top hex network (soft blue/lavender
//! strokes on paper). Upload with `TextureOptions::LINEAR_REPEAT` and draw at
//! **1:1 pixels** so cell size stays fixed when the window resizes.
//! Regenerate via `scripts/gen_canvas.py` (do not change `R=10` / sheet size
//! without design approval).

use egui_theme::{Rgba8, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Display name for theme pickers.
pub const NAME: &str = "Day Rider";

/// Full-sheet hex-network PNG (`assets/canvas.png`, 1920×1200).
///
/// Upload with `TextureOptions::LINEAR_REPEAT` and sample UVs as
/// `rect_size / texture_size` so cells stay 1:1 pixels on resize.
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

/// Day Rider semantic palette (light).
pub const PALETTE: ThemePalette = ThemePalette {
    ground: Rgba8::rgb(0xF4, 0xF6, 0xF9),
    surface: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    well: Rgba8::rgb(0xE8, 0xEC, 0xF2),
    hair: Rgba8::rgb(0xC3, 0xCB, 0xD6),
    ink: Rgba8::rgb(0x1C, 0x24, 0x2E),
    ink_dim: Rgba8::rgb(0x5A, 0x66, 0x74),
    muted: Rgba8::rgb(0x8A, 0x95, 0xA3),
    accent: Rgba8::rgb(0x3D, 0x7E, 0xB8),
    cta: Rgba8::rgb(0x3D, 0x7E, 0xB8),
    cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    ok: Rgba8::rgb(0x2F, 0xA3, 0x6B),
    warn: Rgba8::rgb(0xC9, 0x92, 0x2A),
    danger: Rgba8::rgb(0xC9, 0x4A, 0x4A),
    corner: 2.0,
    is_dark: false,
};

/// Pack descriptor for runtime pickers and settings (`id = "day-rider"`).
pub static PACK: ThemePack = ThemePack {
    id: "day-rider",
    name: NAME,
    palette: PALETTE,
    canvas_png: Some(CANVAS_PNG),
};

/// Apply Day Rider visuals to an egui context.
pub fn apply(ctx: &egui::Context) {
    egui_theme::apply(ctx, &PALETTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_light_theme() {
        assert_eq!(PALETTE.ground, Rgba8::rgb(0xF4, 0xF6, 0xF9));
        let v = egui_theme::visuals(&PALETTE);
        assert!(!v.dark_mode, "Day Rider — светлая тема");
        assert_eq!(PACK.is_dark(), v.dark_mode);
    }

    #[test]
    fn accent_is_sky_blue() {
        assert_eq!(PALETTE.accent, Rgba8::rgb(0x3D, 0x7E, 0xB8));
        assert_eq!(PALETTE.cta, PALETTE.accent);
    }

    #[test]
    fn canvas_is_1920x1200_png() {
        // IHDR width/height at bytes 16..24 (big-endian) after 8-byte signature + 8-byte chunk hdr.
        assert!(CANVAS_PNG.len() > 24);
        let w = u32::from_be_bytes(CANVAS_PNG[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(CANVAS_PNG[20..24].try_into().unwrap());
        assert_eq!((w, h), (1920, 1200));
    }

    #[test]
    fn canvas_is_png() {
        assert!(CANVAS_PNG.len() > 32);
        assert_eq!(&CANVAS_PNG[..8], b"\x89PNG\r\n\x1a\n");
    }
}
