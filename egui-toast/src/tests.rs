//! Тесты `egui-toast`: кадры через стенд `egui_test_rig` с управляемыми
//! часами (`dt`), без реальных таймеров.

use super::*;
use egui::{Event, Modifiers};
use egui_test_rig::{Rig, ev};
use std::time::Duration;

const SCREEN: Vec2 = Vec2::new(800.0, 600.0);

/// Стенд с часами 0.1 с на кадр; первый кадр egui всегда просит перерисовку
/// сам, поэтому он проходит здесь, до тестов.
fn rig() -> Rig {
    let rig = Rig::new(SCREEN).dt(0.1).warmed_up();
    let _ = rig.frame(vec![], |_| {});
    rig
}

/// Кадр: показать очередь, вернуть события и задержку перерисовки.
fn step(rig: &Rig, toasts: &mut Toasts, events: Vec<Event>) -> (ToastEvents, Duration) {
    let mut ev_out = ToastEvents::default();
    let out = rig.frame(events, |ui| {
        // Событие приходит ровно один раз, в проходе, где случилось: если
        // кадр шёл в два прохода, копим по проходам.
        let e = toasts.show(ui.ctx());
        ev_out.action = ev_out.action.take().or(e.action);
        ev_out.dismissed.extend(e.dismissed);
    });
    (ev_out, out.repaint_delay())
}

/// Прогнать `n` пустых кадров; события копятся.
fn run(rig: &Rig, toasts: &mut Toasts, n: usize) -> ToastEvents {
    let mut all = ToastEvents::default();
    for _ in 0..n {
        let (e, _) = step(rig, toasts, vec![]);
        all.dismissed.extend(e.dismissed);
        all.action = all.action.take().or(e.action);
    }
    all
}

/// Событие действия как пара `(уведомление, id кнопки)`.
fn act(e: &ToastEvents) -> Option<(ToastId, u64)> {
    e.action.as_ref().map(|a| (a.toast, a.id))
}

fn card_rect(rig: &Rig, toasts: &Toasts, id: ToastId) -> Rect {
    toasts
        .card_rect(rig.ctx(), id)
        .expect("карточка нарисована")
}

fn click_at(rig: &Rig, toasts: &mut Toasts, pos: egui::Pos2) -> ToastEvents {
    let mut all = ToastEvents::default();
    for evs in [
        ev::press(pos, Modifiers::NONE),
        ev::release(pos, Modifiers::NONE),
    ] {
        let (e, _) = step(rig, toasts, evs);
        all.action = all.action.take().or(e.action);
        all.dismissed.extend(e.dismissed);
    }
    all
}

#[test]
fn idle_repaint_is_max_when_empty() {
    let rig = rig();
    let mut toasts = Toasts::new();
    for _ in 0..5 {
        let (e, delay) = step(&rig, &mut toasts, vec![]);
        assert_eq!(e, ToastEvents::default());
        assert_eq!(delay, Duration::MAX);
    }
}

#[test]
fn idle_repaint_is_max_when_all_sticky() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::info("a").sticky());
    toasts.push(Toast::error("b").sticky());
    run(&rig, &mut toasts, 4);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX, "липкие не заводят таймер");
    assert_eq!(toasts.len(), 2);
}

#[test]
fn expiring_toast_schedules_timer_and_expires() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").duration(1.0));
    // Первые кадры: размер карточки ещё неизвестен, egui просит повтор сам.
    run(&rig, &mut toasts, 3);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert!(delay > Duration::ZERO && delay <= Duration::from_millis(1100));
    let ev = run(&rig, &mut toasts, 4);
    assert!(ev.dismissed.is_empty() && toasts.len() == 1);
    let ev = run(&rig, &mut toasts, 3);
    assert_eq!(ev.dismissed, vec![(id, ToastDismissReason::Expired)]);
    assert!(toasts.is_empty());
    run(&rig, &mut toasts, 1); // кадр после смены состава
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX, "после истечения — тишина");
}

