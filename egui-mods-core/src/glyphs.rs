//! Контроль атласа глифов для кэшей галлей, живущих дольше кадра.
//!
//! epaint пересоздаёт атлас глифов при заполнении > 80 % и при смене
//! `TextOptions` (DPI, `max_texture_side`). После пересоздания UV всех
//! галлей, разложенных раньше, указывают на чужие места атласа — текст
//! превращается в мусор. Виджет, кэширующий `Arc<Galley>` между кадрами,
//! обязан сбрасывать кэш, когда [`atlas_probe`] меняется.
//!
//! Атлас пересоздаётся только в `Fonts::begin_pass` — внутри прохода он
//! неизменен. Поэтому отпечаток запоминается на проход (в памяти
//! контекста, по шрифту): первый вызов прохода раскладывает зонд, все
//! следующие — чтение памяти без аллокаций.

use std::hash::{BuildHasher, Hasher};

use egui::{Color32, FontId, Id, Painter, ViewportId};

/// Строка-зонд: цифры, hex-буквы, частые знаки.
const PROBE: &str = "0123456789ABCDEFabcdefxX.?·_";

/// Соль ключа памяти контекста.
const MEMO_SALT: &str = "egui_mods_core::glyphs::atlas_probe";

/// Запомненный отпечаток: на каком проходе, в каком вьюпорте, при каком
/// масштабе и для какого шрифта он снят.
#[derive(Clone, Default)]
struct ProbeMemo {
    key: Option<(u64, ViewportId, u32)>,
    font: FontId,
    value: u64,
}

/// Отпечаток положения глифов зонда в атласе. Сравнивать значения между
/// кадрами: изменилось — атлас пересоздан, кэшированные галлеи невалидны.
///
/// Первый вызов на проход (для данного шрифта, вьюпорта и масштаба)
/// раскладывает зонд через кэш галлей egui; повторные вызовы того же
/// прохода отдают запомненное значение без аллокаций и без раскладки —
/// атлас внутри прохода не пересоздаётся.
#[must_use]
pub fn atlas_probe(painter: &Painter, font: &FontId) -> u64 {
    let ctx = painter.ctx();
    let key = (
        ctx.cumulative_pass_nr(),
        ctx.viewport_id(),
        painter.pixels_per_point().to_bits(),
    );
    let id = Id::new((MEMO_SALT, font));
    let hit = ctx.data(|d| {
        d.get_temp::<ProbeMemo>(id)
            .filter(|m| m.key == Some(key) && m.font == *font)
            .map(|m| m.value)
    });
    if let Some(v) = hit {
        return v;
    }
    let value = probe_now(painter, font);
    ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_default::<ProbeMemo>(id);
        m.key = Some(key);
        m.value = value;
        if m.font != *font {
            m.font = font.clone();
        }
    });
    value
}

/// Разложить зонд и свернуть UV его глифов в хэш.
fn probe_now(painter: &Painter, font: &FontId) -> u64 {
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

    #[test]
    fn repeated_calls_in_a_pass_hit_the_memo_and_match_a_fresh_probe() {
        let ctx = egui::Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            let mono = FontId::monospace(13.0);
            let prop = FontId::proportional(13.0);
            let a = atlas_probe(ui.painter(), &mono);
            let memo = ui.ctx().data(|d| {
                d.get_temp::<ProbeMemo>(Id::new((MEMO_SALT, &mono)))
                    .and_then(|m| m.key.map(|k| (k.0, m.value)))
            });
            assert_eq!(
                memo,
                Some((ui.ctx().cumulative_pass_nr(), a)),
                "отпечаток запомнен на проход"
            );
            // Повтор отдаёт память — то же, что честная раскладка.
            assert_eq!(
                atlas_probe(ui.painter(), &mono),
                probe_now(ui.painter(), &mono)
            );
            // Другой шрифт — своя запись памяти, своя раскладка.
            let b = atlas_probe(ui.painter(), &prop);
            assert_eq!(b, probe_now(ui.painter(), &prop));
            assert_eq!(atlas_probe(ui.painter(), &mono), a, "записи не смешались");
        });
        out.drop_without_applying_deltas();
    }

    #[test]
    fn probe_changes_when_atlas_is_recreated_by_new_scale() {
        let ctx = egui::Context::default();
        let font = FontId::monospace(13.0);
        let run = |ppp: f32| {
            let mut v = 0;
            let input = egui::RawInput {
                viewports: std::iter::once((
                    egui::ViewportId::ROOT,
                    egui::ViewportInfo {
                        native_pixels_per_point: Some(ppp),
                        ..Default::default()
                    },
                ))
                .collect(),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| v = atlas_probe(ui.painter(), &font));
            out.drop_without_applying_deltas();
            v
        };
        let a = run(1.0);
        assert_eq!(run(1.0), a);
        let b = run(2.0);
        assert_ne!(a, b, "смена масштаба пересоздаёт атлас — зонд другой");
    }
}
