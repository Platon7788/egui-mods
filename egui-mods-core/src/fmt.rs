//! Текстовое форматирование байтов для колонок и буфера обмена.
//!
//! Шестнадцатеричная запись байтов через разделитель нужна и hex-вьюеру
//! (`egui-hex`: форматы копирования `HexSpaced`/`HexCompact`/массивы), и
//! листингу (`egui-listing`: колонка байтов инструкции, копирование
//! `Bytes`/`CArray`). Контракты верхнеуровневых функций у крейтов разные
//! (у листинга — лимит с маркером `+`, у hex — десяток форматов), общая
//! здесь только запись самих байтов — без `fmt::Write` и без аллокаций
//! сверх роста `out`.

/// Цифры в нижнем и верхнем регистре.
const LOWER: &[u8; 16] = b"0123456789abcdef";
const UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// Дописать байт двумя hex-цифрами (`0x0A` → `0A` / `0a`) — то же, что
/// `write!(out, "{b:02X}")`, без форматной машинерии.
#[inline]
pub fn push_hex_byte(out: &mut String, b: u8, upper: bool) {
    let digits = if upper { UPPER } else { LOWER };
    out.push(char::from(digits[usize::from(b >> 4)]));
    out.push(char::from(digits[usize::from(b & 0x0F)]));
}

/// Дописать байты hex-парами через `sep` (перед первым байтом и после
/// последнего разделителя нет): `[0x90, 0x0A]` + `" "` → `90 0A`,
/// с `""` → `900A`. Пустой срез — ничего не дописывается.
pub fn push_hex_bytes(out: &mut String, bytes: &[u8], sep: &str, upper: bool) {
    out.reserve(bytes.len() * (2 + sep.len()));
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        push_hex_byte(out, b, upper);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    #[test]
    fn byte_matches_std_formatting_for_all_values() {
        for b in 0..=u8::MAX {
            let (mut got, mut want) = (String::new(), String::new());
            push_hex_byte(&mut got, b, true);
            write!(want, "{b:02X}").unwrap();
            assert_eq!(got, want);
            got.clear();
            want.clear();
            push_hex_byte(&mut got, b, false);
            write!(want, "{b:02x}").unwrap();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn bytes_with_separator() {
        let mut s = String::from(">");
        push_hex_bytes(&mut s, &[0x90, 0x0A, 0xFF], " ", true);
        assert_eq!(s, ">90 0A FF");
        s.clear();
        push_hex_bytes(&mut s, &[0xDE, 0xAD], "", false);
        assert_eq!(s, "dead");
        s.clear();
        push_hex_bytes(&mut s, &[], ", ", true);
        assert_eq!(s, "");
        push_hex_bytes(&mut s, &[7], ", ", true);
        assert_eq!(s, "07", "один байт — без разделителя");
    }
}
