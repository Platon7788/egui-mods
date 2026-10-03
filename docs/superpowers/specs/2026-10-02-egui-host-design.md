# egui-host — дизайн

Дата: 2026-10-02 (ред. 2 — после ревью Opus: 6 критических, 11 важных, 9 мелких
замечаний, все учтены). Источник — исправленный цикл E-NxT (`E-NxT/crates/shell`,
f743602: `pacing.rs`, `event_loop.rs`, `gpu.rs`, `chrome/`, `tray.rs`), сверенный с
хостами VectRE (`vect-ui/src/event_loop.rs`, `gpu.rs`, `chrome/`, `tray.rs`) и Vectcore
(`launcher-shell`, eframe/glow). Потребители по очереди: **E-NxT → VectRE → Vectcore**.
Платформа — только Windows (пока).

## 1. Цели и границы

**Задача.** Один крейт, где раз и навсегда решено, *когда* рисовать кадр и *как* ведёт
себя окно. Сейчас это решено трижды и по-разному: E-NxT крутил ядро в свёрнутом окне,
VectRE опрашивает скрытое окно каждые 250 мс и повторяет ошибки поверхности через
100 мс, Vectcore рисует 30 к/с в фокусе всегда, опрашивает трей раз в 500 мс и
обнуляет `predicted_dt`.

**Критерии успеха** (каждый — тест или замер, §10):

| № | Сценарий | Требование |
|---|---|---|
| K1 | Простой в фокусе / в фоне, 10 с | 0 кадров, 0 пробуждений по таймеру |
| K2 | Свёрнуто / в трее / сеанс заблокирован / дисплей выключен | 0 кадров; сообщения и фон — только по пробуждению или сроку приложения |
| K3 | Восстановление из свёрнутого (`Resized` + `Focused(true)`), ничего не анимируется | ровно 1 кадр |
| K4 | Анимация в фокусе | частота монитора (≥ 95 % от refresh), не фиксированные 60 |
| K5 | Анимация в фоне | ≤ 1 / `background_interval` (по умолчанию 30 к/с) |
| K6 | Поток публикует значение 1000 раз/с | ≤ 1 кадр на интервал кадра; ≤ 1 posted-сообщение Win32 до обработки; последнее значение всегда на экране |
| K7 | Ввод → кадр | одна смена кадра (`desired_maximum_frame_latency = 1`, ввод снимается после ожидания vsync) |
| K8 | Паника в `ui` / `on_message` / `background` | процесс жив, кадры прекращены, выход без подтверждения |
| K9 | Нет GPU / RDP / ВМ без 3D | окно открывается (DX12 → WARP); иначе `Err`, не паника |
| K10 | Холодный старт | фазы замерены; перед переходом Vectcore — не хуже его glow на той же машине |
| K11 | Окно при старте | всегда показывается, даже если первый кадр не удался |
| K12 | Прозрачное окно (Vectcore) | скруглённая подложка поверх прозрачного фона на DX12 и WARP |
| K13 | Устойчивая ошибка поверхности / потеря устройства | не крутит кадры: восстановление или парковка до события окна |

**Принципы.**
- **Всё на событиях.** `ControlFlow::Wait`; `WaitUntil` — только когда есть
  конкретный ожидаемый срок (кадр egui, `Animation`, `wake_after`). Нет heartbeat,
  нет «повторить через N мс».
- **Пробуждение — свойство данных, а не дисциплина кода.** Межпоточное состояние
  передаётся только через примитивы хоста (`Waker`, `Sender`, `Published`, `Interest`),
  где запись и пробуждение — одна операция. Забыть разбудить нельзя.
- **Пробуждения сливаются у отправителя.** Сколько бы потоков ни будили, в очереди
  Win32 лежит не больше одного сообщения хоста.
- **Темп задаёт vsync, а не таймер.** Программный пол — страховка (¾ интервала).
- **Один владелец решения о кадре** — `Pacer`. Приложение говорит *что* (анимация,
  отложенный кадр), хост решает *когда*.

