//! Пробник размера: минимальный бинарник с `egui-fonts` и тем, что включено
//! фичами. Размер release-exe минус размер сборки без фич — вклад шрифтов
//! (README, «Measured binary size»). Заодно измеряет на UI-потоке время
//! первого кадра с CJK и цветным emoji (разбор грани при первом символе).
//!
//! ```text
//! CARGO_INCREMENTAL=0 cargo build --release -p egui-fonts --example size-probe --features recommended
//! size-probe [cold|has_glyph|has_glyph_mono|layout|layout_sample]
//! ```
//!
//! Режим прогрева (Ruling B5 изменения `egui-fonts-bidi-warmup`): `cold` — первый символ
//! в кадре без прогрева; `has_glyph` — до кадров по одному символу каждой грани через
//! `FontsView::has_glyph` (разбор грани; `_mono` — и в `Monospace`); `layout` — то же
//! раскладкой `layout_no_wrap`; `layout_sample` — раскладка самих строк кадра (потолок).

use std::time::Instant;

use egui::{Context, FontId, Pos2, RawInput, Rect, vec2};
use egui_fonts::{
    Cjk, Emoji, FontSet, MonoFont, Script, Symbols, UiFont, catalog_total_bytes, install,
};

/// Один кадр с текстом: раскладка, тесселяция (глифы попадают в атлас).
fn frame(ctx: &Context, text: &str) -> f64 {
    frame_in(ctx, text, false)
}

/// То же в `Monospace` (`mono`) или `Proportional`.
fn frame_in(ctx: &Context, text: &str, mono: bool) -> f64 {
    let t0 = Instant::now();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
        ..RawInput::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        if mono {
            ui.label(egui::RichText::new(text).monospace());
        } else {
            ui.label(text);
        }
    });
    let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
    std::hint::black_box(&meshes);
    // Без окна дельты текстур не применяются: в debug `Drop` иначе паникует.
    out.textures_delta.clear();
    t0.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let ctx = Context::default();
    let mut set = FontSet::new().scripts(Script::ALL.iter().copied());
    if let Some(f) = UiFont::ALL.first() {
        set = set.ui(*f);
    }
    if let Some(f) = MonoFont::ALL.first() {
        set = set.mono(*f);
    }
    for region in Cjk::ALL {
        set = set.cjk(*region);
    }
    // Самый «полный» emoji (первый в порядке приоритета отчёта — цветной с флагами).
    if let Some(e) = Emoji::ALL.last() {
        set = set.emoji(*e);
    }
    set = set.symbols(Symbols::ALL.iter().copied());

    let report = install(&ctx, &set).expect("install");
    println!(
        "catalog_total_bytes={} embedded_bytes={} installed={}",
        catalog_total_bytes(),
        report.embedded_bytes,
        report.installed.len()
    );
    // Прогрев egui (шрифты по умолчанию, атлас) и применение провайдера.
    let _ = frame(&ctx, "Hello");
    let _ = frame(&ctx, "Hello");
    let mode = std::env::args().nth(1).unwrap_or_else(|| "cold".into());
    // По одному символу: ханьцзы, кана, хангыль, emoji (три грани CJK и цветная).
    let probes = ['你', 'か', '한', '😀'];
    let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace];
    let t0 = Instant::now();
    match mode.as_str() {
        "has_glyph" | "has_glyph_mono" => ctx.fonts_mut(|f| {
            let n = if mode == "has_glyph" { 1 } else { 2 };
            for family in &families[..n] {
                for c in probes {
                    std::hint::black_box(f.has_glyph(&FontId::new(14.0, family.clone()), c));
                }
            }
        }),
        "layout" => ctx.fonts_mut(|f| {
            for c in probes {
                std::hint::black_box(f.layout_no_wrap(
                    c.to_string(),
                    FontId::proportional(14.0),
                    egui::Color32::WHITE,
                ));
            }
        }),
        // Потолок выигрыша: раскладка тех же строк, что в кадре (то, что приложение
        // может сделать само одним `layout_no_wrap`; общего API нет, Ruling B5).
        "layout_sample" => ctx.fonts_mut(|f| {
            for text in ["你好世界 漢字 かな 한글", "😀🚀🎉"] {
                std::hint::black_box(f.layout_no_wrap(
                    text.to_owned(),
                    FontId::proportional(14.0),
                    egui::Color32::WHITE,
                ));
            }
        }),
        _ => {}
    }
    println!(
        "warm [{mode}]: {:.2} ms",
        t0.elapsed().as_secs_f64() * 1000.0
    );
    println!("latin: {:.2} ms", frame(&ctx, "Hello world 123"));
    let cjk = "你好世界 漢字 かな 한글";
    println!("cjk first: {:.2} ms", frame(&ctx, cjk));
    println!("cjk again: {:.2} ms", frame(&ctx, cjk));
    println!("cjk mono first: {:.2} ms", frame_in(&ctx, cjk, true));
    println!("emoji first: {:.2} ms", frame(&ctx, "😀🚀🎉"));
    println!("emoji again: {:.2} ms", frame(&ctx, "😀🚀🎉"));
    println!("emoji mono first: {:.2} ms", frame_in(&ctx, "😀🚀🎉", true));
}
