//! Служебные тексты (`texts`), имя панели, текст значения и подпись сочетания.
//!
//! Обход показывает все состояния, где крейт пишет сам, с набором, в котором
//! каждое поле — своя метка: метка, не дошедшая ни до экрана, ни до дерева
//! AccessKit, — поле, которое ни на что не влияет.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::time::Duration;

use egui::accesskit::{self, Action, NodeId, Role};
use egui::{Event, Key, KeyboardShortcut, Modifiers, Pos2, Rect, Ui, Vec2, pos2};
use egui_radial::{
    Badge, Child, Class, Fan, HexField, HexOrbit, Hub, Labels, Node, Orbit, Radial, RadialState,
    RadialTexts, Size, Wheel,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const CTRL_S: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);

/// Набор, где поле — метка `<имя>` со всеми ключами своего шаблона.
macro_rules! markers {
    ($($f:ident),* $(,)?) => {{
        let base = RadialTexts::english();
        let keys = |s: &str| -> String {
            s.split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(k, _)| format!("{{{k}}}")))
                .collect()
        };
        // Без `..`: новое поле потребует строки в списке.
        let t = RadialTexts {
            $($f: format!("<{}>{}", stringify!($f), keys(&base.$f)).into()),*
        };
        (t, [$(concat!("<", stringify!($f), ">")),*])
    }};
}

/// Всё, что увидит и услышит пользователь за обход.
#[derive(Default)]
struct Seen(BTreeSet<String>);

impl Seen {
    fn add(&mut self, out: &FrameOutput) {
        self.0.extend(out.texts());
        for (_, n) in &tree(out).nodes {
            for s in [n.label(), n.description(), n.value(), n.keyboard_shortcut()] {
                self.0.extend(s.map(str::to_owned));
            }
        }
    }
    fn has(&self, part: &str) -> bool {
        self.0.iter().any(|s| s.contains(part))
    }
}

fn tree(out: &FrameOutput) -> &accesskit::TreeUpdate {
    out.accesskit_update().expect("дерево AccessKit")
}

fn node<'t>(out: &'t FrameOutput, label: &str) -> (NodeId, &'t accesskit::Node) {
    let t = tree(out);
    t.nodes
        .iter()
        .find(|(_, n)| n.label() == Some(label))
        .map(|(id, n)| (*id, n))
        .unwrap_or_else(|| {
            let all: Vec<_> = t.nodes.iter().filter_map(|(_, n)| n.label()).collect();
            panic!("нет узла «{label}»: {all:?}")
        })
}

fn center(n: &accesskit::Node) -> Pos2 {
    let b = n.bounds().expect("границы");
    pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32)
}

fn ask(target: NodeId, action: Action) -> Event {
    Event::AccessKitActionRequest(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    })
}

/// Сцена: свой `Rig` на вид, без анимаций.
struct Tour<'s, F> {
    rig: Rig,
    ui: F,
    seen: &'s RefCell<Seen>,
}

impl<F: Fn(&mut Ui)> Tour<'_, F> {
    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        let first = self.rig.frame(events, &self.ui);
        self.seen.borrow_mut().add(&first);
        // Свои анимации панели (вылет чипов) — до покоя.
        let out = self.rig.settle(60, &self.ui);
        self.seen.borrow_mut().add(&out);
        out
    }
    fn hover(&self, label: &str) -> FrameOutput {
        let at = center(node(&self.frame(vec![]), label).1);
        self.frame(vec![Event::PointerMoved(at)])
    }
    fn click(&self, label: &str) -> FrameOutput {
        let at = center(node(&self.frame(vec![]), label).1);
        self.frame(ev::click(at, M))
    }
    fn act(&self, label: &str, action: Action) -> FrameOutput {
        let id = node(&self.frame(vec![]), label).0;
        self.frame(vec![ask(id, action)])
    }
}

fn tour<F: Fn(&mut Ui)>(seen: &RefCell<Seen>, ui: F) -> Tour<'_, F> {
    Tour {
        rig: Rig::new([600.0, 600.0])
            .with_accesskit()
            .instant_animations()
            .warmed_up(),
        ui,
        seen,
    }
}

fn square() -> Rect {
    Rect::from_center_size(pos2(300.0, 300.0), Vec2::splat(480.0))
}

