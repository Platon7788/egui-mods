//! UI редактора. Gutter использует геометрию Galley, а не приблизительный шаг.
//!
//! Кадр `show` разложен на шаги: подготовка состояния TextEdit, панель поиска,
//! политика ввода по событиям кадра, отрисовка текста, обработка отказа по
//! `max_len`, слежение за IME-композицией и отрисовка gutter.

use crate::{
    CodeEditor, EditorConfig, EditorTheme, MarkerKind, UppercaseMode, buffer::Buffer,
    highlight::HighlightCache,
};
use egui::{
    Align, Align2, Event, FontId, Frame, Galley, Id, ImeEvent, Key, Layout, Margin, Modifiers,
    Painter, PointerButton, Rect, Response, ScrollArea, Sense, Shape, Stroke, Ui, Vec2,
    epaint::text::PlacedRow,
    layers::ShapeIdx,
    os::OperatingSystem,
    pos2,
    text::{CCursor, CCursorRange},
    text_edit::{TextEditOutput, TextEditState},
    vec2,
};
use egui_mods_core::sanitize::positive_or;
use std::sync::Arc;

/// Геометрия видимой визуальной строки. Продолжение перенесённой строки
/// имеет тот же `line` и `continuation = true`.
#[derive(Clone, Debug)]
pub struct GutterRow {
    /// Номер логической строки от нуля.
    pub line: usize,
    /// Строка является продолжением перенесённой логической строки.
    pub continuation: bool,
    /// Прямоугольник строки в области gutter (экранные координаты).
    pub rect: Rect,
}

/// Результат кадра. Событие breakpoint передаётся интегратору, не меняет
/// его модель отладки и не включает отладчик самостоятельно.
#[derive(Debug)]
pub struct EditorOutput {
    /// Ответ виджета; `changed()` отражает и программные правки кадра.
    pub response: Response,
    /// Область прокручиваемого текста (без gutter).
    pub text_rect: Rect,
    /// Область gutter.
    pub gutter_rect: Rect,
    /// Видимые визуальные строки с номерами логических строк.
    pub visible_rows: Vec<GutterRow>,
    /// Документ изменился в этом кадре: ввод пользователя, [`CodeEditor::edit`],
    /// замена поиска или [`CodeEditor::set_text`] с прошлого `show`.
    pub changed: bool,
    /// Курсор: строка и колонка в Unicode scalar, от нуля.
    pub cursor: (usize, usize),
    /// Номер строки, по gutter которой кликнули (только при
    /// [`EditorConfig::breakpoint_clicks`]).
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

/// Идентификаторы виджетов одного редактора.
struct Ids {
    root: Id,
    text: Id,
    scroll: Id,
}

impl Ids {
    fn new(ui: &Ui, id_salt: impl egui::AsIdSalt) -> Self {
        let root = ui.make_persistent_id(id_salt);
        Self {
            root,
            text: root.with("text"),
            scroll: root.with("scroll"),
        }
    }
    fn query(&self) -> Id {
        self.root.with("query")
    }
    fn replacement(&self) -> Id {
        self.root.with("replacement")
    }
}

/// События кадра, от которых зависит политика ввода и снимок для `max_len`.
#[derive(Debug, Default, PartialEq, Eq)]
struct FrameEvents {
    /// Событие способно удлинить текст: Text, Paste, IME, Enter или Tab.
    /// Навигация, Backspace/Delete и undo/redo текст не удлиняют (undo/redo
    /// предел не ограничивает).
    grows: bool,
    deletes: bool,
    /// Paste или IME: данные не преобразуются и не форматируются.
    paste_or_ime: bool,
    /// IME commit непустого текста.
    ime_commit: bool,
    /// Нажатие кнопки мыши: фокус может перейти к редактору в этом же кадре.
    pointer_press: bool,
    /// Enter, который TextEdit превратит в вставку "\n" (как
    /// `matches_logically(NONE)`: Shift и Alt игнорируются).
    enter: usize,
    /// Tab без модификаторов.
    tab: usize,
}

impl FrameEvents {
    fn scan(events: &[Event]) -> Self {
        let mut scan = Self::default();
        for event in events {
            match event {
                Event::Text(_) => scan.grows = true,
                Event::Cut
                | Event::Key {
                    key: Key::Backspace | Key::Delete,
                    pressed: true,
                    ..
                } => scan.deletes = true,
                Event::Paste(_) => {
                    scan.grows = true;
                    scan.paste_or_ime = true;
                }
                Event::Ime(ime) => {
                    scan.grows = true;
                    scan.paste_or_ime = true;
                    scan.ime_commit |= matches!(ime, ImeEvent::Commit(t) if !t.is_empty());
                }
                Event::PointerButton { pressed: true, .. } => scan.pointer_press = true,
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    scan.grows = true;
                    scan.enter += usize::from(modifiers.matches_logically(Modifiers::NONE));
                }
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    scan.grows = true;
                    scan.tab += usize::from(modifiers.is_none());
                }
                _ => {}
            }
        }
        scan
    }

    /// Нужен ли снимок текста для отказа по `max_len`: только когда события
    /// способны удлинить текст и редактор получает ввод (в фокусе или
    /// кликом в этом кадре). Нажатия в чужих виджетах документ не копируют.
    fn needs_snapshot(&self, focused: bool) -> bool {
        self.grows && (focused || self.pointer_press)
    }
}

