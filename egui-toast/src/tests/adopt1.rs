//! Заявки VectRE ADOPT-1 (2026-10-13): `Toasts::update`, группировка
//! `Toast::group_key` со счётчиком «×N», `Toasts::visible`.

use super::*;

/// Кадр с разовым шагом часов `dt`.
fn step_dt(rig: &Rig, toasts: &mut Toasts, dt: f64) -> (ToastEvents, Duration) {
    let mut ev_out = ToastEvents::default();
    let out = rig.frame_dt(dt, vec![], |ui| {
        let e = toasts.show(ui.ctx());
        ev_out.action = ev_out.action.take().or(e.action);
        ev_out.dismissed.extend(e.dismissed);
    });
    (ev_out, out.repaint_delay())
}

/// Ничего не трогаем: прыгаем по заказанным `repaint_after` (как цикл
/// событий), пока не уйдёт уведомление `id`. Возвращает время ухода и число
/// кадров; падает, если таймера нет или кадров слишком много.
fn jump_until_gone(rig: &Rig, toasts: &mut Toasts, id: ToastId) -> (f64, usize) {
    let (_, mut delay) = step(rig, toasts, vec![]);
    for frames in 1..=12 {
        assert_ne!(
            delay,
            Duration::MAX,
            "таймер не заказан, а уведомление живо"
        );
        // egui будит чуть раньше срока (на predicted_dt): у цикла событий
        // между пробуждениями проходит хотя бы кадр.
        let (ev, d) = step_dt(rig, toasts, delay.as_secs_f64().max(0.016));
        if ev.dismissed.iter().any(|(i, _)| *i == id) {
            return (rig.time(), frames);
        }
        delay = d;
    }
    panic!("уведомление не истекло за 12 пробуждений");
}

fn texts_of(rig: &Rig, toasts: &mut Toasts) -> Vec<String> {
    rig.frame(vec![], |ui| {
        toasts.show(ui.ctx());
    })
    .texts()
}

// ───────────────────────────── update ─────────────────────────────

#[test]
fn update_edits_in_place_without_moving_or_replaying_entrance() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let a = toasts.push(Toast::info("aaa"));
    let b = toasts.push(Toast::info("bbb"));
    let c = toasts.push(Toast::info("ccc"));
    run(&rig, &mut toasts, 6);
    let before: Vec<Rect> = [a, b, c]
        .iter()
        .map(|&i| card_rect(&rig, &toasts, i))
        .collect();
    let heights_known = toasts.items.iter().all(|e| e.height.is_some());
    assert!(heights_known);

    assert!(toasts.update(b, |t| {
        t.set_text("BBB");
        t.set_kind(ToastKind::Error);
    }));
    // Первый же кадр после правки уже рисует новый текст: карточку не
    // пересоздавали и не мерили заново невидимым проходом.
    let texts = texts_of(&rig, &mut toasts);
    assert!(texts.iter().any(|t| t == "BBB"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "bbb"));
    let after: Vec<Rect> = [a, b, c]
        .iter()
        .map(|&i| card_rect(&rig, &toasts, i))
        .collect();
    assert_eq!(before, after, "позиции и порядок не изменились");
    assert!(toasts.items.iter().all(|e| e.height.is_some()));
    assert_eq!(
        toasts.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![a, b, c]
    );
    assert_eq!(toasts.len(), 3);
}

#[test]
fn update_unknown_or_closing_id_is_false() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a"));
    run(&rig, &mut toasts, 3);
    assert!(!toasts.update(ToastId(999), |_| panic!("не должно вызываться")));
    toasts.dismiss(a);
    assert!(
        !toasts.update(a, |_| panic!("закрываемое не правим")),
        "закрытое кодом уходит; править его нельзя"
    );
}

