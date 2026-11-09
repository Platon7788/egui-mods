//! Вид «Колесо» (спека §9.4, R-W1–R-W9): публичный билдер [`Wheel`] над
//! движком и раскладкой `WheelArrangement`.
//!
//! Восемь секторов-четырёхугольников по `45°` вокруг восьмигранного центра,
//! позиция `0` — сверху, дальше по часовой. Дети сектора под указателем
//! (или в roving-фокусе) — плитки над ним ([`ChildrenStyle::Tiles`],
//! умолчание) или выноски сбоку ([`ChildrenStyle::Callouts`]). Рисование —
//! `crate::paint::wheel`.
//!
//! # Открытие командой приложения и жест
//!
//! «Открыть колесо» — это [`Wheel::show_popup`]: точка `anchor` — центр
//! колеса (квадрат прижат к окну), кадр, в котором `open` сменился с `false`
//! на `true`, — момент открытия; отдельного метода нет (R-W1). Если
//! приложение открыло колесо **нажатием** кнопки мыши и кнопка ещё
//! зажата в этом кадре, начинается жест «нажал — смахнул — отпустил»: пока
//! кнопка зажата, ввод пассивный (наведение egui не используется, цель — по
//! углу и радиусу, «смах» за обод выбирает ребёнка), мир под колесом не
//! панорамируется. Отпускание после смещения больше порога и над целью —
//! выбор (`RadialEvent::Action` и `Closed` у popup); отпускание без смещения
//! оставляет колесо открытым в режиме «щелчком» (наведение и клик по
//! формам, цифры `1`–`8`, стрелки, Enter, Esc); отпускание в центре после
//! смаха — отмена (у popup — `Closed`). Esc, потеря фокуса окна и уход
//! указателя отменяют жест без действия. Тот же жест начинается и в
//! режиме «щелчком»: нажатие на секторе, плитке или центре и тяга.
//!
//! # Клик мира после жеста без сдвига (R-W9)
//!
//! egui решает клик до кода колеса, и крейт этого исправить не может:
//! если приложение открыло колесо нажатием на своём холсте и кнопку
//! отпустили **без сдвига** (не дальше `max_click_dist` egui, 6 pt), холст
//! получит `clicked()` этой кнопки. Мир обязан обрабатывать ввод после UI и
//! игнорировать клик, пока [`crate::RadialOutput::pointer_over`] истинен
//! (он истинен и в кадре отпускания жеста). Сдвиг больше `max_click_dist`
//! клика миру не даёт ни с жестом, ни без.

use std::time::Duration;

use egui::{Align2, AsIdSalt, Context, Id, KeyboardShortcut, Order, Pos2, Vec2};

pub use crate::arrange::ChildrenStyle;
use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;
use crate::view::{Core, View, ViewKind, ViewOpts, core_builders, placements};

/// Колесо жестов: до восьми секторов по `45°` вокруг центра.
///
/// ```no_run
/// # fn f(ctx: &egui::Context, at: egui::Pos2, open: bool, state: &mut egui_radial::RadialState) {
/// use egui_radial::{Node, Radial, Wheel};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Поиск", 2));
/// let out = Wheel::new("tools").show_popup(ctx, at, open, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Квадрат колеса (364 pt при масштабе 1 с полосой плиток, меньше —
/// ужимается вместе с областью) стоит по центру размещения; у
/// [`Self::show_popup`] и [`Self::show_hud`] центр прижат так, чтобы
/// колесо целиком лежало в окне или рамке. Название и подсказка наведённого —
/// в центре колеса; подписи секторов — по [`Self::labels`] (сокращение по
/// ширине сектора). Клавиатура: цифры `1`–`8` — выбор сектора, `←`/`→` — по
/// кругу, `↑` — к детям, `↓` — обратно, Enter/Space — выбор, Esc — из детей,
/// затем закрыть popup.
#[derive(Clone, Debug)]
#[must_use]
pub struct Wheel<'a> {
    pub(crate) core: Core<'a>,
    children: ChildrenStyle,
    plate: bool,
}

impl<'a> Wheel<'a> {
    /// Колесо с солью `id` и восемью местами. У встроенных размещений `Id`
    /// экземпляра — `ui.scope_id().with_salt(IdSalt::new(id))`; два
    /// экземпляра на одном `Id` в одном проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            core: Core::new(id, 8),
            children: ChildrenStyle::default(),
            plate: true,
        }
    }

    /// Дети раскрытого сектора (по умолчанию [`ChildrenStyle::Tiles`]).
    /// Постоянная настройка, без автоматики: место детей у жеста не должно
    /// меняться по ходу взаимодействия.
    pub fn children(mut self, children: ChildrenStyle) -> Self {
        self.children = children;
        self
    }

    /// Подложка под секторами (по умолчанию **включена**, утверждённый вид
    /// v7): оффсет 6 pt вокруг центра и занятых секторов с фаской «ровный
    /// отступ», над раскрытыми плитками — ступень на тот же отступ; зазоры
    /// между секторами — цвета подложки. Тон — как у подложки веера (`bg`,
    /// сдвинутый к `node_bg`, непрозрачность `0,78·fill_opacity`, контур
    /// `line` 1 px внутри), из [`RadialStyle`] — мост темы тот же. Подложка
    /// поглощает ввод (нажатие на неё — не команда и не «нажатие вне» popup,
    /// у HUD мир под ней не получает ввод; за её краем — получает) и входит в
    /// [`crate::RadialOutput::pointer_over`]. `false` — без подложки: зазоры
    /// прозрачны, пустые позиции пропускают ввод миру.
    pub fn plate(mut self, on: bool) -> Self {
        self.plate = on;
        self
    }
}

impl<'a> View<'a> for Wheel<'a> {
    fn core(&self) -> &Core<'a> {
        &self.core
    }

    fn opts(&self) -> ViewOpts {
        ViewOpts {
            kind: ViewKind::Wheel,
            slots: false,
            pan: false,
            lens: false,
            parallax: false,
            corner: crate::fan::Corner::Auto,
            children: self.children,
            plate: self.plate,
        }
    }
}

core_builders!(Wheel);
placements!(Wheel);

#[cfg(test)]
mod tests {
    use super::*;

    /// Умолчания и свой билдер пишут поля вида.
    #[test]
    fn builders_write_core_and_opts() {
        let w = Wheel::new("w");
        assert_eq!(w.core.capacity, 8);
        let o = w.opts();
        assert_eq!(o.kind, ViewKind::Wheel);
        assert_eq!(o.children, ChildrenStyle::Tiles);
        let w = w.children(ChildrenStyle::Callouts).capacity(6);
        assert_eq!(w.opts().children, ChildrenStyle::Callouts);
        assert_eq!(w.core.capacity, 6);
    }
}
