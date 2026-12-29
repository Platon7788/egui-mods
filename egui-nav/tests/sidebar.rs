//! Sidebar в режиме `Expanded`: строки, группы, выбор, клавиатура,
//! AccessKit, прокрутка, закреплённый низ, простой.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use common::{circles, focused_label, glyph_center_x, inside, nodes, style, text_color};
use egui::accesskit::{Node, NodeId, Role};
use egui::{Color32, CursorIcon, Event, Key, Modifiers, Pos2, Rect, Shape, StrokeKind};
use egui_nav::{
    Badge, Glyph, Group, Header, Item, Nav, NavId, NavMode, NavOutput, NavState, Sidebar,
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
    /// Сколько кадров сообщили `mode_changed`.
    mode_changes: usize,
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
        // Затишье меряется за пару кадров: стоковая подсветка `ScrollArea` egui 0.38
        // (`delayed_highlight`) — мгновенно, её затухание проверяет `stock_scroll_hover_fade_settles`.
        let rig = Rig::new(size)
            .warmed_up()
            .with_accesskit()
            .instant_animations();
        let mut s = Self {
            rig,
            nav,
            state: NavState::default(),
            sidebar,
            last: None,
            actions: Vec::new(),
            changed: 0,
            mode_changes: 0,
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
        self.mode_changes += usize::from(out.mode_changed);
        self.last = Some(out);
        f
    }

    /// Полсекунды пустых кадров: анимация ширины (0.12 с) и задержка
    /// подсказки (0.5 с) успевают закончиться.
    fn settle_anim(&mut self) -> FrameOutput {
        let mut out = self.frame(vec![]);
        for _ in 0..40 {
            out = self.frame(vec![]);
        }
        out
    }

    /// Режим вида «t» задаёт приложение; анимация доигрывается.
    fn set_mode(&mut self, mode: NavMode) -> FrameOutput {
        self.state.set_mode("t", mode);
        self.settle_anim()
    }

    /// Перетаскивание основной кнопкой: нажатие, шаги движения, отпускание.
    fn drag(&mut self, from: Pos2, to: Pos2) -> FrameOutput {
        self.frame(ev::press(from, Modifiers::NONE));
        for i in 1..=4 {
            let p = from + (to - from) * (i as f32 / 4.0);
            self.frame(vec![Event::PointerMoved(p)]);
        }
        self.frame(ev::release(to, Modifiers::NONE));
        self.settle_anim()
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

/// Прямоугольник кнопки (`Role::Button`) с именем `label` по AccessKit.
fn button_rect(out: &FrameOutput, label: &str) -> Option<Rect> {
    nodes(out)
        .into_iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == Role::Button && n.label() == Some(label))
        .and_then(|n| n.bounds())
        .map(|b| {
            Rect::from_min_max(
                Pos2::new(b.x0 as f32, b.y0 as f32),
                Pos2::new(b.x1 as f32, b.y1 as f32),
            )
        })
}

/// Горизонтальные отрезки цвета `color`: `(y, x0, x1)`.
fn hlines(out: &FrameOutput, color: Color32) -> Vec<(f32, f32, f32)> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, stroke }
                if stroke.color == color && (points[0].y - points[1].y).abs() < 1e-3 =>
            {
                Some((points[0].y, points[0].x, points[1].x))
            }
            _ => None,
        })
        .collect()
}

/// Значки верхнего уровня `sample()` и логотип (видны в обоих режимах).
const TOP_GLYPHS: [&str; 8] = ["H", "O", "L", "X", "B", "P", "J", "S"];

fn collapsible() -> Sidebar {
    Sidebar::new("t")
        .style(style())
        .collapsible(true)
        .header(Header::new("Проект").logo(Glyph::new("H")))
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

// ---- Режимы Mini / Hidden, анимация, всплывающий список, ширина ----

#[test]
fn collapse_keeps_icon_centers_on_one_axis() {
    let st = style();
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], collapsible());
    let out = s.settle_anim();
    let expanded: Vec<f32> = TOP_GLYPHS.iter().map(|g| glyph_center_x(&out, g)).collect();

    let button = button_rect(&out, "Свернуть панель").expect("кнопка сворачивания в заголовке");
    assert!(
        inside(s.last().used_rect, button),
        "кнопка внутри панели: {button:?}"
    );
    s.settle(ev::click(button.center(), Modifiers::NONE));
    let out = s.settle_anim();
    assert_eq!(s.state.mode("t"), NavMode::Mini);
    assert_eq!(s.mode_changes, 1, "mode_changed — в одном кадре");
    let used = s.last().used_rect;
    assert!(
        (used.width() - st.mini_width).abs() < 0.5,
        "рейка: {used:?}"
    );
    for (g, e) in TOP_GLYPHS.iter().zip(&expanded) {
        let m = glyph_center_x(&out, g);
        assert!((m - e).abs() <= 0.5 + 1e-3, "{g}: {e} → {m}");
        let hit = out.find_text(g).expect("значок");
        assert!(
            inside(used, Rect::from_min_size(hit.pos, hit.galley.size())),
            "{g} внутри рейки"
        );
    }
    assert!(!out.has_text("Проект"), "название заголовка скрыто");

    // Обратно — кнопкой развернуть (в рейке ею служит заголовок).
    let button = button_rect(&out, "Развернуть панель").expect("кнопка разворачивания");
    s.settle(ev::click(button.center(), Modifiers::NONE));
    let out = s.settle_anim();
    assert_eq!(s.state.mode("t"), NavMode::Expanded);
    assert_eq!(s.mode_changes, 2);
    assert!(out.has_text("Проект"));
    // Без `collapsible` кнопки нет.
    let mut plain = Stand::with_sidebar(
        sample(),
        [320.0, 420.0],
        Sidebar::new("t")
            .style(st)
            .header(Header::new("Проект").logo(Glyph::new("H"))),
    );
    let out = plain.frame(vec![]);
    assert!(button_rect(&out, "Свернуть панель").is_none());
}

#[test]
fn mini_hides_labels_and_numeric_badges() {
    let st = style();
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.set_mode(NavMode::Mini);
    for t in [
        "Обзор",
        "Утечки",
        "Журнал",
        "Настройки",
        "Анализ",
        "Сервис",
        "3",
    ] {
        assert!(!out.has_text(t), "{t} в рейке не рисуется");
    }
    assert!(out.has_text("O") && out.has_text("J"), "значки на месте");
    // Число бейджа стало точкой того же вида, внутри строки.
    let leaks = row_rect(&out, "Утечки");
    let dots: Vec<_> = circles(&out)
        .into_iter()
        .filter(|c| c.fill == st.critical)
        .collect();
    assert_eq!(dots.len(), 1, "точка вместо числа");
    let dot = Rect::from_center_size(dots[0].center, egui::Vec2::splat(2.0 * dots[0].radius));
    assert!(inside(leaks, dot), "точка внутри строки: {dot:?}");
    // Заголовок группы стал тонким разделителем между группами.
    let (top, bottom) = (
        row_rect(&out, "Папка").bottom(),
        row_rect(&out, "Журнал").top(),
    );
    let used = s.last().used_rect;
    let sep: Vec<_> = hlines(&out, st.line)
        .into_iter()
        .filter(|(y, _, _)| *y >= top - 0.5 && *y <= bottom + 0.5)
        .collect();
    assert_eq!(sep.len(), 1, "один разделитель между группами: {sep:?}");
    let (_, x0, x1) = sep[0];
    assert!(
        x0 >= used.left() - 0.01 && x1 <= used.right() + 0.01,
        "внутри рейки"
    );
    // Имена строк остаются в AccessKit.
    assert!(row_rect(&out, "Журнал").is_finite());
}

