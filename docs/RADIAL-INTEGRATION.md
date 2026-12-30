# Подключение egui-radial: сценарии U1–U8 и Vailcore

Инструкция для команд-потребителей (в первую очередь Vailcore). Здесь описано,
**что** вызывать в каждом сценарии; нормативные решения — в спеке
[`docs/superpowers/specs/2026-11-01-egui-radial-design.md`](superpowers/specs/2026-11-01-egui-radial-design.md),
полный справочник по API (на английском) — в
[`egui-radial/README.md`](../egui-radial/README.md), результаты спайка по egui
0.37 — в [`RADIAL-SPIKE.md`](RADIAL-SPIKE.md). Рабочий пример всех
размещений — демо `cargo run --release -p egui-radial --example radial-demo`.

Состояние: этапы 1–4 — виды `Orbit`, `HexOrbit`, `HexField`, `Fan` и `Wheel` с
четырьмя размещениями (`show`, `show_in`, `show_hud`, `show_popup`). Веер и колесо
построены, прошли ревью, приёмку в реальном окне и сверку с макетом v7;
трейт `Arrangement` опубликован (`egui_radial::arrange`). Сценарии ниже написаны
на `Orbit`, но от вида не зависят: у остальных видов те же билдеры ядра и те же
размещения, вид меняется сменой типа билдера (см. раздел 5а — чем соты
отличаются, 5б — веер, 5г — колесо).

Репозиторий Vailcore этим документом не меняется; интеграция идёт через
OpenSpec-процесс Vailcore (поставка снимка крейта — как в
[`NAV-VAILCORE-INTEGRATION.md`](NAV-VAILCORE-INTEGRATION.md), раздел 1; в
`exclude` workspace добавляется каталог `egui-radial`).

## 1. Отношение к egui-nav

`egui-radial` **не зависит** от `egui-nav` и `egui-nav` не знает о нём (ни
зависимости, ни фичи-моста). Это два разных инструмента: `egui-nav` — полосы
навигации (`Sidebar`, `Rail`, `Switcher`), `egui-radial` — круговые панели.
Используйте оба рядом: например, `Sidebar` как главная навигация окна, а
`Orbit::show` — навигация внутри вкладки, `Orbit::show_popup` — палитра по
сочетанию, `Orbit::show_hud` — панель над игровым миром. Общего состояния и
общих `Id` у них нет; оба берут `Id` от `ui.scope_id()` или от переданного
вами `Id`, поэтому достаточно разных солей. Темы: `radial_theme` и `nav_theme`
лежат в `egui-theme-kit` (фичи `radial`, `nav`), строятся из одной
`ThemePalette`.

## 2. Общие правила

1. **Модель — каждый кадр, состояние — у вас.** `Radial<A>` собирается из ваших
   данных на каждом кадре (дёшево, см. раздел 5); `RadialState` вы храните
   сами, по одному на экземпляр.
2. **`.id(..)` у каждого узла**, если подписи живые («Загрузки (3)»), есть
   локализация или состояние сериализуется. Без `.id` идентичность — хеш пути
   подписей, и любая смена подписи сбрасывает выбор, раскрытие и анимацию.
   Явные id внутри панели не должны повторяться (в debug — паника). Ключ должен
   быть устойчивым между запусками: строка, целое, кортеж из них, перечисление
   с `derive(Hash)`; указатели и адреса не годятся.
3. **Событие — запрос.** `Toggled { id, on }` и `Stepped { id, value }` просят
   новое значение, применяете его вы и на следующем кадре передаёте в модель.
   `Closed` просит закрыть popup — вы передаёте `open = false`.
   `RadialEvent` — `#[non_exhaustive]`, всегда оставляйте ветку `_ => {}`.
4. **Для HUD и popup никогда не выделяйте место и не заводите `Area`** под
   панель: виджет на весь прямоугольник блокирует мир под панелью (так
   устроен хит-тест egui). Используйте `show_hud`/`show_popup`: они ничего не
   выделяют, пустое место прозрачно.
5. **Порядок слоёв — явный.** Два HUD идут в порядке первого показа;
   `out.bring_to_front(ctx)` поднимает панель (например, по клику). Popup сам
   встаёт наверх своего `Order`.
6. **Вызывайте `show_*` каждый кадр**, пока панель показана. Для popup — и
   пока идёт анимация закрытия. Скрытая вкладка просто не вызывает `show_hud`:
   её `RadialState` остаётся у приложения, память экземпляра — пока вкладка
   скрыта меньше `Orbit::memory_ttl` (1024 прохода и 30 с); дольше — память
   убирается, возврат — как первый показ (выбор, раскрытие, положение — из
   `RadialState`). Вкладки, по очереди показываемые в одном месте, — один `Id`
   места и `session(ключ вкладки)` (§4.1); исчезнувшее место —
   `Orbit::forget(ctx, hud_id)`.
7. **Всё необязательное выключено**: `shortcuts`, `movable`, `wheel_step`,
   `pinning`, `hold_to_confirm`, `backdrop`, `dock_request_key`. Включайте
   по месту.
8. **Простой = 0 кадров.** Ничего не опрашивайте и не заводите таймеры ради
   панели: она сама просит кадры только на анимацию и удержание.

## 3. Сценарии

### U1. Управление внутри вкладки

`show` в `Ui` вкладки, `Size::Fit`, `Selection::Persistent`. Состояние хранит
вкладка (по `RadialState` на вкладку; соль включает идентификатор вкладки, если
экземпляры живут в одном `Ui`). Сочетания выключены. Класс размера
(`out.class`) подскажет, когда рядом поставить текстовый список вместо круга.

```rust
use egui_radial::{Node, Orbit, Radial, RadialEvent, RadialState, Selection, Size};

#[derive(Clone)]
enum Mode { Overview, Map }

# fn f(ui: &mut egui::Ui, tab: u64, state: &mut RadialState) {
let radial = Radial::new()
    .node(Node::new("Overview", Mode::Overview).id("overview"))
    .node(Node::new("Map", Mode::Map).id("map"));
let out = Orbit::new(("tab_nav", tab))
    .size(Size::Fit { min: 160.0, max: 480.0 })
    .selection(Selection::Persistent)
    .show(ui, &radial, state);
for e in out.events {
    if let RadialEvent::Action(mode) = e {
        match mode {
            Mode::Overview => {}
            Mode::Map => {}
        }
    }
}
# }
```

### U2. Полная замена главной навигации

`show` в боковой панели или колонке. Состояние сериализуйте (`serde`):
`selected`, `open`, `page`, `collapsed` переживут перезапуск, поэтому `.id(..)`
у всех узлов обязателен. Включите `.shortcuts(true)` и задайте
`Node::shortcut(..)` явно; страницы появляются сами, когда узлов больше
`capacity` (по умолчанию 8, на странице `capacity − 1` узел и циклический
«Ещё»); поле фильтра ведёте вы и передаёте `.filter(&query)`.

```rust
use egui::{Key, KeyboardShortcut, Modifiers};
use egui_radial::{Node, Orbit, Radial, RadialState};

# fn f(ui: &mut egui::Ui, query: &str, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(
    Node::new("Profiler", 1)
        .id("profiler")
        .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::P)),
);
let out = Orbit::new("main_nav")
    .capacity(8)
    .shortcuts(true)
    .filter(query)
    .show(ui, &radial, state);
// out.first_match — первое совпадение фильтра (для Enter в поле)
# let _ = out;
# }
```

### U3. Палитра у курсора или по сочетанию

`show_popup(ctx, anchor, open, ..)`, `Selection::Momentary`. Вызывается каждый
кадр; `anchor` держите постоянным на время открытия (позиция указателя в момент
открытия). Закрывается по Esc, по нажатию вне панели, по выбору действия;
фокус при открытии берётся, при закрытии возвращается прежнему виджету.
`RadialEvent::Closed` — просьба: ответьте `open = false`.