/// Политика преобразования ввода кадра, передаётся в [`Buffer`].
struct InputPolicy {
    enter: usize,
    tab: usize,
    uppercase: UppercaseMode,
    hex_auto_space: bool,
}

/// Размеры кадра, не зависящие от текста.
struct Metrics {
    font: FontId,
    height: f32,
    gutter_width: f32,
}

/// Текст и состояние TextEdit до кадра ввода, чтобы отклонить кадр целиком
/// (курсор и выделение — как были). Историю undo не копируем (до 100
/// снимков): отказ влияет на неё как кадр, сдвинувший курсор.
struct FrameStart {
    text: String,
    state: Option<TextEditState>,
}

/// Результат работы TextEdit внутри прокрутки.
struct TextPass {
    output: TextEditOutput,
    background: ShapeIdx,
    decorations: Vec<Shape>,
    body_painter: Painter,
}

/// Отрисованное тело редактора.
struct Painted {
    gutter: Rect,
    text_rect: Rect,
    pass: TextPass,
    /// Кадр отклонён пределом длины; текст уже возвращён буфером.
    refused: bool,
}

/// Всё, что нужно телу кадра. Поля `CodeEditor` передаются раздельно:
/// текст и кеш изменяются, конфигурация и тема только читаются.
struct Body<'a> {
    text: &'a mut String,
    cache: &'a mut HighlightCache,
    config: &'a EditorConfig,
    theme: &'a EditorTheme,
    ids: &'a Ids,
    metrics: &'a Metrics,
    policy: InputPolicy,
    frame_start: Option<&'a str>,
    admission: Option<&'a dyn crate::EditAdmission>,
    replacing: bool,
    navigation: Option<CCursorRange>,
    reset_scroll: bool,
}

impl CodeEditor {
    /// Показать редактор. `id_salt` должен быть устойчивым и уникальным для
    /// документа в текущем UI scope. Высота — [`EditorConfig::height`]
    /// (фиксированная, не больше доступной).
    pub fn show(&mut self, ui: &mut Ui, id_salt: impl egui::AsIdSalt) -> EditorOutput {
        let ids = Ids::new(ui, id_salt);
        let before_revision = self.revision;
        let program_changed = self.pending_edit.is_some();
        self.end_stale_composition(ui, ids.text);
        let reset_scroll = self.restore_text_state(ui, ids.text);
        if self.config.search_enabled {
            self.search_shortcuts(ui, &ids);
            if self.search.open {
                self.search_bar(ui, &ids);
            }
        }
        // Замены из панели происходят в том же кадре и до TextEdit.
        self.flush_pending_edit(ui, ids.text);
        let navigation = self.apply_navigation(ui, ids.text);
        if self.config.search_enabled && self.search.open {
            self.refresh_search();
        }
        let metrics = self.metrics(ui);
        let events = ui.input(|i| FrameEvents::scan(&i.events));
        let focused = ui.memory(|m| m.has_focus(ids.text));
        let frame_start = self.begin_limited_frame(ui, ids.text, &events, focused);
        let composing_at_start = self.ime_composing;
        let policy = self.input_policy(&events, focused);
        let Painted {
            gutter,
            text_rect,
            pass,
            refused,
        } = paint_body(
            ui,
            Body {
                text: &mut self.text,
                cache: &mut self.cache,
                config: &self.config,
                theme: &self.theme,
                ids: &ids,
                metrics: &metrics,
                policy,
                frame_start: frame_start.as_ref().map(|start| start.text.as_str()),
                admission: self.admission.as_deref(),
                replacing: events.grows,
                navigation,
                reset_scroll,
            },
        );
        let TextPass {
            output,
            background,
            mut decorations,
            body_painter,
        } = pass;
        let mut preedit_dropped = false;
        if refused {
            preedit_dropped = self.restore_refused_frame(
                ui,
                ids.text,
                frame_start,
                composing_at_start && events.ime_commit,
            );
            ui.ctx().request_repaint();
        } else if output.response.has_focus() {
            self.track_composition(ui, &output.response.response);
        } else {
            self.ime_composing = false;
        }
        // При отказе композиция остаётся как на начало кадра (или снята
        // выше вместе с preedit): отказ не должен снимать удержание
        // раскладки и политику ввода.
        self.keyboard.submit(
            ui.ctx(),
            ids.text,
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
        let (visible_rows, breakpoint_clicked) = self.paint_gutter(
            ui,
            &ids,
            &metrics,
            gutter,
            text_rect,
            &output,
            &mut decorations,
        );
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
            text_rect,
            gutter_rect: gutter,
            visible_rows,
            changed,
            cursor: self.cursor(),
            breakpoint_clicked,
            invalid_tokens: self.cache.invalid_tokens,
            edit_refused: refused || std::mem::take(&mut self.edit_refused),
        }
    }

