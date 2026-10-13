//! Поле фильтра: счёт «N из M» только при фильтре/скрытых строках, очистка.
use egui::{Modifiers, Rect, Response};
use egui_mods_core::filter_bar::{FilterBarLabels, FilterBarOptions, filter_bar};
use egui_test_rig::{Rig, ev};

fn frame(
    rig: &Rig,
    text: &mut String,
    shown: usize,
    total: usize,
    labels: FilterBarLabels,
    events: Vec<egui::Event>,
) -> (egui_test_rig::FrameOutput, Rect, Response) {
    let mut outer = Rect::NOTHING;
    let mut resp = None;
    let out = rig.frame(events, |ui| {
        let r = filter_bar(
            ui,
            text,
            FilterBarOptions {
                hint: "Поиск",
                shown,
                total,
                labels,
                ..FilterBarOptions::default()
            },
        );
        outer = ui.min_rect();
        resp = Some(r);
    });
    (out, outer, resp.unwrap())
}

#[test]
fn count_appears_only_with_filter_or_hidden_rows() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = String::new();
    let (out, _, _) = frame(&rig, &mut text, 5, 5, FilterBarLabels::RU, vec![]);
    assert!(!out.has_text("5 из 5"), "счёта нет: фильтра и скрытых нет");
    assert!(out.has_text("Поиск"), "подсказка в пустом поле");
    let (out, _, _) = frame(&rig, &mut text, 3, 5, FilterBarLabels::RU, vec![]);
    assert!(out.has_text("3 из 5"), "строки скрыты внешним фильтром");
    let mut text = "ab".to_owned();
    let (out, _, _) = frame(&rig, &mut text, 5, 5, FilterBarLabels::EN, vec![]);
    assert!(out.has_text("5 of 5"), "фильтр задан, подписи en");
}

#[test]
fn count_mode_always_and_never_override_the_default() {
    use egui_mods_core::filter_bar::FilterCount;
    let rig = Rig::new([400., 100.]).warmed_up();
    let show = |count: FilterCount, text: &str, shown: usize| {
        let mut text = text.to_owned();
        rig.frame(vec![], |ui| {
            let o = FilterBarOptions {
                count,
                ..FilterBarOptions::new("Поиск", shown, 5)
            };
            filter_bar(ui, &mut text, o);
        })
    };
    assert!(show(FilterCount::Always, "", 5).has_text("5 из 5"));
    assert!(!show(FilterCount::WhenFiltered, "", 5).has_text("5 из 5"));
    assert!(!show(FilterCount::Never, "ab", 3).has_text("3 из 5"));
    assert!(show(FilterCount::Always, "ab", 3).has_text("3 из 5"));
}

#[test]
fn focused_field_frame_uses_accent_stroke_inside() {
    use egui::epaint::StrokeKind;
    const MARK: egui::Color32 = egui::Color32::from_rgb(9, 200, 7);
    let rig = Rig::new([400., 100.]).warmed_up();
    rig.ctx().all_styles_mut(|s| {
        s.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, MARK);
    });
    let mut text = String::new();
    let (_, _, resp) = frame(&rig, &mut text, 5, 5, FilterBarLabels::RU, vec![]);
    rig.ctx().memory_mut(|m| m.request_focus(resp.id));
    frame(&rig, &mut text, 5, 5, FilterBarLabels::RU, vec![]);
    let (out, outer, resp) = frame(&rig, &mut text, 5, 5, FilterBarLabels::RU, vec![]);
    assert!(resp.has_focus());
    let ring: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == MARK)
        .collect();
    assert!(!ring.is_empty(), "рамка фокуса — акцентная обводка темы");
    for r in ring {
        assert_eq!(r.stroke_kind, StrokeKind::Inside);
        assert!(
            outer.expand(0.01).contains_rect(r.rect),
            "{r:?} вне {outer:?}"
        );
    }
}