#[test]
fn default_duration_applies() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(0.5);
    toasts.push(Toast::info("a"));
    let ev = run(&rig, &mut toasts, 8);
    assert_eq!(ev.dismissed.len(), 1);
    assert_eq!(ev.dismissed[0].1, ToastDismissReason::Expired);
}

#[test]
fn hover_pauses_expiry_and_leaving_resumes() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").duration(1.0));
    run(&rig, &mut toasts, 4);
    let c = card_rect(&rig, &toasts, id).center();
    step(&rig, &mut toasts, vec![Event::PointerMoved(c)]);
    run(&rig, &mut toasts, 3);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX, "под курсором таймер не нужен");
    let ev = run(&rig, &mut toasts, 30); // 3 с под курсором
    assert!(ev.dismissed.is_empty(), "под курсором не истекает");
    assert_eq!(toasts.len(), 1);
    // Уводим курсор: срок возобновляется с остатка (не больше 1 с).
    step(
        &rig,
        &mut toasts,
        vec![Event::PointerMoved(egui::pos2(5.0, 5.0))],
    );
    run(&rig, &mut toasts, 1);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert!(delay < Duration::from_millis(1100) && delay > Duration::ZERO);
    let ev = run(&rig, &mut toasts, 12);
    assert_eq!(ev.dismissed, vec![(id, ToastDismissReason::Expired)]);
}

#[test]
fn focused_close_button_draws_inside_ring_on_its_hit_rect() {
    use egui::epaint::StrokeKind;
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::error("a").sticky());
    run(&rig, &mut toasts, 4);
    let close = toasts.close_button_id(id);
    let hit = rig.ctx().read_response(close).expect("крестик").rect;
    rig.ctx().memory_mut(|m| m.request_focus(close));
    let mut out = None;
    for _ in 0..2 {
        out = Some(rig.frame(vec![], |ui| {
            toasts.show(ui.ctx());
        }));
    }
    let ring = ToastTheme::default().info;
    let rings: Vec<_> = out
        .unwrap()
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == ring && r.stroke.width == 1.0 && r.fill.a() == 0)
        .filter(|r| r.rect.intersects(hit))
        .collect();
    assert!(!rings.is_empty(), "рамка фокуса у крестика");
    for r in rings {
        assert_eq!(r.stroke_kind, StrokeKind::Inside);
        assert_eq!(r.rect, hit, "ровно по зоне крестика");
    }
}

#[test]
fn close_button_dismisses() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::error("a").sticky());
    // Якорь становится точным со второго-третьего кадра (размер известен).
    run(&rig, &mut toasts, 4);
    let pos = rig
        .ctx()
        .read_response(toasts.close_button_id(id))
        .expect("крестик нарисован")
        .rect
        .center();
    let all = click_at(&rig, &mut toasts, pos);
    assert_eq!(all.dismissed, vec![(id, ToastDismissReason::CloseButton)]);
    assert!(toasts.is_empty());
    run(&rig, &mut toasts, 1); // кадр после смены состава
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn not_closable_has_no_cross() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").sticky().close_button(false));
    run(&rig, &mut toasts, 2);
    assert!(
        rig.ctx()
            .read_response(toasts.close_button_id(id))
            .is_none()
    );
}

fn click_action(rig: &Rig, toasts: &mut Toasts) -> ToastEvents {
    let out = rig.frame(vec![], |ui| {
        let _ = toasts.show(ui.ctx());
    });
    let hit = out
        .find_text("Открыть")
        .expect("кнопка действия нарисована");
    click_at(rig, toasts, hit.pos + hit.galley.rect.center().to_vec2())
}

#[test]
fn action_click_reports_id_and_dismisses() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(
        Toast::warning("Память")
            .action(7, "Открыть")
            .action(9, "Другое")
            .sticky(),
    );
    run(&rig, &mut toasts, 2);
    let all = click_action(&rig, &mut toasts);
    assert_eq!(act(&all), Some((id, 7)));
    assert_eq!(all.dismissed, vec![(id, ToastDismissReason::Action)]);
    assert!(toasts.is_empty());
}

