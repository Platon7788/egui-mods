//! **Dark Outlet** — почти чёрный индустриальный хром с ярким синим
//! акцентом.
//!
//! Палитра снята с эталона VCL Style Viewer «Dark Outlet Media»
//! (`assets/reference.png`). Глубже Night Rider; синий выделения и CTA
//! ярче (`#3871B8`). Текстовые токены подняты до контраста WCAG AA
//! (≥ 4.5:1 на `ground`/`surface`/`well`).
//!
//! Тайловый фон: `CANVAS_PNG` (`assets/canvas.png`, фича `canvas`, по
//! умолчанию включена) — едва заметная угольная микротекстура.

use egui_theme::{Rgba8, SemanticTokens, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Имя для списков тем.
pub const NAME: &str = "Dark Outlet";

/// Байты тайлового PNG (`assets/canvas.png`).
///
/// Загружайте с `TextureOptions::LINEAR_REPEAT`.
#[cfg(feature = "canvas")]
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

#[cfg(feature = "canvas")]
const CANVAS: Option<&[u8]> = Some(CANVAS_PNG);
#[cfg(not(feature = "canvas"))]
const CANVAS: Option<&[u8]> = None;

/// Семантическая палитра Dark Outlet Media.
pub const PALETTE: ThemePalette = ThemePalette {
    ground: Rgba8::rgb(0x14, 0x14, 0x14),
    surface: Rgba8::rgb(0x24, 0x24, 0x24),
    well: Rgba8::rgb(0x10, 0x10, 0x10),
    hair: Rgba8::rgb(0x30, 0x30, 0x30),
    ink: Rgba8::rgb(0xF0, 0xF0, 0xF0),
    // Было `#8C8C8C`: поднято вслед за muted, чтобы ступени текста
    // (ink > ink_dim > muted) остались различимы.
    ink_dim: Rgba8::rgb(0xA1, 0xA1, 0xA1),
    // Было `#686868` (2.79:1 на surface) — поднято до AA.
    muted: Rgba8::rgb(0x8C, 0x8C, 0x8C),
    accent: Rgba8::rgb(0x38, 0x71, 0xB8),
    selection_ink: Rgba8::rgb(0xE8, 0xF0, 0xFC),
    cta: Rgba8::rgb(0x38, 0x71, 0xB8),
    cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    ok: Rgba8::rgb(0x5C, 0xC0, 0x8A),
    warn: Rgba8::rgb(0xD0, 0xB0, 0x48),
    // Было `#C84A4A` (3.35:1 на surface) — тот же тон, светлее.
    danger: Rgba8::rgb(0xD3, 0x6E, 0x6E),
    corner: 2.0,
    is_dark: true,
};

/// Явные смысловые токены потребителя пака: 8 категорий (красный, оранжевый,
/// жёлтый, зелёный, бирюзовый, голубой, синий, фиолетовый) и пурпурный
/// «особый» цвет. Светлота подобрана под >= 3:1 на `ground`/`surface`/`well`,
/// попарно ΔE >= 18 (тесты `egui-theme/tests/semantic.rs`).
pub const SEMANTIC: SemanticTokens = SemanticTokens {
    categorical: [
        Rgba8::rgb(0xCF, 0x3B, 0x30),
        Rgba8::rgb(0xCF, 0x80, 0x30),
        Rgba8::rgb(0xCF, 0xBF, 0x30),
        Rgba8::rgb(0x30, 0xCF, 0x36),
        Rgba8::rgb(0x30, 0xCF, 0xB9),
        Rgba8::rgb(0x30, 0x9A, 0xCF),
        Rgba8::rgb(0x56, 0x67, 0xD7),
        Rgba8::rgb(0x8F, 0x51, 0xD6),
    ],
    special: Rgba8::rgb(0xCF, 0x30, 0xA4),
};

/// Дескриптор пака для списков и настроек (`id = "dark-outlet"`).
pub static PACK: ThemePack = ThemePack {
    id: "dark-outlet",
    name: NAME,
    palette: PALETTE,
    canvas_png: CANVAS,
};

/// Применить Dark Outlet к контексту egui.
pub fn apply(ctx: &egui::Context) {
    egui_theme::apply(ctx, &PALETTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deeper_than_night_rider_ground() {
        // Фон Dark Outlet темнее `#202020` Night Rider.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x14, 0x14, 0x14));
    }

    #[test]
    fn accent_is_vivid_blue() {
        assert_eq!(PALETTE.accent, Rgba8::rgb(0x38, 0x71, 0xB8));
        assert_eq!(PALETTE.cta, PALETTE.accent);
    }

    #[cfg(feature = "canvas")]
    #[test]
    fn canvas_is_png() {
        assert!(CANVAS_PNG.len() > 32);
        assert_eq!(&CANVAS_PNG[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(PACK.canvas_png, Some(CANVAS_PNG));
    }

    #[cfg(not(feature = "canvas"))]
    #[test]
    fn no_canvas_without_feature() {
        assert!(PACK.canvas_png.is_none());
    }

    #[test]
    fn ground_matches_canvas_intent() {
        // Ячейка 4×4 генератора в среднем даёт ground `#141414`.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x14, 0x14, 0x14));
    }
}