**Не цели v1 (решения, не долги).**
- **glow** и **GL-уровень wgpu**. GL на Windows — WGL; на ВМ без 3D это GDI Generic
  GL 1.1, ниже минимума wgpu (GL 3.3), а RDP и такие ВМ закрывает WARP. GL к тому же
  игнорирует `desired_maximum_frame_latency` (K7) и не умеет прозрачность (K12).
  Отрисовка изолирована внутри крейта (`render`), наружу не выставлена: если K10 не
  догонит glow Vectcore — добавляется отдельный бэкенд.
- Несколько окон / viewport'ов egui — никто из трёх не использует.
- Другие ОС — `#![cfg(windows)]`; на прочих крейт пуст.
- Сохранение позиции окна — не делает никто из трёх.
- Единственный экземпляр — у VectRE (pipe + SDDL) и Vectcore (mutex + event) свои
  реализации; хост даёт им `Sender`/`Waker` **до** создания окна (§2.1) и `hwnd()`.
- Snap Layouts (`HTMAXBUTTON`) — позже, отдельной задачей.
- Повторный запуск хоста в одном процессе — winit запрещает (`RecreationAttempt`);
  `Host::new` возвращает ошибку.

## 2. Публичный API

### 2.1 Запуск — в два шага

```rust
let host = Host::<Msg>::new()?;           // event loop + прокси; окна ещё нет
let waker  = host.waker();                // раздать потокам ДО окна:
let sender = host.sender();               //   лицензия, логи, pipe второго экземпляра
let app = host.run(config, |cc| App::new(cc))?;   // блокирует до закрытия окна
```

- Сообщения и пробуждения, отправленные до `run` и до `create`, ждут в очереди хоста
  и доставляются в `on_message` сразу после `create` (VectRE пересылает пути второго
  экземпляра, пока окна ещё нет).
- `run` возвращает **приложение** после закрытия окна — Vectcore забирает итог без
  `Arc<Mutex<Outcome>>`.
- Ошибки:
  - `HostError::Boot(..)` — окно, GPU (вся цепочка §5) или паника в `create`.
    Vectcore на это уходит в режим без окна; VectRE показывает MessageBox. Хост сам
    MessageBox не показывает.
  - `HostError::Panicked { message, app: Option<A> }` — паника в `ui` / `on_message` /
    `background` (K8). Окно закрыто, `on_exit` отработал; приложение возвращается,
    если его состояние ещё доступно.
  - `HostError::AlreadyRan` — второй `Host::new` в процессе.

```rust
pub struct HostConfig {
    pub title: String,
    pub icon: Option<Icon>,              // Icon::from_ico(bytes) | from_rgba(..)
    pub size: egui::Vec2,                // логический начальный (заставка)
    pub min_size: Option<egui::Vec2>,
    pub resizable: bool,
    pub transparent: bool,               // §5: DirectComposition, без тени DWM
    pub clear_color: egui::Color32,      // gamma; меняется Frame::set_clear_color
    pub chrome: ChromeConfig,            // shadow, dark_mode, round_corners
    pub tray: Option<TrayConfig>,        // флаг "tray"
    pub pacing: PacingConfig,            // background_interval (33 мс)
    pub gpu: GpuConfig,                  // power (LowPower по умолчанию), allow_warp
}
```

Builder-методы (`HostConfig::new("NxT").icon(..).size(..)`); у всех полей разумные
умолчания. Типы winit наружу не выходят.

`CreationContext` отдаёт `egui_ctx`, `waker`, `sender`, `gpu: &GpuInfo`, `hwnd()`.

### 2.2 Трейт приложения

