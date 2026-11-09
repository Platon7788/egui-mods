//! Элементы управления (спека §5.3, §7.6, §7.7, §7.9): переключатель, шаг,
//! индикатор и подтверждение удержанием (`hold_to_confirm`).
//!
//! - **Переключатель** — клик, Enter/Space, AccessKit `Click` дают
//!   `Toggled { on: !checked }` (команда `Activate`, `engine::command`);
//!   состояние ведёт приложение, `selected` не пишется.
//! - **Шаг** — клик по левой/правой половине формы узла или чипа
//!   ([`after_register`] заменяет `Activate` на `Step ∓1`), ←/→ при фокусе
//!   (`engine::keys::before`), колесо при `wheel_step` (только пока указатель
//!   над **своим** виджетом шага — `Interactions::hovered`, а не по
//!   прямоугольнику слоя, который отстаёт на кадр), AccessKit
//!   Increment/Decrement (`engine::a11y::poll`). Каждый жест — одно `Stepped`.
//!   Колесо над любым своим нарисованным поглощается (без `wheel_step` —
//!   ничего не делает); над пустым местом — уходит миру.
//! - **Индикатор** — только рисуется; нажатие поглощается без событий.
//! - **Удержание** (узел-действие или переключатель с `hold_to_confirm`):
//!   клик, Enter/Space-клик и сочетание его не выполняют. Мышь — нажатие
//!   основной кнопкой на узле начинает удержание; Enter/Space на roving-узле —
//!   по `key_down`. Пока идёт удержание, каждый кадр просится
//!   `request_repaint` (и ещё один кадр после сработавшего); события
//!   `HoldProgress` — при смене доли с шагом 1/[`HOLD_STEPS`]; по окончании —
//!   `HoldProgress(1)` и действие узла. **Отмена** (`HoldCancelled`):
//!   отпускание (проверяется раньше срока: отпущенная в кадре окончания
//!   кнопка не выполняет),
//!   `WindowFocused(false)` (или `RawInput::focused` упал), `PointerGone`,
//!   выход указателя за точную форму узла, тяга поля сот (`HexField::pan`), Esc, выключение панели или узла,
//!   сворачивание, смена страницы/состава (цели нет в кадре), закрытие popup,
//!   пропуск кадра (панель не показана в каком-то проходе между двумя
//!   кадрами удержания — `ctx.cumulative_pass_nr`),
//!   у клавиатуры — потеря фокуса и уход roving. Кнопки мыши после потери
//!   фокуса окна считаются отпущенными: egui их не сбрасывает, поэтому
//!   удержание начинается только по **событию** нажатия в этом кадре.
//!   AccessKit `Click` — второе подтверждающее действие: первый взводит узел
//!   на [`CONFIRM_WINDOW`] с (метка времени, кадров не просит; в описании
//!   узла — просьба подтвердить), второй в окне выполняет действие.

use std::time::Duration;

use egui::{Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Vec2};

use crate::model::{NodeKind, Radial, RadialId};

use super::Engine;
use super::command::Command;
use super::events::RadialEvent;
use super::frame::{Frame, Target, TargetKey};
use super::input::Interactions;

/// Шагов доли удержания для `HoldProgress` (события — не чаще смены шага).
pub(crate) const HOLD_STEPS: f32 = 20.0;
/// Окно подтверждения AccessKit `Click` у узла с удержанием, секунды.
pub(crate) const CONFIRM_WINDOW: f64 = 3.0;
/// Точек прокрутки тачпада на один шаг.
const TRACKPAD_POINTS_PER_STEP: f32 = 40.0;

/// Чем держат.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// Основная кнопка мыши (касание).
    Pointer,
    /// Enter или Space на roving-узле.
    Key(Key),
}

/// Идущее удержание.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold {
    key: TargetKey,
    id: RadialId,
    source: Source,
    start: f64,
    secs: f64,
    /// Проход egui (`ctx.cumulative_pass_nr`), в котором удержание видели в
    /// последний раз. Панель не показана в проходе между ними (вкладка
    /// скрыта, HUD спрятан) — удержание отменяется: отпускание могло
    /// случиться без нас.
    pass: u64,
    /// Последний отданный шаг доли (`HoldProgress`).
    step: u32,
    /// Доля на этот кадр (рисование).
    t: f32,
}

/// Память элементов управления экземпляра между кадрами.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ControlsMemory {
    hold: Option<Hold>,
    /// Взведённый AccessKit `Click`: цель и срок (время egui).
    armed: Option<(TargetKey, f64)>,
    /// Накопленная прокрутка тачпада над шагом.
    wheel: Option<(TargetKey, f32)>,
}

