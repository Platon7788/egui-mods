use egui_mods_core::{
    clipper::{VisibleRange, visible_rows},
    history::NavigationHistory,
};

#[test]
fn c01_invalid_geometry_is_empty_and_invalid_scroll_has_explicit_policy() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
        assert_eq!(
            visible_rows(100.0, invalid, 20.0, 100),
            VisibleRange::default(),
            "невалидная высота viewport {invalid:?}"
        );
        assert_eq!(
            visible_rows(100.0, 80.0, invalid, 100),
            VisibleRange::default(),
            "невалидный шаг строки {invalid:?}"
        );
    }
    for scroll in [f32::NAN, f32::NEG_INFINITY, -100.0] {
        assert_eq!(
            visible_rows(scroll, 80.0, 20.0, 100),
            VisibleRange { first: 0, last: 4 }
        );
    }
    // +∞ означает уже достигнутый конец; сохраняем прежнюю семантику прокрутки.
    assert_eq!(
        visible_rows(f32::INFINITY, 80.0, 20.0, 100),
        VisibleRange {
            first: 100,
            last: 100
        }
    );
}

#[test]
fn c01_numeric_cartesian_preserves_range_invariants_and_finite_oracle() {
    let values = [
        f32::NAN,
        f32::NEG_INFINITY,
        -f32::MAX,
        -1.0,
        0.0,
        f32::from_bits(1),
        0.5,
        20.0,
        100.0,
        f32::MAX,
        f32::INFINITY,
    ];
    for total in [0, 1, 100, usize::MAX] {
        for scroll in values {
            for viewport in values {
                for row in values {
                    let r = visible_rows(scroll, viewport, row, total);
                    assert!(
                        r.first <= r.last && r.last <= total,
                        "scroll={scroll:?}, viewport={viewport:?}, row={row:?}, total={total}: {r:?}"
                    );
                }
            }
        }
    }
    // Независимый геометрический oracle при обычных конечных размерах:
    // строка видна, если её полуоткрытый интервал пересекает viewport.
    for scroll in [0.0, 0.5, 19.5, 20.0, 25.0, 999.0] {
        for viewport in [0.5, 20.0, 80.0] {
            for row in [0.5, 20.0, 32.0] {
                let visible = (0..100)
                    .filter(|&i| {
                        let y = i as f32 * row;
                        y < scroll + viewport && y + row > scroll
                    })
                    .collect::<Vec<_>>();
                let r = visible_rows(scroll, viewport, row, 100);
                assert_eq!((r.first..r.last).collect::<Vec<_>>(), visible);
            }
        }
    }
}

#[test]
fn c01_duplicate_new_branch_invalidates_redo_without_duplicate_back_entry() {
    let mut history = NavigationHistory::new(4);
    history.push(1);
    history.push(2);
    assert_eq!(history.back(3), Some(2));
    assert_eq!(history.peek_back(), Some(&1));
    assert_eq!(history.peek_forward(), Some(&3));
    // Новый переход стартует из точки, совпадающей с вершиной back.
    history.push(1);
    assert!(
        !history.can_forward(),
        "даже дедуплицированный push начинает новую ветку"
    );
    assert_eq!(history.len(), 1, "точка back не дублируется");
    assert_eq!(history.peek_back(), Some(&1));
    assert_eq!(history.forward(9), None);
    assert_eq!(history.back(9), Some(1));
    assert_eq!(
        history.forward(1),
        Some(9),
        "обычный back/forward сохраняет порядок"
    );
    assert_eq!(history.capacity(), 4);
}
