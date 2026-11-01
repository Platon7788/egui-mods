//! Sidebar в режиме `Expanded`: строки, группы, выбор, клавиатура,
//! AccessKit, прокрутка, закреплённый низ, простой.

use std::collections::HashMap;
use std::time::Duration;

use egui::accesskit::{Node, NodeId, Role};
use egui::{Color32, Event, Key, Modifiers, Pos2, Rect, StrokeKind, Visuals};
use egui_nav::{
    Badge, Glyph, Group, Header, Item, Nav, NavId, NavOutput, NavState, NavStyle, Sidebar,
};
use egui_test_rig::{FrameOutput, Rig, ev};

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Overview,
    Leaks,
    Off,
    Branch,
    Leaf,
    Nested,
    Log,
    Settings,
    Files(u8),
}

/// Стиль с различимыми цветами: тесты ищут фигуры по цвету.
fn style() -> NavStyle {
    let mut s = NavStyle::from_visuals(&Visuals::dark());
    s.fg = Color32::from_rgb(150, 150, 150);
    s.fg_hover = Color32::from_rgb(250, 250, 250);
    s.fg_dim = Color32::from_rgb(110, 110, 110);
    s.fg_disabled = Color32::from_rgb(70, 70, 70);
    s.bg = Color32::from_rgb(20, 21, 22);
    s.selected_bg = Color32::from_rgb(60, 61, 62);
    s.line = Color32::from_rgb(40, 41, 42);
    s.accent = Color32::from_rgb(255, 0, 128);
    s.warn = Color32::from_rgb(200, 160, 0);
    s.critical = Color32::from_rgb(220, 30, 30);
    s
}

fn sample() -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Анализ")
                .item(Item::new("Обзор", Act::Overview).icon(Glyph::new("O")))
                .item(
                    Item::new("Утечки", Act::Leaks)
                        .icon(Glyph::new("L"))
                        .badge(Badge::count(3).critical()),
                )
                .item(
                    Item::new("Выкл", Act::Off)
                        .icon(Glyph::new("X"))
                        .enabled(false),
                )
                .item(
                    Item::new("Ветка", Act::Branch)
                        .icon(Glyph::new("B"))
                        .child(Item::new("Лист", Act::Leaf).icon(Glyph::new("F"))),
                )
                .item(
                    Item::container("Папка")
                        .icon(Glyph::new("P"))
                        .child(Item::new("Вложенный", Act::Nested).icon(Glyph::new("N"))),
                ),
        )
        .group(Group::new("Сервис").item(Item::new("Журнал", Act::Log).icon(Glyph::new("J"))))
        .pinned_bottom(
            Group::new("").item(Item::new("Настройки", Act::Settings).icon(Glyph::new("S"))),
        )
}

fn id(s: &str) -> NavId {
    NavId::new(s)
}

fn other() -> egui::Id {
    egui::Id::unique("other")
}

struct Stand {
    rig: Rig,
    nav: Nav<Act>,
    state: NavState,
    sidebar: Sidebar,
    last: Option<NavOutput<Act>>,
    /// Действия всех кадров по порядку.
    actions: Vec<Act>,
    /// Сколько кадров сообщили `selected_changed`.
    changed: usize,
}

impl Stand {
    fn new(size: [f32; 2]) -> Self {
        Self::with(sample(), size)
    }

    fn with(nav: Nav<Act>, size: [f32; 2]) -> Self {
        Self::with_sidebar(nav, size, Sidebar::new("t").style(style()))
    }

