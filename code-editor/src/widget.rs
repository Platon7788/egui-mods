//! UI редактора. Gutter использует геометрию Galley, а не приблизительный шаг.
//!
//! Кадр `show` разложен на шаги: подготовка состояния TextEdit, панель поиска,
//! политика ввода по событиям кадра, отрисовка текста, обработка отказа по
//! `max_len`, слежение за IME-композицией и отрисовка gutter.

use crate::{
    CodeEditor, ContextTarget, EditorConfig, EditorHooks, EditorTheme, HostKey, LineAlign,
    MarkerKind, ScrollRequest, SemanticSpan, SymbolEvent, SymbolId, UppercaseMode,
    buffer::Buffer,
    geometry::{EditorGeometry, GeometryLine},
    gutter::MARKER_STRIP,
    highlight::HighlightCache,
    layers::{Layers, inline_gap, inline_width},
};
use egui::{
    Align, Align2, Event, FontId, Frame, Galley, Id, ImeEvent, Key, Layout, Margin, Modifiers,
    Painter, PointerButton, Rect, Response, ScrollArea, Sense, Shape, Stroke, Ui, Vec2,
    epaint::text::PlacedRow,
    layers::ShapeIdx,
    os::OperatingSystem,
    pos2,
    scroll_area::ScrollBarVisibility,
    text::{CCursor, CCursorRange},
    text_edit::{TextEditOutput, TextEditState},
    vec2,
};
use egui_hint::HintExt as _;
use egui_mods_core::sanitize::positive_or;
use std::ops::Range;
use std::sync::Arc;

/// Путь отрисовки: заказанный в [`EditorConfig::view`] и фактически
/// использованный кадром ([`EditorOutput::view`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewMode {
    /// Штатный `TextEdit`: весь документ в одной раскладке, правка и undo.
    #[default]
    TextEdit,
    /// Виртуализированный просмотр только для чтения: раскладываются и
    /// рисуются только видимые строки, лексер идёт до последней видимой
    /// строки, копии текста и undo нет. Действует только при
    /// [`EditorConfig::read_only`]; иначе кадр идёт путём `TextEdit`.
    /// Подробности и ограничения — [`EditorConfig::view`].
    Virtual,
}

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
///
/// Поля только для чтения; новые поля добавляются без ломки
/// (`#[non_exhaustive]`).
#[derive(Debug)]
#[non_exhaustive]
pub struct EditorOutput {
    /// Ответ виджета; `changed()` отражает и программные правки кадра.
    pub response: Response,
    /// Область прокручиваемого текста (без gutter).
    pub text_rect: Rect,
    /// Область gutter.
    pub gutter_rect: Rect,
    /// Видимые визуальные строки с номерами логических строк.
    pub visible_rows: Vec<GutterRow>,
    /// Видимые логические строки (`start..end`, первая видимая —
    /// `visible_lines.start`); то же, что
    /// [`crate::EditorGeometry::visible_lines`] снимка этого кадра.
    #[doc(alias = "first_visible_line")]
    pub visible_lines: Range<usize>,
    /// Путь отрисовки этого кадра.
    pub view: ViewMode,
    /// Документ изменился в этом кадре: ввод пользователя, [`CodeEditor::edit`],
    /// замена поиска или замена документа ([`CodeEditor::set_text`],
    /// [`CodeEditor::load_text`]) с прошлого `show`.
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
    /// Символ под указателем: диапазон слоя [`CodeEditor::set_spans`] с
    /// `symbol`. Только при непустом слое, не во время перетаскивания и не
    /// под слоем поверх (меню, окно).
    pub hovered_symbol: Option<(SymbolId, Range<usize>)>,
    /// Начало символа документа под указателем (байт); `None` над пустым
    /// местом (правее текста строки, gutter). Считается только при непустом
    /// слое диапазонов; иначе — [`crate::EditorGeometry::pos_to_offset`].
    pub hovered_offset: Option<usize>,
    /// Одинарный клик по символу (отпускание без перетаскивания); каретка
    /// ставится как обычно. На кадре активации двойным кликом не приходит.
    pub symbol_clicked: Option<SymbolEvent>,
    /// Активация ссылки-символа: двойной клик
    /// ([`EditorConfig::activate_on_double_click`], слово не выделяется) или
    /// Enter при каретке в ссылке в режиме чтения (Enter поглощается).
    pub symbol_activated: Option<SymbolEvent>,
    /// Правый клик по тексту или gutter; меню рисует редактор при
    /// [`EditorConfig::context_menu`].
    #[doc(alias = "context_menu")]
    pub context: Option<ContextTarget>,
    /// Сколько диапазонов отброшено последним
    /// [`CodeEditor::set_spans`].
    pub invalid_spans: usize,
    /// Слой диапазонов очищен правкой текста или заменой документа после
    /// прошлого `show`: подайте его заново по [`CodeEditor::revision`].
    pub spans_cleared: bool,
    /// Нажатия сочетаний [`EditorConfig::host_keys`] этого кадра, в порядке
    /// событий: редактор их поглотил (с каретки и символа под ней — состояние
    /// на начало кадра).
    #[doc(alias = "host_key")]
    pub host_keys: Vec<HostKey>,
    /// Enter в поле [`EditorConfig::single_line`]: пользователь подтвердил
    /// ввод. Один раз на нажатие (автоповтор не считается); клавиша
    /// поглощена, фокус остаётся в поле. Enter, завершающий IME-композицию,
    /// сюда не попадает. Зарезервированный в [`EditorConfig::host_keys`]
    /// Enter приходит только туда.
    pub submitted: bool,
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