#[test]
fn update_changes_tone_detail_and_action_visible_in_listing() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let id = toasts.push(Toast::info("x").action(1, "Старое"));
    run(&rig, &mut toasts, 4);
    toasts.update(id, |t| {
        t.set_kind(ToastKind::Warning);
        t.set_detail("пояснение");
        t.clear_actions();
        t.add_action(7, "Открыть");
    });
    run(&rig, &mut toasts, 2);
    let info: Vec<_> = toasts.queued().filter(|t| t.shown).collect();
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].kind, ToastKind::Warning);
    assert_eq!(info[0].detail.as_deref(), Some("пояснение"));
    assert_eq!(
        info[0].actions.first().map(|a| a.label.as_str()),
        Some("Открыть")
    );
    assert_eq!(
        info[0].actions,
        vec![ToastAction {
            id: 7,
            label: "Открыть".into(),
            payload: None,
        }]
    );
    // Кнопка нового действия работает.
    let ev = click_action(&rig, &mut toasts);
    assert_eq!(act(&ev), Some((id, 7)));
}

#[test]
fn update_extend_timer_expires_on_time_without_input() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").duration(1.0));
    run(&rig, &mut toasts, 1);
    let shown_at = rig.time();
    run(&rig, &mut toasts, 5); // 0.5 с прошло из 1.0
    assert!(toasts.update(id, |t| t.extend_timer(1.0)));
    // Кадр после правки пересчитывает будильник под новый срок.
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert!(delay > Duration::from_millis(1300), "{delay:?}");
    let (gone_at, frames) = jump_until_gone(&rig, &mut toasts, id);
    assert!(
        (gone_at - (shown_at + 2.0)).abs() < 0.05,
        "ушло в {gone_at}, ждали {}",
        shown_at + 2.0
    );
    assert!(frames <= 4, "без лишних кадров: {frames}");
}

#[test]
fn update_restart_timer_counts_full_duration_from_next_frame() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").duration(1.0));
    run(&rig, &mut toasts, 8);
    toasts.update(id, |t| t.restart_timer());
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    let started = rig.time();
    assert!(
        delay > Duration::from_millis(900) && delay <= Duration::from_millis(1100),
        "{delay:?}"
    );
    let (gone_at, _) = jump_until_gone(&rig, &mut toasts, id);
    assert!((gone_at - (started + 1.0)).abs() < 0.05, "{gone_at}");
}

#[test]
fn update_sticky_to_timed_and_back_keeps_event_driven() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").sticky());
    run(&rig, &mut toasts, 4);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX);
    toasts.update_in(rig.ctx(), id, |t| t.set_duration(0.5));
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert!(delay <= Duration::from_millis(600), "{delay:?}");
    jump_until_gone(&rig, &mut toasts, id);
    // И обратно: липкое не заводит таймер.
    let id = toasts.push(Toast::info("b").duration(1.0));
    run(&rig, &mut toasts, 3);
    toasts.update(id, |t| t.set_sticky());
    run(&rig, &mut toasts, 1);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn update_in_requests_repaint() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("a").sticky());
    run(&rig, &mut toasts, 5);
    assert!(!rig.ctx().has_requested_repaint());
    toasts.update_in(rig.ctx(), id, |t| t.set_text("b"));
    assert!(rig.ctx().has_requested_repaint());
}

// ───────────────────────────── group_key ─────────────────────────────

#[test]
fn group_key_coalesces_repeats_and_counts() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let first = toasts.push_outcome(Toast::error("Сбой").group_key("net"));
    assert_eq!((first.merged, first.count), (false, 1));
    run(&rig, &mut toasts, 4);
    let rect = card_rect(&rig, &toasts, first.id);
    let second = toasts.push_outcome(Toast::error("Сбой").group_key("net"));
    assert!(second.merged);
    assert_eq!(second.id, first.id);
    assert_eq!(second.count, 2);
    let third = toasts.push(Toast::error("Сбой").group_key("net"));
    assert_eq!(third, first.id);
    assert_eq!(toasts.len(), 1, "повтор не добавляет карточку");
    let texts = texts_of(&rig, &mut toasts);
    assert!(
        texts.iter().any(|t| t.contains("Сбой") && t.contains("×3")),
        "{texts:?}"
    );
    assert_eq!(card_rect(&rig, &toasts, first.id).min, rect.min);
    let info: Vec<_> = toasts.queued().filter(|t| t.shown).collect();
    assert_eq!(info[0].count, 3);
    assert_eq!(info[0].text, "Сбой", "text без счётчика");
}

