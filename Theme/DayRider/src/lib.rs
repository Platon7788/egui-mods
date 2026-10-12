//! **Day Rider** — светлый хром-компаньон Night Rider.
//!
//! Мягкие «бумажные» панели и небесно-стальной акцент (`#3B7AB2`).
//! Текстовые токены держат контраст WCAG AA (≥ 4.5:1 на
//! `ground`/`surface`/`well`).
//!
//! Фон `CANVAS_PNG` (фича `canvas`, по умолчанию включена; ~2.3 МБ) —
//! непрерывная гекс-сеть «pointy-top» (мягкие голубые/лавандовые линии на
//! бумаге). Загружайте с `TextureOptions::LINEAR_REPEAT` и рисуйте **1:1 по
//! пикселям**, чтобы размер ячейки не менялся при ресайзе окна. Генератор —
//! `scripts/gen_canvas.py` (не меняйте `R=10` / размер листа без
//! согласования дизайна).

use egui_theme::{Rgba8, SemanticTokens, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Имя для списков тем.
pub const NAME: &str = "Day Rider";

/// PNG гекс-сети на весь лист (`assets/canvas.png`, 1920×1200).
///
/// Загружайте с `TextureOptions::LINEAR_REPEAT` и берите UV как
/// `rect_size / texture_size`, чтобы ячейки оставались 1:1 при ресайзе.
#[cfg(feature = "canvas")]
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

#[cfg(feature = "canvas")]
const CANVAS: Option<&[u8]> = Some(CANVAS_PNG);
#[cfg(not(feature = "canvas"))]
const CANVAS: Option<&[u8]> = None;

/// Семантическая палитра Day Rider (светлая).
pub const PALETTE: ThemePalette = ThemePalette {
    ground: Rgba8::rgb(0xF4, 0xF6, 0xF9),
    surface: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    well: Rgba8::rgb(0xE8, 0xEC, 0xF2),
    hair: Rgba8::rgb(0xC3, 0xCB, 0xD6),
    ink: Rgba8::rgb(0x1C, 0x24, 0x2E),
    // Было `#5A6674`: затемнено вслед за muted, чтобы ступени текста
    // остались различимы.
    ink_dim: Rgba8::rgb(0x4E, 0x59, 0x65),
    // Было `#8A95A3` (2.56:1 на well) — затемнено до AA.
    muted: Rgba8::rgb(0x5F, 0x6A, 0x79),
    // Было `#3D7EB8`: белый текст CTA давал 4.31:1 — чуть темнее.
    accent: Rgba8::rgb(0x3B, 0x7A, 0xB2),
    selection_ink: Rgba8::rgb(0x12, 0x30, 0x4F),
    cta: Rgba8::rgb(0x3B, 0x7A, 0xB2),
    cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    // Было `#2FA36B` (2.95:1 на ground) — до 3:1 для нетекстовых меток.
    ok: Rgba8::rgb(0x2B, 0x96, 0x63),
    // Было `#C9922A` (2.75:1 на surface): охра на белом до AA только
    // темнее.
    warn: Rgba8::rgb(0x88, 0x63, 0x1C),
    // Было `#C94A4A` (3.88:1 на well).
    danger: Rgba8::rgb(0xBE, 0x39, 0x39),
    corner: 2.0,
    is_dark: false,
};

/// Явные смысловые токены потребителя пака: 8 категорий (красный, оранжевый,
/// жёлтый, зелёный, бирюзовый, голубой, синий, фиолетовый) и пурпурный
/// «особый» цвет. Светлота подобрана под >= 3:1 на `ground`/`surface`/`well`,
/// попарно ΔE >= 18 (тесты `egui-theme/tests/semantic.rs`).
pub const SEMANTIC: SemanticTokens = SemanticTokens {
    categorical: [
        Rgba8::rgb(0xC6, 0x39, 0x2F),
        Rgba8::rgb(0xBA, 0x73, 0x2C),
        Rgba8::rgb(0x8C, 0x82, 0x21),
        Rgba8::rgb(0x23, 0x95, 0x27),
        Rgba8::rgb(0x22, 0x91, 0x82),
        Rgba8::rgb(0x2C, 0x8A, 0xBA),
        Rgba8::rgb(0x2F, 0x43, 0xC6),
        Rgba8::rgb(0x75, 0x2F, 0xC6),
    ],
    special: Rgba8::rgb(0xC6, 0x2F, 0x9E),
};

/// Дескриптор пака для списков и настроек (`id = "day-rider"`).
pub static PACK: ThemePack = ThemePack {
    id: "day-rider",
    name: NAME,
    palette: PALETTE,
    canvas_png: CANVAS,
};

/// Применить Day Rider к контексту egui.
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
        assert_eq!(PALETTE.accent, Rgba8::rgb(0x3B, 0x7A, 0xB2));
        assert_eq!(PALETTE.cta, PALETTE.accent);
    }

    #[cfg(feature = "canvas")]
    #[test]
    fn canvas_is_1920x1200_png() {
        // IHDR: ширина/высота — байты 16..24 (big-endian) после 8-байтной
        // сигнатуры и 8-байтного заголовка чанка.
        assert!(CANVAS_PNG.len() > 24);
        let w = u32::from_be_bytes(CANVAS_PNG[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(CANVAS_PNG[20..24].try_into().unwrap());
        assert_eq!((w, h), (1920, 1200));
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
        // Генератор канваса заливает лист цветом ground `#F4F6F9`.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0xF4, 0xF6, 0xF9));
    }
}
