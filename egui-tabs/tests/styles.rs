//! Визуальные опции вкладок: заливка-поверхность, линия-акцент, отступ
//! сверху, пресеты и исправления (разделитель pinned | regular, шов под
//! активной). Фигуры кадра читаются через `egui_te.filter(|s| matches!(s, Shape::Path(p) if p.closed && p.fill == seam))t_rig`.

use eframe::egui::{self, Color32, Pos2, Rect, Vec2, epaint::Shape};
use egui_tabs::{
    AccentLine, TabControl, TabControlConfig, TabFill, TabItem, TabResponse, TabTheme,
    point_in_trapezoid,
};
use egui_test_rig::{FrameOutput, Rig};

mod common;
use common::{classic_cfg, classic_theme};

#[derive(Clone, Default)]
struct Tb {
    name: String,
    pinned: bool,
}

impl TabItem for Tb {
    fn title(&self) -> &str {
        &self.name
    }
    fn is_pinned(&self) -> bool {
        self.pinned
    }
}

const ACTIVE_BG: Color32 = Color32::from_rgb(10, 20, 30);
const INACTIVE_BG: Color32 = Color32::from_rgb(40, 50, 60);
const ACCENT: Color32 = Color32::from_rgb(200, 10, 10);

fn theme() -> TabTheme {
    TabTheme {
        active_bg: ACTIVE_BG,
        inactive_bg: INACTIVE_BG,
        accent: ACCENT,
        tint: 0.0,
        tab_shadow: Color32::TRANSPARENT,
        ..TabTheme::default()
    }
}

fn make(cfg: TabControlConfig, pinned_first: bool) -> TabControl<Tb> {
    // Тесты читают заливки как `Shape::Path` (штатный AA egui): пресеты с
    // `edge_feather = 1.5` идут через меш, их проверяет отдельный тест.
    let cfg = TabControlConfig {
        edge_feather: 1.0,
        ..cfg
    };
    let mut t = TabControl::with_config("t", cfg);
    t.theme = theme();
    let a = t.add(Tb {
        name: "alpha".into(),
        pinned: pinned_first,
    });
    let b = t.add(Tb {
        name: "beta".into(),
        pinned: false,
    });
    let _c = t.add(Tb {
        name: "gamma".into(),
        pinned: false,
    });
    t.set_active(if pinned_first { a } else { b });
    t
}

fn frame(rig: &Rig, tabs: &mut TabControl<Tb>) -> (FrameOutput, TabResponse) {
    let mut resp = TabResponse::default();
    let out = rig.full_frame(|ui| resp = tabs.show(ui));
    (out, resp)
}

trait RigFull {
    fn full_frame(&self, f: impl FnMut(&mut egui::Ui)) -> FrameOutput;
}
impl RigFull for Rig {
    fn full_frame(&self, f: impl FnMut(&mut egui::Ui)) -> FrameOutput {
        self.frame(Vec::new(), f)
    }
}

/// Прогрев (размеры известны со второго кадра) и итоговый кадр.
fn render(tabs: &mut TabControl<Tb>) -> (FrameOutput, TabResponse) {
    let rig = Rig::new(Vec2::new(500.0, 80.0)).warmed_up();
    let _ = frame(&rig, tabs);
    frame(&rig, tabs)
}

fn closed_paths(out: &FrameOutput, fill: Color32) -> Vec<Vec<Pos2>> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Path(p) if p.closed && p.fill == fill => Some(p.points),
            _ => None,
        })
        .collect()
}

/// Точка внутри выпуклого многоугольника (любая ориентация), допуск `eps`.
fn inside_convex(poly: &[Pos2], p: Pos2, eps: f32) -> bool {
    let area: f32 = (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let sign = area.signum();
    (0..poly.len()).all(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        let len = (b - a).length().max(1e-6);
        cross * sign / len >= -eps
    })
}

