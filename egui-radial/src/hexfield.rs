//! Вид «Сотовое поле» (спека §9.2): публичный билдер [`HexField`] над
//! движком и раскладкой `HexFieldArrangement`.
//!
//! До 37 клеток `ring(0..=3)` от центра (сколько помещается в диаметр);
//! места — фиксированные позиции 0..37: центр, затем кольца от верха по
//! часовой стрелке (R10). Хаба нет (R9): центральная клетка — первый узел,
//! вход с клавиатуры — невидимая остановка Tab. Рисование —
//! `crate::paint::hex`.

use std::time::Duration;

use egui::{Align2, AsIdSalt, Context, Id, KeyboardShortcut, Order, Pos2, Vec2};

use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;
use crate::view::{Core, View, ViewKind, ViewOpts, core_builders, placements};

/// Сотовое поле (спека §9.2): до 37 шестигранных клеток от центра.
///
/// ```no_run
/// # fn f(ui: &mut egui::Ui, state: &mut egui_radial::RadialState) {
/// use egui_radial::{HexField, Node, Radial};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Карта", 2));
/// let out = HexField::new("field").show(ui, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Позиции (R10): узел 0 — в центре, следующие — по кольцам `ring(1)`,
/// `ring(2)`, `ring(3)` от верха по часовой стрелке; при страницах
/// циклический узел — последняя позиция `capacity − 1`;
/// `RadialState::slots[k] = Some(id)` ставит узел на позицию `k`. Незанятые
/// клетки `0..capacity` рисуются пунктиром; с [`Self::slots`] они — цели,
/// нажатие шлёт `RadialEvent::SlotRequested(k)`. Клеток столько, сколько
/// колец помещается в диаметр (1, 7, 19 или 37).
///
/// Хаба нет (R9): панель не сворачивается (`RadialState::collapsed`
/// игнорируется), Tab попадает на невидимую остановку, roving-фокус встаёт
/// на центральную клетку, стрелки ходят в сторону (←/→ — по ряду, ↑/↓ —
/// зигзагом по столбцу), Home — центр, End — последняя позиция. Дальние
/// клетки мельче и бледнее значком и подписью (фон и контур те же);
/// название и подсказка — в строке состояния внизу, как у [`crate::Orbit`].
/// Под указателем — лупа и параллакс ([`Self::lens`], [`Self::parallax`]):
/// они меняют только картинку, не попадание.
/// Картинка поля обрезается квадратом панели: клетка за краем квадрата не
/// рисуется и не ловит ввод. В классе `Hub` (диаметр меньше `Size::Fit::min`)
/// — одна шестигранная кнопка-хаб: нажатие шлёт `RadialEvent::HubClicked`.
#[derive(Clone, Debug)]
#[must_use]
pub struct HexField<'a> {
    pub(crate) core: Core<'a>,
    pan: bool,
    slots: bool,
    lens: bool,
    parallax: bool,
}

impl<'a> HexField<'a> {
    /// Поле с солью `id` и 37 местами. У встроенных размещений `Id`
    /// экземпляра — `ui.scope_id().with_salt(IdSalt::new(id))`; два
    /// экземпляра на одном `Id` в одном проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            core: Core::new(id, 37),
            pan: false,
            slots: false,
            lens: true,
            parallax: true,
        }
    }

    /// Тяга поля мышью (по умолчанию **выключена**).
    pub fn pan(mut self, on: bool) -> Self {
        self.pan = on;
        self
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

    /// Лупа под указателем (по умолчанию включена, спека §9.2).
    ///
    /// Пока указатель над клеткой поля (сота, циклический узел, свободный
    /// слот), картинка клетки на расстоянии `d` от указателя увеличена в
    /// `1 + 0,55·g` раза и отодвинута от указателя на `11·k·g·min(1, d/σ)`
    /// (`g = e^(−(d/σ)²)`, `σ = 68·k`, `k = диаметр / 480`); близкие соты
    /// (`g > 0,5`) показывают подписи, приглушение дальних с поднятых
    /// снимается. Сила лупы набирается и гаснет за 0,2 с (делится скоростью
    /// анимаций; гаснет у последнего положения указателя). Кадры лупа просит
    /// только пока сила меняется — неподвижный указатель над полем стоит 0
    /// кадров. Над чипом, хабом, списком, при перекрытии поля другим слоем
    /// (окно, `Area`, popup) и у выключенной панели лупы нет.
    ///
    /// Поднятые соты рисуются поверх остальных по возрастанию `g`: сота под
    /// указателем лежит целиком сверху, между ней и соседями — обычный зазор;
    /// бейджи, знаки шага и подписи соседей под неё не заходят (гаснут или
    /// сужаются). Пустые позиции без [`Self::slots`] лупа не раздувает.
    ///
    /// Попадание, раскладка, регистрация виджетов и AccessKit лупу не видят:
    /// клик всегда достаётся клетке под точкой по её неподвижной форме. При
    /// полной силе лупы нарисованная сота этой клетки всегда содержит
    /// указатель и лежит выше всех. Пока сила растёт или гаснет (0,2 с), у
    /// границ клеток указатель может на мгновение оказаться на краю картинки
    /// соседа — не глубже ~6 % стороны клетки; хит при этом тот же. При
    /// `lens(false)` картинки 93 % клетки (зазоры как в покое), и указатель
    /// не оказывается на картинке чужой клетки.
    pub fn lens(mut self, on: bool) -> Self {
        self.lens = on;
        self
    }

    /// Параллакс картинки поля (по умолчанию включён, спека §9.2): пока
    /// указатель над клеткой поля, картинка каждой клетки сдвигается к нему на
    /// `(указатель − центр квадрата) · 0,07 · (1 − e^(−(d/σ)²)) · сила` — сота
    /// под указателем почти не двигается, дальние — заметнее. Набирается и
    /// гаснет вместе с лупой (та же сила, и при `lens(false)`); хит не
    /// меняет.
    pub fn parallax(mut self, on: bool) -> Self {
        self.parallax = on;
        self
    }
}

impl<'a> View<'a> for HexField<'a> {
    fn core(&self) -> &Core<'a> {
        &self.core
    }

    fn opts(&self) -> ViewOpts {
        ViewOpts {
            kind: ViewKind::HexField,
            slots: self.slots,
            pan: self.pan,
            lens: self.lens,
            parallax: self.parallax,
        }
    }
}

core_builders!(HexField);
placements!(HexField);

#[cfg(test)]
mod tests {
    use super::*;

    /// Умолчания и свои билдеры пишут поля вида.
    #[test]
    fn builders_write_core_and_opts() {
        let f = HexField::new("f");
        assert_eq!(f.core.capacity, 37);
        let o = f.opts();
        assert_eq!(o.kind, ViewKind::HexField);
        assert!(!o.slots && !o.pan && o.lens && o.parallax);
        let f = f
            .slots(true)
            .pan(true)
            .lens(false)
            .parallax(false)
            .capacity(19);
        let o = f.opts();
        assert!(o.slots && o.pan && !o.lens && !o.parallax);
        assert_eq!(f.core.capacity, 19);
    }
}
