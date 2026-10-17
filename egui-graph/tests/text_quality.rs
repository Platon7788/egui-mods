//! Качество текста на любом zoom: глифы рисуются в родном пиксельном
//! размере (без `TextShape::transform`), галлея привязана к физическим
//! пикселям, faux-bold сдвигает ровно на 1 физический пиксель, hit-test
//! согласован с нарисованными глифами.

use std::sync::Arc;

mod common;

use egui::epaint::TextShape;
use egui::{Color32, Event, Galley, Id, Pos2, Shape, Vec2};
use egui_graph::{EdgeKind, Graph, GraphConfig, GraphState, GraphTheme, graph_view};
use egui_test_rig::{FrameOutput, Rig};

const ZOOMS: [f32; 6] = [0.35, 0.73, 1.0, 1.37, 2.5, 4.0];
const PPPS: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

/// Отключить LOD: текст рисуется на любом zoom.
fn no_lod(cfg: &mut GraphConfig) {
    cfg.lod.text_min_px = 0.0;
    cfg.lod.header_min_px = 0.0;
}

struct T {
    rig: Rig,
    cfg: GraphConfig,
    theme: GraphTheme,
    state: GraphState,
    graph: Graph<u64>,
}

impl T {
    fn new(graph: Graph<u64>, ppp: f32) -> Self {
        let mut cfg = GraphConfig::default();
        cfg.animate_layout = false;
        cfg.zoom_smoothing = 0.0;
        cfg.anim_duration = 0.0;
        cfg.minimap.show = false;
        cfg.edge_labels = true;
        no_lod(&mut cfg);
        let rig = Rig::new([900.0, 700.0]);
        rig.ctx().set_pixels_per_point(ppp);
        rig.frame(vec![], |_| {});
        Self {
            rig,
            cfg,
            theme: GraphTheme::dark(),
            state: GraphState::new(),
            graph,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        let (g, c, t) = (&self.graph, &self.cfg, &self.theme);
        let st = &mut self.state;
        self.rig.frame(events, |ui| {
            let _ = graph_view(ui, Id::unique("g"), g, c, t, st);
        })
    }

    /// Выставить камеру и дорисовать до устойчивого кадра.
    fn at(&mut self, zoom: f32, offset: Vec2) -> FrameOutput {
        self.frame(vec![]);
        self.state.camera_mut().set(offset, zoom);
        self.frame(vec![]);
        self.frame(vec![])
    }
}

fn texts(out: &FrameOutput) -> Vec<TextShape> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect()
}

fn graph() -> Graph<u64> {
    let mut g: Graph<u64> = Graph::new();
    let mut mk = |t: &str, lines: usize| {
        g.node_builder(0)
            .title(t)
            .body(|b| {
                for i in 0..lines {
                    b.line(0x1000 + i as u64 * 4)
                        .mono("mov", Color32::YELLOW)
                        .mono(" rax", Color32::LIGHT_BLUE)
                        .key(42)
                        .mono(", [rsp+28h]", Color32::GRAY);
                }
            })
            .finish()
    };
    let a = mk("alpha", 3);
    let b = mk("beta", 2);
    let c = mk("gamma", 2);
    g.connect(a, b, EdgeKind::True);
    g.connect(a, c, EdgeKind::False);
    g.connect(b, c, EdgeKind::Flow);
    g
}

fn near_int(v: f32) -> bool {
    (v - v.round()).abs() < 2e-3
}

/// Заново разложить `galley.job` тем же шрифтом без трансформации.
fn relayout(t: &mut T, galley: &Arc<Galley>) -> Arc<Galley> {
    let job = galley.job.clone();
    let mut out = None;
    let (g, c, th) = (&t.graph, &t.cfg, &t.theme);
    let st = &mut t.state;
    t.rig.frame(vec![], |ui| {
        let _ = graph_view(ui, Id::unique("g"), g, c, th, st);
        out = Some(ui.painter().layout_job((*job).clone()));
    });
    out.unwrap()
}

