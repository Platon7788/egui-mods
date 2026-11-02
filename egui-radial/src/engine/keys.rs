//! Клавиатура и фокус (спека §7.7, `docs/RADIAL-SPIKE.md` §7.9 п.4).
//!
//! - **Одна остановка Tab — хаб.** Узлы фокуса egui не получают (`Sense` без
//!   `FOCUSABLE`); внутри панели фокус «бродит» сам — roving-цель движка
//!   ([`KeyMemory`] в записи экземпляра в `Memory`). `Focus::Tab` — хаб
//!   фокусируемый всегда; `Focus::Manual` — только по явному запросу
//!   (`Orbit::request_focus`) и пока держит фокус (иначе Tab с него бы не
//!   ушёл); `Focus::Off` — нефокусируемый, а если фокус у хаба всё же оказался
//!   (смена режима, программный запрос), движок его отдаёт (`surrender_focus`),
//!   так что `egui_wants_keyboard_input()` мира не ломается.
//! - **Фильтр фокуса.** Каждый кадр хаб в фокусе ставит
//!   `set_focus_lock_filter` (стрелки и Esc — движку, Tab — egui). Фильтр
//!   действует со следующего кадра после получения фокуса, поэтому на
//!   `gained_focus` хаб просит один кадр (`request_repaint`): в событийном
//!   режиме иначе этим кадром стала бы следующая клавиша.
//! - **Стрелки:** ←/↑ назад, →/↓ вперёд через `Arrangement::neighbor`, Home/End
//!   — края; с хаба вперёд — первое место, назад — последнее; по чипам —
//!   по кругу. Циклический узел страниц — обычное место кольца.
//! - **Enter/Space** egui превращает в клик хаба (он в фокусе); слой ввода
//!   относит такой клик к roving-цели (`InputOptions::roving`). На узле с
//!   детьми раскрытие уводит roving на первый чип ([`finish`]).
//! - **Esc:** раскрыты чипы — закрыть и вернуть roving родителю; иначе —
//!   отдать фокус (`surrender_focus`). Если фильтра ещё нет, egui снимает фокус
//!   по Esc сам в `begin_pass`: признак «был в фокусе» берётся из прошлого
//!   кадра, а при закрытии чипов фокус возвращается хабу.
//! - **Сочетания** узлов — opt-in (`Orbit::shortcuts(true)`), через
//!   `egui_mods_core::shortcut::consume_first`: только пока экземпляр показан
//!   и включён, независимо от сворачивания и страницы; сработавшее сочетание
//!   съедается, поэтому из двух экземпляров выигрывает вызванный в кадре
//!   первым; у текстового поля в фокусе сочетания не отбираются (политика
//!   `consume_first`).

use egui::{Context, EventFilter, Id, Key, KeyboardShortcut, Modifiers};
use egui_mods_core::shortcut;

use crate::arrange::{Arrangement, Dir, Nav, NavHint};
use crate::model::{Focus, Radial, RadialId};

use super::Engine;
use super::command::Command;
use super::controls;
use super::frame::{Frame, Target, TargetKey};

/// Фильтр фокуса хаба: стрелки и Esc — движку, Tab — egui (К7).
pub(crate) const LOCK: EventFilter = EventFilter {
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
    tab: false,
};

/// Клавиатура экземпляра между кадрами.
#[derive(Clone, Debug, Default)]
pub(crate) struct KeyMemory {
    /// Roving-цель; `None` — хаб.
    roving: Option<TargetKey>,
    /// Enter/Space по узлу с детьми: если он раскрылся, roving уходит на
    /// первый чип (ставится до команд, снимается в [`finish`]).
    into_chips: Option<RadialId>,
    /// Кандидаты сочетаний: буфер переиспользуется между кадрами.
    shortcuts: Vec<(KeyboardShortcut, RadialId)>,
    /// В этом кадре был второй Esc (чипов нет): popup закрывается.
    escaped: bool,
    /// Виджет в фокусе на момент панели в прошлом кадре (`None` — никто).
    /// egui снимает фокус по Esc ещё в `begin_pass`, поэтому «фокуса нет ни у
    /// кого» в кадре Esc ещё не значит, что Esc ничей.
    last_focus: Option<Id>,
}

