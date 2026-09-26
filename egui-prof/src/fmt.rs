//! Человекочитаемые длительности и шаги линейки времени.
//!
//! Всё пишет в переданный `String` (`write!` без промежуточных строк), чтобы
//! ячейки таблиц и подписи не аллоцировали на кадр.
//!
//! Кандидат на перенос в `egui_mods_core::fmt` (там сейчас только
//! hex-байты).

use std::fmt::Write as _;

/// Единицы длительности по возрастанию: делитель в наносекундах и суффикс.
const UNITS: [(f64, &str); 4] = [(1.0, "ns"), (1e3, "µs"), (1e6, "ms"), (1e9, "s")];

/// Дописать длительность `ns` тремя значащими цифрами: `999 ns`,
/// `1.00 µs`, `12.3 µs`, `123 µs`, `1.00 ms` … `1.00 s`, `1234 s`.
///
/// Округление, переходящее через границу единицы (`999.6 µs`), поднимает
/// единицу (`1.00 ms`), а не пишет `1000 µs`.
pub fn write_duration(out: &mut String, ns: u64) {
    if ns < 1000 {
        let _ = write!(out, "{ns} ns");
        return;
    }
    write_duration_f(out, ns as f64);
}

/// Как [`write_duration`], но из `f64` (средние, доли). `NaN`/`∞` и
/// отрицательные пишутся как `—`.
pub fn write_duration_f(out: &mut String, ns: f64) {
    if !ns.is_finite() || ns < 0.0 {
        out.push('—');
        return;
    }
    if ns < 999.5 {
        let _ = write!(out, "{:.0} ns", ns);
        return;
    }
    let mut unit = 1;
    while unit + 1 < UNITS.len() && ns >= UNITS[unit + 1].0 {
        unit += 1;
    }
    loop {
        let (div, suffix) = UNITS[unit];
        let x = ns / div;
        let mut decimals = if x < 10.0 {
            2
        } else if x < 100.0 {
            1
        } else {
            0
        };
        // Округление может перейти через разряд: 9.996 → 10.00.
        let rounded = round_to(x, decimals);
        if decimals == 2 && rounded >= 10.0 {
            decimals = 1;
        }
        if decimals >= 1 && round_to(x, decimals) >= 100.0 {
            decimals = 0;
        }
        if round_to(x, decimals) >= 1000.0 && unit + 1 < UNITS.len() {
            unit += 1;
            continue;
        }
        let _ = write!(out, "{x:.decimals$} {suffix}");
        return;
    }
}

fn round_to(x: f64, decimals: usize) -> f64 {
    let k = 10f64.powi(decimals as i32);
    (x * k).round() / k
}

/// Длительность строкой (для подсказок и тестов; на горячем пути —
/// [`write_duration`] в свой буфер).
#[must_use]
pub fn duration(ns: u64) -> String {
    let mut s = String::new();
    write_duration(&mut s, ns);
    s
}

/// Метка момента от начала захвата с точностью до микросекунды:
/// `12.345678 s`.
pub fn write_timestamp(out: &mut String, ns: u64) {
    let secs = ns / 1_000_000_000;
    let micros = (ns % 1_000_000_000) / 1000;
    let _ = write!(out, "{secs}.{micros:06} s");
}

/// Наименьший «круглый» шаг `1/2/5·10ⁿ` нс, не меньше `min_ns` (и не
/// меньше 1 нс). `NaN`/`∞`/`≤ 0` — 1 нс.
#[must_use]
pub fn nice_step(min_ns: f64) -> f64 {
    if !min_ns.is_finite() || min_ns <= 1.0 {
        return 1.0;
    }
    let p = 10f64.powf(min_ns.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if p * m >= min_ns * (1.0 - 1e-12) {
            return p * m;
        }
    }
    p * 10.0
}

/// Единица подписи линейки для шага `step_ns`: делитель, суффикс и
/// число знаков после запятой.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TickUnit {
    /// Делитель, нс.
    pub div: f64,
    /// Суффикс (`ns`, `µs`, `ms`, `s`).
    pub suffix: &'static str,
    /// Знаков после запятой.
    pub decimals: usize,
}

