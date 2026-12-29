//! Headless-тесты `egui-tabs`.
//!
//! Стенд — общий `egui_test_rig::Rig` (прогревочный кадр — `warm_rig`).
//! Клик проверяется через `RigExt::frame_ev`: `Rig::frame_dt` пропускает
//! `RawInput` с событиями `PointerMoved` / `PointerButton`. `interact` считает
//! hover по прямоугольникам **прошлого** кадра — поэтому первый кадр
//! прогревает разметку, а второй уже несёт весь клик (`PointerMoved` + press
//! + release одним буфером, как в `egui-vtable/tests/basic.rs`).

use eframe::egui::{self, Pos2, Rect, Vec2};
use egui_tabs::{TabAction, TabControl, TabControlConfig, TabItem};
use egui_test_rig::{FrameOutput, Rig, ev};

mod common;
use common::{classic_cfg, classic_theme};

// ─── Тестовые данные ──────────────────────────────────────────────────

#[derive(Clone)]
struct DocTab {
    name: String,
    image_id: u64,
}

impl TabItem for DocTab {
    fn title(&self) -> &str {
        &self.name
    }
}

// ─── Test rig ─────────────────────────────────────────────────────────

/// Стенд с прогревочным кадром без времени: контекст узнаёт размер
/// экрана и стиль до первого кадра теста.
fn warm_rig(size: Vec2) -> Rig {
    Rig::new(size).warmed_up()
}

/// Два режима кадра на одних часах стенда.
trait RigExt {
    /// Кадр с шагом часов 1 с — задержки egui (tooltip, fade-in)
    /// проходят за кадр.
    fn frame_ev<F: FnMut(&mut egui::Ui)>(&self, events: Vec<egui::Event>, f: F);
    /// Кадр с шагом 1/60 с; перед событиями — `ModifiersChanged(modifiers)`.
    fn full<F: FnMut(&mut egui::Ui)>(
        &self,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
        f: F,
    ) -> Out;
}

impl RigExt for Rig {
    fn frame_ev<F: FnMut(&mut egui::Ui)>(&self, events: Vec<egui::Event>, f: F) {
        let _ = self.frame_dt(1.0, events, f);
    }

    fn full<F: FnMut(&mut egui::Ui)>(
        &self,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
        f: F,
    ) -> Out {
        let mut all = vec![egui::Event::ModifiersChanged(modifiers)];
        all.extend(events);
        self.frame(all, f)
    }
}

/// Симулировать клик мыши в точке `p`.
///
/// egui считает hover и `resp.clicked()` по прямоугольникам **прошлого**
/// кадра, поэтому симуляция — два кадра: (1) прогрев разметки, (2)
/// движение + press + release в одном буфере — весь клик обрабатывается
/// на этом кадре.
fn click_at<F: FnMut(&mut egui::Ui) -> Option<TabAction>>(
    rig: &Rig,
    p: Pos2,
    mut render: F,
) -> Vec<Option<TabAction>> {
    let mut acts = Vec::new();
    let mut push = |ev: Vec<egui::Event>, r: &mut F| {
        let mut got = None;
        rig.frame_ev(ev, |ui| got = r(ui));
        acts.push(got);
    };
    push(Vec::new(), &mut render);
    push(ev::click(p, egui::Modifiers::NONE), &mut render);
    acts
}

// Позиция крестика первой обычной (не pinned) вкладки при дефолтном
// `TabControlConfig`: `pinned_right = 0`, ширина по короткому title —
// упирается в `tab_min_width = 72`; центр крестика —
// `right - tab_padding_h(9) - close_btn_size(7)/2 = 72 - 12.5 = 59.5`,
// вертикаль — центр строки `tab_height(24)/2 = 12`. Hit-target шире
// глифа (`+8`), так что мы попадаем c запасом.
fn first_tab_close_center() -> Pos2 {
    Pos2::new(72.0 - 9.0 - 3.5, 12.0)
}

// ─── Тесты ─────────────────────────────────────────────────────────────

#[test]
fn find_id_returns_matching_tab() {
    let mut tabs: TabControl<DocTab> = classic_tabs("t");
    let _a = tabs.add(DocTab {
        name: "a.exe".into(),
        image_id: 100,
    });
    let b = tabs.add(DocTab {
        name: "b.exe".into(),
        image_id: 200,
    });
    let _c = tabs.add(DocTab {
        name: "c.exe".into(),
        image_id: 300,
    });

    assert_eq!(tabs.find_id(|t| t.image_id == 200), Some(b));
    assert_eq!(tabs.find_id(|t| t.image_id == 999), None);
    // Возвращает *первое* совпадение.
    tabs.add(DocTab {
        name: "b2.exe".into(),
        image_id: 200,
    });
    assert_eq!(tabs.find_id(|t| t.image_id == 200), Some(b));
}

#[test]
fn order_matches_insertion_order() {
    let mut tabs: TabControl<DocTab> = classic_tabs("t");
    let a = tabs.add(DocTab {
        name: "a".into(),
        image_id: 1,
    });
    let b = tabs.add(DocTab {
        name: "b".into(),
        image_id: 2,
    });
    let c = tabs.add(DocTab {
        name: "c".into(),
        image_id: 3,
    });
    let got: Vec<_> = tabs.order().collect();
    assert_eq!(got, vec![a, b, c]);
    // remove() сдвигает порядок — order() следует.
    tabs.remove(b);
    let got: Vec<_> = tabs.order().collect();
    assert_eq!(got, vec![a, c]);
}

#[test]
fn defer_close_emits_close_requested_without_removing() {
    let rig = warm_rig(Vec2::new(400.0, 60.0));
    let cfg = TabControlConfig {
        defer_close: true,
        ..Default::default()
    };
    let tabs = std::cell::RefCell::new(TabControl::<DocTab>::with_config("t", cfg));
    let expected_id = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });

    let acts = click_at(&rig, first_tab_close_center(), |ui| {
        tabs.borrow_mut().show(ui).actions().first().copied()
    });

    // Событие пришло на релиз — на втором (последнем) кадре.
    assert_eq!(
        acts.last().cloned().flatten(),
        Some(TabAction::CloseRequested(expected_id)),
        "ожидали CloseRequested, все события: {acts:?}"
    );
    // Вкладка на месте — виджет её не удалил.
    assert_eq!(tabs.borrow().len(), 1);
    assert_eq!(
        tabs.borrow().find_id(|t| t.image_id == 1),
        Some(expected_id)
    );
    // Классического Closed нет ни в одном из кадров.
    for a in &acts {
        assert!(
            !matches!(a, Some(TabAction::Closed(_))),
            "Closed не должен приходить при defer_close: {a:?}"
        );
    }
}

#[test]
fn default_close_removes_and_emits_closed() {
    // Регрессия: при выключенном defer_close крестик удаляет и эмиттит Closed.
    let rig = warm_rig(Vec2::new(400.0, 60.0));
    let tabs = std::cell::RefCell::new(classic_tabs::<DocTab>("t"));
    let id = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });

    let acts = click_at(&rig, first_tab_close_center(), |ui| {
        tabs.borrow_mut().show(ui).actions().first().copied()
    });

    assert_eq!(acts.last().cloned().flatten(), Some(TabAction::Closed(id)));
    assert_eq!(tabs.borrow().len(), 0);
}

#[test]
fn trapezoid_geometry_excludes_diagonal_hole() {
    // Прямая проверка: точка в «дырке» диагонали (верхний-левый угол
    // rect'а) — вне трапеции, а нижний-левый угол — внутри. Это ядро
    // формы, от которого зависят все hit-test'ы виджета.
    use egui::{Pos2, Rect, Vec2};
    let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(80.0, 24.0));
    let skew = 14.0;
    assert!(!egui_tabs::point_in_trapezoid(
        Pos2::new(1.0, 1.0),
        rect,
        skew
    ));
    assert!(egui_tabs::point_in_trapezoid(
        Pos2::new(1.0, 23.0),
        rect,
        skew
    ));
    assert!(egui_tabs::point_in_trapezoid(
        Pos2::new(20.0, 12.0),
        rect,
        skew
    ));
}

#[test]
fn active_tab_stays_top_over_neighbor_hit_test() {
    // Активная поверх всех — клик в её зону, даже если формально
    // попадает в rect соседа, активирует её (то есть не меняет active).
    let rig = warm_rig(Vec2::new(400.0, 60.0));
    let tabs = std::cell::RefCell::new(classic_tabs::<DocTab>("t"));
    let a = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });
    let _b = tabs.borrow_mut().add(DocTab {
        name: "b".into(),
        image_id: 2,
    });
    // Активна `a`. Клик по её центру (внутри её трапеции): активной
    // остаётся `a` — сработает clicked, но повторной активации не будет,
    // потому что она уже активна.
    let acts = click_at(&rig, Pos2::new(30.0, 12.0), |ui| {
        tabs.borrow_mut().show(ui).actions().first().copied()
    });

    for act in &acts {
        assert!(
            !matches!(act, Some(TabAction::Activated(id)) if *id != a),
            "не должно активировать соседа: {act:?}"
        );
    }
}

// ─── Badge: заливка с альфой и цвет текста ────────────────────────────

struct BadgeTab(egui_tabs::Badge);

impl TabItem for BadgeTab {
    fn title(&self) -> &str {
        "L2.bin"
    }
    fn badge(&self) -> Option<egui_tabs::Badge> {
        Some(self.0.clone())
    }
}

/// Цвета, которыми нарисован кадр: заливки прямоугольников и текст.
/// Кадр без времени (`RawInput::time = None`) и без событий.
fn frame_colors(
    rig: &Rig,
    tabs: &mut TabControl<BadgeTab>,
) -> (Vec<egui::Color32>, Vec<egui::Color32>) {
    use egui::epaint::Shape;
    let out = rig.frame_untimed(Vec::new(), |ui| {
        let _ = tabs.show(ui);
    });
    let (mut fills, mut texts) = (Vec::new(), Vec::new());
    for s in out.flat() {
        match s {
            Shape::Rect(r) => fills.push(r.fill),
            Shape::Text(t) => {
                texts.push(t.fallback_color);
                texts.extend(t.galley.job.sections.iter().map(|s| s.format.color));
            }
            _ => {}
        }
    }
    (fills, texts)
}

#[test]
fn badge_styled_uses_fill_with_alpha_and_text_color() {
    let fill = egui::Color32::from_rgba_unmultiplied(0, 0, 0, 90);
    let green = egui::Color32::from_rgb(80, 200, 120);
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let mut tabs = classic_tabs("badge");
    tabs.add(BadgeTab(egui_tabs::Badge::styled("PE", fill, green)));
    let (fills, texts) = frame_colors(&rig, &mut tabs);
    assert!(
        fills.contains(&fill),
        "пилюля — заливка с альфой как задана"
    );
    assert!(texts.contains(&green), "текст бейджа — text_color");
}

#[test]
fn badge_label_keeps_legacy_look() {
    let b = egui_tabs::Badge::label("ERR", egui::Color32::from_rgb(220, 60, 70));
    assert_eq!(b.fill, egui::Color32::from_rgb(220, 60, 70));
    assert_eq!(b.text_color, egui::Color32::WHITE);
    assert_eq!(
        egui_tabs::Badge::count(3, egui::Color32::from_rgb(1, 2, 3)).text,
        "3"
    );
}

#[test]
fn transparent_badge_fill_draws_no_pill() {
    let green = egui::Color32::from_rgb(80, 200, 120);
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let mut tabs = classic_tabs("badge-t");
    tabs.add(BadgeTab(egui_tabs::Badge::styled(
        "PE",
        egui::Color32::TRANSPARENT,
        green,
    )));
    let (fills, texts) = frame_colors(&rig, &mut tabs);
    assert!(!fills.contains(&egui::Color32::TRANSPARENT));
    assert!(texts.contains(&green));
}

