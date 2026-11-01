//! Ядро движка (спека §5.1а): всё, что у видов одинаково, — без `Ui`.
//!
//! - [`Engine`] — **единственная** точка входа для размещений (`show`,
//!   `show_in`, `show_hud`, `show_popup`): строит кадр, применяет команды ввода
//!   с пересборкой кадра после каждой, раскладывает места и чипы, разрешает
//!   попадание, держит чипы на время анимации закрытия;
//! - [`frame`] — кадр: видимые узлы, страница с циклическим узлом, признаки
//!   узлов, чипы раскрытого узла, совпадения фильтра, строка состояния;
//! - [`filter`] — кэш свёрнутых подписей и подстрочный поиск;
//! - [`command`] — применение одной команды к состоянию с событиями;
//! - [`events`] — публичные `RadialEvent` / `RadialOutput`;
//! - [`input`] — ввод указателя: узлы-виджеты, фильтр `resolve`, закрепление
//!   нажатия, поглощение нарисованного;
//! - [`keys`] — клавиатура и фокус: одна остановка Tab (хаб), roving-фокус
//!   движка, фильтр фокуса, Esc в два этапа, сочетания узлов;
//! - [`a11y`] — доступность: роли и состояния узлов по виду, «k из n»,
//!   `active_descendant`, опрос запросов AccessKit;
//! - [`controls`] — переключатель, шаг (половины, ←/→, колесо), индикатор,
//!   подтверждение удержанием;
//! - [`live`] — живые значения: сравнение с увиденным в прошлый раз,
//!   развёртка кольца и «подпрыгивание» бейджа только при смене данных.
//!
//! Раскладки — в `crate::arrange`, размещения — в `crate::place`, рисование —
//! в `crate::paint`.

pub(crate) mod a11y;
pub(crate) mod command;
pub(crate) mod controls;
pub mod events;
pub(crate) mod filter;
pub(crate) mod frame;
pub(crate) mod input;
pub(crate) mod keys;
pub(crate) mod live;

#[cfg(test)]
mod tests;

use egui::Pos2;

use crate::arrange::{self, Arrangement, Decor, Params, Slot};
use crate::geom::Shape;
use crate::model::{Radial, RadialId};
use crate::state::RadialState;

use command::{Command, apply, snapshot};
use events::RadialEvent;
use frame::{Flags, Frame, FrameInput, Target, TargetKey};

/// Чип, оставленный для анимации закрытия: id ребёнка (данные рисование
/// берёт из модели по id — индексы могли сдвинуться), форма и признаки
/// последнего кадра, где он был открыт. Не интерактивен.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClosingChip {
    pub(crate) id: RadialId,
    pub(crate) shape: Shape,
    pub(crate) flags: Flags,
}

/// Движок экземпляра панели. Живёт между кадрами (в `Memory` по `Id`
/// экземпляра); все буферы переиспользуются.
#[derive(Clone, Debug)]
pub(crate) struct Engine {
    frame: Frame,
    slots: Vec<Slot>,
    chip_shapes: Vec<Shape>,
    decor: Decor,
    closing: Vec<ClosingChip>,
    closing_parent: Option<RadialId>,
    scratch: Vec<ClosingChip>,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            frame: Frame::default(),
            slots: Vec::new(),
            chip_shapes: Vec::new(),
            decor: Decor {
                hub: Shape::Circle {
                    c: Pos2::ZERO,
                    r: 0.0,
                },
            },
            closing: Vec::new(),
            closing_parent: None,
            scratch: Vec::new(),
        }
    }
}

impl Engine {
    /// Кадр панели: построить кадр, применить `cmds` по порядку (каждая — к
    /// свежему кадру; после изменившей состояние кадр пересобирается), разложить
    /// места и чипы.
    ///
    /// Возвращает `true`, если состояние изменилось (командой, приведением к
    /// составу или автопереходом фильтра). Тогда размещение обязано один раз
    /// вызвать `ctx.request_repaint()`: в событийном режиме egui сам кадр не
    /// перерисует, а приложение, нарисованное до панели, видело старое
    /// состояние. Следующий вызов без команд вернёт `false` (простой).
    #[expect(clippy::too_many_arguments, reason = "вход кадра — плоские данные")]
    pub(crate) fn run<A: Clone>(
        &mut self,
        arr: &dyn Arrangement,
        params: &Params<'_>,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
        input: &FrameInput<'_>,
        cmds: &[Command],
        events: &mut Vec<RadialEvent<A>>,
    ) -> bool {
        self.run_inner(true, arr, params, radial, state, input, cmds, events)
    }