```rust
use egui_radial::{Node, Orbit, Radial, RadialEvent, RadialState, Selection};

# struct Palette { open: bool, at: egui::Pos2, state: RadialState }
# fn f(ctx: &egui::Context, p: &mut Palette) {
if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Space)) {
    p.open = !p.open;
    p.at = ctx.pointer_latest_pos().unwrap_or(ctx.content_rect().center());
}
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Character", 1).id("char"));
let out = Orbit::new("palette")
    .selection(Selection::Momentary)
    .show_popup(ctx, p.at, p.open, &radial, &mut p.state);
for e in &out.events {
    if matches!(e, RadialEvent::Closed) {
        p.open = false;
    }
}
# }
```

### U4. Палитра инструментов редактора

`show_hud` или `show_popup` в углу, `Selection::None`: панель ничего не помнит о
выборе, «отмеченность» задаёте вы через `Node::checked(bool)` от состояния
приложения. Активный инструмент — это ваше состояние, события `Action` лишь
меняют его.

```rust
use egui_radial::{Node, Orbit, Radial, RadialState, Selection};

#[derive(Clone, Copy, PartialEq)]
enum Tool { Pan, Select }

# fn f(ctx: &egui::Context, tool: &mut Tool, state: &mut RadialState) {
let radial = Radial::new()
    .node(Node::new("Pan", Tool::Pan).id("pan").checked(*tool == Tool::Pan))
    .node(Node::new("Select", Tool::Select).id("sel").checked(*tool == Tool::Select));
let out = Orbit::new("tools")
    .selection(Selection::None)
    .show_hud(ctx, egui::Id::new("tools_hud"), &radial, state);
for e in out.events {
    if let egui_radial::RadialEvent::Action(t) = e {
        *tool = t;
    }
}
# }
```

### U5. Вспомогательная панель окна

`show_hud` в углу или на краю, `Host::Screen` (по умолчанию), `Momentary` или
`Persistent`. Свёрнутый хаб показывает живой статус: `Hub::new().glyph(..)
.badge(..).progress(..)` обновляйте из данных — бейдж и кольцо анимируются
только при смене значений. Начальное положение — `Orbit::placement(Placement::
Pinned { anchor, margin })` или `align`/`anchor`; перенос — `movable(true)`.

```rust
use egui_radial::{Anchor, Badge, Glyph, Hub, Node, Orbit, Placement, Radial, RadialState};

# fn f(ctx: &egui::Context, unread: u32, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Inbox", 1).id("inbox"));
let hub = Hub::new().glyph(Glyph::new("i")).badge(Badge::count(unread));
let out = Orbit::new("quick")
    .hub(hub)
    .movable(true)
    .placement(Placement::Pinned { anchor: Anchor::BottomRight, margin: 12.0 })
    .show_hud(ctx, egui::Id::new("quick_hud"), &radial, state);
# let _ = out;
# }
```

### U6. Выбор значения

`show_popup` (или `show` в форме), до 8 узлов, без вложенности,
`Labels::Always`, `Selection::Momentary`. Текущее значение показывайте через
`Node::checked` или отдельным `Node::toggle`.

### U7. Мини-навигация в док-панели

`show` в `Ui` панели, `Size::Fit`: панель меняет размер, класс переключается
сам (`Full`/`Compact`/`Tiny`/`Hub`, гистерезис ±8 pt). В классе `Hub` рисуется
только хаб, нажатие даёт `RadialEvent::HubClicked` — что показать (например
`show_popup` у хаба), решаете вы. Выбор и страница сохраняются при смене класса.

```rust
use egui_radial::{Class, Node, Orbit, Radial, RadialEvent, RadialState, Size};

# fn f(ui: &mut egui::Ui, popup_open: &mut bool, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Act", 1).id("act"));
let out = Orbit::new("dock_actions")
    .size(Size::Fit { min: 160.0, max: 480.0 })
    .show(ui, &radial, state);
if out.class == Class::Hub && out.events.iter().any(|e| matches!(e, RadialEvent::HubClicked)) {
    *popup_open = true;
}
# }
```

В классе `Tiny` дети раскрытого узла идут списком у узла в своём слое
(`Order::Tooltip`, Task 21): список не обрезается узкой док-панелью, остаётся в
окне (у HUD — в рамке `Host`), прокручивается колесом и клавиатурой, закрывается
нажатием вне, Esc панели в фокусе, сменой страницы и потерей фокуса. Ничего
настраивать не нужно. Без фокуса панели (список открыт мышью; HUD с `Focus::Off`)
Esc остаётся миру — открытый список права на Esc не даёт. Нужен меню-подобный Esc
и без фокуса — сделайте его сами после вызова панели:
`if esc && out.class == Class::Tiny { state.set_open(None) }`.

### U8. Игровой HUD над живым миром

Подробно — в разделе 4. Коротко: `show_hud`, `Selection::None`, `Focus::Off`
(по умолчанию), `Host::Rect(радар)`, `movable` + `Pinning::snap()`,
`hold_to_confirm` у опасных действий, `Hub` со статусом, по экземпляру на
сессию, пустое место прозрачно, `out.pointer_over` — сигнал миру.

## 4. Vailcore: док-пространство и HUD над радаром

Цель: 1–2 независимые панели поверх радара внутри док-пространства. Первая —
автобой со своими кнопками и настройками; вторая — иного назначения. Мир (радар)
рисует и обрабатывает ввод сам.

### 4.1 Место, сессия и данные: `Id` роли + `session` + `RadialState`

В одном `Id` легко смешать три разные вещи; их нужно разделить.

1. **Место на экране** — слой egui. У `show_hud` и `show_popup` слой —
   `LayerId::new(order, Id экземпляра)`, а egui 0.37 слоёв не освобождает:
   каждый новый `Id` остаётся в памяти окна навсегда и удорожает каждый
   следующий проход (без окна, release: кадр с одним HUD — 95 мкс после 0 других
   `Id`, 134 мкс после 1 000, 1,5–1,7 мс после 10 000; `RADIAL-PERF.md` §15).
   Поэтому `Id` — по **роли в видимом месте**: «HUD автобоя над радаром»,
   «колесо панели редактора». Одно место на роль; две панели, видимые
   одновременно, — два места (ключ — панель-слот дока, а не вкладка).
2. **Данные сессии** — `RadialState` (выбор, раскрытие, страница,
   свёрнутость, положение и закрепление HUD, сдвиг и слоты поля) и флаг `open`
   у popup. Ими владеет приложение: поле структуры сессии/вкладки.
3. **Временное состояние места** — наведение, фокус, незавершённые нажатие,
   тяга, удержание и жест колеса, горячий сектор, открытый или закрывающийся
   popup, анимации, захват переноса HUD. Оно принадлежит тому, что место
   показывало последним, и при смене сессии **не должно** переходить.

Третье делает билдер `session(ключ)` (есть у всех видов; ключ — любое
`Hash + Debug`: `u64` сессии, `Id`, кортеж «документ + панель»):

```rust
use egui_radial::{Node, Orbit, Radial, RadialState};

struct Session { id: u64, autobattle: RadialState }

# fn f(ctx: &egui::Context, s: &mut Session) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Старт", 1).id("b.start"));
// Место — постоянный `Id` роли; сессия — ключ; данные — её `RadialState`.
let _ = Orbit::new("autobattle")
    .session(s.id)
    .show_hud(ctx, egui::Id::unique("autobattle"), &radial, &mut s.autobattle);
# }
```

- Ключ того же места сменился между показами — временное состояние
  сбрасывается **до** кадра движка и **молча**: ни `Closed`, ни
  `HoldCancelled`, ни действия. Новая сессия рисуется сразу в покое: раскрытые
  в её `RadialState` чипы не вылетают заново; её открытый popup (`open ==
  true`) стоит открытым без анимации открытия и без захвата фокуса; закрытый
  не рисуется вовсе, даже если popup прошлой сессии был открыт или ещё
  закрывался. Кадр смены кадров сам не просит.