#[test]
fn presets_strip_height_is_tab_height_plus_padding_plus_separator() {
    for cfg in [TabControlConfig::default(), TabControlConfig::compact()] {
        let want = cfg.tab_height + cfg.strip_padding_top + 1.0;
        let mut tabs = make(cfg, false);
        let (_, resp) = render(&mut tabs);
        assert!(
            (resp.strip_rect().height() - want).abs() < 1e-3,
            "{} != {want}",
            resp.strip_rect().height()
        );
    }
    // Дефолт не изменился: 24 + полоса 2 + разделитель 1.
    let mut tabs = make(classic_cfg(), false);
    let (_, resp) = render(&mut tabs);
    assert!((resp.strip_rect().height() - 27.0).abs() < 1e-3);
}

#[test]
fn padding_top_shifts_tabs_down() {
    let mut a = make(classic_cfg(), false);
    let mut b = make(
        TabControlConfig {
            strip_padding_top: 6.0,
            ..classic_cfg()
        },
        false,
    );
    let (oa, ra) = render(&mut a);
    let (ob, rb) = render(&mut b);
    assert!((rb.strip_rect().height() - ra.strip_rect().height() - 6.0).abs() < 1e-3);
    let top = |o: &FrameOutput, r: &TabResponse| {
        closed_paths(o, ACCENT)
            .iter()
            .flatten()
            .map(|p| p.y)
            .fold(f32::MAX, f32::min)
            - r.strip_rect().top()
    };
    assert!((top(&ob, &rb) - top(&oa, &ra) - 6.0).abs() < 0.6);
}

#[test]
fn surface_fill_uses_active_and_inactive_bg() {
    let cfg = TabControlConfig {
        fill: TabFill::Surface,
        accent_line: AccentLine::None,
        ..classic_cfg()
    };
    let mut tabs = make(cfg, false);
    let (out, _) = render(&mut tabs);
    assert_eq!(closed_paths(&out, ACTIVE_BG).len(), 1, "одна активная");
    assert_eq!(closed_paths(&out, INACTIVE_BG).len(), 2, "две неактивные");
    // Цвет вкладки без линии-акцента не рисуется вовсе.
    assert!(closed_paths(&out, ACCENT).is_empty());
}

#[test]
fn top_accent_band_lies_inside_the_active_tab_shape() {
    let mut tabs = make(TabControlConfig::default(), false);
    let (out, _) = render(&mut tabs);
    let tab = closed_paths(&out, ACTIVE_BG);
    let band = closed_paths(&out, ACCENT);
    assert_eq!((tab.len(), band.len()), (1, 1));
    for p in &band[0] {
        assert!(inside_convex(&tab[0], *p, 0.01), "{p:?} вне вкладки");
    }
    // Высота полосы = accent_bar_h и она у верхней грани.
    let (min_y, max_y) = band[0]
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let tab_top = tab[0].iter().map(|p| p.y).fold(f32::MAX, f32::min);
    assert!((min_y - tab_top).abs() < 1e-3);
    assert!((max_y - min_y - 2.0).abs() < 1e-3);
}

#[test]
fn bottom_accent_band_is_at_the_bottom_edge() {
    let cfg = TabControlConfig {
        accent_line: AccentLine::Bottom,
        ..TabControlConfig::default()
    };
    let mut tabs = make(cfg, false);
    let (out, _) = render(&mut tabs);
    let tab = closed_paths(&out, ACTIVE_BG);
    let band = closed_paths(&out, ACCENT);
    assert_eq!((tab.len(), band.len()), (1, 1));
    let tab_bot = tab[0].iter().map(|p| p.y).fold(f32::MIN, f32::max);
    let band_bot = band[0].iter().map(|p| p.y).fold(f32::MIN, f32::max);
    assert!((tab_bot - band_bot).abs() < 1e-3);
    for p in &band[0] {
        assert!(inside_convex(&tab[0], *p, 0.01));
    }
}

