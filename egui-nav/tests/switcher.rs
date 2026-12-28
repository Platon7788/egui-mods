//! Switcher — плоский список с полем фильтра: фильтр и подсветка, клавиши в
//! поле, выбор, пустой результат, сохранение выбора, устойчивый порядок,
//! кэш и смена `Nav`, простой, враждебный ввод, AccessKit.

mod common;

use std::time::Duration;

use common::{bounds, descends, nodes, roles, style};
use egui::accesskit::{Node, Role};
use egui::{Color32, Event, Key, KeyboardShortcut, Modifiers, Rect};
use egui_nav::{Badge, Glyph, Group, Item, Nav, NavId, NavOutput, NavState, Switcher};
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
    N(usize),
}

/// `Ctrl`, как его отдаёт настоящий бэкенд на Windows/Linux.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// «Анализ»: Обзор (значок), Утечки (бейдж), Выкл (выключен), Скрытый
/// (невидим); «Сервис»: контейнер Архив → Журнал, Отчёты (Ctrl+R);
/// закреплённый низ без заголовка: Настройки.
fn sample() -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Анализ")
                .item(Item::new("Обзор", Act::Overview).icon(Glyph::new("O")))
                .item(Item::new("Утечки", Act::Leaks).badge(Badge::count(3)))
                .item(Item::new("Выкл", Act::Off).enabled(false))
                .item(Item::new("Скрытый", Act::Hidden).visible(false)),
        )
        .group(
            Group::new("Сервис")
                .item(Item::container("Архив").child(Item::new("Журнал", Act::Log)))
                .item(
                    Item::new("Отчёты", Act::Reports)
                        .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::R)),
                ),
        )
        .pinned_bottom(Group::new("").item(Item::new("Настройки", Act::Settings)))
}

/// Пункты `sample` без фильтра, в исходном порядке.
const ALL: [&str; 6] = ["Обзор", "Утечки", "Выкл", "Журнал", "Отчёты", "Настройки"];

fn id(s: &str) -> NavId {
    NavId::new(s)
}

fn switcher() -> Switcher {
    Switcher::new("t").style(style())
}

struct Stand {
    rig: Rig,
    nav: Nav<Act>,
    state: NavState,
    sw: Switcher,
    last: Option<NavOutput<Act>>,
    actions: Vec<Act>,
}

impl Stand {
    fn new() -> Self {
        Self::with(sample(), [320.0, 420.0], switcher())
    }

    fn with(nav: Nav<Act>, size: [f32; 2], sw: Switcher) -> Self {
        let rig = Rig::new(size).warmed_up().with_accesskit();
        let mut s = Self {
            rig,
            nav,
            state: NavState::default(),
            sw,
            last: None,
            actions: Vec::new(),
        };
        s.frame(vec![]);
        s.frame(vec![]);
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> FrameOutput {
        let (nav, state, sw) = (&self.nav, &mut self.state, &self.sw);
        let mut out = None;
        let f = self.rig.frame(events, |ui| {
            out = Some(sw.show(ui, nav, state));
        });
        let out = out.expect("кадр отработал");
        self.actions.extend(out.action.clone());
        self.last = Some(out);
        f
    }

    /// Кадр с событиями и ещё три пустых.
    fn settle(&mut self, events: Vec<Event>) -> FrameOutput {
        self.frame(events);
        self.frame(vec![]);
        self.frame(vec![]);
        self.frame(vec![])
    }

    fn key(&mut self, key: Key) -> FrameOutput {
        self.settle(ev::key(key, Modifiers::NONE))
    }

    fn typed(&mut self, s: &str) -> FrameOutput {
        self.settle(ev::text(s))
    }

    /// Клик по полю фильтра.
    fn focus_field(&mut self) -> FrameOutput {
        let out = self.frame(vec![]);
        let p = field_rect(&out).center();
        let out = self.settle(ev::click(p, Modifiers::NONE));
        assert!(self.field_focused(), "поле получило фокус");
        out
    }

    fn field_focused(&self) -> bool {
        self.rig.ctx().text_edit_focused()
    }

    fn last(&self) -> &NavOutput<Act> {
        self.last.as_ref().expect("был кадр")
    }
}

/// Узел AccessKit с ролью `role` (первый).
fn node_of(out: &FrameOutput, role: Role) -> Option<Node> {
    nodes(out)
        .into_iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == role)
}

fn field_rect(out: &FrameOutput) -> Rect {
    node_of(out, Role::TextInput)
        .and_then(|n| bounds(&n))
        .unwrap_or_else(|| panic!("нет поля: {:?}", roles(out)))
}

/// Строки списка (`ListBoxOption`) сверху вниз: имя, прямоугольник, узел.
fn options(out: &FrameOutput) -> Vec<(String, Rect, Node)> {
    let mut v: Vec<_> = nodes(out)
        .into_iter()
        .filter(|(_, n)| n.role() == Role::ListBoxOption)
        .map(|(_, n)| {
            (
                n.label().unwrap_or_default().to_owned(),
                bounds(&n).expect("границы"),
                n,
            )
        })
        .collect();
    v.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    v
}

fn option_labels(out: &FrameOutput) -> Vec<String> {
    options(out).into_iter().map(|o| o.0).collect()
}