#[test]
fn theme_tag_preset_builds_styled_badge() {
    let t = classic_theme();
    let b = t.tag("PE");
    assert_eq!((b.fill, b.text_color), (t.tag_fill, t.tag_text));
    assert!(t.tag_fill.a() < 255, "пресет тега — полупрозрачный");
}

// ═══ Регрессии аудита и новые возможности ═════════════════════════════

use egui::epaint::Shape;
use egui_tabs::{Badge, CloseActivation, TabResponse, TabStatus, TabStyle};

/// Гибкая вкладка для регрессий.
#[derive(Clone, Default)]
struct Tb {
    name: String,
    pinned: bool,
    /// Вкладка сама запрещает закрытие (`TabItem::is_closable == false`).
    locked: bool,
    badge: Option<Badge>,
    status: TabStatus,
    color: Option<egui::Color32>,
    badge_calls: std::rc::Rc<std::cell::Cell<u32>>,
}

fn tb(name: &str) -> Tb {
    Tb {
        name: name.into(),
        ..Default::default()
    }
}

impl TabItem for Tb {
    fn title(&self) -> &str {
        &self.name
    }
    fn is_pinned(&self) -> bool {
        self.pinned
    }
    fn is_closable(&self) -> bool {
        !self.locked
    }
    fn badge(&self) -> Option<Badge> {
        self.badge_calls.set(self.badge_calls.get() + 1);
        self.badge.clone()
    }
    fn status(&self) -> TabStatus {
        self.status
    }
    fn tab_color(&self) -> Option<egui::Color32> {
        self.color
    }
}

fn tabs_of(names: &[&str], cfg: TabControlConfig) -> (TabControl<Tb>, Vec<u64>) {
    let mut t = TabControl::with_config("t", cfg);
    t.theme = classic_theme();
    let ids = names.iter().map(|n| t.add(tb(n))).collect();
    (t, ids)
}

fn ten_names() -> Vec<String> {
    (0..10).map(|i| format!("tab_{i:02}")).collect()
}

/// Вывод кадра без дельт текстур.
type Out = FrameOutput;

fn mv(p: Pos2) -> egui::Event {
    egui::Event::PointerMoved(p)
}

fn btn(p: Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    ev::pointer_button(p, button, pressed, egui::Modifiers::NONE)
}

fn click_ev(p: Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
    ev::click_button(p, button, egui::Modifiers::NONE)
}

fn key(k: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    ev::key_event(k, true, modifiers)
}

/// Прогрев + клик кнопкой `button` в `p`; ответ кадра с кликом.
fn click_show(
    rig: &Rig,
    tabs: &mut TabControl<Tb>,
    p: Pos2,
    button: egui::PointerButton,
) -> TabResponse {
    let _ = rig.full(Vec::new(), egui::Modifiers::NONE, |ui| {
        tabs.show(ui);
    });
    let mut r = TabResponse::default();
    let _ = rig.full(click_ev(p, button), egui::Modifiers::NONE, |ui| {
        r = tabs.show(ui);
    });
    r
}

/// Плоский список фигур кадра (с клипом).
fn flat(out: &Out) -> Vec<(Rect, Shape)> {
    out.flat_clipped()
}

/// Текстовая фигура кадра.
struct TextShape {
    text: String,
    pos: Pos2,
    size: Vec2,
    elided: bool,
    clip: Rect,
    color: egui::Color32,
}

fn texts(out: &Out) -> Vec<TextShape> {
    out.text_hits()
        .into_iter()
        .map(|t| TextShape {
            size: t.galley.size(),
            elided: t.galley.elided,
            text: t.text,
            pos: t.pos,
            clip: t.clip,
            color: t.color,
        })
        .collect()
}

/// Цвет крестика с учётом приглушения (активная / наведённая — 70 %).
fn is_close_color(c: egui::Color32, close: egui::Color32) -> bool {
    c == close || c == close.gamma_multiply(0.7)
}

fn frame(rig: &Rig, tabs: &mut TabControl<Tb>) -> Out {
    rig.full(Vec::new(), egui::Modifiers::NONE, |ui| {
        tabs.show(ui);
    })
}

/// Полсекунды кадров: плавный скролл и анимации доходят до цели.
fn settle(rig: &Rig, tabs: &mut TabControl<Tb>) -> Out {
    for _ in 0..30 {
        let _ = frame(rig, tabs);
    }
    frame(rig, tabs)
}

// ─── HIGH ─────────────────────────────────────────────────────────────

#[test]
fn overflow_dropdown_toggles_on_click_and_selection_activates_and_scrolls() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 600.0));
    let _ = frame(&rig, &mut tabs);
    assert!(!egui::Popup::is_any_open(rig.ctx()), "до клика закрыт");
    // ▾: правый край, btn = tab_height - 4 = 20, отступ 4.
    let _ = click_show(
        &rig,
        &mut tabs,
        Pos2::new(286.0, 12.0),
        egui::PointerButton::Primary,
    );
    assert!(
        egui::Popup::is_any_open(rig.ctx()),
        "клик по ▾ открывает меню"
    );

    // Пункт «tab_09» в меню (на ленте вкладка скрыта справа). Меню с
    // прокруткой раскладывается за пару кадров.
    let _ = frame(&rig, &mut tabs);
    let out = frame(&rig, &mut tabs);
    let item = texts(&out)
        .into_iter()
        .find(|t| t.text == "tab_09")
        .expect("скрытая вкладка есть в меню");
    let p = item.pos + item.size * 0.5;
    let r = click_show(&rig, &mut tabs, p, egui::PointerButton::Primary);
    assert_eq!(r.activated(), Some(ids[9]));
    assert_eq!(tabs.active(), Some(ids[9]));
    let _ = frame(&rig, &mut tabs);
    assert!(!egui::Popup::is_any_open(rig.ctx()), "выбор закрывает меню");
    // Активированная прокручена в видимую область (левее кнопки ▾).
    let out = settle(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "tab_09")
        .expect("вкладка видна после выбора");
    assert!(t.pos.x > 0.0 && t.pos.x + t.size.x <= 276.0, "{:?}", t.pos);
}

#[test]
fn active_underline_has_positive_height() {
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let accent = classic_theme().accent;
    // Полоса продолжает трапецию (скос слева), поэтому это многоугольник,
    // а не `Shape::Rect`: ищем акцентный контур высотой `accent_bar_h`.
    let bar = flat(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            Shape::Path(p) if p.closed && p.fill == accent => {
                let (lo, hi) = p
                    .points
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(a, b), q| (a.min(q.y), b.max(q.y)));
                ((hi - lo - 2.0).abs() < 1e-3).then_some((lo, hi))
            }
            _ => None,
        })
        .expect("полоса-акцент нарисована");
    assert!(
        bar.0 >= 24.0 - 1e-3,
        "под трапецией, не поверх неё: {bar:?}"
    );
}

#[test]
fn badge_tab_title_fits_exactly_without_truncation() {
    let fill = egui::Color32::from_rgb(10, 20, 30);
    let mut t = classic_tabs("t");
    t.add(Tb {
        name: "L2_long_name.bin".into(),
        badge: Some(Badge::styled("PE", fill, egui::Color32::WHITE)),
        ..Default::default()
    });
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let out = frame(&rig, &mut t);
    let title = texts(&out)
        .into_iter()
        .find(|x| x.text == "L2_long_name.bin")
        .unwrap();
    assert!(
        !title.elided,
        "ширина измерена теми же слотами, что и отрисовка"
    );
    let pill = flat(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            Shape::Rect(r) if r.fill == fill => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert!(title.pos.x + title.size.x <= pill.left() - 5.0 + 1e-3);
}

#[test]
fn inverted_min_max_and_non_finite_config_do_not_panic() {
    let cfg = TabControlConfig {
        tab_min_width: 300.0,
        tab_max_width: 100.0,
        tab_height: f32::NAN,
        skew_px: f32::INFINITY,
        close_btn_size: -3.0,
        overlap_px: f32::NAN,
        accent_bar_h: f32::INFINITY,
        title_font: egui::FontId::proportional(f32::NAN),
        ..Default::default()
    };
    let (mut tabs, _) = tabs_of(&["a", "b", "c"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    for _ in 0..3 {
        let _ = frame(&rig, &mut tabs);
    }
    let _ = click_show(
        &rig,
        &mut tabs,
        Pos2::new(100.0, 12.0),
        egui::PointerButton::Primary,
    );
}

#[test]
fn width_cache_follows_title_change_through_get_mut() {
    let (mut tabs, ids) = tabs_of(&["a"], classic_cfg());
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    tabs.get_mut(ids[0]).unwrap().name = "a_much_longer_title_here.bin".into();
    let out = frame(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|x| x.text.starts_with("a_much"))
        .unwrap();
    assert!(!t.elided, "вкладка перемерена после смены заголовка");
    let close = classic_theme().close;
    let cross_left = flat(&out)
        .into_iter()
        .filter_map(|(_, s)| match s {
            Shape::LineSegment { points, stroke } if is_close_color(stroke.color, close) => {
                Some(points[0].x.min(points[1].x))
            }
            _ => None,
        })
        .fold(f32::INFINITY, f32::min);
    assert!(cross_left.is_finite(), "крестик активной нарисован");
    assert!(cross_left > t.pos.x + t.size.x, "крестик правее заголовка");
}

#[test]
fn click_in_overlap_goes_to_visually_top_tab() {
    // a: [0; 72], b: [66; 138]. В (70, 3) — угол a, но диагональ b ещё не
    // началась: визуально сверху a. Раньше клик уходил в rect-виджет b и
    // терялся фильтром по трапециям.
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    tabs.set_active(ids[1]);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let r = click_show(
        &rig,
        &mut tabs,
        Pos2::new(70.0, 3.0),
        egui::PointerButton::Primary,
    );
    assert_eq!(r.activated(), Some(ids[0]));
}

// ─── MED ──────────────────────────────────────────────────────────────

#[test]
fn set_active_scrolls_hidden_tab_into_view() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    let out = frame(&rig, &mut tabs);
    assert!(!texts(&out).iter().any(|t| t.text == "tab_09"));
    tabs.set_active(ids[9]);
    let out = settle(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "tab_09")
        .unwrap();
    assert!(t.pos.x + t.size.x <= 276.0);
}

#[test]
fn dropdown_button_absent_when_overflow_dropdown_disabled() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let cfg = TabControlConfig {
        overflow_dropdown: false,
        ..Default::default()
    };
    let (mut tabs, _) = tabs_of(&refs, cfg);
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    let out = frame(&rig, &mut tabs);
    assert!(
        !texts(&out)
            .iter()
            .any(|t| t.text == egui_icons::icons::ICON_ARROW_DROP_DOWN.codepoint)
    );
    // Без кнопки место не резервируется: область обычных вкладок — до края.
    let right = texts(&out)
        .into_iter()
        .filter(|t| t.text.starts_with("tab_"))
        .map(|t| t.clip.right())
        .fold(0.0, f32::max);
    assert!((right - 300.0).abs() < 1e-3, "{right}");
}

#[test]
fn scrolled_regular_tabs_are_clipped_to_their_region() {
    let mut names = ten_names();
    names.insert(0, "pin".into());
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    tabs.set_pinned(ids[0], true);
    tabs.set_active(ids[5]);
    tabs.scroll_to(ids[10]);
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    let out = settle(&rig, &mut tabs);
    let ts = texts(&out);
    let glyph = ts.iter().find(|t| t.text == "p").expect("глиф pinned");
    let pinned_right = glyph.pos.x + glyph.size.x;
    for t in ts.iter().filter(|t| t.text.starts_with("tab_")) {
        assert!(
            t.clip.left() >= pinned_right,
            "{} клип {:?}",
            t.text,
            t.clip
        );
        assert!(t.clip.right() <= 276.0 + 1e-3, "не заходит под ▾");
    }
    // Клик по pinned активирует его, а не обычную вкладку под ним.
    let r = click_show(
        &rig,
        &mut tabs,
        Pos2::new(40.0, 20.0),
        egui::PointerButton::Primary,
    );
    assert_eq!(r.activated(), Some(ids[0]));
}

/// Drag: прогрев, нажатие в `from`, шаги движения, отпускание в `to`.
fn drag(rig: &Rig, tabs: &mut TabControl<Tb>, from: Pos2, to: Pos2) -> Vec<TabResponse> {
    let mut rs = Vec::new();
    let mut step = |ev: Vec<egui::Event>, tabs: &mut TabControl<Tb>| {
        let mut r = TabResponse::default();
        let _ = rig.full(ev, egui::Modifiers::NONE, |ui| r = tabs.show(ui));
        rs.push(r);
    };
    step(Vec::new(), tabs);
    step(
        vec![mv(from), btn(from, egui::PointerButton::Primary, true)],
        tabs,
    );
    step(vec![mv(from + Vec2::new(12.0, 0.0))], tabs);
    step(vec![mv(to)], tabs);
    step(
        vec![mv(to), btn(to, egui::PointerButton::Primary, false)],
        tabs,
    );
    rs
}

#[test]
fn drag_past_last_tab_moves_it_to_end_even_when_released_outside_strip() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c", "d"], classic_cfg());
    let rig = warm_rig(Vec2::new(600.0, 400.0));
    let rs = drag(
        &rig,
        &mut tabs,
        Pos2::new(30.0, 12.0),
        Pos2::new(450.0, 300.0),
    );
    assert!(rs.iter().any(|r| r.dragging() == Some(ids[0])));
    let last = rs.last().unwrap();
    assert!(
        last.actions().contains(&TabAction::Reordered(ids[0])),
        "{:?}",
        last.actions()
    );
    assert_eq!(
        tabs.order().collect::<Vec<_>>(),
        vec![ids[1], ids[2], ids[3], ids[0]]
    );
}

