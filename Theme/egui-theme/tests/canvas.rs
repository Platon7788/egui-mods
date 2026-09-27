//! Холсты всех паков по одним правилам: декодируются, непрозрачны и в
//! среднем совпадают с `ground` — издали холст читается как плоская панель,
//! и контраст текста на нём тот же, что на `ground`.
//!
//! Интеграционный тест по той же причине, что и `contrast.rs`: паки
//! зависят от `egui-theme`.

#![cfg(feature = "canvas")]

use egui_theme::ThemePack;
use egui_theme::canvas::decode_png;

fn packs() -> [&'static ThemePack; 4] {
    [
        &egui_theme_night_rider::PACK,
        &egui_theme_dark_outlet::PACK,
        &egui_theme_slate_rider::PACK,
        &egui_theme_day_rider::PACK,
    ]
}

#[test]
fn every_pack_ships_a_canvas_that_averages_to_ground() {
    for pack in packs() {
        let png = pack
            .canvas_png
            .unwrap_or_else(|| panic!("{}: нет холста", pack.id));
        let img = decode_png(png).unwrap_or_else(|e| panic!("{}: {e}", pack.id));
        let [w, h] = img.size;
        assert!(w >= 4 && h >= 4, "{}: {w}×{h}", pack.id);
        let mut sum = [0u64; 3];
        for px in &img.pixels {
            assert_eq!(px.a(), 255, "{}: холст непрозрачный", pack.id);
            sum[0] += u64::from(px.r());
            sum[1] += u64::from(px.g());
            sum[2] += u64::from(px.b());
        }
        let n = img.pixels.len() as u64;
        let g = pack.palette.ground;
        for (i, want) in [g.0, g.1, g.2].into_iter().enumerate() {
            let mean = (sum[i] / n) as i32;
            assert!(
                (mean - i32::from(want)).abs() <= 4,
                "{}: канал {i}: среднее {mean} против ground {want}",
                pack.id
            );
        }
    }
}