/// Строка с клавиатурным курсором: внутри неё рамка цвета `accent`.
fn highlighted(out: &FrameOutput) -> Option<String> {
    let accent = style().accent;
    let rings: Vec<Rect> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == accent && r.stroke.width > 0.0)
        .map(|r| r.rect)
        .collect();
    options(out)
        .into_iter()
        .find(|(_, rect, _)| rings.iter().any(|r| rect.expand(0.5).contains_rect(*r)))
        .map(|o| o.0)
}

// ---- Тесты ----

#[test]
fn typing_filters_and_highlights_with_accent_text_color_only() {
    let st = style();
    let mut s = Stand::new();
    let out = s.frame(vec![]);
    assert_eq!(
        option_labels(&out),
        ALL,
        "без фильтра — все пункты с действием"
    );
    // Без фильтра группы и контейнер — приглушённые подписи, не строки.
    for caption in ["Анализ", "Сервис", "Архив"] {
        assert_eq!(common::text_color(&out, caption), st.fg_dim, "{caption}");
    }
    s.focus_field();
    let out = s.typed("обз");
    assert_eq!(option_labels(&out), ["Обзор"]);
    assert_eq!(highlighted(&out).as_deref(), Some("Обзор"));
    let hit = out.find_text("Обзор").expect("подпись");
    let accent: Vec<_> = hit
        .galley
        .job
        .sections
        .iter()
        .filter(|sec| sec.format.color == st.accent)
        .map(|sec| &hit.galley.job.text[sec.byte_range.start.0..sec.byte_range.end.0])
        .collect();
    assert_eq!(accent, ["Обз"], "совпадение — цветом текста accent");
    let rest: Vec<_> = hit
        .galley
        .job
        .sections
        .iter()
        .filter(|sec| sec.format.color != st.accent)
        .map(|sec| {
            (
                &hit.galley.job.text[sec.byte_range.start.0..sec.byte_range.end.0],
                sec.format.color,
            )
        })
        .collect();
    assert_eq!(
        rest,
        [("ор", Color32::PLACEHOLDER)],
        "остальное — цвет строки"
    );
    assert_ne!(hit.color, st.accent);
    // Путь группы — приглушённым цветом.
    assert_eq!(common::text_color(&out, "Анализ"), st.fg_dim);
    // Никакой заливки акцентом (выбора нет — нет и метки).
    assert!(
        out.rects_with_fill(st.accent).is_empty(),
        "без заливки accent"
    );
    assert!(!out.has_text("Утечки"));
}

#[test]
fn enter_selects_highlighted_and_returns_action() {
    let mut s = Stand::new();
    s.focus_field();
    s.typed("журн");
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Log));
    assert!(s.last().selected_changed);
    assert_eq!(s.state.selected(), Some(&id("Сервис/Архив/Журнал")));
    s.settle(vec![]);
    assert!(s.field_focused(), "фокус остаётся в поле после Enter");

    // Без фильтра курсор на выбранном; Down — следующий пункт.
    let mut s = Stand::new();
    s.focus_field();
    s.key(Key::ArrowDown);
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Leaks));

    // Клик по строке выбирает её.
    let mut s = Stand::new();
    let out = s.frame(vec![]);
    let row = options(&out)
        .into_iter()
        .find(|o| o.0 == "Отчёты")
        .expect("строка")
        .1;
    s.frame(ev::click(row.center(), Modifiers::NONE));
    s.settle(vec![]);
    assert_eq!(s.actions, [Act::Reports]);
    assert_eq!(s.state.selected(), Some(&id("Сервис/Отчёты")));
    // Клик по выключенной строке ничего не делает.
    let out = s.frame(vec![]);
    let off = options(&out)
        .into_iter()
        .find(|o| o.0 == "Выкл")
        .expect("строка")
        .1;
    s.settle(ev::click(off.center(), Modifiers::NONE));
    assert_eq!(s.actions, [Act::Reports]);

    // Сочетание пункта — как клик.
    s.settle(ev::key(Key::R, CTRL));
    assert_eq!(s.actions, [Act::Reports, Act::Reports]);
    let mut s = Stand::new();
    s.settle(ev::key(Key::R, CTRL));
    assert_eq!(s.actions, [Act::Reports]);
    let mut s = Stand::with(sample(), [320.0, 420.0], switcher().shortcuts(false));
    s.settle(ev::key(Key::R, CTRL));
    assert!(s.actions.is_empty(), "shortcuts(false)");
}

#[test]
fn up_down_skip_disabled() {
    let mut s = Stand::new();
    let out = s.focus_field();
    assert_eq!(highlighted(&out).as_deref(), Some("Обзор"));
    let out = s.key(Key::ArrowDown);
    assert_eq!(highlighted(&out).as_deref(), Some("Утечки"));
    let out = s.key(Key::ArrowDown);
    assert_eq!(
        highlighted(&out).as_deref(),
        Some("Журнал"),
        "Выкл пропущен"
    );
    let out = s.key(Key::ArrowUp);
    assert_eq!(highlighted(&out).as_deref(), Some("Утечки"));
    for _ in 0..10 {
        s.key(Key::ArrowDown);
    }
    let out = s.frame(vec![]);
    assert_eq!(
        highlighted(&out).as_deref(),
        Some("Настройки"),
        "у края стоит"
    );
    let out = s.settle(ev::key(Key::Home, CTRL));
    assert_eq!(highlighted(&out).as_deref(), Some("Обзор"), "Ctrl+Home");
    let out = s.settle(ev::key(Key::End, CTRL));
    assert_eq!(highlighted(&out).as_deref(), Some("Настройки"), "Ctrl+End");
    assert!(s.field_focused(), "стрелки не уводят фокус из поля");
    assert!(s.actions.is_empty(), "стрелки ничего не выбирают");
    // Без фокуса в поле курсора не видно и стрелки не действуют.
    let mut s = Stand::new();
    let out = s.key(Key::ArrowDown);
    assert_eq!(highlighted(&out), None);
}

