//! Экспорт выделения в TSV (табличный текст для буфера обмена).
//!
//! Формат — минимальный совместимый: колонки разделены `\t`, строки — `\n`.
//! В самих ячейках `\t`, `\n`, `\r` заменяются пробелом, чтобы не ломать
//! колоночное выравнивание в Excel/Numbers.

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
/// посимвольно.
fn write_cell(out: &mut String, cell: &str) {
    let mut rest = cell;
    while let Some(pos) = rest.find(['\t', '\n', '\r']) {
        out.push_str(&rest[..pos]);
        out.push(' ');
        // Все три символа — однобайтовые ASCII, `pos + 1` — граница символа.
        rest = &rest[pos + 1..];
    }
    out.push_str(rest);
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

    #[test]
    fn crlf_and_unicode_preserved_around_replacements() {
        let rows = vec![vec!["\r\nпривет\tмир\r", "", "日本"]];
        assert_eq!(write_tsv(rows), "  привет мир \t\t日本\n");
    }
}
