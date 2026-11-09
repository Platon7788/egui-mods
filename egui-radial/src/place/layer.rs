//! Слой панели над миром (спека §6, `docs/RADIAL-SPIKE.md` К1–К3): общая
//! механика `show_hud` и `show_popup`.
//!
//! - Панель рисуется в корневом `Ui` своего `LayerId` без `Area`
//!   (`Ui::new(.., UiBuilder::new().layer_id(..).max_rect(content_rect))`):
//!   в нём **ничего не выделяется**, `min_rect` остаётся пустым, узлы — только
//!   `interact` и `painter`, поэтому пустое место пропускает клики, тягу и
//!   колесо миру (К2).
//! - Каждый показанный кадр слой вносится в `Areas::order` через
//!   `set_state` (иначе он рисуется поверх всего, а попадание получает под
//!   всем, К3): порядки отрисовки и попадания совпадают.
//! - Прямоугольник состояния — нарисованное **под указателем** (узел, хаб,
//!   чип, подложка) либо, когда под указателем ничего нет, прямоугольник
//!   **нулевого размера в центре квадрата** (под хабом): так
//!   `ctx.is_pointer_over_egui()` и `egui_wants_pointer_input()` истинны над
//!   узлами и ложны над пустым местом (К1). Заглушка лежит внутри панели, а
//!   не за экраном: иначе она раздувала бы `ctx.globally_used_rect()` (у
//!   `Order::Middle`). `interactable: false` для «пустого» состояния нельзя:
//!   такой слой выпадает из хит-теста целиком.
//! - egui 0.37 не освобождает записи слоёв (`Areas`: состояние, порядок,
//!   видимость) — каждый новый `LayerId` остаётся в памяти окна навсегда и
//!   удорожает каждый проход (сортировка порядка, пересборка его карты,
//!   линейный поиск в `set_state`). Слой HUD и popup — `LayerId::new(order,
//!   Id экземпляра)` (публичный контракт: по нему приложение ставит
//!   `set_transform_layer` до первого показа), поэтому новый `Id` на каждую
//!   сессию — утечка. Рекомендуется постоянный `Id` на место панели и ключ
//!   вкладки в `session(..)` (сброс временного состояния без нового слоя);
//!   отладочная сборка один раз на окно предупреждает (`log::warn!`), когда
//!   слоёв в окне больше [`LAYER_WARN`].

use egui::{Align2, AreaState, Context, LayerId, Rect, Ui, UiBuilder, Vec2};

/// Корневой `Ui` слоя `layer` на прямоугольник `max_rect` (ничего не
/// выделяет). Обрезка его `painter` и попадание узлов — тоже `max_rect`
/// (`Ui::new` берёт `clip_rect = max_rect`): у HUD это рамка `Host`, у popup —
/// `content_rect`.
pub(crate) fn layer_ui(ctx: &Context, layer: LayerId, max_rect: Rect) -> Ui {
    Ui::new(
        ctx.clone(),
        layer.id.with("egui-radial.layer"),
        UiBuilder::new().layer_id(layer).max_rect(max_rect),
    )
}

/// Слоёв egui в окне больше этого — разовое предупреждение отладочной сборки.
pub(crate) const LAYER_WARN: usize = 256;

/// Внести слой в порядок `Areas` с прямоугольником `hot` (нарисованное под
/// указателем) или точкой в центре квадрата панели `square`.
pub(crate) fn set_state(ctx: &Context, layer: LayerId, hot: Option<Rect>, square: Rect) {
    let r = hot.unwrap_or_else(|| Rect::from_min_size(square.center(), Vec2::ZERO));
    let layers = ctx.memory_mut(|m| {
        m.areas_mut().set_state(
            layer,
            AreaState {
                pivot_pos: Some(r.min),
                pivot: Align2::LEFT_TOP,
                size: Some(r.size()),
                interactable: true,
                last_became_visible_at: None,
            },
        );
        m.layer_ids().len()
    });
    if cfg!(debug_assertions) && layers > LAYER_WARN {
        warn_many_layers(ctx, layers);
    }
}

