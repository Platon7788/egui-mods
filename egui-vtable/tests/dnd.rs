//! Перетаскивание строк таблицы (заявка VectRE 2026-09-25): opt-in флаги,
//! начало drag по порогу egui, цель сброса и позиции, запреты строк,
//! мультивыделение, подсветка, автопрокрутка, Esc, совместимость с
//! редактором, отсутствие перерисовок после drag.
//!
//! Геометрия: таблица в `(0,0)–(300,200)`, шапка 20 px, строки по 20 px —
//! строка `i` занимает `y ∈ [20 + 20·i, 40 + 20·i)`; при 200 строках —
//! полоса прокрутки `x ∈ [290, 300)`.

use std::cmp::Ordering;
use std::time::Duration;

use eframe::egui::{
    Color32, CursorIcon, DragAndDrop, Event, Id, Key, Modifiers, Pos2, Rect, UiBuilder, Vec2,
};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use egui_vtable::dnd::drop_position;
use egui_vtable::{
    ColumnDef, DragItems, DropPosition, DropPositions, RowDragPayload, TableConfig, TableEvents,
    TableRow, TableState, TableTheme, virtual_table,
};

#[derive(Clone)]
struct R {
    n: u32,
    draggable: bool,
    /// Принимать сброс только в эти позиции (`None` — во все).
    accept: Option<DropPositions>,
    /// Принимать сброс только из этого источника.
    only_from: Option<Id>,
}

impl R {
    fn new(n: u32) -> Self {
        Self {
            n,
            draggable: true,
            accept: None,
            only_from: None,
        }
    }
}

impl TableRow for R {
    fn cell(&self, _col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "r{}", self.n);
    }
    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.n.cmp(&other.n)
    }
    fn matches(&self, _needle: &str) -> bool {
        true
    }
    fn cell_editable(&self, _col: usize) -> bool {
        true
    }
    fn draggable(&self) -> bool {
        self.draggable
    }
    fn accepts_drop(&self, payload: &RowDragPayload, pos: DropPosition) -> bool {
        self.accept.is_none_or(|a| a.allows(pos))
            && self.only_from.is_none_or(|s| s == payload.source)
    }
}

const ID: &str = "dnd-table";
const TABLE: Rect = Rect {
    min: Pos2::new(0.0, 0.0),
    max: Pos2::new(300.0, 200.0),
};

/// Центр строки `i` (без прокрутки).
fn row_center(i: usize) -> Pos2 {
    Pos2::new(100.0, 30.0 + 20.0 * i as f32)
}

/// Прямоугольник строки `i` на экране (без прокрутки; тело — до полосы
/// прокрутки при 200 строках).
fn row_rect(i: usize) -> Rect {
    let y = 20.0 + 20.0 * i as f32;
    Rect::from_min_max(Pos2::new(0.0, y), Pos2::new(290.0, y + 20.0))
}

/// Точка на доле `f` высоты строки `i`.
fn row_at(i: usize, f: f32) -> Pos2 {
    Pos2::new(100.0, row_rect(i).top() + 20.0 * f)
}

struct H {
    rows: Vec<R>,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    theme: TableTheme,
    state: TableState,
}

impl H {
    /// Таблица из `n` строк — источник и цель (`drag_rows`, `accept_drops`).
    fn new(n: usize) -> Self {
        Self {
            rows: (0..n as u32).map(R::new).collect(),
            cols: vec![
                ColumnDef::new("a").fixed(80.0),
                ColumnDef::new("b").fixed(120.0),
            ],
            cfg: TableConfig {
                drag_rows: true,
                accept_drops: true,
                ..TableConfig::default()
            },
            theme: TableTheme::default(),
            state: TableState::new(),
        }
    }

