//! Публичная граница ядра движка: события и выход панели (спека §5.5).

use egui::{Pos2, Rect};
use egui_radial::{Class, RadialEvent, RadialId, RadialOutput};

#[test]
fn output_defaults_describe_an_idle_full_panel() {
    // Умолчание выхода — договор для размещений: простой, класс Full, площадь
    // не занята (у HUD `used_rect` считается самой панелью).
    let out: RadialOutput<u32> = RadialOutput::default();
    assert!(!out.has_events());
    assert_eq!(out.first_match, None);
    assert!(!out.pointer_over);
    assert_eq!(out.used_rect, Rect::NOTHING);
    assert_eq!(out.class, Class::Full);
}

#[test]
fn events_cover_spec_list_and_compare() {
    let id = RadialId::new("x");
    let all: [RadialEvent<u32>; 13] = [
        RadialEvent::Action(7),
        RadialEvent::Toggled { id, on: true },
        RadialEvent::Stepped { id, value: 0.5 },
        RadialEvent::Selected(id),
        RadialEvent::Opened(id),
        RadialEvent::PageChanged(1),
        RadialEvent::SlotRequested(2),
        RadialEvent::Collapsed(true),
        RadialEvent::Moved(Pos2::new(1.0, 2.0)),
        RadialEvent::HubClicked,
        RadialEvent::Closed,
        RadialEvent::HoldProgress { id, t: 0.5 },
        RadialEvent::HoldCancelled { id },
    ];
    for (i, a) in all.iter().enumerate() {
        for (j, b) in all.iter().enumerate() {
            assert_eq!(a == b, i == j);
        }
    }
    let mut out: RadialOutput<u32> = RadialOutput::default();
    out.events.push(all[0].clone());
    assert!(out.has_events());
}
