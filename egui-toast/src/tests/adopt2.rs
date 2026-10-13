//! Заявки VectRE ADOPT-1 №4–6 (2026-10-13): `Toasts::queued`,
//! `ToastInfo::shown`, данные кнопок действий (`Toast::action_with`).

use super::*;

// ───────────────────────────── queued ─────────────────────────────

#[test]
fn queued_sees_pushed_toast_before_any_frame() {
    let mut toasts = Toasts::new();
    let a = toasts.push(Toast::info("a").duration(3.0));
    let b = toasts.push(Toast::error("b").sticky());
    let q: Vec<_> = toasts.queued().collect();
    assert_eq!(q.iter().map(|i| i.id).collect::<Vec<_>>(), vec![a, b]);
    assert!(q.iter().all(|i| !i.shown), "кадра не было");
    assert!(q.iter().all(|i| i.remaining.is_none()), "срок не идёт");
    assert_eq!((q[0].text.as_str(), q[1].kind), ("a", ToastKind::Error));
}

#[test]
fn queued_sees_sender_from_another_thread_without_frame() {
    let rig = rig();
    let mut toasts = Toasts::new();
    let tx = toasts.sender(rig.ctx());
    let id = std::thread::spawn(move || tx.send(Toast::warning("из потока").sticky()))
        .join()
        .unwrap();
    assert_eq!(toasts.len(), 0, "канал ещё не забран");
    let q: Vec<_> = toasts.queued().collect();
    assert_eq!(q.len(), 1);
    assert_eq!(
        (q[0].id, q[0].text.as_str(), q[0].shown),
        (id, "из потока", false)
    );
    assert_eq!(toasts.len(), 1, "queued забрал канал");
}

#[test]
fn queued_reports_group_counter_for_sender_repeats() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let tx = toasts.sender(rig.ctx());
    let id = tx.send(Toast::info("t").group_key("g"));
    tx.send(Toast::info("t").group_key("g"));
    tx.send(Toast::info("t").group_key("g"));
    let q: Vec<_> = toasts.queued().collect();
    assert_eq!(q.len(), 1);
    assert_eq!((q[0].id, q[0].count), (id, 3));
}

#[test]
fn queued_marks_waiting_beyond_max_visible_as_not_shown() {
    let rig = rig();
    let mut toasts = Toasts::new().max_visible(2).default_duration(30.0);
    let ids: Vec<_> = (0..4)
        .map(|i| toasts.push(Toast::info(format!("t{i}"))))
        .collect();
    run(&rig, &mut toasts, 5);
    let q: Vec<_> = toasts.queued().collect();
    assert_eq!(q.iter().map(|i| i.id).collect::<Vec<_>>(), ids);
    assert_eq!(
        q.iter().map(|i| i.shown).collect::<Vec<_>>(),
        vec![true, true, false, false]
    );
    assert!(q[0].remaining.is_some(), "у показанного срок идёт");
    assert!(q[2].remaining.is_none() && q[3].remaining.is_none());
    // `visible` согласован: ровно показанные.
    let vis: Vec<_> = toasts.visible(rig.ctx()).map(|i| i.id).collect();
    assert_eq!(vis, ids[..2]);
    assert!(toasts.visible(rig.ctx()).all(|i| i.shown));
}

#[test]
fn queued_remaining_of_shown_is_as_of_last_frame() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::info("a").duration(3.0));
    run(&rig, &mut toasts, 4);
    let r = toasts.queued().next().unwrap().remaining.unwrap();
    assert!(
        r > Duration::from_millis(2300) && r <= Duration::from_secs(3),
        "{r:?}"
    );
    // Без кадров остаток не убывает.
    assert_eq!(toasts.queued().next().unwrap().remaining, Some(r));
}

#[test]
fn queued_excludes_closing_toasts() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let a = toasts.push(Toast::info("a"));
    let b = toasts.push(Toast::info("b"));
    run(&rig, &mut toasts, 3);
    assert!(toasts.dismiss(a));
    let ids: Vec<_> = toasts.queued().map(|i| i.id).collect();
    assert_eq!(ids, vec![b], "закрываемое уже не в очереди");
    toasts.clear();
    assert_eq!(toasts.queued().count(), 0);
}

#[test]
fn queued_does_not_request_repaint_or_touch_the_queue() {
    let rig = rig();
    let mut toasts = Toasts::new();
    toasts.push(Toast::info("s").sticky());
    run(&rig, &mut toasts, 5);
    assert!(!rig.ctx().has_requested_repaint());
    for _ in 0..3 {
        let _ = toasts.queued().count();
    }
    assert!(!rig.ctx().has_requested_repaint(), "queued не будит UI");
    let (_, delay) = step(&rig, &mut toasts, vec![]);
    assert_eq!(delay, Duration::MAX);
}

/// Один и тот же сценарий; `peek` — звать ли `queued` перед кадрами.
fn scenario(peek: bool) -> (Vec<ToastInfo>, Vec<ToastEvents>) {
    let rig = rig();
    let mut toasts = Toasts::new().max_visible(2).default_duration(30.0);
    let tx = toasts.sender(rig.ctx());
    toasts.push(Toast::info("локальное").group_key("g"));
    tx.send(Toast::info("локальное").group_key("g"));
    tx.send(Toast::error("второе").action(1, "Открыть"));
    tx.send(Toast::info("третье"));
    if peek {
        assert_eq!(toasts.queued().count(), 3);
    }
    let mut evs = Vec::new();
    for _ in 0..5 {
        evs.push(step(&rig, &mut toasts, vec![]).0);
    }
    let q: Vec<_> = toasts.queued().collect();
    let vis: Vec<_> = toasts.visible(rig.ctx()).collect();
    assert_eq!(vis.len(), 2);
    (q, evs)
}