#[test]
fn inactive_accent_alpha_draws_faint_lines_only_when_set() {
    let mut tabs = make(TabControlConfig::default(), false);
    let (out, _) = render(&mut tabs);
    let faint = |o: &FrameOutput| {
        o.flat()
            .into_iter()
            .filter(
                |s| matches!(s, Shape::Path(p) if p.closed && p.fill == ACCENT.gamma_multiply(0.4)),
            )
            .count()
    };
    assert_eq!(faint(&out), 0);
    tabs.theme.inactive_accent_alpha = 0.4;
    let (out, _) = render(&mut tabs);
    assert_eq!(faint(&out), 2);
}

#[test]
fn pinned_divider_never_overlays_the_active_pinned_tab() {
    let mut tabs = make(classic_cfg(), true);
    let (out, _) = render(&mut tabs);
    // Активная закреплённая — заливка accent, её правый край.
    let pinned = closed_paths(&out, ACCENT);
    let right = pinned
        .iter()
        .flatten()
        .map(|p| p.x)
        .fold(f32::MIN, f32::max);
    let muted = TabTheme::default().text_muted.gamma_multiply(0.5);
    let lines: Vec<_> = out
        .flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, stroke }
                if stroke.color == muted && points[0].x == points[1].x =>
            {
                Some(points[0].x)
            }
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 1, "разделитель нарисован");
    assert!(
        lines[0] - 0.5 >= right,
        "линия x={} заходит на вкладку (правый край {right})",
        lines[0]
    );
}

#[test]
fn neighbours_leave_no_wedge_gap_when_overlap_covers_skew() {
    // Правый край предыдущей вкладки целиком покрыт диагональю следующей.
    let covers = |cfg: &TabControlConfig| {
        let w = 90.0;
        let prev = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(w, cfg.tab_height));
        let next = Rect::from_min_size(
            Pos2::new(w - cfg.overlap_px, 0.0),
            Vec2::new(w, cfg.tab_height),
        );
        (0..=20).all(|i| {
            let y = cfg.tab_height * i as f32 / 20.0;
            let p = Pos2::new(prev.right(), y);
            point_in_trapezoid(p, next, cfg.skew_px)
        })
    };
    assert!(covers(&TabControlConfig::default()));
    assert!(covers(&TabControlConfig::compact()));
    // Контрпример: у дефолта скос 18 > перекрытие 6 — клин остаётся.
    assert!(!covers(&classic_cfg()));
}

#[test]
fn seam_line_is_drawn_per_inactive_tab_only_when_set() {
    let seam = Color32::from_rgb(1, 2, 3);
    let count = |o: &FrameOutput| {
        o.flat()
            .into_iter()
            .filter(|s| matches!(s, Shape::Path(p) if p.closed && p.fill == seam))
            .count()
    };
    let mut tabs = make(TabControlConfig::default(), false);
    let (out, _) = render(&mut tabs);
    assert_eq!(count(&out), 0);
    tabs.theme.seam = seam;
    let (out, _) = render(&mut tabs);
    assert_eq!(
        count(&out),
        1,
        "у первой вкладки левого соседа нет — шов только у третьей"
    );
}

#[test]
fn active_underline_bar_tucks_under_tab_without_shadow_seam() {
    // Дефолтная лента с тенью: под активной нет тёмной тени, полоса
    // заходит под низ трапеции.
    let mut tabs = make(classic_cfg(), false);
    tabs.theme.tab_shadow = Color32::from_black_alpha(60);
    let (out, _) = render(&mut tabs);
    let shadows = closed_paths(&out, Color32::from_black_alpha(60)).len();
    assert_eq!(shadows, 2, "тень только у двух неактивных");
    // Полоса (rect) + нахлёст-четырёхугольник + заливка активной.
    let bars = closed_paths(&out, ACCENT);
    assert!(bars.len() >= 2);
}

