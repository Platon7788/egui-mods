//! Поверхность трейтов строки: потребители (VectRE, E-NxT, NxT-REDB) пишут
//! `impl TableRow for X { fn cell(..) }` и `impl TableRowCtx<C> for X { .. }`
//! с любым подмножеством хуков. Тест переопределяет **все** хуки с точными
//! сигнатурами (поломка источниковой совместимости не соберётся) и проверяет,
//! что мост `TableRow -> TableRowCtx<()>` пересылает каждый из них.

use eframe::egui::{self, Color32, TextureId};
use egui_test_rig::Rig;
use egui_vtable::{
    CellKind, CellStyle, CellTextLayout, CellTextSpan, DropHover, DropPosition, RowDragPayload,
    RowStyle, TableRow, TableRowCtx,
};
use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

static HOVER_UI_CALLED: AtomicBool = AtomicBool::new(false);

struct Full(u32);

impl TableRow for Full {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(&format!("cell{}-{col}", self.0));
    }
    fn cell_display(&self, col: usize, _layout: &CellTextLayout<'_>, out: &mut String) {
        out.clear();
        out.push_str(&format!("disp{}-{col}", self.0));
    }
    fn cell_display_spans(
        &self,
        col: usize,
        _layout: &CellTextLayout<'_>,
        out: &mut Vec<CellTextSpan>,
    ) {
        out.clear();
        out.push(CellTextSpan {
            range: 0..col,
            color: None,
        });
    }
    fn has_hover_ui(&self, col: usize) -> bool {
        col == 1
    }
    fn hover_ui(&self, _col: usize, _ui: &mut egui::Ui) {
        HOVER_UI_CALLED.store(true, AtomicOrdering::SeqCst);
    }
    fn cell_spans(&self, col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
        out.push(CellTextSpan {
            range: col..col + 2,
            color: Some(Color32::RED),
        });
    }
    fn row_style(&self) -> Option<RowStyle> {
        Some(RowStyle {
            bg: Some(Color32::BLUE),
            fg: None,
            weak: true,
        })
    }
    fn cell_style(&self, col: usize) -> Option<CellStyle> {
        (col == 2).then_some(CellStyle {
            bg: Some(Color32::GREEN),
            fg: None,
        })
    }
    fn cell_ui(&self, col: usize, _ui: &mut egui::Ui) -> bool {
        col == 1
    }
    fn cell_enabled(&self, col: usize) -> bool {
        col != 1
    }
    fn cell_kind(&self, col: usize) -> CellKind {
        if col == 0 {
            CellKind::Text
        } else {
            CellKind::Icon
        }
    }
    fn cell_editable(&self, col: usize) -> bool {
        col == 0
    }
    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.0.cmp(&other.0)
    }
    fn compare_dir(&self, other: &Self, col: usize, asc: bool) -> Ordering {
        // Переопределение: «0 всегда последним» независимо от направления.
        if self.0 == 0 {
            return Ordering::Greater;
        }
        if asc {
            TableRow::compare(self, other, col)
        } else {
            TableRow::compare(other, self, col)
        }
    }
    fn matches(&self, needle: &str) -> bool {
        needle.is_empty() || needle == "yes"
    }
    fn key(&self) -> Option<u64> {
        Some(u64::from(self.0) + 100)
    }
    fn hover_text(&self, col: usize) -> Option<String> {
        Some(format!("hover{col}"))
    }
    fn cell_texture(&self, col: usize) -> Option<TextureId> {
        (col == 3).then_some(TextureId::User(7))
    }
    fn draggable(&self) -> bool {
        self.0 != 9
    }
    fn accepts_drop(&self, _payload: &RowDragPayload, pos: DropPosition) -> bool {
        pos == DropPosition::Into
    }
    fn accepts_drop_empty(_payload: &RowDragPayload) -> bool {
        false
    }
    fn drag_label(_payload: &RowDragPayload, hover: DropHover<'_, Self, usize>) -> Option<String> {
        Some(format!("label{}", hover.allowed))
    }
}

/// Прямая реализация `TableRowCtx<u8>` — как у потребителей: каждый хук
/// переопределён, мост из `TableRow` не участвует.
struct Direct;

