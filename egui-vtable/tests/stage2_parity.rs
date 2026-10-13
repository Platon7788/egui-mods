//! Аудит 2026-10-12, этап 2: паритет `TableState` с `TreeState`, общий код
//! колонок/копирования и подписи AccessKit.
use std::sync::Arc;

use egui::{Id, Key, Modifiers};
use egui_test_rig::{ModifierSync, Rig, ev};
use egui_vtable::paint::{meter_widget_info, meter_widget_info_with};
use egui_vtable::{
    AccessLabels, ColumnDef, MeterValue, TableConfig, TableRow, TableState, TableTheme,
    virtual_table,
};

struct Row;
impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(if col == 0 { "a" } else { "b" });
    }
    fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
}

fn cols() -> [ColumnDef; 2] {
    [
        ColumnDef::new("a").fixed(120.0),
        ColumnDef::new("b").fixed(120.0),
    ]
}

fn draw(rig: &Rig, rows: &[Row], state: &mut TableState, cfg: &TableConfig, ev: Vec<egui::Event>) {
    let _ = rig.frame(ev, |ui| {
        let _ = virtual_table(
            ui,
            Id::new("stage2"),
            rows,
            1,
            &cols(),
            cfg,
            &TableTheme::default(),
            state,
        );
    });
}

#[test]
fn scroll_row_is_a_real_roundtrip_and_the_debug_names_remain_aliases() {
    let mut state = TableState::new();
    assert_eq!(state.scroll_row(), 0.0);
    state.set_scroll_row(7.25);
    assert_eq!(state.scroll_row(), 7.25);
    state.set_scroll_row(f64::NAN);
    assert_eq!(state.scroll_row(), 0.0, "нефинитное значение отброшено");
    #[allow(deprecated)]
    {
        state.set_scroll_row_debug(3.0);
        assert_eq!(state.scroll_row_debug(), 3.0);
    }
    assert_eq!(state.scroll_row(), 3.0);
}

#[test]
fn persisted_scroll_row_is_applied_and_clamped_by_the_widget() {
    let rig = Rig::new([300., 120.]).warmed_up();
    let rows: Vec<_> = (0..100).map(|_| Row).collect();
    let mut state = TableState::new();
    let cfg = TableConfig::default();
    draw(&rig, &rows, &mut state, &cfg, vec![]);
    state.set_scroll_row(40.0);
    draw(&rig, &rows, &mut state, &cfg, vec![]);
    assert_eq!(state.scroll_row(), 40.0);
    state.set_scroll_row(1.0e9);
    draw(&rig, &rows, &mut state, &cfg, vec![]);
    assert!(state.scroll_row() < 100.0, "зажат в допустимый диапазон");
}

#[test]
fn replace_selection_has_anchor_first_and_cursor_last_like_the_tree() {
    let mut state = TableState::new();
    state.select(9);
    state.replace_selection([3, 7, 5]);
    assert_eq!(state.selection_anchor(), Some(3));
    assert_eq!(state.cursor(), Some(5));
    assert_eq!(state.selected().collect::<Vec<_>>(), [3, 5, 7]);
    state.replace_selection(std::iter::empty());
    assert_eq!((state.selection_anchor(), state.cursor()), (None, None));
    assert!(!state.has_selection());
    // Якорь пользователя, попавший в новый набор, сохраняется: Shift+click
    // продолжает от него (так было до этапа 2; VectRE на это опирается).
    state.select(7);
    state.replace_selection([5, 7]);
    assert_eq!(state.selection_anchor(), Some(7));
    // Не попавший — уступает первому элементу набора.
    state.replace_selection([1, 2]);
    assert_eq!(state.selection_anchor(), Some(1));
}

#[test]
fn owned_copy_column_set_replaces_the_static_one_without_box_leak() {
    let rig = Rig::new([400., 200.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let rows = [Row, Row];
    let mut state = TableState::new();
    state.select(1);
    let cfg = TableConfig::default();
    let id = Id::new("stage2");
    let mods = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    let copy = |state: &mut TableState| {
        draw(&rig, &rows, state, &cfg, vec![]);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        draw(
            &rig,
            &rows,
            state,
            &cfg,
            vec![ev::key_event(Key::C, false, mods)],
        );
        rig.frame(ev::key(Key::C, mods), |ui| {
            let _ = virtual_table(
                ui,
                id,
                &rows,
                1,
                &cols(),
                &cfg,
                &TableTheme::default(),
                state,
            );
        })
        .copied_text()
    };
    assert_eq!(copy(&mut state).as_deref(), Some("a\tb\n"));
    state.set_copy_columns(Some(Arc::from(vec![1, 0, 9])));
    assert_eq!(copy(&mut state).as_deref(), Some("b\ta\t\n"));
    state.set_copy_columns(None);
    assert_eq!(copy(&mut state).as_deref(), Some("a\tb\n"));
}

#[test]
fn meter_state_suffixes_come_from_the_labels_and_default_to_english() {
    let en = meter_widget_info(MeterValue::Unknown, "load", true);
    assert_eq!(en.label.as_deref(), Some("load (unknown)"));
    let ru = meter_widget_info_with(MeterValue::Unknown, "load", true, &AccessLabels::RU);
    assert_eq!(ru.label.as_deref(), Some("load (неизвестно)"));
    let bad = meter_widget_info_with(
        MeterValue::Fraction(f64::NAN),
        "load",
        true,
        &AccessLabels::RU,
    );
    assert_eq!(bad.label.as_deref(), Some("load (некорректно)"));
    let fine = meter_widget_info_with(MeterValue::Fraction(0.5), "load", true, &AccessLabels::RU);
    assert_eq!(
        fine.label.as_deref(),
        Some("load"),
        "у конечного значения суффикса нет"
    );
    // Подпись и суффикс ограничены порознь: длинные не раздувают AccessKit-строку.
    let long = "я".repeat(5000);
    let capped = meter_widget_info(MeterValue::Unknown, &long, true);
    assert_eq!(
        capped.label.as_deref().map(|l| l.chars().count()),
        Some(1014 + 10)
    );
    const WIDE: &str = "----------------------------------------------------------------------------------------------------";
    let wide = AccessLabels {
        meter_unknown: WIDE,
        ..AccessLabels::EN
    };
    let capped = meter_widget_info_with(MeterValue::Unknown, "x", true, &wide);
    assert_eq!(
        capped.label.as_deref().map(|l| l.chars().count()),
        Some(1 + 64)
    );
}

#[test]
fn default_access_labels_are_english_and_ru_is_a_distinct_constant() {
    assert_eq!(AccessLabels::default(), AccessLabels::EN);
    assert_ne!(AccessLabels::RU, AccessLabels::EN);
    assert_eq!(TableConfig::default().access_labels, AccessLabels::EN);
}