#[test]
fn text_is_native_size_and_pixel_snapped() {
    for ppp in PPPS {
        let mut t = T::new(graph(), ppp);
        t.frame(vec![]);
        for zoom in ZOOMS {
            let out = t.at(zoom, Vec2::new(37.3, 21.7));
            let shapes = texts(&out);
            assert!(!shapes.is_empty(), "zoom {zoom} ppp {ppp}: нет текста");
            for s in &shapes {
                for sec in &s.galley.job.sections {
                    let px = sec.format.font_id.size * ppp;
                    assert!(
                        near_int(px),
                        "zoom {zoom} ppp {ppp}: размер {} * ppp = {px} не целый",
                        sec.format.font_id.size
                    );
                }
                assert!(
                    near_int(s.pos.x * ppp) && near_int(s.pos.y * ppp),
                    "zoom {zoom} ppp {ppp}: позиция {:?} не на физических пикселях",
                    s.pos
                );
                let fresh = relayout(&mut t, &s.galley);
                assert!(
                    (fresh.rect.width() - s.galley.rect.width()).abs() < 1e-3
                        && (fresh.rect.height() - s.galley.rect.height()).abs() < 1e-3,
                    "zoom {zoom} ppp {ppp}: галлея {:?} растянута трансформацией ({:?} vs {:?})",
                    s.galley.text(),
                    s.galley.rect.size(),
                    fresh.rect.size()
                );
            }
        }
    }
}

#[test]
fn faux_bold_shifts_exactly_one_physical_pixel() {
    for ppp in [1.0f32, 1.25, 2.0] {
        let mut t = T::new(graph(), ppp);
        for zoom in [0.5f32, 0.73, 1.0, 1.37, 2.5] {
            for off in [
                Vec2::ZERO,
                Vec2::new(13.37, -4.21),
                Vec2::new(-77.77, 55.55),
            ] {
                let out = t.at(zoom, off);
                let shapes = texts(&out);
                let titles: Vec<_> = shapes
                    .iter()
                    .filter(|s| s.galley.text() == "alpha")
                    .collect();
                assert_eq!(titles.len(), 2, "заголовок и faux-bold копия");
                let dx = (titles[1].pos.x - titles[0].pos.x) * ppp;
                assert!(
                    (dx - 1.0).abs() < 1e-3 && (titles[1].pos.y - titles[0].pos.y).abs() < 1e-4,
                    "zoom {zoom} ppp {ppp} off {off:?}: сдвиг {dx} физ. px"
                );
            }
        }
    }
}

/// Курсор над левой четвертью «b» спана с ключом попадает в этот спан на
/// нерядовых zoom (1.37, 0.73) — позиции символов берутся из той же галлеи.
#[test]
fn hit_test_matches_glyphs_at_fractional_zoom() {
    let mut g: Graph<u64> = Graph::new();
    g.node_builder(0)
        .title("n")
        .body(|b| {
            b.line(0)
                .mono("aaaaaaaaaa", Color32::WHITE)
                .mono("b", Color32::WHITE)
                .key(7)
                .mono("cccc", Color32::WHITE);
        })
        .finish();
    for ppp in [1.0f32, 1.5] {
        let mut t = T::new(g.clone(), ppp);
        let hl = t.theme.highlight;
        for zoom in [0.73f32, 1.37, 2.5] {
            let out = t.at(zoom, Vec2::new(40.0, 40.0));
            let line = texts(&out)
                .into_iter()
                .find(|s| s.galley.text() == "aaaaaaaaaabcccc")
                .expect("строка нарисована");
            let cx = |i: usize| {
                line.pos.x
                    + line
                        .galley
                        .pos_from_cursor(egui::text::CCursor::new(i))
                        .min
                        .x
            };
            let y = line.pos.y + line.galley.rect.center().y;
            let p = Pos2::new(cx(10) + (cx(11) - cx(10)) * 0.4, y);
            let out = t.frame(vec![Event::PointerMoved(p)]);
            let hit = out.rects().iter().any(|r| r.fill == hl);
            assert!(hit, "zoom {zoom} ppp {ppp}: курсор над «b» не попал в ключ");
        }
    }
}

/// Правый край самой широкой строки не вылезает за правую границу узла.
#[test]
fn galley_fits_node_width() {
    for ppp in [1.0f32, 1.5] {
        let mut t = T::new(graph(), ppp);
        for zoom in [0.6f32, 0.73, 0.9, 1.1, 1.37, 1.9, 2.5] {
            let out = t.at(zoom, Vec2::new(20.0, 20.0));
            for s in texts(&out) {
                if !s.galley.text().starts_with("mov") {
                    continue;
                }
                let right = s.pos.x + s.galley.rect.max.x;
                let ids: Vec<_> = t.graph.nodes().map(|(id, _)| id).collect();
                let ok = ids.iter().any(|id| {
                    let r = t.state.position(*id).unwrap();
                    let (lo, hi) = (
                        t.state.graph_to_screen(r.min),
                        t.state.graph_to_screen(r.max),
                    );
                    s.pos.x >= lo.x && right <= hi.x + 0.01 && s.pos.y >= lo.y && s.pos.y <= hi.y
                });
                assert!(ok, "zoom {zoom} ppp {ppp}: строка выходит за узел");
            }
        }
    }
}

