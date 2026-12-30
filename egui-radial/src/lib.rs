//! Круговые и сотовые панели для egui: орбита, соты, веер, колесо.
//!
//! Крейт самостоятелен: зависит только от `egui`, `egui-mods-core` и
//! `smallvec`, о других крейтах репозитория (в том числе `egui-nav`) не знает.
//! Мост к темам — фича `radial` в `egui-theme-kit`.
//!
//! Состояние: этапы 1–4 готовы — виды [`Orbit`], соты [`HexOrbit`] и
//! [`HexField`] (лупа, параллакс, тяга, слоты), веер [`Fan`] и колесо
//! [`Wheel`] (жест «нажал — смахнул — отпустил», режим «щелчком», дети
//! плитками) с общим движком и четырьмя размещениями;
//! раскладки опубликованы расширением [`arrange`] (рисовать свою пока
//! нельзя). Колесо и веер приняты в реальном окне (без сверки с макетом;
//! открытое — `docs/NEXT.md`).
//! Есть [`style::RadialStyle`], модель
//! данных [`model`], состояние [`state::RadialState`], события
//! [`RadialEvent`] и выход [`RadialOutput`], ядро движка и ввод указателя;
//! встроенные размещения [`Orbit::show`] / [`Orbit::show_in`] с размером
//! [`Size`], рисование орбиты (кольцо, комета, узлы, чипы, подписи, строка
//! состояния, хаб со статусом) с анимацией раскрытия; клавиатура (одна
//! остановка Tab, roving-фокус, сочетания узлов) и дерево AccessKit;
//! размещения над миром [`Orbit::show_hud`] (свой слой, рамка [`Host`],
//! перенос, закрепление у якорей [`Pinning`], положение [`Placement`]) и
//! [`Orbit::show_popup`] (палитра с закрытием и возвратом фокуса);
//! элементы управления — переключатель, шаг (половины, ←/→, колесо),
//! индикатор и подтверждение удержанием (`hold_to_confirm`); живые значения
//! (бейдж, кольцо, индикатор, статус хаба — анимация только при смене данных).
#![warn(missing_docs)]

mod anim;
pub mod arrange;
mod engine;
mod fan;
mod geom;
mod hexfield;
mod hexorbit;
pub mod model;
mod orbit;
mod paint;
mod place;
mod present;
pub mod state;
pub mod style;
mod texts;
mod view;
mod wheel;

pub use engine::events::{RadialEvent, RadialOutput};
pub use fan::{Corner, Fan, FanChildren};
pub use geom::Class;
pub use hexfield::HexField;
pub use hexorbit::HexOrbit;
pub use model::{
    Badge, Child, Focus, FocusLoss, Glyph, Hub, Labels, Node, NodeData, NodeKind, Radial,
    RadialBuffer, RadialId, Selection,
};
pub use orbit::Orbit;
pub use place::Size;
pub use place::pin;
pub use place::pin::{Anchor, Anchors, Host, Pinning, Placement};
pub use place::registry::{Stats, stats};
pub use state::RadialState;
pub use style::RadialStyle;
pub use texts::RadialTexts;
pub use wheel::Wheel;

// Примеры README и docs/RADIAL-INTEGRATION.md проверяются компиляцией
// (`cargo test --doc`); в обычную сборку и в документацию не попадают.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
#[allow(dead_code, reason = "носитель doctest-ов")]
struct ReadmeDoctests;

#[cfg(doctest)]
#[doc = include_str!("../../docs/RADIAL-INTEGRATION.md")]
#[allow(dead_code, reason = "носитель doctest-ов")]
struct IntegrationDoctests;