#[test]
fn clear_button_empties_text_and_reports_change() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = "abc".to_owned();
    let (_, outer, _) = frame(&rig, &mut text, 1, 5, FilterBarLabels::RU, vec![]);
    let h = outer.height();
    let click = egui::pos2(outer.right() - h * 0.5, outer.top() + h * 0.5);
    let (_, _, resp) = frame(
        &rig,
        &mut text,
        1,
        5,
        FilterBarLabels::RU,
        ev::click(click, Modifiers::NONE),
    );
    assert!(text.is_empty());
    assert!(resp.changed());
}

#[test]
fn typing_edits_the_text() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = String::new();
    let (_, outer, _) = frame(&rig, &mut text, 0, 0, FilterBarLabels::RU, vec![]);
    let click = egui::pos2(outer.left() + 60.0, outer.center().y);
    frame(
        &rig,
        &mut text,
        0,
        0,
        FilterBarLabels::RU,
        ev::click(click, Modifiers::NONE),
    );
    let (_, _, resp) = frame(&rig, &mut text, 0, 0, FilterBarLabels::RU, ev::text("xyz"));
    assert_eq!(text, "xyz");
    assert!(resp.changed());
}

#[test]
fn horizontal_layout_next_widget_starts_after_full_bar() {
    let rig = Rig::new([600., 100.]).warmed_up();
    let mut text = String::new();
    let (mut x0, mut next) = (0.0, Rect::NOTHING);
    rig.frame(vec![], |ui| {
        ui.horizontal(|ui| {
            x0 = ui.cursor().min.x;
            let opts = FilterBarOptions {
                width: Some(200.0),
                ..FilterBarOptions::new("Поиск", 0, 0)
            };
            filter_bar(ui, &mut text, opts);
            next = ui.label("после").rect;
        });
    });
    // Правее всего прямоугольника поля (200 пт), а не конца TextEdit.
    assert!(next.left() >= x0 + 200.0 - 0.5, "{next:?} {x0}");
}

#[test]
fn two_bars_have_independent_clear_buttons() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let (mut a, mut b) = ("x".to_owned(), "y".to_owned());
    let geom = std::cell::Cell::new((0.0_f32, 0.0_f32, 0.0_f32));
    let run = |ev: Vec<egui::Event>, a: &mut String, b: &mut String| {
        rig.frame(ev, |ui| {
            let x0 = ui.cursor().min.x;
            let h = ui.spacing().interact_size.y;
            let o = |hint| FilterBarOptions {
                width: Some(200.0),
                ..FilterBarOptions::new(hint, 1, 2)
            };
            filter_bar(ui, a, o("a"));
            let y2 = ui.cursor().min.y + h * 0.5;
            geom.set((x0, y2, h));
            filter_bar(ui, b, o("b"));
        });
    };
    run(vec![], &mut a, &mut b);
    let (x0, y2, h) = geom.get();
    let click = egui::pos2(x0 + 200.0 - h * 0.5, y2);
    run(ev::click(click, Modifiers::NONE), &mut a, &mut b);
    assert_eq!(a, "x", "первое поле не тронуто");
    assert!(b.is_empty(), "очищено второе поле");
}

#[test]
fn escape_clears_then_drops_focus() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = "abc".to_owned();
    let (_, outer, _) = frame(&rig, &mut text, 1, 5, FilterBarLabels::RU, vec![]);
    let click = egui::pos2(outer.left() + 40.0, outer.center().y);
    frame(
        &rig,
        &mut text,
        1,
        5,
        FilterBarLabels::RU,
        ev::click(click, Modifiers::NONE),
    );
    let (_, _, r) = frame(&rig, &mut text, 1, 5, FilterBarLabels::RU, vec![]);
    assert!(r.has_focus());
    let (_, _, r) = frame(
        &rig,
        &mut text,
        1,
        5,
        FilterBarLabels::RU,
        ev::key(egui::Key::Escape, Modifiers::NONE),
    );
    assert!(text.is_empty() && r.changed());
    assert!(r.has_focus(), "первый Esc только очищает");
    let (_, _, r) = frame(
        &rig,
        &mut text,
        1,
        5,
        FilterBarLabels::RU,
        ev::key(egui::Key::Escape, Modifiers::NONE),
    );
    assert!(!r.has_focus(), "Esc в пустом поле снимает фокус");
}

