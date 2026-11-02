//! Состояние панели, которое хранит приложение (спека §5.4).
//!
//! Здесь только то, что приложение может захотеть сохранить или задать само:
//! выбор, раскрытый пункт, страница, сворачивание, сдвиг поля, слоты,
//! положение HUD относительно рамки. Анимации, лупа, фокус, прошлые значения живых бейджей и момент
//! открытия живут в `Memory` по `Id` экземпляра и сюда не попадают.

use egui::Vec2;

use crate::model::{NodeKind, Radial, RadialId};
use crate::place::pin::Placement;

/// Состояние круговой панели. Одно на экземпляр; клон независим.
///
/// Id узлов хранятся как `u64` ([`RadialId::value`]). Id без `.id(..)`
/// выводится из подписей и меняется вместе с ними, поэтому при `serde` и
/// живых подписях `.id(..)` у узлов обязателен.
///
/// С фичей `serde` все поля необязательны (`#[serde(default)]`): старое
/// сохранённое состояние без новых полей читается.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
#[non_exhaustive]
pub struct RadialState {
    /// Выбранный узел-действие (`Selection::Persistent`).
    pub selected: Option<u64>,
    /// Раскрытый узел верхнего уровня (его дети показаны чипами).
    pub open: Option<u64>,
    /// Текущая страница кольца.
    pub page: usize,
    /// Панель свёрнута до хаба.
    pub collapsed: bool,
    /// Сдвиг поля `HexField`, pt масштаба 480 (на экране `pan · диаметр / 480`).
    /// Панель зажимает длину 92, не конечное — к нулю; смену приложением
    /// показывает анимацией 0,5 с.
    pub pan: Vec2,
    /// Закреплённые узлы по позициям сот (`HexOrbit`, `HexField`, R10):
    /// `slots[k] = Some(id)` ставит узел на позицию `k` (действует и без
    /// `slots(true)`); `None` — позиция по порядку.
    pub slots: Vec<Option<u64>>,
    /// Положение HUD относительно рамки (`Host`) после переноса или
    /// закрепления; `None` — начальное (`Orbit::placement`, `anchor`,
    /// `align`). Не зависит от размера рамки (спека §6.1).
    pub placement: Option<Placement>,
}

impl RadialState {
    /// Выбрать узел.
    pub fn select(&mut self, id: RadialId) {
        self.selected = Some(id.value());
    }

    /// Снять выбор.
    pub fn select_none(&mut self) {
        self.selected = None;
    }

    /// Раскрыть узел (`None` — свернуть раскрытый).
    pub fn set_open(&mut self, id: Option<RadialId>) {
        self.open = id.map(RadialId::value);
    }

    /// Перейти на страницу (зажимается движком / [`Self::clamp_to`]).
    pub fn set_page(&mut self, page: usize) {
        self.page = page;
    }

    /// Выбранный узел как [`RadialId`].
    #[must_use]
    pub fn selected_id(&self) -> Option<RadialId> {
        self.selected.map(RadialId)
    }

    /// Раскрытый узел как [`RadialId`].
    #[must_use]
    pub fn open_id(&self) -> Option<RadialId> {
        self.open.map(RadialId)
    }

    /// Привести состояние к текущему составу панели и числу страниц `pages`.
    ///
    /// - `selected` сбрасывается, если узла нет или он не действие (выбранным
    ///   бывает только действие);
    /// - `open` — если узла нет, он не верхнего уровня или у него нет детей;
    /// - `page` зажимается в `0..pages` (`0` при `pages == 0`);
    /// - неизвестные id в `slots` становятся пустыми слотами (длина та же);
    /// - не конечные компоненты `pan` → `0`, `placement` с не конечными
    ///   числами → `None`.
    ///
    /// Скрытые и выключенные узлы остаются: видимость временна, выбор — нет.
    /// Возвращает `true`, если что-то изменилось.
    pub fn clamp_to<A>(&mut self, radial: &Radial<'_, A>, pages: usize) -> bool {
        let before_sel = self.selected;
        let before_open = self.open;
        let before_page = self.page;
        let mut changed = false;

        if let Some(sel) = self.selected {
            let ok = radial
                .find(RadialId(sel))
                .is_some_and(|v| matches!(v.data.kind(), NodeKind::Action(_)));
            if !ok {
                self.selected = None;
            }
        }
        if let Some(open) = self.open {
            let ok = radial
                .find(RadialId(open))
                .is_some_and(|v| v.depth == 0 && !v.node().children().is_empty());
            if !ok {
                self.open = None;
            }
        }
        self.page = self.page.min(pages.saturating_sub(1));
        for slot in &mut self.slots {
            if slot.is_some_and(|id| !radial.contains(RadialId(id))) {
                *slot = None;
                changed = true;
            }
        }
        // Сравнение `Vec2` с NaN в debug паникует (emath), поэтому — по конечности.
        if !self.pan.x.is_finite() || !self.pan.y.is_finite() {
            self.pan = Vec2::new(finite_or_zero(self.pan.x), finite_or_zero(self.pan.y));
            changed = true;
        }
        if self.placement.is_some_and(|p| !p.is_finite()) {
            self.placement = None;
            changed = true;
        }
        changed
            || before_sel != self.selected
            || before_open != self.open
            || before_page != self.page
    }
}

