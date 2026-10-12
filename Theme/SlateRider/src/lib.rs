//! **Slate Rider** — родная палитра NxT: сланцево-серо-синий хром с
//! небесно-голубым акцентом `#5B9BD5`.
//!
//! Палитра снята с живой Dear ImGui-темы оригинального NxT
//! (`Dear-imgui-custom-mod/crate/src/theme/dark.rs`, заявка E-NxT —
//! `docs/E-NXT-FEEDBACK.md`, п. 1). Фоны и акцент — как в оригинале
//! (идентичность NxT); текстовые токены подняты до контраста WCAG AA
//! (≥ 4.5:1 на `ground`/`surface`/`well`) тем же тоном, светлее.
//!
//! Тайловый фон: `CANVAS_PNG` (`assets/canvas.png`, фича `canvas`, по
//! умолчанию включена) — еле заметная точечная сетка 64×64 в тоне `hair`
//! (точка каждые 8 px, крестик в узлах через 64 px), генератор —
//! `scripts/gen_canvas.py`.

use egui_theme::{Rgba8, SemanticTokens, ThemePack, ThemePalette};

pub use egui_theme::{apply as apply_palette, visuals};

/// Имя для списков тем.
pub const NAME: &str = "Slate Rider";

/// Байты тайлового PNG (`assets/canvas.png`, 64×64).
///
/// Декодируйте любым PNG-декодером и загрузите с
/// `TextureOptions::LINEAR_REPEAT`; рисуйте 1:1 (UV = пиксели окна /
/// пиксели тайла), чтобы точки не плыли.
#[cfg(feature = "canvas")]
pub const CANVAS_PNG: &[u8] = include_bytes!("../assets/canvas.png");

#[cfg(feature = "canvas")]
const CANVAS: Option<&[u8]> = Some(CANVAS_PNG);
#[cfg(not(feature = "canvas"))]
const CANVAS: Option<&[u8]> = None;

/// Семантическая палитра Slate Rider (константы оригинала NxT — в
/// комментариях).
pub const PALETTE: ThemePalette = ThemePalette {
    // `BG`: WindowBg, фон скроллбара.
    ground: Rgba8::rgb(0x2F, 0x34, 0x3E),
    // `BG_CHILD` / `BG_POPUP` / `TITLE_BG`.
    surface: Rgba8::rgb(0x31, 0x35, 0x3D),
    // `STATUSBAR_BG`: статус-бар и nav-рейл.
    well: Rgba8::rgb(0x2B, 0x2F, 0x38),
    // `BORDER`.
    hair: Rgba8::rgb(0x3F, 0x46, 0x54),
    // `FG`.
    ink: Rgba8::rgb(0xE0, 0xE4, 0xEA),
    // Промежуточный уровень текста E-NxT (в оригинале его нет).
    ink_dim: Rgba8::rgb(0xA9, 0xB6, 0xC4),
    // Было `#8A92A1` (3.93:1 на surface) — поднято до AA.
    muted: Rgba8::rgb(0x97, 0x9F, 0xAC),
    // `ACCENT`.
    accent: Rgba8::rgb(0x5B, 0x9B, 0xD5),
    // `FG` на выделении.
    selection_ink: Rgba8::rgb(0xE0, 0xE4, 0xEA),
    // Было `ACCENT #5B9BD5` c текстом `FG` (2.32:1) — тот же тон, темнее
    // (за `ACCENT_ACTIVE #4A8AC4`), чтобы светлый текст дал AA. Как у
    // Night Rider / Dark Outlet: светлые чернила на синей кнопке, а не
    // тёмные на акценте.
    cta: Rgba8::rgb(0x30, 0x78, 0xBA),
    // Белый на `cta` — 4.64:1.
    cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
    // `SUCCESS`.
    ok: Rgba8::rgb(0x5F, 0xB8, 0x70),
    // `WARNING`.
    warn: Rgba8::rgb(0xD9, 0xA6, 0x43),
    // Было `#E06060` (3.52:1 на surface) — тот же тон, светлее.
    danger: Rgba8::rgb(0xE7, 0x82, 0x82),
    corner: 6.0,
    is_dark: true,
};

/// Явные смысловые токены потребителя пака: 8 категорий (красный, оранжевый,
/// жёлтый, зелёный, бирюзовый, голубой, синий, фиолетовый) и пурпурный
/// «особый» цвет. Светлота подобрана под >= 3:1 на `ground`/`surface`/`well`,
/// попарно ΔE >= 18 (тесты `egui-theme/tests/semantic.rs`).
pub const SEMANTIC: SemanticTokens = SemanticTokens {
    categorical: [
        Rgba8::rgb(0xD6, 0x5A, 0x51),
        Rgba8::rgb(0xCF, 0x80, 0x30),
        Rgba8::rgb(0xCF, 0xBF, 0x30),
        Rgba8::rgb(0x30, 0xCF, 0x36),
        Rgba8::rgb(0x30, 0xCF, 0xB9),
        Rgba8::rgb(0x30, 0x9A, 0xCF),
        Rgba8::rgb(0x6A, 0x79, 0xDC),
        Rgba8::rgb(0x9F, 0x6A, 0xDC),
    ],
    special: Rgba8::rgb(0xD5, 0x4D, 0xB1),
};

