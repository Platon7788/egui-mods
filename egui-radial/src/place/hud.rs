//! `show_hud` (спека §6, U5/U8): постоянная панель в своём слое над миром.
//!
//! - Ничего не выделяет: корневой `Ui` слоя (`super::layer`), узлы — только
//!   `interact` и `painter`; пустое место пропускает клики, тягу и колесо.
//! - Слой — `LayerId::new(order, hud_id)`, каждый кадр в `Areas::order`
//!   через `set_state` (нарисованное под указателем или прямоугольник за
//!   экраном). Два HUD одного `Order` лежат в порядке первого показа;
//!   `RadialOutput::bring_to_front` поднимает.
//! - Положение (центр квадрата): `RadialState::hud_pos`, иначе
//!   `Orbit::anchor`, иначе `Orbit::align` в `ctx.content_rect()`; плюс
//!   `Orbit::offset`. Квадрат прижимается к `content_rect` целиком.
//! - Свёрнутая панель освобождает всё, кроме хаба (регистрируется только он,
//!   `used_rect` — прямоугольник хаба).
//! - `Focus::Off` по умолчанию: клавиатура мира (WASD) не отбирается.
//! - `Orbit::movable(true)`: тяга, начатая на хабе, двигает панель сразу под
//!   указателем, `Moved(центр)` — при отпускании.

use egui::{Context, Id, LayerId, Rect, Vec2};

use crate::RadialOutput;
use crate::engine::a11y::PanelRole;
use crate::engine::events::RadialEvent;
use crate::geom::Class;
use crate::model::{Focus, Radial};
use crate::orbit::Orbit;
use crate::state::RadialState;

use super::layer::{self, clamp_center};
use super::{Place, panel, place_square};

/// Перенос HUD между кадрами (в `Memory` рядом с записью экземпляра).
#[derive(Clone, Copy, Debug, Default)]
struct HudMemory {
    /// Смещение точки нажатия от центра (нажатие на хабе при `movable`).
    grab: Option<Vec2>,
    /// Панель сдвинута этой тягой (при отпускании — `Moved`).
    moving: bool,
}

impl Orbit<'_> {
    /// Постоянная панель в своём слое над миром (спека §6, U5/U8).
    ///
    /// `hud_id` — `Id` экземпляра и слоя (соль `Orbit::new` не участвует);
    /// для нескольких сессий включите в него номер сессии. Слой —
    /// `LayerId::new(order, hud_id)` ([`Self::order`], по умолчанию
    /// `Foreground`). Ничего не выделяет; клики, тяга и колесо над пустым
    /// местом уходят миру, над узлами — поглощаются (колесо тоже).
    /// `ctx.is_pointer_over_egui()` истинен только над нарисованным; надёжнее
    /// [`RadialOutput::pointer_over`].
    ///
    /// Положение — центр квадрата: `RadialState::hud_pos`, иначе
    /// [`Self::anchor`], иначе [`Self::align`] в `ctx.content_rect()`; затем
    /// [`Self::offset`]. Квадрат прижимается к `content_rect` целиком. Фокус
    /// по умолчанию `Focus::Off`. Роль AccessKit корня — `Toolbar`.
    /// Приложение вызывает `show_hud` каждый кадр, пока HUD показан.
    pub fn show_hud<A: Clone>(
        self,
        ctx: &Context,
        hud_id: Id,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
    ) -> RadialOutput<A> {
        let instance = hud_id;
        let layer = LayerId::new(self.order, instance);
        let content = ctx.content_rect();
        let d = self.size.diameter(content.size());
        let base = self
            .anchor
            .unwrap_or_else(|| place_square(content, d, self.align).center())
            + self.offset;
        let mut center = clamp_center(state.hud_pos.unwrap_or(base), d, content);

        // Перенос — до раскладки: панель рисуется сразу под указателем.
        let mem_id = instance.with("egui-radial.hud");
        let mut hm: HudMemory = ctx.data(|m| m.get_temp(mem_id)).unwrap_or_default();
        let mut moved = None;
        match hm.grab {
            Some(grab) if self.movable => {
                let (down, deciding, pos) = ctx.input(|i| {
                    (
                        i.pointer.primary_down(),
                        i.pointer.is_decidedly_dragging(),
                        i.pointer.latest_pos(),
                    )
                });
                if (deciding || hm.moving)
                    && let Some(p) = pos
                {
                    let c = clamp_center(p - grab, d, content);
                    if c != center {
                        center = c;
                        state.hud_pos = Some(c);
                        hm.moving = true;
                    }
                }
                if !down {
                    if hm.moving {
                        moved = Some(center);
                    }
                    hm = HudMemory::default();
                }
            }
            _ => hm = HudMemory::default(),
        }

        let square = Rect::from_center_size(center, Vec2::splat(d));
        let place = Place {
            square,
            role: PanelRole::Toolbar,
            chip_bounds: content,
            focus: self.focus.unwrap_or(Focus::Off),
            request_focus: self.request_focus,
            escape_unfocused: false,
            hub_closes: false,
            interactive: true,
            expand: None,
        };
        let mut ui = layer::layer_ui(ctx, layer);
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
            .or_else(|| hm.moving.then_some(extra.hub_rect));
        layer::set_state(ctx, layer, hot);
        ctx.data_mut(|m| m.insert_temp(mem_id, hm));

        if let Some(p) = moved {
            out.events.push(RadialEvent::Moved(p));
        }
        out.pointer_over |= hm.moving;
        if state.collapsed || out.class == Class::Hub {
            out.used_rect = extra.hub_rect;
        }
        out.layer = Some(layer);
        out
    }
}