impl KeyMemory {
    /// Запомнить фокус на момент панели (зовётся каждый интерактивный кадр).
    pub(crate) fn note_focus(&mut self, focused: Option<Id>) {
        self.last_focus = focused;
    }

    /// Виджет в фокусе в конце прошлого кадра панели.
    pub(crate) fn last_focus(&self) -> Option<Id> {
        self.last_focus
    }

    /// Второй Esc в этом кадре (сбрасывает признак).
    pub(crate) fn take_escaped(&mut self) -> bool {
        std::mem::take(&mut self.escaped)
    }

    /// Roving-цель (`None` — хаб).
    #[must_use]
    pub(crate) fn roving(&self) -> Option<TargetKey> {
        self.roving
    }

    /// Перевести roving на `key` (AccessKit `Focus`).
    pub(crate) fn set_roving(&mut self, key: Option<TargetKey>) {
        self.roving = key.filter(|&k| k != TargetKey::Hub);
    }
}

/// Вход клавиатуры кадра.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KeyInput {
    /// `Id` виджета хаба.
    pub(crate) hub: Id,
    pub(crate) focus: Focus,
    /// Запрос фокуса в этом кадре (`Orbit::request_focus`).
    pub(crate) request_focus: bool,
    /// Панель и родительский `Ui` включены.
    pub(crate) enabled: bool,
    /// Только хаб (свёрнутая панель, класс `Hub`).
    pub(crate) hub_only: bool,
    /// Сочетания узлов включены (`Orbit::shortcuts`).
    pub(crate) shortcuts: bool,
    /// Esc обрабатывается и без фокуса панели, если фокуса нет ни у кого
    /// (popup: закрывается по Esc и при `Focus::Off`).
    pub(crate) escape_unfocused: bool,
}

/// Хаб фокусируемый в этом кадре (чувство с `FOCUSABLE`).
#[must_use]
pub(crate) fn hub_focusable(ctx: &Context, inp: &KeyInput) -> bool {
    if !inp.enabled {
        // Выключенная панель — не остановка Tab.
        return false;
    }
    match inp.focus {
        Focus::Tab => true,
        // Только пока держит фокус: иначе он — лишняя остановка Tab, а
        // нефокусируемый в фокусе не отдал бы его по Tab.
        Focus::Manual => ctx.memory(|m| m.has_focus(inp.hub)),
        _ => false,
    }
}

/// Запрос фокуса и `Focus::Off` — до регистрации хаба (тогда `gained_focus`
/// виден уже в этом кадре).
pub(crate) fn request(ctx: &Context, inp: &KeyInput) {
    if inp.focus == Focus::Off || !inp.enabled {
        ctx.memory_mut(|m| m.surrender_focus(inp.hub));
    } else if inp.request_focus {
        ctx.memory_mut(|m| m.request_focus(inp.hub));
    }
}

/// Сочетания узлов (opt-in): кандидаты — видимые включённые узлы и дети
/// независимо от страницы и сворачивания. Кадр без нажатых клавиш (почти
/// каждый) — без обхода модели.
pub(crate) fn shortcuts<A>(
    ctx: &Context,
    radial: &Radial<'_, A>,
    mem: &mut KeyMemory,
    inp: &KeyInput,
    cmds: &mut Vec<Command>,
) {
    if !inp.shortcuts || !inp.enabled || !shortcut::has_shortcut_input(ctx) {
        return;
    }
    mem.shortcuts.clear();
    // Узлы с удержанием сочетанием не выполняются (обход подтверждения):
    // их сочетание не перехватывается.
    for n in radial.nodes_slice() {
        let d = n.data();
        if !d.is_visible() || !d.is_enabled() {
            continue;
        }
        if let Some(sc) = d.shortcut().filter(|_| d.hold_to_confirm().is_none()) {
            mem.shortcuts.push((sc, d.id()));
        }
        for c in n.children() {
            let cd = c.data();
            if cd.is_visible()
                && cd.is_enabled()
                && cd.hold_to_confirm().is_none()
                && let Some(sc) = cd.shortcut()
            {
                mem.shortcuts.push((sc, cd.id()));
            }
        }
    }
    if let Some(id) = shortcut::consume_first(ctx, &mem.shortcuts) {
        cmds.push(Command::Shortcut(id));
    }
}

