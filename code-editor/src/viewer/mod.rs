//! Путь [`ViewMode::Virtual`]: просмотр только для чтения без `TextEdit`.
//!
//! Раскладка — O(видимые строки): строка документа = своя галлея, окно
//! держит галлеи показанных строк ([`window`]), лексер идёт от начала
//! документа только до последней нужной строки и хранит состояния разреженно
//! ([`lexer`]). Смещения строк — общий индекс редактора (`line_bytes`,
//! `line_chars`, без аллокации на строку); ширина содержимого — оценка по
//! самой длинной строке в символах, уточняемая шириной разложенных строк
//! (растёт монотонно в пределах документа и вида). Прокрутка —
//! `ScrollArea::show_viewport` высотой `строки × высота ряда`; экранные
//! позиции строк считаются в `f64` от верха видимой области, поэтому
//! соседние строки не «дрожат» и на больших смещениях (точность самой
//! прокрутки egui — `f32`, см. [`crate::EditorConfig::view`]).
//!
//! Кадр выдаёт тот же снимок [`crate::EditorGeometry`], что и путь TextEdit
//! (строка снимка — галлея строки целиком), поэтому hit-test, прокрутка к
//! строке и gutter общие. Мышь и клавиатура — паритет с TextEdit только для
//! чтения ([`input`]); копирование берёт байты документа (`selected_text`),
//! одна копия — в буфер обмена. Поиск по большому документу идёт порциями
//! по кадрам ([`SEARCH_BUDGET`]), кадр не блокируется. AccessKit — узел
//! документа и узлы видимых строк ([`a11y`]). Каретка в фокусе рисуется без
//! мигания: простой не перерисовывается (design.md, Р4.2).

mod a11y;
mod input;
mod lexer;
mod window;

use crate::{
    CodeEditor, EditorHooks, Language, LineAlign, ScrollRequest, SyntaxColors, ViewMode,
    geometry::GeometryLine,
    highlight::{LineSpans, line_job},
    widget::{EditorOutput, GutterRow, Ids, Metrics, gutter_clip, scroll_shift},
};
use egui::{
    Align, Color32, CursorIcon, EventFilter, FontId, Frame, Galley, Layout, Rect, ScrollArea,
    Sense, Stroke, Ui, Vec2, pos2,
    style::ScrollAnimation,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    text_selection::visuals::paint_text_selection,
    vec2,
};
use egui_mods_core::sanitize::clamp_or;
pub(crate) use input::ClickCounter;
use lexer::{LexFront, Lines};
use std::ops::Range;
use std::sync::Arc;
use window::LineWindow;

/// Строк запаса сверху и снизу видимой области, раскладываемых заранее:
/// прокрутка на строку-две не раскладывает ничего.
const OVERSCAN: usize = 2;

/// Байт документа, просматриваемых поиском за кадр. Порция 512 КиБ — меньше
/// миллисекунды точным сравнением и единицы миллисекунд без учёта регистра
/// по Unicode (замер — `docs/IMPLEMENTATION.md`); 4 МиБ — за 8 кадров.
const SEARCH_BUDGET: usize = 512 * 1024;

/// Всё, от чего зависит раскладка строки, кроме её текста.
struct ViewKey {
    language: Language,
    colors: SyntaxColors,
    font: FontId,
    ppp: f32,
    /// Ревизия слоя диапазонов хоста (перекраска `kind`).
    spans_rev: u64,
    /// Проба шрифтов: новая `Arc` — атлас или шрифты сменились (как в кеше
    /// подсветки пути TextEdit).
    probe: Arc<Galley>,
}

/// Откат лексера, заказанный заменами документа между кадрами: замены
/// ревизий `from + 1 ..= to`, первая изменённая строка — `line`.
#[derive(Clone, Copy)]
struct Rollback {
    from: u64,
    to: u64,
    line: usize,
}