#[test]
fn wide_feather_renders_fills_as_mesh_and_default_as_path() {
    let mut std_tabs = make(classic_cfg(), false);
    let (out, _) = render(&mut std_tabs);
    assert!(!closed_paths(&out, ACCENT).is_empty());
    assert!(!out.flat().iter().any(|s| matches!(s, Shape::Mesh(_))));
    let cfg = TabControlConfig {
        edge_feather: 1.5,
        ..classic_cfg()
    };
    let mut tabs = TabControl::<Tb>::with_config("w", cfg);
    tabs.theme = theme();
    let a = tabs.add(Tb {
        name: "alpha".into(),
        pinned: false,
    });
    tabs.set_active(a);
    let rig = Rig::new(Vec2::new(500.0, 80.0)).warmed_up();
    let _ = frame(&rig, &mut tabs);
    let (out, _) = frame(&rig, &mut tabs);
    // Мягкая кромка: прозрачное кольцо вершин (≥ 1 меша с такими вершинами).
    assert!(out.flat().iter().any(|s| matches!(s, Shape::Mesh(m)
        if m.vertices.iter().any(|v| v.color == Color32::TRANSPARENT))));
}

#[test]
fn presets_use_wide_feather() {
    assert_eq!(TabControlConfig::default().edge_feather, 1.5);
    assert_eq!(TabControlConfig::compact().edge_feather, 1.5);
    assert_eq!(classic_cfg().edge_feather, 1.0);
}

#[test]
fn painted_vertical_edges_are_pixel_aligned() {
    let mut tabs = make(classic_cfg(), true);
    let (out, _) = render(&mut tabs);
    let ppp = out.pixels_per_point;
    let right = closed_paths(&out, ACCENT)
        .iter()
        .flatten()
        .map(|p| p.x)
        .fold(f32::MIN, f32::max);
    assert!(
        ((right * ppp) - (right * ppp).round()).abs() < 1e-3,
        "{right}"
    );
}

#[test]
fn default_is_ide_with_seam_and_drag_is_opt_in() {
    let d = TabControlConfig::default();
    assert_eq!((d.fill, d.accent_line), (TabFill::Surface, AccentLine::Top));
    assert_eq!((d.tab_height, d.skew_px, d.overlap_px), (22.0, 11.0, 11.0));
    assert_eq!(d.strip_padding_top, 2.0);
    assert!(!d.drag_reorder, "перетаскивание вкладок — opt-in");
    // Тема по умолчанию: шов включён, лента темнее активной.
    let t = TabTheme::default();
    assert!(t.seam.a() > 0);
    assert!(t.strip_bg.r() < t.active_bg.r());
}

/// Фикстура прежнего вида (`tests/common`) остаётся самосогласованной:
/// на неё опираются пиксельные тесты.
#[test]
fn classic_fixture_keeps_the_old_look() {
    let c = classic_cfg();
    assert_eq!(
        (c.fill, c.accent_line),
        (TabFill::Colored, AccentLine::Underline)
    );
    assert_eq!((c.tab_height, c.skew_px, c.overlap_px), (24.0, 18.0, 6.0));
    assert!(c.strip_padding_top == 0.0 && c.drag_reorder);
    assert_eq!(classic_theme().seam, Color32::TRANSPARENT);
    assert_eq!(classic_theme().strip_bg, Color32::from_gray(20));
}

#[test]
fn active_accent_alpha_dims_the_active_line() {
    let mut tabs = make(TabControlConfig::default(), false);
    tabs.theme.active_accent_alpha = 0.5;
    let (out, _) = render(&mut tabs);
    assert_eq!(closed_paths(&out, ACCENT.gamma_multiply(0.5)).len(), 1);
    assert!(closed_paths(&out, ACCENT).is_empty());
}

