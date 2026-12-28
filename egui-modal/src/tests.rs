//! Тесты `egui-modal`: кадры гоняются через стенд `egui_test_rig`
//! (`Context::run_ui` с синтетическим вводом). egui может перерисовать кадр
//! вторым проходом (`request_discard`), и события достаются только
//! первому — поэтому исходы копятся `|=`.

use super::*;
use egui::{Modifiers, Pos2, Rect};
use egui_mods_core::color::contrast_ratio;
use egui_test_rig::{Rig, ev};

/// Экран тестов.
const SCREEN: Vec2 = Vec2::new(800.0, 600.0);

/// Кадр 800×600 с событиями, без времени (`RawInput::time = None`).
fn frame(ctx: &Context, events: Vec<Event>, f: impl FnMut(&mut Ui)) {
    let _ = Rig::with_context(ctx.clone(), SCREEN)
        .untimed()
        .frame(events, f);
}

/// Нажатие клавиши с явным флагом автоповтора (`ev::key_event` всегда
/// `repeat = false`).
fn key_ev(k: Key, repeat: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers,
    }
}

/// Нажатие и отпускание в одном кадре (иначе egui сочтёт следующее
/// нажатие автоповтором).
fn key(k: Key) -> Vec<Event> {
    ev::key(k, Modifiers::NONE)
}

fn key_up(k: Key) -> Event {
    ev::key_event(k, false, Modifiers::NONE)
}

/// Движение в `pos` и нажатие (`pressed`) или отпускание основной кнопки.
fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
    if pressed {
        ev::press(pos, Modifiers::NONE)
    } else {
        ev::release(pos, Modifiers::NONE)
    }
}

fn card_id(salt: &str) -> Id {
    crate::card_id(base_id(salt))
}

fn area_rect(ctx: &Context, salt: &str) -> Rect {
    ctx.memory(|m| m.area_rect(card_id(salt)))
        .expect("карточка нарисована")
}

/// Исходы за кадр (с учётом второго прохода).
#[derive(Default)]
struct Seen {
    action: Option<ModalAction>,
    primary: bool,
    cancel: bool,
}

impl Seen {
    fn note<R>(&mut self, o: &ModalOutcome<R>) {
        if o.action.is_some() {
            self.action = o.action;
        }
        self.primary |= o.action == Some(ModalAction::Primary);
        self.cancel |= o.action.is_some_and(ModalAction::is_cancel);
    }
}

fn ok_body(ui: &mut Ui, m: &mut ModalMediator) {
    let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
}

/// Прогреть модалку `salt` (кадр открытия глух к клавишам).
fn warm(ctx: &Context, open: &mut bool, salt: &str) {
    for _ in 0..3 {
        frame(ctx, vec![], |ui| {
            let _ = Modal::new(salt).open(open).show(ui.ctx(), ok_body);
        });
    }
}

// ─── Тема и раскладка ────────────────────────────────────────────────

#[test]
fn theme_defaults_follow_visuals() {
    let mut v = egui::Visuals::dark();
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(0x47, 0x6B, 0xA2, 70);
    v.error_fg_color = Color32::from_rgb(0xC0, 0x60, 0x58);
    let t = ModalTheme::from_visuals(&v);
    let [r, g, b, a] = t.primary.to_array();
    assert_eq!(a, 255, "акцент кнопки непрозрачен");
    for (got, want) in [(r, 0x47), (g, 0x6B), (b, 0xA2)] {
        assert!(
            got.abs_diff(want) <= 2,
            "акцент восстановлен: {:?}",
            t.primary
        );
    }
    assert_eq!(t.danger, v.error_fg_color);
    assert_eq!(t.default_fill, v.widgets.inactive.weak_bg_fill);
    assert_eq!(t.card_fill, v.window_fill);
    assert_eq!(t.close, CLOSE_RED);
}

#[test]
fn button_ink_meets_wcag_on_egui_defaults() {
    for v in [egui::Visuals::dark(), egui::Visuals::light()] {
        let t = ModalTheme::from_visuals(&v);
        for kind in [ButtonKind::Default, ButtonKind::Primary, ButtonKind::Danger] {
            let c = t.button_colors(kind);
            for (state, bg) in [("покой", c.fill), ("hover", c.hover)] {
                let r = contrast_ratio(c.ink, bg);
                assert!(r >= 4.5, "{kind:?} ({state}): {r:.2}");
            }
        }
        for icon in [
            ModalIcon::Info,
            ModalIcon::Success,
            ModalIcon::Warning,
            ModalIcon::Error,
            ModalIcon::Question,
        ] {
            let (bg, fg) = t.icon_colors(icon);
            assert!(contrast_ratio(fg, bg) >= 3.0, "глиф {icon:?}");
        }
    }
}

#[test]
fn long_button_labels_are_not_clipped() {
    let ctx = Context::default();
    let theme = ModalTheme::from_visuals(&egui::Visuals::dark());
    let mut widths: Vec<f32> = Vec::new();
    frame(&ctx, vec![], |ui| {
        widths.clear();
        let mut actions = Actions::default();
        for label in ["OK", "Не сохранять и выйти"] {
            let r = ButtonHandle::new(
                ui,
                &mut actions,
                &theme,
                false,
                label.to_owned(),
                ButtonKind::Default,
            )
            .plain();
            widths.push(r.rect.width());
        }
    });
    assert_eq!(widths[0], BUTTON_MIN_W, "короткая подпись — минимум 75 px");
    assert!(widths[1] > BUTTON_MIN_W, "длинная расширяет: {}", widths[1]);
}

#[test]
fn card_size_is_sanitized() {
    assert_eq!(card_width(380.0, 560.0, 1920.0), 380.0);
    assert_eq!(card_width(900.0, 560.0, 1920.0), 560.0, "max_width");
    assert_eq!(card_width(380.0, 560.0, 300.0), 300.0 - CARD_MARGIN * 2.0);
    assert_eq!(card_width(380.0, 560.0, 10.0), CARD_MIN_W, "не в ноль");
    assert_eq!(
        card_width(f32::NAN, 560.0, 1920.0),
        560.0,
        "NaN не протекает"
    );

    let cap = 600.0 - CARD_MARGIN * 2.0;
    assert_eq!(card_max_height(None, 600.0), cap);
    assert_eq!(card_max_height(Some(300.0), 600.0), 300.0);
    assert_eq!(card_max_height(Some(5000.0), 600.0), cap, "не выше экрана");
    assert_eq!(card_max_height(Some(f32::NAN), 600.0), cap);
    assert_eq!(card_max_height(Some(f32::INFINITY), 600.0), cap);
    assert_eq!(card_max_height(Some(-1.0), 600.0), CARD_MIN_H);
    assert_eq!(card_max_height(None, f32::NAN), CARD_MIN_H);
}

#[test]
fn bad_max_height_does_not_panic_and_fits() {
    for (i, h) in [f32::NAN, -1.0, 0.0, f32::INFINITY, 10.0]
        .into_iter()
        .enumerate()
    {
        let ctx = Context::default();
        let mut open = true;
        let salt = format!("mh{i}");
        for _ in 0..3 {
            frame(&ctx, vec![], |ui| {
                let _ = Modal::new(salt.as_str())
                    .title("T")
                    .icon(ModalIcon::Info)
                    .max_height(h)
                    .open(&mut open)
                    .show(ui.ctx(), |ui, m| {
                        ui.label("тело");
                        ok_body(ui, m);
                    });
            });
        }
        let r = area_rect(&ctx, &salt);
        assert!(r.is_finite(), "max_height={h}: {r:?}");
        assert!(
            r.top() >= -0.5 && r.bottom() <= 600.5,
            "max_height={h}: {r:?}"
        );
    }
}

