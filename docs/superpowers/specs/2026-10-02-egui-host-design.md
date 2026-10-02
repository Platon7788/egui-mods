# egui-host — дизайн

Дата: 2026-10-02. Источник — исправленный цикл E-NxT (`E-NxT/crates/shell`,
коммит f743602: `pacing.rs`, `event_loop.rs`, `gpu.rs`, `chrome/`, `tray.rs`),
сверенный с хостами VectRE (`vect-ui/src/event_loop.rs`, `gpu.rs`, `chrome/`) и
Vectcore (`launcher-shell`, eframe/glow). Потребители по очереди: **E-NxT → VectRE →
Vectcore**. Платформа — только Windows (пока).

## 1. Цели и границы

**Задача.** Один крейт, где раз и навсегда решено, *когда* рисовать кадр и *как* ведёт
себя окно. Сейчас это решено трижды и по-разному: E-NxT крутил ядро в свёрнутом окне,
VectRE опрашивает скрытое окно каждые 250 мс и повторяет ошибки поверхности через
100 мс, Vectcore рисует 30 к/с в фокусе всегда, опрашивает трей раз в 500 мс и
обнуляет `predicted_dt`.

**Критерии успеха** (каждый — тест или замер, §9):

| № | Сценарий | Требование |
|---|---|---|
| K1 | Простой в фокусе / в фоне, 10 с | 0 кадров, 0 пробуждений по таймеру |
| K2 | Свёрнуто / в трее / surface `Occluded` | 0 кадров; сообщения и фон — только по пробуждению |
| K3 | Показ после скрытия | ровно 1 кадр, если ничего не анимируется |
| K4 | Анимация в фокусе | частота монитора (≥ 95 % от refresh), не фиксированные 60 |
| K5 | Анимация в фоне | ≤ 1 / `background_interval` (по умолчанию 30 к/с) |
| K6 | Поток публикует значение 1000 раз/с | ≤ 1 кадр на интервал кадра; последнее значение всегда на экране |
| K7 | Ввод → кадр | одна смена кадра (`desired_maximum_frame_latency = 1`) |
| K8 | Паника в `ui` | процесс жив, кадр замирает, выход без подтверждения |
| K9 | Нет GPU / RDP / ВМ без 3D | окно открывается (DX12 → WARP → GL); иначе `Err`, не паника |
| K10 | Холодный старт | фазы замерены; перед переходом Vectcore — не хуже его glow на той же машине |

**Принципы.**
- **Всё на событиях.** `ControlFlow::Wait`; `WaitUntil` — только когда есть
  конкретный ожидаемый кадр. Нет heartbeat, нет «повторить через N мс».
- **Пробуждение — свойство данных, а не дисциплина кода.** Межпоточное состояние
  передаётся только через примитивы хоста (`Waker`, `Sender`, `Published`, `Interest`),
  где запись и пробуждение — одна операция. Забыть разбудить нельзя.
- **Темп задаёт vsync, а не таймер.** Программный пол — страховка (¾ интервала).
- **Один владелец решения о кадре** — `Pacer`. Приложение говорит *что* (анимация,
  отложенный кадр), хост решает *когда*.

**Не цели v1 (решения, не долги).**
- **glow.** Отрисовка изолирована внутри крейта (`render`), наружу не выставлена. glow
  добавляется, только если K10 не догонит glow Vectcore.
- Несколько окон / viewport'ов egui — никто из трёх не использует.
- Другие ОС — `#![cfg(windows)]`; на прочих крейт пуст.
- Сохранение позиции окна — не делает никто из трёх.
- Единственный экземпляр — у VectRE (pipe + SDDL) и Vectcore (mutex + event) свои
  реализации; хост даёт им `Sender::send` и `hwnd()`.
- Snap Layouts (`HTMAXBUTTON`) — позже, отдельной задачей.

## 2. Публичный API

### 2.1 Запуск

```rust
pub fn run<A: HostApp>(
    config: HostConfig,
    create: impl FnOnce(&CreationContext<'_, A::Msg>) -> A,
) -> Result<A, HostError>;
```

- Возвращает **приложение** после закрытия окна — Vectcore забирает из него итог,
  без `Arc<Mutex<Outcome>>`.
- Ошибка запуска (окно, GPU, `create` вернуть не может — паника ловится) →
  `Err(HostError::Boot(..))`. Vectcore на это уходит в режим без окна; VectRE
  показывает MessageBox. Хост сам MessageBox не показывает.