/// Узлы всех видов и всё, о чём диктору рассказывает не только подпись.
fn rich() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::toggle("t-on", true).id("on"))
        .node(Node::toggle("t-off", false).id("off"))
        .node(Node::gauge("gauge", 0.42).id("g"))
        .node(
            Node::stepper("step", 3.0, 0.0..=9.0, 1.0)
                .id("s")
                .badge(Badge::count(7)),
        )
        .node(
            Node::new("hold", 1)
                .id("h")
                .hold_to_confirm(Duration::from_millis(300)),
        )
        .node(
            Node::new("dot", 2)
                .id("d")
                .badge(Badge::dot())
                .progress(0.3),
        )
        .node(Node::new("warn", 3).id("w").badge(Badge::warning()))
        .node(Node::new("crit", 4).id("c").badge(Badge::critical()))
}

fn many(n: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        r.push(Node::new(format!("n{i}"), i).id(i));
    }
    r
}

/// Обойти все состояния с набором `t`.
fn walk(t: &RadialTexts) -> Seen {
    let seen = RefCell::new(Seen::default());

    // Орбита: покой, узлы всех видов, хаб раскрытый и свёрнутый, бейдж хаба.
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = Orbit::new("a")
            .texts(t)
            .labels(Labels::Always)
            .hub(Hub::new().badge(Badge::count(3)).progress(0.45))
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &rich(), &mut st.borrow_mut());
    });
    for l in ["t-on", "t-off", "gauge", "step", "dot", "warn", "crit"] {
        s.hover(l);
    }
    s.act("hold", Action::Click);
    s.click(&t.collapse);
    node(&s.frame(vec![]), &t.expand);

    // Страницы: «ещё», «к началу», совпадения на другой странице, пусто.
    for (page, query) in [(0, ""), (1, ""), (0, "n1"), (0, "нет такого")] {
        let mut state = RadialState::default();
        state.set_page(page);
        let st = RefCell::new(state);
        let s = tour(&seen, |ui| {
            let _ = Orbit::new("p")
                .texts(t)
                .labels(Labels::Always)
                .filter(query)
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), &many(14), &mut st.borrow_mut());
        });
        let out = s.frame(vec![]);
        for l in [&t.more, &t.back_to_start] {
            if tree(&out).nodes.iter().any(|(_, n)| n.label() == Some(l)) {
                s.hover(l);
            }
        }
    }

    // Страницы детей — у веера (орбита показывает всех).
    let mut parent = Node::container("box").id("box");
    for i in 0..20 {
        parent.push_child(Child::new(format!("k{i}"), i).id(("k", i)));
    }
    let kids = Radial::new().node(parent);
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = Fan::new("k").texts(t).size(Size::Fixed(480.0)).show_in(
            ui,
            square(),
            &kids,
            &mut st.borrow_mut(),
        );
    });
    let out = s.act("box", Action::Expand);
    let more = tree(&out)
        .nodes
        .iter()
        .filter_map(|(_, n)| n.label())
        .find(|l| **l != *t.collapse && *l != "box" && !l.starts_with('k'))
        .unwrap_or_else(|| {
            let all: Vec<_> = tree(&out)
                .nodes
                .iter()
                .filter_map(|(_, n)| n.label())
                .collect();
            panic!("нет чипа страниц детей: {all:?}")
        })
        .to_owned();
    s.hover(&more);

    // Соты: свободный слот и вход в поле.
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = HexOrbit::new("x")
            .texts(t)
            .slots(true)
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &many(3), &mut st.borrow_mut());
    });
    s.hover(&t.free_slot);
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = HexField::new("f")
            .texts(t)
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &many(3), &mut st.borrow_mut());
    });
    node(&s.frame(vec![]), &t.field);

    // Popup: хаб — «закрыть».
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let at = pos2(300.0, 300.0);
        let _ = Orbit::new("m")
            .texts(t)
            .size(Size::Fixed(480.0))
            .show_popup(ui.ctx(), at, true, &many(3), &mut st.borrow_mut());
    });
    node(&s.frame(vec![]), &t.close);

    // Веер и колесо: свой путь рисования значений и подписей.
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = Fan::new("fan").texts(t).size(Size::Fixed(480.0)).show_in(
            ui,
            square(),
            &rich(),
            &mut st.borrow_mut(),
        );
    });
    s.hover("t-on");
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = Wheel::new("wheel")
            .texts(t)
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &rich(), &mut st.borrow_mut());
    });
    s.hover("t-off");

    seen.into_inner()
}