#[test]
fn group_merge_takes_latest_content_and_keeps_slot() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let a = toasts.push(Toast::info("first").group_key(1u32));
    let b = toasts.push(Toast::info("other"));
    run(&rig, &mut toasts, 5);
    toasts.push(
        Toast::warning("second")
            .group_key(1u32)
            .action(5, "Показать"),
    );
    run(&rig, &mut toasts, 2);
    let info: Vec<_> = toasts.queued().filter(|t| t.shown).collect();
    assert_eq!(info.iter().map(|i| i.id).collect::<Vec<_>>(), vec![a, b]);
    assert_eq!(info[0].text, "second");
    assert_eq!(info[0].kind, ToastKind::Warning);
    assert_eq!(
        info[0].actions.first().map(|a| a.label.as_str()),
        Some("Показать")
    );
    assert_eq!(info[1].count, 1);
}

#[test]
fn group_merge_extends_timer_and_expires_on_time_without_input() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("m").duration(1.0).group_key("g"));
    run(&rig, &mut toasts, 1);
    run(&rig, &mut toasts, 6); // 0.6 с
    toasts.push(Toast::info("m").duration(1.0).group_key("g"));
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    let restarted = rig.time();
    assert!(
        delay > Duration::from_millis(900) && delay <= Duration::from_millis(1100),
        "срок продлён целиком: {delay:?}"
    );
    let (gone_at, frames) = jump_until_gone(&rig, &mut toasts, id);
    assert!((gone_at - (restarted + 1.0)).abs() < 0.05, "{gone_at}");
    assert!(frames <= 4, "{frames}");
    // Группа ушла вместе с карточкой: тот же ключ — снова новое уведомление.
    let again = toasts.push_outcome(Toast::info("m").group_key("g"));
    assert!(!again.merged && again.id != id && again.count == 1);
}

#[test]
fn merge_under_hover_keeps_pause_and_resumes() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("h").duration(1.0).group_key("g"));
    run(&rig, &mut toasts, 4);
    let c = card_rect(&rig, &toasts, id).center();
    step(&rig, &mut toasts, vec![Event::PointerMoved(c)]);
    run(&rig, &mut toasts, 20);
    toasts.push(Toast::info("h").duration(1.0).group_key("g"));
    let ev = run(&rig, &mut toasts, 20);
    assert!(ev.dismissed.is_empty(), "под курсором не истекает");
    step(
        &rig,
        &mut toasts,
        vec![Event::PointerMoved(egui::pos2(5.0, 5.0))],
    );
    let ev = run(&rig, &mut toasts, 15);
    assert_eq!(ev.dismissed, vec![(id, ToastDismissReason::Expired)]);
}

#[test]
fn without_group_key_repeats_are_separate_and_default_unchanged() {
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("x"));
    let b = toasts.push(Toast::info("x"));
    assert_ne!(a, b);
    assert_eq!(toasts.len(), 2);
    let c = toasts.push(Toast::info("x").group_key("k"));
    let d = toasts.push(Toast::info("x").group_key("other"));
    assert_ne!(c, d);
    assert_eq!(toasts.len(), 4);
}

#[test]
fn group_does_not_merge_into_closing_toast() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("x").group_key("k"));
    run(&rig, &mut toasts, 3);
    toasts.dismiss(a);
    let out = toasts.push_outcome(Toast::info("x").group_key("k"));
    assert!(!out.merged);
    assert_ne!(out.id, a);
}

#[test]
fn queued_toast_merges_too() {
    let rig = rig();
    let mut toasts = Toasts::new().max_visible(1).default_duration(30.0);
    toasts.push(Toast::info("front"));
    let q = toasts.push(Toast::info("queued").group_key("q"));
    run(&rig, &mut toasts, 3);
    let out = toasts.push_outcome(Toast::info("queued").group_key("q"));
    assert!(out.merged && out.id == q && out.count == 2);
    assert_eq!(toasts.len(), 2);
}

#[test]
fn sender_with_group_key_merges_on_drain() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let tx = toasts.sender(rig.ctx());
    let id = tx.send(Toast::info("t").group_key("s"));
    tx.send(Toast::info("t").group_key("s"));
    run(&rig, &mut toasts, 3);
    assert_eq!(toasts.len(), 1);
    let info: Vec<_> = toasts.queued().filter(|t| t.shown).collect();
    assert_eq!((info[0].id, info[0].count), (id, 2));
}

