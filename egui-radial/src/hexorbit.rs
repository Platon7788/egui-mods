//! Вид «Орбита из сот» (спека §9.2): публичный билдер [`HexOrbit`] над
//! движком и раскладкой `HexOrbitArrangement`.
//!
//! Двенадцать клеток кольца `ring(2)` стоят вокруг шестигранной карточки
//! хаба; места — фиксированные позиции 0..12 от верха по часовой стрелке
//! (R10). Рисование — `crate::paint::hex`.

use std::time::Duration;

use egui::{Align2, AsIdSalt, Context, Id, KeyboardShortcut, Order, Pos2, Vec2};

use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;
use crate::view::{Core, View, ViewKind, ViewOpts, core_builders, placements};

/// Орбита из сот (спека §9.2): 12 шестигранных клеток вокруг карточки хаба.
///
/// ```no_run
/// # fn f(ui: &mut egui::Ui, state: &mut egui_radial::RadialState) {
/// use egui_radial::{HexOrbit, Node, Radial};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Карта", 2));
/// let out = HexOrbit::new("tools").show(ui, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Позиции (R10): узлы занимают клетки по возрастанию позиции, начиная с
/// верхней; при страницах циклический узел — последняя позиция
/// `capacity − 1`; `RadialState::slots[k] = Some(id)` ставит узел на
/// позицию `k`. Незанятые клетки рисуются пунктиром; с [`Self::slots`] они —
/// цели, нажатие шлёт `RadialEvent::SlotRequested(k)`.
///
/// Название и подсказка наведённого (выбранного) узла — в карточке хаба
/// (строки состояния у вида нет); подписи сот — внутри клетки под значком.
/// Свёрнутая панель — одна карточка со значком и статусом [`crate::Hub`].
/// Клавиатура — как у [`crate::Orbit`]: стрелки ходят по кольцу.
#[derive(Clone, Debug)]
#[must_use]
pub struct HexOrbit<'a> {
    pub(crate) core: Core<'a>,
    slots: bool,
}

impl<'a> HexOrbit<'a> {
    /// Панель с солью `id` и 12 местами. У встроенных размещений `Id`
    /// экземпляра — `ui.scope_id().with_salt(IdSalt::new(id))`; два
    /// экземпляра на одном `Id` в одном проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            core: Core::new(id, 12),
            slots: false,
        }
    }

    /// Свободные клетки — цели (по умолчанию **выключено**, R10): нажатие,
    /// Enter или AccessKit Click на незанятой позиции `k` шлёт
    /// `RadialEvent::SlotRequested(k)` (роль `Button` «Свободный слот»), а
    /// приложение добавляет узел и пишет `RadialState::slots[k] = Some(id)`.
    /// Выключено — заглушки только рисуются пунктиром и пропускают ввод
    /// миру.
    pub fn slots(mut self, on: bool) -> Self {
        self.slots = on;
        self
    }
}

impl<'a> View<'a> for HexOrbit<'a> {
    fn core(&self) -> &Core<'a> {
        &self.core
    }

    fn opts(&self) -> ViewOpts {
        ViewOpts {
            kind: ViewKind::HexOrbit,
            slots: self.slots,
            pan: false,
            lens: false,
            parallax: false,
            corner: crate::fan::Corner::Auto,
            children: crate::arrange::ChildrenStyle::default(),
            plate: true,
            wheel: crate::arrange::wheel::WheelGeom::default(),
        }
    }
}

core_builders!(HexOrbit);
placements!(HexOrbit);

#[cfg(test)]
mod tests {
    use super::*;

    /// Умолчания и свой билдер пишут поля вида.
    #[test]
    fn builders_write_core_and_slots() {
        let h = HexOrbit::new("h");
        assert_eq!(h.core.capacity, 12);
        assert!(!h.opts().slots);
        assert_eq!(h.opts().kind, ViewKind::HexOrbit);
        let h = h.slots(true).capacity(7);
        assert!(h.opts().slots);
        assert_eq!(h.core.capacity, 7);
    }
}