#[test]
fn mini_item_without_icon_shows_first_letter() {
    let nav = Nav::new().group(
        Group::new("Г")
            .item(Item::new("Обзор", Act::Overview).icon(Glyph::new("O")))
            .item(Item::new("журнал", Act::Log)),
    );
    let st = style();
    let mut s = Stand::with(nav, [320.0, 420.0]);
    let out = s.set_mode(NavMode::Mini);
    assert!(!out.has_text("журнал"));
    let x = glyph_center_x(&out, "Ж");
    let axis = s.last().used_rect.left() + st.mini_width / 2.0;
    assert!((x - axis).abs() <= 0.5 + 1e-3, "буква на оси: {x} / {axis}");
    assert!((glyph_center_x(&out, "O") - axis).abs() <= 0.5 + 1e-3);
}

#[test]
fn mini_children_open_in_popup_and_select() {
    let mut s = Stand::new([320.0, 420.0]);
    s.set_mode(NavMode::Mini);
    assert!(!s.frame(vec![]).has_text("Лист"), "дети не строками");

    // Клик по пункту с действием и детьми: выбор и всплывающий список.
    let out = s.click("B");
    assert_eq!(s.actions, [Act::Branch]);
    assert!(out.has_text("Лист"), "всплывающий список детей");
    let row = row_rect(&out, "Ветка");
    let leaf = out.find_text("Лист").expect("пункт списка");
    assert!(leaf.pos.x >= row.right() - 0.5, "список справа от рейки");
    let out = s.settle_anim();
    assert!(out.has_text("Лист"), "список открыт и в простое");
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "открытый список не просит кадров"
    );

    // Выбор ребёнка: `selected`, действие, список закрыт.
    let out = s.click("Лист");
    assert_eq!(s.actions, [Act::Branch, Act::Leaf]);
    assert_eq!(s.state.selected(), Some(&id("Анализ/Ветка/Лист")));
    assert!(!out.has_text("Лист"), "список закрылся");

    // Клавиатура: Tab — на предка выбранного, Down — к контейнеру,
    // Right открывает список и уводит фокус в первый пункт.
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
    s.key(Key::ArrowDown);
    let out = s.key(Key::ArrowRight);
    assert!(out.has_text("Вложенный"), "Right открыл список");
    assert_eq!(focused_label(&out).as_deref(), Some("Вложенный"));
    assert_eq!(s.actions.len(), 2, "контейнер без действия");

    // Esc закрывает список и возвращает фокус на строку рейки.
    let out = s.key(Key::Escape);
    assert!(!out.has_text("Вложенный"));
    assert_eq!(focused_label(&out).as_deref(), Some("Папка"));

    // Enter тоже открывает; Enter в списке выбирает.
    let out = s.key(Key::Enter);
    assert!(out.has_text("Вложенный"), "Enter открыл список");
    assert_eq!(focused_label(&out).as_deref(), Some("Вложенный"));
    let out = s.key(Key::Enter);
    assert_eq!(s.actions, [Act::Branch, Act::Leaf, Act::Nested]);
    assert_eq!(s.state.selected(), Some(&id("Анализ/Папка/Вложенный")));
    assert!(!out.has_text("Вложенный"), "список закрылся");
    assert_eq!(focused_label(&out).as_deref(), Some("Папка"));

    // Клик по контейнеру только открывает и закрывает список.
    let out = s.click("P");
    assert!(out.has_text("Вложенный"));
    let out = s.click("P");
    assert!(!out.has_text("Вложенный"));
    assert_eq!(s.actions.len(), 3);
}

#[test]
fn selected_deep_item_marks_top_level_ancestor_in_mini() {
    let st = style();
    let mut s = Stand::new([320.0, 420.0]);
    s.state.select(&id("Анализ/Папка/Вложенный"));
    let out = s.set_mode(NavMode::Mini);
    let row = row_rect(&out, "Папка");
    let sel = out.rects_with_fill(st.selected_bg);
    assert_eq!(sel.len(), 1, "одна подложка");
    assert!(inside(row, sel[0].rect), "на предке верхнего уровня");
    let accent = out.rects_with_fill(st.accent);
    assert_eq!(accent.len(), 1, "единственная акцентная заливка — метка");
    assert!(accent[0].rect.width() <= 2.0 + 1e-3, "метка 2 px");
    assert!(inside(row, accent[0].rect));
    assert_eq!(s.state.selected(), Some(&id("Анализ/Папка/Вложенный")));
}

#[test]
fn hidden_draws_nothing_and_reports_zero_width() {
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.set_mode(NavMode::Hidden);
    assert!(out.texts().is_empty(), "{:?}", out.texts());
    assert!(out.rects().is_empty());
    assert!(
        nodes(&out)
            .iter()
            .all(|(_, n)| n.role() != Role::TreeItem && n.role() != Role::Tree),
        "строк нет и в AccessKit"
    );
    let last = s.last();
    assert_eq!(last.used_rect.width(), 0.0);
    assert_eq!(last.width, 0.0);
    for k in [Key::Tab, Key::ArrowDown, Key::Enter] {
        s.key(k);
    }
    assert!(s.actions.is_empty());
    assert_eq!(s.state.mode("t"), NavMode::Hidden, "сама не возвращается");
    assert_eq!(s.mode_changes, 0);
    // Наведение на край без `auto_hide` ничего не делает и кадров не
    // просит.
    let out = s.settle(vec![Event::PointerMoved(Pos2::new(1.0, 100.0))]);
    assert_eq!(s.state.mode("t"), NavMode::Hidden);
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn auto_hide_reveals_on_edge_hover() {
    let st = style();
    // Без флага зоны нет.
    let mut s = Stand::new([320.0, 420.0]);
    let out = s.set_mode(NavMode::Hidden);
    assert!(out.rects().is_empty());

    let sidebar = Sidebar::new("t").style(st).auto_hide(true);
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
    s.set_mode(NavMode::Mini);
    let out = s.set_mode(NavMode::Hidden);
    let zone = s.last().used_rect;
    assert!((zone.width() - 4.0).abs() < 1e-3, "зона 4 pt: {zone:?}");
    assert_eq!(zone.left(), 0.0, "у края");
    let fills = out.rects_with_fill(st.line);
    assert_eq!(fills.len(), 1, "зона нарисована");
    assert!(inside(zone, fills[0].rect));
    assert!(out.texts().is_empty());
    assert_eq!(s.mode_changes, 0);

    // Наведение возвращает прежний видимый режим.
    s.settle(vec![Event::PointerMoved(Pos2::new(2.0, 100.0))]);
    assert_eq!(s.state.mode("t"), NavMode::Mini);
    assert_eq!(s.mode_changes, 1);
    let out = s.settle_anim();
    assert!(out.has_text("O"));
    assert!((s.last().width - st.mini_width).abs() < 0.5);
}

#[test]
fn width_animation_settles_and_requests_no_more_frames() {
    let st = style();
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], collapsible());
    let out = s.settle_anim();
    assert_eq!(out.repaint_delay(), Duration::MAX);
    assert_eq!(s.last().width, st.width);

    for (mode, target) in [
        (NavMode::Mini, st.mini_width),
        (NavMode::Expanded, st.width),
    ] {
        s.state.set_mode("t", mode);
        // Кадр смены ещё рисует прежнюю ширину (так считает egui), дальше —
        // промежуточные значения.
        let out = s.frame(vec![]);
        assert!(out.repaint_delay() < Duration::MAX, "пока движется — кадры");
        let out = s.frame(vec![]);
        let w = s.last().width;
        assert!(
            w > st.mini_width + 0.5 && w < st.width - 0.5,
            "{mode:?}: ширина анимируется, {w}"
        );
        assert!(out.repaint_delay() < Duration::MAX, "пока движется — кадры");
        let out = s.settle_anim();
        assert_eq!(s.last().width, target, "{mode:?}");
        assert!((s.last().used_rect.width() - target).abs() < 0.5);
        assert_eq!(
            out.repaint_delay(),
            Duration::MAX,
            "{mode:?}: после анимации кадров нет"
        );
    }
}

