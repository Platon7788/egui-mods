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
//!   по кругу. Циклический узел страниц — обычное место кольца. У поля сот
//!   (R11) стрелки — в сторону; «столбец» ↑/↓ ([`KeyMemory`]) запоминается
//!   первой ↑/↓ и сбрасывается ←/→/Home/End, потерей фокуса (клик мышью) и
//!   любой другой сменой roving.
//! - **Невидимый хаб поля** (`HubKind::FocusOnly`, R9): при получении фокуса
//!   roving без цели становится местом позиции 0 (центральная клетка), а не
//!   хабом; Enter/Space на нём — к roving-цели (`engine::input`: якорь
//!   `focusable_noninteractive` без клика, клавиши разбираются явно).
//! - **Enter/Space** egui превращает в клик хаба (он в фокусе); слой ввода
//!   относит такой клик к roving-цели (`InputOptions::roving`). На узле с
//!   детьми раскрытие уводит roving на первый чип ([`finish`]).
//! - **Esc:** раскрыты чипы — закрыть и вернуть roving родителю; иначе —
//!   отдать фокус (`surrender_focus`). Если фильтра ещё нет, egui снимает фокус
//!   по Esc сам в `begin_pass`: признак «был в фокусе» берётся из прошлого
//!   кадра, а при закрытии чипов фокус возвращается хабу. Право на Esc —
//!   только у панели в фокусе (или по явному правилу popup); открытый список
//!   `Tiny` и `Focus::Off` его не дают — Esc остаётся миру (A4).
//! - **Сочетания** узлов — opt-in (`Orbit::shortcuts(true)`), через
//!   `egui_mods_core::shortcut::consume_first`: только пока экземпляр показан
//!   и включён, независимо от сворачивания и страницы; сработавшее сочетание
//!   съедается, поэтому из двух экземпляров выигрывает вызванный в кадре
//!   первым; у текстового поля в фокусе сочетания не отбираются (политика
//!   `consume_first`).

use egui::{Context, EventFilter, Id, Key, KeyboardShortcut, Modifiers, Vec2};
use egui_mods_core::shortcut;

use crate::arrange::{Arrangement, ChipNav, Dir, HubKind, Nav, NavHint};
use crate::model::{Focus, Radial, RadialId};

use super::Engine;
use super::command::Command;
use super::controls;
use super::frame::{Frame, ItemKind, Target, TargetKey};

/// Фильтр фокуса хаба: стрелки и Esc — движку, Tab — egui (К7).
pub(crate) const LOCK: EventFilter = EventFilter {
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
    tab: false,
};

