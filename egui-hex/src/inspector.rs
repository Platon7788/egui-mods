//! Инспектор данных: интерпретации байтов под курсором (целые 8…128 бит
//! и 24-битные, f16/bf16/f32/f64, символы, указатель, время unix/FILETIME/
//! DOS, GUID, LEB128) и сводка по выделению.
//!
//! Отдельный виджет на том же [`HexState`]; собран из стандартных
//! egui-виджетов — не горячий путь.

use std::fmt::Write as _;

use egui::{Id, RichText, Ui};

use crate::config::{Endian, HexConfig, HexLabels, fill};
use crate::events::InspectorEvents;
use crate::source::HexSource;
use crate::state::HexState;
use crate::theme::HexTheme;
use crate::values;
use crate::view::HexView;

/// Предел выделения для CRC/энтропии (байт).
const SUMMARY_CAP: u64 = 1 << 20;

/// Значения по байтам — общий декодер [`crate::values`].
#[inline]
fn u16_at(b: &[u8], e: Endian) -> u16 {
    values::uint(&b[..2], e) as u16
}
#[inline]
fn u32_at(b: &[u8], e: Endian) -> u32 {
    values::uint(&b[..4], e) as u32
}
#[inline]
fn u64_at(b: &[u8], e: Endian) -> u64 {
    values::uint(&b[..8], e)
}
#[inline]
fn i64_at(b: &[u8], e: Endian) -> i64 {
    values::sint(&b[..8], e)
}
#[inline]
fn f32_at(b: &[u8], e: Endian) -> f32 {
    f32::from_bits(u32_at(b, e))
}
#[inline]
fn f64_at(b: &[u8], e: Endian) -> f64 {
    f64::from_bits(u64_at(b, e))
}