#[test]
fn keep_on_action_leaves_toast() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(
        Toast::info("x")
            .action(1, "Открыть")
            .sticky()
            .keep_on_action(true),
    );
    run(&rig, &mut toasts, 2);
    let all = click_action(&rig, &mut toasts);
    assert_eq!(act(&all), Some((id, 1)));
    assert!(all.dismissed.is_empty());
    assert_eq!(toasts.len(), 1);
}

#[test]
fn programmatic_dismiss_and_clear() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").sticky());
    let b = toasts.push(Toast::info("b").sticky());
    run(&rig, &mut toasts, 2);
    assert!(toasts.dismiss(a));
    assert!(!toasts.dismiss(ToastId(999)));
    let ev = run(&rig, &mut toasts, 1);
    assert_eq!(ev.dismissed, vec![(a, ToastDismissReason::Programmatic)]);
    toasts.clear();
    let ev = run(&rig, &mut toasts, 1);
    assert_eq!(ev.dismissed, vec![(b, ToastDismissReason::Programmatic)]);
    run(&rig, &mut toasts, 1); // кадр после смены состава
    assert_eq!(step(&rig, &mut toasts, vec![]).1, Duration::MAX);
}

#[test]
fn max_visible_queues_and_timer_starts_when_shown() {
    let rig = rig();
    let mut toasts = Toasts::new().max_visible(1);
    let a = toasts.push(Toast::info("a").duration(0.5));
    let b = toasts.push(Toast::info("b").duration(0.5));
    // Пока виден только `a`, у `b` срока нет.
    let ev = run(&rig, &mut toasts, 3);
    assert!(ev.dismissed.is_empty());
    assert!(toasts.card_rect(rig.ctx(), b).is_none());
    let ev = run(&rig, &mut toasts, 4);
    assert_eq!(ev.dismissed, vec![(a, ToastDismissReason::Expired)]);
    // `b` стартовал только теперь и жив спустя 0.3 с.
    let ev = run(&rig, &mut toasts, 3);
    assert!(ev.dismissed.is_empty() && toasts.len() == 1);
    let ev = run(&rig, &mut toasts, 4);
    assert_eq!(ev.dismissed, vec![(b, ToastDismissReason::Expired)]);
}

#[test]
fn anchor_places_stack_in_corner() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").sticky());
    run(&rig, &mut toasts, 3);
    let r = card_rect(&rig, &toasts, id);
    assert!(r.right() <= SCREEN.x && r.bottom() <= SCREEN.y);
    assert!(r.center().x > SCREEN.x * 0.5 && r.center().y > SCREEN.y * 0.5);

    let rig = Rig::new(SCREEN).dt(0.1);
    let mut toasts = Toasts::new().anchor(Align2::LEFT_TOP);
    let id = toasts.push(Toast::info("a").sticky());
    run(&rig, &mut toasts, 3);
    let r = card_rect(&rig, &toasts, id);
    assert!(r.left() >= 0.0 && r.top() >= 0.0);
    assert!(r.center().x < SCREEN.x * 0.5 && r.center().y < SCREEN.y * 0.5);
}

#[test]
fn nonfinite_settings_are_sanitized() {
    let t = Toasts::new()
        .width(f32::NAN)
        .default_duration(f32::INFINITY)
        .margin(vec2(f32::NAN, -3.0))
        .max_visible(0);
    assert_eq!(t.width, 320.0);
    assert_eq!(t.default_duration, 5.0);
    assert_eq!(t.margin, vec2(16.0, 0.0));
    assert_eq!(t.max_visible, 1);
}

