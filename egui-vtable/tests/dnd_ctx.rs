//! Перетаскивание строк таблицы — вторая заявка VectRE (2026-09-26):
//! вето и подсветка сброса в пустое место под строками
//! (`accepts_drop_empty`), своё после пересборки строк посреди drag (по
//! `key`), подпись у указателя (`drag_label`).
//!
//! Геометрия — как в `dnd.rs`: таблица в `(0,0)–(300,200)`, шапка 20 px,
//! строки по 20 px — строка `i` занимает `y ∈ [20 + 20·i, 40 + 20·i)`.

use std::cmp::Ordering;

use eframe::egui::{Color32, CursorIcon, DragAndDrop, Event, Id, Modifiers, Pos2, Rect, UiBuilder};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use egui_vtable::{
    ColumnDef, DragItems, DropHover, DropPosition, DropPositions, RowDragPayload, TableConfig,
    TableEvents, TableRowCtx, TableState, TableTheme, virtual_table_with,
};

/// Правила таблицы — контекст `virtual_table_with` (как у хаба VectRE:
/// правила сброса живут в контексте, а не в строках).
#[derive(Default)]
struct Policy {
    /// Запретить сброс в пустое место payload'у из этого источника.
    deny_empty_from: Option<Id>,
    /// Рисовать подпись у указателя.
    label: bool,
    /// Отдавать ли строкам ключи.
    keys: bool,
}

struct R(u32);

impl TableRowCtx<Policy> for R {
    fn cell(&self, _ctx: &Policy, _col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "r{}", self.0);
    }
    fn compare(&self, _ctx: &Policy, other: &Self, _col: usize) -> Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, _ctx: &Policy, _needle: &str) -> bool {
        true
    }
    fn key(&self, ctx: &Policy) -> Option<u64> {
        ctx.keys.then_some(u64::from(self.0))
    }
    fn accepts_drop_empty(ctx: &Policy, payload: &RowDragPayload) -> bool {
        ctx.deny_empty_from != Some(payload.source)
    }
    fn drag_label(
        ctx: &Policy,
        payload: &RowDragPayload,
        hover: DropHover<'_, Self, usize>,
    ) -> Option<String> {
        if !ctx.label {
            return None;
        }
        Some(match (hover.allowed, hover.row) {
            (false, _) => "нельзя".to_owned(),
            (true, Some((row, _))) => format!("{} → r{}", payload.len(), row.0),
            (true, None) => format!("{} → в конец", payload.len()),
        })
    }
}

const ID: &str = "dnd-ctx-table";
const TABLE: Rect = Rect {
    min: Pos2::new(0.0, 0.0),
    max: Pos2::new(300.0, 200.0),
};

fn row_center(i: usize) -> Pos2 {
    Pos2::new(100.0, 30.0 + 20.0 * i as f32)
}

struct H {
    rows: Vec<R>,
    version: u64,
    policy: Policy,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    theme: TableTheme,
    state: TableState,
}

impl H {
    fn new(n: u32) -> Self {
        let theme = TableTheme {
            drop_target: Color32::from_rgb(250, 10, 200),
            drop_denied: Color32::from_rgb(255, 0, 1),
            ..TableTheme::default()
        };
        Self {
            rows: (0..n).map(R).collect(),
            version: 0,
            policy: Policy::default(),
            cols: vec![ColumnDef::new("a").fixed(200.0)],
            cfg: TableConfig {
                drag_rows: true,
                accept_drops: true,
                drop_positions: DropPositions::INTO,
                ..TableConfig::default()
            },
            theme,
            state: TableState::new(),
        }
    }

    fn frame(&mut self, rig: &Rig, events: Vec<Event>) -> (FrameOutput, TableEvents) {
        let mut ev_out = TableEvents::default();
        let out = rig.frame(events, |ui| {
            ev_out = ui
                .scope_builder(UiBuilder::new().max_rect(TABLE), |ui| {
                    virtual_table_with(
                        ui,
                        Id::unique(ID),
                        &self.rows,
                        &self.policy,
                        self.version,
                        &self.cols,
                        &self.cfg,
                        &self.theme,
                        &mut self.state,
                    )
                })
                .inner;
        });
        (out, ev_out)
    }

    fn step(&mut self, rig: &Rig, events: Vec<Event>) -> TableEvents {
        self.frame(rig, events).1
    }

    fn at(&mut self, rig: &Rig, p: Pos2) -> (FrameOutput, TableEvents) {
        self.frame(rig, vec![Event::PointerMoved(p)])
    }

    fn start_drag(&mut self, rig: &Rig, from: Pos2, to: Pos2) -> Option<usize> {
        let _ = self.step(rig, ev::press(from, Modifiers::NONE));
        let a = self.at(rig, from + (to - from) * 0.5).1;
        let b = self.at(rig, to).1;
        a.drag_started.or(b.drag_started)
    }