```rust
pub trait HostApp: 'static {
    /// Сообщения из потоков (пересылка второго экземпляра, ответы воркеров).
    type Msg: Send + 'static;

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame);

    /// На каждое сообщение, до кадра. Вызывается и при скрытом окне.
    fn on_message(&mut self, msg: Self::Msg, win: &mut WindowCtl) {}

    /// Скрытое окно разбужено (сообщения разобраны) или наступил срок
    /// `wake_after`. Раз на пачку пробуждений, внутри `Context::run_logic`.
    fn background(&mut self, ctx: &egui::Context, win: &mut WindowCtl) {}

    /// Непрерывная анимация: `Some(d)` — кадр не чаще `d` (HUD VectRE 200 мс,
    /// анализ 100 мс). Опрашивается после каждого кадра.
    fn animation(&self) -> Option<Duration> { None }

    /// Крестик / Alt+F4 / панель задач / «Выход» из трея.
    fn on_close_requested(&mut self, win: &mut WindowCtl) -> CloseDecision {
        CloseDecision::Close
    }

    /// Перед уничтожением окна (окно уже скрыто, §6). Под catch_unwind.
    fn on_exit(&mut self) {}

    /// GPU-устройство пересоздано (TDR, обновление драйвера). Атлас шрифтов
    /// хост восстановил сам и вызвал `ctx.forget_all_images()`; приложение
    /// пересоздаёт свои `TextureHandle` и ресурсы paint-callback.
    fn on_device_lost(&mut self, ctx: &egui::Context) {}
}

pub enum CloseDecision { Close, Pending }   // Pending: приложение покажет подтверждение
```

- Анимация на частоте монитора (заставка) — обычный `ctx.request_repaint()`: `Pacer`
  ограничит её полом. Отдельного режима не нужно.
- `CloseDecision::Pending` при свёрнутом окне или окне в трее — хост восстанавливает и
  фокусирует окно, иначе подтверждение не увидеть.

### 2.3 `WindowCtl` и `Frame`

`WindowCtl` — управление окном вне `ui` (VectRE выводит окно вперёд при пересылке
путей и просит внимания из фона; Vectcore восстанавливает из трея по сигналу второй
копии):

`show()`, `restore()` (показать + развернуть из свёрнутого + фокус), `focus()`,
`minimize()`, `hide_to_tray()` (без трея — обычное сворачивание), `set_maximized(bool)`,
`request_attention()`, `set_tray_labels(restore, quit)`, `close()` (через
`CloseRequested` — тот же путь, что Alt+F4), `exit()` (подтверждённый выход),
`resize_to(size, center)`, `set_min_size(..)`, `set_clear_color(..)`.
Информация: `focused()`, `maximized()`, `presence()`, `gpu()`, `stats()`.

`Frame` = `WindowCtl` (через `Deref`/`DerefMut`) + кадровые команды:
`begin_drag()`, `begin_resize(ResizeDir)`, `toggle_maximize()`.

**Многопроходные кадры.** `Context::run_ui` повторяет замыкание при
`request_discard`; ввод видит только первый проход. Команды собираются по всем
проходам; на каждый вид — последняя (два `toggle_maximize` не гасят друг друга —
сводятся к одному); `exit()` липкий (перенос `merge_pass_action` VectRE).

**`ViewportCommand` egui** (Vectcore шлёт `Close`, `StartDrag`, `Visible`,
`Minimized`, `Focus`): подмножество `Close`, `StartDrag`, `Visible`, `Minimized`,
`Maximized`, `Focus`, `Title`, `RequestUserAttention` переводится в команды
`WindowCtl`; остальные игнорируются с `debug!`-записью. Так Vectcore переходит без
переписывания заголовка.

### 2.4 Пробуждение (`wake`)

```rust
#[derive(Clone)] pub struct Waker;          // Send + Sync
impl Waker {
    pub fn wake(&self);                       // кадр как можно скорее (по Pacer)
    pub fn wake_after(&self, d: Duration);    // срок; работает и при скрытом окне
}

#[derive(Clone)] pub struct Sender<M>;      // Send + Sync
impl<M: Send> Sender<M> { pub fn send(&self, msg: M) -> Result<(), Closed<M>>; }

pub struct Published<T>;                    // Arc внутри, Clone
impl<T> Published<T> {
    pub fn new(value: T, waker: Waker) -> Self;
    pub fn set(&self, value: T);
    pub fn update(&self, f: impl FnOnce(&mut T));
    pub fn read<R>(&self, frame: &Frame, f: impl FnOnce(&T) -> R) -> R; // только UI
    pub fn peek<R>(&self, f: impl FnOnce(&T) -> R) -> R;               // любой поток
}

pub struct Interest;                        // «будить, только пока смотрят»
impl Interest {
    pub fn new(waker: Waker, coalesce: Duration) -> Self;
    pub fn observe<R>(&self, f: impl FnOnce() -> R) -> R; // UI: взвести, ЗАТЕМ читать
    pub fn notify(&self);                     // производитель: 1 раз, если взведено
}
```