#[test]
fn tab_removed_mid_drag_cancels_drag_without_reorder() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], classic_cfg());
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let from = Pos2::new(30.0, 12.0);
    for ev in [
        Vec::new(),
        vec![mv(from), btn(from, egui::PointerButton::Primary, true)],
        vec![mv(Pos2::new(60.0, 12.0))],
    ] {
        let _ = rig.full(ev, egui::Modifiers::NONE, |ui| {
            tabs.show(ui);
        });
    }
    tabs.remove(ids[0]);
    let to = Pos2::new(300.0, 12.0);
    let mut r = TabResponse::default();
    let _ = rig.full(
        vec![mv(to), btn(to, egui::PointerButton::Primary, false)],
        egui::Modifiers::NONE,
        |ui| r = tabs.show(ui),
    );
    assert!(
        r.actions()
            .iter()
            .all(|a| !matches!(a, TabAction::Reordered(_)))
    );
    assert_eq!(r.dragging(), None);
    assert_eq!(tabs.order().collect::<Vec<_>>(), vec![ids[1], ids[2]]);
}

/// Хуки внешнего перетаскивания (докинг): `drag_source` видит вкладку и
/// при вертикальном движении (порог перестановки не пройден), а
/// `cancel_drag` прерывает drag без `Reordered`.
#[test]
fn drag_source_and_cancel_drag() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], classic_cfg());
    let rig = warm_rig(Vec2::new(600.0, 300.0));
    let from = Pos2::new(30.0, 12.0);
    let mut r = TabResponse::default();
    for ev in [
        Vec::new(),
        vec![mv(from), btn(from, egui::PointerButton::Primary, true)],
        vec![mv(from + Vec2::new(0.0, 40.0))],
        vec![mv(from + Vec2::new(0.0, 120.0))],
    ] {
        let _ = rig.full(ev, egui::Modifiers::NONE, |ui| r = tabs.show(ui));
    }
    assert_eq!(tabs.drag_source(), Some(ids[0]), "вертикальный drag");
    assert_eq!(r.dragging(), None, "перестановка не началась");

    tabs.cancel_drag();
    assert_eq!(tabs.drag_source(), None);
    let to = Pos2::new(400.0, 12.0);
    for ev in [
        vec![mv(to)],
        vec![mv(to), btn(to, egui::PointerButton::Primary, false)],
    ] {
        let _ = rig.full(ev, egui::Modifiers::NONE, |ui| r = tabs.show(ui));
        assert!(
            r.actions()
                .iter()
                .all(|a| !matches!(a, TabAction::Reordered(_)))
        );
        assert_eq!(
            tabs.drag_source(),
            None,
            "новый drag — только новым нажатием"
        );
    }
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
}

#[test]
fn pinned_tab_does_not_start_drag() {
    let (mut tabs, ids) = tabs_of(&["p", "a", "b"], classic_cfg());
    tabs.set_pinned(ids[0], true);
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let rs = drag(
        &rig,
        &mut tabs,
        Pos2::new(40.0, 20.0),
        Pos2::new(400.0, 12.0),
    );
    assert!(rs.iter().all(|r| r.dragging().is_none()));
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
}

#[test]
fn default_has_drag_reorder_off_and_drag_does_nothing() {
    assert!(!TabControlConfig::default().drag_reorder);
    let (mut tabs, ids) = tabs_of(&["a", "b", "c", "d"], TabControlConfig::default());
    let rig = warm_rig(Vec2::new(600.0, 400.0));
    let rs = drag(
        &rig,
        &mut tabs,
        Pos2::new(30.0, 12.0),
        Pos2::new(450.0, 300.0),
    );
    assert!(rs.iter().all(|r| r.dragging().is_none()));
    assert!(
        rs.iter()
            .flat_map(|r| r.actions())
            .all(|a| !matches!(a, TabAction::Reordered(_)))
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids, "порядок не менялся");
}

#[test]
fn segmented_preset_is_unchanged() {
    use egui_tabs::{AccentLine, TabFill, TabStyle};
    let c = TabControlConfig::segmented();
    assert_eq!(c.style, TabStyle::Segmented);
    assert_eq!(
        (c.tab_height, c.tab_min_width, c.tab_padding_h),
        (22.0, 56.0, 10.0)
    );
    assert!(!c.closable && !c.show_add_button && !c.drag_reorder);
    assert!(!c.middle_click_close && !c.animate_open);
    assert_eq!(c.top_corner_radius, 4.0);
    assert_eq!(
        (c.fill, c.accent_line),
        (TabFill::Colored, AccentLine::None)
    );
    assert_eq!((c.skew_px, c.overlap_px), (18.0, 6.0));
    assert_eq!((c.bot_corner_radius, c.left_corner_radius), (4.0, 3.0));
    assert_eq!((c.strip_padding_top, c.edge_feather), (0.0, 1.0));
    assert_eq!(c.title_font, egui::FontId::proportional(13.0));
    assert_eq!(c.badge_font, egui::FontId::proportional(11.0));
}

#[test]
fn closing_active_tab_emits_closed_then_activated_successor() {
    let cfg = TabControlConfig {
        close_activation: CloseActivation::Neighbor,
        ..Default::default()
    };
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], cfg);
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    // Крестик `a` (активна).
    let r = click_show(
        &rig,
        &mut tabs,
        first_tab_close_center(),
        egui::PointerButton::Primary,
    );
    assert_eq!(
        r.actions(),
        &[TabAction::Closed(ids[0]), TabAction::Activated(ids[1])]
    );
    assert_eq!(tabs.active(), Some(ids[1]));
}

#[test]
fn closing_active_tab_prefers_most_recently_used() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], classic_cfg());
    tabs.set_active(ids[2]);
    tabs.set_active(ids[0]);
    assert_eq!(tabs.remove(ids[0]).map(|t| t.name), Some("a".into()));
    assert_eq!(
        tabs.active(),
        Some(ids[2]),
        "MRU: c использовалась последней"
    );
}

#[test]
fn flat_fill_is_antialiased_polygon_and_gradient_mesh_has_feather_ring() {
    let (mut tabs, _) = tabs_of(&["a"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let accent = classic_theme().accent;
    let out = frame(&rig, &mut tabs);
    let shapes = flat(&out);
    assert!(
        shapes
            .iter()
            .any(|(_, s)| matches!(s, Shape::Path(p) if p.closed && p.fill == accent))
    );
    assert!(!shapes.iter().any(|(_, s)| matches!(s, Shape::Mesh(_))));

    tabs.config.gradient = egui_tabs::GradientStyle::Vertical;
    let out = frame(&rig, &mut tabs);
    let mesh = flat(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            Shape::Mesh(m) => Some(m),
            _ => None,
        })
        .expect("градиент — mesh");
    assert!(
        mesh.vertices
            .iter()
            .any(|v| v.color == egui::Color32::TRANSPARENT),
        "AA-кольцо уходит в прозрачность"
    );
}

#[test]
fn title_vertical_center_uses_font_baseline_shared_by_all_tabs() {
    let (mut tabs, _) = tabs_of(&["ag", "XX"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let ts = texts(&out);
    let y: Vec<f32> = ["ag", "XX"]
        .iter()
        .map(|n| ts.iter().find(|t| t.text == *n).unwrap().pos.y)
        .collect();
    assert!((y[0] - y[1]).abs() < 1e-3, "одна базовая линия: {y:?}");
}

#[test]
fn narrow_tab_elides_title_with_ellipsis() {
    let cfg = TabControlConfig {
        tab_max_width: 100.0,
        ..Default::default()
    };
    let (mut tabs, _) = tabs_of(&["very_long_module_name_here.dll"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text.starts_with("very_long"))
        .unwrap();
    assert!(t.elided, "не поместилось — обрезано с `…`");
}

#[test]
fn pinned_tab_draws_glyph_instead_of_title() {
    let (mut tabs, ids) = tabs_of(&["sample.exe", "b"], classic_cfg());
    tabs.set_pinned(ids[0], true);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let ts = texts(&out);
    assert!(ts.iter().any(|t| t.text == "s"));
    assert!(!ts.iter().any(|t| t.text == "sample.exe"));
}

#[test]
fn badge_is_queried_once_per_tab_per_frame() {
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut tabs = classic_tabs("t");
    tabs.add(Tb {
        name: "a".into(),
        badge: Some(Badge::label("3", egui::Color32::from_rgb(1, 2, 3))),
        badge_calls: calls.clone(),
        ..Default::default()
    });
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    calls.set(0);
    let _ = frame(&rig, &mut tabs);
    assert_eq!(calls.get(), 1);
}

#[test]
fn same_salt_in_different_parents_does_not_share_interaction() {
    let (mut t1, a) = tabs_of(&["a", "b"], classic_cfg());
    let (mut t2, b) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 200.0));
    let run = |ev: Vec<egui::Event>, t1: &mut TabControl<Tb>, t2: &mut TabControl<Tb>| {
        let mut r = (TabResponse::default(), TabResponse::default());
        let _ = rig.full(ev, egui::Modifiers::NONE, |ui| {
            ui.push_id("w1", |ui| r.0 = t1.show(ui));
            ui.push_id("w2", |ui| r.1 = t2.show(ui));
        });
        r
    };
    let (_, second) = run(Vec::new(), &mut t1, &mut t2);
    let y2 = second.strip_rect().top() + 12.0;
    let (r1, r2) = run(
        click_ev(Pos2::new(100.0, y2), egui::PointerButton::Primary),
        &mut t1,
        &mut t2,
    );
    assert_eq!(r2.activated(), Some(b[1]));
    assert_eq!(r1.activated(), None);
    assert_eq!(t1.active(), Some(a[0]));
}

/// Кадры с колесом над лентой внутри вертикального ScrollArea:
/// (смещение родителя, x первой вкладки по кадрам).
fn wheel_run(refs: &[&str]) -> (f32, Vec<Option<f32>>) {
    let (mut tabs, _) = tabs_of(refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 200.0));
    let mut offset = 0.0;
    let mut first_x = Vec::new();
    for i in 0..8 {
        let mut ev = vec![mv(Pos2::new(100.0, 12.0))];
        if i == 1 {
            ev.push(ev::wheel(Vec2::new(0.0, -80.0), egui::Modifiers::NONE));
        }
        let out = rig.full(ev, egui::Modifiers::NONE, |ui| {
            let o = egui::ScrollArea::vertical().show(ui, |ui| {
                tabs.show(ui);
                ui.add_space(2000.0);
            });
            offset = o.state.clamped_offset().y;
        });
        first_x.push(
            texts(&out)
                .into_iter()
                .find(|t| t.text == refs[0])
                .map(|t| t.pos.x),
        );
    }
    (offset, first_x)
}

#[test]
fn wheel_over_scrollable_strip_does_not_scroll_parent() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (offset, xs) = wheel_run(&refs);
    assert_eq!(offset, 0.0, "лента съела колесо");
    let x0 = xs[0].unwrap();
    assert!(
        xs.last().unwrap().is_none_or(|x| x < x0),
        "лента прокрутилась: {xs:?}"
    );
    // Лента без переполнения колесо не ест — родитель прокручивается.
    let (offset, _) = wheel_run(&["a", "b"]);
    assert!(offset > 0.0);
}