#[test]
fn resize_respects_min_max_snap() {
    let st = style();
    // Без `resizable` кромки нет.
    let mut s = Stand::new([600.0, 420.0]);
    let edge = s.last().used_rect.right() - 2.0;
    s.drag(Pos2::new(edge, 200.0), Pos2::new(edge + 40.0, 200.0));
    assert_eq!(s.state.width("t"), None);

    let sidebar = Sidebar::new("t").style(st).resizable(true).snap(Some(10.0));
    let mut s = Stand::with_sidebar(sample(), [600.0, 420.0], sidebar);
    let y = 200.0;
    let edge = |s: &Stand| s.last().used_rect.right() - 2.0;
    let out = s.settle(vec![Event::PointerMoved(Pos2::new(edge(&s), y))]);
    assert_eq!(out.cursor_icon(), CursorIcon::ResizeHorizontal);

    let e = edge(&s);
    s.drag(Pos2::new(e, y), Pos2::new(e + 37.0, y));
    assert_eq!(s.state.width("t"), Some(260.0), "224 + 37 → шаг 10");
    assert_eq!(s.last().width, 260.0);
    assert!((s.last().used_rect.width() - 260.0).abs() < 0.5);

    let e = edge(&s);
    s.drag(Pos2::new(e, y), Pos2::new(e + 1000.0, y));
    assert_eq!(s.state.width("t"), Some(st.max_width));
    let e = edge(&s);
    s.drag(Pos2::new(e, y), Pos2::new(e - 1000.0, y));
    assert_eq!(s.state.width("t"), Some(st.min_width));
    assert!(
        s.actions.is_empty(),
        "перетаскивание кромки не выбирает строку"
    );

    // В рейке ширина не тянется.
    s.set_mode(NavMode::Mini);
    let e = edge(&s);
    s.drag(Pos2::new(e, y), Pos2::new(e + 100.0, y));
    assert_eq!(s.state.width("t"), Some(st.min_width));

    // Справа кромка — у левого края, тянуть надо влево.
    let sidebar = Sidebar::new("t")
        .style(st)
        .side(egui_nav::Side::Right)
        .resizable(true);
    let mut s = Stand::with_sidebar(sample(), [600.0, 420.0], sidebar);
    let e = s.last().used_rect.left() + 2.0;
    s.drag(Pos2::new(e, y), Pos2::new(e - 40.0, y));
    assert_eq!(s.state.width("t"), Some(264.0));
}

#[test]
fn min_greater_than_max_and_nan_width_are_safe() {
    for snap in [
        None,
        Some(f32::NAN),
        Some(-5.0),
        Some(0.0),
        Some(f32::INFINITY),
    ] {
        let mut st = style();
        st.min_width = 400.0;
        st.max_width = 100.0;
        st.width = f32::NAN;
        st.mini_width = f32::NAN;
        let sidebar = Sidebar::new("t").style(st).resizable(true).snap(snap);
        let mut s = Stand::with_sidebar(sample(), [600.0, 420.0], sidebar);
        s.state.set_width("t", f32::NAN);
        s.settle_anim();
        let ok = |w: f32| w.is_finite() && (100.0..=400.0).contains(&w);
        assert!(ok(s.last().width), "{snap:?}: {}", s.last().width);
        let e = s.last().used_rect.right() - 2.0;
        s.drag(Pos2::new(e, 200.0), Pos2::new(e + 50.0, 200.0));
        let stored = s.state.width("t").expect("кромка записала ширину");
        assert!(ok(stored), "{snap:?}: {stored}");
        assert!(s.last().used_rect.is_finite());
        let out = s.set_mode(NavMode::Mini);
        let w = s.last().width;
        assert!(w.is_finite() && w > 0.0, "{snap:?}: рейка {w}");
        for r in out.rects() {
            assert!(r.rect.is_finite());
        }
    }
}

#[test]
fn tooltips_only_when_enabled() {
    for on in [false, true] {
        let sidebar = Sidebar::new("t").style(style()).tooltips_in_mini(on);
        let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
        // В развёрнутой панели подсказок нет ни с флагом, ни без.
        let p = s.center_of("Обзор");
        s.frame(vec![Event::PointerMoved(p)]);
        let out = s.settle_anim();
        let n = out.texts().iter().filter(|t| *t == "Обзор").count();
        assert_eq!(n, 1, "on={on}: подпись без подсказки");

        s.set_mode(NavMode::Mini);
        let p = s.center_of("O");
        s.frame(vec![Event::PointerMoved(p)]);
        let out = s.settle_anim();
        assert_eq!(out.has_text("Обзор"), on, "on={on}");
        if on {
            assert_eq!(
                out.repaint_delay(),
                Duration::MAX,
                "показанная подсказка не просит кадров"
            );
            let tip = out.find_text("Обзор").expect("подсказка");
            assert!(
                tip.pos.x >= s.last().used_rect.right() - 0.5,
                "подсказка справа от рейки: {:?}",
                tip.pos
            );
        }
    }
}

