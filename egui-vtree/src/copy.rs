//! Явные форматы ограниченного копирования выбранных видимых узлов.
use crate::arena::{TreeArena, TreeNodeCtx};
use crate::state::FlatRow;
use crate::{TreeConfig, TreeState};
use egui_vtable::{CopyColumns, CopyRejection, CopyTruncated};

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
    cols_len: usize,
    state: &TreeState,
    cfg: &TreeConfig,
) -> Result<Option<CopyTruncated>, CopyRejection> {
    let vis_cols = match cfg.copy_columns {
        CopyColumns::Visible => vis_cols,
        CopyColumns::FirstVisible => &vis_cols[..vis_cols.len().min(1)],
        CopyColumns::Set(set) => set,
    };
    if vis_cols.is_empty() {
        return Ok(None);
    }
    let writer = egui_vtable::clipboard::BoundedTsv::new(cfg.copy_limits);
    let run = |writer: &mut egui_vtable::clipboard::BoundedTsv| -> Result<(), CopyRejection> {
        // Дальше последнего выделенного узла вид не просматривается.
        let wanted = state.selection_len();
        let mut found = 0;
        for row in flat {
            if found == wanted {
                break;
            }
            writer.scan_row()?;
            if !state.is_selected(row.node) {
                continue;
            }
            found += 1;
            let Some(node) = arena.get(row.node) else {
                continue;
            };
            let indent = match cfg.copy_format {
                TreeCopyFormat::Indented => row.depth.saturating_mul(2),
                TreeCopyFormat::Flat => 0,
            };
            writer.push_row(vis_cols.len(), indent, |k, buf| {
                // Индекс вне диапазона (`CopyColumns::Set`) — пустая ячейка.
                if vis_cols[k] < cols_len {
                    node.data().cell(ctx, vis_cols[k], buf);
                }
            })?;
        }
        Ok(())
    };
    // Желаемое число строк считается только при обрыве и в пределах бюджета
    // просмотра `max_scan_rows` (O(бюджет)); за ним — `None`.
    let total = || {
        egui_vtable::clipboard::bounded_count(
            flat.iter()
                .map(|row| state.is_selected(row.node) && arena.get(row.node).is_some()),
            cfg.copy_limits.max_scan_rows,
        )
    };
    egui_vtable::clipboard::publish(ui, writer, run, cfg.copy_overflow, total)
}
