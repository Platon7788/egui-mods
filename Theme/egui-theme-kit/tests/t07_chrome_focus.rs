//! Кнопки заголовка безрамочного окна: клавиатурный фокус виден — рамка
//! акцента 1 px `Inside` ровно по кнопке.
#![cfg(all(feature = "chrome", feature = "packs"))]

use egui::epaint::StrokeKind;
use egui_test_rig::Rig;
use egui_theme_kit::chrome::{TitleBar, title_bar};

#[test]
fn focused_title_button_has_accent_inside_ring_on_its_rect() {
    for pack in egui_theme_kit::packs() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let spec = TitleBar::new("Application");
        let close = egui::Id::new("chrome_close");
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                let _ = title_bar(ui, &pack.palette, &spec);
            });
        }
        rig.ctx().memory_mut(|m| m.request_focus(close));
        let out = rig.frame(vec![], |ui| {
            let _ = title_bar(ui, &pack.palette, &spec);
        });
        assert!(rig.ctx().memory(|m| m.has_focus(close)));
        let btn = rig.ctx().read_response(close).expect("кнопка").rect;
        let accent = pack.palette.accent.to_color32();
        let ring = out
            .rects()
            .into_iter()
            .find(|r| r.stroke.color == accent && r.stroke.width == 1.0)
            .unwrap_or_else(|| panic!("{}: кольцо фокуса", pack.id));
        assert_eq!(ring.stroke_kind, StrokeKind::Inside, "{}", pack.id);
        assert_eq!(ring.rect, btn, "{}: ровно по кнопке", pack.id);
    }
}
