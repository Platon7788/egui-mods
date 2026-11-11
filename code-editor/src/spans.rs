//! Семантический слой хоста: диапазоны документа с символами, события
//! наведения/клика/активации, подсказка символа и контекстное меню.
//!
//! Слой — данные хоста по байтам документа ([`CodeEditor::set_spans`]):
//! лексер не знает номера строки, а печатающий декомпилятор знает абсолютные
//! смещения каждого имени. Один и тот же слой несёт перекраску (`kind`),
//! события и подсказки. Всё выключено, пока слой пуст и хуки не заданы:
//! кадр тогда делает одну проверку пустоты слоя.
//!
//! Работает в обоих путях ([`crate::ViewMode`]): события строятся по снимку
//! геометрии кадра ([`crate::EditorGeometry`]), а не по внутренностям пути.

use crate::{CodeEditor, TokenKind, viewer::ClickCounter, widget::Ids};
use egui::{
    Button, CursorIcon, Event, Key, Modifiers, PointerButton, PopupCloseBehavior, Pos2, Rect,
    Response, SetOpenCommand, Stroke, Ui, pos2,
    text::{CCursor, CCursorRange},
};
pub use egui_hint::Hint;
use egui_hint::{HintAt, HintCache, HoverDelay};
use std::ops::Range;

/// Идентификатор символа хоста: что именно под указателем (имя, адрес,
/// переменная). Смысл — у хоста; редактор только сравнивает на равенство
/// (подсветка вхождений, кэш подсказки, события).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(pub u64);

/// Диапазон документа с семантикой хоста. Данные, не событие: поля открыты.
///
/// `range` — байты документа (как у [`CodeEditor::edit`] и
/// [`crate::SearchState::matches`]); многострочные диапазоны допустимы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticSpan {
    /// Байты документа; границы — на границах символов `char`.
    pub range: Range<usize>,
    /// Символ: события наведения/клика, подсказка. `None` — диапазон
    /// только красит или оформляет.
    pub symbol: Option<SymbolId>,
    /// Перекраска поверх лексера (цвет — `EditorTheme::syntax`).
    pub kind: Option<TokenKind>,
    /// Ссылка: рука, подчёркивание и активация двойным кликом и Enter.
    /// Активация и события требуют `symbol`; без него диапазон-ссылка только
    /// подчёркивается.
    pub link: bool,
}

impl SemanticSpan {
    /// Символ без оформления: события и подсказка.
    #[must_use]
    pub fn symbol(range: Range<usize>, id: SymbolId) -> Self {
        Self {
            range,
            symbol: Some(id),
            kind: None,
            link: false,
        }
    }

    /// Символ-ссылка: как [`SemanticSpan::symbol`], плюс рука, подчёркивание
    /// и активация.
    #[must_use]
    pub fn link(range: Range<usize>, id: SymbolId) -> Self {
        Self {
            link: true,
            ..Self::symbol(range, id)
        }
    }

    /// Только перекраска классом токена.
    #[must_use]
    pub fn styled(range: Range<usize>, kind: TokenKind) -> Self {
        Self {
            range,
            symbol: None,
            kind: Some(kind),
            link: false,
        }
    }

    /// Добавить перекраску.
    #[must_use]
    pub fn with_kind(mut self, kind: TokenKind) -> Self {
        self.kind = Some(kind);
        self
    }
}

/// Когда подчёркивать ссылки-символы ([`SemanticSpan::link`]) цветом
/// [`crate::EditorTheme::symbol_link`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnderlineMode {
    /// Никогда.
    Never,
    /// Ссылка под указателем.
    #[default]
    Hover,
    /// Все видимые ссылки.
    Always,
}

/// Как символ был активирован.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Activation {
    /// Одинарный клик (отпускание без перетаскивания).
    Click,
    /// Двойной клик по ссылке ([`crate::EditorConfig::activate_on_double_click`]).
    DoubleClick,
    /// Enter при каретке в ссылке (только в режиме чтения).
    Enter,
}

/// Событие по символу хоста.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SymbolEvent {
    /// Символ диапазона.
    pub symbol: SymbolId,
    /// Байты диапазона символа.
    pub range: Range<usize>,
    /// Модификаторы на момент события.
    pub modifiers: Modifiers,
    /// Способ.
    pub via: Activation,
}

