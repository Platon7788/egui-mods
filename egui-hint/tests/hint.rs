//! Тесты `egui-hint` через `egui_test_rig`: задержка и уход курсора,
//! подавление при зажатой кнопке, цвета скина, кэш, простой, ширина,
//! положение `HintAt`.

use std::cell::Cell;
use std::time::Duration;

use egui::{Color32, Event, Id, Pos2, Rect, RectAlign, Sense, Vec2, pos2, vec2};
use egui_hint::{Hint, HintAt, HintCache, HintExt, HintOptions};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_test_rig::{FrameOutput, Rig, ev};

const SCREEN: Vec2 = Vec2::new(800.0, 600.0);
const NONE: egui::Modifiers = egui::Modifiers::NONE;

fn rig() -> Rig {
    let rig = Rig::new(SCREEN).dt(0.1).warmed_up();
    let _ = rig.frame(vec![], |_| {});
    rig
}

/// Скин с заведомо различимыми цветами.
fn skin() -> OverlaySkin {
    OverlaySkin {
        bg: Color32::from_rgb(11, 22, 33),
        fg: Color32::from_rgb(250, 240, 230),
        fg_dim: Color32::from_rgb(120, 130, 140),
        warn: Color32::from_rgb(240, 160, 10),
        border: Color32::from_rgb(70, 80, 90),
        field_bg: Color32::from_rgb(44, 55, 66),
        ..OverlaySkin::dark()
    }
}

fn hint() -> Hint {
    Hint::new()
        .title("Tip title")
        .text("Tip text")
        .dim("Tip dim")
        .warning("Tip warning")
        .kbd("Ctrl+K")
        .take()
}

fn moved(pos: Pos2) -> Vec<Event> {
    vec![Event::PointerMoved(pos)]
}

/// Один кадр с виджетом `Sense::click` (при нажатии egui считает «наведённым» только его) и подсказкой по наведению.
fn widget_frame(
    rig: &Rig,
    events: Vec<Event>,
    skin: &OverlaySkin,
    opts: &HintOptions,
    hint: &Hint,
    rect: &Cell<Rect>,
) -> FrameOutput {
    rig.frame(events, |ui| {
        let (r, resp) = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
        rect.set(r);
        resp.hint_opts(skin, opts, hint);
    })
}

fn shown(out: &FrameOutput) -> bool {
    out.has_text("Tip title")
}

/// Прогрев раскладки: виджет в `rect`, указателя нет.
fn layout(rig: &Rig, skin: &OverlaySkin, rect: &Cell<Rect>) {
    for _ in 0..2 {
        let _ = widget_frame(rig, vec![], skin, &HintOptions::default(), &hint(), rect);
    }
}

#[test]
fn hint_appears_after_delay_and_goes_away_on_leave() {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    layout(&rig, &skin, &rect);
    let delay = f64::from(rig.ctx().global_style().interaction.tooltip_delay);
    let inside = rect.get().center();
    let opts = HintOptions::default();
    let h = hint();

    let t0 = rig.time();
    let first = widget_frame(&rig, moved(inside), &skin, &opts, &h, &rect);
    assert!(!shown(&first), "подсказка в первом кадре наведения");

    let mut appeared = None;
    for _ in 0..20 {
        let out = widget_frame(&rig, vec![], &skin, &opts, &h, &rect);
        if shown(&out) {
            appeared = Some(rig.time() - t0);
            break;
        }
    }
    let appeared = appeared.expect("подсказка так и не появилась");
    assert!(
        appeared >= delay - 1e-6,
        "появилась через {appeared} с, раньше tooltip_delay {delay}"
    );

    // Уход курсора.
    let _ = widget_frame(&rig, moved(pos2(700.0, 500.0)), &skin, &opts, &h, &rect);
    let mut out = FrameOutput::default();
    for _ in 0..4 {
        out = widget_frame(&rig, vec![], &skin, &opts, &h, &rect);
    }
    assert!(!shown(&out), "подсказка осталась после ухода курсора");
}

fn run_pressed(opts: &HintOptions) -> bool {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    layout(&rig, &skin, &rect);
    let inside = rect.get().center();
    let h = hint();
    let _ = widget_frame(&rig, moved(inside), &skin, opts, &h, &rect);
    let _ = widget_frame(&rig, ev::press(inside, NONE), &skin, opts, &h, &rect);
    let mut any = false;
    for _ in 0..14 {
        let out = widget_frame(&rig, vec![], &skin, opts, &h, &rect);
        any |= shown(&out);
    }
    any
}

#[test]
fn suppressed_while_pressed_by_default() {
    assert!(!run_pressed(&HintOptions::default()));
}

