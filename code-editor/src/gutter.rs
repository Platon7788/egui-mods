//! Выделение строк кликом по gutter ([`crate::EditorConfig::gutter_line_select`]).
//!
//! Один виджет на весь gutter (а не по виджету на видимый ряд): перетаскивание
//! начато на одном ряду, и виджет остаётся тем же, когда указатель ушёл на
//! другие, а прокрутка не меняет его `Id`. Он создаётся раньше виджетов рядов
//! (маркеры, breakpoint) и лежит под ними; при `breakpoint_clicks` его область
//! начинается правее полосы маркеров ([`MARKER_STRIP`]), поэтому щелчок по
//! полосе остаётся переключением точки останова, а по номеру — выделением.
//!
//! Строка выделяется целиком вместе с `\n` (каретка — в начале следующей
//! строки), поэтому копирование такого выделения даёт строки целиком, а у
//! последней строки без перевода — до конца документа. Shift-клик продолжает
//! выделение от якоря (строка последнего выделения этим жестом либо строка
//! противоположного конца текущего выделения); перетаскивание за край области
//! упирается в крайнюю видимую строку, автопрокрутки нет. Эффект применяется
//! в кадре жеста: путь `TextEdit` кладёт каретку в его состояние (видна со
//! следующего кадра — он же отдаёт фокус), `Virtual` пишет её в редактор.

use crate::{CodeEditor, widget::Ids};
use egui::{
    PointerButton, Rect, Response, Sense, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};

/// Ширина полосы маркеров слева в gutter, точки: точка маркера, клик
/// breakpoint (при выделении по gutter), подсказка.
pub(crate) const MARKER_STRIP: f32 = 14.0;

/// Состояние жеста между кадрами.
#[derive(Default)]
pub(crate) struct GutterSelect {
    /// Якорная строка и выделение, которое оставил жест: якорь верен, пока
    /// выделение редактора совпадает с ним (иначе его меняли клавиатурой).
    anchor: Option<(usize, CCursorRange)>,
}

impl CodeEditor {
    /// Виджет выделения по gutter для области `clip` (видимая часть gutter);
    /// `None` — выключено или области нет. Создаётся до виджетов рядов.
    pub(crate) fn gutter_select_widget(&self, ui: &Ui, ids: &Ids, clip: Rect) -> Option<Response> {
        if !self.config.gutter_line_select || !clip.is_finite() {
            return None;
        }
        let mut area = clip;
        if self.config.breakpoint_clicks {
            area.min.x = (area.min.x + MARKER_STRIP).min(area.max.x);
        }
        (area.width() > 0.0 && area.height() > 0.0).then(|| {
            // Без FOCUSABLE: клик не должен отнимать фокус у редактора и
            // добавлять остановку в обход Tab.
            ui.interact(
                area,
                ids.root.with("gutter-select"),
                Sense::CLICK | Sense::DRAG,
            )
        })
    }

    /// Применить жест к выделению по свежему снимку геометрии.
    pub(crate) fn gutter_select_apply(&mut self, ui: &Ui, ids: &Ids, response: Option<Response>) {
        let Some(response) = response else {
            self.gutter_select.anchor = None;
            return;
        };
        let (pressed, shift, pos) = ui.input(|i| {
            (
                i.pointer.button_pressed(PointerButton::Primary),
                i.modifiers.shift,
                i.pointer.latest_pos(),
            )
        });
        // Нажатие и отпускание в одном кадре снимают `is_pointer_button_down_on`,
        // но оставляют `hovered` (как у выделения `TextEdit`).
        let press = pressed && (response.hovered() || response.is_pointer_button_down_on());
        if !(press || response.dragged_by(PointerButton::Primary)) {
            return;
        }
        let Some(pos) = pos.filter(|p| p.y.is_finite()) else {
            return;
        };
        let line = if press {
            self.geometry.line_at_y(pos.y)
        } else {
            self.dragged_line(pos.y)
        };
        let Some(line) = line else {
            // Нажатие мимо строк (под концом документа) начинает жест без
            // якоря: перетаскивание из него не должно продолжать якорь
            // прошлого жеста.
            if press {
                self.gutter_select.anchor = None;
            }
            return;
        };
        if press {
            let anchor = match self.gutter_select.anchor {
                Some((anchor, last)) if shift && self.same_selection(&last) => anchor,
                _ if shift => self.line_column(self.cursor.secondary.index.into()).0,
                _ => line,
            };
            self.gutter_select.anchor = Some((anchor, self.cursor));
        }
        let Some((anchor, _)) = self.gutter_select.anchor else {
            return;
        };
        let range = self.line_selection(anchor, line);
        self.gutter_select.anchor = Some((anchor, range));
        // Фокус — после виджета текста этого кадра: клик «в стороне» снимает
        // фокус при создании виджета редактора, и запрос раньше был бы отменён.
        ui.memory_mut(|m| m.request_focus(ids.text));
        if self.same_selection(&range) {
            return;
        }
        self.cursor = range;
        if self.viewer.is_active() {
            self.viewer.clear_granular();
        } else {
            let mut state = TextEditState::load(ui.ctx(), ids.text).unwrap_or_default();
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), ids.text);
        }
        ui.ctx().request_repaint();
    }

    /// Строка под указателем при перетаскивании: выше области — первая
    /// видимая, ниже последней строки или области — последняя видимая.
    fn dragged_line(&self, y: f32) -> Option<usize> {
        let visible = self.geometry.visible_lines();
        if visible.is_empty() {
            return None;
        }
        if y <= self.geometry.text_clip().top() {
            return Some(visible.start);
        }
        self.geometry
            .line_at_y(y)
            .or(Some(visible.end - 1))
            .map(|line| line.min(visible.end - 1))
    }

    fn same_selection(&self, other: &CCursorRange) -> bool {
        self.cursor.primary.index == other.primary.index
            && self.cursor.secondary.index == other.secondary.index
    }

    /// Выделение целых строк от якоря `anchor` до `line` включительно (оба
    /// конца — с переводом строки), каретка у конца, в сторону которого
    /// тянули.
    fn line_selection(&self, anchor: usize, line: usize) -> CCursorRange {
        let (anchor_start, anchor_end) = self.line_char_span(anchor);
        let (start, end) = self.line_char_span(line);
        let (secondary, primary) = if line >= anchor {
            (anchor_start, end)
        } else {
            (anchor_end, start)
        };
        CCursorRange {
            primary: CCursor::new(primary),
            secondary: CCursor::new(secondary),
            h_pos: None,
        }
    }

    /// Символы строки вместе с переводом строки: `[начало, начало следующей)`.
    pub(crate) fn line_char_span(&self, line: usize) -> (usize, usize) {
        let line = line.min(self.line_count() - 1);
        let end = self
            .line_chars
            .get(line + 1)
            .copied()
            .unwrap_or_else(|| self.total_chars());
        (self.line_chars[line], end)
    }

    /// Текст строки без перевода строки (`\n`, `\r\n`).
    pub(crate) fn line_content(&self, line: usize) -> &str {
        let line = line.min(self.line_count() - 1);
        let start = self.line_bytes[line];
        let end = self
            .line_bytes
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let full = &self.text[start..end];
        let content = full.strip_suffix('\n').unwrap_or(full);
        content.strip_suffix('\r').unwrap_or(content)
    }
}
