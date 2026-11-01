//! Сворачивание панели, режимы `Mini`/`Hidden`/`auto_hide`, ширина для
//! `Panel`, кромка, враждебные входы.

use super::*;

// ---- Сворачивание панели и режимы ----

#[test]
fn panel_collapse_keeps_rail_and_axis() {
    let st = style();
    for side in [Side::Left, Side::Right] {
        let mut s = Stand::with(sample(), SIZE, collapsible().side(side));
        let out = s.frame(vec![]);
        let used = s.last().used_rect;
        let axis = rail_axis(used, side);
        let centers: Vec<f32> = RAIL_GLYPHS
            .iter()
            .map(|g| glyph_center_x(&out, g))
            .collect();
        let tab_y = tab_rect(&out, "Анализ").center().y;
        for c in &centers {
            assert!((c - axis).abs() <= 0.5 + 1e-3, "{side:?}: {centers:?}");
        }

        s.click_button("Свернуть панель");
        assert_eq!(s.state.mode("t"), NavMode::Mini, "{side:?}");
        assert_eq!(s.mode_changes, 1, "{side:?}");
        let out = s.settle_anim();
        assert_eq!(s.last().width, st.mini_width, "{side:?}: только рейка");
        assert!(tree_items(&out).is_empty(), "{side:?}: панели нет");
        assert!(!out.has_text("Анализ"), "{side:?}: заголовка нет");
        let after: Vec<f32> = RAIL_GLYPHS
            .iter()
            .map(|g| glyph_center_x(&out, g))
            .collect();
        for (a, b) in centers.iter().zip(&after) {
            assert!(
                (a - b).abs() <= 0.5 + 1e-3,
                "{side:?}: {centers:?} → {after:?}"
            );
        }
        assert!(
            (tab_rect(&out, "Анализ").center().y - tab_y).abs() < 1e-3,
            "{side:?}: разделы не сдвинулись по вертикали"
        );
        assert_eq!(s.repaint_after_settle(), Duration::MAX, "{side:?}");

        s.click_button("Развернуть панель");
        assert_eq!(s.state.mode("t"), NavMode::Expanded, "{side:?}");
        assert_eq!(s.mode_changes, 2, "{side:?}");
        let out = s.settle_anim();
        assert_eq!(s.last().width, st.mini_width + st.width, "{side:?}");
        assert_eq!(tree_items(&out), ["Обзор", "Ветка", "Папка"]);
    }
}

#[test]
fn panel_collapse_toggle_labels_are_configurable() {
    let mut s = Stand::with(
        sample(),
        SIZE,
        collapsible().toggle_labels("Collapse panel", "Expand panel"),
    );
    let out = s.frame(vec![]);
    assert!(find_node(&out, Role::Button, "Свернуть панель").is_none());
    s.click_button("Collapse panel");
    let out = s.frame(vec![]);
    assert!(find_node(&out, Role::Button, "Expand panel").is_some());
    // Без `panel_collapsible` кнопки нет.
    let mut s = Stand::new();
    let out = s.frame(vec![]);
    assert!(find_node(&out, Role::Button, "Свернуть панель").is_none());
}

#[test]
fn rail_only_mode_when_panel_false() {
    let st = style();
    for mode in [NavMode::Expanded, NavMode::Mini] {
        let mut s = Stand::with(sample(), SIZE, collapsible().panel(false));
        let out = s.set_mode(mode);
        assert_eq!(s.last().width, st.mini_width, "{mode:?}");
        assert!(
            (s.last().used_rect.width() - st.mini_width).abs() < 0.5,
            "{mode:?}"
        );
        assert!(tree_items(&out).is_empty(), "{mode:?}");
        assert!(find_node(&out, Role::Tree, "Анализ").is_none());
        assert!(
            find_node(&out, Role::Button, "Свернуть панель").is_none()
                && find_node(&out, Role::Button, "Развернуть панель").is_none(),
            "{mode:?}: сворачивать нечего"
        );
        assert!(!out.has_text("Анализ") && !out.has_text("Обзор"));
    }
}