    /// Composition не переживает скрытие/перенос виджета или потерю фокуса.
    fn end_stale_composition(&mut self, ui: &Ui, editor_id: Id) {
        let pass = ui.ctx().cumulative_pass_nr();
        let continuous = self
            .ime_last_pass
            .is_some_and(|(previous_id, previous_pass)| {
                previous_id == editor_id
                    && (pass == previous_pass || pass == previous_pass.saturating_add(1))
            });
        if !continuous || !ui.memory(|m| m.has_focus(editor_id)) {
            self.ime_composing = false;
        }
        self.ime_last_pass = Some((editor_id, pass));
    }

    /// Загрузить состояние TextEdit, применить сброс документа и ожидающую
    /// программную правку. Возвращает, нужно ли сбросить прокрутку.
    fn restore_text_state(&mut self, ui: &Ui, editor_id: Id) -> bool {
        let previous = TextEditState::load(ui.ctx(), editor_id);
        if previous.is_none() {
            self.ime_composing = false;
        }
        let mut state = previous.unwrap_or_default();
        let reset_scroll = self.reset;
        if self.reset {
            state = Default::default();
            state.cursor.set_char_range(Some(self.cursor));
            self.reset = false;
        }
        self.apply_pending_edit(&mut state, ui.input(|i| i.time));
        state.store(ui.ctx(), editor_id);
        reset_scroll
    }

    fn flush_pending_edit(&mut self, ui: &Ui, editor_id: Id) {
        if self.pending_edit.is_none() {
            return;
        }
        let mut state = TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
        self.apply_pending_edit(&mut state, ui.input(|i| i.time));
        state.store(ui.ctx(), editor_id);
    }

    /// Курсор, заданный программно (`goto`, поиск, правка), попадает в
    /// состояние TextEdit до его показа.
    fn apply_navigation(&mut self, ui: &Ui, editor_id: Id) -> Option<CCursorRange> {
        let cursor = self.pending_cursor.take()?;
        let mut state = TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
        state.cursor.set_char_range(Some(cursor));
        state.store(ui.ctx(), editor_id);
        Some(cursor)
    }

    /// Занести программную правку в undo TextEdit одной операцией.
    ///
    /// Копия истории неизбежна: egui хранит `Arc<Mutex<Undoer>>` в
    /// закрытом поле и отдаёт её только клоном (`TextEditState::undoer`).
    /// Остальные копии текста сведены к минимуму: прежний снимок
    /// перемещается, текущий временно забирается из редактора.
    fn apply_pending_edit(&mut self, state: &mut TextEditState, time: f64) {
        let Some(before) = self.pending_edit.take() else {
            return;
        };
        let before = (before.cursor, before.text);
        let mut undo = state.undoer();
        undo.add_undo(&before);
        let after = (self.cursor, std::mem::take(&mut self.text));
        // add_undo сам не удаляет прежнюю redo-ветку; feed_state сбрасывает её
        // при новой правке, но копирует снимок. Нужен только при наличии redo.
        if undo.has_redo(&before) {
            undo.feed_state(time, &after);
        }
        undo.add_undo(&after);
        self.text = after.1;
        // Программная правка завершает прежнюю native composition: её диапазон
        // уже не относится к текущему тексту; историю undo сохраняем.
        *state = Default::default();
        state.cursor.set_char_range(Some(self.cursor));
        self.ime_composing = false;
        state.set_undoer(undo);
    }