    fn with_sidebar(nav: Nav<Act>, size: [f32; 2], sidebar: Sidebar) -> Self {
        // Без синхронизации модификаторов: она шлёт `ModifiersChanged` каждый
        // кадр, а это ввод — egui просит перерисовку.
        let rig = Rig::new(size).warmed_up().with_accesskit();
        let mut s = Self {
            rig,
            nav,
            state: NavState::default(),
            sidebar,
            last: None,
            actions: Vec::new(),
            changed: 0,
        };
        s.frame(vec![]);
        s.frame(vec![]);
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        let (nav, state, sidebar) = (&self.nav, &mut self.state, &self.sidebar);
        let mut out = None;
        let f = self.rig.frame(events, |ui| {
            out = Some(sidebar.show(ui, nav, state));
            // Посторонний виджет, который может держать фокус (Tab из панели).
            ui.interact(
                Rect::from_min_size(Pos2::new(300.0, 0.0), egui::vec2(10.0, 10.0)),
                other(),
                egui::Sense::click(),
            );
        });
        let out = out.expect("кадр отработал");
        self.actions.extend(out.action.clone());
        self.changed += usize::from(out.selected_changed);
        self.last = Some(out);
        f
    }

    /// Кадр с событиями и ещё три пустых: фокус egui отдаёт с запозданием.
    fn settle(&mut self, events: Vec<Event>) -> FrameOutput {
        self.frame(events);
        self.frame(vec![]);
        self.frame(vec![]);
        self.frame(vec![])
    }

    fn center_of(&mut self, text: &str) -> Pos2 {
        let out = self.frame(vec![]);
        let hit = out
            .find_text(text)
            .unwrap_or_else(|| panic!("нет текста {text}"));
        Rect::from_min_size(hit.pos, hit.galley.size()).center()
    }

    fn click(&mut self, text: &str) -> FrameOutput {
        let p = self.center_of(text);
        self.settle(ev::click(p, Modifiers::NONE))
    }

    fn key(&mut self, key: Key) -> FrameOutput {
        self.settle(ev::key(key, Modifiers::NONE))
    }

    fn last(&self) -> &NavOutput<Act> {
        self.last.as_ref().expect("был кадр")
    }
}

// ---- AccessKit: строки, их прямоугольники и фокус ----

fn nodes(out: &FrameOutput) -> Vec<(NodeId, Node)> {
    out.accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .clone()
}

fn node(out: &FrameOutput, label: &str) -> Node {
    nodes(out)
        .into_iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == Role::TreeItem && n.label() == Some(label))
        .unwrap_or_else(|| {
            let roles: Vec<_> = nodes(out)
                .into_iter()
                .map(|(_, n)| (n.role(), n.label().map(str::to_owned)))
                .collect();
            panic!("нет строки {label}: {roles:?}")
        })
}

fn row_rect(out: &FrameOutput, label: &str) -> Rect {
    let b = node(out, label).bounds().expect("у строки есть границы");
    Rect::from_min_max(
        Pos2::new(b.x0 as f32, b.y0 as f32),
        Pos2::new(b.x1 as f32, b.y1 as f32),
    )
}

fn focused_label(out: &FrameOutput) -> Option<String> {
    let update = out.accesskit_update()?;
    let focus = update.focus;
    update
        .nodes
        .iter()
        .find(|(i, _)| *i == focus)
        .and_then(|(_, n)| n.label().map(str::to_owned))
}

fn text_color(out: &FrameOutput, text: &str) -> Color32 {
    out.find_text(text)
        .unwrap_or_else(|| panic!("нет текста {text}"))
        .color
}

fn inside(outer: Rect, inner: Rect) -> bool {
    outer.expand(0.01).contains_rect(inner)
}

// ---- Тесты ----

#[test]
fn click_selects_and_returns_action_once() {
    let mut s = Stand::new([320.0, 420.0]);
    s.click("Обзор");
    assert_eq!(s.actions, [Act::Overview]);
    assert_eq!(s.changed, 1, "selected_changed — в одном кадре");
    assert_eq!(s.state.selected(), Some(&id("Анализ/Обзор")));
    s.frame(vec![]);
    assert_eq!(s.last().action, None);
    assert!(!s.last().selected_changed);
}