#[test]
fn esc_clears_then_blurs() {
    let mut s = Stand::new();
    s.focus_field();
    let out = s.typed("обз");
    assert_eq!(option_labels(&out), ["Обзор"]);
    let out = s.key(Key::Escape);
    assert_eq!(option_labels(&out), ALL, "первый Esc очищает запрос");
    assert!(s.field_focused(), "и фокус остаётся");
    let out = s.key(Key::Escape);
    assert!(!s.field_focused(), "второй Esc снимает фокус");
    assert_eq!(option_labels(&out), ALL);
    assert_eq!(highlighted(&out), None);
}

#[test]
fn empty_result_shows_message_and_enter_does_nothing() {
    let mut s = Stand::new();
    s.focus_field();
    let out = s.typed("zzz");
    assert!(option_labels(&out).is_empty());
    assert!(out.has_text("Нет совпадений «zzz»"), "{:?}", out.texts());
    s.settle(ev::key(Key::Enter, Modifiers::NONE));
    assert!(s.actions.is_empty());
    assert_eq!(s.state.selected(), None);
    assert!(s.field_focused());

    let sw = switcher().empty_label("No match: {}").placeholder("Go to…");
    let mut s = Stand::with(sample(), [320.0, 420.0], sw);
    let out = s.frame(vec![]);
    assert_eq!(
        node_of(&out, Role::TextInput).and_then(|n| n.label().map(str::to_owned)),
        Some("Go to…".to_owned())
    );
    s.focus_field();
    let out = s.typed("  zzz ");
    assert!(out.has_text("No match: zzz"), "{:?}", out.texts());
}

#[test]
fn filter_does_not_lose_selection() {
    let st = style();
    let mut s = Stand::new();
    s.state.select(&id("Анализ/Утечки"));
    s.focus_field();
    let out = s.frame(vec![]);
    assert_eq!(
        highlighted(&out).as_deref(),
        Some("Утечки"),
        "курсор — на выбранном"
    );
    let out = s.typed("обз");
    assert_eq!(option_labels(&out), ["Обзор"]);
    assert_eq!(
        s.state.selected(),
        Some(&id("Анализ/Утечки")),
        "фильтр выбор не трогает"
    );
    assert!(!s.last().selected_changed);
    let out = s.key(Key::Escape);
    assert_eq!(option_labels(&out), ALL);
    let opts = options(&out);
    let leaks = opts.iter().find(|o| o.0 == "Утечки").expect("строка");
    assert_eq!(leaks.2.is_selected(), Some(true));
    let fills = out.rects_with_fill(st.selected_bg);
    assert!(
        fills
            .iter()
            .any(|r| leaks.1.expand(0.5).contains_rect(r.rect)),
        "подложка выбора внутри строки"
    );
    let marker = out.rects_with_fill(st.accent);
    assert_eq!(marker.len(), 1, "метка 2 px");
    assert!(marker[0].rect.width() <= 2.0 + 1e-3);
    assert!(leaks.1.expand(0.5).contains_rect(marker[0].rect));
    assert_eq!(highlighted(&out).as_deref(), Some("Утечки"));
    // Выбранный пункт помечен и в отфильтрованном списке.
    let out = s.typed("утеч");
    let opts = options(&out);
    assert_eq!(opts[0].0, "Утечки");
    assert_eq!(opts[0].2.is_selected(), Some(true));
}

/// Пункты для проверки порядка: разные ранги совпадения с «лог».
fn logs() -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Г")
                .item(Item::new("Подлоги", Act::N(0)))
                .item(Item::new("Логи", Act::N(1)))
                .item(Item::new("Блоги", Act::N(2)))
                .item(Item::new("Старые логи", Act::N(3)))
                .item(Item::new("Логистика", Act::N(4))),
        )
        .group(Group::new("Логи").item(Item::new("Обзор", Act::N(5))))
}

#[test]
fn result_order_is_stable_between_frames() {
    let want = [
        "Логи",
        "Логистика",
        "Старые логи",
        "Блоги",
        "Подлоги",
        "Обзор",
    ];
    let mut s = Stand::with(logs(), [320.0, 420.0], switcher());
    s.focus_field();
    let out = s.typed("лог");
    assert_eq!(option_labels(&out), want);
    for _ in 0..5 {
        let out = s.frame(vec![]);
        assert_eq!(option_labels(&out), want);
    }
    // Та же модель, построенная заново.
    s.nav = logs();
    let out = s.settle(vec![]);
    assert_eq!(option_labels(&out), want);
}

#[test]
fn nav_change_invalidates_cached_filter() {
    let mut s = Stand::new();
    s.focus_field();
    let out = s.typed("отч");
    assert_eq!(option_labels(&out), ["Отчёты"]);
    // Добавлен пункт.
    s.nav = sample().group(Group::new("Ещё").item(Item::new("Отчёт за год", Act::N(1))));
    let out = s.settle(vec![]);
    assert_eq!(option_labels(&out), ["Отчёты", "Отчёт за год"]);
    // Переименован пункт при том же их числе.
    s.nav = sample().group(Group::new("Ещё").item(Item::new("Сводка", Act::N(1))));
    let out = s.settle(vec![]);
    assert_eq!(option_labels(&out), ["Отчёты"]);
    // Выключен пункт: остаётся в списке, но приглушён и не выбирается.
    let mut nav = sample();
    nav.groups[1].items[1].enabled = false;
    s.nav = nav;
    let out = s.settle(vec![]);
    let opts = options(&out);
    assert_eq!(opts.len(), 1);
    assert!(opts[0].2.is_disabled());
    s.settle(ev::key(Key::Enter, Modifiers::NONE));
    assert!(s.actions.is_empty());
}