#[test]
fn queued_then_show_behaves_like_show_alone() {
    let (q0, e0) = scenario(false);
    let (q1, e1) = scenario(true);
    assert_eq!(q0, q1, "те же ids, порядок, счётчики, сроки");
    assert_eq!(e0, e1);
    assert_eq!(q0.len(), 3);
    assert_eq!(q0[0].count, 2, "группа слилась");
}

// ───────────────────────────── payload ─────────────────────────────

#[derive(Debug, PartialEq)]
struct Export {
    table: String,
}

/// Кадры + клик по кнопке «Открыть».
fn click_open(rig: &Rig, toasts: &mut Toasts) -> ToastEvents {
    run(rig, toasts, 3);
    click_action(rig, toasts)
}

#[test]
fn payload_roundtrips_from_thread_through_sender_to_click() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let tx = toasts.sender(rig.ctx());
    let id = std::thread::spawn(move || {
        tx.send(Toast::success("Готово").action_with(
            4,
            "Открыть",
            Export {
                table: "heaps".into(),
            },
        ))
    })
    .join()
    .unwrap();
    let ev = click_open(&rig, &mut toasts);
    let a = ev.action.expect("клик по кнопке");
    assert_eq!((a.toast, a.id), (id, 4));
    let p = a.payload.expect("payload доехал");
    assert_eq!(
        p.downcast_ref::<Export>(),
        Some(&Export {
            table: "heaps".into()
        })
    );
    assert_eq!(p.downcast::<Export>().unwrap().table, "heaps");
}

#[test]
fn payload_downcast_to_wrong_type_is_none() {
    let p = ToastPayload::new(7_u32);
    assert_eq!(p.downcast_ref::<u32>(), Some(&7));
    assert!(p.downcast_ref::<u64>().is_none());
    assert!(p.downcast::<String>().is_none());
    assert_eq!(*p.downcast::<u32>().unwrap(), 7);
    assert_eq!(format!("{p:?}"), "ToastPayload(..)");
}

#[test]
fn payload_equality_is_by_identity() {
    let a = ToastPayload::new(1_u8);
    let b = ToastPayload::new(1_u8);
    assert_eq!(a, a.clone());
    assert_ne!(a, b, "равные значения, но разные объекты");
    let mk = |p: Option<ToastPayload>| ToastAction {
        id: 1,
        label: "x".into(),
        payload: p,
    };
    assert_eq!(mk(Some(a.clone())), mk(Some(a.clone())));
    assert_ne!(mk(Some(a)), mk(Some(b)));
    assert_eq!(mk(None), mk(None));
}

#[test]
fn plain_action_has_no_payload() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    toasts.push(Toast::info("x").action(2, "Открыть"));
    let ev = click_open(&rig, &mut toasts);
    let a = ev.action.expect("клик");
    assert_eq!(a.id, 2);
    assert!(a.payload.is_none());
}

#[test]
fn info_exposes_actions_with_payload_presence() {
    let mut toasts = Toasts::new();
    toasts.push(
        Toast::info("x")
            .action(1, "Просто")
            .action_with(2, "С данными", 5_i32),
    );
    let q: Vec<_> = toasts.queued().collect();
    let acts = &q[0].actions;
    assert!(acts[0].payload.is_none());
    assert_eq!(
        acts[1]
            .payload
            .as_ref()
            .and_then(|p| p.downcast_ref::<i32>()),
        Some(&5)
    );
    assert_eq!(q[0].action_label.as_deref(), Some("Просто"));
}

#[test]
fn update_and_group_merge_replace_payloads_coherently() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    let id = toasts.push(
        Toast::info("x")
            .group_key("g")
            .action_with(1, "Открыть", 1_i32),
    );
    run(&rig, &mut toasts, 3);
    // Правка: убрать старую кнопку вместе с данными, добавить новую.
    toasts.update(id, |t| {
        t.clear_actions();
        t.add_action_with(2, "Открыть", 2_i32);
    });
    let a = &toasts.queued().next().unwrap().actions;
    assert_eq!(a.len(), 1);
    assert_eq!(
        a[0].payload.as_ref().unwrap().downcast_ref::<i32>(),
        Some(&2)
    );
    // Слияние группы берёт кнопки (и данные) нового уведомления.
    toasts.push(
        Toast::info("x")
            .group_key("g")
            .action_with(3, "Открыть", 3_i32),
    );
    let ev = click_open(&rig, &mut toasts);
    let a = ev.action.expect("клик");
    assert_eq!(a.id, 3);
    assert_eq!(a.payload.unwrap().downcast_ref::<i32>(), Some(&3));
}

#[test]
fn event_clone_shares_the_payload() {
    let rig = rig();
    let mut toasts = Toasts::new().default_duration(30.0);
    toasts.push(Toast::info("x").action_with(1, "Открыть", String::from("p")));
    let ev = click_open(&rig, &mut toasts);
    let a = ev.action.unwrap();
    let b = a.clone();
    assert_eq!(a, b, "клон — тот же объект");
}