    fn metrics(&self, ui: &Ui) -> Metrics {
        let font = FontId::monospace(positive_or(self.config.font_size, 14.0).clamp(6.0, 96.0));
        // Внешняя рамка добавляет 12 точек margin и два border. Не выходим
        // за бюджет родителя, особенно при открытой панели поиска.
        let height =
            positive_or(self.config.height, 480.0).min((ui.available_height() - 14.0).max(1.0));
        let digit_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let shows_gutter = self.config.line_numbers
            || self.config.breakpoint_clicks
            || self.config.reserve_marker_gutter
            || !self.markers.is_empty();
        let gutter_width = match (shows_gutter, self.config.line_numbers) {
            (false, _) => 0.0,
            (true, false) => 24.0,
            (true, true) => 24.0 + digit_width * decimal_digits(self.line_count()) as f32,
        };
        Metrics {
            font,
            height,
            gutter_width,
        }
    }

    /// Предел длины: текст и состояние TextEdit до кадра ввода. Снимок —
    /// только в кадрах, где редактор получает событие, способное удлинить
    /// текст; в простое и при вводе в чужие виджеты документ не копируется.
    fn begin_limited_frame(
        &self,
        ui: &Ui,
        editor_id: Id,
        events: &FrameEvents,
        focused: bool,
    ) -> Option<FrameStart> {
        if self.config.max_len.is_none() && self.admission.is_none() {
            return None;
        }
        (events.needs_snapshot(focused) || (self.admission.is_some() && events.deletes && focused))
            .then(|| FrameStart {
                text: self.text.clone(),
                state: TextEditState::load(ui.ctx(), editor_id),
            })
    }

    /// TextBuffer не знает происхождения вставки. Смешанный кадр с Paste/IME
    /// оставляем штатному пути, не преобразуя данные.
    fn input_policy(&self, events: &FrameEvents, focused: bool) -> InputPolicy {
        let plain = !self.ime_composing && !events.paste_or_ime;
        let language = &self.config.language;
        let hex_only_elsewhere =
            self.config.uppercase == UppercaseMode::HexOnly && *language != crate::Language::Hex;
        let counting = focused && plain;
        InputPolicy {
            enter: if counting && self.config.auto_indent {
                events.enter
            } else {
                0
            },
            tab: if counting && self.config.insert_spaces {
                events.tab
            } else {
                0
            },
            uppercase: if plain && !hex_only_elsewhere {
                self.config.uppercase
            } else {
                UppercaseMode::Off
            },
            hex_auto_space: self.config.hex_auto_space
                && *language == crate::Language::Hex
                && plain,
        }
    }

    /// Отказ по пределу длины: буфер уже вернул текст, здесь возвращаем
    /// состояние TextEdit. Результат — снят ли preedit из текста документа.
    fn restore_refused_frame(
        &mut self,
        ui: &Ui,
        editor_id: Id,
        frame_start: Option<FrameStart>,
        refused_commit: bool,
    ) -> bool {
        let Some(FrameStart {
            state: Some(mut state),
            ..
        }) = frame_start
        else {
            return false;
        };
        let mut preedit_dropped = false;
        // Отклонён commit композиции: у ОС она закончена, а preedit (диапазон
        // курсора TextEdit на начало кадра) — не текст документа. Убираем
        // его, курсор — на начало композиции.
        if refused_commit && let Some(range) = state.cursor.char_range() {
            let [a, b] = range.sorted_cursors();
            let (a, b): (usize, usize) = (a.index.into(), b.index.into());
            let bytes = self.char_byte(a)..self.char_byte(b);
            if !bytes.is_empty() {
                self.text.replace_range(bytes, "");
                preedit_dropped = true;
            }
            let undo = state.undoer();
            state = Default::default();
            state.set_undoer(undo);
            let cursor = CCursorRange::one(CCursor::new(a));
            state.cursor.set_char_range(Some(cursor));
            self.cursor = cursor;
            self.ime_composing = false;
        }
        state.store(ui.ctx(), editor_id);
        preedit_dropped
    }