- `HostError::UiPanicked { message }` — если `ui` паниковал (K8): окно закрыто,
  `on_exit` уже отработал.

```rust
pub struct HostConfig {
    pub title: String,
    pub icon: Option<Icon>,              // Icon::from_ico(bytes) | from_rgba(..)
    pub size: LogicalSize,               // начальный (заставка); смена — Frame::resize_to
    pub min_size: Option<LogicalSize>,
    pub resizable: bool,
    pub transparent: bool,               // + clear_color
    pub clear_color: egui::Rgba,
    pub chrome: ChromeConfig,            // DWM: shadow, dark_mode, round_corners
    pub tray: Option<TrayConfig>,        // feature "tray"
    pub pacing: PacingConfig,            // background_interval (30 к/с)
    pub gpu: GpuConfig,                  // power, allow_warp, allow_gl
}
```

Builder-методы на `HostConfig` (`HostConfig::new("NxT").icon(..).size(..)`);
все поля имеют разумные умолчания.

`CreationContext` отдаёт: `egui_ctx`, `waker: Waker`, `sender: Sender<Msg>`,
`gpu: &GpuInfo`, `hwnd()` (для `AllowSetForegroundWindow` и т. п.).

### 2.2 Трейт приложения

```rust
pub trait HostApp: 'static {
    /// Сообщения из потоков (пересылка второго экземпляра, ответы воркеров).
    type Msg: Send + 'static;

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame);

    /// На каждое сообщение, до кадра. Вызывается и при скрытом окне.
    fn on_message(&mut self, msg: Self::Msg) {}

    /// При пробуждении скрытого окна — вместо таймера VectRE (250 мс).
    fn background(&mut self) {}

    /// Нужна ли непрерывная анимация. Опрашивается после каждого кадра.
    fn animation(&self) -> Animation { Animation::Idle }

    /// Крестик / Alt+F4 / панель задач / «Выход» из трея.
    fn on_close_requested(&mut self) -> CloseDecision { CloseDecision::Close }

    /// Перед уничтожением окна (под catch_unwind). Порядок выхода — §6.
    fn on_exit(&mut self) {}
}

pub enum Animation { Idle, Display, Every(Duration) }
pub enum CloseDecision { Close, Pending }   // Pending: приложение покажет подтверждение
```

- `Animation::Display` — на частоте монитора (заставка); `Every(d)` — не чаще `d`
  (HUD VectRE: 200 мс, анализ: 100 мс). В фоне оба ограничены `background_interval`;
  в скрытом окне — ничего.
- Анимации самого egui (`animate_bool`, тултипы) работают через `repaint_delay` без
  участия `animation()`.

### 2.3 `Frame`

Информация: `focused()`, `maximized()`, `presence() -> Presence`, `gpu() -> &GpuInfo`,
`stats() -> &HostStats`.

Команды (копятся за кадр):
`minimize()`, `hide_to_tray()` (без трея — обычное сворачивание), `toggle_maximize()`,
`begin_drag()`, `begin_resize(ResizeDir)`, `close()` (идёт через `CloseRequested` —
тот же путь, что Alt+F4), `exit()` (подтверждённый выход), `resize_to(size, center)`,
`set_min_size(..)`, `request_attention()`.

**Многопроходные кадры.** `Context::run_ui` повторяет замыкание при `request_discard`,
ввод видит только первый проход. Команды собираются по всем проходам; `exit()` липкий
(перенос исправления VectRE, `merge_pass_action`).

### 2.4 Пробуждение (`wake`)

```rust
#[derive(Clone)] pub struct Waker;          // Send + Sync
impl Waker {
    pub fn wake(&self);                       // кадр как можно скорее (по Pacer)
    pub fn wake_after(&self, d: Duration);    // отложенный кадр
}

#[derive(Clone)] pub struct Sender<M>;      // Send + Sync
impl<M: Send> Sender<M> { pub fn send(&self, msg: M) -> Result<(), Closed<M>>; }

pub struct Published<T>;                    // Arc внутри, Clone
impl<T> Published<T> {
    pub fn new(value: T, waker: Waker) -> Self;
    pub fn set(&self, value: T);              // будит, но не чаще 1 раза до чтения
    pub fn update(&self, f: impl FnOnce(&mut T));
    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R;   // снимает флаг «ждёт чтения»
    pub fn version(&self) -> u64;
}

pub struct Interest;                        // «будить, только пока смотрят»
impl Interest {
    pub fn new(waker: Waker, delay: Duration) -> Self;   // delay = коалесценция
    pub fn arm(&self);                        // UI: каждый кадр, пока панель видна
    pub fn notify(&self);                     // производитель: будит 1 раз, если взведено
}
```