#[test]
fn selected_row_has_inside_marker_and_no_accent_fill() {
    let sidebar = Sidebar::new("t")
        .style(style())
        .header(Header::new("Проект").logo(Glyph::new("H")));
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
    s.state.set_open(&id("Анализ/Ветка"), true);
    s.click("Обзор");
    // Фокус на выбранной строке: Tab попадает в единую точку остановки.
    s.key(Key::Tab);
    let out = s.frame(vec![]);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    let st = style();
    let row = row_rect(&out, "Обзор");

    let sel = out.rects_with_fill(st.selected_bg);
    assert_eq!(sel.len(), 1, "одна подложка выбора");
    assert!(inside(row, sel[0].rect), "подложка внутри строки");

    let accent = out.rects_with_fill(st.accent);
    assert_eq!(accent.len(), 1, "единственная акцентная заливка — метка");
    let marker = accent[0].rect;
    assert!(marker.width() <= 2.0 + 1e-3, "метка 2 px: {marker:?}");
    assert!(inside(row, marker), "метка внутри строки");
    assert!(marker.left() - row.left() <= 6.0, "метка у левого края");

    let focus: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.width > 0.0 && r.fill == Color32::TRANSPARENT)
        .collect();
    assert_eq!(focus.len(), 1, "одна рамка фокуса");
    assert_eq!(focus[0].stroke.width, 1.0);
    assert_eq!(focus[0].stroke_kind, StrokeKind::Inside);
    assert!(inside(row, focus[0].rect), "рамка фокуса внутри строки");

    // Центры значков всех строк (глубокой, закреплённой) и логотипа — на
    // одной оси.
    let centers: Vec<f32> = ["H", "O", "L", "X", "B", "F", "P", "J", "S"]
        .iter()
        .map(|g| {
            let hit = out.find_text(g).unwrap_or_else(|| panic!("нет значка {g}"));
            hit.pos.x + hit.galley.size().x / 2.0
        })
        .collect();
    // Ось — половина ширины рейки от левого края панели; угол галлеи
    // привязан к пиксельной сетке, отсюда допуск полпикселя.
    let axis = s.last().used_rect.left() + st.mini_width / 2.0;
    for c in &centers {
        assert!((c - axis).abs() <= 0.5 + 1e-3, "ось {axis}: {centers:?}");
    }
}

#[test]
fn hover_changes_text_color_only() {
    let mut s = Stand::new([320.0, 420.0]);
    let st = style();
    let before = s.frame(vec![]);
    assert_eq!(text_color(&before, "Журнал"), st.fg);
    assert_eq!(text_color(&before, "J"), st.fg);
    let p = s.center_of("Журнал");
    let after = s.settle(vec![Event::PointerMoved(p)]);
    assert_eq!(text_color(&after, "Журнал"), st.fg_hover, "текст ярче");
    assert_eq!(text_color(&after, "J"), st.accent, "значок в цвет акцента");
    assert_eq!(text_color(&after, "Обзор"), st.fg, "соседи не меняются");
    let fills = |o: &FrameOutput| {
        let mut v: Vec<_> = o
            .rects()
            .iter()
            .map(|r| (r.fill.to_array(), r.rect.min.y as i32))
            .collect();
        v.sort_unstable();
        v
    };
    assert_eq!(
        fills(&before),
        fills(&after),
        "наведение не добавляет фигур"
    );
}

#[test]
fn disabled_item_is_not_selectable_nor_focusable() {
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.click("Выкл");
    assert!(s.actions.is_empty());
    assert_eq!(s.state.selected(), None);
    assert_eq!(text_color(&out, "Выкл"), style().fg_disabled);
    assert!(node(&out, "Выкл").is_disabled());
    s.key(Key::Tab);
    for want in ["Обзор", "Утечки", "Ветка"] {
        let out = s.key(Key::ArrowDown);
        assert_eq!(focused_label(&out).as_deref(), Some(want), "Выкл пропущен");
    }
    s.key(Key::ArrowUp);
    let out = s.key(Key::ArrowUp);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
}