    fn frame(&mut self, rig: &Rig, events: Vec<Event>) -> (FrameOutput, TableEvents) {
        let mut ev_out = TableEvents::default();
        let out = rig.frame(events, |ui| {
            ev_out = ui
                .scope_builder(UiBuilder::new().max_rect(TABLE), |ui| {
                    virtual_table(
                        ui,
                        Id::unique(ID),
                        &self.rows,
                        0,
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

    fn moved(&mut self, rig: &Rig, p: Pos2) -> TableEvents {
        self.step(rig, vec![Event::PointerMoved(p)])
    }

    /// Нажать в `from` и сдвинуть за порог к `to` (два кадра движения);
    /// `drag_started` — из любого из них.
    fn start_drag(&mut self, rig: &Rig, from: Pos2, to: Pos2) -> (bool, Option<usize>) {
        let _ = self.step(rig, ev::press(from, Modifiers::NONE));
        let a = self.moved(rig, from + (to - from) * 0.5);
        let b = self.moved(rig, to);
        (b.dragging, a.drag_started.or(b.drag_started))
    }

    fn release(&mut self, rig: &Rig, p: Pos2) -> TableEvents {
        self.step(rig, ev::release(p, Modifiers::NONE))
    }
}

fn rig() -> Rig {
    Rig::new([400.0, 300.0]).warmed_up()
}

fn payload(rig: &Rig) -> Option<RowDragPayload> {
    DragAndDrop::payload::<RowDragPayload>(rig.ctx()).map(|p| (*p).clone())
}

/// Пустые ли все поля перетаскивания в событии.
fn no_dnd(e: &TableEvents) -> bool {
    e.drag_started.is_none()
        && !e.dragging
        && e.drop_hover.is_none()
        && e.dropped_on.is_none()
        && e.drop_position.is_none()
        && !e.drop_allowed()
        && !e.dropped
        && e.drop_payload.is_none()
}

#[test]
fn defaults_are_off() {
    let cfg = TableConfig::default();
    assert!(!cfg.drag_rows && !cfg.accept_drops);
    assert_eq!(cfg.drop_positions, DropPositions::BETWEEN);
    assert!(cfg.drop_highlight);
}

#[test]
fn flags_off_change_nothing() {
    let rig = rig();
    let mut h = H::new(200);
    h.cfg = TableConfig::default();
    h.step(&rig, vec![]);
    // Перетаскивание по строкам: ни событий, ни payload, ни курсора.
    let _ = h.step(&rig, ev::press(row_center(2), Modifiers::NONE));
    for p in [row_center(3), row_center(6), Pos2::new(100.0, 197.0)] {
        let (out, e) = h.frame(&rig, vec![Event::PointerMoved(p)]);
        assert!(no_dnd(&e), "{e:?}");
        assert_ne!(out.cursor_icon(), CursorIcon::Grabbing);
        assert_ne!(out.cursor_icon(), CursorIcon::NoDrop);
    }
    assert!(payload(&rig).is_none());
    // Указатель у нижней кромки — автопрокрутки нет.
    h.step(&rig, vec![]);
    assert_eq!(h.state.scroll_row(), 0.0);
    let e = h.release(&rig, Pos2::new(100.0, 197.0));
    assert!(no_dnd(&e));
    // Чужой payload над таблицей без accept_drops — не цель.
    let mut src = H::new(3);
    src.cfg.accept_drops = false;
    DragAndDrop::set_payload(
        rig.ctx(),
        RowDragPayload {
            source: Id::unique("other"),
            items: DragItems::Rows(vec![0]),
        },
    );
    let e = h.moved(&rig, row_center(4));
    assert!(no_dnd(&e), "без accept_drops payload не виден");
    DragAndDrop::clear_payload(rig.ctx());
    // Клик и выделение — как раньше.
    let e = h.step(&rig, ev::click(row_center(5), Modifiers::NONE));
    assert_eq!(e.clicked, Some(5));
    assert!(h.state.is_selected(5));
}

#[test]
fn drag_starts_only_past_egui_threshold() {
    let rig = rig();
    let mut h = H::new(200);
    h.cfg.accept_drops = false;
    h.step(&rig, vec![]);
    let from = row_center(3);
    let e = h.step(&rig, ev::press(from, Modifiers::NONE));
    assert_eq!(e.drag_started, None, "нажатие — ещё не drag");
    let e = h.moved(&rig, from + Vec2::new(0.0, 2.0));
    assert_eq!(e.drag_started, None, "2 px — в пределах порога клика");
    assert!(!e.dragging);
    assert!(payload(&rig).is_none());

    let e = h.moved(&rig, from + Vec2::new(0.0, 25.0));
    assert_eq!(e.drag_started, Some(3), "за порогом — drag строки 3");
    assert!(e.dragging);
    assert_eq!(
        payload(&rig),
        Some(RowDragPayload {
            source: Id::unique(ID),
            items: DragItems::Rows(vec![3]),
        })
    );
    let e = h.moved(&rig, from + Vec2::new(0.0, 40.0));
    assert_eq!(e.drag_started, None, "событие — один кадр");
    assert!(e.dragging);
    assert!(
        e.drop_hover.is_none(),
        "без accept_drops своя таблица не цель"
    );

    let e = h.release(&rig, from + Vec2::new(0.0, 40.0));
    assert!(!e.dragging && e.clicked.is_none(), "drag — не клик");
    assert!(!h.step(&rig, vec![]).dragging);
    assert!(payload(&rig).is_none(), "payload снят после отпускания");
    assert_eq!(h.state.selection_len(), 0, "drag не меняет выделение");
}

#[test]
fn non_draggable_row_does_not_start_drag() {
    let rig = rig();
    let mut h = H::new(50);
    h.rows[2].draggable = false;
    h.step(&rig, vec![]);
    let (dragging, started) = h.start_drag(&rig, row_center(2), row_center(6));
    assert!(!dragging && started.is_none());
    assert!(payload(&rig).is_none());
    h.release(&rig, row_center(6));
    let (dragging, started) = h.start_drag(&rig, row_center(3), row_center(6));
    assert!(dragging && started == Some(3), "соседняя строка тащится");
    h.release(&rig, row_center(6));
}

#[test]
fn press_on_scrollbar_header_or_resizer_does_not_start_row_drag() {
    let rig = rig();
    let mut h = H::new(200);
    h.step(&rig, vec![]);
    for (what, from) in [
        ("полоса прокрутки (ползунок)", Pos2::new(295.0, 30.0)),
        ("полоса прокрутки (дорожка)", Pos2::new(295.0, 150.0)),
        ("полоса прокрутки у кромки тела", Pos2::new(291.0, 150.0)),
        ("заголовок", Pos2::new(40.0, 10.0)),
        ("ресайзер колонки", Pos2::new(80.0, 10.0)),
        ("низ заголовка", Pos2::new(40.0, 19.0)),
    ] {
        let to = from + Vec2::new(-30.0, 60.0);
        let (dragging, started) = h.start_drag(&rig, from, to);
        assert_eq!(started, None, "{what}: drag строки не начат");
        assert!(!dragging, "{what}");
        assert!(payload(&rig).is_none(), "{what}: payload нет");
        let e = h.release(&rig, to);
        assert!(no_dnd(&e), "{what}: без payload целей нет");
        h.step(&rig, vec![]);
    }
}

#[test]
fn drop_hover_and_dropped_on_within_one_table() {
    let rig = rig();
    let mut h = H::new(50);
    h.cfg.drop_positions = DropPositions::INTO;
    h.step(&rig, vec![]);
    let (_, started) = h.start_drag(&rig, row_center(3), row_center(4));
    assert_eq!(started, Some(3));
    let e = h.moved(&rig, row_center(4));
    assert_eq!(e.drop_hover, Some((4, row_rect(4))));
    assert_eq!(e.drop_position, Some(DropPosition::Into));
    assert!(e.drop_allowed());

    // Своя строка — не цель.
    let (out, e) = h.frame(&rig, vec![Event::PointerMoved(row_center(3))]);
    assert_eq!(e.drop_hover, None, "перетаскиваемая строка — не цель");
    assert!(!e.drop_allowed());
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);

    let (out, e) = h.frame(&rig, vec![Event::PointerMoved(row_center(8))]);
    assert_eq!(e.drop_hover.map(|x| x.0), Some(8));
    assert_eq!(out.cursor_icon(), CursorIcon::Grabbing);
    assert!(e.dropped_on.is_none(), "до отпускания сброса нет");

    let e = h.release(&rig, row_center(8));
    assert_eq!(e.dropped_on, Some(8));
    assert!(e.dropped);
    assert_eq!(e.drop_position, Some(DropPosition::Into));
    assert_eq!(
        e.drop_payload
            .as_deref()
            .and_then(RowDragPayload::rows_iter)
            .map(Iterator::collect::<Vec<_>>),
        Some(vec![3])
    );
    let e = h.step(&rig, vec![]);
    assert!(no_dnd(&e));
}

#[test]
fn drop_into_empty_space_below_rows() {
    let rig = rig();
    let mut h = H::new(3);
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(0), row_center(1));
    let empty = Pos2::new(100.0, 150.0);
    let e = h.moved(&rig, empty);
    assert!(e.drop_allowed(), "пустое место под строками — тоже цель");
    assert!(e.drop_hover.is_none());
    let e = h.release(&rig, empty);
    assert!(e.dropped);
    assert_eq!(e.dropped_on, None);
}

#[test]
fn drop_positions_by_zone() {
    let r = row_rect(5);
    let y = |f: f32| r.top() + r.height() * f;
    use DropPosition::{After, Before, Into};
    let only = |before, into, after| DropPositions {
        before,
        into,
        after,
    };
    assert_eq!(drop_position(DropPositions::NONE, r, y(0.5)), None);
    assert_eq!(drop_position(DropPositions::INTO, r, y(0.1)), Some(Into));
    assert_eq!(
        drop_position(DropPositions::BETWEEN, r, y(0.4)),
        Some(Before)
    );
    assert_eq!(
        drop_position(DropPositions::BETWEEN, r, y(0.6)),
        Some(After)
    );
    assert_eq!(drop_position(DropPositions::ALL, r, y(0.1)), Some(Before));
    assert_eq!(drop_position(DropPositions::ALL, r, y(0.5)), Some(Into));
    assert_eq!(drop_position(DropPositions::ALL, r, y(0.9)), Some(After));
    assert_eq!(
        drop_position(only(true, false, false), r, y(0.9)),
        Some(Before)
    );
    assert_eq!(
        drop_position(only(false, false, true), r, y(0.1)),
        Some(After)
    );
    assert_eq!(
        drop_position(only(true, true, false), r, y(0.9)),
        Some(Into)
    );
    assert_eq!(
        drop_position(DropPositions::INTO, r, r.bottom() + 1.0),
        None
    );

    // Через виджет — умолчание таблицы: только «между».
    let rig = rig();
    let mut h = H::new(50);
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(1), row_center(2));
    for (f, want) in [(0.1, Before), (0.45, Before), (0.55, After), (0.9, After)] {
        let e = h.moved(&rig, row_at(6, f));
        assert_eq!(e.drop_hover.map(|x| x.0), Some(6));
        assert_eq!(e.drop_position, Some(want), "доля {f}");
    }
    // Все три позиции.
    h.cfg.drop_positions = DropPositions::ALL;
    for (f, want) in [(0.1, Before), (0.5, Into), (0.9, After)] {
        let e = h.moved(&rig, row_at(6, f));
        assert_eq!(e.drop_position, Some(want), "ALL, доля {f}");
    }
    let e = h.release(&rig, row_at(6, 0.9));
    assert_eq!(e.dropped_on, Some(6));
    assert_eq!(e.drop_position, Some(After));
}

#[test]
fn row_rejecting_drop_is_denied() {
    let rig = rig();
    let mut h = H::new(50);
    h.cfg.drop_positions = DropPositions::ALL;
    h.theme.drop_denied = Color32::from_rgb(255, 0, 1);
    h.rows[6].accept = Some(DropPositions::NONE);
    h.rows[7].accept = Some(DropPositions::BETWEEN); // «внутрь» — нельзя
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(1), row_center(2));

    let (out, e) = h.frame(&rig, vec![Event::PointerMoved(row_center(6))]);
    assert!(e.drop_hover.is_none() && !e.drop_allowed());
    assert_eq!(out.cursor_icon(), CursorIcon::NoDrop);
    let denied: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == h.theme.drop_denied)
        .collect();
    assert_eq!(denied.len(), 1, "отметка «нельзя»");
    assert!(row_rect(6).contains_rect(denied[0].rect));

    let e = h.moved(&rig, row_at(7, 0.1));
    assert_eq!(e.drop_position, Some(DropPosition::Before), "перед — можно");
    let e = h.moved(&rig, row_at(7, 0.5));
    assert!(e.drop_hover.is_none(), "внутрь — нельзя");

    let e = h.release(&rig, row_center(6));
    assert!(
        e.dropped_on.is_none() && !e.dropped,
        "на запрещённую строку сброса нет"
    );
}

#[test]
fn source_filter_through_accepts_drop() {
    let rig = rig();
    let mut h = H::new(20);
    // Строки принимают только из «дерева проектов».
    for r in &mut h.rows {
        r.only_from = Some(Id::unique("projects"));
    }
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(1), row_center(4));
    let e = h.moved(&rig, row_center(5));
    assert!(e.drop_hover.is_none(), "из самой таблицы — нельзя");
    h.release(&rig, row_center(5));
    h.step(&rig, vec![]);

