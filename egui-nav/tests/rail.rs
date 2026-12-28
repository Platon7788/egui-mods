//! Rail — рейка разделов (`panel(false)`): ось значков, закреплённый низ,
//! активный раздел по виду, выбор, клавиатура, подсказки, AccessKit, простой.

mod common;

use std::time::Duration;

use common::{
    button_rect, circles, descends, find_node, focused_label, glyph_center_x, inside, nodes,
    selected_tabs, style, tab_rect, tabs,
};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Pos2, Rect};
use egui_nav::{Badge, Glyph, Group, Item, Nav, NavId, NavOutput, NavState, Rail, Side};
use egui_test_rig::{FrameOutput, Rig, ev};

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Overview,
    Leaks,
    Off,
    Hidden,
    Log,
    Reports,
    Settings,
}

/// `Ctrl`, как его отдаёт настоящий бэкенд на Windows/Linux.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// Разделы: «Анализ» (значок, бейдж-число; первый пункт выключен, второй
/// невидим), «Сервис» (значок), «Отчёты» (без значка и пунктов, с действием
/// раздела); закреплённый низ — кнопка «Настройки».
fn sample() -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Анализ")
                .icon(Glyph::new("A"))
                .badge(Badge::count(5).critical())
                .item(Item::new("Выкл", Act::Off).enabled(false))
                .item(Item::new("Скрытый", Act::Hidden).visible(false))
                .item(Item::new("Обзор", Act::Overview))
                .item(Item::new("Утечки", Act::Leaks)),
        )
        .group(
            Group::new("Сервис").icon(Glyph::new("S")).item(
                Item::new("Журнал", Act::Log)
                    .shortcut(egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::L)),
            ),
        )
        .group(Group::new("Отчёты").action(Act::Reports))
        .pinned_bottom(
            Group::new("").item(Item::new("Настройки", Act::Settings).icon(Glyph::new("G"))),
        )
}

const SECTIONS: [&str; 3] = ["Анализ", "Сервис", "Отчёты"];
/// Значки рейки: три раздела (у «Отчёты» — первая буква) и закреплённый.
const GLYPHS: [&str; 4] = ["A", "S", "О", "G"];

fn id(s: &str) -> NavId {
    NavId::new(s)
}

fn other() -> egui::Id {
    egui::Id::unique("other")
}

fn rail() -> Rail {
    Rail::new("t").style(style()).panel(false)
}

struct Stand {
    rig: Rig,
    nav: Nav<Act>,
    state: NavState,
    rail: Rail,
    last: Option<NavOutput<Act>>,
    /// Действия всех кадров по порядку.
    actions: Vec<Act>,
    /// Сколько кадров сообщили `selected_changed`.
    changed: usize,
}

impl Stand {
    fn new() -> Self {
        Self::with(sample(), [320.0, 420.0], rail())
    }