#[test]
fn accesskit_exposes_alert_label() {
    let rig = Rig::new(SCREEN).dt(0.1).with_accesskit();
    let mut toasts = Toasts::new().labels(ToastLabels::en());
    toasts.push(Toast::error("Disk full").detail("Free 1 GB").sticky());
    let mut last = None;
    for _ in 0..3 {
        last = Some(rig.frame(vec![], |ui| {
            let _ = toasts.show(ui.ctx());
        }));
    }
    let out = last.unwrap();
    let upd = out.accesskit_update().expect("accesskit включён");
    let alert = upd
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::Alert)
        .expect("узел Alert");
    let label = alert.1.label().unwrap_or_default();
    assert!(label.contains("Error") && label.contains("Disk full") && label.contains("Free 1 GB"));
    assert!(
        upd.nodes.iter().any(|(_, n)| n.label() == Some("Close")),
        "крестик подписан"
    );
}

#[test]
fn theme_action_ink_is_readable() {
    use egui_mods_core::color::contrast_ratio;
    for v in [egui::Visuals::dark(), egui::Visuals::light()] {
        let t = ToastTheme::from_visuals(&v);
        assert!(contrast_ratio(t.action_ink(), t.action_fill) >= 4.5);
    }
}

// ---- Регрессии аудита: H1/H2/M1–M4, L1–L3 ----

fn bottom_slot(toasts: &Toasts) -> f32 {
    SCREEN.y - toasts.margin.y
}

/// H1: событие в двухпроходном кадре возвращается один раз.
#[test]
fn multipass_frame_reports_action_once() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::warning("Память").action(7, "Открыть").sticky());
    run(&rig, &mut toasts, 3);
    let out = rig.frame(vec![], |ui| {
        let _ = toasts.show(ui.ctx());
    });
    let hit = out.find_text("Открыть").unwrap();
    let pos = hit.pos + hit.galley.rect.center().to_vec2();
    step(&rig, &mut toasts, ev::press(pos, Modifiers::NONE));
    let (mut actions, mut dismissed, mut passes) = (0, 0, 0);
    rig.frame(ev::release(pos, Modifiers::NONE), |ui| {
        passes += 1;
        let e = toasts.show(ui.ctx());
        actions += usize::from(e.action.is_some());
        dismissed += e.dismissed.len();
        if passes == 1 {
            ui.ctx().request_discard("тест");
        }
    });
    assert_eq!(passes, 2, "кадр действительно двухпроходный");
    assert_eq!(actions, 1, "действие сообщено один раз");
    assert_eq!(dismissed, 1, "закрытие сообщено один раз");
    assert!(toasts.is_empty());
}

/// H2: новая карточка в видимом стеке за один кадр встаёт на своё место.
#[test]
fn push_into_visible_stack_lays_out_in_one_frame() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").sticky());
    run(&rig, &mut toasts, 4);
    let b = toasts.push(Toast::info("b").sticky());
    step(&rig, &mut toasts, vec![]);
    let (ra, rb) = (card_rect(&rig, &toasts, a), card_rect(&rig, &toasts, b));
    let screen = rig.screen_rect();
    assert!(screen.contains_rect(ra) && screen.contains_rect(rb));
    assert!((rb.bottom() - bottom_slot(&toasts)).abs() < 1.0, "{rb:?}");
    assert!(
        (ra.bottom() + toasts.spacing - rb.top()).abs() < 1.0,
        "{ra:?} {rb:?}"
    );
    // Дальше — тишина (липкие), без дополнительных кадров.
    let mut delay = Duration::ZERO;
    for _ in 0..3 {
        delay = step(&rig, &mut toasts, vec![]).1;
    }
    assert_eq!(delay, Duration::MAX);
}

