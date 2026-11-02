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
//! - [`pan`] — сдвиг поля сот: показанный сдвиг с анимацией возврата, сдвиг
//!   фильтром к первому совпадению;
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
pub(crate) mod pan;

#[cfg(test)]
mod tests;

use egui::emath::TSTransform;
use egui::{LayerId, Pos2, Rect, Vec2};

use crate::anim;

use crate::arrange::{self, Arrangement, Decor, HubKind, ListAnchor, ListLayout, Params, Slot};
use crate::geom::{Class, Shape};
use crate::model::{Radial, RadialId};
use crate::present::{self, Presentation, Seen, Timing};
use crate::state::RadialState;

use command::{Command, apply, snapshot};
use events::RadialEvent;
use frame::{Flags, Frame, FrameInput, ItemKind, Target, TargetKey};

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
    /// Список детей класса `Tiny` (вместо чипов по дуге): подложка, видимая
    /// часть, прокрутка; `None` — чипы по дуге или ничего не раскрыто.
    list: Option<ListLayout>,
    /// Вход последней раскладки списка (перекладка при прокрутке).
    list_anchor: Option<ListAnchor>,
    /// Прокрутка списка, pt (с нуля при смене раскрытого узла).
    list_scroll: f32,
    /// Узел, для которого ведётся прокрутка.
    list_parent: Option<RadialId>,
    /// Позиции мест последней раскладки (`Item::pos` кадра) у раскладок с
    /// позициями; пусто — место `i` в позиции `i`. Сначала узлы и циклический
    /// узел, затем свободные слоты.
    positions: Vec<u16>,
    /// Заглушки незанятых позиций (`Arrangement::placeholders`).
    placeholders: Vec<Shape>,
    /// Класс размера последнего [`Self::run`] (список детей `Tiny` при
    /// [`Self::relayout`]).
    class: Class,
    /// Вместимость страницы последнего [`Self::run`] (заглушки).
    capacity: usize,
    /// Обрезка мест последней раскладки (`Arrangement::clip`, R12).
    clip: Option<Rect>,
    /// Позы целей последнего [`Self::present`] (A1).
    shown: Presentation,
    /// Снимок показанного изображения (по нему — нажатие, наведение,
    /// удержание следующего прохода).
    seen: Seen,
    /// Координаты слоя панели → координаты слоя списка класса `Tiny` (A8:
    /// список — экранное меню у преобразованного якоря) и рамка списка в его
    /// координатах (окно).
    list_space: TSTransform,
    list_clip: Rect,
    /// Слой корня панели последнего кадра (цели мест и хаба).
    panel_layer: Option<LayerId>,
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
                kind: HubKind::Button,
            },
            closing: Vec::new(),
            closing_parent: None,
            scratch: Vec::new(),
            list: None,
            list_anchor: None,
            list_scroll: 0.0,
            list_parent: None,
            positions: Vec::new(),
            placeholders: Vec::new(),
            class: Class::Full,
            capacity: 0,
            clip: None,
            shown: Presentation::default(),
            seen: Seen::default(),
            list_space: TSTransform::IDENTITY,
            list_clip: Rect::EVERYTHING,
            panel_layer: None,
        }
    }
}

impl Engine {
    /// Кадр панели: построить кадр, применить `cmds` по порядку (каждая — к
    /// свежему кадру; после изменившей состояние кадр пересобирается), разложить
    /// места и чипы.
    ///
    /// Возвращает `true`, если состояние изменилось (командой, приведением к
    /// составу или автопереходом фильтра). Кадр по этому признаку размещение
    /// **не** просит: оно сравнивает эффективные состояния кадра (вход,
    /// приведённый вход, итог, итог прошлого кадра — `place::wake`, A7), иначе
    /// приложение, каждый кадр пишущее один и тот же мусор, держало бы панель
    /// в вечной перерисовке.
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
        // Позиции — по раскладке (вход их не задаёт); вместимость не больше
        // числа позиций.
        let positions = arr.positions(params).min(usize::from(u16::MAX));
        let mut capacity = input.capacity.min(arr.fit_capacity(params));
        if positions > 0 {
            capacity = capacity.min(positions);
        }
        let input = FrameInput {
            capacity: capacity.max(1),
            positions,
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
        let was_list = self.list.is_some();
        if old_open.is_some() && open != old_open && !was_list {
            std::mem::swap(&mut self.closing, &mut self.scratch);
            self.closing_parent = old_open;
        } else if open.is_some() && open == self.closing_parent {
            self.end_closing();
        } else if was_list && open != old_open {
            // Список закрывается сразу, как меню (без анимации закрытия).
            self.end_closing();
        }
        if open != self.list_parent {
            self.list_parent = open;
            self.list_scroll = 0.0;
        }

        self.class = input.class;
        self.capacity = input.capacity;
        self.relayout(arr, params);
        snapshot(state) != before
    }