#[test]
fn shown_while_pressed_when_suppression_is_off() {
    assert!(run_pressed(
        &HintOptions::new().suppress_while_pressed(false)
    ));
}

#[test]
fn hint_at_is_suppressed_while_pressed_unless_disabled() {
    for (suppress, expect) in [(true, false), (false, true)] {
        let rig = rig();
        let skin = skin();
        let h = hint();
        let p = pos2(300.0, 200.0);
        let _ = rig.frame(moved(p), |_| {});
        let _ = rig.frame(ev::press(p, NONE), |_| {});
        let mut any = false;
        for _ in 0..4 {
            let out = rig.frame(vec![], |ui| {
                HintAt::pointer(Id::unique("p"))
                    .suppress_while_pressed(suppress)
                    .show(ui.ctx(), ui.layer_id(), &skin, &h);
            });
            any |= shown(&out);
        }
        assert_eq!(any, expect, "suppress_while_pressed({suppress})");
    }
}

fn open_at_pointer(
    rig: &Rig,
    skin: &OverlaySkin,
    h: &Hint,
    p: Pos2,
    w: Option<f32>,
) -> (FrameOutput, Rect) {
    let _ = rig.frame(moved(p), |_| {});
    let rect = Cell::new(Rect::NOTHING);
    let mut out = FrameOutput::default();
    for _ in 0..4 {
        out = rig.frame(vec![], |ui| {
            let mut at = HintAt::pointer(Id::unique("p"));
            if let Some(w) = w {
                at = at.max_width(w);
            }
            if let Some(r) = at.show(ui.ctx(), ui.layer_id(), skin, h) {
                rect.set(r.response.rect);
            }
        });
    }
    (out, rect.get())
}

#[test]
fn colors_follow_skin_and_style_is_untouched() {
    let rig = rig();
    let skin = skin();
    let before = rig.ctx().global_style();
    let (out, _) = open_at_pointer(&rig, &skin, &hint(), pos2(300.0, 200.0), None);
    assert!(!out.rects_with_fill(skin.bg).is_empty(), "фон не skin.bg");
    for (text, color) in [
        ("Tip title", skin.fg),
        ("Tip text", skin.fg),
        ("Tip dim", skin.fg_dim),
        ("Tip warning", skin.warn),
    ] {
        let hit = out
            .find_text(text)
            .unwrap_or_else(|| panic!("нет «{text}»"));
        let got = hit.galley.job.sections[0].format.color;
        assert_eq!(got, color, "цвет «{text}»");
    }
    assert_eq!(*before, *rig.ctx().global_style(), "скин протёк в Style");
}

#[test]
fn kbd_is_a_key_cap_inside_its_rect() {
    let rig = rig();
    let skin = skin();
    let (out, _) = open_at_pointer(&rig, &skin, &hint(), pos2(300.0, 200.0), None);
    let hit = out.find_text("Ctrl+K").expect("нет Kbd");
    assert_eq!(hit.color, skin.fg);
    let text = Rect::from_min_size(hit.pos, hit.galley.size());
    let cap = out
        .rects_with_fill(skin.field_bg)
        .into_iter()
        .find(|r| r.stroke.color == skin.border && r.rect.contains_rect(text))
        .expect("рамка клавиши с border/field_bg вокруг текста");
    assert!(cap.rect.width() > text.width() && cap.rect.height() >= text.height());
}

#[test]
fn warning_prefix_is_prepended() {
    let rig = rig();
    let skin = skin();
    let h = Hint::new().warning_prefix("!").warning("careful").take();
    let (out, _) = open_at_pointer(&rig, &skin, &h, pos2(300.0, 200.0), None);
    assert!(out.has_text("! careful"), "{:?}", out.texts());
}

#[test]
fn cache_builds_once_per_key() {
    let mut cache = HintCache::<u32>::new();
    let mut built = 0;
    for key in [1, 1, 1, 2, 2, 1] {
        let h = cache.get_or_build(key, || {
            built += 1;
            Hint::new().text(format!("k{key}")).take()
        });
        assert_eq!(h.lines()[0].text, format!("k{key}"));
    }
    assert_eq!(built, 3, "1, затем 2, затем снова 1");
    cache.clear();
    cache.get_or_build(1, || {
        built += 1;
        Hint::new()
    });
    assert_eq!(built, 4, "после clear — пересборка");
}

#[test]
fn empty_hint_is_not_shown() {
    let rig = rig();
    let skin = skin();
    let shown = Cell::new(true);
    let _ = rig.frame(moved(pos2(300.0, 200.0)), |_| {});
    let _ = rig.frame(vec![], |ui| {
        shown.set(
            HintAt::pointer(Id::unique("p"))
                .show(ui.ctx(), ui.layer_id(), &skin, &Hint::new())
                .is_some(),
        );
    });
    assert!(!shown.get());
}