#[test]
fn idle_asks_for_no_repaint() {
    let mut s = Stand::new();
    let out = s.settle(vec![]);
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой без фокуса");
    s.focus_field();
    s.typed("обз");
    s.key(Key::Escape);
    s.key(Key::Escape);
    let out = s.settle(vec![]);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "после ввода и снятия фокуса"
    );
    // Наведение на строку и уход мыши.
    let row = options(&out)[1].1;
    s.settle(vec![Event::PointerMoved(row.center())]);
    let out = s.settle(vec![Event::PointerGone]);
    assert_eq!(out.repaint_delay(), Duration::MAX, "после наведения");
}

#[test]
fn idle_with_focused_field_asks_for_no_repaint() {
    let mut s = Stand::new();
    // Клик по полю, как у пользователя, затем ввод символа.
    s.focus_field();
    s.typed("о");
    let out = s.settle(vec![]);
    assert!(s.field_focused(), "фокус всё ещё в поле");
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "поле с фокусом в простое кадров не просит (курсор не мигает)"
    );
    // Курсор поля нарисован (ровно, без мигания) и в кадре простоя.
    let out = s.frame(vec![]);
    assert!(s.field_focused());
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn hostile_inputs() {
    // NaN и прочие враждебные метрики.
    let mut st = style();
    st.row_height = f32::NAN;
    st.icon_size = f32::INFINITY;
    st.mini_width = -3.0;
    st.indent = f32::NAN;
    let mut s = Stand::with(sample(), [320.0, 420.0], Switcher::new("h").style(st));
    let out = s.frame(vec![]);
    for (name, r, _) in options(&out) {
        assert!(r.is_finite() && r.height() > 0.0, "{name}: {r:?}");
    }
    assert!(s.last().width.is_finite());

    // Пустой `Nav`: поле есть, строк нет, клавиши ничего не делают.
    let mut s = Stand::with(Nav::new(), [320.0, 420.0], switcher());
    s.focus_field();
    for k in [Key::ArrowDown, Key::ArrowUp, Key::Enter] {
        s.key(k);
    }
    let out = s.typed("x");
    assert!(option_labels(&out).is_empty());
    assert!(s.actions.is_empty());

    // Очень длинный запрос.
    let mut s = Stand::new();
    s.focus_field();
    let out = s.typed(&"щ".repeat(10_000));
    assert!(option_labels(&out).is_empty());
    s.key(Key::Enter);
    assert!(s.actions.is_empty());

    // 10 000 пунктов: находится нужный, Enter выбирает его.
    let mut g = Group::new("Много");
    for i in 0..10_000 {
        g = g.item(Item::new(format!("Пункт {i}"), Act::N(i)));
    }
    let mut s = Stand::with(Nav::new().group(g), [320.0, 420.0], switcher());
    let out = s.frame(vec![]);
    assert!(!option_labels(&out).is_empty());
    s.focus_field();
    let out = s.typed("пункт 9999");
    assert_eq!(option_labels(&out), ["Пункт 9999"]);
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.actions, [Act::N(9999)]);

    // Узкий и низкий `Ui`.
    for size in [[0.0, 0.0], [12.0, 8.0], [320.0, 10.0]] {
        let mut s = Stand::with(sample(), size, switcher());
        s.frame(vec![]);
        assert!(s.last().width.is_finite() && s.last().width >= 0.0);
    }
}

#[test]
fn highlight_scrolls_into_view() {
    let mut g = Group::new("Много");
    for i in 0..200 {
        g = g.item(Item::new(format!("Пункт {i}"), Act::N(i)));
    }
    let mut s = Stand::with(Nav::new().group(g), [320.0, 200.0], switcher());
    let out = s.frame(vec![]);
    assert!(!option_labels(&out).contains(&"Пункт 199".to_owned()));
    s.focus_field();
    s.settle(ev::key(Key::End, CTRL));
    let out = s.settle(vec![]);
    assert_eq!(
        highlighted(&out).as_deref(),
        Some("Пункт 199"),
        "{:?}",
        option_labels(&out)
    );
    let r = options(&out)
        .into_iter()
        .find(|o| o.0 == "Пункт 199")
        .expect("строка")
        .1;
    assert!(
        r.bottom() <= 200.0 + 0.5,
        "строка курсора в видимой части: {r:?}"
    );
    s.settle(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.actions, [Act::N(199)]);
}

