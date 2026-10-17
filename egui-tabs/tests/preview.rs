//! Headless-тесты превью содержимого вкладки при наведении.
//!
//! Стенд тот же, что в `basic.rs`: `egui_test_rig::Rig` с прогревочным
//! кадром и синтетическими событиями, время — 1/60 с на кадр.

use std::cell::RefCell;

use eframe::egui::{self, Pos2, Rect, Vec2};
use egui_tabs::{
    ContentCtx, PREVIEW_TAG, PreviewConfig, PreviewMode, TabControl, TabControlConfig, TabId,
    TabItem, TabResponse,
};
use egui_test_rig::{Rig, ev};

// ─── Стенд ────────────────────────────────────────────────────────────

fn mv(p: Pos2) -> egui::Event {
    egui::Event::PointerMoved(p)
}

fn btn(p: Pos2, pressed: bool) -> egui::Event {
    ev::pointer_button(
        p,
        egui::PointerButton::Primary,
        pressed,
        egui::Modifiers::NONE,
    )
}

// ─── Данные ───────────────────────────────────────────────────────────

struct Doc {
    name: String,
    preview_ok: bool,
}

impl TabItem for Doc {
    fn title(&self) -> &str {
        &self.name
    }
    fn show_preview(&self) -> bool {
        self.preview_ok
    }
}

fn doc(name: &str) -> Doc {
    Doc {
        name: name.into(),
        preview_ok: true,
    }
}

/// Запись вызова колбэка содержимого.
#[derive(Clone, Debug)]
struct Call {
    tab: TabId,
    ctx: ContentCtx,
    ui_id: egui::Id,
    enabled: bool,
    tagged: bool,
    button: Rect,
    scroll_y: f32,
}