#[test]
fn open_hint_requests_no_repaint_when_idle() {
    let rig = rig();
    let skin = skin();
    let h = hint();
    let _ = rig.frame(moved(pos2(300.0, 200.0)), |_| {});
    let mut delay = Duration::ZERO;
    for _ in 0..8 {
        let out = rig.frame(vec![], |ui| {
            HintAt::pointer(Id::unique("p")).show(ui.ctx(), ui.layer_id(), &skin, &h);
        });
        delay = out.repaint_delay();
    }
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn width_is_limited_by_max_width() {
    let long = "word ".repeat(200);
    let h = Hint::new().title("Tip title").text(long).take();
    for (w, limit) in [(None, 460.0), (Some(200.0), 200.0)] {
        let rig = rig();
        let skin = skin();
        let (out, rect) = open_at_pointer(&rig, &skin, &h, pos2(100.0, 100.0), w);
        assert!(shown(&out));
        assert!(rect.width() <= limit + 0.5, "{} > {limit}", rect.width());
        assert!(
            rect.width() > limit * 0.8,
            "не растянулась: {}",
            rect.width()
        );
    }
    // Мусорная ширина — запасная из метрик.
    let rig = rig();
    let skin = skin();
    let (_, rect) = open_at_pointer(&rig, &skin, &h, pos2(100.0, 100.0), Some(f32::NAN));
    assert!(rect.width() <= OverlayMetrics::default().hint_max_width + 0.5);
}

#[test]
fn hint_near_screen_edge_stays_on_screen() {
    let rig = rig();
    let skin = skin();
    let screen = rig.screen_rect();
    for p in [pos2(795.0, 595.0), pos2(2.0, 595.0), pos2(795.0, 2.0)] {
        let (out, rect) = open_at_pointer(&rig, &skin, &hint(), p, None);
        assert!(shown(&out), "нет подсказки у {p:?}");
        assert!(screen.contains_rect(rect), "{rect:?} вне экрана у {p:?}");
    }
}

#[test]
fn hint_at_pointer_is_next_to_the_pointer() {
    let rig = rig();
    let skin = skin();
    let p = pos2(300.0, 200.0);
    let (_, rect) = open_at_pointer(&rig, &skin, &hint(), p, None);
    assert!(rect.expand(12.0).contains(p), "{rect:?} далеко от {p:?}");
}

#[test]
fn hint_at_rect_sits_below_the_anchor() {
    let rig = rig();
    let skin = skin();
    let h = hint();
    let anchor = Rect::from_min_size(pos2(300.0, 200.0), vec2(80.0, 20.0));
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ =
            rig.frame(vec![], |ui| {
                if let Some(r) = HintAt::rect(Id::unique("r"), anchor, RectAlign::BOTTOM_START)
                    .show(ui.ctx(), ui.layer_id(), &skin, &h)
                {
                    rect.set(r.response.rect);
                }
            });
    }
    let r = rect.get();
    assert!((r.left() - anchor.left()).abs() < 0.5, "{r:?}");
    assert!(
        r.top() >= anchor.bottom() && r.top() <= anchor.bottom() + 8.0,
        "{r:?}"
    );
}

#[test]
fn widget_hint_requests_no_repaint_once_open_and_idle() {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    layout(&rig, &skin, &rect);
    let opts = HintOptions::default();
    let h = hint();
    let _ = widget_frame(&rig, moved(rect.get().center()), &skin, &opts, &h, &rect);
    let mut out = FrameOutput::default();
    let mut was_shown = false;
    for _ in 0..16 {
        out = widget_frame(&rig, vec![], &skin, &opts, &h, &rect);
        was_shown |= shown(&out);
    }
    assert!(was_shown && shown(&out));
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

/// Наведение на виджет, ожидание подсказки и перенос курсора внутрь неё;
/// `true` — подсказка осталась открытой.
fn stays_open_after_entering_hint(opts: &HintOptions) -> bool {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    layout(&rig, &skin, &rect);
    let h = hint();
    let hint_rect = Cell::new(Rect::NOTHING);
    let frame = |events: Vec<Event>| {
        rig.frame(events, |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
            rect.set(r);
            if let Some(out) = resp.show_hint(&skin, opts, &h) {
                hint_rect.set(out.response.rect);
            }
        })
    };
    let _ = frame(moved(rect.get().center()));
    let mut open = false;
    for _ in 0..20 {
        hint_rect.set(Rect::NOTHING);
        open = shown(&frame(vec![]));
        if open {
            break;
        }
    }
    assert!(open, "подсказка не появилась");
    let target = hint_rect.get();
    assert!(
        target.is_positive() && !rect.get().intersects(target),
        "подсказка рядом с виджетом, а не поверх: {target:?}"
    );
    let _ = frame(moved(target.center()));
    let mut out = FrameOutput::default();
    for _ in 0..6 {
        out = frame(moved(target.center()));
    }
    shown(&out)
}

