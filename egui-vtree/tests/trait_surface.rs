//! Поверхность трейтов узла: потребители (VectRE, NxT-REDB) пишут
//! `impl TreeNode for X { fn cell(..) }` и `impl TreeNodeCtx<C> for X { .. }`
//! с любым подмножеством хуков. Тест переопределяет **все** хуки с точными
//! сигнатурами и проверяет, что мост `TreeNode -> TreeNodeCtx<()>`
//! пересылает каждый из них; плюс фиксирует умолчания, расходящиеся с
//! `TableRow` (`matches` = `false`, `compare` = `Equal`).

use eframe::egui::{self, Color32, TextureId};
use egui_test_rig::Rig;
use egui_vtree::{
    CellKind, CellStyle, CellTextLayout, CellTextSpan, DropHover, DropPosition, NodeId,
    RowDragPayload, RowStyle, TreeNode, TreeNodeCtx,
};
use std::cmp::Ordering;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

static HOVER_UI_CALLED: AtomicBool = AtomicBool::new(false);

struct Full(u32);

impl TreeNode for Full {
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
            TreeNode::compare(self, other, col)
        } else {
            TreeNode::compare(other, self, col)
        }
    }
    fn matches(&self, needle: &str) -> bool {
        needle.is_empty() || needle == "yes"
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
    fn accepts_children(&self) -> bool {
        true
    }
    fn accepts_drop(&self, _payload: &RowDragPayload, pos: DropPosition) -> bool {
        pos == DropPosition::Into
    }
    fn key(&self) -> Option<u64> {
        Some(u64::from(self.0) + 100)
    }
    fn accepts_drop_empty(_payload: &RowDragPayload) -> bool {
        false
    }
    fn drag_label(_payload: &RowDragPayload, hover: DropHover<'_, Self, NodeId>) -> Option<String> {
        Some(format!("label{}", hover.allowed))
    }
}

/// Прямая реализация `TreeNodeCtx<u8>` — как у потребителей.
struct Direct;

impl TreeNodeCtx<u8> for Direct {
    fn cell(&self, ctx: &u8, col: usize, out: &mut String) {
        out.clear();
        out.push_str(&format!("d{ctx}-{col}"));
    }
    fn cell_display(&self, _ctx: &u8, _col: usize, _layout: &CellTextLayout<'_>, out: &mut String) {
        out.clear();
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
    fn cell_editable(&self, _ctx: &u8, _col: usize) -> bool {
        true
    }
    fn compare(&self, _ctx: &u8, _other: &Self, _col: usize) -> Ordering {
        Ordering::Less
    }
    fn compare_dir(&self, ctx: &u8, other: &Self, col: usize, asc: bool) -> Ordering {
        let o = TreeNodeCtx::compare(self, ctx, other, col);
        if asc { o } else { o.reverse() }
    }
    fn matches(&self, _ctx: &u8, _needle: &str) -> bool {
        true
    }
    fn hover_text(&self, _ctx: &u8, _col: usize) -> Option<String> {
        None
    }
    fn has_hover_ui(&self, _ctx: &u8, _col: usize) -> bool {
        false
    }
    fn hover_ui(&self, _ctx: &u8, _col: usize, _ui: &mut egui::Ui) {}
    fn cell_texture(&self, _ctx: &u8, _col: usize) -> Option<TextureId> {
        None
    }
    fn draggable(&self, _ctx: &u8) -> bool {
        false
    }
    fn accepts_children(&self, ctx: &u8) -> bool {
        *ctx > 0
    }
    fn accepts_drop(&self, _ctx: &u8, _payload: &RowDragPayload, _pos: DropPosition) -> bool {
        false
    }
    fn key(&self, ctx: &u8) -> Option<u64> {
        Some(u64::from(*ctx))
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
        _hover: DropHover<'_, Self, NodeId>,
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
        items: egui_vtree::DragItems::Nodes(vec![0]),
    }
}

#[test]
fn tree_node_bridge_forwards_every_overridden_hook() {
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

        TreeNode::cell(&f, 2, &mut a);
        TreeNodeCtx::cell(&f, c, 2, &mut b);
        assert_eq!((a.as_str(), b.as_str()), ("cell5-2", "cell5-2"));
        TreeNode::cell_display(&f, 3, &layout, &mut a);
        TreeNodeCtx::cell_display(&f, c, 3, &layout, &mut b);
        assert_eq!((a.as_str(), b.as_str()), ("disp5-3", "disp5-3"));
        TreeNode::cell_display_spans(&f, 4, &layout, &mut sa);
        TreeNodeCtx::cell_display_spans(&f, c, 4, &layout, &mut sb);
        assert_eq!((sa.len(), sb.len()), (1, 1));
        assert_eq!(sa[0].range, sb[0].range);
        TreeNode::cell_spans(&f, 1, &mut sa);
        TreeNodeCtx::cell_spans(&f, c, 1, &mut sb);
        assert_eq!(sa[0].range, 1..3);
        assert_eq!(sb[0].color, Some(Color32::RED));

        assert!(TreeNodeCtx::has_hover_ui(&f, c, 1) && !TreeNodeCtx::has_hover_ui(&f, c, 0));
        TreeNodeCtx::hover_ui(&f, c, 1, ui);
        assert!(HOVER_UI_CALLED.load(AtomicOrdering::SeqCst));
        assert!(TreeNodeCtx::row_style(&f, c).is_some_and(|s| s.weak));
        assert!(TreeNodeCtx::cell_style(&f, c, 2).is_some());
        assert!(TreeNodeCtx::cell_style(&f, c, 1).is_none());
        assert!(matches!(TreeNodeCtx::cell_kind(&f, c, 1), CellKind::Icon));
        assert!(TreeNodeCtx::cell_editable(&f, c, 0));
        assert_eq!(TreeNodeCtx::compare(&f, c, &g, 0), Ordering::Greater);
        assert_eq!(
            TreeNodeCtx::compare_dir(&g, c, &f, 0, true),
            Ordering::Greater
        );
        assert_eq!(
            TreeNodeCtx::compare_dir(&g, c, &f, 0, false),
            Ordering::Greater
        );
        assert_eq!(
            TreeNodeCtx::compare_dir(&f, c, &Full(7), 0, false),
            Ordering::Greater
        );
        assert!(TreeNodeCtx::matches(&f, c, "yes") && !TreeNodeCtx::matches(&f, c, "no"));
        assert_eq!(TreeNodeCtx::key(&f, c), Some(105));
        assert_eq!(TreeNodeCtx::hover_text(&f, c, 4).as_deref(), Some("hover4"));
        assert_eq!(
            TreeNodeCtx::cell_texture(&f, c, 3),
            Some(TextureId::User(7))
        );
        assert!(TreeNodeCtx::draggable(&f, c) && !TreeNodeCtx::draggable(&Full(9), c));
        assert!(TreeNodeCtx::accepts_children(&f, c));
        assert!(TreeNodeCtx::accepts_drop(&f, c, &p, DropPosition::Into));
        assert!(!TreeNodeCtx::accepts_drop(&f, c, &p, DropPosition::Before));
        assert!(!<Full as TreeNodeCtx<()>>::accepts_drop_empty(c, &p));
        let hover = DropHover {
            row: None,
            position: None,
            allowed: true,
        };
        assert_eq!(
            <Full as TreeNodeCtx<()>>::drag_label(c, &p, hover).as_deref(),
            Some("labeltrue")
        );
    });
}

