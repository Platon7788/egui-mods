//! Пользовательское состояние колонок, общее для таблицы и дерева: флаги
//! скрытия, переопределения ширин и необязательные «владеющие» подписи.
//!
//! Виджеты держат одно поле [`ColumnState`], а публичные методы
//! `is_column_hidden` / `set_column_hidden` / `column_width_override` /
//! `set_column_width` у `TableState` и `TreeState` делегируют ему — логика
//! границ (`MAX_COLUMN_STATE_SLOTS`) и санитизации ширины существует в одном
//! месте.
use std::sync::Arc;

/// Состояние колонок: скрытие, ширины после ресайза, подпись меню и набор
/// колонок копирования, заданные во время работы.
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct ColumnState {
    /// Override-ширины колонок после ресайза. `None` — политика по умолчанию.
    widths: Vec<Option<f32>>,
    /// Скрытые колонки (через контекстное меню заголовка).
    hidden: Vec<bool>,
    /// Подпись меню заголовка, заданная во время работы (иначе — из конфига).
    menu_title: Option<Arc<str>>,
    /// Набор колонок копирования, заданный во время работы (иначе — из конфига).
    copy_columns: Option<Arc<[usize]>>,
    /// Ширина менялась ресайзером, жест ещё не завершён.
    resizing: bool,
}

impl ColumnState {
    /// Скрыта ли колонка.
    #[must_use]
    pub fn is_hidden(&self, col: usize) -> bool {
        self.hidden.get(col).copied().unwrap_or(false)
    }

    /// Показать/скрыть колонку. `false` — индекс за пределом хранилища
    /// ([`crate::layout::MAX_COLUMN_STATE_SLOTS`]), состояние не менялось.
    pub fn set_hidden(&mut self, col: usize, hidden: bool) -> bool {
        if col >= crate::layout::MAX_COLUMN_STATE_SLOTS {
            return false;
        }
        if self.hidden.len() <= col {
            self.hidden.resize(col + 1, false);
        }
        self.hidden[col] = hidden;
        true
    }

    /// Всё, что нужно шапке: подпись меню (`fallback` — поле конфига) и
    /// флаги скрытия для правки на месте. Одним вызовом — чтобы заимствования
    /// не пересекались.
    pub fn menu_parts<'a>(&'a mut self, fallback: &'a str) -> (&'a str, &'a mut Vec<bool>) {
        (
            self.menu_title.as_deref().unwrap_or(fallback),
            &mut self.hidden,
        )
    }

    /// Ширина колонки (override после ресайза).
    #[must_use]
    pub fn width_override(&self, col: usize) -> Option<f32> {
        self.widths.get(col).copied().flatten()
    }

    /// Задать ширину колонки; значение санитизируется. `false` — индекс за
    /// пределом хранилища.
    pub fn set_width(&mut self, col: usize, w: f32) -> bool {
        if col >= crate::layout::MAX_COLUMN_STATE_SLOTS {
            return false;
        }
        if self.widths.len() <= col {
            self.widths.resize(col + 1, None);
        }
        self.widths[col] = Some(crate::layout::dimension(w, 0.0));
        true
    }

    /// Ширина от ресайзера шапки: как [`Self::set_width`], но изменение
    /// запоминается до [`Self::take_finished_resize`].
    pub(crate) fn resize_by_user(&mut self, col: usize, w: f32) {
        let before = self.width_override(col);
        if self.set_width(col, w) && self.width_override(col) != before {
            self.resizing = true;
        }
    }

    /// `true` один раз, когда кнопка отпущена (`held == false`) после жеста,
    /// изменившего ширину.
    pub(crate) fn take_finished_resize(&mut self, held: bool) -> bool {
        !held && std::mem::take(&mut self.resizing)
    }

    /// Override-ширины по колонкам (вход раскладки).
    #[must_use]
    pub fn widths(&self) -> &[Option<f32>] {
        &self.widths
    }

    /// Подпись меню скрытия колонок: заданная в состоянии либо `fallback`
    /// (поле конфига).
    #[must_use]
    pub fn menu_title<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.menu_title.as_deref().unwrap_or(fallback)
    }

    /// Задать подпись меню без `Box::leak`; `None` возвращает подпись конфига.
    pub fn set_menu_title(&mut self, title: Option<Arc<str>>) {
        self.menu_title = title;
    }

    /// Набор колонок копирования, заданный в состоянии.
    #[must_use]
    pub fn copy_columns_override(&self) -> Option<&[usize]> {
        self.copy_columns.as_deref()
    }

    /// Задать набор колонок копирования без `Box::leak`; `None` возвращает
    /// выбор из конфига.
    pub fn set_copy_columns(&mut self, columns: Option<Arc<[usize]>>) {
        self.copy_columns = columns;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_and_width_slots_are_bounded_and_sanitized() {
        let mut c = ColumnState::default();
        assert!(!c.is_hidden(3));
        assert!(c.set_hidden(3, true));
        assert!(c.is_hidden(3) && !c.is_hidden(2));
        assert!(c.set_hidden(3, false) && !c.is_hidden(3));
        assert!(
            !c.set_hidden(usize::MAX, true),
            "огромный индекс не растит вектор"
        );
        assert!(c.hidden.len() <= 4);

        assert_eq!(c.width_override(1), None);
        assert!(c.set_width(1, 42.0));
        assert_eq!(c.width_override(1), Some(42.0));
        assert_eq!(c.widths(), &[None, Some(42.0)]);
        assert!(c.set_width(1, f32::NAN));
        assert_eq!(c.width_override(1), Some(0.0), "NaN санитизируется");
        assert!(!c.set_width(usize::MAX, 1.0));
        assert_eq!(c.widths().len(), 2);
    }

    #[test]
    fn owned_menu_title_and_copy_set_override_and_reset() {
        let mut c = ColumnState::default();
        assert_eq!(c.menu_title("Колонки"), "Колонки");
        c.set_menu_title(Some(Arc::from(String::from("Columns").as_str())));
        assert_eq!(c.menu_title("Колонки"), "Columns");
        c.set_menu_title(None);
        assert_eq!(c.menu_title("Колонки"), "Колонки");

        assert_eq!(c.copy_columns_override(), None);
        c.set_copy_columns(Some(Arc::from(vec![2, 0])));
        assert_eq!(c.copy_columns_override(), Some(&[2, 0][..]));
        c.set_copy_columns(None);
        assert_eq!(c.copy_columns_override(), None);
    }
}