    DragAndDrop::set_payload(
        rig.ctx(),
        RowDragPayload {
            source: Id::unique("projects"),
            items: DragItems::Nodes(vec![42]),
        },
    );
    let _ = h.step(&rig, ev::press(row_center(9), Modifiers::NONE));
    let e = h.moved(&rig, row_center(5));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(5), "из «projects» — можно");
    let e = h.release(&rig, row_center(5));
    assert_eq!(e.dropped_on, Some(5));
    assert_eq!(
        e.drop_payload
            .as_deref()
            .and_then(RowDragPayload::node_bits),
        Some(&[42][..])
    );
}

#[test]
fn multi_selection_is_dragged_together() {
    let rig = rig().sync_modifiers(ModifierSync::FromKeysAndPointer);
    let mut h = H::new(50);
    h.step(&rig, vec![]);
    h.step(&rig, ev::click(row_center(2), Modifiers::NONE));
    h.step(&rig, ev::click(row_center(5), Modifiers::SHIFT));
    assert_eq!(h.state.selection_len(), 4);

    let (_, started) = h.start_drag(&rig, row_center(3), row_center(9));
    assert_eq!(started, Some(3));
    assert_eq!(
        payload(&rig).map(|p| p.items),
        Some(DragItems::Rows(vec![2, 3, 4, 5]))
    );
    let e = h.moved(&rig, row_center(4));
    assert_eq!(e.drop_hover, None, "строка выделения тоже перетаскивается");
    let e = h.moved(&rig, row_center(7));
    assert_eq!(e.drop_hover.map(|x| x.0), Some(7));
    let e = h.release(&rig, row_center(7));
    assert_eq!(e.dropped_on, Some(7));
    assert_eq!(h.state.selection_len(), 4, "выделение не тронуто");

    // Строка вне выделения — перетаскивается одна.
    h.step(&rig, vec![]);
    let (_, started) = h.start_drag(&rig, row_center(8), row_center(10));
    assert_eq!(started, Some(8));
    assert_eq!(
        payload(&rig).map(|p| p.items),
        Some(DragItems::Rows(vec![8]))
    );
    let e = h.moved(&rig, row_center(4));
    assert_eq!(
        e.drop_hover.map(|x| x.0),
        Some(4),
        "выделенная строка — цель, если тащат не её"
    );
    h.release(&rig, row_center(4));
    assert_eq!(h.state.selection_len(), 4);
}