#[test]
fn greedy_content_does_not_grow_the_card() {
    let ctx = Context::default();
    let mut open = true;
    let mut heights = Vec::new();
    for _ in 0..6 {
        let mut h = 0.0;
        frame(&ctx, vec![], |ui| {
            let out = Modal::new("grow").open(&mut open).show(ui.ctx(), |ui, _m| {
                let avail = ui.available_height();
                ui.set_min_height(avail.min(2000.0));
                avail
            });
            h = out.value.unwrap_or(0.0);
        });
        heights.push(area_rect(&ctx, "grow").height());
        let _ = h;
    }
    let last = *heights.last().unwrap();
    let prev = heights[heights.len() - 2];
    assert!((last - prev).abs() < 0.5, "высота сошлась: {heights:?}");
    assert!(last <= 600.0, "карточка не выше экрана: {heights:?}");
}

#[test]
fn tall_content_scrolls_and_footer_stays_visible() {
    let ctx = Context::default();
    let mut open = true;
    let mut ok_rect = Rect::NOTHING;
    let body = |ui: &mut Ui, m: &mut ModalMediator| -> Rect {
        for i in 0..60 {
            ui.label(format!("строка {i}"));
        }
        let mut r = Rect::NOTHING;
        m.footer(
            |_, _| {},
            |ui, s| {
                r = s.button(ui, "Ок", ButtonKind::Primary).primary().rect;
            },
        );
        r
    };
    for _ in 0..4 {
        frame(&ctx, vec![], |ui| {
            ok_rect = Modal::new("tall")
                .title("Т")
                .open(&mut open)
                .show(ui.ctx(), body)
                .value
                .unwrap_or(Rect::NOTHING);
        });
    }
    let card = area_rect(&ctx, "tall");
    assert!(
        card.top() >= 0.0 && card.bottom() <= 600.0,
        "карточка в экране: {card:?}"
    );
    assert!(
        card.contains_rect(ok_rect),
        "футер внутри карточки: {ok_rect:?} в {card:?}"
    );

    // Кнопка футера кликабельна (не перекрыта прокруткой).
    let mut seen = Seen::default();
    for ev in [
        pointer(ok_rect.center(), true),
        pointer(ok_rect.center(), false),
    ] {
        frame(&ctx, ev, |ui| {
            let o = Modal::new("tall")
                .title("Т")
                .open(&mut open)
                .show(ui.ctx(), body);
            seen.note(&o);
        });
    }
    assert_eq!(seen.action, Some(ModalAction::Primary));
}

/// Низкий экран: тело ниже 64 px (умолчание `min_scrolled_height` у
/// egui) — раскладка футера сходится за один кадр, дальше проход один,
/// карточка и футер в экране. Раньше проход отбрасывался каждый кадр, а
/// карточка вылезала за верх экрана.
#[test]
fn short_screen_footer_converges_without_discard_loop() {
    for h in [200.0_f32, 160.0] {
        let ctx = Context::default();
        let mut open = true;
        let mut passes = Vec::new();
        let mut ok_rect = Rect::NOTHING;
        for _ in 0..4 {
            let mut n = 0;
            let _ = Rig::with_context(ctx.clone(), Vec2::new(800.0, h))
                .untimed()
                .frame(vec![], |ui| {
                    let o =
                        Modal::new("short")
                            .title("Т")
                            .open(&mut open)
                            .show(ui.ctx(), |ui, m| {
                                n += 1;
                                for i in 0..40 {
                                    ui.label(format!("строка {i}"));
                                }
                                let mut r = Rect::NOTHING;
                                m.footer(
                                    |_, _| {},
                                    |ui, s| {
                                        r = s.button(ui, "Ок", ButtonKind::Primary).primary().rect;
                                    },
                                );
                                r
                            });
                    ok_rect = o.value.unwrap_or(Rect::NOTHING);
                });
            passes.push(n);
        }
        assert_eq!(
            &passes[1..],
            [1, 1, 1],
            "h={h}: проходов по кадрам {passes:?}"
        );
        let card = area_rect(&ctx, "short");
        assert!(
            card.top() >= 0.0 && card.bottom() <= h,
            "h={h}: карточка в экране: {card:?}"
        );
        assert!(
            card.contains_rect(ok_rect),
            "h={h}: футер внутри карточки: {ok_rect:?} в {card:?}"
        );
    }
}

/// Тело короче доступной высоты: после первого кадра — один проход на
/// кадр. Раньше `inner_rect` прокрутки (до `auto_shrink`) давал «сдвиг»
/// каждый кадр, и каждый кадр с открытой модалкой считался дважды.
#[test]
fn short_body_footer_one_pass_per_frame() {
    let ctx = Context::default();
    let mut open = true;
    let rig = Rig::with_context(ctx.clone(), SCREEN);
    let mut passes = Vec::new();
    for _ in 0..4 {
        let mut n = 0;
        let _ = rig.frame(vec![], |ui| {
            let _ = Modal::new("short-body")
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    n += 1;
                    ui.label("текст");
                    m.footer(
                        |_, _| {},
                        |ui, s| {
                            let _ = s.button(ui, "Ок", ButtonKind::Primary).primary();
                        },
                    );
                });
        });
        passes.push(n);
    }
    assert_eq!(&passes[1..], [1, 1, 1], "проходов по кадрам {passes:?}");
}

/// `max_passes = 1`: второго прохода нет — сдвиг футера (выросло тело)
/// досчитывается следующим кадром по заказанной перерисовке, а не ждёт
/// ввода; сошлось — перерисовок больше нет.
#[test]
fn single_pass_footer_shift_requests_repaint() {
    use std::time::Duration;
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
    let mut open = true;
    // Один стенд на все кадры: часы идут, анимация открытия заканчивается.
    let rig = Rig::with_context(ctx.clone(), SCREEN);
    let mut run = |lines: usize| {
        rig.frame(vec![], |ui| {
            let _ = Modal::new("single")
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    for i in 0..lines {
                        ui.label(format!("строка {i}"));
                    }
                    m.footer(
                        |_, _| {},
                        |ui, s| {
                            let _ = s.button(ui, "Ок", ButtonKind::Primary).primary();
                        },
                    );
                });
        })
        .repaint_delay()
    };
    // Прогрев: анимация открытия закончилась, раскладка сошлась.
    let mut delay = run(1);
    for _ in 0..20 {
        if delay == Duration::MAX {
            break;
        }
        delay = run(1);
    }
    assert_eq!(
        delay,
        Duration::MAX,
        "прогрев: простой ({delay:?}) {:?}",
        ctx.repaint_causes()
    );
    assert_eq!(
        run(5),
        Duration::ZERO,
        "футер сдвинулся одним проходом — перерисовка заказана"
    );
    // egui после `request_repaint` даёт ещё один кадр; дальше — простой
    // (раскладка сошлась, новых заказов нет).
    let _ = run(5);
    assert_eq!(run(5), Duration::MAX, "сошлось — простой");
}

#[test]
fn long_title_wraps_within_card() {
    let ctx = Context::default();
    let mut open = true;
    let t = "Очень длинный заголовок диалога, который никак не помещается в ширину карточки \
             по умолчанию совсем";
    for _ in 0..4 {
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("lt")
                .title(t)
                .close_button(true)
                .open(&mut open)
                .show(ui.ctx(), |ui, _| ui.label("тело"));
        });
    }
    let card = area_rect(&ctx, "lt");
    assert!(
        card.width() <= 380.0 + 2.0,
        "карточка не распёрта: {card:?}"
    );
    let cross = ctx
        .read_response(close_id(card_id("lt")))
        .expect("крестик")
        .rect;
    assert!(
        card.contains_rect(cross),
        "крестик в карточке: {cross:?} в {card:?}"
    );
}

