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
    cols_len: usize,
    state: &crate::TableState,
    cfg: &crate::TableConfig,
) -> Result<Option<crate::CopyTruncated>, CopyRejection> {
    let vis_cols = match cfg.copy_columns {
        crate::CopyColumns::Visible => vis_cols,
        crate::CopyColumns::FirstVisible => &vis_cols[..vis_cols.len().min(1)],
        crate::CopyColumns::Set(set) => set,
    };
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

/// Посчитать `true` в `flags`, просмотрев не более `limit` элементов. `None` —
/// просмотр упёрся в бюджет, точное число неизвестно.
#[doc(hidden)]
pub fn bounded_count(flags: impl Iterator<Item = bool>, limit: usize) -> Option<usize> {
    let (mut seen, mut count) = (0usize, 0usize);
    for flag in flags {
        seen += 1;
        if seen > limit {
            return None;
        }
        count += usize::from(flag);
    }
    Some(count)
}

/// Общий конец копирования таблицы и дерева: прогнать `run`, затем либо
/// всё/отказ ([`crate::CopyOverflow::Refuse`]), либо начало до превышения.
/// `total` зовётся лишь при обрыве не по `ScanRows` и обязан быть O(бюджет);
/// `None` — желаемое число строк неизвестно.
#[doc(hidden)]
pub fn publish(
    ui: &egui::Ui,
    mut writer: BoundedTsv,
    run: impl FnOnce(&mut BoundedTsv) -> Result<(), CopyRejection>,
    overflow: crate::CopyOverflow,
    total: impl FnOnce() -> Option<usize>,
) -> Result<Option<crate::CopyTruncated>, CopyRejection> {
    let outcome = run(&mut writer);
    match (outcome, overflow) {
        (Ok(()), _) => {
            let text = writer.finish()?;
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
            Ok(None)
        }
        (Err(error), crate::CopyOverflow::Refuse) => Err(error),
        (Err(_), crate::CopyOverflow::Truncate) => {
            let (text, copied, reason) = writer.finish_partial();
            let Some(reason) = reason else {
                return Ok(None);
            };
            if copied == 0 {
                return Err(reason);
            }
            ui.ctx().copy_text(text);
            Ok(Some(crate::CopyTruncated {
                copied,
                total: if reason.reason == CopyLimitKind::ScanRows {
                    None
                } else {
                    total().map(|t| t.max(copied))
                },
                reason,
            }))
        }
    }
}

/// Сборщик, который после первого превышения бюджета больше не вызывает
/// callbacks. [`Self::finish`] при отказе возвращает ошибку (частичный текст не
/// выдаётся как успех); начало до превышения отдаёт лишь явный
/// [`Self::finish_partial`].
pub struct BoundedTsv {
    limits: CopyLimits,
    scanned: usize,
    rows: usize,
    cells: usize,
    text: String,
    scratch: String,
    rejection: Option<CopyRejection>,
    /// Длина `text` на последней границе полной строки.
    committed: usize,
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
            committed: 0,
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
        self.committed = self.text.len();
        self.rows += 1;
        self.cells += columns;
        Ok(())
    }

    /// Выдать только полный результат. При отказе частичный текст уничтожается.
    pub fn finish(self) -> Result<String, CopyRejection> {
        self.rejection.map_or(Ok(self.text), Err)
    }

    /// Выдать начало до первого превышения бюджета: `(текст, строк, отказ)`.
    /// Текст обрезан по границе полной строки (недописанная строка
    /// отбрасывается); `отказ` — `None`, если превышения не было и текст
    /// полный. После отказа callbacks уже не вызывались.
    pub fn finish_partial(mut self) -> (String, usize, Option<CopyRejection>) {
        self.text.truncate(self.committed);
        (self.text, self.rows, self.rejection)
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
    fn finish_partial_cuts_at_row_boundary() {
        let mut writer = BoundedTsv::new(CopyLimits {
            max_bytes: 8,
            ..CopyLimits::default()
        });
        writer
            .push_row(2, 0, |i, out| out.push(if i == 0 { 'a' } else { 'b' }))
            .unwrap();
        // Вторая строка начинает писать ячейку, но не влезает целиком.
        let err = writer
            .push_row(2, 0, |i, out| {
                out.push_str(if i == 0 { "cc" } else { "dddd" })
            })
            .unwrap_err();
        assert_eq!(err.reason, CopyLimitKind::Bytes);
        let (text, rows, rejection) = writer.finish_partial();
        assert_eq!(text, "a\tb\n");
        assert_eq!(rows, 1);
        assert_eq!(rejection, Some(err));
        // Без превышения — полный текст и None.
        let mut writer = BoundedTsv::new(CopyLimits::default());
        writer.push_row(1, 0, |_, out| out.push('x')).unwrap();
        assert_eq!(writer.finish_partial(), ("x\n".to_owned(), 1, None));
        // Отказ до первой строки — пустое начало.
        let mut writer = BoundedTsv::new(CopyLimits {
            max_rows: 0,
            ..CopyLimits::default()
        });
        assert!(writer.push_row(1, 0, |_, _| unreachable!()).is_err());
        let (text, rows, rejection) = writer.finish_partial();
        assert!(text.is_empty() && rows == 0 && rejection.is_some());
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
