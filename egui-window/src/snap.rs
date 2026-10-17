//! Реестр показанных `egui-window` (для прилипания и «верхнего окна») и
//! чистая математика прилипания.

use egui::{Context, Id, IdMap, LayerId, Order, Rect};

use crate::VIEWPORT_MARGIN;
use crate::resize::Edges;

/// Раз во столько проходов реестр чистится от давно не показанных id.
const PRUNE_EVERY: u64 = 120;
/// Окно, не показанное столько проходов, — не сосед и не кандидат в
/// «верхние» (закрытое, либо id был динамическим и больше не встречается).
const STALE_AFTER: u64 = 2;

/// id окна → номер прохода, когда его показывали последний раз.
/// `scratch` — переиспользуемый буфер прямоугольников соседей.
#[derive(Clone, Default)]
struct Registry {
    seen: IdMap<u64>,
    last_prune: u64,
    scratch: Vec<Rect>,
}

pub(crate) fn key(ctx: &Context) -> Id {
    Id::unique(("egui-window::registry", ctx.viewport_id()))
}

/// Отметить окно как показанное в этом проходе. O(1); чистка — раз в
/// [`PRUNE_EVERY`] проходов, поэтому динамические id не копятся.
pub(crate) fn register(ctx: &Context, id: Id) {
    let pass = ctx.cumulative_pass_nr();
    let registry_key = key(ctx);
    ctx.data_mut(|d| {
        let r = d.get_temp_mut_or_default::<Registry>(registry_key);
        r.seen.insert(id, pass);
        if pass >= r.last_prune + PRUNE_EVERY {
            r.seen.retain(|_, seen| *seen + STALE_AFTER >= pass);
            r.last_prune = pass;
        }
    });
}

/// Явно закрытое окно перестаёт быть live в этом же проходе.
pub(crate) fn unregister(ctx: &Context, id: Id) {
    let registry_key = key(ctx);
    ctx.data_mut(|d| unregister_in(d, registry_key, id));
}

/// Удаление в существующем общем реестре без клонирования его содержимого.
pub(crate) fn unregister_in(d: &mut egui::util::IdTypeMap, registry_key: Id, id: Id) {
    d.get_temp_mut_or_default::<Registry>(registry_key)
        .seen
        .remove(&id);
}

/// Сколько id сейчас в реестре (для тестов чистки).
#[cfg(test)]
pub(crate) fn registry_len(ctx: &Context) -> usize {
    let registry_key = key(ctx);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Registry>(registry_key)
            .seen
            .len()
    })
}

/// Работа с реестром под одним `memory_mut`: реестр вынимается из
/// `m.data`, чтобы одновременно читать `m.areas()`, и кладётся обратно.
fn with_registry<R>(ctx: &Context, f: impl FnOnce(&egui::Memory, &mut Registry, u64) -> R) -> R {
    let pass = ctx.cumulative_pass_nr();
    let registry_key = key(ctx);
    ctx.memory_mut(|m| {
        let mut reg = std::mem::take(m.data.get_temp_mut_or_default::<Registry>(registry_key));
        let out = f(m, &mut reg, pass);
        *m.data.get_temp_mut_or_default::<Registry>(registry_key) = reg;
        out
    })
}

fn is_live(m: &egui::Memory, seen: u64, pass: u64, id: Id) -> bool {
    seen + STALE_AFTER >= pass && m.areas().is_visible(&LayerId::new(Order::Middle, id))
}

/// `f` получает прямоугольники видимых соседних окон (прошлого кадра).
/// Закрытые и давно не показанные окна не попадают. Без аллокаций после
/// прогрева буфера.
pub(crate) fn with_neighbours<R>(ctx: &Context, me: Id, f: impl FnOnce(&[Rect]) -> R) -> R {
    with_registry(ctx, |m, reg, pass| {
        reg.scratch.clear();
        for (&id, &seen) in &reg.seen {
            if id != me
                && is_live(m, seen, pass, id)
                && let Some(r) = m.area_rect(id)
            {
                reg.scratch.push(r);
            }
        }
        f(&reg.scratch)
    })
}

