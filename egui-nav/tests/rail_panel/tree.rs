//! Дерево раздела, метка выбора на рейке, клавиатура (две точки Tab),
//! сочетания, AccessKit.

use super::*;

// ---- Дерево раздела ----

#[test]
fn panel_shows_only_children_of_active_section_without_group_header() {
    let st = style();
    for side in [Side::Left, Side::Right] {
        let mut s = Stand::with(sample(), SIZE, rail().side(side));
        let out = s.frame(vec![]);
        let used = s.last().used_rect;
        assert_eq!(
            s.last().width,
            st.mini_width + st.width,
            "{side:?}: рейка + панель"
        );
        assert!(
            (used.width() - (st.mini_width + st.width)).abs() < 0.5,
            "{side:?}: {used:?}"
        );
        assert_eq!(
            tree_items(&out),
            ["Обзор", "Ветка", "Папка"],
            "{side:?}: только дети активного раздела, без заголовка группы"
        );
        // Заголовок панели — название раздела; дерево AccessKit им названо.
        let title = out.find_text("Анализ").expect("заголовок панели");
        assert!(find_node(&out, Role::Tree, "Анализ").is_some(), "{side:?}");

        // Рейка — у внешнего края, панель — со стороны контента.
        let tab = tab_rect(&out, "Анализ");
        let row = row_rect(&out, "Обзор");
        match side {
            Side::Left => {
                assert!((tab.left() - used.left()).abs() <= 0.5, "{tab:?}");
                assert!(row.left() >= tab.right() - 0.5, "{row:?} / {tab:?}");
                assert!(title.pos.x >= tab.right() - 0.5);
            }
            Side::Right => {
                assert!((tab.right() - used.right()).abs() <= 0.5, "{tab:?}");
                assert!(row.right() <= tab.left() + 0.5, "{row:?} / {tab:?}");
                assert!(title.pos.x + title.galley.size().x <= tab.left() + 0.5);
            }
        }
        // Ось значков рейки — середина рейки.
        let axis = rail_axis(used, side);
        for g in RAIL_GLYPHS {
            let x = glyph_center_x(&out, g);
            assert!((x - axis).abs() <= 0.5 + 1e-3, "{side:?}: {g} {x} / {axis}");
        }
        // Значки строк панели — на оси панели (той же формулы, от её края).
        let ob = glyph_center_x(&out, "O");
        let bb = glyph_center_x(&out, "B");
        // Центр по чернилам: галлеи разных букв различаются на доли пикселя.
        assert!(
            (ob - bb).abs() <= 0.5 + 1e-3,
            "одна ось в панели: {ob} / {bb}"
        );
        let panel_left = match side {
            Side::Left => tab.right(),
            Side::Right => used.left(),
        };
        assert!((ob - (panel_left + st.mini_width / 2.0)).abs() <= 0.5 + 1e-3);
        assert!(!out.has_text("Журнал"), "{side:?}: чужой раздел не виден");

        let out = s.click_tab("Сервис");
        assert_eq!(tree_items(&out), ["Журнал", "Архив"], "{side:?}");
        assert!(out.has_text("Сервис"), "{side:?}: заголовок сменился");
        assert!(!out.has_text("Обзор"));
    }
}

#[test]
fn tree_expansion_survives_switching_sections() {
    let mut s = Stand::new();
    let out = s.click_row("Ветка");
    assert_eq!(
        s.actions,
        [Act::Branch],
        "пункт с детьми — выбор и раскрытие"
    );
    assert!(s.state.is_open(&id("Анализ/Ветка")));
    assert_eq!(tree_items(&out), ["Обзор", "Ветка", "Лист", "Папка"]);
    // Лист — пункт с действием и детьми: выбран и раскрыт.
    let out = s.click_row("Лист");
    assert_eq!(
        tree_items(&out),
        ["Обзор", "Ветка", "Лист", "Глубже", "Папка"]
    );
    assert_eq!(s.state.selected(), Some(&id("Анализ/Ветка/Лист")));

    s.click_tab("Сервис");
    let out = s.click_row("Архив");
    assert_eq!(tree_items(&out), ["Журнал", "Архив", "Старое"]);
    assert_eq!(s.actions, [Act::Branch, Act::Leaf, Act::Log]);

    // Обратно: раскрытие раздела «Анализ» сохранилось (R1).
    let out = s.click_tab("Анализ");
    assert_eq!(
        tree_items(&out),
        ["Обзор", "Ветка", "Лист", "Глубже", "Папка"]
    );
    let out = s.click_tab("Сервис");
    assert_eq!(tree_items(&out), ["Журнал", "Архив", "Старое"]);

    // Раскрытие общее с `Sidebar` на том же `NavState`.
    let rig = Rig::new(SIZE).warmed_up().with_accesskit();
    let sidebar = Sidebar::new("s").style(style());
    let mut state = s.state.clone();
    rig.frame(vec![], |ui| {
        sidebar.show(ui, &s.nav, &mut state);
    });
    let out = rig.frame(vec![], |ui| {
        sidebar.show(ui, &s.nav, &mut state);
    });
    let items = tree_items(&out);
    for l in ["Лист", "Глубже", "Старое"] {
        assert!(items.contains(&l.to_owned()), "{l}: {items:?}");
    }
}

