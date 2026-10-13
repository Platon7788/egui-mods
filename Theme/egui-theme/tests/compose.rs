//! Композиция цветов на акценте и статусах, состояния виджетов `Visuals`.
//!
//! Правило: hover/нажатие/фокус — не заливка акцентом; `expansion == 0`;
//! покой — собственная заливка с видимой (≥ 3:1) рамкой; hover и нажатие —
//! текст `link()` (≥ 4.5:1) и 1 px рамка акцента.

use egui_theme::{Rgba8, Status, ThemePack, contrast_ratio, visuals};

fn packs() -> [&'static ThemePack; 4] {
    [
        &egui_theme_night_rider::PACK,
        &egui_theme_dark_outlet::PACK,
        &egui_theme_slate_rider::PACK,
        &egui_theme_day_rider::PACK,
    ]
}

fn rgb(c: egui::Color32) -> Rgba8 {
    Rgba8::rgb(c.r(), c.g(), c.b())
}

#[test]
fn on_accent_is_readable_on_accent_fill() {
    for pack in packs() {
        let p = &pack.palette;
        let r = contrast_ratio(p.on_accent(), p.accent_fill());
        assert!(r >= 4.5, "{}: on_accent на accent_fill {r:.2}", pack.id);
    }
}

#[test]
fn on_accent_is_readable_on_every_status_fill() {
    for pack in packs() {
        let p = &pack.palette;
        for s in [Status::Ok, Status::Warn, Status::Danger] {
            let r = contrast_ratio(p.on_accent(), p.status_fill(s));
            assert!(r >= 4.5, "{}: {s:?} {r:.2}", pack.id);
        }
    }
}

#[test]
fn status_fills_keep_their_hue_family() {
    // Заливка — сдвиг исходного цвета к чёрному, а не другой цвет: каналы
    // не светлее исходных.
    for pack in packs() {
        let p = &pack.palette;
        for (s, base) in [
            (Status::Ok, p.ok),
            (Status::Warn, p.warn),
            (Status::Danger, p.danger),
        ] {
            let f = p.status_fill(s);
            assert!(
                f.0 <= base.0 && f.1 <= base.1 && f.2 <= base.2,
                "{}",
                pack.id
            );
        }
    }
}

#[test]
fn slate_rider_values_match_the_audit() {
    let p = &egui_theme_slate_rider::PACK.palette;
    assert_eq!(p.accent_fill(), p.cta);
    assert_eq!(p.on_accent(), p.cta_ink);
    // Допуск: подбор шагами 1/64 к чёрному.
    let near = |a: Rgba8, b: (u8, u8, u8)| {
        let d = |x: u8, y: u8| (i16::from(x) - i16::from(y)).abs();
        d(a.0, b.0) <= 8 && d(a.1, b.1) <= 8 && d(a.2, b.2) <= 8
    };
    assert!(near(p.status_fill(Status::Ok), (0x44, 0x84, 0x50)));
    assert!(near(p.status_fill(Status::Warn), (0x92, 0x70, 0x2D)));
    assert!(near(p.status_fill(Status::Danger), (0xAA, 0x5F, 0x5F)));
}

#[test]
fn widget_expansion_is_zero() {
    for pack in packs() {
        let v = visuals(&pack.palette);
        let w = &v.widgets;
        for (n, s) in [
            ("noninteractive", &w.noninteractive),
            ("inactive", &w.inactive),
            ("hovered", &w.hovered),
            ("active", &w.active),
            ("open", &w.open),
        ] {
            assert_eq!(s.expansion, 0.0, "{}: {n}", pack.id);
        }
    }
}

#[test]
fn hover_and_pressed_are_not_accent_fills() {
    for pack in packs() {
        let p = &pack.palette;
        let w = visuals(p).widgets;
        // Заливки — сдвиг `surface` к полюсам, а не к акценту: разброс
        // каналов (насыщенность) не растёт относительно surface.
        let spread = |c: Rgba8| i16::from(c.0.max(c.1).max(c.2)) - i16::from(c.0.min(c.1).min(c.2));
        for (n, f) in [("hovered", w.hovered.bg_fill), ("active", w.active.bg_fill)] {
            assert!(
                spread(rgb(f)) <= spread(p.surface) + 2,
                "{}: {n} {f:?} подкрашена акцентом",
                pack.id
            );
        }
        let lum = |c: egui::Color32| rgb(c).relative_luminance();
        let (idle, hov, act) = (
            lum(w.inactive.weak_bg_fill),
            lum(w.hovered.bg_fill),
            lum(w.active.bg_fill),
        );
        if p.is_dark {
            assert!(hov > idle, "{}: hover светлее покоя", pack.id);
        } else {
            assert!(hov < idle, "{}: hover темнее покоя", pack.id);
        }
        assert!(act < hov, "{}: нажатая темнее hover", pack.id);
        // Рамка hover/active — акцент 1 px; текст hover — link(), нажатия — ink
        // (это же `strong_text_color`: `ui.strong` не становится акцентным).
        for (n, s, text) in [
            ("hovered", &w.hovered, p.link()),
            ("active", &w.active, p.ink),
        ] {
            assert_eq!(s.bg_stroke.width, 1.0, "{}: {n}", pack.id);
            assert_eq!(s.bg_stroke.color, p.accent.to_color32(), "{}: {n}", pack.id);
            assert_eq!(s.fg_stroke.color, text.to_color32(), "{}: {n}", pack.id);
        }
    }
}

#[test]
fn hover_and_pressed_text_is_readable_on_their_fill() {
    for pack in packs() {
        let p = &pack.palette;
        let w = visuals(p).widgets;
        for (n, s) in [("hovered", &w.hovered), ("active", &w.active)] {
            let r = contrast_ratio(rgb(s.fg_stroke.color), rgb(s.bg_fill));
            assert!(r >= 4.5, "{}: {n} {r:.2}", pack.id);
        }
    }
}

#[test]
fn idle_outline_is_visible_against_ground() {
    for pack in packs() {
        let p = &pack.palette;
        let w = visuals(p).widgets;
        let r = contrast_ratio(rgb(w.inactive.bg_stroke.color), p.ground);
        assert!(r >= 3.0, "{}: рамка покоя {r:.2}", pack.id);
        let r = contrast_ratio(rgb(w.inactive.bg_stroke.color), p.surface);
        assert!(r >= 3.0, "{}: рамка покоя на surface {r:.2}", pack.id);
    }
}
