//! Ограниченный атомарный экспорт TSV, общий для таблицы и дерева.
//!
//! Бюджет ограничивает работу виджета и размер результата. Произвольный
//! callback потребителя обязан сам ограничивать время и память своей ячейки.

use crate::{CopyLimitKind, CopyLimits, CopyRejection};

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
    state: &crate::TableState,
    cfg: &crate::TableConfig,
) -> Result<(), CopyRejection> {
    let vis_cols = match cfg.copy_columns {
        crate::CopyColumns::Visible => vis_cols,
        crate::CopyColumns::FirstVisible => &vis_cols[..vis_cols.len().min(1)],
    };
    if vis_cols.is_empty() {
        return Ok(());
    }
    let mut writer = BoundedTsv::new(cfg.copy_limits);
    let emit = |writer: &mut BoundedTsv, src: usize| {
        let Some(row) = rows.get(src) else {
            return Ok(());
        };
        writer.push_row(vis_cols.len(), 0, |k, buf| row.cell(ctx, vis_cols[k], buf))
    };
    if view.is_ascending() {
        for src in state.selected() {
            writer.scan_row()?;
            if view.position(src).is_some() {
                emit(&mut writer, src)?;
            }
        }
    } else {
        for src in view.iter() {
            writer.scan_row()?;
            if state.is_selected(src) {
                emit(&mut writer, src)?;
            }
        }
    }
    let text = writer.finish()?;
    if !text.is_empty() {
        ui.ctx().copy_text(text);
    }
    Ok(())
}

/// Сборщик, который после первого превышения бюджета больше не вызывает
/// callbacks и никогда не возвращает частичный результат как успешный.
pub struct BoundedTsv {
    limits: CopyLimits,
    scanned: usize,
    rows: usize,
    cells: usize,
    text: String,
    scratch: String,
    rejection: Option<CopyRejection>,
}

impl BoundedTsv {
    /// Создать пустой экспорт. Нулевой бюджет запрещает соответствующую работу.
    pub fn new(limits: CopyLimits) -> Self {
        Self {
            limits,
            scanned: 0,
            rows: 0,
            cells: 0,
            text: String::new(),
            scratch: String::new(),
            rejection: None,
        }
    }

    fn reject(&mut self, reason: CopyLimitKind, limit: usize, required: usize) -> CopyRejection {
        let error = CopyRejection {
            reason,
            limit,
            required_at_least: required,
        };
        self.rejection.get_or_insert(error);
        error
    }

    fn check(
        &mut self,
        reason: CopyLimitKind,
        limit: usize,
        required: usize,
    ) -> Result<(), CopyRejection> {
        if let Some(error) = self.rejection {
            Err(error)
        } else if required > limit {
            Err(self.reject(reason, limit, required))
        } else {
            Ok(())
        }
    }

    fn addition(
        &mut self,
        reason: CopyLimitKind,
        limit: usize,
        left: usize,
        right: usize,
    ) -> Result<usize, CopyRejection> {
        if let Some(error) = self.rejection {
            return Err(error);
        }
        let Some(required) = left.checked_add(right) else {
            return Err(self.reject(reason, limit, usize::MAX));
        };
        self.check(reason, limit, required)?;
        Ok(required)
    }

    /// Учесть одну проверенную строку вида, включая невыделенные строки.
    pub fn scan_row(&mut self) -> Result<(), CopyRejection> {
        let next = self.addition(
            CopyLimitKind::ScanRows,
            self.limits.max_scan_rows,
            self.scanned,
            1,
        )?;
        self.scanned = next;
        Ok(())
    }