#[test]
fn keyboard_expands_and_collapses_branches_in_panel() {
    let mut s = Stand::new();
    s.key(Key::Tab);
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    s.key(Key::ArrowDown);
    let out = s.key(Key::ArrowRight);
    assert!(s.state.is_open(&id("Анализ/Ветка")));
    assert_eq!(tree_items(&out), ["Обзор", "Ветка", "Лист", "Папка"]);
    let out = s.key(Key::ArrowRight);
    assert_eq!(focused_label(&out).as_deref(), Some("Лист"));
    let out = s.key(Key::ArrowLeft);
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"), "к родителю");
    let out = s.key(Key::ArrowLeft);
    assert!(!s.state.is_open(&id("Анализ/Ветка")));
    assert_eq!(tree_items(&out), ["Обзор", "Ветка", "Папка"]);
    s.key(Key::End);
    let out = s.key(Key::Enter);
    assert!(
        s.state.is_open(&id("Анализ/Папка")),
        "контейнер — раскрытие"
    );
    assert!(tree_items(&out).contains(&"Вложенный".to_owned()));
    s.key(Key::ArrowDown);
    s.key(Key::Enter);
    assert_eq!(s.actions, [Act::Nested]);
}

// ---- Метка выбора на рейке ----

#[test]
fn selecting_in_panel_marks_its_section_on_the_rail() {
    let st = style();
    let mut s = Stand::new();
    // Без выбора метка — у активного раздела.
    let out = s.frame(vec![]);
    assert!(marked(&out, tab_rect(&out, "Анализ")));
    assert_eq!(out.rects_with_fill(st.accent).len(), 1);

    s.click_row("Обзор");
    assert_eq!(s.actions, [Act::Overview]);
    assert_eq!(s.changed, 1);
    let out = s.frame(vec![]);
    assert!(marked(&out, tab_rect(&out, "Анализ")), "раздел выбранного");
    assert!(marked(&out, row_rect(&out, "Обзор")), "и строка панели");
    assert_eq!(out.rects_with_fill(st.accent).len(), 2);

    // Глубокий пункт помечает свой раздел.
    s.click_row("Ветка");
    s.click_row("Лист");
    let out = s.frame(vec![]);
    assert_eq!(s.state.selected(), Some(&id("Анализ/Ветка/Лист")));
    assert!(marked(&out, tab_rect(&out, "Анализ")));
    assert!(marked(&out, row_rect(&out, "Лист")));
    assert!(!marked(&out, tab_rect(&out, "Сервис")));
}

#[test]
fn selected_in_other_section_marks_that_section_not_active_one() {
    let st = style();
    for panel in [true, false] {
        let mut s = Stand::with(sample(), SIZE, rail().panel(panel));
        s.state.select(&id("Сервис/Архив/Старое"));
        s.state.set_section("t", &id("Анализ"));
        let out = s.settle(vec![]);
        assert_eq!(selected_tabs(&out), ["Анализ"], "panel={panel}: активный");
        assert!(
            marked(&out, tab_rect(&out, "Сервис")),
            "panel={panel}: метка у раздела выбранного"
        );
        assert!(!marked(&out, tab_rect(&out, "Анализ")), "panel={panel}");
        assert_eq!(
            out.rects_with_fill(st.accent).len(),
            1,
            "panel={panel}: в панели «Анализ» ничего не помечено"
        );
        if panel {
            assert_eq!(tree_items(&out), ["Обзор", "Ветка", "Папка"]);
        }
    }
}