/// Состояние пути `Virtual` в [`CodeEditor`].
#[derive(Default)]
pub(crate) struct VirtualView {
    lexer: LexFront,
    window: LineWindow,
    key: Option<ViewKey>,
    /// Ревизия документа, которой соответствуют лексер и окно.
    revision: Option<u64>,
    rollback: Option<Rollback>,
    /// Самая длинная строка ревизии в символах (оценка ширины).
    widest: Option<(u64, usize)>,
    /// Наибольшая ширина разложенной строки, точки.
    laid_out_width: f32,
    /// Прошлый кадр шёл этим путём.
    active: bool,
    /// Счёт кликов нажатия (двойной/тройной клик известен при нажатии).
    clicks: input::ClickCounter,
    /// Якорь выделения двойным/тройным кликом.
    granular: Option<input::GranularDrag>,
    /// Переход к совпадению из UI, ждущий конца прохода поиска
    /// (`true` — назад).
    pending_find: Option<bool>,
    /// Буфер прямоугольников подложек (ёмкость переиспользуется).
    rects: Vec<Rect>,
}

impl VirtualView {
    /// Забыть всё, что зависит от документа (новый документ, язык или
    /// пользовательский лексер).
    pub fn reset(&mut self) {
        let (active, pending_find) = (self.active, self.pending_find);
        *self = Self {
            active,
            // Отложенный F3 — намерение пользователя, а не раскладка:
            // переживает сброс окна и лексера.
            pending_find,
            ..Self::default()
        };
    }

    /// Прошлый кадр шёл путём `Virtual`.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Выделение сменено не мышью по словам/строкам: якорь двойного/тройного
    /// клика забыт.
    pub fn clear_granular(&mut self) {
        self.granular = None;
    }

    /// Входное состояние лексера строки `line` (для проверки класса токена
    /// вне окна раскладки).
    pub fn input_state(
        &mut self,
        line: usize,
        text: &str,
        starts: &[usize],
        language: &Language,
    ) -> crate::LineState {
        self.lexer.state_at(line, Lines { text, starts }, language)
    }

    /// Есть ли что откатывать при замене документа.
    pub fn has_lexed(&self) -> bool {
        self.lexer.is_started() || self.window.len() > 0
    }

    /// Документ заменён на ревизию `revision`, строки с `line` могли
    /// измениться: лексер откатится к ней в следующем кадре.
    pub fn text_replaced(&mut self, revision: u64, line: usize) {
        self.granular = None;
        self.rollback = Some(match self.rollback {
            Some(r) if r.to.wrapping_add(1) == revision => Rollback {
                from: r.from,
                to: revision,
                line: r.line.min(line),
            },
            _ => Rollback {
                from: revision.wrapping_sub(1),
                to: revision,
                line,
            },
        });
    }

    /// Привести лексер и окно к ревизии и виду кадра.
    fn sync(&mut self, revision: u64, key: ViewKey) {
        let rollback = self.rollback.take();
        if self.revision != Some(revision) {
            match rollback {
                Some(r) if Some(r.from) == self.revision && r.to == revision => {
                    self.lexer.rollback(r.line);
                }
                _ => self.lexer.reset(),
            }
            self.window.clear();
            self.widest = None;
            self.laid_out_width = 0.0;
            self.revision = Some(revision);
        }
        let same = self.key.as_ref().is_some_and(|k| {
            k.colors == key.colors
                && k.font == key.font
                && k.ppp == key.ppp
                && k.spans_rev == key.spans_rev
                && Arc::ptr_eq(&k.probe, &key.probe)
        });
        let same_language = self
            .key
            .as_ref()
            .is_some_and(|k| k.language == key.language);
        if !same_language {
            self.lexer.reset();
        }
        if !same || !same_language {
            self.window.clear();
            self.laid_out_width = 0.0;
        }
        self.key = Some(key);
    }
}

/// Вертикальное размещение строк кадра. Позиции считаются в `f64` от верха
/// видимой области: `f32` теряет доли пикселя уже на ~10⁶ точек.
#[derive(Clone, Copy)]
struct Placement {
    /// Экранный верх видимой области.
    screen_top: f32,
    /// Смещение прокрутки (верх видимой области в координатах содержимого).
    view_top: f64,
    row_height: f32,
}

impl Placement {
    /// Экранный верх строки `line`.
    fn y(&self, line: usize) -> f32 {
        self.screen_top + (line as f64 * f64::from(self.row_height) - self.view_top) as f32
    }
}

/// Итог прохода внутри области прокрутки.
struct Pass {
    placement: Placement,
    visible: Range<usize>,
    response: egui::Response,
}

/// Прокрутка, заказанная до кадра.
#[derive(Clone, Copy)]
struct Scroll {
    request: ScrollRequest,
    /// Показ каретки (`goto`, поиск): и по горизонтали, если она за краем.
    caret: bool,
}

