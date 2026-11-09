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

use egui::epaint::Mesh;
use egui::{Context, Id, LayerId, Order, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use egui_mods_core::shortcut::consume_first;

use crate::RadialOutput;
use crate::arrange::{self, Quadrant};
use crate::engine::a11y::PanelRole;
use crate::engine::events::RadialEvent;
use crate::fan::Corner;
use crate::geom::Class;
use crate::geom::Plate;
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
    /// Ориентация веера прошлого кадра (гистерезис `Auto`, R-F5).
    pub(super) orient: Option<Quadrant>,
    /// Мест в прошлом кадре (подложка призраков веера).
    cells: usize,
    /// Призраки по ориентации ([`Quadrant::index`]) на время тяги: форма
    /// считается один раз (огибающая сот собирала бы клетки в `Vec` каждый
    /// кадр тяги), сбрасывается с концом тяги и при смене ключа.
    ghosts: [Option<Ghost>; 4],
    /// Ключ кэша призраков: диаметр, свёрнута, число мест.
    ghost_key: Option<(f32, bool, usize)>,
}

impl HudMemory {
    /// Тяги нет: захват и признаки тяги — к началу (перелёт центра,
    /// ориентация и число мест остаются).
    fn end_drag(&mut self) {
        *self = Self {
            glide: self.glide,
            orient: self.orient,
            cells: self.cells,
            ..Self::default()
        };
    }
}

/// Занятое HUD и точка переноса за кадр. Точка — то, что держит указатель и
/// что хранит положение: у веера — хаб (R-F5), у остальных — центр квадрата.
/// Центр квадрата — точка минус сдвиг хаба по ориентации, квадрат стороны
/// `side` прижат к рамке целиком; точка — от прижатого центра («сдвигается,
/// чтобы влезть»).
#[derive(Clone, Copy, Debug)]
struct Occupy {
    host: Rect,
    /// Сторона квадрата прижима.
    side: f32,
    /// Сторона меры положения (`to_rel`/`to_abs`): у веера — хаб (одна
    /// точка для свёрнутого и раскрытого), у остальных — `side`.
    pd: f32,
    /// Хаб − центр по ориентации ([`Quadrant::index`]); `None` — не веер.
    offs: Option<[Vec2; 4]>,
    /// Угол вида (`Auto` без якоря уже разрешён по `align`, R-F4).
    corner: Corner,
}

impl Occupy {
    /// Не веер: квадрат `fd` с центром в точке.
    fn plain(host: Rect, fd: f32) -> Self {
        Self {
            host,
            side: fd,
            pd: fd,
            offs: None,
            corner: Corner::Auto,
        }
    }

    fn off(&self, q: Quadrant) -> Vec2 {
        self.offs.map_or(Vec2::ZERO, |o| o[q.index()])
    }

    /// Ориентация для положения `placement` и хаба `hub` (R-F6); не веер —
    /// умолчание (не читается).
    fn quadrant(
        &self,
        placement: Option<Placement>,
        hub: Pos2,
        prev: Option<Quadrant>,
    ) -> Quadrant {
        if self.offs.is_some() {
            super::quadrant_for(self.corner, placement, hub, self.host, prev)
        } else {
            Quadrant::default()
        }
    }

    /// Точка `p` в ориентации `q`: `(точка, ориентация)` после прижима.
    fn settle(&self, p: Pos2, q: Quadrant) -> (Pos2, Quadrant) {
        let c = pin::clamp_to_host(p - self.off(q), self.side, self.host);
        (c + self.off(q), q)
    }

    /// Центр квадрата для точки `p` в ориентации `q` (точка уже прижата).
    fn center(&self, p: Pos2, q: Quadrant) -> Pos2 {
        p - self.off(q)
    }

    /// Точка и ориентация у якоря `a` (R-F6): квадрат — у якоря; у угла —
    /// его ориентация, у середины стороны и центра — `Auto` по хабу с
    /// прошлой ориентацией.
    fn anchor(&self, a: Anchor, margin: f32, prev: Option<Quadrant>) -> (Pos2, Quadrant) {
        let c = pin::anchor_point(a, self.host, self.side, margin);
        let pinned = Some(Placement::Pinned { anchor: a, margin });
        let q0 = prev.unwrap_or_else(|| self.quadrant(pinned, c, None));
        let q = self.quadrant(pinned, c + self.off(q0), Some(q0));
        (c + self.off(q), q)
    }

