//! UI редактора. Gutter использует геометрию Galley, а не приблизительный шаг.

use crate::{CodeEditor, MarkerKind};
use egui::{
    Align, Align2, FontId, Frame, Galley, Id, Key, Layout, Margin, Modifiers, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, Ui, pos2, vec2,
};
use egui_mods_core::sanitize::positive_or;
use std::sync::Arc;

/// Геометрия видимой визуальной строки. Продолжение перенесённой строки
/// имеет тот же `line` и `continuation = true`.
#[derive(Clone, Debug)]
pub struct GutterRow {
    pub line: usize,
    pub continuation: bool,
    pub rect: Rect,
}

/// Результат кадра. Событие breakpoint передаётся интегратору, не меняет
/// его модель отладки и не включает отладчик самостоятельно.
pub struct EditorOutput {
    pub response: Response,
    pub text_rect: Rect,
    pub gutter_rect: Rect,
    pub visible_rows: Vec<GutterRow>,
    pub changed: bool,
    pub cursor: (usize, usize),
    pub breakpoint_clicked: Option<usize>,
    /// Число отброшенных некорректных токенов в текущей подсветке.
    pub invalid_tokens: usize,
    /// Правка отклонена пределом [`crate::EditorConfig::max_len`]: ввод этого
    /// кадра или замена поиска после прошлого `show`. Текст не изменён.
    pub edit_refused: bool,
}

#[derive(Default)]
pub(crate) struct RowMap {
    galley: Option<Arc<Galley>>,
    /// (логическая строка, символьное смещение, продолжение).
    rows: Vec<(usize, usize, bool)>,
}

impl RowMap {
    fn update(&mut self, galley: &Arc<Galley>) {
        if self.galley.as_ref().is_some_and(|g| Arc::ptr_eq(g, galley)) {
            return;
        }
        self.rows.clear();
        let (mut line, mut chars, mut continuation) = (0, 0, false);
        for row in &galley.rows {
            self.rows.push((line, chars, continuation));
            chars += row.glyphs.len() + usize::from(row.ends_with_newline);
            if row.ends_with_newline {
                line += 1;
                continuation = false;
            } else {
                continuation = true;
            }
        }
        self.galley = Some(galley.clone());
    }
}