**Слияние у отправителя (K6).** Один атомарный флаг `posted` на хост:
`wake`/`send`/`set` отправляют `PostMessage` (через `EventLoopProxy`) только на
переходе `false → true`; хост сбрасывает флаг **до** разбора очереди. Ранний срок
`wake_after` хранится в `AtomicU64` (min). `Sender` кладёт сообщение в собственную
очередь хоста, а не в канал winit. Миллион пробуждений → одно сообщение Win32: очередь
потока (лимит 10 000) не переполняется, `WM_CLOSE` не застревает за нашими событиями.

**Правила порядка (нет окна потерянного пробуждения):**
- `Published::set`: записать значение → `pending.swap(true)`; при `false` → `wake`.
- `Published::read`: **сначала** `pending.swap(false, AcqRel)`, **потом** читать. `set`
  между ними снова взведёт флаг и разбудит. `read` принимает `&Frame` — читать с
  потерей флага может только UI; другие потоки — `peek` (флаг не трогает).
- `Interest::observe`: взвести, **затем** выполнить `f` (чтение данных). Отдельного
  `arm()` нет — неправильный порядок невозможен.
- `Sender::send` после **решения** о выходе (до `on_exit`) → `Err(Closed(msg))`: флаг
  `closed` хоста. Гарантия доставки — только через подтверждение на уровне
  приложения (гонка «проверил → отправил» остаётся; VectRE уже так делает).

**Транспорт.** `wake` не знает winit: примитивы получают
`Arc<dyn Fn() + Send + Sync>` (одно posted-сообщение; вид пробуждения — «сейчас» / срок — хост забирает из `WakeState::take`); хост подставляет прокси, Harness — свои часы.

**Правило (в README):** состояние, которое меняет другой поток и показывает UI,
передаётся только через эти примитивы. Голый `Arc<Mutex<T>>` без пробуждения —
источник молча устаревшего UI (фаза загрузки Vectcore сегодня).

### 2.5 Рамка окна (`chrome`)

- `platform::win32`: тень (`DwmExtendFrameIntoClientArea -1`; выкл. при
  `transparent`), тёмный режим (`DWMWA_USE_IMMERSIVE_DARK_MODE`), скругление
  (`DWMWCP_ROUND`, на Win10 тихо игнорируется), `close_self` (`PostMessageW(WM_CLOSE)`).
- Виджеты на egui, без типов winit:
  - `chrome::title_bar(ui, frame, &TitleBar { title, icon, style })` — зона
    перетаскивания (двойной клик — развернуть), кнопки свернуть / развернуть / закрыть
    с анимированной подсветкой; команды пишет во `Frame`;
  - `chrome::resize_zones(ui, frame)` — края 6 pt, углы 14 pt, курсоры; выключено при
    развёрнутом окне; рамку брать из `ui.max_rect()` до панелей.
- `ChromeStyle` — цвета и размеры; `ChromeStyle::from_visuals(&Visuals)` по умолчанию.
  Мост из `egui-theme-kit` (флаг `host`) — отдельной задачей после v1.

### 2.6 Трей (`tray`, флаг `tray`)

- `TrayConfig { mode: Always | OnHide, tooltip, restore_label, quit_label }`; иконка —
  из `HostConfig::icon`. `Always` — VectRE (иконка с запуска), `OnHide` — E-NxT/Vectcore
  (создаётся при `hide_to_tray`, удаляется при восстановлении). Подписи меняются на
  лету: `WindowCtl::set_tray_labels` (локализация Vectcore).