    fn release(&mut self, rig: &Rig, p: Pos2) -> TableEvents {
        self.step(rig, ev::release(p, Modifiers::NONE))
    }

    /// Пересобрать строки посреди drag: новая строка в начале сдвигает все
    /// индексы на один; версия строк — новая.
    fn rebuild_with_new_first_row(&mut self) {
        let mut rows = vec![R(1000)];
        rows.append(&mut self.rows);
        self.rows = rows;
        self.version += 1;
    }
}

fn rig() -> Rig {
    Rig::new([400.0, 300.0]).warmed_up()
}

/// Прямоугольники с рамкой цвета `c`.
fn stroked(out: &FrameOutput, c: Color32) -> Vec<Rect> {
    out.rects()
        .into_iter()
        .filter(|r| r.stroke.color == c)
        .map(|r| r.rect)
        .collect()
}

// ─── Пустое место под строками ─────────────────────────────────────────

#[test]
fn empty_space_is_allowed_by_default_and_highlighted() {
    let rig = rig();
    let mut h = H::new(3);
    h.step(&rig, vec![]);
    assert_eq!(h.start_drag(&rig, row_center(0), row_center(1)), Some(0));
    let empty = Pos2::new(100.0, 150.0);
    let (out, e) = h.at(&rig, empty);
    assert!(e.drop_allowed() && e.drop_hover.is_none() && e.drop_position.is_none());
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    // Рамка от низа последней строки (y = 80) до низа тела.
    let frames = stroked(&out, h.theme.drop_target);
    assert_eq!(frames.len(), 1, "подсветка пустой зоны: {frames:?}");
    let f = frames[0];
    assert!(f.top() >= 80.0 && f.top() < 82.0, "{f:?}");
    assert!(f.bottom() <= 200.0 && f.bottom() > 197.0, "{f:?}");
    assert!(stroked(&out, h.theme.drop_denied).is_empty());

    // Без `drop_highlight` — события есть, рамки нет.
    h.cfg.drop_highlight = false;
    let (out, e) = h.at(&rig, empty);
    assert!(e.drop_allowed());
    assert!(stroked(&out, h.theme.drop_target).is_empty());
    h.cfg.drop_highlight = true;

    let e = h.release(&rig, empty);
    assert!(e.dropped && e.dropped_on.is_none());
}

#[test]
fn empty_space_veto_denies_drop() {
    let rig = rig();
    let mut h = H::new(3);
    // Свои строки в пустое место своей же таблицы — нельзя (хаб VectRE:
    // «свободные» — цель целиком, но не для payload из самих себя).
    h.policy.deny_empty_from = Some(Id::unique(ID));
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(0), row_center(1));
    let empty = Pos2::new(100.0, 150.0);
    let (out, e) = h.at(&rig, empty);
    assert!(!e.drop_allowed() && e.drop_payload.is_none(), "{e:?}");
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    let denied = stroked(&out, h.theme.drop_denied);
    assert_eq!(denied.len(), 1, "отметка «нельзя» на пустой зоне");
    assert!(denied[0].top() >= 80.0);
    assert!(stroked(&out, h.theme.drop_target).is_empty());
    // Строки остаются целями.
    let (out, e) = h.at(&rig, row_center(2));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(2));
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    let e = h.release(&rig, empty);
    assert!(!e.dropped && e.dropped_on.is_none(), "сброса нет: {e:?}");
    h.step(&rig, vec![]);

    // Чужой payload в пустое место — можно.
    DragAndDrop::set_payload(
        rig.ctx(),
        RowDragPayload {
            source: Id::unique("other"),
            items: DragItems::Rows(vec![7]),
        },
    );
    let _ = h.step(&rig, ev::press(Pos2::new(350.0, 250.0), Modifiers::NONE));
    let (out, e) = h.at(&rig, empty);
    assert!(e.drop_allowed());
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    let e = h.release(&rig, empty);
    assert!(e.dropped && e.dropped_on.is_none());
}

#[test]
fn empty_table_is_one_empty_zone() {
    let rig = rig();
    let mut h = H::new(0);
    h.step(&rig, vec![]);
    DragAndDrop::set_payload(
        rig.ctx(),
        RowDragPayload {
            source: Id::unique("other"),
            items: DragItems::Rows(vec![1]),
        },
    );
    let _ = h.step(&rig, ev::press(Pos2::new(350.0, 250.0), Modifiers::NONE));
    let (out, e) = h.at(&rig, Pos2::new(100.0, 60.0));
    assert!(e.drop_allowed());
    let frames = stroked(&out, h.theme.drop_target);
    assert_eq!(frames.len(), 1);
    assert!(
        frames[0].top() >= 20.0 && frames[0].top() < 22.0,
        "от шапки"
    );
    h.release(&rig, Pos2::new(100.0, 60.0));
}