// ─── Клавиши ─────────────────────────────────────────────────────────

#[test]
fn escape_closes_and_is_consumed() {
    let ctx = Context::default();
    let mut open = true;
    warm(&ctx, &mut open, "esc");
    let mut seen = Seen::default();
    let mut leaked = false;
    frame(&ctx, key(Key::Escape), |ui| {
        let o = Modal::new("esc").open(&mut open).show(ui.ctx(), ok_body);
        seen.note(&o);
        leaked |= ui.ctx().input(|i| i.key_pressed(Key::Escape));
    });
    assert!(!open, "Esc закрывает модалку");
    assert_eq!(
        seen.action,
        Some(ModalAction::Dismissed(DismissReason::Escape))
    );
    assert!(seen.cancel && !seen.primary);
    assert!(!leaked, "Esc потреблён — код после модалки его не видит");
}

#[test]
fn escape_ignored_when_disabled() {
    let ctx = Context::default();
    let mut open = true;
    warm(&ctx, &mut open, "esc2");
    let mut leaked = false;
    frame(&ctx, key(Key::Escape), |ui| {
        let _ = Modal::new("esc2")
            .open(&mut open)
            .close_on_escape(false)
            .show(ui.ctx(), ok_body);
        leaked |= ui.ctx().input(|i| i.key_pressed(Key::Escape));
    });
    assert!(open, "close_on_escape(false) — Esc не закрывает");
    assert!(leaked, "и не потребляется");
}

#[test]
fn enter_triggers_primary_without_text_focus() {
    let ctx = Context::default();
    let mut open = true;
    warm(&ctx, &mut open, "ent");
    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        let o = Modal::new("ent").open(&mut open).show(ui.ctx(), ok_body);
        seen.note(&o);
    });
    assert_eq!(seen.action, Some(ModalAction::Primary));
    assert!(!open);
}

#[test]
fn enter_on_opening_frame_is_ignored() {
    // Тот же Enter, что открыл модалку, не должен её подтверждать.
    let ctx = Context::default();
    let mut open = false;
    frame(&ctx, vec![], |_| {});
    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            open = true;
        }
        let o = Modal::new("open-enter")
            .open(&mut open)
            .show(ui.ctx(), ok_body);
        seen.note(&o);
    });
    assert!(!seen.primary && open, "кадр открытия глух к Enter");
}

#[test]
fn held_enter_does_not_confirm_by_autorepeat() {
    // Зажатый Enter: первое нажатие открыло модалку (кадр открытия),
    // следующие — автоповтор (egui помечает их `repeat`), и подтверждать
    // они не должны: иначе зажатая клавиша проходит цепочку диалогов.
    let ctx = Context::default();
    let mut open = false;
    frame(&ctx, vec![], |_| {});
    let mut seen = Seen::default();
    for i in 0..4 {
        frame(
            &ctx,
            vec![key_ev(Key::Enter, i > 0, Modifiers::NONE)],
            |ui| {
                if i == 0 {
                    open = true;
                }
                let o = Modal::new("rep").open(&mut open).show(ui.ctx(), ok_body);
                seen.note(&o);
            },
        );
    }
    assert!(!seen.primary && open, "автоповтор не подтверждает");
    // Отпустили и нажали заново — подтверждает.
    frame(&ctx, vec![key_up(Key::Enter)], |ui| {
        let _ = Modal::new("rep").open(&mut open).show(ui.ctx(), ok_body);
    });
    frame(&ctx, key(Key::Enter), |ui| {
        let o = Modal::new("rep").open(&mut open).show(ui.ctx(), ok_body);
        seen.note(&o);
    });
    assert!(seen.primary && !open);
}

#[test]
fn enter_yields_to_focused_text_edit() {
    let ctx = Context::default();
    let mut open = true;
    let mut buf = String::new();
    let edit_id = Id::unique("modal_edit");
    let mut body = |ui: &mut Ui, m: &mut ModalMediator, focus: bool| {
        let r = ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id));
        if focus {
            r.request_focus();
        }
        ok_body(ui, m);
    };
    for i in 0..3 {
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("te")
                .open(&mut open)
                .show(ui.ctx(), |ui, m| body(ui, m, i == 2));
        });
    }
    assert!(ctx.text_edit_focused(), "поле получило фокус");
    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        let o = Modal::new("te")
            .open(&mut open)
            .show(ui.ctx(), |ui, m| body(ui, m, false));
        seen.note(&o);
    });
    assert!(
        !seen.primary && open,
        "Enter во время набора не жмёт primary"
    );
}

#[test]
fn enter_on_focused_button_clicks_that_button() {
    // Tab на «Отмена» + Enter — это отмена, а не primary.
    let ctx = Context::default();
    let mut open = true;
    let body = |ui: &mut Ui, m: &mut ModalMediator, focus: bool| {
        let c = m.button(ui, "Отмена", ButtonKind::Default).cancel();
        if focus {
            c.request_focus();
        }
        let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
    };
    for i in 0..3 {
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("fb")
                .open(&mut open)
                .show(ui.ctx(), |ui, m| body(ui, m, i == 2));
        });
    }
    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        let o = Modal::new("fb")
            .open(&mut open)
            .show(ui.ctx(), |ui, m| body(ui, m, false));
        seen.note(&o);
    });
    assert_eq!(seen.action, Some(ModalAction::Cancel));
    assert!(!seen.primary && !open);
}

#[test]
fn danger_primary_leaves_enter_to_the_app() {
    let ctx = Context::default();
    let mut open = true;
    let danger = |ui: &mut Ui, m: &mut ModalMediator| {
        let _ = m.button(ui, "Удалить", ButtonKind::Danger).primary();
    };
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("dz")
                .initial_focus(InitialFocus::None)
                .open(&mut open)
                .show(ui.ctx(), danger);
        });
    }
    let mut after = false;
    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        let o = Modal::new("dz")
            .initial_focus(InitialFocus::None)
            .open(&mut open)
            .show(ui.ctx(), danger);
        seen.note(&o);
        after |= ui.input(|i| i.key_pressed(Key::Enter));
    });
    assert!(!seen.primary && open, "Danger не подтверждается Enter'ом");
    assert!(after, "и Enter не съеден");

    // С явным разрешением — подтверждается.
    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        let o = Modal::new("dz")
            .initial_focus(InitialFocus::None)
            .enter_confirms_danger(true)
            .open(&mut open)
            .show(ui.ctx(), danger);
        seen.note(&o);
    });
    assert!(seen.primary && !open);
}

#[test]
fn click_cancel_and_enter_in_one_frame_is_cancel() {
    let ctx = Context::default();
    let mut open = true;
    let body = |ui: &mut Ui, m: &mut ModalMediator| -> Rect {
        let r = m.button(ui, "Отмена", ButtonKind::Default).cancel().rect;
        let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
        r
    };
    let mut c = Rect::NOTHING;
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            c = Modal::new("ce")
                .open(&mut open)
                .show(ui.ctx(), body)
                .value
                .unwrap_or(c);
        });
    }
    frame(&ctx, pointer(c.center(), true), |ui| {
        let _ = Modal::new("ce").open(&mut open).show(ui.ctx(), body);
    });
    let mut ev = pointer(c.center(), false);
    ev.extend(key(Key::Enter));
    let mut seen = Seen::default();
    frame(&ctx, ev, |ui| {
        let o = Modal::new("ce").open(&mut open).show(ui.ctx(), body);
        seen.note(&o);
    });
    assert_eq!(seen.action, Some(ModalAction::Cancel), "отмена побеждает");
    assert!(!seen.primary, "primary в том же кадре не сообщается");
}

