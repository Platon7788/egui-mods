//! Мышь и клавиатура пути `Virtual` — паритет с `TextEdit` только для чтения.
//!
//! У `TextEdit` выделение, слова и строки считаются по склейке всего
//! документа; здесь — по тексту одной-трёх строк вокруг каретки. Это
//! равносильно: границы слов Unicode (UAX #29, правила WB3a/WB3b) всегда
//! проходят по разрывам строк, а правила egui «следующее/предыдущее слово»
//! и «строка» не заходят дальше соседней строки (кроме серии пустых строк,
//! которую `select_line_at` egui тоже обходит — здесь обход тот же, по
//! символам от каретки). Функции слов egui (`ccursor_next_word`,
//! `ccursor_previous_word`) публичны и вызываются как есть на срезе;
//! закрытые (`select_word_at`, `select_line_at`, `extend_granular_select`,
//! `pointer_interaction`, счёт кликов нажатия) перенесены локально по
//! исходнику egui 0.37 без изменения правил. Оракул — тесты паритета
//! `tests/viewer.rs` против пути TextEdit.

use crate::CodeEditor;
use egui::{
    Event, EventFilter, Galley, Key, Modifiers, Pos2, Response, Ui,
    epaint::text::CharIndex,
    os::OperatingSystem,
    text::{CCursor, CCursorRange},
    text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word},
};
use std::sync::Arc;

/// Запас над первой и под последней строкой, в котором точка ещё относится
/// к ним (`VMARGIN` в `Galley::cursor_from_pos` egui 0.37).
const VMARGIN: f64 = 5.0;

/// Единица выделения мышью: символ, слово (двойной клик), строка (тройной).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Granularity {
    Char,
    Word,
    Line,
}

/// Выделение, начатое двойным или тройным кликом: drag и Shift-клик
/// расширяют его словами/строками, не теряя исходного слова/строки.
#[derive(Clone, Copy, Debug)]
pub(super) struct GranularDrag {
    granularity: Granularity,
    anchor: CCursorRange,
}

/// Счёт кликов нажатия — как `PointerState::press_click_count` egui (он
/// закрыт): второе нажатие двойного клика известно уже при нажатии, а не
/// при отпускании, поэтому слово выделяется сразу и drag идёт словами.
/// Клики считаются по всем событиям кадра (как у egui — глобально).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClickCounter {
    last_click_pos: Option<Pos2>,
    last_click_time: f64,
    last_last_click_time: f64,
    press: Option<(Pos2, f64)>,
    moved_too_much: bool,
    press_count: u32,
    press_pos: Option<Pos2>,
}

impl Default for ClickCounter {
    fn default() -> Self {
        Self {
            last_click_pos: None,
            last_click_time: f64::NEG_INFINITY,
            last_last_click_time: f64::NEG_INFINITY,
            press: None,
            moved_too_much: false,
            press_count: 0,
            press_pos: None,
        }
    }
}