/// Клавиши панели до регистрации виджетов: стрелки, Home/End, Esc; пометка
/// Enter/Space для ухода на чипы. Кадр движка — свежий (до команд кадра).
pub(crate) fn before<A>(
    ctx: &Context,
    arr: &dyn Arrangement,
    radial: &Radial<'_, A>,
    engine: &Engine,
    mem: &mut KeyMemory,
    inp: &KeyInput,
    cmds: &mut Vec<Command>,
) {
    mem.into_chips = None;
    mem.escaped = false;
    if !inp.enabled {
        return;
    }
    let hub = inp.hub;
    let (has, had, nobody) = ctx.memory(|m| {
        (
            m.has_focus(hub),
            m.had_focus_last_frame(hub),
            m.focused().is_none(),
        )
    });
    let frame = engine.frame();

    // Esc. Без фильтра (первый кадр фокуса) egui уже снял фокус в
    // `begin_pass`: «был в фокусе» — по прошлому кадру. Popup слушает Esc и
    // без фокуса, если фокуса нет ни у кого (`escape_unfocused`) — и не было
    // в прошлом кадре: иначе этот Esc снял фокус с текстового поля мира
    // (egui в `begin_pass`) и закрывать popup им же нельзя.
    let unowned = nobody && mem.last_focus.is_none_or(|f| f == hub);
    if (has || (had && nobody) || (inp.escape_unfocused && unowned))
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        match frame.open.filter(|_| !inp.hub_only) {
            Some(open) => {
                cmds.push(Command::CloseChips);
                mem.roving = Some(TargetKey::Node(open));
                if !has && had {
                    ctx.memory_mut(|m| m.request_focus(hub));
                }
            }
            None => {
                // Второй Esc: фокус — миру; popup по признаку закрывается.
                ctx.memory_mut(|m| m.surrender_focus(hub));
                mem.roving = None;
                mem.escaped = true;
            }
        }
        return;
    }
    if !has || inp.hub_only {
        return;
    }

    // Стрелки и края; повтор клавиши в одном кадре — столько же шагов.
    // ←/→ на шаге в фокусе меняют значение (`Command::Step`) вместо
    // перехода; ↑/↓ уходят с него как обычно.
    for (key, dir) in [
        (Key::ArrowLeft, Dir::Left),
        (Key::ArrowUp, Dir::Up),
        (Key::ArrowRight, Dir::Right),
        (Key::ArrowDown, Dir::Down),
        (Key::Home, Dir::Home),
        (Key::End, Dir::End),
    ] {
        let n = ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
        if n > 0
            && matches!(dir, Dir::Left | Dir::Right)
            && let Some(k) = mem.roving
            && controls::is_stepper(frame, radial, k)
        {
            let n = i32::try_from(n).unwrap_or(i32::MAX);
            let delta = if matches!(dir, Dir::Left) { -n } else { n };
            cmds.push(Command::Step { target: k, delta });
            continue;
        }
        for _ in 0..n {
            mem.roving = step(arr, engine, mem.roving, dir);
        }
    }

    // Enter/Space не съедаются: egui делает из них клик хаба.
    if ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space))
        && let Some(TargetKey::Node(id)) = mem.roving
        && let Some(t) = frame.resolve_key(TargetKey::Node(id))
        && let Target::Slot(i) = t
        && frame.items.get(i).is_some_and(|it| it.flags.has_children)
    {
        mem.into_chips = Some(id);
    }
}

