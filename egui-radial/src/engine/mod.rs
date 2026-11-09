//! Ядро движка (спека §5.1а): всё, что у видов одинаково, — без `Ui`.
//!
//! - [`Engine`] — **единственная** точка входа для размещений (`show`,
//!   `show_in`, `show_hud`, `show_popup`): строит кадр, применяет команды ввода
//!   с пересборкой кадра после каждой, раскладывает места и чипы, разрешает
//!   попадание, ведёт переходы чипов по ключам (уход и возврат, A2);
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
pub(crate) mod gesture;
pub(crate) mod input;
pub(crate) mod keys;
pub(crate) mod live;
pub(crate) mod pan;

#[cfg(test)]
mod tests;

use egui::emath::TSTransform;
use egui::{LayerId, Pos2, Rect, Vec2};

use crate::anim;

use crate::arrange::wheel;
use crate::arrange::{
    self, Arrangement, Backdrop, ChildDeco, ChildIn, Decor, Fold, HubKind, ListAnchor, ListLayout,
    Params, Slot,
};
use crate::geom::{Class, Shape};
use crate::model::{Radial, RadialId};
use crate::present::{self, Presentation, Seen, Timing};
use crate::state::RadialState;

use command::{Command, apply, snapshot};
use events::RadialEvent;
use frame::{Frame, FrameInput, ItemKind, Target, TargetKey};

/// Память колеса в записи экземпляра: «горячий» сектор (его дети раскрыты,
/// R-W6), последняя roving-цель (смена уводит горячий за клавиатурой) и жест.
#[derive(Clone, Debug, Default)]
pub(crate) struct WheelMemory {
    pub(crate) hot: Option<RadialId>,
    pub(crate) gesture: Option<gesture::Gesture>,
    /// Выбор под указателем при последнем разборе `wheel_hot` (сектор и
    /// ребёнок; на отпускании жеста — цель выбора).
    pub(crate) pick: wheel::Pick,
    /// Жест отменён при зажатой кнопке: нового жеста до отпускания нет.
    pub(crate) suppress: bool,
    roving: Option<TargetKey>,
    /// Указатель прошлого кадра: «двигался» — позиция сменилась.
    pub(crate) ptr: Option<Pos2>,
    /// Подпись состава и видимости модели прошлого кадра (`gesture::view_sig`).
    pub(crate) sig: u64,
    /// Горячий выбран указателем (а не клавиатурой): при смене состава под
    /// неподвижным указателем горячий пересчитывается по нему.
    pub(crate) by_pointer: bool,
    /// Повторить выбор под указателем в следующем кадре (состав сменился).
    pub(crate) repick: bool,
    /// Указатель в момент смены сессии (`session(..)`): пока он стоит там
    /// же, это не движение — колесо новой вкладки в покое, горячего нет.
    pub(crate) still: Option<Pos2>,
}