    fn with(nav: Nav<Act>, size: [f32; 2], rail: Rail) -> Self {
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
            rail,
            last: None,
            actions: Vec::new(),
            changed: 0,
        };
        s.frame(vec![]);
        s.frame(vec![]);
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        let (nav, state, rail) = (&self.nav, &mut self.state, &self.rail);
        let mut out = None;
        let f = self.rig.frame(events, |ui| {
            out = Some(rail.show(ui, nav, state));
            // Посторонний виджет, который может держать фокус (Tab из рейки).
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

    /// Полсекунды пустых кадров: задержка подсказки успевает пройти.
    fn settle_long(&mut self) -> FrameOutput {
        let mut out = self.frame(vec![]);
        for _ in 0..40 {
            out = self.frame(vec![]);
        }
        out
    }

    fn click_at(&mut self, p: Pos2) -> FrameOutput {
        self.settle(ev::click(p, Modifiers::NONE))
    }

    fn click_tab(&mut self, label: &str) -> FrameOutput {
        let out = self.frame(vec![]);
        let p = tab_rect(&out, label).center();
        self.click_at(p)
    }

    fn click_pinned(&mut self, label: &str) -> FrameOutput {
        let out = self.frame(vec![]);
        let p = button_rect(&out, label).center();
        self.click_at(p)
    }

    fn key(&mut self, key: Key) -> FrameOutput {
        self.settle(ev::key(key, Modifiers::NONE))
    }

    fn last(&self) -> &NavOutput<Act> {
        self.last.as_ref().expect("был кадр")
    }
}

fn dot_rect(c: &egui::epaint::CircleShape) -> Rect {
    Rect::from_center_size(c.center, egui::Vec2::splat(2.0 * c.radius))
}

// ---- Тесты ----

#[test]
fn rail_icons_share_one_axis_with_pinned_group() {
    let st = style();
    for side in [Side::Left, Side::Right] {
        let mut s = Stand::with(sample(), [320.0, 420.0], rail().side(side));
        let out = s.frame(vec![]);
        let used = s.last().used_rect;
        assert!(
            (used.width() - st.mini_width).abs() < 0.5,
            "{side:?}: рейка шириной mini_width: {used:?}"
        );
        assert_eq!(s.last().width, st.mini_width, "{side:?}: желаемая ширина");
        let axis = used.left() + st.mini_width / 2.0;
        let centers: Vec<f32> = GLYPHS.iter().map(|g| glyph_center_x(&out, g)).collect();
        for c in &centers {
            assert!(
                (c - axis).abs() <= 0.5 + 1e-3,
                "{side:?}: ось {axis}: {centers:?}"
            );
        }
        // Рейка без подписей и логотипа: нарисованы только значки.
        let mut texts = out.texts();
        texts.sort();
        let mut want: Vec<String> = GLYPHS.iter().map(|g| (*g).to_owned()).collect();
        want.sort();
        assert_eq!(texts, want, "{side:?}: только значки");

        // Закреплённая группа — внизу рейки, под разделами.
        let pinned = button_rect(&out, "Настройки");
        assert!(
            (pinned.bottom() - used.bottom()).abs() <= 1.0,
            "{side:?}: низ прижат: {pinned:?} / {used:?}"
        );
        assert!(tab_rect(&out, "Отчёты").bottom() < pinned.top());

        // Все фигуры внутри рейки.
        for r in out.rects() {
            assert!(inside(used, r.rect), "{side:?}: {r:?}");
        }
        for t in out.text_hits() {
            let r = Rect::from_min_size(t.pos, t.galley.size());
            assert!(inside(used, r), "{side:?}: {} {r:?}", t.text);
        }
        for c in circles(&out) {
            assert!(inside(used, dot_rect(&c)), "{side:?}: {c:?}");
        }
    }
}

#[test]
fn click_on_section_activates_it_and_selects_first_enabled_item() {
    let st = style();
    let mut s = Stand::new();
    s.click_tab("Сервис");
    assert_eq!(s.actions, [Act::Log]);
    assert_eq!(s.changed, 1, "selected_changed — в одном кадре");
    assert_eq!(s.state.selected(), Some(&id("Сервис/Журнал")));
    assert_eq!(s.state.section("t"), Some(&id("Сервис")));

    s.click_tab("Анализ");
    assert_eq!(
        s.actions,
        [Act::Log, Act::Overview],
        "выключенный и невидимый пункты пропущены"
    );
    assert_eq!(s.state.selected(), Some(&id("Анализ/Обзор")));
    assert_eq!(s.state.section("t"), Some(&id("Анализ")));
    let out = s.frame(vec![]);
    assert_eq!(s.last().action, None, "действие — один раз");
    let tab = tab_rect(&out, "Анализ");

    // Метка выбора 2 px у края активного раздела — единственная
    // акцентная заливка; подложка — нейтральная, внутри формы.
    let accent = out.rects_with_fill(st.accent);
    assert_eq!(accent.len(), 1, "единственная акцентная заливка — метка");
    let marker = accent[0].rect;
    assert!(marker.width() <= 2.0 + 1e-3, "метка 2 px: {marker:?}");
    assert!(inside(tab, marker), "метка внутри раздела");
    assert!(marker.left() - tab.left() <= 6.0, "метка у левого края");
    let sel = out.rects_with_fill(st.selected_bg);
    assert_eq!(sel.len(), 1, "одна подложка");
    assert!(inside(tab, sel[0].rect));
}

#[test]
fn section_without_items_returns_group_action() {
    let nav = sample().group(Group::new("Пусто"));
    let mut s = Stand::with(nav, [320.0, 420.0], rail());
    s.click_tab("Отчёты");
    assert_eq!(s.actions, [Act::Reports]);
    assert_eq!(s.changed, 1);
    assert_eq!(s.state.selected(), Some(&id("Отчёты")));
    assert_eq!(s.state.section("t"), Some(&id("Отчёты")));

    // Раздел без пунктов и без действия недоступен: виден, не выбирается.
    let out = s.click_tab("Пусто");
    assert_eq!(s.actions, [Act::Reports]);
    assert_eq!(s.state.section("t"), Some(&id("Отчёты")));
    let empty = find_node(&out, Role::Tab, "Пусто").expect("раздел виден");
    assert!(empty.is_disabled());
    assert_eq!(selected_tabs(&out), ["Отчёты"]);
}

#[test]
fn section_is_per_view_two_rails_one_state() {
    let rig = Rig::new([400.0, 420.0]).warmed_up().with_accesskit();
    let nav = sample();
    let mut state = NavState::default();
    let a = Rail::new("a").style(style()).panel(false);
    let b = Rail::new("b").style(style()).panel(false).shortcuts(false);
    state.set_section("b", &id("Отчёты"));
    let run = |events: Vec<Event>, state: &mut NavState| {
        let column = |x: f32| {
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                Pos2::new(x, 0.0),
                egui::vec2(200.0, 420.0),
            ))
        };
        rig.frame(events, |ui| {
            ui.scope_builder(column(0.0), |ui| a.show(ui, &nav, state));
            ui.scope_builder(column(200.0), |ui| b.show(ui, &nav, state));
        })
    };
    // Выбранные разделы левой (a) и правой (b) реек.
    let split = |out: &FrameOutput| {
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for (label, rect, sel) in tabs(out) {
            if sel {
                if rect.left() < 200.0 {
                    l.push(label);
                } else {
                    r.push(label);
                }
            }
        }
        (l, r)
    };
    for _ in 0..3 {
        run(vec![], &mut state);
    }
    let out = run(vec![], &mut state);
    assert_eq!(split(&out), (vec!["Анализ".into()], vec!["Отчёты".into()]));

