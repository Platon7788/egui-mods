//! Уборка памяти экземпляров (Task 21 A).
//!
//! Память экземпляра (`super::Instance`: движок, ввод, клавиатура, удержание,
//! рисование с кэшем текстов) и памяти размещений (`super::hud::HudMemory`,
//! `super::popup::PopupMemory`) лежат в `ctx.data` (temp) по `Id`
//! экземпляра. Без уборки каждый новый `Id` (сессия, вкладка,
//! перегенерированная панель) оставлял бы их навсегда. `RadialState`
//! принадлежит приложению и здесь не трогается.
//!
//! Реестр — одна запись в `ctx.data` на окно (`ViewportId`: счётчик проходов
//! у каждого окна свой): список `Id` экземпляров и курсор обхода. Каждый
//! показ экземпляра:
//! - отмечает в его записи проход, время `input.time`, окно и место в реестре
//!   (новый экземпляр дописывается в конец — запись помнит свой индекс, поиска
//!   нет);
//! - проверяет несколько записей реестра по кругу: [`SCAN_PER_PASS`] за
//!   проход окна и ещё [`SCAN_PER_NEW`] за каждый новый экземпляр (иначе
//!   поток новых `Id` обгонял бы обход). Цена — `O(1)` на показ, без
//!   выделений, пока ничего не добавляется.
//!
//! Запись убирается, если экземпляр не показывался **и** не меньше
//! `Ttl::passes` проходов своего окна, **и** не меньше `Ttl::secs` секунд
//! `input.time` (умолчание — 1024 прохода и 30 с, `Orbit::memory_ttl`). Оба
//! условия нужны: в событийном цикле простой — это ноль проходов (панель,
//! скрытая на ночь, остаётся), а частые проходы чужих панелей не убирают
//! панель, скрытую на секунду. Убранная панель при возврате — как при первом
//! показе: `RadialState` цел, анимации раскрытия egui помнит сам, удержание и
//! незавершённое нажатие забыты (событий о них нет).
//!
//! Таймеров и запросов кадра нет: уборка идёт только внутри показа другой
//! панели того же окна. `Orbit::forget` убирает экземпляр сразу.
//!
//! Закрытое окно: `ctx.data` общий для всех окон, а проходов у закрытого окна
//! больше нет — его реестр не обошёл бы никто. Поэтому список окон с реестрами
//! (одна запись на контекст) проверяется по одному окну за проход любого
//! окна: окно, которое egui уже забыл (`cumulative_pass_nr_for == 0` — egui
//! убирает состояние окна, когда родитель перестал его показывать или окно
//! закрыто), закрыто — его экземпляры (вместе с кэшем текстов) и реестр
//! убираются целиком. Источник — сам egui, а не `raw.viewports` интеграции:
//! интеграция на `egui-winit` может перечислять там только текущее окно.

use std::time::Duration;

use egui::util::IdTypeMap;
use egui::util::id_type_map::RawKey;
use egui::{Context, Id, ViewportId};

use super::Instance;
use super::hud::HudMemory;
use super::popup::PopupMemory;

/// Проверок записей реестра за проход окна.
pub(crate) const SCAN_PER_PASS: usize = 4;
/// Дополнительных проверок за каждый новый экземпляр.
pub(crate) const SCAN_PER_NEW: usize = 2;
/// Наименьший порог в проходах: экземпляр, показанный в прошлом проходе, в
/// этом может быть показан позже уборки — он не должен считаться ушедшим.
const MIN_PASSES: u64 = 2;

/// Порог уборки экземпляра (`Orbit::memory_ttl`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ttl {
    /// Проходов окна без показа.
    pub(crate) passes: u64,
    /// Секунд `input.time` без показа.
    pub(crate) secs: f64,
}

impl Default for Ttl {
    fn default() -> Self {
        Self {
            passes: 1024,
            secs: 30.0,
        }
    }
}

impl Ttl {
    /// Порог из билдера: проходов не меньше [`MIN_PASSES`].
    pub(crate) fn new(passes: u64, after: Duration) -> Self {
        Self {
            passes: passes.max(MIN_PASSES),
            secs: after.as_secs_f64(),
        }
    }
}

