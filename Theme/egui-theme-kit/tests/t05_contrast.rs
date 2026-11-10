//! Контраст текста на цветных заливках (акцент, статусы) во всех паках.
//!
//! Причина: акцент SlateRider `#5B9BD5` даёт 2.96:1 с белым и 2.32:1 с `ink`,
//! поэтому любой автоподбор чернил брал почти чёрный. Мосты берут заливки
//! `accent_fill()` / `status_fill()` и чернила `on_accent()`.
//!
//! Регресс: ни один мостовой цвет текста в тёмном паке не темнее `ground`.
#![cfg(feature = "packs")]
#![allow(unused_imports, unused_macros, dead_code)]

use egui::Color32;
use egui_mods_core::color::{contrast_ratio, relative_luminance};
use egui_theme::{Status, ThemePalette};

const TEXT: f32 = 4.5;

fn pals() -> impl Iterator<Item = (&'static str, ThemePalette)> {
    egui_theme_kit::packs().iter().map(|p| (p.id, p.palette))
}

fn c32(c: egui_theme::Rgba8) -> Color32 {
    c.to_color32()
}

/// В тёмном паке текст не темнее фона (никакого «чёрного на синем»).
fn assert_not_darker_than_ground(id: &str, what: &str, p: &ThemePalette, ink: Color32) {
    if p.is_dark {
        assert!(
            relative_luminance(ink) + 1e-4 >= relative_luminance(c32(p.ground)),
            "{id}: {what} {ink:?} темнее ground {:?}",
            p.ground
        );
    }
}

#[test]
fn accent_and_status_fills_carry_their_ink() {
    for (id, p) in pals() {
        let r = contrast_ratio(c32(p.on_accent()), c32(p.accent_fill()));
        assert!(r >= TEXT, "{id}: on_accent/accent_fill {r:.2}");
        assert_not_darker_than_ground(id, "on_accent", &p, c32(p.on_accent()));
        for s in [Status::Ok, Status::Warn, Status::Danger] {
            let r = contrast_ratio(c32(p.on_accent()), c32(p.status_fill(s)));
            assert!(r >= TEXT, "{id}: on_accent/{s:?} {r:.2}");
        }
    }
}

#[cfg(feature = "vtable")]
#[test]
fn table_meter_text_reads_on_meter_fill() {
    for (id, p) in pals() {
        let t = egui_theme_kit::widgets::table_theme(&p);
        assert_eq!(t.meter_fill, c32(p.accent_fill()), "{id}");
        assert_eq!(t.meter_filled_text, c32(p.on_accent()), "{id}");
        let r = contrast_ratio(t.meter_filled_text, t.meter_fill);
        assert!(r >= TEXT, "{id}: meter {r:.2}");
        assert_not_darker_than_ground(id, "meter_filled_text", &p, t.meter_filled_text);
    }
}

#[cfg(feature = "vtable")]
#[test]
fn table_check_mark_reads_on_check_fill() {
    // SlateRider: чёрная галочка на светлом акценте — заливка `accent_fill`,
    // галочка `on_accent`.
    for (id, p) in pals() {
        let t = egui_theme_kit::widgets::table_theme(&p);
        let (fill, mark) = (t.check_fill.unwrap(), t.check_mark.unwrap());
        let r = contrast_ratio(mark, fill);
        assert!(r >= TEXT, "{id}: check mark {r:.2}");
        assert_not_darker_than_ground(id, "check_mark", &p, mark);
    }
}

#[cfg(feature = "modal")]
#[test]
fn modal_kinds_read_and_use_status_fills() {
    use egui_modal::{ButtonKind, ModalIcon};
    for (id, p) in pals() {
        let t = egui_theme_kit::widgets::modal_theme(&p);
        assert_eq!(t.danger, c32(p.status_fill(Status::Danger)), "{id}");
        assert_eq!(t.warn, c32(p.status_fill(Status::Warn)), "{id}");
        assert_eq!(t.success, c32(p.status_fill(Status::Ok)), "{id}");
        assert_eq!(t.info, c32(p.accent_fill()), "{id}");
        assert_eq!(t.primary, c32(p.accent_fill()), "{id}");
        for kind in [ButtonKind::Default, ButtonKind::Primary, ButtonKind::Danger] {
            let c = t.button_colors(kind);
            for (state, bg) in [
                ("покой", c.fill),
                ("hover", c.hover),
                ("нажатие", c.pressed),
            ] {
                let r = contrast_ratio(c.ink, bg);
                assert!(r >= TEXT, "{id}: {kind:?} {state} {r:.2}");
            }
            if kind != ButtonKind::Default {
                assert_not_darker_than_ground(id, "ink кнопки", &p, c.ink);
            }
        }
        for icon in [
            ModalIcon::Info,
            ModalIcon::Success,
            ModalIcon::Warning,
            ModalIcon::Error,
            ModalIcon::Question,
        ] {
            let (fill, ink) = t.icon_colors(icon);
            let r = contrast_ratio(ink, fill);
            assert!(r >= TEXT, "{id}: иконка {icon:?} {r:.2}");
            assert_not_darker_than_ground(id, "ink иконки", &p, ink);
        }
    }
}