- `Published` — последний слот значения (фаза загрузки Vectcore, прогресс, снимок
  списка процессов). Коалесценция: атомарный флаг `pending`; `set` будит только при
  переходе `false → true`, `read` сбрасывает. Поток на 1 кГц стоит ≤ 1 кадра (K6).
- `Interest` — обобщение `LogRing::arm_wake` E-NxT: закрытая консоль — 0 пробуждений.
- `Sender::send` после выхода цикла → `Err(Closed(msg))`: второй экземпляр VectRE
  по этому понимает «первый закрывается» и становится GUI сам.
- Все примитивы работают через один `EventLoopProxy` (обёрнут, чтобы быть `Sync`).

**Правило (в README):** состояние, которое меняет другой поток и показывает UI,
передаётся только через эти примитивы. Голый `Arc<Mutex<T>>` без пробуждения —
источник молча устаревшего UI.

### 2.5 Рамка окна (`chrome`)

- `platform::win32`: тень (`DwmExtendFrameIntoClientArea -1`), тёмный режим
  (`DWMWA_USE_IMMERSIVE_DARK_MODE`), скругление (`DWMWCP_ROUND`, на Win10 тихо
  игнорируется); `close_self` — `PostMessageW(WM_CLOSE)`.
- Виджеты на egui, без типов winit:
  - `chrome::title_bar(ui, frame, &TitleBar { title, icon, style })` — зона
    перетаскивания (двойной клик — развернуть), кнопки свернуть / развернуть / закрыть
    с анимированной подсветкой; команды пишет во `Frame`;
  - `chrome::resize_zones(ui, frame)` — края 6 pt, углы 14 pt, курсоры, выключено при
    развёрнутом окне; рамку брать из `ui.max_rect()` до панелей.
- `ChromeStyle` — цвета и размеры; `ChromeStyle::from_visuals(&Visuals)` по умолчанию.
  Мост из `egui-theme-kit` (флаг `host`) — отдельной задачей после v1.

### 2.6 Трей (`tray`, флаг `tray`)

- `TrayConfig { tooltip, restore_label, quit_label }`; иконка — из `HostConfig::icon`.
- Иконка создаётся при `hide_to_tray()` и удаляется при восстановлении.
- События — `TrayIconEvent::set_event_handler` / `MenuEvent::set_event_handler` →
  прокси. Без опроса.
- Поведение (из Vectcore): при показе иконки очищаются старые события; восстановление —
  по **отпусканию** левой кнопки; меню — правой; если иконку создать нельзя (киоск,
  RDP) — обычное сворачивание.
- «Показать» — показ, разворот из свёрнутого, фокус. «Выход» — окно показывается и
  идёт `on_close_requested` (подтверждение должно быть видно).

## 3. Устройство крейта

```
egui-host/src/
  lib.rs           — #![cfg(windows)], реэкспорт API
  config.rs        — HostConfig, PacingConfig, GpuConfig, ChromeConfig, TrayConfig, Icon
  app.rs           — HostApp, Animation, CloseDecision
  frame.rs         — Frame, команды, слияние проходов (чистые функции + тесты)
  pacing.rs        — Pacer (перенос из E-NxT; без winit/wgpu; тесты)
  wake.rs          — Waker, Sender, Published, Interest (тесты)
  host.rs          — ApplicationHandler: события окна, расписание, кадр, выход
  render.rs        — wgpu: адаптер, поверхность, ошибки, отрисовка (внутренний)
  chrome.rs        — title_bar, resize_zones, ChromeStyle
  tray.rs          — флаг "tray"
  platform/win32.rs — DWM, PostMessage; единственное место с unsafe
  stats.rs         — HostStats
  testing.rs       — Harness (флаг "testing")
```

Граница модулей: `pacing`, `frame`, `wake` не знают winit и wgpu и тестируются
отдельно. `render` не знает о приложении. `host` — единственный, кто знает всё.

## 4. Цикл и темп кадров

**`Pacer`** (как в E-NxT f743602, + `Animation::Every`):