/// H2: после закрытия крестиком оставшаяся карточка за один кадр на месте.
#[test]
fn close_relayouts_in_one_frame() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").sticky());
    let b = toasts.push(Toast::info("b").sticky());
    run(&rig, &mut toasts, 4);
    let pos = toasts.close_button_rect(rig.ctx(), b).unwrap().center();
    let all = click_at(&rig, &mut toasts, pos);
    assert_eq!(all.dismissed, vec![(b, ToastDismissReason::CloseButton)]);
    step(&rig, &mut toasts, vec![]);
    let ra = card_rect(&rig, &toasts, a);
    assert!((ra.bottom() - bottom_slot(&toasts)).abs() < 1.0, "{ra:?}");
    assert_eq!(toasts.card_rect(rig.ctx(), b), None);
    assert_eq!(step(&rig, &mut toasts, vec![]).1, Duration::MAX);
}

/// H2: при истекающей карточке после смены состава — ближайший срок.
#[test]
fn push_with_expiring_toast_keeps_nearest_deadline() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::info("a").duration(2.0));
    run(&rig, &mut toasts, 4);
    toasts.push(Toast::info("b").sticky());
    // Плавное появление новой карточки занимает пару кадров, затем — только
    // таймер до ближайшего срока.
    run(&rig, &mut toasts, 3);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert!(delay > Duration::from_millis(100) && delay <= Duration::from_millis(2000));
}

/// M1: клик в зазоре между карточками достаётся виджету под стеком.
#[test]
fn gap_between_cards_does_not_block_underlying() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").sticky());
    let b = toasts.push(Toast::info("b").sticky());
    let mut clicked = false;
    let frame = |toasts: &mut Toasts, evs: Vec<Event>, clicked: &mut bool| {
        rig.frame(evs, |ui| {
            let r = ui.interact(rig.screen_rect(), Id::unique("under"), Sense::click());
            *clicked |= r.clicked();
            let _ = toasts.show(ui.ctx());
        });
    };
    for _ in 0..4 {
        frame(&mut toasts, vec![], &mut clicked);
    }
    let (ra, rb) = (card_rect(&rig, &toasts, a), card_rect(&rig, &toasts, b));
    assert!(rb.top() > ra.bottom(), "между карточками есть зазор");
    let gap = egui::pos2(ra.center().x, (ra.bottom() + rb.top()) * 0.5);
    frame(&mut toasts, vec![Event::PointerMoved(gap)], &mut clicked);
    frame(&mut toasts, ev::press(gap, Modifiers::NONE), &mut clicked);
    frame(&mut toasts, ev::release(gap, Modifiers::NONE), &mut clicked);
    assert!(clicked, "клик в зазоре дошёл до виджета под стеком");
    // А клик по самой карточке — нет.
    clicked = false;
    let on_card = ra.center();
    frame(
        &mut toasts,
        ev::press(on_card, Modifiers::NONE),
        &mut clicked,
    );
    frame(
        &mut toasts,
        ev::release(on_card, Modifiers::NONE),
        &mut clicked,
    );
    assert!(!clicked, "карточка забирает клик себе");
}

/// M2: отправитель работает из другого потока и будит UI.
#[test]
fn sender_from_thread_delivers_and_wakes() {
    fn assert_send<T: Send>() {}
    assert_send::<ToastSender>();
    assert_send::<Toasts>();
    let rig = rig();
    let mut toasts = Toasts::new();
    let local = toasts.push(Toast::info("локальное").sticky());
    let tx = toasts.sender(rig.ctx());
    let tx2 = tx.clone();
    let ids = std::thread::spawn(move || {
        vec![
            tx.send(Toast::info("из потока").sticky()),
            tx2.send(Toast::error("ещё").sticky()),
        ]
    })
    .join()
    .unwrap();
    assert!(
        !ids.contains(&local) && ids[0] != ids[1],
        "ids общие и уникальные"
    );
    // UI разбужен: следующий кадр уже запрошен.
    assert!(rig.ctx().has_requested_repaint(), "send будит UI");
    run(&rig, &mut toasts, 3);
    assert_eq!(toasts.len(), 3);
    assert!(toasts.card_rect(rig.ctx(), ids[0]).is_some());
    assert!(toasts.dismiss(ids[1]));
    let ev = run(&rig, &mut toasts, 1);
    assert_eq!(
        ev.dismissed,
        vec![(ids[1], ToastDismissReason::Programmatic)]
    );
}