    let p = tabs(&out)
        .into_iter()
        .find(|t| t.0 == "Сервис" && t.1.left() < 200.0)
        .expect("Сервис рейки a")
        .1
        .center();
    run(ev::click(p, Modifiers::NONE), &mut state);
    run(vec![], &mut state);
    let out = run(vec![], &mut state);
    assert_eq!(state.section("a"), Some(&id("Сервис")));
    assert_eq!(
        state.section("b"),
        Some(&id("Отчёты")),
        "рейка b не тронута"
    );
    assert_eq!(split(&out), (vec!["Сервис".into()], vec!["Отчёты".into()]));

    // Сброс раздела b: дальше — раздел выбранного пункта.
    state.clear_section("b");
    assert_eq!(state.section("b"), None);
    run(vec![], &mut state);
    let out = run(vec![], &mut state);
    assert_eq!(split(&out), (vec!["Сервис".into()], vec!["Сервис".into()]));
}

#[test]
fn section_defaults_to_the_one_of_selected_item_then_first_enabled() {
    let mut nav = sample();
    nav.groups.insert(0, Group::new("Пусто"));
    let mut s = Stand::with(nav, [320.0, 420.0], rail());
    let out = s.frame(vec![]);
    assert_eq!(selected_tabs(&out), ["Анализ"], "первый доступный раздел");
    assert_eq!(s.state.section("t"), None, "по умолчанию не записывается");

    s.state.select(&id("Сервис/Журнал"));
    let out = s.settle(vec![]);
    assert_eq!(selected_tabs(&out), ["Сервис"], "раздел выбранного пункта");
    assert_eq!(s.state.section("t"), None);

    s.state.set_section("t", &id("Отчёты"));
    let out = s.settle(vec![]);
    assert_eq!(selected_tabs(&out), ["Отчёты"], "заданный раздел важнее");

    for stale in ["удалённый", "Пусто", "Сервис/Журнал"] {
        s.state.set_section("t", &id(stale));
        let out = s.settle(vec![]);
        assert_eq!(
            selected_tabs(&out),
            ["Сервис"],
            "{stale}: не раздел или недоступен — правило по умолчанию"
        );
    }

    // Выбран закреплённый пункт — он не раздел: первый доступный.
    s.state.clear_section("t");
    s.state.select(&id("/Настройки"));
    let out = s.settle(vec![]);
    assert_eq!(selected_tabs(&out), ["Анализ"]);
}