    /// Как [`Self::run`], но кадр в начале не пересобирается: размещение
    /// зовёт его для команд клавиатуры и указателя **после** `run` того же
    /// вызова панели с теми же моделью, состоянием и входом (кадр свежий:
    /// между вызовами ни данные, ни состояние не менялись). Экономит сборку
    /// кадра на каждом кадре с вводом.
    #[expect(clippy::too_many_arguments, reason = "вход кадра — плоские данные")]
    pub(crate) fn run_more<A: Clone>(
        &mut self,
        arr: &dyn Arrangement,
        params: &Params<'_>,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
        input: &FrameInput<'_>,
        cmds: &[Command],
        events: &mut Vec<RadialEvent<A>>,
    ) -> bool {
        self.run_inner(false, arr, params, radial, state, input, cmds, events)
    }

    #[expect(clippy::too_many_arguments, reason = "вход кадра — плоские данные")]
    fn run_inner<A: Clone>(
        &mut self,
        rebuild: bool,
        arr: &dyn Arrangement,
        params: &Params<'_>,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
        input: &FrameInput<'_>,
        cmds: &[Command],
        events: &mut Vec<RadialEvent<A>>,
    ) -> bool {
        let before = snapshot(state);
        let input = FrameInput {
            capacity: input.capacity.min(arr.fit_capacity(params)).max(1),
            ..*input
        };

        // Чипы прошлого кадра — кандидаты на анимацию закрытия.
        let old_open = self.frame.open;
        self.scratch.clear();
        if old_open.is_some() {
            self.scratch
                .extend(
                    self.frame
                        .chips
                        .iter()
                        .zip(&self.chip_shapes)
                        .map(|(c, &shape)| ClosingChip {
                            id: c.id,
                            shape,
                            flags: c.flags,
                        }),
                );
        }

        if rebuild {
            self.frame.build(radial, state, &input, events);
        }
        for &cmd in cmds {
            if apply(cmd, radial, &self.frame, state, &input, events) {
                self.frame.build(radial, state, &input, events);
            }
        }

        let open = self.frame.open;
        if old_open.is_some() && open != old_open {
            std::mem::swap(&mut self.closing, &mut self.scratch);
            self.closing_parent = old_open;
        } else if open.is_some() && open == self.closing_parent {
            self.end_closing();
        }

        // Раскладка по итоговому состоянию (свёрнутость — из кадра).
        let params = &Params {
            collapsed: self.frame.collapsed,
            ..*params
        };
        arr.layout(self.frame.items.len(), params, &mut self.slots);
        self.decor = arr.decor(params);
        match self.frame.open_slot.and_then(|i| self.slots.get(i)) {
            Some(s) => arrange::layout_chips(
                s.chip,
                self.frame.chips.len(),
                params.style,
                params.chip_bounds,
                &mut self.chip_shapes,
            ),
            None => self.chip_shapes.clear(),
        }
        snapshot(state) != before
    }

    /// Кадр последнего [`Self::run`].
    pub(crate) fn frame(&self) -> &Frame {
        &self.frame
    }

    /// Места раскладки: `slots()[i]` ↔ `frame().items[i]`.
    pub(crate) fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// Формы чипов: `chip_shapes()[j]` ↔ `frame().chips[j]`.
    pub(crate) fn chip_shapes(&self) -> &[Shape] {
        &self.chip_shapes
    }

    pub(crate) fn decor(&self) -> &Decor {
        &self.decor
    }

    /// Чипы, закрывающиеся анимацией (после закрытия, сворачивания, смены
    /// страницы или состава). Живут до [`Self::end_closing`] (её зовёт
    /// рисование, когда анимация закрытия кончилась) или до повторного
    /// раскрытия того же узла.
    pub(crate) fn closing_chips(&self) -> &[ClosingChip] {
        &self.closing
    }

    /// Анимация закрытия чипов кончилась.
    pub(crate) fn end_closing(&mut self) {
        self.closing.clear();
        self.closing_parent = None;
    }

    /// Цель в точке `p` по точным формам: чипы (сверху), затем хаб, затем места
    /// кольца. Свёрнутая панель отвечает только хабом; закрывающиеся чипы не
    /// интерактивны.
    #[must_use]
    pub(crate) fn resolve(&self, p: Pos2) -> Option<TargetKey> {
        let collapsed = self.frame.collapsed;
        if !collapsed && let Some(j) = self.chip_shapes.iter().position(|s| s.contains(p)) {
            return Target::Chip(j).key(&self.frame);
        }
        if self.decor.hub.contains(p) {
            return Some(TargetKey::Hub);
        }
        if collapsed {
            return None;
        }
        let i = self.slots.iter().position(|s| s.shape.contains(p))?;
        Target::Slot(i).key(&self.frame)
    }
}