#[test]
fn hidden_mode_reports_zero_or_reveal_width() {
    let st = style();
    let mut s = Stand::new();
    let out = s.set_mode(NavMode::Hidden);
    assert!(out.texts().is_empty(), "{:?}", out.texts());
    assert!(out.rects().is_empty());
    assert!(
        nodes(&out)
            .iter()
            .all(|(_, n)| !matches!(n.role(), Role::Tab | Role::TreeItem | Role::Tree)),
        "{:?}",
        roles(&out)
    );
    assert_eq!(s.last().width, 0.0);
    assert_eq!(s.last().used_rect.width(), 0.0);
    for k in [Key::Tab, Key::ArrowDown, Key::Enter] {
        s.key(k);
    }
    assert!(s.actions.is_empty());
    s.settle(vec![Event::PointerMoved(Pos2::new(1.0, 100.0))]);
    assert_eq!(s.state.mode("t"), NavMode::Hidden, "сама не возвращается");
    assert_eq!(s.mode_changes, 0);
    // Сочетания работают и в `Hidden`, раздел переключается.
    s.frame(ev::key(Key::L, CTRL));
    assert_eq!(s.actions, [Act::Log]);
    assert_eq!(s.state.section("t"), Some(&id("Сервис")));
    assert_eq!(s.repaint_after_settle(), Duration::MAX);

    for side in [Side::Left, Side::Right] {
        let mut s = Stand::with(sample(), SIZE, collapsible().auto_hide(true).side(side));
        s.set_mode(NavMode::Mini);
        let out = s.set_mode(NavMode::Hidden);
        let zone = s.last().used_rect;
        assert_eq!(s.last().width, 4.0, "{side:?}: ширина зоны");
        assert!((zone.width() - 4.0).abs() < 1e-3, "{side:?}: {zone:?}");
        match side {
            Side::Left => assert_eq!(zone.left(), 0.0, "у внешнего края"),
            Side::Right => assert!((zone.right() - SIZE[0]).abs() < 1e-3, "{zone:?}"),
        }
        assert_eq!(out.rects_with_fill(st.line).len(), 1, "{side:?}: зона");
        assert!(out.texts().is_empty());
        assert_eq!(out.repaint_delay(), Duration::MAX, "{side:?}");

        s.settle(vec![Event::PointerMoved(zone.center())]);
        assert_eq!(s.state.mode("t"), NavMode::Mini, "{side:?}: прежний режим");
        assert_eq!(s.mode_changes, 1, "{side:?}");
        let out = s.settle_anim();
        assert_eq!(s.last().width, st.mini_width, "{side:?}");
        assert!(tab_rect(&out, "Анализ").is_finite());
        assert_eq!(out.repaint_delay(), Duration::MAX, "{side:?}");
    }
}

#[test]
fn panel_width_feedback_converges_and_idles() {
    // Как в `Sidebar`: `Ui` — прошлая ширина `Panel` минус отступы рамки,
    // приложение прибавляет отступы к `out.width` само.
    const MARGIN: f32 = 8.0;
    let st = style();
    for auto_hide in [false, true] {
        let rig = Rig::new([800.0, 420.0]).warmed_up();
        let nav = sample();
        let mut state = NavState::default();
        let rail = collapsible().auto_hide(auto_hide);
        let mut panel_w = 100.0_f32;
        let mut run = |state: &mut NavState| {
            let mut last = None;
            for _ in 0..40 {
                let inner = Rect::from_min_size(
                    Pos2::new(MARGIN, MARGIN),
                    egui::vec2((panel_w - 2.0 * MARGIN).max(0.0), 420.0 - 2.0 * MARGIN),
                );
                let mut out = None;
                let f = rig.frame(vec![], |ui| {
                    let r = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        rail.show(ui, &nav, state)
                    });
                    out = Some(r.inner);
                });
                let out = out.expect("кадр");
                panel_w = out.width + 2.0 * MARGIN;
                last = Some((f, out));
            }
            last.expect("кадры были")
        };
        let full = st.mini_width + st.width;
        let (f, out) = run(&mut state);
        assert_eq!(out.width, full, "auto_hide={auto_hide}: дорастает до цели");
        assert!((out.used_rect.width() - full).abs() < 0.5);
        assert_eq!(f.repaint_delay(), Duration::MAX);

        let hidden = if auto_hide { 4.0 } else { 0.0 };
        for (mode, target) in [
            (NavMode::Mini, st.mini_width),
            (NavMode::Expanded, full),
            (NavMode::Hidden, hidden),
            (NavMode::Expanded, full),
        ] {
            state.set_mode("t", mode);
            let (f, out) = run(&mut state);
            assert_eq!(out.width, target, "auto_hide={auto_hide}: {mode:?}");
            assert!(
                (out.used_rect.width() - target).abs() < 0.5,
                "auto_hide={auto_hide}: {mode:?}: {:?}",
                out.used_rect
            );
            assert_eq!(
                f.repaint_delay(),
                Duration::MAX,
                "auto_hide={auto_hide}: {mode:?}: кадров нет"
            );
        }
    }
}

#[test]
fn panel_resize_edge_stores_panel_width() {
    let st = style();
    // Без `resizable` кромки нет.
    let mut s = Stand::new();
    let edge = s.last().used_rect.right() - 2.0;
    s.drag(Pos2::new(edge, 200.0), Pos2::new(edge + 40.0, 200.0));
    assert_eq!(s.state.width("t"), None);

    let mut s = Stand::with(sample(), SIZE, rail().resizable(true).snap(Some(10.0)));
    let e = s.last().used_rect.right() - 2.0;
    s.drag(Pos2::new(e, 200.0), Pos2::new(e + 37.0, 200.0));
    assert_eq!(
        s.state.width("t"),
        Some(260.0),
        "в `NavState` — ширина панели: 224 + 37 → шаг 10"
    );
    assert_eq!(
        s.last().width,
        st.mini_width + 260.0,
        "наружу — рейка + панель"
    );
    let e = s.last().used_rect.right() - 2.0;
    s.drag(Pos2::new(e, 200.0), Pos2::new(e - 1000.0, 200.0));
    assert_eq!(s.state.width("t"), Some(st.min_width), "зажата снизу");

    // Справа кромка — у левого края панели.
    let mut s = Stand::with(sample(), SIZE, rail().resizable(true).side(Side::Right));
    let e = s.last().used_rect.left() + 2.0;
    s.drag(Pos2::new(e, 200.0), Pos2::new(e - 20.0, 200.0));
    assert_eq!(s.state.width("t"), Some(st.width + 20.0));
}

