//! Значок стоит по вертикальному центру строки: середина «чернил» глифа
//! (прямоугольник из атласа) совпадает с серединой строки галлеи в пределах
//! полупикселя на разных кеглях и масштабах.

use egui::epaint::text::{FontDefinitions, FontInsert};
use egui::{Color32, FontId};
use egui_icons::Icon;
use egui_icons::icons::{ICON_ADD, ICON_CHECK, ICON_CLOSE, ICON_DELETE, ICON_SETTINGS};

const ICONS: [Icon; 5] = [ICON_ADD, ICON_CHECK, ICON_CLOSE, ICON_DELETE, ICON_SETTINGS];
const SIZES: [f32; 5] = [12.0, 14.0, 16.0, 18.0, 24.0];
const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

/// Наибольшее отклонение середины чернил от середины строки, в физических
/// пикселях, для шрифта значков с поправкой `y_offset` (`None` — как ставит
/// `install`).
fn worst_offset(y_offset: Option<f32>) -> f32 {
    let mut worst = 0.0_f32;
    for ppp in SCALES {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        match y_offset {
            None => egui_icons::install(&ctx),
            Some(y) => {
                let mut insert: FontInsert = egui_icons::font_insert();
                insert.data.tweak.y_offset_factor = y;
                let mut defs = FontDefinitions::default();
                defs.font_data
                    .insert(insert.name.clone(), std::sync::Arc::new(insert.data));
                defs.families
                    .insert(Icon::family(), vec![insert.name.clone()]);
                ctx.set_fonts(defs);
            }
        }
        for _ in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    viewports: std::iter::once((
                        egui::ViewportId::ROOT,
                        egui::ViewportInfo {
                            native_pixels_per_point: Some(ppp),
                            ..Default::default()
                        },
                    ))
                    .collect(),
                    ..Default::default()
                },
                |ui| {
                    for size in SIZES {
                        for icon in ICONS {
                            let galley = ui.painter().layout_no_wrap(
                                icon.codepoint.into(),
                                FontId::new(size, Icon::family()),
                                Color32::WHITE,
                            );
                            let row = &galley.rows[0];
                            let glyph = &row.glyphs[0];
                            let ink_top = row.pos.y + glyph.pos.y + glyph.uv_rect.offset.y;
                            let ink_mid = ink_top + glyph.uv_rect.size.y * 0.5;
                            let row_mid = row.rect().center().y;
                            worst = worst.max((ink_mid - row_mid).abs() * ppp);
                        }
                    }
                },
            );
            out.textures_delta.clear();
        }
    }
    worst
}

#[test]
#[ignore = "замер: печатает отклонение для нескольких поправок"]
fn print_offsets() {
    for y in [0.05, 0.0, -0.02, -0.04] {
        println!(
            "y_offset {y:+.2}: худшее отклонение {:.2} px",
            worst_offset(Some(y))
        );
    }
}

#[test]
fn installed_icons_sit_on_the_row_centre() {
    let worst = worst_offset(None);
    assert!(
        worst <= 0.75,
        "середина значка ушла от середины строки на {worst:.2} px"
    );
}
