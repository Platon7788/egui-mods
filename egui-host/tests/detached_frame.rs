//! `Frame::detached` вне цикла хоста: заголовок и зоны ресайза на голом
//! `egui::Context`, команды читаются через `Frame::commands`.

use egui::{Pos2, Rect, Ui};
use egui_host::chrome::{ChromeStyle, TitleBar, resize_zones, title_bar};
use egui_host::{Command, Frame};
use egui_test_rig::{Rig, ev};

fn bar(ui: &mut Ui, frame: &mut Frame, style: &ChromeStyle) -> Rect {
    title_bar(ui, frame, &TitleBar::new("detached", style)).rect
}

/// Прогрев (раскладка), затем кадр с событиями; возвращает прямоугольник
/// заголовка.
fn run(frame: &mut Frame, events: impl Fn(Rect) -> Vec<egui::Event>) -> Rect {
    let rig = Rig::new([400.0, 300.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut rect = Rect::NOTHING;
    for _ in 0..2 {
        rig.frame(vec![], |ui| rect = bar(ui, frame, &style));
    }
    let evs = events(rect);
    rig.frame(evs, |ui| rect = bar(ui, frame, &style));
    rect
}

#[test]
fn state_comes_from_detached_arguments() {
    let f = Frame::detached(true, false);
    assert!(f.focused() && !f.maximized());
    let f = Frame::detached(false, true);
    assert!(!f.focused() && f.maximized());
    assert!(f.commands().is_empty());
}

#[test]
fn click_on_close_queues_close() {
    let mut frame = Frame::detached(true, false);
    // Крестик — крайняя правая кнопка заголовка.
    run(&mut frame, |r| {
        ev::click(
            Pos2::new(r.right() - 4.0, r.center().y),
            egui::Modifiers::NONE,
        )
    });
    assert_eq!(frame.commands(), vec![Command::Close]);
    // Чтение не забирает очередь: хост получил бы те же команды.
    assert_eq!(frame.commands(), vec![Command::Close]);
}

#[test]
fn double_click_on_bar_toggles_maximize() {
    let mut frame = Frame::detached(true, true);
    run(&mut frame, |r| {
        ev::double_click(
            Pos2::new(r.left() + 40.0, r.center().y),
            egui::Modifiers::NONE,
        )
    });
    assert!(
        frame.commands().contains(&Command::ToggleMaximize),
        "{:?}",
        frame.commands()
    );
}

#[test]
fn resize_zones_follow_maximized() {
    // Правый нижний угол окна 400×300.
    let corner = Pos2::new(397.0, 297.0);
    for (maximized, expect) in [(false, true), (true, false)] {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        let style = ChromeStyle::default();
        let mut frame = Frame::detached(true, maximized);
        let mut step = |events: Vec<egui::Event>| {
            rig.frame(events, |ui| {
                let rect = ui.ctx().content_rect();
                resize_zones(ui, &mut frame, rect, &style);
            });
        };
        step(vec![egui::Event::PointerMoved(corner)]);
        step(vec![egui::Event::PointerMoved(corner)]);
        step(ev::press(corner, egui::Modifiers::NONE));
        step(ev::release(corner, egui::Modifiers::NONE));
        let resizing = frame
            .commands()
            .iter()
            .any(|c| matches!(c, Command::BeginResize(_)));
        assert_eq!(resizing, expect, "maximized={maximized}");
    }
}

#[test]
fn last_tray_icon_update_wins_without_losing_menu_labels() {
    let mut frame = Frame::detached(true, false);
    let first = egui_host::Icon::from_rgba(vec![10, 20, 30, 255], 1, 1).unwrap();
    let last = egui_host::Icon::from_rgba(vec![40, 50, 60, 255], 1, 1).unwrap();
    frame.set_tray_icon(first);
    frame.set_tray_labels("Show", "Quit");
    frame.set_tray_icon(last.clone());
    assert_eq!(
        frame.commands(),
        vec![
            Command::SetTrayLabels {
                restore: "Show".into(),
                quit: "Quit".into()
            },
            Command::SetTrayIcon(last),
        ]
    );
}