/// Со стилем по умолчанию (не `instant_animations`) и идущими часами: наведение
/// зажигает стоковую подсветку `ScrollArea` egui 0.38 (`delayed_highlight`,
/// нарастание за `animation_time`) — несколько немедленных кадров, — и панель
/// затихает полностью, без отложенных будильников (подсказки выключены).
#[test]
fn stock_scroll_hover_fade_settles() {
    let sidebar = Sidebar::new("t").style(style()).tooltips_in_mini(false);
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
    let anim = egui::Style::default().animation_time;
    assert!(anim > 0.0);
    s.rig.ctx().all_styles_mut(|st| st.animation_time = anim);
    s.set_mode(NavMode::Mini);
    let p = s.center_of("O");
    s.frame(vec![Event::PointerMoved(p)]);
    let mut immediate = 0;
    let mut idle_at = None;
    for i in 0..30 {
        let d = s.frame(vec![]).repaint_delay();
        if d == Duration::ZERO {
            immediate += 1;
        } else {
            assert_eq!(d, Duration::MAX, "кадр {i}: лишь затишье, без будильников");
            idle_at = Some(i);
            break;
        }
    }
    let idle_at = idle_at.expect("подсветка не затихла за 30 кадров");
    // Нарастание ≈ animation_time при шаге 1/60 с (+ кадры ввода egui).
    let bound = (anim * 60.0).ceil() as usize + 3;
    assert!(
        idle_at <= bound,
        "затихла на кадре {idle_at}, ждали ≤ {bound}"
    );
    assert!(
        immediate > 0,
        "наведение не зажгло подсветку — тест ничего не проверил"
    );
}

#[test]
fn tooltip_hover_schedules_one_wake_up() {
    // Пока идёт задержка подсказки, панель просит один отложенный кадр — к
    // её концу, а не каждый кадр и не «никогда».
    for on in [false, true] {
        let sidebar = Sidebar::new("t").style(style()).tooltips_in_mini(on);
        let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
        s.set_mode(NavMode::Mini);
        let p = s.center_of("O");
        // Ввод сам даёт egui два кадра (`outstanding = 1`); дальше — только
        // то, что попросила панель.
        s.frame(vec![Event::PointerMoved(p)]);
        s.frame(vec![]);
        let out = s.frame(vec![]);
        let delay = s.rig.ctx().global_style().interaction.tooltip_delay;
        let d = out.repaint_delay();
        if on {
            assert!(
                d > Duration::ZERO && d <= Duration::from_secs_f32(delay),
                "одно пробуждение к концу задержки: {d:?}"
            );
            assert!(!out.has_text("Обзор"), "подсказка ещё не показана");
        } else {
            assert_eq!(d, Duration::MAX, "без подсказок кадров нет");
        }
    }
}

#[test]
fn mode_and_width_are_per_view() {
    let rig = Rig::new([800.0, 420.0]).warmed_up().with_accesskit();
    let nav = sample();
    let mut state = NavState::default();
    let a = Sidebar::new("a")
        .style(style())
        .collapsible(true)
        .header(Header::new("А"));
    let b = Sidebar::new("b")
        .style(style())
        .collapsible(true)
        .header(Header::new("Б"));
    state.set_mode("a", NavMode::Mini);
    state.set_width("b", 300.0);
    let run = |events: Vec<Event>, state: &mut NavState| {
        let mut outs = None;
        // Два вида рядом, у каждого своя колонка во всю высоту.
        let column = |x: f32| {
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                Pos2::new(x, 0.0),
                egui::vec2(400.0, 420.0),
            ))
        };
        let f = rig.frame(events, |ui| {
            let oa = ui.scope_builder(column(0.0), |ui| a.show(ui, &nav, state));
            let ob = ui.scope_builder(column(400.0), |ui| b.show(ui, &nav, state));
            outs = Some((oa.inner, ob.inner));
        });
        let (oa, ob) = outs.expect("кадр");
        (f, oa, ob)
    };
    let mut last = run(vec![], &mut state);
    for _ in 0..40 {
        last = run(vec![], &mut state);
    }
    let (out, oa, ob) = last;
    assert_eq!(oa.width, style().mini_width);
    assert_eq!(ob.width, 300.0);

    // Развернуть «a» её кнопкой: «b» не меняется, ширина «a» своя.
    let button = button_rect(&out, "Развернуть панель").expect("кнопка вида a");
    run(ev::click(button.center(), Modifiers::NONE), &mut state);
    let mut last = run(vec![], &mut state);
    for _ in 0..40 {
        last = run(vec![], &mut state);
    }
    let (_, oa, ob) = last;
    assert_eq!(state.mode("a"), NavMode::Expanded);
    assert_eq!(state.mode("b"), NavMode::Expanded);
    assert_eq!(oa.width, style().width, "не ширина вида b");
    assert_eq!(ob.width, 300.0);
    assert_eq!(state.width("a"), None);
}

#[test]
fn modified_arrows_keep_focus_in_panel() {
    // egui сам переводит фокус только по стрелкам без модификаторов, а
    // панель модифицированные стрелки не берёт (оставляет приложению):
    // фокус остаётся на строке.
    let mut s = Stand::new([320.0, 420.0]);
    s.key(Key::Tab);
    let out = s.key(Key::ArrowDown);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    for key in [
        Key::ArrowDown,
        Key::ArrowUp,
        Key::ArrowLeft,
        Key::ArrowRight,
    ] {
        let out = s.settle(vec![
            Event::ModifiersChanged(ctrl),
            ev::key_event(key, true, ctrl),
            ev::key_event(key, false, ctrl),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        assert_eq!(
            focused_label(&out).as_deref(),
            Some("Обзор"),
            "Ctrl+{key:?}"
        );
        let out = s.settle(vec![
            Event::ModifiersChanged(Modifiers::ALT),
            ev::key_event(Key::AltLeft, true, Modifiers::ALT),
            ev::key_event(key, true, Modifiers::ALT),
            ev::key_event(key, false, Modifiers::ALT),
            ev::key_event(Key::AltLeft, false, Modifiers::NONE),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        assert_eq!(focused_label(&out).as_deref(), Some("Обзор"), "Alt+{key:?}");
    }
    assert!(s.actions.is_empty());
    assert!(!s.state.is_open(&id("Анализ/Ветка")));
}

#[test]
fn reported_width_fed_back_to_panel_converges_and_idles() {
    // Как `Panel::exact_size(out.width)`: в следующем кадре `Ui` панели —
    // прошлая ширина минус внутренние отступы рамки (8 pt с каждой стороны).
    const MARGIN: f32 = 8.0;
    let st = style();
    let rig = Rig::new([800.0, 420.0]).warmed_up();
    let nav = sample();
    let mut state = NavState::default();
    let sidebar = collapsible();
    let mut panel_w = 100.0_f32; // ширина `Panel` до первого кадра — любая
    let mut run = |state: &mut NavState, frames: usize| {
        let mut last = None;
        for _ in 0..frames {
            let inner = Rect::from_min_size(
                Pos2::new(MARGIN, MARGIN),
                egui::vec2((panel_w - 2.0 * MARGIN).max(0.0), 420.0 - 2.0 * MARGIN),
            );
            let mut out = None;
            let f = rig.frame(vec![], |ui| {
                let r = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    sidebar.show(ui, &nav, state)
                });
                out = Some(r.inner);
            });
            let out = out.expect("кадр");
            // Ширину применяют только в следующем кадре.
            panel_w = out.width + 2.0 * MARGIN;
            last = Some((f, out));
        }
        last.expect("кадры были")
    };
    let (f, out) = run(&mut state, 40);
    assert_eq!(out.width, st.width, "развёрнутая дорастает до цели");
    assert!((out.used_rect.width() - st.width).abs() < 0.5);
    assert_eq!(f.repaint_delay(), Duration::MAX, "устоялась — кадров нет");

    for (mode, target) in [
        (NavMode::Mini, st.mini_width),
        (NavMode::Expanded, st.width),
        (NavMode::Hidden, 0.0),
        (NavMode::Expanded, st.width),
    ] {
        state.set_mode("t", mode);
        let (f, out) = run(&mut state, 40);
        assert_eq!(out.width, target, "{mode:?}");
        assert!(
            (out.used_rect.width() - target).abs() < 0.5,
            "{mode:?}: {:?}",
            out.used_rect
        );
        assert_eq!(f.repaint_delay(), Duration::MAX, "{mode:?}: кадров нет");
    }
}

#[test]
fn reported_width_change_asks_for_a_frame_then_idles() {
    // Кадр, в котором ширина сменилась, просит следующий (приложение
    // применит её только в нём). egui превращает один `request_repaint` в
    // два кадра (`outstanding = 1`, egui 0.37); дальше кадров нет.
    let mut s = Stand::new([320.0, 420.0]);
    s.settle_anim();
    s.state.set_width("t", 300.0);
    let out = s.frame(vec![]);
    assert_eq!(s.last().width, 300.0);
    assert_eq!(out.repaint_delay(), Duration::ZERO, "смена ширины — кадр");
    s.frame(vec![]);
    let out = s.frame(vec![]);
    assert_eq!(out.repaint_delay(), Duration::MAX, "дальше кадров нет");
}

#[test]
fn resize_edge_is_not_a_tab_stop() {
    let sidebar = Sidebar::new("t").style(style()).resizable(true);
    let mut s = Stand::with_sidebar(sample(), [600.0, 420.0], sidebar);
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
    s.key(Key::Tab);
    assert_eq!(
        s.rig.ctx().memory(|m| m.focused()),
        Some(other()),
        "Tab из панели — к следующему виджету, не на кромку"
    );
    // И обратно Shift+Tab — сразу в строку панели.
    let out = s.settle(ev::key(Key::Tab, Modifiers::SHIFT));
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
}

#[test]
fn toggle_labels_are_configurable() {
    // По умолчанию — прежние имена.
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], collapsible());
    let out = s.frame(vec![]);
    assert!(button_rect(&out, "Свернуть панель").is_some());

    let sidebar = collapsible().toggle_labels("Collapse sidebar", "Expand sidebar");
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
    let out = s.frame(vec![]);
    assert!(button_rect(&out, "Свернуть панель").is_none());
    let b = button_rect(&out, "Collapse sidebar").expect("своё имя «свернуть»");
    s.settle(ev::click(b.center(), Modifiers::NONE));
    let out = s.settle_anim();
    assert_eq!(s.state.mode("t"), NavMode::Mini);
    assert!(
        button_rect(&out, "Expand sidebar").is_some(),
        "своё имя «развернуть»"
    );
    assert!(button_rect(&out, "Развернуть панель").is_none());
}