#[test]
fn every_text_reaches_the_user() {
    let (t, marks) = markers!(
        more,
        back_to_start,
        kids_more,
        free_slot,
        pick,
        pick_hint,
        on,
        off,
        nothing_found,
        matches_elsewhere,
        kids_page,
        percent,
        expand,
        collapse,
        close,
        a11y_kids_more,
        hold,
        confirm,
        badge_count,
        badge_dot,
        badge_warning,
        badge_critical,
        progress,
        field,
        field_keys,
    );
    let seen = walk(&t);
    let lost: Vec<_> = marks.iter().filter(|m| !seen.has(m)).collect();
    assert!(lost.is_empty(), "не дошли: {lost:?}\n{:#?}", seen.0);
    assert!(!seen.has("{"), "неподставленный ключ: {:#?}", seen.0);
}

#[test]
fn english_texts_leave_no_russian() {
    let seen = walk(&RadialTexts::english());
    let ru: Vec<_> = seen
        .0
        .iter()
        .filter(|s| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c)))
        .collect();
    assert!(ru.is_empty(), "{ru:?}");
    assert!(seen.has("42%") && seen.has("page 1 of"), "{:#?}", seen.0);
}

/// Подсказка, сочетание, бейдж и прогресс узла доходят до диктора: на экране
/// они видны только при наведении, цветом или формой.
#[test]
fn screen_reader_hears_hint_shortcut_badge_and_progress() {
    let seen = RefCell::default();
    let model = Radial::new()
        .node(
            Node::new("save", 1)
                .id("save")
                .hint("в файл")
                .shortcut(CTRL_S)
                .badge(Badge::warning())
                .progress(0.5),
        )
        .node(
            Node::new("wipe", 2)
                .id("wipe")
                .shortcut(CTRL_S)
                .hold_to_confirm(Duration::from_millis(300)),
        )
        .node(Node::new("plain", 3).id("plain"));
    let on = RefCell::new(true);
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = Orbit::new("r")
            .name("Разделы")
            .shortcuts(*on.borrow())
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &model, &mut st.borrow_mut());
    });
    let out = s.frame(vec![]);
    assert_eq!(node(&out, "Разделы").1.role(), Role::Navigation);
    let save = node(&out, "save").1;
    assert_eq!(
        save.description(),
        Some("в файл, Предупреждение, Прогресс: 50 %")
    );
    assert_eq!(save.keyboard_shortcut(), Some("Ctrl+S"));
    // Сочетание узла с удержанием панель не исполняет — и не обещает.
    let wipe = node(&out, "wipe").1;
    assert_eq!(wipe.description(), Some("Требует подтверждения"));
    assert_eq!(wipe.keyboard_shortcut(), None);
    let plain = node(&out, "plain").1;
    assert_eq!(plain.description(), None);
    *on.borrow_mut() = false;
    let out = s.frame(vec![]);
    assert_eq!(node(&out, "save").1.keyboard_shortcut(), None);
}

/// `value_text` — вместо числа во всех видах, у диктора и в строке состояния;
/// неизвестное значение остаётся прочерком.
#[test]
fn value_text_replaces_the_number_everywhere() {
    let model = || {
        Radial::new()
            .node(
                Node::stepper("step", 50.0, 0.0..=100.0, 5.0)
                    .id("s")
                    .value_text("50 мс"),
            )
            .node(Node::gauge("gauge", 0.4).id("g").value_text("3 ГБ"))
            .node(
                Node::gauge("unknown", f32::NAN)
                    .id("u")
                    .value_text("не видно"),
            )
    };
    type Show = fn(&mut Ui, &Radial<'_, u32>, &mut RadialState);
    let views: [(&str, Show); 5] = [
        ("orbit", |ui, r, s| {
            let _ = Orbit::new("v")
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), r, s);
        }),
        ("hexorbit", |ui, r, s| {
            let _ = HexOrbit::new("v")
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), r, s);
        }),
        ("hexfield", |ui, r, s| {
            let _ = HexField::new("v")
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), r, s);
        }),
        ("fan", |ui, r, s| {
            let _ = Fan::new("v")
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), r, s);
        }),
        ("wheel", |ui, r, s| {
            let _ = Wheel::new("v")
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), r, s);
        }),
    ];
    for (name, show) in views {
        let seen = RefCell::default();
        let st = RefCell::new(RadialState::default());
        let s = tour(&seen, |ui| show(ui, &model(), &mut st.borrow_mut()));
        let out = s.frame(vec![]);
        assert!(out.has_text("50 мс"), "{name}: {:?}", out.texts());
        assert!(!out.has_text("50"), "{name}: число рядом с текстом");
        let step = node(&out, "step").1;
        assert_eq!(step.value(), Some("50 мс"), "{name}");
        assert_eq!(step.numeric_value(), Some(50.0), "{name}");
        assert_eq!(node(&out, "gauge").1.value(), Some("3 ГБ"), "{name}");
        assert_eq!(node(&out, "unknown").1.value(), None, "{name}");
        let out = s.hover("gauge");
        assert!(out.has_text("3 ГБ"), "{name}: {:?}", out.texts());
        assert!(!out.has_text("40 %"), "{name}: {:?}", out.texts());
        s.hover("unknown");
        assert!(!seen.borrow().has("не видно"), "{name}");
    }
}