#[test]
fn accesskit_listbox_roles() {
    let mut s = Stand::new();
    s.state.select(&id("Анализ/Обзор"));
    let out = s.frame(vec![]);
    let all = nodes(&out);
    let list = all
        .iter()
        .find(|(_, n)| n.role() == Role::ListBox)
        .map(|(i, _)| *i)
        .unwrap_or_else(|| panic!("нет ListBox: {:?}", roles(&out)));
    let opts: Vec<_> = all
        .iter()
        .filter(|(_, n)| n.role() == Role::ListBoxOption)
        .collect();
    assert_eq!(opts.len(), ALL.len());
    for (oid, n) in &opts {
        assert!(descends(&all, *oid, list), "{:?} внутри ListBox", n.label());
        let name = n.label().unwrap_or_default();
        assert_eq!(n.is_selected(), Some(name == "Обзор"), "{name}");
        assert_eq!(n.is_disabled(), name == "Выкл", "{name}");
    }
    let field = node_of(&out, Role::TextInput).expect("поле");
    assert_eq!(field.label(), Some("Перейти…"));
}

#[test]
fn hint_bar_shows_keys_only_when_enabled() {
    let mut s = Stand::new();
    let out = s.frame(vec![]);
    assert!(!out.texts().iter().any(|t| t.contains("Enter")));
    let mut s = Stand::with(sample(), [320.0, 420.0], switcher().hint_bar(true));
    let out = s.frame(vec![]);
    let hint = out
        .texts()
        .into_iter()
        .find(|t| t.contains("Enter"))
        .expect("строка подсказок");
    // По умолчанию в строке и сочетание фокуса — в записи egui для этой ОС.
    let focus = s
        .rig
        .ctx()
        .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::K));
    let tail = format!("{focus}: поиск");
    assert!(hint.ends_with(&tail), "{hint}");
    // Только буквы и ASCII: стрелок и тире может не быть в шрифтах egui
    // (запись сочетания — забота egui, она проверяет шрифты сама).
    let own = hint.trim_end_matches(&tail);
    assert!(
        own.chars().all(|c| c.is_alphanumeric() || c.is_ascii()),
        "{hint}"
    );
    // Клавиша знака — самим знаком.
    let comma = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
    let sw = switcher().hint_bar(true).focus_shortcut(Some(comma));
    let mut s = Stand::with(sample(), [320.0, 420.0], sw);
    let texts = s.frame(vec![]).texts();
    assert!(texts.iter().any(|t| t.contains("+,: поиск")), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Comma")), "{texts:?}");
    // Без сочетания фокуса — без его подсказки.
    let sw = switcher().hint_bar(true).focus_shortcut(None);
    let mut s = Stand::with(sample(), [320.0, 420.0], sw);
    let out = s.frame(vec![]);
    let hint = out
        .texts()
        .into_iter()
        .find(|t| t.contains("Enter"))
        .expect("строка подсказок");
    assert!(!hint.contains("поиск"), "{hint}");
    let mut s = Stand::with(
        sample(),
        [320.0, 420.0],
        switcher().hint_bar(true).hint_label("Up/Down Enter Esc"),
    );
    let out = s.frame(vec![]);
    assert!(out.has_text("Up/Down Enter Esc"));
}

// ---- «Недавние» и сочетание фокуса ----

/// Строки с подписью `label` сверху вниз (пункт бывает и в «Недавних», и в
/// полном списке).
fn rows_of(out: &FrameOutput, label: &str) -> Vec<(Rect, Node)> {
    options(out)
        .into_iter()
        .filter(|o| o.0 == label)
        .map(|o| (o.1, o.2))
        .collect()
}

/// Есть ли рамка курсора внутри строки `row`.
fn ring_in(out: &FrameOutput, row: Rect) -> bool {
    let accent = style().accent;
    out.rects().into_iter().any(|r| {
        r.stroke.color == accent && r.stroke.width > 0.0 && row.expand(0.5).contains_rect(r.rect)
    })
}

#[test]
fn recent_block_lists_only_existing_enabled_items() {
    let st = style();
    let mut s = Stand::new();
    for r in [
        "Сервис/Архив",   // контейнер — без действия
        "Сервис/Отчёты",  //
        "нет/такого",     // удалён из `Nav`
        "Анализ/Скрытый", // невидим
        "Анализ/Выкл",    // выключен
        "Анализ/Утечки",  //
    ] {
        s.state.push_recent(&id(r), 10);
    }
    let out = s.settle(vec![]);
    let mut want = vec!["Утечки", "Отчёты"];
    want.extend(ALL);
    assert_eq!(option_labels(&out), want, "блок над полным списком");
    assert_eq!(common::text_color(&out, "Недавние"), st.fg_dim);

    // Выбор помечается только в полном списке.
    s.state.select(&id("Анализ/Утечки"));
    let out = s.settle(vec![]);
    let leaks = rows_of(&out, "Утечки");
    assert_eq!(leaks.len(), 2);
    assert_eq!(leaks[0].1.is_selected(), Some(false), "строка «Недавних»");
    assert_eq!(
        leaks[1].1.is_selected(),
        Some(true),
        "строка полного списка"
    );
    assert_eq!(out.rects_with_fill(st.accent).len(), 1, "одна метка выбора");

    // Курсор ходит по строкам блока как по обычным.
    s.state.select_none();
    let out = s.focus_field();
    assert_eq!(highlighted(&out).as_deref(), Some("Утечки"));
    assert!(ring_in(&out, rows_of(&out, "Утечки")[0].0), "в блоке");
    let out = s.key(Key::ArrowDown);
    assert_eq!(highlighted(&out).as_deref(), Some("Отчёты"));
    let out = s.key(Key::ArrowDown);
    assert_eq!(highlighted(&out).as_deref(), Some("Обзор"));
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Overview));

    // С запросом блока нет.
    let out = s.typed("отч");
    assert_eq!(option_labels(&out), ["Отчёты"]);
    assert!(!out.has_text("Недавние"));

    // Выбор Enter поднял «Обзор» и обрезал список пределом 5: «Отчёты»
    // (пятый после устаревших записей) выпал из `NavState::recent`.
    assert_eq!(s.state.recent().len(), 5);
    assert_eq!(s.state.recent()[0], id("Анализ/Обзор"));

    // Выключенный позже пункт пропадает из блока, включённый — возвращается.
    s.key(Key::Escape);
    s.state.clear_recent();
    s.state.push_recent(&id("Сервис/Отчёты"), 5);
    s.state.push_recent(&id("Анализ/Утечки"), 5);
    let mut nav = sample();
    nav.groups[1].items[1].enabled = false;
    s.nav = nav;
    let out = s.settle(vec![]);
    assert_eq!(option_labels(&out)[..2], ["Утечки", "Обзор"]);
    s.nav = sample();
    let out = s.settle(vec![]);
    assert_eq!(option_labels(&out)[..3], ["Утечки", "Отчёты", "Обзор"]);

    // Предел, свой заголовок, выключенная возможность.
    let mut s = Stand::with(
        sample(),
        [320.0, 420.0],
        switcher().recent_limit(1).recent_label("Recent"),
    );
    s.state.push_recent(&id("Сервис/Отчёты"), 5);
    s.state.push_recent(&id("Анализ/Утечки"), 5);
    let out = s.settle(vec![]);
    assert!(out.has_text("Recent") && !out.has_text("Недавние"));
    assert_eq!(option_labels(&out)[..2], ["Утечки", "Обзор"]);
    let mut s = Stand::with(sample(), [320.0, 420.0], switcher().recent_limit(0));
    s.state.push_recent(&id("Анализ/Утечки"), 5);
    let out = s.settle(vec![]);
    assert_eq!(option_labels(&out), ALL, "recent_limit(0) — блока нет");
    assert!(!out.has_text("Недавние"));
}

