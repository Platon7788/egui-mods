//! Кольцо клавиатурного фокуса ленты: акцентная рамка 1 px, ничего за
//! пределами своей формы (`Inside`, без `shrink`/`expand`).

use eframe::egui::{self, Color32, Modifiers, Rect, Vec2, epaint::Shape, epaint::StrokeKind};
use egui_tabs::{TabControl, TabControlConfig, TabItem, TabResponse, TabTheme};
use egui_test_rig::{FrameOutput, Rig, ev};

const MARK: Color32 = Color32::from_rgb(1, 250, 3);

#[derive(Clone, Default)]
struct Tb(String);

impl TabItem for Tb {
    fn title(&self) -> &str {
        &self.0
    }
}

fn make(cfg: TabControlConfig) -> TabControl<Tb> {
    let mut t = TabControl::with_config("t", cfg);
    t.theme = TabTheme {
        focus_ring: MARK,
        ..TabTheme::default()
    };
    for n in ["alpha", "beta", "gamma"] {
        t.add(Tb(n.into()));
    }
    t
}

fn frame(rig: &Rig, tabs: &mut TabControl<Tb>, events: Vec<egui::Event>) -> (FrameOutput, Rect) {
    let mut resp = TabResponse::default();
    let out = rig.frame(events, |ui| resp = tabs.show(ui));
    (out, resp.strip_rect())
}

fn focused(cfg: TabControlConfig) -> (Rig, TabControl<Tb>, FrameOutput, Rect) {
    let rig = Rig::new(Vec2::new(500.0, 80.0)).warmed_up();
    let mut tabs = make(cfg);
    frame(&rig, &mut tabs, vec![]);
    tabs.request_focus();
    frame(&rig, &mut tabs, vec![]);
    let (out, strip) = frame(&rig, &mut tabs, vec![]);
    (rig, tabs, out, strip)
}

fn rings(out: &FrameOutput) -> Vec<Shape> {
    out.flat()
        .into_iter()
        .filter(|s| match s {
            Shape::Rect(r) => r.stroke.color == MARK && r.stroke.width > 0.0,
            Shape::Path(p) => p.stroke.color == egui::epaint::ColorMode::Solid(MARK),
            _ => false,
        })
        .collect()
}

#[test]
fn segmented_focus_ring_is_the_segment_itself() {
    let (_, tabs, out, strip) = focused(TabControlConfig::segmented());
    let _ = tabs;
    let r = rings(&out);
    assert_eq!(r.len(), 1, "одно кольцо на активный сегмент");
    let Shape::Rect(ring) = &r[0] else {
        panic!("{r:?}")
    };
    assert_eq!(ring.stroke_kind, StrokeKind::Inside);
    assert_eq!(ring.stroke.width, 1.0);
    assert!(strip.expand(0.01).contains_rect(ring.rect), "{ring:?}");
}

#[test]
fn trapezoid_focus_ring_follows_the_active_tab() {
    let (_, _, out, strip) = focused(TabControlConfig::default());
    let r = rings(&out);
    assert_eq!(r.len(), 1, "кольцо видно и у не-сегментной ленты: {r:?}");
    let Shape::Path(p) = &r[0] else {
        panic!("{r:?}")
    };
    assert!(p.closed);
    let b = Rect::from_points(&p.points).expand(p.stroke.width * 0.5);
    assert!(strip.expand(0.01).contains_rect(b), "{b:?} вне {strip:?}");
}

#[test]
fn no_focus_no_ring() {
    let rig = Rig::new(Vec2::new(500.0, 80.0)).warmed_up();
    let mut tabs = make(TabControlConfig::default());
    frame(&rig, &mut tabs, vec![]);
    let (out, _) = frame(&rig, &mut tabs, vec![]);
    assert!(rings(&out).is_empty());
}

#[test]
fn add_button_focus_ring_sits_on_the_button() {
    let cfg = TabControlConfig {
        show_add_button: true,
        ..TabControlConfig::default()
    };
    let (rig, mut tabs, _, _) = focused(cfg);
    // Tab уводит фокус с ленты на следующую кнопку — «+».
    let tab = vec![ev::key_event(egui::Key::Tab, true, Modifiers::NONE)];
    frame(&rig, &mut tabs, tab);
    frame(&rig, &mut tabs, vec![]);
    let (out, strip) = frame(&rig, &mut tabs, vec![]);
    let r = rings(&out);
    let ring = r
        .iter()
        .find_map(|s| match s {
            Shape::Rect(r) => Some(r),
            _ => None,
        })
        .unwrap_or_else(|| panic!("кольцо на кнопке «+»: {r:?}"));
    assert_eq!(ring.stroke_kind, StrokeKind::Inside);
    assert!(strip.expand(0.01).contains_rect(ring.rect));
    assert!(ring.rect.width() < 40.0, "кольцо — по кнопке, не по ленте");
}
