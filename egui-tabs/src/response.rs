//! Результат кадра [`crate::TabControl::show`].

use egui::Rect;

use crate::types::{TabAction, TabId};

/// Ёмкость списка действий за кадр. Каждый вид действия возникает за кадр
/// не больше одного-двух раз (мышь + клавиатура), так что 8 — с запасом.
const CAP: usize = 8;

/// Всё, что произошло с лентой за кадр.
///
/// Без аллокаций: действия лежат в массиве фиксированной ёмкости внутри
/// структуры, её можно свободно копировать и хранить.
#[derive(Copy, Clone, Debug)]
pub struct TabResponse {
    buf: [TabAction; CAP],
    len: usize,
    pub(crate) hovered: Option<TabId>,
    pub(crate) context_menu: Option<TabId>,
    pub(crate) menu_anchor: Option<Rect>,
    pub(crate) dragging: Option<TabId>,
    pub(crate) deactivated: Option<TabId>,
    pub(crate) preview: Option<TabId>,
    pub(crate) strip_rect: Rect,
    pub(crate) focused: bool,
}

impl Default for TabResponse {
    fn default() -> Self {
        Self {
            buf: [TabAction::AddRequested; CAP],
            len: 0,
            hovered: None,
            context_menu: None,
            menu_anchor: None,
            dragging: None,
            deactivated: None,
            preview: None,
            strip_rect: Rect::NOTHING,
            focused: false,
        }
    }
}

impl TabResponse {
    /// Все действия кадра в порядке возникновения.
    #[must_use]
    pub fn actions(&self) -> &[TabAction] {
        &self.buf[..self.len]
    }

    /// Вкладка, ставшая активной за кадр (последняя, если их было
    /// несколько).
    #[must_use]
    pub fn activated(&self) -> Option<TabId> {
        self.actions().iter().rev().find_map(|a| match a {
            TabAction::Activated(id) => Some(*id),
            _ => None,
        })
    }

    /// Вкладки, закрытые виджетом за кадр.
    pub fn closed(&self) -> impl Iterator<Item = TabId> + '_ {
        self.actions().iter().filter_map(|a| match a {
            TabAction::Closed(id) => Some(*id),
            _ => None,
        })
    }

    /// Вкладка под курсором (верхняя по z-порядку трапеция).
    #[must_use]
    pub fn hovered(&self) -> Option<TabId> {
        self.hovered
    }

    /// Правый клик по вкладке или Shift+F10 / клавиша меню на ленте в фокусе
    /// (тогда — активная вкладка) — сигнал открыть контекстное меню (своё или через [`crate::TabControl::show_with_context_menu`]).
    #[must_use]
    pub fn context_menu_requested(&self) -> Option<TabId> {
        self.context_menu
    }

    /// Куда поставить меню, запрошенное с клавиатуры: видимая часть вкладки
    /// в экранных координатах (`egui::PopupAnchor::ParentRect`). `None` —
    /// меню у курсора или в этом кадре не запрошено.
    #[must_use]
    pub fn context_menu_anchor(&self) -> Option<Rect> {
        self.menu_anchor
    }

    /// Перетаскиваемая вкладка (порог drag пройден).
    #[must_use]
    pub fn dragging(&self) -> Option<TabId> {
        self.dragging
    }

    /// Вкладка, переставшая быть активной за кадр (аналог
    /// `on_deactivated`); `Some` только вместе со сменой активной.
    #[must_use]
    pub fn deactivated(&self) -> Option<TabId> {
        self.deactivated
    }

    /// Вкладка, чьё превью показано в этом кадре
    /// ([`crate::TabControl::show_with_content`] / `preview_ui`). После
    /// одного [`crate::TabControl::show`] — вкладка, выбранная для превью.
    #[must_use]
    pub fn preview(&self) -> Option<TabId> {
        self.preview
    }

    /// Прямоугольник всей ленты (вместе с полосой-акцентом и
    /// разделителем).
    #[must_use]
    pub fn strip_rect(&self) -> Rect {
        self.strip_rect
    }

    /// Клавиатурный фокус на ленте в этом кадре (←/→, Home/End и
    /// сочетания работают без [`crate::TabControlConfig::keyboard_shortcuts`]).
    #[must_use]
    pub fn has_focus(&self) -> bool {
        self.focused
    }

    /// Добавить действие. `Activated` схлопывается: за кадр остаётся
    /// последнее, на своей (последней) позиции. При переполнении (не
    /// бывает на практике) лишнее отбрасывается — паники нет.
    pub(crate) fn push(&mut self, a: TabAction) {
        if let TabAction::Activated(_) = a {
            if let Some(i) = self.buf[..self.len]
                .iter()
                .position(|x| matches!(x, TabAction::Activated(_)))
            {
                self.buf.copy_within(i + 1..self.len, i);
                self.len -= 1;
            }
        }
        if self.len < CAP {
            self.buf[self.len] = a;
            self.len += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activated_collapses_to_the_last_one() {
        let mut r = TabResponse::default();
        r.push(TabAction::Activated(1));
        r.push(TabAction::Closed(2));
        r.push(TabAction::Activated(3));
        assert_eq!(r.activated(), Some(3));
        assert_eq!(
            r.actions(),
            &[TabAction::Closed(2), TabAction::Activated(3)],
            "Activated схлопнут в один и стоит последним"
        );
    }
}
