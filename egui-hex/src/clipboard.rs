//! Форматы копирования и разбор вставки.

use std::fmt::Write as _;

use egui_mods_core::fmt::{push_hex_byte, push_hex_bytes};

use crate::config::{CopyFormat, TextEncoding};
use crate::events::Column;
use crate::glyphs::text_char;

/// Почему копирование не состоялось.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum CopyRejection {
    /// Копировать нечего: источник пуст или выделение пусто.
    Nothing,
    /// В выделении есть недоступные байты (дырки источника), а формат не
    /// умеет «неизвестный байт». Hex-форматы (`HexSpaced`, `HexCompact`,
    /// `HexDump`) пишут их как `??` и копируют; остальные (массивы, Python,
    /// Base64, текст) отказываются — подмена нулями выдала бы выдуманные
    /// данные за настоящие.
    Holes,
}

impl CopyRejection {
    /// Текст отказа по подписям интерфейса.
    #[must_use]
    pub fn message(self, t: &crate::config::HexLabels) -> String {
        match self {
            Self::Nothing => String::new(),
            Self::Holes => t.copy_err_holes.to_string(),
        }
    }
}

/// Итог копирования выделения ([`crate::HexState::copy_as`]).
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct CopyOutcome {
    /// Текст для буфера обмена.
    pub text: String,
    /// Обрезано до `HexConfig::copy_limit` (в тексте — начало).
    pub truncated: bool,
    /// В тексте есть `??` на месте недоступных байт.
    pub had_holes: bool,
}

/// Отформатировать байты. `addr` — адрес первого байта (для `HexDump`),
/// `bpr` — байт в строке дампа.
#[must_use]
pub fn format_bytes(
    bytes: &[u8],
    fmt: CopyFormat,
    upper: bool,
    enc: TextEncoding,
    addr: u64,
    bpr: usize,
) -> String {
    format_bytes_masked(bytes, None, fmt, upper, enc, addr, bpr).unwrap_or_default()
}

/// То же с маской достоверности: `valid[i] == false` — байт недоступен.
/// Hex-форматы пишут такой байт как `??` (в текстовой колонке дампа — `?`);
/// прочие форматы при наличии недоступных байт дают `None`.
#[must_use]
pub fn format_bytes_masked(
    bytes: &[u8],
    valid: Option<&[bool]>,
    fmt: CopyFormat,
    upper: bool,
    enc: TextEncoding,
    addr: u64,
    bpr: usize,
) -> Option<String> {
    let ok = |i: usize| valid.is_none_or(|v| v.get(i).copied().unwrap_or(true));
    let has_holes = valid.is_some_and(|v| v.iter().take(bytes.len()).any(|&x| !x));
    if has_holes
        && !matches!(
            fmt,
            CopyFormat::HexSpaced | CopyFormat::HexCompact | CopyFormat::HexDump
        )
    {
        return None;
    }
    let hex = |s: &mut String, b: u8| push_hex_byte(s, b, upper);
    Some(match fmt {
        CopyFormat::HexSpaced if has_holes => {
            let mut s = String::with_capacity(bytes.len() * 3);
            for (i, &b) in bytes.iter().enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                if ok(i) {
                    hex(&mut s, b);
                } else {
                    s.push_str("??");
                }
            }
            s
        }
        CopyFormat::HexCompact if has_holes => {
            let mut s = String::with_capacity(bytes.len() * 2);
            for (i, &b) in bytes.iter().enumerate() {
                if ok(i) {
                    hex(&mut s, b);
                } else {
                    s.push_str("??");
                }
            }
            s
        }
        CopyFormat::HexSpaced => {
            let mut s = String::with_capacity(bytes.len() * 3);
            push_hex_bytes(&mut s, bytes, " ", upper);
            s
        }
        CopyFormat::HexCompact => {
            let mut s = String::with_capacity(bytes.len() * 2);
            push_hex_bytes(&mut s, bytes, "", upper);
            s
        }
        CopyFormat::CArray | CopyFormat::RustArray => {
            let (open, close) = if fmt == CopyFormat::CArray {
                ("{ ", " }")
            } else {
                ("[", "]")
            };
            let mut s = String::with_capacity(bytes.len() * 6 + 4);
            s.push_str(open);
            for (i, &b) in bytes.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                s.push_str("0x");
                hex(&mut s, b);
            }
            s.push_str(close);
            s
        }
        CopyFormat::PythonBytes => {
            let mut s = String::with_capacity(bytes.len() * 4 + 3);
            s.push_str("b\"");
            for &b in bytes {
                match b {
                    b'"' => s.push_str("\\\""),
                    b'\\' => s.push_str("\\\\"),
                    0x20..=0x7E => s.push(char::from(b)),
                    b'\n' => s.push_str("\\n"),
                    b'\r' => s.push_str("\\r"),
                    b'\t' => s.push_str("\\t"),
                    _ => {
                        let _ = write!(s, "\\x{b:02x}");
                    }
                }
            }
            s.push('"');
            s
        }
        CopyFormat::Base64 => base64(bytes),
        CopyFormat::Text => {
            let mut s = String::with_capacity(bytes.len());
            match enc {
                TextEncoding::Utf8 => {
                    for chunk in bytes.utf8_chunks() {
                        s.push_str(chunk.valid());
                        for _ in chunk.invalid() {
                            s.push('.');
                        }
                    }
                }
                TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
                    let be = enc == TextEncoding::Utf16Be;
                    let units = bytes.as_chunks::<2>().0.iter().map(|p| {
                        if be {
                            u16::from_be_bytes(*p)
                        } else {
                            u16::from_le_bytes(*p)
                        }
                    });
                    for r in char::decode_utf16(units) {
                        s.push(r.unwrap_or('.'));
                    }
                }
                _ => {
                    for &b in bytes {
                        s.push(text_char(b, enc).0);
                    }
                }
            }
            s
        }
        CopyFormat::HexDump => {
            let bpr = bpr.clamp(1, 256);
            let digits = crate::config::AddressWidth::Auto.digits(addr, bytes.len() as u64);
            let mut s = String::with_capacity(bytes.len() * 5);
            for (row, chunk) in bytes.chunks(bpr).enumerate() {
                let a = addr.wrapping_add((row * bpr) as u64);
                if upper {
                    let _ = write!(s, "{a:0digits$X}  ");
                } else {
                    let _ = write!(s, "{a:0digits$x}  ");
                }
                for i in 0..bpr {
                    if let Some(&b) = chunk.get(i) {
                        if ok(row * bpr + i) {
                            hex(&mut s, b);
                        } else {
                            s.push_str("??");
                        }
                    } else {
                        s.push_str("  ");
                    }
                    s.push(' ');
                }
                s.push(' ');
                for (i, &b) in chunk.iter().enumerate() {
                    if ok(row * bpr + i) {
                        s.push(text_char(b, TextEncoding::Ascii).0);
                    } else {
                        s.push('?');
                    }
                }
                s.push('\n');
            }
            s
        }
    })
}