#[test]
fn interactive_hint_stays_open_when_the_pointer_enters_it() {
    assert!(stays_open_after_entering_hint(
        &HintOptions::new().interactive(true)
    ));
}

#[test]
fn non_interactive_hint_closes_when_the_pointer_enters_it() {
    assert!(!stays_open_after_entering_hint(&HintOptions::default()));
}

/// Нефинитный прямоугольник `HintAt::rect` и нефинитная ширина не роняют
/// egui (`debug_assert!` на NaN) и не дают NaN-прямоугольник.
#[test]
fn hint_at_non_finite_rect_stays_finite() {
    let rig = rig();
    let skin = skin();
    let h = hint();
    let bad = Rect::from_min_max(pos2(f32::NAN, 10.0), pos2(f32::INFINITY, f32::NAN));
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            if let Some(r) = HintAt::rect(Id::unique("bad"), bad, RectAlign::BOTTOM_START)
                .max_width(f32::NAN)
                .show(ui.ctx(), ui.layer_id(), &skin, &h)
            {
                rect.set(r.response.rect);
            }
        });
    }
    let r = rect.get();
    assert!(r == Rect::NOTHING || r.is_finite(), "{r:?}");
}

/// У выключенного виджета подсказки по наведению нет (как у
/// `Response::on_hover_ui`).
#[test]
fn disabled_widget_shows_no_hint() {
    let rig = rig();
    let skin = skin();
    let h = hint();
    let rect = Cell::new(Rect::NOTHING);
    let frame = |events: Vec<Event>| {
        rig.frame(events, |ui| {
            ui.add_enabled_ui(false, |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
                rect.set(r);
                resp.hint(&skin, &h);
            });
        })
    };
    for _ in 0..2 {
        let _ = frame(vec![]);
    }
    let _ = frame(moved(rect.get().center()));
    let mut any = false;
    for _ in 0..20 {
        any |= shown(&frame(vec![]));
    }
    assert!(!any, "подсказка у выключенного виджета");
}

/// Кнопка внутри интерактивной подсказки нажимается: нажатие, начатое в
/// самой подсказке, не прячет её, хотя `suppress_while_pressed` включено
/// по умолчанию. Нажатие вне подсказки по-прежнему прячет.
#[test]
fn button_inside_interactive_hint_is_clickable() {
    let rig = rig();
    let skin = skin();
    let opts = HintOptions::new().interactive(true);
    let rect = Cell::new(Rect::NOTHING);
    let btn = Cell::new(Rect::NOTHING);
    let clicks = Cell::new(0);
    let frame = |events: Vec<Event>| {
        rig.frame(events, |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
            rect.set(r);
            let _ = resp.show_hint_ui(&skin, &opts, |ui| {
                ui.label("Tip title");
                let b = ui.button("Act");
                btn.set(b.rect);
                if b.clicked() {
                    clicks.set(clicks.get() + 1);
                }
            });
        })
    };
    for _ in 0..2 {
        let _ = frame(vec![]);
    }
    let _ = frame(moved(rect.get().center()));
    let mut open = false;
    for _ in 0..20 {
        open = shown(&frame(vec![]));
        if open {
            break;
        }
    }
    assert!(open, "подсказка не появилась");
    let target = btn.get().center();
    for _ in 0..3 {
        assert!(shown(&frame(moved(target))), "подсказка закрылась на пути");
    }
    let pressed = frame(ev::press(target, NONE));
    assert!(shown(&pressed), "нажатие внутри подсказки спрятало её");
    let _ = frame(ev::release(target, NONE));
    assert_eq!(clicks.get(), 1, "кнопка в подсказке не нажалась");

    // Нажатие снаружи (на сам виджет) — подсказка прячется.
    let w = rect.get().center();
    let _ = frame(moved(w));
    let out = frame(ev::press(w, NONE));
    assert!(!shown(&out), "нажатие вне подсказки её не спрятало");
}