#[test]
fn keyboard_walkthrough() {
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.key(Key::Tab);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Анализ"),
        "Tab — первая строка"
    );
    s.key(Key::ArrowDown);
    let out = s.key(Key::ArrowDown);
    assert_eq!(focused_label(&out).as_deref(), Some("Утечки"));
    let out = s.key(Key::ArrowDown);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Ветка"),
        "Выкл пропущен"
    );

    let out = s.key(Key::ArrowRight);
    assert!(out.has_text("Лист"), "Right раскрыл ветку");
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
    let out = s.key(Key::ArrowRight);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Лист"),
        "Right вошёл в ветку"
    );
    let out = s.key(Key::ArrowLeft);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Ветка"),
        "Left — к родителю"
    );
    let out = s.key(Key::ArrowLeft);
    assert!(!out.has_text("Лист"), "Left свернул ветку");
    assert!(!s.state.is_open(&id("Анализ/Ветка")));

    s.key(Key::Enter);
    assert_eq!(s.actions, [Act::Branch], "Enter выбрал пункт");
    assert_eq!(s.state.selected(), Some(&id("Анализ/Ветка")));

    let out = s.key(Key::End);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Настройки"),
        "End — закреплённый низ"
    );
    let out = s.key(Key::Home);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
    let out = s.key(Key::Home);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Анализ"),
        "Home на первой — на месте"
    );
    s.key(Key::ArrowDown);
    s.key(Key::Space);
    assert_eq!(
        s.actions,
        [Act::Branch, Act::Overview],
        "Space выбирает как Enter"
    );

    // Tab уводит фокус из панели: точка остановки одна.
    s.key(Key::Tab);
    assert_eq!(
        s.rig.ctx().memory(|m| m.focused()),
        Some(other()),
        "второй строки-остановки нет"
    );
    // Shift+Tab возвращает в панель — на выбранную строку.
    let out = s.settle(ev::key(Key::Tab, Modifiers::SHIFT));
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
}

#[test]
fn container_click_only_toggles() {
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.click("Папка");
    assert!(out.has_text("Вложенный"), "контейнер раскрылся");
    assert!(s.actions.is_empty(), "без действия");
    assert_eq!(s.state.selected(), None, "без выбора");
    assert_eq!(s.changed, 0);
    let out = s.click("Папка");
    assert!(!out.has_text("Вложенный"), "свернулся");
}

#[test]
fn group_header_toggles_and_hides_children() {
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.click("Сервис");
    assert!(!out.has_text("Журнал"));
    assert!(!s.state.is_group_open(&id("Сервис")));
    assert_eq!(node(&out, "Сервис").is_expanded(), Some(false));
    assert!(out.has_text("Настройки"), "закреплённая группа на месте");
    let out = s.click("Сервис");
    assert!(out.has_text("Журнал"));
    assert_eq!(node(&out, "Сервис").is_expanded(), Some(true));
    assert!(s.actions.is_empty());
}

#[test]
fn pinned_group_stays_visible_when_height_is_tiny() {
    let mut s = Stand::new([320.0, 60.0]);
    let out = s.frame(vec![]);
    let hit = out
        .find_text("Настройки")
        .expect("закреплённый пункт нарисован");
    let r = Rect::from_min_size(hit.pos, hit.galley.size());
    assert!(r.top() >= 0.0 && r.bottom() <= 60.0, "внутри экрана: {r:?}");
    assert!(
        inside(hit.clip, r),
        "не обрезан клипом: {:?} / {r:?}",
        hit.clip
    );
    // Пункты выше прокручиваются: всё, что нарисовано, обрезано клипом
    // области прокрутки и не залезает на закреплённый низ.
    for t in out
        .text_hits()
        .iter()
        .filter(|t| t.text != "Настройки" && t.text != "S")
    {
        assert!(
            t.clip.bottom() <= r.top() + 0.5,
            "{} поверх низа: {:?}",
            t.text,
            t.clip
        );
    }
    // Строки под прокруткой остаются в дереве доступности.
    assert!(row_rect(&out, "Журнал").is_finite());
    s.click("Настройки");
    assert_eq!(s.actions, [Act::Settings]);
}