impl ClickCounter {
    /// Учесть события кадра; `options` — настройки ввода контекста.
    pub fn observe(&mut self, ui: &Ui) {
        let options = ui.ctx().options(|o| o.input_options);
        ui.input(|i| {
            let time = i.time;
            for event in &i.events {
                match event {
                    Event::PointerMoved(pos) => {
                        if let Some((origin, _)) = self.press
                            && origin.distance(*pos) > options.max_click_dist
                        {
                            self.moved_too_much = true;
                        }
                    }
                    Event::PointerButton { pos, pressed, .. } => {
                        if *pressed {
                            self.press = Some((*pos, time));
                            self.moved_too_much = false;
                            self.press_count = self.count(time, *pos, &options);
                            self.press_pos = Some(*pos);
                        } else {
                            let click = !self.moved_too_much
                                && self.press.is_some_and(|(_, start)| {
                                    time - start <= options.max_click_duration
                                });
                            if click {
                                self.last_last_click_time = self.last_click_time;
                                self.last_click_time = time;
                                self.last_click_pos = Some(*pos);
                            }
                            self.press = None;
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    /// Какое по счёту нажатие подряд было последним (1 — одинарное, 2 —
    /// двойной клик уже при нажатии) и где оно произошло.
    pub fn last_press(&self) -> Option<(u32, Pos2)> {
        self.press_pos.map(|pos| (self.press_count, pos))
    }

    fn count(&self, time: f64, pos: Pos2, options: &egui::InputOptions) -> u32 {
        let dist_sq = self
            .last_click_pos
            .map_or(0.0, |last| last.distance_sq(pos));
        let double = (time - self.last_click_time) < options.max_double_click_delay
            && dist_sq < options.max_click_dist * options.max_click_dist;
        let triple = double
            && (self.last_click_time - self.last_last_click_time) < options.max_double_click_delay;
        if triple {
            3
        } else if double {
            2
        } else {
            1
        }
    }

    fn granularity(&self) -> Granularity {
        match self.press_count {
            0 | 1 => Granularity::Char,
            2 => Granularity::Word,
            _ => Granularity::Line,
        }
    }
}

fn is_linebreak(c: char) -> bool {
    c == '\r' || c == '\n'
}

/// Сколько символов проходит `next_line_boundary_char_index` egui от
/// начала итератора: первый, второй и дальше, пока класс «разрыв строки»
/// совпадает со вторым.
fn line_boundary_steps(mut it: impl Iterator<Item = char>) -> usize {
    let mut steps = 0;
    if it.next().is_some() {
        steps += 1;
        if let Some(second) = it.next() {
            steps += 1;
            for next in it {
                if is_linebreak(next) != is_linebreak(second) {
                    break;
                }
                steps += 1;
            }
        }
    }
    steps
}

/// Окно кадра, по которому мышь и клавиатура переводят экран в символы.
pub(super) struct Frame<'a> {
    pub font: &'a egui::FontId,
    /// Экранный верх видимой области и смещение прокрутки (как `Placement`).
    pub screen_top: f32,
    pub view_top: f64,
    pub row_height: f32,
    /// Экранный x начала строк (с учётом горизонтальной прокрутки).
    pub origin_x: f32,
    /// Видимая область текста.
    pub clip: egui::Rect,
    /// Видимая часть содержимого (координаты содержимого) и его размер.
    pub viewport: egui::Rect,
    pub content: egui::Vec2,
}

impl Frame<'_> {
    /// Сдвиг прокрутки (`Ui::scroll_with_delta`: плюс — содержимое вниз),
    /// ограниченный тем, куда прокрутить можно. Недостижимый сдвиг завёл бы
    /// анимацию egui к цели за краем, и следующий сдвиг лёг бы на неё.
    pub fn reachable(&self, delta: egui::Vec2) -> egui::Vec2 {
        let up = self.viewport.min.to_vec2().max(egui::Vec2::ZERO);
        let down = (self.content - self.viewport.max.to_vec2()).max(egui::Vec2::ZERO);
        egui::vec2(delta.x.clamp(-down.x, up.x), delta.y.clamp(-down.y, up.y))
    }

    fn line_y(&self, line: usize) -> f32 {
        self.screen_top + (line as f64 * f64::from(self.row_height) - self.view_top) as f32
    }
}

/// Итог клавиатуры кадра.
#[derive(Default)]
pub(super) struct Keys {
    /// Каретка или выделение сдвинулись — показать каретку.
    pub moved: bool,
    /// PageUp/PageDown: сдвинуть вид на столько точек (вниз — плюс), чтобы
    /// каретка осталась на месте экрана.
    pub page_shift: Option<f32>,
}

impl CodeEditor {
    /// Символов в документе (`galley.end()` пути TextEdit). O(последняя строка).
    pub(crate) fn total_chars(&self) -> usize {
        // Из индекса строк: прямой счёт хвоста стоил бы O(последняя строка)
        // несколько раз за кадр (строка в 1 МиБ).
        self.total_chars
    }

    /// Символов в строке без `\n` (с `\r` у CRLF — он глиф ряда, как у TextEdit).
    pub(super) fn line_len_chars(&self, line: usize) -> usize {
        match self.line_chars.get(line + 1) {
            Some(&next) => next - self.line_chars[line] - 1,
            None => self.total_chars() - self.line_chars[line],
        }
    }

    /// Логическая строка символа `index`.
    fn char_line(&self, index: usize) -> usize {
        self.line_column(index).0
    }

    /// Галлея строки `line` из окна; если строки в окне нет (вне видимой
    /// области), она раскладывается сейчас.
    pub(super) fn line_galley(&mut self, ui: &Ui, font: &egui::FontId, line: usize) -> Arc<Galley> {
        if let Some(galley) = self.viewer.window.get(line) {
            return galley.clone();
        }
        self.layout_window(ui, font, line..line + 1);
        self.viewer
            .window
            .get(line)
            .expect("строка только что разложена")
            .clone()
    }

    /// Каретка под экранной точкой — как `Galley::cursor_from_pos` склейки
    /// TextEdit: выше документа больше чем на 5 точек — начало, ниже — конец,
    /// иначе ближайшая строка и колонка по x (справа от CRLF-строки — после
    /// `\r`, как у TextEdit). Строка вне окна раскладывается. `None` —
    /// нефинитная точка.
    pub(super) fn cursor_at(&mut self, ui: &Ui, frame: &Frame<'_>, pos: Pos2) -> Option<CCursor> {
        if !pos.x.is_finite() || !pos.y.is_finite() {
            return None;
        }
        let row = f64::from(frame.row_height);
        let rel = f64::from(pos.y - frame.screen_top) + frame.view_top;
        let lines = self.line_count();
        if rel < -VMARGIN {
            return Some(CCursor::new(0));
        }
        if rel > lines as f64 * row + VMARGIN {
            return Some(CCursor::new(self.total_chars()));
        }
        let line = ((rel / row).floor().max(0.0) as usize).min(lines - 1);
        let galley = self.line_galley(ui, frame.font, line);
        let first = &galley.rows[0];
        let column = first.char_at(pos.x - frame.origin_x - first.pos.x).0;
        Some(CCursor::new(self.line_chars[line] + column))
    }

    /// x колонки `column` строки `line` в координатах галлеи (как
    /// `pos_from_layout_cursor` TextEdit).
    fn column_x(&mut self, ui: &Ui, frame: &Frame<'_>, line: usize, column: usize) -> f32 {
        let galley = self.line_galley(ui, frame.font, line);
        let row = &galley.rows[0];
        row.pos.x + row.x_offset(CharIndex(column))
    }

    /// Колонка строки `line` под x галлеи (`Row::char_at`).
    fn column_at(&mut self, ui: &Ui, frame: &Frame<'_>, line: usize, x: f32) -> usize {
        let galley = self.line_galley(ui, frame.font, line);
        let row = &galley.rows[0];
        row.char_at(x - row.pos.x).0
    }

    /// Экранный прямоугольник каретки `index` (нулевой ширины, высота ряда).
    pub(super) fn caret_rect(&mut self, ui: &Ui, frame: &Frame<'_>, index: usize) -> egui::Rect {
        let (line, column) = self.line_column(index);
        let x = frame.origin_x + self.column_x(ui, frame, line, column);
        let y = frame.line_y(line);
        egui::Rect::from_min_max(egui::pos2(x, y), egui::pos2(x, y + frame.row_height))
    }

    /// Срез строк `a..=b` и индекс символа его начала.
    fn lines_slice(&self, a: usize, b: usize) -> (&str, usize) {
        let start = self.line_bytes[a];
        let end = self
            .line_bytes
            .get(b + 1)
            .copied()
            .unwrap_or(self.text.len());
        (&self.text[start..end], self.line_chars[a])
    }

    /// Соседние строки вокруг строки символа `index`: границы слов egui не
    /// уходят за них (см. модуль).
    fn word_context(&self, index: usize) -> (&str, usize) {
        let line = self.char_line(index);
        let last = self.line_count() - 1;
        self.lines_slice(line.saturating_sub(1), (line + 1).min(last))
    }

    fn next_word(&self, index: usize) -> usize {
        let (text, base) = self.word_context(index);
        base + ccursor_next_word(text, CCursor::new(index - base)).index.0
    }

    fn previous_word(&self, index: usize) -> usize {
        let (text, base) = self.word_context(index);
        base + ccursor_previous_word(text, CCursor::new(index - base))
            .index
            .0
    }

    /// `ccursor_next_line` egui: обход по символам от `index`.
    fn next_line_boundary(&self, index: usize) -> usize {
        index + line_boundary_steps(self.text[self.char_byte(index)..].chars())
    }

    /// `ccursor_previous_line` egui: обход по символам назад от `index`.
    fn previous_line_boundary(&self, index: usize) -> usize {
        index - line_boundary_steps(self.text[..self.char_byte(index)].chars().rev())
    }

    /// `select_word_at` egui: слово в «строке» от её начала до
    /// `ccursor_next_line` (у пустой строки это захватывает и следующую —
    /// как у TextEdit).
    fn select_word_at(&self, index: usize) -> CCursorRange {
        if self.text.is_empty() {
            return CCursorRange::one(CCursor::new(index));
        }
        let start = self.line_chars[self.char_line(index)];
        let end = self.next_line_boundary(start);
        let (a, b) = (self.char_byte(start), self.char_byte(end));
        let line = &self.text[a..b];
        // Справа от CRLF-строки каретка стоит после `\r`, а «строка» egui
        // кончается перед ним: egui вычел бы за начало (переполнение в
        // отладочной сборке, мусор в release); здесь колонка ограничена.
        let relative = CCursor::new((index - start).min(end - start));
        let min = ccursor_previous_word(line, relative);
        let max = ccursor_next_word(line, relative);
        CCursorRange::two(
            CCursor::new(start + min.index.0),
            CCursor::new(start + max.index.0),
        )
    }

    /// `select_line_at` egui, правило в правило.
    fn select_line_at(&self, index: usize) -> CCursorRange {
        if index == 0 {
            return CCursorRange::two(CCursor::new(0), CCursor::new(self.next_line_boundary(0)));
        }
        let byte = self.char_byte(index);
        let before = self.text[..byte].chars().next_back();
        let after = self.text[byte..].chars().next();
        let two = |a: usize, b: usize| CCursorRange::two(CCursor::new(a), CCursor::new(b));
        match (before, after) {
            (Some(before), Some(after)) => {
                if !is_linebreak(before) && !is_linebreak(after) {
                    let min = self.previous_line_boundary(index + 1);
                    two(min, self.next_line_boundary(min))
                } else if !is_linebreak(before) {
                    let min = self.previous_line_boundary(index);
                    two(min, self.next_line_boundary(min))
                } else if is_linebreak(after) {
                    two(
                        self.previous_line_boundary(index),
                        self.next_line_boundary(index),
                    )
                } else {
                    two(index, self.next_line_boundary(index))
                }
            }
            (Some(_), None) => two(self.previous_line_boundary(index), index),
            (None, _) => two(index, self.next_line_boundary(index)),
        }
    }

    fn select_unit_at(&self, granularity: Granularity, index: usize) -> CCursorRange {
        match granularity {
            Granularity::Char => CCursorRange::one(CCursor::new(index)),
            Granularity::Word => self.select_word_at(index),
            Granularity::Line => self.select_line_at(index),
        }
    }

    /// `extend_granular_select` egui.
    fn extend_granular(
        &self,
        granularity: Granularity,
        anchor: CCursorRange,
        pointer: CCursor,
    ) -> CCursorRange {
        let unit = self.select_unit_at(granularity, pointer.index.0);
        let [anchor_min, anchor_max] = anchor.sorted_cursors();
        let [unit_min, unit_max] = unit.sorted_cursors();
        if pointer.index < anchor_min.index {
            CCursorRange {
                primary: unit_min,
                secondary: anchor_max,
                h_pos: None,
            }
        } else if anchor_max.index < pointer.index || anchor.is_empty() {
            CCursorRange {
                primary: unit_max,
                secondary: anchor_min,
                h_pos: None,
            }
        } else {
            anchor
        }
    }

    /// Каретка в пределах документа (как `TextCursorState::range` с
    /// `clamp_cursor`).
    fn clamped_cursor(&self) -> CCursorRange {
        let total = self.total_chars();
        let mut range = self.cursor;
        for end in [&mut range.primary, &mut range.secondary] {
            if end.index.0 > total {
                *end = CCursor::new(total);
            }
        }
        range
    }

    /// `TextCursorState::set_char_range`: смена выделения не мышью забывает
    /// якорь двойного/тройного клика.
    fn set_selection(&mut self, range: CCursorRange) {
        let sorted = |r: &CCursorRange| r.sorted_cursors().map(|c| c.index);
        if sorted(&range) != sorted(&self.cursor) {
            self.viewer.granular = None;
        }
        self.cursor = range;
    }

    /// `TextCursorState::pointer_interaction` egui: клик, Shift-клик, drag,
    /// двойной (слово) и тройной (строка) клик, drag словами/строками.
    /// `true` — было взаимодействие.
    pub(super) fn pointer_interaction(
        &mut self,
        ui: &Ui,
        response: &Response,
        pointer: CCursor,
        dragged: bool,
    ) -> bool {
        let shift = ui.input(|i| i.modifiers.shift);
        let total = self.total_chars();
        if response.double_clicked() && !shift {
            let range = self.select_word_at(pointer.index.0);
            self.set_selection(range);
            true
        } else if response.triple_clicked() && !shift {
            let range = self.select_line_at(pointer.index.0);
            self.set_selection(range);
            true
        } else if response.hovered() && ui.input(|i| i.pointer.any_pressed()) {
            let granularity = self.viewer.clicks.granularity();
            if shift {
                let mut range = self.clamped_cursor();
                let anchor = self
                    .viewer
                    .granular
                    .map(|g| g.anchor)
                    .filter(|anchor| {
                        let [a_min, a_max] = anchor.sorted_cursors();
                        let [s_min, s_max] = range.sorted_cursors();
                        !anchor.is_empty()
                            && a_max.index.0 <= total
                            && s_min.index <= a_min.index
                            && a_max.index <= s_max.index
                    })
                    .unwrap_or_else(|| CCursorRange::one(range.secondary));
                if granularity == Granularity::Char && anchor.is_empty() {
                    self.viewer.granular = None;
                    range.primary = pointer;
                    self.cursor = range;
                } else {
                    self.viewer.granular = Some(GranularDrag {
                        granularity,
                        anchor,
                    });
                    self.cursor = self.extend_granular(granularity, anchor, pointer);
                }
            } else if granularity == Granularity::Char {
                self.viewer.granular = None;
                self.cursor = CCursorRange::one(pointer);
            } else {
                let anchor = self.select_unit_at(granularity, pointer.index.0);
                self.viewer.granular = Some(GranularDrag {
                    granularity,
                    anchor,
                });
                self.cursor = anchor;
            }
            true
        } else if dragged {
            if let Some(granular) = self.viewer.granular {
                self.cursor = self.extend_granular(granular.granularity, granular.anchor, pointer);
            } else {
                let mut range = self.clamped_cursor();
                range.primary = pointer;
                self.set_selection(range);
            }
            true
        } else {
            false
        }
    }

    /// Клавиатура кадра (редактор в фокусе): навигация, выделение, Ctrl+A,
    /// копирование. Ввод (`Text`, `Paste`, `Cut`, IME) игнорируется —
    /// документ только для чтения.
    pub(super) fn keyboard(&mut self, ui: &Ui, frame: &Frame<'_>, filter: EventFilter) -> Keys {
        let events = ui.input(|i| i.filtered_events(&filter));
        let os = ui.ctx().os();
        let mut keys = Keys::default();
        // Копия — одна на выделение за кадр: интеграция может прислать и
        // сырое Ctrl+C, и `Event::Copy` (eframe web — оба на одно нажатие).
        let mut copied = None;
        for event in &events {
            match event {
                Event::Copy => self.copy_selection(ui, &mut copied),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if is_copy_key(*key, *modifiers) {
                        self.copy_selection(ui, &mut copied);
                    } else if self.cursor_key(ui, frame, os, *modifiers, *key, &mut keys) {
                        self.viewer.granular = None;
                        keys.moved = true;
                    }
                }
                _ => {}
            }
        }
        keys
    }

    /// Скопировать выделение исходного документа (одна копия — в буфер
    /// обмена); то же выделение повторно за кадр не копируется (`copied`).
    fn copy_selection(&self, ui: &Ui, copied: &mut Option<(usize, usize)>) {
        let range = (self.cursor.primary.index.0, self.cursor.secondary.index.0);
        if *copied == Some(range) {
            return;
        }
        *copied = Some(range);
        let selected = self.selected_text();
        if !selected.is_empty() {
            ui.ctx().copy_text(selected.to_owned());
        }
    }

    /// `CCursorRange::on_key_press` egui и PageUp/PageDown. `true` —
    /// каретка или выделение изменились.
    fn cursor_key(
        &mut self,
        ui: &Ui,
        frame: &Frame<'_>,
        os: OperatingSystem,
        modifiers: Modifiers,
        key: Key,
        keys: &mut Keys,
    ) -> bool {
        let mut range = self.clamped_cursor();
        match key {
            Key::A if modifiers.command => {
                range = CCursorRange::two(CCursor::new(0), CCursor::new(self.total_chars()));
            }
            Key::ArrowLeft | Key::ArrowRight if modifiers.is_none() && !range.is_empty() => {
                let [min, max] = range.sorted_cursors();
                range = CCursorRange::one(if key == Key::ArrowLeft { min } else { max });
            }
            Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::Home
            | Key::End => {
                self.move_single(ui, frame, os, &mut range, key, modifiers);
                if !modifiers.shift {
                    range.secondary = range.primary;
                }
            }
            Key::P | Key::N | Key::B | Key::F | Key::A | Key::E
                if os == OperatingSystem::Mac && modifiers.ctrl && !modifiers.shift =>
            {
                self.move_single(ui, frame, os, &mut range, key, modifiers);
                range.secondary = range.primary;
            }
            Key::PageUp | Key::PageDown
                if modifiers.is_none() || modifiers.matches_exact(Modifiers::SHIFT) =>
            {
                let before = range.primary.index.0;
                self.page(ui, frame, &mut range, key == Key::PageDown);
                if !modifiers.shift {
                    range.secondary = range.primary;
                }
                let lines =
                    self.char_line(range.primary.index.0) as f64 - self.char_line(before) as f64;
                // Несколько PageUp/PageDown за кадр (автоповтор на медленных
                // кадрах) складываются.
                let shift = (lines * f64::from(frame.row_height)) as f32;
                keys.page_shift = Some(keys.page_shift.unwrap_or(0.0) + shift);
            }
            _ => return false,
        }
        self.cursor = range;
        true
    }

    /// `move_single_cursor` egui по строкам документа.
    fn move_single(
        &mut self,
        ui: &Ui,
        frame: &Frame<'_>,
        os: OperatingSystem,
        range: &mut CCursorRange,
        key: Key,
        modifiers: Modifiers,
    ) {
        let index = range.primary.index.0;
        let h_pos = range.h_pos;
        let (index, h_pos) = if os == OperatingSystem::Mac && modifiers.ctrl && !modifiers.shift {
            match key {
                Key::A => (self.row_begin(index), None),
                Key::E => (self.row_end(index), None),
                Key::P => self.row_up(ui, frame, index, h_pos),
                Key::N => self.row_down(ui, frame, index, h_pos),
                Key::B => (index.saturating_sub(1), None),
                Key::F => ((index + 1).min(self.total_chars()), None),
                _ => return,
            }
        } else {
            match key {
                Key::ArrowLeft if modifiers.alt || modifiers.ctrl => {
                    (self.previous_word(index), None)
                }
                Key::ArrowLeft if modifiers.mac_cmd => (self.row_begin(index), None),
                Key::ArrowLeft => (index.saturating_sub(1), None),
                Key::ArrowRight if modifiers.alt || modifiers.ctrl => (self.next_word(index), None),
                Key::ArrowRight if modifiers.mac_cmd => (self.row_end(index), None),
                Key::ArrowRight => ((index + 1).min(self.total_chars()), None),
                Key::ArrowUp if modifiers.command => (0, None),
                Key::ArrowUp => self.row_up(ui, frame, index, h_pos),
                Key::ArrowDown if modifiers.command => (self.total_chars(), None),
                Key::ArrowDown => self.row_down(ui, frame, index, h_pos),
                Key::Home if modifiers.ctrl => (0, None),
                Key::Home => (self.row_begin(index), None),
                Key::End if modifiers.ctrl => (self.total_chars(), None),
                Key::End => (self.row_end(index), None),
                _ => return,
            }
        };
        range.primary = CCursor::new(index);
        range.h_pos = h_pos;
    }

    fn row_begin(&self, index: usize) -> usize {
        self.line_chars[self.char_line(index)]
    }

    fn row_end(&self, index: usize) -> usize {
        let line = self.char_line(index);
        self.line_chars[line] + self.line_len_chars(line)
    }

    /// x каретки для движения по вертикали (`h_pos` или её текущий x).
    fn caret_x(&mut self, ui: &Ui, frame: &Frame<'_>, index: usize, h_pos: Option<f32>) -> f32 {
        match h_pos {
            Some(x) => x,
            None => {
                let (line, column) = self.line_column(index);
                self.column_x(ui, frame, line, column)
            }
        }
    }

    /// Каретка на строке `line` под x `h`.
    fn at_x(&mut self, ui: &Ui, frame: &Frame<'_>, line: usize, h: f32) -> usize {
        let column = self
            .column_at(ui, frame, line, h)
            .min(self.line_len_chars(line));
        self.line_chars[line] + column
    }

    /// `cursor_up_one_row`: первая строка — начало документа.
    fn row_up(
        &mut self,
        ui: &Ui,
        frame: &Frame<'_>,
        index: usize,
        h_pos: Option<f32>,
    ) -> (usize, Option<f32>) {
        let line = self.char_line(index);
        let h = self.caret_x(ui, frame, index, h_pos);
        if line == 0 {
            (0, None)
        } else {
            (self.at_x(ui, frame, line - 1, h), Some(h))
        }
    }

    /// `cursor_down_one_row`: последняя строка — конец документа.
    fn row_down(
        &mut self,
        ui: &Ui,
        frame: &Frame<'_>,
        index: usize,
        h_pos: Option<f32>,
    ) -> (usize, Option<f32>) {
        let line = self.char_line(index);
        let h = self.caret_x(ui, frame, index, h_pos);
        if line + 1 < self.line_count() {
            (self.at_x(ui, frame, line + 1, h), Some(h))
        } else {
            (self.total_chars(), None)
        }
    }

    /// PageUp/PageDown: на высоту видимой области строк, x сохраняется;
    /// с первой/последней строки — начало/конец документа (как ↑/↓).
    fn page(&mut self, ui: &Ui, frame: &Frame<'_>, range: &mut CCursorRange, down: bool) {
        let page = ((frame.clip.height() / frame.row_height).floor() as usize).max(1);
        let index = range.primary.index.0;
        let line = self.char_line(index);
        let last = self.line_count() - 1;
        let h = self.caret_x(ui, frame, index, range.h_pos);
        let (index, h_pos) = if down && line == last {
            (self.total_chars(), None)
        } else if !down && line == 0 {
            (0, None)
        } else {
            let target = if down {
                (line + page).min(last)
            } else {
                line.saturating_sub(page)
            };
            (self.at_x(ui, frame, target, h), Some(h))
        };
        range.primary = CCursor::new(index);
        range.h_pos = h_pos;
    }
}

/// Копирование, если интеграция не превратила сочетание в `Event::Copy`
/// (у `egui-winit` при выключенных `clipboard_shortcuts` приходят клавиши):
/// Ctrl/Cmd+C, Ctrl+Insert, клавиша Copy.
fn is_copy_key(key: Key, modifiers: Modifiers) -> bool {
    key == Key::Copy
        || (key == Key::C && modifiers.command_only())
        || (key == Key::Insert && modifiers.matches_exact(Modifiers::CTRL))
}
