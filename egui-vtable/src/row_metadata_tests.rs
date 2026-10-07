//! Одни Rig-oracles для debug/release: события строки без активного AccessKit.
use crate::paint::row_semantics;
use egui::{Pos2, Rect};

fn semantics_row(
    ui: &mut egui::Ui,
    id: egui::Id,
    selected: bool,
    changed: bool,
    focus: bool,
) -> egui::Response {
    if focus {
        ui.ctx().memory_mut(|memory| memory.request_focus(id));
    }
    let mut response = ui.interact(
        Rect::from_min_max(Pos2::new(20.0, 20.0), Pos2::new(180.0, 45.0)),
        id,
        egui::Sense::click(),
    );
    if changed {
        response.mark_changed();
    }
    row_semantics(
        ui,
        &response,
        "нагрузка 🦀",
        selected,
        0,
        1,
        None,
        None,
        false,
    );
    response
}

fn assert_semantics_info(info: &egui::WidgetInfo, selected: bool) {
    assert_eq!(info.typ, egui::WidgetType::SelectableLabel);
    assert!(info.enabled);
    assert_eq!(info.label.as_deref(), Some("нагрузка 🦀"));
    assert_eq!(info.selected, Some(selected));
}

#[test]
fn row_semantics_without_accesskit_preserves_actual_click_output_event() {
    use egui_test_rig::{Rig, ev};
    let rig = Rig::new([220.0, 100.0]).warmed_up();
    let id = egui::Id::new("semantics-click");
    let idle = rig.frame(vec![], |ui| {
        semantics_row(ui, id, true, false, false);
    });
    assert!(idle.platform_output.events.is_empty());
    rig.frame(vec![], |ui| {
        semantics_row(ui, id, true, false, false);
    });
    let pointer = Pos2::new(80.0, 30.0);
    rig.frame(ev::press(pointer, egui::Modifiers::NONE), |ui| {
        semantics_row(ui, id, true, false, false);
    });
    let clicked = rig.frame(ev::release(pointer, egui::Modifiers::NONE), |ui| {
        let response = semantics_row(ui, id, true, false, false);
        assert!(response.clicked(), "реальный release завершает click");
    });
    assert_eq!(clicked.platform_output.events.len(), 1);
    let egui::output::OutputEvent::Clicked(info) = &clicked.platform_output.events[0] else {
        panic!("потерян Clicked: {:?}", clicked.platform_output.events);
    };
    assert_semantics_info(info, true);
}

#[test]
fn row_semantics_without_accesskit_preserves_new_focus_and_then_returns_idle() {
    let rig = egui_test_rig::Rig::new([220.0, 100.0]).warmed_up();
    let id = egui::Id::new("semantics-focus");
    let idle = rig.frame(vec![], |ui| {
        semantics_row(ui, id, false, false, false);
    });
    assert!(idle.platform_output.events.is_empty());
    // Запрашиваем фокус после begin_pass: на предыдущем кадре его не было.
    let focused = rig.frame(vec![], |ui| {
        let response = semantics_row(ui, id, false, false, true);
        assert!(response.gained_focus());
    });
    assert_eq!(focused.platform_output.events.len(), 1);
    let egui::output::OutputEvent::FocusGained(info) = &focused.platform_output.events[0] else {
        panic!("потерян FocusGained: {:?}", focused.platform_output.events);
    };
    assert_semantics_info(info, false);
    let stable = rig.frame(vec![], |ui| {
        let response = semantics_row(ui, id, false, false, false);
        assert!(response.has_focus());
        assert!(!response.gained_focus());
    });
    assert!(stable.platform_output.events.is_empty());
}

#[test]
fn row_semantics_without_accesskit_preserves_actual_value_changed_output_event() {
    let rig = egui_test_rig::Rig::new([220.0, 100.0]).warmed_up();
    let id = egui::Id::new("semantics-value");
    rig.frame(vec![], |ui| {
        semantics_row(ui, id, false, false, false);
    });
    let changed = rig.frame(vec![], |ui| {
        let response = semantics_row(ui, id, true, true, false);
        assert!(response.changed());
    });
    assert_eq!(changed.platform_output.events.len(), 1);
    let egui::output::OutputEvent::ValueChanged(info) = &changed.platform_output.events[0] else {
        panic!("потерян ValueChanged: {:?}", changed.platform_output.events);
    };
    assert_semantics_info(info, true);
}