#[test]
fn highlight_is_painted_with_theme_color() {
    let rig = rig();
    let mut h = H::new(50);
    h.cfg.drop_positions = DropPositions::ALL;
    h.theme.drop_target = Color32::from_rgb(250, 10, 200);
    let color = h.theme.drop_target;
    h.step(&rig, vec![]);
    let (out, _) = h.frame(&rig, vec![]);
    assert!(
        out.rects()
            .iter()
            .all(|r| r.stroke.color != color && r.fill != color),
        "без перетаскивания подсветки нет"
    );
    h.start_drag(&rig, row_center(1), row_center(2));

    // Into — рамка вокруг строки 6.
    let (out, e) = h.frame(&rig, vec![Event::PointerMoved(row_center(6))]);
    assert_eq!(e.drop_position, Some(DropPosition::Into));
    let frame: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == color)
        .collect();
    assert_eq!(frame.len(), 1, "одна рамка цели");
    assert!(row_rect(6).contains_rect(frame[0].rect));
    assert!(frame[0].rect.height() > 15.0);

    // Before — линия по верхней кромке строки 6.
    let (out, e) = h.frame(&rig, vec![Event::PointerMoved(row_at(6, 0.1))]);
    assert_eq!(e.drop_position, Some(DropPosition::Before));
    let lines = out.rects_with_fill(color);
    assert_eq!(lines.len(), 1, "одна линия «между»");
    assert!((lines[0].rect.center().y - row_rect(6).top()).abs() < 0.01);
    assert!(lines[0].rect.height() <= 2.5);

    // Выключенная подсветка: события есть, фигур нет.
    h.cfg.drop_highlight = false;
    let (out, e) = h.frame(&rig, vec![Event::PointerMoved(row_center(7))]);
    assert_eq!(e.drop_hover.map(|x| x.0), Some(7));
    assert!(out.rects_with_fill(color).is_empty());
    assert!(out.rects().iter().all(|r| r.stroke.color != color));
    h.release(&rig, row_center(7));
}

