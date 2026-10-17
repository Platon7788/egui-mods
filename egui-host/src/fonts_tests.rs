use super::*;
use egui::{FontDefinitions, FontFamily, FontId};

/// Han, Kana и Hangul: есть в шрифтах Windows по умолчанию (YaHei,
/// Yu Gothic, Malgun Gothic), нет во встроенных шрифтах egui.
const CJK: &str = "日あ한";
/// Строка листинга VectRE и emoji: U+FE3B (формы совместимости CJK, письмо
/// `Common` — fontique по письму его не ищет), рамки, ∀, Kana, Han и emoji
/// Unicode 9+ (во встроенных шрифтах egui 0.37 emoji нет).
const ORACLE: &str = "︻┻┳═━∀シ一😀🦀🫠🚀🧠🪐";

fn missing(ctx: &egui::Context, family: FontFamily, text: &str) -> String {
    let font = FontId::new(14.0, family);
    let mut out = String::new();
    let mut frame = ctx.run_ui(Default::default(), |ui| {
        out = ui.fonts_mut(|f| text.chars().filter(|&c| !f.has_glyph(&font, c)).collect());
    });
    // Без рендерера: атлас глифов некому применить.
    frame.textures_delta.clear();
    out
}

#[test]
fn without_provider_cjk_is_missing() {
    let ctx = egui::Context::default();
    assert_eq!(missing(&ctx, FontFamily::Proportional, CJK), CJK);
}

#[cfg(windows)]
#[test]
fn provider_finds_cjk_and_survives_set_fonts() {
    let ctx = egui::Context::default();
    install(&ctx);
    assert_eq!(missing(&ctx, FontFamily::Proportional, CJK), "");
    ctx.set_fonts(FontDefinitions::default());
    assert_eq!(
        missing(&ctx, FontFamily::Proportional, CJK),
        "",
        "провайдер потерян после set_fonts"
    );
}

/// Оракул VectRE (EGUI-37): старый загрузчик покрывал эти символы из
/// YaHei и Segoe UI Emoji. Проверяются оба семейства.
#[cfg(windows)]
#[test]
fn common_script_blocks_and_emoji_are_found_by_cmap() {
    let ctx = egui::Context::default();
    install(&ctx);
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        assert_eq!(missing(&ctx, family.clone(), ORACLE), "", "{family:?}");
    }
}

#[cfg(windows)]
#[test]
fn fallback_faces_render_their_glyphs() {
    let faces = load_faces();
    let names: Vec<_> = faces.iter().map(|f| f.family).collect();
    assert!(names.contains(&"Segoe UI Emoji"), "{names:?}");
    assert!(names.contains(&"Microsoft YaHei"), "{names:?}");
    let yahei = faces
        .iter()
        .find(|f| f.family == "Microsoft YaHei")
        .unwrap();
    assert!(can_render(yahei, '︻'));
    let emoji = faces.iter().find(|f| f.family == "Segoe UI Emoji").unwrap();
    assert!(can_render(emoji, '🫠'));
    assert!(!can_render(emoji, '\u{E000}'), "частная зона не заявлена");
}