/// Клавиши цифр колеса: место `i` — цифра `i + 1`.
const DIGITS: [Key; 8] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
];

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
    /// «Столбец» ↑/↓ поля сот (R11): x центра места, с которого начали ходить
    /// по вертикали, в координатах поля без сдвига (`x − clamp_pan(pan)·k`):
    /// сдвиг поля между нажатиями столбец не сбивает.
    column_x: Option<f32>,
    /// Roving после последней ↑/↓: столбец действует, пока roving не сменили
    /// иначе (←/→/Home/End, AccessKit, пропажа цели, Esc, клик).
    column_at: Option<TargetKey>,
    /// В этом кадре нажата Home (поле сот возвращает сдвиг к нулю, R9).
    home: bool,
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

    /// Home в этом кадре (сбрасывает признак).
    pub(crate) fn take_home(&mut self) -> bool {
        std::mem::take(&mut self.home)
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

    /// Забыть столбец ↑/↓.
    fn forget_column(&mut self) {
        self.column_x = None;
        self.column_at = None;
    }

    /// Подсказка ↑/↓: столбец, запомненный с прошлой ↑/↓, если roving с тех
    /// пор не меняли иначе; нет — x текущего места (запоминается). В
    /// координатах мест: хранится без сдвига поля `shift`.
    fn column_hint(&mut self, engine: &Engine, shift: Vec2) -> NavHint {
        if self.column_at != self.roving || self.column_x.is_none() {
            let frame = engine.frame();
            self.column_x = match self.roving.and_then(|k| frame.resolve_key(k)) {
                Some(Target::Slot(i)) => engine
                    .slots()
                    .get(i)
                    .map(|s| s.shape.bounds().center().x - shift.x)
                    .filter(|x| x.is_finite()),
                _ => None,
            };
            self.column_at = self.roving;
        }
        NavHint {
            column_x: self.column_x.map(|x| x + shift.x),
            open: None,
        }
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
    /// Сдвиг поля на экране (`arrange::pan_offset`): перевод столбца ↑/↓
    /// между координатами мест и поля без сдвига.
    pub(crate) shift: Vec2,
    /// Цифры `1..=8` выбирают место `k − 1` (колесо, R-W8).
    pub(crate) digits: bool,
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
    mem.home = false;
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
    if !has {
        // Фокус ушёл (клик мышью по соте снимает его, С10) — столбец забыт.
        mem.forget_column();
    }

    // Esc. Без фильтра (первый кадр фокуса) egui уже снял фокус в
    // `begin_pass`: «был в фокусе» — по прошлому кадру. Popup слушает Esc и
    // без фокуса, если фокуса нет ни у кого (`escape_unfocused`) — и не было
    // в прошлом кадре: иначе этот Esc снял фокус с текстового поля мира
    // (egui в `begin_pass`) и закрывать popup им же нельзя.
    // При `Focus::Off` фокус у панели не бывает: «был в фокусе в прошлом
    // кадре» после смены режима владения Esc не возвращает (A4) — он миру,
    // кроме явного правила popup.
    let unowned = nobody && mem.last_focus.is_none_or(|f| f == hub);
    let owner = inp.focus != Focus::Off && (has || (had && nobody));
    if (owner || (inp.escape_unfocused && unowned))
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        // Колесо (горячий сектор вместо `state.open`): первый Esc уводит только
        // из детей к сектору; сектор без roving в детях — сразу второй Esc.
        let from_kids = matches!(mem.roving, Some(TargetKey::Chip(_) | TargetKey::ChipMore));
        match frame
            .open
            .filter(|_| !inp.hub_only && (!frame.hot_open || from_kids))
        {
            Some(open) => {
                if !frame.hot_open {
                    cmds.push(Command::CloseChips);
                }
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
            mem.forget_column();
            continue;
        }
        if n > 0 && dir == Dir::Home {
            mem.home = true;
        }
        for _ in 0..n {
            let hint = if matches!(dir, Dir::Up | Dir::Down) {
                mem.column_hint(engine, inp.shift)
            } else {
                mem.forget_column();
                NavHint::default()
            };
            mem.roving = step(arr, engine, mem.roving, dir, hint);
            if hint.column_x.is_some() {
                mem.column_at = mem.roving;
            }
        }
    }

    // Цифры колеса: `k` — место `k − 1`, если занято (R-W8).
    if inp.digits {
        for (i, key) in DIGITS.into_iter().enumerate() {
            if ctx.input_mut(|s| s.consume_key(Modifiers::NONE, key))
                && let Some(it) = frame.items.get(i)
                && !matches!(it.kind, ItemKind::Free { .. })
                && let Some(k) = Target::Slot(i).key(frame)
            {
                mem.forget_column();
                mem.roving = Some(k);
                // Удержание не обходится: цифра только ставит фокус (как и
                // сочетания клавиш), подтверждение — Enter/Space с удержанием.
                if controls::hold_of(frame, radial, k).is_none() {
                    cmds.push(Command::Activate(k));
                }
            }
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

/// Конец кадра (после всех команд и регистрации): раскрытие по Enter/Space
/// уводит roving на первый чип, затем [`fix_roving`]. Невидимый хаб поля
/// (`HubKind::FocusOnly`, R9) — не цель: панель в фокусе (`focused`) без
/// roving-цели встаёт на место позиции 0 (центральная клетка). Tab отдаёт
/// фокус хабу при регистрации, поэтому — здесь, в кадре получения фокуса.
pub(crate) fn finish<A>(
    mem: &mut KeyMemory,
    engine: &Engine,
    radial: &Radial<'_, A>,
    hub_only: bool,
    focused: bool,
) {
    let frame = engine.frame();
    if let Some(id) = mem.into_chips.take()
        && !hub_only
        && frame.open == Some(id)
        && let Some(first) = frame.chips.first()
    {
        mem.roving = Some(TargetKey::Chip(first.id));
    }
    fix_roving(mem, frame, radial, hub_only);
    if focused && !hub_only && engine.decor().kind == HubKind::FocusOnly && mem.roving.is_none() {
        mem.roving = home(engine);
    }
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
        // «Ещё…» детей пропал (страниц детей не стало) — к раскрытому узлу.
        TargetKey::ChipMore => frame
            .open
            .map(TargetKey::Node)
            .filter(|&p| frame.resolve_key(p).is_some()),
        _ => None,
    };
}

/// Место с наименьшим порядком обхода (позиция 0 — центральная клетка
/// поля), `None` — мест нет.
fn home(engine: &Engine) -> Option<TargetKey> {
    let frame = engine.frame();
    let slots = engine.slots();
    let n = slots.len().min(frame.items.len());
    (0..n)
        .min_by_key(|&i| slots[i].order)
        .and_then(|i| Target::Slot(i).key(frame))
}

/// Подсказка стрелок с раскрытым местом кадра (R-F9).
fn hint_open(hint: NavHint, frame: &super::frame::Frame) -> NavHint {
    NavHint {
        open: frame.open_slot,
        ..hint
    }
}

/// Следующая roving-цель по направлению `dir` (`hint` — память стрелок).
fn step(
    arr: &dyn Arrangement,
    engine: &Engine,
    roving: Option<TargetKey>,
    dir: Dir,
    hint: NavHint,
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
        Some(Target::Slot(i)) => match arr.neighbor(&slots[..n], i, dir, hint_open(hint, frame)) {
            Nav::Slot(j) => Target::Slot(j).key(frame).or(roving),
            // Внутрь — только к детям этого места (дети другого раскрытого
            // места стрелкой не достаются).
            Nav::IntoChips if frame.open_slot == Some(i) => Target::Chip(0).key(frame).or(roving),
            Nav::IntoChips => roving,
            Nav::OutOfChips | Nav::Chip(_) | Nav::None => roving,
        },
        Some(Target::Chip(j)) => match chip_step(arr, engine, j, dir) {
            Nav::Chip(k) => Target::Chip(k).key(frame).or(roving),
            // К месту-родителю раскрытых детей.
            Nav::OutOfChips => frame
                .open
                .map(TargetKey::Node)
                .filter(|&p| frame.resolve_key(p).is_some())
                .or(roving),
            _ => roving,
        },
    }
}

/// Стрелка `dir` от ребёнка `j` раскрытого места: геометрия детей кадра
/// (формы раскладки, место-родитель, режим) — раскладке
/// ([`Arrangement::chip_neighbor_in`]). Форм столько же, сколько детей
/// кадра; иначе (не сошлось) — без геометрии.
fn chip_step(arr: &dyn Arrangement, engine: &Engine, j: usize, dir: Dir) -> Nav {
    let frame = engine.frame();
    let count = frame.chips.len();
    let shapes = engine.chip_shapes();
    if shapes.len() != count {
        return arr.chip_neighbor(j, count, dir);
    }
    let parent = frame.open_slot.and_then(|i| engine.slots().get(i));
    let nav = ChipNav::new(shapes, parent, engine.child_deco().mode);
    arr.chip_neighbor_in(&nav, j, dir)
}

/// Клавиатура поля сот через настоящий кадр панели (`place::inline::show_in`)
/// с внутренним видом `HexField` (публичный билдер — Task 7; тогда же
/// включаются публичные тесты `tests/keys_a11y.rs`).
#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use egui::accesskit::{self, Role};
    use egui::{Button, Key, Modifiers, Pos2, Rect, Ui, Vec2, Visuals};
    use egui_test_rig::{ModifierSync, Rig, ev};

    use crate::engine::a11y::{TEXT_FIELD, TEXT_FIELD_KEYS};
    use crate::model::{Node, Radial};
    use crate::place::Size;
    use crate::view::{Core, View, ViewKind, ViewOpts};
    use crate::{RadialEvent, RadialState, RadialStyle};

    const C: Pos2 = Pos2::new(300.0, 300.0);

    struct TestView<'a> {
        core: Core<'a>,
        slots: bool,
    }

    impl<'a> View<'a> for TestView<'a> {
        fn core(&self) -> &Core<'a> {
            &self.core
        }

        fn opts(&self) -> ViewOpts {
            ViewOpts {
                kind: ViewKind::HexField,
                slots: self.slots,
                pan: false,
                lens: false,
                parallax: false,
                corner: crate::fan::Corner::Auto,
                children: crate::arrange::ChildrenStyle::default(),
                plate: true,
                wheel: crate::arrange::wheel::WheelGeom::default(),
            }
        }
    }

    /// `n` действий `0..n`: узел `i` — в позиции `i` (`HEX_FIELD_CELLS[i]`).
    fn field(n: u32) -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..n {
            r.push(Node::new(format!("Сота {i}"), i).id(("h", i)));
        }
        r
    }

    struct Scene {
        rig: Rig,
        state: RefCell<RadialState>,
        nodes: u32,
        slots: bool,
        events: RefCell<Vec<RadialEvent<u32>>>,
        focused: RefCell<bool>,
    }

    impl Scene {
        fn new(rig: Rig) -> Self {
            Self::with(rig, 37, false)
        }

        fn with(rig: Rig, nodes: u32, slots: bool) -> Self {
            Self {
                nodes,
                slots,
                rig: rig.sync_modifiers(ModifierSync::FromKeys).warmed_up(),
                state: RefCell::default(),
                events: RefCell::default(),
                focused: RefCell::new(false),
            }
        }

        fn draw(&self, ui: &mut Ui) {
            ui.put(
                Rect::from_center_size(Pos2::new(25.0, 300.0), Vec2::splat(30.0)),
                Button::new("До"),
            );
            let mut core = Core::new("hexkeys", 37);
            core.style = Some(RadialStyle::from_visuals(&Visuals::dark()));
            core.size = Size::Fixed(480.0);
            let v = TestView {
                core,
                slots: self.slots,
            };
            let square = Rect::from_center_size(C, Vec2::splat(480.0));
            let out = crate::place::inline::show_in(
                &v,
                ui,
                square,
                &field(self.nodes),
                &mut self.state.borrow_mut(),
            );
            self.events.borrow_mut().extend(out.events);
            *self.focused.borrow_mut() = out.focused;
        }

        fn frame(&self, events: Vec<egui::Event>) -> egui_test_rig::FrameOutput {
            self.rig.frame(events, |ui| self.draw(ui))
        }

        fn key(&self, k: Key) {
            self.frame(ev::key(k, Modifiers::NONE));
        }

        /// Tab до невидимого хаба («До», затем хаб) и кадр фильтра фокуса.
        fn tab_to_hub(&self) {
            self.frame(vec![]);
            self.key(Key::Tab);
            self.frame(vec![]);
            self.key(Key::Tab);
            self.frame(vec![]);
            assert!(*self.focused.borrow(), "невидимый хаб получил фокус по Tab");
            self.events.borrow_mut().clear();
        }

        /// Действия, пришедшие с прошлого вызова.
        fn actions(&self) -> Vec<u32> {
            std::mem::take(&mut *self.events.borrow_mut())
                .into_iter()
                .filter_map(|e| match e {
                    RadialEvent::Action(a) => Some(a),
                    _ => None,
                })
                .collect()
        }

        /// Клавиши, затем Enter: действие roving-цели.
        fn walk(&self, keys: &[Key]) -> Vec<u32> {
            for &k in keys {
                self.key(k);
            }
            self.key(Key::Enter);
            self.actions()
        }
    }

    /// Tab — на невидимый хаб, roving — центральная клетка (позиция 0), не
    /// хаб: Enter выбирает центр.
    #[test]
    fn hexfield_tab_roving_starts_at_center_and_enter_activates_it() {
        let s = Scene::new(Rig::new([600.0, 600.0]));
        s.tab_to_hub();
        assert_eq!(s.walk(&[]), [0], "Enter — центральная клетка");
        assert!(*s.focused.borrow());
    }

    /// Стрелки в сторону: → восток, ← запад, ↑ северо-восток, ↓ юго-восток;
    /// Home — центр.
    #[test]
    fn hexfield_arrows_go_sideways_and_home_returns_to_center() {
        let s = Scene::new(Rig::new([600.0, 600.0]));
        s.tab_to_hub();
        use Key::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, Home as H};
        assert_eq!(s.walk(&[R]), [2], "восток (1, 0)");
        assert_eq!(s.walk(&[H, L]), [5], "запад (−1, 0)");
        assert_eq!(s.walk(&[H, U]), [1], "северо-восток (1, −1)");
        assert_eq!(s.walk(&[H, D]), [3], "юго-восток (0, 1)");
        assert_eq!(s.walk(&[R, R, U, H]), [0], "Home — центр");
    }

    /// Столбец ↑/↓: повторная ↑ возвращается в столбец центра (зигзаг); →
    /// столбец сбрасывает (новый — от текущей клетки); потеря фокуса — тоже.
    #[test]
    fn hexfield_column_zigzag_and_reset() {
        let s = Scene::new(Rig::new([600.0, 600.0]));
        s.tab_to_hub();
        use Key::{ArrowRight as R, ArrowUp as U, Home as H};
        assert_eq!(s.walk(&[U, U]), [7], "зигзаг: (1, −2) прямо над центром");
        // → сбросил столбец: от (2, −1) ничья вверх — правее, (3, −2).
        assert_eq!(s.walk(&[H, U, R, U]), [21]);
        // ←/→ сбрасывают столбец, даже вернув roving туда, где он был после
        // ↑: от (1, −1) столбец — её x, ничья — правее, (2, −2).
        use Key::ArrowLeft as L;
        assert_eq!(s.walk(&[H, U, R, L, U]), [8]);
        // Уход фокуса (Tab и обратно) забывает столбец: от (1, −1) ничья —
        // правее, (2, −2), а не столбец центра (1, −2).
        s.key(H);
        s.key(U);
        s.key(Key::Tab);
        s.frame(vec![]);
        assert!(!*s.focused.borrow());
        s.key(Key::Tab);
        s.frame(vec![]);
        assert!(*s.focused.borrow());
        assert_eq!(s.walk(&[U]), [8]);
    }

    /// Столбец хранится без сдвига поля: сдвиг между нажатиями его не сбивает.
    #[test]
    fn hexfield_column_survives_pan_change() {
        let s = Scene::new(Rig::new([600.0, 600.0]));
        s.state.borrow_mut().pan = Vec2::new(30.0, 0.0);
        s.tab_to_hub();
        // Столбец запомнен при сдвиге 30: центр на 330, без сдвига — 300.
        s.key(Key::ArrowUp);
        // Поле уехало влево (√3·34 = 58,9 — ширина клетки при 480): столбец
        // без перевода (330 или 300) указал бы на (2, −2), а не (1, −2).
        s.state.borrow_mut().pan = Vec2::new(-58.9, 0.0);
        s.frame(vec![]);
        assert_eq!(s.walk(&[Key::ArrowUp]), [7]);
        // Без сдвига между нажатиями — то же.
        assert_eq!(s.walk(&[Key::Home, Key::ArrowUp, Key::ArrowUp]), [7]);
    }

    /// Свободный слот (36 узлов, `slots(true)`: свободна позиция 36 — клетка
    /// (1, −3) верхнего ряда) достижим стрелками; Enter — `SlotRequested`.
    #[test]
    fn hexfield_free_slot_reachable_by_arrows() {
        let s = Scene::with(Rig::new([600.0, 600.0]), 36, true);
        s.tab_to_hub();
        use Key::{ArrowLeft as L, ArrowUp as U};
        // ↑ (1, −1), ↑ (1, −2) по столбцу, ↑ (2, −3) — ничья правее, ← (1, −3).
        for k in [U, U, U, L] {
            s.key(k);
        }
        s.events.borrow_mut().clear();
        s.key(Key::Enter);
        assert_eq!(
            std::mem::take(&mut *s.events.borrow_mut()),
            [RadialEvent::SlotRequested(36)]
        );
    }

    /// Клик мышью по центральной клетке — действие клетки (хаб невидим).
    #[test]
    fn hexfield_click_on_center_cell_is_cell_action() {
        let s = Scene::new(Rig::new([600.0, 600.0]));
        s.frame(vec![]);
        s.frame(ev::click(C, Modifiers::NONE));
        s.frame(vec![]);
        assert_eq!(s.actions(), [0]);
    }

    /// Смена roving не стрелкой (AccessKit `Focus`) сбрасывает столбец: от
    /// (2, −1) ↑ — ничья правее, (3, −2), а не столбец центра (2, −2).
    #[test]
    fn hexfield_accesskit_focus_resets_column() {
        let s = Scene::new(Rig::new([600.0, 600.0]).with_accesskit());
        s.tab_to_hub();
        s.key(Key::ArrowUp);
        let out = s.frame(vec![]);
        let update = out.accesskit_update().expect("AccessKit включён");
        let (id, _) = update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Сота 9"))
            .expect("узел (2, −1)");
        s.frame(vec![egui::Event::AccessKitActionRequest(
            accesskit::ActionRequest {
                action: accesskit::Action::Focus,
                target_tree: accesskit::TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        )]);
        s.frame(vec![]);
        assert_eq!(s.walk(&[Key::ArrowUp]), [21]);
    }

    /// AccessKit: невидимый хаб — `Group` «Поле сот» с подсказкой клавиш и
    /// `active_descendant` на центральной клетке.
    #[test]
    fn hexfield_hidden_hub_accesskit() {
        let s = Scene::new(Rig::new([600.0, 600.0]).with_accesskit());
        s.tab_to_hub();
        let out = s.frame(vec![]);
        let update = out.accesskit_update().expect("AccessKit включён");
        let nodes: Vec<(accesskit::NodeId, &accesskit::Node)> =
            update.nodes.iter().map(|(id, n)| (*id, n)).collect();
        let (_, hub) = nodes
            .iter()
            .find(|(_, n)| n.label() == Some(TEXT_FIELD))
            .expect("узел невидимого хаба");
        assert_eq!(hub.role(), Role::Group);
        assert_eq!(hub.description(), Some(TEXT_FIELD_KEYS));
        let active = hub.active_descendant().expect("active_descendant");
        let (_, cell) = nodes
            .iter()
            .find(|(id, _)| *id == active)
            .expect("узел roving-цели");
        assert_eq!(cell.label(), Some("Сота 0"));
    }
}