/// M3: узел AccessKit карточки не меняется при перестройке стека.
#[test]
fn accesskit_ids_are_stable_when_stack_changes() {
    let rig = Rig::new(SCREEN).dt(0.1).with_accesskit();
    let mut toasts = Toasts::new().labels(ToastLabels::en());
    toasts.push(Toast::info("alpha").sticky());
    let alert_id = |out: &egui_test_rig::FrameOutput, text: &str| {
        out.accesskit_update().and_then(|u| {
            u.nodes
                .iter()
                .find(|(_, n)| n.label().is_some_and(|l| l.contains(text)))
                .map(|(id, _)| *id)
        })
    };
    let mut before = None;
    for _ in 0..4 {
        let out = rig.frame(vec![], |ui| {
            let _ = toasts.show(ui.ctx());
        });
        before = alert_id(&out, "alpha").or(before);
    }
    let before = before.expect("узел alpha");
    toasts.push(Toast::info("beta").sticky());
    let mut after = None;
    for _ in 0..4 {
        let out = rig.frame(vec![], |ui| {
            let _ = toasts.show(ui.ctx());
        });
        after = alert_id(&out, "alpha").or(after);
    }
    assert_eq!(after, Some(before), "id узла alpha не сменился");
}

/// M4: скачок часов (свёрнутое окно) не убивает уведомления невидимыми.
#[test]
fn time_jump_does_not_expire_unseen() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").duration(2.0));
    run(&rig, &mut toasts, 4);
    rig.frame_dt(120.0, vec![], |ui| {
        let _ = toasts.show(ui.ctx());
    });
    assert_eq!(toasts.len(), 1, "после простоя уведомление живо");
    let ev = run(&rig, &mut toasts, 30);
    assert_eq!(ev.dismissed, vec![(id, ToastDismissReason::Expired)]);
}

/// M4: пока окно не в фокусе, срок стоит и таймер не заводится.
#[test]
fn unfocused_window_pauses_expiry() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").duration(1.0));
    run(&rig, &mut toasts, 3);
    rig.set_focused(false);
    let ev = run(&rig, &mut toasts, 40);
    assert!(ev.dismissed.is_empty() && toasts.len() == 1);
    assert_eq!(step(&rig, &mut toasts, vec![]).1, Duration::MAX);
    rig.set_focused(true);
    run(&rig, &mut toasts, 1);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert!(delay < Duration::from_millis(1100), "таймер вернулся");
    let ev = run(&rig, &mut toasts, 14);
    assert_eq!(ev.dismissed, vec![(id, ToastDismissReason::Expired)]);
}

/// L1: курсор над одной карточкой ставит на паузу весь стек.
#[test]
fn hover_pauses_whole_stack() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").duration(1.0));
    let b = toasts.push(Toast::info("b").sticky());
    run(&rig, &mut toasts, 4);
    let c = card_rect(&rig, &toasts, b).center();
    step(&rig, &mut toasts, vec![Event::PointerMoved(c)]);
    run(&rig, &mut toasts, 2);
    assert_eq!(step(&rig, &mut toasts, vec![]).1, Duration::MAX);
    let ev = run(&rig, &mut toasts, 40);
    assert!(ev.dismissed.is_empty(), "a стоит, пока курсор над b");
    step(
        &rig,
        &mut toasts,
        vec![Event::PointerMoved(egui::pos2(5.0, 5.0))],
    );
    let ev = run(&rig, &mut toasts, 14);
    assert_eq!(ev.dismissed, vec![(a, ToastDismissReason::Expired)]);
}

