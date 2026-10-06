//! Рендер выделения в текст для буфера обмена — семь форматов.

use crate::compose::CodeText;
use crate::config::{CopyFormat, ListingConfig};
use crate::types::Line;
use egui_mods_core::fmt::{push_hex_byte, push_hex_bytes};
use std::fmt::Write as _;

/// Одна строка для копирования: уже собранные представления. Код берётся
/// логическим ([`CodeText::unwrapped`]): перенос комментария под ширину
/// окна (`wrap_comments`) в буфер обмена не попадает.
#[derive(Copy, Clone, Debug)]
pub struct CopyRow<'a> {
    pub line: &'a Line,
    pub code: &'a CodeText,
    pub addr: &'a str,
    pub bytes: &'a str,
}

/// Совместимый предел синхронных CopyWriter::new/render_copy.
/// Массовое действие виджета продолжает работу порциями без этого предела.
pub const MAX_COPY_LINES: usize = 200_000;

/// Потоковый сборщик: строки подаются по одной (виджет строит невидимые
/// строки в один переиспользуемый скретч), результат — в `out`.
pub struct CopyWriter<'o> {
    format: CopyFormat,
    addr_w: usize,
    bytes_w: usize,
    out: &'o mut String,
    rows: usize,
    carray_count: usize,
    row_limit: usize,
}

/// Результат совместимого синхронного экспортера: усечение объявлено явно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyRenderOutcome {
    pub accepted: usize,
    pub truncated: bool,
}

/// Продолжение потокового формата между порциями, в том числе CArray.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CopyCursor {
    pub rows: usize,
    pub carray_count: usize,
}

impl<'o> CopyWriter<'o> {
    /// `addr_w`/`bytes_w` — ширины колонок в символах для выравнивания
    /// формата `Line`. Искусственное заполнение ограничено
    /// [`ListingConfig::MAX_COLUMN_CHARS`]; сам текст не усекается.
    /// `out` очищается.
    pub fn new(format: CopyFormat, addr_w: usize, bytes_w: usize, out: &'o mut String) -> Self {
        out.clear();
        Self {
            format,
            addr_w: addr_w.min(ListingConfig::MAX_COLUMN_CHARS),
            bytes_w: bytes_w.min(ListingConfig::MAX_COLUMN_CHARS),
            out,
            rows: 0,
            carray_count: 0,
            row_limit: MAX_COPY_LINES,
        }
    }

    pub(crate) fn resume(
        format: CopyFormat,
        addr_w: usize,
        bytes_w: usize,
        out: &'o mut String,
        cursor: CopyCursor,
    ) -> Self {
        Self {
            format,
            addr_w: addr_w.min(ListingConfig::MAX_COLUMN_CHARS),
            bytes_w: bytes_w.min(ListingConfig::MAX_COLUMN_CHARS),
            out,
            rows: cursor.rows,
            carray_count: cursor.carray_count,
            row_limit: usize::MAX,
        }
    }

    pub(crate) fn cursor(&self) -> CopyCursor {
        CopyCursor {
            rows: self.rows,
            carray_count: self.carray_count,
        }
    }

