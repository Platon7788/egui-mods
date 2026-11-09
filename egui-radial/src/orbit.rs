//! Вид «Орбита» (спека §9.1): публичный билдер [`Orbit`] над движком и
//! раскладкой `OrbitArrangement`.
//!
//! Узлы стоят на кольце вокруг хаба равными углами от верха по часовой
//! стрелке; дети раскрытого узла вылетают чипами по дуге того же угла.
//! Размещения — `show` / `show_in` (`crate::place::inline`), `show_hud`
//! (`crate::place::hud`), `show_popup` (`crate::place::popup`); рисование —
//! `crate::paint`.

use std::time::Duration;

use egui::{Align2, AsIdSalt, Context, Id, KeyboardShortcut, Order, Pos2, Vec2};

use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;
use crate::view::{Core, View, ViewKind, ViewOpts, core_builders, placements};

/// Круговая панель «Орбита» (спека §9.1): узлы на кольце вокруг хаба.
///
/// ```no_run
/// # fn f(ui: &mut egui::Ui, state: &mut egui_radial::RadialState) {
/// use egui_radial::{Node, Orbit, Radial};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Карта", 2));
/// let out = Orbit::new("nav").capacity(8).show(ui, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Клавиатура (спека §7.7): при `Focus::Tab` хаб — единственная остановка
/// Tab; внутри ←/↑ и →/↓ ходят по кольцу (и по чипам), Home/End — края,
/// Enter/Space — выбор (на узле с детьми — раскрыть и перейти к первому
/// чипу), Esc — закрыть чипы и вернуться к родителю, второй Esc отдаёт фокус
/// (у popup — закрывает его). На шаге в фокусе ←/→ меняют значение.
///
/// Элементы управления (спека §5.3, §7.6): переключатель шлёт
/// `RadialEvent::Toggled` (состояние ведёт приложение), шаг — `Stepped`
/// (клик по левой/правой половине, ←/→, колесо при [`Self::wheel_step`],
/// AccessKit Increment/Decrement), индикатор только показывает долю.
/// `hold_to_confirm` у узла — действие только после удержания (мышь или
/// Enter/Space); подробности и правила отмены — у
/// [`crate::model::Node::hold_to_confirm`].
#[derive(Clone, Debug)]
#[must_use]
pub struct Orbit<'a> {
    pub(crate) core: Core<'a>,
}

impl<'a> Orbit<'a> {
    /// Панель с солью `id`. У встроенных размещений `Id` экземпляра —
    /// `ui.scope_id().with_salt(IdSalt::new(id))`; два экземпляра на одном `Id` в одном
    /// проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            core: Core::new(id, 8),
        }
    }
}

impl<'a> View<'a> for Orbit<'a> {
    fn core(&self) -> &Core<'a> {
        &self.core
    }

    fn opts(&self) -> ViewOpts {
        ViewOpts {
            kind: ViewKind::Orbit,
            slots: false,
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

core_builders!(Orbit);
placements!(Orbit);