#[test]
fn selecting_pushes_recent() {
    let mut s = Stand::new();
    s.focus_field();
    s.typed("журн");
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.state.recent(), [id("Сервис/Архив/Журнал")]);
    let out = s.key(Key::Escape);
    let mut want = vec!["Журнал"];
    want.extend(ALL);
    assert_eq!(option_labels(&out), want);
    let rows = rows_of(&out, "Журнал");
    assert!(
        ring_in(&out, rows[1].0) && !ring_in(&out, rows[0].0),
        "курсор — на выбранном в полном списке, не в блоке"
    );

    // Клик по строке полного списка.
    let row = rows_of(&out, "Отчёты")[0].0;
    s.frame(ev::click(row.center(), Modifiers::NONE));
    let out = s.settle(vec![]);
    assert_eq!(
        s.state.recent(),
        [id("Сервис/Отчёты"), id("Сервис/Архив/Журнал")]
    );
    // Клик по строке «Недавних» — тот же выбор, пункт поднимается наверх.
    let row = rows_of(&out, "Журнал")[0].0;
    s.frame(ev::click(row.center(), Modifiers::NONE));
    s.settle(vec![]);
    assert_eq!(s.actions, [Act::Log, Act::Reports, Act::Log]);
    assert_eq!(s.state.selected(), Some(&id("Сервис/Архив/Журнал")));
    assert_eq!(
        s.state.recent(),
        [id("Сервис/Архив/Журнал"), id("Сервис/Отчёты")]
    );
    // Сочетание пункта — не выбор в списке: недавние не меняет.
    s.settle(ev::key(Key::R, CTRL));
    assert_eq!(s.actions.last(), Some(&Act::Reports));
    assert_eq!(s.state.recent()[0], id("Сервис/Архив/Журнал"));
    let out = s.settle(vec![]);
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой с блоком");

    // `recent_limit(0)`: выбор не пишет в недавние.
    let mut s = Stand::with(sample(), [320.0, 420.0], switcher().recent_limit(0));
    s.focus_field();
    s.typed("журн");
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Log));
    assert!(s.state.recent().is_empty());
}

#[test]
fn focus_shortcut_focuses_the_field_from_anywhere() {
    let mut s = Stand::new();
    assert!(!s.field_focused());
    let out = s.settle(ev::key(Key::K, CTRL));
    assert!(s.field_focused(), "Ctrl+K ставит фокус в поле");
    assert_eq!(highlighted(&out).as_deref(), Some("Обзор"), "курсор виден");
    assert!(s.actions.is_empty());
    // Повтор, пока фокус уже в поле, ничего не ломает; ввод идёт в поле.
    s.settle(ev::key(Key::K, CTRL));
    assert!(s.field_focused());
    let out = s.typed("обз");
    assert_eq!(option_labels(&out), ["Обзор"]);
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Overview));
    // После снятия фокуса — снова.
    s.key(Key::Escape);
    s.key(Key::Escape);
    assert!(!s.field_focused());
    let out = s.settle(ev::key(Key::K, CTRL));
    assert!(s.field_focused());
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой после фокуса");
}

/// Кадр с чужим полем ввода (id `other`) над видом.
fn frame_with_other(s: &mut Stand, other: &mut String, events: Vec<Event>) -> FrameOutput {
    let (nav, state, sw) = (&s.nav, &mut s.state, &s.sw);
    s.rig.frame(events, |ui| {
        ui.add(egui::TextEdit::singleline(other).id(egui::Id::unique("other")));
        sw.show(ui, nav, state);
    })
}