    /// TextEdit завершает composition также обычной selection mutation.
    /// В egui 0.37.0 нет public accessor cursor_purpose: синхронизируем
    /// принятые события в их порядке; незнакомые команды не угадываем.
    fn track_composition(&mut self, ui: &Ui, response: &Response) {
        let normal_mutation = response.changed();
        let os = ui.ctx().os();
        // `Response::clicked` читает `ctx.input`: внутри `ui.input` это повторный
        // захват блокировки контекста и зависание кадра.
        let clicked = response.clicked();
        ui.input(|i| {
            let has_ime_event = i.events.iter().any(|e| matches!(e, Event::Ime(_)));
            for event in &i.events {
                match event {
                    Event::Ime(ImeEvent::Preedit { text, .. }) if !is_newline(text) => {
                        self.ime_composing = !text.is_empty();
                    }
                    Event::Ime(ImeEvent::Commit(text)) if !is_newline(text) => {
                        self.ime_composing = false;
                    }
                    Event::Text(text) if !text.is_empty() && !is_newline(text) => {
                        self.ime_composing = false;
                    }
                    Event::Paste(text) if !text.is_empty() => self.ime_composing = false,
                    // egui 0.37: вставка PRIMARY средней кнопкой и AccessKit
                    // ReplaceSelectedText тоже ставят Selection.
                    Event::MiddleClickPaste { text, .. } if normal_mutation && !text.is_empty() => {
                        self.ime_composing = false;
                    }
                    Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                        action: egui::accesskit::Action::ReplaceSelectedText,
                        target_node,
                        ..
                    }) if normal_mutation && *target_node == response.id.accesskit_id() => {
                        self.ime_composing = false;
                    }
                    // Пустой Cut в смешанном IME pass не доказывает
                    // завершение composition: native purpose закрыт.
                    Event::Cut if normal_mutation && !has_ime_event => {
                        self.ime_composing = false;
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if normal_mutation
                        && key_ends_composition(*key, *modifiers, os, has_ime_event) =>
                    {
                        self.ime_composing = false;
                    }
                    _ => {}
                }
            }
            // Native pointer selection выполняется после replay событий.
            let pressed = response.interact_pointer_pos().is_some()
                && i.pointer.button_pressed(PointerButton::Primary);
            let dragged = response.dragged() && i.pointer.delta() != Vec2::ZERO;
            if clicked || pressed || dragged {
                self.ime_composing = false;
            }
        });
    }

    /// Номера строк, маркеры, подложки совпадений поиска и события gutter
    /// для видимых визуальных строк.
    fn paint_gutter(
        &self,
        ui: &Ui,
        ids: &Ids,
        metrics: &Metrics,
        gutter: Rect,
        text_rect: Rect,
        output: &TextEditOutput,
        decorations: &mut Vec<Shape>,
    ) -> (Vec<GutterRow>, Option<usize>) {
        let clip = gutter
            .intersect(text_rect.with_min_x(gutter.left()))
            .intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        let theme = &self.theme;
        let mut visible_rows = Vec::new();
        let mut breakpoint_clicked = None;
        let y_min = text_rect.top() - output.galley_pos.y;
        let y_max = text_rect.bottom() - output.galley_pos.y;
        let first = output
            .galley
            .rows
            .partition_point(|r| r.rect().bottom() < y_min);
        for (index, row) in output.galley.rows.iter().enumerate().skip(first) {
            if row.rect().top() > y_max {
                break;
            }
            let (line, char_start, continuation) = self.rows.rows[index];
            if self.config.search_enabled && self.search.open {
                self.push_match_shapes(output, row, char_start, decorations);
            }
            let y = output.galley_pos.y + row.pos.y;
            let rect =
                Rect::from_min_size(pos2(gutter.left(), y), vec2(gutter.width(), row.size.y));
            visible_rows.push(GutterRow {
                line,
                continuation,
                rect,
            });
            if metrics.gutter_width == 0.0 || !rect.intersects(clip) {
                continue;
            }
            if !continuation && self.config.line_numbers {
                painter.text(
                    pos2(gutter.right() - 5.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    (line + 1).to_string(),
                    metrics.font.clone(),
                    theme.gutter_text,
                );
            }
            let markers = self.markers_on(line);
            if !continuation && let Some(marker) = markers.first() {
                let color = match marker.kind {
                    MarkerKind::Error => theme.error,
                    MarkerKind::Warning => theme.warning,
                    MarkerKind::Breakpoint => theme.breakpoint,
                };
                painter.circle_filled(pos2(gutter.left() + 7.0, rect.center().y), 3.5, color);
            }
            // Строка без маркеров и без кликов по breakpoint ничего не
            // чувствует: интерактивную область не регистрируем.
            if !self.config.breakpoint_clicks && markers.is_empty() {
                continue;
            }
            let response = ui.interact(
                rect.intersect(clip),
                ids.root.with(("gutter", index)),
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
        (visible_rows, breakpoint_clicked)
    }

    /// Маркеры строки `line` (список отсортирован по строке).
    fn markers_on(&self, line: usize) -> &[crate::LineMarker] {
        let start = self.markers.partition_point(|m| m.line < line);
        let end = self.markers.partition_point(|m| m.line <= line);
        &self.markers[start..end]
    }

    /// Подложки совпадений поиска на одной видимой визуальной строке.
    fn push_match_shapes(
        &self,
        output: &TextEditOutput,
        row: &PlacedRow,
        char_start: usize,
        shapes: &mut Vec<Shape>,
    ) {
        let char_end = char_start + row.glyphs.len();
        let first = self
            .search
            .char_matches
            .partition_point(|range| range.end <= char_start);
        for range in self.search.char_matches.iter().skip(first) {
            if range.start >= char_end {
                break;
            }
            let a = (range.start.max(char_start) - char_start).min(row.glyphs.len());
            let b = (range.end.min(char_end) - char_start).min(row.glyphs.len());
            let x = |column: usize| row.glyphs.get(column).map_or(row.size.x, |g| g.pos.x);
            let origin = output.galley_pos + row.pos.to_vec2();
            let rect =
                Rect::from_min_max(origin + vec2(x(a), 0.0), origin + vec2(x(b), row.size.y));
            shapes.push(Shape::rect_filled(
                rect.intersect(output.text_clip_rect),
                0,
                self.theme.search_match,
            ));
        }
    }

    fn search_shortcuts(&mut self, ui: &Ui, ids: &Ids) {
        let widgets = [ids.text, ids.query(), ids.replacement()];
        // Escape может снять фокус уже в begin_pass egui. Для закрытия
        // проверяем владельца прошлого кадра, только если нового фокуса нет.
        let escape_owner = ui.memory(|m| {
            widgets
                .iter()
                .any(|&id| m.has_focus(id) || (m.focused().is_none() && m.had_focus_last_frame(id)))
        });
        if self.search.open
            && escape_owner
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.search.open = false;
            ui.memory_mut(|m| m.request_focus(ids.text));
            return;
        }
        if !ui.memory(|m| widgets.iter().any(|&id| m.has_focus(id))) {
            return;
        }
        if ui.memory(|m| m.has_focus(ids.query())) {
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
    }

    fn search_bar(&mut self, ui: &mut Ui, ids: &Ids) {
        ui.push_id(ids.root.with("search"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(&*self.labels.find);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.search.query)
                        .id(ids.query())
                        .desired_width(180.0),
                );
                if std::mem::take(&mut self.search.focus_input) {
                    response.request_focus();
                }
                ui.checkbox(&mut self.search.options.case_sensitive, &*self.labels.case);
                ui.checkbox(&mut self.search.options.whole_word, &*self.labels.word);
                if ui.button(&*self.labels.previous).clicked() {
                    self.find_next(true);
                    ui.memory_mut(|m| m.request_focus(ids.query()));
                }
                if ui.button(&*self.labels.next).clicked() {
                    self.find_next(false);
                    ui.memory_mut(|m| m.request_focus(ids.query()));
                }
                ui.checkbox(&mut self.search.show_replace, &*self.labels.replace);
                self.refresh_search();
                ui.label(format!(
                    "{}{}",
                    self.search.matches.len(),
                    if self.search.truncated { "+" } else { "" }
                ))
                .on_hover_text(&*self.labels.limited);
                if ui.button(&*self.labels.close).clicked() {
                    self.search.open = false;
                    ui.memory_mut(|m| m.request_focus(ids.text));
                }
            });
            if self.search.show_replace {
                self.replace_bar(ui, ids);
            }
        });
    }

    fn replace_bar(&mut self, ui: &mut Ui, ids: &Ids) {
        ui.horizontal_wrapped(|ui| {
            ui.label(&*self.labels.replace);
            ui.add(
                egui::TextEdit::singleline(&mut self.search.replacement)
                    .id(ids.replacement())
                    .desired_width(180.0),
            );
            let editable = !self.config.read_only;
            if ui
                .add_enabled(editable, egui::Button::new(&*self.labels.replace_next))
                .clicked()
            {
                self.replace_current();
            }
            if ui
                .add_enabled(editable, egui::Button::new(&*self.labels.replace_all))
                .clicked()
            {
                self.replace_all();
            }
        });
    }
}