#[test]
fn dot_indicator_for_badged_section_no_numbers_on_rail() {
    let st = style();
    let mut s = Stand::new();
    let out = s.frame(vec![]);
    assert!(!out.has_text("5"), "числа бейджа в рейке нет");
    let all = circles(&out);
    assert_eq!(all.len(), 1, "точка только у раздела с бейджем: {all:?}");
    assert_eq!(all[0].fill, st.critical, "вид бейджа сохранён");
    let tab = tab_rect(&out, "Анализ");
    let dot = dot_rect(&all[0]);
    assert!(inside(tab, dot), "точка внутри раздела: {dot:?}");
    let axis = s.last().used_rect.left() + st.mini_width / 2.0;
    assert!(
        all[0].center.x > axis && all[0].center.y < tab.center().y,
        "точка у правого верхнего угла значка"
    );
}

#[test]
fn pinned_item_returns_action_and_does_not_change_section() {
    let st = style();
    let mut s = Stand::new();
    s.click_tab("Сервис");
    let out = s.click_pinned("Настройки");
    assert_eq!(s.actions, [Act::Log, Act::Settings]);
    assert_eq!(s.state.selected(), Some(&id("/Настройки")));
    assert_eq!(s.state.section("t"), Some(&id("Сервис")), "раздел прежний");
    assert_eq!(selected_tabs(&out), ["Сервис"]);
    assert!(
        find_node(&out, Role::Tab, "Настройки").is_none(),
        "закреплённый пункт — кнопка, не раздел"
    );
    let out = s.frame(vec![]);
    let accent = out.rects_with_fill(st.accent);
    assert_eq!(accent.len(), 1, "одна метка выбора");
    assert!(
        inside(button_rect(&out, "Настройки"), accent[0].rect),
        "метка у выбранной кнопки"
    );
}

#[test]
fn keyboard_up_down_home_end_enter_on_rail() {
    let mut s = Stand::new();
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
    for want in ["Сервис", "Отчёты", "Настройки", "Настройки"] {
        let out = s.key(Key::ArrowDown);
        assert_eq!(focused_label(&out).as_deref(), Some(want));
    }
    let out = s.key(Key::Home);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
    let out = s.key(Key::End);
    assert_eq!(focused_label(&out).as_deref(), Some("Настройки"));
    let out = s.key(Key::ArrowUp);
    assert_eq!(focused_label(&out).as_deref(), Some("Отчёты"));
    assert!(s.actions.is_empty(), "стрелки ничего не выбирают");

    let out = s.key(Key::Enter);
    assert_eq!(s.actions, [Act::Reports]);
    assert_eq!(s.state.section("t"), Some(&id("Отчёты")));
    assert_eq!(focused_label(&out).as_deref(), Some("Отчёты"));

    s.key(Key::ArrowUp);
    s.key(Key::Space);
    assert_eq!(s.actions, [Act::Reports, Act::Log], "Space — как Enter");
    assert_eq!(s.state.section("t"), Some(&id("Сервис")));

    for k in [Key::ArrowLeft, Key::ArrowRight] {
        let out = s.key(k);
        assert_eq!(focused_label(&out).as_deref(), Some("Сервис"), "{k:?}");
    }
    assert_eq!(s.actions.len(), 2);

    s.key(Key::End);
    s.key(Key::Enter);
    assert_eq!(s.actions, [Act::Reports, Act::Log, Act::Settings]);
    assert_eq!(s.state.section("t"), Some(&id("Сервис")), "кнопка низа");
}

#[test]
fn rail_is_one_tab_stop() {
    let mut s = Stand::new();
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));
    s.key(Key::Tab);
    assert_eq!(
        s.rig.ctx().memory(|m| m.focused()),
        Some(other()),
        "вторая строка рейки — не точка остановки"
    );
    let out = s.settle(ev::key(Key::Tab, Modifiers::SHIFT));
    assert_eq!(focused_label(&out).as_deref(), Some("Анализ"));

    // Клик при фокусе в рейке переносит фокус на кликнутый раздел.
    let out = s.click_tab("Сервис");
    assert_eq!(focused_label(&out).as_deref(), Some("Сервис"));
    // Без фокуса в рейке клик фокус не забирает, а Tab приходит на
    // активный раздел.
    s.rig.ctx().memory_mut(|m| m.request_focus(other()));
    s.settle(vec![]);
    s.click_tab("Отчёты");
    assert_ne!(focused_label(&s.frame(vec![])).as_deref(), Some("Отчёты"));
    let out = s.key(Key::Tab);
    assert_eq!(focused_label(&out).as_deref(), Some("Отчёты"));
}