// ─── LOW ──────────────────────────────────────────────────────────────

#[test]
fn separator_is_not_drawn_under_active_tab() {
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let sep = classic_theme().separator;
    let mut seen = false;
    for (_, s) in flat(&out) {
        if let Shape::LineSegment { points, stroke } = s
            && stroke.color == sep
        {
            seen = true;
            let (l, r) = (points[0].x.min(points[1].x), points[0].x.max(points[1].x));
            assert!(
                !(l < 36.0 && r > 36.0),
                "разделитель под активной: {points:?}"
            );
        }
    }
    assert!(seen, "разделитель рисуется вне активной");
}

#[test]
fn default_status_draws_no_dot() {
    assert_eq!(TabStatus::default(), TabStatus::None);
    let (mut tabs, _) = tabs_of(&["a"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    assert!(
        !flat(&out)
            .iter()
            .any(|(_, s)| matches!(s, Shape::Circle(_)))
    );
}

#[test]
fn title_on_bright_tab_color_switches_to_dark_ink() {
    let mut tabs = classic_tabs("t");
    tabs.add(Tb {
        name: "yellow".into(),
        color: Some(egui::Color32::from_rgb(250, 230, 60)),
        ..Default::default()
    });
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "yellow")
        .unwrap();
    assert_eq!(t.color, classic_theme().text_on_light);
    tabs.theme.auto_contrast_text = false;
    let out = frame(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "yellow")
        .unwrap();
    assert_eq!(t.color, classic_theme().text);
}

#[test]
fn remove_clears_context_tab() {
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let r = click_show(
        &rig,
        &mut tabs,
        Pos2::new(100.0, 12.0),
        egui::PointerButton::Secondary,
    );
    assert_eq!(r.context_menu_requested(), Some(ids[1]));
    assert_eq!(tabs.context_tab, Some(ids[1]));
    tabs.remove(ids[1]);
    assert_eq!(tabs.context_tab, None);
}

// ─── Новые возможности ────────────────────────────────────────────────

fn kb_cfg() -> TabControlConfig {
    TabControlConfig {
        keyboard_shortcuts: true,
        ..Default::default()
    }
}

fn press_key(
    rig: &Rig,
    tabs: &mut TabControl<Tb>,
    k: egui::Key,
    m: egui::Modifiers,
) -> TabResponse {
    let mut r = TabResponse::default();
    let _ = rig.full(vec![key(k, m)], m, |ui| r = tabs.show(ui));
    r
}

#[test]
fn ctrl_tab_cycles_in_mru_order_and_commits_on_ctrl_release() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], kb_cfg());
    tabs.set_active(ids[1]);
    tabs.set_active(ids[2]); // MRU: c, b, a
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let ctrl = egui::Modifiers::CTRL;
    let r = press_key(&rig, &mut tabs, egui::Key::Tab, ctrl);
    assert_eq!(r.activated(), Some(ids[1]));
    // Ctrl ещё зажат — идём глубже.
    let r = press_key(&rig, &mut tabs, egui::Key::Tab, ctrl);
    assert_eq!(r.activated(), Some(ids[0]));
    // Отпустили — MRU зафиксирован: a, c, b.
    let _ = frame(&rig, &mut tabs);
    assert_eq!(
        tabs.mru_order().collect::<Vec<_>>(),
        vec![ids[0], ids[2], ids[1]]
    );
    let r = press_key(
        &rig,
        &mut tabs,
        egui::Key::Tab,
        ctrl | egui::Modifiers::SHIFT,
    );
    assert_eq!(r.activated(), Some(ids[1]), "Ctrl+Shift+Tab — с конца MRU");
}

#[test]
fn ctrl_page_down_follows_visual_order_with_pinned_first() {
    let (mut tabs, ids) = tabs_of(&["a", "p"], kb_cfg());
    tabs.set_pinned(ids[1], true);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let r = press_key(&rig, &mut tabs, egui::Key::PageDown, egui::Modifiers::CTRL);
    assert_eq!(
        r.activated(),
        Some(ids[1]),
        "после последней — по кругу к pinned"
    );
    let r = press_key(&rig, &mut tabs, egui::Key::PageDown, egui::Modifiers::CTRL);
    assert_eq!(r.activated(), Some(ids[0]));
}

#[test]
fn shortcuts_are_ignored_without_focus_or_opt_in() {
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    tabs.set_active(ids[1]);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let r = press_key(&rig, &mut tabs, egui::Key::Tab, egui::Modifiers::CTRL);
    assert!(r.actions().is_empty());
}

#[test]
fn ctrl_w_closes_active_respecting_defer_close() {
    let cfg = TabControlConfig {
        defer_close: true,
        ..kb_cfg()
    };
    let (mut tabs, ids) = tabs_of(&["a", "b"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let r = press_key(&rig, &mut tabs, egui::Key::W, egui::Modifiers::COMMAND);
    assert_eq!(r.actions(), &[TabAction::CloseRequested(ids[0])]);
    assert_eq!(tabs.len(), 2);
}

#[test]
fn middle_click_closes_tab() {
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let r = click_show(
        &rig,
        &mut tabs,
        Pos2::new(100.0, 12.0),
        egui::PointerButton::Middle,
    );
    assert_eq!(r.actions(), &[TabAction::Closed(ids[1])]);
}

#[test]
fn double_click_on_empty_strip_requests_add_and_on_tab_reports_it() {
    let cfg = TabControlConfig {
        add_on_double_click: true,
        ..Default::default()
    };
    let (mut tabs, ids) = tabs_of(&["a"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let dbl = |p: Pos2| {
        let mut ev = click_ev(p, egui::PointerButton::Primary);
        ev.extend(click_ev(p, egui::PointerButton::Primary));
        ev
    };
    let _ = frame(&rig, &mut tabs);
    let mut r = TabResponse::default();
    let _ = rig.full(dbl(Pos2::new(300.0, 12.0)), egui::Modifiers::NONE, |ui| {
        r = tabs.show(ui);
    });
    assert!(
        r.actions().contains(&TabAction::AddRequested),
        "{:?}",
        r.actions()
    );
    // Новый стенд: иначе первый клик пары склеится с предыдущими.
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let _ = rig.full(dbl(Pos2::new(36.0, 12.0)), egui::Modifiers::NONE, |ui| {
        r = tabs.show(ui);
    });
    assert!(
        r.actions().contains(&TabAction::DoubleClicked(ids[0])),
        "{:?}",
        r.actions()
    );
}

#[test]
fn order_api_moves_reorders_and_restores() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c", "d"], classic_cfg());
    assert!(tabs.move_tab(ids[0], 99));
    assert_eq!(
        tabs.order().collect::<Vec<_>>(),
        vec![ids[1], ids[2], ids[3], ids[0]]
    );
    // Снимок → восстановление (неизвестный id игнорируется).
    assert!(tabs.reorder_to(&[ids[0], 12345, ids[1], ids[2], ids[3]]));
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert!(!tabs.reorder_to(&ids), "тот же порядок — без изменений");
    assert!(tabs.set_pinned(ids[3], true));
    assert_eq!(tabs.is_pinned(ids[3]), Some(true));
    assert_eq!(
        tabs.visual_order().collect::<Vec<_>>(),
        vec![ids[3], ids[0], ids[1], ids[2]]
    );
}

#[test]
fn close_others_and_close_to_right_return_closed_ids() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c", "d"], classic_cfg());
    tabs.set_pinned(ids[0], true);
    tabs.set_active(ids[3]);
    assert_eq!(tabs.close_to_right(ids[1]), vec![ids[2], ids[3]]);
    assert_eq!(
        tabs.active(),
        Some(ids[1]),
        "активная закрыта — активна опорная"
    );
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], classic_cfg());
    assert_eq!(tabs.close_others(ids[1]), vec![ids[0], ids[2]]);
    assert_eq!(tabs.order().collect::<Vec<_>>(), vec![ids[1]]);
    assert_eq!(tabs.active(), Some(ids[1]));
}

#[test]
fn context_menu_opens_for_right_clicked_tab() {
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 200.0));
    let mut got = None;
    let _ = rig.full(Vec::new(), egui::Modifiers::NONE, |ui| {
        let _ = tabs.show_with_context_menu(ui, |_, info| info.id);
    });
    let p = Pos2::new(100.0, 12.0);
    let _ = rig.full(
        click_ev(p, egui::PointerButton::Secondary),
        egui::Modifiers::NONE,
        |ui| got = tabs.show_with_context_menu(ui, |_, info| info.id).1,
    );
    let _ = rig.full(Vec::new(), egui::Modifiers::NONE, |ui| {
        got = got.or(tabs.show_with_context_menu(ui, |_, info| info.id).1);
    });
    assert_eq!(got, Some(ids[1]));
}

