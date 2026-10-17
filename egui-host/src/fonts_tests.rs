use super::*;
use egui::{FontDefinitions, FontId};

/// Han, Kana и Hangul: есть в шрифтах Windows по умолчанию (YaHei,
/// Yu Gothic, Malgun Gothic), нет во встроенных шрифтах egui.
const CJK: [char; 3] = ['日', 'あ', '한'];

fn has_all(ctx: &egui::Context) -> bool {
    let font = FontId::proportional(14.0);
    let mut found = false;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        found = ui.fonts_mut(|f| CJK.iter().all(|&c| f.has_glyph(&font, c)));
    });
    // Без рендерера: атлас глифов некому применить.
    out.textures_delta.clear();
    found
}

#[test]
fn without_provider_cjk_is_missing() {
    assert!(!has_all(&egui::Context::default()));
}

#[cfg(windows)]
#[test]
fn provider_finds_cjk_and_survives_set_fonts() {
    let ctx = egui::Context::default();
    install(&ctx);
    assert!(has_all(&ctx), "системные CJK-шрифты не найдены");
    ctx.set_fonts(FontDefinitions::default());
    assert!(has_all(&ctx), "провайдер потерян после set_fonts");
}