    /// Разложить места, декор, заглушки и чипы (или список) по кадру
    /// последнего [`Self::run`] — без сборки кадра и команд. Хвост
    /// [`Self::run`]; тяга поля зовёт его сама со свежим сдвигом в том же
    /// кадре (R7). Свёрнутость — из кадра.
    pub(crate) fn relayout(&mut self, arr: &dyn Arrangement, params: &Params<'_>) {
        self.positions.clear();
        if arr.positions(params) > 0 {
            self.positions
                .extend(self.frame.items.iter().map(|it| it.pos));
        }
        // Занятые позиции — узлы и циклический (свободные слоты — в конце).
        let used = self
            .frame
            .items
            .iter()
            .take_while(|it| !matches!(it.kind, ItemKind::Free { .. }))
            .count()
            .min(self.positions.len());
        let capacity = self.capacity;
        let params = &Params {
            collapsed: self.frame.collapsed,
            positions: &self.positions,
            ..*params
        };
        arr.layout(self.frame.items.len(), params, &mut self.slots);
        self.decor = arr.decor(params);
        self.clip = arr.clip(params);
        arr.placeholders(
            &self.positions[..used],
            capacity,
            params,
            &mut self.placeholders,
        );
        self.list = None;
        self.list_anchor = None;
        match self.frame.open_slot.and_then(|i| self.slots.get(i)) {
            Some(s) if self.class == Class::Tiny && !self.frame.chips.is_empty() => {
                // Якорь и рамка — в координатах слоя списка (A8): узел,
                // центр и квадрат панели переводятся преобразованием слоёв,
                // строки — экранного кегля.
                let sp = self.list_space;
                let panel = Rect::from_center_size(params.center, Vec2::splat(params.diameter));
                let a = ListAnchor {
                    node: sp * s.shape.bounds(),
                    center: sp * params.center,
                    panel: sp * panel,
                    bounds: (sp * params.list_bounds).intersect(self.list_clip),
                };
                self.list_anchor = Some(a);
                self.relayout_list();
            }
            Some(s) => arrange::layout_chips(
                s.chip,
                self.frame.chips.len(),
                params.style,
                params.chip_bounds,
                &mut self.chip_shapes,
            ),
            None => self.chip_shapes.clear(),
        }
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

    /// Обрезка мест последней раскладки (R12): места и невидимый хаб поля
    /// вне неё не видны и не цели (`None` — без обрезки).
    pub(crate) fn clip(&self) -> Option<Rect> {
        self.clip
    }

    /// Заглушки незанятых позиций последней раскладки (пунктир сот).
    pub(crate) fn placeholders(&self) -> &[Shape] {
        &self.placeholders
    }

    /// Чипы, закрывающиеся анимацией (после закрытия, сворачивания, смены
    /// страницы или состава). Живут до [`Self::end_closing`] (её зовёт
    /// рисование, когда анимация закрытия кончилась) или до повторного
    /// раскрытия того же узла.
    pub(crate) fn closing_chips(&self) -> &[ClosingChip] {
        &self.closing
    }

    /// Список детей класса `Tiny` последнего кадра (`None` — чипы по дуге).
    pub(crate) fn list(&self) -> Option<&ListLayout> {
        self.list.as_ref()
    }

    /// Разложить строки списка по текущей прокрутке.
    fn relayout_list(&mut self) {
        let Some(a) = self.list_anchor else {
            return;
        };
        let l = arrange::layout_list(
            a,
            self.frame.chips.len(),
            self.list_scroll,
            &mut self.chip_shapes,
        );
        self.list_scroll = l.scroll;
        self.list = Some(l);
    }

    /// Прокрутить список на `delta` pt (вниз — больше). `true` — сдвинулся.
    /// Прокрутка до раскладки кадра (`Engine::run`) раскладывается им же;
    /// после — строки перекладываются сразу.
    pub(crate) fn scroll_list(&mut self, delta: f32) -> bool {
        let Some(l) = self.list else {
            return false;
        };
        let s = (self.list_scroll + egui_mods_core::sanitize::finite_or(delta, 0.0))
            .clamp(0.0, l.max_scroll);
        if (s - self.list_scroll).abs() < 1e-3 {
            return false;
        }
        self.list_scroll = s;
        self.relayout_list();
        true
    }

    /// Прокрутить список так, чтобы строка цели `key` была видна. `true` —
    /// сдвинулся.
    pub(crate) fn scroll_list_to(&mut self, key: TargetKey) -> bool {
        let (Some(l), Some(Target::Chip(j))) = (self.list, self.frame.resolve_key(key)) else {
            return false;
        };
        let s = arrange::list_scroll_to(&l, j, self.list_scroll);
        self.scroll_list(s - self.list_scroll)
    }

    /// Анимация закрытия чипов кончилась.
    pub(crate) fn end_closing(&mut self) {
        self.closing.clear();
        self.closing_parent = None;
    }

    /// Позы целей по долям анимаций `t` (A1): места, чипы или строки списка,
    /// хаб. Квадрат панели `square` — центр вылета мест и прижим чипов;
    /// `hub_fades` — хаб проявляется вместе с раскрытием (popup). Зовётся
    /// до регистрации и в рисовании (после команд и перекладки) — оба раза
    /// по текущей раскладке; без выделений после первого кадра.
    pub(crate) fn present(&mut self, t: &Timing, square: Rect, hub_fades: bool) {
        let center = square.center();
        let n = self.frame.items.len().min(self.slots.len());
        let sh = &mut self.shown;
        sh.slots.clear();
        for (i, (slot, item)) in self.slots.iter().zip(&self.frame.items).enumerate() {
            sh.slots
                .push(if matches!(item.kind, ItemKind::Free { .. }) {
                    // Свободный слот — плитка-заглушка на своём месте: не
                    // вылетает, проявляется с кольцом.
                    present::Pose {
                        shape: slot.shape,
                        p: t.ring.clamp(0.0, 1.0),
                        q: 1.0,
                        scale: 1.0,
                    }
                } else {
                    present::slot_pose(t, i, n, center, slot.shape)
                });
        }
        sh.hub = !(hub_fades && t.expand <= 0.0);
        sh.chips.clear();
        sh.list_card = false;
        if let Some(l) = &self.list {
            // Строки меню проявляются ступенькой по видимым (без вылета),
            // подложка — сразу целиком.
            sh.list_card = t.expand > 0.0;
            let m = present::visible_rows(l).min(self.frame.chips.len());
            let mut shown = 0;
            for &shape in &self.chip_shapes {
                let p = if present::row_visible(shape.bounds(), l.viewport) {
                    let p = anim::stagger(t.chips, shown.min(m.saturating_sub(1)), m, t.chip_per);
                    shown += 1;
                    if sh.list_card { p } else { 0.0 }
                } else {
                    0.0
                };
                sh.chips.push(present::Pose {
                    shape,
                    p,
                    q: 1.0,
                    scale: 1.0,
                });
            }
        } else {
            let from = self
                .frame
                .open_slot
                .and_then(|i| self.slots.get(i))
                .map_or(center, |s| present::center_of(s.shape));
            let m = self.frame.chips.len();
            for (j, &shape) in self.chip_shapes.iter().enumerate() {
                let p = anim::stagger(t.chips, j, m, t.chip_per);
                sh.chips
                    .push(present::chip_pose(p, from, shape, square, t.chip_spring));
            }
        }
    }

    /// Системы координат кадра (A8): слой корня панели `panel`,
    /// преобразование из координат панели в координаты слоя списка `space`
    /// и окно в координатах списка `clip` (рамка списка не выходит за него).
    /// Зовётся до [`Self::run`].
    pub(crate) fn set_surfaces(&mut self, panel: LayerId, space: TSTransform, clip: Rect) {
        self.panel_layer = Some(panel);
        self.list_space = if valid_space(space) {
            space
        } else {
            TSTransform::IDENTITY
        };
        self.list_clip = if clip.is_finite() && clip.is_positive() {
            clip
        } else {
            Rect::EVERYTHING
        };
    }

    /// Слой корня панели (`None` — кадра ещё не было).
    pub(crate) fn panel_layer(&self) -> Option<LayerId> {
        self.panel_layer
    }

    /// Позы целей последнего [`Self::present`].
    pub(crate) fn presentation(&self) -> &Presentation {
        &self.shown
    }

    /// Запомнить показанное изображение прохода `pass` (после рисования):
    /// цели в порядке перекрытия — чипы и строки, хаб, затем места (верхние
    /// первыми: позже нарисованное лежит выше; свободные слоты — заглушки под
    /// сотами). Свёрнутая панель — только хаб; закрывающиеся чипы не цели.
    pub(crate) fn seal(&mut self, pass: u64) {
        let frame = &self.frame;
        let hub =
            (self.decor.kind != HubKind::FocusOnly && self.shown.hub).then_some(self.decor.hub);
        let list = self
            .list
            .filter(|_| self.shown.list_card)
            .map(|l| (l.card, l.viewport));
        let seen = &mut self.seen;
        // Только хаб — свёрнутая панель и класс `Hub` (места и чипы не цели).
        let hub_only = frame.collapsed || self.class == Class::Hub;
        seen.begin(pass, hub_only, self.clip, hub, list);
        let shown = |i: usize| self.shown.slots.get(i).filter(|p| p.shown());
        for (i, item) in frame.items.iter().enumerate().rev() {
            if !matches!(item.kind, ItemKind::Free { .. })
                && let Some(p) = shown(i)
            {
                seen.push_slot(item.key(), p.shape);
            }
        }
        for (i, item) in frame.items.iter().enumerate() {
            if matches!(item.kind, ItemKind::Free { .. })
                && let Some(p) = shown(i)
            {
                seen.push_slot(item.key(), p.shape);
            }
        }
        for (j, pose) in self.shown.chips.iter().enumerate().rev() {
            if pose.shown()
                && let Some(key) = Target::Chip(j).key(frame)
            {
                seen.push_chip(key, pose.shape);
            }
        }
    }

    /// Цель по изображению прошлого прохода (`pass` — текущий): то, что
    /// пользователь видел, нажимая. `p` — точка в координатах слоя панели,
    /// `list` — она же в координатах слоя списка (A8).
    #[must_use]
    pub(crate) fn resolve_seen(&self, pass: u64, p: Pos2, list: Pos2) -> Option<TargetKey> {
        self.seen.resolve(pass, p, list)
    }

    /// Показанная в прошлом проходе форма цели `key`.
    #[must_use]
    pub(crate) fn seen_shape(&self, pass: u64, key: TargetKey) -> Option<Shape> {
        self.seen.shape_of(pass, key)
    }

    /// Цель в точке `p` по точным формам: чипы (сверху), затем хаб, затем места
    /// кольца (свободные слоты — только те, что в кадре; заглушки — нет).
    /// Свёрнутая панель отвечает только хабом; закрывающиеся чипы не
    /// интерактивны. Хаб `HubKind::FocusOnly` не цель указателя (R9); места
    /// вне обрезки раскладки (R12) — не цели.
    ///
    /// Эталон **конечной** раскладки для тестов движка: ввод разрешается по
    /// показанному ([`Self::resolve_seen`], A1).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn resolve(&self, p: Pos2) -> Option<TargetKey> {
        let collapsed = self.frame.collapsed;
        if !collapsed && let Some(l) = &self.list {
            // Список — свой слой поверх панели: подложка закрывает то, что
            // под ней; строка попадает только в видимой части.
            if l.card.contains(p) {
                if !l.viewport.contains(p) {
                    return None;
                }
                let j = self.chip_shapes.iter().position(|s| s.contains(p))?;
                return Target::Chip(j).key(&self.frame);
            }
        } else if !collapsed && let Some(j) = self.chip_shapes.iter().position(|s| s.contains(p)) {
            return Target::Chip(j).key(&self.frame);
        }
        if self.decor.kind != HubKind::FocusOnly && self.decor.hub.contains(p) {
            return Some(TargetKey::Hub);
        }
        if collapsed || self.clip.is_some_and(|c| !c.contains(p)) {
            return None;
        }
        let i = self.slots.iter().position(|s| s.shape.contains(p))?;
        Target::Slot(i).key(&self.frame)
    }
}

/// Преобразование слоёв допустимо (`input::valid_transform`).
fn valid_space(t: TSTransform) -> bool {
    input::valid_transform(t)
}