/// Приложение, которое каждый кадр отдаёт `out.width` своей `Panel` с
/// внутренними отступами рамки `MARGIN` (ширина применяется в следующем
/// кадре).
struct Feed {
    rig: Rig,
    nav: Nav<Act>,
    state: NavState,
    sidebar: Sidebar,
    /// Внешняя ширина `Panel`.
    panel_w: f32,
    /// `true` — как `Panel::exact_size(out.width)` в egui: `out.width` —
    /// внешняя ширина, `Ui` уже на `2 * MARGIN`. `false` — приложение
    /// прибавляет отступы само (`exact_size(out.width + 2 * MARGIN)`).
    outer: bool,
}

impl Feed {
    const MARGIN: f32 = 8.0;

    fn new(sidebar: Sidebar, outer: bool) -> Self {
        Self {
            rig: Rig::new([800.0, 420.0]).warmed_up(),
            nav: sample(),
            state: NavState::default(),
            sidebar,
            panel_w: 100.0,
            outer,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> (FrameOutput, NavOutput<Act>) {
        let m = Self::MARGIN;
        let inner = Rect::from_min_size(
            Pos2::new(m, m),
            egui::vec2((self.panel_w - 2.0 * m).max(0.0), 420.0 - 2.0 * m),
        );
        let (nav, state, sidebar) = (&self.nav, &mut self.state, &self.sidebar);
        let mut out = None;
        let f = self.rig.frame(events, |ui| {
            let r = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                sidebar.show(ui, nav, state)
            });
            out = Some(r.inner);
        });
        let out = out.expect("кадр");
        self.panel_w = if self.outer {
            out.width
        } else {
            out.width + 2.0 * m
        };
        (f, out)
    }

    fn settle(&mut self) -> (FrameOutput, NavOutput<Act>) {
        let mut last = self.frame(vec![]);
        for _ in 0..40 {
            last = self.frame(vec![]);
        }
        last
    }
}

#[test]
fn auto_hide_zone_survives_width_feedback() {
    let st = style();
    let sidebar = || Sidebar::new("t").style(style()).auto_hide(true);

    // Отступы прибавляет приложение: зона видна, наведение возвращает панель.
    let mut f = Feed::new(sidebar(), false);
    let (_, out) = f.settle();
    assert_eq!(out.width, st.width);
    f.state.set_mode("t", NavMode::Hidden);
    let (frame, out) = f.settle();
    assert_eq!(out.width, 4.0, "зона не пропала");
    assert!(
        (out.used_rect.width() - 4.0).abs() < 1e-3,
        "{:?}",
        out.used_rect
    );
    assert_eq!(frame.rects_with_fill(st.line).len(), 1, "зона нарисована");
    assert_eq!(frame.repaint_delay(), Duration::MAX);
    let zone = out.used_rect.center();
    f.frame(vec![Event::PointerMoved(zone)]);
    assert_eq!(
        f.state.mode("t"),
        NavMode::Expanded,
        "наведение вернуло панель"
    );
    let (frame, out) = f.settle();
    assert_eq!(out.width, st.width);
    assert!((out.used_rect.width() - st.width).abs() < 0.5);
    assert_eq!(frame.repaint_delay(), Duration::MAX);

    // Как настоящая `Panel::exact_size(out.width)`: `Ui` уже на отступы.
    // Сообщаемая ширина не усыхает кадр за кадром, в `Hidden` остаётся
    // шириной зоны (нарисовать её некуда — это вопрос отступов приложения).
    let mut f = Feed::new(sidebar(), true);
    let (frame, out) = f.settle();
    assert_eq!(out.width, st.width, "не усыхает на отступ");
    assert!((out.used_rect.width() - (st.width - 2.0 * Feed::MARGIN)).abs() < 0.5);
    assert_eq!(frame.repaint_delay(), Duration::MAX);
    f.state.set_mode("t", NavMode::Hidden);
    let (frame, out) = f.settle();
    assert_eq!(out.width, 4.0, "в Hidden — ширина зоны, не 0");
    assert_eq!(frame.repaint_delay(), Duration::MAX);
    f.state.set_mode("t", NavMode::Expanded);
    let (frame, out) = f.settle();
    assert_eq!(out.width, st.width);
    assert_eq!(frame.repaint_delay(), Duration::MAX);
}

// ---- Сочетания клавиш пунктов ----