#[test]
fn accesskit_exposes_tabs_as_selectable_with_titles() {
    let (mut tabs, _) = tabs_of(&["a.exe", "b.exe"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    rig.ctx().enable_accesskit();
    let _ = frame(&rig, &mut tabs);
    let out = frame(&rig, &mut tabs);
    let upd = out.accesskit_update().expect("AccessKit включён");
    let node = |label: &str| {
        upd.nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(_, n)| n.clone())
    };
    let a = node("a.exe").expect("вкладка a");
    assert_eq!(a.role(), egui::accesskit::Role::Tab);
    assert_eq!(a.is_selected(), Some(true));
    assert_eq!(node("b.exe").expect("вкладка b").is_selected(), Some(false));
    assert!(node("Закрыть вкладку").is_some(), "крестик подписан");
}

// ═══ Паритет с эталоном (Dear ImGui tab_control) ══════════════════════

/// Цвета заливок трапеций (Path) кадра.
fn path_fills(out: &Out) -> Vec<egui::Color32> {
    flat(out)
        .into_iter()
        .filter_map(|(_, s)| match s {
            Shape::Path(p) if p.closed => Some(p.fill),
            _ => None,
        })
        .collect()
}

fn close_lines(out: &Out) -> usize {
    let close = classic_theme().close;
    flat(out)
        .into_iter()
        .filter(|(_, s)| {
            matches!(s, Shape::LineSegment { stroke, .. } if is_close_color(stroke.color, close))
        })
        .count()
}

fn hover_frames(rig: &Rig, tabs: &mut TabControl<Tb>, p: Pos2, n: usize) -> (Out, TabResponse) {
    let mut last = None;
    let mut r = TabResponse::default();
    for _ in 0..n {
        last = Some(rig.full(vec![mv(p)], egui::Modifiers::NONE, |ui| {
            r = tabs.show(ui);
        }));
    }
    (last.unwrap(), r)
}

#[test]
fn hover_background_animates_over_several_frames() {
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let before = path_fills(&frame(&rig, &mut tabs));
    let (first, _) = hover_frames(&rig, &mut tabs, Pos2::new(100.0, 12.0), 2);
    let (settled, _) = hover_frames(&rig, &mut tabs, Pos2::new(100.0, 12.0), 20);
    let (f0, f1, f2) = (path_fills(&first), path_fills(&settled), before);
    assert_ne!(f1, f2, "hover осветляет");
    assert_ne!(f0, f1, "осветление плавное, не скачком");
}

#[test]
fn close_cross_hidden_on_inactive_until_hovered() {
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let idle = settle(&rig, &mut tabs);
    assert_eq!(close_lines(&idle), 2, "крестик только у активной");
    let (hovered, _) = hover_frames(&rig, &mut tabs, Pos2::new(100.0, 12.0), 20);
    assert_eq!(close_lines(&hovered), 4, "и у наведённой");
    tabs.config.close_on_hover_only = false;
    let (always, _) = hover_frames(&rig, &mut tabs, Pos2::new(300.0, 60.0), 20);
    assert_eq!(close_lines(&always), 4, "режим «всегда»");
}

fn dirty_circles(out: &Out) -> usize {
    let dirty = classic_theme().dot_dirty;
    flat(out)
        .into_iter()
        .filter(|(_, s)| matches!(s, Shape::Circle(c) if c.fill == dirty))
        .count()
}

#[test]
fn dirty_draws_single_dot_that_turns_into_cross_on_hover() {
    let mut tabs = classic_tabs("t");
    tabs.add(tb("a"));
    tabs.add(Tb {
        name: "b".into(),
        status: TabStatus::Dirty,
        ..Default::default()
    });
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let idle = settle(&rig, &mut tabs);
    assert_eq!(dirty_circles(&idle), 1, "одна точка — в слоте крестика");
    let (hovered, _) = hover_frames(&rig, &mut tabs, Pos2::new(100.0, 12.0), 20);
    assert_eq!(dirty_circles(&hovered), 0, "при наведении — крестик");
    assert_eq!(close_lines(&hovered), 4);

    // Незакрываемая Dirty — точка в слоте статуса.
    tabs.config.closable = false;
    let out = settle(&rig, &mut tabs);
    assert_eq!(dirty_circles(&out), 1);
}

#[test]
fn warning_dot_pulses() {
    let mut tabs = classic_tabs("t");
    tabs.add(Tb {
        name: "w".into(),
        status: TabStatus::Warning,
        ..Default::default()
    });
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let dot = |out: &Out| {
        flat(out).into_iter().find_map(|(_, s)| match s {
            Shape::Circle(c) => Some(c.fill),
            _ => None,
        })
    };
    let c0 = dot(&frame(&rig, &mut tabs)).unwrap();
    for _ in 0..10 {
        let _ = frame(&rig, &mut tabs);
    }
    let c1 = dot(&frame(&rig, &mut tabs)).unwrap();
    assert_ne!(c0, c1, "альфа меняется со временем");
    tabs.config.pulse_status = false;
    let c2 = dot(&frame(&rig, &mut tabs)).unwrap();
    assert_eq!(c2, classic_theme().dot_warning);
}

#[test]
fn dragged_tab_follows_cursor_and_neighbour_slides() {
    let (mut tabs, _) = tabs_of(&["a", "b", "c"], classic_cfg());
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let x_of = |out: &Out, n: &str| texts(out).into_iter().find(|t| t.text == n).unwrap().pos.x;
    let base = frame(&rig, &mut tabs);
    let (a0, b0) = (x_of(&base, "a"), x_of(&base, "b"));
    let from = Pos2::new(30.0, 12.0);
    let _ = rig.full(
        vec![mv(from), btn(from, egui::PointerButton::Primary, true)],
        egui::Modifiers::NONE,
        |ui| {
            tabs.show(ui);
        },
    );
    let to = Pos2::new(110.0, 12.0);
    let mut out = None;
    for _ in 0..20 {
        out = Some(rig.full(vec![mv(to)], egui::Modifiers::NONE, |ui| {
            tabs.show(ui);
        }));
    }
    let out = out.unwrap();
    assert!(
        (x_of(&out, "a") - (a0 + 80.0)).abs() < 1.0,
        "a едет за курсором"
    );
    assert!(x_of(&out, "b") < b0 - 10.0, "b расступается влево");
    // Порядок меняется только при отпускании.
    assert_eq!(tabs.order().count(), 3);
}

#[test]
fn scroll_to_is_smooth_over_frames() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    // Номер самой левой видимой вкладки.
    let first = |out: &Out| {
        texts(out)
            .into_iter()
            .filter(|t| t.text.starts_with("tab_"))
            .min_by(|a, b| a.pos.x.total_cmp(&b.pos.x))
            .map(|t| t.text[4..].parse::<u32>().unwrap())
            .unwrap()
    };
    assert_eq!(first(&frame(&rig, &mut tabs)), 0);
    tabs.scroll_to(ids[9]);
    let mid = first(&frame(&rig, &mut tabs));
    let end = first(&settle(&rig, &mut tabs));
    assert!(0 < mid && mid < end, "плавно: {mid} → {end}");
}

#[test]
fn holding_scroll_button_scrolls_strip() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let cfg = TabControlConfig {
        scroll_buttons: true,
        ..Default::default()
    };
    let (mut tabs, _) = tabs_of(&refs, cfg);
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    let x0 = |out: &Out| {
        texts(out)
            .into_iter()
            .find(|t| t.text == "tab_00")
            .map(|t| t.pos.x)
    };
    let start = x0(&frame(&rig, &mut tabs)).unwrap();
    let chevrons: Vec<_> = texts(&frame(&rig, &mut tabs))
        .into_iter()
        .filter(|t| t.text == "›")
        .collect();
    let p = chevrons[0].pos + chevrons[0].size * 0.5;
    let _ = rig.full(
        vec![mv(p), btn(p, egui::PointerButton::Primary, true)],
        egui::Modifiers::NONE,
        |ui| {
            tabs.show(ui);
        },
    );
    let mut out = None;
    for _ in 0..20 {
        out = Some(rig.full(vec![mv(p)], egui::Modifiers::NONE, |ui| {
            tabs.show(ui);
        }));
    }
    assert!(x0(&out.unwrap()).is_none_or(|x| x < start - 20.0));
}