#[test]
fn autoscroll_near_edges_while_dragging() {
    let rig = rig();
    let mut h = H::new(200);
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(1), row_center(3));
    assert_eq!(h.state.scroll_row(), 0.0);

    // Середина тела — прокрутки нет.
    h.moved(&rig, row_center(4));
    h.step(&rig, vec![]);
    assert_eq!(h.state.scroll_row(), 0.0);

    // У нижней кромки — едет вниз, пока держим, и просит кадры.
    let (out, _) = h.frame(&rig, vec![Event::PointerMoved(Pos2::new(100.0, 197.0))]);
    let mut last = h.state.scroll_row();
    assert!(last > 0.0, "первый кадр у кромки уже прокручивает");
    assert_eq!(out.repaint_delay(), Duration::ZERO, "кадры просит виджет");
    for _ in 0..10 {
        let (out, e) = h.frame(&rig, vec![]);
        let now = h.state.scroll_row();
        assert!(now > last, "прокрутка идёт без движения мыши");
        assert_eq!(out.repaint_delay(), Duration::ZERO);
        assert!(e.drop_hover.is_some(), "цель — строка под указателем");
        last = now;
    }
    // У верхней кромки — обратно.
    h.moved(&rig, Pos2::new(100.0, 22.0));
    let before = h.state.scroll_row();
    h.step(&rig, vec![]);
    assert!(h.state.scroll_row() < before);

    // У предела прокрутки кадры не просятся.
    h.state.set_scroll_row(0.0);
    h.step(&rig, vec![]);
    let (out, _) = h.frame(&rig, vec![]);
    assert_eq!(h.state.scroll_row(), 0.0);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "упёрлись — перерисовок нет"
    );
    h.release(&rig, Pos2::new(100.0, 22.0));
}