#[test]
fn esc_while_typing_first_unfocuses() {
    let ctx = Context::default();
    let mut open = true;
    let mut buf = String::new();
    let eid = Id::unique("f");
    let mut body = |ui: &mut Ui, focus: bool| {
        let r = ui.add(egui::TextEdit::singleline(&mut buf).id(eid));
        if focus {
            r.request_focus();
        }
    };
    for i in 0..3 {
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("et")
                .open(&mut open)
                .show(ui.ctx(), |ui, _| body(ui, i == 2));
        });
    }
    frame(&ctx, vec![], |ui| {
        let _ = Modal::new("et")
            .open(&mut open)
            .show(ui.ctx(), |ui, _| body(ui, false));
    });
    assert!(ctx.memory(|m| m.has_focus(eid)));
    frame(&ctx, key(Key::Escape), |ui| {
        let _ = Modal::new("et")
            .open(&mut open)
            .show(ui.ctx(), |ui, _| body(ui, false));
    });
    assert!(open, "первый Esc только снимает фокус с поля");
    assert!(!ctx.memory(|m| m.has_focus(eid)));
    frame(&ctx, key(Key::Escape), |ui| {
        let _ = Modal::new("et")
            .open(&mut open)
            .show(ui.ctx(), |ui, _| body(ui, false));
    });
    assert!(!open, "второй — закрывает");
}

#[test]
fn esc_closes_popup_inside_card_first() {
    let ctx = Context::default();
    let mut open = true;
    let body = |ui: &mut Ui, _m: &mut ModalMediator| -> Rect {
        egui::ComboBox::from_id_salt("cb")
            .selected_text("выбор")
            .show_ui(ui, |ui| {
                ui.label("пункт");
            })
            .response
            .rect
    };
    let mut cb = Rect::NOTHING;
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            cb = Modal::new("pp")
                .open(&mut open)
                .show(ui.ctx(), body)
                .value
                .unwrap_or(cb);
        });
    }
    for ev in [
        pointer(cb.center(), true),
        pointer(cb.center(), false),
        vec![],
    ] {
        frame(&ctx, ev, |ui| {
            let _ = Modal::new("pp").open(&mut open).show(ui.ctx(), body);
        });
    }
    assert!(egui::Popup::is_any_open(&ctx), "список открыт");
    frame(&ctx, key(Key::Escape), |ui| {
        let _ = Modal::new("pp").open(&mut open).show(ui.ctx(), body);
    });
    frame(&ctx, vec![], |ui| {
        let _ = Modal::new("pp").open(&mut open).show(ui.ctx(), body);
    });
    assert!(open, "Esc закрыл список, а не модалку");
    assert!(!egui::Popup::is_any_open(&ctx), "список закрыт");
}

// ─── Фокус ───────────────────────────────────────────────────────────

#[test]
fn tab_cycles_only_inside_card_and_wraps() {
    let ctx = Context::default();
    let mut open = true;
    let mut ids = (Id::NULL, Id::NULL);
    let mut app = Id::NULL;
    let run = |ev: Vec<Event>, open: &mut bool, ids: &mut (Id, Id), app: &mut Id| {
        frame(&ctx, ev, |ui| {
            *app = ui.button("app").id;
            *ids = Modal::new("tab")
                .open(open)
                .show(ui.ctx(), |ui, m| {
                    let a = m.button(ui, "A", ButtonKind::Default).plain().id;
                    let b = m.button(ui, "B", ButtonKind::Default).plain().id;
                    (a, b)
                })
                .value
                .unwrap_or(*ids);
        });
    };
    let name = |f: Option<Id>, ids: (Id, Id), app: Id| match f {
        None => '-',
        Some(x) if x == ids.0 => 'A',
        Some(x) if x == ids.1 => 'B',
        Some(x) if x == app => 'P',
        _ => '?',
    };
    for _ in 0..2 {
        run(vec![], &mut open, &mut ids, &mut app);
    }
    for (label, mods) in [("Tab", Modifiers::NONE), ("Shift+Tab", Modifiers::SHIFT)] {
        let mut seq = String::new();
        for i in 0..10 {
            let ev = if i % 2 == 0 {
                vec![key_ev(Key::Tab, false, mods)]
            } else {
                vec![]
            };
            run(ev, &mut open, &mut ids, &mut app);
            seq.push(name(ctx.memory(|m| m.focused()), ids, app));
        }
        assert!(!seq.contains('P') && !seq.contains('?'), "{label}: {seq}");
        let focused: String = seq.chars().filter(|c| *c != '-').collect();
        assert!(
            focused.contains("AB") || focused.contains("BA"),
            "{label}: {seq}"
        );
        assert!(
            focused.contains("ABA")
                || focused.contains("BAB")
                || focused.contains("AAB")
                || focused.contains("BBA"),
            "{label}: цикл замыкается: {seq}"
        );
    }
    assert!(open, "Tab не закрывает и не жмёт подложку");
}

#[test]
fn tab_then_enter_never_hits_backdrop() {
    let ctx = Context::default();
    let mut open = true;
    let mut seen = Seen::default();
    for ev in [
        vec![],
        vec![],
        key(Key::Tab),
        vec![],
        key(Key::Enter),
        vec![],
    ] {
        frame(&ctx, ev, |ui| {
            let o = Modal::new("bt").open(&mut open).show(ui.ctx(), ok_body);
            seen.note(&o);
        });
    }
    assert_eq!(
        seen.action,
        Some(ModalAction::Primary),
        "Enter нажал Ок, а не фон"
    );
}

#[test]
fn focus_under_modal_is_trapped_and_does_not_block_enter() {
    let ctx = Context::default();
    let mut buf = String::new();
    let edit_id = Id::unique("under_edit");
    frame(&ctx, vec![], |ui| {
        ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id))
            .request_focus();
    });
    frame(&ctx, vec![], |ui| {
        let _ = ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id));
    });
    assert!(ctx.memory(|m| m.has_focus(edit_id)), "поле в фокусе");

    let mut open = true;
    for _ in 0..2 {
        frame(&ctx, vec![], |ui| {
            let _ = ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id));
            let _ = Modal::new("trap").open(&mut open).show(ui.ctx(), ok_body);
        });
    }
    assert!(!ctx.memory(|m| m.has_focus(edit_id)), "focus trap");

    let mut seen = Seen::default();
    frame(&ctx, key(Key::Enter), |ui| {
        let _ = ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id));
        let o = Modal::new("trap").open(&mut open).show(ui.ctx(), ok_body);
        seen.note(&o);
    });
    assert!(seen.primary && !open);
}

#[test]
fn focus_requested_before_first_show_is_kept() {
    let ctx = Context::default();
    let mut open = false;
    let mut buf = String::new();
    let eid = Id::unique("field");
    frame(&ctx, vec![], |_| {});
    frame(&ctx, vec![], |ui| {
        open = true;
        ui.ctx().memory_mut(|m| m.request_focus(eid));
    });
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("pre").open(&mut open).show(ui.ctx(), |ui, _m| {
                ui.add(egui::TextEdit::singleline(&mut buf).id(eid));
            });
        });
    }
    assert!(ctx.memory(|m| m.has_focus(eid)));
}

#[test]
fn initial_focus_goes_to_cancel_for_danger() {
    let ctx = Context::default();
    let mut open = true;
    let mut cancel = Id::NULL;
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            cancel = Modal::new("if")
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    let c = m.button(ui, "Отмена", ButtonKind::Default).cancel().id;
                    let _ = m.button(ui, "Удалить", ButtonKind::Danger).primary();
                    c
                })
                .value
                .unwrap_or(cancel);
        });
    }
    assert_eq!(ctx.memory(|m| m.focused()), Some(cancel), "Auto → «Отмена»");

    let ctx = Context::default();
    let mut primary = Id::NULL;
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            primary = Modal::new("if2")
                .initial_focus(InitialFocus::Primary)
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    let _ = m.button(ui, "Отмена", ButtonKind::Default).cancel();
                    m.button(ui, "Ок", ButtonKind::Primary).primary().id
                })
                .value
                .unwrap_or(primary);
        });
    }
    assert_eq!(ctx.memory(|m| m.focused()), Some(primary));
}