fn cfg(mode: PreviewMode) -> TabControlConfig {
    TabControlConfig {
        preview: Some(PreviewConfig {
            delay_secs: 0.05,
            fade_secs: 0.0,
            mode,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Лента `a` (активна), `b`; центр `b` на ленте — (100, 12).
fn setup(mode: PreviewMode) -> (TabControl<Doc>, TabId, TabId) {
    let mut t = TabControl::with_config("t", cfg(mode));
    let a = t.add(doc("a"));
    let b = t.add(doc("b"));
    (t, a, b)
}

const B_POS: Pos2 = Pos2::new(100.0, 12.0);

/// Кадр `show_with_content`, в содержимом — кнопка и ScrollArea; все
/// вызовы колбэка пишутся в `calls`.
fn frame(
    rig: &Rig,
    tabs: &mut TabControl<Doc>,
    events: Vec<egui::Event>,
    calls: &RefCell<Vec<Call>>,
) -> TabResponse {
    let mut r = TabResponse::default();
    let _ = rig.frame(events, |ui| {
        r = tabs.show_with_content(ui, |ui, tab, _item, ctx| {
            let button = ui.button("Кнопка").rect;
            let scroll_y = egui::ScrollArea::vertical()
                .id_salt("s")
                .max_height(100.0)
                .show(ui, |ui| {
                    ui.add_space(1000.0);
                })
                .state
                .clamped_offset()
                .y;
            calls.borrow_mut().push(Call {
                tab,
                ctx,
                ui_id: ui.scope_id(),
                enabled: ui.is_enabled(),
                tagged: ui.stack().iter().any(|f| f.tags().contains(PREVIEW_TAG)),
                button,
                scroll_y,
            });
        });
    });
    r
}

/// Держать курсор на `p` `n` кадров; ответ последнего.
fn hover(
    rig: &Rig,
    tabs: &mut TabControl<Doc>,
    p: Pos2,
    n: usize,
    calls: &RefCell<Vec<Call>>,
) -> TabResponse {
    let mut r = TabResponse::default();
    for _ in 0..n {
        r = frame(rig, tabs, vec![mv(p)], calls);
    }
    r
}

fn preview_calls(calls: &RefCell<Vec<Call>>) -> usize {
    calls.borrow().iter().filter(|c| c.ctx.preview).count()
}

/// Стенд 800×600 с прогревочным кадром без времени, шаг часов 1/60 с.
fn rig() -> Rig {
    Rig::new(Vec2::new(800.0, 600.0)).warmed_up()
}

// ─── Тесты ────────────────────────────────────────────────────────────

#[test]
fn hovering_inactive_tab_past_delay_shows_scaled_disabled_preview() {
    let (mut tabs, _a, b) = setup(PreviewMode::Live);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let r = hover(&rig, &mut tabs, B_POS, 8, &calls);
    assert_eq!(r.preview(), Some(b));
    let t = rig
        .ctx()
        .layer_transform_to_global(tabs.preview_layer_id())
        .expect("слой масштабирован");
    assert!(t.scaling < 1.0 && t.scaling > 0.0, "{t:?}");
    let c = calls
        .borrow()
        .iter()
        .rev()
        .find(|c| c.ctx.preview)
        .cloned()
        .expect("колбэк вызван для превью");
    assert_eq!(c.tab, b);
    assert!(!c.enabled, "ввод в превью выключен");
    assert!(c.tagged, "превью помечено тегом для вложенных лент");
    assert!((c.ctx.scale - t.scaling).abs() < 1e-4);
}

#[test]
fn no_preview_before_delay() {
    let (mut tabs, ..) = setup(PreviewMode::Live);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let r = hover(&rig, &mut tabs, B_POS, 2, &calls);
    assert_eq!(r.preview(), None);
    assert_eq!(preview_calls(&calls), 0);
}

#[test]
fn active_tab_and_opted_out_tab_never_preview() {
    let (mut tabs, _a, b) = setup(PreviewMode::Live);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let r = hover(&rig, &mut tabs, Pos2::new(30.0, 12.0), 10, &calls);
    assert_eq!(r.preview(), None, "активная — без превью");
    tabs.get_mut(b).unwrap().preview_ok = false;
    let r = hover(&rig, &mut tabs, B_POS, 10, &calls);
    assert_eq!(r.preview(), None, "show_preview() == false");
    assert_eq!(preview_calls(&calls), 0);
}

#[test]
fn preview_layer_is_not_hit_testable() {
    let (mut tabs, ..) = setup(PreviewMode::Live);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let _ = hover(&rig, &mut tabs, B_POS, 8, &calls);
    let _ = hover(&rig, &mut tabs, B_POS, 1, &calls);
    let layer = tabs.preview_layer_id();
    let t = rig.ctx().layer_transform_to_global(layer).unwrap();
    let c = calls
        .borrow()
        .iter()
        .rev()
        .find(|c| c.ctx.preview)
        .cloned()
        .unwrap();
    let p = t * c.button.center();
    assert_ne!(rig.ctx().layer_id_at(p), Some(layer));
}

#[test]
fn pointer_press_hides_and_suppresses_preview_until_leaving_tab() {
    let (mut tabs, ..) = setup(PreviewMode::Live);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let r = hover(&rig, &mut tabs, B_POS, 8, &calls);
    assert!(r.preview().is_some());
    // Зажатая кнопка (без отпускания; двигаемся в пределах вкладки).
    let r = frame(&rig, &mut tabs, vec![mv(B_POS), btn(B_POS, true)], &calls);
    assert_eq!(r.preview(), None, "кнопка зажата");
    let p2 = B_POS + Vec2::new(2.0, 0.0);
    let _ = frame(&rig, &mut tabs, vec![mv(p2), btn(p2, false)], &calls);
    let r = hover(&rig, &mut tabs, p2, 10, &calls);
    assert_eq!(
        r.preview(),
        None,
        "после нажатия подавлено, пока курсор на вкладке"
    );
}

#[test]
fn open_overflow_menu_blocks_preview() {
    let mut tabs = TabControl::with_config("t", cfg(PreviewMode::Live));
    for i in 0..10 {
        tabs.add(doc(&format!("tab_{i:02}")));
    }
    let rig = Rig::new(Vec2::new(300.0, 400.0));
    let calls = RefCell::new(Vec::new());
    let _ = frame(&rig, &mut tabs, Vec::new(), &calls);
    let chevron = Pos2::new(286.0, 12.0);
    let _ = frame(
        &rig,
        &mut tabs,
        vec![mv(chevron), btn(chevron, true), btn(chevron, false)],
        &calls,
    );
    assert!(egui::Popup::is_any_open(rig.ctx()));
    let r = hover(&rig, &mut tabs, B_POS, 10, &calls);
    assert_eq!(r.preview(), None);
}

#[test]
fn snapshot_renders_content_once_then_replays() {
    let (mut tabs, ..) = setup(PreviewMode::Snapshot);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let r = hover(&rig, &mut tabs, B_POS, 8, &calls);
    assert!(r.preview().is_some());
    let before = preview_calls(&calls);
    let r = hover(&rig, &mut tabs, B_POS, 3, &calls);
    assert!(r.preview().is_some(), "превью видно по кэшу");
    assert_eq!(preview_calls(&calls), before, "Snapshot не перерисовывает");

    // Live — каждый кадр.
    let (mut tabs, ..) = setup(PreviewMode::Live);
    let rig = self::rig();
    let calls = RefCell::new(Vec::new());
    let _ = hover(&rig, &mut tabs, B_POS, 8, &calls);
    let before = preview_calls(&calls);
    let _ = hover(&rig, &mut tabs, B_POS, 3, &calls);
    assert_eq!(preview_calls(&calls), before + 3);
}

#[test]
fn leaving_tab_resets_layer_transform() {
    let (mut tabs, ..) = setup(PreviewMode::Live);
    let rig = rig();
    let calls = RefCell::new(Vec::new());
    let _ = hover(&rig, &mut tabs, B_POS, 8, &calls);
    let layer = tabs.preview_layer_id();
    assert!(rig.ctx().layer_transform_to_global(layer).is_some());
    let r = hover(&rig, &mut tabs, Pos2::new(400.0, 300.0), 2, &calls);
    assert_eq!(r.preview(), None);
    assert!(rig.ctx().layer_transform_to_global(layer).is_none());
}

#[test]
fn nested_tab_control_inside_preview_does_not_preview() {
    let (mut outer, _a, b) = setup(PreviewMode::Live);
    let inner = RefCell::new(TabControl::with_config("inner", cfg(PreviewMode::Live)));
    inner.borrow_mut().add(doc("x"));
    inner.borrow_mut().add(doc("y"));
    let rig = rig();
    let inner_resp: RefCell<Vec<(bool, TabResponse)>> = RefCell::new(Vec::new());
    for _ in 0..10 {
        let _ = rig.frame(vec![mv(B_POS)], |ui| {
            outer.show_with_content(ui, |ui, _tab, _item, ctx| {
                let r = inner.borrow_mut().show_with_content(ui, |ui, _, _, _| {
                    ui.label("inner");
                });
                inner_resp.borrow_mut().push((ctx.preview, r));
            });
        });
    }
    let seen: Vec<_> = inner_resp
        .borrow()
        .iter()
        .filter(|(p, _)| *p)
        .map(|(_, r)| (r.preview(), r.hovered()))
        .collect();
    assert!(!seen.is_empty(), "внешнее превью вкладки {b} показано");
    assert!(seen.iter().all(|&(p, h)| p.is_none() && h.is_none()));
    let inner_layer = inner.borrow().preview_layer_id();
    assert!(rig.ctx().layer_transform_to_global(inner_layer).is_none());
}

#[test]
fn preview_and_body_share_content_id_and_scroll_state() {
    let (mut tabs, a, b) = setup(PreviewMode::Live);
    tabs.set_active(b);
    let rig = rig();
    // Тело `b` прокручено на 50 px.
    let _ = rig.frame(Vec::new(), |ui| {
        tabs.show_with_content(ui, |ui, _, _, _| {
            egui::ScrollArea::vertical()
                .id_salt("s")
                .max_height(100.0)
                .vertical_scroll_offset(50.0)
                .show(ui, |ui| ui.add_space(1000.0));
        });
    });
    tabs.set_active(a);
    let calls = RefCell::new(Vec::new());
    let _ = hover(&rig, &mut tabs, B_POS, 8, &calls);
    let c = calls
        .borrow()
        .iter()
        .rev()
        .find(|c| c.ctx.preview)
        .cloned()
        .unwrap();
    assert_eq!(c.ui_id, tabs.content_id(b));
    assert_eq!(c.scroll_y, 50.0, "превью видит настоящий скролл тела");
}

#[test]
fn preview_is_hidden_from_accesskit() {
    let (mut tabs, ..) = setup(PreviewMode::Live);
    let rig = rig();
    rig.ctx().enable_accesskit();
    let calls = RefCell::new(Vec::new());
    let _ = hover(&rig, &mut tabs, B_POS, 8, &calls);
    let mut hidden = false;
    let out = rig.frame(vec![mv(B_POS)], |ui| {
        tabs.show_with_content(ui, |ui, _, _, _| {
            ui.label("x");
        });
    });
    if let Some(u) = out.accesskit_update() {
        hidden = u.nodes.iter().any(|(_, n)| n.is_hidden());
    }
    assert!(hidden, "узел превью помечен hidden");
}