#[test]
fn section_without_icon_shows_first_letter() {
    let st = style();
    let nav = sample().group(Group::new("журнал"));
    let mut s = Stand::with(nav, [320.0, 420.0], rail());
    let out = s.frame(vec![]);
    assert!(!out.has_text("Отчёты") && !out.has_text("журнал"));
    let axis = s.last().used_rect.left() + st.mini_width / 2.0;
    for g in ["О", "Ж"] {
        let x = glyph_center_x(&out, g);
        assert!((x - axis).abs() <= 0.5 + 1e-3, "{g} на оси: {x} / {axis}");
    }
}

#[test]
fn tooltips_only_when_enabled() {
    for on in [false, true] {
        let mut s = Stand::with(sample(), [320.0, 420.0], rail().tooltips(on));
        for (glyph, name) in [("S", "Сервис"), ("G", "Настройки")] {
            let out = s.frame(vec![]);
            let hit = out.find_text(glyph).expect("значок");
            let p = Rect::from_min_size(hit.pos, hit.galley.size()).center();
            s.frame(vec![Event::PointerMoved(p)]);
            let out = s.settle_long();
            assert_eq!(out.has_text(name), on, "on={on}: {name}");
            if on {
                assert_eq!(
                    out.repaint_delay(),
                    Duration::MAX,
                    "показанная подсказка не просит кадров"
                );
                let tip = out.find_text(name).expect("подсказка");
                assert!(
                    tip.pos.x >= s.last().used_rect.right() - 0.5,
                    "подсказка справа от рейки: {:?}",
                    tip.pos
                );
            }
        }
    }
}

#[test]
fn tooltip_hover_schedules_one_wake_up() {
    // Пока идёт задержка подсказки, рейка просит один отложенный кадр — к
    // её концу, а не каждый кадр и не «никогда».
    for on in [false, true] {
        let mut s = Stand::with(sample(), [320.0, 420.0], rail().tooltips(on));
        let out = s.frame(vec![]);
        let hit = out.find_text("S").expect("значок");
        let p = Rect::from_min_size(hit.pos, hit.galley.size()).center();
        // Ввод сам даёт egui два кадра (`outstanding = 1`); дальше — только
        // то, что попросила рейка.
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
            assert!(!out.has_text("Сервис"), "подсказка ещё не показана");
        } else {
            assert_eq!(d, Duration::MAX, "без подсказок кадров нет");
        }
    }
}

