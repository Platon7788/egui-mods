//! Пробник размера: минимальный бинарник с `egui-fonts` и тем, что включено
//! фичами. Размер release-exe минус размер сборки без фич — вклад шрифтов
//! (README, «Measured binary size»). Заодно измеряет на UI-потоке время
//! первого кадра с CJK и цветным emoji (разбор грани при первом символе).
//!
//! ```text
//! CARGO_INCREMENTAL=0 cargo build --release -p egui-fonts --example size-probe --features recommended
//! ```

use std::time::Instant;

use egui::{Context, Pos2, RawInput, Rect, vec2};
use egui_fonts::{
    Cjk, Emoji, FontSet, MonoFont, Script, Symbols, UiFont, catalog_total_bytes, install,
};

/// Один кадр с текстом: раскладка, тесселяция (глифы попадают в атлас).
fn frame(ctx: &Context, text: &str) -> f64 {
    let t0 = Instant::now();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
        ..RawInput::default()
    };
    let out = ctx.run_ui(input, |ui| {
        ui.label(text);
    });
    let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
    std::hint::black_box(&meshes);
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
    println!("latin: {:.2} ms", frame(&ctx, "Hello world 123"));
    println!(
        "cjk first: {:.2} ms",
        frame(&ctx, "你好世界 漢字 かな 한글")
    );
    println!(
        "cjk again: {:.2} ms",
        frame(&ctx, "你好世界 漢字 かな 한글")
    );
    println!("emoji first: {:.2} ms", frame(&ctx, "😀🚀🎉"));
    println!("emoji again: {:.2} ms", frame(&ctx, "😀🚀🎉"));
}