impl ControlsMemory {
    /// Цель и доля идущего удержания (рисование кольца).
    #[must_use]
    pub(crate) fn hold_progress(&self) -> Option<(TargetKey, f32)> {
        self.hold.map(|h| (h.key, h.t))
    }

    /// Взведённая AccessKit-цель, если срок не вышел к моменту `now`.
    #[must_use]
    pub(crate) fn armed(&self, now: f64) -> Option<TargetKey> {
        self.armed
            .filter(|&(_, until)| now <= until)
            .map(|(k, _)| k)
    }

    /// Отменить идущее удержание (`HoldCancelled`) и снять взвод.
    pub(crate) fn cancel<A>(&mut self, events: &mut Vec<RadialEvent<A>>) {
        if let Some(h) = self.hold.take() {
            events.push(RadialEvent::HoldCancelled { id: h.id });
        }
        self.armed = None;
        self.wheel = None;
    }
}

/// Длительность удержания цели `key`, если оно у неё действует: узел-действие
/// (в том числе с детьми) или переключатель без детей (с детьми он только
/// раскрывает), включённый.
#[must_use]
pub(crate) fn hold_of<A>(
    frame: &Frame,
    radial: &Radial<'_, A>,
    key: TargetKey,
) -> Option<Duration> {
    let t = frame.resolve_key(key)?;
    let (d, r) = frame.target_data(radial, t)?;
    let dur = d.hold_to_confirm()?;
    let opens = !r.chip && r.flags.has_children;
    match d.kind() {
        NodeKind::Action(_) => Some(dur),
        NodeKind::Toggle { .. } if !opens => Some(dur),
        _ => None,
    }
}

/// Цель — шаг, у которого нажатие меняет значение (шаг с детьми ведёт себя
/// как контейнер).
#[must_use]
pub(crate) fn is_stepper<A>(frame: &Frame, radial: &Radial<'_, A>, key: TargetKey) -> bool {
    let Some(t) = frame.resolve_key(key) else {
        return false;
    };
    frame.target_data(radial, t).is_some_and(|(d, r)| {
        matches!(d.kind(), NodeKind::Stepper { .. }) && (r.chip || !r.flags.has_children)
    })
}

/// Цель включена (с учётом родителя у чипа).
fn enabled<A>(frame: &Frame, radial: &Radial<'_, A>, key: TargetKey) -> bool {
    frame
        .resolve_key(key)
        .and_then(|t| frame.target_data(radial, t))
        .is_some_and(|(_, r)| r.flags.enabled)
}

/// Esc во время удержания — отмена; Esc съедается (чипы и popup им не
/// закрываются). Зовётся до клавиш панели (`keys::before`).
pub(crate) fn escape<A>(ctx: &Context, mem: &mut ControlsMemory, events: &mut Vec<RadialEvent<A>>) {
    if mem.hold.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        mem.cancel(events);
    }
}

/// Вход [`after_register`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ControlsInput {
    /// Панель и родительский `Ui` включены.
    pub(crate) enabled: bool,
    /// Только хаб (свёрнута, класс `Hub`).
    pub(crate) hub_only: bool,
    /// Хаб держит фокус клавиатуры.
    pub(crate) focused: bool,
    /// Roving-цель (`None` — хаб).
    pub(crate) roving: Option<TargetKey>,
    /// Цель закреплённого нажатия мыши (`InputMemory`).
    pub(crate) pressed: Option<TargetKey>,
    /// `wheel_step` панели (узел может переопределить).
    pub(crate) wheel_step: bool,
    /// Указатель в координатах слоя панели и слоя списка
    /// (`input::surface_points`, A8).
    pub(crate) pointer: Option<(egui::Pos2, egui::Pos2)>,
    /// Идёт тяга поля (`HexField::pan`): удержание мышью отменяется — поле
    /// едет за рукой, и указатель из формы узла не выходит.
    pub(crate) panning: bool,
    /// Номер прохода: указатель над целью — по показанному в прошлом проходе
    /// (`Engine::resolve_seen`, A1).
    pub(crate) pass: u64,
}