/// `Ctrl`, как его отдаёт настоящий бэкенд на Windows/Linux.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

fn sc(m: Modifiers, k: Key) -> egui::KeyboardShortcut {
    egui::KeyboardShortcut::new(m, k)
}

/// Дерево с сочетаниями во всех «трудных» местах: глубоко в сворачиваемой
/// группе, у выключенных и невидимых пунктов, у контейнера.
fn shortcut_nav() -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Анализ")
                .item(Item::new("Обзор", Act::Overview).shortcut(sc(Modifiers::COMMAND, Key::Num1)))
                .item(
                    Item::new("Выкл", Act::Off)
                        .enabled(false)
                        .shortcut(sc(Modifiers::COMMAND, Key::Num2)),
                )
                .item(Item::new("Ветка", Act::Branch).enabled(false).child(
                    Item::new("Лист", Act::Leaf).shortcut(sc(Modifiers::COMMAND, Key::Num3)),
                ))
                .item(
                    Item::new("Скрыт", Act::Files(0)).visible(false).child(
                        Item::new("Под скрытым", Act::Files(1))
                            .shortcut(sc(Modifiers::COMMAND, Key::Num4)),
                    ),
                )
                .item(
                    Item::container("Папка")
                        .shortcut(sc(Modifiers::COMMAND, Key::Num5))
                        .child(Item::new("Вложенный", Act::Nested)),
                ),
        )
        .group(
            Group::new("Сервис")
                .item(
                    Item::new("Инструменты", Act::Files(2)).child(
                        Item::new("Журнал", Act::Log).shortcut(sc(Modifiers::COMMAND, Key::L)),
                    ),
                )
                .item(Item::new("Копия", Act::Files(3)).shortcut(sc(Modifiers::COMMAND, Key::C)))
                .item(Item::new("Обновить", Act::Settings).shortcut(sc(Modifiers::NONE, Key::F5))),
        )
}

#[test]
fn item_shortcut_fires_and_selects_even_when_group_is_collapsed_and_panel_is_mini_or_hidden() {
    let log = id("Сервис/Инструменты/Журнал");
    let mut s = Stand::with(shortcut_nav(), [400.0, 420.0]);
    // Группа свёрнута, родитель пункта не раскрыт.
    s.state.set_group_open(&id("Сервис"), false);
    s.frame(vec![]);
    s.frame(ev::key(Key::L, CTRL));
    let out = s.last.clone().expect("кадр");
    assert_eq!(out.action, Some(Act::Log), "свёрнутая группа");
    assert!(out.selected_changed);
    assert_eq!(s.state.selected(), Some(&log));

    for mode in [NavMode::Mini, NavMode::Hidden] {
        s.state.select_none();
        s.set_mode(mode);
        let before = s.actions.len();
        s.frame(ev::key(Key::L, CTRL));
        let out = s.last.clone().expect("кадр");
        assert_eq!(out.action, Some(Act::Log), "{mode:?}");
        assert!(out.selected_changed, "{mode:?}");
        assert_eq!(s.state.selected(), Some(&log), "{mode:?}");
        assert_eq!(s.actions.len(), before + 1, "ровно один раз: {mode:?}");
        // Повторное сочетание при том же выборе: действие есть, выбор не
        // менялся.
        s.frame(ev::key(Key::L, CTRL));
        let out = s.last.clone().expect("кадр");
        assert_eq!(out.action, Some(Act::Log), "{mode:?}");
        assert!(!out.selected_changed, "{mode:?}");
    }
}

#[test]
fn second_view_with_shortcuts_false_does_not_double_fire() {
    let rig = Rig::new([800.0, 420.0]).warmed_up().with_accesskit();
    let nav = shortcut_nav();
    let mut state = NavState::default();
    let a = Sidebar::new("a").style(style());
    // Второй вид рисуется первым: без `.shortcuts(false)` сочетание забрал бы он.
    let b = Sidebar::new("b").style(style()).shortcuts(false);
    let mut run = |events: Vec<Event>| {
        let mut outs = None;
        let column = |x: f32| {
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                Pos2::new(x, 0.0),
                egui::vec2(400.0, 420.0),
            ))
        };
        rig.frame(events, |ui| {
            let ob = ui.scope_builder(column(400.0), |ui| b.show(ui, &nav, &mut state));
            let oa = ui.scope_builder(column(0.0), |ui| a.show(ui, &nav, &mut state));
            outs = Some((oa.inner, ob.inner));
        });
        outs.expect("кадр")
    };
    run(vec![]);
    run(vec![]);
    let (oa, ob) = run(ev::key(Key::Num1, CTRL));
    assert_eq!(ob.action, None, "вид без сочетаний");
    assert!(!ob.selected_changed);
    assert_eq!(oa.action, Some(Act::Overview));
    assert!(oa.selected_changed);
    let (oa, ob) = run(vec![]);
    assert_eq!((oa.action, ob.action), (None, None), "не повторяется");
}

#[test]
fn disabled_and_hidden_items_shortcuts_do_not_fire() {
    let mut s = Stand::with(shortcut_nav(), [400.0, 420.0]);
    for (key, what) in [
        (Key::Num2, "выключенный пункт"),
        (Key::Num3, "ребёнок выключенного"),
        (Key::Num4, "под невидимым"),
    ] {
        s.frame(ev::key(key, CTRL));
        let out = s.last.clone().expect("кадр");
        assert_eq!(out.action, None, "{what}");
        assert!(!out.selected_changed, "{what}");
    }
    assert_eq!(s.state.selected(), None);
    assert!(s.actions.is_empty());
}

#[test]
fn container_shortcut_does_not_select() {
    let mut s = Stand::with(shortcut_nav(), [400.0, 420.0]);
    s.frame(ev::key(Key::Num5, CTRL));
    let out = s.last.clone().expect("кадр");
    assert_eq!(out.action, None);
    assert!(!out.selected_changed);
    assert_eq!(s.state.selected(), None);
    // Контейнер — не кандидат: его клавиша не съедена, остаётся другим.
    let left = s.rig.ctx().input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key {
                    key: Key::Num5,
                    pressed: true,
                    ..
                }
            )
        })
    });
    assert!(left, "сочетание контейнера не съедено");
}

#[test]
fn ctrl_c_shortcut_fires_from_copy_event() {
    let mut s = Stand::with(shortcut_nav(), [400.0, 420.0]);
    // egui-winit превращает Ctrl+C в `Event::Copy` и `Event::Key` не шлёт.
    s.frame(vec![Event::Copy]);
    let out = s.last.clone().expect("кадр");
    assert_eq!(out.action, Some(Act::Files(3)));
    assert_eq!(s.state.selected(), Some(&id("Сервис/Копия")));
}