/// Дата по дням от эпохи Unix (алгоритм Хиннанта). `(год, месяц, день)`.
#[must_use]
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY-MM-DD HH:MM:SS` UTC по секундам Unix; `None` вне 0001..9999.
#[must_use]
pub fn format_unix(secs: i64) -> Option<String> {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    if !(1..=9999).contains(&y) {
        return None;
    }
    Some(format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    ))
}

/// FILETIME (100 нс от 1601-01-01) → UTC.
#[must_use]
pub fn format_filetime(ft: u64) -> Option<String> {
    const EPOCH_DIFF: i64 = 11_644_473_600;
    let secs = i64::try_from(ft / 10_000_000).ok()? - EPOCH_DIFF;
    format_unix(secs)
}

/// GUID в формате Microsoft (`{8-4-4-4-12}`, первые три поля LE).
#[must_use]
pub fn format_guid(b: &[u8; 16]) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// ULEB128: `(значение, длина)`; `None` — не завершён в 10 байтах.
#[must_use]
pub fn uleb128(b: &[u8]) -> Option<(u64, usize)> {
    let mut v: u64 = 0;
    for (i, &x) in b.iter().take(10).enumerate() {
        let bits = u64::from(x & 0x7F);
        // Десятый байт несёт только 1 бит значения.
        if i == 9 && bits > 1 {
            return None;
        }
        v |= bits << (i * 7);
        if x & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

/// SLEB128.
#[must_use]
pub fn sleb128(b: &[u8]) -> Option<(i64, usize)> {
    let mut v: i64 = 0;
    let mut shift = 0u32;
    for (i, &x) in b.iter().take(10).enumerate() {
        if shift >= 64 {
            return None;
        }
        v |= i64::from(x & 0x7F) << shift;
        shift += 7;
        if x & 0x80 == 0 {
            if shift < 64 && x & 0x40 != 0 {
                v |= -1i64 << shift;
            }
            return Some((v, i + 1));
        }
    }
    None
}

/// CRC-32 (IEEE 802.3), табличный.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::LazyLock<[u32; 256]> = std::sync::LazyLock::new(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *e = c;
        }
        t
    });
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = TABLE[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Сводка по выделению. Кэшируется в [`HexState`] по ключу
/// `(lo, hi, версия источника, версия патчей)`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Summary {
    pub key: (u64, u64, u64, u64),
    pub sum: u64,
    pub crc: Option<u32>,
    pub entropy: Option<f32>,
}

fn summary(state: &mut HexState, source: &dyn HexSource, lo: u64, hi: u64) -> Summary {
    let key = (lo, hi, source.version(), state.patches.version());
    if let Some(cached) = state.summary.as_ref().filter(|s| s.key == key) {
        return cached.clone();
    }
    let computed = compute_summary(state, source, lo, hi, key);
    state.summary = Some(computed.clone());
    computed
}

fn compute_summary(
    state: &HexState,
    source: &dyn HexSource,
    lo: u64,
    hi: u64,
    key: (u64, u64, u64, u64),
) -> Summary {
    let n = hi - lo;
    if n > SUMMARY_CAP {
        return Summary {
            key,
            sum: 0,
            crc: None,
            entropy: None,
        };
    }
    let mut buf = vec![0u8; n as usize];
    state.read_patched(source, lo, &mut buf);
    let sum = buf.iter().fold(0u64, |a, &b| a.wrapping_add(u64::from(b)));
    Summary {
        key,
        sum,
        crc: Some(crc32(&buf)),
        entropy: Some(crate::detect::shannon(&buf)),
    }
}

/// Компактная запись float: обычная в разумном диапазоне, иначе
/// экспоненциальная (иначе `1e-300` печатается тремястами нулями).
#[must_use]
pub fn format_float(v: f64) -> String {
    if v == 0.0 {
        return "0".to_owned();
    }
    if !v.is_finite() {
        return format!("{v}");
    }
    let a = v.abs();
    if (1e-6..1e12).contains(&a) {
        format!("{v}")
    } else {
        format!("{v:.6e}")
    }
}

/// Значение с копированием по клику.
fn value_row(
    ui: &mut Ui,
    theme: &HexTheme,
    texts: &HexLabels,
    label: &str,
    value: &str,
    events: &mut InspectorEvents,
) -> egui::Response {
    ui.label(RichText::new(label).monospace().color(theme.fg_dim));
    let r = ui
        .add(
            egui::Label::new(RichText::new(value).monospace().color(theme.fg))
                .truncate()
                .sense(egui::Sense::click()),
        )
        .on_hover_text(value)
        .on_hover_text(texts.inspector_click_copy.as_str());
    if r.clicked() {
        ui.ctx().copy_text(value.to_owned());
        events.copied = true;
    }
    ui.end_row();
    r
}

/// Инспектор данных под курсором. Рисует свой фон (`theme.bg`) — цвета
/// темы не зависят от визуальной схемы egui у потребителя.
pub fn hex_inspector(
    ui: &mut Ui,
    id: Id,
    source: &dyn HexSource,
    cfg: &HexConfig,
    theme: &HexTheme,
    state: &mut HexState,
    view: &dyn HexView,
) -> InspectorEvents {
    // Ширину задаёт контейнер, а не содержимое: длинные значения (u64,
    // GUID, FILETIME) не должны раздувать боковую панель и выдавливать сам
    // hex-виджет — они обрезаются с многоточием и полным текстом в подсказке.
    const MARGIN: i8 = 6;
    // Кнопка «перейти по указателю» — значок egui-icons.
    egui_icons::install(ui.ctx());
    let width = (ui.available_width() - f32::from(MARGIN) * 2.0).max(0.0);
    egui::Frame::new()
        .fill(theme.bg)
        .inner_margin(egui::Margin::same(MARGIN))
        .show(ui, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            inspector_body(ui, id, source, cfg, theme, state, view)
        })
        .inner
}

fn inspector_body(
    ui: &mut Ui,
    id: Id,
    source: &dyn HexSource,
    cfg: &HexConfig,
    theme: &HexTheme,
    state: &mut HexState,
    view: &dyn HexView,
) -> InspectorEvents {
    let tx = &cfg.texts;
    let mut events = InspectorEvents::default();
    let len = source.len();
    let base = source.base();
    if len == 0 {
        ui.label(RichText::new(tx.inspector_empty.as_str()).color(theme.fg_dim));
        return events;
    }
    let off = state.cursor.min(len - 1);
    let addr = base.wrapping_add(off);
    let mut buf = [0u8; 16];
    let mut valid = [false; 16];
    // Минимум — в `u64`: каст `len - off` до `min` усекал бы на 32 битах.
    let want = (len - off).min(16) as usize;
    // Из окна кадра, если курсор виден, — без обращения к источнику.
    state.read_raw(source, off, &mut buf[..want], &mut valid[..want]);
    state.patches.apply_to(&mut buf[..want], off);
    for (p, _, new) in state.patches.segments(off..off + want as u64) {
        let i = (p - off) as usize;
        valid[i..i + new.len()].fill(true);
    }
    let avail = valid.iter().position(|&v| !v).unwrap_or(want);
    let mut endian = state.inspector_endian(cfg);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("0x{addr:X}"))
                .monospace()
                .strong()
                .color(theme.fg),
        );
        if base != 0 {
            ui.label(
                RichText::new(format!("+0x{off:X}"))
                    .monospace()
                    .color(theme.fg_dim),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .selectable_value(&mut endian, Endian::Big, "BE")
                .changed()
                | ui.selectable_value(&mut endian, Endian::Little, "LE")
                    .changed()
            {
                state.inspector_endian = Some(endian);
            }
        });
    });
    ui.separator();
    let e = endian;
    let b = &buf[..];
    let dash = "—".to_owned();
    let mut s = String::new();

    let max_w = ui.max_rect().width();
    egui::Grid::new(id.with("grid"))
        .num_columns(2)
        .spacing([12.0, 2.0])
        .striped(false)
        .max_col_width((max_w - 100.0).max(60.0))
        .show(ui, |ui| {
            let ev = &mut events;
            // Целые.
            if avail >= 1 {
                let _ = write!(
                    s,
                    "{}  {}  0x{:02X}  0b{:08b}",
                    b[0], b[0] as i8, b[0], b[0]
                );
                value_row(ui, theme, tx, "u8 / i8", &s, ev);
                s.clear();
            } else {
                value_row(ui, theme, tx, "u8 / i8", &dash, ev);
            }
            if avail >= 2 {
                let v = u16_at(b, e);
                let _ = write!(s, "{v}  {}  0x{v:04X}", v as i16);
                value_row(ui, theme, tx, "u16 / i16", &s, ev);
                s.clear();
            } else {
                value_row(ui, theme, tx, "u16 / i16", &dash, ev);
            }
            if avail >= 2 {
                let bits = u16_at(b, e);
                s.push_str(&format_float(f64::from(values::f16_to_f32(bits))));
                value_row(ui, theme, tx, "f16", &s, ev);
                s.clear();
                s.push_str(&format_float(f64::from(values::bf16_to_f32(bits))));
                value_row(ui, theme, tx, "bf16", &s, ev);
                s.clear();
            }
            if avail >= 3 {
                let v = values::uint(&b[..3], e);
                let _ = write!(s, "{v}  {}  0x{v:06X}", values::sint(&b[..3], e));
                value_row(ui, theme, tx, "u24 / i24", &s, ev);
                s.clear();
            }
            if avail >= 4 {
                let v = u32_at(b, e);
                let _ = write!(s, "{v}  {}  0x{v:08X}", v as i32);
                value_row(ui, theme, tx, "u32 / i32", &s, ev);
                s.clear();
                s.push_str(&format_float(f64::from(f32_at(b, e))));
                value_row(ui, theme, tx, "f32", &s, ev);
                s.clear();
            } else {
                value_row(ui, theme, tx, "u32 / i32", &dash, ev);
                value_row(ui, theme, tx, "f32", &dash, ev);
            }
            if avail >= 8 {
                let v = u64_at(b, e);
                let _ = write!(s, "{v}  {}  0x{v:016X}", v as i64);
                value_row(ui, theme, tx, "u64 / i64", &s, ev);
                s.clear();
                s.push_str(&format_float(f64_at(b, e)));
                value_row(ui, theme, tx, "f64", &s, ev);
                s.clear();
            } else {
                value_row(ui, theme, tx, "u64 / i64", &dash, ev);
                value_row(ui, theme, tx, "f64", &dash, ev);
            }
            if avail >= 16 {
                let mut w = [0u8; 16];
                w.copy_from_slice(&b[..16]);
                let v = values::u128_of(&w, e);
                let _ = write!(s, "{v}  {}", v as i128);
                value_row(ui, theme, tx, "u128 / i128", &s, ev);
                s.clear();
            }
            // Символы.
            if avail >= 1 {
                let c = b[0];
                if (0x20..=0x7E).contains(&c) {
                    let _ = write!(s, "'{}'", char::from(c));
                } else {
                    let _ = write!(s, "\\x{c:02X}");
                }
                if let Some(ch) = std::str::from_utf8(&b[..avail.min(4)])
                    .ok()
                    .or_else(|| b[..avail.min(4)].utf8_chunks().next().map(|ch| ch.valid()))
                    .and_then(|st| st.chars().next())
                    .filter(|ch| !ch.is_ascii())
                {
                    let _ = write!(s, "   UTF-8 '{ch}'");
                }
                if avail >= 2 {
                    let u = u16::from_le_bytes([b[0], b[1]]);
                    if let Some(ch) = char::from_u32(u32::from(u)).filter(|c| !c.is_control()) {
                        let _ = write!(s, "   UTF-16 '{ch}'");
                    }
                }
                value_row(ui, theme, tx, tx.inspector_char.as_str(), &s, ev);
                s.clear();
            }
            // Указатель.
            let psz = usize::from(cfg.detect.pointer_size.clamp(2, 8));
            if avail >= psz {
                let v = values::uint(&b[..psz], e);
                let _ = write!(s, "0x{v:X}");
                if let Some(name) = view.resolve_pointer(v) {
                    let _ = write!(s, "  {name}");
                }
                let inside = v >= base && v < base.wrapping_add(len);
                ui.label(
                    RichText::new(tx.inspector_pointer.as_str())
                        .monospace()
                        .color(theme.fg_dim),
                );
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::Label::new(RichText::new(&s).monospace().color(if inside {
                            theme.detect_pointer
                        } else {
                            theme.fg
                        }))
                        .truncate()
                        .sense(egui::Sense::click()),
                    );
                    if r.clicked() {
                        ui.ctx().copy_text(s.clone());
                        ev.copied = true;
                    }
                    if inside {
                        let follow = tx.inspector_follow.as_str();
                        let r = ui.small_button(egui_icons::icons::ICON_ARROW_FORWARD.rich_text());
                        // Имя для экранного диктора — подпись, а не символ значка.
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, follow)
                        });
                        if r.on_hover_text(follow).clicked() {
                            ev.follow = Some(v);
                        }
                    }
                });
                ui.end_row();
                s.clear();
                // RVA → VA.
                if avail >= 4 {
                    let rva = u32_at(b, e);
                    // Срез образа (одна секция) — база всего образа от хука.
                    let image_base = view.rva_base().unwrap_or(base);
                    let _ = write!(s, "0x{:X}", image_base.wrapping_add(u64::from(rva)));
                    value_row(ui, theme, tx, "RVA → VA", &s, ev);
                    s.clear();
                }
            } else {
                value_row(ui, theme, tx, tx.inspector_pointer.as_str(), &dash, ev);
            }
            // Время.
            if avail >= 4 {
                let t = format_unix(i64::from(u32_at(b, e))).unwrap_or_else(|| dash.clone());
                value_row(ui, theme, tx, "unix32", &t, ev);
                let t = values::format_dos_datetime(u32_at(b, e)).unwrap_or_else(|| dash.clone());
                value_row(ui, theme, tx, tx.inspector_dos_datetime.as_str(), &t, ev);
            }
            if avail >= 8 {
                // Явный `i64::from_le_bytes`: `u64 as i64` теряет знак
                // и большие валидные даты (unix64 стандартно подписанный)
                // становились «вне диапазона».
                let t = format_unix(i64_at(b, e)).unwrap_or_else(|| dash.clone());
                value_row(ui, theme, tx, "unix64", &t, ev);
                let t = format_filetime(u64_at(b, e)).unwrap_or_else(|| dash.clone());
                value_row(ui, theme, tx, "FILETIME", &t, ev);
            }
            // GUID.
            if avail >= 16 {
                let mut g = [0u8; 16];
                g.copy_from_slice(&b[..16]);
                let t = format_guid(&g);
                value_row(ui, theme, tx, "GUID", &t, ev);
            }
            // LEB128.
            if avail >= 1 {
                match uleb128(&b[..avail]) {
                    Some((v, n)) => {
                        s.push_str(&fill(
                            &tx.inspector_leb,
                            &[("v", &v.to_string()), ("n", &n.to_string())],
                        ));
                    }
                    None => s.push('—'),
                }
                value_row(ui, theme, tx, "ULEB128", &s, ev);
                s.clear();
                match sleb128(&b[..avail]) {
                    Some((v, n)) => {
                        s.push_str(&fill(
                            &tx.inspector_leb,
                            &[("v", &v.to_string()), ("n", &n.to_string())],
                        ));
                    }
                    None => s.push('—'),
                }
                value_row(ui, theme, tx, "SLEB128", &s, ev);
                s.clear();
            }
        });

    // Сводка по выделению.
    if let Some((lo, hi)) = state.sel {
        let hi = hi.min(len);
        if hi > lo {
            ui.separator();
            let sm = summary(state, source, lo, hi);
            ui.label(
                RichText::new(fill(
                    &tx.inspector_selection,
                    &[
                        ("lo", &format!("{:X}", base.wrapping_add(lo))),
                        ("hi", &format!("{:X}", base.wrapping_add(hi))),
                        ("n", &(hi - lo).to_string()),
                    ],
                ))
                .monospace()
                .color(theme.fg),
            );
            egui::Grid::new(id.with("sel_grid"))
                .num_columns(2)
                .spacing([12.0, 2.0])
                .show(ui, |ui| {
                    let ev = &mut events;
                    let t = format!("{}  0x{:X}", sm.sum, sm.sum);
                    value_row(ui, theme, tx, tx.inspector_sum.as_str(), &t, ev);
                    let t = sm.crc.map_or(dash.clone(), |c| format!("0x{c:08X}"));
                    value_row(ui, theme, tx, "CRC-32", &t, ev);
                    let t = sm.entropy.map_or(dash.clone(), |e| {
                        fill(&tx.inspector_entropy_value, &[("v", &format!("{e:.3}"))])
                    });
                    value_row(ui, theme, tx, tx.inspector_entropy.as_str(), &t, ev);
                });
            if hi - lo > SUMMARY_CAP {
                ui.label(RichText::new(tx.inspector_summary_cap.as_str()).color(theme.fg_dim));
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(format_unix(0).unwrap(), "1970-01-01 00:00:00");
        assert_eq!(format_unix(1_700_000_000).unwrap(), "2023-11-14 22:13:20");
        assert_eq!(format_unix(-86_400).unwrap(), "1969-12-31 00:00:00");
        assert!(format_unix(i64::MAX / 4).is_none());
        // FILETIME для 1970-01-01.
        assert_eq!(
            format_filetime(116_444_736_000_000_000).unwrap(),
            "1970-01-01 00:00:00"
        );
        assert!(format_filetime(0).is_some(), "1601-01-01");
        assert_eq!(format_filetime(0).unwrap(), "1601-01-01 00:00:00");
    }

    #[test]
    fn guid_leb_crc() {
        let g: [u8; 16] = [
            0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD,
            0xEE, 0xFF,
        ];
        assert_eq!(format_guid(&g), "{00112233-4455-6677-8899-AABBCCDDEEFF}");
        assert_eq!(uleb128(&[0xE5, 0x8E, 0x26]), Some((624_485, 3)));
        assert_eq!(uleb128(&[0x80]), None);
        assert_eq!(sleb128(&[0xC0, 0xBB, 0x78]), Some((-123_456, 3)));
        assert_eq!(sleb128(&[0x7F]), Some((-1, 1)));
        assert_eq!(sleb128(&[0x3F]), Some((63, 1)));
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn float_format_is_compact() {
        assert_eq!(format_float(0.0), "0");
        assert_eq!(format_float(1.5), "1.5");
        assert_eq!(format_float(-2.25), "-2.25");
        assert!(format_float(1e-300).len() < 16, "{}", format_float(1e-300));
        assert!(format_float(1e300).len() < 16);
        assert_eq!(format_float(f64::NAN), "NaN");
        assert_eq!(format_float(f64::INFINITY), "inf");
    }

    #[test]
    fn summary_is_cached_until_inputs_change() {
        let src: Vec<u8> = (0..64).collect();
        let mut st = HexState::new();
        let a = summary(&mut st, &src, 0, 16);
        let cached = st.summary.clone().expect("кэш заполнен");
        assert_eq!(a, cached);
        // Тот же диапазон — та же запись (ключ не изменился).
        let b = summary(&mut st, &src, 0, 16);
        assert_eq!(b.key, a.key);
        assert_eq!(b.crc, a.crc);
        // Другой диапазон — пересчёт.
        let c = summary(&mut st, &src, 0, 8);
        assert_ne!(c.key, a.key);
        assert_ne!(c.crc, a.crc);
        // Правка меняет версию патчей → пересчёт с новым ключом.
        assert!(st.write_byte(&src, 0, 0xFF, 0.0));
        let d = summary(&mut st, &src, 0, 8);
        assert_ne!(d.key, c.key);
        assert_ne!(d.sum, c.sum);
        // Сводка больших выделений не считается.
        let big = summary(&mut st, &src, 0, SUMMARY_CAP + 1);
        assert!(big.crc.is_none() && big.entropy.is_none());
    }

    #[test]
    fn endian_helpers() {
        let b = [0x78, 0x56, 0x34, 0x12, 0, 0, 0, 0];
        assert_eq!(u32_at(&b, Endian::Little), 0x1234_5678);
        assert_eq!(u32_at(&b, Endian::Big), 0x7856_3412);
        assert_eq!(u16_at(&b, Endian::Big), 0x7856);
        assert_eq!(u64_at(&b, Endian::Little), 0x1234_5678);
        let f = 1.5f32.to_le_bytes();
        assert_eq!(f32_at(&f, Endian::Little), 1.5);
        let d = 2.5f64.to_be_bytes();
        assert_eq!(f64_at(&d, Endian::Big), 2.5);
    }
}