#[test]
fn new_tab_grows_in_after_first_show() {
    let (mut tabs, _) = tabs_of(&["a"], classic_cfg());
    let rig = warm_rig(Vec2::new(600.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    tabs.add(tb("new_tab"));
    let clip_w = |out: &Out| {
        texts(out)
            .into_iter()
            .find(|t| t.text == "new_tab")
            .map_or(0.0, |t| t.clip.width())
    };
    let w1 = clip_w(&frame(&rig, &mut tabs));
    let w2 = clip_w(&frame(&rig, &mut tabs));
    let wn = clip_w(&settle(&rig, &mut tabs));
    assert!(w1 < wn && w2 < wn, "{w1} {w2} {wn}");
}

#[test]
fn animate_close_emits_closed_after_animation() {
    let cfg = TabControlConfig {
        animate_close: true,
        ..Default::default()
    };
    let (mut tabs, ids) = tabs_of(&["a", "b"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let r = click_show(
        &rig,
        &mut tabs,
        first_tab_close_center(),
        egui::PointerButton::Primary,
    );
    assert!(r.actions().is_empty(), "событие — после анимации");
    assert_eq!(tabs.len(), 2);
    let mut closed = false;
    for _ in 0..30 {
        let mut r = TabResponse::default();
        let _ = rig.full(Vec::new(), egui::Modifiers::NONE, |ui| r = tabs.show(ui));
        closed |= r.actions().contains(&TabAction::Closed(ids[0]));
    }
    assert!(closed);
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.active(), Some(ids[1]));
}

#[test]
fn pinned_group_has_separator_and_move_tab_keeps_prefix() {
    let (mut tabs, ids) = tabs_of(&["p", "a", "b"], classic_cfg());
    tabs.set_pinned(ids[0], true);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let out = frame(&rig, &mut tabs);
    let vertical = flat(&out).into_iter().any(|(_, s)| {
        matches!(s, Shape::LineSegment { points, .. }
            if (points[0].x - points[1].x).abs() < 1e-3 && (points[0].y - points[1].y).abs() > 5.0)
    });
    assert!(vertical, "разделитель групп");
    assert!(
        !tabs.move_tab(ids[1], 0),
        "обычная не встаёт перед прикреплённой"
    );
    assert!(tabs.move_tab(ids[2], 1));
    assert_eq!(
        tabs.order().collect::<Vec<_>>(),
        vec![ids[0], ids[2], ids[1]]
    );
}

#[test]
fn clear_removes_everything() {
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    tabs.clear();
    assert!(tabs.is_empty());
    assert_eq!(tabs.active(), None);
    assert_eq!(tabs.mru_order().count(), 0);
}

#[test]
fn activation_reports_deactivated_tab() {
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let r = click_show(
        &rig,
        &mut tabs,
        Pos2::new(100.0, 12.0),
        egui::PointerButton::Primary,
    );
    assert_eq!(r.activated(), Some(ids[1]));
    assert_eq!(r.deactivated(), Some(ids[0]));
}

#[test]
fn ctrl_digits_and_ctrl_t_shortcuts() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], kb_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let r = press_key(&rig, &mut tabs, egui::Key::Num2, egui::Modifiers::COMMAND);
    assert_eq!(r.activated(), Some(ids[1]));
    let r = press_key(&rig, &mut tabs, egui::Key::Num9, egui::Modifiers::COMMAND);
    assert_eq!(r.activated(), Some(ids[2]), "Ctrl+9 — последняя");
    let r = press_key(&rig, &mut tabs, egui::Key::T, egui::Modifiers::COMMAND);
    assert!(r.actions().contains(&TabAction::AddRequested));
}

#[test]
fn add_button_has_tooltip() {
    let cfg = TabControlConfig {
        show_add_button: true,
        ..Default::default()
    };
    let (mut tabs, _) = tabs_of(&["a"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 200.0));
    let _ = hover_frames(&rig, &mut tabs, Pos2::new(386.0, 12.0), 1);
    // Курсор неподвижен (без событий движения) дольше задержки подсказки.
    let mut out = frame(&rig, &mut tabs);
    for _ in 0..60 {
        out = frame(&rig, &mut tabs);
    }
    let all: Vec<String> = texts(&out).into_iter().map(|t| t.text).collect();
    assert!(all.iter().any(|t| t == "Новая вкладка"), "{all:?}");
}

#[test]
fn long_hover_activates_tab_when_enabled() {
    let cfg = TabControlConfig {
        hover_activate_secs: Some(0.1),
        ..Default::default()
    };
    let (mut tabs, ids) = tabs_of(&["a", "b"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let mut activated = None;
    for _ in 0..20 {
        let (_, r) = hover_frames(&rig, &mut tabs, Pos2::new(100.0, 12.0), 1);
        activated = activated.or(r.activated());
    }
    assert_eq!(activated, Some(ids[1]));
}

#[test]
fn empty_control_draws_placeholder_in_body() {
    let mut tabs: TabControl<Tb> = classic_tabs("t");
    let rig = warm_rig(Vec2::new(400.0, 200.0));
    let out = rig.full(Vec::new(), egui::Modifiers::NONE, |ui| {
        tabs.show_with_content(ui, |_, _, _, _| {});
    });
    assert!(texts(&out).iter().any(|t| t.text == "Нет вкладок"));
}

// ═══ Debug и сегментированный стиль ═══════════════════════════════════

#[test]
fn debug_lists_tabs_without_requiring_item_debug() {
    // `Tb` не реализует `Debug` — сводка всё равно печатается.
    let (mut tabs, ids) = tabs_of(&["alpha", "beta"], classic_cfg());
    tabs.set_active(ids[1]);
    let s = format!("{tabs:?}");
    assert!(s.starts_with("TabControl"), "{s}");
    assert!(s.contains("\"alpha\"") && s.contains("\"beta\""), "{s}");
    assert!(s.contains(&format!("active: Some({})", ids[1])), "{s}");
    assert!(s.contains("Trapezoid"), "{s}");
}

fn seg_tabs(names: &[&str]) -> (TabControl<Tb>, Vec<u64>) {
    tabs_of(names, TabControlConfig::segmented())
}

#[test]
fn segmented_preset_turns_off_closing_and_decorations() {
    let c = TabControlConfig::segmented();
    assert_eq!(c.style, TabStyle::Segmented);
    assert!(!c.closable && !c.drag_reorder && !c.show_add_button && !c.middle_click_close);
    assert!(c.accent_line == egui_tabs::AccentLine::None && !c.animate_open);
    assert_eq!(classic_cfg().style, TabStyle::Trapezoid);
}

#[test]
fn segmented_draws_flat_adjacent_equal_height_segments_without_close() {
    // `closable` включён явно — в сегментах крестиков всё равно нет.
    let cfg = TabControlConfig {
        closable: true,
        close_on_hover_only: false,
        ..TabControlConfig::segmented()
    };
    let (mut tabs, _) = tabs_of(&["Timeline", "Flame", "Stats"], cfg);
    let theme = classic_theme();
    let rig = warm_rig(Vec2::new(500.0, 60.0));
    let _ = frame(&rig, &mut tabs);
    let (out, _) = hover_frames(&rig, &mut tabs, Pos2::new(400.0, 50.0), 2);
    assert_eq!(close_lines(&out), 0, "крестиков нет");
    assert!(path_fills(&out).is_empty(), "ни одной трапеции");
    let mut segs: Vec<Rect> = out
        .rects()
        .into_iter()
        .filter(|r| r.fill == theme.accent || r.fill == theme.segment_bg)
        .map(|r| r.rect)
        .collect();
    segs.sort_by(|a, b| a.left().total_cmp(&b.left()));
    assert_eq!(segs.len(), 3, "{segs:?}");
    assert_eq!(
        out.rects_with_fill(theme.accent).len(),
        1,
        "активный — акцент"
    );
    for w in segs.windows(2) {
        assert!((w[0].right() - w[1].left()).abs() < 0.01, "встык: {w:?}");
        assert_eq!(w[0].height(), w[1].height(), "одна высота");
    }
    assert_eq!(segs[0].height(), 22.0);
    // Рамка группы — контур цвета `segment_border` вокруг всех сегментов.
    let frame_rect = out
        .rects()
        .into_iter()
        .find(|r| r.stroke.color == theme.segment_border && r.fill == egui::Color32::TRANSPARENT)
        .expect("рамка группы");
    assert!((frame_rect.rect.left() - segs[0].left()).abs() < 0.01);
    assert!((frame_rect.rect.right() - segs[2].right()).abs() < 0.01);
}

#[test]
fn segmented_centers_content_in_wide_segment() {
    let cfg = TabControlConfig {
        tab_min_width: 160.0,
        ..TabControlConfig::segmented()
    };
    let (mut tabs, _) = tabs_of(&["ab", "cd"], cfg);
    let rig = warm_rig(Vec2::new(500.0, 60.0));
    let out = settle(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "cd")
        .expect("заголовок");
    let cx = t.pos.x + t.size.x * 0.5;
    assert!(
        (cx - 240.0).abs() < 1.0,
        "центр второго сегмента 160..320: {cx}"
    );
}

#[test]
fn focused_strip_switches_with_arrows_home_and_end() {
    let (mut tabs, ids) = seg_tabs(&["a", "b", "c"]);
    let rig = warm_rig(Vec2::new(400.0, 60.0));
    let none = egui::Modifiers::NONE;
    // Без фокуса стрелки не трогаем — они нужны другим виджетам.
    let r = press_key(&rig, &mut tabs, egui::Key::ArrowRight, none);
    assert!(r.actions().is_empty() && !r.has_focus());
    tabs.request_focus();
    let _ = frame(&rig, &mut tabs);
    let r = frame_resp(&rig, &mut tabs);
    assert!(r.has_focus(), "request_focus дал фокус");
    let r = press_key(&rig, &mut tabs, egui::Key::ArrowRight, none);
    assert_eq!(r.activated(), Some(ids[1]));
    assert!(r.has_focus(), "стрелка не увела фокус с ленты");
    let r = press_key(&rig, &mut tabs, egui::Key::End, none);
    assert_eq!(r.activated(), Some(ids[2]));
    let r = press_key(&rig, &mut tabs, egui::Key::ArrowRight, none);
    assert_eq!(r.activated(), Some(ids[0]), "по кругу");
    let r = press_key(&rig, &mut tabs, egui::Key::ArrowLeft, none);
    assert_eq!(r.activated(), Some(ids[2]));
    let r = press_key(&rig, &mut tabs, egui::Key::Home, none);
    assert_eq!(r.activated(), Some(ids[0]));
    // Кольцо фокуса вокруг активного сегмента.
    let out = frame(&rig, &mut tabs);
    let ring = classic_theme().focus_ring;
    assert!(
        out.rects().iter().any(|r| r.stroke.color == ring),
        "кольцо фокуса"
    );
}

fn frame_resp(rig: &Rig, tabs: &mut TabControl<Tb>) -> TabResponse {
    let mut r = TabResponse::default();
    let _ = rig.full(Vec::new(), egui::Modifiers::NONE, |ui| r = tabs.show(ui));
    r
}

#[test]
fn segmented_click_activates_and_accesskit_marks_selected_tab() {
    let (mut tabs, ids) = seg_tabs(&["one", "two"]);
    let rig = warm_rig(Vec2::new(400.0, 60.0));
    rig.ctx().enable_accesskit();
    let _ = frame(&rig, &mut tabs);
    let r = click_show(
        &rig,
        &mut tabs,
        Pos2::new(90.0, 11.0),
        egui::PointerButton::Primary,
    );
    assert_eq!(r.activated(), Some(ids[1]));
    let out = frame(&rig, &mut tabs);
    let upd = out.accesskit_update().expect("AccessKit включён");
    let node = |label: &str| {
        upd.nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(_, n)| n.clone())
            .expect(label)
    };
    assert_eq!(node("two").role(), egui::accesskit::Role::Tab);
    assert_eq!(node("two").is_selected(), Some(true));
    assert_eq!(node("one").is_selected(), Some(false));
    assert!(
        upd.nodes
            .iter()
            .any(|(_, n)| n.role() == egui::accesskit::Role::TabList)
    );
}

#[test]
fn strip_id_tracks_keyboard_focus_of_the_strip() {
    let (mut tabs, _) = seg_tabs(&["a", "b"]);
    assert_eq!(tabs.strip_id(), None, "до первого показа id неизвестен");
    let rig = warm_rig(Vec2::new(400.0, 60.0));
    let _ = frame(&rig, &mut tabs);
    let id = tabs.strip_id().expect("id после показа");
    assert!(!rig.ctx().memory(|m| m.has_focus(id)));
    tabs.request_focus();
    let _ = frame(&rig, &mut tabs);
    let _ = frame(&rig, &mut tabs);
    assert!(
        rig.ctx().memory(|m| m.has_focus(id)),
        "id совпадает с фокусом"
    );
}

/// Лента с прежним («классическим») видом: конфиг и тема. Геометрия и
/// цвета, на которые опираются тесты выше, — именно классические.
fn classic_tabs<T: TabItem>(salt: &str) -> TabControl<T> {
    let mut t = TabControl::with_config(salt, classic_cfg());
    t.theme = classic_theme();
    t
}

// ─── Ctrl+цифра с точными модификаторами, запросы закрытия, владелец меню ──

/// Показать ленту с одним нажатием; вернуть ответ и «осталось ли нажатие
/// непотреблённым» (чтобы слот закладок соседнего виджета его увидел).
fn press_key_left(
    rig: &Rig,
    tabs: &mut TabControl<Tb>,
    k: egui::Key,
    m: egui::Modifiers,
) -> (TabResponse, bool) {
    let mut r = TabResponse::default();
    let mut left = false;
    let _ = rig.full(vec![key(k, m)], m, |ui| {
        r = tabs.show(ui);
        left = ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { key, pressed: true, .. } if *key == k))
        });
    });
    (r, left)
}

#[test]
fn ctrl_digit_exact_is_consumed() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], kb_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let (r, left) = press_key_left(&rig, &mut tabs, egui::Key::Num2, egui::Modifiers::COMMAND);
    assert_eq!(r.activated(), Some(ids[1]));
    assert!(!left, "Ctrl+цифра съедена лентой");
}

#[test]
fn ctrl_alt_and_ctrl_shift_digits_are_not_consumed() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], kb_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    for extra in [egui::Modifiers::ALT, egui::Modifiers::SHIFT] {
        let m = egui::Modifiers::COMMAND | extra;
        let (r, left) = press_key_left(&rig, &mut tabs, egui::Key::Num2, m);
        assert_eq!(r.activated(), None, "{m:?}: вкладка не переключается");
        assert!(left, "{m:?}: нажатие остаётся для слота закладок");
        assert_eq!(tabs.active(), Some(ids[0]));
    }
    // Ctrl+W/T тоже только точные.
    let m = egui::Modifiers::COMMAND | egui::Modifiers::ALT;
    let (r, left) = press_key_left(&rig, &mut tabs, egui::Key::T, m);
    assert!(!r.actions().contains(&TabAction::AddRequested));
    assert!(left);
    let (r, left) = press_key_left(&rig, &mut tabs, egui::Key::W, m);
    assert!(r.actions().is_empty());
    assert!(left);
}

#[test]
fn digit_shortcuts_false_disables_only_digits() {
    let cfg = TabControlConfig {
        digit_shortcuts: false,
        ..kb_cfg()
    };
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], cfg);
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    let _ = frame(&rig, &mut tabs);
    let (r, left) = press_key_left(&rig, &mut tabs, egui::Key::Num2, egui::Modifiers::COMMAND);
    assert_eq!(r.activated(), None);
    assert!(left, "цифры не съедаются вовсе");
    let r = press_key(&rig, &mut tabs, egui::Key::T, egui::Modifiers::COMMAND);
    assert!(r.actions().contains(&TabAction::AddRequested));
    let r = press_key(&rig, &mut tabs, egui::Key::PageDown, egui::Modifiers::CTRL);
    assert_eq!(r.activated(), Some(ids[1]));
}

#[test]
fn digit_shortcuts_default_true_in_all_presets() {
    assert!(TabControlConfig::default().digit_shortcuts);
    assert!(TabControlConfig::default().digit_shortcuts);
    assert!(TabControlConfig::compact().digit_shortcuts);
    assert!(TabControlConfig::segmented().digit_shortcuts);
}

#[test]
fn context_menu_and_owner_false_suppresses_shortcuts() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], kb_cfg());
    let rig = warm_rig(Vec2::new(400.0, 200.0));
    let m = egui::Modifiers::COMMAND;
    let mut r = TabResponse::default();
    let _ = rig.full(vec![key(egui::Key::Num2, m)], m, |ui| {
        r = tabs
            .show_with_context_menu_and_owner(ui, false, |_, info| info.id)
            .0;
    });
    assert_eq!(r.activated(), None, "владелец false — клавиши не работают");
    let _ = rig.full(vec![key(egui::Key::Num2, m)], m, |ui| {
        r = tabs.show_with_context_menu(ui, |_, info| info.id).0;
    });
    assert_eq!(r.activated(), Some(ids[1]), "по умолчанию владелец true");
}

