//! Жест колеса «нажал — смахнул — отпустил» (R-W7, спайк этапа 4): начало,
//! шаг по кадрам и отмены. Чистая работа с вводом egui: что считать целью —
//! дело `wheel_pick`, что делать на отпускании — дело размещения.
//!
//! Механизмы (egui 0.37.0): `Context::set_dragged_id` (`context.rs:4776`)
//! забирает тягу, поэтому холст мира под колесом не панорамируется; Esc egui
//! снимает сам (`interaction.rs:137`), а `WindowFocused(false)` и
//! `PointerGone` кнопку не отпускают (`input_state/mod.rs:443`, `:1219`) —
//! их колесо отслеживает само.

use std::sync::Arc;

use egui::{Context, Id, LayerId, PointerButton, Pos2, Vec2};

use super::input;

/// Площадь жеста: `Sense::drag()` на рамку, регистрируется первой, пока жест
/// жив (`Id` от `Id` экземпляра).
#[must_use]
pub(crate) fn area_id(instance: Id) -> Id {
    instance.with("egui-radial.gesture")
}

/// Идущий жест.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gesture {
    /// Кнопка, которой начат жест.
    pub(crate) button: PointerButton,
    /// Точка нажатия на экране (egui в кадре отпускания её уже забыл).
    pub(crate) origin: Pos2,
    /// Наибольшее смещение указателя от точки нажатия, pt **панели** (экранное
    /// смещение, делённое на масштаб слоя: порог `gesture_min` — в pt панели).
    pub(crate) max_moved: f32,
    /// Жест начат кадром открытия popup (есть площадь жеста и захват тяги);
    /// иначе — нажатием на своём секторе, плитке или центре.
    pub(crate) from_open: bool,
    /// Видели захваченную тягу: после этого её потеря при зажатой кнопке —
    /// Esc (отмена).
    pub(crate) seen_drag: bool,
    /// Фильтр на начало жеста: смена посреди жеста не переводит страницу
    /// детей и не переназначает цель до отпускания.
    pub(crate) filter: Arc<str>,
    /// Состав модели на начало жеста: смена (узел удалён, страница сменилась)
    /// делает отпускание действием-«ничего».
    pub(crate) sig: u64,
    /// Состав изменился посреди жеста.
    pub(crate) stale: bool,
}

/// Итог шага жеста за кадр.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum GestureStep {
    /// Жест идёт, указатель в точке (экран).
    Continue(Pos2),
    /// Кнопку отпустили в точке (экран); жест закончен.
    Release(Pos2),
    /// Отмена без действия: Esc, потеря фокуса окна, уход указателя.
    Cancel,
}

/// Кнопка, зажатая сейчас (основная — первой).
fn down_button(ctx: &Context) -> Option<PointerButton> {
    ctx.input(|i| {
        [
            PointerButton::Primary,
            PointerButton::Secondary,
            PointerButton::Middle,
            PointerButton::Extra1,
            PointerButton::Extra2,
        ]
        .into_iter()
        .find(|&b| i.pointer.button_down(b))
    })
}

/// Длина экранного смещения `v` в pt панели слоя `layer`: масштаб
/// преобразования слоя (`Context::layer_transform_to_global`, egui-0.37.0
/// `context.rs:3577`) делится; недопустимое преобразование — как без него
/// (такой слой ввод отклоняет раньше, `input::layer_ok`).
#[must_use]
fn panel_len(ctx: &Context, layer: LayerId, v: Vec2) -> f32 {
    let s = ctx
        .layer_transform_to_global(layer)
        .filter(|&t| input::valid_transform(t))
        .map_or(1.0, |t| t.scaling);
    v.length() / s
}

/// Жест от кадра открытия popup: кнопка указателя зажата в этом кадре.
/// Забирает тягу у площади `area`. Точка начала — точка нажатия, если кнопку
/// нажали в этом же кадре (приложение открыло колесо нажатием); если кнопка
/// зажата раньше (горячая клавиша при зажатой кнопке, открытие по удержанию),
/// `press_origin` egui — старое нажатие где-то ещё, и жест начинается от
/// указателя кадра открытия. Нажатие с отпусканием одним кадром (`any_down`
/// ложен) или колесо без зажатой кнопки — жеста нет, режим «щелчком».
#[must_use]
pub(crate) fn begin_on_open(
    ctx: &Context,
    area: Id,
    filter: &str,
    sig: impl FnOnce() -> u64,
) -> Option<Gesture> {
    let button = down_button(ctx)?;
    let (origin, released) = ctx.input(|i| {
        let press = i.pointer.any_pressed().then(|| i.pointer.press_origin());
        (
            press.flatten().or(i.pointer.latest_pos()),
            i.pointer.any_released(),
        )
    });
    // Нажатие и отпускание в одном кадре: кнопки уже нет, но на всякий случай.
    let origin = origin.filter(|_| !released)?;
    ctx.set_dragged_id(area);
    Some(Gesture {
        button,
        origin,
        max_moved: 0.0,
        from_open: true,
        seen_drag: true,
        filter: Arc::from(filter),
        sig: sig(),
        stale: false,
    })
}