/// Число десятичных цифр (для ширины колонки номеров строк); у 0 — одна.
fn decimal_digits(n: usize) -> u32 {
    n.checked_ilog10().map_or(1, |digits| digits + 1)
}

fn is_newline(text: &str) -> bool {
    text == "\n" || text == "\r"
}

/// Клавиша, которую TextEdit при `normal_mutation` обрабатывает как обычную
/// мутацию текста, завершая composition.
fn key_ends_composition(
    key: Key,
    modifiers: Modifiers,
    os: OperatingSystem,
    has_ime_event: bool,
) -> bool {
    match key {
        Key::Backspace | Key::Tab => true,
        Key::Delete => !modifiers.shift || os != OperatingSystem::Windows,
        Key::Enter => modifiers.matches_logically(Modifiers::NONE),
        Key::H | Key::K | Key::U | Key::W => modifiers.ctrl,
        // Mixed IME/undo без native accessor остаётся conservative до
        // следующей ясной mutation.
        Key::Z => {
            !has_ime_event
                && (modifiers.matches_logically(Modifiers::COMMAND)
                    || modifiers.matches_logically(Modifiers::SHIFT | Modifiers::COMMAND))
        }
        Key::Y => !has_ime_event && modifiers.matches_logically(Modifiers::COMMAND),
        _ => false,
    }
}