#[test]
fn bare_key_shortcut_is_ignored_while_text_edit_has_focus() {
    let rig = Rig::new([600.0, 420.0]).warmed_up().with_accesskit();
    let nav = shortcut_nav().group(
        Group::new("Буквы")
            .item(Item::new("Буква", Act::Files(7)).shortcut(sc(Modifiers::NONE, Key::R))),
    );
    let mut state = NavState::default();
    let sidebar = Sidebar::new("t").style(style());
    let mut text = String::new();
    let mut run = |events: Vec<Event>, focus_text: bool| {
        let mut out = None;
        rig.frame(events, |ui| {
            out = Some(sidebar.show(ui, &nav, &mut state));
            let te = ui.put(
                Rect::from_min_size(Pos2::new(450.0, 10.0), egui::vec2(120.0, 20.0)),
                egui::TextEdit::singleline(&mut text),
            );
            if focus_text {
                te.request_focus();
            }
        });
        out.expect("кадр")
    };
    run(vec![], true);
    run(vec![], true);
    assert_eq!(
        run(ev::key(Key::R, Modifiers::NONE), true).action,
        None,
        "буква без модификаторов — у поля"
    );
    assert_eq!(
        run(ev::key(Key::F5, Modifiers::NONE), true).action,
        Some(Act::Settings),
        "F5 ничего не вводит"
    );
    assert_eq!(
        run(ev::key(Key::L, CTRL), true).action,
        Some(Act::Log),
        "Ctrl+L полю не нужен"
    );
    // Фокус ушёл из поля — буква снова работает.
    rig.ctx()
        .memory_mut(|m| m.surrender_focus(m.focused().expect("фокус в поле")));
    run(vec![], false);
    assert_eq!(
        run(ev::key(Key::R, Modifiers::NONE), false).action,
        Some(Act::Files(7))
    );
}

#[test]
fn click_moves_keyboard_focus_when_focus_was_in_panel() {
    let mut s = Stand::new([320.0, 420.0]);
    s.key(Key::Tab);
    let out = s.key(Key::ArrowDown);
    assert_eq!(focused_label(&out).as_deref(), Some("Обзор"));
    // Фокус в панели: клик переносит его на кликнутую строку.
    let out = s.click("Журнал");
    assert_eq!(focused_label(&out).as_deref(), Some("Журнал"));
    assert_eq!(s.actions, [Act::Log]);
    // Фокус вне панели: клик его не забирает.
    s.rig.ctx().memory_mut(|m| m.request_focus(other()));
    s.settle(vec![]);
    s.click("Обзор");
    assert_eq!(s.rig.ctx().memory(|m| m.focused()), None);
}

/// Замер цены кадра на большом `Nav` (не тест поведения): 1000 пунктов —
/// 10 групп по 100, у каждого десятого — ребёнок; и 10 000 соседей в одной
/// группе. Печатает среднее время кадра (простой и кадр с клавишей — он
/// включает разбор сочетаний). Запуск:
/// `cargo test -p egui-nav --test sidebar -- --ignored --nocapture perf_`.
#[test]
#[ignore = "замер, не проверка"]
fn perf_frame_cost_large_nav() {
    use egui_nav::{Rail, Switcher};
    use std::time::Instant;

    fn big(groups: usize, per: usize) -> Nav<u32> {
        let mut nav = Nav::new();
        for g in 0..groups {
            let mut group = Group::new(format!("Группа {g}"));
            for i in 0..per {
                let n = u32::try_from(g * per + i).expect("мало");
                let mut item = Item::new(format!("Пункт {i}"), n);
                if i % 10 == 0 {
                    item = item.child(Item::new("Лист", n + 1_000_000));
                }
                group = group.item(item);
            }
            nav = nav.group(group);
        }
        nav
    }
    fn measure(label: &str, nav: &Nav<u32>, mut show: impl FnMut(&mut egui::Ui, &Nav<u32>)) {
        let rig = Rig::new([320.0, 400.0]).warmed_up();
        for _ in 0..5 {
            rig.frame(vec![], |ui| show(ui, nav));
        }
        let n = 100;
        let t = Instant::now();
        for _ in 0..n {
            rig.frame(vec![], |ui| show(ui, nav));
        }
        let idle = t.elapsed() / n;
        let t = Instant::now();
        for _ in 0..n {
            rig.frame(ev::key(Key::Q, Modifiers::NONE), |ui| show(ui, nav));
        }
        let keyed = t.elapsed() / n;
        println!("{label}: кадр {idle:?}, кадр с клавишей {keyed:?}");
    }

    let thousand = big(10, 100);
    let siblings = big(1, 10_000);
    for (name, nav) in [("1000 пунктов", &thousand), ("10 000 соседей", &siblings)] {
        let mut st = NavState::default();
        measure(&format!("{name} Sidebar"), nav, |ui, nav| {
            Sidebar::new("p").show(ui, nav, &mut st);
        });
        let mut st = NavState::default();
        measure(&format!("{name} Rail"), nav, |ui, nav| {
            Rail::new("p").show(ui, nav, &mut st);
        });
        let mut st = NavState::default();
        measure(&format!("{name} Switcher"), nav, |ui, nav| {
            Switcher::new("p").show(ui, nav, &mut st);
        });
    }
}

// ---- Фокус, когда строка с ним пропала не по клавише ----

/// Фокус на «Лист» (ветка раскрыта стрелками).
fn focus_leaf(s: &mut Stand) {
    s.key(Key::Tab);
    for _ in 0..3 {
        s.key(Key::ArrowDown);
    }
    s.key(Key::ArrowRight);
    let out = s.key(Key::ArrowRight);
    assert_eq!(focused_label(&out).as_deref(), Some("Лист"));
}

#[test]
fn focus_moves_to_parent_when_app_collapses_the_branch() {
    let mut s = Stand::new([320.0, 420.0]);
    focus_leaf(&mut s);
    s.state.set_open(&id("Анализ/Ветка"), false);
    let out = s.settle(vec![]);
    assert!(!out.has_text("Лист"));
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
    // Фокус живой: клавиши работают дальше.
    let out = s.key(Key::ArrowUp);
    assert_eq!(focused_label(&out).as_deref(), Some("Утечки"));
}

#[test]
fn focus_moves_to_group_when_app_hides_the_focused_item() {
    let mut s = Stand::new([320.0, 420.0]);
    s.key(Key::Tab);
    let out = s.key(Key::End);
    assert_eq!(focused_label(&out).as_deref(), Some("Настройки"));
    let out = s.key(Key::ArrowUp);
    assert_eq!(focused_label(&out).as_deref(), Some("Журнал"));
    s.nav.groups[1].items[0].visible = false;
    let out = s.settle(vec![]);
    assert!(!out.has_text("Журнал"));
    assert_eq!(focused_label(&out).as_deref(), Some("Сервис"));
}

#[test]
fn focus_moves_to_top_level_row_when_app_switches_to_mini() {
    let mut s = Stand::new([320.0, 420.0]);
    focus_leaf(&mut s);
    let out = s.set_mode(NavMode::Mini);
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
    // И обратно: строка рейки есть и в `Expanded` — фокус на месте.
    let out = s.set_mode(NavMode::Expanded);
    assert_eq!(focused_label(&out).as_deref(), Some("Ветка"));
}

#[test]
fn focus_outside_the_panel_is_not_pulled_back_when_a_row_vanishes() {
    let mut s = Stand::new([320.0, 420.0]);
    focus_leaf(&mut s);
    // Фокус ушёл из панели, потом строка пропала: панель его не забирает.
    s.rig.ctx().memory_mut(|m| m.request_focus(other()));
    s.settle(vec![]);
    s.state.set_open(&id("Анализ/Ветка"), false);
    s.settle(vec![]);
    assert_eq!(s.rig.ctx().memory(|m| m.focused()), Some(other()));
}

