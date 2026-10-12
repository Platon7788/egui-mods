//! Бюджет заголовка: либо все кнопки, либо одно доступное меню действий.
use crate::{BTN_GAP, BTN_HIT, TITLE_PAD_X};
use egui::{Pos2, Rect, Vec2};
pub(crate) struct Buttons {
    pub close: Option<Rect>,
    pub maximize: Option<Rect>,
    pub collapse: Option<Rect>,
    pub overflow: Option<Rect>,
    pub text_left: f32,
    pub text_right: f32,
}
pub(crate) fn layout(rect: Rect, close: bool, maximize: bool, collapse: bool) -> Buttons {
    let count = usize::from(close) + usize::from(maximize) + usize::from(collapse);
    let mut out = Buttons {
        close: None,
        maximize: None,
        collapse: None,
        overflow: None,
        text_left: rect.left() + TITLE_PAD_X,
        text_right: rect.right() - TITLE_PAD_X,
    };
    if !rect.is_positive() {
        return out;
    }
    if count > 0
        && rect.width()
            < TITLE_PAD_X * 2.0 + count as f32 * BTN_HIT + count.saturating_sub(1) as f32 * BTN_GAP
    {
        let inset = (rect.width() * 0.1).min(3.0);
        let size = (rect.width() - inset * 2.0)
            .min(BTN_HIT)
            .min(rect.height())
            .max(0.0);
        let button = Rect::from_center_size(
            Pos2::new(rect.right() - inset - size * 0.5, rect.center().y),
            Vec2::splat(size),
        );
        if button.is_positive() {
            out.overflow = Some(button);
        }
        out.text_right = button.left() - BTN_GAP;
        return out;
    }
    let mut right = out.text_right;
    let mut next = |on: bool| {
        on.then(|| {
            let button = Rect::from_center_size(
                Pos2::new(right - BTN_HIT * 0.5, rect.center().y),
                Vec2::splat(BTN_HIT),
            );
            right = button.left() - BTN_GAP;
            button
        })
    };
    out.close = next(close);
    out.maximize = next(maximize);
    out.collapse = next(collapse);
    out.text_right = right;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Крестик окна лежит там, где его считает общий `chrome` — по этой
    /// геометрии рисует и `ModalHeader::Window` в egui-modal.
    #[test]
    fn close_rect_matches_shared_chrome() {
        let title = Rect::from_min_size(Pos2::new(40.0, 30.0), Vec2::new(300.0, crate::TITLE_H));
        let b = layout(title, true, true, true);
        assert_eq!(b.close, Some(egui_mods_core::chrome::close_rect(title)));
        assert_eq!(b.text_left, egui_mods_core::chrome::text_left(title));
    }
}