// ---- Враждебные входы ----

#[test]
fn long_labels_elided_in_narrow_panel() {
    let label: String = "Очень длинная подпись пункта навигации, которая не влезает "
        .repeat(3)
        .chars()
        .take(80)
        .collect();
    let title: String = "Раздел с очень длинным названием ".repeat(3);
    let nav = Nav::new().group(Group::new(title.clone()).item(Item::new(label.clone(), Act::Log)));
    let mut st = style();
    st.min_width = 80.0;
    st.width = 120.0;
    let mut s = Stand::with(nav, SIZE, Rail::new("t").style(st));
    let out = s.frame(vec![]);
    let used = s.last().used_rect;
    assert!(
        (used.width() - (st.mini_width + 120.0)).abs() < 0.5,
        "{used:?}"
    );
    for text in [&label, &title] {
        let hit = out.find_text(text).expect("нарисовано");
        assert!(hit.galley.elided, "многоточие");
        assert!(
            hit.pos.x + hit.galley.size().x <= used.right() + 0.5,
            "не шире панели"
        );
    }

    // Низкий `Ui`: закреплённый низ рейки остаётся видимым, строки панели
    // не залезают на него.
    for h in [60.0, 0.0] {
        let mut s = Stand::with(sample(), [600.0, h], rail());
        let out = s.frame(vec![]);
        let used = s.last().used_rect;
        assert!(used.is_finite() && used.height() <= h + 0.5, "{used:?}");
        for r in out.rects() {
            assert!(r.rect.is_finite());
        }
        if h > 0.0 {
            let b = button_rect(&out, "Настройки");
            assert!(
                (b.bottom() - used.bottom()).abs() <= 1.0,
                "{b:?} / {used:?}"
            );
            let g = out.find_text("G").expect("значок низа нарисован");
            let r = Rect::from_min_size(g.pos, g.galley.size());
            assert!(inside(g.clip, r), "не обрезан: {:?} / {r:?}", g.clip);
            assert!(row_rect(&out, "Папка").is_finite(), "строки в AccessKit");
        }
    }
}

#[test]
fn empty_section_shows_nothing_without_panic() {
    let navs = [
        Nav::new(),
        Nav::new().group(Group::new("Г").item(Item::new("А", Act::Log).visible(false))),
        Nav::new().group(
            Group::new("Г")
                .item(Item::new("А", Act::Log).enabled(false))
                .item(Item::new("Б", Act::Leaf).enabled(false)),
        ),
        Nav::new().group(Group::new("Г").item(Item::container("Пусто"))),
    ];
    for nav in navs {
        let mut s = Stand::with(nav, SIZE, collapsible());
        for k in [
            Key::Tab,
            Key::ArrowDown,
            Key::ArrowRight,
            Key::Enter,
            Key::ArrowLeft,
            Key::End,
            Key::Space,
            Key::Tab,
            Key::Enter,
        ] {
            s.key(k);
        }
        assert!(s.actions.is_empty());
        assert_eq!(s.state.selected(), None);
        let used = s.last().used_rect;
        assert!(used.is_finite() && used.height() <= 420.0 + 0.5, "{used:?}");
        assert_eq!(s.repaint_after_settle(), Duration::MAX);
    }

    // Раздел только с действием: заголовок есть, строк нет.
    let mut s = Stand::new();
    let out = s.click_tab("Отчёты");
    assert_eq!(s.actions, [Act::Reports]);
    assert!(tree_items(&out).is_empty());
    assert!(out.has_text("Отчёты"), "заголовок панели");
    s.key(Key::Tab);
    s.key(Key::Tab);
    assert_eq!(
        s.rig.ctx().memory(|m| m.focused()),
        Some(other()),
        "пустая панель — не точка Tab"
    );

    // Устаревший выбор и враждебная ширина в `NavState`.
    let st = style();
    for w in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e9] {
        let mut s = Stand::new();
        s.state.select(&id("удалённый"));
        s.state.set_width("t", w);
        let out = s.settle_anim();
        let width = s.last().width;
        assert!(
            width.is_finite()
                && width >= st.mini_width + st.min_width
                && width <= st.mini_width + st.max_width,
            "{w}: {width}"
        );
        assert_eq!(tree_items(&out), ["Обзор", "Ветка", "Папка"], "{w}");
        assert_eq!(
            out.rects_with_fill(st.selected_bg).len(),
            1,
            "{w}: подложка только у активного раздела"
        );
        assert_eq!(s.state.selected(), Some(&id("удалённый")));
    }
}