/// Что было под указателем при правом клике или у каретки при открытии меню
/// с клавиатуры — Menu / Shift+F10 ([`EditorOutput::context`] и
/// [`EditorHooks::context_menu`]).
///
/// [`EditorOutput::context`]: crate::EditorOutput::context
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ContextTarget {
    /// Экранная точка клика; у меню с клавиатуры — левый низ каретки (левый
    /// верх области текста, если каретка не видна).
    pub pos: Pos2,
    /// Начало символа под точкой; `None` над пустым местом (правее текста
    /// строки, gutter, ниже документа).
    pub offset: Option<usize>,
    /// Логическая строка на высоте клика (у gutter тоже); `None` ниже
    /// последней строки.
    pub line: Option<usize>,
    /// Символ диапазона под точкой.
    pub symbol: Option<(SymbolId, Range<usize>)>,
    /// Непустое выделение (байты документа) на момент клика; правый клик
    /// его не сбрасывает.
    pub selection: Option<Range<usize>>,
    /// Клик по gutter (номера строк и маркеры), а не по тексту.
    pub in_gutter: bool,
}

/// Колбэки хоста: все методы с умолчаниями, `()` — без хуков.
pub trait EditorHooks {
    /// Заполнить подсказку символа под указателем (после задержки
    /// [`crate::EditorConfig::hint_delay`]); `false` — подсказки нет. Вызывается
    /// один раз на символ, пока слой диапазонов и текст не менялись: результат
    /// (в том числе «нет») запоминается. `range` — диапазон, над которым
    /// наведён указатель.
    #[doc(alias = "hint_for")]
    fn symbol_hint(&mut self, symbol: SymbolId, range: Range<usize>, out: &mut Hint) -> bool {
        let _ = (symbol, range, out);
        false
    }

    /// Рисование хоста поверх текста и подчёркиваний ссылок, под
    /// всплывающими слоями: `painter` обрезан областью текста,
    /// `geometry` — снимок видимых строк этого кадра (координаты символов,
    /// диапазонов, строк). Вызывается один раз за кадр в обоих путях
    /// ([`crate::ViewMode`]); без видимых строк — не вызывается. Каретка
    /// пути `TextEdit` рисуется самим `TextEdit` до хука, каретка `Virtual`
    /// — тоже до него: хук ложится поверх каретки.
    fn paint_overlay(&mut self, painter: &egui::Painter, geometry: &crate::EditorGeometry) {
        let _ = (painter, geometry);
    }

    /// Содержимое контекстного меню ([`crate::EditorConfig::context_menu`]):
    /// вызывается каждый кадр, пока меню открыто, внутри панели в скине
    /// [`crate::EditorTheme::overlay`]. Меню закрывается выбором пункта,
    /// кликом снаружи и Esc.
    fn context_menu(&mut self, ui: &mut Ui, target: &ContextTarget) {
        let _ = (ui, target);
    }

    /// Рисует ли [`EditorHooks::context_menu`] пункты: от этого зависит, нужен
    /// ли разделитель между встроенными пунктами («Копировать», «Копировать
    /// строку», «Выделить всё») и пунктами хоста. По умолчанию `true`;
    /// хук, не добавляющий пунктов (например, только `symbol_hint`), может
    /// вернуть `false`, чтобы меню не кончалось разделителем.
    fn has_context_menu(&self) -> bool {
        true
    }
}

impl EditorHooks for () {
    fn has_context_menu(&self) -> bool {
        false
    }
}

/// Встроенный пункт контекстного меню, выбранный в кадре.
#[derive(Clone, Copy)]
enum MenuAction {
    Copy,
    CopyLine,
    SelectAll,
}

/// Результат работы слоя в кадре; копируется в `EditorOutput`.
#[derive(Default)]
pub(crate) struct SymbolOutput {
    pub hovered_symbol: Option<(SymbolId, Range<usize>)>,
    pub hovered_offset: Option<usize>,
    pub symbol_clicked: Option<SymbolEvent>,
    pub symbol_activated: Option<SymbolEvent>,
    pub context: Option<ContextTarget>,
}

/// Состояние слоя между кадрами.
#[derive(Default)]
pub(crate) struct LinkState {
    clicks: ClickCounter,
    delay: HoverDelay<SymbolId>,
    hints: HintCache<SymbolId>,
    /// Открытое контекстное меню: цель, ради которой оно открыто.
    menu: Option<ContextTarget>,
    /// Активация этого кадра, найденная до показа (Enter, двойной клик).
    activation: Option<SymbolEvent>,
    /// Слой очищен правкой после прошлого `show`.
    pub cleared: bool,
    /// Сколько диапазонов отброшено последним `set_spans`.
    pub invalid: usize,
    rects: Vec<Rect>,
}