/// Задержка подсказки будит таймером (`request_repaint_after` на остаток
/// задержки), а не перерисовкой каждого кадра: пока курсор неподвижен над
/// виджетом, кадров «перерисуй сразу» не больше пары (затухание скорости
/// указателя у egui), дальше — один отложенный будильник и простой.
#[test]
fn delayed_hint_wakes_by_timer_not_every_frame() {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    layout(&rig, &skin, &rect);
    let opts = HintOptions::default();
    let h = hint();
    let delay = rig.ctx().global_style().interaction.tooltip_delay;
    let _ = widget_frame(&rig, moved(rect.get().center()), &skin, &opts, &h, &rect);
    let mut immediate = 0;
    let mut timer = false;
    let mut appeared = false;
    for _ in 0..20 {
        let out = widget_frame(&rig, vec![], &skin, &opts, &h, &rect);
        if shown(&out) {
            // Первый кадр показа — проход измерения `Area` (egui просит
            // ещё кадр); простой после него проверяет
            // `widget_hint_requests_no_repaint_once_open_and_idle`.
            appeared = true;
            break;
        }
        let d = out.repaint_delay();
        if d == Duration::ZERO {
            immediate += 1;
        } else {
            assert!(d <= Duration::from_secs_f32(delay), "будильник {d:?}");
            timer = true;
        }
    }
    assert!(appeared, "подсказка не появилась");
    assert!(timer, "нет отложенного будильника задержки");
    assert!(immediate <= 2, "{immediate} кадров немедленной перерисовки");
}

/// Текст подсказки попадает в дерево AccessKit (скринридер читает её
/// строки: подсказка — обычные метки egui в своём слое).
#[test]
fn hint_lines_are_in_the_accesskit_tree() {
    let rig = Rig::new(SCREEN).dt(0.1).warmed_up().with_accesskit();
    let skin = skin();
    let h = hint();
    let _ = rig.frame(moved(pos2(300.0, 200.0)), |_| {});
    let mut out = FrameOutput::default();
    for _ in 0..4 {
        out = rig.frame(vec![], |ui| {
            HintAt::pointer(Id::unique("a11y")).show(ui.ctx(), ui.layer_id(), &skin, &h);
        });
    }
    let update = out.accesskit_update().expect("AccessKit включён");
    let has = |text: &str| {
        update
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
    };
    for text in ["Tip title", "Tip text", "Ctrl+K"] {
        assert!(has(text), "нет «{text}» в дереве AccessKit");
    }
}

// ─── Решения ревью API ──────────────────────────────────────────────────

/// Подсказка выключенного виджета: по умолчанию (`Enabled`) её нет,
/// `Disabled` и `Always` — есть; `Disabled` у включённого — нет.
#[test]
fn hint_when_controls_enabled_and_disabled_widgets() {
    use egui_hint::HintWhen;
    let run = |enabled: bool, when: HintWhen| {
        let rig = rig();
        let skin = skin();
        let h = hint();
        let rect = Cell::new(Rect::NOTHING);
        let opts = HintOptions::new().when(when);
        let scene = |ui: &mut egui::Ui| {
            let r = ui.add_enabled(enabled, egui::Button::new("btn"));
            rect.set(r.rect);
            let _ = r.hint_opts(&skin, &opts, &h);
        };
        for _ in 0..2 {
            let _ = rig.frame(vec![], scene);
        }
        let _ = rig.frame(moved(rect.get().center()), scene);
        let mut any = false;
        for _ in 0..12 {
            any |= shown(&rig.frame(vec![], scene));
        }
        any
    };
    assert!(run(true, HintWhen::Enabled));
    assert!(
        !run(false, HintWhen::Enabled),
        "выключенный: по умолчанию без подсказки"
    );
    assert!(run(false, HintWhen::Disabled), "выключенный: Disabled");
    assert!(run(false, HintWhen::Always), "выключенный: Always");
    assert!(!run(true, HintWhen::Disabled), "включённый: Disabled");
}

/// `HintExt` цепочечный: ответ виджета возвращается дальше — клик по
/// кнопке с подсказкой виден вызывающему.
#[test]
fn hint_ext_chains_and_keeps_the_response() {
    let rig = rig();
    let skin = skin();
    let clicks = Cell::new(0);
    let rect = Cell::new(Rect::NOTHING);
    let scene = |ui: &mut egui::Ui| {
        let r = ui
            .button("Save")
            .hint(&skin, Hint::new().title("Save").kbd("Ctrl+S"));
        rect.set(r.rect);
        if ui.button("Open").hint_text(&skin, "Open a file").clicked() || r.clicked() {
            clicks.set(clicks.get() + 1);
        }
    };
    for _ in 0..2 {
        let _ = rig.frame(vec![], scene);
    }
    let _ = rig.frame(ev::click(rect.get().center(), NONE), scene);
    assert_eq!(clicks.get(), 1);
}