/// `Id` отметки «предупреждение о слоях окна уже было».
fn warned_id(ctx: &Context) -> egui::Id {
    egui::Id::NULL.with(("egui-radial.layer-warned", ctx.viewport_id()))
}

/// Разовое (на окно) предупреждение: слоёв egui в окне больше
/// [`LAYER_WARN`] — скорее всего, новый `Id` HUD или popup на каждую сессию.
fn warn_many_layers(ctx: &Context, layers: usize) {
    let id = warned_id(ctx);
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));
    log::warn!(
        "egui-radial: в окне {:?} уже {layers} слоёв egui (больше {LAYER_WARN}), а egui их \
         не освобождает. Слой HUD и popup — их Id: не делайте новый Id на вкладку или \
         сессию. Держите постоянный Id места (роль панели или док-слот) и передавайте \
         .session(ключ вкладки) — временное состояние сбросится само, данные вкладки \
         остаются в её RadialState (README, раздел «Tabs and documents»).",
        ctx.viewport_id()
    );
}

/// Было ли предупреждение о слоях в текущем окне (тесты).
#[cfg(test)]
pub(crate) fn warned_many_layers(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(warned_id(ctx)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use egui::Id;
    use egui_test_rig::Rig;

    use super::{LAYER_WARN, warned_many_layers};
    use crate::{Node, Orbit, Radial, RadialState};

    fn radial() -> Radial<'static, u32> {
        Radial::new()
            .node(Node::new("Один", 1))
            .node(Node::new("Два", 2))
    }

    fn layers(rig: &Rig) -> usize {
        rig.ctx().memory(|m| m.layer_ids().len())
    }

    /// Аудит A1: новый `Id` HUD на каждый показ (README советовал `Id` с
    /// номером сессии) — слои egui копятся без предела (egui 0.37 их не
    /// освобождает), отладочная сборка один раз предупреждает. Постоянный
    /// `Id` места с `Orbit::forget` на смене сессии — слоёв не прибавляется.
    #[test]
    fn hud_ids_per_session_grow_layers_and_warn_once() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let base = layers(&rig);
        for i in 0..2000 {
            let _ = rig.frame(vec![], |ui| {
                let ctx = ui.ctx().clone();
                let _ = Orbit::new("s")
                    .memory_ttl(16, std::time::Duration::ZERO)
                    .show_hud(
                        &ctx,
                        Id::unique(("s", i)),
                        &radial(),
                        &mut RadialState::default(),
                    );
            });
        }
        let grown = layers(&rig) - base;
        assert!(
            grown >= 1990,
            "слоёв прибавилось {grown} — egui их не освобождает"
        );
        assert!(cfg!(not(debug_assertions)) || warned_many_layers(rig.ctx()));

        // Постоянный `Id` места: сессия сменилась — `forget` (прежняя
        // рекомендация) или ключ `session` (новая: каждый кадр — другая
        // сессия, HUD и popup); слоёв не прибавляется, предупреждения нет.
        for with_session in [false, true] {
            let rig = Rig::new([800.0, 600.0]).warmed_up();
            let slot = Id::unique("autobattle");
            let mut after_first = 0;
            for session in 0..2000u32 {
                if !with_session && session % 50 == 0 {
                    Orbit::forget(rig.ctx(), slot);
                }
                let _ = rig.frame(vec![], |ui| {
                    let ctx = ui.ctx().clone();
                    let mut st = RadialState::default();
                    if with_session {
                        let _ = Orbit::new("s").session(session).show_hud(
                            &ctx,
                            slot,
                            &radial(),
                            &mut st,
                        );
                        let _ = Orbit::new("p").session(session).show_popup(
                            &ctx,
                            egui::pos2(400.0, 300.0),
                            session % 2 == 0,
                            &radial(),
                            &mut st,
                        );
                    } else {
                        let _ = Orbit::new("s").show_hud(&ctx, slot, &radial(), &mut st);
                    }
                });
                if session == 1 {
                    after_first = layers(&rig);
                }
            }
            assert_eq!(layers(&rig), after_first, "слоёв не прибавляется");
            assert!(layers(&rig) <= LAYER_WARN && !warned_many_layers(rig.ctx()));
            assert!(crate::stats(rig.ctx()).instances <= 2);
        }
    }
}
