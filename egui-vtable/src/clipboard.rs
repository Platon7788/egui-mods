//! Ограниченный атомарный экспорт TSV, общий для таблицы и дерева.
//!
//! Бюджет ограничивает работу виджета и размер результата. Произвольный
//! callback потребителя обязан сам ограничивать время и память своей ячейки.

use crate::{CopyColumns, CopyRejection};
use egui_mods_core::tsv::{bounded_count, publish};

// Сборщик живёт в `egui-mods-core` (общий код таблицы и дерева); путь
// `egui_vtable::clipboard::BoundedTsv` сохранён для потребителей.
pub use egui_mods_core::tsv::BoundedTsv;

/// Колонки копирования: набор, заданный в состоянии (`owned`, без
/// `Box::leak`), перекрывает выбор конфига; иначе по `mode` из видимых
/// колонок `vis_cols`.
#[doc(hidden)]
#[must_use]
pub fn copy_column_set<'a>(
    mode: CopyColumns,
    owned: Option<&'a [usize]>,
    vis_cols: &'a [usize],
) -> &'a [usize] {
    if let Some(set) = owned {
        return set;
    }
    match mode {
        CopyColumns::Visible => vis_cols,
        CopyColumns::FirstVisible => &vis_cols[..vis_cols.len().min(1)],
        CopyColumns::Set(set) => set,
    }
}

/// Экспорт в порядке view; ascending путь обходит только выделение, а не
/// весь исходник. В сортированном view ограничен даже просмотр пустых строк.
pub(crate) fn copy_table_tsv<
    C: ?Sized,
    R: crate::TableRowCtx<C>,
    S: crate::TableSource<Row = R> + ?Sized,
>(
    ui: &egui::Ui,
    view: crate::index::ViewRef<'_>,
    rows: &S,
    ctx: &C,
    vis_cols: &[usize],
    cols_len: usize,
    state: &crate::TableState,
    cfg: &crate::TableConfig,
) -> Result<Option<crate::CopyTruncated>, CopyRejection> {
    let vis_cols = copy_column_set(
        cfg.copy_columns,
        state.columns.copy_columns_override(),
        vis_cols,
    );
    if vis_cols.is_empty() {
        return Ok(None);
    }
    let writer = BoundedTsv::new(cfg.copy_limits);
    let emit = |writer: &mut BoundedTsv, src: usize| {
        let Some(row) = rows.get(src) else {
            return Ok(());
        };
        writer.push_row(vis_cols.len(), 0, |k, buf| {
            // Индекс вне диапазона (`CopyColumns::Set`) — пустая ячейка без вызова `cell`.
            if vis_cols[k] < cols_len {
                row.cell(ctx, vis_cols[k], buf);
            }
        })
    };
    let run = |writer: &mut BoundedTsv| -> Result<(), CopyRejection> {
        if view.is_ascending() {
            for src in state.selected() {
                writer.scan_row()?;
                if view.position(src).is_some() {
                    emit(writer, src)?;
                }
            }
        } else {
            // Дальше последней выделенной строки вид не просматривается:
            // копия одной строки не упирается в `max_scan_rows` вида.
            let wanted = state.selection_len();
            let mut found = 0;
            for src in view.iter() {
                if found == wanted {
                    break;
                }
                writer.scan_row()?;
                if state.is_selected(src) {
                    found += 1;
                    emit(writer, src)?;
                }
            }
        }
        Ok(())
    };
    // Желаемое число строк считается только при обрыве и в пределах бюджета
    // просмотра `max_scan_rows` (O(бюджет), а не O(вид)); за ним — `None`.
    let limit = cfg.copy_limits.max_scan_rows;
    let total = || {
        if view.is_ascending() {
            bounded_count(
                state.selected().map(|src| view.position(src).is_some()),
                limit,
            )
        } else {
            bounded_count(view.iter().map(|src| state.is_selected(src)), limit)
        }
    };
    publish(ui, writer, run, cfg.copy_overflow, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_set_prefers_the_owned_override_then_the_config_mode() {
        let vis = [3, 1, 2];
        assert_eq!(
            copy_column_set(CopyColumns::Visible, None, &vis),
            &[3, 1, 2]
        );
        assert_eq!(copy_column_set(CopyColumns::FirstVisible, None, &vis), &[3]);
        assert_eq!(
            copy_column_set(CopyColumns::FirstVisible, None, &[]),
            &[] as &[usize]
        );
        assert_eq!(
            copy_column_set(CopyColumns::Set(&[9, 0]), None, &vis),
            &[9, 0]
        );
        let owned = [5, 4];
        assert_eq!(
            copy_column_set(CopyColumns::Set(&[9]), Some(&owned), &vis),
            &[5, 4],
            "заданный в состоянии набор перекрывает конфиг"
        );
    }
}
