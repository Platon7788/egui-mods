//! Хуки расширения: подсказки, дорисовка, разрешения.

use egui::{Painter, Rect, Vec2};

use crate::events::Hint;
use crate::graph::Node;

/// Необязательные хуки потребителя. Все методы имеют умолчания;
/// [`NoView`] — «ничего не переопределяю».
pub trait GraphView<N> {
    /// Подсказка при наведении на узел (`line == None`) или строку тела.
    /// Вернуть `true`, если что-то записано.
    fn hint(&self, _node: &Node<N>, _line: Option<usize>, _out: &mut Hint) -> bool {
        false
    }

    /// Дорисовать поверх узла (иконки, прогресс). `rect` — экранный
    /// прямоугольник узла, `zoom` — текущий масштаб.
    fn paint_extra(&self, _node: &Node<N>, _painter: &Painter, _rect: Rect, _zoom: f32) {}

    /// Можно ли перетаскивать узел. Проверяется для каждого участника
    /// выбранной группы при старте и во время жеста. Запрещённые при
    /// старте узлы остаются выбранными, но не двигаются; отзыв разрешения
    /// у участника отменяет весь жест без успешного `node_moved`.
    fn can_move(&self, _node: &Node<N>) -> bool {
        true
    }

    /// Минимальный размер узла (графовые единицы) поверх измеренного.
    fn node_size_hint(&self, _node: &Node<N>) -> Option<Vec2> {
        None
    }
}

/// Реализация по умолчанию — ни одного хука.
#[derive(Copy, Clone, Debug, Default)]
pub struct NoView;

impl<N> GraphView<N> for NoView {}
