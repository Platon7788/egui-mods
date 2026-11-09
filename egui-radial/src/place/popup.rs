//! `show_popup` (спека §6, U3/U4/U6): всплывающая палитра у точки.
//!
//! - Приложение вызывает `show_popup` **каждый кадр**; `open` ведёт анимацию
//!   открытия и закрытия (раскрытие кольца, хаб проявляется вместе с ним).
//!   Каждое открытие проигрывает анимацию заново: в кадре открытия момент
//!   открытия пишется в `Memory`, анимация раскрытия сбрасывается в ноль.
//!   Закрытая панель с закончившейся анимацией не рисуется, слой не держит и
//!   кадров не просит — `show_popup` сразу возвращает пустой выход.
//! - Закрытие — событием `RadialEvent::Closed` (решение за приложением: оно
//!   передаёт `open = false`): второй Esc (первый закрывает чипы), нажатие
//!   вне форм панели (`Orbit::close_on_click_outside`), выбор действия
//!   (`Orbit::close_on_action`), нажатие хаба-«×». В классе `Hub` нажатие
//!   хаба шлёт `HubClicked` (что показать — решает приложение).
//! - Фокус: при открытии хаб забирает фокус клавиатуры (по умолчанию
//!   `Focus::Manual` с запросом; `Focus::Off` — без захвата), при закрытии
//!   фокус возвращается виджету, державшему его до открытия.
//! - Слой — `LayerId::new(order, Id экземпляра)`, каждый показанный кадр в
//!   `Areas::order` (`set_state`) и наверх своего `Order` (`move_to_top`):
//!   popup выше HUD того же `Order`. Роль AccessKit корня — `Menu`.
//! - `RadialState::collapsed` в popup не используется (сбрасывается).
//!   Каждое открытие (после полного закрытия) — как у обычного меню: чипы
//!   закрыты (`RadialState::open = None`), roving-фокус на хабе.

use egui::{Context, Id, LayerId, Order, Pos2, Rect, Vec2};

use crate::RadialOutput;
use crate::arrange::Quadrant;
use crate::engine::a11y::PanelRole;
use crate::engine::events::RadialEvent;
use crate::engine::frame::TargetKey;
use crate::engine::input::widget_id;
use crate::fan::Corner;
use crate::model::{Focus, FocusLoss, Radial};
use crate::state::RadialState;
use crate::style::RadialStyle;
use crate::view::View;
use crate::view::{ViewKind, arrangement};

use super::layer;
use super::pin::clamp_to_host;
use super::{Place, panel};

/// Popup между кадрами (в `Memory` рядом с записью экземпляра).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PopupMemory {
    /// `open` прошлого вызова.
    open: bool,
    /// Панель рисовалась в прошлом кадре (открыта или закрывается).
    shown: bool,
    /// Время кадра последнего открытия.
    opened_at: Option<f64>,
    /// Виджет в фокусе до открытия (ему фокус вернётся при закрытии).
    prev_focus: Option<Id>,
    /// Окно было в фокусе в прошлом показанном кадре (переход для
    /// `FocusLoss`).
    window_focused: bool,
}

/// `Id` памяти popup экземпляра `instance`.
pub(super) fn memory_id(instance: Id) -> Id {
    instance.with("egui-radial.popup")
}