    /// Ряды склейки, в которых разложена логическая строка `line`.
    fn line_rows(&self, line: usize) -> Range<usize> {
        self.rows.partition_point(|r| r.0 < line)..self.rows.partition_point(|r| r.0 <= line)
    }

    /// Номер последней логической строки раскладки.
    fn last_line(&self) -> usize {
        self.rows.last().map_or(0, |r| r.0)
    }
}

/// Идентификаторы виджетов одного редактора.
pub(crate) struct Ids {
    pub root: Id,
    pub text: Id,
    pub scroll: Id,
}

impl Ids {
    pub fn new(ui: &Ui, id_salt: impl egui::AsIdSalt) -> Self {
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
pub(crate) struct Metrics {
    pub font: FontId,
    pub height: f32,
    pub gutter_width: f32,
    /// Ширина колонки меток (входит в `gutter_width`); 0 — колонки нет.
    pub label_width: f32,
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
    /// Подложка строки каретки (ниже диапазонов хоста и совпадений).
    current_line: Option<Shape>,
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
    scroll: Option<ScrollRequest>,
    rows: &'a mut RowMap,
    reset_scroll: bool,
    spans: &'a [SemanticSpan],
    spans_rev: u64,
    layers: &'a mut Layers,
}

impl CodeEditor {
    /// Показать редактор. `id_salt` должен быть устойчивым и уникальным для
    /// документа в текущем UI scope. Высота — [`EditorConfig::height`]
    /// (фиксированная, не больше доступной).
    pub fn show(&mut self, ui: &mut Ui, id_salt: impl egui::AsIdSalt) -> EditorOutput {
        self.show_with(ui, id_salt, &mut ())
    }

    /// То же, что [`CodeEditor::show`], с колбэками хоста
    /// ([`EditorHooks`]): подсказка символа и содержимое контекстного меню.
    /// `show` — это `show_with(.., &mut ())`.
    pub fn show_with(
        &mut self,
        ui: &mut Ui,
        id_salt: impl egui::AsIdSalt,
        hooks: &mut dyn EditorHooks,
    ) -> EditorOutput {
        let ids = Ids::new(ui, id_salt);
        let host_keys = self.claim_keys(ui, &ids);
        self.begin_links(ui, &ids);
        if self.config.read_only
            && self.config.view == ViewMode::Virtual
            && !self.config.single_line
        {
            return self.show_virtual(ui, &ids, hooks, host_keys);
        }
        self.leave_virtual();
        self.ensure_saved_copy();
        let before_revision = self.revision;
        let program_changed = self.pending_edit.is_some() || std::mem::take(&mut self.replaced);
        self.end_stale_composition(ui, ids.text);
        let reset_scroll = self.restore_text_state(ui, ids.text);
        let submitted = self.take_submit(ui, ids.text);
        if self.search_available() {
            self.search_shortcuts(ui, &ids);
            if self.search.open {
                self.search_bar(ui, &ids);
            }
        }
        // Замены из панели происходят в том же кадре и до TextEdit.
        self.flush_pending_edit(ui, ids.text);
        let navigation = self.apply_navigation(ui, ids.text);
        let scroll = self.pending_scroll.take();
        // Последняя команда побеждает: `goto` отменяет прокрутку к строке,
        // а прокрутка, заказанная после `goto`, — его прокрутку к каретке.
        let reveal = navigation.filter(|_| self.reveal_cursor && scroll.is_none());
        if self.search_available() && self.search.open {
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
                navigation: reveal,
                scroll,
                rows: &mut self.rows,
                reset_scroll,
                spans: &self.spans,
                spans_rev: self.spans_rev,
                layers: &mut self.layers,
            },
        );
        let TextPass {
            output,
            background,
            current_line,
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
            if self.search_available() && self.search.open {
                self.refresh_search();
            }
        }
        // Двойной клик по ссылке-символу не выделяет слово: выделение,
        // сделанное TextEdit, откатывается к каретке начала кадра.
        let word_suppressed = self.link_double_click(ui, &output.response.response);
        // Правая кнопка над текстом не меняет выделение: меню работает над
        // ним. `cursor_range` вывода отстаёт от указателя на кадр, поэтому
        // сверяем само состояние `TextEdit`.
        let secondary = self.secondary_gesture(ui, &output.response.response);
        if word_suppressed || secondary {
            let mut state = TextEditState::load(ui.ctx(), ids.text).unwrap_or_default();
            let kept = state.cursor.char_range().is_some_and(|c| {
                c.primary.index == self.cursor.primary.index
                    && c.secondary.index == self.cursor.secondary.index
            });
            if word_suppressed || !kept {
                state.cursor.set_char_range(Some(self.cursor));
                state.store(ui.ctx(), ids.text);
                ui.ctx().request_repaint();
            }
        } else if let Some(cursor) = output.cursor_range
            && !refused
        {
            self.cursor = cursor;
        }
        let mut geometry = std::mem::take(&mut self.geometry);
        // Снимок — только когда раскладка кадра соответствует документу:
        // отклонённый кадр показал текст, который буфер уже вернул.
        let geometry_valid = !refused && output.galley.job.text.len() == self.text.len();
        geometry.begin(text_rect.intersect(ui.clip_rect()), self.text.len());
        let mut matches = Vec::new();
        let select = self.gutter_select_widget(ui, &ids, gutter_clip(ui, gutter, text_rect));
        let (visible_rows, breakpoint_clicked) = self.paint_gutter(
            ui,
            &ids,
            &metrics,
            gutter,
            text_rect,
            &output,
            &mut matches,
            geometry_valid.then_some(&mut geometry),
        );
        self.geometry = geometry;
        self.gutter_select_apply(ui, &ids, select);
        // Слои под текстом, снизу вверх: фон строк хоста, строка каретки,
        // диапазоны хоста, совпадения поиска, вхождения.
        let mut under = Vec::new();
        self.line_highlight_shapes(&mut under);
        under.extend(current_line);
        self.range_highlight_shapes(&mut under);
        under.extend(matches);
        self.occurrence_shapes(ui, output.response.has_focus(), &mut under);
        body_painter.set(background, Shape::Vec(under));
        self.paint_inline(ui, &metrics.font);
        let symbols = self.symbol_frame(ui, &ids, &output.response.response, gutter, hooks);
        self.paint_overlay_hook(ui, hooks);
        if reveal.is_some() || scroll.is_some() || self.revision != before_revision {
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
            visible_lines: self.geometry.visible_lines(),
            view: ViewMode::TextEdit,
            changed,
            cursor: self.cursor(),
            breakpoint_clicked,
            invalid_tokens: self.cache.invalid_tokens,
            edit_refused: refused || std::mem::take(&mut self.edit_refused),
            hovered_symbol: symbols.hovered_symbol,
            hovered_offset: symbols.hovered_offset,
            symbol_clicked: symbols.symbol_clicked,
            symbol_activated: symbols.symbol_activated,
            context: symbols.context,
            invalid_spans: self.links.invalid,
            spans_cleared: std::mem::take(&mut self.links.cleared),
            host_keys,
            submitted,
        }
    }

    /// Enter однострочного поля в фокусе: забрать до `TextEdit` (он заменил бы
    /// выделение переводом строки). `true` — ввод подтверждён.
    fn take_submit(&self, ui: &Ui, editor_id: Id) -> bool {
        if !self.config.single_line || !ui.memory(|m| m.has_focus(editor_id)) {
            return false;
        }
        let mut pressed = false;
        let mut ime = self.ime_composing;
        ui.input_mut(|i| {
            i.events.retain(|event| match event {
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } if modifiers.matches_logically(Modifiers::NONE) => {
                    pressed |= !repeat;
                    false
                }
                Event::Ime(ImeEvent::Commit(_)) => {
                    ime = true;
                    true
                }
                _ => true,
            });
        });
        pressed && !ime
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
        let reset_scroll = std::mem::take(&mut self.reset_scroll);
        if std::mem::take(&mut self.reset_state) {
            state = Default::default();
            state.cursor.set_char_range(Some(self.cursor));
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

    pub(crate) fn metrics(&self, ui: &Ui) -> Metrics {
        let font = FontId::monospace(positive_or(self.config.font_size, 14.0).clamp(6.0, 96.0));
        // Внешняя рамка добавляет 12 точек margin и два border. Не выходим
        // за бюджет родителя, особенно при открытой панели поиска.
        let wanted = if self.config.single_line {
            ui.fonts_mut(|f| f.row_height(&font))
        } else {
            positive_or(self.config.height, 480.0)
        };
        let height = wanted.min((ui.available_height() - 14.0).max(1.0));
        let digit_width = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let label_width = self
            .layers
            .label_width(digit_width, self.config.gutter_label_min_chars);
        let shows_gutter = !self.config.single_line
            && (self.config.line_numbers
                || self.config.breakpoint_clicks
                || self.config.reserve_marker_gutter
                || !self.markers.is_empty()
                || label_width > 0.0);
        let gutter_width = match (shows_gutter, self.config.line_numbers) {
            (false, _) => 0.0,
            (true, false) => 24.0 + label_width,
            (true, true) => {
                24.0 + label_width + digit_width * decimal_digits(self.line_count()) as f32
            }
        };
        Metrics {
            font,
            height,
            gutter_width,
            label_width,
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
    /// В egui 0.37.0–0.38.1 нет public accessor cursor_purpose: синхронизируем
    /// принятые события в их порядке; незнакомые команды не угадываем.
    /// egui 0.38 сам прерывает IME (`Memory::interrupt_ime`) на новом нажатии/клике
    /// по полю и после вставки средней кнопкой — ровно там, где ниже сбрасываем.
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
        matches: &mut Vec<Shape>,
        mut geometry: Option<&mut EditorGeometry>,
    ) -> (Vec<GutterRow>, Option<usize>) {
        let clip = gutter_clip(ui, gutter, text_rect);
        let painter = ui.painter().with_clip_rect(clip);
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
            // В снимок — строки, ряд которых пересекает область текста с
            // ненулевой высотой (касание края — не видимость).
            let (top, bottom) = (
                output.galley_pos.y + row.min_y(),
                output.galley_pos.y + row.max_y(),
            );
            if let Some(geometry) = geometry.as_deref_mut()
                && geometry.last_line() != Some(line)
                && top < geometry.text_clip().bottom()
                && bottom > geometry.text_clip().top()
            {
                geometry.push(self.geometry_line(line, output));
            }
            if self.search_available() && self.search.open {
                self.push_match_shapes(output, row, char_start, matches);
            }
            let y = output.galley_pos.y + row.pos.y;
            let row = GutterRow {
                line,
                continuation,
                rect: Rect::from_min_size(pos2(gutter.left(), y), vec2(gutter.width(), row.size.y)),
            };
            if self.gutter_row(ui, ids, metrics, &painter, clip, &row, index) {
                breakpoint_clicked = Some(line);
            }
            visible_rows.push(row);
        }
        (visible_rows, breakpoint_clicked)
    }

    /// Номер строки, точка маркера, подсказка и клик breakpoint одной
    /// видимой визуальной строки gutter; `true` — клик по breakpoint. `slot`
    /// различает интерактивные области строк в пределах кадра.
    pub(crate) fn gutter_row(
        &self,
        ui: &Ui,
        ids: &Ids,
        metrics: &Metrics,
        painter: &Painter,
        clip: Rect,
        row: &GutterRow,
        slot: usize,
    ) -> bool {
        let GutterRow {
            line,
            continuation,
            rect,
        } = *row;
        let theme = &self.theme;
        if metrics.gutter_width == 0.0 || !rect.intersects(clip) {
            return false;
        }
        if !continuation && self.config.line_numbers {
            painter.text(
                pos2(rect.right() - 5.0, rect.center().y),
                Align2::RIGHT_CENTER,
                (line + 1).to_string(),
                metrics.font.clone(),
                theme.gutter_text,
            );
        }
        if !continuation
            && metrics.label_width > 0.0
            && let Some(label) = self.layers.label_on(line)
        {
            // Колонка меток — правее полосы маркеров (14 точек) и левее
            // номеров; текст обрезается по своей колонке.
            let column = Rect::from_min_size(
                pos2(rect.left() + 14.0, rect.top()),
                vec2(metrics.label_width, rect.height()),
            );
            painter.with_clip_rect(column.intersect(clip)).text(
                pos2(column.left() + 4.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                metrics.font.clone(),
                theme.gutter_label,
            );
        }
        let markers = self.markers_on(line);
        if !continuation && let Some(marker) = markers.first() {
            let center = pos2(rect.left() + 7.0, rect.center().y);
            let dot = |color| {
                painter.circle_filled(center, 3.5, color);
            };
            match marker.kind {
                MarkerKind::Error => dot(theme.error),
                MarkerKind::Warning => dot(theme.warning),
                MarkerKind::Breakpoint => dot(theme.breakpoint),
                MarkerKind::Custom { glyph, color }
                    if glyph.is_control() || glyph.is_whitespace() =>
                {
                    dot(color);
                }
                MarkerKind::Custom { glyph, color } => {
                    let font = FontId::monospace(metrics.font.size.min(13.0));
                    let galley = painter.layout_no_wrap(glyph.to_string(), font, color);
                    let at =
                        egui_mods_core::text::ink_centered(center, &galley, ui.pixels_per_point());
                    painter.galley(at, galley, color);
                }
            }
        }
        // Строка без маркеров и без кликов по breakpoint ничего не
        // чувствует: интерактивную область не регистрируем.
        if !self.config.breakpoint_clicks && markers.is_empty() {
            return false;
        }
        let mut area = rect.intersect(clip);
        if self.config.gutter_line_select && self.config.breakpoint_clicks {
            // Правее полосы маркеров — выделение строки.
            area.max.x = area.max.x.min(rect.left() + MARKER_STRIP);
        }
        let response = ui.interact(
            area,
            ids.root.with(("gutter", slot)),
            if self.config.breakpoint_clicks {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let clicked = response.clicked();
        if !markers.is_empty() {
            // Подсказка в скине оверлеев; строки собираются, только когда
            // подсказка показана.
            let skin = theme.overlay;
            let _ = response.hint_ui(&skin, |ui| {
                for marker in markers {
                    ui.label(egui::RichText::new(&marker.message).color(skin.fg));
                }
            });
        }
        clicked
    }

    /// Строка снимка геометрии в пути TextEdit: ряды склейки целиком
    /// (перенесённая строка, видимая частично, тоже) и экранное начало
    /// склейки.
    fn geometry_line(&self, line: usize, output: &TextEditOutput) -> GeometryLine {
        let start = self.line_bytes[line];
        let end = self
            .line_bytes
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let full = &self.text[start..end];
        let content = full.trim_suffix('\n');
        let content = content.trim_suffix('\r');
        GeometryLine {
            line,
            start,
            content_end: start + content.len(),
            end,
            newline: full.ends_with('\n'),
            galley: output.galley.clone(),
            text_start: start,
            rows: self.rows.line_rows(line),
            origin: output.galley_pos,
            chars: Default::default(),
        }
    }

    /// Маркеры строки `line` (список отсортирован по строке).
    pub(crate) fn markers_on(&self, line: usize) -> &[crate::LineMarker] {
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

    /// Клавиши, которые редактор забирает первыми (до `TextEdit`, просмотрщика
    /// и Enter-активации): Esc закрывает панель поиска, затем клавиши хоста.
    pub(crate) fn claim_keys(&mut self, ui: &Ui, ids: &Ids) -> Vec<HostKey> {
        if self.search_available() {
            self.search_escape(ui, ids);
        }
        self.take_host_keys(ui, ids)
    }

    /// Esc при открытой панели поиска закрывает её; фокус — редактору.
    fn search_escape(&mut self, ui: &Ui, ids: &Ids) {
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
        }
    }

    /// Сочетания поиска (Ctrl+F, Ctrl+H, F3, Enter в поле поиска).
    pub(crate) fn search_shortcuts(&mut self, ui: &Ui, ids: &Ids) {
        let widgets = [ids.text, ids.query(), ids.replacement()];
        if !ui.memory(|m| widgets.iter().any(|&id| m.has_focus(id))) {
            return;
        }
        if ui.memory(|m| m.has_focus(ids.query())) {
            if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter)) {
                self.find_ui(true);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                self.find_ui(false);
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
            self.find_ui(true);
        } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            self.find_ui(false);
        }
    }

    pub(crate) fn search_bar(&mut self, ui: &mut Ui, ids: &Ids) {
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
                    self.find_ui(true);
                    ui.memory_mut(|m| m.request_focus(ids.query()));
                }
                if ui.button(&*self.labels.next).clicked() {
                    self.find_ui(false);
                    ui.memory_mut(|m| m.request_focus(ids.query()));
                }
                ui.checkbox(&mut self.search.show_replace, &*self.labels.replace);
                self.update_search();
                ui.label(format!(
                    "{}{}",
                    self.search.matches.len(),
                    if self.search.truncated { "+" } else { "" }
                ))
                .on_hover_text(&*self.labels.limited);
                if self.search.in_progress() {
                    // Поиск по большому документу идёт порциями по кадрам.
                    ui.add(egui::Spinner::new());
                }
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

/// Видимая часть gutter: полоса рядов, совпадающая по высоте с областью
/// текста.
pub(crate) fn gutter_clip(ui: &Ui, gutter: Rect, text_rect: Rect) -> Rect {
    gutter
        .intersect(text_rect.with_min_x(gutter.left()))
        .intersect(ui.clip_rect())
}

/// Число десятичных цифр (для ширины колонки номеров строк); у 0 — одна.
pub(crate) fn decimal_digits(n: usize) -> u32 {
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
        scroll,
        rows,
        reset_scroll,
        spans,
        spans_rev,
        layers,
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
                            single_line: config.single_line,
                        };
                        let mut area = ScrollArea::both()
                            .id_salt(ids.scroll)
                            .auto_shrink([false, false])
                            .max_height(metrics.height);
                        if config.single_line {
                            // Полосы закрыли бы единственный ряд; прокрутка за
                            // кареткой остаётся.
                            area = area
                                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                                .min_scrolled_height(metrics.height);
                        }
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
                                scroll,
                                rows,
                                viewport_width,
                                spans,
                                spans_rev,
                                layers,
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
    scroll: Option<ScrollRequest>,
    rows: &mut RowMap,
    viewport_width: f32,
    spans: &[SemanticSpan],
    spans_rev: u64,
    layers: &mut Layers,
) -> TextPass {
    let background = ui.painter().add(Shape::Noop);
    let wrap = config.word_wrap && !config.single_line;
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
        let width = if wrap { width } else { f32::INFINITY };
        cache.layout(
            ui,
            buf.as_str(),
            &config.language,
            &theme.syntax,
            &metrics.font,
            width,
            spans,
            spans_rev,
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
        // Tab вставляет символ; в однострочном поле — переводит фокус.
        .lock_focus(!config.single_line)
        .layouter(&mut layouter);
    if !config.host_keys.is_empty() {
        // Esc (и Tab) клавиш хоста не должны снимать фокус в `begin_pass`.
        let filter = crate::host_keys::host_filter(&config.host_keys, edit.get_event_filter());
        edit = edit.event_filter(filter);
    }
    if let Some(hint) = &config.hint_text {
        edit = edit.hint_text(egui::RichText::new(hint.as_str()).font(metrics.font.clone()));
    }
    let output = edit.show(ui);
    if config.single_line {
        ui.ctx().accesskit_node_builder(ids.text, |n| {
            n.set_role(egui::Role::TextInput);
        });
    }
    if let Some(cursor) = navigation {
        let rect = output
            .galley
            .pos_from_cursor(cursor.primary)
            .translate(output.galley_pos.to_vec2());
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
    rows.update(&output.galley);
    if let Some(request) = scroll {
        scroll_to_line(ui, &output, rows, request);
    }
    if layers.has_inline() && !wrap {
        extend_for_inline(ui, &output, rows, layers, &metrics.font, theme);
    }
    let mut current_line = None;
    if config.highlight_current_line
        && !config.single_line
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
        current_line = Some(Shape::rect_filled(line, 0, theme.current_line));
    }
    TextPass {
        output,
        background,
        current_line,
        body_painter: ui.painter().with_clip_rect(ui.clip_rect()),
    }
}

/// Ширина содержимого под inline-текст видимых строк: правый край самого
/// длинного видимого inline-текста (растёт монотонно, пока не сменились
/// документ, слой или шрифт — [`Layers::grow_extent`]).
fn extend_for_inline(
    ui: &mut Ui,
    output: &TextEditOutput,
    rows: &RowMap,
    layers: &mut Layers,
    font: &FontId,
    theme: &EditorTheme,
) {
    let galley = &output.galley;
    let origin = output.galley_pos.x;
    let clip = ui.clip_rect();
    let (y_min, y_max) = (
        clip.top() - output.galley_pos.y,
        clip.bottom() - output.galley_pos.y,
    );
    let first = galley.rows.partition_point(|r| r.rect().bottom() < y_min);
    let gap = inline_gap(ui, font);
    let mut right: Option<f32> = None;
    for (index, row) in galley.rows.iter().enumerate().skip(first) {
        if row.rect().top() > y_max {
            break;
        }
        let line = rows.rows[index].0;
        // Inline-текст стоит после последнего ряда строки.
        if rows.rows.get(index + 1).is_some_and(|next| next.0 == line) {
            continue;
        }
        if let Some(entry) = layers.inline_line(line) {
            let end = origin + row.pos.x + row.size.x + gap;
            let width = inline_width(ui, entry, font, theme.inline_text);
            right = Some(right.map_or(end + width, |r| r.max(end + width)));
        }
    }
    let extent = layers.grow_extent(font, right.map(|r| r - origin));
    if extent > 0.0 {
        ui.expand_to_include_x(origin + extent);
    }
}

/// Прокрутка к строке без каретки. Сдвиг считается в экранных координатах
/// и подаётся `scroll_with_delta` только по вертикали: горизонтальная
/// прокрутка не трогается, а `Top` ставит строку ровно к верху (у
/// `scroll_to_rect` с выравниванием к рамке добавляется `item_spacing`, и он
/// же сдвинул бы горизонталь).
fn scroll_to_line(ui: &Ui, output: &TextEditOutput, rows: &RowMap, request: ScrollRequest) {
    let range = rows.line_rows(request.line.min(rows.last_line()));
    let (Some(first), Some(last)) = (
        output.galley.rows.get(range.start),
        range
            .end
            .checked_sub(1)
            .and_then(|i| output.galley.rows.get(i)),
    ) else {
        return;
    };
    let top = output.galley_pos.y + first.min_y();
    let bottom = output.galley_pos.y + last.max_y();
    let shift = scroll_shift(ui.clip_rect(), top, bottom, request.align);
    if shift != 0.0 && shift.is_finite() {
        ui.scroll_with_delta(vec2(0.0, shift));
    }
}

/// Вертикальный сдвиг прокрутки (экранные точки), ставящий полосу
/// `top..bottom` в видимой области `clip` по `align`. Общий для обоих путей.
pub(crate) fn scroll_shift(clip: Rect, top: f32, bottom: f32, align: LineAlign) -> f32 {
    match align {
        LineAlign::Top => clip.top() - top,
        LineAlign::Center => clip.center().y - (top + bottom) / 2.0,
        // Срезана сверху или выше самой области — верх к верху; срезана
        // снизу — низ к низу; видимую целиком не двигаем.
        LineAlign::IfNeeded if top < clip.top() || bottom - top > clip.height() => clip.top() - top,
        LineAlign::IfNeeded if bottom > clip.bottom() => clip.bottom() - bottom,
        LineAlign::IfNeeded => 0.0,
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