/// Диапазон слоя, содержащий байт `offset`.
fn span_at(spans: &[SemanticSpan], offset: usize) -> Option<&SemanticSpan> {
    let index = spans.partition_point(|s| s.range.start <= offset);
    spans[..index].last().filter(|span| offset < span.range.end)
}

/// Символ диапазона слоя, содержащего байт `offset`.
pub(crate) fn symbol_at(spans: &[SemanticSpan], offset: usize) -> Option<SymbolId> {
    span_at(spans, offset)?.symbol
}

impl CodeEditor {
    /// Заменить слой диапазонов хоста; возвращает число отброшенных
    /// диапазонов.
    ///
    /// Слой сортируется по началу (стабильно). Отбрасываются: пустые,
    /// выходящие за документ, с границей внутри символа `char` и
    /// пересекающие уже принятый диапазон (побеждает первый **после
    /// сортировки**, то есть с меньшим началом; при равном начале — первый во
    /// входе). Многострочные
    /// диапазоны допустимы. Число отброшенных остаётся в
    /// [`crate::EditorOutput::invalid_spans`].
    ///
    /// Слой живёт до правки текста: любая правка в editable-режиме,
    /// [`CodeEditor::set_text`] и [`CodeEditor::load_text`] его очищают
    /// ([`crate::EditorOutput::spans_cleared`]); хост подаёт слой заново по
    /// [`CodeEditor::revision`]. Перекраска `kind` в пути `TextEdit`
    /// перекладывает только строки с изменившимися диапазонами, в
    /// [`crate::ViewMode::Virtual`] — окно видимых строк; на очень большом
    /// документе с перекраской многих строк предпочтителен `Virtual`.
    #[doc(alias = "set_symbols")]
    pub fn set_spans(&mut self, mut spans: Vec<SemanticSpan>) -> usize {
        spans.sort_by_key(|span| span.range.start);
        let total = spans.len();
        let mut end = 0;
        spans.retain(|span| {
            let ok = span.range.start < span.range.end
                && span.range.start >= end
                && span.range.end <= self.text.len()
                && self.text.is_char_boundary(span.range.start)
                && self.text.is_char_boundary(span.range.end);
            if ok {
                end = span.range.end;
            }
            ok
        });
        let dropped = total - spans.len();
        self.links.invalid = dropped;
        if spans != self.spans {
            self.spans = spans;
            self.layers_changed();
        }
        dropped
    }

    /// Слой диапазонов хоста (отсортирован по началу, без пересечений).
    #[must_use]
    pub fn spans(&self) -> &[SemanticSpan] {
        &self.spans
    }

    /// Счётчик ревизии слоя: растёт при каждом изменении слоя (в том числе
    /// при очистке правкой); с переполнением по модулю 2^64.
    #[must_use]
    pub fn spans_revision(&self) -> u64 {
        self.spans_rev
    }

    /// Диапазон слоя, содержащий байт `offset`.
    #[must_use]
    pub fn span_at(&self, offset: usize) -> Option<&SemanticSpan> {
        span_at(&self.spans, offset)
    }

    /// Символ под кареткой: диапазон с `symbol`, внутри которого стоит
    /// каретка или сразу за концом которого она стоит (клик по правой
    /// половине последней буквы имени ставит её именно туда).
    #[must_use]
    pub fn symbol_at_cursor(&self) -> Option<(SymbolId, Range<usize>)> {
        let span = self.span_near_cursor()?;
        span.symbol.map(|symbol| (symbol, span.range.clone()))
    }

    fn span_near_cursor(&self) -> Option<&SemanticSpan> {
        if self.spans.is_empty() {
            return None;
        }
        let caret = self.char_byte(self.cursor.primary.index.into());
        span_at(&self.spans, caret)
            .or_else(|| caret.checked_sub(1).and_then(|at| span_at(&self.spans, at)))
    }

    /// Слой или текст изменились: перекраска, подсказки и отсчёт наведения
    /// теряют силу.
    fn layers_changed(&mut self) {
        self.spans_rev = self.spans_rev.wrapping_add(1);
        self.links.hints.clear();
        self.links.delay.reset();
    }

