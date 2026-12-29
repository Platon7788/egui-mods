//! Контроль атласа глифов для кэшей галлей, живущих дольше кадра.
//!
//! Пересоздание Fonts/атласа делает сохранённые UV и метрики недействительными,
//! даже если координаты короткого зонда снова совпали. Держим предыдущую
//! Arc галлеи зонда: штатный cache egui сохраняет её при повторном запросе,
//! а recreation выдаёт новую Arc. Старую Arc держим до сравнения, исключая ABA.
//! Значение — непрозрачная поколенческая метка, не хэш UV и не persistable ID.
//! Первый запрос прохода обновляет зонд; остальные читают memo без раскладки.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use egui::{Color32, FontId, Galley, Id, Painter, ViewportId};

const PROBE: &str = "0123456789ABCDEFabcdefxX.?·_";
const MEMO_SALT: &str = "egui_mods_core::glyphs::atlas_probe";
// Общий источник различает также перенос сохранённого widget state в новый Context.
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Default)]
struct ProbeMemo {
    key: Option<(u64, ViewportId, u32)>,
    font: FontId,
    value: u64,
    galley: Option<Arc<Galley>>,
}

/// Непрозрачная метка поколения шрифтов/атласа для данного шрифта.
/// При изменении значения сохранённые галлеи нужно получить заново.
///
/// Вызывать в каждом проходе, где используется retained cache. Повторные
/// вызовы в том же проходе, вьюпорте и масштабе не раскладывают зонд.
/// Пропуск нескольких кадров может вызвать консервативную invalidation,
/// если штатный cache egui успел удалить зонд. Значение не сохранять на диск.
#[must_use]
pub fn atlas_probe(painter: &Painter, font: &FontId) -> u64 {
    let ctx = painter.ctx();
    let key = (
        ctx.cumulative_pass_nr(),
        ctx.viewport_id(),
        painter.pixels_per_point().to_bits(),
    );
    // Кэш раскладок у каждого вьюпорта свой: общий ключ менял бы поколение на
    // каждом чередовании окон, и виджеты зря сбрасывали бы свои галлеи.
    let id = Id::unique((MEMO_SALT, font, ctx.viewport_id()));
    if let Some(value) = ctx.data(|d| {
        d.get_temp::<ProbeMemo>(id)
            .filter(|m| m.key == Some(key) && m.font == *font)
            .map(|m| m.value)
    }) {
        return value;
    }
    let galley = painter.layout_no_wrap(PROBE.to_owned(), font.clone(), Color32::PLACEHOLDER);
    ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_default::<ProbeMemo>(id);
        if m.galley
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &galley))
        {
            m.value = NEXT_GENERATION
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    value.checked_add(1)
                })
                .expect("исчерпаны поколения атласа");
        }
        m.galley = Some(galley);
        m.key = Some(key);
        if m.font != *font {
            m.font = font.clone();
        }
        m.value
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_test_rig::Rig;

    #[test]
    fn probe_is_stable_within_pass_and_across_identical_frames() {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        let mut first = None;
        for _ in 0..4 {
            rig.frame(vec![], |ui| {
                let font = FontId::monospace(13.0);
                let a = atlas_probe(ui.painter(), &font);
                assert_eq!(a, atlas_probe(ui.painter(), &font));
                match first {
                    None => first = Some(a),
                    Some(value) => assert_eq!(value, a),
                }
            });
        }
    }

    /// Два окна по очереди: у каждого своя метка, и она не меняется.
    #[test]
    fn alternating_viewports_keep_their_generations() {
        let ctx = egui::Context::default();
        let font = FontId::monospace(13.0);
        let windows = [ViewportId::ROOT, ViewportId::from_hash_of("second")];
        let mut seen = [vec![], vec![]];
        for _ in 0..6 {
            for (viewport_id, seen) in windows.into_iter().zip(&mut seen) {
                let mut input = egui::RawInput {
                    viewport_id,
                    ..Default::default()
                };
                input.viewports.insert(viewport_id, Default::default());
                ctx.run_ui(input, |ui| seen.push(atlas_probe(ui.painter(), &font)))
                    .drop_without_applying_deltas();
            }
        }
        for seen in seen {
            let settled = &seen[seen.len() - 4..];
            assert!(settled.iter().all(|v| *v == settled[0]), "{seen:?}");
        }
    }

    #[test]
    fn font_scale_text_options_and_context_do_not_share_generation() {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        let mono = FontId::monospace(13.0);
        let mut previous = 0;
        rig.frame(vec![], |ui| {
            previous = atlas_probe(ui.painter(), &mono);
            assert_ne!(
                previous,
                atlas_probe(ui.painter(), &FontId::proportional(13.0))
            );
            assert_eq!(previous, atlas_probe(ui.painter(), &mono));
        });
        rig.ctx().set_pixels_per_point(1.25);
        rig.frame(vec![], |ui| {
            let current = atlas_probe(ui.painter(), &mono);
            assert_ne!(current, previous);
            previous = current;
        });
        rig.ctx().all_styles_mut(|s| {
            s.visuals.text_options.font_hinting = !s.visuals.text_options.font_hinting
        });
        rig.frame(vec![], |ui| {
            let current = atlas_probe(ui.painter(), &mono);
            assert_ne!(current, previous);
            previous = current;
        });
        let other = Rig::new([400.0, 300.0]).warmed_up();
        other.frame(vec![], |ui| {
            assert_ne!(previous, atlas_probe(ui.painter(), &mono))
        });
    }
}