/// Рамка, gutter и прокручиваемый TextEdit.
fn paint_body(ui: &mut Ui, body: Body<'_>) -> Painted {
    let Body {
        text,
        cache,
        config,
        theme,
        ids,
        metrics,
        policy,
        frame_start,
        admission,
        replacing,
        navigation,
        reset_scroll,
    } = body;
    ui.scope(|ui| {
        ui.visuals_mut().selection.bg_fill = theme.selection;
        ui.visuals_mut().selection.stroke = Stroke::new(1.0, theme.syntax.plain);
        ui.visuals_mut().text_cursor.stroke = Stroke::new(1.5, theme.cursor);
        Frame::new()
            .fill(theme.background)
            .stroke(Stroke::new(1.0, theme.border))
            .corner_radius(theme.corner_radius)
            .inner_margin(6)
            .show(ui, |ui| {
                let layout = Layout::left_to_right(Align::TOP);
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), metrics.height),
                    layout,
                    |ui| {
                        let (gutter, _) = ui.allocate_exact_size(
                            vec2(metrics.gutter_width, metrics.height),
                            Sense::hover(),
                        );
                        if metrics.gutter_width > 0.0 {
                            ui.painter().rect_filled(gutter, 0, theme.gutter_background);
                        }
                        let mut buffer = Buffer {
                            text,
                            read_only: config.read_only,
                            indent_enter: policy.enter,
                            spaces_tab: policy.tab,
                            indent_spaces: config.insert_spaces,
                            tab_size: config.tab_size.clamp(1, 16),
                            indent_after: crate::lang::definition(&config.language)
                                .auto_indent_after(),
                            uppercase: policy.uppercase,
                            hex_auto_space: policy.hex_auto_space,
                            max_len: config.max_len,
                            admission,
                            replacing,
                            frame_start,
                            refused: false,
                        };
                        let mut area = ScrollArea::both()
                            .id_salt(ids.scroll)
                            .auto_shrink([false, false])
                            .max_height(metrics.height);
                        if reset_scroll {
                            area = area.scroll_offset(Vec2::ZERO);
                        }
                        // ScrollArea может отдать содержимому неограниченную
                        // ширину. Hit-test должен занимать весь видимый viewport,
                        // включая пустоту справа/снизу короткого документа.
                        let viewport_width = positive_or(ui.available_width(), 24.0);
                        let scroll = area.show(ui, |ui| {
                            text_edit_pass(
                                ui,
                                &mut buffer,
                                cache,
                                config,
                                theme,
                                ids,
                                metrics,
                                navigation,
                                viewport_width,
                            )
                        });
                        Painted {
                            gutter,
                            text_rect: scroll.inner_rect,
                            pass: scroll.inner,
                            refused: buffer.refused,
                        }
                    },
                )
                .inner
            })
            .inner
    })
    .inner
}