- `Id` виджетов панели зависят от ключа (`RadialOutput::widgets`): фокус
  клавиатуры, захват нажатия и тяга egui остаются у виджетов прошлой сессии и
  уходят вместе с ними (фокус у хаба прошлой сессии отдаётся в кадре смены).
  Нажатие, начатое в сессии A и отпущенное в B, — не клик в B; удержание и жест
  A в B не завершаются. Без ключа память и `Id` виджетов те же: удержание A
  дорабатывало в B до `Action`, тяга A двигала HUD B, закрытие колеса A
  доигрывалось в B; прежний совет (`Orbit::forget` при смене) память убирал,
  но `Id` виджетов оставлял — фокус колеса A доставался колесу B (тесты
  `tests/hud_popup.rs`, раздел «Вкладки»).
- Первый показ, показы без `session` и с тем же ключом — как раньше. Цена —
  одно чтение записи экземпляра за показ, без выделений.
- Сессия закрыта насовсем — делать ничего не нужно: место общее, её
  `RadialState` уходит вместе с ней. `Orbit::forget(ctx, id)` (одна функция на
  все виды) — для исчезнувшего **места** (удалённая панель, закрытое
  док-окно): убирает сразу всё, что крейт держит по экземпляру. Слой egui он
  не освобождает (API нет), поэтому от роста слоёв спасает постоянный `Id`, а
  не `forget`.
- Несколько мест одновременно (док): ключ места — **панель-слот**, а сессия —
  вкладка, показанная в ней. У `egui-docking` слот — группа (`PanelCtx::group`),
  сессия — `PanelCtx::panel`; группы появляются и исчезают (разделение,
  плавающие окна, `from_layout` даёт новые `GroupId`), поэтому номер слота —
  из переиспользуемого пула («свободный номер при исчезновении группы»), а не
  сам `GroupId` в `Id` (пример — README, «Tabs and documents»). У одной ленты
  `egui-tabs` место одно: постоянный `Id` и `session(активная вкладка)`.
- Соль `Orbit::new(..)` в `show_hud` в `Id` не участвует (там важен `hud_id`),
  но два экземпляра на одном `Id` в одном проходе — паника в debug.
- Вкладка скрыта: просто не вызывайте `show_hud`. Скрытая посреди жеста колеса
  панель жест отменяет (отпускание, которого она не видела, ничего не выбирает).
- Сводка — `egui_radial::stats(ctx)`: записи экземпляров, HUD, popup, реестр
  окна и **все** слои egui окна. Для отладочной строки и проверок «слоёв не
  прибавляется»; цена — проход по `ctx.data`.
- Если `Id` всё же растут (новый на сессию), отладочная сборка один раз на
  окно пишет `log::warn!`, когда слоёв egui в окне больше 256; текст
  предупреждения ведёт к `session`. Прогон 3 000 шагов жизни 100–150 вкладок:
  с `Id` ролей и `session` — 3 слоя и 3 записи от первого кадра до последнего;
  со своим `Id` у вкладки — 521 слой и 656 записей (`tests/stress.rs`).

### 4.2 Панель автобоя

`Selection::None`, `Focus::Off`, узлы: «Старт»/«Стоп» (`hold_to_confirm`),
«Режим» (контейнер с детьми-переключателями), «Порог HP» (шаг), «Цель»
(индикатор), «Автолечение» (переключатель). Хаб показывает статус свёрнутой
панели: значок «идёт бой», бейдж-счётчик побед, кольцо — здоровье цели.

```rust
use std::time::Duration;
use egui_radial::{
    Anchor, Badge, Child, Focus, Glyph, Host, Hub, Node, Orbit, Pinning, Radial, RadialEvent,
    RadialId, RadialState, Selection,
};

#[derive(Clone, Copy)]
enum Act { BattleStart, BattleStop }

struct Session {
    id: u64,
    battle_on: bool,
    auto_heal: bool,
    hp_threshold: f32,
    target_hp: f32,
    kills: u32,
    autobattle: RadialState,
}

# fn f(ctx: &egui::Context, s: &mut Session, radar_rect: egui::Rect) {
let hold = Duration::from_millis(700);
let radial = Radial::new()
    .node(Node::new("Start", Act::BattleStart).id("b.start").enabled(!s.battle_on).hold_to_confirm(hold))
    .node(Node::new("Stop", Act::BattleStop).id("b.stop").enabled(s.battle_on).hold_to_confirm(hold))
    .node(
        Node::container("Mode")
            .id("b.mode")
            .child(Child::toggle("Attack", true).id("b.mode.atk"))
            .child(Child::toggle("Defend", false).id("b.mode.def")),
    )
    .node(Node::stepper("HP threshold", s.hp_threshold, 0.0..=100.0, 5.0).id("b.thr").wheel_step(true))
    .node(Node::gauge("Target", s.target_hp).id("b.target"))
    .node(Node::toggle("Auto-heal", s.auto_heal).id("b.heal"));

let hub = Hub::new()
    .glyph(Glyph::new(if s.battle_on { "B" } else { "-" }))
    .progress(s.target_hp)
    .badge(Badge::count(s.kills));

let out = Orbit::new("autobattle")
    .selection(Selection::None)
    .focus(Focus::Off)
    .hub(hub)
    .movable(true)
    .host(Host::Rect(radar_rect))
    .pinning(Pinning::snap())
    // Постоянный `Id` места и ключ сессии (§4.1).
    .session(s.id)
    .show_hud(ctx, egui::Id::unique("autobattle"), &radial, &mut s.autobattle);

for e in out.events {
    match e {
        RadialEvent::Action(Act::BattleStart) => s.battle_on = true,
        RadialEvent::Action(Act::BattleStop) => s.battle_on = false,
        RadialEvent::Toggled { id, on } if id == RadialId::new("b.heal") => s.auto_heal = on,
        RadialEvent::Stepped { id, value } if id == RadialId::new("b.thr") => s.hp_threshold = value,
        RadialEvent::Moved(_) | RadialEvent::Pinned(_) | RadialEvent::Unpinned => {
            // положение уже в s.autobattle.placement — сохраните сессию
        }
        _ => {}
    }
}
# let _ = Anchor::TopLeft;
# }
```

Замечания:

- **`hold_to_confirm`** — для опасных действий. Клик и сочетание не выполняют;
  держите кнопку мыши или Enter/Space на узле. Отмена: отпускание (раньше
  срока — всегда; и в кадре, где срок вышел), потеря фокуса окна, уход
  указателя, Esc, сворачивание панели, смена страницы, пропуск кадра (вкладку
  скрыли посреди удержания — по возвращении действия не будет).
  Через AccessKit `Click` — дважды за 3 с. Время удержания не зависит от
  `animation_speed`.
- **Хаб как статус.** Свёрнутая панель держит только хаб: значок, бейдж и кольцо
  из `Hub` обновляйте из данных каждый кадр. Анимация идёт только при смене
  значения.
- **Статус не в узлах.** Живую часть (бейдж, `progress`, значение шага,
  индикатор) меняйте в модели по данным; ничего не опрашивайте.

### 4.3 Вторая панель

Тот же шаблон с другим префиксом: `Orbit::new("quick")`,
`Id::unique("quick")` (постоянный, §4.1), свой `RadialState`, `Selection::Momentary`,
свои узлы. Порядок: панели рисуются в порядке первого показа; если вторую нужно
поднять по клику — `out.bring_to_front(ctx)` (отрисовка и попадание меняются
согласованно). Две панели не делят ни фокус, ни сочетания (если включены
`shortcuts`, при совпадении выигрывает вызванная раньше в кадре).

### 4.4 Фокус: почему `Focus::Off`