fn other_focused(s: &Stand) -> bool {
    s.rig
        .ctx()
        .memory(|m| m.has_focus(egui::Id::unique("other")))
}

/// Стенд с чужим полем ввода в фокусе.
fn stand_with_other_focused(sw: Switcher) -> (Stand, String) {
    let mut s = Stand::with(sample(), [320.0, 420.0], sw);
    let mut other = String::new();
    frame_with_other(&mut s, &mut other, vec![]);
    s.rig
        .ctx()
        .memory_mut(|m| m.request_focus(egui::Id::unique("other")));
    frame_with_other(&mut s, &mut other, vec![]);
    frame_with_other(&mut s, &mut other, ev::text("ab"));
    assert_eq!(other, "ab");
    assert!(other_focused(&s));
    (s, other)
}

#[test]
fn focus_shortcut_works_with_text_edit_focused_elsewhere() {
    let (mut s, mut other) = stand_with_other_focused(switcher());
    // Сочетание с модификатором срабатывает и при фокусе в чужом поле.
    frame_with_other(&mut s, &mut other, ev::key(Key::K, CTRL));
    frame_with_other(&mut s, &mut other, vec![]);
    assert!(!other_focused(&s), "чужое поле отдало фокус");
    assert!(s.field_focused(), "фокус в поле переключателя");
    frame_with_other(&mut s, &mut other, ev::text("обз"));
    let out = frame_with_other(&mut s, &mut other, vec![]);
    assert_eq!(other, "ab", "чужое поле не изменилось");
    assert_eq!(option_labels(&out), ["Обзор"]);

    // Сочетание без модификатора у чужого поля ввод не отбирает.
    let slash = KeyboardShortcut::new(Modifiers::NONE, Key::Slash);
    let (mut s, mut other) = stand_with_other_focused(switcher().focus_shortcut(Some(slash)));
    let mut events = ev::key(Key::Slash, Modifiers::NONE);
    events.extend(ev::text("/"));
    frame_with_other(&mut s, &mut other, events);
    frame_with_other(&mut s, &mut other, vec![]);
    assert!(other_focused(&s), "фокус остался в чужом поле");
    assert_eq!(other, "ab/");
}

#[test]
fn custom_or_none_focus_shortcut() {
    // Своё сочетание: Ctrl+K больше не действует.
    let ctrl_shift = Modifiers {
        shift: true,
        ..CTRL
    };
    let sc = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    let mut s = Stand::with(
        sample(),
        [320.0, 420.0],
        switcher().focus_shortcut(Some(sc)),
    );
    s.settle(ev::key(Key::K, CTRL));
    assert!(!s.field_focused(), "Ctrl+K не задано");
    s.settle(ev::key(Key::F, ctrl_shift));
    assert!(s.field_focused(), "своё сочетание");

    // Без модификатора — работает, когда фокус не в поле ввода.
    let slash = KeyboardShortcut::new(Modifiers::NONE, Key::Slash);
    let mut s = Stand::with(
        sample(),
        [320.0, 420.0],
        switcher().focus_shortcut(Some(slash)),
    );
    s.settle(ev::key(Key::Slash, Modifiers::NONE));
    assert!(s.field_focused());

    // `None` — без сочетания.
    let mut s = Stand::with(sample(), [320.0, 420.0], switcher().focus_shortcut(None));
    s.settle(ev::key(Key::K, CTRL));
    assert!(!s.field_focused());

    // Сочетание фокуса важнее сочетания пункта с теми же клавишами.
    let nav = || {
        sample().group(
            Group::new("Ещё").item(
                Item::new("Поиск", Act::N(1))
                    .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::K)),
            ),
        )
    };
    let mut s = Stand::with(nav(), [320.0, 420.0], switcher());
    s.settle(ev::key(Key::K, CTRL));
    assert!(s.field_focused());
    assert!(s.actions.is_empty());
    let mut s = Stand::with(nav(), [320.0, 420.0], switcher().focus_shortcut(None));
    s.settle(ev::key(Key::K, CTRL));
    assert_eq!(s.actions, [Act::N(1)], "без сочетания фокуса — пункт");
}

#[test]
fn no_cursor_ring_when_nothing_is_selectable() {
    let nav = Nav::new().group(
        Group::new("Г")
            .item(Item::new("Первый", Act::N(1)).enabled(false))
            .item(Item::new("Второй", Act::N(2)).enabled(false)),
    );
    let mut s = Stand::with(nav, [320.0, 420.0], switcher());
    let out = s.focus_field();
    assert_eq!(option_labels(&out), ["Первый", "Второй"]);
    assert_eq!(highlighted(&out), None, "рамки на выключенном пункте нет");
    let field = node_of(&out, Role::TextInput).expect("поле");
    assert_eq!(field.active_descendant(), None);
    // Enter ничего не выбирает; с запросом — так же.
    s.key(Key::Enter);
    let out = s.typed("Пер");
    assert_eq!(highlighted(&out), None);
    s.key(Key::Enter);
    assert!(s.actions.is_empty());
    assert_eq!(s.state.selected(), None);
}

#[test]
fn esc_on_an_empty_query_reports_dismissed_once() {
    let mut s = Stand::new();
    s.focus_field();
    s.typed("обз");
    s.frame(ev::key(Key::Escape, Modifiers::NONE));
    assert!(!s.last().dismissed, "первый Esc лишь очищает запрос");
    s.frame(ev::key(Key::Escape, Modifiers::NONE));
    assert!(s.last().dismissed);
    assert!(!s.field_focused(), "фокус снят, как раньше");
    s.frame(vec![]);
    assert!(!s.last().dismissed);
    // Esc без фокуса в поле — не дело вида.
    s.frame(ev::key(Key::Escape, Modifiers::NONE));
    assert!(!s.last().dismissed);
}