// ─── Пересборка строк посреди drag ─────────────────────────────────────

#[test]
fn own_row_is_found_by_key_after_rows_rebuild() {
    let rig = rig();
    let mut h = H::new(8);
    h.policy.keys = true;
    h.step(&rig, vec![]);
    assert_eq!(h.start_drag(&rig, row_center(3), row_center(5)), Some(3));
    let (_, e) = h.at(&rig, row_center(3));
    assert!(e.drop_hover.is_none(), "до пересборки: своя строка 3");

    // Строки пересобраны: r3 теперь в индексе 4, в индексе 3 — r2.
    h.rebuild_with_new_first_row();
    let (out, e) = h.at(&rig, row_center(3));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(3), "r2 — чужая строка");
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    let (out, e) = h.at(&rig, row_center(4));
    assert!(e.drop_hover.is_none(), "r3 — своя по ключу: {e:?}");
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    let e = h.release(&rig, row_center(3));
    assert_eq!(e.dropped_on, Some(3));
    assert!(!h.step(&rig, vec![]).dragging);
}

#[test]
fn own_selection_is_found_by_key_after_rows_rebuild() {
    let rig = rig().sync_modifiers(ModifierSync::FromKeysAndPointer);
    let mut h = H::new(8);
    h.policy.keys = true;
    h.step(&rig, vec![]);
    h.step(&rig, ev::click(row_center(2), Modifiers::NONE));
    h.step(&rig, ev::click(row_center(3), Modifiers::SHIFT));
    assert_eq!(h.start_drag(&rig, row_center(2), row_center(6)), Some(2));
    h.rebuild_with_new_first_row();
    // r2, r3 — теперь индексы 3, 4; индекс 2 — r1.
    for (i, own) in [(2, false), (3, true), (4, true), (5, false)] {
        let (_, e) = h.at(&rig, row_center(i));
        assert_eq!(e.drop_hover.is_none(), own, "индекс {i}: {e:?}");
    }
    h.release(&rig, row_center(5));
}

#[test]
fn without_keys_rows_rebuild_forgets_own_rows() {
    let rig = rig();
    let mut h = H::new(8);
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(3), row_center(5));
    h.rebuild_with_new_first_row();
    // Ключей нет — свои строки не узнать: индекс 3 (прежний «свой») больше
    // не отбраковывается по устаревшему индексу, решает `accepts_drop`.
    for i in [3, 4] {
        let (_, e) = h.at(&rig, row_center(i));
        assert_eq!(e.drop_hover.map(|x| x.0), Some(i));
    }
    h.release(&rig, row_center(5));
}

// ─── Подпись у указателя ───────────────────────────────────────────────

#[test]
fn drag_label_is_off_by_default() {
    let rig = rig();
    let mut h = H::new(8);
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(1), row_center(4));
    let (out, e) = h.at(&rig, row_center(5));
    assert!(e.drop_hover.is_some());
    assert!(
        out.texts().iter().all(|t| !t.contains('→')),
        "{:?}",
        out.texts()
    );
    h.release(&rig, row_center(5));
}

#[test]
fn drag_label_follows_target_and_permission() {
    let rig = rig();
    let mut h = H::new(3);
    h.policy.label = true;
    h.policy.deny_empty_from = Some(Id::unique("never"));
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(0), row_center(1));

    let p = row_center(2);
    let (out, _) = h.at(&rig, p);
    let hit = out.find_text("1 → r2").expect("подпись над строкой");
    assert!(hit.pos.x > p.x && hit.pos.y > p.y, "справа снизу");
    assert!(
        out.rects()
            .iter()
            .any(|r| r.fill == h.theme.bg && r.stroke.color == h.theme.drop_target),
        "фон и рамка — из темы"
    );

    let (out, _) = h.at(&rig, row_center(0));
    assert!(out.has_text("нельзя"), "своя строка — «нельзя»");
    assert!(
        out.rects()
            .iter()
            .any(|r| r.fill == h.theme.bg && r.stroke.color == h.theme.drop_denied)
    );

    let (out, _) = h.at(&rig, Pos2::new(100.0, 150.0));
    assert!(out.has_text("1 → в конец"), "пустое место");

    let e = h.release(&rig, Pos2::new(100.0, 150.0));
    assert!(e.dropped);
    let (out, _) = h.frame(&rig, vec![]);
    assert!(!out.has_text("1 → в конец"), "после сброса подписи нет");
}