Пока в egui есть сфокусированный виджет, `egui_wants_keyboard_input()` истинен
и мир перестаёт получать WASD; стрелки при этом запускают пространственную
навигацию egui, а Esc снимает фокус раньше, чем его увидит панель. HUD по
умолчанию (`show_hud`) берёт `Focus::Off`: панель не фокусируется, а после
клика по узлу возвращает фокус миру. Клавиатурное управление HUD, если оно
нужно, — через `Focus::Manual` + `Orbit::request_focus(true)` в кадре вашего
сочетания (фокус тогда принадлежит панели осознанно, пока не вернёте его
Esc'ом), либо через `Node::shortcut` + `shortcuts(true)`.

Esc при `Focus::Off` панели не принадлежит никогда: ни с раскрытыми мышью
чипами, ни с открытым списком `Tiny`, ни в кадре, где вы переключили режим на
`Off`, — игра получает свой Esc (меню паузы и т. п.). Закрыть чипы по Esc в
таком HUD — ваше решение: `state.set_open(None)`.

### 4.5 `pointer_over`: хит-тест самого радара

Ваш радар (не-egui или нарисованный поверх egui) должен знать, что клик
достался панели. Надёжный сигнал — `out.pointer_over`: он истинен, когда
указатель над узлом или хабом (в том числе пока тянут с узла), и ложен над
пустым местом квадрата. Вызывайте `show_hud` до обработки ввода радара в этом
кадре:

```rust
# fn f(ctx: &egui::Context, out: &egui_radial::RadialOutput<u8>, response: &egui::Response) {
let world_may_react = !out.pointer_over;
if world_may_react && response.clicked() {
    // выбрать цель на радаре
}
// Для мира, нарисованного не в egui:
let egui_has_pointer = ctx.egui_wants_pointer_input();
# let _ = egui_has_pointer;
# }
```

`ctx.is_pointer_over_egui()` и `egui_wants_pointer_input()` тоже верны над
нарисованным (слой вносится в `Areas::order` с прямоугольником показанной цели
под указателем — по геометрии, а не по наведению egui: верно и пока держат
нажатие на другом узле), но egui решает попадание по прямоугольникам **прошлого
прохода**: после резкого прыжка указателя или смены раскладки они могут отставать
на кадр. Попадание панели — по тому, что показано: во время анимации раскрытия,
вылета страницы и чипов клик по месту, где узел ещё не нарисован, уходит миру.
Для решения «кому клик» полагайтесь на `pointer_over` и на то, что
панель сама поглощает нажатие на нарисованном.

Замер в реальном окне (приёмка T19, Windows, 120 Гц): при прыжке указателя с
пустого места на узел `pointer_over` истинен в первом же кадре, а слой под
указателем (`ctx.layer_id_at`, на нём стоят `is_pointer_over_egui()` и
`egui_wants_pointer_input()`) **до** `show_hud` этого кадра ещё прежний и
становится верным **после** `show_hud` того же кадра; со следующего кадра
верен и до. Уход с узла на пустое место — без отставания. Поэтому мир, который
спрашивает egui, лучше опрашивать после `show_hud` (порядок 4.8).

Это предел, а не ошибка: `is_pointer_over_egui()`, прочитанный **до** вызова
панели, по построению смотрит на слои прошлого прохода, и изнутри крейта его не
исправить. Правило: **мир — после UI.** Сначала все панели (`show_hud`,
`show_popup`, `show_in`), затем ввод мира — по `out.pointer_over` (и при желании
по `egui_wants_pointer_input()`, уже верному после панелей).

**Преобразование слоя** (`ctx.set_transform_layer` для слоя HUD, например зум
карты): попадание, наведение и перенос хаба считаются в координатах слоя — точка
захвата остаётся под указателем при любом масштабе, в том числе если
преобразование меняется посреди тяги. Список детей класса `Tiny` — экранное меню
неизменного кегля рядом с **преобразованным** узлом (в своём слое, рамка — окно).
Недопустимое преобразование (не конечный сдвиг, нулевой, отрицательный или не
конечный масштаб) панель не роняет: ввод указателя отклоняется,
`out.bad_transform == true`. Сдвиг NaN до панели не доходит: `set_transform_layer`
egui 0.37 в отладочной сборке сам паникует на сравнении NaN-вектора — проверяйте
преобразование до вызова.

Правила прозрачности (нормативно, §7.9):

- Пустое место квадрата **прозрачно**: клик, тяга и колесо уходят радару.
- Поглощают: узлы, чипы, хаб, индикаторы, выключенные узлы, карточка хаба,
  подложка (`backdrop(true)`). Нажатие на узле с последующей тягой радар не
  панорамирует.
- Колесо над любым нарисованным панелью поглощается; шаг меняет колесо только
  при `wheel_step(true)`.

### 4.6 Рамка `Host::Rect(radar_rect)` и закрепление

Радар в док-панели имеет свой прямоугольник. Передавайте его **каждый кадр до
`show_hud`**: `Host::Rect(radar_rect)`. Панель обрезается по рамке (не лезет на
соседние вкладки), перенос и прижим ограничены ею, слой по умолчанию `Middle`
(ниже всплывающих окон приложения). Положение хранится относительно рамки в
`RadialState::placement`, поэтому смена размера дока не «теряет» панель.
`Pinning::snap()`: при переносе хаба рисуются призраки на девяти якорях (форма —
по виду: круг хаба `Orbit`, шестигранная карточка `HexOrbit`; у свёрнутой —
ровно занятое хабом, у раскрытой — ещё огибающая мест; контур в 1 физический
пиксель), панель
магнитится в пределах 28 pt, отпускание у якоря даёт
`Pinned(Anchor)`; закреплённая панель следует за краем радара. Дальше 40 pt от
якоря — `Unpinned`. Ограничьте якоря: `Pinning::Snap { anchors: Anchors::Corners,
.. }`. Для перехода «встроить в раскладку» задайте
`dock_request_key(Some(shortcut))`: придёт `DockRequested`, слот выбираете вы и
вызываете `show` вместо `show_hud`.

Пустая или неконечная рамка не паникует: NaN/∞ — окно целиком, пустое
пересечение — рамка нулевого размера (панель не видна и не принимает ввод,
состояние не меняется).

### 4.7 Сохранение `RadialState` по сессиям

С фичей `serde` `RadialState` сериализуется целиком (`selected`, `open`, `page`,
`collapsed`, `placement`, `pan`, `slots`); поля необязательны (`#[serde(default)]`), старые
сохранения читаются. Сохраняйте его вместе с сессией, ключ — ваш идентификатор
сессии. Условия: у узлов `.id(..)` (id хранятся числами `u64`), а при
изменении состава панели `clamp_to` сам отбросит несуществующий выбор.
Положение сохраняйте по событию `Moved`/`Pinned`/`Unpinned` (оно уже записано
в `state.placement`).

```rust
# #[cfg(feature = "serde")]
# fn f(s: &egui_radial::RadialState) -> serde_json::Result<String> {
serde_json::to_string(s)
# }
```

### 4.8 Владение кадром

Порядок внутри кадра приложения:

1. Дайте рамку: посчитайте `radar_rect` (после раскладки дока).
2. Нарисуйте радар (свой `Ui`/слой `Background` или `Middle`) и, **не
   обрабатывая его ввод**, вызовите `show_hud` для обеих панелей.
3. Обработайте события панелей, затем ввод радара с учётом
   `out.pointer_over`.
4. Сохраните состояние, если пришли `Moved`/`Pinned`/`Unpinned`.

`Radial` собирается на кадр, `RadialState` живёт между кадрами, всё остальное
(анимации, наведение, прошлые значения живых бейджей) — в `Memory` egui под
`Id` экземпляра.

### 4.9 Язык панели

Язык выбирает приложение, крейт — нет. Подписи узлов приходят с моделью, всё,
что панель пишет сама («Ещё», «Выберите пункт», «Вкл», имена для диктора), —
в `RadialTexts`. Набор храните рядом с состоянием приложения и давайте ссылкой
каждой панели: `.texts(&self.radial_texts)`. Свой язык собирайте поверх
готового (`..RadialTexts::english()`): новое поле крейта не сломает сборку.
Если с языком меняются и подписи узлов, у узлов должен быть `.id(..)` (§2).
Единицы и формат чисел — `value_text` у шага и индикатора.

## 5. Свое дерево → `Radial` каждый кадр без аллокаций

`Node<'a, A>` заимствует подписи (`Cow<'a, str>`): `&'a str` не копируется.
До двух детей хранятся прямо в узле. Единственное, что растёт, — вектор узлов
верхнего уровня; его держите между кадрами:

```rust
use egui_radial::{Child, Node, Orbit, Radial, RadialBuffer, RadialState};

struct Item { key: u32, title: String, children: Vec<Item> }

struct Nav { items: Vec<Item>, buffer: RadialBuffer<u32>, state: RadialState }

impl Nav {
    fn frame(&mut self, ui: &mut egui::Ui) {
        // Память прошлого кадра: сборка без выделений, пока узлов не больше
        // прошлой вместимости.
        let mut radial = Radial::with_buffer(std::mem::take(&mut self.buffer));
        for item in &self.items {
            let mut node = Node::new(item.title.as_str(), item.key).id(item.key);
            for child in &item.children {
                node = node.child(Child::new(child.title.as_str(), child.key).id(child.key));
            }
            radial.push(node);
        }
        let out = Orbit::new("nav").show(ui, &radial, &mut self.state);
        let _ = out.events;
        // Освобождает заимствования кадра и возвращает память.
        self.buffer = radial.into_buffer();
    }
}
```

Правила: подпись берите ссылкой (`&str`), а не `format!` на кадр; если подпись
составная («Загрузки (3)»), цена — одно выделение на такую подпись, `.id(..)`
всё равно обязателен. Глубже двух уровней дерево не отображается: тип
`Child` не имеет `child`, превращайте глубокие ветки в плоский список детей.
Бюджет: 64 узла строятся и обрабатываются движком без выделений на узел в
установившемся режиме (тест `alloc_model`).

## 5а. Соты: `HexOrbit` и `HexField`

Справочник по API — в разделе «Honeycomb views» `egui-radial/README.md`
(английский). Здесь — когда что брать и как не наступить на ввод.

**Когда `HexOrbit`, когда `HexField`.**

| Нужно | Вид |
|---|---|
| Не больше 12 действий вокруг «главной» кнопки; название и подсказка наведённого видны в карточке посередине; панель сворачивается в одну карточку (статус `Hub`) | `HexOrbit` |
| Много однородных клеток (до 37): палитра инструментов, слоты экипировки, плитки; хаба нет, центр — первый узел; под указателем лупа и параллакс; поле можно двигать | `HexField` |
| Круглые узлы, чипы по кольцу, `Tiny`-список, перенос панели за хаб | `Orbit` (у `HexField` хаба нет, `movable` и `pinning` игнорируются) |

Вид выбирается типом билдера, модель `Radial`, `RadialState`, события и
размещения общие: `HexField::new("tools").show(ui, &radial, state)`,
`HexOrbit::new("tools").show_hud(ctx, hud_id, &radial, state)`.

### Слоты и сохранение `state.slots` / `state.pan`

Позиция клетки — её фиксированный индекс (`HexOrbit` 0..12 от верха по
часовой; `HexField` 0..37: центр, затем кольца 1–3). Без указаний узлы
занимают позиции по порядку; `state.slots[k] = Some(id)` закрепляет узел за
позицией `k` (работает и без `slots(true)`). С `slots(true)` каждая свободная
позиция (меньше `capacity`) — кнопка: нажатие, Enter или AccessKit Click
шлёт `RadialEvent::SlotRequested(k)`. Приложение добавляет узел в свои данные
и пишет `state.slots[k]`; сама панель узел не создаёт.

```rust
use egui_radial::{HexField, Node, Radial, RadialEvent, RadialId, RadialState};

struct Tool { key: u32, title: String }

# fn f(ui: &mut egui::Ui, tools: &mut Vec<Tool>, state: &mut RadialState, next_key: &mut u32) {
let mut wanted = None;
{
    let mut radial: Radial<'_, u32> = Radial::new();
    for t in tools.iter() {
        radial.push(Node::new(t.title.as_str(), t.key).id(t.key));
    }
    let out = HexField::new("toolbox")
        .slots(true)
        .pan(true)
        .show(ui, &radial, state);
    for event in out.events {
        match event {
            RadialEvent::Action(_key) => { /* применить инструмент */ }
            RadialEvent::SlotRequested(k) => wanted = Some(k),
            _ => {}
        }
    }
}
if let Some(k) = wanted {
    // диалог выбора можно показать позже; здесь добавляем сразу
    let key = *next_key;
    *next_key += 1;
    tools.push(Tool { key, title: format!("Новый {key}") });
    if state.slots.len() <= k {
        state.slots.resize(k + 1, None);
    }
    state.slots[k] = Some(RadialId::new(key).value());
}
# }
```

`RadialState` целиком (в том числе `slots` и `pan`) сериализуется с фичей
`serde` вместе с остальным состоянием (раздел 4.7); `slots` хранит `u64` от
`.id(..)`, поэтому у узлов полей `.id(..)` обязателен, а id, которых больше
нет в модели, `clamp_to` превращает в пустые слоты. `pan` — в pt масштаба 480
(на экране `pan · диаметр / 480`), зажат по длине 92.

**Не переписывайте состояние каждый кадр.** Панель зажимает `pan`, `selected`,
`open`, `page`, `slots` и просит кадр, если пришлось исправить. Приложение,
которое каждый кадр пишет туда мусор или копирует значение из источника, не
обновляемого из `state`, получает бесконечный цикл «зажать — перерисовать».
Пишите состояние только при смене ваших данных.

### Тяга поля: `pan(true)` выключает сквозной ввод в квадрате поля

`HexField::pan(true)` (по умолчанию выключено) превращает **весь квадрат
поля** в нарисованный элемент: он поглощает нажатия, тягу и колесо,
`out.pointer_over` над ним истинен. Сквозного ввода миру под пустым местом поля
больше нет — ни клика, ни панорамирования, ни колеса. Поэтому:

- не ставьте поле с `pan(true)` над холстом, которому нужен ввод в той же
  области; для HUD над радаром берите `pan(false)` (клик и колесо проходят
  миру вне сот) либо отводите полю свой прямоугольник
  (`Host::Rect`) вне зоны радара;
- в `show` / `show_in` колесо над квадратом панель гасит удалением событий
  `MouseWheel` — этого достаточно против объемлющей `ScrollArea`; `egui::Scene`,
  внутри которой лежит панель, читает колесо раньше и его не отдаст
  (ограничение);
- тянуть можно с пустого места, соты, циклического узла и слота, не с чипа;
  меньше `InputOptions::max_click_dist` egui — клик; двойной клик по пустому
  месту и Home возвращают поле в 0 за 0,5 с; клик по пустому месту закрывает
  чипы, тяга — нет;
- при `pan(true)` наведение на пустое место двигает картинку поля до ~14 pt
  (лупа и параллакс работают по всей площади), пока идёт тяга параллакс
  удерживается, а лупа гаснет.

Фильтр сдвигает поле к первому совпадению и при `pan(false)`; очистка фильтра
возвращает его к нулю, если пользователь поле не трогал.

### `HexField` в HUD

Соты работают в `show_hud` так же, как `Orbit`: свой слой, рамка `Host`,
`Focus::Off` по умолчанию, `out.pointer_over` для мира. `HexOrbit` переносится тягой
карточки-центра и закрепляется, как орбита. `HexField` хаба не имеет (R9):
`collapsed`, `movable` и `pinning` у него не действуют — место и размер поля задаёт
приложение (рамка `Host::Rect`, слот дока), `pan(true)` двигает соты внутри.

```rust
use egui_radial::{Focus, HexField, Host, Node, Radial, RadialState, Selection};

# fn f(ctx: &egui::Context, radar: egui::Rect, state: &mut RadialState) {
let hud_id = egui::Id::unique("tiles"); // постоянный `Id` места (§4.1)
let radial: Radial<'_, u8> = Radial::new()
    .node(Node::new("Scan", 1).id("scan"))
    .node(Node::toggle("Auto", true).id("auto"));

let out = HexField::new("tiles")
    .selection(Selection::None)
    .focus(Focus::Off) // умолчание show_hud
    .host(Host::Rect(radar)) // каждый кадр, до show_hud
    .lens(true)
    .show_hud(ctx, hud_id, &radial, state);

if out.pointer_over {
    // указатель над сотой: мир на него не реагирует
}
# }
```

Что учесть для HUD: у `HexField` нет хаба, поэтому `movable(true)`,
`pinning(..)` и свёртывание (`collapsed`) игнорируются, а панель переносить за
хаб нельзя — положение задаёт `placement` / `anchor` / `align` в рамке. Свёрнутый
HUD занимает место по хабу раскладки вида. Поле обрезается квадратом панели;
клетка за его краем не рисуется и ввода не ловит. Лупа и параллакс — только
картинка: попадание — по неподвижной форме клетки. `HexOrbit` в HUD — как
`Orbit` (`movable`, `pinning`, `collapsed` работают); призраки закрепления у
него шестигранные — по карточке хаба (у раскрытого ещё огибающая 12 клеток).
Клавиатурный вход `HexField` — невидимый якорь фокуса на центральной клетке
(`Sense::focusable_noninteractive`): мышью он не цель никогда, Tab, Enter/Space
и AccessKit `Focus` работают.

Известные пределы сот: касания не проверялись; слой с преобразованием для
`Tiny`-списка не проверен; наведённая свободная заглушка при `lens(false)`
стоит одно выделение на кадр.

## 5б. Веер: `Fan`

Справочник по API — раздел «Fan view» `egui-radial/README.md` (английский).
Здесь — когда брать веер и как не наступить на ввод и положение.

**Когда `Fan`.** До 7 действий, которые удобно держать в углу области: панель
быстрых действий у края радара, палитра у курсора, угловое меню вкладки.
Название и подсказка наведённого — в карточке у хаба, у ячейки раскрытого узла
дети — скошенные плашки сбоку (`FanChildren::Plates`, умолчание) либо второй
ряд над ячейкой (`FanChildren::Row`); `FanChildren::Auto` выбирает по правилам:
ряд при ≤ 4 детей без тумблеров и шагов, если подписи помещаются, плашки при
> 4 детях, длинных названиях или шаге/тумблере, а при нехватке места — ряд с
сокращениями. Детей больше 6 веер разбивает на страницы («ещё…»).

```rust
use egui_radial::{Corner, Fan, FanChildren, Node, Radial, RadialState};

# fn f(ui: &mut egui::Ui, rect: egui::Rect, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new()
    .node(Node::new("Scan", 1).id("scan"))
    .node(Node::new("Mark", 2).id("mark"));

// Поверх своего содержимого, ничего не выделяя: веер встаёт в угол `rect`.
let out = Fan::new("quick")
    .corner(Corner::BottomRight) // умолчание Auto: по `anchor`, иначе по `align`
    .children(FanChildren::Plates)
    .show_in(ui, rect, &radial, state);
# let _ = out;
# }
```

**Угол и ориентация.** У `show` и `show_in` `Corner::Auto` берёт ближайший к
`anchor` угол области, без якоря — по `align` (`LEFT`/`TOP` — левый/верхний,
иначе правый/нижний; `CENTER_CENTER` — правый нижний). Квадрат веера (304 pt
при масштабе 1, в узких рамках меньше) встаёт в этот угол. В `show_hud` и
`show_popup` панель ставится **по хабу**, а не по квадрату: `anchor`, сохранённое
`RadialState::placement`, `RadialEvent::Moved` и закрепление — всё это положение
хаба в координатах рамки; квадрат веера сдвигается, чтобы целиком войти в
рамку. `Auto` в HUD зависит от положения хаба относительно центра рамки
(левее — веер раскрыт вправо, выше — вниз), смена ориентации с гистерезисом
16 pt.

```rust
use egui_radial::{Fan, Host, Node, Pinning, Radial, RadialEvent, RadialState};

# fn f(ctx: &egui::Context, radar: egui::Rect, state: &mut RadialState) {
let hud_id = egui::Id::unique("fan"); // постоянный `Id` места (§4.1)
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Scan", 1).id("scan"));

let out = Fan::new("fan")
    .movable(true)             // хаб — ручка: тяга за него переносит веер
    .pinning(Pinning::snap())  // девять якорей; призраки — хаб и подложка
    .host(Host::Rect(radar))   // каждый кадр, до show_hud
    .show_hud(ctx, hud_id, &radial, state);

for event in &out.events {
    if let RadialEvent::Moved(_hub) = event {
        // положение ХАБА в координатах рамки (не квадрата веера)
    }
}
# }
```

Что значит перенос и закрепление для угла. Тяга хаба (`movable`) переключает
явный `Corner` в `Auto`: положение становится `Floating`, веер при смене
ориентации разворачивается, а хаб остаётся под указателем (захват считается
от хаба). Закрепление у угла рамки фиксирует этот угол, у середины стороны и
центра остаётся `Auto` с прошлой ориентацией. Призраки закрепления рисуют
контур хаба и подложки в ориентации своего якоря. Свёрнутый HUD — только хаб на
том же месте. Якорь HUD, вынесенный далеко за экран (±1e4), и якорь у края
прижимают панель к рамке целиком у всех видов (тест `tests/pinning.rs`).

```rust
use egui_radial::{Fan, Node, Radial, RadialEvent, RadialState};

# fn f(ctx: &egui::Context, open: &mut bool, at: egui::Pos2, state: &mut RadialState) {
let radial: Radial<'_, u8> = Radial::new().node(Node::new("Go", 1).id("go"));

// Хаб — в точке открытия; веер раскрывается в сторону большего места по осям.
let out = Fan::new("palette").show_popup(ctx, at, *open, &radial, state);
if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
    *open = false;
}
# }
```

**Ввод.** В HUD точка вне нарисованной формы отдаётся миру, даже если она в
ограничивающем прямоугольнике ячейки, плашки или подложки: виджеты,
накрывающие такую точку, «прокалываются» (регистрируются с пустым
прямоугольником; поправка Ф1 этапа 3, касается и сот). У `show` / `show_in`
такие углы прямоугольников поглощаются (решение плана); доля поглощённого вне
формы — 4,6 % при допуске теста 5 %. Подложка — нарисованный элемент и ввод
поглощает. Клавиатура: стрелки идут по дуге, «наружу» — к детям
раскрытой ячейки; внутри ряда и плашек шаг ±1 по кругу, выбора ребёнка по
углу нет.

**Открытое.** Размер веера в
рамках уже 304 pt меньше макета v7 (квадрат учитывает ряд детей и в режиме
`Plates`); при k < 0,75 пропадают бейджи ячеек; `Labels::Always` показывает
подписи ячеек, только если они помещаются во все; страницы детей в живом окне не
проверялись; растр швов подложки при дробном `ppp` 1,25 / 1,5 не проверен на
реальной сборке. Полный список — «Known limits» в README и `docs/NEXT.md`.

## 5в. Своя раскладка: `egui_radial::arrange`

Когда нужна: свой порядок мест, формы и клавиатурные соседи, которых нет у
`Orbit`/`HexOrbit`/`HexField`/`Fan`. Достаточно реализовать трейт `Arrangement`
(обязательны `fit_capacity`, `layout`, `decor`; остальное — с умолчанием) и
проверить раскладку чистыми вызовами: `Params::new(центр, диаметр, стиль)` →
`layout` → `neighbor` → `decor`. **Рисовать** свою раскладку пока нельзя:
вида `CustomView` нет (он не публикуется до явной потребности), поэтому для
показа на экране берите встроенные виды. Правила устойчивости — в rustdoc
модуля и README («Arrangement extension»): типы `#[non_exhaustive]`, новые
методы трейта только с умолчанием.

## 5г. Колесо: `Wheel`

Справочник по API — раздел «Wheel view» `egui-radial/README.md` (английский).
Здесь — когда брать колесо и как не наступить на ввод мира.

**Когда `Wheel`.** До 8 действий, которые выбирают одним движением: «нажал на
холсте — смахнул к сектору — отпустил» (игровой радиальный выбор, инструмент у
курсора). Основное размещение — `Wheel::show_popup`: центр колеса — точка
`at` (колесо прижимается к окну целиком), открытие — **команда приложения**: кадр,
в котором ваш флаг `open` сменился с `false` на `true`. Отдельного `open_at` нет.
HUD (`show_hud`) — постоянное колесо над миром, `show` / `show_in` — колесо в
содержимом вкладки, всегда открытое (режим «щелчком»).

```rust
use egui_radial::{Node, Radial, RadialEvent, RadialState, Wheel};

# fn f(
#     ctx: &egui::Context,
#     world: &egui::Response,
#     open: &mut bool,
#     at: &mut egui::Pos2,
#     state: &mut RadialState,
# ) {
// Нажатие ПРАВОЙ кнопкой на холсте открывает колесо у указателя; кнопка ещё
// зажата в этом кадре, поэтому начинается жест.
let pressed = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
if world.hovered() && pressed && !*open {
    *open = true;
    *at = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
}

let radial: Radial<'_, u8> = Radial::new()
    .node(Node::new("Select", 1).id("select"))
    .node(Node::new("Brush", 2).id("brush"));
let out = Wheel::new("tools").show_popup(ctx, *at, *open, &radial, state);

for event in &out.events {
    match event {
        RadialEvent::Action(_value) => { /* выбор по отпусканию или клику */ }
        RadialEvent::Closed => *open = false,
        _ => {}
    }
}
# let _ = out.pointer_over;
# }
```

**Жест.** Если кнопка мыши зажата в кадре открытия, колесо забирает тягу у мира
(`Context::set_dragged_id`): холст под ним не панорамируется и не получает колесо
мыши, пока кнопка не отпущена. Ввод на время жеста пассивный: цель определяется по
углу и радиусу (смах за обод выбирает ребёнка), подсвечено ровно то, что выберет
отпускание. Отпускание после смещения больше 50 pt (`R0 − 8`, при масштабе 1) над
целью — выбор (`Action` и `Closed`); в центре после смаха — отмена и `Closed`.
Esc, потеря фокуса окна и уход указателя отменяют жест без действия; после
отмены нового жеста до отпускания кнопки нет. Что делает popup при потере фокуса
окна (Alt+Tab), решаете вы: `on_focus_loss(FocusLoss::KeepOpen)` (умолчание —
колесо остаётся в режиме «щелчком»), `CloseMidGesture` (закрыть, только если фокус
ушёл посреди жеста — жест у вас квазирежим «держу кнопку») или `Close` (закрыть
всегда, как контекстное меню Windows). Закрытие — `Closed`, команды нет никогда. Узел с `hold_to_confirm`
отпусканием не срабатывает. Касание не заявлено.

**Режим «щелчком».** Отпускание без смещения оставляет колесо открытым:
наведение и клик по формам, цифры `1`–`8`, ←/→ по кругу (на секторе-шаге ←/→ меняют
значение), Home/End — первый и последний сектор (в детях — первый и последний
ребёнок), ↑ — в детей раскрытого сектора, ↓ — назад, Enter/Space — выбор, Esc — из детей, затем закрыть popup,
клик вне колеса закрывает popup (`close_on_click_outside`). Открытое **горячей
клавишей** (кнопки нет) колесо сразу в этом режиме. Дети показываются у сектора
под указателем (или в roving-фокусе); `RadialState::open` не пишется, события
`Opened` нет.

**Порядок обработки ввода мира (R-W9).** egui решает клик ещё до кода колеса: если
колесо открыто нажатием на холсте и кнопку отпустили **без сдвига** (не дальше
`max_click_dist`, 6 pt), холст получает `clicked()` этого же нажатия, и крейт
этого не исправит. Поэтому: (1) вызывайте колесо **до** обработки ввода мира в том
же кадре; (2) мир игнорирует клик (и открывает своё контекстное меню), пока
`RadialOutput::pointer_over` истинно — оно истинно во время жеста и в кадре
его отпускания; (3) `pointer_over`, а не `ctx.is_pointer_over_egui()`, решает
«колесо или мир» (второе отстаёт на кадр). Сдвиг больше 6 pt клика миру не даёт.

```rust
# fn f(ctx: &egui::Context, world: &egui::Response, over_wheel: bool) {
// Холст мира: клик засчитывается, только если колесо не владеет указателем.
if world.clicked() && !over_wheel {
    // свой клик по миру
}
# let _ = ctx;
# }
```

**HUD.** `Wheel::show_hud(ctx, hud_id, ..)` — колесо постоянно у рамки `Host`;
пустые позиции (меньше 8 узлов) и всё за краем подложки пропускают ввод миру,
сектора, плитки, центр и подложка — нет. Жест начинается нажатием на своём секторе и тягой. Короткое
нажатие центра сворачивает и разворачивает колесо, как орбиту (`Collapsed`);
`movable(true)` — тяга, начатая на центре, переносит колесо (`Moved`), а не
запускает жест; `pinning` — закрепление у якорей рамки (`Pinned`). Рамка задаётся `Host::Rect` каждый кадр до вызова; квадрат
колеса (364 pt при масштабе 1) в меньшей рамке ужимается; только центр (`Class::Hub`,
`HubClicked`) — по общему порогу `480·k < 160` (`k < 1/3`), своей границы 0,6 у колеса нет.

**Закрепить popup-колесо на экране (R-W13).** Отдельного API нет: приложение по
своему триггеру (кнопка, клавиша, узел-действие) перестаёт вызывать `show_popup` и с
того же кадра показывает `show_hud` с **тем же** `RadialState` (выбор и страница
сохранятся), `anchor(точка открытия)`, `movable(true)` и нужным `pinning`; открепить —
наоборот. Пока popup показан (и во время анимации закрытия), он сбрасывает
`RadialState::collapsed`, а HUD хранит там свёрнутость, поэтому с одним состоянием их
одновременно не показывают. Пример — кнопка «Закрепить на экране» на вкладке
«Колесо» демо (`wheel_pinned_hud` в `examples/demo/app.rs`).

**Размер центра и плиток (R-W12).** `Wheel::hub_radius(апофема)` (умолчание 54,
`40..=R1 − 52`) и `Wheel::tile_depth(глубина)` (умолчание 42, `30..=82`), pt при
масштабе 1. Габарит колеса не меняется — центр и плитки растут за счёт секторов
(сектор не мельче 48 pt; при конфликте уступает центр), поэтому прижим к рамке,
`Size` и масштаб прежние. Крупный центр — длинные названия в карточке; глубокие
плитки — подписи детей без сокращения; общий размер колеса — по-прежнему `Size`.

**Игра и `Focus::Off`.** Для игры, где клавиатура принадлежит миру, держите
`Focus::Off` (умолчание HUD): колесо фокуса не берёт, цифры `1`–`8` и стрелки
работают только при фокусе панели и миру не мешают. У popup фокус захватывается
при открытии и возвращается при закрытии.

**Подложка.** По умолчанию (`Wheel::plate(true)`, утверждённый вид v7) под
секторами лежит подложка: оффсет 6 pt вокруг центра и занятых секторов с фаской
«ровный отступ», над раскрытыми плитками — ступень на тот же отступ. Зазоры между
секторами — её цвета (а не мира), тон — как у подложки веера (из `RadialStyle`,
мост темы тот же). Нажатие на подложку поглощается: не команда, не «нажатие вне»
popup, мир под HUD его не получает; `pointer_over` над ней истинно — для R-W9
ничего менять не нужно. Пустые позиции подложкой не закрыты (только оффсет центра)
и по-прежнему пропускают ввод. Прижим popup и HUD учитывает подложку со ступенью:
при масштабе 1 квадрат прижима — 387 pt вместо 364, у края окна колесо стоит
дальше, чем без подложки. В `show`/`show_in` колесо с плитками ужимается так, чтобы
подложка со ступенью легла в прямоугольник размещения целиком (масштаб 1 — от
387 pt; в тесной док-панели колесо чуть мельче, чем `сторона / 364`), — ступень не
выходит за прямоугольник и не поглощает клики соседних виджетов. При раскрытии
подложка идёт за самым отстающим сектором. `plate(false)` — прозрачные зазоры и
прежний прижим.

**Дети — только плитки.** Дети сектора всегда плитками над ним в полосе за
ободом: компактно, видно сразу, место детей у жеста не меняется. У узкой рамки
полосу приходится ужимать, а подпись — сокращать до значка и 3 знаков; полное
название ребёнка видно в центре колеса при наведении и в AccessKit. Нужны
длинные подписи и значения шага у каждого ребёнка — берите `Fan` (плашки).
Другого вида детей у колеса нет (выноски сбоку удалены решением пользователя
10.11.2026).

**Открытое.** Сверка с макетом v7 проведена (спека §9.5, подложка — п. 11);
касание проверено только стендом (последовательность `egui-winit`), на устройстве
нет; настоящее масштабирование Windows 125 / 150 % не проверялось. Полный список —
«Known limits» в README и `docs/NEXT.md`.

## 6. Ошибки, которые больно бьют

Сводка из разбора красной команды
(`.superpowers/radial/review-spec-findings.md`) и спайка egui 0.37:

| Ошибка | Чем кончается | Как правильно |
|--------|---------------|---------------|
| Положить панель в `Area` или `allocate_rect` над миром | Пустое место блокирует холст и мелкие виджеты мира под панелью | `show_hud`/`show_popup`: ничего не выделяется; `show` только в своей раскладке |
| Опираться на `is_pointer_over_area` | Такой функции в egui 0.37 нет; мир получает клик по узлу и сам реагирует | `RadialOutput::pointer_over`; `is_pointer_over_egui()` верен над нарисованным |
| Не поднимать HUD | Два HUD или HUD и чужой слой рисуются и ловят клики в разном порядке | Панели сами упорядочены; `bring_to_front`; popup выше HUD |
| `Focus::Tab` у HUD | Хаб в фокусе → мир не получает WASD, стрелки уходят в навигацию egui | `Focus::Off` (умолчание `show_hud`); фокус — `Manual` + `request_focus(true)` |
| Ждать, что открытый список `Tiny` или чипы закроются Esc без фокуса панели | Esc уходит миру (игре), список остаётся | Так задумано (A4); меню-подобный Esc — сами: `state.set_open(None)` |
| Читать ввод мира до вызова панелей | `is_pointer_over_egui()` ещё прошлого кадра — мир реагирует на клик по узлу | Мир — после UI: сначала панели, затем ввод мира по `out.pointer_over` |
| Новый `Id` панели каждый кадр или на каждую сессию/вкладку (`Id::new(frame)`, номер сессии, `Id` вкладки) | Записи слоёв egui (`Areas`) не освобождаются: копятся и удорожают каждый проход (1,7 мс на кадр после 10 000 `Id`); отладочная сборка предупреждает после 256 слоёв | Постоянный `Id` роли в месте и `session(ключ вкладки)`; данные — `RadialState` вкладки (§4.1) |
| Тот же `Id` места для разных вкладок без `session` (или с `forget` при смене) | Без ключа временное состояние прошлой вкладки переходит в новую: закрытие её popup доигрывается в новой, удержание дорабатывает до `Action`, тяга двигает чужой HUD; с `forget` — фокус колеса прошлой вкладки у новой (`Id` виджетов те же) | `session(ключ вкладки)` — сброс без событий, `Id` виджетов свои у ключа (§4.1) |
| `GroupId` дока в `Id` HUD | Каждая новая группа (разделение, плавающее окно, `from_layout`) — новый слой навсегда | Номер слота из переиспользуемого пула + `session(панель)` (§4.1) |
| Подписи без `.id(..)` при serde и живых данных | «Загрузки (3)» → «Загрузки (4)» теряет выбор, раскрытие, анимацию; смена языка — сохранённый выбор | `.id("stable_key")` у каждого узла |
| Повторный `.id` у двух узлов | Паника в debug | Уникальный ключ в пределах панели |
| Два экземпляра на одном `Id` | Паника в debug, общее состояние | Одновременно видимые — разные места (разные `Id`); вкладки, показываемые по очереди, — одно место и `session` |
| Применять `Toggled`/`Stepped`, не меняя модель | Переключатель «не держит» значение | Обновить данные приложения и пересобрать модель |
| Игнорировать `Closed` у popup | Popup не закрывается | В ответ на `Closed` передавать `open = false` |
| Не вызывать `show_popup`, пока `open == false` | Анимация закрытия не доиграется | Вызывать каждый кадр; закрытый без анимации popup ничего не стоит |
| Забыть передать `Host::Rect` до `show_hud` | Панель считается относительно окна и вылезает на соседние вкладки | Рамка каждый кадр до вызова |
| Читать колесо мира до `show_in` в том же слое | Панель не может отобрать колесо, которое уже прочитано | Читать после `show_in` или держать мир в слое ниже |
| Ждать, что `gauge` или выключенный узел «прозрачны» | Они нарисованы и поглощают нажатие (иначе клик по серому узлу стал бы приказом миру) | Это правило; прозрачно только ненарисованное |
| `hold_to_confirm` без учёта отмены | Действие не выполнится при Alt+Tab, уходе указателя или скрытой посреди удержания вкладке | Это правильно: отмена даёт `HoldCancelled`, повторите удержание |
| Ждать, что чипы останутся открытыми после клика по миру | Нажатие вне панели закрывает чипы (`show`, `show_in`, `show_hud`) | Так задумано (§7.5); выключить — `close_chips_on_click_outside(false)` |
| Строить `Radial` с `String` на узел каждый кадр | Выделения на каждом кадре | `&str` подписи + `with_buffer`/`into_buffer` |
| Включить `backdrop(true)` над миром и ждать сквозной клик | Подложка нарисована и поглощает | `backdrop` выключен по умолчанию |
| Ждать `Selected` при `Selection::None` | Событие не приходит | `Selection::None` ничего не пишет и не шлёт; отметки — `checked` |
| Ждать касание | Касание проверено только стендом (тап, жест колеса), на устройстве нет | Мышь и клавиатура — основа; на устройстве проверьте сами |
| `HexField::pan(true)` над холстом, которому нужен ввод | Весь квадрат поля — нарисованная панель: клик, тяга и колесо миру не доходят | `pan(false)` над радаром либо свой `Host::Rect` для поля (раздел 5а) |
| Каждый кадр писать `state.pan` / `selected` из внешнего источника | Панель зажимает значение и просит кадр: бесконечная перерисовка | Писать состояние только при смене данных |
| Ждать от `HexField` хаба: `movable`, `pinning`, `collapsed` | У поля хаба нет, настройки игнорируются | Переносить и сворачивать `HexOrbit` или `Orbit`; положение поля — `placement` / `anchor` |
| Ждать `SlotRequested` без `slots(true)` | Свободные клетки — пунктир без ввода, события нет | `.slots(true)` и запись `state.slots[k]` в ответ |
| Использовать `Fit` в `Window` без размера или горизонтальном `ScrollArea` | Бесконечная сторона: берётся меньшая конечная; если конечных нет — `max` | Дайте контейнеру размер или `Size::Fixed` |
| Ждать, что `is_pointer_over_egui()` сработает на кадре скачка указателя | egui решает по прошлому проходу, отставание на кадр | Для решения «кому клик» — `pointer_over` и поглощение |

Подробности про hit-тест egui, порядок слоёв и фокус — в
[`RADIAL-SPIKE.md`](RADIAL-SPIKE.md).
