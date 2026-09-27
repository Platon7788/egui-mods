//! Контраст WCAG 2.x для каждого пака.
//!
//! Интеграционный тест, а не модуль в `src`: паки зависят от `egui-theme`,
//! и только здесь их `ThemePalette` — тот же тип, что у библиотеки.
//!
//! Пороги: 4.5:1 — обычный текст (AA, 1.4.3), 3:1 — нетекстовые элементы
//! интерфейса (1.4.11).

use egui_theme::{Rgba8, ThemePack, ThemePalette, contrast_ratio, visuals};

const TEXT: f32 = 4.5;
const NON_TEXT: f32 = 3.0;

fn packs() -> [&'static ThemePack; 4] {
    [
        &egui_theme_night_rider::PACK,
        &egui_theme_dark_outlet::PACK,
        &egui_theme_slate_rider::PACK,
        &egui_theme_day_rider::PACK,
    ]
}

fn from_color32(c: egui::Color32) -> Rgba8 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba8(r, g, b, a)
}

fn backgrounds(p: &ThemePalette) -> [(&'static str, Rgba8); 3] {
    [
        ("ground", p.ground),
        ("surface", p.surface),
        ("well", p.well),
    ]
}

fn assert_min(id: &str, what: &str, fg: Rgba8, bg_name: &str, bg: Rgba8, min: f32) {
    let r = contrast_ratio(fg, bg);
    assert!(
        r >= min,
        "{id}: {what} {fg:?} на {bg_name} {bg:?} — {r:.2}:1 < {min}:1"
    );
}

#[test]
fn text_tokens_are_readable_on_every_background() {
    for pack in packs() {
        let p = &pack.palette;
        let text = [
            ("ink", p.ink),
            ("ink_dim", p.ink_dim),
            ("muted", p.muted),
            ("warn", p.warn),
            ("danger", p.danger),
            ("link", p.link()),
        ];
        for (name, fg) in text {
            for (bg_name, bg) in backgrounds(p) {
                assert_min(pack.id, name, fg, bg_name, bg, TEXT);
            }
        }
    }
}

#[test]
fn visuals_text_slots_are_readable() {
    // Проверяем то, что реально попадает в egui, а не только токены.
    for pack in packs() {
        let p = &pack.palette;
        let v = visuals(p);
        let slots = [
            ("hyperlink_color", v.hyperlink_color),
            ("weak_text_color", v.weak_text_color()),
            ("warn_fg_color", v.warn_fg_color),
            ("error_fg_color", v.error_fg_color),
            ("text_color", v.text_color()),
        ];
        for (name, c) in slots {
            for (bg_name, bg) in backgrounds(p) {
                assert_min(pack.id, name, from_color32(c), bg_name, bg, TEXT);
            }
        }
        // Текст виджета в покое на его заливке, текст hover/active — на их.
        let w = &v.widgets;
        let states = [
            ("inactive", w.inactive.fg_stroke.color, w.inactive.bg_fill),
            ("hovered", w.hovered.fg_stroke.color, w.hovered.bg_fill),
            ("active", w.active.fg_stroke.color, w.active.bg_fill),
        ];
        for (name, fg, bg) in states {
            assert_min(
                pack.id,
                name,
                from_color32(fg),
                "своей заливке",
                from_color32(bg),
                TEXT,
            );
        }
    }
}

#[test]
fn selected_text_is_readable() {
    // egui красит выделенный текст `selection.stroke` поверх полупрозрачной
    // `selection.bg_fill`, лежащей на фоне панели/карточки/поля.
    for pack in packs() {
        let p = &pack.palette;
        let v = visuals(p);
        let ink = from_color32(v.selection.stroke.color);
        assert_eq!(ink, p.selection_ink);
        let fill = from_color32(v.selection.bg_fill);
        for (bg_name, bg) in backgrounds(p) {
            let under = fill.over(bg);
            assert_min(pack.id, "selection_ink", ink, bg_name, under, TEXT);
        }
    }
}

#[test]
fn cta_ink_is_readable_on_cta() {
    for pack in packs() {
        let p = &pack.palette;
        assert_min(pack.id, "cta_ink", p.cta_ink, "cta", p.cta, TEXT);
    }
}

#[test]
fn text_steps_stay_distinct() {
    // ink > ink_dim > muted по контрасту на surface: поднятие muted до AA не
    // должно было слить ступени.
    for pack in packs() {
        let p = &pack.palette;
        let c = |fg| contrast_ratio(fg, p.surface);
        assert!(c(p.ink) > c(p.ink_dim), "{}: ink ≤ ink_dim", pack.id);
        assert!(c(p.ink_dim) > c(p.muted), "{}: ink_dim ≤ muted", pack.id);
    }
}

#[test]
fn status_marks_are_visible() {
    // `ok` — метки и точки (не текст): 3:1 на панелях.
    for pack in packs() {
        let p = &pack.palette;
        for (bg_name, bg) in [("ground", p.ground), ("surface", p.surface)] {
            assert_min(pack.id, "ok", p.ok, bg_name, bg, NON_TEXT);
        }
    }
}
