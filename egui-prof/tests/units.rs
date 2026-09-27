//! Чистые функции: форматирование длительностей, шаги линейки,
//! санитизация конфига, цвета колсайтов.

use std::borrow::Cow;

use egui_prof::fmt::{duration, nice_step, tick_unit, write_offset, write_timestamp};
use egui_prof::{ProfConfig, ProfTheme};
use prof_core::Location;

#[test]
fn duration_format_boundaries_promote_units_instead_of_1000() {
    let cases: &[(u64, &str)] = &[
        (0, "0 ns"),
        (999, "999 ns"),
        (1_000, "1.00 µs"),
        (1_004, "1.00 µs"),
        (9_996, "10.0 µs"),
        (12_345, "12.3 µs"),
        (99_960, "100 µs"),
        (123_456, "123 µs"),
        (999_499, "999 µs"),
        (999_500, "1.00 ms"),
        (1_000_000, "1.00 ms"),
        (16_666_667, "16.7 ms"),
        (999_999_999, "1.00 s"),
        (1_500_000_000, "1.50 s"),
        (3_600_000_000_000, "3600 s"),
    ];
    for &(ns, want) in cases {
        assert_eq!(duration(ns), want, "{ns} ns");
    }
}

#[test]
fn ruler_steps_are_round_1_2_5_powers_of_ten() {
    assert_eq!(nice_step(0.3), 1.0);
    assert_eq!(nice_step(f64::NAN), 1.0);
    assert_eq!(nice_step(-5.0), 1.0);
    assert_eq!(nice_step(1.0), 1.0);
    assert_eq!(nice_step(1.1), 2.0);
    assert_eq!(nice_step(2.0), 2.0);
    assert_eq!(nice_step(2.5), 5.0);
    assert_eq!(nice_step(7.0), 10.0);
    assert_eq!(nice_step(130_000.0), 200_000.0);
    assert_eq!(nice_step(400_000.0), 500_000.0);
    // Любой шаг — 1/2/5·10ⁿ и не меньше запрошенного.
    let mut x = 1.0;
    while x < 1e13 {
        let s = nice_step(x);
        assert!(s >= x * (1.0 - 1e-9), "{x} -> {s}");
        let m = s / 10f64.powf(s.log10().floor());
        assert!(
            [1.0, 2.0, 5.0].iter().any(|k| (m - k).abs() < 1e-6),
            "{x} -> {s} ({m})"
        );
        x *= 1.37;
    }
}

#[test]
fn ruler_labels_precision_follows_step() {
    let label = |offset: f64, step: f64| {
        let mut s = String::new();
        write_offset(&mut s, offset, tick_unit(step));
        s
    };
    assert_eq!(label(200_000.0, 200_000.0), "+0.2 ms");
    assert_eq!(label(1_000_000.0, 200_000.0), "+1.0 ms");
    assert_eq!(label(500_000.0, 500_000.0), "+0.5 ms");
    assert_eq!(label(2_000_000.0, 1_000_000.0), "+2 ms");
    assert_eq!(label(50.0, 50.0), "+50 ns");
    assert_eq!(label(100.0, 100.0), "+0.1 µs");
    assert_eq!(label(250_000.0, 50_000.0), "+250 µs");
    assert_eq!(label(2e9, 1e9), "+2 s");
    let mut s = String::new();
    write_timestamp(&mut s, 12_345_678_901);
    assert_eq!(s, "12.345678 s");
}