#[test]
fn keyboard_focus_scrolls_row_into_view() {
    let mut s = Stand::new([320.0, 150.0]);
    s.key(Key::Tab);
    let mut out = s.frame(vec![]);
    for _ in 0..6 {
        out = s.key(Key::ArrowDown);
    }
    assert_eq!(focused_label(&out).as_deref(), Some("Журнал"));
    let hit = out
        .find_text("Журнал")
        .expect("строка с фокусом нарисована");
    let r = Rect::from_min_size(hit.pos, hit.galley.size());
    assert!(
        inside(hit.clip, r),
        "строка с фокусом прокручена в видимую часть: {r:?} / {:?}",
        hit.clip
    );
}

#[test]
fn tab_into_panel_scrolls_selected_row_into_view() {
    let mut s = Stand::new([320.0, 150.0]);
    s.state.select(&id("Сервис/Журнал"));
    s.rig.ctx().memory_mut(|m| m.request_focus(other()));
    let out = s.settle(vec![]);
    let hit = out.find_text("Журнал");
    assert!(
        hit.is_none_or(|h| !inside(h.clip, Rect::from_min_size(h.pos, h.galley.size()))),
        "предпосылка: выбранная строка вне видимой части"
    );
    // Shift+Tab так, как его отдаёт настоящий бэкенд: смена модификаторов
    // и клавиша с Shift.
    s.settle(vec![
        Event::ModifiersChanged(Modifiers::SHIFT),
        ev::key_event(Key::Tab, true, Modifiers::SHIFT),
    ]);
    let mut out = s.settle(vec![
        ev::key_event(Key::Tab, false, Modifiers::SHIFT),
        Event::ModifiersChanged(Modifiers::NONE),
    ]);
    // Прокрутка штатно анимируется (`scroll_to_me`): дать ей закончиться —
    // после неё перерисовка больше не нужна.
    for _ in 0..30 {
        out = s.frame(vec![]);
    }
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "анимация прокрутки остановилась"
    );
    assert_eq!(focused_label(&out).as_deref(), Some("Журнал"));
    let hit = out
        .find_text("Журнал")
        .expect("строка с фокусом нарисована");
    let r = Rect::from_min_size(hit.pos, hit.galley.size());
    assert!(
        inside(hit.clip, r),
        "строка с фокусом в видимой части: {r:?} / {:?}",
        hit.clip
    );
}

#[test]
fn side_right_puts_marker_at_the_outer_edge() {
    let sidebar = Sidebar::new("t").style(style()).side(egui_nav::Side::Right);
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
    s.click("Обзор");
    let out = s.frame(vec![]);
    let row = row_rect(&out, "Обзор");
    let marker = out.rects_with_fill(style().accent)[0].rect;
    assert!(inside(row, marker));
    assert!(
        row.right() - marker.right() <= 6.0,
        "метка у правого края: {marker:?}"
    );
}

#[test]
fn long_label_is_elided_in_narrow_panel() {
    let label: String = "Очень длинная подпись пункта навигации, которая не влезает "
        .repeat(3)
        .chars()
        .take(80)
        .collect();
    assert_eq!(label.chars().count(), 80);
    let nav = Nav::new().group(Group::new("Г").item(Item::new(label.clone(), Act::Log)));
    let mut st = style();
    st.min_width = 80.0;
    st.width = 120.0;
    let mut s = Stand::with_sidebar(nav, [320.0, 420.0], Sidebar::new("t").style(st));
    let out = s.frame(vec![]);
    let used = s.last().used_rect;
    assert!((used.width() - 120.0).abs() < 0.5, "{used:?}");
    let hit = out.find_text(&label).expect("подпись нарисована");
    assert!(hit.galley.elided, "многоточие");
    assert!(
        hit.pos.x + hit.galley.size().x <= used.right() + 0.5,
        "не шире панели"
    );
}

