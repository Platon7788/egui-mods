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

// ─── Пилюли кнопки и badge: шрифт и состояния ─────────────────────────

use egui::{Event, Pos2, Rect, Shape};
use egui_test_rig::{FrameOutput, Rig};

const PILL_ID: &str = "pill";

#[test]
fn tall_button_and_action_link_use_the_visible_hit_target() {
    for kind in [CellKind::Button, CellKind::ActionLink] {
        let rig = Rig::new([300.0, 120.0]).warmed_up();
        let theme = TableTheme {
            button_height: Some(28.0),
            ..TableTheme::default()
        };
        let cell = Rect::from_min_size(Pos2::new(10.0, 10.0), egui::vec2(120.0, 40.0));
        // Точка внутри новой кнопки, но выше прежней области высотой 14 px.
        let point = Pos2::new(34.0, 20.0);
        let mut clicked = false;
        for events in [
            vec![],
            vec![Event::PointerMoved(point)],
            egui_test_rig::ev::press(point, egui::Modifiers::NONE),
            egui_test_rig::ev::release(point, egui::Modifiers::NONE),
        ] {
            let out = rig.frame(events, |ui| {
                let painter = ui.painter().clone();
                let hit = draw_cell_with_tooltip(
                    ui,
                    &painter,
                    Id::unique("tall-action"),
                    kind,
                    "Change",
                    None,
                    cell.left() + CELL_PAD_X,
                    cell.right() - CELL_PAD_X,
                    cell,
                    40.0,
                    Align::Left,
                    &theme.font_ui,
                    theme.fg,
                    &theme,
                    false,
                    true,
                    &crate::AccessLabels::EN,
                );
                clicked |= hit.clicked;
            });
            if kind == CellKind::Button {
                assert!(
                    pill_rects(&out)
                        .iter()
                        .any(|r| (r.rect.height() - 28.0).abs() < 0.01)
                );
            }
        }
        assert!(clicked, "{kind:?}: верхняя часть кнопки должна нажиматься");
        let idle = rig.frame(vec![Event::PointerGone], |ui| {
            let painter = ui.painter().clone();
            draw_cell_with_tooltip(
                ui,
                &painter,
                Id::unique("idle-action"),
                kind,
                "Change",
                None,
                cell.left() + CELL_PAD_X,
                cell.right() - CELL_PAD_X,
                cell,
                40.0,
                Align::Left,
                &theme.font_ui,
                theme.fg,
                &theme,
                false,
                true,
                &crate::AccessLabels::EN,
            );
        });
        if kind == CellKind::ActionLink {
            assert!(
                pill_rects(&idle).is_empty(),
                "текстовое действие не имеет фоновой пилюли"
            );
        }
    }
}

/// Один кадр: ячейка `kind` с подписью `label` в строке `row_h`.
fn pill_frame(
    rig: &Rig,
    kind: CellKind,
    label: &str,
    row_h: f32,
    cell_w: f32,
    events: Vec<Event>,
    focus: bool,
) -> (FrameOutput, Rect) {
    let theme = TableTheme::default();
    let cell = Rect::from_min_size(Pos2::new(10.0, 10.0), egui::vec2(cell_w, row_h));
    let mut pill = Rect::NOTHING;
    let out = rig.frame(events, |ui| {
        let id = Id::unique(PILL_ID);
        if focus {
            ui.memory_mut(|m| m.request_focus(id.with("btn")));
        }
        let painter = ui.painter().clone();
        let x0 = cell.left() + CELL_PAD_X;
        let x1 = cell.right() - CELL_PAD_X;
        pill = match kind {
            CellKind::Button => button_rect(
                &painter,
                label,
                x0,
                x1,
                cell.center().y,
                control_height(row_h),
                Align::Left,
                &theme.font_ui,
            ),
            _ => Rect::from_min_size(
                Pos2::new(x0, cell.center().y - badge_height(row_h) * 0.5),
                egui::vec2(x1 - x0, badge_height(row_h)),
            ),
        };
        draw_cell_with_tooltip(
            ui,
            &painter,
            id,
            kind,
            label,
            None,
            x0,
            x1,
            cell,
            row_h,
            Align::Left,
            &theme.font_ui,
            theme.fg,
            &theme,
            false,
            true,
            &crate::AccessLabels::EN,
        );
    });
    (out, pill)
}

fn ink_rect(hit: &egui_test_rig::TextHit) -> Rect {
    hit.galley.mesh_bounds.translate(hit.pos.to_vec2())
}

fn pill_rects(out: &FrameOutput) -> Vec<egui::epaint::RectShape> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Rect(r) => Some(r),
            _ => None,
        })
        .collect()
}

