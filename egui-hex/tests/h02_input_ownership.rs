mod common;

use common::{Rig, key, text};
use egui::{Event, Id, Key, Modifiers, Vec2};
use egui_hex::{HexEvents, HexState, NoView, hex_view};

fn focused() -> (Rig, HexState, Vec<u8>) {
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let mut state = HexState::new();
    let source = vec![0x12; 128];
    rig.frame(&source, &mut state, vec![]);
    rig.focus(&source, &mut state);
    state.set_cursor_offset(0);
    (rig, state, source)
}

fn show(rig: &Rig, ui: &mut egui::Ui, source: &[u8], state: &mut HexState) -> HexEvents {
    hex_view(
        ui,
        Id::unique("hex"),
        &source,
        &rig.regions,
        &rig.cfg,
        &rig.theme,
        &rig.keymap,
        state,
        &NoView,
    )
}

#[test]
fn h02_native_copy_without_key_exports_selected_bytes_once() {
    let (rig, mut state, source) = focused();
    state.select_offsets(0..2);
    let out = rig.frame(&source, &mut state, vec![Event::Copy, Event::Copy]);
    assert!(out.ev.copied);
    assert_eq!(out.copied_text().as_deref(), Some("12 12"));
    assert_eq!(out.commands().len(), 1);
    assert!(!rig.frame(&source, &mut state, vec![]).ev.copied);
}

#[test]
fn h02_native_blur_does_not_navigate_retained_widget_focus() {
    let (rig, mut state, source) = focused();
    rig.rig.set_focused(false);
    let mut remaining = Vec::new();
    rig.rig.frame(key(Key::ArrowRight, Modifiers::NONE), |ui| {
        // Проверяем границу native-фокуса независимо от текущей политики
        // egui по хранению widget-фокуса при потере фокуса ОС.
        ui.memory_mut(|m| m.request_focus(Id::unique("hex")));
        show(&rig, ui, &source, &mut state);
        remaining = ui.input(|i| i.events.clone());
    });
    assert_eq!(state.cursor_offset(), 0);
    assert!(remaining.iter().any(|e| matches!(
        e,
        Event::Key {
            key: Key::ArrowRight,
            pressed: true,
            ..
        }
    )));
}

#[test]
fn h02_disabled_widget_does_not_navigate_or_consume_key() {
    let (rig, mut state, source) = focused();
    let mut remaining = Vec::new();
    rig.rig.frame(key(Key::ArrowRight, Modifiers::NONE), |ui| {
        ui.disable();
        ui.memory_mut(|m| m.request_focus(Id::unique("hex")));
        show(&rig, ui, &source, &mut state);
        remaining = ui.input(|i| i.events.clone());
    });
    assert_eq!(state.cursor_offset(), 0);
    assert!(remaining.iter().any(|e| matches!(
        e,
        Event::Key {
            key: Key::ArrowRight,
            pressed: true,
            ..
        }
    )));
}

#[test]
fn h02_overlay_does_not_close_for_modified_escape() {
    for search in [false, true] {
        let (rig, mut state, source) = focused();
        if search {
            state.request_search(Some("12"));
        } else {
            state.request_goto();
        }
        rig.idle(&source, &mut state, 2);
        rig.frame(&source, &mut state, key(Key::Escape, Modifiers::CTRL));
        assert!(
            state.overlay_open(),
            "чужой Ctrl+Escape не закрывает overlay"
        );
    }
}

#[test]
fn h02_native_blur_does_not_close_overlay() {
    let (rig, mut state, source) = focused();
    state.request_goto();
    rig.idle(&source, &mut state, 2);
    rig.rig.set_focused(false);
    rig.frame(&source, &mut state, key(Key::Escape, Modifiers::NONE));
    assert!(state.overlay_open());
}

#[test]
fn h02_foreign_enter_after_focus_transfer_does_not_submit_goto() {
    let (rig, mut state, source) = focused();
    state.request_goto();
    rig.idle(&source, &mut state, 2);
    rig.frame(&source, &mut state, text("0x20"));
    let foreign = Id::unique("foreign-editor");
    rig.ctx().memory_mut(|m| m.request_focus(foreign));
    let mut foreign_text = String::new();
    rig.rig.frame(key(Key::Enter, Modifiers::NONE), |ui| {
        show(&rig, ui, &source, &mut state);
        ui.add(egui::TextEdit::singleline(&mut foreign_text).id(foreign));
    });
    assert!(
        state.overlay_open(),
        "Enter владельца другого редактора не подтверждает goto"
    );
    assert_eq!(state.cursor_offset(), 0);
}

#[test]
fn h02_owned_drag_includes_final_primary_release_position() {
    use egui::{PointerButton, Pos2};
    use egui_test_rig::ev;
    let (rig, mut state, source) = focused();
    let from = common::data_cell_center(&state, 0);
    let middle = common::data_cell_center(&state, 2);
    let end = common::data_cell_center(&state, 7);
    let button = |pos: Pos2, pressed| {
        ev::pointer_button(pos, PointerButton::Primary, pressed, Modifiers::NONE)
    };
    rig.frame(
        &source,
        &mut state,
        vec![Event::PointerMoved(from), button(from, true)],
    );
    rig.frame(&source, &mut state, vec![Event::PointerMoved(middle)]);
    assert_eq!(
        state.selection_offsets(),
        Some(0..3),
        "контроль: drag уже принадлежит hex"
    );
    let out = rig.frame(
        &source,
        &mut state,
        vec![Event::PointerMoved(end), button(end, false)],
    );
    assert_eq!(
        state.selection_offsets(),
        Some(0..8),
        "последняя release-позиция не теряется"
    );
    assert!(out.ev.selection_changed);
    assert_eq!(state.cursor_offset(), 7);
}