- Обработчики `TrayIconEvent`/`MenuEvent` — `OnceCell` на процесс: хост ставит их
  **один раз в `Host::new`**, до создания любой иконки, с пересылкой в слот хоста.
  Внутри обработчика отбрасываются `Enter`/`Move`/`Leave` (наведение не будит цикл).
- События трея учитываются только в состоянии «окно в трее» (`OnHide`) или всегда
  (`Always`) — это заменяет «очистку очереди при показе» Vectcore (очереди больше нет).
- Восстановление — по **отпусканию** левой кнопки (`MouseButtonState::Up`); меню —
  правой; если иконку создать нельзя (киоск, RDP) — обычное сворачивание.
- «Показать» → `restore()`. «Выход» → `restore()` + `on_close_requested`
  (подтверждение должно быть видно).

## 3. Устройство крейта

```
egui-host/src/
  lib.rs            — #![cfg(windows)], реэкспорт API
  config.rs         — HostConfig, PacingConfig, GpuConfig, ChromeConfig, TrayConfig, Icon
  app.rs            — HostApp, CloseDecision
  ctl.rs            — WindowCtl, Frame, команды, слияние проходов (чистое + тесты)
  pacing.rs         — Pacer (перенос из E-NxT + hidden_deadline + Broken; тесты)
  wake.rs           — Waker, Sender, Published, Interest; транспорт-замыкание (тесты)
  host.rs           — Host, ApplicationHandler: события, расписание, кадр, выход
  render.rs         — wgpu: цепочка адаптеров, поверхность, ошибки, отрисовка (внутр.)
  chrome.rs         — title_bar, resize_zones, ChromeStyle
  tray.rs           — флаг "tray"
  platform/win32.rs — DWM, PostMessage, сабклассинг окна (сеанс, дисплей); единственный unsafe
  stats.rs          — HostStats
  testing.rs        — Harness (флаг "testing")
```

Граница модулей: `pacing`, `ctl`, `wake` не знают winit и wgpu и тестируются
отдельно. `render` не знает о приложении. `host` — единственный, кто знает всё.

## 4. Цикл и темп кадров

**`Pacer`** (как в E-NxT f743602, доработан):

| Presence | Пол между кадрами | Как определяется |
|---|---|---|
| `Focused` | ¾ интервала монитора | `refresh_rate_millihertz` текущего монитора, кламп 2–100 мс; перечитывается при смене монитора (`Moved`/`ScaleFactorChanged`, сравнение `MonitorHandle`) и на `WM_DISPLAYCHANGE` (сабклассинг окна) |
| `Background` | `max(background_interval, refresh)` | `PacingConfig` |
| `Hidden` | кадров нет | свёрнуто (`Resized(0,0)`), в трее, сеанс заблокирован (`WM_WTSSESSION_CHANGE`), дисплей выключен (`GUID_CONSOLE_DISPLAY_STATE`) |
| `Broken` | кадр только по событию окна | устойчивая ошибка поверхности (§5) |

- Сеанс и дисплей: `WTSRegisterSessionNotification` +
  `RegisterPowerSettingNotification` на HWND; сообщения ловит
  сабклассинг окна (`SetWindowSubclass`, `platform::win32::SysWatch`): `WM_POWERBROADCAST` и `WM_DISPLAYCHANGE` *отправляются* в оконную процедуру, поэтому `with_msg_hook` (только очередь `PeekMessage`) их не видит (ред. 3, ревью Т7). winit 0.30 на Windows `Occluded` не шлёт,
  а DX12 глотает `DXGI_STATUS_OCCLUDED` — без этого блокировка экрана не видна, а
  захват кадра на DX12 может блокироваться до 1 с.
- Запросы кадра во время `Hidden` запоминаются; при показе — один кадр (K3).
- **Отдельный `hidden_deadline`.** `wake_after` при скрытом окне ставит срок; по
  наступлению — `background()` (VectRE: прогресс, автосохранение логов).
- Слияние сроков: `min(существующий, новый)`, затем `max(…, last_paint + пол)`.
  Переполнение `now + delay` = простой (не «сейчас»): `request_repaint_after(MAX)`
  приходит как `MAX − predicted_dt`.