| Presence | Пол между кадрами | Источник |
|---|---|---|
| `Focused` | ¾ интервала монитора | `refresh_rate_millihertz` текущего монитора; перечитывается при смене монитора (`Moved` / `ScaleFactorChanged`, сравнение `MonitorHandle`) |
| `Background` | `max(background_interval, refresh)` | `PacingConfig` |
| `Hidden` | кадров нет | свёрнуто (`Resized(0,0)`), в трее, surface `Occluded` |

- Запросы во время `Hidden` запоминаются; при показе — один кадр (K3).
- Слияние сроков: `min(существующий, новый)`, затем `max(…, last_paint + пол)`.
- После кадра: `repaint_delay` egui, либо `Animation`.

**`predicted_dt`** выставляется в реальный интервал монитора (egui-winit по умолчанию
даёт 1/60). Анимации egui становятся точными; ранний на кадр будильник
`request_repaint_after` — это замысел egui (кадр *выводится* к сроку). Темп кадров
`request_repaint_after` не ограничивают — это делает `Pacer`, поэтому обход Vectcore
(обнуление `predicted_dt`, свой `dt`) не нужен. В README — заметка для троттлингов
в коде приложения: сравнивать с допуском `predicted_dt`.

**Порядок пробуждения.** `user_event` → разобрать все сообщения (`on_message`) →
если скрыто: `background()`; иначе `Pacer::request`. `about_to_wait` → `take_due` →
`request_redraw` → `WaitUntil(deadline)` / `Wait`.

**События окна.**
- `Resized(0,0)` → `Hidden`, без кадра. Иначе — снять `occluded`, `resize` поверхности,
  **кадр сразу** (модальный цикл ресайза Windows не обслуживает отложенный redraw).
- `RedrawRequested` при `occluded` — это WM_PAINT от ОС: снять `occluded`, рисовать.
- `Focused(b)` → presence; при `true` снять `occluded`.
- `Occluded(b)` — на Windows winit 0.30 не шлёт; обрабатываем там, где шлёт.
- `CloseRequested` → `on_close_requested`.
- Остальное — кадр, только если egui-winit вернул `repaint`.

## 5. GPU и отрисовка (`render`)

- **Цепочка адаптеров** (K9): DX12 на видеокарте (`HighPerformance`) → DX12 WARP
  (`force_fallback_adapter`) → GL через WGL. Отключается `GpuConfig`. Выбранный
  уровень — в `GpuInfo { backend, adapter, tier: Hardware | Warp | Gl, init: Duration }`
  и в лог.
- Поверхность: **линейный** формат (egui кодирует sRGB сам), `AutoVsync`,
  `desired_maximum_frame_latency = 1`, MSAA нет.
- Кадр: ввод → `run_ui` (catch_unwind) → команды `Frame` → platform output →
  tessellate → `update_texture` **до** захвата поверхности → захват → render →
  free → submit → `pre_present_notify` → present.
- **Ошибки поверхности — ни одного немедленного повтора:**
  - `Outdated` / `Lost`: размер 0 → `Hidden`; иначе перенастройка и повтор в
    следующий слот `Pacer`.
  - `Occluded`: `occluded = true`, ждать события окна.
  - `Timeout` / прочее: следующий слот.
  - Во всех ветках дельты текстур применяются/освобождаются (epaint паникует на
    непустом `TexturesDelta`).

## 6. Жизненный цикл окна

1. Окно создаётся **скрытым**, размером `config.size`, по центру монитора; DWM-атрибуты.
2. GPU (цепочка §5), egui `Context`, `egui_winit::State` (scale factor, max texture side).
3. `create(&CreationContext)` (под catch_unwind → `HostError::Boot`).
4. Первый кадр → present → **показ окна** (без мигания белым/чёрным).
5. `Frame::resize_to(size, center)` — переход заставка → основное окно с ограничением
   размером монитора минус поля (логика `compute_default_main_size` E-NxT/VectRE).
6. Выход: `on_exit` (catch_unwind) → ожидание GPU (`device.poll(wait)`) → удаление трея
   → `run` возвращает приложение.

Паника в `ui` (K8): флаг `poisoned`, кадры больше не рисуются (последний остаётся на
экране), `CloseRequested` закрывает без `on_close_requested`, `run` →
`Err(UiPanicked)`. Паника в `on_message` / `background` — то же.

## 7. Зависимости и линты

- `egui`, `egui-winit`, `egui-wgpu` = 0.36; `winit` = 0.30; `wgpu` = 30; `windows-sys`
  0.61 (DWM, WindowsAndMessaging); `raw-window-handle` 0.6; `pollster`; `tracing`;
  `ico` (иконки); `tray-icon` 0.25 без default features — опционально (флаг `tray`).