/// Жест от нажатия на своём виджете: нажатие закреплено на цели панели
/// (`pressed`), указатель ушёл от точки нажатия дальше `max_click_dist` egui
/// — это уже не клик.
#[must_use]
pub(crate) fn begin_on_press(
    ctx: &Context,
    layer: LayerId,
    pressed: bool,
    filter: &str,
    sig: impl FnOnce() -> u64,
) -> Option<Gesture> {
    if !pressed {
        return None;
    }
    let button = down_button(ctx)?;
    let max_click = ctx.options(|o| o.input_options.max_click_dist);
    let (origin, now) = ctx.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
    let (origin, now) = (origin?, now?);
    ((now - origin).length() > max_click).then(|| Gesture {
        button,
        origin,
        max_moved: panel_len(ctx, layer, now - origin),
        from_open: false,
        seen_drag: false,
        filter: Arc::from(filter),
        sig: sig(),
        stale: false,
    })
}

/// Шаг жеста за кадр: отмены (Esc — потеря захваченной тяги при зажатой
/// кнопке, `WindowFocused(false)`, `PointerGone`), отпускание, продолжение.
/// Обновляет наибольшее смещение (в pt панели слоя `layer`).
pub(crate) fn step(g: &mut Gesture, ctx: &Context, layer: LayerId) -> GestureStep {
    let (down, focused, hover, latest) = ctx.input(|i| {
        (
            // Только своя кнопка: зажатая вторая не держит жест (отпускание
            // кнопки жеста — выбор, даже если другая ещё зажата).
            i.pointer.button_down(g.button),
            i.focused,
            i.pointer.hover_pos(),
            i.pointer.latest_pos(),
        )
    });
    if !down {
        // Касание: `egui-winit` шлёт отпускание и `PointerGone` одним кадром,
        // `latest_pos` после него пуст — точка отпускания берётся из события.
        let released_at = ctx.input(|i| {
            i.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    ..
                } if *button == g.button => Some(*pos),
                _ => None,
            })
        });
        let at = latest.or(released_at).unwrap_or(g.origin);
        g.max_moved = g.max_moved.max(panel_len(ctx, layer, at - g.origin));
        return GestureStep::Release(at);
    }
    let dragged = ctx.dragged_id().is_some();
    g.seen_drag |= dragged;
    if !focused || hover.is_none() || (g.seen_drag && !dragged) {
        return GestureStep::Cancel;
    }
    let at = hover.or(latest).unwrap_or(g.origin);
    g.max_moved = g.max_moved.max(panel_len(ctx, layer, at - g.origin));
    GestureStep::Continue(at)
}

/// Колесо мыши в жесте миру не уходит: сглаженная дельта и события кадра.
pub(crate) fn swallow_wheel(ctx: &Context) {
    ctx.input_mut(|i| {
        i.smooth_scroll_delta = egui::Vec2::ZERO;
        i.events
            .retain(|e| !matches!(e, egui::Event::MouseWheel { .. }));
    });
}

/// Точка экрана в координатах слоя панели (преобразование слоя может быть
/// недопустимым — тогда `None`).
#[must_use]
pub(crate) fn to_panel(ctx: &Context, layer: egui::LayerId, p: Pos2) -> Option<Pos2> {
    input::surface_points(ctx, layer, None, p).map(|(p, _)| p)
}

/// Подпись состава модели: число узлов, их id и число детей (дешёвый обход
/// один раз за кадр жеста).
#[must_use]
pub(crate) fn model_sig<A>(radial: &crate::model::Radial<'_, A>, page: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ page as u64;
    let mut mix = |v: u64| {
        h = (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
    };
    for n in radial.nodes_slice() {
        mix(n.data().id().value());
        mix(n.children().len() as u64);
        for c in n.children() {
            mix(c.data().id().value());
        }
    }
    h
}

/// [`model_sig`] вместе с видимостью и доступностью узлов и детей: смена
/// под неподвижным указателем (дети подгрузились или скрылись) пересчитывает
/// горячий сектор колеса. Жест по ней не отменяется — только по
/// [`model_sig`].
#[must_use]
pub(crate) fn view_sig<A>(radial: &crate::model::Radial<'_, A>, page: usize) -> u64 {
    let mut h = model_sig(radial, page);
    let mut mix = |v: u64| {
        h = (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
    };
    for n in radial.nodes_slice() {
        let d = n.data();
        mix(u64::from(d.is_visible()) | u64::from(d.is_enabled()) << 1);
        for c in n.children() {
            let d = c.data();
            mix(u64::from(d.is_visible()) | u64::from(d.is_enabled()) << 1);
        }
    }
    h
}