// ─── Мышь ────────────────────────────────────────────────────────────

type Cfg = fn(Modal<'_>) -> Modal<'_>;

fn show_click(ui: &mut Ui, open: &mut bool, cfg: Cfg) -> ModalOutcome<()> {
    cfg(Modal::new("click").open(open)).show(ui.ctx(), |ui, _m| {
        ui.label("тело");
    })
}

fn warm_click(ctx: &Context, open: &mut bool, cfg: Cfg) {
    for _ in 0..3 {
        frame(ctx, vec![], |ui| {
            let _ = show_click(ui, open, cfg);
        });
    }
}

fn click(ctx: &Context, open: &mut bool, pos: Pos2, cfg: Cfg) -> Seen {
    let mut seen = Seen::default();
    for ev in [pointer(pos, true), pointer(pos, false)] {
        frame(ctx, ev, |ui| {
            let o = show_click(ui, open, cfg);
            seen.note(&o);
        });
    }
    seen
}

#[test]
fn backdrop_click_dismisses() {
    let ctx = Context::default();
    let mut open = true;
    warm_click(&ctx, &mut open, |m| m.close_on_backdrop(true));
    let s = click(&ctx, &mut open, Pos2::new(10.0, 10.0), |m| {
        m.close_on_backdrop(true)
    });
    assert_eq!(
        s.action,
        Some(ModalAction::Dismissed(DismissReason::Backdrop))
    );
    assert!(s.cancel && !open);
}

#[test]
fn backdrop_click_ignored_by_default() {
    let ctx = Context::default();
    let mut open = true;
    let cfg: Cfg = |m| m;
    warm_click(&ctx, &mut open, cfg);
    let s = click(&ctx, &mut open, Pos2::new(10.0, 10.0), cfg);
    assert!(s.action.is_none() && open);
}

#[test]
fn card_click_does_not_reach_backdrop() {
    let ctx = Context::default();
    let mut open = true;
    warm_click(&ctx, &mut open, |m| m);
    let c = area_rect(&ctx, "click").center();
    let s = click(&ctx, &mut open, c, |m| m);
    assert!(s.action.is_none() && open);
}

#[test]
fn close_cross_dismisses() {
    let ctx = Context::default();
    let mut open = true;
    let cfg: Cfg = |m| m.title("Т").close_button(true);
    warm_click(&ctx, &mut open, cfg);
    let pos = ctx
        .read_response(close_id(card_id("click")))
        .expect("крестик нарисован")
        .rect
        .center();
    let s = click(&ctx, &mut open, pos, cfg);
    assert_eq!(
        s.action,
        Some(ModalAction::Dismissed(DismissReason::CloseButton))
    );
    assert!(!open);
}

#[test]
fn no_close_cross_by_default() {
    let ctx = Context::default();
    let mut open = true;
    warm_click(&ctx, &mut open, |m| m.title("Т"));
    assert!(ctx.read_response(close_id(card_id("click"))).is_none());
}

#[test]
fn dont_ask_again_toggles() {
    let ctx = Context::default();
    let mut open = true;
    let mut flag = false;
    let mut rect = Rect::NOTHING;
    let mut run = |ev: Vec<Event>, flag: &mut bool, rect: &mut Rect| {
        frame(&ctx, ev, |ui| {
            let r = Modal::new("dna")
                .open(&mut open)
                .show(ui.ctx(), |_ui, m| {
                    let mut r = Rect::NOTHING;
                    m.footer(
                        |ui, s| r = s.dont_ask_again(ui, flag, "Больше не спрашивать").rect,
                        |ui, s| {
                            let _ = s.button(ui, "Ок", ButtonKind::Primary).primary();
                        },
                    );
                    r
                })
                .value;
            if let Some(r) = r {
                *rect = r;
            }
        });
    };
    for _ in 0..3 {
        run(vec![], &mut flag, &mut rect);
    }
    let p = rect.left_center() + vec2(6.0, 0.0);
    run(pointer(p, true), &mut flag, &mut rect);
    run(pointer(p, false), &mut flag, &mut rect);
    assert!(flag, "флажок переключился");
}

// ─── Состояния и стек ────────────────────────────────────────────────

#[test]
fn disabled_primary_ignores_enter_and_click() {
    let ctx = Context::default();
    let mut open = true;
    let body = |ui: &mut Ui, m: &mut ModalMediator| -> Rect {
        m.button(ui, "Ок", ButtonKind::Primary)
            .enabled(false)
            .primary()
            .rect
    };
    let mut r = Rect::NOTHING;
    for _ in 0..3 {
        frame(&ctx, vec![], |ui| {
            r = Modal::new("dis")
                .open(&mut open)
                .show(ui.ctx(), body)
                .value
                .unwrap_or(r);
        });
    }
    let mut seen = Seen::default();
    let mut ev = key(Key::Enter);
    ev.extend(pointer(r.center(), true));
    for ev in [ev, pointer(r.center(), false)] {
        frame(&ctx, ev, |ui| {
            let o = Modal::new("dis").open(&mut open).show(ui.ctx(), body);
            seen.note(&o);
        });
    }
    assert!(
        seen.action.is_none() && open,
        "выключенная кнопка не срабатывает"
    );
}

#[test]
fn busy_blocks_dismissal_and_enter() {
    let ctx = Context::default();
    let mut open = true;
    let cfg: Cfg = |m| m.busy(true).close_button(true).title("Т");
    warm_click(&ctx, &mut open, cfg);
    let mut seen = Seen::default();
    for ev in [key(Key::Escape), key(Key::Enter)] {
        frame(&ctx, ev, |ui| {
            let o = cfg(Modal::new("click").open(&mut open)).show(ui.ctx(), ok_body);
            seen.note(&o);
        });
    }
    let s = click(&ctx, &mut open, Pos2::new(10.0, 10.0), cfg);
    assert!(
        seen.action.is_none() && s.action.is_none() && open,
        "занято — не закрыть"
    );
}

#[test]
fn programmatic_close() {
    let ctx = Context::default();
    let mut open = true;
    warm(&ctx, &mut open, "pc");
    Modal::close(&ctx, "pc");
    let mut seen = Seen::default();
    frame(&ctx, vec![], |ui| {
        let o = Modal::new("pc").open(&mut open).show(ui.ctx(), ok_body);
        seen.note(&o);
    });
    assert_eq!(
        seen.action,
        Some(ModalAction::Dismissed(DismissReason::Programmatic))
    );
    assert!(!open);

    // Старый запрос не закрывает повторно открытую модалку.
    Modal::close(&ctx, "pc");
    for _ in 0..3 {
        frame(&ctx, vec![], |_| {});
    }
    open = true;
    warm(&ctx, &mut open, "pc");
    assert!(open, "устаревший запрос проигнорирован");
}

#[test]
fn two_modals_only_top_takes_keys() {
    let ctx = Context::default();
    let (mut open_a, mut open_b) = (true, true);
    let run = |ev: Vec<Event>, a: &mut bool, b: &mut bool| -> (Seen, Seen) {
        let (mut sa, mut sb) = (Seen::default(), Seen::default());
        frame(&ctx, ev, |ui| {
            sa.note(&Modal::new("a").open(a).show(ui.ctx(), ok_body));
            sb.note(&Modal::new("b").open(b).show(ui.ctx(), ok_body));
        });
        (sa, sb)
    };
    // Обе открылись в одном кадре: Esc этого кадра не адресован никому.
    let (a, b) = run(key(Key::Escape), &mut open_a, &mut open_b);
    assert!(a.action.is_none() && b.action.is_none() && open_a && open_b);
    run(vec![], &mut open_a, &mut open_b);

    let (a, b) = run(key(Key::Escape), &mut open_a, &mut open_b);
    assert!(b.cancel && !open_b, "Esc закрыл верхнюю (B)");
    assert!(a.action.is_none() && open_a, "нижняя его не увидела");
    assert!(is_blocking(&ctx));

    for _ in 0..12 {
        run(vec![], &mut open_a, &mut open_b); // B гаснет
    }
    let (a, _) = run(key(Key::Enter), &mut open_a, &mut open_b);
    assert!(a.primary && !open_a, "теперь верхняя — A");
    for _ in 0..12 {
        run(vec![], &mut open_a, &mut open_b);
    }
    assert!(
        !is_blocking(&ctx),
        "после исчезновения модалок ввод свободен"
    );
}

#[test]
fn same_id_salt_twice_does_not_panic() {
    let ctx = Context::default();
    let (mut a, mut b) = (true, true);
    for ev in [vec![], vec![], key(Key::Escape)] {
        frame(&ctx, ev, |ui| {
            let _ = Modal::new("dup").open(&mut a).show(ui.ctx(), ok_body);
            let _ = Modal::new("dup").open(&mut b).show(ui.ctx(), ok_body);
        });
    }
    assert!(a != b, "одно нажатие Esc закрыло ровно одну: a={a} b={b}");
}

#[test]
fn accesskit_dialog_role_and_label() {
    let rig = Rig::new(SCREEN).untimed().with_accesskit();
    let mut open = true;
    let mut found = false;
    for _ in 0..3 {
        let out = rig.frame(vec![], |ui| {
            let _ = Modal::new("ak")
                .title("Удалить?")
                .open(&mut open)
                .show(ui.ctx(), ok_body);
        });
        if let Some(update) = out.accesskit_update() {
            found |= update.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::Dialog
                    && n.is_modal()
                    && n.label() == Some("Удалить?")
            });
        }
    }
    assert!(found, "узел Dialog с меткой заголовка");
}