#[test]
fn item_shortcut_closes_the_open_children_list_in_mini() {
    let mut s = Stand::with(shortcut_nav(), [400.0, 420.0]);
    s.set_mode(NavMode::Mini);
    let out = s.click("И");
    assert!(out.has_text("Журнал"), "список детей открыт");
    let out = s.settle(ev::key(Key::Num1, CTRL));
    assert_eq!(s.actions.last(), Some(&Act::Overview));
    assert!(!out.has_text("Журнал"), "сочетание закрыло список");
}

#[test]
fn held_mouse_button_over_rail_row_asks_for_no_tooltip_wake_up() {
    let sidebar = Sidebar::new("t").style(style()).tooltips_in_mini(true);
    let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], sidebar);
    s.set_mode(NavMode::Mini);
    let p = s.center_of("O");
    s.frame(vec![Event::PointerMoved(p)]);
    s.frame(vec![]);
    let delay = s.rig.ctx().global_style().interaction.tooltip_delay;
    let d = s.frame(vec![]).repaint_delay();
    assert!(
        d > Duration::ZERO && d <= Duration::from_secs_f32(delay),
        "наведение — одно пробуждение: {d:?}"
    );
    // Кнопка зажата и неподвижна: подсказки нет, пробуждений нет.
    s.frame(vec![ev::pointer_button(
        p,
        egui::PointerButton::Primary,
        true,
        Modifiers::NONE,
    )]);
    s.frame(vec![]);
    let out = s.frame(vec![]);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "зажатая кнопка не будит"
    );
    assert!(!out.has_text("Обзор"));
    // Отпускание снова начинает отсчёт.
    s.frame(vec![ev::pointer_button(
        p,
        egui::PointerButton::Primary,
        false,
        Modifiers::NONE,
    )]);
    s.frame(vec![]);
    let d = s.frame(vec![]).repaint_delay();
    assert!(
        d > Duration::ZERO && d <= Duration::from_secs_f32(delay),
        "после отпускания — снова отсчёт: {d:?}"
    );
}

#[test]
fn side_right_animation_keeps_outer_edge_content_visible() {
    let sidebar = Sidebar::new("t").style(style()).side(egui_nav::Side::Right);
    let mut s = Stand::with_sidebar(sample(), [600.0, 420.0], sidebar);
    s.state.select(&id("Анализ/Утечки"));
    s.set_mode(NavMode::Mini);
    s.state.set_mode("t", NavMode::Expanded);
    // Кадр посреди анимации `Mini → Expanded`.
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let used = s.last().used_rect;
    assert!(
        used.width() > style().mini_width && used.width() < style().width - 20.0,
        "анимация идёт: {used:?}"
    );
    // Бейдж «3» и метка выбора у внешнего (правого) края — внутри видимой
    // части, а не за обрезкой.
    let badge = out.find_text("3").expect("бейдж");
    assert!(
        badge.pos.x + badge.galley.size().x <= used.right() + 0.5,
        "бейдж виден: {:?} в {used:?}",
        badge.pos
    );
    let marker = out.rects_with_fill(style().accent)[0].rect;
    assert!(inside(used, marker), "метка видна: {marker:?} в {used:?}");
    assert!(used.right() - marker.right() <= 6.0, "метка у правого края");
    // В покое ширина — целевая.
    s.settle_anim();
    assert_eq!(s.last().used_rect.width(), style().width);
}

#[test]
fn marker_width_and_corner_radius_come_from_style() {
    for (w, radius) in [(4.0, 7u8), (0.0, 0)] {
        let mut st = style();
        st.marker_width = w;
        st.corner_radius = radius;
        let mut s = Stand::with_sidebar(sample(), [320.0, 420.0], Sidebar::new("t").style(st));
        s.state.select(&id("Анализ/Обзор"));
        let out = s.settle(vec![]);
        let marks = out.rects_with_fill(st.accent);
        if w > 0.0 {
            assert_eq!(marks.len(), 1);
            assert!(
                (marks[0].rect.width() - w).abs() < 1e-3,
                "{:?}",
                marks[0].rect
            );
        } else {
            assert!(marks.is_empty(), "0 — без метки");
        }
        let fill = out.rects_with_fill(st.selected_bg);
        assert_eq!(fill[0].corner_radius, egui::CornerRadius::same(radius));
    }
}

#[test]
fn glyph_color_holds_at_rest_and_yields_to_hover_and_disabled() {
    let tint = Color32::from_rgb(9, 90, 200);
    let nav = Nav::new().group(
        Group::new("Г")
            .item(Item::new("Обзор", Act::Overview).icon(Glyph::new("O").color(tint)))
            .item(Item::new("Утечки", Act::Leaks).icon(Glyph::new("L")))
            .item(
                Item::new("Выкл", Act::Off)
                    .icon(Glyph::new("X").color(tint))
                    .enabled(false),
            ),
    );
    let mut s = Stand::with(nav, [320.0, 420.0]);
    for mode in [NavMode::Expanded, NavMode::Mini] {
        s.state.select_none();
        let out = s.set_mode(mode);
        assert_eq!(text_color(&out, "O"), tint, "{mode:?}");
        assert_eq!(text_color(&out, "L"), style().fg);
        assert_eq!(text_color(&out, "X"), style().fg_disabled);
        s.state.select(&id("Г/Обзор"));
        assert_eq!(text_color(&s.frame(vec![]), "O"), tint, "выбран");
        let p = s.center_of("O");
        let out = s.settle(vec![Event::PointerMoved(p)]);
        assert_eq!(text_color(&out, "O"), style().accent, "наведение видно");
        s.settle(vec![Event::PointerGone]);
    }
}

#[test]
fn action_item_never_takes_the_selection_or_its_mark() {
    let nav = Nav::new().group(
        Group::new("Г")
            .item(Item::new("Обзор", Act::Overview))
            .item(Item::new("Окно", Act::Log).selectable(false)),
    );
    let mut s = Stand::with(nav, [320.0, 420.0]);
    s.click("Обзор");
    let marked = s.frame(vec![]).rects_with_fill(style().selected_bg);
    assert_eq!(marked.len(), 1);
    s.actions.clear();
    s.changed = 0;
    let p = s.center_of("Окно");
    // Каждый кадр после клика: метка стоит, где стояла.
    let mut frames = vec![s.frame(ev::click(p, Modifiers::NONE))];
    for _ in 0..3 {
        frames.push(s.frame(vec![]));
    }
    for out in &frames {
        let now = out.rects_with_fill(style().selected_bg);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].rect, marked[0].rect);
    }
    assert_eq!(s.actions, [Act::Log]);
    assert_eq!(s.changed, 0);
    // С клавиатуры — так же.
    s.settle(ev::key(Key::Tab, Modifiers::NONE));
    s.key(Key::End);
    s.key(Key::Enter);
    assert_eq!(s.actions, [Act::Log, Act::Log]);
    assert_eq!(s.state.selected(), Some(&id("Г/Обзор")));
}