/// Движок экземпляра панели. Живёт между кадрами (в `Memory` по `Id`
/// экземпляра); все буферы переиспользуются.
#[derive(Clone, Debug)]
pub(crate) struct Engine {
    frame: Frame,
    slots: Vec<Slot>,
    chip_shapes: Vec<Shape>,
    decor: Decor,
    /// Подложка вида (R-C2; пусто у видов без неё).
    backdrop: Backdrop,
    /// Декор детей раскрытого узла (лента ряда, линия-указатель, режим).
    child_deco: ChildDeco,
    /// Как появляется место `i` (`Arrangement::fold`, R-F10).
    folds: Vec<Fold>,
    /// Переходы чипов по ключам (A2) и буфер состава кадра для них.
    chip_fx: present::ChipFx,
    chip_keys: Vec<present::ChipKey>,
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
    /// Прижим детей (веер: вся область вида, а не квадрат; `None` — квадрат).
    kids_clamp: Option<Rect>,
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
                card: None,
            },
            backdrop: Backdrop::default(),
            child_deco: ChildDeco::default(),
            folds: Vec::new(),
            kids_clamp: None,
            chip_fx: present::ChipFx::default(),
            chip_keys: Vec::new(),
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
            // Страницы детей — по раскладке (R-C4), как позиции.
            kids_page: arr.kids_page(),
            ..*input
        };

        if rebuild {
            self.frame.build(radial, state, &input, events);
        }
        for &cmd in cmds {
            // «Ещё…» детей (R-C4) — следующая страница детей: память кадра,
            // не состояние приложения; событий нет.
            if cmd == Command::Activate(TargetKey::ChipMore) {
                if self.frame.next_kid_page() {
                    self.frame.build(radial, state, &input, events);
                }
                continue;
            }
            if apply(cmd, radial, &self.frame, state, &input, events) {
                self.frame.build(radial, state, &input, events);
            }
        }

        // Уход и возврат чипов — по ключам, в `Self::present` (A2): там
        // известна показанная поза в момент перехвата.
        let open = self.frame.open;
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
            count: self.frame.items.len(),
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
        self.backdrop.clear();
        arr.backdrop(params, &mut self.backdrop);
        self.folds.clear();
        self.folds
            .extend((0..self.slots.len()).map(|i| arr.fold(i, params)));
        self.list = None;
        self.list_anchor = None;
        self.child_deco.clear();
        let open = self
            .frame
            .open_slot
            .and_then(|i| self.slots.get(i).map(|s| (i, s)));
        match open {
            Some((_, s)) if self.class == Class::Tiny && !self.frame.chips.is_empty() => {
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
            Some((i, s)) => {
                // Дети — раскладкой вида (R-F7, R-W4): по умолчанию чипы по
                // дуге (скошенные сот — с шириной по содержимому, волна 5).
                let chips = &self.frame.chips;
                let style = params.style;
                let width = |j: usize| match (params.chip_width, chips.get(j)) {
                    (Some(m), Some(c)) if c.child_index != usize::MAX => {
                        (m.0)(c.node_index, c.child_index)
                    }
                    _ => style.chip_w,
                };
                let kind = |j: usize| {
                    chips
                        .get(j)
                        .map_or_else(Default::default, |c| c.kind.child_kind())
                };
                let c = ChildIn {
                    slot: s,
                    slot_index: i,
                    count: chips.len(),
                    width: &width,
                    kind: &kind,
                    style,
                    bounds: params.chip_bounds,
                };
                arr.children(&c, params, &mut self.chip_shapes, &mut self.child_deco);
            }
            None => self.chip_shapes.clear(),
        }
    }

    /// «Горячий» сектор колеса (R-W6, `FrameInput::open_override`): сменилась
    /// roving-цель — горячий следует за клавиатурой (ребёнок — родитель);
    /// `pointer` (экранная точка в координатах раскладки; `Some` — только
    /// когда указатель двигался, а не покоится над колесом, иначе он отбирал
    /// бы горячий у клавиатуры) — по `wheel_pick` (`gesture = false`: по
    /// формам, гистерезис `R1 + 90`; `true` — «смах» жеста). Горячий, которого
    /// нет на странице, снимается. Результат — в `mem.hot` и возвращается;
    /// он вступает в кадр следующим `run` с `FrameInput::with_open_override`.
    /// Без выделений.
    pub(crate) fn wheel_hot<A>(
        &self,
        radial: &Radial<'_, A>,
        params: &Params<'_>,
        mem: &mut WheelMemory,
        pointer: Option<Pos2>,
        roving: Option<TargetKey>,
        gesture: bool,
    ) -> Option<RadialId> {
        let frame = &self.frame;
        if roving != mem.roving {
            mem.roving = roving;
            let sector = match roving {
                Some(TargetKey::Node(id)) => Some(id),
                Some(TargetKey::Chip(id)) => radial.find(id).and_then(|v| v.parent),
                _ => None,
            };
            if let Some(id) = sector.filter(|&id| frame.resolve_key(TargetKey::Node(id)).is_some())
            {
                mem.hot = Some(id);
                mem.by_pointer = false;
            }
        }
        if let Some(p) = pointer {
            let d = wheel::WheelDims::of(params.scale, params.wheel);
            let c = Pos2::new(
                egui_mods_core::sanitize::finite_or(params.center.x, 0.0),
                egui_mods_core::sanitize::finite_or(params.center.y, 0.0),
            );
            let hot_slot = mem
                .hot
                .and_then(|id| match frame.resolve_key(TargetKey::Node(id)) {
                    Some(Target::Slot(i)) => Some(i),
                    _ => None,
                });
            let local = Rect::from_min_max(
                params.chip_bounds.min - c.to_vec2(),
                params.chip_bounds.max - c.to_vec2(),
            );
            let kids = |s: usize| {
                let item = frame.items.get(s)?;
                if !matches!(item.kind, ItemKind::Node { .. }) {
                    return None;
                }
                // Кадр движка — прошлый, а `radial` приложение могло уже
                // изменить (узлов стало меньше, у узла появились или пропали
                // дети): дети — по id из текущей модели, а не по флагам и
                // индексу прошлого кадра.
                let total = radial
                    .find(item.id?)?
                    .node()
                    .children()
                    .iter()
                    .filter(|c| c.data().is_visible())
                    .count()
                    .min(wheel::TILES_MAX);
                if total == 0 {
                    return None;
                }
                // У раскрытого сектора дети — те, что на странице сейчас
                // (последняя страница короче первой); у нового горячего
                // страница сбрасывается, и детей столько же, сколько на первой.
                let total = if frame.open_slot == Some(s) && !frame.chips.is_empty() {
                    frame.chips.len()
                } else {
                    total
                };
                Some(match params.children {
                    arrange::ChildrenStyle::Tiles => wheel::KidsGeom::Tiles { k: s, n: total },
                    arrange::ChildrenStyle::Callouts => {
                        wheel::KidsGeom::Callouts(wheel::callouts(s, total, &d, Pos2::ZERO, local))
                    }
                })
            };
            let pick = wheel::wheel_pick(p - c, hot_slot, frame.items.len(), &kids, &d, gesture);
            mem.pick = pick;
            mem.by_pointer = true;
            mem.hot = pick
                .sector
                .and_then(|s| frame.items.get(s))
                .and_then(|it| it.id);
        }
        if mem
            .hot
            .is_some_and(|id| frame.resolve_key(TargetKey::Node(id)).is_none())
        {
            mem.hot = None;
        }
        mem.hot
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

    /// Подложка вида последней раскладки (R-C2).
    pub(crate) fn backdrop(&self) -> &Backdrop {
        &self.backdrop
    }

    /// Как появляются места последней раскладки (`Arrangement::fold`).
    pub(crate) fn folds(&self) -> &[Fold] {
        &self.folds
    }

    /// Область прижима детей (веер — вся область вида); `None` — квадрат
    /// панели. Зовётся до [`Self::present`].
    pub(crate) fn set_kids_clamp(&mut self, area: Option<Rect>) {
        self.kids_clamp = area.filter(|r| r.is_finite() && r.is_positive());
    }

    /// Декор детей раскрытого узла последней раскладки.
    pub(crate) fn child_deco(&self) -> &ChildDeco {
        &self.child_deco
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

    /// Идёт переход чипа (уход или возврат, A2): кадры нужны.
    #[must_use]
    pub(crate) fn chip_transitions(&self) -> bool {
        self.chip_fx.active()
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

    /// Забыть переходы чипов (повторный показ popup: прошлые уходы не
    /// доигрываются).
    pub(crate) fn end_chip_transitions(&mut self) {
        self.chip_fx.clear();
        self.shown.exits.clear();
    }

    /// Позы целей по долям анимаций `t` (A1): места, чипы или строки списка,
    /// хаб. Квадрат панели `square` — центр вылета мест и прижим чипов;
    /// `hub_fades` — хаб проявляется вместе с раскрытием (popup). Зовётся
    /// до регистрации и в рисовании (после команд и перекладки) — оба раза
    /// по текущей раскладке; без выделений после первого кадра.
    pub(crate) fn present(&mut self, t: &Timing, square: Rect, hub_fades: bool) {
        let center = square.center();
        // Дети прижимаются к своей области (веер), иначе — к квадрату.
        let clamp = self.kids_clamp.unwrap_or(square);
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
                        fade: 1.0,
                    }
                } else {
                    let fold = self.folds.get(i).copied().unwrap_or_default();
                    present::slot_pose(t, i, n, center, slot.shape, fold)
                });
        }
        sh.hub = !(hub_fades && t.expand <= 0.0);
        // Подложка вида — с раскрытием (свёрнутая панель её не показывает).
        sh.backdrop = t.expand > 0.0 && !self.frame.collapsed && !self.backdrop.parts.is_empty();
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
                    fade: 1.0,
                });
            }
        }
        let from = self
            .frame
            .open_slot
            .and_then(|i| self.slots.get(i))
            .map_or(center, |s| present::center_of(s.shape));
        if self.list.is_none() {
            let m = self.frame.chips.len();
            for (j, &shape) in self.chip_shapes.iter().enumerate() {
                let p = anim::stagger(t.chips, j, m, t.chip_per);
                sh.chips
                    .push(present::chip_pose(p, from, shape, clamp, t.chip_spring));
            }
        }
        // Уход и возврат по ключам (A2): по составу этого кадра против
        // прошлого вызова, в момент `t.now`.
        self.chip_keys.clear();
        self.chip_keys.extend(
            self.frame
                .chips
                .iter()
                .zip(&self.chip_shapes)
                .map(|(c, &shape)| present::ChipKey {
                    id: c.id,
                    flags: c.flags,
                    shape,
                }),
        );
        self.chip_fx.update(
            t,
            self.list.is_some(),
            from,
            clamp,
            &self.chip_keys,
            &mut sh.chips,
            &mut sh.exits,
        );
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
    /// сотами). Свёрнутая панель — только хаб; уходящие чипы не цели (поглощают).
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
        // Подложка и лента ряда — поглощение без действия (R-C2): только
        // показанные.
        let backdrop: &[_] = if self.shown.backdrop && !hub_only {
            &self.backdrop.parts
        } else {
            &[]
        };
        let kids = self.list.is_none() && self.shown.chips.iter().any(present::Pose::shown);
        let kid_plate: &[_] = if kids && !hub_only {
            &self.child_deco.plate_parts
        } else {
            &[]
        };
        seen.begin(pass, hub_only, self.clip, hub, list, backdrop, kid_plate);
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
        // Уходящие чипы (A2) — поверх чипов: поглощают без действия.
        for (_, _, pose) in self.shown.exits.iter().rev() {
            if pose.shown() {
                seen.push_ghost(pose.shape);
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

    /// Прямоугольник видимой заглушки (уходящий чип, сворачивающийся узел)
    /// под точкой `p` слоя панели по изображению прошлого прохода: покрытие
    /// слоя (A5) — нарисованное поглощает.
    #[must_use]
    pub(crate) fn seen_absorber(&self, pass: u64, p: Pos2) -> Option<Rect> {
        self.seen.absorber(pass, p)
    }

    /// Показанная в прошлом проходе форма цели `key`.
    #[must_use]
    pub(crate) fn seen_shape(&self, pass: u64, key: TargetKey) -> Option<Shape> {
        self.seen.shape_of(pass, key)
    }

    /// Цель в точке `p` по точным формам: чипы (сверху), затем хаб, затем места
    /// кольца (свободные слоты — только те, что в кадре; заглушки — нет).
    /// Свёрнутая панель отвечает только хабом; уходящие чипы не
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