#[test]
fn repeat_label_is_localizable_and_counter_is_in_accesskit_label() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0).labels(ToastLabels {
        repeat: "x{n} times".into(),
        ..ToastLabels::en()
    });
    toasts.push(Toast::info("Hi").group_key(0u8));
    toasts.push(Toast::info("Hi").group_key(0u8));
    run(&rig, &mut toasts, 3);
    let texts = texts_of(&rig, &mut toasts);
    assert!(texts.iter().any(|t| t.contains("x2 times")), "{texts:?}");
    assert_eq!(ToastLabels::ru().repeat, "×{n}");
    assert_eq!(ToastLabels::en().repeat, "×{n}");
}

#[test]
fn count_saturates() {
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("x").group_key(1));
    toasts.items[0].count = u32::MAX;
    let out = toasts.push_outcome(Toast::info("x").group_key(1));
    assert_eq!((out.id, out.count), (id, u32::MAX));
}

// ───────────────────────────── queued (shown) ─────────────────────────────

#[test]
fn queued_shown_lists_toasts_in_queue_order_with_remaining() {
    let rig = rig();
    let mut toasts = Toasts::new().max_visible(2);
    let a = toasts.push(
        Toast::warning("A")
            .detail("d")
            .action(3, "Go")
            .duration(2.0),
    );
    let b = toasts.push(Toast::success("B").sticky());
    let c = toasts.push(Toast::info("C"));
    assert_eq!(
        toasts.queued().filter(|t| t.shown).count(),
        0,
        "до первого кадра нет видимых"
    );
    run(&rig, &mut toasts, 6); // прошло ~0.6 с с первого показа
    let info: Vec<ToastInfo> = toasts.queued().filter(|t| t.shown).collect();
    assert_eq!(info.len(), 2, "третье ждёт в очереди");
    assert_eq!((info[0].id, info[1].id), (a, b));
    assert_ne!(info[0].id, c);
    assert_eq!(info[0].kind, ToastKind::Warning);
    assert_eq!(info[0].text, "A");
    assert_eq!(info[0].detail.as_deref(), Some("d"));
    assert_eq!(
        info[0].actions.first().map(|a| a.label.as_str()),
        Some("Go")
    );
    assert_eq!(info[0].count, 1);
    let rem = info[0].remaining.expect("есть срок");
    assert!(
        rem > Duration::from_millis(1200) && rem < Duration::from_millis(1600),
        "{rem:?}"
    );
    assert_eq!(info[1].remaining, None, "липкое без срока");
    assert!(info[1].actions.is_empty());
}

#[test]
fn queued_is_a_pure_read_without_repaint_side_effects() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::info("s").sticky());
    run(&rig, &mut toasts, 5);
    assert!(!rig.ctx().has_requested_repaint());
    let before = toasts.items.len();
    for _ in 0..3 {
        let _ = toasts.queued().filter(|t| t.shown).count();
    }
    assert!(!rig.ctx().has_requested_repaint(), "queued не будит UI");
    assert_eq!(toasts.items.len(), before);
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn queued_remaining_is_frozen_while_paused() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let id = toasts.push(Toast::info("p").duration(3.0));
    run(&rig, &mut toasts, 4);
    let c = card_rect(&rig, &toasts, id).center();
    step(&rig, &mut toasts, vec![Event::PointerMoved(c)]);
    run(&rig, &mut toasts, 2);
    let r1 = toasts
        .queued()
        .find(|t| t.shown)
        .unwrap()
        .remaining
        .unwrap();
    run(&rig, &mut toasts, 10);
    let r2 = toasts
        .queued()
        .find(|t| t.shown)
        .unwrap()
        .remaining
        .unwrap();
    assert!(
        r1 >= r2 && r1 - r2 < Duration::from_millis(250),
        "{r1:?} {r2:?}"
    );
}

#[test]
fn queued_drops_dismissed_and_expired() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").duration(0.3));
    let b = toasts.push(Toast::info("b").sticky());
    run(&rig, &mut toasts, 3);
    assert_eq!(toasts.queued().filter(|t| t.shown).count(), 2);
    run(&rig, &mut toasts, 6);
    let ids: Vec<_> = toasts.queued().filter(|t| t.shown).map(|i| i.id).collect();
    assert_eq!(ids, vec![b]);
    assert!(!ids.contains(&a));
}