/// После регистрации целей: удержание (старт, ход, отмена, окончание),
/// фильтр кликов по узлам с удержанием, взвод AccessKit, клик по половинам
/// шага, колесо шага. Команды дописываются в `io.cmds`, события удержания —
/// в `events` (до событий команд). Возвращает «нужен кадр»: идёт удержание
/// (кадр каждый кадр) или оно только что кончилось действием — тогда один
/// кадр следом, чтобы приложение показало итог (переключатель под
/// `Selection::Momentary` состояния панели не меняет, а ввода в кадре
/// удержания нет — egui сам кадр не сделает).
pub(crate) fn after_register<A>(
    ctx: &Context,
    engine: &Engine,
    radial: &Radial<'_, A>,
    mem: &mut ControlsMemory,
    inp: &ControlsInput,
    io: &mut Interactions,
    events: &mut Vec<RadialEvent<A>>,
) -> bool {
    let frame = engine.frame();
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    filter_clicks(engine, radial, mem, io, now, inp.pass);
    wheel(ctx, frame, radial, mem, inp, io);

    let mut done = false;
    if let Some(h) = mem.hold {
        match advance(ctx, engine, radial, inp, h, now, pass) {
            Advance::Cancel => mem.cancel(events),
            Advance::Done => {
                if h.step < HOLD_STEPS as u32 {
                    events.push(RadialEvent::HoldProgress { id: h.id, t: 1.0 });
                }
                mem.hold = None;
                done = true;
                io.cmds.push(Command::Activate(h.key));
            }
            Advance::Going(t) => {
                let step = (t * HOLD_STEPS).floor() as u32;
                if step > h.step {
                    events.push(RadialEvent::HoldProgress {
                        id: h.id,
                        t: step as f32 / HOLD_STEPS,
                    });
                }
                mem.hold = Some(Hold {
                    step: step.max(h.step),
                    t,
                    pass,
                    ..h
                });
            }
        }
    } else if inp.enabled && !inp.hub_only {
        start(ctx, frame, radial, mem, inp, (now, pass), events);
    }
    mem.hold.is_some() || done
}

/// Ход удержания в этом кадре.
enum Advance {
    Cancel,
    Done,
    Going(f32),
}

fn advance<A>(
    ctx: &Context,
    engine: &Engine,
    radial: &Radial<'_, A>,
    inp: &ControlsInput,
    h: Hold,
    now: f64,
    pass: u64,
) -> Advance {
    let frame = engine.frame();
    // Пропуск кадров: панель не показывали между прошлым и этим проходом —
    // что было с кнопкой, неизвестно; опасное действие без воли
    // пользователя хуже лишней отмены (спека §2).
    if pass != h.pass.wrapping_add(1) {
        return Advance::Cancel;
    }
    // Цель на месте и включена (страница, состав, сворачивание, выключение).
    let alive = inp.enabled
        && !inp.hub_only
        && hold_of(frame, radial, h.key).is_some()
        && enabled(frame, radial, h.key);
    let (lost_window, gone, primary_down) = ctx.input(|i| {
        let lost = !i.focused
            || i.events
                .iter()
                .any(|e| matches!(e, Event::WindowFocused(false)));
        let gone = i.events.iter().any(|e| matches!(e, Event::PointerGone));
        (lost, gone, i.pointer.primary_down())
    });
    let (hard_cancel, released) = match h.source {
        Source::Pointer => {
            let inside = inp
                .pointer
                .and_then(|(p, l)| engine.resolve_seen(inp.pass, p, l))
                == Some(h.key);
            (gone || !inside || inp.panning, !primary_down)
        }
        Source::Key(k) => {
            let still = inp.focused && inp.roving == Some(h.key);
            (!still, !ctx.input(|i| i.key_down(k)))
        }
    };
    // Отпускание проверяется раньше срока: отпущенная кнопка не выполняет
    // действие, даже если время вышло.
    if !alive || lost_window || hard_cancel || released {
        return Advance::Cancel;
    }
    let t = if h.secs > 0.0 {
        ((now - h.start) / h.secs).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    if t >= 1.0 {
        Advance::Done
    } else {
        Advance::Going(t)
    }
}

/// Начать удержание: событие нажатия основной кнопки в этом кадре на узле с
/// удержанием или новое (не повтор) нажатие Enter/Space на roving-узле при
/// фокусе панели.
fn start<A>(
    ctx: &Context,
    frame: &Frame,
    radial: &Radial<'_, A>,
    mem: &mut ControlsMemory,
    inp: &ControlsInput,
    (now, pass): (f64, u64),
    events: &mut Vec<RadialEvent<A>>,
) {
    let (pressed_now, key_now, focused_window) = ctx.input(|i| {
        let p = i.events.iter().any(|e| {
            matches!(
                e,
                Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                }
            )
        }) && i.pointer.primary_down();
        let k = [Key::Enter, Key::Space].into_iter().find(|&k| {
            i.key_down(k)
                && i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Key { key, pressed: true, repeat: false, .. } if *key == k
                    )
                })
        });
        (p, k, i.focused)
    });
    if !focused_window {
        return;
    }
    let (key, source) = match (pressed_now, inp.pressed, key_now, inp.roving) {
        (true, Some(k), _, _) => (k, Source::Pointer),
        (_, _, Some(kk), Some(k)) if inp.focused => (k, Source::Key(kk)),
        _ => return,
    };
    let Some(dur) = hold_of(frame, radial, key) else {
        return;
    };
    if !enabled(frame, radial, key) {
        return;
    }
    let id = match key {
        TargetKey::Node(id) | TargetKey::Chip(id) => id,
        TargetKey::Nav | TargetKey::Hub | TargetKey::Free(_) | TargetKey::ChipMore => return,
    };
    mem.armed = None;
    mem.hold = Some(Hold {
        key,
        id,
        source,
        start: now,
        secs: dur.as_secs_f64(),
        pass,
        step: 0,
        t: 0.0,
    });
    events.push(RadialEvent::HoldProgress { id, t: 0.0 });
}