impl TableRowCtx<u8> for Direct {
    fn cell(&self, ctx: &u8, col: usize, out: &mut String) {
        out.clear();
        out.push_str(&format!("d{ctx}-{col}"));
    }
    fn cell_display(&self, ctx: &u8, col: usize, _layout: &CellTextLayout<'_>, out: &mut String) {
        out.clear();
        out.push_str(&format!("dd{ctx}-{col}"));
    }
    fn cell_display_spans(
        &self,
        _ctx: &u8,
        _col: usize,
        _layout: &CellTextLayout<'_>,
        out: &mut Vec<CellTextSpan>,
    ) {
        out.clear();
    }
    fn has_hover_ui(&self, _ctx: &u8, _col: usize) -> bool {
        true
    }
    fn hover_ui(&self, _ctx: &u8, _col: usize, _ui: &mut egui::Ui) {}
    fn cell_spans(&self, _ctx: &u8, _col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
    }
    fn row_style(&self, _ctx: &u8) -> Option<RowStyle> {
        None
    }
    fn cell_style(&self, _ctx: &u8, _col: usize) -> Option<CellStyle> {
        None
    }
    fn cell_kind(&self, _ctx: &u8, _col: usize) -> CellKind {
        CellKind::Text
    }
    fn cell_ui(&self, _ctx: &u8, col: usize, _ui: &mut egui::Ui) -> bool {
        col == 1
    }
    fn cell_editable(&self, _ctx: &u8, _col: usize) -> bool {
        true
    }
    fn compare(&self, _ctx: &u8, _other: &Self, _col: usize) -> Ordering {
        Ordering::Less
    }
    fn compare_dir(&self, ctx: &u8, other: &Self, col: usize, asc: bool) -> Ordering {
        let o = self.compare(ctx, other, col);
        if asc { o } else { o.reverse() }
    }
    fn matches(&self, _ctx: &u8, _needle: &str) -> bool {
        true
    }
    fn key(&self, ctx: &u8) -> Option<u64> {
        Some(u64::from(*ctx))
    }
    fn hover_text(&self, _ctx: &u8, _col: usize) -> Option<String> {
        None
    }
    fn cell_texture(&self, _ctx: &u8, _col: usize) -> Option<TextureId> {
        None
    }
    fn draggable(&self, _ctx: &u8) -> bool {
        false
    }
    fn accepts_drop(&self, _ctx: &u8, _payload: &RowDragPayload, _pos: DropPosition) -> bool {
        false
    }
    fn accepts_drop_empty(_ctx: &u8, _payload: &RowDragPayload) -> bool
    where
        Self: Sized,
    {
        false
    }
    fn drag_label(
        _ctx: &u8,
        _payload: &RowDragPayload,
        _hover: DropHover<'_, Self, usize>,
    ) -> Option<String>
    where
        Self: Sized,
    {
        None
    }
}

fn payload() -> RowDragPayload {
    RowDragPayload {
        source: egui::Id::unique("src"),
        items: egui_vtable::DragItems::Rows(vec![0]),
    }
}

