//! События и выход панели (спека §5.5).

use egui::{Context, Id, LayerId, Pos2, Rect};

use crate::geom::Class;
use crate::model::RadialId;
use crate::place::pin::Anchor;

/// Событие панели за кадр. Действие `A` возвращается только у узла-действия;
/// управляющие узлы шлют свои события (`Toggled`, `Stepped`).
///
/// `#[non_exhaustive]`: новые события не ломают `match` приложения — нужна
/// ветка `_ => {}`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum RadialEvent<A> {
    /// Выбран узел-действие (или чип-действие).
    Action(A),
    /// Переключатель просит новое состояние `on` (приложение применяет сам).
    Toggled {
        /// Узел.
        id: RadialId,
        /// Новое состояние.
        on: bool,
    },
    /// Шаг просит новое значение (уже зажато в диапазон).
    Stepped {
        /// Узел.
        id: RadialId,
        /// Новое значение.
        value: f32,
    },
    /// Выбор (`Selection::Persistent` — при смене выбора, `Momentary` — при
    /// каждом выборе, `None` — никогда).
    Selected(RadialId),
    /// Узел раскрыт (его дети показаны чипами).
    Opened(RadialId),
    /// Сменилась страница кольца (циклический узел, автопереход фильтра).
    PageChanged(usize),
    /// Запрошен свободный слот позиции `k` (`HexOrbit::slots`,
    /// `HexField::slots`): приложение добавляет узел и пишет
    /// `RadialState::slots[k] = Some(id)`.
    SlotRequested(usize),
    /// Панель свёрнута (`true`) или развёрнута.
    Collapsed(bool),
    /// HUD перенесён и отпущен: центр квадрата в координатах рамки
    /// (`Host`; от её левого верхнего угла). Положение уже записано в
    /// `RadialState::placement` — сохраните состояние.
    Moved(Pos2),
    /// HUD закреплён у якоря (отпускание тяги в пределах порога магнита,
    /// `Orbit::pinning`); приходит после `Moved` того же кадра.
    Pinned(Anchor),
    /// Закреплённый HUD откреплён тягой дальше `unpin_distance` (в кадре
    /// тяги, не при отпускании) и стал свободным.
    Unpinned,
    /// Нажато `Orbit::dock_request_key`: приложение просит встроить панель
    /// в раскладку (слот выбирает оно).
    DockRequested,
    /// Нажат хаб в классе `Hub` (что показать — решает приложение).
    HubClicked,
    /// Popup закрыт (Esc, клик вне, выбор).
    Closed,
    /// Идёт удержание узла с `hold_to_confirm`: доля `t` в `0..=1`.
    HoldProgress {
        /// Узел.
        id: RadialId,
        /// Доля удержания.
        t: f32,
    },
    /// Удержание отменено.
    HoldCancelled {
        /// Узел.
        id: RadialId,
    },
}

/// Результат кадра панели.
///
/// `events` в простое пуст и памяти не выделяет (`Vec::new`).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RadialOutput<A> {
    /// События кадра по порядку.
    pub events: Vec<RadialEvent<A>>,
    /// Первое совпадение фильтра в порядке видимости (выключенные узлы
    /// пропускаются).
    pub first_match: Option<RadialId>,
    /// Указатель над узлом или хабом — надёжный сигнал для хоста «клик —
    /// панели, а не миру».
    pub pointer_over: bool,
    /// Занятая панелью площадь (у HUD считается самой панелью).
    pub used_rect: Rect,
    /// Класс размера.
    pub class: Class,
    /// Панель держит фокус клавиатуры (хаб в фокусе; внутри — roving-фокус
    /// движка). При `Focus::Off` всегда `false`.
    pub focused: bool,
    /// Слой панели у `show_hud`/`show_popup` (у встроенных — `None`).
    pub layer: Option<LayerId>,
    /// `Id` экземпляра (память в `ctx.data`): его принимает
    /// [`crate::Orbit::forget`]. У встроенных — `ui.scope_id().with_salt(..)`,
    /// у HUD — `hud_id`, у popup — `Id::NULL.with_salt(..)`.
    pub instance: Id,
    /// Основа `Id` виджетов панели (узлы — [`crate::RadialId::egui_id`]
    /// от неё): без [`crate::Orbit::session`] равна [`Self::instance`], с
    /// ключом сессии — своя у каждого ключа (фокус и захват нажатия прошлой
    /// вкладки к новой не переходят).
    pub widgets: Id,
    /// Ввод указателя отклонён: преобразование слоя панели или списка
    /// (`Context::set_transform_layer`) недопустимо — не конечный сдвиг по
    /// любой оси, нулевой, отрицательный или не конечный масштаб. Панель
    /// рисуется, нажатия поглощает без действий, перенос HUD не идёт;
    /// клавиатура работает.
    pub bad_transform: bool,
}

impl<A> Default for RadialOutput<A> {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            first_match: None,
            pointer_over: false,
            used_rect: Rect::NOTHING,
            class: Class::Full,
            focused: false,
            layer: None,
            instance: Id::NULL,
            widgets: Id::NULL,
            bad_transform: false,
        }
    }
}

impl<A> RadialOutput<A> {
    /// За кадр были события (иначе панель в простое: `events` пуст и памяти
    /// не выделял).
    #[must_use]
    pub fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    /// Поднять слой панели наверх его `Order` (`ctx.move_to_top`): HUD,
    /// показанный раньше, окажется над показанными позже. Отрисовка и
    /// попадание меняются согласованно. У встроенных размещений ничего не
    /// делает.
    pub fn bring_to_front(&self, ctx: &Context) {
        if let Some(layer) = self.layer {
            ctx.move_to_top(layer);
        }
    }
}
