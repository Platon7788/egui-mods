//! Ограничения записи (SPEC §4.6) в панели: колсайты, которые
//! производитель выключил или проредил, и зоны, выброшенные фильтром
//! `min_zone_ns`. Данные этих колсайтов неполные **намеренно** — панель
//! говорит об этом там, где на них смотрят: сводка полосы инструментов,
//! строка таблицы статистики, подсказка зоны.

use std::fmt::Write as _;

use egui::{RichText, Ui};
use prof_core::control::StateReason;
use prof_core::{CallsiteState, Capture, LocationId};

use crate::fmt::{write_duration, write_duration_f};
use crate::theme::ProfTheme;
use crate::timeline::write_count;

/// Колсайт пишется не целиком.
#[inline]
pub(crate) fn is_restricted(cap: &Capture, id: LocationId) -> bool {
    cap.callsite_state(id) != CallsiteState::On
}

/// Короткая пометка состояния: «выкл» / «выборка 1/8». Для «вкл» — ничего.
pub(crate) fn write_state(out: &mut String, theme: &ProfTheme, state: CallsiteState) {
    match state {
        CallsiteState::On => {}
        CallsiteState::Off => out.push_str(&theme.strings.state_off),
        CallsiteState::Sampled(n) => {
            let _ = write!(out, "{} 1/{n}", theme.strings.state_sampled);
        }
    }
}

fn reason_text(theme: &ProfTheme, reason: StateReason) -> &str {
    match reason {
        StateReason::Api => &theme.strings.reason_api,
        StateReason::Rule => &theme.strings.reason_rule,
        StateReason::AutoMute => &theme.strings.reason_auto,
        StateReason::Snapshot => &theme.strings.reason_snapshot,
    }
}

/// Подробности ограничения колсайта одной строкой: состояние, причина,
/// частота и средняя при авто-приглушении. `false` — колсайт пишется
/// целиком.
pub(crate) fn write_control(
    out: &mut String,
    theme: &ProfTheme,
    cap: &Capture,
    id: LocationId,
) -> bool {
    let Some(c) = cap.callsite_control(id) else {
        return false;
    };
    write_state(out, theme, c.state);
    let _ = write!(out, " · {}", reason_text(theme, c.reason));
    if let Some(rate) = c.rate {
        out.push_str(" · ");
        write_count(out, rate.max(0.0).round() as usize);
        let _ = write!(out, " {}", theme.strings.calls_per_s);
    }
    if let Some(mean) = c.mean_ns {
        let _ = write!(out, " · {} ", theme.strings.mean);
        write_duration_f(out, mean);
    }
    true
}

/// Выброшенные фильтром зоны колсайта одной строкой. `false` — нет.
pub(crate) fn write_filtered(
    out: &mut String,
    theme: &ProfTheme,
    cap: &Capture,
    id: LocationId,
) -> bool {
    let Some(f) = cap.filtered_zones(id).filter(|f| f.count > 0) else {
        return false;
    };
    let _ = write!(out, "{} ", theme.strings.filtered);
    write_count(out, usize::try_from(f.count).unwrap_or(usize::MAX));
    let _ = write!(out, " · {} ", theme.strings.sum);
    write_duration(out, f.total_ns);
    let _ = write!(out, " · {} ", theme.strings.col_max);
    write_duration(out, f.max_ns);
    true
}

/// Предупреждение «данные колсайта неполные» в подсказке (зоны, строки
/// статистики): состояние и отброшенные фильтром зоны.
pub(crate) fn callsite_notes(ui: &mut Ui, theme: &ProfTheme, cap: &Capture, id: LocationId) {
    let mut s = String::new();
    if write_control(&mut s, theme, cap, id) {
        ui.label(RichText::new(s.as_str()).color(theme.restricted));
    }
    s.clear();
    if write_filtered(&mut s, theme, cap, id) {
        ui.label(RichText::new(s.as_str()).color(theme.restricted));
    }
}

/// Итог для сводки полосы инструментов: `(ограничено колсайтов,
/// отфильтровано зон)`.
pub(crate) fn summary(cap: &Capture) -> (usize, u64) {
    (
        cap.restricted_callsites().count(),
        cap.filtered_zones_total().count,
    )
}

/// Подсказка сводки: все ограниченные колсайты (по имени) и крупнейшие
/// по числу выброшенных зон.
pub(crate) fn summary_tooltip(ui: &mut Ui, theme: &ProfTheme, cap: &Capture) {
    const MAX_ROWS: usize = 12;
    let name = |id: LocationId| cap.location(id).map_or("?", |l| l.name.as_ref());
    let mut restricted: Vec<LocationId> = cap.restricted_callsites().map(|(id, _)| id).collect();
    restricted.sort_by(|a, b| name(*a).cmp(name(*b)).then(a.cmp(b)));
    let mut s = String::new();
    if !restricted.is_empty() {
        ui.label(
            RichText::new(theme.strings.restricted_title.as_ref())
                .strong()
                .color(theme.text),
        );
        for &id in restricted.iter().take(MAX_ROWS) {
            s.clear();
            let _ = write!(s, "{} — ", name(id));
            write_control(&mut s, theme, cap, id);
            ui.label(RichText::new(s.as_str()).color(theme.restricted));
        }
        more(ui, theme, restricted.len(), MAX_ROWS);
    }
    let total = cap.filtered_zones_total();
    if total.count > 0 {
        s.clear();
        s.push_str(&theme.strings.filtered_title);
        if let Some(min) = cap
            .recording_settings()
            .map(|r| r.min_zone_ns)
            .filter(|&m| m > 0)
        {
            s.push_str(" (< ");
            write_duration(&mut s, min);
            s.push(')');
        }
        ui.label(RichText::new(s.as_str()).strong().color(theme.text));
        let mut per: Vec<_> = cap.filtered_zones_all().collect();
        per.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.0.cmp(&b.0)));
        for &(id, _) in per.iter().take(MAX_ROWS) {
            s.clear();
            let _ = write!(s, "{} — ", name(id));
            write_filtered(&mut s, theme, cap, id);
            ui.label(RichText::new(s.as_str()).color(theme.restricted));
        }
        more(ui, theme, per.len(), MAX_ROWS);
    }
    ui.label(RichText::new(theme.strings.restricted_note.as_ref()).color(theme.text_weak));
}

fn more(ui: &mut Ui, theme: &ProfTheme, len: usize, shown: usize) {
    if len > shown {
        ui.label(
            RichText::new(format!("{} {}", theme.strings.and_more, len - shown))
                .color(theme.text_weak),
        );
    }
}
