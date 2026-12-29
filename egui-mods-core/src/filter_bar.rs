//! Поле фильтра для таблиц и деревьев: лупа, подсказка, «N из M» внутри поля,
//! кнопка очистки.
//!
//! Виджет только редактирует строку; фильтрацию делает таблица/дерево
//! (`TableState::set_filter` / `TreeState::set_filter`), а числа `shown` /
//! `total` хост берёт из `filtered_len` / `matched_len`. Подписи не зашиты:
//! хост передаёт [`FilterBarLabels`] (готовые [`FilterBarLabels::RU`] и
//! [`FilterBarLabels::EN`]) или своё форматирование счёта.
//!
//! Событийно: ничего не просит перерисовать сам — кадр рисуется по вводу.

use egui::{
    Align2, Color32, CursorIcon, Frame, Id, Key, Modifiers, Pos2, Rect, Response, Role, Sense,
    Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};

/// Подписи поля: формат счёта и подсказка кнопки очистки.
#[derive(Copy, Clone, Debug)]
pub struct FilterBarLabels {
    /// Текст счёта `(показано, всего)`, например «3 из 10».
    pub count: fn(shown: usize, total: usize) -> String,
    /// Всплывающая подсказка кнопки очистки.
    pub clear: &'static str,
}

impl FilterBarLabels {
    /// «N из M», очистка — «Очистить фильтр».
    pub const RU: Self = Self {
        count: |shown, total| format!("{shown} из {total}"),
        clear: "Очистить фильтр",
    };
    /// «N of M», очистка — «Clear filter».
    pub const EN: Self = Self {
        count: |shown, total| format!("{shown} of {total}"),
        clear: "Clear filter",
    };
}

impl Default for FilterBarLabels {
    /// Русские подписи — как в остальных крейтах workspace.
    fn default() -> Self {
        Self::RU
    }
}

/// Когда поле фильтра показывает счёт «N из M».
///
/// Заменяет запрошенный VectRE `always_count: bool`: три состояния выражают и
/// «всегда», и «никогда» (счёт рисует хост), не плодя взаимоисключающих флагов.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum FilterCount {
    /// Только когда фильтр задан либо часть строк скрыта (поведение прежних
    /// версий).
    #[default]
    WhenFiltered,
    /// Всегда, в том числе при пустом фильтре и `shown == total`.
    Always,
    /// Никогда.
    Never,
}

/// Параметры [`filter_bar`].
#[derive(Copy, Clone, Debug, Default)]
pub struct FilterBarOptions<'a> {
    /// Подсказка в пустом поле.
    pub hint: &'a str,
    /// Сколько строк показано (после фильтра).
    pub shown: usize,
    /// Сколько строк всего (до фильтра).
    pub total: usize,
    /// Подписи; по умолчанию русские.
    pub labels: FilterBarLabels,
    /// Ширина поля; `None` — вся доступная ширина.
    pub width: Option<f32>,
    /// Соль `Id` поля (несколько полей в одном `Ui`); `None` — по позиции.
    pub id_salt: Option<Id>,
    /// Предел длины строки в символах (Unicode scalar), как
    /// `TextEdit::char_limit`: ввод и вставка сверх предела обрезаются по
    /// границе символа. `None` — без предела.
    pub char_limit: Option<usize>,
    /// Когда показывать счёт «N из M»; по умолчанию — только при фильтре или
    /// скрытых строках. На узкой ширине счёт всё равно скрывается первым.
    pub count: FilterCount,
}

impl<'a> FilterBarOptions<'a> {
    /// Параметры со счётом `shown` из `total`.
    #[must_use]
    pub fn new(hint: &'a str, shown: usize, total: usize) -> Self {
        Self {
            hint,
            shown,
            total,
            ..Self::default()
        }
    }
}