// RED/GREEN: добавить в конец egui-modal/src/tests.rs после исходного gate.

#[test]
fn m01_disabled_body_primary_does_not_become_enter_target() {
    let rig = Rig::new(SCREEN).dt(0.1);
    let mut open = true;
    let body = |ui: &mut Ui, m: &mut ModalMediator| {
        ui.add_enabled_ui(false, |ui| {
            let _ = m.button(ui, "Disabled", ButtonKind::Primary).primary();
        });
    };
    for _ in 0..5 {
        let _ = rig.frame(vec![], |ui| {
            let _ = Modal::new("m01_disabled")
                .fade(false)
                .initial_focus(InitialFocus::None)
                .open(&mut open)
                .show(ui.ctx(), body);
        });
    }
    let mut seen = Seen::default();
    let mut remaining = false;
    let _ = rig.frame(key(Key::Enter), |ui| {
        seen.note(
            &Modal::new("m01_disabled")
                .fade(false)
                .initial_focus(InitialFocus::None)
                .open(&mut open)
                .show(ui.ctx(), body),
        );
        remaining |= ui.ctx().input(|i| i.key_pressed(Key::Enter));
    });
    assert!(
        open && seen.action.is_none(),
        "выключенный UI не подтверждает primary"
    );
    assert!(remaining, "Enter остаётся хосту без доступной primary");
}

#[test]
fn m01_external_close_wakes_idle_and_delivers_programmatic_action() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;
    let rig = Rig::new(SCREEN).dt(0.1);
    let mut open = true;
    let mut delay = Duration::ZERO;
    for _ in 0..20 {
        delay = rig
            .frame(vec![], |ui| {
                let _ = Modal::new("m01_wake")
                    .fade(false)
                    .open(&mut open)
                    .show(ui.ctx(), ok_body);
            })
            .repaint_delay();
        if delay == Duration::MAX {
            break;
        }
    }
    assert_eq!(delay, Duration::MAX, "контекст действительно простаивает");
    let wakes = Arc::new(AtomicUsize::new(0));
    let callback_wakes = Arc::clone(&wakes);
    rig.ctx().set_request_repaint_callback(move |_| {
        callback_wakes.fetch_add(1, Ordering::Relaxed);
    });
    Modal::close(rig.ctx(), "m01_wake");
    assert!(
        wakes.load(Ordering::Relaxed) > 0,
        "внешнее закрытие будит native loop"
    );
    let mut seen = Seen::default();
    let _ = rig.frame(vec![], |ui| {
        seen.note(
            &Modal::new("m01_wake")
                .fade(false)
                .open(&mut open)
                .show(ui.ctx(), ok_body),
        );
    });
    assert!(!open);
    assert_eq!(
        seen.action,
        Some(ModalAction::Dismissed(DismissReason::Programmatic))
    );
}

#[test]
fn m01_native_unfocused_keys_do_not_activate_or_dismiss() {
    for initial in [InitialFocus::None, InitialFocus::Primary] {
        for pressed in [Key::Enter, Key::Escape] {
            let rig = Rig::new(SCREEN).dt(0.1);
            let mut open = true;
            for _ in 0..5 {
                let _ = rig.frame(vec![], |ui| {
                    let _ = Modal::new("m01_native")
                        .fade(false)
                        .initial_focus(initial)
                        .open(&mut open)
                        .show(ui.ctx(), ok_body);
                });
            }
            rig.set_focused(false);
            let mut seen = Seen::default();
            let mut remaining = false;
            let mut raw_clicked = false;
            let _ = rig.frame(key(pressed), |ui| {
                seen.note(
                    &Modal::new("m01_native")
                        .fade(false)
                        .initial_focus(initial)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, m| {
                            raw_clicked |=
                                m.button(ui, "Ок", ButtonKind::Primary).primary().clicked();
                        }),
                );
                remaining |= ui.ctx().input(|i| i.key_pressed(pressed));
            });
            assert!(
                open && seen.action.is_none(),
                "{initial:?}, {pressed:?}: native без фокуса"
            );
            assert!(
                !raw_clicked,
                "returned Response не активируется без native фокуса"
            );
            if initial == InitialFocus::None {
                assert!(remaining, "не принадлежащая модалке клавиша остаётся хосту");
            }
        }
    }
}

#[test]
fn m01_blur_refocus_preserves_button_focus_and_steady_idle() {
    fn focus_body(ui: &mut Ui, m: &mut ModalMediator) -> Id {
        m.button(ui, "Ок", ButtonKind::Primary).primary().id
    }
    let rig = Rig::new(SCREEN).dt(0.1);
    let mut open = true;
    let mut primary = Id::NULL;
    for _ in 0..20 {
        let _ = rig.frame(vec![], |ui| {
            let out = Modal::new("m01_idle_focus")
                .initial_focus(InitialFocus::Primary)
                .open(&mut open)
                .show(ui.ctx(), focus_body);
            if let Some(id) = out.value {
                primary = id;
            }
        });
    }
    assert_ne!(primary, Id::NULL);
    assert_eq!(rig.ctx().memory(|m| m.focused()), Some(primary));
    for focused in [true, false, true] {
        rig.set_focused(focused);
        let mut delay = std::time::Duration::ZERO;
        for _ in 0..20 {
            delay = rig
                .frame(vec![], |ui| {
                    let _ = Modal::new("m01_idle_focus")
                        .initial_focus(InitialFocus::Primary)
                        .open(&mut open)
                        .show(ui.ctx(), focus_body);
                })
                .repaint_delay();
        }
        assert_eq!(
            rig.ctx().memory(|m| m.focused()),
            Some(primary),
            "blur сохраняет фокус"
        );
        assert_eq!(
            delay,
            std::time::Duration::MAX,
            "focused={focused}: steady idle"
        );
    }
    let mut seen = Seen::default();
    let _ = rig.frame(key(Key::Enter), |ui| {
        seen.note(
            &Modal::new("m01_idle_focus")
                .initial_focus(InitialFocus::Primary)
                .open(&mut open)
                .show(ui.ctx(), focus_body),
        );
    });
    assert!(
        seen.primary && !open,
        "восстановленный фокус подтверждает primary"
    );
    let mut delay = std::time::Duration::ZERO;
    let mut painted = true;
    for _ in 0..20 {
        let out = rig.frame(vec![], |ui| {
            let _ = Modal::new("m01_idle_focus")
                .initial_focus(InitialFocus::Primary)
                .open(&mut open)
                .show(ui.ctx(), focus_body);
        });
        painted = out.has_text("Ок");
        delay = out.repaint_delay();
    }
    assert!(!painted, "обычное finite затухание завершилось");
    assert_eq!(
        delay,
        std::time::Duration::MAX,
        "закрытое окно снова простаивает"
    );
}