/// Отметки показа в записи экземпляра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    /// Проход окна, в котором экземпляр показан последним.
    pub(crate) pass: u64,
    /// Время `input.time` того показа.
    pub(crate) time: f64,
    /// Окно (у каждого свой счётчик проходов и свой реестр).
    pub(crate) viewport: ViewportId,
    /// Индекс в реестре окна (`None` — ещё не внесён).
    pub(crate) slot: Option<usize>,
    /// Порог уборки.
    pub(crate) ttl: Ttl,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            pass: 0,
            time: 0.0,
            viewport: ViewportId::ROOT,
            slot: None,
            ttl: Ttl::default(),
        }
    }
}

impl Seen {
    /// Экземпляр не показывался дольше порога.
    fn stale(&self, pass: u64, now: f64) -> bool {
        pass.saturating_sub(self.pass) >= self.ttl.passes && now - self.time >= self.ttl.secs
    }
}

/// Окна, у которых есть реестр (одна запись на контекст), и курсор проверки
/// закрытых.
#[derive(Clone, Debug, Default)]
struct Viewports {
    ids: Vec<ViewportId>,
    cursor: usize,
}

/// `Id` списка окон с реестрами.
fn viewports_id() -> Id {
    Id::NULL.with("egui-radial.viewports")
}

/// Реестр экземпляров окна.
#[derive(Clone, Debug, Default)]
struct Registry {
    /// Окно реестра (`None` — реестр только что создан и ещё не в списке окон).
    viewport: Option<ViewportId>,
    ids: Vec<Id>,
    /// Следующая проверяемая запись.
    cursor: usize,
    /// Проход, в котором уже сделаны проверки «за проход».
    pass: Option<u64>,
}

/// `Id` реестра окна `viewport`.
fn registry_id(viewport: ViewportId) -> Id {
    Id::NULL.with(("egui-radial.registry", viewport))
}

/// Что делать с записью реестра.
enum Verdict {
    Keep,
    /// Запись — повтор или экземпляр переехал в другое окно: убрать только её.
    Drop,
    /// Экземпляр ушёл: убрать его память и запись.
    Evict,
}

/// Убрать память экземпляра `id` всех видов размещений.
fn remove_memory(d: &mut IdTypeMap, id: Id) {
    d.remove::<Instance>(id);
    d.remove::<HudMemory>(super::hud::memory_id(id));
    d.remove::<PopupMemory>(super::popup::memory_id(id));
}

fn instance_ref(d: &IdTypeMap, id: Id) -> Option<&Instance> {
    d.get_temp_raw(RawKey::new::<Instance>(id))?.downcast_ref()
}

pub(super) fn instance_mut(d: &mut IdTypeMap, id: Id) -> Option<&mut Instance> {
    d.get_temp_raw_mut(RawKey::new::<Instance>(id))?
        .downcast_mut()
}

impl Registry {
    fn verdict(
        &self,
        d: &IdTypeMap,
        i: usize,
        viewport: ViewportId,
        pass: u64,
        now: f64,
    ) -> Verdict {
        let Some(inst) = instance_ref(d, self.ids[i]) else {
            // Память уже убрана (`Orbit::forget`, приложение очистило
            // `ctx.data`): остатки размещений — тоже.
            return Verdict::Evict;
        };
        let s = &inst.seen;
        if s.slot != Some(i) || s.viewport != viewport {
            Verdict::Drop
        } else if s.stale(pass, now) {
            Verdict::Evict
        } else {
            Verdict::Keep
        }
    }

    /// Убрать запись `i` (последняя встаёт на её место; её экземпляр узнаёт
    /// новый индекс).
    fn swap_remove(&mut self, d: &mut IdTypeMap, i: usize) {
        let last = self.ids.len() - 1;
        let _ = self.ids.swap_remove(i);
        if i < last
            && let Some(inst) = instance_mut(d, self.ids[i])
            && inst.seen.slot == Some(last)
        {
            inst.seen.slot = Some(i);
        }
    }