#[test]
fn reclick_active_section_keeps_selection_and_returns_no_action() {
    let mut s = Stand::new();
    s.click_row("Папка");
    s.click_row("Вложенный");
    assert_eq!(s.actions, [Act::Nested]);
    let changed = s.changed;
    s.click_tab("Анализ");
    assert_eq!(s.actions, [Act::Nested], "действия нет");
    assert_eq!(s.changed, changed, "выбор не менялся");
    assert_eq!(s.state.selected(), Some(&id("Анализ/Папка/Вложенный")));

    // Другой раздел без выбора внутри — выбирает свой первый пункт.
    s.click_tab("Сервис");
    assert_eq!(s.actions, [Act::Nested, Act::Log]);
    s.click_tab("Сервис");
    assert_eq!(
        s.actions,
        [Act::Nested, Act::Log],
        "повторный клик — ничего"
    );
}

// ---- Клавиатура: две точки Tab ----

#[test]
fn keyboard_tab_goes_rail_then_panel_then_out() {
    let mut s = Stand::new();
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"), "рейка");
    let out = s.key(Key::ArrowDown);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Сервис"),
        "стрелки в рейке"
    );
    s.key(Key::ArrowUp);
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"), "панель");
    let out = s.key(Key::ArrowDown);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Ветка"),
        "стрелки в панели"
    );
    s.key(Key::Tab);
    assert_eq!(
        s.rig.ctx().memory(|m| m.focused()),
        Some(other()),
        "третья — следующий виджет"
    );
    let out = s.settle(ev::key(Key::Tab, Modifiers::SHIFT));
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Обзор"),
        "назад — панель"
    );
    let out = s.settle(ev::key(Key::Tab, Modifiers::SHIFT));
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Анализ"),
        "назад — рейка"
    );
    assert!(s.actions.is_empty(), "Tab и стрелки ничего не выбирают");

    // С выбором точка Tab панели — выбранная строка.
    s.click_row("Папка");
    s.click_row("Вложенный");
    s.rig.ctx().memory_mut(|m| m.request_focus(other()));
    s.settle(vec![]);
    s.settle(ev::key(Key::Tab, Modifiers::SHIFT));
    let out = s.frame(vec![]);
    assert_eq!(focused_label(&out).as_deref(), Some("Вложенный"));
}

#[test]
fn left_in_panel_root_returns_focus_to_rail_row() {
    let mut s = Stand::new();
    s.key(Key::Tab);
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    let out = s.key(Key::ArrowLeft);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Анализ"),
        "Left у корня — на раздел рейки"
    );
    let out = s.key(Key::ArrowRight);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Обзор"),
        "Right на рейке — в панель"
    );
    // Вложенная строка: Left — к родителю, не на рейку.
    s.key(Key::ArrowDown);
    s.key(Key::ArrowRight);
    s.key(Key::ArrowRight);
    let out = s.key(Key::ArrowLeft);
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
    s.key(Key::ArrowLeft);
    let out = s.key(Key::ArrowLeft);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
    assert!(s.actions.is_empty());
}

#[test]
fn esc_in_panel_returns_focus_to_marked_rail_row() {
    let mut s = Stand::new();
    s.state.select(&id("Сервис/Журнал"));
    s.state.set_section("t", &id("Анализ"));
    s.settle(vec![]);
    s.key(Key::Tab);
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    let out = s.key(Key::Escape);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Сервис"),
        "раздел с меткой выбора"
    );
    assert!(s.actions.is_empty());
}

#[test]
fn collapsing_panel_with_focus_inside_moves_focus_to_rail() {
    let mut s = Stand::with(sample(), SIZE, collapsible());
    // Порядок Tab: рейка, кнопка сворачивания в заголовке панели, панель.
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"), "рейка");
    let out = s.key(Key::Tab);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Свернуть панель"),
        "кнопка"
    );
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"), "панель");
    s.state.set_mode("t", NavMode::Mini);
    let out = s.settle_anim();
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Анализ"),
        "фокус не потерян"
    );
}

// ---- Сочетания ----

#[test]
fn shortcuts_fire_for_all_sections_not_only_active() {
    for mode in [NavMode::Expanded, NavMode::Mini, NavMode::Hidden] {
        let mut s = Stand::with(sample(), SIZE, collapsible());
        s.set_mode(mode);
        s.frame(ev::key(Key::Num1, CTRL));
        s.frame(ev::key(Key::L, CTRL));
        s.frame(ev::key(Key::O, CTRL));
        assert_eq!(
            s.actions,
            [Act::Overview, Act::Log, Act::Old],
            "{mode:?}: в свёрнутом контейнере неактивного раздела тоже"
        );
        assert_eq!(s.state.selected(), Some(&id("Сервис/Архив/Старое")));
    }
}