/// Подпись ребра при zoom 0.35..0.59 имеет размер `0.85 * font * zoom`
/// (ранее `.max(6.0)` строил 6 pt и масштабировал как мельче).
#[test]
fn edge_label_size_follows_zoom_below_six_points() {
    let mut t = T::new(graph(), 1.0);
    for zoom in [0.35f32, 0.45, 0.59] {
        let out = t.at(zoom, Vec2::new(30.0, 30.0));
        let label = texts(&out)
            .into_iter()
            .find(|s| s.galley.text() == "T")
            .expect("подпись ребра");
        let want = (t.cfg.font_size * 0.85 * zoom + 0.1).floor().max(1.0);
        let got = label.galley.job.sections[0].format.font_id.size;
        assert!(
            (got - want).abs() < 1e-3,
            "zoom {zoom}: размер подписи {got}, ожидалось {want}"
        );
    }
}

/// Плавный проход zoom 0.35 → 4 за 200 шагов: различных размеров шрифта
/// ограниченное число (квантование 1/2/4 px), атлас глифов не заполняется.
#[test]
fn zoom_sweep_keeps_sizes_and_atlas_bounded() {
    let mut t = T::new(common::gen_cfg(40, 11), 1.0);
    t.frame(vec![]);
    let mut sizes = std::collections::BTreeSet::new();
    for i in 0..200 {
        let zoom = 0.35 * (4.0f32 / 0.35).powf(i as f32 / 199.0);
        let out = t.at(zoom, Vec2::new(10.0, 10.0));
        for s in texts(&out) {
            for sec in &s.galley.job.sections {
                sizes.insert(sec.format.font_id.size.round() as u32);
            }
        }
    }
    // Размеры шрифта: 4..48 px (zoom * 12), сетка 1 px до 24, 2 px до 48.
    assert!(sizes.len() <= 36, "различных размеров: {}", sizes.len());
    let fill = t.rig.ctx().fonts(|f| f.font_atlas_fill_ratio());
    assert!(fill < 0.5, "атлас заполнен на {fill}");
}

/// Во время анимации zoom за кадр собирается не больше бюджета галлей;
/// после остановки перерисовок нет, а весь текст — родного размера.
#[test]
fn animated_zoom_respects_budget_then_settles_native() {
    let mut t = T::new(common::gen_cfg(120, 5), 1.0);
    t.cfg.zoom_smoothing = 0.08;
    t.cfg.lod.text_build_budget = 16;
    t.at(0.9, Vec2::new(20.0, 20.0));
    let c = t.state.canvas().center() - t.state.canvas().min;
    t.state
        .camera_mut()
        .zoom_by(2.5, Pos2::new(c.x, c.y), 0.05, 4.0);
    let mut prev = t.state.stats().galleys_built;
    let mut frames = 0;
    let mut settled = 0;
    let mut max_delta = 0;
    let mut out;
    loop {
        out = t.frame(vec![]);
        frames += 1;
        let built = t.state.stats().galleys_built;
        max_delta = max_delta.max(built - prev);
        prev = built;
        if out.repaint_delay() != std::time::Duration::ZERO {
            settled += 1;
            if settled >= 3 {
                break;
            }
        } else {
            settled = 0;
        }
        assert!(frames < 400, "анимация не успокаивается");
    }
    assert!(
        max_delta <= 16,
        "за кадр собрано {max_delta} галлей (бюджет 16)"
    );
    assert!(max_delta > 0, "анимация должна была собирать галлеи");
    // Покой: ни перерисовок, ни сборки галлей.
    let built = t.state.stats().galleys_built;
    for _ in 0..5 {
        let o = t.frame(vec![]);
        assert_ne!(o.repaint_delay(), std::time::Duration::ZERO, "покой");
    }
    assert_eq!(
        t.state.stats().galleys_built,
        built,
        "в покое галлеи не строятся"
    );
    // Весь текст последнего кадра — родного размера.
    let shapes = texts(&out);
    assert!(!shapes.is_empty());
    for s in &shapes {
        for sec in &s.galley.job.sections {
            assert!(
                near_int(sec.format.font_id.size),
                "размер {}",
                sec.format.font_id.size
            );
        }
        let fresh = relayout(&mut t, &s.galley);
        assert!(
            (fresh.rect.width() - s.galley.rect.width()).abs() < 1e-3,
            "после анимации {:?} растянут",
            s.galley.text()
        );
    }
}