/// Верхний ли `layer` среди видимых `egui-window`. Прочие слои
/// `Order::Middle` (обычные `egui::Area` — HUD, тулбары) не учитываются:
/// иначе любой такой слой навсегда «отнимал» верх и `Esc` не работал.
/// `Context::top_layer_id` не годится ещё и потому, что список порядка
/// egui не чистит от закрытых окон.
pub(crate) fn is_top_layer(ctx: &Context, layer: LayerId) -> bool {
    with_registry(ctx, |m, reg, pass| {
        // Только точный последний физический слой: top_layer_id исключает
        // sublayer и потому не эквивалентен каноническому обходу ниже.
        let mut layers = m.layer_ids();
        if let Some(last) = layers.nth(layers.len().saturating_sub(1))
            && last.order == Order::Middle
            && reg
                .seen
                .get(&last.id)
                .is_some_and(|&seen| is_live(m, seen, pass, last.id))
        {
            return last == layer;
        }
        m.layer_ids()
            .filter(|l| {
                l.order == Order::Middle
                    && reg
                        .seen
                        .get(&l.id)
                        .is_some_and(|&seen| is_live(m, seen, pass, l.id))
            })
            .last()
            == Some(layer)
    })
}

/// Адресат Escape фиксируется до register/unregister и собственного закрытия.
/// Это отдельный маршрут ввода, а не предсказание будущего порядка `is_top`.
#[derive(Clone, Copy)]
struct EscapeRoute {
    pass: u64,
    pressed: Option<LayerId>,
}

fn escape_route_key(ctx: &Context) -> Id {
    Id::unique(("egui-window::escape-route", ctx.viewport_id()))
}

pub(crate) fn snapshot_escape_route(ctx: &Context) {
    if !ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        return;
    }
    let key = escape_route_key(ctx);
    let pass = ctx.cumulative_pass_nr();
    if ctx
        .data(|data| data.get_temp::<EscapeRoute>(key))
        .is_some_and(|route| route.pass == pass)
    {
        return;
    }
    // Тот же logical-modifier predicate, что у consume_key: Ctrl+Escape
    // не обрывает префикс перед более поздним обычным Escape.
    let press = ctx.input(|input| {
        let mut press = None;
        for event in &input.events {
            match event {
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.matches_logically(egui::Modifiers::NONE) => return press,
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => press = Some(*pos),
                _ => {}
            }
        }
        None
    });
    let pressed = press
        .filter(|pos| pos.x.is_finite() && pos.y.is_finite())
        .and_then(|pos| ctx.layer_id_at(pos))
        .filter(|layer| {
            with_registry(ctx, |memory, registry, pass| {
                layer.order == Order::Middle
                    && registry
                        .seen
                        .get(&layer.id)
                        .is_some_and(|&seen| is_live(memory, seen, pass, layer.id))
            })
        });
    ctx.data_mut(|data| data.insert_temp(key, EscapeRoute { pass, pressed }));
}

pub(crate) fn is_escape_target(ctx: &Context, layer: LayerId) -> bool {
    let key = escape_route_key(ctx);
    let pass = ctx.cumulative_pass_nr();
    let pressed = ctx
        .data(|data| data.get_temp::<EscapeRoute>(key))
        .filter(|route| route.pass == pass)
        .and_then(|route| route.pressed);
    match pressed {
        Some(target) => target == layer,
        None => is_top_layer(ctx, layer),
    }
}

/// Ближайшее к какой-либо из `edges` значение из `targets` в пределах `px`
/// — как сдвиг.
fn nearest(edges: &[f32], targets: impl Iterator<Item = f32> + Clone, px: f32) -> Option<f32> {
    let mut best: Option<f32> = None;
    for &e in edges {
        for t in targets.clone() {
            let d = t - e;
            if d.abs() <= px && best.is_none_or(|b| d.abs() < b.abs()) {
                best = Some(d);
            }
        }
    }
    best
}

/// Цели по X: края `bounds` (с margin) и левые/правые грани соседей,
/// перекрывающихся с `r` по Y (с допуском `px`).
fn x_targets(r: Rect, bounds: Rect, others: &[Rect], px: f32) -> impl Iterator<Item = f32> + Clone {
    let inner = bounds.shrink(VIEWPORT_MARGIN);
    [inner.left(), inner.right()].into_iter().chain(
        others
            .iter()
            .filter(move |o| r.top() <= o.bottom() + px && o.top() <= r.bottom() + px)
            .flat_map(|o| [o.left(), o.right()]),
    )
}