/// Клики по узлам с удержанием не выполняются (мышь и Enter/Space —
/// удержанием); AccessKit `Click` взводит или подтверждает. Клик мышью по
/// шагу — шаг по половине формы (левая — `−1`, правая — `+1`).
fn filter_clicks<A>(
    engine: &Engine,
    radial: &Radial<'_, A>,
    mem: &mut ControlsMemory,
    io: &mut Interactions,
    now: f64,
    pass: u64,
) {
    let frame = engine.frame();
    let mut pointer = io.pointer_click.take();
    let mut k = 0;
    while k < io.cmds.len() {
        let Command::Activate(key) = io.cmds[k] else {
            k += 1;
            continue;
        };
        if hold_of(frame, radial, key).is_some() {
            if io.ak_clicks.contains(&key) && confirm(mem, key, now) {
                k += 1;
            } else {
                io.cmds.remove(k);
            }
            continue;
        }
        if let Some((pk, at)) = pointer
            && pk == key
            && is_stepper(frame, radial, key)
            && let Some(c) = shape_center(engine, key, pass)
        {
            let delta = if at.x < c.x { -1 } else { 1 };
            io.cmds[k] = Command::Step { target: key, delta };
            pointer = None;
        }
        k += 1;
    }
}

/// AccessKit `Click` по узлу с удержанием: первый взводит, второй в окне —
/// подтверждение (`true`).
fn confirm(mem: &mut ControlsMemory, key: TargetKey, now: f64) -> bool {
    if mem.armed(now) == Some(key) {
        mem.armed = None;
        true
    } else {
        mem.armed = Some((key, now + CONFIRM_WINDOW));
        false
    }
}

/// Центр формы цели: показанной в прошлом проходе (половина шага — по тому,
/// что видел пользователь, A1), иначе в раскладке кадра.
fn shape_center(engine: &Engine, key: TargetKey, pass: u64) -> Option<egui::Pos2> {
    // Центр формы, а не её рамки: у многоугольника — центроид (лицо шага
    // рисуется у него). У диагонального сектора колеса центр рамки сдвинут
    // наружу, и клик правее лица попадал в «−».
    if let Some(s) = engine.seen_shape(pass, key) {
        return Some(crate::present::center_of(s));
    }
    match engine.frame().resolve_key(key)? {
        Target::Slot(i) => engine
            .slots()
            .get(i)
            .map(|s| crate::present::center_of(s.shape)),
        Target::Chip(j) => engine
            .chip_shapes()
            .get(j)
            .map(|&s| crate::present::center_of(s)),
        Target::Hub => None,
    }
}

