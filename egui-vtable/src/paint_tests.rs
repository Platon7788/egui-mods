//! Тесты общих paint примитивов.
use super::*;

#[test]
fn blend_is_premultiplied_over() {
    let bg = Color32::from_gray(24);
    // Зебра на тёмном фоне заметно светлее: 24·247/255 + 8 = 31.
    assert_eq!(
        blend(bg, Color32::from_white_alpha(8)),
        Color32::from_gray(31)
    );
    // На светлом — тоже светлее, а не темнее: 230·247/255 + 8 = 231.
    assert_eq!(
        blend(Color32::from_gray(230), Color32::from_white_alpha(8)),
        Color32::from_gray(231)
    );
    // Чёрная вуаль 60/255 затемняет в 195/255.
    assert_eq!(
        blend(
            Color32::from_rgb(200, 100, 50),
            Color32::from_black_alpha(60)
        ),
        Color32::from_rgb(153, 76, 38)
    );
    // Кнопка отличается от фона.
    assert_ne!(blend(bg, Color32::from_white_alpha(28)), bg);
    // Подсветка ползунка светлеет: 170·195/255 + 60 = 190.
    assert_eq!(
        blend(Color32::from_gray(170), Color32::from_white_alpha(60)),
        Color32::from_gray(190)
    );
}

#[test]
fn blend_edge_cases() {
    let base = Color32::from_rgb(10, 20, 30);
    assert_eq!(
        blend(base, Color32::TRANSPARENT),
        base,
        "прозрачное — no-op"
    );
    let top = Color32::from_rgb(200, 100, 0);
    assert_eq!(blend(base, top), top, "непрозрачное перекрывает");
    assert_eq!(
        blend(base, Color32::from_white_alpha(8)).a(),
        255,
        "база непрозрачна → итог тоже"
    );
    // Полупрозрачная база: альфа тоже по «over».
    let half = Color32::from_black_alpha(128);
    assert_eq!(blend(half, Color32::from_white_alpha(128)).a(), 128 + 64);
}

#[test]
fn icon_size_shrinks_and_gives_up() {
    assert_eq!(cell_icon_size(20.0, 100.0), Some(14.0));
    assert_eq!(cell_icon_size(40.0, 100.0), Some(18.0), "потолок 18 px");
    assert_eq!(cell_icon_size(20.0, 9.0), Some(9.0), "ужимается по ширине");
    assert_eq!(cell_icon_size(20.0, 4.0), None, "в 4 px не рисуем");
}

#[test]
fn contrast_ink_flips_on_light_fill() {
    assert_eq!(contrast_ink(Color32::from_rgb(20, 40, 80)), Color32::WHITE);
    assert_eq!(
        contrast_ink(Color32::from_rgb(240, 230, 140)),
        Color32::from_rgb(20, 20, 20)
    );
}

#[test]
fn badge_height_clamps_to_row_h_with_padding() {
    assert_eq!(badge_height(20.0), 14.0);
    assert_eq!(
        badge_height(12.0),
        10.0,
        "row_h 12 → 10 px (2 px паддинг сверху/снизу)"
    );
    // Кламп снизу 6 px — pill остаётся видимым даже в очень тонких
    // строках; выше min(row_h - 2, 14).
    assert_eq!(badge_height(6.0), 6.0);
    assert!(badge_height(1.0) >= 6.0, "нижний кламп 6 px");
}

#[test]
fn next_sort_toggles_same_column_and_resets_on_other() {
    assert_eq!(next_sort(None, 2), (2, true));
    assert_eq!(next_sort(Some((2, true)), 2), (2, false));
    assert_eq!(next_sort(Some((2, false)), 2), (2, true));
    assert_eq!(next_sort(Some((2, false)), 0), (0, true));
}

#[test]
fn tsv_cell_sanitizes_separators() {
    let mut s = String::new();
    push_tsv_cell(&mut s, "a\tb\nc\rd");
    assert_eq!(s, "a b c d");
}

#[test]
fn truncation_preserves_canonical_unicode_and_one_visible_row() {
    let rig = egui_test_rig::Rig::new([400.0, 300.0]).warmed_up();
    rig.frame(vec![], |ui| {
        let p = ui.painter();
        let font = FontId::proportional(13.0);
        let text = "Привет, мир — длинная строка ячейки";
        let full = p.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
        let (g, t) = truncated_galley(p, text, font.clone(), Color32::WHITE, full.rect.width());
        assert!(!t);
        assert_eq!(g.text(), text);
        for w in [4.0, 30.0, 80.0, 150.0] {
            let (g, t) = truncated_galley(p, text, font.clone(), Color32::WHITE, w);
            assert!(t);
            assert_eq!(g.text(), text);
            assert_eq!(g.rows.len(), 1);
            // Многоточие может быть шире крайне узкой ячейки: painter клипирует её.
            assert!(
                g.rect.width()
                    <= w.max(
                        p.layout_no_wrap("…".into(), font.clone(), Color32::WHITE)
                            .rect
                            .width()
                    ) + 0.01
            );
        }
    });
}
#[test]
fn temporary_clip_preserves_outer_bounds_and_restores_after_nested_scopes() {
    let rig = egui_test_rig::Rig::new([240.0, 160.0]).warmed_up();
    rig.frame(vec![], |ui| {
        let outer = ui.clip_rect();
        let region = egui::Rect::from_min_max(egui::pos2(30.0, 40.0), egui::pos2(90.0, 100.0));
        with_clip_rect(ui, region, |ui| {
            assert_eq!(ui.clip_rect(), region.intersect(outer));
            with_clip_rect(ui, egui::Rect::EVERYTHING, |ui| {
                assert_eq!(ui.clip_rect(), region.intersect(outer));
            });
            assert_eq!(ui.clip_rect(), region.intersect(outer));
        });
        assert_eq!(ui.clip_rect(), outer);
    });
}

#[test]
fn temporary_clip_restores_parent_after_callback_panic_in_same_frame() {
    let rig = egui_test_rig::Rig::new([240.0, 160.0]).warmed_up();
    rig.frame(vec![], |ui| {
        let outer = ui.clip_rect();
        let region = egui::Rect::from_min_max(egui::pos2(30.0, 40.0), egui::pos2(90.0, 100.0));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_clip_rect(ui, region, |_| panic!("ошибка callback"));
        }));
        assert!(result.is_err());
        assert_eq!(ui.clip_rect(), outer);
        // Продолжение того же pass не наследует clip прерванного виджета.
        ui.label("после recovery");
    });
}
