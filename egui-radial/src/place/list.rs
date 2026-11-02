//! Список детей класса `Tiny` (Task 21 B, спека §4.3, §7.5): свой слой
//! поверх панели вместо штатного `Popup`.
//!
//! - Слой — `LayerId::new(Order::Tooltip, Id экземпляра + соль)`: выше HUD и
//!   popup любого `Order` ниже `Tooltip`, каждый показанный кадр
//!   `set_state` с прямоугольником подложки (она непрозрачна — над ней
//!   `is_pointer_over_egui()` истинен) и `move_to_top`. Корневой `Ui` слоя
//!   без `Area` — на видимую часть списка: ничего не выделяется, вокруг
//!   подложки ввод уходит миру.
//! - Виджеты строк и подложки регистрирует тот же проход движка
//!   (`engine::input::register`), цели — те же `TargetKey::Chip`, цель
//!   нажатия решает тот же снимок показанного `Engine::resolve_seen`
//!   (подложка закрывает узлы под собой); фокус, AccessKit (роль `Menu`, родитель — раскрытый узел),
//!   удержание и живые значения — общие с чипами.
//! - Прокрутка: колесо над подложкой (кроме шага с `wheel_step` под
//!   указателем) сдвигает список до раскладки кадра и съедается; roving на
//!   строку за краем прокручивает к ней. Кадров не просит: прокрутка — в
//!   кадре ввода.
//! - Закрытие — как у чипов (нажатие вне, Esc, смена страницы), ещё потеря
//!   фокуса окна, уход фокуса клавиатуры с панели к другому виджету и Esc
//!   без фокуса у кого-либо.

use egui::accesskit::Role;
use egui::{Context, Event, Id, LayerId, MouseWheelUnit, Order, Rect, Ui, UiBuilder, Vec2};

use crate::arrange::{LIST_ROW_GAP, LIST_ROW_H, ListLayout};
use crate::engine::Engine;
use crate::engine::controls;
use crate::engine::frame::TargetKey;
use crate::model::Radial;

/// Сдвиг списка на одну строку колеса мыши (`MouseWheelUnit::Line`), pt.
const LINE_PT: f32 = LIST_ROW_H + LIST_ROW_GAP;

/// Слой списка экземпляра `instance`.
pub(crate) fn layer(instance: Id) -> LayerId {
    LayerId::new(Order::Tooltip, instance.with("egui-radial.list"))
}

/// Колесо над подложкой списка прошлого кадра: прокрутка движка (до
/// раскладки этого кадра) и поглощение колеса. Над шагом с `wheel_step` —
/// не трогать: колесо меняет значение (`engine::controls`).
pub(crate) fn wheel<A>(
    ctx: &Context,
    engine: &mut Engine,
    instance: Id,
    radial: &Radial<'_, A>,
    wheel_step: bool,
    pass: u64,
) {
    let Some(l) = engine.list().copied() else {
        return;
    };
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if !l.card.contains(p) || ctx.layer_id_at(p) != Some(layer(instance)) {
        return;
    }
    let frame = engine.frame();
    // Строка под указателем — по показанному (A1).
    let stepper = engine.resolve_seen(pass, p).is_some_and(|k| {
        controls::is_stepper(frame, radial, k)
            && frame
                .resolve_key(k)
                .and_then(|t| frame.target_data(radial, t))
                .is_some_and(|(d, _)| d.wheel_step().unwrap_or(wheel_step))
    });
    if stepper {
        return;
    }
    let page = l.viewport.height().max(LINE_PT);
    let dy = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match *e {
                Event::MouseWheel { unit, delta, .. } => {
                    let d = if delta.y == 0.0 { delta.x } else { delta.y };
                    let k = match unit {
                        MouseWheelUnit::Point => 1.0,
                        MouseWheelUnit::Line => LINE_PT,
                        MouseWheelUnit::Page => page,
                    };
                    Some(d * k).filter(|v| v.is_finite())
                }
                _ => None,
            })
            .sum::<f32>()
    });
    if dy == 0.0 {
        return;
    }
    // Положительная дельта двигает содержимое вниз — прокрутка вверх.
    let _ = engine.scroll_list(-dy);
    ctx.input_mut(|i| {
        i.smooth_scroll_delta = Vec2::ZERO;
        i.events.retain(|e| !matches!(e, Event::MouseWheel { .. }));
    });
}

/// Список нужно закрыть сейчас: окно потеряло фокус (событие
/// `WindowFocused(false)` этого кадра) или фокус клавиатуры
/// ушёл с хаба панели (у него был в конце прошлого кадра панели, `last`) к
/// другому виджету.
pub(crate) fn lost_focus(ctx: &Context, hub: Id, last: Option<Id>) -> bool {
    // Только событие потери: список, раскрытый приложением при окне без
    // фокуса (`RawInput::focused == false`), не закрывается сам.
    let window = ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, Event::WindowFocused(false)))
    });
    window || (last == Some(hub) && ctx.memory(|m| m.focused().is_some_and(|f| f != hub)))
}

/// Корневой `Ui` слоя списка на подложку `l.card` (обрезка попадания:
/// подложка целиком, строки — не дальше неё; цель вне видимой части решает
/// `Engine::resolve_seen` — поглощение без действия), в дереве AccessKit — меню
/// под раскрытым узлом `parent`.
pub(crate) fn ui(ctx: &Context, instance: Id, l: &ListLayout, parent: Option<Id>) -> Ui {
    let lay = layer(instance);
    let mut b = UiBuilder::new()
        .layer_id(lay)
        .max_rect(l.card)
        .accessibility_role(Role::Menu);
    if let Some(p) = parent {
        b = b.accessibility_parent(p);
    }
    Ui::new(ctx.clone(), lay.id.with("egui-radial.list.ui"), b)
}

/// Внести слой списка в порядок (`set_state` с подложкой) и поднять наверх.
pub(crate) fn raise(ctx: &Context, instance: Id, card: Rect) {
    let lay = layer(instance);
    super::layer::set_state(ctx, lay, Some(card), card);
    ctx.move_to_top(lay);
}

/// Цель — строка списка (а не узел кольца или хаб).
#[must_use]
pub(crate) fn is_row(engine: &Engine, key: TargetKey) -> bool {
    engine.list().is_some() && matches!(key, TargetKey::Chip(_))
}