#[test]
fn empty_and_all_hidden_nav_do_not_panic() {
    let navs = [
        Nav::new(),
        Nav::new().group(Group::new("Г").item(Item::new("А", Act::Log).visible(false))),
        Nav::new().group(
            Group::new("Г")
                .collapsible(false)
                .item(Item::new("А", Act::Log).enabled(false))
                .item(Item::new("Б", Act::Leaf).enabled(false)),
        ),
    ];
    for nav in navs {
        let mut s = Stand::with(nav, [320.0, 420.0]);
        for k in [Key::Tab, Key::ArrowDown, Key::Enter, Key::End, Key::Space] {
            s.key(k);
        }
        assert!(s.actions.is_empty());
        let used = s.last().used_rect;
        assert!(used.is_finite() && used.height() <= 420.0 + 0.5, "{used:?}");
    }
}

#[test]
fn stale_selected_id_is_kept_and_nothing_is_highlighted() {
    let mut s = Stand::new([320.0, 420.0]);
    s.state.select(&id("удалённый"));
    let out = s.settle(vec![]);
    assert_eq!(s.state.selected(), Some(&id("удалённый")));
    assert!(out.rects_with_fill(style().selected_bg).is_empty());
    assert!(out.rects_with_fill(style().accent).is_empty());
    let out = s.key(Key::Tab);
    assert_eq!(
        focused_label(&out).as_deref(),
        Some("Анализ"),
        "фокус на первой строке"
    );
    assert_eq!(s.state.selected(), Some(&id("удалённый")));
}

#[test]
fn duplicate_labels_in_two_groups_do_not_share_selection() {
    let nav = Nav::new()
        .group(Group::new("А").item(Item::new("Файлы", Act::Files(1))))
        .group(Group::new("Б").item(Item::new("Файлы", Act::Files(2))));
    let mut s = Stand::with(nav, [320.0, 420.0]);
    let out = s.frame(vec![]);
    let hits: Vec<_> = out
        .text_hits()
        .into_iter()
        .filter(|t| t.text == "Файлы")
        .collect();
    assert_eq!(hits.len(), 2);
    let second = Rect::from_min_size(hits[1].pos, hits[1].galley.size());
    s.settle(ev::click(second.center(), Modifiers::NONE));
    assert_eq!(s.actions, [Act::Files(2)]);
    assert_eq!(s.state.selected(), Some(&id("Б/Файлы")));
    let out = s.frame(vec![]);
    let sel = out.rects_with_fill(style().selected_bg);
    assert_eq!(sel.len(), 1, "подсвечена одна строка");
    assert!(
        sel[0].rect.contains(second.center()),
        "та, что во второй группе"
    );
}