#[test]
fn icon_color_is_independent_from_caption_and_updates_for_regular_and_pinned_tabs() {
    struct IconTab {
        color: Option<Color32>,
        pinned: bool,
    }
    impl TabItem for IconTab {
        fn title(&self) -> &str {
            "caption"
        }
        fn icon(&self) -> Option<&str> {
            Some("*")
        }
        fn icon_color(&self) -> Option<Color32> {
            self.color
        }
        fn text_color(&self) -> Option<Color32> {
            Some(Color32::WHITE)
        }
        fn is_pinned(&self) -> bool {
            self.pinned
        }
    }
    for pinned in [false, true] {
        let rig = Rig::new([500.0, 100.0]).warmed_up();
        let mut tabs = TabControl::with_config(
            "icon_colors",
            TabControlConfig {
                animate_open: false,
                pulse_status: false,
                ..Default::default()
            },
        );
        let id = tabs.add(IconTab {
            color: None,
            pinned,
        });
        for color in [None, Some(Color32::GREEN), Some(Color32::YELLOW)] {
            tabs.get_mut(id).unwrap().color = color;
            rig.frame(vec![], |ui| {
                tabs.show(ui);
            });
            let out = rig.frame(vec![], |ui| {
                tabs.show(ui);
            });
            let hits = out.text_hits();
            let glyph = hits.iter().find(|h| h.text == "*").expect("icon");
            assert_eq!(glyph.color, color.unwrap_or(Color32::WHITE));
            if !pinned {
                assert_eq!(
                    hits.iter()
                        .find(|h| h.text == "caption")
                        .expect("caption")
                        .color,
                    Color32::WHITE
                );
            }
        }
    }
}

#[test]
fn strip_opacity_scales_only_the_strip_fill() {
    let mut t = TabTheme::default();
    assert_eq!(
        t.strip_fill(),
        t.strip_bg,
        "по умолчанию полоса непрозрачна"
    );
    t.strip_opacity = 0.5;
    let f = t.strip_fill();
    assert!(
        f.a() > 0 && f.a() < t.strip_bg.a(),
        "альфа уменьшена: {f:?}"
    );
    t.strip_opacity = f32::NAN;
    assert_eq!(t.strip_fill(), t.strip_bg, "нечисло — как 1");
    t.strip_opacity = -3.0;
    assert_eq!(t.strip_fill().a(), 0, "меньше нуля — полностью прозрачна");
}

/// Пока первую вкладку тащат вправо, её место занимает вторая: у начала ленты
/// и сразу за раздвинутым местом шва нет.
#[test]
fn no_seam_at_the_strip_start_or_the_open_slot_while_dragging() {
    use egui_test_rig::ev;
    let seam = Color32::from_rgb(1, 2, 3);
    let cfg = TabControlConfig {
        drag_reorder: true,
        ..TabControlConfig::default()
    };
    let mut tabs = make(cfg, false);
    tabs.theme.seam = seam;
    // Активная — последняя: у активной шва нет в любом случае.
    let last = tabs.iter().last().unwrap().0;
    tabs.set_active(last);
    let rig = Rig::new(Vec2::new(600.0, 80.0)).warmed_up();
    let mut run = |events| {
        rig.frame(events, |ui| {
            tabs.show(ui);
        })
    };
    run(Vec::new());
    let from = Pos2::new(30.0, 14.0);
    run(vec![
        egui::Event::PointerMoved(from),
        ev::pointer_button(
            from,
            egui::PointerButton::Primary,
            true,
            egui::Modifiers::NONE,
        ),
    ]);
    run(vec![egui::Event::PointerMoved(from + Vec2::new(12.0, 0.0))]);
    run(vec![egui::Event::PointerMoved(Pos2::new(500.0, 14.0))]);
    let mut out = run(Vec::new());
    for _ in 0..30 {
        out = run(Vec::new());
    }
    let xs: Vec<f32> = out
        .flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Path(p) if p.closed && p.fill == seam => {
                Some(p.points.iter().map(|p| p.x).fold(f32::MAX, f32::min))
            }
            _ => None,
        })
        .collect();
    assert!(xs.iter().all(|x| *x > 20.0), "шов у начала ленты: {xs:?}");
    assert!(xs.len() <= 1, "{xs:?}");
}