/// `hint_text` показывает текст цветом `skin.fg`.
#[test]
fn hint_text_shows_text_in_skin_color() {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let scene = |ui: &mut egui::Ui| {
        let (r, resp) = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
        rect.set(r);
        let _ = resp.hint_text(&skin, "plain tip");
    };
    for _ in 0..2 {
        let _ = rig.frame(vec![], scene);
    }
    let _ = rig.frame(moved(rect.get().center()), scene);
    // Подсказка egui появляется плавно: ждём полной непрозрачности.
    let mut out = FrameOutput::default();
    for _ in 0..30 {
        out = rig.frame(vec![], scene);
    }
    assert_eq!(out.find_text("plain tip").map(|t| t.color), Some(skin.fg));
}

/// `max_text_width` — ширина текста: наружная = текст + отступ и обводка
/// скина (`OverlayMetrics::outer_width`); ширины подсказки согласованы.
#[test]
fn max_text_width_adds_the_frame() {
    let long = "word ".repeat(200);
    let h = Hint::new().text(long).take();
    let rig = rig();
    let skin = skin();
    let m = OverlayMetrics::default();
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..3 {
        let _ = rig.frame(vec![], |ui| {
            if let Some(r) = HintAt::rect(
                Id::unique("tw"),
                Rect::from_min_size(pos2(50.0, 50.0), vec2(10.0, 10.0)),
                RectAlign::BOTTOM_START,
            )
            .max_text_width(300.0)
            .show(ui.ctx(), ui.layer_id(), &skin, &h)
            {
                rect.set(r.response.rect);
            }
        });
    }
    // Текст переносится по словам: ширина не больше предела, но заметно
    // больше 300 — к ширине текста прибавлена рамка (у `max_width(300)`
    // наружная была бы ≤ 300).
    let w = rect.get().width();
    let outer = m.outer_width(300.0);
    assert!(w <= outer + 0.5 && w > 300.5, "{w} вне (300, {outer}]");
}

/// `HintAt::rect` в слое с трансформацией: прямоугольник — в координатах
/// слоя, подсказка — у его экранного образа.
#[test]
fn hint_at_rect_applies_the_layer_transform() {
    let rig = rig();
    let skin = skin();
    let h = hint();
    let area = Id::unique("hint-moved-layer");
    rig.ctx().set_transform_layer(
        egui::LayerId::new(egui::Order::Middle, area),
        egui::emath::TSTransform::from_translation(vec2(200.0, 100.0)),
    );
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..3 {
        let _ = rig.frame(vec![], |ui| {
            egui::Area::new(area)
                .order(egui::Order::Middle)
                .fixed_pos(Pos2::ZERO)
                .show(ui.ctx(), |ui| {
                    let anchor = Rect::from_min_size(pos2(10.0, 10.0), vec2(50.0, 20.0));
                    if let Some(r) = HintAt::rect(Id::unique("tr"), anchor, RectAlign::BOTTOM_START)
                        .show(ui.ctx(), ui.layer_id(), &skin, &h)
                    {
                        rect.set(r.response.rect);
                    }
                });
        });
    }
    let r = rect.get();
    // Нижний край экранного якоря — y = 130, левый — x = 210 (+ зазор 4).
    assert!((r.left() - 210.0).abs() < 1.0, "{r:?}");
    assert!(r.top() >= 130.0 && r.top() < 140.0, "{r:?}");
}

/// Буфер: `clear` очищает строки, шрифт и префикс остаются; префикс
/// приписывается при сборке (`push`), а не при показе.
#[test]
fn hint_buffer_clear_keeps_font_and_prefix() {
    use egui_hint::{HintFont, HintKind};
    let mut h = Hint::new();
    h.font(HintFont::MonoTitle).warning_prefix("!").warning("a");
    assert_eq!(h.lines[0].text, "! a");
    h.clear();
    assert!(h.is_empty());
    h.push(HintKind::Warning, "b").text("c");
    assert_eq!(h.lines[0].text, "! b");
    assert_eq!(h.lines[1].text, "c");
    let owned = h.take();
    assert!(h.is_empty() && owned.lines().len() == 2);
}

/// `HintFont::MonoTitle` — моноширинный только заголовок.
#[test]
fn mono_title_font_only_affects_the_title() {
    let rig = rig();
    let skin = skin();
    let h = Hint::new()
        .font(egui_hint::HintFont::MonoTitle)
        .title("Tip title")
        .text("Tip text")
        .take();
    let p = pos2(300.0, 200.0);
    let _ = rig.frame(moved(p), |_| {});
    let mut out = FrameOutput::default();
    for _ in 0..3 {
        out = rig.frame(vec![], |ui| {
            let _ = HintAt::pointer(Id::unique("mono")).show(ui.ctx(), ui.layer_id(), &skin, &h);
        });
    }
    let family = |needle: &str| {
        out.flat().into_iter().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == needle => t
                .galley
                .job
                .sections
                .first()
                .map(|s| s.format.font_id.family.clone()),
            _ => None,
        })
    };
    assert_eq!(family("Tip title"), Some(egui::FontFamily::Monospace));
    assert_eq!(family("Tip text"), Some(egui::FontFamily::Proportional));
}