#[test]
fn button_and_badge_labels_fit_vertically_inside_the_pill() {
    let badge = CellKind::Badge {
        fg: Color32::WHITE,
        bg: Color32::from_rgb(40, 90, 160),
        corner_radius: None,
    };
    for row_h in [18.0, 20.0, 22.0, 24.0] {
        for (kind, label) in [
            (CellKind::Button, "Open"),
            (CellKind::Button, "Typgy"),
            (badge, "INFO"),
            (badge, "Query"),
        ] {
            let rig = Rig::new([300.0, 100.0]).warmed_up();
            let (out, _) = pill_frame(&rig, kind, label, row_h, 120.0, vec![], false);
            let pill = pill_rects(&out)
                .into_iter()
                .map(|r| r.rect)
                .reduce(|a, b| a.union(b))
                .expect("pill drawn");
            let hit = out.find_text(label).expect("label drawn");
            let ink = ink_rect(&hit);
            assert!(
                ink.top() >= pill.top() + 1.0 - 0.01 && ink.bottom() <= pill.bottom() - 1.0 + 0.01,
                "row_h {row_h} {label}: ink {ink:?} вне pill {pill:?}"
            );
        }
    }
}

#[test]
fn button_label_is_smaller_than_the_cell_font() {
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let (out, _) = pill_frame(&rig, CellKind::Button, "Open", 22.0, 120.0, vec![], false);
    let hit = out.find_text("Open").unwrap();
    let size = hit.galley.job.sections[0].format.font_id.size;
    assert!(
        size <= 12.0,
        "подпись кнопки {size} pt при шрифте ячейки 13"
    );
}

#[test]
fn long_button_label_still_elides_with_the_smaller_font() {
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let label = "Очень длинная подпись кнопки";
    let (out, pill) = pill_frame(&rig, CellKind::Button, label, 22.0, 90.0, vec![], false);
    let hit = out.find_text(label).expect("label drawn");
    assert!(hit.galley.elided);
    assert!(ink_rect(&hit).width() <= pill.width());
}

#[test]
fn button_states_never_fill_with_accent_and_stay_inside_the_pill() {
    let theme = TableTheme::default();
    let row_h = 22.0;
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let idle = pill_frame(&rig, CellKind::Button, "Open", row_h, 120.0, vec![], false);
    let centre = idle.1.center();
    let idle_fill = pill_rects(&idle.0)[0].fill;
    assert_ne!(
        idle.0.find_text("Open").unwrap().color,
        theme.accent,
        "в покое подпись не акцентная"
    );

    let states: [(&str, Vec<Vec<Event>>, bool); 3] = [
        (
            "hover",
            vec![vec![Event::PointerMoved(centre)], vec![]],
            false,
        ),
        (
            "pressed",
            vec![
                vec![Event::PointerMoved(centre)],
                vec![],
                egui_test_rig::ev::press(centre, egui::Modifiers::NONE),
            ],
            false,
        ),
        ("focus", vec![vec![]], true),
    ];
    for (name, steps, focus) in states {
        let rig = Rig::new([300.0, 100.0]).warmed_up();
        let mut last = None;
        for events in steps {
            last = Some(pill_frame(
                &rig,
                CellKind::Button,
                "Open",
                row_h,
                120.0,
                events,
                focus,
            ));
        }
        let (out, pill) = last.unwrap();
        let rects = pill_rects(&out);
        assert!(!rects.is_empty(), "{name}");
        for r in &rects {
            assert!(
                pill.expand(0.01).contains_rect(r.rect),
                "{name}: {:?} выходит за {pill:?}",
                r.rect
            );
            assert_ne!(r.fill, theme.accent, "{name}: заливка акцентом");
        }
        let text = out.find_text("Open").unwrap();
        match name {
            "hover" => {
                assert_eq!(text.color, theme.accent, "подпись акцентом");
                assert!(rects[0].fill.r() > idle_fill.r(), "hover чуть светлее");
                assert!(
                    rects
                        .iter()
                        .any(|r| r.stroke.color == theme.accent.gamma_multiply(0.6)),
                    "обводка акцент ~60%"
                );
            }
            "pressed" => {
                assert_eq!(text.color, theme.accent);
                assert!(rects[0].fill.r() < idle_fill.r(), "pressed темнее покоя");
            }
            _ => assert!(
                rects.iter().any(|r| r.stroke.width == 1.0
                    && r.stroke.color == theme.accent
                    && r.stroke_kind == StrokeKind::Inside),
                "фокус: 1 px Inside акцент"
            ),
        }
    }
}

