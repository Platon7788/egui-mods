//! Диалог, панель и окно вместе: Esc достаётся верхнему, фокус возвращается.
//! Порядок отрисовки в коде на результат не влияет — каждая сцена идёт в обоих.

use std::cell::Cell;

use egui::{Context, Id, Key, Modifiers, ViewportBuilder, ViewportId, pos2, vec2};
use egui_modal::{DismissReason, Modal, ModalAction};
use egui_mods_core::overlay::OverlaySkin;
use egui_popup::{CloseReason, Popup};
use egui_test_rig::{Rig, ev};
use egui_window::WindowPanel;

const NONE: Modifiers = Modifiers::NONE;
const ESCAPED: Option<ModalAction> = Some(ModalAction::Dismissed(DismissReason::Escape));

fn rig() -> Rig {
    Rig::new([800.0, 600.0]).instant_animations().warmed_up()
}

/// Сцена из диалога и панели; `panel_first` — кто рисуется первым.
struct Scene {
    rig: Rig,
    panel_first: bool,
    panel: Cell<bool>,
    modal: Cell<bool>,
    text: std::cell::RefCell<String>,
}

impl Scene {
    fn new(panel_first: bool) -> Self {
        Self {
            rig: rig(),
            panel_first,
            panel: Cell::new(false),
            modal: Cell::new(false),
            text: String::new().into(),
        }
    }

    fn frame(&self, events: Vec<egui::Event>) -> (Option<ModalAction>, Option<CloseReason>) {
        let got = Cell::new((None, None));
        self.rig.frame(events, |ui| {
            let ctx = ui.ctx().clone();
            let modal = || {
                let mut open = self.modal.get();
                let out = Modal::new("dialog")
                    .title("D")
                    .open(&mut open)
                    .show(&ctx, |_, _| ());
                self.modal.set(open);
                out.action
            };
            let panel = || {
                let mut open = self.panel.get();
                let out = Popup::new(Id::unique("panel"), &OverlaySkin::dark())
                    .anchor(pos2(100.0, 100.0))
                    .open(&mut open)
                    .show(&ctx, |ui| {
                        egui::TextEdit::singleline(&mut *self.text.borrow_mut())
                            .id(Id::unique("field"))
                            .show(ui);
                    });
                self.panel.set(open);
                out.and_then(|o| o.reason)
            };
            got.set(if self.panel_first {
                let p = panel();
                (modal(), p)
            } else {
                let m = modal();
                (m, panel())
            });
        });
        got.get()
    }

    fn settle(&self) {
        for _ in 0..4 {
            assert_eq!(self.frame(vec![]), (None, None));
        }
    }
}

#[test]
fn escape_closes_the_dialog_over_a_panel() {
    for panel_first in [true, false] {
        let s = Scene::new(panel_first);
        s.panel.set(true);
        s.settle();
        s.modal.set(true);
        s.settle();
        assert_eq!(
            s.frame(ev::key(Key::Escape, NONE)),
            (ESCAPED, None),
            "панель первой: {panel_first}"
        );
        s.settle();
        assert_eq!(
            s.frame(ev::key(Key::Escape, NONE)),
            (None, Some(CloseReason::Escape))
        );
    }
}

#[test]
fn escape_closes_the_panel_over_a_dialog() {
    for panel_first in [true, false] {
        let s = Scene::new(panel_first);
        s.modal.set(true);
        s.settle();
        s.panel.set(true);
        s.settle();
        assert_eq!(
            s.frame(ev::key(Key::Escape, NONE)),
            (None, Some(CloseReason::Escape)),
            "панель первой: {panel_first}"
        );
        s.settle();
        assert_eq!(s.frame(ev::key(Key::Escape, NONE)), (ESCAPED, None));
    }
}

/// Esc в поле панели — полю; ни панель, ни диалог под ней не закрываются.
#[test]
fn escape_while_typing_in_a_panel_only_leaves_the_field() {
    for panel_first in [true, false] {
        let s = Scene::new(panel_first);
        s.modal.set(true);
        s.settle();
        s.panel.set(true);
        s.settle();
        let field = Id::unique("field");
        s.rig.ctx().memory_mut(|m| m.request_focus(field));
        s.settle();
        assert_eq!(s.frame(ev::key(Key::Escape, NONE)), (None, None));
        assert_eq!(s.rig.ctx().memory(|m| m.focused()), None);
        s.settle();
        assert_eq!(
            s.frame(ev::key(Key::Escape, NONE)),
            (None, Some(CloseReason::Escape))
        );
    }
}