/// Дескриптор пака для списков и настроек (`id = "slate-rider"`).
pub static PACK: ThemePack = ThemePack {
    id: "slate-rider",
    name: NAME,
    palette: PALETTE,
    canvas_png: CANVAS,
};

/// Применить Slate Rider к контексту egui.
pub fn apply(ctx: &egui::Context) {
    egui_theme::apply(ctx, &PALETTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_colors_match_nxt_original() {
        // Фоны и акцент — идентичность NxT, их не трогаем.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x2F, 0x34, 0x3E));
        assert_eq!(PALETTE.surface, Rgba8::rgb(0x31, 0x35, 0x3D));
        assert_eq!(PALETTE.well, Rgba8::rgb(0x2B, 0x2F, 0x38));
        assert_eq!(PALETTE.hair, Rgba8::rgb(0x3F, 0x46, 0x54));
        assert_eq!(PALETTE.accent, Rgba8::rgb(0x5B, 0x9B, 0xD5));
    }

    #[test]
    fn raised_tokens_meet_aa() {
        for fg in [PALETTE.muted, PALETTE.danger] {
            for bg in [PALETTE.ground, PALETTE.surface, PALETTE.well] {
                let r = egui_theme::contrast_ratio(fg, bg);
                assert!(r >= 4.5, "{fg:?} на {bg:?} = {r:.2}");
            }
        }
        assert!(egui_theme::contrast_ratio(PALETTE.cta_ink, PALETTE.cta) >= 4.5);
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
        // Генератор канваса заливает фон цветом ground `#2F343E`.
        assert_eq!(PALETTE.ground, Rgba8::rgb(0x2F, 0x34, 0x3E));
    }

    #[cfg(feature = "canvas")]
    mod tile {
        use super::super::{CANVAS_PNG, PALETTE};

        const TILE: u32 = 64;
        const STEP: u32 = 8;

        fn decode() -> image::RgbaImage {
            image::load_from_memory_with_format(CANVAS_PNG, image::ImageFormat::Png)
                .expect("валидный PNG")
                .to_rgba8()
        }

        fn ground() -> [u8; 4] {
            let g = PALETTE.ground;
            [g.0, g.1, g.2, 255]
        }

        /// Пиксель принадлежит крестику в узле (32, 32), плечи ±2.
        fn in_cross(x: u32, y: u32) -> bool {
            (y == 32 && x.abs_diff(32) <= 2) || (x == 32 && y.abs_diff(32) <= 2)
        }

        #[test]
        fn tile_is_64x64_and_opaque() {
            let img = decode();
            assert_eq!(img.dimensions(), (TILE, TILE));
            assert!(img.pixels().all(|p| p.0[3] == 255), "тайл непрозрачный");
        }

        #[test]
        fn pixels_are_ground_dots_or_cross_only() {
            let img = decode();
            let dot = img.get_pixel(0, 0).0;
            let cross = img.get_pixel(30, 32).0;
            assert_ne!(dot, ground());
            assert_ne!(cross, ground());
            for (x, y, p) in img.enumerate_pixels() {
                let want = if in_cross(x, y) {
                    cross
                } else if x % STEP == 0 && y % STEP == 0 {
                    dot
                } else {
                    ground()
                };
                assert_eq!(p.0, want, "пиксель ({x}, {y})");
            }
        }

        #[test]
        fn tile_is_seamless_on_the_8px_step() {
            // Шаг точек через шов тот же, что внутри тайла: последний столбец
            // (строка) с точкой — 56, следующий — 0 соседнего тайла, т.е.
            // 64 − 56 = 8. Правый/нижний край (63) — чистый фон, как и
            // столбец/строка 1: край согласован с началом по шагу 8.
            let img = decode();
            assert_eq!(TILE % STEP, 0);
            for i in 0..TILE {
                for (a, b) in [(TILE - 1, 1), (TILE - STEP, 0)] {
                    assert_eq!(
                        img.get_pixel(a, i),
                        img.get_pixel(b, i),
                        "столбцы {a}/{b}, y={i}"
                    );
                    assert_eq!(
                        img.get_pixel(i, a),
                        img.get_pixel(i, b),
                        "строки {a}/{b}, x={i}"
                    );
                }
            }
            // Крестик целиком внутри тайла — через шов не переносится.
            for i in 0..TILE {
                for e in [0, TILE - 1] {
                    assert!(!in_cross(e, i) && !in_cross(i, e));
                }
            }
        }

        #[test]
        fn grid_is_subtle_hair_tone() {
            // Точки и крестики — тон `hair` поверх `ground`: светлее фона,
            // но далеко от текста (контраст < 1.6:1, «еле заметно»).
            let img = decode();
            let rgb = |p: [u8; 4]| egui_theme::Rgba8::rgb(p[0], p[1], p[2]);
            let dot = rgb(img.get_pixel(0, 0).0);
            let cross = rgb(img.get_pixel(32, 32).0);
            let c_dot = egui_theme::contrast_ratio(dot, PALETTE.ground);
            let c_cross = egui_theme::contrast_ratio(cross, PALETTE.ground);
            assert!(
                1.1 < c_dot && c_dot < c_cross && c_cross < 1.6,
                "{c_dot} / {c_cross}"
            );
        }
    }
}
