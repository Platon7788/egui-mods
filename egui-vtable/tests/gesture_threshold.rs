//! Primary resize общий для таблицы и дерева: порог и порядок release.
use egui::{Event, Id, Modifiers, PointerButton, Pos2, Rect};
use egui_test_rig::Rig;
use egui_vtable::{ColumnDef, TableTheme};

fn release(pos: Pos2, button: PointerButton) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed: false,
        modifiers: Modifiers::NONE,
    }
}
fn exercise(start_drag: bool, primary_first: bool) {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let theme = TableTheme::default();
    let cols = [
        ColumnDef::new("A").fixed(100.0),
        ColumnDef::new("B").fixed(200.0),
    ];
    let mut width = 100.0;
    let mut hidden = Vec::new();
    let mut frame = |events| {
        let mut resized = None;
        rig.frame(events, |ui| {
            let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 20.0));
            let painter = ui.painter_at(rect);
            resized = egui_vtable::paint::draw_header_rounded(
                ui,
                Id::unique("threshold"),
                &painter,
                rect,
                &[0, 1],
                &[width, 200.0],
                &[0.0, width, width + 200.0],
                &cols,
                true,
                "columns",
                &theme,
                None,
                &mut hidden,
                rect,
                0.0,
            )
            .resized;
            if let Some((_, new_width)) = resized {
                width = new_width;
            }
        });
        (width, resized)
    };
    let press = Pos2::new(100.0, 10.0);
    frame(vec![]);
    frame(vec![
        Event::PointerMoved(press),
        Event::PointerButton {
            pos: press,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]);
    let moved = Pos2::new(if start_drag { 110.0 } else { 102.0 }, 10.0);
    let (before, resized) = frame(vec![Event::PointerMoved(moved)]);
    if start_drag {
        assert_eq!(before, 110.0);
        assert!(resized.is_some());
    } else {
        assert_eq!(before, 100.0);
        assert!(resized.is_none());
    }
    let end = Pos2::new(if start_drag { 130.0 } else { 102.0 }, 10.0);
    let primary = release(end, PointerButton::Primary);
    let secondary = release(end, PointerButton::Secondary);
    let buttons = if primary_first {
        vec![primary, secondary]
    } else {
        vec![secondary, primary]
    };
    let mut events = vec![Event::PointerMoved(end)];
    events.extend(buttons);
    events.push(Event::PointerMoved(Pos2::new(180.0, 10.0)));
    let (actual, resized) = frame(events);
    let expected = if start_drag && primary_first {
        130.0
    } else {
        before
    };
    assert_eq!(actual, expected);
    assert_eq!(resized.is_some(), start_drag && primary_first);
    let (idle, resized) = frame(vec![]);
    assert_eq!(idle, expected);
    assert!(resized.is_none());
}
#[test]
fn subthreshold_release_never_resizes() {
    exercise(false, true);
    exercise(false, false);
}
#[test]
fn primary_first_release_applies_last_motion_once() {
    exercise(true, true);
}
#[test]
fn secondary_first_release_cancels_last_motion() {
    exercise(true, false);
}

/// Esc заканчивает ресайз: движение после него и отпускание ширину не меняют.
#[test]
fn escape_ends_the_resize_without_a_jump_on_release() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let theme = TableTheme::default();
    let cols = [
        ColumnDef::new("A").fixed(100.0),
        ColumnDef::new("B").fixed(200.0),
    ];
    let mut width = 100.0;
    let mut hidden = Vec::new();
    let press = Pos2::new(100.0, 10.0);
    let at = |x| Event::PointerMoved(Pos2::new(x, 10.0));
    let mut frame = |events| {
        rig.frame(events, |ui| {
            let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(390.0, 20.0));
            let painter = ui.painter_at(rect);
            let out = egui_vtable::paint::draw_header_rounded(
                ui,
                Id::unique("escape"),
                &painter,
                rect,
                &[0, 1],
                &[width, 200.0],
                &[0.0, width, width + 200.0],
                &cols,
                true,
                "columns",
                &theme,
                None,
                &mut hidden,
                rect,
                0.0,
            );
            if let Some((_, w)) = out.resized {
                width = w;
            }
        });
        width
    };
    frame(vec![]);
    frame(vec![
        at(100.0),
        Event::PointerButton {
            pos: press,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]);
    assert_eq!(frame(vec![at(120.0)]), 120.0);
    frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(frame(vec![at(300.0)]), 120.0);
    let end = Pos2::new(300.0, 10.0);
    assert_eq!(frame(vec![release(end, PointerButton::Primary)]), 120.0);
    assert_eq!(frame(vec![]), 120.0);
}