/// Сам TextEdit внутри прокрутки и подсветка строки курсора.
fn text_edit_pass(
    ui: &mut Ui,
    buffer: &mut Buffer<'_>,
    cache: &mut HighlightCache,
    config: &EditorConfig,
    theme: &EditorTheme,
    ids: &Ids,
    metrics: &Metrics,
    navigation: Option<CCursorRange>,
    viewport_width: f32,
) -> TextPass {
    let background = ui.painter().add(Shape::Noop);
    let wrap = config.word_wrap;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
        let width = if wrap { width } else { f32::INFINITY };
        cache.layout(
            ui,
            buf.as_str(),
            &config.language,
            &theme.syntax,
            &metrics.font,
            width,
        )
    };
    let mut edit = egui::TextEdit::multiline(buffer)
        .id(ids.text)
        .code_editor()
        .font(metrics.font.clone())
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .desired_width(viewport_width)
        .min_size(vec2(viewport_width, metrics.height))
        .desired_rows(1)
        .cursor_at_end(false)
        .layouter(&mut layouter);
    if let Some(hint) = &config.hint_text {
        edit = edit.hint_text(egui::RichText::new(hint.as_str()).font(metrics.font.clone()));
    }
    let output = edit.show(ui);
    if let Some(cursor) = navigation {
        let rect = output
            .galley
            .pos_from_cursor(cursor.primary)
            .translate(output.galley_pos.to_vec2());
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
    let mut decorations = Vec::new();
    if config.highlight_current_line
        && output.response.has_focus()
        && let Some(cursor) = output.cursor_range
    {
        let rect = output
            .galley
            .pos_from_cursor(cursor.primary)
            .translate(output.galley_pos.to_vec2());
        let line = Rect::from_min_max(
            pos2(output.text_clip_rect.left(), rect.top()),
            pos2(output.text_clip_rect.right(), rect.bottom()),
        );
        decorations.push(Shape::rect_filled(line, 0, theme.current_line));
    }
    TextPass {
        output,
        background,
        decorations,
        body_painter: ui.painter().with_clip_rect(ui.clip_rect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn only_growth_events_in_a_focused_or_clicked_editor_need_a_snapshot() {
        let scan = |events: &[Event]| FrameEvents::scan(events);
        let typing = scan(&[Event::Text("x".into())]);
        assert!(typing.needs_snapshot(true));
        // Ввод в чужой виджет: документ не копируется.
        assert!(!typing.needs_snapshot(false));
        // Клик в этом же кадре мог передать редактору фокус.
        let click_and_type = scan(&[
            Event::PointerButton {
                pos: pos2(0.0, 0.0),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::Text("x".into()),
        ]);
        assert!(click_and_type.needs_snapshot(false));
        // Навигация, удаление и undo текст не удлиняют.
        for navigation in [
            Key::ArrowLeft,
            Key::Home,
            Key::Backspace,
            Key::Delete,
            Key::Z,
            Key::F3,
        ] {
            let scanned = scan(&[key(navigation, Modifiers::NONE)]);
            assert!(!scanned.needs_snapshot(true), "{navigation:?}");
        }
        for growth in [Key::Enter, Key::Tab] {
            assert!(scan(&[key(growth, Modifiers::NONE)]).needs_snapshot(true));
        }
        assert!(scan(&[Event::Paste("p".into())]).needs_snapshot(true));
        assert!(scan(&[Event::Ime(ImeEvent::Commit("п".into()))]).needs_snapshot(true));
        assert!(!scan(&[]).needs_snapshot(true));
    }

    #[test]
    fn enter_counts_like_text_edit_and_tab_only_without_modifiers() {
        let scanned = FrameEvents::scan(&[
            key(Key::Enter, Modifiers::NONE),
            key(Key::Enter, Modifiers::SHIFT),
            key(Key::Enter, Modifiers::ALT),
            key(Key::Enter, Modifiers::COMMAND),
            key(Key::Tab, Modifiers::NONE),
            key(Key::Tab, Modifiers::SHIFT),
        ]);
        assert_eq!((scanned.enter, scanned.tab), (3, 1));
    }

    #[test]
    fn column_width_digits_match_the_decimal_representation() {
        for n in [0, 1, 9, 10, 99, 100, 12_345, 999_999, 1_000_000, usize::MAX] {
            let expected = if n == 0 { 1 } else { n.to_string().len() };
            assert_eq!(decimal_digits(n) as usize, expected, "{n}");
        }
    }
}