    /// Добавить строку. Возвращает `false`, когда достигнут
    /// [`MAX_COPY_LINES`] — дальше подавать бессмысленно.
    pub fn push(&mut self, r: CopyRow<'_>) -> bool {
        if self.rows >= self.row_limit {
            return false;
        }
        let i = self.rows;
        self.rows += 1;
        let (addr_w, bytes_w) = (self.addr_w, self.bytes_w);
        let out = &mut *self.out;
        match self.format {
            CopyFormat::Line => {
                if i > 0 {
                    out.push('\n');
                }
                if r.line.address.is_some() {
                    let _ = write!(out, "{:<addr_w$}  {:<bytes_w$}  ", r.addr, r.bytes);
                } else {
                    // Строки без адреса (разделители) — отступ той же ширины.
                    let _ = write!(out, "{:<addr_w$}  {:<bytes_w$}  ", "", "");
                }
                out.push_str(r.code.unwrapped().trim_end());
            }
            CopyFormat::Address => {
                if r.line.address.is_some() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(r.addr);
                }
            }
            CopyFormat::Bytes => {
                if !r.line.bytes.is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    push_hex_bytes(out, &r.line.bytes, " ", true);
                }
            }
            CopyFormat::CArray => {
                for b in &r.line.bytes {
                    if self.carray_count > 0 {
                        out.push(',');
                        if self.carray_count.is_multiple_of(16) {
                            out.push('\n');
                        } else {
                            out.push(' ');
                        }
                    }
                    out.push_str("0x");
                    push_hex_byte(out, *b, true);
                    self.carray_count += 1;
                }
            }
            CopyFormat::Code => {
                if r.line.has_code() || r.line.comment.is_some() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(r.code.unwrapped().trim_end());
                }
            }
            CopyFormat::IdaLine => {
                if i > 0 {
                    out.push('\n');
                }
                let _ = write!(
                    out,
                    "{}\t{}\t{}",
                    r.addr,
                    r.bytes,
                    r.code.unwrapped().trim_end()
                );
            }
            CopyFormat::Assembly => {
                let code = r.code.code_only();
                if !code.is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(code);
                }
            }
        }
        true
    }

    /// Сколько строк принято.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }
}