#[test]
fn shortcut_on_item_of_inactive_section_switches_section() {
    let mut s = Stand::new();
    s.click_row("Обзор");
    s.frame(ev::key(Key::O, CTRL));
    assert_eq!(s.actions, [Act::Overview, Act::Old]);
    assert_eq!(s.state.section("t"), Some(&id("Сервис")));
    let out = s.settle(vec![]);
    assert_eq!(selected_tabs(&out), ["Сервис"]);
    assert!(marked(&out, tab_rect(&out, "Сервис")));
    assert_eq!(
        tree_items(&out),
        ["Журнал", "Архив"],
        "панель — новый раздел"
    );
    // Закреплённый пункт раздел не меняет.
    s.click_button("Настройки");
    assert_eq!(s.state.section("t"), Some(&id("Сервис")));
}

// ---- AccessKit ----

#[test]
fn accesskit_tree_roles_in_panel() {
    let nav = sample().pinned_bottom(
        Group::new("")
            .item(Item::new("Настройки", Act::Settings).icon(Glyph::new("G")))
            .item(Item::container("Ещё").child(Item::new("Справка", Act::Reports))),
    );
    let mut s = Stand::with(nav, SIZE, rail());
    s.click_row("Ветка");
    let out = s.frame(vec![]);
    let all = nodes(&out);
    let trees: Vec<_> = all.iter().filter(|(_, n)| n.role() == Role::Tree).collect();
    assert_eq!(trees.len(), 1, "одно дерево — панель");
    assert_eq!(trees[0].1.label(), Some("Анализ"));
    let tree = trees[0].0;
    let list = all
        .iter()
        .find(|(_, n)| n.role() == Role::TabList)
        .expect("TabList")
        .0;
    for (nid, n) in &all {
        match n.role() {
            Role::TreeItem => {
                assert!(descends(&all, *nid, tree), "{:?} вне Tree", n.label());
                assert!(!descends(&all, *nid, list));
            }
            Role::Tab => assert!(!descends(&all, *nid, tree), "{:?}", n.label()),
            _ => {}
        }
    }
    let item = |l: &str| find_node(&out, Role::TreeItem, l).expect(l);
    assert_eq!(item("Ветка").is_selected(), Some(true));
    assert_eq!(item("Обзор").is_selected(), Some(false));
    assert_eq!(item("Ветка").is_expanded(), Some(true));
    assert_eq!(item("Папка").is_expanded(), Some(false));
    assert_eq!(item("Лист").is_expanded(), Some(false));
    assert_eq!(item("Обзор").is_expanded(), None);

    // Кнопки низа — `Button` без `selected`; контейнер без действия
    // недоступен (не фокусируется и не нажимается).
    s.click_button("Настройки");
    let out = s.frame(vec![]);
    let b = find_node(&out, Role::Button, "Настройки").expect("кнопка");
    assert_eq!(b.is_selected(), None, "у кнопки нет `selected`");
    let more = find_node(&out, Role::Button, "Ещё").expect("контейнер");
    assert!(more.is_disabled());
    s.click_button("Ещё");
    assert_eq!(s.actions, [Act::Branch, Act::Settings]);
}

// ---- Фокус, когда строка с ним пропала не по клавише ----

#[test]
fn shortcut_switching_section_moves_panel_focus_into_new_tree() {
    let mut s = Stand::new();
    s.key(Key::Tab);
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    // Сочетание пункта другого раздела: дерево сменилось под фокусом.
    let out = s.settle(ev::key(Key::L, CTRL));
    assert_eq!(tree_items(&out), ["Журнал", "Архив"]);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Журнал"),
        "фокус в панели — на выбранной строке нового раздела"
    );
}

#[test]
fn focus_moves_to_parent_when_app_collapses_branch_in_panel() {
    let mut s = Stand::new();
    s.state.set_open(&id("Анализ/Ветка"), true);
    s.key(Key::Tab);
    s.key(Key::Tab);
    s.key(Key::ArrowDown);
    let out = s.key(Key::ArrowDown);
    assert_eq!(focused_label(&out).as_deref(), Some("Лист"));
    s.state.set_open(&id("Анализ/Ветка"), false);
    let out = s.settle(vec![]);
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
}

#[test]
fn focus_moves_to_rail_when_focused_pinned_button_is_hidden() {
    let mut s = Stand::new();
    s.key(Key::Tab);
    let out = s.key(Key::End);
    assert_eq!(focused_label(&out).as_deref(), Some("Настройки"));
    s.nav.pinned_bottom.as_mut().expect("низ").items[0].visible = false;
    let out = s.settle(vec![]);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
}
