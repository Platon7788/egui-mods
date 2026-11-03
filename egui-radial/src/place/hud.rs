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
use crate::state::RadialState;
use crate::style::RadialStyle;
use crate::view::{View, ViewKind, arrangement};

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
    /// Перелёт центра между положениями покоя (A3: локальный флаг).
    glide: crate::anim::Flip,
}

impl HudMemory {
    /// Тяги нет: захват и признаки тяги — к началу (перелёт центра идёт
    /// дальше).
    fn end_drag(&mut self) {
        *self = Self {
            glide: self.glide,
            ..Self::default()
        };
    }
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

/// Постоянная панель в слое над миром (`Orbit::show_hud`); документация — у обёртки вида.
pub(crate) fn show_hud<'a, V: View<'a>, A: Clone>(
    v: &V,
    ctx: &Context,
    hud_id: Id,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> RadialOutput<A> {
    let core = v.core();
    let instance = hud_id;
    let order = core.order.unwrap_or(match core.host {
        Host::Rect(_) => Order::Middle,
        _ => Order::Foreground,
    });
    let layer = LayerId::new(order, instance);
    let host = pin::host_rect(core.host, ctx.content_rect());
    let d = core.size.diameter(host.size());
    let base = core
        .style
        .clone()
        .unwrap_or_else(|| RadialStyle::from_visuals(&ctx.global_style().visuals));
    let scaled = arrange::scaled_style(&base, d);
    let kind = v.opts().kind;
    // Поле сот не сворачивается (R9): `RadialState::collapsed` не читает.
    let collapsed = state.collapsed && kind != ViewKind::HexField;
    // Перенос и закрепление у поля сот игнорируются (R9: ручки нет), в том
    // числе у кнопки-хаба класса `Hub`.
    let movable = core.movable && kind != ViewKind::HexField;
    // Занятое: свёрнутая — только хаб раскладки вида (круг `Orbit`,
    // карточка `HexOrbit` 1,75·S; спека §6: остальное свободно).
    let hub_fd = hub_footprint(kind, &scaled, d);
    let fd = if collapsed { hub_fd } else { d };
    // Мусор в сохранённом положении (не конечные числа) — к начальному;
    // движок сделает то же в `clamp_to`, но центр нужен до него.
    if state.placement.is_some_and(|p| !p.is_finite()) {
        state.placement = None;
    }
    let rest_for = |fd: f32| match state.placement.or(core.placement) {
        Some(p) => pin::to_abs(p, host, fd),
        None => pin::clamp_to_host(
            core.anchor
                .unwrap_or_else(|| place_square(host, fd, core.align).center())
                + core.offset,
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
    let expanded = !collapsed;
    let glide_secs = if super::animation_on(core, &base) {
        let speed = core
            .animation_speed
            .map_or(scaled.anim_speed, crate::style::sanitize_speed);
        scaled.anim_secs / speed
    } else {
        0.0
    };
    let (now, sdt) = ctx.input(|i| (i.time, i.stable_dt));
    let g = hm.glide.get(expanded, now, sdt, glide_secs);
    if 0.0 < g && g < 1.0 {
        ctx.request_repaint();
    }
    let g = crate::anim::linear(g, expanded);
    let rest = if hm.grab.is_some() || g == f32::from(u8::from(expanded)) {
        rest_for(fd)
    } else {
        let e = egui::emath::easing::cubic_in_out(g);
        rest_for(hub_fd).lerp(rest_for(d), e)
    };

    let mut events_before = Vec::new();
    if let Some(key) = core.dock_request_key
        && core.enabled
        && consume_first(ctx, &[(key, ())]).is_some()
    {
        events_before.push(RadialEvent::DockRequested);
    }

    // Перенос — до раскладки: панель рисуется сразу под указателем. Точки
    // указателя — в координатах слоя (A8: `T⁻¹·p` по преобразованию этого
    // кадра); недопустимое преобразование — переноса нет.
    let pinning = core.pinning.sanitized();
    let from = match ctx.layer_transform_to_global(layer) {
        None => Some(egui::emath::TSTransform::IDENTITY),
        Some(t) if crate::engine::input::valid_transform(t) => Some(t.inverse()),
        Some(_) => None,
    };
    let drag = drag(
        movable && from.is_some(),
        ctx,
        &mut hm,
        state,
        pinning,
        (host, from.unwrap_or_default()),
        fd,
        rest,
    );
    let center = drag.center;
    if drag.unpinned {
        events_before.push(RadialEvent::Unpinned);
    }

    let square = Rect::from_center_size(center, Vec2::splat(d));
    let focus = core.focus.unwrap_or(Focus::Off);
    let place = Place {
        // Ф1: углы прямоугольников вне форм — миру.
        puncture: true,
        ..Place::layer(core, square, host, PanelRole::Toolbar, focus)
    };
    let mut ui = layer::layer_ui(ctx, layer, host);
    if drag.active
        && let Pinning::Snap {
            margin, anchors, ..
        } = pinning
    {
        // Призраки — под панелью, только во время тяги; форма — от раскладки
        // вида (A9).
        let ghost = Ghost::new(kind, &scaled, d, collapsed);
        for &a in anchors.list() {
            let c = pin::anchor_point(a, host, fd, margin);
            ghost.paint(ui.painter(), c, drag.magnet == Some(a));
        }
    }
    let (mut out, extra) = panel(core, v.opts(), &mut ui, instance, &place, radial, state);
    drop(ui);

    if movable
        && hm.grab.is_none()
        && extra.pressing_hub
        && let Some(t) = from
        && let Some(origin) = ctx.input(|i| i.pointer.press_origin())
    {
        // Захват — в координатах слоя: `grab_l = T⁻¹·p_нажатия − c`.
        hm.grab = Some(t * origin - center).filter(|g| g.is_finite());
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
    if collapsed || out.class == Class::Hub {
        out.used_rect = extra.hub_rect;
    }
    out.layer = Some(layer);
    out
}

/// Сторона занятого свёрнутой панелью: ограничивающий квадрат хаба
/// раскладки вида (у `Orbit` — `hub_size`, у `HexOrbit` — карточка 1,75·S,
/// она выше и шире круга), не больше диаметра `d`. Мусор — `hub_size`.
fn hub_footprint(kind: ViewKind, style: &RadialStyle, d: f32) -> f32 {
    let r = Rect::from_center_size(Pos2::ZERO, Vec2::splat(d));
    let p = arrange::Params {
        center: Pos2::ZERO,
        diameter: d,
        style,
        collapsed: true,
        chip_bounds: r,
        list_bounds: r,
        pan: Vec2::ZERO,
        positions: &[],
        hub_class: false,
        chip_width: None,
        scale: super::view_scale(d, arrangement(kind).base_side()).k,
        quadrant: crate::arrange::Quadrant::default(),
        children: crate::arrange::ChildrenStyle::default(),
        count: 0,
    };
    let s = arrangement(kind).decor(&p).hub.bounds().size().max_elem();
    if s.is_finite() && s > 0.0 {
        s.min(d)
    } else {
        style.hub_size.min(d)
    }
}

/// Тяга хаба за кадр: центр, магнит, закрепление и открепление.
/// `rest` — центр покоя (из положения); `d` — сторона занятого (у
/// свёрнутой — хаб); `host` и центр — в координатах слоя, `from` — экран →
/// слой этого кадра (каждая точка указателя переводится им, A8); состояние
/// пишется сразу.
#[expect(
    clippy::too_many_arguments,
    reason = "вход тяги — плоские данные кадра"
)]
fn drag(
    movable: bool,
    ctx: &Context,
    hm: &mut HudMemory,
    state: &mut RadialState,
    pinning: Pinning<'_>,
    (host, from): (Rect, egui::emath::TSTransform),
    d: f32,
    rest: Pos2,
) -> Drag {
    let mut out = Drag {
        center: rest,
        ..Drag::default()
    };
    let Some(grab) = hm.grab.filter(|_| movable) else {
        hm.end_drag();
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
        && let Some(p) = pos.map(|p| from * p).filter(|p| p.is_finite())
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
        hm.end_drag();
    }
    out
}

/// Непрозрачность контура обычного призрака (доля `RadialStyle::line`):
/// бледнее трека самой панели, чтобы призрак не путался с панелью.
const GHOST_ALPHA: f32 = 0.35;

/// Контур призрака относительно центра — **нарисованный** размер (у
/// карточки сот — 0,93 клетки, как рисует панель).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outline {
    /// Круг радиуса `r`.
    Circle(f32),
    /// Шестигранник радиуса описанной окружности `s`: «острием вверх»
    /// (карточка) или «гранью вверх» (`flat`, огибающая кольца сот).
    Hex { s: f32, flat: bool },
}

/// Призрак панели у якоря (A9): форма — от раскладки вида (хаб — из
/// `Arrangement::decor`, как занятое свёрнутой `hub_footprint`; у раскрытой
/// ещё огибающая мест), контур 1 физический пиксель внутри формы, внешняя
/// кромка сглаживания — ровно край формы; состояние — цветом.
#[derive(Clone, Copy, Debug)]
struct Ghost {
    line: egui::Color32,
    hot: egui::Color32,
    hub: Outline,
    /// Огибающая мест раскрытой панели (`None` — свёрнута).
    outer: Option<Outline>,
}

impl Ghost {
    /// Призрак вида `kind` диаметра `d` со стилем `style` (уже под `d`).
    fn new(kind: ViewKind, style: &RadialStyle, d: f32, collapsed: bool) -> Self {
        let r = Rect::from_center_size(Pos2::ZERO, Vec2::splat(d));
        let p = arrange::Params {
            center: Pos2::ZERO,
            diameter: d,
            style,
            collapsed,
            chip_bounds: r,
            list_bounds: r,
            pan: Vec2::ZERO,
            positions: &[],
            hub_class: false,
            chip_width: None,
            scale: 1.0,
            quadrant: crate::arrange::Quadrant::default(),
            children: crate::arrange::ChildrenStyle::default(),
            count: 0,
        };
        let arr = arrangement(kind);
        let hub = match arr.decor(&p).hub {
            crate::geom::Shape::Hex { s, .. } => Outline::Hex {
                s: s * arrange::HEX_DRAW,
                flat: false,
            },
            other => Outline::Circle(other.bounds().size().max_elem() * 0.5),
        };
        let outer = (!collapsed).then(|| {
            // Места с позициями (соты) — огибающая «гранью вверх» около всех
            // нарисованных клеток; кольцо — внешний круг мест.
            let mut cells = Vec::new();
            if arr.positions(&p) > 0 {
                arr.placeholders(&[], usize::MAX, &p, &mut cells);
            }
            envelope(&cells).unwrap_or(Outline::Circle(style.ring_radius + style.node_size * 0.5))
        });
        Self {
            line: style.line.gamma_multiply(GHOST_ALPHA),
            hot: style.focus_ring,
            hub,
            outer,
        }
    }

    fn paint(&self, painter: &Painter, c: Pos2, hot: bool) {
        let color = if hot { self.hot } else { self.line };
        // Контур — 1 физический пиксель; сглаживание egui — ещё ±f/2 вокруг
        // кромок: осевая линия на `b/2 + f/2` внутри края формы.
        let b = 1.0 / painter.pixels_per_point().max(0.1);
        // Ширина растушёвки egui — тоже один физический пиксель.
        let f = b;
        let stroke = Stroke::new(b, color);
        let inset = 0.5 * (b + f);
        for o in std::iter::once(self.hub).chain(self.outer) {
            outline(painter, c, o, inset, stroke);
        }
    }
}

/// Огибающая шестигранников «острием вверх» `cells` (центры относительно
/// нуля): шестигранник «гранью вверх» с апофемой `max(n·c) + s_d` по
/// нормалям 30° + 60°·k — у клетки «острием вверх» это направления вершин,
/// опорная функция — её радиус. `None` — клеток нет или они не соты.
fn envelope(cells: &[crate::geom::Shape]) -> Option<Outline> {
    let cos30 = 30f32.to_radians().cos();
    let mut apo = None::<f32>;
    for k in 0..6 {
        let a = (30.0 + 60.0 * k as f32).to_radians();
        let n = Vec2::new(a.cos(), a.sin());
        for cell in cells {
            let crate::geom::Shape::Hex { c, s } = *cell else {
                return None;
            };
            let v = n.dot(c.to_vec2()) + s * arrange::HEX_DRAW;
            apo = Some(apo.map_or(v, |m| m.max(v)));
        }
    }
    apo.filter(|a| a.is_finite() && *a > 0.0)
        .map(|a| Outline::Hex {
            s: a / cos30,
            flat: true,
        })
}

/// Обвести контур `o` у центра `c` с осевой линией на `inset` внутри края.
fn outline(painter: &Painter, c: Pos2, o: Outline, inset: f32, stroke: Stroke) {
    match o {
        Outline::Circle(r) => {
            // Штрих `CircleShape` в epaint 0.37 — снаружи радиуса: радиус на
            // полштриха меньше, чтобы осевая линия легла на `r − inset`.
            let rr = r - inset - stroke.width * 0.5;
            if rr > 0.0 {
                painter.circle_stroke(c, rr, stroke);
            }
        }
        Outline::Hex { s, flat } => {
            // Отступ по нормали ребра → по описанной окружности `/cos 30°`.
            let s = s - inset / 30f32.to_radians().cos();
            if !(s > 0.0 && c.is_finite()) {
                return;
            }
            let start = if flat { 0.0 } else { -90.0 };
            let pts = (0..6)
                .map(|i| {
                    let a = (start + 60.0 * i as f32).to_radians();
                    c + s * Vec2::new(a.cos(), a.sin())
                })
                .collect();
            painter.add(egui::epaint::PathShape::closed_line(pts, stroke));
        }
    }
}