/// Собрать текст из готового набора строк (обёртка над [`CopyWriter`]).
pub fn render_copy<'a>(
    format: CopyFormat,
    rows: impl IntoIterator<Item = CopyRow<'a>>,
    addr_w: usize,
    bytes_w: usize,
    out: &mut String,
) -> CopyRenderOutcome {
    let mut w = CopyWriter::new(format, addr_w, bytes_w, out);
    let mut truncated = false;
    for r in rows {
        if !w.push(r) {
            truncated = true;
            break;
        }
    }
    CopyRenderOutcome {
        accepted: w.rows(),
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;
    use crate::compose::{compose_code, format_address, format_bytes};
    use crate::config::ListingConfig;
    use crate::types::AddrFormat;

    #[test]
    fn writer_bounds_artificial_padding_without_truncating_text() {
        let mut built = build(1, &[], "ret", &[], None);
        let mut out = String::new();
        render_copy(
            CopyFormat::Line,
            rows(std::slice::from_ref(&built)),
            usize::MAX,
            usize::MAX,
            &mut out,
        );
        assert!(out.len() < 2 * ListingConfig::MAX_COLUMN_CHARS + 20);
        assert!(out.ends_with("ret"));
        built.addr = "Ж".repeat(ListingConfig::MAX_COLUMN_CHARS + 17);
        render_copy(
            CopyFormat::Line,
            rows(std::slice::from_ref(&built)),
            usize::MAX,
            0,
            &mut out,
        );
        assert!(out.starts_with(&built.addr));
        assert!(out.ends_with("ret"));
        assert_eq!(
            out.chars().count(),
            ListingConfig::MAX_COLUMN_CHARS + 17 + 4 + 3
        );
    }

    struct Built {
        line: Line,
        code: CodeText,
        addr: String,
        bytes: String,
    }

    fn build(addr: u64, bytes: &[u8], mnem: &str, ops: &[&str], comment: Option<&str>) -> Built {
        let cfg = ListingConfig::default();
        let mut line = Line::default();
        {
            let mut b = LineBuilder::new(&mut line);
            b.address(addr).segment(".text").bytes(bytes).mnemonic(mnem);
            for (i, o) in ops.iter().enumerate() {
                if i > 0 {
                    b.punct(", ");
                }
                b.register(o);
            }
            if let Some(c) = comment {
                b.comment(c);
            }
        }
        let mut code = CodeText::default();
        compose_code(&line, &cfg, &mut code);
        let mut a = String::new();
        format_address(".text", addr, AddrFormat::Compact, &mut a);
        let mut bs = String::new();
        format_bytes(bytes, 8, &mut bs);
        Built {
            line,
            code,
            addr: a,
            bytes: bs,
        }
    }

    fn rows(b: &[Built]) -> Vec<CopyRow<'_>> {
        b.iter()
            .map(|x| CopyRow {
                line: &x.line,
                code: &x.code,
                addr: &x.addr,
                bytes: &x.bytes,
            })
            .collect()
    }

    fn two() -> Vec<Built> {
        vec![
            build(
                0x1000,
                &[0x48, 0x89, 0xE5],
                "mov",
                &["rbp", "rsp"],
                Some("frame"),
            ),
            build(0x1003, &[0xC3], "ret", &[], None),
        ]
    }

    #[test]
    fn line_format_aligned() {
        let b = two();
        let mut s = String::new();
        render_copy(CopyFormat::Line, rows(&b), 8, 23, &mut s);
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("0x1000    48 89 E5"));
        assert!(lines[0].contains("mov     rbp, rsp"));
        assert!(lines[0].ends_with("; frame"));
        assert!(lines[1].starts_with("0x1003    C3"));
        assert!(lines[1].ends_with("ret"));
        // Код начинается в одной колонке в обеих строках.
        assert_eq!(lines[0].find("mov"), lines[1].find("ret"));
    }

    #[test]
    fn address_format() {
        let b = two();
        let mut s = String::new();
        render_copy(CopyFormat::Address, rows(&b), 8, 23, &mut s);
        assert_eq!(s, "0x1000\n0x1003");
    }

    #[test]
    fn bytes_and_carray() {
        let b = two();
        let mut s = String::new();
        render_copy(CopyFormat::Bytes, rows(&b), 8, 23, &mut s);
        assert_eq!(s, "48 89 E5\nC3");
        render_copy(CopyFormat::CArray, rows(&b), 8, 23, &mut s);
        assert_eq!(s, "0x48, 0x89, 0xE5, 0xC3");
    }

    #[test]
    fn carray_wraps_every_16() {
        let bytes: Vec<u8> = (0..20).collect();
        let b = vec![build(0x10, &bytes, "db", &[], None)];
        let mut s = String::new();
        render_copy(CopyFormat::CArray, rows(&b), 8, 23, &mut s);
        assert_eq!(s.lines().count(), 2);
        assert!(s.lines().next().unwrap().ends_with("0x0F,"));
    }

    #[test]
    fn code_ida_assembly() {
        let b = two();
        let mut s = String::new();
        render_copy(CopyFormat::Code, rows(&b), 8, 23, &mut s);
        assert!(s.starts_with("mov     rbp, rsp"));
        assert!(s.ends_with("\nret"));
        render_copy(CopyFormat::IdaLine, rows(&b), 8, 23, &mut s);
        assert!(s.starts_with("0x1000\t48 89 E5\tmov"));
        render_copy(CopyFormat::Assembly, rows(&b), 8, 23, &mut s);
        assert_eq!(s, "mov     rbp, rsp\nret", "без комментария");
    }

    #[test]
    fn wrapped_comment_copies_unwrapped_in_every_text_format() {
        let cfg = ListingConfig::default();
        let text = "one two three four five six seven eight nine ten";
        let mut line = Line::default();
        LineBuilder::new(&mut line)
            .kind(crate::types::LineKind::Comment)
            .comment(text);
        let mut plain = CodeText::default();
        compose_code(&line, &cfg, &mut plain);
        let mut wrapped = plain.clone();
        assert!(crate::compose::wrap_comment_in_place(&mut wrapped, 12) > 1);
        for f in [CopyFormat::Line, CopyFormat::Code, CopyFormat::IdaLine] {
            let mut a = String::new();
            let mut b = String::new();
            for (code, out) in [(&plain, &mut a), (&wrapped, &mut b)] {
                let row = CopyRow {
                    line: &line,
                    code,
                    addr: "",
                    bytes: "",
                };
                render_copy(f, [row], 8, 23, out);
            }
            assert_eq!(a, b, "{f:?}: копия зависит от ширины окна");
            assert!(!b.contains('\n') && b.contains(text), "{f:?}: {b:?}");
        }
    }
}
