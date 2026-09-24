//! Декодирование значений из байтов: целые произвольной ширины LE/BE,
//! half-float (`f16`, `bf16`), дата/время DOS. Единственное место, где
//! собирается значение из байтов, — ячейки данных, детект указателей и
//! инспектор берут его отсюда.

use crate::config::Endian;

/// Беззнаковое значение первых `n = bytes.len() ≤ 8` байт.
#[inline]
#[must_use]
pub(crate) fn uint(bytes: &[u8], endian: Endian) -> u64 {
    let n = bytes.len().min(8);
    let mut buf = [0u8; 8];
    match endian {
        Endian::Little => {
            buf[..n].copy_from_slice(&bytes[..n]);
            u64::from_le_bytes(buf)
        }
        Endian::Big => {
            buf[8 - n..].copy_from_slice(&bytes[..n]);
            u64::from_be_bytes(buf)
        }
    }
}

/// Знаковое значение первых `n = bytes.len() ≤ 8` байт (расширение знака).
#[inline]
#[must_use]
pub(crate) fn sint(bytes: &[u8], endian: Endian) -> i64 {
    let n = bytes.len().min(8);
    if n == 0 {
        return 0;
    }
    let shift = 64 - 8 * n as u32;
    ((uint(bytes, endian) << shift) as i64) >> shift
}

/// Беззнаковое 128-битное значение первых 16 байт.
#[inline]
#[must_use]
pub(crate) fn u128_of(bytes: &[u8; 16], endian: Endian) -> u128 {
    match endian {
        Endian::Little => u128::from_le_bytes(*bytes),
        Endian::Big => u128::from_be_bytes(*bytes),
    }
}

/// IEEE 754 binary16 → `f32` (точно: каждое `f16` представимо в `f32`).
#[must_use]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exp = u32::from((bits >> 10) & 0x1F);
    let man = u32::from(bits & 0x3FF);
    let out = match (exp, man) {
        (0, 0) => sign,
        (0, m) => {
            // Субнормальное: нормализуем мантиссу.
            // Сдвиг старшего бита мантиссы в позицию скрытого бита (0x400).
            let lz = m.leading_zeros() - 21;
            let m = (m << lz) & 0x3FF;
            let e = 127 - 14 - lz;
            sign | (e << 23) | (m << 13)
        }
        (0x1F, 0) => sign | 0x7F80_0000,
        (0x1F, m) => sign | 0x7FC0_0000 | (m << 13),
        (e, m) => sign | ((e + 127 - 15) << 23) | (m << 13),
    };
    f32::from_bits(out)
}

/// bfloat16 → `f32`: старшие 16 бит `f32`.
#[inline]
#[must_use]
pub fn bf16_to_f32(bits: u16) -> f32 {
    f32::from_bits(u32::from(bits) << 16)
}

/// Дата/время MS-DOS (FAT, ZIP): младшее слово — время, старшее — дата.
/// `YYYY-MM-DD HH:MM:SS`; `None` — поля вне диапазона.
#[must_use]
pub fn format_dos_datetime(dword: u32) -> Option<String> {
    let time = dword & 0xFFFF;
    let date = dword >> 16;
    let sec = (time & 0x1F) * 2;
    let min = (time >> 5) & 0x3F;
    let hour = time >> 11;
    let day = date & 0x1F;
    let month = (date >> 5) & 0x0F;
    let year = 1980 + (date >> 9);
    if !(1..=12).contains(&month) || day == 0 || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    let dim = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > dim {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uint_and_sint_any_width() {
        let b = [0x78, 0x56, 0x34, 0x12, 0xFF, 0xFF, 0xFF, 0xFF];
        assert_eq!(uint(&b[..4], Endian::Little), 0x1234_5678);
        assert_eq!(uint(&b[..4], Endian::Big), 0x7856_3412);
        assert_eq!(uint(&b[..3], Endian::Little), 0x34_5678, "24 бита");
        assert_eq!(uint(&b[..3], Endian::Big), 0x78_5634);
        assert_eq!(uint(&b, Endian::Little), 0xFFFF_FFFF_1234_5678);
        assert_eq!(uint(&[], Endian::Little), 0);
        assert_eq!(sint(&[0xFF, 0xFF, 0xFF], Endian::Little), -1, "i24");
        assert_eq!(sint(&[0xFF, 0xFF, 0x7F], Endian::Little), 0x7F_FFFF);
        assert_eq!(sint(&[0x80], Endian::Big), -128);
        assert_eq!(sint(&b, Endian::Little), i64::from_le_bytes(b));
        let mut w = [0u8; 16];
        w[0] = 1;
        assert_eq!(u128_of(&w, Endian::Little), 1);
        assert_eq!(u128_of(&w, Endian::Big), 1u128 << 120);
    }

    #[test]
    fn half_floats_decode_exactly() {
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert_eq!(f16_to_f32(0xC000), -2.0);
        assert_eq!(f16_to_f32(0x7BFF), 65504.0, "максимум f16");
        assert_eq!(
            f16_to_f32(0x0001),
            2f32.powi(-24),
            "минимальное субнормальное"
        );
        assert_eq!(f16_to_f32(0x03FF), 1023.0 * 2f32.powi(-24));
        assert_eq!(f16_to_f32(0x0400), 2f32.powi(-14), "минимальное нормальное");
        assert_eq!(f16_to_f32(0x8000).to_bits(), 0x8000_0000, "-0");
        assert_eq!(f16_to_f32(0x7C00), f32::INFINITY);
        assert!(f16_to_f32(0x7E00).is_nan());
        assert_eq!(bf16_to_f32(0x3F80), 1.0);
        assert_eq!(bf16_to_f32(0xC040), -3.0);
    }

    #[test]
    fn dos_datetime_validates_fields() {
        // 2024-02-29 13:45:30 → дата (44 << 9 | 2 << 5 | 29), время (13 << 11 | 45 << 5 | 15).
        let date = (44u32 << 9) | (2 << 5) | 29;
        let time = (13u32 << 11) | (45 << 5) | 15;
        assert_eq!(
            format_dos_datetime((date << 16) | time).as_deref(),
            Some("2024-02-29 13:45:30")
        );
        let bad_day = (43u32 << 9) | (2 << 5) | 29; // 2023 — не високосный
        assert_eq!(format_dos_datetime(bad_day << 16), None);
        assert_eq!(format_dos_datetime(0), None, "месяц 0");
        let bad_hour = 24u32 << 11;
        assert_eq!(format_dos_datetime((date << 16) | bad_hour), None);
    }
}