/// Задержки перерисовки кадров после перетаскивания у нижней кромки
/// (с автопрокруткой, если таблица — цель) и отпускания.
fn repaints_after_drag(h: &mut H, rig: &Rig) -> Vec<Duration> {
    h.step(rig, vec![]);
    h.start_drag(rig, row_center(2), row_center(6));
    h.moved(rig, Pos2::new(100.0, 196.0)); // у кромки
    h.step(rig, vec![]);
    let e = h.release(rig, Pos2::new(100.0, 196.0));
    assert!(!e.dragging);
    (0..4)
        .map(|_| {
            let (out, e) = h.frame(rig, vec![]);
            assert!(no_dnd(&e));
            out.repaint_delay()
        })
        .collect()
}

#[test]
fn no_repaint_requests_after_drag_ends() {
    let rig = rig();
    let mut on = H::new(200);
    let with_dnd = repaints_after_drag(&mut on, &rig);
    assert!(on.state.scroll_row() > 0.0, "автопрокрутка была");
    // Та же последовательность без drag-флагов — эталон egui: один кадр
    // «досчёта» после ввода egui просит сам.
    let mut off = H::new(200);
    off.cfg = TableConfig::default();
    let baseline = repaints_after_drag(&mut off, &rig);
    assert_eq!(with_dnd, baseline, "drag не добавляет ни одного кадра");
    assert!(
        with_dnd[1..].iter().all(|&d| d == Duration::MAX),
        "после отпускания — тишина: {with_dnd:?}"
    );
}