#[test]
fn table_row_bridge_forwards_every_overridden_hook() {
    let rig = Rig::new([100.0, 100.0]).warmed_up();
    let f = Full(5);
    let g = Full(0);
    let p = payload();
    rig.frame(vec![], |ui| {
        let font = egui::FontId::monospace(12.0);
        let layout = CellTextLayout::new(ui, 50.0, &font);
        let c = &();
        let (mut a, mut b) = (String::new(), String::new());
        let (mut sa, mut sb) = (Vec::new(), Vec::new());

        TableRow::cell(&f, 2, &mut a);
        TableRowCtx::cell(&f, c, 2, &mut b);
        assert_eq!((a.as_str(), b.as_str()), ("cell5-2", "cell5-2"));
        TableRow::cell_display(&f, 3, &layout, &mut a);
        TableRowCtx::cell_display(&f, c, 3, &layout, &mut b);
        assert_eq!((a.as_str(), b.as_str()), ("disp5-3", "disp5-3"));
        TableRow::cell_display_spans(&f, 4, &layout, &mut sa);
        TableRowCtx::cell_display_spans(&f, c, 4, &layout, &mut sb);
        assert_eq!((sa.len(), sb.len()), (1, 1));
        assert_eq!(sa[0].range, sb[0].range);
        TableRow::cell_spans(&f, 1, &mut sa);
        TableRowCtx::cell_spans(&f, c, 1, &mut sb);
        assert_eq!(sa[0].range, 1..3);
        assert_eq!(sb[0].color, Some(Color32::RED));

        assert!(TableRowCtx::has_hover_ui(&f, c, 1) && !TableRowCtx::has_hover_ui(&f, c, 0));
        TableRowCtx::hover_ui(&f, c, 1, ui);
        assert!(HOVER_UI_CALLED.load(AtomicOrdering::SeqCst));
        assert!(TableRowCtx::row_style(&f, c).is_some_and(|s| s.weak));
        assert!(TableRowCtx::cell_style(&f, c, 2).is_some());
        assert!(TableRowCtx::cell_style(&f, c, 1).is_none());
        assert!(matches!(TableRowCtx::cell_kind(&f, c, 1), CellKind::Icon));
        assert!(!TableRowCtx::cell_enabled(&f, c, 1));
        assert!(TableRowCtx::cell_enabled(&f, c, 0));
        assert!(TableRowCtx::cell_ui(&f, c, 1, ui));
        assert!(!TableRowCtx::cell_ui(&f, c, 0, ui));
        assert!(TableRowCtx::cell_editable(&f, c, 0));
        assert_eq!(TableRowCtx::compare(&f, c, &g, 0), Ordering::Greater);
        // compare_dir переопределён: «0 всегда последним».
        assert_eq!(
            TableRowCtx::compare_dir(&g, c, &f, 0, true),
            Ordering::Greater
        );
        assert_eq!(
            TableRowCtx::compare_dir(&g, c, &f, 0, false),
            Ordering::Greater
        );
        assert_eq!(
            TableRowCtx::compare_dir(&f, c, &Full(7), 0, false),
            Ordering::Greater
        );
        assert!(TableRowCtx::matches(&f, c, "yes") && !TableRowCtx::matches(&f, c, "no"));
        assert_eq!(TableRowCtx::key(&f, c), Some(105));
        assert_eq!(TableRowCtx::hover_text(&f, c, 4).as_deref(), Some("hover4"));
        assert_eq!(
            TableRowCtx::cell_texture(&f, c, 3),
            Some(TextureId::User(7))
        );
        assert!(TableRowCtx::draggable(&f, c) && !TableRowCtx::draggable(&Full(9), c));
        assert!(TableRowCtx::accepts_drop(&f, c, &p, DropPosition::Into));
        assert!(!TableRowCtx::accepts_drop(&f, c, &p, DropPosition::Before));
        assert!(!<Full as TableRowCtx<()>>::accepts_drop_empty(c, &p));
        let hover = DropHover {
            row: None,
            position: None,
            allowed: true,
        };
        assert_eq!(
            <Full as TableRowCtx<()>>::drag_label(c, &p, hover).as_deref(),
            Some("labeltrue")
        );
    });
}

#[test]
fn table_row_defaults_are_unchanged() {
    struct Min;
    impl TableRow for Min {
        fn cell(&self, _col: usize, out: &mut String) {
            out.clear();
            out.push('x');
        }
        fn compare(&self, _other: &Self, _col: usize) -> Ordering {
            Ordering::Less
        }
        fn matches(&self, _needle: &str) -> bool {
            true
        }
    }
    let rig = Rig::new([100.0, 100.0]).warmed_up();
    let m = Min;
    rig.frame(vec![], |ui| {
        let font = egui::FontId::monospace(12.0);
        let layout = CellTextLayout::new(ui, 50.0, &font);
        let mut s = String::new();
        let mut spans = vec![CellTextSpan {
            range: 0..1,
            color: None,
        }];
        TableRow::cell_display(&m, 0, &layout, &mut s);
        assert_eq!(s, "x", "cell_display по умолчанию = cell");
        TableRow::cell_display_spans(&m, 0, &layout, &mut spans);
        assert!(spans.is_empty(), "spans по умолчанию пусты");
        assert!(!TableRow::has_hover_ui(&m, 0));
        assert!(TableRow::row_style(&m).is_none() && TableRow::cell_style(&m, 0).is_none());
        assert!(matches!(TableRow::cell_kind(&m, 0), CellKind::Text));
        assert!(!TableRow::cell_editable(&m, 0) && TableRow::key(&m).is_none());
        assert!(TableRow::hover_text(&m, 0).is_none() && TableRow::cell_texture(&m, 0).is_none());
        assert!(TableRow::draggable(&m));
        assert_eq!(TableRow::compare_dir(&m, &Min, 0, true), Ordering::Less);
        assert_eq!(TableRow::compare_dir(&m, &Min, 0, false), Ordering::Greater);
        let p = payload();
        assert!(TableRow::accepts_drop(&m, &p, DropPosition::After));
        assert!(<Min as TableRow>::accepts_drop_empty(&p));
    });
}

#[test]
fn direct_ctx_impl_compiles_and_works() {
    let d = Direct;
    let c = &3u8;
    let mut s = String::new();
    d.cell(c, 1, &mut s);
    assert_eq!(s, "d3-1");
    assert_eq!(d.compare_dir(c, &Direct, 0, false), Ordering::Greater);
    assert_eq!(TableRowCtx::key(&d, c), Some(3));
}