#[test]
fn drag_label_stays_inside_window() {
    let rig = Rig::new([300.0, 200.0]).warmed_up();
    let mut h = H::new(3);
    h.policy.label = true;
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(0), row_center(1));
    let (out, _) = h.at(&rig, Pos2::new(295.0, 196.0));
    let hit = out.find_text("1 → в конец").expect("подпись");
    let screen = Rect::from_min_size(Pos2::ZERO, rig.size());
    let r = Rect::from_min_size(hit.pos, hit.galley.size());
    assert!(screen.contains_rect(r), "{r:?}");
    h.release(&rig, Pos2::new(100.0, 150.0));
}

#[test]
fn drop_position_type_is_reexported() {
    // `DropHover::position` — та же `DropPosition`, что в событиях.
    let h: DropHover<'_, R, usize> = DropHover {
        row: None,
        position: Some(DropPosition::Into),
        allowed: true,
    };
    let copy = h;
    assert_eq!(copy.position, Some(DropPosition::Into));
    assert!(format!("{h:?}").contains("Into"));
}

// ─── Шапка — зона «нельзя», drop_hovering, публичная подпись (RV-H H5) ──

#[test]
fn header_is_a_denied_zone_with_label_cursor_and_hovering() {
    let rig = rig();
    let mut h = H::new(3);
    h.policy.label = true;
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(0), row_center(1));

    // Над шапкой (y < 20): «нельзя», NoDrop, drop_hovering = Some(false).
    let p = Pos2::new(100.0, 10.0);
    let (out, e) = h.at(&rig, p);
    assert!(out.has_text("нельзя"), "{:?}", out.texts());
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    assert_eq!(e.drop_hovering, Some(false));
    assert!(!e.drop_allowed() && e.drop_hover.is_none() && !e.dropped);
    assert!(
        out.rects()
            .iter()
            .any(|r| r.fill == h.theme.bg && r.stroke.color == h.theme.drop_denied),
        "рамка подписи — drop_denied"
    );
    // Отпускание над шапкой — не сброс.
    let e = h.release(&rig, p);
    assert!(!e.dropped && e.dropped_on.is_none());
}

#[test]
fn drop_hovering_and_body_rect_describe_the_pointer_zone() {
    let rig = rig();
    let mut h = H::new(3);
    h.step(&rig, vec![]);
    let (_, idle) = h.frame(&rig, vec![]);
    assert_eq!(idle.drop_hovering, None, "без payload ничего");
    let body = idle.body_rect.expect("прямоугольник тела");
    assert_eq!(body.top(), 20.0, "под шапкой");
    assert!(body.bottom() >= 199.0);
    h.start_drag(&rig, row_center(0), row_center(1));
    let (_, e) = h.at(&rig, row_center(2));
    assert_eq!(e.drop_hovering, Some(true));
    assert!(e.drop_allowed());
    // Своя строка — над телом, но сброс запрещён.
    let (_, e) = h.at(&rig, row_center(0));
    assert_eq!(e.drop_hovering, Some(false));
    assert!(!e.drop_allowed());
    // Вне таблицы (ниже её прямоугольника) — ничего.
    let (_, e) = h.at(&rig, Pos2::new(100.0, 250.0));
    assert_eq!(e.drop_hovering, None);
    h.release(&rig, Pos2::new(100.0, 250.0));
}

#[test]
fn no_header_or_no_accept_drops_means_no_header_zone() {
    let rig = rig();
    let mut h = H::new(3);
    h.policy.label = true;
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(0), row_center(1));
    h.cfg.header = false;
    // Без шапки на y = 30 лежит строка 1 (не «нельзя»): шапочной зоны нет.
    let (out, e) = h.at(&rig, Pos2::new(100.0, 30.0));
    assert!(!out.has_text("нельзя"));
    assert_eq!(e.drop_hovering, Some(true));
    h.cfg.header = true;
    h.cfg.accept_drops = false;
    let (out, e) = h.at(&rig, Pos2::new(100.0, 10.0));
    assert!(!out.has_text("нельзя") && e.drop_hovering.is_none());
    h.release(&rig, Pos2::new(100.0, 10.0));
}

#[test]
fn theme_paint_drag_label_matches_widget_label_style() {
    let rig = rig();
    let theme = TableTheme {
        drop_target: Color32::from_rgb(10, 250, 10),
        drop_denied: Color32::from_rgb(250, 10, 10),
        ..TableTheme::default()
    };
    for (allowed, border) in [(true, theme.drop_target), (false, theme.drop_denied)] {
        let out = rig.frame(vec![], |ui| {
            theme.paint_drag_label(
                ui.ctx(),
                Id::unique("host"),
                Pos2::new(50.0, 50.0),
                "3 — сюда",
                allowed,
            );
        });
        let hit = out.find_text("3 — сюда").expect("подпись хоста");
        assert!(hit.pos.x > 50.0 && hit.pos.y > 50.0);
        assert!(
            out.rects()
                .iter()
                .any(|r| r.fill == theme.bg && r.stroke.color == border),
            "фон и рамка из темы (allowed = {allowed})"
        );
    }
}
