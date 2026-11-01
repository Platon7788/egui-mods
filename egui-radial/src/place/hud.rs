//! `show_hud` (спека §6, §6.1, U5/U8): постоянная панель в своём слое над
//! миром, в рамке `Host`.
//!
//! - Ничего не выделяет: корневой `Ui` слоя (`super::layer`) на рамку,
//!   узлы — только `interact` и `painter`; пустое место пропускает клики,
//!   тягу и колесо. Обрезка и попадание — по рамке.
//! - Слой — `LayerId::new(order, hud_id)`, каждый кадр в `Areas::order`
//!   через `set_state`. Порядок по умолчанию — `Middle` у `Host::Rect`
//!   (панель вкладки), `Foreground` у `Host::Screen`.
//! - Положение (центр квадрата): `RadialState::placement` относительно
//!   рамки (`super::pin::to_abs`), иначе `Orbit::placement`, иначе
//!   `Orbit::anchor`, иначе `Orbit::align` в рамке; к двум последним —
//!   `Orbit::offset`. Квадрат прижимается к рамке целиком.
//! - Свёрнутая панель освобождает всё, кроме хаба: положение, прижим к
//!   рамке, перенос и закрепление считаются по **занятому** — у свёрнутой
//!   это хаб (свёрнутый HUD у угла стоит хабом в углу), у раскрытой —
//!   весь квадрат. Раскрытие пересчитывает положение по квадрату (та же
//!   доля хода / тот же якорь); между двумя положениями центр идёт плавно
//!   за `anim_secs` (хаб не прыгает в угол из-под указателя).
//! - `Focus::Off` по умолчанию: клавиатура мира (WASD) не отбирается.
//! - `Orbit::movable(true)`: тяга, начатая на хабе, двигает панель сразу под
//!   указателем; `Orbit::pinning` — магнит к якорям с призраками (только во
//!   время тяги), закрепление при отпускании, открепление дальше
//!   `unpin_distance`; сетка. События — `Moved` (координаты рамки),
//!   `Pinned`, `Unpinned`; `Orbit::dock_request_key` — `DockRequested`.

use egui::{Context, Id, LayerId, Order, Painter, Pos2, Rect, Stroke, Vec2};
use egui_mods_core::shortcut::consume_first;

use crate::RadialOutput;
use crate::arrange;
use crate::engine::a11y::PanelRole;
use crate::engine::events::RadialEvent;
use crate::geom::Class;
use crate::model::{Focus, Radial};
use crate::orbit::Orbit;
use crate::state::RadialState;
use crate::style::RadialStyle;

use super::pin::{self, Anchor, Host, Pinning, Placement};
use super::{Place, layer, panel, place_square};

/// Перенос HUD между кадрами (в `Memory` рядом с записью экземпляра).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct HudMemory {
    /// Смещение точки нажатия от центра (нажатие на хабе при `movable`).
    grab: Option<Vec2>,
    /// Панель сдвинута этой тягой (при отпускании — `Moved`).
    moving: bool,
    /// Тяга решилась (призраки, «указатель над панелью»).
    dragging: bool,
}

/// `Id` памяти HUD экземпляра `instance`.
pub(super) fn memory_id(instance: Id) -> Id {
    instance.with("egui-radial.hud")
}

/// Итог тяги за кадр.
#[derive(Clone, Copy, Debug, Default)]
struct Drag {
    /// Центр после тяги (или покоя).
    center: Pos2,
    /// Идёт решившаяся тяга (рисовать призраков).
    active: bool,
    /// Якорь магнита этого кадра.
    magnet: Option<Anchor>,
    /// Центр в координатах рамки при отпускании сдвинутой панели.
    moved: Option<Pos2>,
    /// Закреплена при отпускании.
    pinned: Option<Anchor>,
    /// Откреплена в этом кадре.
    unpinned: bool,
}