#[cfg(test)]
mod recreation_regressions {
    use super::*;
    use egui_test_rig::Rig;
    use std::sync::Arc;

    #[test]
    fn same_probe_uv_after_font_recreation_still_invalidates_retained_galleys() {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        let font = FontId::monospace(13.0);
        let mut old_probe = 0;
        let mut retained = None;
        let mut defs = None;
        let mut before_image = None;
        rig.frame(vec![], |ui| {
            old_probe = atlas_probe(ui.painter(), &font);
            retained = Some(
                ui.painter()
                    .layout_no_wrap("Ж".into(), font.clone(), Color32::WHITE),
            );
            defs = Some(ui.fonts(|fonts| fonts.definitions().clone()));
            before_image = Some(ui.fonts(|fonts| fonts.image()));
        });
        let retained = retained.unwrap();
        let uv = retained.rows[0].row.glyphs[0].uv_rect;
        let samples = |image: &egui::ColorImage| {
            let mut values = Vec::new();
            for y in usize::from(uv.min[1])..usize::from(uv.max[1]) {
                for x in usize::from(uv.min[0])..usize::from(uv.max[0]) {
                    values.push(if x < image.width() && y < image.height() {
                        image.pixels()[y * image.width() + x].a()
                    } else {
                        0
                    });
                }
            }
            values
        };
        let before = samples(&before_image.unwrap());
        assert!(
            before.iter().any(|&alpha| alpha > 0),
            "контрольный глиф есть в старом атласе"
        );
        let mut defs = defs.unwrap();
        let alias = Arc::clone(defs.font_data.values().next().unwrap());
        defs.font_data
            .insert("unused-atlas-reset-alias".into(), alias);
        rig.ctx().set_fonts(defs);
        rig.frame(vec![], |ui| {
            let new_probe = atlas_probe(ui.painter(), &font);
            let fresh = ui
                .painter()
                .layout_no_wrap("Ж".into(), font.clone(), Color32::WHITE);
            assert!(
                !Arc::ptr_eq(&retained, &fresh),
                "Fonts действительно пересозданы"
            );
            assert_ne!(
                old_probe, new_probe,
                "UV зонда совпадают, но старые галлеи невалидны"
            );
        });
    }
}
