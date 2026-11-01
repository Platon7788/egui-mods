//! Identity и жизненный цикл редактора таблицы.
use crate::index::ViewRef;
use crate::{
    CellEditInterruptionReason as Reason, CellKind, ColumnDef, TableConfig, TableEvents,
    TableRowCtx, TableState,
};
use egui_mods_core::clipper::VisibleRange;

/// Provenance фиксируется до ввода; явный remap меняет только ожидаемый индекс.
#[derive(Clone, Debug)]
pub(crate) struct Origin {
    pub row: usize,
    pub col: usize,
    pub key: Option<u64>,
    pub original: String,
    pub version: u64,
    pub explicitly_remapped: bool,
}

/// Проверить исходную identity, разрешение и текст до любого автоматического commit.
pub(crate) fn validate<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    rows: &S,
    ctx: &C,
    version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    state: &mut TableState,
) {
    let Some((mut row, col)) = state.editing else {
        state.edit_origin = None;
        return;
    };
    if state.edit_origin.is_none() {
        let Some(source) = rows.get(row).filter(|_| col < cols.len()) else {
            state.interrupt_edit(Reason::MissingCell);
            return;
        };
        let mut original = String::new();
        source.cell(ctx, col, &mut original);
        let key = crate::source::row_key(rows, row, ctx);
        state.edit_origin = Some(Origin {
            row,
            col,
            key,
            original,
            version,
            explicitly_remapped: false,
        });
        // Неоднозначный key не сертификат identity даже при первом открытии.
        if let Some(key) = key
            && state.fifo_window.is_none()
            && rows
                .iter()
                .enumerate()
                .filter(|(i, r)| rows.key(*i).or_else(|| r.key(ctx)) == Some(key))
                .take(2)
                .count()
                != 1
        {
            state.interrupt_edit(Reason::AmbiguousIdentity);
            return;
        }
    }
    let origin = state.edit_origin.as_ref().expect("origin captured");
    if origin.row != row || origin.col != col {
        state.interrupt_edit(Reason::IdentityChanged);
        return;
    }
    if origin.version != version && state.fifo_window.is_none() {
        // Проход по источнику обязателен даже если строка на месте: только
        // он видит появившийся дубликат ключа (`AmbiguousIdentity`).
        if let Some(key) = origin.key {
            let mut matches = rows
                .iter()
                .enumerate()
                .filter(|(i, r)| rows.key(*i).or_else(|| r.key(ctx)) == Some(key));
            let Some((new_row, _)) = matches.next() else {
                state.interrupt_edit(Reason::MissingCell);
                return;
            };
            if matches.next().is_some() {
                state.interrupt_edit(Reason::AmbiguousIdentity);
                return;
            }
            row = new_row;
            state.editing = Some((row, col));
        } else if !origin.explicitly_remapped {
            state.interrupt_edit(Reason::IdentityChanged);
            return;
        }
    }
    let Some(source) = rows.get(row).filter(|_| col < cols.len()) else {
        state.interrupt_edit(Reason::MissingCell);
        return;
    };
    let origin = state.edit_origin.as_ref().expect("origin retained");
    if crate::source::row_key(rows, row, ctx) != origin.key {
        state.interrupt_edit(Reason::IdentityChanged);
        return;
    }
    if !cfg.text_editable
        || !matches!(source.cell_kind(ctx, col), CellKind::Text)
        || !source.cell_enabled(ctx, col)
        || !source.cell_editable(ctx, col)
    {
        state.interrupt_edit(Reason::PermissionChanged);
        return;
    }
    let mut current = std::mem::take(&mut state.edit_scratch);
    current.clear();
    source.cell(ctx, col, &mut current);
    let unchanged = current == origin.original;
    state.edit_scratch = current;
    if !unchanged {
        state.interrupt_edit(Reason::SourceChanged);
        return;
    }
    let origin = state.edit_origin.as_mut().expect("origin retained");
    origin.row = row;
    origin.version = version;
    origin.explicitly_remapped = false;
}

/// Уход с экрана/скрытие/фильтр применяет только уже проверенный draft.
pub(crate) fn finish_undrawn<S: crate::TableSource + ?Sized>(
    view: ViewRef<'_>,
    rows: &S,
    cols: &[ColumnDef],
    state: &mut TableState,
    range: VisibleRange,
    repaint: &egui::Context,
    events: &mut TableEvents,
) {
    let Some((row, col)) = state.editing else {
        return;
    };
    if state.edit_drawn {
        return;
    }
    if row >= rows.len() || col >= cols.len() {
        state.interrupt_edit(Reason::MissingCell);
        return;
    }
    if state.edit_focus_pending {
        let pos = view.position(row);
        if !state.is_column_hidden(col) && !range.is_empty() && pos.is_some() {
            state.scroll_to = Some(row);
            // Прокрутка применится на следующем кадре: без запроса кадр не придёт.
            // Строка уже в диапазоне, но не нарисована (её срезал родитель) —
            // прокрутка ничего не сдвинет: кадр не просим, иначе цикл в простое.
            if pos.is_some_and(|p| p < range.first || p >= range.last) {
                repaint.request_repaint();
            }
        } else {
            state.interrupt_edit(Reason::MissingCell);
        }
        return;
    }
    if state.edit_origin.is_none() {
        state.interrupt_edit(Reason::IdentityChanged);
        return;
    }
    let value = std::mem::take(&mut state.edit_buf);
    events.cell_edit_committed = Some((row, col, value));
    state.stop_editing();
}