/// Хвост файла: тесты по ревью (M1, m1–m5, m7).
fn long_line_graph() -> Graph<u64> {
    let mut g: Graph<u64> = Graph::new();
    g.node_builder(0)
        .title("wide")
        .body(|b| {
            b.line(0)
                .mono(&"a".repeat(38), Color32::WHITE)
                .mono("bc", Color32::WHITE)
                .key(7)
                .mono("dddd", Color32::WHITE);
        })
        .finish();
    g
}

/// M1: hit-test читает ту галлею, что реально нарисована, на всём диапазоне
/// zoom (включая границы отката на меньший размер).
#[test]
fn hit_test_follows_painted_size_across_zoom_sweep() {
    let mut t = T::new(long_line_graph(), 1.0);
    let hl = t.theme.highlight;
    for i in 0..60 {
        let zoom = 1.0 + i as f32 * 0.02;
        let out = t.at(zoom, Vec2::new(30.0, 30.0));
        let line = texts(&out)
            .into_iter()
            .find(|s| s.galley.text().starts_with("aaaa"))
            .expect("строка нарисована");
        let cx = |k: usize| {
            line.pos.x
                + line
                    .galley
                    .pos_from_cursor(egui::text::CCursor::new(k))
                    .min
                    .x
        };
        let y = line.pos.y + line.galley.rect.center().y;
        let p = Pos2::new(cx(38) + (cx(39) - cx(38)) * 0.4, y);
        let out = t.frame(vec![Event::PointerMoved(p)]);
        assert!(
            out.rects().iter().any(|r| r.fill == hl),
            "zoom {zoom}: курсор над символом 38 не попал в ключ"
        );
    }
}

/// m3: при одном zoom у всех узлов один размер шрифта строк.
#[test]
fn nodes_share_one_font_size_per_zoom() {
    let mut t = T::new(common::gen_cfg(40, 3), 1.0);
    for zoom in [0.73f32, 1.0, 1.37, 1.9, 2.5] {
        let out = t.at(zoom, Vec2::new(10.0, 10.0));
        let sizes: std::collections::BTreeSet<u32> = texts(&out)
            .iter()
            .filter(|s| s.galley.text().starts_with("mov"))
            .map(|s| s.galley.job.sections[0].format.font_id.size.round() as u32)
            .collect();
        assert_eq!(sizes.len(), 1, "zoom {zoom}: размеры строк {sizes:?}");
    }
}

/// m4: масштабированная (за `max_text_px`) галлея не копируется на каждый
/// кадр и не вылезает из узла.
#[test]
fn scaled_galley_is_cached_and_inside_node() {
    let mut t = T::new(graph(), 1.0);
    t.cfg.lod.max_text_px = 16.0;
    let a = t.at(2.5, Vec2::new(20.0, 20.0));
    let b = t.frame(vec![]);
    let pa: Vec<_> = texts(&a).iter().map(|s| Arc::as_ptr(&s.galley)).collect();
    let pb: Vec<_> = texts(&b).iter().map(|s| Arc::as_ptr(&s.galley)).collect();
    assert!(
        !pa.is_empty() && pa == pb,
        "растянутые галлеи пересоздаются"
    );
    let ids: Vec<_> = t.graph.nodes().map(|(id, _)| id).collect();
    for s in texts(&b) {
        if !s.galley.text().starts_with("mov") {
            continue;
        }
        let right = s.pos.x + s.galley.rect.max.x;
        let inside = ids.iter().any(|id| {
            let r = t.state.position(*id).unwrap();
            let (lo, hi) = (
                t.state.graph_to_screen(r.min),
                t.state.graph_to_screen(r.max),
            );
            s.pos.x >= lo.x && s.pos.y >= lo.y && s.pos.y <= hi.y && right <= hi.x + 0.01
        });
        assert!(inside, "растянутая строка вылезла из узла");
    }
}

