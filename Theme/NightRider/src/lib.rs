//! **Night Rider** — плотный угольный хром с приглушённым стально-синим
//! акцентом.
//!
//! Палитра снята с эталона VCL Style Viewer «Night Rider»
//! (`assets/reference.png`); текстовые токены подняты до контраста WCAG AA
//! (≥ 4.5:1 на `ground`/`surface`/`well`).
//!
//! Тайловый фон: `CANVAS_PNG` (`assets/canvas.png`, фича `canvas`, по
//! умолчанию включена) — гексагональная сетка «pointy-top» приглушённой
//! сталью (`#3A4E68`), генератор — `scripts/gen_canvas.py`.

use egui_theme::{Rgba8, SemanticTokens, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Имя для списков тем.
pub const NAME: &str = "Night Rider";

/// Байты тайлового PNG (`assets/canvas.png`).
///
/// Декодируйте любым PNG-декодером и загрузите с
/// `TextureOptions::LINEAR_REPEAT`, чтобы сетка стыковалась без шва.
#[cfg(feature = "canvas")]
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

#[cfg(feature = "canvas")]
const CANVAS: Option<&[u8]> = Some(CANVAS_PNG);
#[cfg(not(feature = "canvas"))]
const CANVAS: Option<&[u8]> = None;

/// Семантическая палитра Night Rider.
///
/// `ground`/`surface` — в угольной полосе `#20`–`#38`; акцент — стальной
/// синий прогресса и активного хрома (`#476BA2`) с эталона.
pub const PALETTE: ThemePalette = ThemePalette {
    ground: Rgba8::rgb(0x20, 0x20, 0x20),
    surface: Rgba8::rgb(0x30, 0x30, 0x30),
    well: Rgba8::rgb(0x1A, 0x1A, 0x1A),
    hair: Rgba8::rgb(0x48, 0x48, 0x48),
    ink: Rgba8::rgb(0xC0, 0xC0, 0xC0),
    ink_dim: Rgba8::rgb(0xA8, 0xA8, 0xA8),
    // Было `#787878` (2.99:1 на surface) — поднято до AA.
    muted: Rgba8::rgb(0x99, 0x99, 0x99),
    accent: Rgba8::rgb(0x47, 0x6B, 0xA2),
    selection_ink: Rgba8::rgb(0xE0, 0xE8, 0xF4),
    cta: Rgba8::rgb(0x47, 0x6B, 0xA2),
    cta_ink: Rgba8::rgb(0xF0, 0xF0, 0xF0),
    ok: Rgba8::rgb(0x6B, 0xB8, 0x8A),
    warn: Rgba8::rgb(0xC8, 0xA8, 0x50),
    // Было `#C06058` (3.18:1 на surface) — тот же тон, светлее.
    danger: Rgba8::rgb(0xCF, 0x86, 0x80),
    corner: 2.0,
    is_dark: true,
};

/// Явные смысловые токены потребителя пака: 8 категорий (красный, оранжевый,
/// жёлтый, зелёный, бирюзовый, голубой, синий, фиолетовый) и пурпурный
/// «особый» цвет. Светлота подобрана под >= 3:1 на `ground`/`surface`/`well`,
/// попарно ΔE >= 18 (тесты `egui-theme/tests/semantic.rs`).
pub const SEMANTIC: SemanticTokens = SemanticTokens {
    categorical: [
        Rgba8::rgb(0xD4, 0x53, 0x49),
        Rgba8::rgb(0xCF, 0x80, 0x30),
        Rgba8::rgb(0xCF, 0xBF, 0x30),
        Rgba8::rgb(0x30, 0xCF, 0x36),
        Rgba8::rgb(0x30, 0xCF, 0xB9),
        Rgba8::rgb(0x30, 0x9A, 0xCF),
        Rgba8::rgb(0x66, 0x76, 0xDB),
        Rgba8::rgb(0x9A, 0x62, 0xDA),
    ],
    special: Rgba8::rgb(0xD2, 0x41, 0xAC),
};

/// Дескриптор пака для списков и настроек (`id = "night-rider"`).
pub static PACK: ThemePack = ThemePack {
    id: "night-rider",
    name: NAME,
    palette: PALETTE,
    canvas_png: CANVAS,
};

/// Применить Night Rider к контексту egui.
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
        // Генератор канваса заливает фон цветом ground `#202020`.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x20, 0x20, 0x20));
    }
}