/// `HintCache::get`/`insert`.
#[test]
fn hint_cache_get_and_insert() {
    let mut cache = HintCache::<u8>::new();
    assert!(cache.get(&1).is_none());
    let _ = cache.insert(1, Hint::new().text("one").take());
    assert_eq!(cache.get(&1).map(|h| h.lines[0].text.as_str()), Some("one"));
    assert!(cache.get(&2).is_none());
    let _ = cache.insert(2, Hint::new().text("two").take());
    assert!(cache.get(&1).is_none(), "вытеснена прежняя");
}

/// `HoverDelay`: до задержки — не готово и одна отложенная перерисовка на
/// остаток; после — готово и в простое перерисовок нет; смена ключа сразу
/// после показанной подсказки — без задержки (grace time egui).
#[test]
fn hover_delay_waits_once_then_idles_and_honours_grace() {
    use egui_hint::HoverDelay;
    let rig = rig();
    let skin = skin();
    let h = hint();
    let mut delay = HoverDelay::<u8>::new().with_delay(0.5);
    let key = Cell::new(Some(1u8));
    let frame = |delay: &mut HoverDelay<u8>| {
        let ready = Cell::new(false);
        let out = rig.frame(vec![], |ui| {
            let r = delay.update(ui.ctx(), key.get());
            ready.set(r);
            if r {
                let _ = HintAt::pointer(Id::unique("hd")).show(ui.ctx(), ui.layer_id(), &skin, &h);
            }
        });
        (ready.get(), out.repaint_delay())
    };
    // Указатель в окне, ввод улёгся.
    let _ = rig.frame(moved(pos2(300.0, 200.0)), |_| {});
    let _ = rig.frame(vec![], |_| {});
    // dt = 0.1: первый кадр — отсчёт, будильник ≈ 0.5 с.
    let (ready, wake) = frame(&mut delay);
    assert!(!ready);
    assert!(
        (wake.as_secs_f64() - 0.5).abs() < 0.05,
        "будильник {wake:?} вместо остатка задержки"
    );
    let mut became = None;
    for i in 0..10 {
        let (ready, _) = frame(&mut delay);
        if ready {
            became = Some(i);
            break;
        }
    }
    assert!(became.is_some(), "подсказка так и не готова");
    // Готова и показана: в простое без перерисовок (кроме ввода `moved`).
    let mut idle = Duration::ZERO;
    for _ in 0..4 {
        let ready = Cell::new(false);
        let out = rig.frame(vec![], |ui| {
            ready.set(delay.update(ui.ctx(), key.get()));
            let _ = HintAt::pointer(Id::unique("hd")).show(ui.ctx(), ui.layer_id(), &skin, &h);
        });
        assert!(ready.get());
        idle = out.repaint_delay();
    }
    assert_eq!(idle, Duration::MAX, "готовая подсказка просит перерисовок");
    // Другой ключ сразу после показа — без задержки.
    key.set(Some(2));
    let (ready, _) = frame(&mut delay);
    assert!(ready, "grace time: новая подсказка без задержки");
    // Ничего не наведено — сброс.
    key.set(None);
    let (ready, wake) = frame(&mut delay);
    assert!(!ready && delay.key().is_none());
    let _ = wake;
}

// --- `HintOptions::on_focus`: подсказка по клавиатурному фокусу ---

/// Два виджета `Sense::click` (Tab переводит фокус на первый) с подсказкой на первом.
fn focus_frame(
    rig: &Rig,
    events: Vec<Event>,
    skin: &OverlaySkin,
    on_focus: bool,
    rect: &Cell<Rect>,
) -> FrameOutput {
    let opts = HintOptions::new().on_focus(on_focus);
    let h = hint();
    rig.frame(events, |ui| {
        let (r, first) = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
        rect.set(r);
        first.hint_opts(skin, &opts, &h);
        let _ = ui.allocate_exact_size(vec2(120.0, 40.0), Sense::click());
    })
}

/// Кадры без ввода, пока подсказка не покажется (не более `max`); `Some(кадров)`.
fn wait_shown(
    rig: &Rig,
    skin: &OverlaySkin,
    on_focus: bool,
    rect: &Cell<Rect>,
    max: usize,
) -> Option<usize> {
    (0..max).find(|_| shown(&focus_frame(rig, vec![], skin, on_focus, rect)))
}