- После кадра: `repaint_delay` egui, либо `animation()`.
- Отравленное состояние (K8) — `Pacer` больше ничего не планирует.

**`predicted_dt`** = ожидаемый интервал кадра в текущем presence: `refresh` в фокусе,
`max(background_interval, refresh)` в фоне. Ставится один раз при смене presence в
`State::egui_input_mut()` (значение переносится между кадрами `RawInput::take`; 1/60 —
это `RawInput::default()`, egui-winit его не трогает). Так `stable_dt` и анимации egui
точны, а ранний на кадр будильник `request_repaint_after` остаётся замыслом egui (кадр
*выводится* к сроку). Обход Vectcore (обнуление + свой `dt`) не нужен. Для троттлингов
в коде приложения — `animation()` или README-правило: сравнивать с допуском
`predicted_dt`.

**Порядок пробуждения.** `user_event` (один на пачку, §2.4) → сбросить `posted` →
разобрать все сообщения (`on_message`) → если скрыто: пометить «нужен `background()`»;
иначе `Pacer::request`. `about_to_wait` → если нужен — `background()` **один раз** в
`Context::run_logic` (иначе repaint-callback egui перестаёт срабатывать без проходов) →
`take_due` → кадр → `WaitUntil(min(кадр, hidden_deadline))` / `Wait`.

**События окна.**
- `Resized(0,0)` → `Hidden`, без кадра. Иначе снять «свёрнуто»; если размер **отличен**
  от поверхности — `resize` + **кадр сразу** (модальный цикл ресайза Windows не
  обслуживает отложенный redraw); если тот же (восстановление) — `Pacer::request`, чтобы
  `Resized` и следующий `Focused(true)` слились в один кадр (K3).
- `RedrawRequested` → кадр (WM_PAINT от ОС или наш `request_redraw`).
- `Focused(b)` → presence.
- `CloseRequested` → `on_close_requested`.
- Остальное — кадр, только если egui-winit вернул `repaint`.

## 5. GPU и отрисовка (`render`)

- **Цепочка** (K9): DX12 на видеокарте → DX12 WARP (`force_fallback_adapter`: wgpu
  оставляет только `DeviceType::Cpu`). Переход на следующий уровень — и когда нет
  адаптера, и когда `request_device` не удался. `power` по умолчанию `LowPower`:
  `HighPerformance` будит дискретную видеокарту на ноутбуках Optimus (бьёт по K10 и
  батарее). Итог — `GpuInfo { backend, adapter, tier: Hardware | Warp, init: Duration }`
  и в лог.
- **Фичи зависимостей:** `egui-wgpu` с `default-features = false` (иначе тянет
  `wgpu/default` + webgl: vulkan, gles, metal); `wgpu` с `default-features = false,
  features = ["dx12", "wgsl"]`.
- **Поверхность:** линейный формат (egui кодирует sRGB сам), `AutoVsync`,
  `desired_maximum_frame_latency = 1`, MSAA нет.
- **Прозрачность (K12):** при `transparent` —
  `InstanceDescriptor.backend_options.dx12.presentation_system = DxgiFromVisual`
  (DirectComposition; обычная HWND-swapchain DX12 умеет только `Opaque`),
  `alpha_mode = PreMultiplied` (egui выдаёт premultiplied), тень DWM выключена.
- **Кадр:** **захват поверхности → ввод → `run_ui`** (catch_unwind) → команды →
  platform output → tessellate → `update_texture` → render → submit → free →
  `pre_present_notify` → present. Захват первым: ожидание vsync (latency waitable)
  происходит *до* снятия ввода (K7), а неудачный захват не стоит прохода UI.
- **`clear_color`** — `Color32` → `to_normalized_gamma_f32()` (поверхность не-sRGB:
  значение пишется как есть, как и у egui).