fn finite_or_zero(v: f32) -> f32 {
    egui_mods_core::sanitize::finite_or(v, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Child, Node, Radial, RadialId};
    use crate::place::pin::Placement;
    use egui::{Vec2, vec2};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Act {
        A,
    }

    #[test]
    fn default_state_is_empty() {
        let s = RadialState::default();
        assert_eq!(s.selected, None);
        assert_eq!(s.open, None);
        assert_eq!(s.page, 0);
        assert!(!s.collapsed);
        assert_eq!(s.pan, Vec2::ZERO);
        assert!(s.slots.is_empty());
        assert_eq!(s.placement, None);
        assert_eq!(s.selected_id(), None);
        assert_eq!(s.open_id(), None);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_roundtrip_and_old_state_missing_fields() {
        let mut s = RadialState::default();
        s.select(RadialId::new("ov"));
        s.set_open(Some(RadialId::new("mode")));
        s.set_page(2);
        s.collapsed = true;
        s.pan = vec2(3.0, -4.0);
        s.slots = vec![Some(7), None];
        s.placement = Some(Placement::Pinned {
            anchor: crate::place::pin::Anchor::BottomRight,
            margin: 8.0,
        });
        let json = serde_json::to_string(&s).unwrap();
        let back: RadialState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);

        // Старое состояние без части полей (и с лишним полем) читается.
        let old: RadialState = serde_json::from_str(r#"{"selected": 5, "legacy": 1}"#).unwrap();
        assert_eq!(old.selected, Some(5));
        assert_eq!(old.page, 0);
        assert!(old.slots.is_empty());
        assert_eq!(old.placement, None);
        let empty: RadialState = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, RadialState::default());
    }

    #[test]
    fn clamp_to_drops_unknown_ids_and_clamps_page() {
        let r = Radial::new()
            .node(Node::new("a", Act::A).id("a"))
            .node(Node::toggle("t", true).id("t"))
            .node(
                Node::container("m")
                    .id("m")
                    .child(Child::new("c", Act::A).id("c")),
            )
            .node(Node::container("empty").id("empty"));
        let id = |k: &str| RadialId::new(k).value();

        // Всё известно и допустимо — ничего не меняется.
        let mut s = RadialState::default();
        s.select(RadialId::new("c"));
        s.set_open(Some(RadialId::new("m")));
        s.set_page(1);
        s.slots = vec![Some(id("a")), None];
        let before = s.clone();
        assert!(!s.clamp_to(&r, 2));
        assert_eq!(s, before);

        // Неизвестные id, не-действие в выборе, раскрытие узла без детей,
        // страница за пределами, не конечные сдвиг и позиция.
        let mut s = RadialState {
            selected: Some(id("нет")),
            open: Some(id("нет")),
            page: 9,
            slots: vec![Some(id("нет")), Some(id("a")), None],
            pan: vec2(f32::NAN, 2.0),
            placement: Some(Placement::Floating {
                frac: vec2(f32::INFINITY, 0.0),
                offset: Vec2::ZERO,
            }),
            ..RadialState::default()
        };
        assert!(s.clamp_to(&r, 3));
        assert_eq!(s.selected, None);
        assert_eq!(s.open, None);
        assert_eq!(s.page, 2);
        assert_eq!(s.slots, vec![None, Some(id("a")), None]);
        assert_eq!(s.pan, vec2(0.0, 2.0));
        assert_eq!(s.placement, None);

        let mut s = RadialState::default();
        s.select(RadialId::new("t"));
        s.set_open(Some(RadialId::new("empty")));
        s.clamp_to(&r, 1);
        assert_eq!(s.selected, None, "переключатель не бывает выбранным");
        assert_eq!(s.open, None, "раскрывать нечего");

        // Ребёнок не раскрывается; ноль страниц -> страница 0.
        let mut s = RadialState::default();
        s.set_open(Some(RadialId::new("c")));
        s.set_page(4);
        s.clamp_to(&r, 0);
        assert_eq!(s.open, None);
        assert_eq!(s.page, 0);
    }

    #[test]
    fn state_is_independent_per_instance_when_cloned() {
        let mut a = RadialState::default();
        a.select(RadialId::new("x"));
        a.slots.push(Some(1));
        let mut b = a.clone();
        b.select_none();
        b.slots[0] = None;
        b.set_page(3);
        assert_eq!(a.selected_id(), Some(RadialId::new("x")));
        assert_eq!(a.slots, vec![Some(1)]);
        assert_eq!(a.page, 0);
        assert_eq!(b.selected, None);
    }
}
