//! Экспорт выделения в TSV (табличный текст для буфера обмена).
//!
//! Формат — минимальный совместимый: колонки разделены `\t`, строки — `\n`.
//! В самих ячейках `\t`, `\n`, `\r` заменяются пробелом, чтобы не ломать
//! колоночное выравнивание в Excel/Numbers.
//!
//! Для больших выделений таблиц и деревьев — ограниченный атомарный экспорт:
//! [`BoundedTsv`] с бюджетом [`CopyLimits`], отказом [`CopyRejection`] и
//! публикацией в буфер обмена через [`publish`].

/// Собрать TSV-текст из строк.
///
/// `rows` — итератор по строкам, каждая строка — итератор по строковым
/// значениям колонок. Значения приходят как `&str`, чтобы не заставлять
/// потребителя выделять `String`.
pub fn write_tsv<'a, R, C>(rows: R) -> String
where
    R: IntoIterator<Item = C>,
    C: IntoIterator<Item = &'a str>,
{
    let mut out = String::new();
    for row in rows {
        let mut first = true;
        for cell in row {
            if !first {
                out.push('\t');
            }
            first = false;
            write_cell(&mut out, cell);
        }
        out.push('\n');
    }
    out
}

/// Записать одну ячейку с заменой управляющих символов на пробелы.
///
/// Куски без `\t` / `\n` / `\r` копируются целиком (`push_str`), а не
/// посимвольно. Замена не меняет длину в байтах (все три символа — один байт).
pub fn write_cell(out: &mut String, cell: &str) {
    let mut rest = cell;
    while let Some(pos) = rest.find(['\t', '\n', '\r']) {
        out.push_str(&rest[..pos]);
        out.push(' ');
        // Все три символа — однобайтовые ASCII, `pos + 1` — граница символа.
        rest = &rest[pos + 1..];
    }
    out.push_str(rest);
}

// ─── Ограниченный атомарный экспорт ────────────────────────────────────

/// Ограничения синхронного атомарного TSV copy. Ноль запрещает соответствующий ресурс.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopyLimits {
    /// Сколько строк результата допустимо.
    pub max_rows: usize,
    /// Размер результата в байтах (включая табуляции и переводы строк).
    pub max_bytes: usize,
    /// Сколько ячеек допустимо вызвать.
    pub max_cells: usize,
    /// Сколько строк вида допустимо просмотреть, включая невыделенные.
    pub max_scan_rows: usize,
}

impl Default for CopyLimits {
    fn default() -> Self {
        Self {
            max_rows: 100_000,
            max_bytes: 8 * 1024 * 1024,
            max_cells: 1_000_000,
            max_scan_rows: 1_000_000,
        }
    }
}

/// Исчерпанный ресурс copy.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CopyLimitKind {
    /// Строки результата.
    Rows,
    /// Байты результата.
    Bytes,
    /// Ячейки.
    Cells,
    /// Просмотренные строки вида.
    ScanRows,
}

/// Отказ до публикации частичного результата.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopyRejection {
    /// Какой ресурс исчерпан.
    pub reason: CopyLimitKind,
    /// Его лимит.
    pub limit: usize,
    /// Сколько потребовалось бы как минимум.
    pub required_at_least: usize,
}

/// Что делать, когда TSV-копия не влезает в [`CopyLimits`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CopyOverflow {
    /// Отказ целиком: буфер обмена не меняется, событие `copy_rejected`.
    #[default]
    Refuse,
    /// В буфер идёт начало до первого превышения (по границе строки), а
    /// событие `copy_truncated` сообщает «скопировано N из M». Если не
    /// влезла уже первая строка, это обычный отказ `copy_rejected`.
    Truncate,
}

/// Копия оборвана по лимиту ([`CopyOverflow::Truncate`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopyTruncated {
    /// Сколько строк попало в буфер обмена.
    pub copied: usize,
    /// Сколько строк выделено (желаемое число строк). `None` — неизвестно:
    /// копию остановил лимит просмотра `max_scan_rows`, и честный подсчёт
    /// потребовал бы обойти весь вид. Подсчёт всегда укладывается в тот же
    /// бюджет просмотра, что и сама копия.
    pub total: Option<usize>,
    /// Какой лимит остановил копию.
    pub reason: CopyRejection,
}

/// Посчитать `true` в `flags`, просмотрев не более `limit` элементов. `None` —
/// просмотр упёрся в бюджет, точное число неизвестно.
#[must_use]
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
/// всё/отказ ([`CopyOverflow::Refuse`]), либо начало до превышения.
/// `total` зовётся лишь при обрыве не по `ScanRows` и обязан быть O(бюджет);
/// `None` — желаемое число строк неизвестно.
pub fn publish(
    ui: &egui::Ui,
    mut writer: BoundedTsv,
    run: impl FnOnce(&mut BoundedTsv) -> Result<(), CopyRejection>,
    overflow: CopyOverflow,
    total: impl FnOnce() -> Option<usize>,
) -> Result<Option<CopyTruncated>, CopyRejection> {
    let outcome = run(&mut writer);
    match (outcome, overflow) {
        (Ok(()), _) => {
            let text = writer.finish()?;
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
            Ok(None)
        }
        (Err(error), CopyOverflow::Refuse) => Err(error),
        (Err(_), CopyOverflow::Truncate) => {
            let (text, copied, reason) = writer.finish_partial();
            let Some(reason) = reason else {
                return Ok(None);
            };
            if copied == 0 {
                return Err(reason);
            }
            ui.ctx().copy_text(text);
            Ok(Some(CopyTruncated {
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
    #[must_use]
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
            write_cell(&mut self.text, &self.scratch);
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
    fn bounded_count_stops_at_the_budget() {
        let flags = [true, false, true, true];
        assert_eq!(bounded_count(flags.iter().copied(), 4), Some(3));
        assert_eq!(bounded_count(flags.iter().copied(), 3), None);
        assert_eq!(bounded_count(std::iter::empty(), 0), Some(0));
        // Бесконечный итератор не зависает: просмотр обрывается на бюджете.
        assert_eq!(bounded_count(std::iter::repeat(true), 10), None);
    }

    #[test]
    fn write_cell_replaces_control_characters_without_changing_byte_length() {
        let mut out = String::from(">");
        write_cell(&mut out, "a\tб\r\nпривет");
        assert_eq!(out, ">a б  привет");
        assert_eq!(out.len(), ">a\tб\r\nпривет".len());
    }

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

    #[test]
    fn empty() {
        let rows: Vec<Vec<&str>> = vec![];
        assert!(write_tsv(rows).is_empty());
    }

    #[test]
    fn two_by_three() {
        let rows = vec![vec!["a", "b", "c"], vec!["1", "2", "3"]];
        assert_eq!(write_tsv(rows), "a\tb\tc\n1\t2\t3\n");
    }

    #[test]
    fn tabs_and_newlines_are_replaced() {
        let rows = vec![vec!["hello\tworld", "line1\nline2"]];
        assert_eq!(write_tsv(rows), "hello world\tline1 line2\n");
    }

    #[test]
    fn crlf_and_unicode_preserved_around_replacements() {
        let rows = vec![vec!["\r\nпривет\tмир\r", "", "日本"]];
        assert_eq!(write_tsv(rows), "  привет мир \t\t日本\n");
    }
}