/// После регистрации хаба: фильтр фокуса каждый кадр, кадр на получение
/// фокуса (фильтр встаёт только со следующего), отказ от фокуса при
/// `Focus::Off` и у выключенной панели (фильтр не ставится: Esc и стрелки
/// идут миру). Возвращает «хаб в фокусе».
pub(crate) fn after_register(ctx: &Context, inp: &KeyInput) -> bool {
    let hub = inp.hub;
    if inp.focus == Focus::Off || !inp.enabled {
        // Клик фокус в egui 0.37 не даёт, но программный запрос мог.
        ctx.memory_mut(|m| m.surrender_focus(hub));
        return false;
    }
    let (has, had) = ctx.memory(|m| (m.has_focus(hub), m.had_focus_last_frame(hub)));
    if has {
        ctx.memory_mut(|m| m.set_focus_lock_filter(hub, LOCK));
        if !had {
            ctx.request_repaint();
        }
    }
    has
}

/// Конец кадра (после всех команд): раскрытие по Enter/Space уводит roving на
/// первый чип, затем [`fix_roving`].
pub(crate) fn finish<A>(
    mem: &mut KeyMemory,
    frame: &Frame,
    radial: &Radial<'_, A>,
    hub_only: bool,
) {
    if let Some(id) = mem.into_chips.take()
        && !hub_only
        && frame.open == Some(id)
        && let Some(first) = frame.chips.first()
    {
        mem.roving = Some(TargetKey::Chip(first.id));
    }
    fix_roving(mem, frame, radial, hub_only);
}

/// Привести roving к кадру: пропавший чип — к родителю, если тот на месте;
/// пропавший узел — к хабу; свёрнутая панель — хаб.
pub(crate) fn fix_roving<A>(
    mem: &mut KeyMemory,
    frame: &Frame,
    radial: &Radial<'_, A>,
    hub_only: bool,
) {
    let Some(k) = mem.roving else {
        return;
    };
    if hub_only || k == TargetKey::Hub {
        mem.roving = None;
        return;
    }
    if frame.resolve_key(k).is_some() {
        return;
    }
    mem.roving = match k {
        TargetKey::Chip(id) => radial
            .find(id)
            .and_then(|v| v.parent)
            .map(TargetKey::Node)
            .filter(|&p| frame.resolve_key(p).is_some()),
        _ => None,
    };
}

/// Следующая roving-цель по направлению `dir`.
fn step(
    arr: &dyn Arrangement,
    engine: &Engine,
    roving: Option<TargetKey>,
    dir: Dir,
) -> Option<TargetKey> {
    let frame = engine.frame();
    let slots = engine.slots();
    let n = slots.len().min(frame.items.len());
    if n == 0 {
        return roving;
    }
    let slot_at_order = |want: usize| {
        slots
            .iter()
            .position(|s| s.order == want)
            .and_then(|i| Target::Slot(i).key(frame))
    };
    match roving.and_then(|k| frame.resolve_key(k)) {
        None | Some(Target::Hub) => match dir {
            Dir::Left | Dir::Up | Dir::End => slot_at_order(n - 1),
            Dir::Right | Dir::Down | Dir::Home => slot_at_order(0),
        },
        Some(Target::Slot(i)) => match arr.neighbor(&slots[..n], i, dir, NavHint::default()) {
            Nav::Slot(j) => Target::Slot(j).key(frame).or(roving),
            Nav::IntoChips => Target::Chip(0).key(frame).or(roving),
            Nav::OutOfChips | Nav::None => roving,
        },
        Some(Target::Chip(j)) => {
            let m = frame.chips.len();
            let j = match dir {
                Dir::Left | Dir::Up => (j + m - 1) % m,
                Dir::Right | Dir::Down => (j + 1) % m,
                Dir::Home => 0,
                Dir::End => m - 1,
            };
            Target::Chip(j).key(frame).or(roving)
        }
    }
}