#[test]
fn m01_nonfinite_fade_cannot_leave_a_permanent_ghost() {
    for fade_time in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        let rig = Rig::new(SCREEN).dt(0.1);
        let mut open = true;
        let mut theme = ModalTheme::from_visuals(&egui::Visuals::dark());
        theme.fade_time = fade_time;
        for _ in 0..5 {
            let _ = rig.frame(vec![], |ui| {
                let _ =
                    Modal::new("m01_fade")
                        .theme(&theme)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, _| {
                            ui.label("m01 ghost sentinel");
                        });
            });
        }
        open = false;
        let mut painted = true;
        let mut delay = std::time::Duration::ZERO;
        for _ in 0..20 {
            let out = rig.frame(vec![], |ui| {
                let _ =
                    Modal::new("m01_fade")
                        .theme(&theme)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, _| {
                            ui.label("m01 ghost sentinel");
                        });
            });
            painted = out.has_text("m01 ghost sentinel");
            delay = out.repaint_delay();
        }
        assert!(!painted, "{fade_time:?}: закрытая карточка исчезла");
        assert_eq!(
            delay,
            std::time::Duration::MAX,
            "{fade_time:?}: нет бесконечного repaint"
        );
    }
}

#[test]
fn m01_plain_keys_preserve_foreign_modified_events() {
    for pressed in [Key::Enter, Key::Escape] {
        let rig = Rig::new(SCREEN).dt(0.1);
        let mut open = true;
        for _ in 0..5 {
            let _ = rig.frame(vec![], |ui| {
                let _ = Modal::new("m01_exact")
                    .fade(false)
                    .initial_focus(InitialFocus::None)
                    .open(&mut open)
                    .show(ui.ctx(), ok_body);
            });
        }
        let events = vec![
            key_ev(pressed, false, Modifiers::NONE),
            key_ev(pressed, false, Modifiers::SHIFT),
            key_ev(pressed, false, Modifiers::ALT),
            key_ev(pressed, false, Modifiers::CTRL),
        ];
        let mut seen = Seen::default();
        let mut preserved = false;
        let _ = rig.frame(events, |ui| {
            seen.note(
                &Modal::new("m01_exact")
                    .fade(false)
                    .initial_focus(InitialFocus::None)
                    .open(&mut open)
                    .show(ui.ctx(), ok_body),
            );
            let remaining = ui.ctx().input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } if *key == pressed => Some(*modifiers),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            });
            if !remaining.is_empty() {
                assert_eq!(
                    remaining,
                    vec![Modifiers::SHIFT, Modifiers::ALT, Modifiers::CTRL]
                );
                preserved = true;
            }
        });
        assert!(!open && seen.action.is_some());
        assert!(preserved, "{pressed:?}: хост получает все чужие chords");
    }
}

#[test]
fn m01_focused_button_rejects_modified_and_repeated_keyboard_clicks() {
    for pressed in [Key::Enter, Key::Space] {
        for (modifiers, repeat) in [
            (Modifiers::CTRL, false),
            (Modifiers::SHIFT, false),
            (Modifiers::ALT, false),
            (Modifiers::NONE, true),
        ] {
            let rig = Rig::new(SCREEN).dt(0.1);
            let mut open = true;
            let mut primary = Id::NULL;
            for _ in 0..5 {
                let _ = rig.frame(vec![], |ui| {
                    let out = Modal::new("m01_focused_exact")
                        .fade(false)
                        .initial_focus(InitialFocus::Primary)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, m| {
                            m.button(ui, "Ок", ButtonKind::Primary).primary().id
                        });
                    if let Some(id) = out.value {
                        primary = id;
                    }
                });
            }
            assert_eq!(rig.ctx().memory(|m| m.focused()), Some(primary));
            if repeat {
                // egui 0.37.0 пересчитывает repeat по keys_down и заменяет
                // входной флаг. Сначала реально зажимаем клавишу в busy,
                // затем возвращаем фокус, не посылая отпускание.
                let _ = rig.frame(vec![key_ev(pressed, false, Modifiers::NONE)], |ui| {
                    let _ = Modal::new("m01_focused_exact")
                        .fade(false)
                        .busy(true)
                        .initial_focus(InitialFocus::Primary)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, m| {
                            let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
                        });
                });
                assert!(open, "busy не подтверждает начальное зажатие");
                rig.ctx().memory_mut(|m| m.request_focus(primary));
                let _ = rig.frame(vec![], |ui| {
                    let _ = Modal::new("m01_focused_exact")
                        .fade(false)
                        .initial_focus(InitialFocus::Primary)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, m| {
                            let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
                        });
                });
                assert_eq!(rig.ctx().memory(|m| m.focused()), Some(primary));
            }
            let mut seen = Seen::default();
            let mut raw_clicked = false;
            let mut preserved = false;
            let _ = rig.frame(vec![key_ev(pressed, repeat, modifiers)], |ui| {
                let before = ui.input(|i| i.events.clone());
                if repeat && !before.is_empty() {
                    assert!(before.iter().any(|e| {
                        matches!(e, Event::Key { key, pressed: true, repeat: true, .. } if *key == pressed)
                    }), "проверяется настоящий upstream repeat, а не синтетический флаг");
                }
                seen.note(
                    &Modal::new("m01_focused_exact")
                        .fade(false)
                        .initial_focus(InitialFocus::Primary)
                        .open(&mut open)
                        .show(ui.ctx(), |ui, m| {
                            raw_clicked |=
                                m.button(ui, "Ок", ButtonKind::Primary).primary().clicked();
                        }),
                );
                if !before.is_empty() {
                    assert_eq!(
                        ui.input(|i| i.events.clone()),
                        before,
                        "чужой chord/repeat сохранён"
                    );
                    preserved = true;
                }
            });
            assert!(
                open && seen.action.is_none(),
                "{pressed:?}, {modifiers:?}, repeat={repeat}"
            );
            assert!(
                !raw_clicked,
                "сырой Response также не подтверждает chord/repeat"
            );
            assert!(preserved);
            assert_eq!(rig.ctx().memory(|m| m.focused()), Some(primary));
        }
    }
}