    /// Проверить до `budget` записей по кругу.
    fn sweep(
        &mut self,
        d: &mut IdTypeMap,
        budget: usize,
        viewport: ViewportId,
        pass: u64,
        now: f64,
    ) {
        for _ in 0..budget {
            if self.ids.is_empty() {
                self.cursor = 0;
                return;
            }
            if self.cursor >= self.ids.len() {
                self.cursor = 0;
            }
            let i = self.cursor;
            match self.verdict(d, i, viewport, pass, now) {
                Verdict::Keep => self.cursor += 1,
                Verdict::Drop => self.swap_remove(d, i),
                Verdict::Evict => {
                    remove_memory(d, self.ids[i]);
                    self.swap_remove(d, i);
                }
            }
        }
    }
}

/// Отметки текущего показа.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Show {
    pub(crate) pass: u64,
    pub(crate) time: f64,
    pub(crate) viewport: ViewportId,
    pub(crate) ttl: Ttl,
    /// Окно, проверяемое на закрытие в этом проходе, и закрыто ли оно
    /// (`None` — проверять нечего или список окон интеграции неполон).
    pub(crate) closed: Option<ViewportId>,
}

impl Show {
    pub(crate) fn of(ctx: &Context, ttl: Ttl) -> Self {
        let viewport = ctx.viewport_id();
        // Кандидат — по курсору списка окон (чтение без выделений).
        let candidate = ctx.data(|d| {
            let v = d.get_temp_raw(RawKey::new::<Viewports>(viewports_id()))?;
            let v = v.downcast_ref::<Viewports>()?;
            v.ids.get(v.cursor % v.ids.len().max(1)).copied()
        });
        // Окно, прошедшее хотя бы один проход, egui помнит, пока оно живо.
        let closed = candidate
            .filter(|&c| c != viewport && c != ViewportId::ROOT)
            .filter(|&c| ctx.cumulative_pass_nr_for(c) == 0);
        Self {
            pass: ctx.cumulative_pass_nr(),
            time: ctx.input(|i| i.time),
            viewport,
            ttl,
            closed,
        }
    }
}

/// Убрать реестр закрытого окна `dead` и память его экземпляров (кроме
/// переехавших в другое окно).
fn collect_closed(d: &mut IdTypeMap, dead: ViewportId) {
    let rid = registry_id(dead);
    let Some(reg) = d
        .get_temp_raw_mut(RawKey::new::<Registry>(rid))
        .and_then(|r| r.downcast_mut::<Registry>())
        .map(std::mem::take)
    else {
        return;
    };
    for &id in &reg.ids {
        let moved = instance_ref(d, id).is_some_and(|i| i.seen.viewport != dead);
        if !moved {
            remove_memory(d, id);
        }
    }
    d.remove::<Registry>(rid);
}

/// Шаг проверки закрытых окон за проход окна: внести окно реестра в список
/// (один раз), убрать закрытое окно `show.closed`, сдвинуть курсор.
fn viewports_step(d: &mut IdTypeMap, reg: &mut Registry, show: Show) {
    let list = d.get_temp_mut_or_default::<Viewports>(viewports_id());
    if reg.viewport.is_none() {
        reg.viewport = Some(show.viewport);
        if !list.ids.contains(&show.viewport) {
            list.ids.push(show.viewport);
        }
    }
    if let Some(dead) = show.closed
        && let Some(i) = list.ids.iter().position(|&v| v == dead)
    {
        let _ = list.ids.swap_remove(i);
        collect_closed(d, dead);
    } else if !list.ids.is_empty() {
        list.cursor = (list.cursor + 1) % list.ids.len();
    }
}

/// Положить запись экземпляра `inst` на место (`Id` `instance`), отметить
/// показ в реестре окна и проверить несколько записей. Зовётся в конце
/// кадра панели — внутри `ctx.data_mut`.
pub(super) fn put_back(d: &mut IdTypeMap, instance: Id, mut inst: Instance, show: Show) {
    let rid = registry_id(show.viewport);
    let mut reg = std::mem::take(d.get_temp_mut_or_default::<Registry>(rid));
    // Пока запись была снаружи, обхода не было (он идёт только здесь), так
    // что её индекс верен; индекс другого окна — не в этом реестре.
    let mut seen = Seen {
        slot: inst
            .seen
            .slot
            .filter(|_| inst.seen.viewport == show.viewport),
        ..inst.seen
    };
    let fresh = seen.slot.is_none_or(|i| reg.ids.get(i) != Some(&instance));
    if fresh {
        seen.slot = Some(reg.ids.len());
        reg.ids.push(instance);
    }
    seen.pass = show.pass;
    seen.time = show.time;
    seen.viewport = show.viewport;
    seen.ttl = show.ttl;
    inst.seen = seen;
    *d.get_temp_mut_or_default::<Instance>(instance) = inst;
    let mut budget = if fresh { SCAN_PER_NEW } else { 0 };
    if reg.pass != Some(show.pass) {
        reg.pass = Some(show.pass);
        budget += SCAN_PER_PASS;
        viewports_step(d, &mut reg, show);
    } else if reg.viewport.is_none() {
        viewports_step(
            d,
            &mut reg,
            Show {
                closed: None,
                ..show
            },
        );
    }
    reg.sweep(d, budget, show.viewport, show.pass, show.time);
    *d.get_temp_mut_or_default::<Registry>(rid) = reg;
}