/// Всплывающая палитра (`Orbit::show_popup`); документация — у обёртки вида.
pub(crate) fn show_popup<'a, V: View<'a>, A: Clone>(
    v: &V,
    ctx: &Context,
    anchor: Pos2,
    open: bool,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> RadialOutput<A> {
    let core = v.core();
    let instance = Id::NULL.with_salt(core.salt);
    let mem_id = memory_id(instance);
    let mut pm: PopupMemory = if super::session_enter(ctx, instance, core.session) {
        // Другая сессия: открытость, анимация и фокус прошлой не переходят.
        // Открытый у новой (её `open`) popup стоит открытым сразу, без
        // анимации открытия и без захвата фокуса — это не открытие, а
        // переключение вкладки; закрытый — не рисуется вовсе. Память пишется
        // сразу: закрытый вернётся ниже, не дойдя до записи.
        let pm = PopupMemory {
            open,
            shown: open,
            ..PopupMemory::default()
        };
        ctx.data_mut(|m| *m.get_temp_mut_or_default::<PopupMemory>(mem_id) = pm);
        pm
    } else {
        ctx.data(|m| m.get_temp(mem_id)).unwrap_or_default()
    };
    if !open && !pm.open && !pm.shown {
        return RadialOutput {
            instance,
            widgets: super::widgets_id(instance, core.session),
            ..RadialOutput::default()
        };
    }

    let (now, window_focused, focus_event) = ctx.input(|i| {
        let event = i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)));
        (i.time, i.focused, event)
    });
    let hub = widget_id(super::widgets_id(instance, core.session), TargetKey::Hub);
    let focus = core.focus.unwrap_or(Focus::Manual);
    let rising = open && !pm.open;
    // Потеря фокуса окна (`FocusLoss`): переход «был → нет» с прошлого
    // показанного кадра или событие кадра. Popup, открытый в окне без
    // фокуса, перехода не видел — не закрывается.
    let focus_lost = (pm.window_focused && !window_focused) || focus_event;
    pm.window_focused = window_focused;
    if rising {
        pm.opened_at = Some(now);
        if !pm.shown {
            // Анимация раскрытия — с нуля (`Place::reset`: панель сбросит
            // раскрытие экземпляра). Кадр-продолжение просим сами (в этом
            // кадре значение ещё ноль).
            ctx.request_repaint();
        }
        pm.prev_focus = (focus != Focus::Off)
            .then(|| ctx.memory(|m| m.focused()))
            .flatten()
            .filter(|&f| f != hub);
    }
    if !open && pm.open {
        // Закрытие: фокус — тому, кто держал его до открытия, если он
        // всё ещё у хаба или ни у кого.
        let (has, nobody) = ctx.memory(|m| (m.has_focus(hub), m.focused().is_none()));
        if has || nobody {
            match pm.prev_focus {
                Some(prev) => ctx.memory_mut(|m| m.request_focus(prev)),
                None if has => ctx.memory_mut(|m| m.surrender_focus(hub)),
                None => {}
            }
        }
        pm.prev_focus = None;
    }
    pm.open = open;
    state.collapsed = false;

    let layer = LayerId::new(core.order.unwrap_or(Order::Foreground), instance);
    let content = ctx.content_rect();
    let d = core.size.diameter(content.size());
    let kind = v.opts().kind;
    let (square, quadrant) = if matches!(kind, ViewKind::Fan(_)) {
        fan_square(core, v.opts().corner, kind, ctx, anchor, d, content)
    } else if kind == ViewKind::Wheel {
        // Колесо (R-W3): центр — в точке открытия, квадрат с полосой плиток
        // и подложкой над ней (у выносок — без неё) прижат к окну целиком.
        let children = v.opts().children;
        let host = super::pin::sanitize_rect(content, Rect::ZERO);
        let at = if anchor.is_finite() {
            anchor
        } else {
            host.center()
        };
        let wd = crate::arrange::wheel::WheelDims::of(
            super::view_scale(d, arrangement(kind).base_side()).k,
            v.opts().wheel,
        );
        let c = crate::arrange::wheel::wheel_clamp(at, &wd, children, v.opts().plate, host);
        // Квадрат размещения — диаметр `d` (от него вид берёт свой масштаб),
        // прижат центр.
        (Rect::from_center_size(c, Vec2::splat(d)), None)
    } else {
        let c = clamp_to_host(anchor, d, content);
        (Rect::from_center_size(c, Vec2::splat(d)), None)
    };
    let place = Place {
        quadrant,
        request_focus: core.request_focus || (rising && focus != Focus::Off),
        escape_unfocused: true,
        hub_closes: true,
        interactive: open,
        expand: Some(open),
        reset: rising && !pm.shown,
        opening: rising,
        ..Place::layer(core, square, content, PanelRole::Menu, focus)
    };
    let mut ui = layer::layer_ui(ctx, layer, content);
    let (mut out, extra) = panel(core, v.opts(), &mut ui, instance, &place, radial, state);
    drop(ui);

    if open {
        // Действие с детьми ещё и раскрывает чипы — тогда popup остаётся.
        let has = |f: fn(&RadialEvent<A>) -> bool| out.events.iter().any(f);
        let action = core.close_on_action
            && has(|e| matches!(e, RadialEvent::Action(_)))
            && !has(|e| matches!(e, RadialEvent::Opened(_)));
        // Нажатие в кадре открытия (тем же нажатием и открыли) не в счёт.
        let outside =
            core.close_on_click_outside && extra.pressed_outside && pm.opened_at != Some(now);
        // Кадр открытия не в счёт (как нажатие вне): окно без фокуса при
        // открытии перехода не видело.
        let blur = !rising
            && match core.focus_loss {
                FocusLoss::KeepOpen => false,
                FocusLoss::CloseMidGesture => extra.gesture_focus_lost,
                FocusLoss::Close => focus_lost || extra.gesture_focus_lost,
            };
        if extra.escaped || extra.hub_pressed || action || outside || blur {
            out.events.push(RadialEvent::Closed);
            // Приложение ответит `open = false` следующим кадром.
            ctx.request_repaint();
        }
    }

    pm.shown = open || extra.expand > 0.0;
    if pm.shown {
        layer::set_state(ctx, layer, extra.hot_rect.filter(|_| open), square);
        ctx.move_to_top(layer);
    }
    // Запись на место: `insert_temp` упаковывал бы значение заново каждый кадр.
    ctx.data_mut(|m| *m.get_temp_mut_or_default::<PopupMemory>(mem_id) = pm);
    out.layer = Some(layer);
    out
}

/// Квадрат и ориентация веера у popup (R-F5): хаб — в точке открытия `at`
/// (с прижимом квадрата вида к окну), `Auto` — в сторону большего места по
/// каждой оси. Мусорная точка — центр окна.
fn fan_square(
    core: &crate::view::Core<'_>,
    corner: Corner,
    kind: ViewKind,
    ctx: &Context,
    at: Pos2,
    d: f32,
    content: Rect,
) -> (Rect, Option<Quadrant>) {
    let content = super::pin::sanitize_rect(content, Rect::ZERO);
    let at = if at.is_finite() { at } else { content.center() };
    let q = match corner {
        Corner::Auto => Quadrant::from_sides(
            content.max.x - at.x >= at.x - content.min.x,
            content.max.y - at.y >= at.y - content.min.y,
        ),
        c => super::quadrant_for(c, None, at, content, None),
    };
    let arr = arrangement(kind);
    let vs = super::view_scale(d, arr.base_side());
    let base = core
        .style
        .clone()
        .unwrap_or_else(|| RadialStyle::from_visuals(&ctx.global_style().visuals));
    let scaled = crate::arrange::scaled_style(&base, d);
    let off = arr.hub_offset(&super::probe_params(&scaled, d, vs.k, q, false, 0));
    let off = if off.is_finite() { off } else { Vec2::ZERO };
    let c = clamp_to_host(at - off, vs.side, content);
    (Rect::from_center_size(c, Vec2::splat(vs.side)), Some(q))
}