#[test]
fn idle_outline_is_visible_and_hover_label_is_readable() {
    use egui_mods_core::color::contrast_ratio;
    let theme = TableTheme::default();
    let fill = blend(theme.bg, Color32::from_white_alpha(28));
    assert!(contrast_ratio(idle_outline(&theme), theme.bg) >= 3.0);
    assert!(
        contrast_ratio(idle_outline(&theme), fill) > contrast_ratio(fill, theme.bg),
        "контур заметнее заливки"
    );
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let (out, _) = pill_frame(&rig, CellKind::Button, "Open", 22.0, 120.0, vec![], false);
    let outline = pill_rects(&out).last().unwrap().stroke.color;
    assert_eq!(outline, idle_outline(&theme));
    // Светлый акцент (SlateRider-подобный) на hover-заливке — сдвиг до 4.5:1.
    let hover_fill = blend(theme.bg, Color32::from_white_alpha(40));
    for accent in [
        theme.accent,
        Color32::from_rgb(0x5B, 0x9B, 0xD5),
        Color32::from_rgb(40, 60, 120),
    ] {
        let t = readable_accent(accent, hover_fill);
        assert!(contrast_ratio(t, hover_fill) >= 4.5, "{accent:?} -> {t:?}");
    }
    assert_eq!(readable_accent(theme.accent, hover_fill), theme.accent);
    // Светлая тема: подпись темнеет, а не белеет.
    let light = Color32::from_gray(235);
    let t = readable_accent(Color32::from_rgb(0x5B, 0x9B, 0xD5), light);
    assert!(contrast_ratio(t, light) >= 4.5);
}

#[test]
fn checkbox_focus_ring_is_inside_and_mark_colour_is_configurable() {
    let theme = TableTheme {
        check_mark: Some(Color32::from_rgb(1, 2, 3)),
        ..TableTheme::default()
    };
    let row_h = 22.0;
    for focus in [false, true] {
        let rig = Rig::new([300.0, 100.0]).warmed_up();
        let cell = Rect::from_min_size(Pos2::new(10.0, 10.0), egui::vec2(60.0, row_h));
        let mut boxr = Rect::NOTHING;
        let out = rig.frame(vec![], |ui| {
            let id = Id::unique("chk-focus");
            if focus {
                ui.memory_mut(|m| m.request_focus(id.with("chk")));
            }
            let painter = ui.painter().clone();
            let size = control_height(row_h);
            let c = checkbox_center(
                cell.left(),
                cell.right(),
                cell.center().y,
                size,
                Align::Left,
            );
            boxr = Rect::from_center_size(c, egui::vec2(size, size));
            draw_cell_with_tooltip(
                ui,
                &painter,
                id,
                CellKind::Checkbox(true),
                "",
                None,
                cell.left() + CELL_PAD_X,
                cell.right() - CELL_PAD_X,
                cell,
                row_h,
                Align::Left,
                &theme.font_ui,
                theme.fg,
                &theme,
                false,
                true,
                &crate::AccessLabels::EN,
            );
        });
        let rects = pill_rects(&out);
        for r in &rects {
            assert!(boxr.expand(0.01).contains_rect(r.rect), "{:?}", r.rect);
        }
        // Отмеченный бокс залит акцентом: кольцо — цветом галочки, иначе
        // акцент на акценте не виден (ревью M3).
        let ring_color = checkbox_focus_color(true, &theme);
        assert_ne!(ring_color, theme.accent);
        let ring = rects.iter().any(|r| {
            r.stroke.width == 1.0
                && r.stroke.color == ring_color
                && r.stroke_kind == StrokeKind::Inside
                && r.rect == boxr
        });
        assert_eq!(ring, focus, "focus={focus}");
        if !focus {
            assert!(
                rects.iter().all(|r| r.stroke.color != ring_color),
                "без фокуса ни одна рамка не совпадает с кольцом фокуса"
            );
        }
        let mark = out.flat().into_iter().any(|s| match s {
            Shape::LineSegment { stroke, .. } => stroke.color == Color32::from_rgb(1, 2, 3),
            _ => false,
        });
        assert!(mark, "галочка цветом check_mark");
    }
}

#[test]
fn icon_glyph_text_and_badge_labels_are_elided_to_the_cell() {
    // B9: подпись badge и глиф Icon не должны вылезать за ячейку.
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let badge = CellKind::Badge {
        fg: Color32::WHITE,
        bg: Color32::from_rgb(40, 90, 160),
        corner_radius: None,
    };
    for (kind, label) in [
        (CellKind::Icon, "ICONICONICONICON"),
        (badge, "A very long badge label"),
    ] {
        let (out, _) = pill_frame(&rig, kind, label, 22.0, 60.0, vec![], false);
        let hit = out.find_text(label).expect("label drawn");
        assert!(hit.galley.elided, "{label}");
        assert!(hit.galley.rect.width() <= 60.0 - 2.0 * CELL_PAD_X + 0.5);
    }
}