fn focus_rig(skin: &OverlaySkin, rect: &Cell<Rect>) -> Rig {
    let rig = rig();
    for _ in 0..2 {
        let _ = focus_frame(&rig, vec![], skin, true, rect);
    }
    rig
}

#[test]
fn tab_focus_shows_hint_after_delay_then_idles() {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let rig = focus_rig(&skin, &rect);
    let out = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, true, &rect);
    assert!(!shown(&out), "подсказка раньше задержки");
    assert!(
        out.repaint_delay() < Duration::MAX,
        "нет будильника задержки"
    );
    let frames = wait_shown(&rig, &skin, true, &rect, 40).expect("подсказка не появилась");
    assert!(frames >= 2, "слишком рано: кадр {frames}");
    // Ниже виджета.
    let hit = focus_frame(&rig, vec![], &skin, true, &rect);
    let tip = hit.find_text("Tip title").expect("подсказка видна");
    assert!(
        tip.pos.y >= rect.get().bottom(),
        "подсказка не под виджетом"
    );
    // Простой: после показа нет перерисовок.
    let mut out = FrameOutput::default();
    for _ in 0..12 {
        out = focus_frame(&rig, vec![], &skin, true, &rect);
    }
    assert!(shown(&out));
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn focus_hint_is_off_by_default() {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let rig = focus_rig(&skin, &rect);
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, false, &rect);
    assert_eq!(wait_shown(&rig, &skin, false, &rect, 30), None);
}

#[test]
fn mouse_click_focus_shows_no_hint() {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let rig = focus_rig(&skin, &rect);
    let c = rect.get().center();
    let _ = focus_frame(&rig, moved(c), &skin, true, &rect);
    let _ = focus_frame(&rig, ev::click(c, NONE), &skin, true, &rect);
    // Курсор уходит: остаётся только фокус, полученный нажатием.
    let _ = focus_frame(&rig, vec![Event::PointerGone], &skin, true, &rect);
    assert_eq!(wait_shown(&rig, &skin, true, &rect, 30), None);
}

#[test]
fn typing_dismisses_focus_hint_until_next_focus() {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let rig = focus_rig(&skin, &rect);
    // Ввод до задержки гасит.
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, true, &rect);
    let _ = focus_frame(&rig, ev::text("a"), &skin, true, &rect);
    assert_eq!(wait_shown(&rig, &skin, true, &rect, 30), None);
    // Новое получение фокуса возвращает подсказку; Tab и Shift+Tab не гасят.
    let shift = egui::Modifiers::SHIFT;
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, true, &rect);
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, shift), &skin, true, &rect);
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, true, &rect);
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, shift), &skin, true, &rect);
    assert!(wait_shown(&rig, &skin, true, &rect, 40).is_some());
    // Показанную подсказку гасит ввод текста.
    let out = focus_frame(&rig, ev::text("b"), &skin, true, &rect);
    assert!(!shown(&out));
    assert_eq!(wait_shown(&rig, &skin, true, &rect, 10), None);
}

#[test]
fn hover_and_focus_give_one_hint() {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let rig = focus_rig(&skin, &rect);
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, true, &rect);
    let _ = focus_frame(&rig, moved(rect.get().center()), &skin, true, &rect);
    let mut count = 0;
    for _ in 0..40 {
        let out = focus_frame(&rig, vec![], &skin, true, &rect);
        count = out
            .texts()
            .iter()
            .filter(|t| t.as_str() == "Tip title")
            .count();
        if count > 0 {
            break;
        }
    }
    assert_eq!(count, 1);
    for _ in 0..8 {
        let out = focus_frame(&rig, vec![], &skin, true, &rect);
        assert_eq!(
            out.texts()
                .iter()
                .filter(|t| t.as_str() == "Tip title")
                .count(),
            1
        );
    }
}

/// Ревью этапа 12: состояние фокуса ведётся и пока открыта подсказка по
/// наведению — ввод при наведённом указателе гасит подсказку по фокусу, и
/// после ухода указателя она не возвращается.
#[test]
fn typing_while_hovered_dismisses_focus_hint() {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let rig = focus_rig(&skin, &rect);
    let _ = focus_frame(&rig, ev::key(egui::Key::Tab, NONE), &skin, true, &rect);
    let _ = focus_frame(&rig, moved(rect.get().center()), &skin, true, &rect);
    assert!(
        wait_shown(&rig, &skin, true, &rect, 40).is_some(),
        "наведение"
    );
    let _ = focus_frame(&rig, ev::text("a"), &skin, true, &rect);
    let _ = focus_frame(&rig, vec![Event::PointerGone], &skin, true, &rect);
    assert_eq!(wait_shown(&rig, &skin, true, &rect, 30), None);
}