- **Ошибки поверхности — ни одного немедленного повтора, ни одного бесконечного:**
  - `Outdated`: размер 0 → `Hidden`; иначе перенастройка, повтор в следующий слот.
  - `Lost`: пересоздать поверхность; два `Lost` подряд — пересоздать устройство по
    цепочке (TDR, обновление драйвера).
  - `Timeout` / `Validation` / прочее: следующий слот.
  - Счётчик неудач подряд; после 3 — presence `Broken`: кадр только по событию окна
    (`Resized`, `Focused`, `RedrawRequested`), первый успех сбрасывает счётчик.
  - Дельты текстур применяются/освобождаются во всех ветках (в debug-сборке epaint
    паникует на непустом `TexturesDelta`).

## 6. Жизненный цикл окна

1. `Host::new`: event loop, прокси, обработчики трея; после создания окна — `SysWatch` (сабклассинг + уведомления), удаляется ДО окна.
2. `run`: окно создаётся **скрытым**, размером `config.size`, по центру монитора;
   DWM-атрибуты; регистрация уведомлений сеанса/дисплея.
3. GPU (цепочка §5), egui `Context` (`predicted_dt`), `egui_winit::State`.
4. `create(&CreationContext)` (catch_unwind → `HostError::Boot`); доставка сообщений,
   пришедших до `create`.