#[test]
fn escape_cancels_drag() {
    let rig = rig();
    let mut h = H::new(50);
    h.step(&rig, vec![]);
    h.start_drag(&rig, row_center(1), row_center(4));
    assert!(payload(&rig).is_some());
    let e = h.step(&rig, ev::key(Key::Escape, Modifiers::NONE));
    assert!(!e.dragging, "Esc снимает payload");
    assert!(e.drop_hover.is_none());
    let e = h.release(&rig, row_center(4));
    assert!(no_dnd(&e), "после Esc сброса нет: {e:?}");
}

#[test]
fn editing_double_click_and_selection_still_work() {
    let rig = rig().dt(0.05);
    let mut h = H::new(20);
    h.cfg.text_editable = true;
    h.step(&rig, vec![]);
    // Клик выделяет, двойной клик открывает редактор — как без drag.
    let e = h.step(&rig, ev::click(row_center(2), Modifiers::NONE));
    assert_eq!(e.clicked, Some(2));
    assert!(h.state.is_selected(2));
    // Пауза длиннее окна двойного клика — первый клик не сливается с ним.
    rig.set_dt(1.0);
    h.step(&rig, vec![]);
    rig.set_dt(0.05);
    let e = h.step(&rig, ev::double_click(row_center(4), Modifiers::NONE));
    assert_eq!(e.double_clicked, Some(4));
    assert!(h.state.is_editing(), "двойной клик открыл редактор");
    h.step(&rig, vec![]);
    // Сдвиг мыши в редактируемой строке — не drag строки.
    let (dragging, started) =
        h.start_drag(&rig, row_center(4), row_center(4) + Vec2::new(40.0, 0.0));
    assert!(
        !dragging && started.is_none(),
        "из редактора drag не начинается"
    );
    assert!(payload(&rig).is_none());
    h.release(&rig, row_center(4) + Vec2::new(40.0, 0.0));
    assert!(h.state.is_editing(), "редактор цел");
}