#[test]
fn config_sanitizes_nan_inf_zero_negative() {
    let bad = ProfConfig {
        row_h: f32::NAN,
        lane_header_h: -3.0,
        lane_gap: f32::INFINITY,
        plot_h: 0.0,
        ruler_h: f32::NEG_INFINITY,
        frame_bar_h: -1.0,
        minimap_h: f32::NAN,
        timeline_fraction: 7.0,
        lod_px: 0.0,
        min_label_px: f32::NAN,
        min_tick_px: -1.0,
        min_span_ns: f64::INFINITY,
        max_span_ns: 0.0,
        default_span_ns: f64::NAN,
        wheel_zoom_speed: f32::NAN,
        key_zoom_rate: -1.0,
        key_pan_rate: f32::INFINITY,
        repaint_fps: 0.0,
        idle_after_ms: f32::NAN,
        idle_repaint_ms: -5.0,
        stats_throttle_ms: f32::INFINITY,
        frame_budget_ms: 0.0,
        frame_bar_px: f32::NAN,
        max_label_cache: 0,
        memory_h: f32::NAN,
        ..ProfConfig::default()
    };
    let c = bad.sanitized();
    let fs = [
        c.row_h,
        c.lane_header_h,
        c.lane_gap,
        c.plot_h,
        c.ruler_h,
        c.frame_bar_h,
        c.minimap_h,
        c.timeline_fraction,
        c.lod_px,
        c.min_label_px,
        c.min_tick_px,
        c.wheel_zoom_speed,
        c.key_zoom_rate,
        c.key_pan_rate,
        c.repaint_fps,
        c.idle_after_ms,
        c.idle_repaint_ms,
        c.stats_throttle_ms,
        c.frame_budget_ms,
        c.frame_bar_px,
        c.memory_h,
    ];
    for v in fs {
        assert!(v.is_finite() && v >= 0.0, "{v}");
    }
    assert!(c.row_h > 0.0 && c.lod_px > 0.0 && c.repaint_fps > 0.0);
    assert!(c.frame_budget_ms > 0.0 && c.frame_bar_px >= 1.0 && c.memory_h >= 8.0);
    assert!((0.1..=0.95).contains(&c.timeline_fraction));
    assert!(c.min_span_ns.is_finite() && c.max_span_ns.is_finite());
    assert!(c.min_span_ns >= 1.0 && c.min_span_ns <= c.max_span_ns);
    assert!((c.min_span_ns..=c.max_span_ns).contains(&c.default_span_ns));
    assert!(c.max_label_cache >= 16);
    assert!(c.repaint_interval_secs().is_finite());
    // Санитизация идемпотентна, умолчание не меняется.
    assert_eq!(c.sanitized(), c);
    assert_eq!(ProfConfig::default().sanitized(), ProfConfig::default());
}

#[test]
fn min_window_reaches_100_ns() {
    assert!(ProfConfig::default().min_span_ns <= 100.0);
}

#[test]
fn location_color_is_stable_by_name_explicit_wins_category_shares_hue() {
    let t = ProfTheme::dark();
    let a1 = Location::new("decode", "a.rs", 1, "f");
    let a2 = Location::new("decode", "b.rs", 99, "g");
    let b = Location::new("encode", "a.rs", 1, "f");
    assert_eq!(
        t.location_color(Some(&a1)),
        t.location_color(Some(&a2)),
        "по имени"
    );
    assert_ne!(t.location_color(Some(&a1)), t.location_color(Some(&b)));
    let red = Location::new("x", "a.rs", 1, "f").with_color(0xFF0000);
    assert_eq!(
        t.location_color(Some(&red)),
        egui::Color32::from_rgb(255, 0, 0)
    );
    let io1 = Location::new("read", "a.rs", 1, "f").with_category("io");
    let io2 = Location::new("write", "a.rs", 1, "f").with_category("io");
    let (c1, c2) = (t.location_color(Some(&io1)), t.location_color(Some(&io2)));
    let hue = |c: egui::Color32| egui::ecolor::Hsva::from(c).h;
    assert!(
        (hue(c1) - hue(c2)).abs() < 0.02,
        "одна категория — один тон"
    );
    assert_eq!(t.location_color(None), t.bar_unknown);
    // Светлая тема — те же тона, другая светлота.
    let l = ProfTheme::light();
    assert_ne!(l.location_color(Some(&a1)), t.location_color(Some(&a1)));
    let _: &Cow<'static, str> = &t.strings.view_stats;
}

/// Цвета памяти пресетов: текст (пик, утечки, освобождения) читается на
/// фонах панели (AA 4.5:1), линии пулов — графика (3:1), пулы различимы.
#[test]
fn memory_colors_are_readable_on_panel_backgrounds() {
    use egui_mods_core::color::contrast_ratio;
    for (name, t) in [("dark", ProfTheme::dark()), ("light", ProfTheme::light())] {
        for bg in [t.bg, t.strip_bg, t.lane_bg, t.lane_bg_alt, t.table.bg] {
            for (what, c) in [
                ("peak", t.mem_peak),
                ("leak", t.mem_leak),
                ("free", t.mem_free),
                ("live", t.mem_live),
                ("unknown", t.mem_unknown),
            ] {
                let r = contrast_ratio(c, bg);
                assert!(r >= 4.5, "{name}: mem_{what} {r:.2}:1");
            }
            for (i, c) in std::iter::once(t.mem_line).chain(t.mem_pools).enumerate() {
                let r = contrast_ratio(c, bg);
                assert!(r >= 3.0, "{name}: линия памяти #{i} {r:.2}:1");
            }
        }
        for (i, a) in t.mem_pools.iter().enumerate() {
            assert!(!t.mem_pools[i + 1..].contains(a), "{name}: пулы различимы");
            assert_eq!(t.pool_color(i), *a);
            assert_eq!(t.pool_color(i + t.mem_pools.len()), *a, "по кругу");
        }
    }
}