    /// Очистить слой правкой текста; сообщается следующим `show`.
    pub(crate) fn clear_spans(&mut self) {
        self.links.invalid = 0;
        if !self.spans.is_empty() {
            self.spans.clear();
            self.links.cleared = true;
            self.layers_changed();
        }
    }

    /// Начало кадра: счёт кликов и активация Enter. Слой пуст — ничего.
    pub(crate) fn begin_links(&mut self, ui: &Ui, ids: &Ids) {
        self.links.activation = None;
        if self.spans.is_empty() {
            return;
        }
        if self.config.activate_on_double_click {
            self.links.clicks.observe(ui);
        }
        if !self.config.read_only || !ui.memory(|m| m.has_focus(ids.text)) {
            return;
        }
        let Some(span) = self
            .span_near_cursor()
            .filter(|span| span.link && span.symbol.is_some())
        else {
            return;
        };
        let (symbol, range) = (span.symbol.expect("проверено"), span.range.clone());
        // Enter поглощается только над ссылкой; иначе остаётся у виджета.
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.links.activation = Some(SymbolEvent {
                symbol,
                range,
                modifiers: ui.input(|i| i.modifiers),
                via: Activation::Enter,
            });
        }
    }

    /// Ссылка-символ под экранной точкой по снимку геометрии прошлого кадра.
    fn link_at(&self, pos: Pos2) -> Option<(SymbolId, Range<usize>)> {
        let span = span_at(&self.spans, self.geometry.char_at(pos)?)?;
        span.link
            .then(|| span.symbol.map(|symbol| (symbol, span.range.clone())))?
    }

    /// Двойной клик по ссылке: выделение слова подавить (`true`) и
    /// запомнить активацию. Нажатие второго клика известно уже при нажатии
    /// (TextEdit выделяет слово тогда же), событие приходит при отпускании
    /// (`Response::double_clicked`); точка — по снимку геометрии прошлого
    /// кадра. Слой пуст или опция выключена — `false`.
    pub(crate) fn link_double_click(&mut self, ui: &Ui, response: &Response) -> bool {
        if !self.config.activate_on_double_click || self.spans.is_empty() {
            return false;
        }
        let Some((count, pos)) = self.links.clicks.last_press() else {
            return false;
        };
        let pressed = ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        let double = response.double_clicked();
        if !(double || (pressed && count >= 2)) {
            return false;
        }
        let Some((symbol, range)) = self.link_at(pos) else {
            return false;
        };
        if double {
            self.links.activation = Some(SymbolEvent {
                symbol,
                range,
                modifiers: ui.input(|i| i.modifiers),
                via: Activation::DoubleClick,
            });
        }
        true
    }

    /// События слоя, подсказка, меню и подчёркивание кадра — по свежему
    /// снимку геометрии, общему для обоих путей.
    pub(crate) fn symbol_frame(
        &mut self,
        ui: &mut Ui,
        ids: &Ids,
        response: &Response,
        gutter: Rect,
        hooks: &mut dyn EditorHooks,
    ) -> SymbolOutput {
        let mut out = SymbolOutput {
            symbol_activated: self.links.activation.take(),
            ..SymbolOutput::default()
        };
        let clip = self.geometry.text_clip();
        let layered = !self.spans.is_empty();
        let pointer = ui.input(|i| i.pointer.latest_pos());
        // Слои поверх (меню, окна) перекрывают текст; при перетаскивании
        // (выделение, прокрутка) наведения нет.
        let over_text = pointer.filter(|_| {
            layered && ui.ctx().dragged_id().is_none() && ui.rect_contains_pointer(clip)
        });
        let hovered = over_text.and_then(|pos| self.geometry.char_at(pos));
        out.hovered_offset = hovered;
        let span = hovered.and_then(|offset| span_at(&self.spans, offset));
        let hovered_link = span.filter(|s| s.link).map(|s| s.range.clone());
        out.hovered_symbol = span.and_then(|s| s.symbol.map(|id| (id, s.range.clone())));
        if hovered_link.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if layered && response.clicked() && out.symbol_activated.is_none() {
            let pos = ui.input(|i| i.pointer.interact_pos());
            if let Some(pos) = pos
                && let Some(span) = self
                    .geometry
                    .char_at(pos)
                    .and_then(|offset| span_at(&self.spans, offset))
                && let Some(symbol) = span.symbol
            {
                out.symbol_clicked = Some(SymbolEvent {
                    symbol,
                    range: span.range.clone(),
                    modifiers: ui.input(|i| i.modifiers),
                    via: Activation::Click,
                });
            }
        }
        out.context = self
            .context_target(ui, gutter)
            .or_else(|| self.keyboard_context(ui, ids));
        self.context_menu(ui, ids, &out, hooks);
        if layered {
            self.symbol_hint(ui, ids, &out, hooks);
            self.paint_underlines(ui, hovered_link);
        }
        out
    }

    /// Цель правого клика этого кадра: текст или gutter (если указатель
    /// действительно над ними, а не над слоем поверх).
    fn context_target(&self, ui: &Ui, gutter: Rect) -> Option<ContextTarget> {
        if !ui.input(|i| i.pointer.button_clicked(PointerButton::Secondary)) {
            return None;
        }
        let pos = ui.input(|i| i.pointer.latest_pos())?;
        let clip = self.geometry.text_clip();
        let in_gutter = gutter.contains(pos) && ui.rect_contains_pointer(gutter);
        if !in_gutter && !(clip.contains(pos) && ui.rect_contains_pointer(clip)) {
            return None;
        }
        let offset = (!in_gutter).then(|| self.geometry.char_at(pos)).flatten();
        Some(ContextTarget {
            pos,
            offset,
            line: self.geometry.line_at_y(pos.y),
            symbol: offset
                .and_then(|o| span_at(&self.spans, o))
                .and_then(|s| s.symbol.map(|id| (id, s.range.clone()))),
            selection: self.selection_bytes(),
            in_gutter,
        })
    }

    /// Непустое выделение в байтах документа.
    fn selection_bytes(&self) -> Option<Range<usize>> {
        let [a, b] = self.cursor.sorted_cursors();
        (a.index != b.index).then(|| self.char_byte(a.index.into())..self.char_byte(b.index.into()))
    }

    /// Меню с клавиатуры (Menu / Shift+F10) у каретки: клавиши забираются,
    /// только когда меню включено ([`crate::EditorConfig::context_menu`]) и
    /// у редактора фокус. Работает и в режиме только чтения — это
    /// единственный способ открыть меню без мыши.
    fn keyboard_context(&self, ui: &Ui, ids: &Ids) -> Option<ContextTarget> {
        if !self.config.context_menu || !ui.memory(|m| m.has_focus(ids.text)) {
            return None;
        }
        let pressed = ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Menu) || i.consume_key(Modifiers::SHIFT, Key::F10)
        });
        if !pressed {
            return None;
        }
        let offset = self.char_byte(self.cursor.primary.index.into());
        let clip = self.geometry.text_clip();
        let pos = self
            .geometry
            .offset_to_rect(offset)
            .map_or(clip.left_top(), |rect| rect.left_bottom());
        Some(ContextTarget {
            pos,
            offset: Some(offset),
            line: Some(self.line_column(self.cursor.primary.index.into()).0),
            symbol: self.symbol_at_cursor(),
            selection: self.selection_bytes(),
            in_gutter: false,
        })
    }

    /// Жест правой кнопкой над текстом: он открывает меню и не должен менять
    /// выделение (пути выделения мышью его пропускают или откатывают). Только
    /// при [`crate::EditorConfig::context_menu`].
    pub(crate) fn secondary_gesture(&self, ui: &Ui, response: &Response) -> bool {
        self.config.context_menu
            && ui.input(|i| {
                i.pointer.secondary_pressed()
                    || (i.pointer.secondary_down() && !i.pointer.primary_down())
            })
            && (response.hovered() || response.is_pointer_button_down_on())
    }

    /// Контекстное меню в скине (`config.context_menu`): открывается правым
    /// кликом и живёт, пока `egui_popup` его не закроет.
    fn context_menu(
        &mut self,
        ui: &mut Ui,
        ids: &Ids,
        out: &SymbolOutput,
        hooks: &mut dyn EditorHooks,
    ) {
        if !self.config.context_menu {
            self.links.menu = None;
            return;
        }
        let open = out.context.as_ref().map(|target| {
            self.links.menu = Some(target.clone());
            SetOpenCommand::Bool(true)
        });
        let Some(target) = self.links.menu.take() else {
            return;
        };
        let mut action = None;
        let labels = &self.labels;
        let empty = self.text.is_empty();
        let shown = egui_popup::menu_at(
            ui,
            ids.root.with("context-menu"),
            target.pos,
            open,
            PopupCloseBehavior::CloseOnClick,
            &self.theme.overlay,
            |ui| {
                let mut item = |enabled: bool, label: &str, this: MenuAction| {
                    if ui.add_enabled(enabled, Button::new(label)).clicked() {
                        action = Some(this);
                    }
                };
                item(target.selection.is_some(), &labels.copy, MenuAction::Copy);
                item(
                    target.line.is_some(),
                    &labels.copy_line,
                    MenuAction::CopyLine,
                );
                item(!empty, &labels.select_all, MenuAction::SelectAll);
                if hooks.has_context_menu() {
                    ui.separator();
                }
                hooks.context_menu(ui, &target);
            },
        );
        if let Some(action) = action {
            self.apply_menu_action(ui, ids, action, &target);
        }
        if shown.is_some() {
            self.links.menu = Some(target);
        }
    }

    /// Встроенный пункт меню: копирование выделения/строки, «Выделить всё».
    /// Клик по пункту снял фокус с редактора (нажатие вне виджета текста) —
    /// возвращаем его, иначе выделение перестало бы быть видно.
    fn apply_menu_action(
        &mut self,
        ui: &Ui,
        ids: &Ids,
        action: MenuAction,
        target: &ContextTarget,
    ) {
        match action {
            MenuAction::Copy => {
                if let Some(range) = target.selection.clone()
                    && let Some(text) = self.text.get(range)
                {
                    ui.ctx().copy_text(text.to_owned());
                }
            }
            MenuAction::CopyLine => {
                if let Some(line) = target.line {
                    ui.ctx().copy_text(self.line_content(line).to_owned());
                }
            }
            MenuAction::SelectAll => {
                let all = CCursorRange::two(CCursor::new(0), CCursor::new(self.total_chars()));
                self.navigate(all, false);
                ui.ctx().request_repaint();
            }
        }
        ui.memory_mut(|m| m.request_focus(ids.text));
    }

    /// Подсказка символа под указателем после задержки; содержимое строит
    /// хост один раз на символ ([`HintCache`]).
    fn symbol_hint(&mut self, ui: &Ui, ids: &Ids, out: &SymbolOutput, hooks: &mut dyn EditorHooks) {
        let idle = ui.input(|i| !i.pointer.any_down());
        let key = out
            .hovered_symbol
            .as_ref()
            .filter(|_| idle && self.links.menu.is_none());
        // Известно, что подсказки у символа нет, — отсчёт не нужен.
        let known_empty = key.is_some_and(|(id, _)| {
            self.links
                .hints
                .get(id)
                .is_some_and(egui_hint::Hint::is_empty)
        });
        self.links.delay.set_delay(self.config.hint_delay);
        let wait = key.filter(|_| !known_empty).map(|(id, _)| *id);
        if !self.links.delay.update(ui.ctx(), wait) {
            return;
        }
        let Some((symbol, range)) = key else {
            return;
        };
        let hint = self.links.hints.get_or_build(*symbol, || {
            let mut hint = Hint::new();
            if !hooks.symbol_hint(*symbol, range.clone(), &mut hint) {
                hint.clear();
            }
            hint
        });
        HintAt::pointer(ids.root.with("symbol-hint")).show(
            ui.ctx(),
            ui.layer_id(),
            &self.theme.overlay,
            hint,
        );
    }

    /// Подчёркивание ссылок видимых строк (`config.symbol_underline`).
    fn paint_underlines(&mut self, ui: &Ui, hovered_link: Option<Range<usize>>) {
        use crate::UnderlineMode;
        let mode = self.config.symbol_underline;
        let (Some(first), Some(last)) = (self.geometry.lines.first(), self.geometry.lines.last())
        else {
            return;
        };
        if mode == UnderlineMode::Never || (mode == UnderlineMode::Hover && hovered_link.is_none())
        {
            return;
        }
        let (from, to) = (first.start, last.end);
        let painter = ui.painter().with_clip_rect(self.geometry.text_clip());
        let stroke = Stroke::new(1.0, self.theme.symbol_link);
        let start = self.spans.partition_point(|s| s.range.end <= from);
        let mut rects = std::mem::take(&mut self.links.rects);
        for span in self.spans[start..]
            .iter()
            .take_while(|span| span.range.start < to)
        {
            if !span.link
                || (mode == UnderlineMode::Hover && hovered_link.as_ref() != Some(&span.range))
            {
                continue;
            }
            self.geometry.range_rects(span.range.clone(), &mut rects);
            for rect in &rects {
                let y = rect.bottom() - 1.0;
                painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
            }
        }
        self.links.rects = rects;
    }
}
