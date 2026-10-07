//! Оракулы аудита: тесты утверждают требуемую корректность и намеренно
//! падают на исходном production коде. Это отдельный workspace, не gate.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use egui::{DragAndDrop, Event, Id, Modifiers, PointerButton, Pos2, Rect};
    use egui_test_rig::{Rig, ev};
    use egui_vtable::{
        ColumnDef, Selection, TableConfig, TableEvents, TableRow, TableState, TableTheme,
        virtual_table,
    };
    use egui_vtree::{TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree};
    use std::cmp::Ordering;

    #[derive(Clone)]
    struct Row(u64, String);
    impl TableRow for Row {
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.1);
        }
        fn compare(&self, other: &Self, _: usize) -> Ordering {
            self.1.cmp(&other.1)
        }
        fn matches(&self, needle: &str) -> bool {
            self.1.contains(needle)
        }
        fn key(&self) -> Option<u64> {
            Some(self.0)
        }
        fn cell_editable(&self, _: usize) -> bool {
            true
        }
    }
    impl TreeNode for Row {
        fn cell(&self, col: usize, out: &mut String) {
            TableRow::cell(self, col, out);
        }
        fn compare(&self, other: &Self, col: usize) -> Ordering {
            TableRow::compare(self, other, col)
        }
        fn matches(&self, needle: &str) -> bool {
            TableRow::matches(self, needle)
        }
        fn cell_editable(&self, _: usize) -> bool {
            true
        }
    }
    fn row(key: u64, text: &str) -> Row {
        Row(key, text.into())
    }
    fn table(
        rig: &Rig,
        rows: &[Row],
        version: u64,
        st: &mut TableState,
        input: Vec<Event>,
    ) -> TableEvents {
        let mut result = TableEvents::default();
        rig.frame(input, |ui| {
            result = virtual_table(
                ui,
                Id::new("audit-table"),
                rows,
                version,
                &[ColumnDef::new("name").fixed(200.0)],
                &TableConfig {
                    text_editable: true,
                    selection: Selection::Multi,
                    ..Default::default()
                },
                &TableTheme::default(),
                st,
            );
        });
        result
    }

    #[test]
    fn editor_follows_stable_key_after_rows_reorder() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut st = TableState::new();
        let old = [row(10, "A"), row(20, "B")];
        table(&rig, &old, 0, &mut st, vec![]);
        st.start_editing(0, 0, "draft-A".into());
        table(&rig, &old, 0, &mut st, vec![]);
        table(&rig, &old, 0, &mut st, vec![]);
        table(&rig, &[row(20, "B"), row(10, "A")], 1, &mut st, vec![]);
        assert_eq!(
            st.editing_cell(),
            Some((1, 0)),
            "редактор остался на чужой строке B"
        );
    }

    #[test]
    fn editor_does_not_commit_deleted_key_into_replacement() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut st = TableState::new();
        let old = [row(10, "A")];
        table(&rig, &old, 0, &mut st, vec![]);
        st.start_editing(0, 0, "draft-A".into());
        table(&rig, &old, 0, &mut st, vec![]);
        table(&rig, &old, 0, &mut st, vec![]);
        let changed = [row(20, "B")];
        table(&rig, &changed, 1, &mut st, vec![]);
        st.set_column_hidden(0, true);
        let result = table(&rig, &changed, 1, &mut st, vec![]);
        assert!(
            result.cell_edit_committed.is_none(),
            "чужой коммит: {:?}",
            result.cell_edit_committed
        );
    }

    #[test]
    fn filtered_fifo_eviction_updates_index_without_external_version_bump() {
        let mut st = TableState::new();
        let cols = [ColumnDef::new("name")];
        st.set_filter("A");
        assert_eq!(st.filtered_len(&[row(1, "A"), row(2, "B")], 0, &cols), 1);
        st.shift_indices_for_eviction();
        let n = st.filtered_len(&[row(2, "B"), row(3, "C")], 0, &cols);
        assert_eq!(n, 0, "устаревший фильтр пропустил B вместо удаленной A");
    }

    #[test]
    fn shift_navigation_selects_display_interval_not_source_interval() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let rows = [row(1, "A"), row(2, "C"), row(3, "B")];
        let mut st = TableState::new();
        st.set_sort(Some((0, true)));
        st.select(0);
        table(&rig, &rows, 0, &mut st, vec![]);
        rig.ctx()
            .memory_mut(|m| m.request_focus(Id::new("audit-table")));
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        table(
            &rig,
            &rows,
            0,
            &mut st,
            vec![
                Event::ModifiersChanged(shift),
                ev::key_event(egui::Key::ArrowDown, true, shift),
            ],
        );
        assert_eq!(
            st.selected().collect::<Vec<_>>(),
            vec![0, 2],
            "скрытая между ними source-строка C тоже выделена"
        );
    }

    #[test]
    fn replacement_arena_clears_foreign_selection_and_editor() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut st = TreeState::new();
        let mut arena = TreeArena::new();
        let a = arena.add_root(row(1, "A"));
        let cols = [ColumnDef::new("name").fixed(200.0)];
        let cfg = TreeConfig {
            selection: Selection::Multi,
            text_editable: true,
            ..Default::default()
        };
        st.select(a);
        st.start_editing(a, 0, "draft-A".into());
        for _ in 0..2 {
            rig.frame(vec![], |ui| {
                virtual_tree(
                    ui,
                    Id::new("tree"),
                    &mut arena,
                    &cols,
                    &cfg,
                    &TableTheme::default(),
                    &mut st,
                );
            });
        }
        let mut replacement = TreeArena::new();
        let b = replacement.add_root(row(2, "B"));
        assert_eq!(a, b, "преусловие: локальные идентификаторы совпадают");
        rig.frame(vec![], |ui| {
            virtual_tree(
                ui,
                Id::new("tree"),
                &mut replacement,
                &cols,
                &cfg,
                &TableTheme::default(),
                &mut st,
            );
        });
        assert!(
            !st.is_selected(b) && !st.is_editing(),
            "состояние A переехало на чужой B"
        );
    }

    #[test]
    fn mutable_tree_data_invalidates_filter() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(row(1, "A"));
        let mut st = TreeState::new();
        let cols = [ColumnDef::new("name")];
        st.set_filter("A");
        assert_eq!(st.filtered_len(&arena, &cols), 1);
        arena.get_mut(a).unwrap().data_mut().1 = "B".into();
        assert_eq!(
            st.filtered_len(&arena, &cols),
            0,
            "фильтр stale после легального mutable API"
        );
    }

    #[test]
    fn tree_sort_panic_preserves_reachable_roots() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(row(1, "A"));
        let b = arena.add_root(row(2, "B"));
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            arena.sort_children(None, |_, _| panic!("потребительский comparator"));
        }));
        assert!(caught.is_err());
        assert_eq!(
            arena.roots(),
            &[a, b],
            "живые узлы потеряны из списка корней после unwind"
        );
    }

    #[test]
    fn infinite_column_width_is_sanitized() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut result = vec![];
        rig.frame(vec![], |ui| {
            result = egui_vtable::layout::compute_widths(
                &[0],
                &[ColumnDef::new("x").fixed(f32::INFINITY)],
                &[],
                300.0,
                &TableTheme::default(),
                ui,
            );
        });
        assert!(
            result.iter().all(|w| w.is_finite() && *w >= 0.0),
            "{result:?}"
        );
    }

    #[test]
    fn finite_stretch_weights_do_not_overflow_to_infinity() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut result = vec![];
        rig.frame(vec![], |ui| {
            result = egui_vtable::layout::compute_widths(
                &[0],
                &[ColumnDef::new("x").stretch(f32::MAX)],
                &[],
                300.0,
                &TableTheme::default(),
                ui,
            );
        });
        assert!(
            result.iter().all(|w| w.is_finite()),
            "finite inputs gave {result:?}"
        );
    }

    fn drop_frame(rig: &Rig, input: Vec<Event>) -> Option<egui_vtable::dnd::DropFrame> {
        let mut result = None;
        rig.frame(input, |ui| {
            DragAndDrop::set_payload(
                ui.ctx(),
                egui_vtable::RowDragPayload {
                    source: Id::new("external"),
                    items: egui_vtable::DragItems::Rows(vec![0]),
                },
            );
            result = egui_vtable::dnd::probe_drop(
                ui,
                Rect::from_min_max(Pos2::new(10.0, 10.0), Pos2::new(300.0, 180.0)),
                20.0,
                0,
                0.0,
                8,
            );
        });
        result
    }
    fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn secondary_release_does_not_drop_primary_payload() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let p = Pos2::new(100.0, 40.0);
        drop_frame(
            &rig,
            vec![
                Event::PointerMoved(p),
                button(p, PointerButton::Primary, true),
                button(p, PointerButton::Secondary, true),
            ],
        );
        let frame = drop_frame(&rig, vec![button(p, PointerButton::Secondary, false)]).unwrap();
        assert!(!frame.released, "secondary release завершает primary drag");
    }

    #[test]
    fn drop_uses_release_position_before_later_hover() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let a = Pos2::new(100.0, 20.0);
        let b = Pos2::new(100.0, 100.0);
        drop_frame(
            &rig,
            vec![
                Event::PointerMoved(a),
                button(a, PointerButton::Primary, true),
            ],
        );
        let frame = drop_frame(
            &rig,
            vec![
                button(a, PointerButton::Primary, false),
                Event::PointerMoved(b),
            ],
        )
        .unwrap();
        assert!(frame.released);
        assert_eq!(
            frame.probe.unwrap().display,
            0,
            "сброс уехал с release row 0 на hover row 4"
        );
    }

    #[test]
    fn home_then_append_preserves_explicit_scroll_away_from_tail() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut st = TableState::new();
        let mut rows: Vec<_> = (0..100).map(|i| row(i, "row")).collect();
        let cfg = TableConfig {
            auto_scroll_on_append: true,
            ..Default::default()
        };
        let mut frame = |input| {
            rig.frame(input, |ui| {
                virtual_table(
                    ui,
                    Id::new("tail"),
                    &rows,
                    0,
                    &[ColumnDef::new("x")],
                    &cfg,
                    &TableTheme::default(),
                    &mut st,
                );
            });
        };
        frame(vec![]);
        st.scroll_to_row(99);
        rig.frame(vec![], |ui| {
            virtual_table(
                ui,
                Id::new("tail"),
                &rows,
                0,
                &[ColumnDef::new("x")],
                &cfg,
                &TableTheme::default(),
                &mut st,
            );
        });
        rig.ctx().memory_mut(|m| m.request_focus(Id::new("tail")));
        rig.frame(
            vec![ev::key_event(egui::Key::Home, true, Modifiers::NONE)],
            |ui| {
                virtual_table(
                    ui,
                    Id::new("tail"),
                    &rows,
                    0,
                    &[ColumnDef::new("x")],
                    &cfg,
                    &TableTheme::default(),
                    &mut st,
                );
            },
        );
        assert_eq!(st.scroll_row_debug(), 0.0, "precondition: Home выполнен");
        rows.push(row(100, "new"));
        rig.frame(vec![], |ui| {
            virtual_table(
                ui,
                Id::new("tail"),
                &rows,
                0,
                &[ColumnDef::new("x")],
                &cfg,
                &TableTheme::default(),
                &mut st,
            );
        });
        assert_eq!(
            st.scroll_row_debug(),
            0.0,
            "append отменил намерение пользователя"
        );
    }

    #[test]
    fn control_ordinary_widths_and_identity_index() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut actual_widths = vec![];
        rig.frame(vec![], |ui| {
            let widths = egui_vtable::layout::compute_widths(
                &[0, 1],
                &[
                    ColumnDef::new("A").fixed(100.0),
                    ColumnDef::new("B").stretch(1.0),
                ],
                &[],
                300.0,
                &TableTheme::default(),
                ui,
            );
            actual_widths = widths;
        });
        assert_eq!(actual_widths, vec![100.0, 200.0]);
        let mut st = TableState::new();
        assert_eq!(
            st.filtered_len(&[row(1, "A"), row(2, "B")], 0, &[ColumnDef::new("x")]),
            2
        );
        assert_eq!(st.view(), &[0, 1]);
    }

    #[test]
    fn control_primary_release_without_later_hover() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let a = Pos2::new(100.0, 20.0);
        drop_frame(
            &rig,
            vec![
                Event::PointerMoved(a),
                button(a, PointerButton::Primary, true),
            ],
        );
        let result = drop_frame(&rig, vec![button(a, PointerButton::Primary, false)]).unwrap();
        assert!(result.released);
        assert_eq!(result.probe.unwrap().display, 0);
    }

    #[test]
    fn control_in_place_removed_tree_id_does_not_alias() {
        let mut arena = TreeArena::new();
        let old = arena.add_root(row(1, "A"));
        assert!(arena.remove(old));
        let new = arena.add_root(row(2, "B"));
        assert_ne!(old, new);
        assert!(!arena.contains(old));
        assert!(arena.contains(new));
    }

    #[test]
    fn editor_shape_clip_stays_inside_body() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let rows: Vec<_> = (0..100).map(|i| row(i, "A")).collect();
        let mut st = TableState::new();
        let cols = [ColumnDef::new("name").fixed(200.0)];
        let cfg = TableConfig {
            text_editable: true,
            snap_scroll: false,
            ..Default::default()
        };
        st.start_editing(0, 0, "unique-draft".into());
        let mut body_top = 0.0;
        let mut frame = |st: &mut TableState| {
            rig.frame(vec![], |ui| {
                body_top = ui.cursor().min.y + cfg.row_h;
                virtual_table(
                    ui,
                    Id::new("clip"),
                    &rows,
                    0,
                    &cols,
                    &cfg,
                    &TableTheme::default(),
                    st,
                );
            })
        };
        frame(&mut st);
        frame(&mut st);
        st.set_scroll_row_debug(0.5);
        let output = frame(&mut st);
        let hit = output
            .text_hits()
            .into_iter()
            .find(|t| t.text == "unique-draft")
            .expect("редактор должен рисоваться");
        assert!(
            hit.clip.top() >= body_top,
            "editor clip {:?} пересекает header",
            hit.clip
        );
    }

    #[test]
    fn filtered_lazy_node_remains_expandable() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut arena = TreeArena::new();
        let a = arena.add_root(row(1, "A"));
        assert!(arena.set_expandable(a, true));
        let cols = [ColumnDef::new("name").fixed(200.0)];
        let cfg = TreeConfig::default();
        let mut st = TreeState::new();
        st.set_filter("A");
        rig.frame(vec![], |ui| {
            virtual_tree(
                ui,
                Id::new("lazy"),
                &mut arena,
                &cols,
                &cfg,
                &TableTheme::default(),
                &mut st,
            );
        });
        let output = rig.frame(vec![], |ui| {
            virtual_tree(
                ui,
                Id::new("lazy"),
                &mut arena,
                &cols,
                &cfg,
                &TableTheme::default(),
                &mut st,
            );
        });
        let triangles = output
            .flat()
            .into_iter()
            .filter(|shape| matches!(shape, egui::Shape::Path(p) if p.points.len() == 3))
            .count();
        assert!(
            triangles > 0,
            "matching lazy root потерял affordance раскрытия в фильтре"
        );
    }

    #[test]
    fn control_plain_lazy_node_has_triangle() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut arena = TreeArena::new();
        let a = arena.add_root(row(1, "A"));
        assert!(arena.set_expandable(a, true));
        let mut st = TreeState::new();
        let output = rig.frame(vec![], |ui| {
            virtual_tree(
                ui,
                Id::new("plain-lazy"),
                &mut arena,
                &[ColumnDef::new("name").fixed(200.0)],
                &TreeConfig::default(),
                &TableTheme::default(),
                &mut st,
            );
        });
        assert!(
            output
                .flat()
                .into_iter()
                .any(|shape| matches!(shape, egui::Shape::Path(p) if p.points.len() == 3))
        );
    }

    struct ContextNode;
    impl egui_vtree::TreeNodeCtx<bool> for ContextNode {
        fn cell(&self, _: &bool, _: usize, out: &mut String) {
            out.clear();
            out.push_str("node");
        }
        fn matches(&self, ctx: &bool, _: &str) -> bool {
            *ctx
        }
    }

    #[test]
    fn changed_semantic_context_invalidates_tree_filter() {
        let mut arena = TreeArena::new();
        arena.add_root(ContextNode);
        let mut st = TreeState::new();
        st.set_filter("active");
        let cols = [ColumnDef::new("name")];
        assert_eq!(st.filtered_len_with(&arena, &true, &cols), 1);
        assert_eq!(
            st.filtered_len_with(&arena, &false, &cols),
            0,
            "изменение semantic context незаметно кешу"
        );
    }

    #[test]
    fn control_idle_virtualization_calls_only_visible_cells() {
        use std::cell::Cell;
        use std::rc::Rc;
        struct CountRow(Rc<Cell<usize>>);
        impl TableRow for CountRow {
            fn cell(&self, _: usize, out: &mut String) {
                self.0.set(self.0.get() + 1);
                out.clear();
                out.push('x');
            }
            fn compare(&self, _: &Self, _: usize) -> Ordering {
                Ordering::Equal
            }
            fn matches(&self, _: &str) -> bool {
                true
            }
        }
        let counter = Rc::new(Cell::new(0));
        let rows: Vec<_> = (0..100_000)
            .map(|_| CountRow(Rc::clone(&counter)))
            .collect();
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let mut st = TableState::new();
        for _ in 0..3 {
            counter.set(0);
            rig.frame(vec![], |ui| {
                virtual_table(
                    ui,
                    Id::new("large"),
                    &rows,
                    0,
                    &[ColumnDef::new("x").fixed(200.0)],
                    &TableConfig::default(),
                    &TableTheme::default(),
                    &mut st,
                );
            });
            assert!(
                counter.get() > 0 && counter.get() <= 12,
                "cell calls {} при 100000 строк",
                counter.get()
            );
        }
    }

    #[test]
    fn column_resize_applies_last_motion_on_release() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let theme = TableTheme::default();
        let cols = [
            ColumnDef::new("A").fixed(100.0),
            ColumnDef::new("B").fixed(200.0),
        ];
        let mut width = 100.0;
        let mut hidden = vec![];
        let mut frame = |input| {
            rig.frame(input, |ui| {
                let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 20.0));
                let painter = ui.painter_at(rect);
                let outcome = egui_vtable::paint::draw_header(
                    ui,
                    Id::new("resize"),
                    &painter,
                    rect,
                    &[0, 1],
                    &[width, 200.0],
                    &[0.0, width, width + 200.0],
                    &cols,
                    true,
                    "Колонки",
                    &theme,
                    None,
                    &mut hidden,
                );
                if let Some((_, new_width)) = outcome.resized {
                    width = new_width;
                }
            });
            width
        };
        let a = Pos2::new(100.0, 10.0);
        let b = Pos2::new(110.0, 10.0);
        let c = Pos2::new(130.0, 10.0);
        frame(vec![]);
        frame(vec![
            Event::PointerMoved(a),
            button(a, PointerButton::Primary, true),
        ]);
        let moved = frame(vec![Event::PointerMoved(b)]);
        assert_eq!(
            moved, 110.0,
            "precondition: drag уже применил первую часть движения"
        );
        frame(vec![
            Event::PointerMoved(c),
            button(c, PointerButton::Primary, false),
        ]);
        assert_eq!(width, 130.0, "финальное движение release не применилось");
    }

    #[test]
    fn long_button_label_clip_stays_inside_its_cell() {
        let rig = Rig::new([400.0, 200.0]).warmed_up();
        let rect = Rect::from_min_max(Pos2::new(20.0, 20.0), Pos2::new(60.0, 34.0));
        let output = rig.frame(vec![], |ui| {
            let response = ui.interact(rect, Id::new("button-cell"), egui::Sense::click());
            egui_vtable::paint::draw_button(
                ui.painter(),
                rect,
                "extremely-long-label-crosses-neighbour",
                &response,
                &TableTheme::default(),
                egui::FontId::proportional(13.0),
                egui::Color32::WHITE,
            );
        });
        let hit = output
            .text_hits()
            .into_iter()
            .find(|t| t.text == "extremely-long-label-crosses-neighbour")
            .unwrap();
        assert!(
            hit.clip.left() >= rect.left() && hit.clip.right() <= rect.right(),
            "button clip {:?} не ограничен cell {:?}",
            hit.clip,
            rect
        );
    }
}