#[cfg(feature = "tabs")]
#[test]
fn colored_tabs_ink_reads_over_every_fill() {
    use egui_tabs::TabControlConfig;
    for (id, p) in pals() {
        for (name, cfg) in [("compact", TabControlConfig::compact())] {
            let t = egui_theme_kit::widgets::tab_theme_for(&p, &cfg);
            assert!(t.min_text_contrast >= TEXT, "{id}/{name}");
            assert_eq!(t.focus_ring, c32(p.accent), "{id}/{name}: фокус — акцент");
            for active in [true, false] {
                for hover in [0.0, 0.5, 1.0] {
                    let fill = t.colored_fill(t.accent, active, hover);
                    let pref = if active { t.text } else { t.text_muted };
                    // Та же функция, что красит заголовок в ленте.
                    let ink = egui_mods_core::color::readable_on(
                        fill,
                        pref,
                        t.min_text_contrast,
                        t.text_on_light,
                        t.text_on_dark,
                    );
                    let r = contrast_ratio(ink, fill);
                    assert!(
                        r >= TEXT,
                        "{id}/{name}: active={active} hover={hover} {ink:?} на {fill:?} — {r:.2}"
                    );
                    assert_not_darker_than_ground(id, "ink вкладки", &p, ink);
                }
            }
        }
        let plain = egui_theme_kit::widgets::tab_theme_for(&p, &TabControlConfig::default());
        assert_eq!(plain.focus_ring, c32(p.accent), "{id}: фокус — акцент");
    }
}

#[cfg(feature = "hex")]
#[test]
fn hex_cursor_text_reads_over_composited_cursor() {
    for (id, p) in pals() {
        let t = egui_theme_kit::widgets::hex_theme(&p);
        let [r, g, b, a] = t.cursor.to_srgba_unmultiplied();
        let under = egui_theme::Rgba8(r, g, b, a).over(p.ground);
        let r = contrast_ratio(t.cursor_text, c32(under));
        assert!(r >= TEXT, "{id}: курсор hex {r:.2}");
        assert_not_darker_than_ground(id, "cursor_text", &p, t.cursor_text);
    }
}

#[cfg(feature = "window")]
#[test]
fn window_focus_is_accent() {
    for (id, p) in pals() {
        let t = egui_theme_kit::widgets::window_theme(&p);
        assert_eq!(t.focus, Some(c32(p.accent)), "{id}");
    }
}

#[cfg(feature = "overlay")]
#[test]
fn overlay_skin_reads_on_every_pack() {
    for (id, p) in pals() {
        let s = egui_theme_kit::widgets::overlay_skin(&p);
        assert_eq!(s.is_dark, p.is_dark, "{id}");
        // Как обещает документация моста: текст ≥ 4.5:1 на фоне, полях и
        // заливке наведения; подпись под курсором (`accent`) — на фоне и
        // наведении; крестик ≥ 3:1.
        for bg in [s.bg, s.hover_bg, s.field_bg] {
            for (what, c) in [
                ("fg", s.fg),
                ("fg_dim", s.fg_dim),
                ("warn", s.warn),
                ("danger", s.danger),
            ] {
                let r = contrast_ratio(c, bg);
                assert!(r >= TEXT, "{id}: {what} на {bg:?} {r:.2}");
            }
        }
        for bg in [s.bg, s.hover_bg] {
            let r = contrast_ratio(s.accent, bg);
            assert!(r >= TEXT, "{id}: accent {r:.2}");
            let r = contrast_ratio(s.close, bg);
            assert!(r >= 3.0, "{id}: close {r:.2}");
        }
        assert_eq!(s.hover_bg.a(), 255, "{id}: hover_bg непрозрачен");
        let mut style = egui::Style::default();
        let before = style.clone();
        s.apply(&mut style);
        assert_eq!(style.spacing, before.spacing, "{id}");
        assert_eq!(style.visuals.widgets.hovered.expansion, 0.0, "{id}");
        let _ = s.frame();
    }
}