- Диапазоны совместимы с пинами VectRE (`=0.36.2`, `=0.30.13`, `=30.0.1`).
- Флаги: `tray` (по умолчанию вкл.), `testing`, `prof` (метки кадра и зоны
  `prof-core` вокруг ui / tessellate / gpu).
- **Линты.** Workspace запрещает `unsafe` (`forbid`), который нельзя ослабить
  атрибутом. `egui-host` не наследует `[lints] workspace = true`, а повторяет таблицу
  с `unsafe_code = "deny"`; `#[allow(unsafe_code)]` — только в `platform/win32.rs`, у
  каждого блока `// SAFETY:`.

## 8. Статистика (`HostStats`)

`frames`, `wakes`, `timer_wakes` (сработавшие `WaitUntil`), `skipped` (по ошибкам
поверхности), фазы последнего кадра (`ui`, `tessellate`, `gpu`), `presence`,
`refresh`. Нужна HUD-ам E-NxT/VectRE и тестам K1–K6.

## 9. Тесты и замеры

**Модульные (без окна):**
- `pacing`: все сценарии из E-NxT + `Animation::Every`, `Background` пол, смена монитора.
- `frame`: слияние проходов, липкий `exit`, порядок команд.
- `wake`: `Published` — 1000 `set` → 1 пробуждение до `read`, после `read` снова 1;
  значение — последнее. `Interest` — без `arm` 0, с `arm` ровно 1. `Sender` после
  закрытия → `Err(Closed)`.

**Harness (флаг `testing`).** Прогоняет настоящий `HostApp` через `Pacer` и
`egui::Context` на **виртуальных часах**, без окна и GPU: подать события, сдвинуть
время, получить число кадров и пробуждений. Покрывает K1, K3, K5, K6 детерминированно.
Это же — замена самодельного `harness.rs` VectRE.

**С окном (`#[ignore]`, ручной запуск):**
- `idle_window_paints_nothing`: 10 с простоя → `stats.frames` не растёт (K1).
- `examples/demo.rs` — рамка, трей, анимация, `Published` с потоком 1 кГц.
- `examples/startup.rs` — K10: время до окна, до первого кадра, уровень GPU; печать
  `STARTUP phase=… ms=…`. Тот же замер — на машине пользователя рядом с Vectcore (glow).

**Замер CPU** (README): PowerShell, `Process.CPU` за 10 с, для фокуса / фона / свёрнуто.

## 10. Не проверено (проверить при реализации)

| Допущение | Как проверить |
|---|---|
| vsync (`Fifo`) блокирует на окне без рамки | Vectcore видел обратное. Пол ¾ интервала обязателен; замер частоты кадров при `Animation::Display` (K4) |
| Окно в фокусе, но полностью закрыто другим — Windows не сообщает | принято: при непрерывной анимации рисует впустую; без анимации — 0 кадров |
| Показ окна после первого present убирает мигание | `examples/startup.rs` визуально + время до окна |
| WARP / GL работают в RDP и ВМ без 3D | запуск под RDP; `GpuInfo::tier` в логе |
| `EventLoopProxy` 0.30 на Windows `Sync` | E-NxT уже передаёт его в `set_request_repaint_callback` (требует `Sync`) — компилируется; обёртка на случай смены |
| wgpu холодный старт ≈ 3× glow (замер Vectcore) | K10; если не догоним — §1 «glow» |

## 11. Переход потребителей (после v1, отдельными задачами)

1. **E-NxT** (мы): `shell/src/{event_loop,gpu,tray,pacing}.rs` и `chrome/` уходят в
   `egui-host`; `App` реализует `HostApp`; движок/лицензия — `Sender`; консоль —
   `Interest`. Приёмка: K1–K3 замером CPU, все тесты shell зелёные.
2. **VectRE** (агент VectRE): то же + `background()` вместо `tick_hidden`, `Harness`
   вместо `harness.rs`, `Sender` для пересылки второго экземпляра.
3. **Vectcore** (агент Vectcore): уход с eframe/glow после K10; `Published` для фазы
   загрузки; удаление `vendor/eframe`, обнуления `predicted_dt` и 500 мс опроса трея.

Для агентов — `egui-host/MIGRATION.md`: соответствие «было → стало» для каждого из трёх.