#[test]
fn others_and_to_right_closable_match_close_methods() {
    let build = || {
        let (mut tabs, ids) = tabs_of(&["a", "b", "c", "d", "e"], classic_cfg());
        tabs.set_pinned(ids[0], true);
        tabs.set_pinned(ids[3], true);
        (tabs, ids)
    };
    let (tabs, ids) = build();
    let right = tabs.to_right_closable(ids[1]);
    let others = tabs.others_closable(ids[1]);
    assert!(right.iter().all(|&v| tabs.is_pinned(v) == Some(false)));
    assert!(others.iter().all(|&v| tabs.is_pinned(v) == Some(false)));
    assert!(!others.contains(&ids[1]), "опорная не входит");
    assert!(tabs.others_closable(9999).is_empty());
    assert_eq!(tabs.order().count(), 5, "запрос ничего не удаляет");
    let (mut t1, ids1) = build();
    assert_eq!(t1.close_to_right(ids1[1]), right);
    let (mut t2, ids2) = build();
    assert_eq!(t2.close_others(ids2[1]), others);
}

/// Визуальный порядок: a(пин) d(пин) b c(заперта) e.
fn menu_info_tabs() -> (TabControl<Tb>, Vec<u64>) {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c", "d", "e"], classic_cfg());
    tabs.set_pinned(ids[0], true);
    tabs.set_pinned(ids[3], true);
    let c = tabs.get_mut(ids[2]).expect("вкладка c");
    c.locked = true;
    (tabs, ids)
}

#[test]
fn menu_info_counts_match_vec_queries_for_first_middle_last() {
    let (tabs, ids) = menu_info_tabs();
    // (вкладка, позиция, сама закрываема, другие, справа)
    let expect = [
        (ids[0], 0, false, 2, 2),
        (ids[1], 2, true, 1, 1),
        (ids[2], 3, false, 2, 1),
        (ids[3], 1, false, 2, 2),
        (ids[4], 4, true, 1, 0),
    ];
    for (id, index, closable, others, right) in expect {
        let info = tabs.menu_info(id).expect("вкладка есть");
        assert_eq!(info.id, id);
        assert_eq!(info.index, index, "позиция {id}");
        assert_eq!(info.closable, closable, "сама {id}");
        assert_eq!(info.others_closable, others, "другие {id}");
        assert_eq!(info.to_right_closable, right, "справа {id}");
        assert_eq!(info.others_closable, tabs.others_closable(id).len());
        assert_eq!(info.to_right_closable, tabs.to_right_closable(id).len());
    }
    assert!(tabs.menu_info(9999).is_none());
}

#[test]
fn menu_info_is_zero_when_closing_is_disabled() {
    let (mut tabs, ids) = menu_info_tabs();
    tabs.config.closable = false;
    let info = tabs.menu_info(ids[1]).unwrap();
    assert!(!info.closable);
    assert_eq!((info.others_closable, info.to_right_closable), (0, 0));
}

#[test]
fn context_menu_closure_receives_the_snapshot() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 200.0));
    let calls = std::cell::Cell::new(0);
    let got = std::cell::Cell::new(None);
    let show = |rig: &Rig, events: Vec<egui::Event>, tabs: &mut TabControl<Tb>| {
        let _ = rig.full(events, egui::Modifiers::NONE, |ui| {
            let r = tabs.show_with_context_menu(ui, |_, info| {
                calls.set(calls.get() + 1);
                info
            });
            got.set(got.get().or(r.1));
        });
    };
    show(&rig, Vec::new(), &mut tabs);
    assert_eq!(calls.get(), 0, "меню закрыто — замыкание не зовётся");
    show(
        &rig,
        click_ev(Pos2::new(100.0, 12.0), egui::PointerButton::Secondary),
        &mut tabs,
    );
    show(&rig, Vec::new(), &mut tabs);
    let info = got.get().expect("меню открылось");
    assert!(calls.get() > 0);
    assert!(ids.contains(&info.id));
    assert_eq!(Some(info), tabs.menu_info(info.id));
    assert_eq!(info.others_closable, 2);
}

#[test]
fn closable_queries_respect_item_is_closable() {
    let (mut tabs, ids) = tabs_of(&["a", "b", "c"], classic_cfg());
    tabs.config.closable = false;
    assert!(tabs.others_closable(ids[0]).is_empty());
    assert!(tabs.to_right_closable(ids[0]).is_empty());
}

#[test]
fn overflow_dropdown_scrolls_when_there_are_many_tabs() {
    let names: Vec<String> = (0..80).map(|i| format!("tab_{i:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 300.0));
    let _ = frame(&rig, &mut tabs);
    let _ = click_show(
        &rig,
        &mut tabs,
        Pos2::new(286.0, 12.0),
        egui::PointerButton::Primary,
    );
    let _ = frame(&rig, &mut tabs);
    let out = frame(&rig, &mut tabs);
    let last = |out: &Out| texts(out).into_iter().find(|t| t.text == "tab_79");
    assert!(
        last(&out).is_none(),
        "дальний пункт не рисуется за низом списка (список ограничен окном)"
    );
    // Колесо над списком листает его, дальний пункт въезжает в видимую часть.
    let over = Pos2::new(200.0, 120.0);
    let _ = rig.full(vec![mv(over)], egui::Modifiers::NONE, |ui| {
        tabs.show(ui);
    });
    for _ in 0..40 {
        let _ = rig.full(
            vec![ev::wheel(Vec2::new(0.0, -80.0), egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
            |ui| {
                tabs.show(ui);
            },
        );
    }
    let out = frame(&rig, &mut tabs);
    let after = last(&out).expect("после прокрутки дальний пункт нарисован");
    assert!(
        after.pos.y + after.size.y <= after.clip.max.y + 1.0,
        "после прокрутки пункт виден: pos {:?}, clip {:?}",
        after.pos,
        after.clip
    );
    assert!(
        egui::Popup::is_any_open(rig.ctx()),
        "список открыт, ids {}",
        ids.len()
    );
}

/// Запрос «нажать» от экранного диктора к узлу `node`.
fn ak_click(node: egui::accesskit::NodeId) -> egui::Event {
    egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Click,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: node,
        data: None,
    })
}

#[test]
fn accesskit_click_activates_and_closes_tabs() {
    let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 80.0));
    rig.ctx().enable_accesskit();
    let _ = frame(&rig, &mut tabs);
    let find = |out: &Out, label: &str| {
        let upd = out.accesskit_update().expect("AccessKit включён");
        upd.nodes
            .iter()
            .find(|(_, n)| {
                n.label() == Some(label) && n.supports_action(egui::accesskit::Action::Click)
            })
            .map(|(id, _)| *id)
            .expect("узел с действием Click")
    };
    let out = frame(&rig, &mut tabs);
    let b = find(&out, "b");
    let mut r = TabResponse::default();
    let _ = rig.full(vec![ak_click(b)], egui::Modifiers::NONE, |ui| {
        r = tabs.show(ui);
    });
    assert_eq!(r.activated(), Some(ids[1]));
    let out = frame(&rig, &mut tabs);
    let close = find(&out, "Закрыть вкладку");
    let _ = rig.full(vec![ak_click(close)], egui::Modifiers::NONE, |ui| {
        r = tabs.show(ui);
    });
    assert_eq!(r.closed().count(), 1);
}

#[test]
fn shift_f10_opens_the_menu_at_the_active_tab_only_in_focus() {
    for (k, m) in [
        (egui::Key::F10, egui::Modifiers::SHIFT),
        (egui::Key::Menu, egui::Modifiers::NONE),
    ] {
        let (mut tabs, ids) = tabs_of(&["a", "b"], classic_cfg());
        let rig = warm_rig(Vec2::new(400.0, 300.0));
        let menu = std::cell::Cell::new((None, Rect::NOTHING));
        let mut r = TabResponse::default();
        let mut step = |tabs: &mut TabControl<Tb>, events: Vec<egui::Event>, m| {
            menu.set((None, Rect::NOTHING));
            let _ = rig.full(events, m, |ui| {
                r = tabs
                    .show_with_context_menu(ui, |ui, info| {
                        ui.label("item");
                        menu.set((Some(info.id), ui.min_rect()));
                    })
                    .0;
            });
            r
        };
        step(&mut tabs, Vec::new(), egui::Modifiers::NONE);
        let r = step(&mut tabs, vec![key(k, m)], m);
        assert_eq!(r.context_menu_requested(), None, "лента не в фокусе");
        tabs.set_active(ids[1]);
        tabs.request_focus();
        step(&mut tabs, Vec::new(), egui::Modifiers::NONE);
        let r = step(&mut tabs, vec![key(k, m)], m);
        assert_eq!(r.context_menu_requested(), Some(ids[1]));
        let anchor = r.context_menu_anchor().expect("якорь у вкладки");
        for _ in 0..3 {
            step(&mut tabs, Vec::new(), egui::Modifiers::NONE);
        }
        let (id, rect) = menu.get();
        assert_eq!(id, Some(ids[1]), "меню остаётся открытым");
        assert!(rect.top() >= anchor.bottom() - 1.0, "{rect:?} {anchor:?}");
        assert!((rect.left() - anchor.left()).abs() < 20.0);
    }
}

#[test]
fn scroll_buttons_have_accessible_names() {
    let names: Vec<String> = (0..12).map(|i| format!("tab number {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut cfg = classic_cfg();
    cfg.scroll_buttons = true;
    cfg.scroll_right_label = "Next tabs".to_owned();
    let (mut tabs, _) = tabs_of(&names, cfg);
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    rig.ctx().enable_accesskit();
    let _ = frame(&rig, &mut tabs);
    let out = frame(&rig, &mut tabs);
    let upd = out.accesskit_update().expect("AccessKit включён");
    for label in ["Прокрутить влево", "Next tabs"] {
        assert!(
            upd.nodes.iter().any(|(_, n)| n.label() == Some(label)
                && n.role() == egui::accesskit::Role::Button),
            "{label}"
        );
    }
}

#[test]
fn keyboard_menu_takes_focus_and_escape_returns_it_to_the_strip() {
    let none = egui::Modifiers::NONE;
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 300.0));
    let clicked = std::cell::Cell::new(0);
    // (id второго, id третьего пункта), пока меню нарисовано.
    let items = std::cell::Cell::new(None);
    let step = |tabs: &mut TabControl<Tb>, events: Vec<egui::Event>, m| {
        items.set(None);
        let _ = rig.full(events, m, |ui| {
            let _ = tabs.show_with_context_menu(ui, |ui, _| {
                ui.label("title");
                ui.add_enabled(false, egui::Button::new("off"));
                let b = ui.button("one");
                let c = ui.button("two");
                if c.clicked() {
                    clicked.set(clicked.get() + 1);
                }
                items.set(Some((b.id, c.id)));
            });
            // Соседи под меню: фокус не должен уйти к ним.
            ui.add_space(20.0);
            let _ = ui.button("neighbour");
        });
        rig.ctx().memory(|m| m.focused())
    };
    step(&mut tabs, vec![], none);
    let strip = tabs.strip_id().expect("лента показана");
    let shift = egui::Modifiers::SHIFT;
    let open = |tabs: &mut TabControl<Tb>| {
        tabs.request_focus();
        step(tabs, vec![], none);
        step(tabs, vec![key(egui::Key::F10, shift)], shift);
        step(tabs, vec![], none);
        step(tabs, vec![], none);
        step(tabs, vec![], none)
    };
    let focused = open(&mut tabs);
    let (one, two) = items.get().expect("меню открыто");
    assert_eq!(focused, Some(one), "первый включённый пункт");
    for (k, want) in [
        (egui::Key::ArrowDown, two),
        (egui::Key::ArrowDown, one),
        (egui::Key::ArrowUp, two),
        (egui::Key::ArrowLeft, two),
    ] {
        step(&mut tabs, vec![key(k, none)], none);
        assert_eq!(step(&mut tabs, vec![], none), Some(want), "{k:?}");
    }
    step(&mut tabs, vec![key(egui::Key::Escape, none)], none);
    assert_eq!(step(&mut tabs, vec![], none), Some(strip));
    assert!(items.get().is_none(), "меню закрыто");
    // Повторное открытие и выбор с клавиатуры.
    assert_eq!(open(&mut tabs), Some(one));
    step(&mut tabs, vec![key(egui::Key::ArrowDown, none)], none);
    step(&mut tabs, vec![], none);
    step(&mut tabs, vec![key(egui::Key::Enter, none)], none);
    assert_eq!(clicked.get(), 1);
}