/// Забыть экземпляр `instance` сразу (`Orbit::forget`).
pub(crate) fn forget(ctx: &Context, instance: Id) {
    ctx.data_mut(|d| remove_memory(d, instance));
}

/// Сводка памяти egui-radial и слоёв egui окна ([`stats`]): что держит
/// крейт в `ctx.data` и сколько слоёв уже накопил egui.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Записей экземпляров панелей (все окна): память движка, ввода,
    /// анимаций и кэш текстов. Ограничено уборкой (`memory_ttl`), с
    /// постоянными `Id` мест — числом мест.
    pub instances: usize,
    /// Записей памяти HUD (все окна) — экземпляров, показанных `show_hud`.
    pub huds: usize,
    /// Записей памяти popup (все окна) — экземпляров, показанных
    /// `show_popup`.
    pub popups: usize,
    /// Записей в реестре уборки текущего окна (запись забытого экземпляра
    /// уходит обходом чуть позже).
    pub registered: usize,
    /// Окон, у которых есть реестр.
    pub viewports: usize,
    /// Слоёв egui в текущем окне — **всех**, не только крейта (`Areas`:
    /// окна, всплывающие, HUD, popup, списки `Tiny`). egui 0.37 записи слоёв
    /// не освобождает: число только растёт, и каждый слой удорожает каждый
    /// проход. С постоянными `Id` мест (и [`crate::Orbit::session`] для
    /// вкладок) оно перестаёт расти после первого показа каждого места.
    pub egui_layers: usize,
}

/// Сводка памяти egui-radial и слоёв egui текущего окна — для отладочной
/// строки приложения и тестов («слоёв не прибавляется»). Только чтение;
/// цена — проход по `ctx.data` (`O(записей)`), не для горячего пути.
pub fn stats(ctx: &Context) -> Stats {
    let rid = registry_id(ctx.viewport_id());
    let mut s = ctx.data(|d| {
        let registered = d
            .get_temp_raw(RawKey::new::<Registry>(rid))
            .and_then(|r| r.downcast_ref::<Registry>())
            .map_or(0, |r| r.ids.len());
        let viewports = d
            .get_temp_raw(RawKey::new::<Viewports>(viewports_id()))
            .and_then(|v| v.downcast_ref::<Viewports>())
            .map_or(0, |v| v.ids.len());
        Stats {
            instances: d.count::<Instance>(),
            huds: d.count::<HudMemory>(),
            popups: d.count::<PopupMemory>(),
            registered,
            viewports,
            egui_layers: 0,
        }
    });
    s.egui_layers = ctx.memory(|m| m.layer_ids().len());
    s
}

/// Есть ли запись экземпляра `instance` (тесты).
#[cfg(test)]
pub(crate) fn has_instance(ctx: &Context, instance: Id) -> bool {
    ctx.data(|d| instance_ref(d, instance).is_some())
}