/// m5: подписи рёбер скрываются по собственному размеру (0,85 шрифта).
#[test]
fn edge_labels_hide_by_their_own_size() {
    let mut t = T::new(graph(), 1.0);
    t.cfg.lod.text_min_px = 10.0;
    // Тело 10,8 px — виден, подпись 9,18 px — нет.
    let out = t.at(0.9, Vec2::new(30.0, 30.0));
    assert!(
        texts(&out)
            .iter()
            .any(|s| s.galley.text().starts_with("mov"))
    );
    assert!(!texts(&out).iter().any(|s| s.galley.text() == "T"));
    let out = t.at(1.2, Vec2::new(30.0, 30.0));
    assert!(texts(&out).iter().any(|s| s.galley.text() == "T"));
}

/// m7: постоянный целый шаг строк в физических пикселях.
#[test]
fn body_rows_have_constant_integer_pitch() {
    for ppp in [1.0f32, 1.5] {
        let mut t = T::new(common::gen_cfg(12, 9), ppp);
        for zoom in [1.0f32, 1.37, 2.0, 2.5] {
            let out = t.at(zoom, Vec2::new(10.0, 10.0));
            let mut by_x: std::collections::BTreeMap<i64, Vec<f32>> = Default::default();
            for s in texts(&out) {
                if s.galley.text().starts_with("mov") {
                    by_x.entry((s.pos.x * 100.0) as i64)
                        .or_default()
                        .push(s.pos.y);
                }
            }
            let mut checked = 0;
            for ys in by_x.values_mut() {
                ys.sort_by(f32::total_cmp);
                for w in ys.windows(3) {
                    let (d1, d2) = ((w[1] - w[0]) * ppp, (w[2] - w[1]) * ppp);
                    if d1 > 0.5 && d2 > 0.5 && d1 < 80.0 && d2 < 80.0 {
                        assert!(
                            (d1 - d2).abs() < 1e-3 && near_int(d1),
                            "zoom {zoom}: шаги {d1} {d2}"
                        );
                        checked += 1;
                    }
                }
            }
            assert!(checked > 0, "zoom {zoom}: нечего проверять");
        }
    }
}

/// m1/m2: во время анимации у каждого видимого узла есть заголовок (даже
/// без кэша и при исчерпанном бюджете), а строки не вылезают из узла.
#[test]
fn animation_keeps_titles_and_fits_nodes() {
    let mut t = T::new(common::gen_cfg(150, 21), 1.0);
    t.cfg.zoom_smoothing = 0.08;
    t.cfg.lod.text_build_budget = 1;
    t.at(1.0, Vec2::new(10.0, 10.0));
    // Мгновенно в другое место, затем плавный zoom: узлы без кэша.
    t.state.camera_mut().set(Vec2::new(-1500.0, -900.0), 0.9);
    t.state
        .camera_mut()
        .zoom_by(1.8, Pos2::new(450.0, 350.0), 0.05, 4.0);
    let mut animated = 0;
    for _ in 0..40 {
        let out = t.frame(vec![]);
        let shown = t.state.stats().nodes_visible;
        let mut titles = std::collections::BTreeSet::new();
        for s in texts(&out) {
            if s.galley.text().starts_with("loc_") || s.galley.text().starts_with("sub_") {
                titles.insert((s.pos.y * 10.0) as i64 * 100_000 + (s.pos.x * 10.0) as i64);
            }
            if s.galley.text().starts_with("mov") {
                let right = s.pos.x + s.galley.rect.max.x;
                let ok = t.graph.nodes().any(|(id, _)| {
                    let r = t.state.position(id).unwrap();
                    let (lo, hi) = (
                        t.state.graph_to_screen(r.min),
                        t.state.graph_to_screen(r.max),
                    );
                    s.pos.x >= lo.x && s.pos.y >= lo.y && s.pos.y <= hi.y && right <= hi.x + 0.5
                });
                assert!(ok, "строка вылезла из узла во время анимации");
            }
        }
        if t.state.camera().is_animating() {
            animated += 1;
            // Faux-bold даёт два экземпляра заголовка с одним y.
            assert!(
                shown == 0 || titles.len() >= shown,
                "заголовков {} из {shown} узлов",
                titles.len()
            );
        }
    }
    assert!(animated > 3, "анимации не было");
}