/// Цвета стеков и исходника пресетов: встроенные кадры, кадры без
/// символов и счётчики строк читаются на фонах панели и таблицы (AA);
/// текст таблицы — на подсветке строки исходника.
#[test]
fn stack_and_source_colors_are_readable() {
    use egui_mods_core::color::contrast_ratio;
    for (name, t) in [("dark", ProfTheme::dark()), ("light", ProfTheme::light())] {
        for bg in [t.bg, t.strip_bg, t.table.bg] {
            for (what, c) in [
                ("stack_inline", t.stack_inline),
                ("stack_unresolved", t.stack_unresolved),
                ("source_count", t.source_count),
            ] {
                let r = contrast_ratio(c, bg);
                assert!(r >= 4.5, "{name}: {what} {r:.2}:1");
            }
        }
        let r = contrast_ratio(t.table.fg, t.source_line_bg);
        assert!(r >= 4.5, "{name}: текст на подсветке строки {r:.2}:1");
        assert_ne!(t.source_line_bg, t.table.bg, "{name}: подсветка видна");
    }
}

/// Живой вид и оси (аудит UI, этап 1): чернила плашек читаются на
/// плашке, подписи осей — на фонах дорожек и полосы кадров, засечка
/// «обрезано» видна — в обеих встроенных темах (паки — тест моста
/// `egui-theme-kit`).
#[test]
fn live_view_and_axis_colors_are_readable_in_builtin_themes() {
    use egui_mods_core::color::contrast_ratio;
    for t in [ProfTheme::dark(), ProfTheme::light()] {
        let r = contrast_ratio(t.live_badge_ink, t.live_badge);
        assert!(r >= 4.5, "чернила плашки: {r:.2}:1");
        for bg in [t.lane_bg, t.lane_bg_alt, t.frame_bar_bg] {
            let r = contrast_ratio(t.axis_text, bg);
            assert!(r >= 4.5, "axis_text: {r:.2}:1");
        }
        assert!(contrast_ratio(t.frame_clipped, t.frame_bar_bg) >= 3.0);
        // Камера (этап 2): ручки рамки окна миникарты видны на её фоне.
        let r = contrast_ratio(t.minimap_handle, t.minimap_bg);
        assert!(r >= 3.0, "ручки рамки миникарты: {r:.2}:1");
        assert!(
            contrast_ratio(t.live_badge, t.strip_bg) >= 3.0,
            "точка «Живой»"
        );
    }
}

/// Выделение и навигация (этап 3): края выделения и курсор времени видны
/// на фонах дорожек, полосы кадров и миникарты (≥ 3:1), флажки читаются
/// на линейке (AA), текст плашки измерения — на её фоне; заливка
/// выделения прозрачна.
#[test]
fn selection_and_navigation_colors_are_readable_in_builtin_themes() {
    use egui_mods_core::color::contrast_ratio;
    for t in [ProfTheme::dark(), ProfTheme::light()] {
        for bg in [t.lane_bg, t.lane_bg_alt, t.frame_bar_bg, t.minimap_bg] {
            for c in [t.selection_edge, t.cursor_line] {
                let r = contrast_ratio(c, bg);
                assert!(r >= 3.0, "{c:?} на {bg:?}: {r:.2}:1");
            }
        }
        let r = contrast_ratio(t.flag, t.ruler_bg);
        assert!(r >= 4.5, "флажки на линейке: {r:.2}:1");
        let r = contrast_ratio(t.text, t.lane_header_bg);
        assert!(r >= 4.5, "плашка измерения: {r:.2}:1");
        assert!(t.selection_fill.a() < 255);
    }
}

/// Поля конфига этапа 3 санитизируются.
#[test]
fn selection_config_is_sanitized() {
    let c = ProfConfig {
        coalesce_history_ms: f32::NAN,
        wall_clock_utc_offset_min: 100_000,
        ..ProfConfig::default()
    }
    .sanitized();
    assert_eq!(c.coalesce_history_ms, 400.0);
    assert_eq!(c.wall_clock_utc_offset_min, 1440);
    let d = ProfConfig::default();
    assert!(d.range_select && d.zoom_box);
    assert_eq!(d.ruler_mode, egui_prof::RulerMode::FromStart);
}