/// L3: крестик выключен; публичные rect.
#[test]
fn close_button_off_and_public_rects() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").sticky().close_button(false));
    assert_eq!(toasts.card_rect(rig.ctx(), id), None, "до кадра");
    run(&rig, &mut toasts, 3);
    assert!(toasts.card_rect(rig.ctx(), id).is_some());
    assert_eq!(toasts.close_button_rect(rig.ctx(), id), None);
    let id2 = toasts.push(Toast::info("b").sticky());
    run(&rig, &mut toasts, 3);
    let cross = toasts.close_button_rect(rig.ctx(), id2).unwrap();
    assert!(card_rect(&rig, &toasts, id2).contains_rect(cross));
}

/// H2: сразу после кадра перестройки клик по крестику попадает куда надо.
#[test]
fn click_right_after_relayout_hits_cross() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::info("a").sticky());
    run(&rig, &mut toasts, 4);
    let b = toasts.push(Toast::info("b").sticky());
    step(&rig, &mut toasts, vec![]);
    let pos = toasts.close_button_rect(rig.ctx(), b).unwrap().center();
    let all = click_at(&rig, &mut toasts, pos);
    assert_eq!(all.dismissed, vec![(b, ToastDismissReason::CloseButton)]);
}

mod adopt1;
mod adopt2;

#[test]
fn huge_finite_durations_do_not_panic() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(f32::MAX);
    toasts.push(Toast::info("default"));
    let own = toasts.push(Toast::info("own").duration(f32::MAX));
    let id = toasts.push(Toast::info("set").duration(1.0));
    assert!(toasts.update(id, |t| t.set_duration(f32::MAX)));
    run(&rig, &mut toasts, 6);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(
        delay,
        Duration::MAX,
        "срок дальше Duration — будить незачем"
    );
    assert!(toasts.update(id, |t| t.extend_timer(f32::MAX)));
    let ev = run(&rig, &mut toasts, 4);
    assert!(ev.dismissed.is_empty());
    assert!(
        toasts
            .queued()
            .any(|i| i.id == own && i.remaining.is_some())
    );
}

#[test]
fn keyboard_focus_on_card_button_pauses_expiry() {
    let rig = rig();
    for action in [false, true] {
        let mut toasts = Toasts::new();
        let id = toasts.push(Toast::info("a").action(7, "Undo").duration(1.0));
        run(&rig, &mut toasts, 4);
        // Tab обходит карточку: сначала кнопка действия, затем крестик.
        for _ in 0..if action { 1 } else { 2 } {
            step(&rig, &mut toasts, ev::key(egui::Key::Tab, Modifiers::NONE));
        }
        let button = rig.ctx().memory(|m| m.focused()).expect("фокус");
        assert_eq!(button != toasts.close_button_id(id), action);
        run(&rig, &mut toasts, 3);
        let (_, delay) = step(&rig, &mut toasts, vec![]);
        assert_eq!(delay, Duration::MAX, "в фокусе таймер не нужен");
        let ev = run(&rig, &mut toasts, 30);
        assert!(ev.dismissed.is_empty(), "в фокусе не истекает");
        rig.ctx().memory_mut(|m| m.surrender_focus(button));
        let ev = run(&rig, &mut toasts, 15);
        assert_eq!(ev.dismissed, vec![(id, ToastDismissReason::Expired)]);
    }
}

#[test]
fn accent_overrides_the_kind_colour_of_the_stripe() {
    let rig = rig();
    let accent = Color32::from_rgb(1, 200, 77);
    let has = |toasts: &mut Toasts| {
        let mut found = false;
        for _ in 0..4 {
            let out = rig.frame(vec![], |ui| {
                toasts.show(ui.ctx());
            });
            found = out.rects().iter().any(|r| r.fill == accent);
        }
        found
    };
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").sticky().group_key("g"));
    assert!(!has(&mut toasts), "по умолчанию — цвет вида");
    toasts.push(Toast::info("a").sticky().group_key("g").accent(accent));
    assert!(has(&mut toasts), "повтор группы приносит свой акцент");
    assert!(toasts.update(id, |t| t.set_accent(None)));
    assert!(!has(&mut toasts), "None возвращает цвет вида");
}