#[test]
fn idle_asks_for_no_repaint() {
    let mut s = Stand::new([320.0, 420.0]);
    let mut out = s.frame(vec![]);
    for _ in 0..20 {
        out = s.frame(vec![]);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX);
    // И после клика с курсором, оставшимся над строкой.
    s.click("Обзор");
    for _ in 0..20 {
        out = s.frame(vec![]);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn accesskit_roles_and_names() {
    let mut s = Stand::new([320.0, 420.0]);
    s.click("Обзор");
    let out = s.frame(vec![]);
    let all = nodes(&out);
    let trees: Vec<_> = all.iter().filter(|(_, n)| n.role() == Role::Tree).collect();
    assert_eq!(trees.len(), 1, "один узел Tree");
    let tree_id = trees[0].0;

    let labels: Vec<&str> = all
        .iter()
        .filter(|(_, n)| n.role() == Role::TreeItem)
        .filter_map(|(_, n)| n.label())
        .collect();
    for l in [
        "Анализ",
        "Обзор",
        "Утечки",
        "Выкл",
        "Ветка",
        "Папка",
        "Сервис",
        "Журнал",
        "Настройки",
    ] {
        assert!(labels.contains(&l), "нет {l}: {labels:?}");
    }

    assert_eq!(node(&out, "Обзор").is_selected(), Some(true));
    assert_eq!(node(&out, "Утечки").is_selected(), Some(false));
    assert_eq!(node(&out, "Ветка").is_expanded(), Some(false));
    assert_eq!(node(&out, "Анализ").is_expanded(), Some(true));
    assert_eq!(
        node(&out, "Журнал").is_expanded(),
        None,
        "лист не раскрывается"
    );
    assert!(node(&out, "Выкл").is_disabled());
    assert!(!node(&out, "Обзор").is_disabled());

    // Каждая строка (и закреплённая) лежит внутри узла Tree.
    let mut parent: HashMap<NodeId, NodeId> = HashMap::new();
    for (pid, n) in &all {
        for c in n.children() {
            parent.insert(*c, *pid);
        }
    }
    for (nid, n) in all.iter().filter(|(_, n)| n.role() == Role::TreeItem) {
        let mut cur = *nid;
        let mut found = false;
        while let Some(p) = parent.get(&cur) {
            if *p == tree_id {
                found = true;
                break;
            }
            cur = *p;
        }
        assert!(found, "{:?} вне Tree", n.label());
    }
}

#[test]
fn hostile_style_numbers_keep_geometry_finite() {
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e9] {
        let mut st = style();
        st.row_height = v;
        st.icon_size = v;
        st.indent = v;
        st.width = v;
        st.mini_width = v;
        st.min_width = v;
        st.max_width = v;
        st.header_height = v;
        st.fade = v;
        st.anim_secs = v;
        let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], Sidebar::new("t").style(st));
        s.state.set_open(&id("Анализ/Ветка"), true);
        let out = s.key(Key::Tab);
        let last = s.last();
        assert!(
            last.width.is_finite() && last.width >= 0.0,
            "v={v}: {}",
            last.width
        );
        assert!(last.used_rect.is_finite(), "v={v}: {:?}", last.used_rect);
        for r in out.rects() {
            assert!(r.rect.is_finite(), "v={v}: {r:?}");
        }
        for t in out.text_hits() {
            assert!(t.pos.is_finite(), "v={v}: {}", t.text);
        }
        // Строки есть и их границы конечны (при `row_height = 1e9` на экран
        // не попадает даже первая подпись, поэтому — по AccessKit).
        for l in ["Анализ", "Обзор", "Настройки"] {
            assert!(row_rect(&out, l).is_finite(), "v={v}: {l}");
        }
    }
}

#[test]
fn poisoned_state_width_is_clamped_at_read() {
    let st = style();
    for w in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e9] {
        let mut s = Stand::new([600.0, 420.0]);
        s.state.set_width("t", w);
        s.frame(vec![]);
        let last = s.last();
        assert!(
            last.width.is_finite() && (st.min_width..=st.max_width).contains(&last.width),
            "w={w}: {}",
            last.width
        );
        assert!(last.used_rect.is_finite(), "w={w}");
        assert!(last.used_rect.width() <= st.max_width + 0.5, "w={w}");
    }
    // Нормальная сохранённая ширина берётся как есть.
    let mut s = Stand::new([600.0, 420.0]);
    s.state.set_width("t", 300.0);
    s.frame(vec![]);
    assert_eq!(s.last().width, 300.0);
}

#[test]
fn oversized_glyph_font_is_clamped_to_max_size() {
    let nav = Nav::new().group(Group::new("Г").item(
        Item::new("Пункт", Act::Log).icon(Glyph::new("W").font(egui::FontId::proportional(64.0))),
    ));
    let mut s = Stand::with(nav, [320.0, 420.0]);
    let out = s.frame(vec![]);
    let hit = out.find_text("W").expect("значок нарисован");
    let font = hit.galley.job.sections[0].format.font_id.size;
    assert!(font <= Glyph::MAX_SIZE, "{font}");
}
