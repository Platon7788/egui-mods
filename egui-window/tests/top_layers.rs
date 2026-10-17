use egui::{Id, LayerId, Order};
use egui_test_rig::Rig;
use egui_window::WindowPanel;

fn layer(name: &str) -> LayerId {
    LayerId::new(
        Order::Middle,
        Id::unique(("egui-window", name)).with(("viewport", egui::ViewportId::ROOT)),
    )
}

fn frame(rig: &Rig, sublayer: bool, foreign: Option<Order>, child_open: &mut bool) -> (bool, bool) {
    let mut top = (false, false);
    rig.frame(vec![], |ui| {
        if sublayer {
            ui.ctx()
                .set_sublayer(layer("top-parent"), layer("top-child"));
        }
        top.0 = WindowPanel::new("top-parent")
            .default_pos([100., 100.])
            .default_size([250., 200.])
            .show(ui.ctx(), |_| {})
            .is_top;
        top.1 = WindowPanel::new("top-child")
            .open(child_open)
            .default_pos([420., 100.])
            .default_size([250., 200.])
            .show(ui.ctx(), |_| {})
            .is_top;
        if sublayer {
            // Sublayer metadata существует внутри прохода; end_pass его
            // потребляет при перестановке physical order.
            assert_eq!(
                ui.ctx()
                    .memory(|memory| memory.areas().top_layer_id(Order::Middle)),
                Some(layer("top-parent")),
                "parent-only shortcut differs during the callback"
            );
        }
        if let Some(order) = foreign {
            egui::Area::new(Id::unique("foreign-top-area"))
                .order(order)
                .fixed_pos([50., 350.])
                .show(ui.ctx(), |ui| {
                    ui.set_min_size(egui::vec2(200., 100.));
                });
        }
    });
    top
}

#[test]
fn registered_child_sublayer_is_top_above_its_parent() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let mut open = true;
    for _ in 0..3 {
        frame(&rig, true, None, &mut open);
    }
    assert_eq!(
        rig.ctx().memory(|memory| memory.layer_ids().last()),
        Some(layer("top-child")),
        "the exact physical last layer is the child"
    );
    assert_eq!(frame(&rig, true, None, &mut open), (false, true));
}

#[test]
fn ordinary_middle_and_foreground_layers_above_windows_preserve_canonical_top() {
    for order in [Order::Middle, Order::Foreground] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = true;
        for _ in 0..3 {
            frame(&rig, false, Some(order), &mut open);
        }
        rig.ctx()
            .move_to_top(LayerId::new(order, Id::unique("foreign-top-area")));
        frame(&rig, false, Some(order), &mut open);
        assert_eq!(
            rig.ctx().memory(|memory| memory.layer_ids().last()),
            Some(LayerId::new(order, Id::unique("foreign-top-area")))
        );
        assert_eq!(frame(&rig, false, Some(order), &mut open), (false, true));
    }
}

#[test]
fn closed_child_physical_layer_is_not_a_live_top_candidate() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let mut open = true;
    for _ in 0..3 {
        frame(&rig, true, None, &mut open);
    }
    assert_eq!(
        rig.ctx().memory(|memory| memory.layer_ids().last()),
        Some(layer("top-child"))
    );
    open = false;
    // Закрытие регистрируется до запроса is_top родителя этого же прохода.
    let mut parent_top = false;
    rig.frame(vec![], |ui| {
        WindowPanel::new("top-child")
            .open(&mut open)
            .show(ui.ctx(), |_| {});
        parent_top = WindowPanel::new("top-parent").show(ui.ctx(), |_| {}).is_top;
    });
    assert!(parent_top);
}