#[test]
fn narrow_bar_hides_count_and_edit_stays_left_of_clear() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = "abc".to_owned();
    let mut res = None;
    let mut x0 = 0.0;
    let out = rig.frame(vec![], |ui| {
        x0 = ui.cursor().min.x;
        res = Some(filter_bar(
            ui,
            &mut text,
            FilterBarOptions {
                width: Some(10.0),
                ..FilterBarOptions::new("п", 1, 123456)
            },
        ));
    });
    let r = res.unwrap();
    assert!(!out.has_text("1 из 123456"), "счёт скрыт на узкой ширине");
    let h = r.rect.height();
    assert!(r.rect.right() <= x0 + h * 2.0 + 0.5, "{:?}", r.rect);
}

#[test]
fn clear_cross_is_painted_above_the_background() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = "abc".to_owned();
    let mut bg = egui::Color32::TRANSPARENT;
    let mut rect = Rect::NOTHING;
    let out = rig.frame(vec![], |ui| {
        bg = ui.visuals().extreme_bg_color;
        filter_bar(ui, &mut text, FilterBarOptions::new("п", 1, 5));
        rect = ui.min_rect();
    });
    let shapes = out.flat();
    let bg_idx = shapes
        .iter()
        .position(|s| matches!(s, egui::Shape::Rect(r) if r.fill == bg && r.rect == rect))
        .expect("подложка поля");
    // Крестик — два отрезка внутри правой клетки `h × h`; рисуются после подложки.
    let h = rect.height();
    let cell = Rect::from_min_max(
        egui::pos2(rect.right() - h, rect.top()),
        rect.right_bottom(),
    );
    let cross: Vec<usize> = shapes
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            matches!(s, egui::Shape::LineSegment { points, .. }
                if points.iter().all(|p| cell.contains(*p)))
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(cross.len(), 2, "два отрезка крестика");
    assert!(
        cross.iter().all(|&i| i > bg_idx),
        "крестик закрыт подложкой"
    );
}

/// Центр по вертикали текста в кадре: текст поля и подсказка — `Shape::Text`.
fn text_center_y(shapes: &[egui::Shape], needle: &str) -> f32 {
    shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos.y + t.galley.rect.center().y)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("нет текста {needle:?}"))
}

#[test]
fn text_and_hint_are_centered_in_a_tall_bar() {
    // Высота поля больше естественной (у E-NxT `interact_size.y = 22`):
    // текст и подсказка по центру, как счёт и крестик, а не прижаты к верху.
    let rig = Rig::new([400., 100.]).warmed_up();
    for value in ["abc", ""] {
        let mut text = value.to_owned();
        let mut rect = Rect::NOTHING;
        let out = rig.frame(vec![], |ui| {
            ui.spacing_mut().interact_size.y = 32.0;
            filter_bar(ui, &mut text, FilterBarOptions::new("Поиск", 1, 5));
            rect = ui.min_rect();
        });
        let shapes = out.flat();
        let needle = if value.is_empty() {
            "Поиск"
        } else {
            value
        };
        let y = text_center_y(&shapes, needle);
        assert!(
            (y - rect.center().y).abs() <= 1.0,
            "{needle:?}: центр текста {y}, центр поля {}",
            rect.center().y
        );
    }
}

#[test]
fn char_limit_cuts_typing_and_paste_at_a_char_boundary() {
    let rig = Rig::new([400., 100.]).warmed_up();
    let mut text = String::new();
    let show = |text: &mut String, events: Vec<egui::Event>| {
        let mut outer = Rect::NOTHING;
        rig.frame(events, |ui| {
            let o = FilterBarOptions {
                char_limit: Some(4),
                ..FilterBarOptions::new("п", 0, 0)
            };
            filter_bar(ui, text, o);
            outer = ui.min_rect();
        });
        outer
    };
    let outer = show(&mut text, vec![]);
    let click = egui::pos2(outer.left() + 60.0, outer.center().y);
    show(&mut text, ev::click(click, Modifiers::NONE));
    show(&mut text, ev::text("аб"));
    show(&mut text, vec![egui::Event::Paste("вгдеж".into())]);
    assert_eq!(text, "абвг");
}
