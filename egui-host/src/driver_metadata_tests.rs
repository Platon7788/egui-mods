//! Регрессии оконных metadata в фоновой логике и пустом repaint-rearm.
use super::*;
use crate::wake::channel;

#[derive(Default)]
struct MetadataProbe {
    background: Vec<(bool, egui::ViewportInfo)>,
}
impl HostApp for MetadataProbe {
    type Msg = ();
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut Frame) {
        ui.label("metadata seed");
    }
    fn background(&mut self, ctx: &egui::Context, _: &mut WindowCtl) {
        self.background.push(snapshot(ctx));
    }
}
fn snapshot(ctx: &egui::Context) -> (bool, egui::ViewportInfo) {
    ctx.input(|i| (i.raw.focused, i.raw.viewport().clone()))
}
fn seeded() -> (Driver<MetadataProbe>, Instant, (bool, egui::ViewportInfo)) {
    let wake = WakeState::new(Arc::new(|| {}));
    let (_, inbox) = channel(&wake);
    let mut d = Driver::new(
        egui::Context::default(),
        wake,
        inbox,
        &PacingConfig::default(),
    );
    let now = Instant::now();
    d.set_app(Box::<MetadataProbe>::default(), now);
    d.state_mut().focused = false;
    d.pacer.set_focused(false, now);
    let mut input = egui::RawInput {
        focused: false,
        ..Default::default()
    };
    let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    info.title = Some("metadata sentinel".into());
    info.native_pixels_per_point = Some(1.5);
    info.inner_rect = Some(egui::Rect::from_min_size(
        egui::pos2(40.0, 60.0),
        egui::vec2(640.0, 480.0),
    ));
    info.monitor_size = Some(egui::vec2(1920.0, 1080.0));
    info.focused = Some(false);
    info.minimized = Some(false);
    info.maximized = Some(true);
    // Реальный UI-проход: не локальный цикл RawInput/Rig.
    let mut out = d.frame(input, now).expect("seed UI");
    out.output.textures_delta.clear();
    let expected = snapshot(&d.ctx);
    d.pacer.set_in_tray(true, now);
    (d, now, expected)
}

#[test]
fn background_keeps_actual_window_metadata() {
    let (mut d, _, expected) = seeded();
    d.run_background();
    assert_eq!(d.app().unwrap().background, vec![expected.clone()]);
    assert_eq!(
        snapshot(&d.ctx),
        expected,
        "rearm after background also preserves metadata"
    );
}

#[test]
fn empty_rearm_keeps_actual_window_metadata() {
    let (mut d, _, expected) = seeded();
    d.ctx.request_repaint();
    assert!(
        d.ctx.has_requested_repaint(),
        "exercise actual rearm branch"
    );
    let mut commands = Vec::new();
    d.rearm_repaint_gate(&mut commands);
    assert_eq!(snapshot(&d.ctx), expected);
    assert!(
        d.app().unwrap().background.is_empty(),
        "rearm is not app background"
    );
    assert!(
        !d.ctx.has_requested_repaint(),
        "worker repaint gate reopened"
    );
}

#[test]
fn newer_native_metadata_reaches_background_without_consuming_pending_events() {
    let (mut d, _, _) = seeded();
    let mut pending = egui::RawInput {
        focused: false,
        events: vec![egui::Event::Text("queued for restore".into())],
        ..Default::default()
    };
    let info = pending.viewports.entry(egui::ViewportId::ROOT).or_default();
    info.title = Some("changed while hidden".into());
    info.native_pixels_per_point = Some(2.0);
    info.focused = Some(false);
    info.minimized = Some(true);
    info.events.push(egui::ViewportEvent::Close);
    let queued_events = pending.events.clone();
    let queued_viewport = pending.viewport().clone();
    let mut expected_viewport = queued_viewport.clone();
    expected_viewport.events.clear();
    d.update_window_input(&pending);
    d.run_background();
    assert_eq!(pending.events, queued_events);
    assert_eq!(*pending.viewport(), queued_viewport);
    assert_eq!(
        d.app().unwrap().background,
        vec![(false, expected_viewport.clone())]
    );
    assert_eq!(snapshot(&d.ctx), (false, expected_viewport));
    // Только оконные сведения: новый текст не представлен как UI-ввод фона.
    assert!(d.ctx.input(|i| i.events.is_empty()));
}