#[test]
fn h02_foreign_f3_does_not_navigate_search_overlay_or_consume_event() {
    use egui_hex::SearchQuery;
    let (rig, mut state, source) = focused();
    state.find(
        SearchQuery::Hex("12 12".into()),
        source.len() as u64,
        &rig.cfg,
    );
    rig.idle(&source, &mut state, 4);
    assert!(state.search().results.len() > 2);
    state.request_search(None);
    rig.idle(&source, &mut state, 2);
    let before = state.search().current;
    let foreign = Id::unique("foreign-search-command-owner");
    rig.ctx().memory_mut(|m| m.request_focus(foreign));
    let mut remaining = Vec::new();
    let mut foreign_text = String::new();
    rig.rig.frame(key(Key::F3, Modifiers::NONE), |ui| {
        show(&rig, ui, &source, &mut state);
        remaining = ui.input(|i| i.events.clone());
        ui.add(egui::TextEdit::singleline(&mut foreign_text).id(foreign));
    });
    assert_eq!(state.search().current, before);
    assert_eq!(state.cursor_offset(), 0);
    assert!(remaining.iter().any(|event| matches!(
        event,
        Event::Key {
            key: Key::F3,
            pressed: true,
            ..
        }
    )));
}

#[test]
fn h02_search_chrome_focus_owns_f3_after_pointer_submit() {
    let (rig, mut state, source) = focused();
    state.request_search(Some("12 12"));
    rig.idle(&source, &mut state, 3);
    let out = rig.frame(&source, &mut state, vec![]);
    let label = out
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "Найти")
        .expect("search button");
    let pos = label.pos + label.galley.size() * 0.5;
    rig.frame(&source, &mut state, common::ev::click(pos, Modifiers::NONE));
    rig.idle(&source, &mut state, 3);
    assert_eq!(state.cursor_offset(), 0);
    assert!(state.search().results.len() > 2);
    let owner = rig
        .ctx()
        .memory(|m| m.focused())
        .expect("pointer submit focuses button");
    assert_ne!(owner, Id::unique("hex").with("search_edit"));
    let response = rig
        .ctx()
        .read_response(owner)
        .expect("actual chrome response");
    // Карточка поиска — подслой слоя виджета (`Card::show_in`): тот же
    // `Order`, что у фона, а не `Foreground` поверх чужих окон.
    assert_eq!(
        response.layer_id,
        egui::LayerId::new(egui::Order::Background, Id::unique("hex").with("search"))
    );
    rig.frame(&source, &mut state, key(Key::F3, Modifiers::NONE));
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(state.cursor_offset(), 1);
}

/// Esc при открытом списке `ComboBox` в панели поиска закрывает сначала
/// только список (как везде в egui), панель — следующим Esc.
#[test]
fn h02_escape_closes_open_combo_before_the_overlay() {
    use egui_test_rig::ev;
    let (rig, mut state, source) = focused();
    state.request_search(Some("12"));
    rig.idle(&source, &mut state, 2);
    // Режим «Текст» — у него список кодировок.
    let f = rig.frame(&source, &mut state, vec![]);
    let (_, mode) = f
        .text_positions()
        .into_iter()
        // Первым идёт заголовок текстовой колонки; переключатель — в панели.
        .rfind(|(t, _)| t == "Текст" || t == "Text")
        .expect("переключатель режима «Текст»");
    rig.frame(
        &source,
        &mut state,
        ev::click(mode + egui::vec2(4.0, 4.0), Modifiers::NONE),
    );
    rig.idle(&source, &mut state, 2);
    let labels = ["ASCII", "Latin-1", "UTF-8", "UTF-16LE"];
    let f = rig.frame(&source, &mut state, vec![]);
    let (_, pos) = f
        .text_positions()
        .into_iter()
        .find(|(t, _)| labels.contains(&t.as_str()))
        .expect("кнопка кодировки в панели поиска");
    rig.frame(
        &source,
        &mut state,
        ev::click(pos + egui::vec2(4.0, 4.0), Modifiers::NONE),
    );
    rig.idle(&source, &mut state, 2);
    let list_open = |f: &common::Frame| labels.iter().all(|l| f.has_text(l));
    assert!(
        list_open(&rig.frame(&source, &mut state, vec![])),
        "список кодировок не открылся"
    );
    rig.frame(&source, &mut state, key(Key::Escape, Modifiers::NONE));
    let f = rig.frame(&source, &mut state, vec![]);
    assert!(
        state.overlay_open(),
        "первый Esc закрыл панель вместе со списком"
    );
    assert!(!list_open(&f), "первый Esc не закрыл список");
    rig.frame(&source, &mut state, key(Key::Escape, Modifiers::NONE));
    assert!(!state.overlay_open(), "второй Esc не закрыл панель");
}
