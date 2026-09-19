//! Контроль атласа глифов для кэшей галлей, живущих дольше кадра.
//!
//! epaint пересоздаёт атлас глифов при заполнении > 80 % и при смене
//! `TextOptions` (DPI, `max_texture_side`). После пересоздания UV всех
//! галлей, разложенных раньше, указывают на чужие места атласа — текст
//! превращается в мусор. Виджет, кэширующий `Arc<Galley>` между кадрами,
//! обязан сбрасывать кэш, когда [`atlas_probe`] меняется.

use std::hash::{BuildHasher, Hasher};

use egui::{Color32, FontId, Painter};

/// Строка-зонд: цифры, hex-буквы, частые знаки.
const PROBE: &str = "0123456789ABCDEFabcdefxX.?·_";

/// Отпечаток положения глифов зонда в атласе. Раскладка зонда идёт через
/// кэш галлей egui (одна и та же `LayoutJob` каждый кадр) — практически
/// бесплатна. Сравнивать значения между кадрами: изменилось — атлас
/// пересоздан, кэшированные галлеи невалидны.
#[must_use]
pub fn atlas_probe(painter: &Painter, font: &FontId) -> u64 {
    let g = painter.layout_no_wrap(PROBE.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let mut h = foldhash_like_hasher();
    for row in &g.rows {
        for gl in &row.row.glyphs {
            h.write_u16(gl.uv_rect.min[0]);
            h.write_u16(gl.uv_rect.min[1]);
            h.write_u16(gl.uv_rect.max[0]);
            h.write_u16(gl.uv_rect.max[1]);
        }
    }
    h.finish()
}

/// Детерминированный хэшер без внешних зависимостей у core.
fn foldhash_like_hasher() -> std::collections::hash_map::DefaultHasher {
    std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default()
        .build_hasher()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_is_stable_within_frame_and_across_identical_frames() {
        let ctx = egui::Context::default();
        let mut first = None;
        for _ in 0..3 {
            let out = ctx.run_ui(Default::default(), |ui| {
                let font = FontId::monospace(13.0);
                let a = atlas_probe(ui.painter(), &font);
                let b = atlas_probe(ui.painter(), &font);
                assert_eq!(a, b);
                match first {
                    None => first = Some(a),
                    Some(f) => assert_eq!(f, a, "атлас не пересоздавался — зонд тот же"),
                }
            });
            out.drop_without_applying_deltas();
        }
    }
}
