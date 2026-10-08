use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_hex::{HexState, Region};

#[test]
fn h04_public_reversed_region_has_consistent_empty_length() {
    let mut region = Region::new(10..20, egui::Color32::RED, "mutable");
    region.end = 5;
    assert!(region.is_empty());
    assert!(!region.contains(10));
    assert_eq!(region.offsets_in(0, 100), None);
    assert_eq!(region.len(), 0);
    region.start = u64::MAX;
    region.end = 0;
    assert!(region.is_empty());
    assert_eq!(region.len(), 0);
}

#[test]
fn h04_group_unwind_preserves_committed_changes_and_closes_scope() {
    let source = vec![0x12; 128];
    let mut state = HexState::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        state.with_undo_group(|state| {
            assert!(state.write_byte(&source, 0, 0xAB, 0.0));
            assert!(state.write_byte(&source, 1, 0xCD, 0.1));
            panic!("application callback failed");
        });
    }));
    assert!(result.is_err(), "panic не проглатывается");
    assert_eq!(state.patches().get(0), Some(0xAB));
    assert_eq!(state.patches().get(1), Some(0xCD));
    assert!(
        !state.undo_stack().in_group(),
        "scope закрывается даже при unwind"
    );
    assert_eq!(state.undo_stack().undo_count(), 1);
    assert!(state.write_byte(&source, 9, 0xEF, 2.0));
    assert_eq!(state.undo_stack().undo_count(), 2);
    assert!(state.undo(&source));
    assert_eq!(state.patches().get(9), None);
    assert_eq!(state.patches().get(0), Some(0xAB));
    assert_eq!(state.patches().get(1), Some(0xCD));
    assert!(state.undo(&source));
    assert!(state.patches().is_empty());
}

#[test]
fn h04_nested_group_unwind_closes_only_owned_scope() {
    let source = vec![0x12; 128];
    let mut state = HexState::new();
    state.with_undo_group(|outer| {
        assert!(outer.write_byte(&source, 0, 0xAA, 0.0));
        let result = catch_unwind(AssertUnwindSafe(|| {
            outer.with_undo_group(|inner| {
                assert!(inner.write_byte(&source, 1, 0xBB, 0.1));
                panic!("inner failed");
            });
        }));
        assert!(result.is_err());
        assert!(
            outer.undo_stack().in_group(),
            "внешняя группа остаётся открытой"
        );
        assert!(outer.write_byte(&source, 2, 0xCC, 0.2));
    });
    assert!(!state.undo_stack().in_group());
    assert_eq!(state.undo_stack().undo_count(), 1);
    for (offset, value) in [(0, 0xAA), (1, 0xBB), (2, 0xCC)] {
        assert_eq!(state.patches().get(offset), Some(value));
    }
    assert!(state.undo(&source));
    assert!(state.patches().is_empty());
    assert!(state.redo(&source));
    for (offset, value) in [(0, 0xAA), (1, 0xBB), (2, 0xCC)] {
        assert_eq!(state.patches().get(offset), Some(value));
    }
}
