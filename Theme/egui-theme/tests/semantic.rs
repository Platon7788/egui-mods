//! Смысловые токены паков: категориальные цвета, `special`, подложки
//! уровней журнала.
//!
//! Критерии: каждый из 8 `categorical` и `special` держит >= 3:1 на
//! `ground`/`surface`/`well` (WCAG 1.4.11); попарное цветовое различие
//! (`delta_e`, CIE76) среди всех девяти не ниже `CATEGORICAL_MIN_DELTA_E`;
//! чернила `level_tint` — AA 4.5:1 на своей подложке.

use egui_theme::{
    CATEGORICAL_MIN_CONTRAST, CATEGORICAL_MIN_DELTA_E, LogLevel, SemanticTokens, ThemePack,
    contrast_ratio, delta_e,
};

fn packs() -> [&'static ThemePack; 4] {
    [
        &egui_theme_night_rider::PACK,
        &egui_theme_dark_outlet::PACK,
        &egui_theme_slate_rider::PACK,
        &egui_theme_day_rider::PACK,
    ]
}

fn check_set(id: &str, p: &egui_theme::ThemePalette, tokens: SemanticTokens) {
    let set = tokens.all();
    for (i, &c) in set.iter().enumerate() {
        for (name, bg) in [
            ("ground", p.ground),
            ("surface", p.surface),
            ("well", p.well),
        ] {
            let r = contrast_ratio(c, bg);
            assert!(
                r >= CATEGORICAL_MIN_CONTRAST,
                "{id}: цвет #{i} {c:?} на {name} — {r:.2}:1 < 3:1"
            );
        }
        for (j, &d) in set.iter().enumerate().skip(i + 1) {
            let de = delta_e(c, d);
            assert!(
                de >= CATEGORICAL_MIN_DELTA_E,
                "{id}: цвета #{i} {c:?} и #{j} {d:?} — ΔE {de:.1} < {CATEGORICAL_MIN_DELTA_E}"
            );
        }
    }
}

#[test]
fn pack_tokens_meet_criteria() {
    let explicit = [
        egui_theme_night_rider::SEMANTIC,
        egui_theme_dark_outlet::SEMANTIC,
        egui_theme_slate_rider::SEMANTIC,
        egui_theme_day_rider::SEMANTIC,
    ];
    for (pack, sem) in packs().into_iter().zip(explicit) {
        check_set(pack.id, &pack.palette, sem);
    }
}

#[test]
fn derived_tokens_meet_the_same_criteria_and_are_deterministic() {
    for pack in packs() {
        let p = &pack.palette;
        assert_eq!(p.derived_semantic(), p.derived_semantic());
        assert_eq!(p.categorical(), p.derived_semantic().categorical);
        assert_eq!(p.special(), p.derived_semantic().special);
        check_set(pack.id, p, p.derived_semantic());
    }
}

#[test]
fn level_tint_ink_is_aa_and_levels_differ() {
    for pack in packs() {
        let p = &pack.palette;
        let tints = LogLevel::ALL.map(|l| p.level_tint(l));
        for (level, (bg, fg)) in LogLevel::ALL.iter().zip(tints) {
            let r = contrast_ratio(fg, bg);
            assert!(r >= 4.5, "{}: {level:?} — {r:.2}:1 < 4.5:1", pack.id);
            assert_eq!(bg.3, 255, "подложка непрозрачна");
            assert_eq!(fg.3, 255, "чернила непрозрачны");
        }
        for i in 0..tints.len() {
            for j in i + 1..tints.len() {
                assert_ne!(tints[i].0, tints[j].0, "{}: уровни {i} и {j}", pack.id);
            }
        }
        // Подложка заметно отличается от самой `surface` хотя бы у warn/error.
        for l in [LogLevel::Warn, LogLevel::Error] {
            assert!(
                delta_e(p.level_tint(l).0, p.surface) > 4.0,
                "{}: {l:?}",
                pack.id
            );
        }
    }
}

/// Константа `SEMANTIC` пака — кэш вывода: она обязана совпадать с
/// `palette.derived_semantic()`.
#[test]
fn pack_semantic_consts_equal_derived() {
    let explicit = [
        egui_theme_night_rider::SEMANTIC,
        egui_theme_dark_outlet::SEMANTIC,
        egui_theme_slate_rider::SEMANTIC,
        egui_theme_day_rider::SEMANTIC,
    ];
    for (pack, sem) in packs().into_iter().zip(explicit) {
        assert_eq!(sem, pack.palette.derived_semantic(), "{}", pack.id);
    }
}