#[test]
fn mouse_menu_does_not_touch_focus() {
    let none = egui::Modifiers::NONE;
    let (mut tabs, _) = tabs_of(&["a", "b"], classic_cfg());
    let rig = warm_rig(Vec2::new(400.0, 300.0));
    let open = std::cell::Cell::new(false);
    let step = |tabs: &mut TabControl<Tb>, events: Vec<egui::Event>| {
        open.set(false);
        let _ = rig.full(events, none, |ui| {
            let _ = tabs.show_with_context_menu(ui, |ui, _| {
                open.set(true);
                let _ = ui.button("one");
            });
        });
        rig.ctx().memory(|m| m.focused())
    };
    step(&mut tabs, vec![]);
    let at = Pos2::new(100.0, 12.0);
    step(&mut tabs, click_ev(at, egui::PointerButton::Secondary));
    for _ in 0..3 {
        assert_eq!(step(&mut tabs, vec![]), None);
    }
    assert!(open.get());
    step(&mut tabs, vec![key(egui::Key::Escape, none)]);
    assert_eq!(step(&mut tabs, vec![]), None, "Esc не отдаёт фокус ленте");
    assert!(!open.get());
}

#[test]
fn a_new_active_tab_scrolls_into_view_while_it_opens() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let cfg = TabControlConfig {
        animate_open: true,
        ..classic_cfg()
    };
    let (mut tabs, _) = tabs_of(&refs, cfg);
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    settle(&rig, &mut tabs);
    let id = tabs.add(tb("fresh"));
    tabs.set_active(id);
    let out = settle(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "fresh")
        .expect("новая вкладка на экране");
    assert!(t.pos.x + t.size.x <= 276.0, "{}", t.pos.x);
}

#[test]
fn a_tab_held_at_the_edge_stays_under_the_cursor_while_the_strip_scrolls() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 80.0));
    settle(&rig, &mut tabs);
    let primary = egui::PointerButton::Primary;
    let (from, to) = (Pos2::new(30.0, 12.0), Pos2::new(268.0, 12.0));
    let mut run = |events| {
        rig.full(events, egui::Modifiers::NONE, |ui| {
            tabs.show(ui);
        })
    };
    run(vec![mv(from), btn(from, primary, true)]);
    run(vec![mv(from + Vec2::new(12.0, 0.0))]);
    run(vec![mv(to)]);
    let mut out = run(Vec::new());
    for i in 0..120 {
        let t = texts(&out)
            .into_iter()
            .find(|t| t.text == "tab_00")
            .unwrap_or_else(|| panic!("кадр {i}: вкладка пропала"));
        assert!((180.0..276.0).contains(&t.pos.x), "кадр {i}: {}", t.pos.x);
        out = run(Vec::new());
    }
    run(vec![btn(to, primary, false)]);
    run(Vec::new());
    let order: Vec<u64> = tabs.iter().map(|(id, _)| id).collect();
    assert_eq!(order.last(), Some(&ids[0]), "{order:?}");
}

#[test]
fn shift_f10_works_when_the_active_tab_is_scrolled_out() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(300.0, 300.0));
    settle(&rig, &mut tabs);
    tabs.set_active(ids[9]);
    settle(&rig, &mut tabs);
    tabs.set_active(ids[0]);
    settle(&rig, &mut tabs);
    tabs.request_focus();
    frame(&rig, &mut tabs);
    // Колесо уводит активную вкладку за край.
    let _ = rig.full(
        vec![
            mv(Pos2::new(100.0, 12.0)),
            ev::wheel(Vec2::new(0.0, -2000.0), egui::Modifiers::NONE),
        ],
        egui::Modifiers::NONE,
        |ui| {
            tabs.show(ui);
        },
    );
    let out = settle(&rig, &mut tabs);
    assert!(!texts(&out).iter().any(|t| t.text == "tab_00"));
    let mut r = TabResponse::default();
    let _ = rig.full(
        vec![key(egui::Key::F10, egui::Modifiers::SHIFT)],
        egui::Modifiers::SHIFT,
        |ui| r = tabs.show(ui),
    );
    assert_eq!(r.context_menu_requested(), Some(ids[0]));
    assert!(r.context_menu_anchor().is_some());
    let out = settle(&rig, &mut tabs);
    assert!(texts(&out).iter().any(|t| t.text == "tab_00"));
}

// ─── Аудит 2026-12 ────────────────────────────────────────────────────

/// Место вкладки (`"tab"`) или её крестика (`"close"`) в прошлом кадре.
fn tab_part(rig: &Rig, part: &str, id: u64) -> Option<egui::Rect> {
    let base = std::cell::Cell::new(egui::Id::NULL);
    // Id корневого `Ui` одинаков у всех стендов; лишний кадр своего стёр бы
    // виджеты ленты.
    let _ = warm_rig(Vec2::splat(100.0)).frame_dt(0.0, vec![], |ui| {
        base.set(ui.make_persistent_id("t"));
    });
    rig.ctx()
        .read_response(base.get().with((part, id)))
        .map(|r| r.rect)
}

/// Закреплённые шире ленты: кнопка «▾» есть, меню показывает все, активная
/// закреплённая всегда на виду, под кнопкой вкладка не нажимается.
#[test]
fn pinned_tabs_that_do_not_fit_are_reachable() {
    for segmented in [false, true] {
        let mut cfg = classic_cfg();
        if segmented {
            cfg.style = TabStyle::Segmented;
        }
        let mut tabs = TabControl::with_config("t", cfg);
        tabs.theme = classic_theme();
        let ids: Vec<_> = (0..30)
            .map(|i| {
                tabs.add(Tb {
                    pinned: i < 29,
                    ..tb(&format!("tab_{i:02}"))
                })
            })
            .collect();
        tabs.set_active(ids[0]);
        let rig = warm_rig(Vec2::new(300.0, 1200.0));
        let _ = settle(&rig, &mut tabs);
        let arrow = Pos2::new(286.0, 12.0);
        let r = click_show(&rig, &mut tabs, arrow, egui::PointerButton::Primary);
        assert_eq!(r.activated(), None, "под кнопкой вкладки нет");
        assert!(egui::Popup::is_any_open(rig.ctx()), "{segmented}");
        let _ = frame(&rig, &mut tabs);
        let out = frame(&rig, &mut tabs);
        let item = texts(&out)
            .into_iter()
            .find(|t| t.text == "tab_08")
            .expect("закреплённая есть в меню");
        let at = item.pos + item.size * 0.5;
        let r = click_show(&rig, &mut tabs, at, egui::PointerButton::Primary);
        assert_eq!(r.activated(), Some(ids[8]));
        let _ = settle(&rig, &mut tabs);
        let rect = tab_part(&rig, "tab", ids[8]).expect("активная закреплённая на виду");
        assert!(rect.left() >= -0.5 && rect.right() <= 276.5, "{rect:?}");
        assert!(rect.width() > 20.0, "{rect:?}");
    }
}

/// Касание по месту невидимого крестика выбирает вкладку; у активной крестик
/// виден — касание закрывает. Мышь закрывает и неактивную.
#[test]
fn touch_does_not_close_a_tab_by_an_invisible_cross() {
    let touch = |p: Pos2, down: bool| {
        vec![
            egui::Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: if down {
                    egui::TouchPhase::Start
                } else {
                    egui::TouchPhase::End
                },
                pos: p,
                force: None,
            },
            mv(p),
            btn(p, egui::PointerButton::Primary, down),
        ]
    };
    for by_touch in [true, false] {
        let (mut tabs, ids) = tabs_of(&["first tab", "second tab"], classic_cfg());
        tabs.set_active(ids[0]);
        let rig = warm_rig(Vec2::new(500.0, 80.0));
        let _ = settle(&rig, &mut tabs);
        let cross = tab_part(&rig, "close", ids[1])
            .expect("место крестика")
            .center();
        let tap = |tabs: &mut TabControl<Tb>| {
            for down in [true, false] {
                let events = if by_touch {
                    touch(cross, down)
                } else {
                    vec![mv(cross), btn(cross, egui::PointerButton::Primary, down)]
                };
                let _ = rig.full(events, egui::Modifiers::NONE, |ui| {
                    tabs.show(ui);
                });
            }
        };
        tap(&mut tabs);
        assert_eq!(tabs.len(), if by_touch { 2 } else { 1 });
        if by_touch {
            assert_eq!(tabs.active(), Some(ids[1]));
            tap(&mut tabs);
            assert_eq!(tabs.len(), 1, "у активной крестик виден");
        }
    }
}

/// Лента сузилась — активная остаётся на виду; прокрученную пользователем
/// прочь лента не возвращает.
#[test]
fn narrowing_the_strip_keeps_a_visible_active_tab_visible() {
    let names = ten_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut tabs, ids) = tabs_of(&refs, classic_cfg());
    let rig = warm_rig(Vec2::new(520.0, 80.0));
    tabs.set_active(ids[5]);
    let _ = settle(&rig, &mut tabs);
    let rig = rig.resized([260.0, 80.0]);
    let out = settle(&rig, &mut tabs);
    let t = texts(&out)
        .into_iter()
        .find(|t| t.text == "tab_05")
        .expect("активная видна");
    assert!(t.pos.x >= 0.0 && t.pos.x + t.size.x <= 236.0, "{:?}", t.pos);
}

#[test]
fn a_closing_tab_never_becomes_active() {
    for close_activation in [CloseActivation::Neighbor, CloseActivation::Mru] {
        let cfg = TabControlConfig {
            animate_close: true,
            close_activation,
            ..classic_cfg()
        };
        let (mut tabs, ids) = tabs_of(&["a", "b", "c"], cfg);
        let rig = warm_rig(Vec2::new(500.0, 80.0));
        for id in [ids[0], ids[1], ids[2]] {
            tabs.set_active(id);
            let _ = frame(&rig, &mut tabs);
        }
        let _ = settle(&rig, &mut tabs);
        // Средняя закрывается анимацией, в этот же миг закрывают активную.
        let middle = |id| tab_part(&rig, "tab", id).unwrap().center();
        let (b, c) = (middle(ids[1]), middle(ids[2]));
        let mut activated = Vec::new();
        for p in [b, c] {
            for down in [true, false] {
                let events = vec![mv(p), btn(p, egui::PointerButton::Middle, down)];
                let _ = rig.full(events, egui::Modifiers::NONE, |ui| {
                    activated.extend(tabs.show(ui).activated());
                });
            }
        }
        for _ in 0..30 {
            let _ = rig.full(vec![], egui::Modifiers::NONE, |ui| {
                activated.extend(tabs.show(ui).activated());
            });
        }
        assert_eq!(activated, [ids[0]], "{close_activation:?}");
        assert_eq!(tabs.active(), Some(ids[0]));
    }
}