/// Панель поверх окна: Esc закрывает её, окно — следующий.
#[test]
fn escape_closes_the_panel_before_the_window() {
    for panel_first in [true, false] {
        let rig = rig();
        let (panel, window) = (Cell::new(true), Cell::new(true));
        let frame = |events| {
            rig.frame(events, |ui| {
                let ctx = ui.ctx().clone();
                let show_panel = || {
                    let mut open = panel.get();
                    let _ = Popup::new(Id::unique("panel"), &OverlaySkin::dark())
                        .anchor(pos2(100.0, 100.0))
                        .open(&mut open)
                        .show(&ctx, |ui| ui.label("p"));
                    panel.set(open);
                };
                if panel_first {
                    show_panel();
                }
                let mut open = window.get();
                WindowPanel::new("W")
                    .open(&mut open)
                    .close_on_escape(true)
                    .show(&ctx, |ui| ui.label("w"));
                window.set(open);
                if !panel_first {
                    show_panel();
                }
            });
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        frame(ev::key(Key::Escape, NONE));
        assert_eq!((panel.get(), window.get()), (false, true), "{panel_first}");
        frame(vec![]);
        frame(vec![]);
        frame(ev::key(Key::Escape, NONE));
        assert!(!window.get());
    }
}

/// Кнопка под диалогом и два диалога стопкой.
struct Focus {
    rig: Rig,
    open: [Cell<bool>; 2],
}

impl Focus {
    fn frame(&self, events: Vec<egui::Event>) {
        self.rig.frame(events, |ui| {
            let rect = egui::Rect::from_min_size(pos2(5.0, 5.0), vec2(20.0, 20.0));
            ui.interact(rect, Id::unique("opener"), egui::Sense::click());
            for (i, cell) in self.open.iter().enumerate() {
                let mut open = cell.get();
                let _ =
                    Modal::new(("dialog", i))
                        .title("D")
                        .open(&mut open)
                        .show(ui.ctx(), |ui, _| {
                            let r = ui.button("внутри");
                            ui.data_mut(|d| d.insert_temp(Id::unique(("inner", i)), r.id));
                        });
                cell.set(open);
            }
        });
    }

    fn settle(&self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }

    fn focused(&self) -> Option<Id> {
        self.rig.ctx().memory(|m| m.focused())
    }

    fn inner(&self, i: usize) -> Id {
        self.rig
            .ctx()
            .data(|d| d.get_temp(Id::unique(("inner", i))))
            .unwrap()
    }
}

#[test]
fn closing_a_dialog_returns_the_focus() {
    let s = Focus {
        rig: rig(),
        open: Default::default(),
    };
    let opener = Id::unique("opener");
    s.settle();
    s.rig.ctx().memory_mut(|m| m.request_focus(opener));
    s.settle();
    assert_eq!(s.focused(), Some(opener));

    s.open[0].set(true);
    s.settle();
    assert_ne!(s.focused(), Some(opener), "фокус под диалогом");
    let inner = s.inner(0);
    s.rig.ctx().memory_mut(|m| m.request_focus(inner));
    s.settle();

    // Второй поверх первого: закрытие возвращает фокус в первый.
    s.open[1].set(true);
    s.settle();
    s.frame(ev::key(Key::Escape, NONE));
    s.settle();
    assert_eq!(
        (s.open[0].get(), s.open[1].get()),
        (true, false),
        "закрылся верхний"
    );
    assert_eq!(s.focused(), Some(inner));

    s.frame(ev::key(Key::Escape, NONE));
    s.settle();
    assert!(!s.open[0].get());
    assert_eq!(s.focused(), Some(opener));

    // Закрытие снаружи — то же самое.
    s.open[0].set(true);
    s.settle();
    s.open[0].set(false);
    s.settle();
    assert_eq!(s.focused(), Some(opener));
}

/// `Modal::close` из другого окна закрывает именно текущее открытие.
#[test]
fn close_works_from_another_viewport() {
    for extra_frames in [0, 7] {
        let ctx = Context::default();
        let child = ViewportId::from_hash_of("child");
        let action = Cell::new(None);
        let pass = |close: bool, show: bool| {
            let mut input = egui::RawInput::default();
            input.viewports.insert(child, egui::ViewportInfo::default());
            ctx.run_ui(input, |ui| {
                if close {
                    Modal::close(ui.ctx(), "remote");
                }
                if show {
                    ui.ctx()
                        .show_viewport_immediate(child, ViewportBuilder::default(), |ui, _| {
                            let out = Modal::new("remote").fade(false).show(ui.ctx(), |_, _| ());
                            action.set(out.action);
                        });
                }
            })
            .drop_without_applying_deltas();
        };
        // Номера кадров окон расходятся.
        for _ in 0..extra_frames {
            pass(false, false);
        }
        ctx.set_embed_viewports(false);
        for _ in 0..3 {
            pass(false, true);
        }
        assert_eq!(action.get(), None);
        pass(true, true);
        assert_eq!(
            action.get(),
            Some(ModalAction::Dismissed(DismissReason::Programmatic)),
            "сдвиг {extra_frames}"
        );
        pass(false, true);
        assert_eq!(action.get(), None, "запрос одноразовый");
    }
}