/// Base64 (RFC 4648) без зависимостей.
#[must_use]
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).map_or(0, |&b| u32::from(b));
        let b2 = chunk.get(2).map_or(0, |&b| u32::from(b));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(A[((n >> 18) & 63) as usize]));
        out.push(char::from(A[((n >> 12) & 63) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(A[((n >> 6) & 63) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(A[(n & 63) as usize])
        } else {
            '='
        });
    }
    out
}

/// Разобрать вставляемый текст в байты по колонке, куда вставляют.
///
/// - [`Column::Data`]: пробелы по краям обрезаются; hex-текст (пары, пробелы,
///   `0x`, запятые) → байты, иначе — текст в кодировке `enc`.
/// - [`Column::Text`]: текст как есть (пробелы — тоже данные), всегда в
///   кодировке `enc`: «Cafe» в текстовой колонке — 4 символа, а не `CA FE`.
///
/// `Err(c)` — первый символ, непредставимый в однобайтовой кодировке
/// (раньше молча становился `?`).
pub fn parse_paste(text: &str, enc: TextEncoding, column: Column) -> Result<Vec<u8>, char> {
    match column {
        Column::Text => enc.encode(text),
        Column::Data => {
            let t = text.trim();
            if t.is_empty() {
                return Ok(Vec::new());
            }
            match parse_hex_text(t) {
                Some(bytes) => Ok(bytes),
                None => enc.encode(t),
            }
        }
    }
}

/// Только hex-цифры, пробелы, запятые и `0x` — иначе `None`.
fn parse_hex_text(t: &str) -> Option<Vec<u8>> {
    let mut digits = String::with_capacity(t.len());
    for tok in t.split(|c: char| c.is_whitespace() || c == ',') {
        let tok = tok
            .strip_prefix("0x")
            .or_else(|| tok.strip_prefix("0X"))
            .unwrap_or(tok);
        if !tok.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        if tok.len() % 2 != 0 && !tok.is_empty() {
            // `A B C` — одиночные цифры как байты `0A 0B 0C`? Нет: неоднозначно.
            return None;
        }
        digits.push_str(tok);
    }
    if digits.is_empty() {
        return None;
    }
    Some(
        digits
            .as_bytes()
            .chunks(2)
            .map(|p| {
                let s = std::str::from_utf8(p).expect("ASCII");
                u8::from_str_radix(s, 16).expect("проверено")
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let b = [0x4Du8, 0x5A, 0x90, 0x00];
        let f = |fmt| format_bytes(&b, fmt, true, TextEncoding::Ascii, 0x400, 16);
        assert_eq!(f(CopyFormat::HexSpaced), "4D 5A 90 00");
        assert_eq!(f(CopyFormat::HexCompact), "4D5A9000");
        assert_eq!(f(CopyFormat::CArray), "{ 0x4D, 0x5A, 0x90, 0x00 }");
        assert_eq!(f(CopyFormat::RustArray), "[0x4D, 0x5A, 0x90, 0x00]");
        assert_eq!(f(CopyFormat::PythonBytes), "b\"MZ\\x90\\x00\"");
        assert_eq!(f(CopyFormat::Base64), "TVqQAA==");
        assert_eq!(f(CopyFormat::Text), "MZ..");
        assert_eq!(
            format_bytes(&b, CopyFormat::HexSpaced, false, TextEncoding::Ascii, 0, 16),
            "4d 5a 90 00"
        );
        let dump = format_bytes(
            &[0x41; 20],
            CopyFormat::HexDump,
            true,
            TextEncoding::Ascii,
            0x1000,
            16,
        );
        let lines: Vec<&str> = dump.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("00001000  41 41"));
        assert!(lines[0].ends_with("AAAAAAAAAAAAAAAA"));
        assert!(lines[1].starts_with("00001010  41 41 41 41 "));
        assert!(lines[1].contains("      "), "пустые ячейки выровнены");
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }

    #[test]
    fn text_formats_multibyte() {
        let s = "Жа".as_bytes();
        assert_eq!(
            format_bytes(s, CopyFormat::Text, true, TextEncoding::Utf8, 0, 16),
            "Жа"
        );
        let mut u = Vec::new();
        for c in "Hi".encode_utf16() {
            u.extend_from_slice(&c.to_le_bytes());
        }
        assert_eq!(
            format_bytes(&u, CopyFormat::Text, true, TextEncoding::Utf16Le, 0, 16),
            "Hi"
        );
        assert_eq!(
            format_bytes(&[0xE9], CopyFormat::Text, true, TextEncoding::Latin1, 0, 16),
            "é"
        );
        assert_eq!(
            format_bytes(
                b"\xff\xfe",
                CopyFormat::Text,
                true,
                TextEncoding::Utf8,
                0,
                16
            ),
            ".."
        );
    }

    #[test]
    fn paste_parsing() {
        let d = |t: &str, e| parse_paste(t, e, Column::Data);
        assert_eq!(
            d("4D 5A 90 00", TextEncoding::Ascii),
            Ok(vec![0x4D, 0x5A, 0x90, 0x00])
        );
        assert_eq!(d("4d5a", TextEncoding::Ascii), Ok(vec![0x4D, 0x5A]));
        assert_eq!(d("0x4D, 0x5A", TextEncoding::Ascii), Ok(vec![0x4D, 0x5A]));
        assert_eq!(d("Hello", TextEncoding::Ascii), Ok(b"Hello".to_vec()));
        assert_eq!(
            d("abc", TextEncoding::Ascii),
            Ok(b"abc".to_vec()),
            "нечётный hex — текст"
        );
        assert_eq!(d("Ж", TextEncoding::Utf8), Ok("Ж".as_bytes().to_vec()));
        assert_eq!(d("A", TextEncoding::Utf16Le), Ok(vec![b'A', 0]));
        assert_eq!(d("A", TextEncoding::Utf16Be), Ok(vec![0, b'A']));
        assert_eq!(d("Ж", TextEncoding::Ascii), Err('Ж'), "не подмена на ?");
        assert_eq!(d("   ", TextEncoding::Ascii), Ok(vec![]));
        // `cafe` в колонке данных — валидный hex.
        assert_eq!(d("cafe", TextEncoding::Ascii), Ok(vec![0xCA, 0xFE]));
        // Обрезка краёв одинакова для hex и текста.
        assert_eq!(
            d("  Hi there \n", TextEncoding::Latin1),
            Ok(b"Hi there".to_vec())
        );
    }

    #[test]
    fn paste_into_text_column_is_never_parsed_as_hex() {
        let t = |s: &str, e| parse_paste(s, e, Column::Text);
        assert_eq!(t("Cafe", TextEncoding::Ascii), Ok(b"Cafe".to_vec()));
        assert_eq!(
            t(" 4D ", TextEncoding::Ascii),
            Ok(b" 4D ".to_vec()),
            "пробелы — данные"
        );
        assert_eq!(t("Hi", TextEncoding::Utf16Le), Ok(vec![b'H', 0, b'i', 0]));
        assert_eq!(t("€", TextEncoding::Latin1), Err('€'));
    }

    #[test]
    fn utf16be_text_copy() {
        let mut u = Vec::new();
        for c in "Hi".encode_utf16() {
            u.extend_from_slice(&c.to_be_bytes());
        }
        assert_eq!(
            format_bytes(&u, CopyFormat::Text, true, TextEncoding::Utf16Be, 0, 16),
            "Hi"
        );
    }
}