impl CodeEditor {
    /// Кадр пути `Virtual` (вызывается из `show` при `read_only`).
    pub(crate) fn show_virtual(
        &mut self,
        ui: &mut Ui,
        ids: &Ids,
        hooks: &mut dyn EditorHooks,
        host_keys: Vec<crate::HostKey>,
    ) -> EditorOutput {
        if !self.viewer.active {
            self.enter_virtual(ui, ids.text);
        }
        let program_changed = std::mem::take(&mut self.replaced);
        let reset_scroll = std::mem::take(&mut self.reset_scroll);
        if self.config.search_enabled {
            self.search_shortcuts(ui, ids);
            if self.search.open {
                self.search_bar(ui, ids);
            }
        }
        self.settle_search(ui);
        // Программная каретка (`goto`, `set_cursor`, поиск) уже в
        // `self.cursor`; прокрутка к ней — только по `goto`/поиску и только
        // если после него не заказана прокрутка к строке (последняя
        // побеждает).
        let reveal = self.pending_cursor.take();
        if reveal.is_some() {
            self.viewer.granular = None;
        }
        let reveal = reveal.filter(|_| self.reveal_cursor).map(|cursor| Scroll {
            request: ScrollRequest {
                line: self.line_column(cursor.primary.index.into()).0,
                align: LineAlign::Center,
            },
            caret: true,
        });
        let scroll = self
            .pending_scroll
            .take()
            .map(|request| Scroll {
                request,
                caret: false,
            })
            .or(reveal);
        let metrics = self.metrics(ui);
        let ppp = ui.pixels_per_point();
        let key = ui.fonts_mut(|fonts| ViewKey {
            language: self.config.language.clone(),
            colors: self.theme.syntax.clone(),
            font: metrics.font.clone(),
            ppp,
            spans_rev: self.spans_rev,
            probe: fonts.layout_no_wrap("|".into(), metrics.font.clone(), Color32::PLACEHOLDER),
        });
        self.viewer.sync(self.revision, key);
        let frame = Frame::new()
            .fill(self.theme.background)
            .stroke(Stroke::new(1.0, self.theme.border))
            .corner_radius(self.theme.corner_radius)
            .inner_margin(6);
        let gutter_fill = self.theme.gutter_background;
        let (gutter, text_rect, pass) = frame
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), metrics.height),
                    Layout::left_to_right(Align::TOP),
                    |ui| {
                        let (gutter, _) = ui.allocate_exact_size(
                            vec2(metrics.gutter_width, metrics.height),
                            Sense::hover(),
                        );
                        if metrics.gutter_width > 0.0 {
                            ui.painter().rect_filled(gutter, 0, gutter_fill);
                        }
                        // Отступ содержимого стиля egui сдвинул бы строки
                        // относительно окна `viewport` (его egui отдаёт без
                        // отступа): окно и рисование разошлись бы.
                        let mut area = ScrollArea::both()
                            .id_salt(ids.scroll)
                            .content_margin(0)
                            .auto_shrink([false, false])
                            .max_height(metrics.height);
                        if reset_scroll {
                            area = area.scroll_offset(Vec2::ZERO);
                        }
                        let scrolled = area.show_viewport(ui, |ui, viewport| {
                            self.virtual_pass(ui, ids, &metrics, viewport, scroll)
                        });
                        (gutter, scrolled.inner_rect, scrolled.inner)
                    },
                )
                .inner
            })
            .inner;
        let Pass {
            placement,
            visible,
            response,
        } = pass;
        let clip = gutter_clip(ui, gutter, text_rect);
        let select = self.gutter_select_widget(ui, ids, clip);
        let painter = ui.painter().with_clip_rect(clip);
        let mut visible_rows = Vec::with_capacity(visible.len());
        let mut breakpoint_clicked = None;
        for line in visible.clone() {
            let row = GutterRow {
                line,
                continuation: false,
                rect: Rect::from_min_size(
                    pos2(gutter.left(), placement.y(line)),
                    vec2(gutter.width(), placement.row_height),
                ),
            };
            if self.gutter_row(ui, ids, &metrics, &painter, clip, &row, line) {
                breakpoint_clicked = Some(line);
            }
            visible_rows.push(row);
        }
        self.gutter_select_apply(ui, ids, select);
        // Новый документ: смещение прокрутки прошлого документа egui ограничит
        // только в конце этого кадра (без перерисовки) — у более короткого
        // документа кадр мог показать пустое окно; ещё один кадр покажет его
        // строки (как у пути TextEdit при смене ревизии).
        if scroll.is_some() || program_changed {
            ui.ctx().request_repaint();
        }
        let symbols = self.symbol_frame(ui, ids, &response, gutter, hooks);
        self.paint_overlay_hook(ui, hooks);
        let mut response = response;
        if program_changed {
            response.mark_changed();
        }
        EditorOutput {
            response,
            text_rect,
            gutter_rect: gutter,
            visible_rows,
            visible_lines: self.geometry.visible_lines(),
            view: ViewMode::Virtual,
            changed: program_changed,
            cursor: self.cursor(),
            breakpoint_clicked,
            invalid_tokens: self.viewer.window.invalid_in(visible),
            edit_refused: std::mem::take(&mut self.edit_refused),
            hovered_symbol: symbols.hovered_symbol,
            hovered_offset: symbols.hovered_offset,
            symbol_clicked: symbols.symbol_clicked,
            symbol_activated: symbols.symbol_activated,
            context: symbols.context,
            invalid_spans: self.links.invalid,
            spans_cleared: std::mem::take(&mut self.links.cleared),
            host_keys,
        }
    }

    /// Переход из пути TextEdit: его раскладка документа и состояние
    /// `TextEdit` (с историей undo — копиями текста) освобождаются. При
    /// возвращении `TextEdit` начнёт с каретки редактора.
    fn enter_virtual(&mut self, ui: &Ui, text_id: egui::Id) {
        self.cache.release();
        self.rows = Default::default();
        ui.data_mut(|d| d.remove::<TextEditState>(text_id));
        self.reset_state = true;
        self.viewer.active = true;
    }

    /// Кадр идёт путём TextEdit: состояние `Virtual` освобождается.
    pub(crate) fn leave_virtual(&mut self) {
        if self.viewer.active {
            self.viewer = Default::default();
        }
    }

    /// Обновить результаты поиска панели: путь TextEdit ищет сразу целиком,
    /// `Virtual` — очередной порцией (кадр не блокируется).
    pub(crate) fn update_search(&mut self) {
        if self.viewer.active {
            self.search.step(&self.text, self.revision, SEARCH_BUDGET);
        } else {
            self.refresh_search();
        }
    }

    /// Переход к совпадению по кнопке/клавише. В `Virtual`, пока проход
    /// поиска не закончен, переход ждёт его конца (кадр не блокируется
    /// полным поиском); иначе — [`CodeEditor::find_next`].
    pub(crate) fn find_ui(&mut self, backwards: bool) {
        if self.viewer.active && !self.search.ready(&self.text, self.revision) {
            self.viewer.pending_find = Some(backwards);
        } else {
            self.find_next(backwards);
        }
    }

    /// Продвинуть поиск, ждущий перехода при закрытой панели, выполнить
    /// переход, когда проход закончен, и попросить кадр, пока он идёт.
    fn settle_search(&mut self, ui: &Ui) {
        let pending = self.viewer.pending_find.is_some();
        let shown = self.config.search_enabled && self.search.open;
        // Панель поиска (она двигает проход) не рисуется — двигаем здесь,
        // иначе ждущий переход и перерисовки не кончились бы никогда.
        if pending && !shown {
            self.update_search();
        }
        if self.search.ready(&self.text, self.revision)
            && let Some(backwards) = self.viewer.pending_find.take()
        {
            self.find_next(backwards);
        }
        if (shown || pending) && self.search.in_progress() {
            ui.ctx().request_repaint();
        }
    }

    /// Содержимое области прокрутки: раскладка окна, ввод, снимок
    /// геометрии, рисование, AccessKit и прокрутка.
    fn virtual_pass(
        &mut self,
        ui: &mut Ui,
        ids: &Ids,
        metrics: &Metrics,
        viewport: Rect,
        scroll: Option<Scroll>,
    ) -> Pass {
        // Высота ряда — как у разложенной строки (проба шрифта), а не
        // `Fonts::row_height`: раскладка округляет ряд к пикселям, и только
        // так строки встают туда же, где их ставит склейка пути TextEdit.
        let row_height = self
            .viewer
            .key
            .as_ref()
            .map_or(1.0, |key| key.probe.rect.height())
            .max(1.0);
        let digit = ui.fonts_mut(|f| f.glyph_width(&metrics.font, '0'));
        let lines = self.line_count();
        let origin = ui.max_rect().min;
        let placement = Placement {
            // Одна потеря точности на кадр, общая для всех строк.
            screen_top: origin.y + viewport.min.y,
            view_top: f64::from(viewport.min.y),
            row_height,
        };
        let row = f64::from(row_height);
        let first = ((f64::from(viewport.min.y) / row).floor().max(0.0) as usize).min(lines);
        let end = ((f64::from(viewport.max.y) / row).ceil().max(0.0) as usize).clamp(first, lines);
        let visible = first..end;
        self.viewer.window.begin_frame();
        self.layout_window(
            ui,
            &metrics.font,
            first.saturating_sub(OVERSCAN)..(end + OVERSCAN).min(lines),
        );
        let mut width = (self.widest_chars() as f32 * digit).max(self.viewer.laid_out_width);
        if self.layers.has_inline() {
            width = width.max(self.inline_extent(ui, &metrics.font, visible.clone()));
        }
        let content = vec2(width, lines as f32 * row_height);
        ui.set_min_size(content);

        let clip = ui.clip_rect();
        let frame = input::Frame {
            font: &metrics.font,
            screen_top: placement.screen_top,
            view_top: placement.view_top,
            row_height,
            origin_x: origin.x,
            clip,
            viewport,
            content,
        };
        let response = ui.interact(clip, ids.text, Sense::click_and_drag());
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        self.viewer.clicks.observe(ui);
        let before = self.cursor;
        // Клавиатура — как у TextEdit, до мыши; стрелки остаются у
        // редактора, Tab и Esc — у egui (переход фокуса, снятие фокуса).
        let mut keys = input::Keys::default();
        if ui.memory(|m| m.has_focus(ids.text)) {
            // Esc и Tab, зарезервированные хостом, фокус не снимают и не уводят.
            let filter = crate::host_keys::host_filter(
                &self.config.host_keys,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: false,
                    escape: false,
                },
            );
            ui.memory_mut(|m| m.set_focus_lock_filter(ids.text, filter));
            keys = self.keyboard(ui, &frame, filter);
        }
        // Правая кнопка открывает меню и выделения не меняет.
        let secondary = self.secondary_gesture(ui, &response);
        let dragging = ui.ctx().is_being_dragged(ids.text) && !secondary;
        // Двойной клик по ссылке-символу не выделяет слово.
        let word_suppressed = self.link_double_click(ui, &response);
        if let Some(pos) = response.interact_pointer_pos()
            && let Some(pointer) = self.cursor_at(ui, &frame, pos)
        {
            let interacted = !word_suppressed
                && !secondary
                && self.pointer_interaction(ui, &response, pointer, dragging);
            if interacted || word_suppressed || secondary || response.clicked() {
                response.request_focus();
            }
        }
        if dragging {
            self.autoscroll(ui, &frame);
        }
        // Каретка, сдвинутая клавиатурой, побеждает прокрутку, заказанную
        // до кадра (клавиша нажата позже).
        let scroll = if keys.moved {
            self.follow_caret(ui, &frame, before, &keys);
            None
        } else {
            scroll
        };
        if let Some(scroll) = scroll {
            self.apply_scroll(ui, &frame, scroll);
        }

        let mut geometry = std::mem::take(&mut self.geometry);
        geometry.begin(clip, self.text.len());
        for line in visible.clone() {
            let galley = self.line_galley(ui, &metrics.font, line);
            let start = self.line_bytes[line];
            let end = self
                .line_bytes
                .get(line + 1)
                .copied()
                .unwrap_or(self.text.len());
            let full = &self.text[start..end];
            let content = full.strip_suffix('\n').unwrap_or(full);
            let content = content.strip_suffix('\r').unwrap_or(content);
            geometry.push(GeometryLine {
                line,
                start,
                content_end: start + content.len(),
                end,
                newline: full.ends_with('\n'),
                rows: 0..galley.rows.len(),
                galley,
                text_start: 0,
                origin: pos2(origin.x, placement.y(line)),
                chars: Default::default(),
            });
        }
        self.geometry = geometry;
        // Вытеснение — после всех раскладок кадра (мышь и клавиатура могли
        // разложить строки вне окна).
        self.viewer.window.evict(visible.len() + 2 * OVERSCAN);

        self.paint_window(ui, &response, &frame);
        self.publish_accesskit(ui, ids.text, clip);
        Pass {
            placement,
            visible,
            response,
        }
    }

    /// Прокрутка к строке (`scroll_to_line`) или к каретке (`goto`, поиск):
    /// по вертикали — по `align`, каретка за краем по горизонтали — в центр
    /// (как `scroll_to_rect` TextEdit).
    fn apply_scroll(&mut self, ui: &Ui, frame: &input::Frame<'_>, scroll: Scroll) {
        let lines = self.line_count();
        let line = scroll.request.line.min(lines - 1);
        let top =
            frame.screen_top + (line as f64 * f64::from(frame.row_height) - frame.view_top) as f32;
        let dy = scroll_shift(
            frame.clip,
            top,
            top + frame.row_height,
            scroll.request.align,
        );
        let mut dx = 0.0;
        if scroll.caret {
            let caret = self.caret_rect(ui, frame, self.cursor.primary.index.0);
            // Полточки допуска: начало строки и край области могут
            // разойтись на долю пикселя.
            if caret.left() < frame.clip.left() - 0.5 || caret.left() > frame.clip.right() {
                dx = frame.clip.center().x - caret.left();
            }
        }
        let delta = frame.reachable(vec2(dx, dy));
        if delta != Vec2::ZERO && delta.is_finite() {
            ui.scroll_with_delta(delta);
        }
    }

    /// Показать каретку после клавиатуры: PageUp/PageDown сдвигают вид на
    /// столько же строк (каретка остаётся на месте экрана, если была
    /// видна); иначе — минимальная прокрутка, как `scroll_to_rect(.., None)`
    /// у TextEdit. Сдвиг считается от текущего вида и подаётся один раз
    /// за событие, поэтому запаздывание прокрутки egui на кадр-два его не
    /// накапливает (повтор клавиши в следующем кадре видит уже новый вид или
    /// цель анимации).
    fn follow_caret(
        &mut self,
        ui: &Ui,
        frame: &input::Frame<'_>,
        before: CCursorRange,
        keys: &input::Keys,
    ) {
        let clip = frame.clip;
        let visible = |rect: Rect| clip.y_range().contains(rect.center().y);
        let was_visible = visible(self.caret_rect(ui, frame, before.primary.index.0));
        let caret = self.caret_rect(ui, frame, self.cursor.primary.index.0);
        let mut delta = Vec2::ZERO;
        match keys.page_shift {
            Some(shift) if was_visible => {
                // Каретка уезжает вместе с видом; другие клавиши того же
                // кадра (↓ после PageDown) могли увести её за край —
                // тогда ещё минимальный сдвиг.
                delta.y = -shift;
                delta.y += scroll_shift(
                    clip,
                    caret.top() + delta.y,
                    caret.bottom() + delta.y,
                    LineAlign::IfNeeded,
                );
            }
            _ => {
                delta.y = scroll_shift(clip, caret.top(), caret.bottom(), LineAlign::IfNeeded);
            }
        }
        if caret.left() < clip.left() - 0.5 {
            delta.x = clip.left() - caret.left();
        } else if caret.left() > clip.right() - 1.0 {
            delta.x = clip.right() - 1.0 - caret.left();
        }
        let delta = frame.reachable(delta);
        if delta != Vec2::ZERO && delta.is_finite() {
            ui.scroll_with_delta(delta);
            ui.ctx().request_repaint();
        }
    }

    /// Автопрокрутка во время drag за краем области: скорость растёт с
    /// расстоянием до края, сдвиг за кадр = скорость × `stable_dt` и
    /// применяется без анимации. Сдвиги складываются, а не пересчитываются
    /// от вида кадра, поэтому запаздывание прокрутки egui на кадр-два не
    /// даёт ни рывка, ни перелёта; выделение следует за указателем по
    /// вычисленной позиции строки. Кадры просим, только пока прокручивать
    /// есть куда (у края документа — ни одной лишней перерисовки).
    fn autoscroll(&self, ui: &Ui, frame: &input::Frame<'_>) {
        let (viewport, content) = (frame.viewport, frame.content);
        let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        if !pointer.x.is_finite() || !pointer.y.is_finite() {
            return;
        }
        let dt = clamp_or(ui.input(|i| i.stable_dt), 0.0, 0.1, 1.0 / 60.0);
        let row = frame.row_height;
        let speed = |over: f32| (row * 4.0 + over * 12.0).min(row * 240.0);
        let clip = frame.clip;
        let mut delta = Vec2::ZERO;
        if pointer.y < clip.top() && viewport.min.y > 0.0 {
            delta.y = speed(clip.top() - pointer.y) * dt;
        } else if pointer.y > clip.bottom() && viewport.max.y < content.y {
            delta.y = -speed(pointer.y - clip.bottom()) * dt;
        }
        if pointer.x < clip.left() && viewport.min.x > 0.0 {
            delta.x = speed(clip.left() - pointer.x) * dt;
        } else if pointer.x > clip.right() && viewport.max.x < content.x {
            delta.x = -speed(pointer.x - clip.right()) * dt;
        }
        if delta != Vec2::ZERO && delta.is_finite() {
            ui.scroll_with_delta_animation(delta, ScrollAnimation::none());
            ui.ctx().request_repaint();
        }
    }

    /// Разложить строки `range`, которых нет в окне: каждую непрерывную серию
    /// — от входного состояния её первой строки.
    fn layout_window(&mut self, ui: &Ui, font: &FontId, range: Range<usize>) {
        let lines = Lines {
            text: &self.text,
            starts: &self.line_bytes,
        };
        let view = &mut self.viewer;
        let language = &self.config.language;
        let colors = &self.theme.syntax;
        let spans = &self.spans;
        let mut line = range.start;
        let mut jobs = Vec::new();
        while line < range.end {
            if view.window.get(line).is_some() {
                line += 1;
                continue;
            }
            let mut state = view.lexer.state_at(line, lines, language);
            while line < range.end && !view.window.contains(line) {
                let text = lines.get(line);
                let line_spans = LineSpans::new(spans, lines.starts[line], text.len());
                let (job, output, invalid) =
                    line_job(text, state, language, colors, font, line_spans);
                view.lexer.note(line, output);
                state = output;
                jobs.push((line, job, invalid));
                line += 1;
            }
        }
        if jobs.is_empty() {
            return;
        }
        ui.fonts_mut(|fonts| {
            for (line, job, invalid) in jobs {
                let galley = fonts.layout_job(job);
                view.laid_out_width = view.laid_out_width.max(galley.rect.width());
                view.window.insert(line, galley, invalid);
            }
        });
    }

    /// Слои кадра снизу вверх, как у TextEdit: строка каретки, совпадения
    /// поиска, выделение (внутри галлей строк — `paint_text_selection`
    /// egui, как у TextEdit), текст, каретка. Выделение и каретка — только в
    /// фокусе (как у TextEdit); подсказка — в пустом документе.
    fn paint_window(&mut self, ui: &Ui, response: &egui::Response, frame: &input::Frame<'_>) {
        let clip = frame.clip;
        let painter = ui.painter().with_clip_rect(clip);
        let focused = response.has_focus();
        let caret = focused.then(|| self.caret_rect(ui, frame, self.cursor.primary.index.0));
        // Слои под текстом, снизу вверх: фон строк хоста, строка каретки,
        // диапазоны хоста, совпадения поиска, вхождения.
        let mut shapes = Vec::new();
        self.line_highlight_shapes(&mut shapes);
        painter.extend(shapes.drain(..));
        if self.config.highlight_current_line
            && let Some(caret) = caret
        {
            let band = Rect::from_x_y_ranges(clip.x_range(), caret.y_range());
            painter.rect_filled(band, 0, self.theme.current_line);
        }
        self.range_highlight_shapes(&mut shapes);
        painter.extend(shapes.drain(..));
        if self.config.search_enabled && self.search.open {
            self.paint_matches(&painter);
        }
        self.occurrence_shapes(ui, focused, &mut shapes);
        painter.extend(shapes);
        let selection = self.clamped_selection().filter(|_| focused);
        let mut visuals = None;
        if selection.is_some() {
            let mut v = ui.visuals().clone();
            v.selection.bg_fill = self.theme.selection;
            v.selection.stroke = Stroke::new(1.0, self.theme.syntax.plain);
            visuals = Some(v);
        }
        for line in &self.geometry.lines {
            let mut galley = line.galley.clone();
            if let (Some([min, max]), Some(visuals)) = (selection, visuals.as_ref()) {
                let first = self.line_chars[line.line];
                let len = self.line_len_chars(line.line);
                let local = |at: usize| at.clamp(first, first + len) - first;
                let (a, b) = (local(min), local(max));
                if a < b {
                    let range = CCursorRange::two(CCursor::new(a), CCursor::new(b));
                    paint_text_selection(&mut galley, visuals, &range, None);
                }
                // Выделенный разрыв строки — полоса в полвысоты ряда за
                // концом строки, как у TextEdit.
                let newline = first + len;
                if line.newline && min <= newline && newline < max {
                    let row = &galley.rows[0];
                    let x = line.origin.x + row.pos.x + row.size.x;
                    let y = line.origin.y + row.min_y();
                    let rect =
                        Rect::from_min_size(pos2(x, y), vec2(row.height() * 0.5, row.height()));
                    painter.rect_filled(rect, 0, visuals.selection.bg_fill);
                }
            }
            painter.galley(line.origin, galley, self.theme.syntax.plain);
        }
        self.paint_inline(ui, frame.font);
        if self.text.is_empty()
            && let Some(hint) = &self.config.hint_text
            && let Some(line) = self.geometry.lines.first()
        {
            let color = ui.visuals().weak_text_color();
            let galley = ui.fonts_mut(|f| {
                f.layout(
                    hint.clone(),
                    frame.font.clone(),
                    color,
                    clip.width().max(1.0),
                )
            });
            painter.galley(line.origin, galley, color);
        }
        if let Some(caret) = caret {
            painter.line_segment(
                [caret.left_top(), caret.left_bottom()],
                Stroke::new(1.5, self.theme.cursor),
            );
        }
    }

    /// Выделение `[начало, конец)` в символах, если оно не пусто.
    fn clamped_selection(&self) -> Option<[usize; 2]> {
        let [a, b] = self.cursor.sorted_cursors();
        let total = self.total_chars();
        let (a, b) = (a.index.0.min(total), b.index.0.min(total));
        (a < b).then_some([a, b])
    }

    /// Подложки совпадений поиска в видимых строках (как у TextEdit — по
    /// рядам, до края ряда у совпадения через разрыв строки).
    fn paint_matches(&mut self, painter: &egui::Painter) {
        let (Some(first), Some(last)) = (self.geometry.lines.first(), self.geometry.lines.last())
        else {
            return;
        };
        let (a, b) = (first.start, last.end);
        let matches = self.search.matches();
        let from = matches.partition_point(|range| range.end <= a);
        let mut rects = std::mem::take(&mut self.viewer.rects);
        for range in &matches[from..] {
            if range.start >= b {
                break;
            }
            self.geometry.range_rects(range.clone(), &mut rects);
            for &rect in &rects {
                painter.rect_filled(rect, 0, self.theme.search_match);
            }
        }
        self.viewer.rects = rects;
    }

    /// Ширина содержимого под inline-текст видимых строк (от начала
    /// содержимого): правый край самого длинного видимого inline-текста,
    /// растёт монотонно в пределах документа, слоя и шрифта.
    fn inline_extent(&mut self, ui: &Ui, font: &FontId, visible: Range<usize>) -> f32 {
        let gap = crate::layers::inline_gap(ui, font);
        let mut right: Option<f32> = None;
        for line in visible {
            let (Some(entry), Some(galley)) =
                (self.layers.inline_line(line), self.viewer.window.get(line))
            else {
                continue;
            };
            let Some(row) = galley.rows.last() else {
                continue;
            };
            let end = row.pos.x + row.size.x + gap;
            let width = crate::layers::inline_width(ui, entry, font, self.theme.inline_text);
            right = Some(right.map_or(end + width, |r| r.max(end + width)));
        }
        self.layers.grow_extent(font, right)
    }

    /// Самая длинная строка документа в символах (с `\n`); считается раз
    /// на ревизию по индексу строк — O(число строк), без обхода текста.
    fn widest_chars(&mut self) -> usize {
        if let Some((revision, chars)) = self.viewer.widest
            && revision == self.revision
        {
            return chars;
        }
        let tail = self.text[self.line_bytes.last().copied().unwrap_or(0)..]
            .chars()
            .count();
        let widest = self
            .line_chars
            .windows(2)
            .map(|w| w[1] - w[0])
            .chain([tail])
            .max()
            .unwrap_or(0);
        self.viewer.widest = Some((self.revision, widest));
        widest
    }
}