impl FilterCount {
    /// Показывается ли счёт «N из M» при данном режиме, тексте фильтра и числах.
    ///
    /// Заменяет прежнюю `count_visible(text, shown, total)`, которая
    /// соответствовала [`FilterCount::WhenFiltered`].
    #[must_use]
    pub fn is_visible(self, text: &str, shown: usize, total: usize) -> bool {
        match self {
            Self::WhenFiltered => !text.is_empty() || shown < total,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

/// Нарисовать поле фильтра и отредактировать `text`. Возвращает ответ поля
/// ввода: `changed()` — строка изменилась (в том числе кнопкой очистки или
/// Esc).
///
/// Курсор `Ui` после вызова стоит за всем прямоугольником поля (в том числе в
/// горизонтальной раскладке). Esc при фокусе в поле очищает текст, а если он
/// уже пуст — снимает фокус. На узкой ширине счёт скрывается первым, затем
/// сжимается поле ввода; оно не заходит под кнопку очистки. Для скринридера
/// счёт («N из M») выставлен как метка самого прямоугольника поля, а кнопка
/// очистки — как кнопка с подписью `labels.clear`.
pub fn filter_bar(ui: &mut Ui, text: &mut String, options: FilterBarOptions<'_>) -> Response {
    let h = ui.spacing().interact_size.y;
    let width = options
        .width
        .map_or_else(
            || ui.available_width(),
            |w| crate::sanitize::non_negative_or(w, 0.0),
        )
        .max(h * 3.0);
    let (rect, bar) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let visuals = ui.visuals();
    let weak = visuals.weak_text_color();
    let icon_color = visuals.widgets.inactive.fg_stroke.color;
    let bg = visuals.extreme_bg_color;
    let radius = visuals.widgets.inactive.corner_radius;
    let font = egui::TextStyle::Small.resolve(ui.style());

    // Счёт справа: по режиму `options.count`.
    let count_text = options
        .count
        .is_visible(text, options.shown, options.total)
        .then(|| (options.labels.count)(options.shown, options.total));
    if let Some(label) = &count_text {
        bar.widget_info(|| WidgetInfo::labeled(Role::Label, true, label));
    }
    let clear_w = if text.is_empty() { 0.0 } else { h };
    // Поле не уже `min_edit`; счёт рисуется, только если помещается рядом.
    let min_edit = (h * 2.0).min(width - h - clear_w).max(0.0);
    let room = (width - h - min_edit - clear_w).max(0.0);
    let count = count_text
        .as_ref()
        .map(|t| ui.painter().layout_no_wrap(t.clone(), font, weak))
        .filter(|g| g.size().x + 6.0 <= room);
    let count_w = count.as_ref().map_or(0.0, |g| g.size().x + 6.0);
    let right_w = clear_w + count_w;

    // Очистка — до поля, чтобы клик по крестику не уходил в TextEdit. Id
    // производный от выделенного ответа: два поля в одном `Ui` не конфликтуют.
    let mut cleared = false;
    // Крестик рисуется после подложки (иначе её заливка его закроет):
    // здесь только решаем, где и каким цветом.
    let mut clear_cross = None;
    if clear_w > 0.0 {
        let clear_rect =
            Rect::from_min_size(pos2(rect.right() - clear_w, rect.top()), vec2(clear_w, h));
        let resp = ui
            .interact(clear_rect, bar.id.with("filter_bar_clear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(options.labels.clear);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, options.labels.clear));
        cleared = resp.clicked();
        let color = if resp.hovered() || resp.has_focus() {
            ui.visuals().strong_text_color()
        } else {
            weak
        };
        clear_cross = Some((clear_rect, color, resp.has_focus()));
    }

    // Подложка под полем; рамка — после него (зависит от фокуса).
    ui.painter().rect_filled(rect, radius, bg);
    if cleared {
        text.clear();
        // Один кадр сверху, чтобы поле показало пустую строку сразу.
        ui.ctx().request_repaint();
    }
    let edit_rect = Rect::from_min_max(
        pos2(rect.left() + h, rect.top()),
        pos2(rect.right() - right_w, rect.bottom()),
    );
    let mut edit = TextEdit::singleline(text)
        .hint_text(options.hint.to_owned())
        .frame(Frame::NONE)
        // `place` растягивает поле на высоту `h`; по умолчанию текст и
        // подсказка прижаты к верху, а счёт и крестик — по центру.
        .align(Align2::LEFT_CENTER)
        .desired_width(edit_rect.width());
    if let Some(salt) = options.id_salt {
        edit = edit.id_salt(salt);
    }
    if let Some(limit) = options.char_limit {
        edit = edit.char_limit(limit);
    }
    // `place` не двигает курсор: он уже за прямоугольником после allocate.
    let mut response = ui.place(edit_rect, edit);

    // Esc в поле: egui сам снимает фокус в начале кадра (поэтому смотрим
    // `lost_focus`). Непустой текст очищаем и возвращаем фокус; из пустого
    // поля Esc просто уходит.
    if (response.has_focus() || response.lost_focus())
        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        && !text.is_empty()
    {
        text.clear();
        response.mark_changed();
        response.request_focus();
        ui.ctx().request_repaint();
    }

    let stroke = if response.has_focus() {
        // Рамка фокуса — акцентная обводка активного виджета темы (а не
        // `selection.stroke` — цвет текста на выделении, серый в паках).
        ui.visuals().widgets.active.bg_stroke
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        radius,
        Color32::TRANSPARENT,
        stroke,
        StrokeKind::Inside,
    );
    if let Some((clear_rect, color, focused)) = clear_cross {
        if focused {
            // Фокус с клавиатуры виден — рамкой внутри кнопки.
            painter.rect_stroke(
                clear_rect.shrink(1.0),
                radius,
                ui.visuals().widgets.active.bg_stroke,
                StrokeKind::Inside,
            );
        }
        crate::paint::cross(painter, clear_rect.center(), 3.0, Stroke::new(1.3, color));
    }
    paint_magnifier(
        painter,
        pos2(rect.left() + h * 0.5, rect.center().y),
        h * 0.2,
        icon_color,
    );
    if let Some(galley) = count {
        let x = rect.right() - clear_w - galley.size().x - 6.0;
        let y = rect.center().y - galley.size().y * 0.5;
        painter.galley(pos2(x, y), galley, weak);
    }

    if cleared {
        response.mark_changed();
        response.request_focus();
    }
    response
}

/// Лупа вектором (без шрифтового глифа): кольцо и ручка.
fn paint_magnifier(painter: &egui::Painter, center: Pos2, r: f32, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    let ring = center - Vec2::splat(r * 0.35);
    painter.circle_stroke(ring, r, stroke);
    let d = Vec2::splat(std::f32::consts::FRAC_1_SQRT_2);
    painter.line_segment([ring + d * r, ring + d * (r * 2.0)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_shows_for_filter_or_hidden_rows() {
        let m = FilterCount::WhenFiltered;
        assert!(!m.is_visible("", 5, 5));
        assert!(m.is_visible("a", 5, 5));
        assert!(m.is_visible("", 3, 5));
        assert_eq!(FilterCount::default(), m);
    }

    #[test]
    fn count_modes_always_and_never() {
        for (text, shown) in [("", 5), ("a", 5), ("", 3)] {
            assert!(FilterCount::Always.is_visible(text, shown, 5));
            assert!(!FilterCount::Never.is_visible(text, shown, 5));
        }
        assert!(FilterCount::Always.is_visible("", 0, 0));
    }

    #[test]
    fn labels_format_in_both_languages() {
        assert_eq!((FilterBarLabels::RU.count)(3, 10), "3 из 10");
        assert_eq!((FilterBarLabels::EN.count)(3, 10), "3 of 10");
    }
}