    /// Ближайший к точке `p` якорь из `anchors` в пределах `threshold`
    /// (включительно; при равных — первый): `(якорь, точка, ориентация)`.
    fn nearest(
        &self,
        p: Pos2,
        margin: f32,
        anchors: &[Anchor],
        threshold: f32,
        prev: Option<Quadrant>,
    ) -> Option<(Anchor, (Pos2, Quadrant))> {
        if !p.is_finite() {
            return None;
        }
        let threshold = egui_mods_core::sanitize::non_negative_or(threshold, 0.0);
        let mut best: Option<(Anchor, (Pos2, Quadrant), f32)> = None;
        for &a in anchors {
            let at = self.anchor(a, margin, prev);
            let dist = p.distance(at.0);
            if dist <= threshold && best.is_none_or(|(_, _, b)| dist < b) {
                best = Some((a, at, dist));
            }
        }
        best.map(|(a, at, _)| (a, at))
    }
}

/// `Id` памяти HUD экземпляра `instance`.
pub(super) fn memory_id(instance: Id) -> Id {
    instance.with("egui-radial.hud")
}

/// Итог тяги за кадр.
#[derive(Clone, Copy, Debug, Default)]
struct Drag {
    /// Точка ([`Occupy`]) после тяги (или покоя) и ориентация веера.
    point: Pos2,
    quadrant: Quadrant,
    /// Идёт решившаяся тяга (рисовать призраков).
    active: bool,
    /// Якорь магнита этого кадра.
    magnet: Option<Anchor>,
    /// Точка в координатах рамки при отпускании сдвинутой панели.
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
    // Место показывает другую сессию: перенос, перелёт и ориентация прошлой
    // — к началу (до чтения памяти HUD).
    let switched = super::session_enter(ctx, instance, core.session);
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
    let hub_fd = hub_footprint(kind, v.opts().wheel, &scaled, d);
    // Занятое раскрытой панелью: у колеса — его квадрат (R-W3), иначе `d`.
    let open_d = if kind == ViewKind::Wheel {
        super::wheel_side(v.opts().children, v.opts().plate, v.opts().wheel, d)
    } else {
        d
    };
    let fd = if collapsed { hub_fd } else { open_d };
    // Мусор в сохранённом положении (не конечные числа) — к начальному;
    // движок сделает то же в `clamp_to`, но центр нужен до него.
    if state.placement.is_some_and(|p| !p.is_finite()) {
        state.placement = None;
    }
    let mem_id = memory_id(instance);
    let mut hm: HudMemory = if switched {
        HudMemory::default()
    } else {
        ctx.data(|m| m.get_temp(mem_id)).unwrap_or_default()
    };
    // Веер (R-F5): точка — хаб, одна для свёрнутого и раскрытого (свёрнутый
    // занимает хаб там же, где он у раскрытого); прижим — квадратом вида в
    // ориентации кадра. `Auto` без якоря — угол по `align` (R-F4).
    let fan = matches!(kind, ViewKind::Fan(_));
    let vs = super::view_scale(d, arrangement(kind).base_side());
    let fan_occ = fan.then(|| {
        let offs = Quadrant::ALL.map(|q| {
            let p = super::probe_params(&scaled, d, vs.k, q, false, hm.cells);
            let o = arrangement(kind).hub_offset(&p);
            if o.is_finite() { o } else { Vec2::ZERO }
        });
        let corner =
            match v.opts().corner {
                Corner::Auto if core.anchor.is_none() => super::corner_of(
                    crate::fan::quadrant_for(Corner::Auto, core.align, None, host),
                ),
                c => c,
            };
        Occupy {
            host,
            side: vs.side,
            pd: hub_fd,
            offs: Some(offs),
            corner,
        }
    });
    let occ_for = |fd: f32| fan_occ.unwrap_or_else(|| Occupy::plain(host, fd));
    let prev = hm.orient;
    let rest_for = |occ: &Occupy| match state.placement.or(core.placement) {
        Some(Placement::Pinned { anchor, margin }) => occ.anchor(anchor, margin, prev),
        Some(p) => {
            let h = pin::to_abs(p, host, occ.pd);
            occ.settle(h, occ.quadrant(Some(p), h, prev))
        }
        None => {
            let h = core.anchor.unwrap_or_else(|| {
                // Без якоря угол уже явный: ориентация от хаба не зависит.
                let q = occ.quadrant(None, Pos2::ZERO, prev);
                place_square(host, occ.side, core.align).center() + occ.off(q)
            }) + core.offset;
            occ.settle(h, occ.quadrant(None, h, prev))
        }
    };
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
    let rest = if fan || hm.grab.is_some() || g == f32::from(u8::from(expanded)) {
        rest_for(&occ_for(fd))
    } else {
        let e = egui::emath::easing::cubic_in_out(g);
        let (a, b) = (rest_for(&occ_for(hub_fd)), rest_for(&occ_for(open_d)));
        (a.0.lerp(b.0, e), b.1)
    };
    let occ = occ_for(fd);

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
        from.unwrap_or_default(),
        &occ,
        rest,
    );
    let center = occ.center(drag.point, drag.quadrant);
    hm.orient = fan.then_some(drag.quadrant);
    if drag.unpinned {
        events_before.push(RadialEvent::Unpinned);
    }

    // Квадрат размещения: у веера — сам квадрат вида (ориентация решена
    // здесь), у остальных — квадрат `d`.
    let square = Rect::from_center_size(center, Vec2::splat(if fan { occ.side } else { d }));
    let focus = core.focus.unwrap_or(Focus::Off);
    let place = Place {
        // Ф1: углы прямоугольников вне форм — миру.
        puncture: true,
        quadrant: fan.then_some(drag.quadrant),
        ..Place::layer(core, square, host, PanelRole::Toolbar, focus)
    };
    let mut ui = layer::layer_ui(ctx, layer, host);
    let mut magnet: Option<(Ghost, Pos2)> = None;
    if drag.active
        && let Pinning::Snap {
            margin, anchors, ..
        } = pinning
    {
        // Призраки — под панелью, только во время тяги; форма — от раскладки
        // вида (A9), у веера — в ориентации своего якоря (R-F6). Кэш — в
        // памяти HUD на время тяги. Призрак магнита — над панелью: под
        // раскрытым веером или колесом его не было видно.
        let cells = hm.cells;
        let key = (d, collapsed, cells);
        if hm.ghost_key != Some(key) {
            hm.ghosts = [None; 4];
            hm.ghost_key = Some(key);
        }
        for &a in anchors.list() {
            let (p, q) = occ.anchor(a, margin, hm.orient);
            let ghost = *hm.ghosts[q.index()].get_or_insert_with(|| {
                let probe = arrange::Params {
                    plate: v.opts().plate,
                    wheel: v.opts().wheel,
                    ..super::probe_params(&scaled, d, vs.k, q, collapsed, cells)
                };
                Ghost::new(kind, &probe, collapsed)
            });
            if drag.magnet == Some(a) {
                magnet = Some((ghost, occ.center(p, q)));
            } else {
                ghost.paint(ui.painter(), occ.center(p, q), false);
            }
        }
    }
    let (mut out, extra) = panel(core, v.opts(), &mut ui, instance, &place, radial, state);
    if let Some((ghost, c)) = magnet {
        ghost.paint(ui.painter(), c, true);
    }
    drop(ui);
    hm.cells = extra.cells;

    if movable
        && hm.grab.is_none()
        && extra.pressing_hub
        && let Some(t) = from
        && let Some(origin) = ctx.input(|i| i.pointer.press_origin())
    {
        // Захват — в координатах слоя относительно точки (у веера — хаба,
        // R-F5): `grab_l = T⁻¹·p_нажатия − точка`.
        hm.grab = Some(t * origin - drag.point).filter(|g| g.is_finite());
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
/// она выше и шире круга, у колеса — центр по `Wheel::hub_radius`), не больше
/// диаметра `d`. Мусор — `hub_size`.
fn hub_footprint(
    kind: ViewKind,
    wheel: arrange::wheel::WheelGeom,
    style: &RadialStyle,
    d: f32,
) -> f32 {
    let k = super::view_scale(d, arrangement(kind).base_side()).k;
    let p = arrange::Params {
        wheel,
        ..super::probe_params(style, d, k, Quadrant::default(), true, 0)
    };
    let s = arrangement(kind).decor(&p).hub.bounds().size().max_elem();
    if s.is_finite() && s > 0.0 {
        s.min(d)
    } else {
        style.hub_size.min(d)
    }
}

/// Тяга хаба за кадр: точка, ориентация, магнит, закрепление и открепление.
/// `rest` — точка покоя (из положения) и её ориентация; `occ` — занятое (у
/// свёрнутой не веера — хаб); рамка и точки — в координатах слоя, `from` —
/// экран → слой этого кадра (каждая точка указателя переводится им, A8);
/// состояние пишется сразу. Захват — относительно точки (у веера — хаба):
/// при смене ориентации хаб остаётся под указателем, центр квадрата
/// пересчитывается от него (R-F5).
fn drag(
    movable: bool,
    ctx: &Context,
    hm: &mut HudMemory,
    state: &mut RadialState,
    pinning: Pinning<'_>,
    from: egui::emath::TSTransform,
    occ: &Occupy,
    rest: (Pos2, Quadrant),
) -> Drag {
    let host = occ.host;
    let mut out = Drag {
        point: rest.0,
        quadrant: rest.1,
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
        // Свободная точка — `Auto` по хабу (R-F6: тяга переключает угол).
        let want = p - grab;
        let floating_at = Placement::Floating {
            frac: Vec2::ZERO,
            offset: Vec2::ZERO,
        };
        let raw = occ.settle(want, occ.quadrant(Some(floating_at), want, hm.orient));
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
                let ap = occ.anchor(a, margin, hm.orient);
                if raw.0.distance(ap.0) > unpin_distance {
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
                if let Some((a, at)) =
                    occ.nearest(raw.0, margin, anchors.list(), threshold, hm.orient)
                {
                    target = at;
                    out.magnet = Some(a);
                }
            }
            (Pinning::Grid { step }, pinned) => {
                // Сетка — по углу квадрата (центр − точка у не веера равны).
                let q = raw.1;
                let c = pin::snap_to_grid(occ.center(raw.0, q), occ.side, host, step);
                target = (c + (raw.0 - occ.center(raw.0, q)), q);
                out.unpinned = pinned.is_some() && target.0 != rest.0;
            }
            (_, pinned) => out.unpinned = pinned.is_some() && target.0 != rest.0,
        }
        if floating && (target.0 != rest.0 || out.unpinned) {
            (out.point, out.quadrant) = target;
            state.placement = Some(pin::to_rel(target.0, host, occ.pd));
            hm.moving = true;
        } else if !floating {
            (out.point, out.quadrant) = target;
        }
    }
    if !down {
        if hm.moving {
            out.moved = Some((out.point - host.min).to_pos2());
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

/// Призрак веера (приёмка Task 9): контур 1 px без заливки — тонкие прямые
/// линии, как сетка мира под HUD; при доле [`GHOST_ALPHA`] он был темнее
/// сетки радара (`#2b2b2b` против `#444` в тёмной теме). Тон — `line`,
/// сдвинутый к `fg_dim` на эту долю, целиком: заметнее сетки, но тише
/// подписей и без акцента; наведённый якорь — по-прежнему `focus_ring`.
const FAN_GHOST_MIX: f32 = 0.3;

/// Контур призрака относительно центра — **нарисованный** размер (у
/// карточки сот — 0,93 клетки, как рисует панель).
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "контур подложки (до 32 вершин) живёт в кэше призраков HUD на время тяги, Box дал бы выделение на каждый призрак"
)]
enum Outline {
    /// Круг радиуса `r`.
    Circle(f32),
    /// Шестигранник радиуса описанной окружности `s`: «острием вверх»
    /// (карточка) или «гранью вверх» (`flat`, огибающая кольца сот).
    Hex { s: f32, flat: bool },
    /// Многоугольник (вершины относительно центра квадрата): хаб-восьмиугольник
    /// и подложка веера в ориентации якоря — прямые рёбра, без дуг.
    Poly(Plate),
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
    /// Призрак вида `kind` по входу раскладки `p` (центр в нуле, стиль уже
    /// под диаметр, у веера — ориентация якоря и число ячеек).
    fn new(kind: ViewKind, p: &arrange::Params<'_>, collapsed: bool) -> Self {
        let style = p.style;
        let arr = arrangement(kind);
        let fan = matches!(kind, ViewKind::Fan(_));
        let hub = match arr.decor(p).hub {
            crate::geom::Shape::Hex { s, .. } => Outline::Hex {
                s: s * arrange::HEX_DRAW,
                flat: false,
            },
            crate::geom::Shape::Poly(poly) => match Plate::new(poly.points()) {
                Some(pl) => Outline::Poly(pl),
                None => Outline::Circle(0.0),
            },
            other => Outline::Circle(other.bounds().size().max_elem() * 0.5),
        };
        let outer = if collapsed {
            None
        } else if fan {
            // Веер — контур его подложки (огранённый, прямые рёбра).
            let mut b = arrange::Backdrop::default();
            arr.backdrop(p, &mut b);
            b.outline.map(Outline::Poly)
        } else if kind == ViewKind::Wheel {
            // Колесо — контур его подложки (если она есть), иначе внешний
            // восьмиугольник секторов (апофема `R1·k`): только прямые рёбра,
            // как у самого колеса.
            let mut b = arrange::Backdrop::default();
            arr.backdrop(p, &mut b);
            b.outline.map(Outline::Poly).or_else(|| {
                let wd = arrange::wheel::WheelDims::of(p.scale, p.wheel);
                let oct = crate::geom::octagon(Pos2::ZERO, wd.r1, 22.5);
                Plate::new(oct.points()).map(Outline::Poly)
            })
        } else {
            // Места с позициями (соты) — огибающая «гранью вверх» около всех
            // нарисованных клеток; кольцо — внешний круг мест.
            let mut cells = Vec::new();
            if arr.positions(p) > 0 {
                arr.placeholders(&[], usize::MAX, p, &mut cells);
            }
            Some(
                envelope(&cells)
                    .unwrap_or(Outline::Circle(style.ring_radius + style.node_size * 0.5)),
            )
        };
        let line = if fan {
            style.line.lerp_to_gamma(style.fg_dim, FAN_GHOST_MIX)
        } else {
            style.line.gamma_multiply(GHOST_ALPHA)
        };
        Self {
            line,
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
        let mut mesh = Mesh::default();
        for o in std::iter::once(self.hub).chain(self.outer) {
            match o {
                // Многоугольник — своей полосой 1 px целиком внутри формы
                // (внешняя кромка растушёвки — край формы, как у ячеек).
                Outline::Poly(pl) => poly_outline(&mut mesh, &pl, c, b, color),
                _ => outline(painter, c, o, inset, stroke),
            }
        }
        if !mesh.is_empty() {
            painter.add(Shape::mesh(mesh));
        }
    }
}

/// Контур многоугольника `pl`, сдвинутого в `c`, полосой `b` (1 физический
/// пиксель, растушёвка тоже `b`) внутри формы в меш.
fn poly_outline(mesh: &mut Mesh, pl: &Plate, c: Pos2, b: f32, color: egui::Color32) {
    let src = pl.points();
    let mut buf = [Pos2::ZERO; crate::geom::PLATE_MAX];
    let n = src.len().min(buf.len());
    for (o, s) in buf.iter_mut().zip(src) {
        *o = *s + c.to_vec2();
    }
    if buf[..n].iter().all(|p| p.is_finite()) {
        crate::paint::poly::outline_inside(mesh, &buf[..n], b, color, b);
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
        // Многоугольники рисует `poly_outline` (полосой в меш).
        Outline::Poly(_) => {}
    }
}