/// Клавиатура колеса через настоящий кадр панели (`place::inline::show_in`)
/// с внутренним видом `ViewKind::Wheel` (публичный билдер — Task 16; тогда же
/// включаются публичные тесты `tests/keys_a11y.rs`).
#[cfg(test)]
mod wheel_tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use egui::accesskit::{self, Role};
    use egui::{Button, Key, Modifiers, Pos2, Rect, Ui, Vec2, Visuals};
    use egui_test_rig::{ModifierSync, Rig, ev};

    use crate::arrange::ChildrenStyle;
    use crate::model::{Child, Node, Radial};
    use crate::place::Size;
    use crate::view::{Core, View, ViewKind, ViewOpts};
    use crate::{RadialEvent, RadialState, RadialStyle};

    const C: Pos2 = Pos2::new(300.0, 300.0);

    struct WheelView<'a> {
        core: Core<'a>,
        children: ChildrenStyle,
    }

    impl<'a> View<'a> for WheelView<'a> {
        fn core(&self) -> &Core<'a> {
            &self.core
        }

        fn opts(&self) -> ViewOpts {
            ViewOpts {
                kind: ViewKind::Wheel,
                slots: false,
                pan: false,
                lens: false,
                parallax: false,
                corner: crate::fan::Corner::Auto,
                children: self.children,
                plate: true,
                wheel: crate::arrange::wheel::WheelGeom::default(),
            }
        }
    }

    /// Шесть действий `0..5` (`n1` — контейнер «Набор» с `kids` детьми,
    /// действия детей `100 + j`).
    fn model(kids: usize) -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..6u32 {
            if i == 1 {
                let mut n = Node::container("Набор").id(("w", i));
                for j in 0..kids as u32 {
                    n = n.child(Child::new(format!("Дитя {j}"), 100 + j).id(("wk", j)));
                }
                r.push(n);
            } else {
                r.push(Node::new(format!("Сектор {i}"), i).id(("w", i)));
            }
        }
        r
    }

    struct Scene {
        rig: Rig,
        state: RefCell<RadialState>,
        kids: usize,
        children: ChildrenStyle,
        events: RefCell<Vec<RadialEvent<u32>>>,
        focused: RefCell<bool>,
    }

    impl Scene {
        fn new(rig: Rig, kids: usize, children: ChildrenStyle) -> Self {
            Self {
                kids,
                children,
                rig: rig.sync_modifiers(ModifierSync::FromKeys).warmed_up(),
                state: RefCell::default(),
                events: RefCell::default(),
                focused: RefCell::new(false),
            }
        }

        fn draw(&self, ui: &mut Ui) {
            ui.put(
                Rect::from_center_size(Pos2::new(25.0, 300.0), Vec2::splat(30.0)),
                Button::new("До"),
            );
            let mut core = Core::new("wheelkeys", 8);
            core.style = Some(RadialStyle::from_visuals(&Visuals::dark()));
            core.size = Size::Fixed(600.0);
            let v = WheelView {
                core,
                children: self.children,
            };
            let square = Rect::from_center_size(C, Vec2::splat(600.0));
            let out = crate::place::inline::show_in(
                &v,
                ui,
                square,
                &model(self.kids),
                &mut self.state.borrow_mut(),
            );
            self.events.borrow_mut().extend(out.events);
            *self.focused.borrow_mut() = out.focused;
        }

        fn frame(&self, events: Vec<egui::Event>) -> egui_test_rig::FrameOutput {
            self.rig.frame(events, |ui| self.draw(ui))
        }

        /// Нажать клавишу и дать кадр на последствия (горячий сектор уходит в
        /// кадр ниже).
        fn key(&self, k: Key) {
            self.frame(ev::key(k, Modifiers::NONE));
            self.frame(vec![]);
        }

        fn tab_to_hub(&self) {
            self.frame(vec![]);
            self.frame(ev::key(Key::Tab, Modifiers::NONE));
            self.frame(vec![]);
            self.frame(ev::key(Key::Tab, Modifiers::NONE));
            self.frame(vec![]);
            assert!(*self.focused.borrow(), "хаб получил фокус по Tab");
            self.events.borrow_mut().clear();
        }

        fn actions(&self) -> Vec<u32> {
            std::mem::take(&mut *self.events.borrow_mut())
                .into_iter()
                .filter_map(|e| match e {
                    RadialEvent::Action(a) => Some(a),
                    _ => None,
                })
                .collect()
        }

        /// Клавиши, затем Enter: действие roving-цели.
        fn walk(&self, keys: &[Key]) -> Vec<u32> {
            for &k in keys {
                self.key(k);
            }
            self.key(Key::Enter);
            self.actions()
        }
    }

    /// W5: цифры, стрелки по кругу, ↑ в детей, ↑ дальше, ↓ назад, ↓ из детей,
    /// Enter — событие ребёнка, Esc — из детей, затем фокус миру.
    #[test]
    fn wheel_keys_digits_arrows_into_kids() {
        use Key::{
            ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, Escape as Esc,
            Home as H, Num3, Num9,
        };
        let s = Scene::new(Rig::new([600.0, 600.0]), 3, ChildrenStyle::Tiles);
        s.tab_to_hub();
        // `3` — действие узла 2; места 9 нет — ничего.
        s.key(Num3);
        assert_eq!(s.actions(), [2]);
        s.key(Num9);
        assert!(s.actions().is_empty());
        // ←/→ по кругу, включая переход через край.
        assert_eq!(s.walk(&[R]), [3]);
        assert_eq!(s.walk(&[H, L]), [5], "← от первого — к последнему");
        assert_eq!(s.walk(&[R]), [0], "→ от последнего — к первому");
        // ↑ с контейнера (он горячий вслед за roving) — в детей.
        s.key(R);
        s.key(U);
        assert_eq!(s.walk(&[]), [100], "Enter — действие первого ребёнка");
        assert_eq!(s.walk(&[U]), [101]);
        assert_eq!(s.walk(&[U]), [102]);
        assert_eq!(s.walk(&[U]), [102], "с последнего ↑ — остаёмся");
        assert_eq!(s.walk(&[D]), [101]);
        assert_eq!(s.walk(&[D]), [100]);
        // ↓ с первого — к сектору: Enter на секторе-контейнере действия не
        // даёт (и уводит к первому ребёнку).
        s.key(D);
        s.key(Key::Enter);
        assert!(s.actions().is_empty(), "после ↓ roving — сектор");
        assert_eq!(
            s.walk(&[]),
            [100],
            "Enter на секторе увёл к первому ребёнку"
        );
        // Esc из детей — к сектору (↑ снова входит в первого ребёнка, а не
        // идёт ко второму), затем Esc отдаёт фокус миру.
        s.key(Esc);
        assert!(*s.focused.borrow(), "первый Esc — только из детей");
        s.key(U);
        assert_eq!(s.walk(&[]), [100]);
        s.key(Esc);
        s.key(Esc);
        s.frame(vec![]);
        assert!(!*s.focused.borrow(), "второй Esc отдаёт фокус миру");
    }

    /// Дети 10: 6 и «ещё…»; Enter на «ещё…» — следующая страница детей.
    #[test]
    fn wheel_more_tile_pages_kids() {
        use Key::{ArrowRight as R, ArrowUp as U, Home as H};
        let s = Scene::new(Rig::new([600.0, 600.0]), 10, ChildrenStyle::Tiles);
        s.tab_to_hub();
        s.key(H);
        s.key(R);
        // В детей: ↑ с сектора — в первого ребёнка, ещё шесть — до «ещё…».
        s.key(U);
        for _ in 0..6 {
            s.key(U);
        }
        s.key(Key::Enter);
        assert_eq!(s.actions(), Vec::<u32>::new(), "«ещё…» — не действие");
        // Вторая страница: первый ребёнок — седьмой.
        s.key(H);
        s.key(Key::Enter);
        assert_eq!(s.actions(), [106]);
    }

    /// Наведение на сектор с детьми раскрывает его (горячий сектор, без
    /// `RadialState::open` и без `Opened`).
    #[test]
    fn wheel_hover_opens_kids_in_frame() {
        let s = Scene::new(
            Rig::new([600.0, 600.0]).with_accesskit(),
            3,
            ChildrenStyle::Tiles,
        );
        let has = |out: &egui_test_rig::FrameOutput, l: &str| {
            out.accesskit_update()
                .is_some_and(|u| u.nodes.iter().any(|(_, n)| n.label() == Some(l)))
        };
        let at = |k: f32| C + Vec2::angled((-90.0 + 45.0 * k).to_radians()) * 95.0;
        s.frame(vec![]);
        let first = s.frame(vec![egui::Event::PointerMoved(at(1.0))]);
        let out = s.frame(vec![]);
        // AccessKit шлёт только изменённые узлы: дети появились в кадре
        // наведения или следующем.
        assert!(
            has(&first, "Дитя 0") || has(&out, "Дитя 0"),
            "дети сектора под указателем"
        );
        assert_eq!(s.state.borrow().open, None);
        assert!(
            s.events
                .borrow()
                .iter()
                .all(|e| !matches!(e, RadialEvent::Opened(_)))
        );
    }

    /// AccessKit: дети — кнопки, родитель — сектор; «ещё…» — кнопка.
    #[test]
    fn tiles_and_callouts_a11y() {
        for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
            let s = Scene::new(Rig::new([600.0, 600.0]).with_accesskit(), 10, children);
            s.tab_to_hub();
            s.key(Key::Home);
            s.key(Key::ArrowRight);
            let out = s.frame(vec![]);
            let update = out.accesskit_update().expect("AccessKit включён");
            let nodes: HashMap<accesskit::NodeId, &accesskit::Node> =
                update.nodes.iter().map(|(id, n)| (*id, n)).collect();
            let by_label = |l: &str| {
                nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(l))
                    .map(|(id, n)| (*id, *n))
                    .unwrap_or_else(|| panic!("{children:?}: нет узла «{l}»"))
            };
            let (sector, _) = by_label("Набор");
            for l in ["Дитя 0", "Дитя 5"] {
                let (id, n) = by_label(l);
                assert_eq!(n.role(), Role::Button, "{l}");
                let parent_of = |c: accesskit::NodeId| {
                    nodes
                        .iter()
                        .find(|(_, p)| p.children().contains(&c))
                        .map(|(pid, p)| (*pid, p.role()))
                };
                // Дети — вложенная группа под сектором.
                let (group, role) = parent_of(id).expect("родитель ребёнка");
                assert_eq!(role, Role::Group, "{children:?}: {l}");
                assert_eq!(
                    parent_of(group).map(|(p, _)| p),
                    Some(sector),
                    "{children:?}: родитель группы {l} — сектор"
                );
            }
            let (_, more) = by_label("Ещё (стр. 1 из 2)");
            assert_eq!(more.role(), Role::Button);
        }
    }
}
