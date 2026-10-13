#![cfg(feature = "canvas")]

use egui::{Rect, pos2, vec2};
use egui_test_rig::Rig;
use egui_theme_kit::Canvas;

// Валидный 2×2 RGBA fixture декодера egui-theme.
const PNG_2X2: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72, 0xB6, 0x0D,
    0x24, 0x00, 0x00, 0x00, 0x13, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x0C, 0x81, 0x34, 0x88, 0x60, 0x00, 0x00, 0x3F, 0xD2, 0x05, 0xFB, 0x7F, 0xE6, 0x6A, 0x2B,
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn canvas(rig: &Rig) -> Canvas {
    let mut canvas = None;
    rig.frame(vec![], |ui| {
        canvas = Some(Canvas::load(ui.ctx(), "canvas-oracle", PNG_2X2).expect("валидный PNG"));
    });
    canvas.expect("frame executed")
}

#[test]
fn t02_canvas_rejects_nonfinite_mesh_geometry() {
    let rig = Rig::new([400.0, 300.0]).warmed_up();
    let canvas = canvas(&rig);
    let ordinary = Rect::from_min_size(pos2(20.0, 20.0), vec2(80.0, 40.0));
    let out = rig.frame(vec![], |ui| canvas.paint(ui.painter(), ordinary));
    assert!(out.flat().iter().any(
        |shape| matches!(shape, egui::Shape::Mesh(mesh) if mesh.texture_id == canvas.texture().id())
    ));
    for rect in [
        Rect::from_min_max(pos2(0.0, 0.0), pos2(f32::INFINITY, 40.0)),
        Rect::from_min_max(pos2(f32::NEG_INFINITY, 0.0), pos2(40.0, 40.0)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(f32::NAN, 40.0)),
        Rect::from_min_max(pos2(-f32::MAX, 0.0), pos2(f32::MAX, 40.0)),
    ] {
        let out = rig.frame(vec![], |ui| canvas.paint(ui.painter(), rect));
        for shape in out.flat() {
            if let egui::Shape::Mesh(mesh) = shape
                && mesh.texture_id == canvas.texture().id()
            {
                assert!(
                    mesh.vertices
                        .iter()
                        .all(|v| v.pos.is_finite() && v.uv.is_finite()),
                    "rect={rect:?}"
                );
                assert!(
                    mesh.vertices.is_empty(),
                    "invalid geometry must not publish an image"
                );
            }
        }
        let uv = canvas.uv_at_scale(rect, 1.0);
        assert!(
            uv.is_finite(),
            "public uv fallback: rect={rect:?}, uv={uv:?}"
        );
    }
    for scale in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        0.0,
        f32::MAX,
    ] {
        let uv = canvas.uv_at_scale(ordinary, scale);
        assert!(
            uv.is_finite() && !uv.is_positive(),
            "scale={scale}, uv={uv:?}"
        );
    }
}

#[test]
fn t02_canvas_tiling_uses_one_physical_pixel_per_texel() {
    for ppp in [1.0, 2.0] {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        rig.ctx().set_pixels_per_point(ppp);
        let canvas = canvas(&rig);
        let rect = Rect::from_min_size(pos2(20.0, 20.0), vec2(80.0, 40.0));
        let out = rig.frame(vec![], |ui| {
            assert!((ui.pixels_per_point() - ppp).abs() < 0.001);
            canvas.paint(ui.painter(), rect);
        });
        let mesh = out
            .flat()
            .into_iter()
            .find_map(|shape| match shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == canvas.texture().id() => Some(mesh),
                _ => None,
            })
            .expect("actual canvas image");
        let pos = mesh.vertices.iter().fold(Rect::NOTHING, |r, v| {
            r.union(Rect::from_min_max(v.pos, v.pos))
        });
        let uv = mesh.vertices.iter().fold(Rect::NOTHING, |r, v| {
            r.union(Rect::from_min_max(v.uv, v.uv))
        });
        let pixels_per_texel = vec2(
            pos.width() * ppp / (uv.width() * 2.0),
            pos.height() * ppp / (uv.height() * 2.0),
        );
        assert!(
            (pixels_per_texel.x - 1.0).abs() < 0.001 && (pixels_per_texel.y - 1.0).abs() < 0.001,
            "PPP={ppp}, ratio={pixels_per_texel:?}"
        );
    }
}

#[test]
fn t02_canvas_oversized_upload_returns_error_without_panic_or_allocation() {
    let rig = Rig::new([400.0, 300.0]).warmed_up();
    let before = rig.ctx().tex_manager().read().num_allocated();
    let mut rejected = false;
    let mut panicked = false;
    rig.frame(vec![], |ui| {
        // Меняем реальное backend-ограничение InputState, которое читает
        // Context::load_texture, не подменяя Canvas/decode callback.
        let original_max_side = ui.input(|i| i.max_texture_side);
        ui.input_mut(|i| i.max_texture_side = 1);
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Canvas::load(ui.ctx(), "too-large", PNG_2X2)
        })) {
            Ok(result) => rejected = result.is_err(),
            Err(_) => panicked = true,
        }
        // Ограничение относится только к проверяемому upload. Не оставляем
        // его шрифтовому атласу в end_pass/следующем кадре общего Rig.
        ui.input_mut(|i| i.max_texture_side = original_max_side);
    });
    assert!(!panicked, "valid oversized PNG must return Err, not panic");
    assert!(rejected);
    assert_eq!(rig.ctx().tex_manager().read().num_allocated(), before);
    let mut fits = false;
    rig.frame(vec![], |ui| {
        let original_max_side = ui.input(|i| i.max_texture_side);
        ui.input_mut(|i| i.max_texture_side = 2);
        fits = Canvas::load(ui.ctx(), "fits", PNG_2X2).is_ok();
        ui.input_mut(|i| i.max_texture_side = original_max_side);
    });
    assert!(fits);
}