/// Сколько записей держит крейт в `ctx.data`: экземпляров, памяти HUD,
/// памяти popup и длина реестра окна (отладка и тесты уборки).
#[cfg(test)]
pub(crate) fn counts(ctx: &Context) -> (usize, usize, usize, usize) {
    let rid = registry_id(ctx.viewport_id());
    ctx.data_mut(|d| {
        let reg = d.get_temp_mut_or_default::<Registry>(rid).ids.len();
        (
            d.count::<Instance>(),
            d.count::<HudMemory>(),
            d.count::<PopupMemory>(),
            reg,
        )
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use egui::{Event, Id, Modifiers, PointerButton, Pos2, Rect, Ui, vec2};
    use egui_test_rig::{Rig, ev};

    use super::{counts, has_instance};
    use crate::{Child, Node, Orbit, Radial, RadialEvent, RadialId, RadialState, Size};

    const M: Modifiers = Modifiers::NONE;
    const C: Pos2 = Pos2::new(300.0, 300.0);
    /// Верхний узел кольца (480 pt, радиус 124).
    const TOP: Pos2 = Pos2::new(300.0, 300.0 - 124.0);
    const HOLD: Duration = Duration::from_millis(600);

    fn radial() -> Radial<'static, u32> {
        Radial::new()
            .node(Node::new("Огонь", 1).id("fire").hold_to_confirm(HOLD))
            .node(
                Node::new("Режим", 2)
                    .id("mode")
                    .child(Child::new("Альфа", 21).id("alpha")),
            )
            .node(Node::new("Три", 3).id("three"))
    }

    fn rect() -> Rect {
        Rect::from_center_size(C, vec2(480.0, 480.0))
    }

    /// Встроенная панель с солью `salt` и порогом уборки.
    fn show(
        ui: &mut Ui,
        salt: impl egui::AsIdSalt,
        ttl: Option<(u64, Duration)>,
        st: &mut RadialState,
    ) -> crate::RadialOutput<u32> {
        let mut o = Orbit::new(salt).size(Size::Fixed(480.0));
        if let Some((p, t)) = ttl {
            o = o.memory_ttl(p, t);
        }
        o.show_in(ui, rect(), &radial(), st)
    }

    /// Сторонняя панель в стороне от основной (не перекрывает её узлы).
    fn show_aside(ui: &mut Ui, salt: impl egui::AsIdSalt, ttl: Option<(u64, Duration)>) {
        let mut o = Orbit::new(salt).size(Size::Fixed(60.0));
        if let Some((p, t)) = ttl {
            o = o.memory_ttl(p, t);
        }
        let r = Rect::from_center_size(egui::pos2(700.0, 500.0), vec2(60.0, 60.0));
        let _ = o.show_in(ui, r, &radial(), &mut RadialState::default());
    }

    /// Прогнать `total` разных `Id` по `per_frame` за кадр (встроенные, HUD,
    /// popup по очереди); наибольшие числа записей за прогон.
    fn churn(
        rig: &Rig,
        total: usize,
        per_frame: usize,
        ttl: Option<(u64, Duration)>,
    ) -> (usize, usize, usize, usize) {
        let mut max = (0, 0, 0, 0);
        for f in 0..total / per_frame {
            let _ = rig.frame(vec![], |ui| {
                let ctx = ui.ctx().clone();
                for k in 0..per_frame {
                    let i = f * per_frame + k;
                    let mut st = RadialState::default();
                    let mut o = Orbit::new(("p", i)).size(Size::Fixed(120.0));
                    if let Some((p, t)) = ttl {
                        o = o.memory_ttl(p, t);
                    }
                    let at = egui::pos2(100.0 + 130.0 * k as f32, 100.0);
                    match i % 3 {
                        0 => {
                            let r = Rect::from_center_size(at, vec2(120.0, 120.0));
                            let _ = o.show_in(ui, r, &radial(), &mut st);
                        }
                        1 => {
                            let id = Id::NULL.with(("hud", i));
                            let _ = o.anchor(at).show_hud(&ctx, id, &radial(), &mut st);
                        }
                        _ => {
                            let _ = o.show_popup(&ctx, at, true, &radial(), &mut st);
                        }
                    }
                }
            });
            let c = counts(rig.ctx());
            max = (
                max.0.max(c.0),
                max.1.max(c.1),
                max.2.max(c.2),
                max.3.max(c.3),
            );
        }
        max
    }

    /// 10 000 разных `Id` подряд (встроенные, HUD, popup по очереди):
    /// записи в `ctx.data` и реестр ограничены порогом, а не числом `Id`.
    #[test]
    fn ten_thousand_ids_stay_bounded() {
        // Малый порог, 10 новых `Id` за кадр: живых — порог × 10 (160) плюс
        // отставание обхода (24 проверки на 10 новых: n = 160 / (1 − 10/24) ≈ 274).
        let rig = Rig::new([1400.0, 600.0]).warmed_up();
        let max = churn(&rig, 10_000, 10, Some((16, Duration::ZERO)));
        assert!(max.0 <= 300 && max.3 <= 300, "малый порог: {max:?}");
        assert!(
            max.1 <= 120 && max.2 <= 120,
            "малый порог, HUD/popup: {max:?}"
        );

        // Умолчание (1024 прохода и 30 с; кадр 0,1 с — решают проходы): по
        // одному `Id` за кадр 3000 кадров — живых не больше порога с запасом
        // на обход.
        let rig = Rig::new([1400.0, 600.0]).dt(0.1).warmed_up();
        let max = churn(&rig, 3000, 1, None);
        assert!(max.0 <= 1400 && max.3 <= 1400, "умолчание: {max:?}");
        let now = counts(rig.ctx());
        assert!(now.0 < 1400, "к концу убраны старые: {now:?}");
    }

    /// Панель, показываемая каждый кадр, не убирается при любом числе
    /// других: её удержание идёт до конца и срабатывает.
    #[test]
    fn live_panel_survives_churn_and_keeps_hold() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let mut st = RadialState::default();
        let mut events = Vec::new();
        let mut frame =
            |rig: &Rig, i: usize, evs: Vec<Event>, events: &mut Vec<RadialEvent<u32>>| {
                let _ = rig.frame(evs, |ui| {
                    let out = show(ui, "live", Some((2, Duration::ZERO)), &mut st);
                    events.extend(out.events);
                    for k in 0..5 {
                        show_aside(ui, ("churn", i, k), Some((2, Duration::ZERO)));
                    }
                });
            };
        frame(&rig, 0, vec![Event::PointerMoved(TOP)], &mut events);
        frame(
            &rig,
            1,
            vec![ev::pointer_button(TOP, PointerButton::Primary, true, M)],
            &mut events,
        );
        for i in 2..60 {
            frame(&rig, i, vec![], &mut events);
        }
        assert!(
            events.iter().any(|e| matches!(e, RadialEvent::Action(1))),
            "удержание живой панели сработало: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, RadialEvent::HoldCancelled { .. }))
        );
        let (inst, _, _, reg) = counts(rig.ctx());
        assert!(inst <= 40 && reg <= 40, "{inst} / {reg}");
    }

    /// Уборка скрытой панели и её возврат: `RadialState` цел, событий нет,
    /// кадр — как первый показ на свежем контексте; простой — `MAX`.
    #[test]
    fn return_after_cleanup_is_like_first_show() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let ttl = Some((8u64, Duration::from_millis(500)));
        let mut st = RadialState::default();
        st.select(RadialId::new("three"));
        st.set_open(Some(RadialId::new("mode")));
        let mut id = Id::NULL;
        for _ in 0..3 {
            let _ = rig.frame(vec![], |ui| id = show(ui, "back", ttl, &mut st).instance);
        }
        assert!(has_instance(rig.ctx(), id));
        // Скрыта: другие панели идут 40 кадров (> 8 проходов и > 0,5 с).
        for i in 0..40 {
            let _ = rig.frame(vec![], |ui| show_aside(ui, ("other", i % 2), ttl));
        }
        assert!(!has_instance(rig.ctx(), id), "скрытая панель убрана");
        let saved = st.clone();

        let mut out = None;
        let back = rig.frame(vec![], |ui| out = Some(show(ui, "back", ttl, &mut st)));
        let out = out.expect("кадр");
        assert!(out.events.is_empty(), "без событий: {:?}", out.events);
        assert_eq!(st, saved, "RadialState цел");

        // Первый показ того же на свежем контексте с тем же состоянием.
        let fresh = Rig::new([800.0, 600.0]).warmed_up();
        let mut st2 = saved.clone();
        let first = fresh.frame(vec![], |ui| {
            let _ = show(ui, "back", ttl, &mut st2);
        });
        assert_eq!(
            back.texts(),
            first.texts(),
            "тексты кадра — как у первого показа"
        );
        assert_eq!(
            back.flat().len(),
            first.flat().len(),
            "фигуры — как у первого показа"
        );

        // Чипы раскрытого узла вылетают, как при первом показе (0,5 с).
        let calm = (0..60).any(|_| {
            rig.frame(vec![], |ui| {
                let _ = show(ui, "back", ttl, &mut st);
            })
            .repaint_delay()
                == Duration::MAX
        });
        assert!(calm, "после возврата — простой");
    }

    /// Скрытая во время удержания панель убрана; отпускание — без неё. При
    /// возврате удержание не продолжается и не срабатывает, новое нажатие
    /// работает как обычно.
    #[test]
    fn hidden_panel_with_running_hold_is_cleaned_safely() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let ttl = Some((4u64, Duration::from_millis(100)));
        let mut st = RadialState::default();
        let mut events = Vec::new();
        let mut id = Id::NULL;
        let _ = rig.frame(vec![Event::PointerMoved(TOP)], |ui| {
            id = show(ui, "held", ttl, &mut st).instance;
        });
        let _ = rig.frame(
            vec![ev::pointer_button(TOP, PointerButton::Primary, true, M)],
            |ui| {
                events.extend(show(ui, "held", ttl, &mut st).events);
            },
        );
        // Скрыта с зажатой кнопкой; другие панели идут.
        for _ in 0..30 {
            let _ = rig.frame(vec![], |ui| show_aside(ui, "other", ttl));
        }
        assert!(!has_instance(rig.ctx(), id), "убрана при идущем удержании");
        let _ = rig.frame(
            vec![ev::pointer_button(TOP, PointerButton::Primary, false, M)],
            |_| {},
        );
        events.clear();
        for _ in 0..60 {
            let _ = rig.frame(vec![], |ui| {
                events.extend(show(ui, "held", ttl, &mut st).events)
            });
        }
        assert!(
            events.is_empty(),
            "ни действия, ни хода удержания: {events:?}"
        );
        // Новое удержание — с нуля и до конца.
        let _ = rig.frame(
            vec![ev::pointer_button(TOP, PointerButton::Primary, true, M)],
            |ui| {
                events.extend(show(ui, "held", ttl, &mut st).events);
            },
        );
        for _ in 0..45 {
            let _ = rig.frame(vec![], |ui| {
                events.extend(show(ui, "held", ttl, &mut st).events)
            });
        }
        assert!(
            events.iter().any(|e| matches!(e, RadialEvent::Action(1))),
            "{events:?}"
        );
    }

    /// `Orbit::forget` убирает сразу; следующий показ — как первый.
    #[test]
    fn forget_removes_now() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let mut st = RadialState::default();
        let mut id = Id::NULL;
        let _ = rig.frame(vec![], |ui| id = show(ui, "f", None, &mut st).instance);
        let hud = Id::NULL.with("forget-hud");
        let _ = rig.frame(vec![], |ui| {
            let ctx = ui.ctx().clone();
            let _ = show(ui, "f", None, &mut st);
            let _ = Orbit::new("h").show_hud(&ctx, hud, &radial(), &mut RadialState::default());
        });
        assert_eq!(counts(rig.ctx()).0, 2);
        Orbit::forget(rig.ctx(), id);
        Orbit::forget(rig.ctx(), hud);
        Orbit::forget(rig.ctx(), Id::NULL.with("нет такого"));
        let (inst, huds, _, _) = counts(rig.ctx());
        assert_eq!((inst, huds), (0, 0));
        let _ = rig.frame(vec![], |ui| {
            let out = show(ui, "f", None, &mut st);
            assert!(out.events.is_empty());
        });
        assert!(has_instance(rig.ctx(), id));
        // Запись реестра забытого экземпляра убирается обходом.
        for i in 0..8 {
            let _ = rig.frame(vec![], |ui| {
                let _ = show(ui, "f", None, &mut st);
                show_aside(ui, ("g", i), None);
            });
        }
        let (inst, _, _, reg) = counts(rig.ctx());
        assert_eq!(reg, inst, "реестр без мусора");
    }

    /// Двойники по-прежнему ловятся и после уборки.
    #[test]
    #[should_panic(expected = "один Id")]
    fn twins_still_detected_after_cleanup() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let ttl = Some((2u64, Duration::ZERO));
        for i in 0..20 {
            let _ = rig.frame(vec![], |ui| {
                show_aside(ui, ("t", i), ttl);
            });
        }
        let _ = rig.frame(vec![], |ui| {
            let _ = show(ui, "twin", ttl, &mut RadialState::default());
            let _ = show(ui, "twin", ttl, &mut RadialState::default());
        });
    }

    /// Уборка не просит кадров: после уборки скрытых — простой.
    #[test]
    fn cleanup_keeps_idle() {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let ttl = Some((2u64, Duration::ZERO));
        let mut st = RadialState::default();
        for i in 0..50 {
            let _ = rig.frame(vec![], |ui| {
                let _ = show(ui, "stay", ttl, &mut st);
                show_aside(ui, ("gone", i), ttl);
            });
        }
        let mut delays = Vec::new();
        for _ in 0..30 {
            let out = rig.frame(vec![], |ui| {
                let _ = show(ui, "stay", ttl, &mut st);
            });
            delays.push(out.repaint_delay());
        }
        assert_eq!(counts(rig.ctx()).0, 1, "убраны все ушедшие");
        let tail = &delays[delays.len() - 5..];
        assert!(tail.iter().all(|d| *d == Duration::MAX), "{delays:?}");
    }

    /// Кадр окна `vp` (`raw.viewports` — окна, которые перечисляет интеграция;
    /// часы стенда стоят — уборке закрытых окон время не нужно).
    fn frame_in(
        rig: &Rig,
        vp: egui::ViewportId,
        live: &[egui::ViewportId],
        f: impl FnMut(&mut Ui),
    ) {
        let mut input = rig.input_at(Some(rig.time() + rig.dt_secs()), vec![]);
        input.viewport_id = vp;
        for v in live {
            input.viewports.insert(*v, egui::ViewportInfo::default());
        }
        let _ = rig.run(input, f);
    }

    /// Закрытое окно (аудит A4): реестр в `ctx.data` общий для окон, а уборка
    /// идёт только в своём окне — экземпляры закрытого окна оставались
    /// навсегда. После закрытия их убирает показ в другом окне.
    #[test]
    fn closed_viewport_instances_are_collected() {
        let rig = Rig::new([1400.0, 600.0]).warmed_up();
        rig.ctx().set_embed_viewports(false);
        let (root, v2) = (egui::ViewportId::ROOT, egui::ViewportId::from_hash_of("v2"));
        for _ in 0..3 {
            // Корень держит окно 2 (иначе egui закрывает его в конце прохода).
            frame_in(&rig, root, &[root, v2], |ui| {
                ui.ctx()
                    .show_viewport_deferred(v2, egui::ViewportBuilder::default(), |_, _| {});
                show_aside(ui, "root", None);
            });
            frame_in(&rig, v2, &[root, v2], |ui| {
                for k in 0..10 {
                    show_aside(ui, ("v2", k), None);
                }
            });
        }
        assert_eq!(counts(rig.ctx()).0, 11, "10 в окне 2 и одна в корне");
        // Окно 2 закрыто: только корень, 2000 проходов.
        for _ in 0..2000 {
            frame_in(&rig, root, &[root], |ui| show_aside(ui, "root", None));
        }
        assert_eq!(counts(rig.ctx()).0, 1, "остались только панели корня");
    }

    /// Живое второе окно (корень показывает его каждый проход), даже если
    /// интеграция перечисляет в `raw.viewports` только текущее окно, — не
    /// закрыто: его экземпляры не убираются.
    #[test]
    fn live_viewport_is_kept_without_viewports_list() {
        let rig = Rig::new([1400.0, 600.0]).warmed_up();
        rig.ctx().set_embed_viewports(false);
        let (root, v2) = (egui::ViewportId::ROOT, egui::ViewportId::from_hash_of("v2"));
        frame_in(&rig, root, &[root], |ui| {
            ui.ctx()
                .show_viewport_deferred(v2, egui::ViewportBuilder::default(), |_, _| {});
        });
        frame_in(&rig, v2, &[v2], |ui| show_aside(ui, "in-v2", None));
        for _ in 0..50 {
            frame_in(&rig, root, &[root], |ui| {
                ui.ctx()
                    .show_viewport_deferred(v2, egui::ViewportBuilder::default(), |_, _| {});
                show_aside(ui, "root", None);
            });
        }
        assert_eq!(counts(rig.ctx()).0, 2);
    }
}