/// Дети: чипы, соты, плитки, ряд веера и список класса `Tiny`.
#[test]
fn value_text_replaces_the_number_in_children() {
    let model = || {
        Radial::<u32>::new().node(
            Node::container("box")
                .id("box")
                .child(
                    Child::stepper("step", 50.0, 0.0..=100.0, 5.0)
                        .id("s")
                        .value_text("50 мс"),
                )
                .child(Child::gauge("gauge", 0.4).id("g").value_text("3 ГБ")),
        )
    };
    for (d, want) in [(480.0, Class::Full), (170.0, Class::Tiny)] {
        let seen = RefCell::default();
        let st = RefCell::new(RadialState::default());
        let s = tour(&seen, |ui| {
            let out = Orbit::new("c").size(Size::Fixed(d)).show_in(
                ui,
                square(),
                &model(),
                &mut st.borrow_mut(),
            );
            assert_eq!(out.class, want);
        });
        s.act("box", Action::Expand);
        let out = s.frame(vec![]);
        for t in ["50 мс", "3 ГБ"] {
            assert!(out.has_text(t), "{d}: {:?}", out.texts());
        }
        assert!(!out.has_text("40 %"), "{d}: {:?}", out.texts());
    }
    let seen = RefCell::default();
    let st = RefCell::new(RadialState::default());
    let s = tour(&seen, |ui| {
        let _ = HexOrbit::new("c").size(Size::Fixed(480.0)).show_in(
            ui,
            square(),
            &model(),
            &mut st.borrow_mut(),
        );
    });
    s.act("box", Action::Expand);
    let out = s.frame(vec![]);
    assert!(
        out.has_text("50 мс") && out.has_text("3 ГБ"),
        "{:?}",
        out.texts()
    );
}

/// Сочетание в строке состояния — только по просьбе и только работающее.
#[test]
fn shortcut_hint_is_opt_in_and_honest() {
    let model = Radial::new()
        .node(
            Node::new("save", 1)
                .id("save")
                .hint("в файл")
                .shortcut(CTRL_S),
        )
        .node(Node::new("bare", 2).id("bare").shortcut(CTRL_S))
        .node(
            Node::new("wipe", 3)
                .id("wipe")
                .hint("навсегда")
                .shortcut(CTRL_S)
                .hold_to_confirm(Duration::from_millis(300)),
        );
    for (keys, hints, save, bare) in [
        (true, true, "в файл · Ctrl+S", Some("Ctrl+S")),
        (true, false, "в файл", None),
        (false, true, "в файл", None),
    ] {
        let seen = RefCell::default();
        let st = RefCell::new(RadialState::default());
        let s = tour(&seen, |ui| {
            let _ = Orbit::new("h")
                .shortcuts(keys)
                .shortcut_hints(hints)
                .size(Size::Fixed(480.0))
                .show_in(ui, square(), &model, &mut st.borrow_mut());
        });
        assert!(s.hover("save").has_text(save), "{keys} {hints}");
        let out = s.hover("bare");
        assert_eq!(out.has_text("Ctrl+S"), bare.is_some(), "{keys} {hints}");
        assert!(s.hover("wipe").has_text("навсегда"), "{keys} {hints}");
    }
}