5. **Первый кадр — прямой вызов `paint()` в `resumed`**, не через `request_redraw`:
   невидимое окно на Windows `RedrawRequested` не получает (тот же обход в eframe,
   egui#5229). **Окно показывается после этой попытки при любом её исходе** (K11);
   кадр, не удавшийся до показа, планируется заново.
   `SW_SHOWMINIMIZED` (ярлык «Свёрнуто») даёт свёрнутое окно — штатно.
6. `WindowCtl::resize_to(size, center)` — переход заставка → основное окно с
   ограничением размером монитора минус поля (`compute_default_main_size`).
7. **Выход** (в `exiting`, пока цикл жив): скрыть окно → флаг `closed` у `Sender` →
   `on_exit` (catch_unwind; долгое сохранение VectRE не даёт «Не отвечает») → удалить
   трей (`TrayIcon` — `!Send`, только в главном потоке) → удалить renderer и
   поверхность (держит `Arc<Window>`) → `device.poll(wait)` → удалить устройство →
   удалить окно → `run` возвращает приложение.

Паника (K8): флаг `poisoned`; кадры прекращаются (последний остаётся на экране),
`Pacer` ничего не планирует; `CloseRequested` закрывает без `on_close_requested`;
`run` → `Err(Panicked { message, app })`.

## 7. Зависимости и линты

- `egui`, `egui-winit`, `egui-wgpu` = 0.36 (`egui-wgpu` без default features); `winit`
  = 0.30; `wgpu` = 30 (`dx12`, `wgsl`); `windows-sys` 0.61 (Dwm, WindowsAndMessaging,
  RemoteDesktop, Power); `raw-window-handle` 0.6; `pollster`; `tracing`; `ico`;
  `tray-icon` 0.25 без default features — опционально.
- Диапазоны совместимы с пинами VectRE (`=0.36.2`, `=0.30.13`, `=30.0.1`).
- Флаги: `tray` (по умолчанию вкл.), `testing`, `prof` (метки кадра и зоны `prof-core`
  вокруг ui / tessellate / gpu).
- **Линты.** Workspace запрещает `unsafe` (`forbid`), который нельзя ослабить
  атрибутом. `egui-host` не наследует `[lints] workspace = true`, а повторяет таблицу
  с `unsafe_code = "deny"`; `#[allow(unsafe_code)]` — только в `platform/win32.rs`, у
  каждого блока `// SAFETY:`.

## 8. Статистика (`HostStats`)

`frames`, `wakes`, `posted` (сообщений Win32), `timer_wakes` (холостые
пробуждения: сработал срок `WaitUntil`, а кадра и запуска `background` не было — ruling 14),
`skipped` (ошибки поверхности), `background_runs`, фазы последнего кадра
(`acquire`, `ui`, `tessellate`, `gpu`), `presence`, `refresh`. Нужна HUD-ам и тестам
K1–K6, K13.

## 9. README и MIGRATION

- `egui-host/README.md` — назначение, быстрый старт, правило примитивов пробуждения,
  замер CPU (PowerShell, `Process.CPU` за 10 с для фокуса / фона / свёрнуто).
- `egui-host/MIGRATION.md` — «было → стало» для E-NxT, VectRE, Vectcore (§12).

## 10. Тесты и замеры

**Модульные (без окна):**
- `pacing`: сценарии E-NxT; `animation()`; пол `Background`; смена монитора;
  переполнение срока = простой; `hidden_deadline`; `Broken`; отравление.
- `ctl`: слияние проходов, последняя команда каждого вида, липкий `exit`, перевод
  `ViewportCommand`.
- `wake`: 1 000 000 `wake()` → 1 posted до сброса; `Published` — гонка «set между swap и
  чтением» будит снова; `peek` флаг не трогает; `Interest::observe` — без `observe` 0,
  с ним ровно 1; `Sender` после решения о выходе → `Err(Closed)`; сообщения до `run`
  доставляются после `create`.

**Harness (флаг `testing`).** Настоящий `HostApp` через `Pacer`, `wake` и
`egui::Context` на **виртуальных часах**, без окна и GPU: подать события, сдвинуть
время, получить кадры, пробуждения, `background_runs`. Детерминированно покрывает K1,
K3, K5, K6. Интеграционный стенд VectRE (`harness.rs`: пул, MCP, реальное время) он не
заменяет — тот лишь переводит свою парковку 20 мс на `Waker`.

**С окном (`#[ignore]`, ручной запуск):**
- `idle_window_paints_nothing`: 10 с простоя → `stats.frames` не растёт (K1).
- `examples/demo.rs` — рамка, трей, анимация, `Published` с потоком 1 кГц,
  прозрачный режим.
- `examples/startup.rs` — K10/K11: время до окна, до первого кадра, уровень GPU;
  печать `STARTUP phase=… ms=…`. Тот же замер — на машине пользователя рядом с
  Vectcore (glow).
- Ручная проверка K2 (блокировка Win+L, свёрнуто, трей) и K12 (прозрачность на WARP:
  `force_fallback_adapter`).

## 11. Не проверено (проверить при реализации)

| Допущение | Как проверить |
|---|---|
| vsync (`Fifo`) блокирует на окне без рамки | Vectcore видел обратное. Пол ¾ интервала обязателен; замер частоты при анимации (K4) |
| Окно в фокусе, но полностью закрыто другим — Windows не сообщает | принято: при анимации рисует впустую; без анимации — 0 кадров |
| Показ после первой попытки кадра убирает мигание | `examples/startup.rs` визуально + время до окна |
| WARP работает в RDP и ВМ без 3D | запуск под RDP; `GpuInfo::tier` в логе |
| `DxgiFromVisual` + `PreMultiplied` даёт прозрачность и на WARP | `examples/demo.rs --transparent` с `force_fallback_adapter` |
| Уведомления сеанса/дисплея доходят через сабклассинг окна | Win+L и выключение дисплея в демо; `presence` в HUD |
| wgpu холодный старт ≈ 3× glow (замер Vectcore); `LowPower` помогает | K10; если не догоним — §1 «glow» |

## 12. Переход потребителей (после v1, отдельными задачами)

1. **E-NxT** (мы): `shell/src/{event_loop,gpu,tray,pacing}.rs` и `chrome/` уходят в
   `egui-host`; `App` — `HostApp`; лицензия и логи получают `Waker`/`Sender` из
   `Host::new` до окна; движок — `Sender`; консоль — `Interest`. Приёмка: K1–K3 замером
   CPU, все тесты shell зелёные.
2. **VectRE** (агент VectRE): то же + `background()` вместо `tick_hidden` (250 мс →
   `wake_after`), пересылка второго экземпляра — `Sender` до окна, `WindowCtl::restore`
   из `on_message`; `harness.rs` паркуется на `Waker`.
3. **Vectcore** (агент Vectcore): уход с eframe/glow после K10; `transparent` для
   скруглённой подложки; `Published` для фазы загрузки; `ViewportCommand` заголовка
   работают как есть; удаление `vendor/eframe`, обнуления `predicted_dt` и 500 мс опроса
   трея.