/// Единица для шага: крупнейшая из `ns/µs/ms/s`, не больше `10 × шаг`
/// (шаг 200 µs подписывается `0.2 ms`), знаки — сколько нужно, чтобы шаг
/// был виден точно (0 или 1 для шагов `1/2/5·10ⁿ`).
#[must_use]
pub fn tick_unit(step_ns: f64) -> TickUnit {
    let step = if step_ns.is_finite() && step_ns > 0.0 {
        step_ns
    } else {
        1.0
    };
    let mut pick = UNITS[0];
    for u in UNITS {
        if u.0 <= step * 10.0 * (1.0 + 1e-9) {
            pick = u;
        }
    }
    let ratio = step / pick.0;
    let decimals = if ratio >= 1.0 - 1e-9 {
        0
    } else {
        (-ratio.log10()).ceil().max(0.0) as usize
    };
    TickUnit {
        div: pick.0,
        suffix: pick.1,
        decimals,
    }
}

/// Подпись смещения на линейке: `+0.2 ms`, `+250 µs`.
pub fn write_offset(out: &mut String, offset_ns: f64, unit: TickUnit) {
    let v = offset_ns / unit.div;
    let d = unit.decimals;
    let _ = write!(out, "+{v:.d$} {}", unit.suffix);
}

/// Дописать объём памяти: `512 B`, `1.50 KiB`, `12.0 MiB`, `3.25 GiB`
/// (три значащие цифры, как `prof_core::analysis::fmt_bytes`).
pub fn write_bytes(out: &mut String, bytes: u64) {
    write_bytes_f(out, bytes as f64);
}

/// Как [`write_bytes`] со знаком (прирост `net`): `+1.50 KiB`, `−512 B`.
pub fn write_bytes_signed(out: &mut String, bytes: i64) {
    match bytes.signum() {
        1 => out.push('+'),
        -1 => out.push('−'),
        _ => {}
    }
    write_bytes_f(out, bytes.unsigned_abs() as f64);
}

fn write_bytes_f(out: &mut String, bytes: f64) {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if !bytes.is_finite() || bytes < 0.0 {
        out.push('—');
        return;
    }
    if bytes < 1024.0 {
        let _ = write!(out, "{bytes:.0} B");
        return;
    }
    let mut v = bytes;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    // Округление, переходящее в следующую единицу (1023.9 KiB → 1.00 MiB).
    if v >= 999.5 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    let digits = if v >= 99.95 {
        0
    } else if v >= 9.995 {
        1
    } else {
        2
    };
    let _ = write!(out, "{v:.digits$} {}", UNITS[unit]);
}

/// Объём памяти строкой (подсказки, тесты).
#[must_use]
pub fn bytes(n: u64) -> String {
    let mut s = String::new();
    write_bytes(&mut s, n);
    s
}

/// Поиск подстроки без учёта регистра без аллокаций: `needle_lower` уже в
/// нижнем регистре.
#[must_use]
pub fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let mut starts = hay.char_indices();
    loop {
        let Some((i, _)) = starts.next() else {
            return false;
        };
        let mut h = hay[i..].chars().flat_map(char::to_lowercase);
        let mut ok = true;
        for n in needle_lower.chars() {
            if h.next() != Some(n) {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_ci_matches_any_case() {
        assert!(contains_ci("Decode Frame", "frame"));
        assert!(contains_ci("ПАРСЕР", "парс"));
        assert!(!contains_ci("abc", "abd"));
        assert!(contains_ci("abc", ""));
    }

    #[test]
    fn bytes_are_human_and_do_not_overflow_units() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1536), "1.50 KiB");
        assert_eq!(bytes(12 << 20), "12.0 MiB");
        assert_eq!(bytes(1023 * 1024 + 1000), "1.00 MiB");
        assert_eq!(bytes(u64::MAX), "16777216 TiB");
        let mut s = String::new();
        write_bytes_signed(&mut s, -2048);
        assert_eq!(s, "−2.00 KiB");
        s.clear();
        write_bytes_signed(&mut s, 100);
        assert_eq!(s, "+100 B");
    }

    #[test]
    fn offset_label() {
        let mut s = String::new();
        write_offset(&mut s, 400_000.0, tick_unit(200_000.0));
        assert_eq!(s, "+0.4 ms");
    }
}