#[test]
fn m01_accesskit_click_survives_foreign_keyboard_event() {
    let rig = Rig::new(SCREEN).dt(0.1).with_accesskit();
    let mut open = true;
    let mut primary = Id::NULL;
    for _ in 0..5 {
        let _ = rig.frame(vec![], |ui| {
            let out = Modal::new("m01_accesskit")
                .fade(false)
                .initial_focus(InitialFocus::Primary)
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    m.button(ui, "Ок", ButtonKind::Primary).primary().id
                });
            if let Some(id) = out.value {
                primary = id;
            }
        });
    }
    let request = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Click,
        target_node: primary.accesskit_id(),
        target_tree: egui::accesskit::TreeId::ROOT,
        data: None,
    };
    let mut seen = Seen::default();
    let mut raw_clicked = false;
    let mut foreign_preserved = false;
    let _ = rig.frame(vec![Event::AccessKitActionRequest(request), key_ev(Key::Enter, false, Modifiers::ALT)], |ui| {
        seen.note(&Modal::new("m01_accesskit").fade(false)
            .initial_focus(InitialFocus::Primary).open(&mut open)
            .show(ui.ctx(), |ui, m| {
                raw_clicked |= m.button(ui, "Ок", ButtonKind::Primary).primary().clicked();
            }));
        foreign_preserved |= ui.input(|i| i.events.iter().any(|e|
            matches!(e, Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if *modifiers == Modifiers::ALT)));
    });
    assert!(
        seen.primary && raw_clicked && !open,
        "AccessKit click — независимое подтверждение"
    );
    assert!(foreign_preserved);
}

#[test]
fn m01_forced_popup_before_modal_owns_first_escape() {
    let rig = Rig::new(SCREEN).dt(0.1);
    let mut open = true;
    for _ in 0..5 {
        let _ = rig.frame(vec![], |ui| {
            let _ = Modal::new("m01_forced_popup")
                .fade(false)
                .initial_focus(InitialFocus::None)
                .open(&mut open)
                .show(ui.ctx(), ok_body);
        });
    }
    let mut seen = Seen::default();
    let mut distinct = false;
    let _ = rig.frame(key(Key::Escape), |ui| {
        let _ = egui::Popup::new(
            Id::unique("m01_forced_popup_child"),
            ui.ctx().clone(),
            Pos2::new(40.0, 40.0),
            ui.layer_id(),
        )
        .open(true)
        .show(|ui| {
            ui.label("forced popup");
        });
        let context_open = ui.ctx().any_popup_open();
        let memory_open = egui::Popup::is_any_open(ui.ctx());
        assert!(
            context_open && !memory_open,
            "forced Popup зарегистрирован без Memory open-state"
        );
        distinct = true;
        seen.note(
            &Modal::new("m01_forced_popup")
                .fade(false)
                .initial_focus(InitialFocus::None)
                .open(&mut open)
                .show(ui.ctx(), ok_body),
        );
    });
    assert!(
        distinct && open && seen.action.is_none(),
        "первый Esc принадлежит popup"
    );
    let _ = rig.frame(vec![], |ui| {
        let _ = Modal::new("m01_forced_popup")
            .fade(false)
            .initial_focus(InitialFocus::None)
            .open(&mut open)
            .show(ui.ctx(), ok_body);
    });
    let _ = rig.frame(key(Key::Escape), |ui| {
        seen.note(
            &Modal::new("m01_forced_popup")
                .fade(false)
                .initial_focus(InitialFocus::None)
                .open(&mut open)
                .show(ui.ctx(), ok_body),
        );
    });
    assert!(!open);
    assert_eq!(
        seen.action,
        Some(ModalAction::Dismissed(DismissReason::Escape))
    );
}

#[test]
fn close_button_rect_matches_drawn_cross() {
    let ctx = Context::default();
    let mut open = true;
    let cfg: Cfg = |m| m.title("Т").close_button(true);
    warm_click(&ctx, &mut open, cfg);
    let rect = Modal::close_button_rect(&ctx, "click").expect("крестик нарисован");
    assert_eq!(Modal::close_button_id("click"), close_id(card_id("click")));
    let drawn = ctx.read_response(close_id(card_id("click"))).unwrap().rect;
    assert_eq!(rect, drawn);
    assert_eq!(
        Modal::card_rect(&ctx, "click"),
        Some(area_rect(&ctx, "click"))
    );
    assert!(area_rect(&ctx, "click").contains_rect(rect));
    // Клик по центру публичного rect закрывает модалку.
    let s = click(&ctx, &mut open, rect.center(), cfg);
    assert_eq!(
        s.action,
        Some(ModalAction::Dismissed(DismissReason::CloseButton))
    );
}

#[test]
fn close_button_rect_none_without_cross() {
    let ctx = Context::default();
    let mut open = true;
    warm_click(&ctx, &mut open, |m| m.title("Т"));
    assert_eq!(Modal::close_button_rect(&ctx, "click"), None);
    assert_eq!(Modal::close_button_rect(&ctx, "unknown"), None);
}

#[test]
fn backdrop_is_opt_in_and_cross_is_explicit() {
    let ctx = Context::default();
    let mut open = true;
    // Умолчание: ни клика по фону, ни крестика.
    let m = Modal::new("d");
    assert!(!m.close_on_backdrop && !m.close_button);
    let cfg: Cfg = |m| m.close_button(true);
    warm_click(&ctx, &mut open, cfg);
    assert!(Modal::close_button_rect(&ctx, "click").is_some());
    let s = click(&ctx, &mut open, Pos2::new(10.0, 10.0), cfg);
    assert!(s.action.is_none() && open);
}

#[test]
fn modal_action_is_cancel() {
    assert!(!ModalAction::Primary.is_cancel());
    assert!(ModalAction::Cancel.is_cancel());
    for r in [
        DismissReason::Escape,
        DismissReason::Backdrop,
        DismissReason::CloseButton,
        DismissReason::Programmatic,
    ] {
        assert!(ModalAction::Dismissed(r).is_cancel(), "{r:?}");
    }
}

#[test]
fn card_rect_is_none_when_not_drawn_last_frame() {
    let ctx = Context::default();
    let mut open = true;
    warm_click(&ctx, &mut open, |m| m.title("Т"));
    assert!(Modal::card_rect(&ctx, "click").is_some());
    // Модалку перестали показывать: устаревший прямоугольник не отдаём.
    frame(&ctx, vec![], |_| {});
    assert_eq!(Modal::card_rect(&ctx, "click"), None);
    assert_eq!(Modal::card_rect(&ctx, "unknown"), None);
}

#[test]
fn card_id_is_single_source() {
    assert_eq!(card_id("x"), crate::card_id(base_id("x")));
    assert_eq!(close_id(card_id("x")), Modal::close_button_id("x"));
}

mod chrome;
mod focus;

#[test]
fn accesskit_buttons_and_close_cross_have_role_and_name() {
    use egui::accesskit::Role as AkRole;
    for window_header in [false, true] {
        for busy in [false, true] {
            let rig = Rig::new(SCREEN).untimed().with_accesskit();
            let mut open = true;
            let mut out = None;
            for _ in 0..3 {
                out = Some(rig.frame(vec![], |ui| {
                    let mut theme = ModalTheme::from_visuals(&egui::Visuals::dark());
                    if window_header {
                        theme.header = ModalHeader::Window;
                    }
                    let m = Modal::new("ak_buttons")
                        .theme(&theme)
                        .title("Т")
                        .busy(busy)
                        .close_button(true)
                        .close_label("Close me")
                        .open(&mut open);
                    let _ = m.show(ui.ctx(), |ui, m| {
                        let _ = m.button(ui, "Готово", ButtonKind::Primary).primary();
                    });
                }));
            }
            let out = out.unwrap();
            let update = out.accesskit_update().expect("AccessKit");
            for name in ["Готово", "Close me"] {
                let node = update
                    .nodes
                    .iter()
                    .map(|(_, n)| n)
                    .find(|n| n.role() == AkRole::Button && n.label() == Some(name))
                    .unwrap_or_else(|| panic!("нет кнопки {name}, окно: {window_header}"));
                assert_eq!(node.is_disabled(), busy, "{name}");
            }
        }
    }
}
