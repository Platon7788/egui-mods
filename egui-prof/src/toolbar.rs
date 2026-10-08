//! Полоса инструментов: пауза записи, очистка, «● Живой» (следование /
//! заморозка вида), «вся история»,
//! поиск (маска пересчитывается в том же кадре, что и ввод), набор
//! кадров, меню потоков, сохранение/экспорт, сводка.

use std::fmt::Write as _;

use egui::{Id, Layout, RichText, Sense, TextEdit, Ui, vec2};
use prof_core::Capture;

use crate::config::ProfConfig;
use crate::events::{LiveView, ProfEvents};
use crate::fmt::write_duration;
use crate::recording;
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::timeline::{label_text, write_count};

/// Пресеты длины окна, нс: 1 мс, 16 мс, 100 мс, 1 с, 10 с.
const WINDOW_PRESETS: [u64; 5] = [
    1_000_000,
    16_000_000,
    100_000_000,
    1_000_000_000,
    10_000_000_000,
];

/// Камера окна: «−», «+», «вписать выделенную зону», длина окна (клик —
/// пресеты).
fn camera_controls(
    ui: &mut Ui,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    // История окон: назад / вперёд (Alt+←/→).
    for (back, glyph, hint) in [
        (true, "\u{25C0}", &theme.strings.nav_back),
        (false, "\u{25B6}", &theme.strings.nav_forward),
    ] {
        if ui
            .add_enabled(st.can_navigate(back), egui::Button::new(glyph))
            .on_hover_text(hint.as_ref())
            .clicked()
            && st.navigate(back)
        {
            ev.window_changed = Some(st.window_target());
        }
    }
    if ui
        .button("\u{2212}")
        .on_hover_text(theme.strings.zoom_out.as_ref())
        .clicked()
    {
        st.zoom_out();
        ev.window_changed = Some(st.window_target());
    }
    if ui
        .button("+")
        .on_hover_text(theme.strings.zoom_in.as_ref())
        .clicked()
    {
        st.zoom_in();
        ev.window_changed = Some(st.window_target());
    }
    let zone = st
        .selected_zone
        .and_then(|z| cap.find(z))
        .map(|(_, z)| (z.start_ns, z.end_or(cap.end_ns())));
    if ui
        .add_enabled(
            zone.is_some(),
            egui::Button::new(theme.strings.fit_selection.as_ref()),
        )
        .clicked()
        && let Some((a, b)) = zone
    {
        st.fit(a, b, 0.05, cfg);
        ev.window_changed = Some(st.window_target());
    }
    // «К выделению» — только при выделении (панель и так тесная).
    if st.selection.is_some()
        && ui
            .button(theme.strings.fit_range.as_ref())
            .on_hover_text(theme.strings.fit_range_hint.as_ref())
            .clicked()
        && st.fit_selection()
    {
        ev.window_changed = Some(st.window_target());
    }
    // Длина окна — куда идёт камера (не промежуточная длина анимации).
    let mut label = String::new();
    let _ = write!(label, "{} ", theme.strings.window_len);
    write_duration(&mut label, st.cam.goal().1.max(1.0) as u64);
    ui.menu_button(label, |ui| {
        for ns in WINDOW_PRESETS {
            let mut s = String::new();
            write_duration(&mut s, ns);
            if ui.button(s).clicked() {
                st.set_window_len(ns as f64);
                ev.window_changed = Some(st.window_target());
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(theme.strings.window_len_hint.as_ref());
}

/// Обход совпадений поиска: Enter / Shift+Enter и F3 / Shift+F3 в поле,
/// кнопки «▲» / «▼», счётчик «k/N» (считается в фоне).
fn search_controls(
    ui: &mut Ui,
    field: &egui::Response,
    cap: &Capture,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let (enter, f3, shift) = ui.input(|i| {
        let enter = crate::timeline::key_press(i, egui::Key::Enter);
        let f3 = crate::timeline::key_press(i, egui::Key::F3);
        (
            enter.is_some(),
            f3.is_some(),
            enter.or(f3).is_some_and(|m| m.shift) || i.modifiers.shift,
        )
    });
    let mut step = None;
    if field.lost_focus() && enter {
        // Enter снимает фокус с однострочного поля — вернуть, чтобы
        // следующий Enter шёл дальше.
        field.request_focus();
        step = Some(!shift);
    } else if field.has_focus() && f3 {
        step = Some(!shift);
    }
    if !st.search_lower.is_empty() {
        for (forward, glyph, hint) in [
            (false, "\u{25B2}", &theme.strings.search_prev),
            (true, "\u{25BC}", &theme.strings.search_next),
        ] {
            if ui
                .small_button(glyph)
                .on_hover_text(hint.as_ref())
                .clicked()
            {
                step = Some(forward);
            }
        }
    }
    if let Some(forward) = step
        && !st.search_mask_pending()
        && crate::search_nav::step(cap, st, ev, forward).is_some()
    {
        ev.window_changed = Some(st.window_target());
    }
    crate::search_nav::sync_counter(ui.ctx(), cap, st);
    if st.search_pending() {
        ui.label(RichText::new(theme.strings.computing.as_ref()).color(theme.text_weak));
    }
    if let Some(error) = st.search_error() {
        ui.label(
            RichText::new(format!("{}: {error}", theme.strings.job_failed)).color(theme.msg_error),
        );
    }
    if st.search_mask_pending() || st.search_error().is_some() {
        let mut preview: String = st.applied_search().chars().take(512).collect();
        if preview.len() < st.applied_search().len() {
            preview.push('…');
        }
        ui.label(
            RichText::new(format!("{}: {preview:?}", theme.strings.search_applied))
                .color(theme.text_weak),
        );
    }
    if let Some((k, total)) = st.search_counter() {
        let text = if total == 0 {
            theme.strings.search_none.to_string()
        } else {
            match k {
                Some(k) => format!("{k}/{total}"),
                None => format!("\u{2013}/{total}"),
            }
        };
        ui.label(RichText::new(text).color(theme.text_weak));
    }
}

/// Меню флажков-закладок времени: подпись (правится), момент, переход,
/// удаление.
fn flags_menu(
    ui: &mut Ui,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    // Меню — только когда флажки есть (ставятся клавишей M и меню
    // линейки).
    let n = st.flags.len();
    if n == 0 {
        return;
    }
    let clock = crate::timeline::RulerClock::of(cap, cfg, st);
    ui.menu_button(format!("{} ({n})", theme.strings.flags), |ui| {
        let (mut go, mut remove) = (None, None);
        for i in 0..n {
            ui.horizontal(|ui| {
                let mut label = st.flags[i].label.clone();
                if ui
                    .add(TextEdit::singleline(&mut label).desired_width(90.0))
                    .changed()
                {
                    st.rename_flag(i, label);
                }
                let mut s = String::new();
                clock.write(&mut s, st.flags[i].time_ns as f64, 1_000.0, true);
                ui.label(RichText::new(s).color(theme.text_weak));
                if ui.button(theme.strings.flag_go.as_ref()).clicked() {
                    go = Some(i);
                }
                if ui.button(theme.strings.flag_remove.as_ref()).clicked() {
                    remove = Some(i);
                }
            });
        }
        ui.separator();
        if ui.button(theme.strings.flags_clear.as_ref()).clicked() {
            st.set_flags(Vec::new());
            ui.close();
        }
        if let Some(i) = go {
            st.go_to_flag(i);
            ev.window_changed = Some(st.window_target());
            ui.close();
        }
        if let Some(i) = remove {
            st.remove_flag(i);
        }
    });
}

/// Меню «Потоки»: фильтр по имени, показать все, свернуть / развернуть
/// все; по дорожке — видимость, закрепление, порядок ▲ ▼.
fn threads_menu(ui: &mut Ui, cap: &Capture, theme: &ProfTheme, st: &mut ProfState) {
    ui.add(
        TextEdit::singleline(&mut st.lanes_filter)
            .hint_text(theme.strings.lanes_filter.to_string())
            .desired_width(200.0),
    );
    ui.horizontal(|ui| {
        if ui.button(theme.strings.show_all.as_ref()).clicked() {
            for p in &mut st.lanes {
                p.hidden = false;
            }
        }
        if ui.button(theme.strings.collapse_all.as_ref()).clicked() {
            st.set_all_lanes_collapsed(true);
        }
        if ui.button(theme.strings.expand_all.as_ref()).clicked() {
            st.set_all_lanes_collapsed(false);
        }
    });
    ui.separator();
    let filter = st.lanes_filter.trim().to_lowercase();
    // Порядок — как на таймлайне (закреплённые сверху), скрытые — в конце.
    let mut rows: Vec<u32> = st.lane_order().to_vec();
    for p in &st.lanes {
        if p.hidden && cap.lane(p.thread_id).is_some() {
            rows.push(p.thread_id);
        }
    }
    let mut action: Option<(u32, bool)> = None;
    egui::ScrollArea::vertical()
        .max_height(360.0)
        .show(ui, |ui| {
            for tid in rows {
                let (Some(lane), Some(p)) = (cap.lane(tid), st.lane(tid)) else {
                    continue;
                };
                if !filter.is_empty() && !lane.name().to_lowercase().contains(&filter) {
                    continue;
                }
                ui.horizontal(|ui| {
                    let mut visible = !p.hidden;
                    if ui.checkbox(&mut visible, lane.name()).changed() {
                        st.set_lane_hidden(tid, !visible);
                    }
                    let mut pinned = p.pinned;
                    if ui.toggle_value(&mut pinned, "📌").changed() {
                        st.set_lane_pinned(tid, pinned);
                    }
                    if !p.hidden {
                        if ui
                            .small_button("\u{25B2}")
                            .on_hover_text(theme.strings.lane_up.as_ref())
                            .clicked()
                        {
                            action = Some((tid, true));
                        }
                        if ui
                            .small_button("\u{25BC}")
                            .on_hover_text(theme.strings.lane_down.as_ref())
                            .clicked()
                        {
                            action = Some((tid, false));
                        }
                    }
                });
            }
        });
    if let Some((tid, up)) = action {
        st.move_lane(tid, up);
    }
}

pub(crate) fn show(
    ui: &mut Ui,
    id: Id,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    ui.horizontal(|ui| {
        let pause = if st.paused {
            &theme.strings.resume
        } else {
            &theme.strings.pause
        };
        if ui.selectable_label(st.paused, pause.as_ref()).clicked() {
            st.paused = !st.paused;
            ev.pause_requested = Some(st.paused);
        }
        if ui.button(theme.strings.clear.as_ref()).clicked() {
            ev.clear_requested = true;
            st.pick_zone(None, None, ev);
            // Очистка не уменьшает `generation` (он растёт при любом
            // изменении): кэши и анализ прежней истории сбросить явно —
            // в начале следующего кадра, когда очистка уже применена.
            st.clear_pending = true;
        }
        if cfg.live {
            // «● Живой»: горит, пока окно следует за хвостом (или удержано
            // наведением); нажатие — заморозить вид (запись идёт) или
            // вернуться к живому.
            let on = st.live_view() != LiveView::Detached;
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
            ui.painter().circle_filled(
                dot.center(),
                4.0,
                if on {
                    theme.live_badge
                } else {
                    theme.text_weak
                },
            );
            let hint = if on {
                &theme.strings.freeze_view
            } else {
                &theme.strings.go_live_hint
            };
            if ui
                .selectable_label(on, theme.strings.follow.as_ref())
                .on_hover_text(hint.as_ref())
                .clicked()
            {
                if on {
                    st.detach();
                } else {
                    st.go_live();
                }
            }
        }
        navigation(ui, id, cap, cfg, theme, st, ev, false);
        ui.separator();
        if ui.button(theme.strings.save.as_ref()).clicked() {
            ev.save_requested = true;
        }
        if ui.button(theme.strings.export.as_ref()).clicked() {
            ev.export_requested = true;
        }
        if ui
            .selectable_label(st.help_open, "?")
            .on_hover_text(theme.strings.help.as_ref())
            .clicked()
        {
            st.help_open = !st.help_open;
        }
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            // Набор строк — по адресу одной из них: смена языка (другой
            // набор) пересобирает сводку.
            let key = Some((
                cap.generation(),
                cap.lanes().len(),
                theme.strings.zones.as_ptr() as usize,
                cap.integrity(),
            ));
            if st.info_key != key {
                st.info_key = key;
                st.info.clear();
                write_count(&mut st.info, cap.zone_count());
                let _ = write!(
                    st.info,
                    " {} · {} {}",
                    theme.strings.zones,
                    cap.lanes().len(),
                    theme.strings.threads_count
                );
                let dropped = cap.integrity().dropped_events;
                if dropped > 0 {
                    let _ = write!(st.info, " · {} {dropped}", theme.strings.dropped);
                }
                let text_losses = cap.integrity().text_storage_losses;
                if text_losses > 0 {
                    let _ = write!(
                        st.info,
                        " · {} {text_losses}",
                        theme.strings.text_storage_losses
                    );
                }
                let (restricted, filtered) = recording::summary(cap);
                st.info_restricted = restricted > 0 || filtered > 0;
                if restricted > 0 {
                    let _ = write!(st.info, " · {restricted} {}", theme.strings.restricted);
                }
                if filtered > 0 {
                    let _ = write!(st.info, " · {} ", theme.strings.filtered);
                    write_count(
                        &mut st.info,
                        usize::try_from(filtered).unwrap_or(usize::MAX),
                    );
                }
            }
            let info = ui.label(RichText::new(st.info.as_str()).color(theme.text_weak));
            if st.detached {
                ui.label(RichText::new(theme.strings.panel_hidden.as_ref()).color(theme.msg_warn));
            }
            if st.info_restricted || cap.integrity().text_storage_losses > 0 {
                info.on_hover_ui(|ui| {
                    if st.info_restricted {
                        recording::summary_tooltip(ui, theme, cap);
                    }
                    if cap.integrity().text_storage_losses > 0 {
                        ui.label(
                            RichText::new(theme.strings.text_storage_losses_hint.as_ref())
                                .color(theme.msg_warn),
                        );
                    }
                });
            }
            if let Some(loc) = st.selected_location.and_then(|l| cap.location(l)) {
                ui.label(
                    RichText::new(label_text(&loc.name, &loc.function))
                        .color(theme.location_outline),
                );
            }
        });
    });
}

/// Общие инструменты навигации без управления источником.
#[allow(clippy::too_many_arguments)]
pub(crate) fn navigation(
    ui: &mut Ui,
    id: Id,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
    focus_search: bool,
) {
    if ui.button(theme.strings.fit.as_ref()).clicked() && !cap.is_empty() {
        st.fit(cap.start_ns(), cap.end_ns(), 0.0, cfg);
        ev.window_changed = Some(st.window_target());
    }
    camera_controls(ui, cap, cfg, theme, st, ev);
    ui.separator();
    // Ctrl+F над панелью — фокус в поиск (строка выделяется целиком).
    let search_id = id.with("search");
    let over_panel = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| ui.clip_rect().contains(p));
    let ctrl_f = focus_search
        || (over_panel && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)));
    let r = ui.add(
        TextEdit::singleline(&mut st.search)
            .id(search_id)
            .hint_text(theme.strings.search_hint.to_string())
            .desired_width(170.0),
    );
    if ctrl_f {
        r.request_focus();
        if let Some(mut te) = egui::TextEdit::load_state(ui.ctx(), search_id) {
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(st.search.chars().count()),
            );
            te.cursor.set_char_range(Some(all));
            te.store(ui.ctx(), search_id);
        }
    }
    st.search_rect = r.rect;
    if r.changed() {
        // Маска — сразу, до таймлайна этого кадра (и на паузе тоже).
        st.search_dirty = true;
        st.update_mask();
        st.prepare_search_mask(ui.ctx(), cap);
        ui.ctx().request_repaint();
    }
    search_controls(ui, &r, cap, theme, st, ev);
    if cap.frame_sets().len() > 1 {
        let current = st
            .frames_of(cap)
            .and_then(|f| cap.location(f.location()))
            .map_or("—", |l| l.name.as_ref());
        egui::ComboBox::from_id_salt(id.with("frame-set"))
            .selected_text(format!("{}: {current}", theme.strings.frame_set))
            .show_ui(ui, |ui| {
                for fs in cap.frame_sets() {
                    let name = cap.location(fs.location()).map_or("?", |l| l.name.as_ref());
                    if ui
                        .selectable_label(st.frame_set == Some(fs.location()), name)
                        .clicked()
                    {
                        st.frame_set = Some(fs.location());
                        st.frames.invalidate();
                    }
                }
            });
    }
    ui.menu_button(theme.strings.threads.as_ref(), |ui| {
        threads_menu(ui, cap, theme, st)
    });
    flags_menu(ui, cap, cfg, theme, st, ev);
}