impl Orbit<'_> {
    /// Постоянная панель в своём слое над миром (спека §6, §6.1, U5/U8).
    ///
    /// `hud_id` — `Id` экземпляра и слоя (соль `Orbit::new` не участвует);
    /// для нескольких сессий или вкладок включите в него их номер. Слой —
    /// `LayerId::new(order, hud_id)` ([`Self::order`]; по умолчанию
    /// `Foreground`, у рамки `Host::Rect` — `Middle`). Ничего не выделяет;
    /// клики, тяга и колесо над пустым местом уходят миру, над узлами —
    /// поглощаются (колесо тоже). `ctx.is_pointer_over_egui()` истинен только
    /// над нарисованным; надёжнее [`RadialOutput::pointer_over`].
    ///
    /// Рамка — [`Self::host`] (по умолчанию окно, `ctx.content_rect()`):
    /// панель обрезается по ней, перенос и прижим ограничены ею. Положение —
    /// центр квадрата: `RadialState::placement` (относительно рамки, не
    /// зависит от её размера), иначе [`Self::placement`], иначе
    /// [`Self::anchor`], иначе [`Self::align`] в рамке; к двум последним —
    /// [`Self::offset`]. Квадрат прижимается к рамке целиком. Фокус по
    /// умолчанию `Focus::Off`. Роль AccessKit корня — `Toolbar`. Приложение
    /// вызывает `show_hud` каждый кадр, пока HUD показан; скрытая вкладка —
    /// не вызывать (состояние остаётся).
    pub fn show_hud<A: Clone>(
        self,
        ctx: &Context,
        hud_id: Id,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
    ) -> RadialOutput<A> {
        let instance = hud_id;
        let order = self.order.unwrap_or(match self.host {
            Host::Rect(_) => Order::Middle,
            _ => Order::Foreground,
        });
        let layer = LayerId::new(order, instance);
        let host = pin::host_rect(self.host, ctx.content_rect());
        let d = self.size.diameter(host.size());
        let base = self
            .style
            .clone()
            .unwrap_or_else(|| RadialStyle::from_visuals(&ctx.global_style().visuals));
        let scaled = arrange::scaled_style(&base, d);
        // Занятое: свёрнутая — только хаб (спека §6: остальное свободно).
        let fd = if state.collapsed {
            scaled.hub_size.min(d)
        } else {
            d
        };
        // Мусор в сохранённом положении (не конечные числа) — к начальному;
        // движок сделает то же в `clamp_to`, но центр нужен до него.
        if state.placement.is_some_and(|p| !p.is_finite()) {
            state.placement = None;
        }
        let rest_for = |fd: f32| match state.placement.or(self.placement) {
            Some(p) => pin::to_abs(p, host, fd),
            None => pin::clamp_to_host(
                self.anchor
                    .unwrap_or_else(|| place_square(host, fd, self.align).center())
                    + self.offset,
                fd,
                host,
            ),
        };
        let mem_id = memory_id(instance);
        let mut hm: HudMemory = ctx.data(|m| m.get_temp(mem_id)).unwrap_or_default();
        // Сворачивание и раскрытие меняют занятое (квадрат ↔ хаб), и центр у
        // края рамки или якоря смещается на `(d − хаб)/2` по оси: без
        // перелёта хаб прыгал бы из-под указателя в угол (приёмка T19).
        // Центр плавно идёт между двумя положениями покоя за `anim_secs`
        // (не дольше анимации раскрытия — кадров сверх неё не просит);
        // во время тяги — сразу положение покоя.
        let expanded = !state.collapsed;
        let glide_secs = if super::animation_on(&self, &base) {
            let speed = self
                .animation_speed
                .map_or(scaled.anim_speed, crate::style::sanitize_speed);
            scaled.anim_secs / speed
        } else {
            0.0
        };
        let g = ctx.animate_bool_with_time(mem_id.with("glide"), expanded, glide_secs);
        let rest = if hm.grab.is_some() || g == f32::from(u8::from(expanded)) {
            rest_for(fd)
        } else {
            let e = egui::emath::easing::cubic_in_out(g);
            rest_for(scaled.hub_size.min(d)).lerp(rest_for(d), e)
        };

        let mut events_before = Vec::new();
        if let Some(key) = self.dock_request_key
            && self.enabled
            && consume_first(ctx, &[(key, ())]).is_some()
        {
            events_before.push(RadialEvent::DockRequested);
        }

        // Перенос — до раскладки: панель рисуется сразу под указателем.
        let pinning = self.pinning.sanitized();
        let drag = self.drag(ctx, &mut hm, state, pinning, host, fd, rest);
        let center = drag.center;
        if drag.unpinned {
            events_before.push(RadialEvent::Unpinned);
        }

        let square = Rect::from_center_size(center, Vec2::splat(d));
        let focus = self.focus.unwrap_or(Focus::Off);
        let place = Place::layer(&self, square, host, PanelRole::Toolbar, focus);
        let mut ui = layer::layer_ui(ctx, layer, host);
        if drag.active
            && let Pinning::Snap {
                margin, anchors, ..
            } = pinning
        {
            // Призраки — под панелью, только во время тяги.
            let ghost = Ghost {
                style: scaled,
                hub_only: state.collapsed,
            };
            for &a in anchors.list() {
                let c = pin::anchor_point(a, host, fd, margin);
                ghost.paint(ui.painter(), c, drag.magnet == Some(a));
            }
        }
        let (mut out, extra) = panel(&self, &mut ui, instance, &place, radial, state);
        drop(ui);

        if self.movable
            && hm.grab.is_none()
            && extra.pressing_hub
            && let Some(origin) = ctx.input(|i| i.pointer.press_origin())
        {
            hm.grab = Some(origin - center);
        }
        let hot = extra
            .hot_rect
            .or_else(|| hm.dragging.then_some(extra.hub_rect));
        layer::set_state(ctx, layer, hot, square);
        // Запись на место: `insert_temp` упаковывал бы значение заново каждый кадр.
        ctx.data_mut(|m| *m.get_temp_mut_or_default::<HudMemory>(mem_id) = hm);

        if !events_before.is_empty() {
            events_before.append(&mut out.events);
            out.events = events_before;
        }
        if let Some(p) = drag.moved {
            out.events.push(RadialEvent::Moved(p));
        }
        if let Some(a) = drag.pinned {
            out.events.push(RadialEvent::Pinned(a));
        }
        out.pointer_over |= hm.dragging;
        if state.collapsed || out.class == Class::Hub {
            out.used_rect = extra.hub_rect;
        }
        out.layer = Some(layer);
        out
    }

    /// Тяга хаба за кадр: центр, магнит, закрепление и открепление.
    /// `rest` — центр покоя (из положения); `d` — сторона занятого (у
    /// свёрнутой — хаб); состояние пишется сразу.
    #[expect(
        clippy::too_many_arguments,
        reason = "вход тяги — плоские данные кадра"
    )]
    fn drag(
        &self,
        ctx: &Context,
        hm: &mut HudMemory,
        state: &mut RadialState,
        pinning: Pinning<'_>,
        host: Rect,
        d: f32,
        rest: Pos2,
    ) -> Drag {
        let mut out = Drag {
            center: rest,
            ..Drag::default()
        };
        let Some(grab) = hm.grab.filter(|_| self.movable) else {
            *hm = HudMemory::default();
            return out;
        };
        let (down, deciding, pos) = ctx.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.is_decidedly_dragging(),
                i.pointer.latest_pos(),
            )
        });
        if (deciding || hm.moving || hm.dragging)
            && let Some(p) = pos
        {
            hm.dragging = true;
            out.active = down;
            let raw = pin::clamp_to_host(p - grab, d, host);
            let mut target = raw;
            let mut floating = true;
            match (pinning, state.placement.and_then(Placement::pinned)) {
                (
                    Pinning::Snap {
                        unpin_distance,
                        margin,
                        ..
                    },
                    Some(a),
                ) => {
                    let ap = pin::anchor_point(a, host, d, margin);
                    if raw.distance(ap) > unpin_distance {
                        out.unpinned = true;
                    } else {
                        // В пределах открепления панель стоит у якоря.
                        target = ap;
                        floating = false;
                        out.magnet = Some(a);
                    }
                }
                (
                    Pinning::Snap {
                        threshold,
                        margin,
                        anchors,
                        ..
                    },
                    None,
                ) => {
                    if let Some(a) =
                        pin::nearest_anchor(raw, host, d, margin, anchors.list(), threshold)
                    {
                        target = pin::anchor_point(a, host, d, margin);
                        out.magnet = Some(a);
                    }
                }
                (Pinning::Grid { step }, pinned) => {
                    target = pin::snap_to_grid(raw, d, host, step);
                    out.unpinned = pinned.is_some() && target != rest;
                }
                (_, pinned) => out.unpinned = pinned.is_some() && target != rest,
            }
            if floating && (target != rest || out.unpinned) {
                out.center = target;
                state.placement = Some(pin::to_rel(target, host, d));
                hm.moving = true;
            } else if !floating {
                out.center = target;
            }
        }
        if !down {
            if hm.moving {
                out.moved = Some((out.center - host.min).to_pos2());
                if let (Pinning::Snap { margin, .. }, Some(a)) = (pinning, out.magnet)
                    && state.placement.and_then(Placement::pinned) != Some(a)
                {
                    state.placement = Some(Placement::Pinned { anchor: a, margin });
                    out.pinned = Some(a);
                }
            }
            out.active = false;
            *hm = HudMemory::default();
        }
        out
    }
}

/// Непрозрачность контура обычного призрака (доля `RadialStyle::line`):
/// бледнее трека самой панели, чтобы призрак не путался с панелью.
const GHOST_ALPHA: f32 = 0.35;

/// Призрак панели у якоря: контур 1 px внутри формы, состояние — цветом.
struct Ghost {
    /// Стиль, масштабированный под диаметр панели.
    style: RadialStyle,
    /// Панель свёрнута: призрак — только хаб.
    hub_only: bool,
}

impl Ghost {
    fn paint(&self, painter: &Painter, c: Pos2, hot: bool) {
        let s = &self.style;
        let color = if hot {
            s.focus_ring
        } else {
            s.line.gamma_multiply(GHOST_ALPHA)
        };
        let stroke = Stroke::new(1.0, color);
        let hub = s.hub_size * 0.5;
        // Радиус круга минус половина толщины — линия внутри формы.
        painter.circle_stroke(c, (hub - 0.5).max(0.5), stroke);
        if !self.hub_only {
            let outer = s.ring_radius + s.node_size * 0.5;
            painter.circle_stroke(c, (outer - 0.5).max(0.5), stroke);
        }
    }
}