/// Колесо. Пока указатель над своим нарисованным (наведённый виджет цели
/// или подложка), прокрутка кадра съедается (`smooth_scroll_delta`
/// обнуляется каждый такой кадр — и остаток сглаживания egui не уходит тем,
/// кто читает колесо позже панели). Над шагом с `wheel_step` — шаг: одно
/// событие колеса мыши — один шаг (вверх — `+1`), тачпад — по
/// [`TRACKPAD_POINTS_PER_STEP`] точек.
fn wheel<A>(
    ctx: &Context,
    frame: &Frame,
    radial: &Radial<'_, A>,
    mem: &mut ControlsMemory,
    inp: &ControlsInput,
    io: &mut Interactions,
) {
    if io.hovered.is_none() && !io.over_backdrop && !io.over_list {
        mem.wheel = None;
        return;
    }
    // Над своим нарисованным колесо поглощается всегда (спайк, §7.9): тем,
    // кто читает прокрутку позже панели (`ScrollArea` вокруг неё), оно не
    // достаётся — ни сглаженная дельта, ни сырые события `MouseWheel`
    // (события снимаются ниже, после подсчёта шагов). Дельту масштаба
    // Ctrl+колесо (`zoom_delta`) egui 0.37 не даёт обнулить (поле закрыто):
    // её читатель, не проверяющий наведение, получит её (README, Known
    // limits).
    ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    let target = io.hovered_key().filter(|&k| {
        inp.enabled
            && !inp.hub_only
            && is_stepper(frame, radial, k)
            && frame
                .resolve_key(k)
                .and_then(|t| frame.target_data(radial, t))
                .is_some_and(|(d, _)| d.wheel_step().unwrap_or(inp.wheel_step))
    });
    let Some(key) = target else {
        mem.wheel = None;
        strip_wheel(ctx);
        return;
    };
    let mut acc = match mem.wheel {
        Some((k, a)) if k == key => a,
        _ => 0.0,
    };
    let steps = ctx.input(|i| {
        let mut steps = 0i32;
        for e in &i.events {
            let Event::MouseWheel {
                unit,
                delta,
                source,
                ..
            } = *e
            else {
                continue;
            };
            let d = if delta.y == 0.0 { delta.x } else { delta.y };
            if !d.is_finite() || d == 0.0 {
                continue;
            }
            match source {
                MouseWheelSource::Trackpad | MouseWheelSource::Momentum => {
                    acc += match unit {
                        MouseWheelUnit::Point => d,
                        _ => d * TRACKPAD_POINTS_PER_STEP,
                    };
                    while acc.abs() >= TRACKPAD_POINTS_PER_STEP {
                        let s = acc.signum();
                        steps += s as i32;
                        acc -= s * TRACKPAD_POINTS_PER_STEP;
                    }
                }
                _ => steps += if d > 0.0 { 1 } else { -1 },
            }
        }
        steps
    });
    mem.wheel = Some((key, acc));
    strip_wheel(ctx);
    if steps != 0 {
        io.cmds.push(Command::Step {
            target: key,
            delta: steps,
        });
    }
}

/// Снять события колеса кадра (поглощение над своим нарисованным).
fn strip_wheel(ctx: &Context) {
    ctx.input_mut(|i| {
        i.events.retain(|e| !matches!(e, Event::MouseWheel { .. }));
    });
}

/// Знаков после запятой для значения шага: столько, сколько у самого шага
/// (`0.05` → 2, `1` → 0), не больше 6.
#[must_use]
pub(crate) fn decimals(step: f32) -> usize {
    let s = f64::from(step.abs());
    if !s.is_finite() || s == 0.0 {
        return 0;
    }
    for d in 0..=6 {
        let m = s * 10f64.powi(d);
        // Допуск — погрешность f32 (~7 значащих цифр), но не меньше 1e-3.
        if (m - m.round()).abs() <= (m * 1e-6).max(1e-3) {
            return d as usize;
        }
    }
    6
}

/// Значение шага для `Display`: число знаков по шагу (без локали:
/// разделитель — точка), без «−0»; не конечное — пусто. Рисование пишет его
/// в переиспользуемый буфер (без `String` на кадр).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueText {
    pub(crate) v: f32,
    pub(crate) step: f32,
}

impl std::fmt::Display for ValueText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.v.is_finite() {
            return Ok(());
        }
        let d = decimals(self.step);
        let p = 10f64.powi(d as i32);
        let r = (f64::from(self.v) * p).round() / p;
        let r = if r == 0.0 { 0.0 } else { r };
        write!(f, "{r:.d$}")
    }
}

/// Значение шага текстом (см. [`ValueText`]).
#[must_use]
pub(crate) fn format_value(v: f32, step: f32) -> String {
    ValueText { v, step }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_text_uses_step_decimals_without_negative_zero() {
        assert_eq!(format_value(0.25, 0.05), "0.25");
        assert_eq!(format_value(0.5, 0.1), "0.5");
        assert_eq!(format_value(3.0, 1.0), "3");
        assert_eq!(format_value(-0.01, 0.1), "0.0");
        assert_eq!(format_value(12.5, 2.5), "12.5");
        assert_eq!(format_value(1.0 / 3.0, 1.0 / 3.0), "0.333333");
        assert_eq!(format_value(f32::NAN, 1.0), "");
        assert_eq!(format_value(12345.6, 12345.6), "12345.6");
        assert_eq!(decimals(0.05), 2);
        assert_eq!(decimals(f32::INFINITY), 0);
        assert_eq!(decimals(0.0), 0);
    }
}