/// Цели по Y — симметрично [`x_targets`].
fn y_targets(r: Rect, bounds: Rect, others: &[Rect], px: f32) -> impl Iterator<Item = f32> + Clone {
    let inner = bounds.shrink(VIEWPORT_MARGIN);
    [inner.top(), inner.bottom()].into_iter().chain(
        others
            .iter()
            .filter(move |o| r.left() <= o.right() + px && o.left() <= r.right() + px)
            .flat_map(|o| [o.top(), o.bottom()]),
    )
}

/// Прилипание перемещаемого окна: по каждой оси обе его грани ищут
/// ближайшую цель — это даёт и «встык», и выравнивание одноимённых граней.
pub(crate) fn snap_move(r: Rect, bounds: Rect, others: &[Rect], px: f32) -> Rect {
    let dx = nearest(&[r.left(), r.right()], x_targets(r, bounds, others, px), px);
    let dy = nearest(&[r.top(), r.bottom()], y_targets(r, bounds, others, px), px);
    r.translate(egui::vec2(dx.unwrap_or(0.0), dy.unwrap_or(0.0)))
}

/// Прилипание при ресайзе: двигаются только тянущиеся грани.
pub(crate) fn snap_edges(mut r: Rect, e: Edges, bounds: Rect, others: &[Rect], px: f32) -> Rect {
    let xs = x_targets(r, bounds, others, px);
    let ys = y_targets(r, bounds, others, px);
    if e.left {
        r.min.x += nearest(&[r.min.x], xs.clone(), px).unwrap_or(0.0);
    } else if e.right {
        r.max.x += nearest(&[r.max.x], xs.clone(), px).unwrap_or(0.0);
    }
    if e.top {
        r.min.y += nearest(&[r.min.y], ys.clone(), px).unwrap_or(0.0);
    } else if e.bottom {
        r.max.y += nearest(&[r.max.y], ys, px).unwrap_or(0.0);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Vec2};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
    }

    #[test]
    fn snap_move_pulls_edge_within_threshold_and_ignores_far_targets() {
        let vp = rect(0.0, 0.0, 1000.0, 800.0);
        let other = [rect(100.0, 100.0, 200.0, 200.0)];
        // В 5 px от правой грани соседа → встык.
        assert_eq!(
            snap_move(rect(305.0, 150.0, 100.0, 100.0), vp, &other, 8.0).left(),
            300.0
        );
        // В 20 px — нет.
        assert_eq!(
            snap_move(rect(320.0, 150.0, 100.0, 100.0), vp, &other, 8.0).left(),
            320.0
        );
        // Сосед далеко по Y — по X не прилипаем.
        assert_eq!(
            snap_move(rect(305.0, 600.0, 100.0, 100.0), vp, &other, 8.0).left(),
            305.0
        );
        // Край экрана (с margin).
        assert_eq!(
            snap_move(rect(9.0, 400.0, 100.0, 100.0), vp, &[], 8.0).left(),
            VIEWPORT_MARGIN
        );
    }

    #[test]
    fn snap_edges_moves_only_dragged_edge() {
        let vp = rect(0.0, 0.0, 1000.0, 800.0);
        let other = [rect(500.0, 100.0, 200.0, 200.0)];
        let e = Edges {
            right: true,
            ..Edges::default()
        };
        let r = snap_edges(rect(100.0, 100.0, 395.0, 150.0), e, vp, &other, 8.0);
        assert_eq!((r.left(), r.right()), (100.0, 500.0));
    }

    #[test]
    fn top_lookup_with_empty_layers_and_registry_is_false() {
        let rig = egui_test_rig::Rig::new([800.0, 600.0]);
        assert_eq!(rig.ctx().memory(|memory| memory.layer_ids().len()), 0);
        assert!(!is_top_layer(
            rig.ctx(),
            LayerId::new(Order::Middle, Id::unique("absent"))
        ));
    }

    #[test]
    fn registry_prunes_ids_not_seen_recently() {
        let rig = egui_test_rig::Rig::new([800.0, 600.0]);
        let ctx = rig.ctx();
        let registry_key = key(ctx);
        for i in 0..50 {
            ctx.data_mut(|d| {
                let r = d.get_temp_mut_or_default::<Registry>(registry_key);
                r.seen.insert(Id::unique(i), 0);
            });
        }
        // Проход далеко впереди: при регистрации старые id вычищаются.
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Registry>(registry_key)
                .last_prune = 0
        });
        for _ in 0..(PRUNE_EVERY + 1) {
            rig.frame(Vec::new(), |_| {});
        }
        register(ctx, Id::unique("live"));
        assert_eq!(registry_len(ctx), 1, "остался только живой id");
    }
}
