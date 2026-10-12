//! Обычные виджеты egui под `egui_theme::style(pack)`: в покое, под
//! курсором, при нажатии и в клавиатурном фокусе ничто не выходит за
//! `Response::rect` (расширение 0, обводки `Inside`), а фокус виден.
#![cfg(feature = "packs")]

use egui::epaint::{RectShape, StrokeKind};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Response, Shape, Ui};
use egui_test_rig::{FrameOutput, Rig, ev};

#[derive(Clone, Copy, Debug)]
enum Kind {
    Button,
    Selectable,
    SelectableOn,
    Checkbox,
    Radio,
}

const KINDS: [Kind; 5] = [
    Kind::Button,
    Kind::Selectable,
    Kind::SelectableOn,
    Kind::Checkbox,
    Kind::Radio,
];

fn show(ui: &mut Ui, kind: Kind) -> Response {
    ui.add_space(20.0);
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        match kind {
            Kind::Button => ui.button("Кнопка"),
            Kind::Selectable => ui.selectable_label(false, "Строка"),
            Kind::SelectableOn => ui.selectable_label(true, "Строка"),
            Kind::Checkbox => ui.checkbox(&mut true, "Флажок"),
            Kind::Radio => ui.radio(true, "Радио"),
        }
    })
    .inner
}

/// Внешние границы обводки и заливки: `Outside` расширяет, `Middle` — наполовину.
fn outer(r: &RectShape) -> Rect {
    let w = if r.stroke.is_empty() {
        0.0
    } else {
        r.stroke.width
    };
    match r.stroke_kind {
        StrokeKind::Inside => r.rect,
        StrokeKind::Middle => r.rect.expand(w * 0.5),
        StrokeKind::Outside => r.rect.expand(w),
    }
}

struct Bench {
    rig: Rig,
    kind: Kind,
}

impl Bench {
    fn new(pack: &egui_theme::ThemePack, kind: Kind) -> Self {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        rig.ctx().set_theme(egui_theme::preference(&pack.palette));
        let style = egui_theme::style(&pack.palette);
        rig.ctx().all_styles_mut(|s| *s = style.clone());
        Self { rig, kind }
    }

    fn frame(&self, events: Vec<Event>) -> (FrameOutput, Response) {
        let mut resp = None;
        let out = self
            .rig
            .frame(events, |ui| resp = Some(show(ui, self.kind)));
        (out, resp.unwrap())
    }

    fn settle(&self) -> Rect {
        self.frame(vec![]);
        self.frame(vec![]).1.rect
    }
}

fn assert_inside(what: &str, out: &FrameOutput, rect: Rect) {
    let lim = rect.expand(0.01);
    for s in out.flat() {
        if let Shape::Rect(r) = s {
            // Фон окна/панели (весь экран) — не виджет.
            if r.rect.width() > 300.0 {
                continue;
            }
            assert!(lim.contains_rect(outer(&r)), "{what}: {r:?} вне {rect:?}");
        }
    }
}

#[test]
fn egui_widgets_paint_inside_their_rect_in_every_state_and_pack() {
    for pack in egui_theme_kit::packs() {
        for kind in KINDS {
            let tag = format!("{}/{kind:?}", pack.id);
            // Покой.
            let b = Bench::new(pack, kind);
            let rect = b.settle();
            let (out, r) = b.frame(vec![]);
            assert_inside(&format!("{tag} покой"), &out, r.rect);
            // Наведение.
            let c = rect.center();
            b.frame(vec![Event::PointerMoved(c)]);
            let (out, r) = b.frame(vec![]);
            assert!(r.hovered(), "{tag}: hover");
            assert_inside(&format!("{tag} hover"), &out, r.rect);
            // Нажатие.
            b.frame(ev::press(c, Modifiers::NONE));
            let (out, r) = b.frame(vec![]);
            assert!(r.is_pointer_button_down_on() || r.clicked() || r.hovered());
            assert_inside(&format!("{tag} нажатие"), &out, r.rect);
            b.frame(vec![ev::pointer_button(
                c,
                PointerButton::Primary,
                false,
                Modifiers::NONE,
            )]);
            // Клавиатурный фокус.
            let b = Bench::new(pack, kind);
            b.settle();
            let (_, r) = b.frame(vec![]);
            b.rig.ctx().memory_mut(|m| m.request_focus(r.id));
            b.frame(vec![Event::PointerMoved(Pos2::new(390.0, 190.0))]);
            let (out, r) = b.frame(vec![]);
            assert!(r.has_focus(), "{tag}: фокус");
            assert_inside(&format!("{tag} фокус"), &out, r.rect);
        }
    }
}

#[test]
fn widget_expansion_is_zero_in_every_pack() {
    for pack in egui_theme_kit::packs() {
        let w = egui_theme::visuals(&pack.palette).widgets;
        for s in [w.noninteractive, w.inactive, w.hovered, w.active, w.open] {
            assert_eq!(s.expansion, 0.0, "{}", pack.id);
        }
    }
}

#[test]
fn hovered_button_has_accent_inside_stroke_on_its_rect() {
    for pack in egui_theme_kit::packs() {
        let b = Bench::new(pack, Kind::Button);
        let rect = b.settle();
        b.frame(vec![Event::PointerMoved(rect.center())]);
        let (out, _) = b.frame(vec![]);
        let accent = pack.palette.accent.to_color32();
        let hit = out.rects().into_iter().any(|r| {
            r.stroke.color == accent
                && r.stroke.width == 1.0
                && r.stroke_kind == StrokeKind::Inside
                && r.rect == rect
        });
        assert!(hit, "{}: рамка hover = accent 1 px Inside по rect", pack.id);
    }
}

#[test]
fn focused_button_shows_accent_inside_stroke() {
    for pack in egui_theme_kit::packs() {
        let b = Bench::new(pack, Kind::Button);
        let rect = b.settle();
        let (_, r) = b.frame(vec![]);
        b.rig.ctx().memory_mut(|m| m.request_focus(r.id));
        b.frame(vec![Event::PointerMoved(Pos2::new(390.0, 190.0))]);
        let (out, _) = b.frame(vec![]);
        let accent = pack.palette.accent.to_color32();
        let hit = out.rects().into_iter().any(|r| {
            r.stroke.color == accent
                && r.stroke.width == 1.0
                && r.stroke_kind == StrokeKind::Inside
                && r.rect == rect
        });
        assert!(hit, "{}: фокус кнопки виден", pack.id);
    }
}