/// Новые поля конфига санитизируются: множитель бюджета и границы
/// фиксированной шкалы.
#[test]
fn live_view_config_is_sanitized() {
    use egui_prof::{FrameBarScale, PlotScale};
    let c = ProfConfig {
        frame_bar_scale: FrameBarScale::Budget(f32::NAN),
        plot_scale: PlotScale::Fixed(5.0, 1.0),
        axis_shrink_ms: -1.0,
        ..ProfConfig::default()
    }
    .sanitized();
    assert_eq!(c.frame_bar_scale, FrameBarScale::Budget(2.0));
    assert_eq!(c.plot_scale, PlotScale::Window);
    assert!(c.axis_shrink_ms >= 0.0);
    let d = ProfConfig::default();
    assert!(d.live_hold_on_hover && d.detach_on_select && d.fit_on_open);
    assert_eq!(d.frame_bar_scale, FrameBarScale::Budget(2.0));
}

/// Поля камеры (этап 2) санитизируются; умолчания — колесо-масштаб,
/// анимация, инерция, сдвиг полосы кадров перетаскиванием.
#[test]
fn camera_config_is_sanitized() {
    use egui_prof::{FrameBarDrag, WheelMode};
    let c = ProfConfig {
        zoom_anim_ms: f32::NAN,
        fit_anim_ms: -5.0,
        fling_decay_ms: f32::INFINITY,
        ..ProfConfig::default()
    }
    .sanitized();
    let d = ProfConfig::default();
    assert_eq!(c.zoom_anim_ms, d.zoom_anim_ms);
    assert!(c.fit_anim_ms >= 0.0 && c.fit_anim_ms.is_finite());
    assert!(c.fling_decay_ms.is_finite() && c.fling_decay_ms > 0.0);
    // Ноль — «мгновенно» (не подменяется умолчанием).
    let z = ProfConfig {
        zoom_anim_ms: 0.0,
        fit_anim_ms: 0.0,
        ..ProfConfig::default()
    }
    .sanitized();
    assert_eq!((z.zoom_anim_ms, z.fit_anim_ms), (0.0, 0.0));
    assert_eq!(d.wheel_mode, WheelMode::Zoom);
    assert!(d.animate && d.fling);
    assert_eq!(d.frame_bar_drag, FrameBarDrag::Pan);
}

/// Полировка (этап 4): ручки окна на полосе кадров видны на её фоне,
/// линии графиков и счётчиков и
/// точка значения под курсором — на фонах дорожек (≥ 3:1); подписи осей
/// гистограмм «Памяти» и «Найти зону» — на фоне графиков (AA).
#[test]
fn polish_colors_are_readable_in_builtin_themes() {
    use egui_mods_core::color::contrast_ratio;
    for t in [ProfTheme::dark(), ProfTheme::light()] {
        let r = contrast_ratio(t.minimap_handle, t.frame_bar_bg);
        assert!(r >= 3.0, "ручки окна на полосе кадров: {r:.2}:1");
        for bg in [t.lane_bg, t.lane_bg_alt] {
            for (name, c) in [("plot_line", t.plot_line), ("counter_line", t.counter_line)] {
                let r = contrast_ratio(c, bg);
                assert!(r >= 3.0, "{name} на {bg:?}: {r:.2}:1");
            }
        }
        let r = contrast_ratio(t.axis_text, t.frame_bar_bg);
        assert!(r >= 4.5, "подписи осей гистограмм: {r:.2}:1");
    }
}

/// Поля конфига этапа 4 санитизируются; плотность `Normal` — поля как
/// заданы, пресеты — свои размеры.
#[test]
fn polish_config_is_sanitized() {
    use egui_prof::Density;
    let c = ProfConfig {
        lane_anim_ms: f32::NAN,
        ..ProfConfig::default()
    }
    .sanitized();
    assert_eq!(c.lane_anim_ms, 120.0);
    let d = ProfConfig::default();
    assert!(d.zone_duration_labels && d.header_wheel_scrolls && d.frame_bar_handles);
    assert!(!d.lane_drag, "перенос дорожек — по выбору");
    assert_eq!(d.density, Density::Normal);
    let custom = ProfConfig {
        row_h: 30.0,
        ..ProfConfig::default()
    };
    assert_eq!(custom.sanitized().row_h, 30.0, "Normal — поле как задано");
    let compact = ProfConfig {
        row_h: 30.0,
        density: Density::Compact,
        ..ProfConfig::default()
    }
    .sanitized();
    assert_eq!((compact.row_h, compact.lane_header_h), (14.0, 16.0));
}