    /// Добавить строку. `indent` — количество ASCII-пробелов перед первой
    /// колонкой; до проверки бюджета строка отступа не создаётся. Callback
    /// получает номер видимой колонки и переиспользуемый очищенный буфер.
    pub fn push_row(
        &mut self,
        columns: usize,
        indent: usize,
        mut cell: impl FnMut(usize, &mut String),
    ) -> Result<(), CopyRejection> {
        self.addition(CopyLimitKind::Rows, self.limits.max_rows, self.rows, 1)?;
        self.addition(
            CopyLimitKind::Cells,
            self.limits.max_cells,
            self.cells,
            columns,
        )?;
        // Табуляции и завершающий перевод строки тоже входят в byte budget.
        let indent = if columns == 0 { 0 } else { indent };
        let prefix = self.addition(
            CopyLimitKind::Bytes,
            self.limits.max_bytes,
            self.text.len(),
            indent,
        )?;
        self.addition(
            CopyLimitKind::Bytes,
            self.limits.max_bytes,
            prefix,
            columns.max(1),
        )?;
        self.text.extend(std::iter::repeat_n(' ', indent));
        for column in 0..columns {
            self.scratch.clear();
            cell(column, &mut self.scratch);
            // Замена управляющих ASCII на пробел сохраняет длину в байтах.
            let remaining_separators = columns - column + usize::from(column > 0);
            let payload = self.addition(
                CopyLimitKind::Bytes,
                self.limits.max_bytes,
                self.text.len(),
                self.scratch.len(),
            )?;
            self.addition(
                CopyLimitKind::Bytes,
                self.limits.max_bytes,
                payload,
                remaining_separators,
            )?;
            if column > 0 {
                self.text.push('\t');
            }
            crate::paint::push_tsv_cell(&mut self.text, &self.scratch);
        }
        self.text.push('\n');
        self.rows += 1;
        self.cells += columns;
        Ok(())
    }

    /// Выдать только полный результат. При отказе частичный текст уничтожается.
    pub fn finish(self) -> Result<String, CopyRejection> {
        self.rejection.map_or(Ok(self.text), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_utf8_budget_and_tsv_escaping() {
        let mut writer = BoundedTsv::new(CopyLimits {
            max_bytes: 10,
            ..CopyLimits::default()
        });
        writer.scan_row().unwrap();
        writer
            .push_row(2, 2, |i, out| {
                out.push_str(if i == 0 { "я\t" } else { "日" })
            })
            .unwrap();
        assert_eq!(writer.finish().unwrap(), "  я \t日\n");
    }

    #[test]
    fn rejection_is_atomic_and_stops_callbacks() {
        let mut writer = BoundedTsv::new(CopyLimits {
            max_bytes: 3,
            ..CopyLimits::default()
        });
        writer.push_row(1, 0, |_, out| out.push('a')).unwrap();
        let error = writer.push_row(1, 0, |_, out| out.push('b')).unwrap_err();
        assert_eq!(error.reason, CopyLimitKind::Bytes);
        assert_eq!(error.required_at_least, 4);
        assert!(
            writer
                .push_row(1, 0, |_, _| panic!("callback после отказа"))
                .is_err()
        );
        assert!(writer.finish().is_err());
    }

    #[test]
    fn huge_indentation_and_cells_refuse_before_callback() {
        let mut writer = BoundedTsv::new(CopyLimits::default());
        assert!(
            writer
                .push_row(1, usize::MAX, |_, _| panic!("не должен вызываться"))
                .is_err()
        );
        let mut writer = BoundedTsv::new(CopyLimits {
            max_bytes: usize::MAX,
            ..CopyLimits::default()
        });
        assert!(
            writer
                .push_row(1, usize::MAX, |_, _| panic!("overflow до аллокации"))
                .is_err()
        );
        let mut writer = BoundedTsv::new(CopyLimits {
            max_cells: 0,
            ..CopyLimits::default()
        });
        assert_eq!(
            writer
                .push_row(1, 0, |_, _| panic!("не должен вызываться"))
                .unwrap_err()
                .reason,
            CopyLimitKind::Cells
        );
    }

    #[test]
    fn scan_and_row_budgets_include_non_output_work() {
        let mut writer = BoundedTsv::new(CopyLimits {
            max_scan_rows: 1,
            max_rows: 1,
            ..CopyLimits::default()
        });
        writer.scan_row().unwrap();
        assert_eq!(
            writer.scan_row().unwrap_err().reason,
            CopyLimitKind::ScanRows
        );
        assert!(writer.finish().is_err());
        let mut writer = BoundedTsv::new(CopyLimits {
            max_rows: 0,
            ..CopyLimits::default()
        });
        assert_eq!(
            writer
                .push_row(0, 0, |_, _| unreachable!())
                .unwrap_err()
                .reason,
            CopyLimitKind::Rows
        );
    }
}