impl CodeEditor {
    fn apply_pending_edit(&mut self, state: &mut egui::text_edit::TextEditState, time: f64) {
        let Some(before) = self.pending_edit.take() else {
            return;
        };
        let after = (self.cursor, self.text.clone());
        let mut undo = state.undoer();
        undo.add_undo(&(before.cursor, before.text));
        // add_undo сам не удаляет прежнюю redo-ветку. feed_state видит новую
        // правку и сбрасывает её, прежде чем сохранить итоговый снимок.
        undo.feed_state(time, &after);
        undo.add_undo(&after);
        // Программная правка завершает прежнюю native composition: её диапазон
        // уже не относится к текущему тексту; историю undo сохраняем.
        *state = Default::default();
        state.cursor.set_char_range(Some(self.cursor));
        self.ime_composing = false;
        state.set_undoer(undo);
    }
    /// Показать редактор. `id_salt` должен быть устойчивым и уникальным для
    /// документа в текущем UI scope. Высота ограничивается конфигурацией.
    pub fn show(&mut self, ui: &mut Ui, id_salt: impl egui::AsIdSalt) -> EditorOutput {
        let id = ui.make_persistent_id(id_salt);
        let editor_id = id.with("text");
        let pass = ui.ctx().cumulative_pass_nr();
        // Composition не переживает скрытие/перенос виджета или потерю фокуса.
        if !self
            .ime_last_pass
            .is_some_and(|(previous_id, previous_pass)| {
                previous_id == editor_id
                    && (pass == previous_pass || pass == previous_pass.saturating_add(1))
            })
            || !ui.memory(|m| m.has_focus(editor_id))
        {
            self.ime_composing = false;
        }
        self.ime_last_pass = Some((editor_id, pass));
        let scroll_id = id.with("scroll");
        let program_changed = self.pending_edit.is_some();
        let before_revision = self.revision;
        let previous_state = egui::text_edit::TextEditState::load(ui.ctx(), editor_id);
        if previous_state.is_none() {
            self.ime_composing = false;
        }
        let mut state = previous_state.unwrap_or_default();
        let reset_scroll = self.reset;
        if self.reset {
            state = Default::default();
            state.cursor.set_char_range(Some(self.cursor));
            self.reset = false;
        }
        self.apply_pending_edit(&mut state, ui.input(|i| i.time));
        state.store(ui.ctx(), editor_id);
        if self.config.search_enabled {
            self.search_shortcuts(ui, id, editor_id);
            if self.search.open {
                self.search_bar(ui, id);
            }
        }
        // Замены из панели происходят в том же кадре и до TextEdit.
        if self.pending_edit.is_some() {
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
            self.apply_pending_edit(&mut state, ui.input(|i| i.time));
            state.store(ui.ctx(), editor_id);
        }
        let navigation = self.pending_cursor.take();
        if let Some(cursor) = navigation {
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
            state.cursor.set_char_range(Some(cursor));
            state.store(ui.ctx(), editor_id);
        }
        if self.config.search_enabled && self.search.open {
            self.refresh_search();
        }
        let font = FontId::monospace(positive_or(self.config.font_size, 14.0).clamp(6.0, 96.0));
        // Внешняя рамка добавляет 12 точек margin и два border. Не выходим
        // за бюджет родителя, особенно при открытой панели поиска.
        let height =
            positive_or(self.config.max_height, 480.0).min((ui.available_height() - 14.0).max(1.0));
        let digit_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let gutter_width = if self.config.line_numbers
            || self.config.breakpoint_clicks
            || self.config.reserve_marker_gutter
            || !self.markers.is_empty()
        {
            24.0 + if self.config.line_numbers {
                digit_width * self.line_count().to_string().len() as f32
            } else {
                0.0
            }
        } else {
            0.0
        };
        let theme = self.theme.clone();
        let hint = self.config.hint_text.clone();
        // Предел длины: текст и состояние TextEdit до кадра ввода, чтобы
        // отклонить кадр целиком (курсор и выделение — как были). Снимок —
        // только в кадрах с событиями, способными удлинить текст: в простое
        // документ не копируется. Историю undo не копируем (до 100 снимков):
        // отказ влияет на неё как кадр, сдвинувший курсор.
        let (growth_events, ime_commit) = ui.input(|i| {
            let growth = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Ime(_)
                        | egui::Event::Key { pressed: true, .. }
                )
            });
            let commit = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Commit(t)) if !t.is_empty()));
            (growth, commit)
        });
        let composing_at_start = self.ime_composing;
        let frame_start = self.config.max_len.filter(|_| growth_events).map(|_| {
            (
                self.text.clone(),
                egui::text_edit::TextEditState::load(ui.ctx(), editor_id),
            )
        });
        let output = ui.scope(|ui| {
            ui.visuals_mut().selection.bg_fill = theme.selection;
            ui.visuals_mut().selection.stroke = Stroke::new(1.0,theme.syntax.plain);
            ui.visuals_mut().text_cursor.stroke = Stroke::new(1.5,theme.cursor);
            Frame::new().fill(theme.background).stroke(Stroke::new(1.0,theme.border))
                .corner_radius(theme.corner_radius).inner_margin(6).show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(),height),Layout::left_to_right(Align::TOP),|ui| {
                    let (gutter,_) = ui.allocate_exact_size(vec2(gutter_width,height),Sense::hover());
                    if gutter_width > 0.0 { ui.painter().rect_filled(gutter,0,theme.gutter_background); }
                    let wrap = self.config.word_wrap;
                    let language = self.config.language.clone();
                    let owns_focus = ui.memory(|m|m.has_focus(editor_id));
                    let uppercase = if self.ime_composing || ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::Ime(_))))
                        || (self.config.uppercase == crate::UppercaseMode::HexOnly && language != crate::Language::Hex) {
                        crate::UppercaseMode::Off
                    } else { self.config.uppercase };
                    let hex_auto_space = self.config.hex_auto_space && language == crate::Language::Hex && !self.ime_composing
                        && !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::Ime(_))));
                    // TextBuffer не знает происхождения вставки. Смешанный кадр
                    // с Paste/IME оставляем штатному пути, не преобразуя данные.
                    let (enter,tab) = ui.input(|i| {
                        if !owns_focus || self.ime_composing || i.events.iter().any(|e|matches!(e,egui::Event::Paste(_) | egui::Event::Ime(_))) { return (0,0); }
                        let count = |key|i.events.iter().filter(|e|matches!(e,egui::Event::Key { key:k,pressed:true,modifiers,.. } if *k == key && modifiers.is_none())).count();
                        (if self.config.auto_indent { count(Key::Enter) } else { 0 },if self.config.insert_spaces { count(Key::Tab) } else { 0 })
                    });
                    let mut buffer = crate::buffer::Buffer { text: &mut self.text,read_only:self.config.read_only,
                        indent_enter:enter,spaces_tab:tab,indent_spaces:self.config.insert_spaces,
                        tab_size:self.config.tab_size.clamp(1,16),indent_after:crate::lang::definition(&language).auto_indent_after(), uppercase, hex_auto_space,
                        max_len:self.config.max_len, frame_start:frame_start.as_ref().map(|(text,_)| text.as_str()), refused:false };
                    let cache = &mut self.cache;
                    let mut area = ScrollArea::both().id_salt(scroll_id).auto_shrink([false,false]).max_height(height);
                    if reset_scroll { area = area.scroll_offset(egui::Vec2::ZERO); }
                    let scroll = area.show(ui,|ui| {
                        let background = ui.painter().add(Shape::Noop);
                        let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
                            cache.layout(ui,buf.as_str(),&language,&theme.syntax,&font,if wrap { width } else { f32::INFINITY })
                        };
                        let mut edit = egui::TextEdit::multiline(&mut buffer).id(editor_id).code_editor()
                            .font(font.clone()).frame(Frame::NONE).margin(Margin::ZERO)
                            .desired_width(ui.available_width()).desired_rows(1).cursor_at_end(false)
                            .layouter(&mut layouter);
                        if let Some(hint) = hint {
                            edit = edit.hint_text(egui::RichText::new(hint).font(font.clone()));
                        }
                        let output = edit.show(ui);
                        if let Some(cursor) = navigation {
                            let rect = output.galley.pos_from_cursor(cursor.primary).translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(rect,Some(Align::Center));
                        }
                        let mut decorations = Vec::new();
                        if self.config.highlight_current_line && output.response.has_focus() {
                            if let Some(cursor) = output.cursor_range {
                                let rect = output.galley.pos_from_cursor(cursor.primary).translate(output.galley_pos.to_vec2());
                                let line = Rect::from_min_max(pos2(output.text_clip_rect.left(),rect.top()),pos2(output.text_clip_rect.right(),rect.bottom()));
                                decorations.push(Shape::rect_filled(line,0,theme.current_line));
                            }
                        }
                        (output,background,decorations,ui.painter().with_clip_rect(ui.clip_rect()))
                    });
                    (gutter,scroll,buffer.refused)
                }).inner
            }).inner
        }).inner;
        let (gutter, scroll, refused) = output;
        let (output, background, mut decorations, body_painter) = scroll.inner;
        let mut preedit_dropped = false;
        if refused {
            // Текст уже возвращён буфером; курсор и выделение TextEdit — к
            // началу кадра.
            if let Some((_, Some(mut state))) = frame_start {
                // Отклонён commit композиции: у ОС она закончена, а preedit
                // (диапазон курсора TextEdit на начало кадра) — не текст
                // документа. Убираем его, курсор — на начало композиции.
                if composing_at_start
                    && ime_commit
                    && let Some(range) = state.cursor.char_range()
                {
                    let [a, b] = range.sorted_cursors();
                    let (a, b): (usize, usize) = (a.index.into(), b.index.into());
                    let byte = |c: usize| {
                        self.text
                            .char_indices()
                            .nth(c)
                            .map_or(self.text.len(), |(i, _)| i)
                    };
                    let bytes = byte(a)..byte(b);
                    if !bytes.is_empty() {
                        self.text.replace_range(bytes, "");
                        preedit_dropped = true;
                    }
                    let undo = state.undoer();
                    state = Default::default();
                    state.set_undoer(undo);
                    let cursor = egui::text::CCursorRange::one(egui::text::CCursor::new(a));
                    state.cursor.set_char_range(Some(cursor));
                    self.cursor = cursor;
                    self.ime_composing = false;
                }
                state.store(ui.ctx(), editor_id);
            }
            ui.ctx().request_repaint();
        }
        if refused {
            // Композиция как на начало кадра (или снята выше вместе с preedit):
            // отказ не должен снимать удержание раскладки и политику ввода.
        } else if output.response.has_focus() {
            // TextEdit завершает composition также обычной selection mutation.
            // В egui 0.36.2 нет public accessor cursor_purpose: синхронизируем
            // принятые события в их порядке; незнакомые команды не угадываем.
            let normal_mutation = output.response.changed();
            let os = ui.ctx().os();
            // `Response::clicked` читает `ctx.input`: внутри `ui.input` это повторный
            // захват блокировки контекста и зависание кадра.
            let clicked = output.response.clicked();
            ui.input(|i| {
                let has_ime_event = i.events.iter().any(|e| matches!(e, egui::Event::Ime(_)));
                for event in &i.events {
                    match event {
                        egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if text != "\n" && text != "\r" => {
                            self.ime_composing = !text.is_empty()
                        }
                        egui::Event::Ime(egui::ImeEvent::Commit(text)) if text != "\n" && text != "\r" => self.ime_composing = false,
                        egui::Event::Text(text)
                            if !text.is_empty() && text != "\n" && text != "\r" =>
                        {
                            self.ime_composing = false
                        }
                        egui::Event::Paste(text) if !text.is_empty() => {
                            self.ime_composing = false
                        }
                        // Пустой Cut в смешанном IME pass не доказывает
                        // завершение composition: native purpose закрыт.
                        egui::Event::Cut if normal_mutation && !has_ime_event => {
                            self.ime_composing = false
                        }
                        egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } if normal_mutation && (
                            *key == Key::Backspace || *key == Key::Tab
                            || (*key == Key::Delete && (!modifiers.shift || os != egui::os::OperatingSystem::Windows))
                            || (*key == Key::Enter && modifiers.matches_logically(Modifiers::NONE))
                            || (modifiers.ctrl && matches!(key, Key::H | Key::K | Key::U | Key::W))
                            // Mixed IME/undo без native accessor остаётся
                            // conservative до следующей ясной mutation.
                            || (!has_ime_event && ((modifiers.matches_logically(Modifiers::COMMAND) && matches!(key, Key::Z | Key::Y))
                                || (modifiers.matches_logically(Modifiers::SHIFT | Modifiers::COMMAND) && *key == Key::Z)))
                        ) =>
                        {
                            self.ime_composing = false
                        }
                        _ => {}
                    }
                }
                // Native pointer selection выполняется после replay событий.
                if clicked
                    || (output.response.interact_pointer_pos().is_some() && i.pointer.button_pressed(egui::PointerButton::Primary))
                    || (output.response.dragged() && i.pointer.delta() != egui::Vec2::ZERO) { self.ime_composing = false; }
            });
        } else {
            self.ime_composing = false;
        }
        self.keyboard.submit(
            ui.ctx(),
            editor_id,
            self.config.english_layout_on_focus && !self.config.read_only && ui.is_enabled(),
            self.ime_composing,
        );
        let changed =
            ((output.response.changed() && !refused) || preedit_dropped) && !self.config.read_only;
        if changed {
            self.changed();
            if self.config.search_enabled && self.search.open {
                self.refresh_search();
            }
        }
        if let Some(cursor) = output.cursor_range
            && !refused
        {
            self.cursor = cursor;
        }
        self.rows.update(&output.galley);
        let clip = gutter
            .intersect(scroll.inner_rect.with_min_x(gutter.left()))
            .intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        let mut visible_rows = Vec::new();
        let mut breakpoint_clicked = None;
        let y_min = scroll.inner_rect.top() - output.galley_pos.y;
        let y_max = scroll.inner_rect.bottom() - output.galley_pos.y;
        let first = output
            .galley
            .rows
            .partition_point(|r| r.rect().bottom() < y_min);
        for (index, row) in output.galley.rows.iter().enumerate().skip(first) {
            if row.rect().top() > y_max {
                break;
            }
            let (line, _, continuation) = self.rows.rows[index];
            // Подложки совпадений только для видимых визуальных строк.
            let char_start = self.rows.rows[index].1;
            let char_end = char_start + row.glyphs.len();
            if self.config.search_enabled && self.search.open {
                let start = self
                    .search
                    .char_matches
                    .partition_point(|range| range.end <= char_start);
                for range in self.search.char_matches.iter().skip(start) {
                    if range.start >= char_end {
                        break;
                    }
                    let a = (range.start.max(char_start) - char_start).min(row.glyphs.len());
                    let b = (range.end.min(char_end) - char_start).min(row.glyphs.len());
                    let x = |column: usize| row.glyphs.get(column).map_or(row.size.x, |g| g.pos.x);
                    let rect = Rect::from_min_max(
                        output.galley_pos + row.pos.to_vec2() + vec2(x(a), 0.0),
                        output.galley_pos + row.pos.to_vec2() + vec2(x(b), row.size.y),
                    );
                    decorations.push(Shape::rect_filled(
                        rect.intersect(output.text_clip_rect),
                        0,
                        theme.search_match,
                    ));
                }
            }
            let y = output.galley_pos.y + row.pos.y;
            let rect =
                Rect::from_min_size(pos2(gutter.left(), y), vec2(gutter.width(), row.size.y));
            visible_rows.push(GutterRow {
                line,
                continuation,
                rect,
            });
            if gutter_width == 0.0 || !rect.intersects(clip) {
                continue;
            }
            if !continuation && self.config.line_numbers {
                painter.text(
                    pos2(gutter.right() - 5.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    (line + 1).to_string(),
                    font.clone(),
                    theme.gutter_text,
                );
            }
            let start = self.markers.partition_point(|m| m.line < line);
            let markers = &self.markers[start..self.markers.partition_point(|m| m.line <= line)];
            if !continuation && let Some(marker) = markers.first() {
                let color = match marker.kind {
                    MarkerKind::Error => theme.error,
                    MarkerKind::Warning => theme.warning,
                    MarkerKind::Breakpoint => theme.breakpoint,
                };
                painter.circle_filled(pos2(gutter.left() + 7.0, rect.center().y), 3.5, color);
            }
            let response = ui.interact(
                rect.intersect(clip),
                id.with(("gutter", index)),
                if self.config.breakpoint_clicks {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if response.clicked() {
                breakpoint_clicked = Some(line);
            }
            if !markers.is_empty() {
                response.on_hover_ui(|ui| {
                    for marker in markers {
                        ui.label(&marker.message);
                    }
                });
            }
        }
        body_painter.set(background, Shape::Vec(decorations));
        if navigation.is_some() || self.revision != before_revision {
            ui.ctx().request_repaint();
        }
        let changed = changed || program_changed || self.revision != before_revision;
        let mut response = output.response.response;
        if refused {
            // TextEdit отметил кадр изменённым до отказа.
            response.flags.remove(egui::response::Flags::CHANGED);
        }
        if changed {
            response.mark_changed();
        }
        EditorOutput {
            response,
            text_rect: scroll.inner_rect,
            gutter_rect: gutter,
            visible_rows,
            changed,
            cursor: self.cursor(),
            breakpoint_clicked,
            invalid_tokens: self.cache.invalid_tokens,
            edit_refused: refused || std::mem::take(&mut self.edit_refused),
        }
    }

    fn search_shortcuts(&mut self, ui: &mut Ui, id: Id, editor_id: Id) {
        // Escape может снять фокус уже в begin_pass egui. Для закрытия
        // проверяем владельца прошлого кадра, только если нового фокуса нет.
        let escape_owner = ui.memory(|m| {
            [editor_id, id.with("query"), id.with("replacement")]
                .iter()
                .any(|&id| m.has_focus(id) || (m.focused().is_none() && m.had_focus_last_frame(id)))
        });
        if self.search.open
            && escape_owner
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.search.open = false;
            ui.memory_mut(|m| m.request_focus(editor_id));
            return;
        }
        let owns_focus = ui.memory(|m| {
            [editor_id, id.with("query"), id.with("replacement")]
                .iter()
                .any(|&id| m.has_focus(id))
        });
        if !owns_focus {
            return;
        }
        if ui.memory(|m| m.has_focus(id.with("query"))) {
            if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter)) {
                self.find_next(true);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                self.find_next(false);
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.search.open = true;
            self.search.focus_input = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::H)) {
            self.search.open = true;
            self.search.show_replace = true;
            self.search.focus_input = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F3)) {
            self.find_next(true);
        } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            self.find_next(false);
        }
        if self.search.open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.search.open = false;
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
    }

    fn search_bar(&mut self, ui: &mut Ui, id: Id) {
        ui.push_id(id.with("search"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(self.labels.find);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.search.query)
                        .id(id.with("query"))
                        .desired_width(180.0),
                );
                if std::mem::take(&mut self.search.focus_input) {
                    response.request_focus();
                }
                ui.checkbox(&mut self.search.options.case_sensitive, "Aa");
                ui.checkbox(&mut self.search.options.whole_word, self.labels.word);
                if ui.button(self.labels.previous).clicked() {
                    self.find_next(true);
                    ui.memory_mut(|m| m.request_focus(id.with("query")));
                }
                if ui.button(self.labels.next).clicked() {
                    self.find_next(false);
                    ui.memory_mut(|m| m.request_focus(id.with("query")));
                }
                ui.checkbox(&mut self.search.show_replace, self.labels.replace);
                self.refresh_search();
                ui.label(format!(
                    "{}{}",
                    self.search.matches.len(),
                    if self.search.truncated { "+" } else { "" }
                ))
                .on_hover_text(self.labels.limited);
                if ui.button(self.labels.close).clicked() {
                    self.search.open = false;
                    ui.memory_mut(|m| m.request_focus(id.with("text")));
                }
            });
            if self.search.show_replace {
                ui.horizontal_wrapped(|ui| {
                    ui.label(self.labels.replace);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search.replacement)
                            .id(id.with("replacement"))
                            .desired_width(180.0),
                    );
                    if ui
                        .add_enabled(
                            !self.config.read_only,
                            egui::Button::new(self.labels.replace_next),
                        )
                        .clicked()
                    {
                        self.replace_current();
                    }
                    if ui
                        .add_enabled(
                            !self.config.read_only,
                            egui::Button::new(self.labels.replace_all),
                        )
                        .clicked()
                    {
                        self.replace_all();
                    }
                });
            }
        });
    }
}
