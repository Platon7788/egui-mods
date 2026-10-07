//! Явные форматы ограниченного копирования выбранных видимых узлов.
use crate::arena::{TreeArena, TreeNodeCtx};
use crate::state::FlatRow;
use crate::{TreeConfig, TreeState};
use egui_vtable::{CopyColumns, CopyRejection};

/// Текстовое представление выбранных узлов. Потомки и скрытые узлы не
/// добавляются автоматически: экспорт следует текущему плоскому виду.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum TreeCopyFormat {
    /// TSV с пробельным отступом по настоящей глубине узла.
    #[default]
    Indented,
    /// TSV без отступа: один выбранный узел на строку.
    Flat,
}

pub(crate) fn copy_tsv<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &egui::Ui,
    arena: &TreeArena<T>,
    ctx: &C,
    flat: &[FlatRow],
    vis_cols: &[usize],
    state: &TreeState,
    cfg: &TreeConfig,
) -> Result<(), CopyRejection> {
    let vis_cols = match cfg.copy_columns {
        CopyColumns::Visible => vis_cols,
        CopyColumns::FirstVisible => &vis_cols[..vis_cols.len().min(1)],
    };
    if vis_cols.is_empty() {
        return Ok(());
    }
    let mut writer = egui_vtable::clipboard::BoundedTsv::new(cfg.copy_limits);
    for row in flat {
        writer.scan_row()?;
        if !state.is_selected(row.node) {
            continue;
        }
        let Some(node) = arena.get(row.node) else {
            continue;
        };
        let indent = match cfg.copy_format {
            TreeCopyFormat::Indented => row.depth.saturating_mul(2),
            TreeCopyFormat::Flat => 0,
        };
        writer.push_row(vis_cols.len(), indent, |k, buf| {
            node.data().cell(ctx, vis_cols[k], buf)
        })?;
    }
    let out = writer.finish()?;
    if !out.is_empty() {
        ui.ctx().copy_text(out);
    }
    Ok(())
}
