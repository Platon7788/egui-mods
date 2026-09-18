//! Экспорт выделения в TSV (табличный текст для буфера обмена).
//!
//! Формат — минимальный совместимый: колонки разделены `\t`, строки — `\n`.
//! В самих ячейках `\t`, `\n`, `\r` заменяются пробелом, чтобы не ломать
//! колоночное выравнивание в Excel/Numbers.

use std::fmt::Write;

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
/// Всегда `Ok` — `String` не отдаёт ошибок записи; результат `write!` игнорим
/// только чтобы `clippy::write_literal` не ныл.
fn write_cell(out: &mut String, cell: &str) {
    for ch in cell.chars() {
        match ch {
            '\t' | '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    let _ = out.write_str("");
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