#[test]
fn tree_node_defaults_are_unchanged() {
    struct Min;
    impl TreeNode for Min {
        fn cell(&self, _col: usize, out: &mut String) {
            out.clear();
            out.push('x');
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
        TreeNode::cell_display(&m, 0, &layout, &mut s);
        assert_eq!(s, "x", "cell_display по умолчанию = cell");
        TreeNode::cell_display_spans(&m, 0, &layout, &mut spans);
        assert!(spans.is_empty(), "spans по умолчанию пусты");
        // Расхождение с TableRow зафиксировано сознательно: у узла `compare`
        // и `matches` необязательны (все равны, ничего не совпадает).
        assert_eq!(TreeNode::compare(&m, &Min, 0), Ordering::Equal);
        assert!(!TreeNode::matches(&m, ""));
        assert_eq!(TreeNode::compare_dir(&m, &Min, 0, false), Ordering::Equal);
        assert!(!TreeNode::has_hover_ui(&m, 0));
        assert!(TreeNode::row_style(&m).is_none() && TreeNode::cell_style(&m, 0).is_none());
        assert!(matches!(TreeNode::cell_kind(&m, 0), CellKind::Text));
        assert!(!TreeNode::cell_editable(&m, 0) && TreeNode::key(&m).is_none());
        assert!(TreeNode::hover_text(&m, 0).is_none() && TreeNode::cell_texture(&m, 0).is_none());
        assert!(TreeNode::draggable(&m) && !TreeNode::accepts_children(&m));
        let p = payload();
        assert!(TreeNode::accepts_drop(&m, &p, DropPosition::After));
        assert!(<Min as TreeNode>::accepts_drop_empty(&p));
    });
}

#[test]
fn direct_ctx_impl_compiles_and_works() {
    let d = Direct;
    let c = &3u8;
    let mut s = String::new();
    TreeNodeCtx::cell(&d, c, 1, &mut s);
    assert_eq!(s, "d3-1");
    assert_eq!(
        TreeNodeCtx::compare_dir(&d, c, &Direct, 0, false),
        Ordering::Greater
    );
    assert_eq!(TreeNodeCtx::key(&d, c), Some(3));
    assert!(TreeNodeCtx::accepts_children(&d, c));
}
