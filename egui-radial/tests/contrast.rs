//! Контраст (спека §7.10, §10): мост `egui_theme_kit::widgets::radial_theme`
//! во всех паках, тёмных и светлых, держит WCAG 2.x:
//! - значок на узле — не ниже 3:1 (нетекстовое): `fg` на узле, `fg_hover` на
//!   узле под курсором, `accent` (значок выбранного) на обоих, контур фокуса и
//!   контур узла — на своём фоне;
//! - подпись — не ниже 4.5:1: подписи узлов и строка состояния (`fg`,
//!   `fg_dim`) на фоне площади, текст шага в узле, текст чипа (чип в покое
//!   залит цветом наведения, под курсором — цветом узла).

use egui::Color32;
use egui_mods_core::color::contrast_ratio;
use egui_theme_kit::widgets::radial_theme;

fn check(who: &str, fg: Color32, bg: Color32, min: f32, fails: &mut Vec<String>) {
    let r = contrast_ratio(fg, bg);
    if r < min {
        fails.push(format!("{who}: {r:.2}:1 < {min}"));
    }
}

#[test]
fn contrast_wcag_icon_3_to_1_label_4_5_to_1_dark_and_light_all_packs() {
    let packs = egui_theme_kit::packs();
    assert!(packs.iter().any(|p| p.palette.is_dark), "есть тёмный пак");
    assert!(packs.iter().any(|p| !p.palette.is_dark), "есть светлый пак");
    let mut fails = Vec::new();
    for pack in packs {
        let s = radial_theme(&pack.palette);
        let id = pack.id;
        // Значок на узле (3:1).
        for (what, fg, bg) in [
            ("значок fg / node_bg", s.fg, s.node_bg),
            (
                "значок fg_hover / node_bg_hover",
                s.fg_hover,
                s.node_bg_hover,
            ),
            ("значок accent / node_bg", s.accent, s.node_bg),
            ("значок accent / node_bg_hover", s.accent, s.node_bg_hover),
            ("фокус / node_bg", s.focus_ring, s.node_bg),
            ("фокус / node_bg_hover", s.focus_ring, s.node_bg_hover),
            ("отметка выкл. fg_dim / node_bg", s.fg_dim, s.node_bg),
            ("контур line / bg", s.line, s.bg),
            ("контур line / node_bg", s.line, s.node_bg),
        ] {
            check(&format!("{id}: {what}"), fg, bg, 3.0, &mut fails);
        }
        // Подписи и тексты (4.5:1).
        for (what, fg, bg) in [
            ("подпись fg / bg", s.fg, s.bg),
            ("строка состояния fg_dim / bg", s.fg_dim, s.bg),
            ("значение шага fg / node_bg", s.fg, s.node_bg),
            (
                "значение шага fg_hover / node_bg_hover",
                s.fg_hover,
                s.node_bg_hover,
            ),
            ("чип fg / node_bg_hover", s.fg, s.node_bg_hover),
            ("чип fg_hover / node_bg", s.fg_hover, s.node_bg),
            (
                "чип выбранный accent / node_bg_hover",
                s.accent,
                s.node_bg_hover,
            ),
            ("чип выбранный accent / node_bg", s.accent, s.node_bg),
        ] {
            check(&format!("{id}: {what}"), fg, bg, 4.5, &mut fails);
        }
    }
    assert!(
        fails.is_empty(),
        "нарушения контраста:\n{}",
        fails.join("\n")
    );
}