/// Кадр, где вид лежит в окне, открытом только что: первый проход egui
/// меряет содержимое выключенным.
fn frame_in_window(s: &mut Stand, open: bool, events: Vec<Event>, before: impl Fn(&egui::Ui)) {
    let (nav, state, sw) = (&s.nav, &mut s.state, &s.sw);
    s.rig.frame(events, |ui| {
        before(ui);
        if open {
            egui::Area::new(egui::Id::unique("palette")).show(ui.ctx(), |ui| {
                ui.set_max_size(egui::vec2(280.0, 300.0));
                sw.show(ui, nav, state);
            });
        }
    });
}

#[test]
fn focus_ordered_while_the_window_opens_reaches_the_field() {
    let field = switcher().field_id();
    let focused = |s: &Stand| s.rig.ctx().memory(|m| m.focused());
    // Обычный запрос egui в кадре открытия пропадает.
    let mut s = Stand::new();
    frame_in_window(&mut s, false, vec![], |_| ());
    frame_in_window(&mut s, true, vec![], |ui| {
        ui.ctx().memory_mut(|m| m.request_focus(field));
    });
    for _ in 0..3 {
        frame_in_window(&mut s, true, vec![], |_| ());
    }
    assert_eq!(focused(&s), None, "так теряет фокус egui");
    // `request_focus` и сочетание ждут включённого кадра.
    for by_shortcut in [false, true] {
        let mut s = Stand::new();
        frame_in_window(&mut s, false, vec![], |_| ());
        let events = if by_shortcut {
            ev::key(Key::K, CTRL)
        } else {
            vec![]
        };
        frame_in_window(&mut s, true, events, |ui| {
            if !by_shortcut {
                switcher().request_focus(ui.ctx());
            }
        });
        for _ in 0..3 {
            frame_in_window(&mut s, true, vec![], |_| ());
        }
        assert_eq!(focused(&s), Some(field), "сочетанием: {by_shortcut}");
    }
}

#[test]
fn focus_ordered_by_shortcut_in_a_disabled_view_yields_to_another_widget() {
    let mut s = Stand::new();
    let other = egui::Id::unique("other");
    let frame = |s: &mut Stand, enabled: bool, events: Vec<Event>| {
        let (nav, state, sw) = (&s.nav, &mut s.state, &s.sw);
        let mut text = String::new();
        s.rig.frame(events, |ui| {
            ui.add(egui::TextEdit::singleline(&mut text).id(other));
            ui.add_enabled_ui(enabled, |ui| sw.show(ui, nav, state));
        })
    };
    frame(&mut s, false, vec![]);
    frame(&mut s, false, ev::key(Key::K, CTRL));
    frame(&mut s, false, vec![]);
    frame(&mut s, false, vec![]);
    let idle = frame(&mut s, false, vec![]);
    assert_eq!(idle.repaint_delay(), Duration::MAX, "ожидание не будит");
    s.rig.ctx().memory_mut(|m| m.request_focus(other));
    frame(&mut s, false, vec![]);
    frame(&mut s, true, vec![]);
    frame(&mut s, true, vec![]);
    assert_eq!(s.rig.ctx().memory(|m| m.focused()), Some(other));
}

#[test]
fn action_item_returns_its_action_without_taking_the_selection() {
    let f2 = egui::KeyboardShortcut::new(Modifiers::NONE, Key::F2);
    let nav = Nav::new().group(
        Group::new("Г")
            .item(Item::new("Обзор", Act::Overview))
            .item(Item::new("Окно", Act::Log).selectable(false).shortcut(f2)),
    );
    let mut s = Stand::with(nav, [320.0, 420.0], switcher().recent_limit(0));
    s.state.select(&id("Г/Обзор"));
    // Сочетание, Enter и клик.
    s.frame(ev::key(Key::F2, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Log));
    s.focus_field();
    s.typed("окно");
    s.frame(ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(s.last().action, Some(Act::Log));
    let out = s.frame(vec![]);
    let row = options(&out)[0].1;
    s.actions.clear();
    s.settle(ev::click(row.center(), Modifiers::NONE));
    assert_eq!(s.actions, [Act::Log]);
    assert_eq!(s.state.selected(), Some(&id("Г/Обзор")));
    assert!(!s.last().selected_changed);
}

#[test]
fn icon_color_is_kept_at_rest() {
    let tint = Color32::from_rgb(9, 90, 200);
    let nav = Nav::new().group(
        Group::new("Г")
            .item(Item::new("Обзор", Act::Overview).icon(Glyph::new("O").color(tint)))
            .item(Item::new("Журнал", Act::Log).icon(Glyph::new("J")))
            .item(
                Item::new("Выкл", Act::Off)
                    .icon(Glyph::new("X").color(tint))
                    .enabled(false),
            ),
    );
    let mut s = Stand::with(nav, [320.0, 420.0], switcher());
    let out = s.frame(vec![]);
    let color = |g: &str| out.find_text(g).expect("значок").color;
    assert_eq!(color("O"), tint);
    assert_eq!(color("J"), style().fg);
    assert_eq!(color("X"), style().fg_disabled);
}