#[test]
fn idle_asks_for_no_repaint() {
    let mut s = Stand::new();
    let mut out = s.frame(vec![]);
    for _ in 0..20 {
        out = s.frame(vec![]);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX);
    // И после клика с курсором, оставшимся над разделом.
    s.click_tab("Сервис");
    for _ in 0..20 {
        out = s.frame(vec![]);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn hostile_style_and_empty_nav_do_not_panic() {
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
        let mut s = Stand::with(
            sample(),
            [320.0, 420.0],
            Rail::new("t").style(st).panel(false),
        );
        let out = s.key(Key::Tab);
        let last = s.last();
        assert!(last.width.is_finite() && last.width >= 0.0, "v={v}");
        assert!(last.used_rect.is_finite(), "v={v}: {:?}", last.used_rect);
        for r in out.rects() {
            assert!(r.rect.is_finite(), "v={v}: {r:?}");
        }
        for t in out.text_hits() {
            assert!(t.pos.is_finite(), "v={v}: {}", t.text);
        }
        for l in SECTIONS {
            assert!(tab_rect(&out, l).is_finite(), "v={v}: {l}");
        }
    }

    let navs = [
        Nav::new(),
        Nav::new().group(Group::new("Г").item(Item::new("А", Act::Log).visible(false))),
        Nav::new().group(
            Group::new("Г")
                .item(Item::new("А", Act::Log).enabled(false))
                .item(Item::new("Б", Act::Leaks).enabled(false)),
        ),
        Nav::new().pinned_bottom(Group::new("").item(Item::new("Н", Act::Settings).enabled(false))),
    ];
    for nav in navs {
        let mut s = Stand::with(nav, [320.0, 420.0], rail());
        for k in [Key::Tab, Key::ArrowDown, Key::Enter, Key::End, Key::Space] {
            s.key(k);
        }
        assert!(s.actions.is_empty());
        assert_eq!(s.state.selected(), None);
        assert_eq!(s.state.section("t"), None);
        let used = s.last().used_rect;
        assert!(used.is_finite() && used.height() <= 420.0 + 0.5, "{used:?}");
    }

    // Узкий и низкий `Ui`: рисунок обрезан, желаемая ширина — рейка.
    for size in [[10.0, 420.0], [320.0, 12.0], [0.0, 0.0]] {
        let mut s = Stand::with(sample(), size, rail());
        let out = s.frame(vec![]);
        let last = s.last();
        assert_eq!(last.width, style().mini_width, "{size:?}");
        assert!(last.used_rect.width() <= size[0] + 0.5, "{size:?}");
        for r in out.rects() {
            assert!(r.rect.is_finite(), "{size:?}");
        }
    }
}

#[test]
fn accesskit_tablist_roles() {
    let mut s = Stand::new();
    s.click_tab("Сервис");
    let out = s.frame(vec![]);
    let all = nodes(&out);
    let lists: Vec<_> = all
        .iter()
        .filter(|(_, n)| n.role() == Role::TabList)
        .collect();
    assert_eq!(lists.len(), 1, "один TabList");
    let list = lists[0].0;

    let mut names: Vec<String> = tabs(&out).into_iter().map(|t| t.0).collect();
    names.sort();
    let mut want: Vec<String> = SECTIONS.iter().map(|s| (*s).to_owned()).collect();
    want.sort();
    assert_eq!(names, want);
    for (nid, n) in all.iter().filter(|(_, n)| n.role() == Role::Tab) {
        assert!(descends(&all, *nid, list), "{:?} вне TabList", n.label());
    }
    assert_eq!(selected_tabs(&out), ["Сервис"]);
    assert_eq!(
        find_node(&out, Role::Tab, "Анализ").and_then(|n| n.is_selected()),
        Some(false)
    );

    let (pid, _) = all
        .iter()
        .find(|(_, n)| n.role() == Role::Button && n.label() == Some("Настройки"))
        .expect("кнопка закреплённого низа");
    assert!(!descends(&all, *pid, list), "кнопка — не вкладка списка");
}

#[test]
fn item_shortcut_selects_item_and_switches_section() {
    let mut s = Stand::new();
    s.click_tab("Отчёты");
    s.frame(ev::key(Key::L, CTRL));
    assert_eq!(s.actions, [Act::Reports, Act::Log]);
    assert_eq!(s.state.selected(), Some(&id("Сервис/Журнал")));
    assert_eq!(s.state.section("t"), Some(&id("Сервис")));
    let out = s.frame(vec![]);
    assert_eq!(selected_tabs(&out), ["Сервис"]);

    // Второй вид с `.shortcuts(false)` сочетание не съедает.
    let mut quiet = Stand::with(sample(), [320.0, 420.0], rail().shortcuts(false));
    quiet.frame(ev::key(Key::L, CTRL));
    assert!(quiet.actions.is_empty());
}

#[test]
fn section_click_and_shortcut_leave_action_items_alone() {
    let f2 = egui::KeyboardShortcut::new(Modifiers::NONE, Key::F2);
    let nav = Nav::new()
        .group(Group::new("Анализ").item(Item::new("Обзор", Act::Overview)))
        .group(
            Group::new("Сервис")
                .item(
                    Item::new("Окно", Act::Reports)
                        .selectable(false)
                        .shortcut(f2),
                )
                .item(Item::new("Журнал", Act::Log)),
        );
    let mut s = Stand::with(nav, [320.0, 420.0], rail());
    let p = tab_rect(&s.frame(vec![]), "Сервис").center();
    s.settle(ev::click(p, Modifiers::NONE));
    assert_eq!(s.actions, [Act::Log], "первый выбираемый, а не кнопка");
    // Сочетание кнопки не меняет ни выбор, ни открытый раздел.
    s.state.select(&id("Сервис/Журнал"));
    s.state.set_section("t", &id("Анализ"));
    s.actions.clear();
    s.settle(ev::key(Key::F2, Modifiers::NONE));
    assert_eq!(s.actions, [Act::Reports]);
    assert_eq!(s.state.selected(), Some(&id("Сервис/Журнал")));
    assert_eq!(s.state.section("t"), Some(&id("Анализ")));
}
