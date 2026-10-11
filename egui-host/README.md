# egui-host

Общий **Windows-хост для egui 0.36**: событийный цикл winit, темп кадров,
отрисовка на wgpu (DX12 → WARP), окно без системных декораций с рамкой
(`chrome`), трей и пробуждение UI из любых потоков. Крейт заменяет у
приложений собственные `event_loop.rs` / `gpu.rs` / `tray.rs` / `pacing.rs` /
`chrome/` (E-NxT, VectRE) и `eframe` (Vectcore).

Только Windows (`#![cfg(windows)]`). Edition 2024, Rust 1.99+.

Главная идея: **простой стоит 0 кадров и 0 пробуждений**. Хост ничего не
опрашивает и не держит таймеров «сердцебиения»: кадр рисуется, только если его
кто-то запросил (ввод, анимация, пробуждение из потока, срок `wake_after`).

## Зачем: критерии K1–K14

«Авто» — доказано автоматическим тестом (`tests/` или модульным);
«ручной» — замер или проверка на живом окне (профилирование `demo`,
`startup`, ручная проверка на машине).

| № | Сценарий | Требование | Чем доказано |
|---|----------|-----------|--------------|
| K1 | Простой в фокусе / в фоне | 0 кадров, 0 пробуждений по таймеру | авто: `idle_focused_and_background_paint_nothing` (Harness); `idle_window_paints_nothing` (настоящее окно, `#[ignore]`-стенд); ручной: замер CPU `demo --scenario idle` |
| K2 | Свёрнуто / в трее / сеанс заблокирован / дисплей выключен | 0 кадров; сообщения и фон — только по пробуждению или сроку приложения | авто: `minimized_paints_nothing_but_handles_messages`, `hidden_wake_after_runs_background_on_time`; ручной: Win+L, выключение дисплея, трей |
| K3 | Восстановление из свёрнутого | ровно 1 кадр | авто: `restore_paints_exactly_once` (в т. ч. свёртка «как у Windows») |
| K4 | Анимация в фокусе | частота монитора (≥ 95 % от refresh) | ручной: `demo --scenario anim`, `frames / run_s` против `refresh_us` |
| K5 | Анимация в фоне | не чаще `1 / background_interval` (30 к/с) | авто: `background_animation_is_capped` |
| K6 | Поток публикует 1000 раз/с | ≤ 1 кадр на интервал; ≤ 1 posted-сообщение до обработки; последнее значение на экране | авто: `publisher_at_1khz_costs_at_most_one_frame_per_interval`, тесты `wake`; ручной: `demo --scenario data` |
| K7 | Ввод → кадр | одна смена кадра (`desired_maximum_frame_latency = 1`) | по построению (`render`); ручной замер задержки |
| K8 | Паника в `ui` / `on_message` / `background` | процесс жив, кадры прекращены, выход без подтверждения | авто: `panic_in_ui_stops_painting`, `message_panic_poisons_everything`, `background_panic_with_unknown_payload`, `device_lost_panic_poisons` (`tests`-модуль `driver.rs`) |
| K9 | Нет GPU / RDP / ВМ без 3D | окно открывается (DX12 → WARP), иначе `Err`, не паника | авто: порядок цепочки адаптеров (`tier_order`); ручной: RDP, ВМ |
| K10 | Холодный старт | фазы замерены | ручной: `examples/startup.rs` |
| K11 | Окно при старте | показывается, даже если первый кадр не удался | авто: `start_hidden_is_not_shown_after_first_paint` (решение `show_after_first_paint` в `host.rs`: окно показывается после первой попытки кадра при любом её исходе, кроме «спрятано в трей» и «выход»); отдельно `exit_from_first_ui_draws_one_frame` (`#[ignore]`-стенд с окном) доказывает только, что выход из первого кадра рисует ровно один кадр; ручной: `startup --shown` |
| K12 | Прозрачное окно | скруглённая подложка поверх прозрачного фона на DX12 и WARP | ручной: `demo --transparent` |
| K13 | Устойчивая ошибка поверхности / потеря устройства | не крутит кадры: восстановление или парковка до события окна | авто: `device_lost_after_two_timeouts_recreates_instead_of_breaking`, `successful_acquire_clears_the_recreation_budget` (`render.rs`, эскалация `SurfaceHealth`); `broken_ignores_requests_until_cleared`, `hidden_wins_over_broken` (`pacing.rs`); ручной: реальная потеря устройства |
| K14 | Доступность (feature `accesskit`) | Narrator/UIA видит дерево egui; действия UIA доходят до виджетов; скрытое окно не просыпается ради запросов; запрос действия, пока окно не рисует (скрыто, трей, свёрнуто), в egui не передаётся (иначе выполнился бы после показа против изменившегося интерфейса) | авто: `accesskit_reaction_follows_eframe` (`host.rs`, реакция как у `on_accesskit_window_event` eframe); ручной: Narrator (Win+Ctrl+Enter) читает кнопки демо, `--features accesskit` |

## Быстрый старт

```rust,no_run
use egui_host::{Frame, Host, HostApp, HostConfig, Published};

struct App {
    status: Published<String>, // пишет фоновый поток, читает UI
}

impl HostApp for App {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let text = self.status.read(frame, |s| s.clone());
        ui.label(text);
    }
}

fn main() -> Result<(), String> {
    let host = Host::<()>::new().map_err(|e| e.to_string())?;
    let waker = host.waker(); // раздаётся потокам до создания окна
    let _tx = host.sender(); // сообщения в `HostApp::on_message`

    let config = HostConfig::new("Моё приложение");
    host.run(config, move |_cc| App {
        status: Published::new("готово".into(), waker),
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}
```

`Host::new` вызывается один раз за процесс (второй вызов —
`HostError::AlreadyRan`). `create` получает `CreationContext` (контекст egui,
`waker`, `sender`, `gpu`, `hwnd()`), когда окно и GPU уже готовы, но первый
кадр ещё не нарисован; сообщения, отправленные до этого, доставляются сразу
после `create`. `run` возвращает `Box<A>` — приложение после `on_exit`. С момента возврата из `create` хост держит приложение в `Box` и не перекладывает по стеку, поэтому размер `A` не зависит от стека (в debug-сборке крупный `A` легко съедает мегабайт стека главного потока на копиях). Один-два экземпляра остаются в кадре вашего `create` (он возвращает `A` по значению) и ещё столько же в кадре замыкания хоста вокруг вызова `create` под `catch_unwind` (слот возврата и аргумент `Box::new`): это временные копии на время вызова, не более. Больше сотен килобайт держите в `Box` внутри самого `A`. `HostError::Panicked { app }` несёт `Option<Box<A>>`.

`create` **не может вернуть ошибку** (как и у eframe, но без `Result`): паника в
нём — это `HostError::Panicked { app: None }`, не `Boot` (приложения
нет, но это не «нет окна/GPU»: запасной режим без окна тут не подходит).
Если инициализация приложения может не
удаться (разбор конфигурации, лицензия), `create` возвращает приложение в
состоянии ошибки, а `ui` показывает её пользователю.

Контракт `HostApp` (все методы вызываются в потоке цикла, никогда параллельно):

| Метод | Когда |
|-------|-------|
| `ui(ui, frame)` | кадр; для скрытого окна не вызывается |
| `on_message(msg, win)` | на каждое сообщение `Sender`, по порядку, в т. ч. при скрытом окне |
| `background(ctx, win)` | пока окно не рисует (скрыто / рендер сломан): по пробуждению и по `wake_after` |
| `animation() -> Option<Duration>` | после каждого кадра: период непрерывной анимации |
| `on_close_requested(win)` | `Close` или `Pending` (подтверждённый выход — `WindowCtl::exit`) |
| `on_presence(presence, win)` | присутствие сменилось (`Focused` / `Background` / `Hidden` / `Broken`): один вызов на смену, до следующего кадра, `background()` и доставки сообщений; смены между двумя проходами цикла сливаются, возврат к прежнему значению не вызывается; начальное присутствие не сообщается. Остановить опрос при `Hidden`, возобновить при показе |
| `on_volume(change, win)` | том (логический диск) появился, исчезает или исчез (`VolumeChange { kind: Arrived / RemovePending / RemoveCancelled / Removed, drives, network }`): один вызов на каждое сообщение системы, по порядку, без слияния, до кадра, `background()` и сообщений (после `on_presence`), в т. ч. при скрытом окне. Подробности и границы — «Тома и устройства» ниже |
| `on_device_lost(ctx)` | устройство GPU пересоздано: заново создать свои `TextureHandle` |
| `on_exit()` | последний вызов |

Паника в любом методе отравляет хост: кадры не рисуются, фон не запускается,
закрытие проходит без вопроса, `run` возвращает `HostError::Panicked`.

## Правило пробуждения

Любое изменение данных, которое должен увидеть UI, обязано разбудить цикл.
**Никогда не делиться состоянием через голый `Arc<Mutex<T>>` без пробуждения:**
хост спит и не увидит изменения.

| Примитив | Для чего |
|----------|----------|
| `ctx.request_repaint()` / `request_repaint_after(d)` из **любого потока** | хост ставит обратный вызов egui (`set_request_repaint_callback`) до `create`: запрос корневого окна из потока, не являющегося потоком цикла, будит цикл как `Waker::wake()` (при `d > 0` — как `wake_after(d)`, дальше продолжение планирует `repaint_delay` egui). Запросы из потока цикла **внутри прохода egui** (`ui`, `background`) обратный вызов игнорирует: срок хост читает из результата прохода. Запрос из потока цикла вне прохода (`on_message`, `animation`, `on_exit`) идёт обычным путём (`wake` / `wake_after`). Пока окно не рисует (скрыто, `Broken`), после кода приложения хост гоняет пустые проходы egui (не кадры и не `background`), чтобы egui не отфильтровал следующие запросы потоков. Сливается с остальными пробуждениями (K6). Менять код приложения не нужно; **свой** `set_request_repaint_callback` ставить нельзя — он заменит хостовый |
| `Waker` | `wake()` — кадр как можно скорее; `wake_after(d)` — не позже чем через `d` (из нескольких сроков остаётся ближайший). Дёшево клонируется, `Send + Sync` |
| `Sender<M>` | сообщения в `HostApp::on_message`; `Err(Closed(msg))` возвращается с момента **решения** о выходе (до `on_exit`). Гонка «проверил → отправил» остаётся: параллельный `send` может вернуть `Ok`, а сообщение так и не будет доставлено; гарантированная доставка — только через подтверждение на уровне приложения |
| `Published<T>` | значение, которое поток публикует для UI: `set` / `update` будят цикл, только если с прошлого чтения значение ещё не объявлено (иначе пробуждение уже в очереди); `peek` — чтение без пробуждения, `read(frame, ..)` — чтение внутри кадра |
| `Interest` | наблюдатели часто меняющихся данных (логи, консоль): будит, только пока кто-то смотрит, и не чаще раза за `coalesce` |

Слияние: сколько бы раз ни вызвали `wake`, `send` или `set`, пока цикл не
обработал предыдущее, в очередь Win32 попадает **одно** сообщение (K6).

Порядок, который нельзя нарушать (на нём держится «не потеряно ни одно
пробуждение»):

- **`Published::read` снимает флаг «ждёт чтения» ДО чтения.** Запись, пришедшая
  между ними, снова разбудит цикл. Поэтому `read` принимает `&Frame`: так
  читать можно только в кадре; из других потоков — `peek`.
- **`Interest::observe` взводит интерес ДО чтения данных.** Первый `notify`
  после `observe` будит цикл (через `coalesce`), следующие — нет, пока не
  будет нового `observe`. Без наблюдателя `notify` ничего не делает.
- **`Interest::disarm()`** снимает взведение (консоль закрыли): следующий
  `notify` не будит цикл, пока нет нового `observe`. Порядок: `disarm` ничего
  не читает, поэтому ему хватает `Release`-записи без `SeqCst`-забора;
  `notify`, уже увидевший взведение, разбудит цикл один раз зря, а `notify`
  после возврата `disarm` (в happens-before) молчит.
- **Производитель: СНАЧАЛА записать данные, ПОТОМ `notify()`** (для
  `Published` запись и пробуждение делает сам `set` / `update`).
- Повторный вход (`set` внутри `peek` / `read` / `update`) — взаимная
  блокировка.

## Темп кадров

Кадр планирует `Pacer`; он решает только, как скоро кадр может состояться.

| Presence | Темп |
|----------|------|
| `Focused` | частота монитора; реальный темп задаёт vsync (`Fifo`), пол хоста — ¾ интервала обновления |
| `Background` (видимо, без фокуса) | не чаще `max(background_interval, refresh)`; по умолчанию `background_interval` = 33.3 мс (~30 к/с) |
| `Hidden` | кадров нет: свёрнуто, в трее, сеанс заблокирован, дисплей выключен. Запросы запоминаются, при показе рисуется один кадр. Ввод пользователя (`KeyboardInput`, `MouseInput`, `CursorMoved`) и `Focused(true)` снимают «заблокирован / дисплей выключен» (см. «Известные ограничения») |
| `Broken` | кадров нет: рендер неисправен (только у видимого окна); кадр — по событию окна (`Resized`, `Focused`, `RedrawRequested`) сразу, а также по **данным**: пробуждение при `Broken` запускает попытку восстановления (лестница сбоев заново, кадр `Retry`) не чаще отката 1, 2, 4, 8, 16, 30, 30 … с. Данные в окне отката не теряются: попытка наступит по сроку (`WaitUntil`, не опрос). Удачный захват сбрасывает откат. Без данных цикл спит |

Приоритет: **`Hidden` выше `Broken`** (свёрнутое окно со сломанной
поверхностью не рисует в любом случае, а `background()` обязан работать).

Простой (egui сообщил `repaint_delay == MAX`, `animation()` вернул `None`)
паркуется в любом состоянии. Отложенные сроки (`wake_after`,
`request_repaint_after` egui) подчиняются полу кадра: видимое окно получает
кадр в срок, но не чаще пола.

**Темп привязан к расписанию.** Кадр, выданный по сроку, отсчитывает следующий
пол от этого срока, а не от фактического начала кадра: задержка пробуждения и
погрешность таймера не копятся (в фоне держится 30 к/с, а не ~26). Опоздание на
интервал и больше (длинная пауза) привязывает отсчёт заново к текущему моменту,
пачки догоняющих кадров нет. Кадр без срока (ввод, `RedrawRequested`) привязан
к своему началу.

**`wake_after` переживает сворачивание:** срок, поставленный при видимом окне,
сработает и у скрытого (как `background()`), а срок, оставшийся в будущем к
моменту показа, станет кадром. **Фон при скрытом окне полом кадров не
ограничен:** `background()` запускается ровно в срок, частоту выбирает
приложение (`wake_after` в каждом `background()` будет крутить фон часто, но
кадры при этом не рисуются).

`predicted_dt` egui хост выставляет сам: `refresh` в фокусе,
`max(background_interval, refresh)` в фоне. Так `stable_dt` и анимации egui
точны; обнулять `predicted_dt` и считать свой `dt` (обход Vectcore) не нужно.

## Троттлинги в коде приложения

- Непрерывную анимацию объявляйте через `HostApp::animation()`
  (`Some(Duration::ZERO)` — «как можно чаще, с учётом пола»), а не через
  `ctx.request_repaint()` в каждом кадре.
- Разовые отложенные задачи — `Waker::wake_after`.
- Будильник egui (`request_repaint_after`) срабатывает на кадр раньше: egui
  вычитает `predicted_dt`, кадр выводится к сроку. Собственные троттлинги
  (`if now - last < interval`) сравнивайте **с допуском порядка
  `predicted_dt`**, иначе кадр по будильнику увидит «ещё рано» и перерисовка
  уйдёт в пустую задержку на целый интервал.

## Окно без декораций (`chrome`)

Модуль `egui_host::chrome` только рисует и ставит команды во `Frame`; к окну
ОС он не прикасается.

- `chrome::title_bar(ui, frame, &TitleBar { title, icon, style })` — полоса
  заголовка: иконка, название, кнопки «свернуть / развернуть / закрыть»;
  перетаскивание и двойной клик по пустой части.
- `chrome::resize_zones(ui, frame, window_rect, &style)` — зоны изменения
  размера по краям и углам.
- `ChromeStyle::from_visuals(&ctx.style().visuals)` — стиль из визуала egui
  (высота 28, кнопка 46, край 6, угол 14); поля публичны.

Порядок вызова: `title_bar` — в начале кадра, **`resize_zones` — после всего
остального содержимого** (курсор ставится через `set_cursor_icon`, побеждает
последняя запись). Если заголовок кладётся в `Panel::top`, контейнеру нужен
`Frame::NONE`, иначе вокруг полосы появится двухцветный край. Кнопка
«свернуть» делает то, что задаёт `TitleBar::minimize`: `MinimizeAction::Minimize`
(по умолчанию — `minimize()`) или `MinimizeAction::HideToTray` (`hide_to_tray()`;
без трея хост сворачивает окно обычным способом). Так E-NxT, у которого
«свернуть» прячет в трей, не нуждается в перехвате кнопки.

`ChromeConfig` (`shadow`, `dark_mode`, `round_corners`) настраивает тень,
тёмный режим и скругление рамки средствами DWM.

## Прозрачное окно

`HostConfig::transparent(true)`: swapchain создаётся через **DirectComposition**
(`DxgiFromVisual`, `PreMultiplied`), и под UI можно рисовать скруглённую
подложку поверх прозрачного фона (K12). Системная тень DWM у прозрачного окна
**не включается** (`chrome.shadow` игнорируется) — тень, если нужна, рисует
приложение. Если `PreMultiplied` не поддержан, окно остаётся непрозрачным
(одно предупреждение в журнале). Откат можно обнаружить: `GpuInfo::transparent`
(`CreationContext::gpu`, `WindowCtl::gpu()`) — `true` только если окно
действительно компонуется с премультиплицированной альфой. При `false`
приложение, например, перестаёт рисовать скруглённые углы подложки поверх
чёрного. Цвет очистки кадра — `clear_color`.

## Трей

```rust,ignore
let config = HostConfig::new("App")
    .tray(TrayConfig::new(TrayMode::OnHide, "Моё приложение"));
```

- `TrayMode::Always` — значок виден всегда; `OnHide` — только пока окно
  спрятано командой `hide_to_tray()`.
- Меню: «Показать» / «Выход» (подписи — `TrayConfig` или `set_tray_labels`).
  События меню с чужими id отбрасываются.
- «Выход» по умолчанию (`quit_confirms: true`) восстанавливает окно и
  спрашивает `on_close_requested`. `TrayConfig::quit_confirms(false)` — выход
  сразу, без показа окна и без `on_close_requested` (`on_exit` вызывается,
  порядок выхода обычный). При `false` «Выход» срабатывает и при открытом
  подтверждении закрытия (`Pending`): подтверждение отбрасывается, `on_exit`
  вызывается.
- **Хост владеет процессными обработчиками** `TrayIconEvent` и `MenuEvent`
  (`OnceCell` в `tray-icon` / `muda`). Приложение **не должно** ставить свои
  обработчики, опрашивать `receiver()` и создавать собственные значки и меню
  `muda` до `Host::new`. Весь свой код трея нужно удалить (см. MIGRATION.md).
- **Проба регистрации.** `TrayIcon::new` не сообщает, что оболочка не приняла
  значок (например, Explorer ещё не запущен), поэтому в момент решения о
  скрытии хост делает `NIM_MODIFY` (`set_tooltip`). `OnHide` при неудаче
  значок отбрасывает, и окно сворачивается обычным образом (иначе оно стало
  бы недостижимым); `Always` значок оставляет, он появится вместе с оболочкой.
- Сворачивание **безрамочного** окна распознаётся по `is_minimized`: Windows
  присылает `Resized(160×28)`, а не `(0, 0)`.
- Фича `tray` включена по умолчанию.

## GPU

Цепочка: DX12 на аппаратном адаптере → DX12 WARP (`GpuConfig::allow_warp`);
иначе `HostError::Boot`, не паника. `GpuPower::LowPower` по умолчанию (не
будит дискретную карту ноутбука и не раздувает холодный старт);
`HighPerformance` — по запросу. Выбранный адаптер — `GpuInfo { backend,
adapter, tier, init, prewarm_ms, transparent }` (`#[non_exhaustive]`) в `CreationContext::gpu` и `WindowCtl::gpu()`.

**Холодный старт (12f).** GPU поднимается с `Host::new`, в рабочем потоке
`egui-host-gpu`: instance, первое перечисление адаптеров (оно платит за загрузку
драйвера и пробное `D3D12CreateDevice`), затем, когда `Host::run` сообщит
`GpuConfig` и прозрачность, выбор адаптера, устройство и рендерер egui. Всё, что
приложение делает между `new` и `run` (и создание окна), идёт параллельно.
`run` ждёт готовый GPU одним блокирующим `join`, опроса нет. Если прогрев не
удался или его адаптер не показывает в окно, хост строит GPU обычным путём:
цепочка «аппаратный → WARP» не меняется.

- **Цифры холодного старта (RTX 3060, драйвер уже в кеше).** Загрузка
  драйвера и перечисление адаптеров — около 210 мс; устройство, очередь и
  рендерер egui — около 70 мс. `Host::new` перекрывает с подготовкой
  приложения только первую часть (перечисление); `Host::with_gpu` перекрывает и
  вторую (устройство и рендерер). На холодном драйвере (первый запуск после
  загрузки системы) цифры больше. Выигрыш виден лишь тогда, когда у приложения
  между созданием хоста и `run` есть своя работа сопоставимой длины.
- `GpuInfo::init` — время ожидания GPU от вызова `Host::run` до готовой
  поверхности, на любом пути (в том числе при откате с прогрева). Отсчёт идёт
  до создания окна (около 10 мс), поэтому с версиями до 12f число
  не сравнимо один в один.
- **`Host::with_gpu(gpu, transparent)` (12j).** `new` успевает до `run` лишь
  загрузить драйвер и перечислить адаптеры (около 210 мс): устройство и очередь
  (около 70 мс) ждут `GpuConfig` и прозрачность из `run`. `with_gpu` получает их
  заранее и строит всё сразу: instance (с `DxgiFromVisual` для прозрачного окна),
  адаптер, устройство, очередь и рендерер egui для формата `WARM_FORMAT`
  (при другом формате поверхности рендерер строится заново). Выигрыш зависит от
  длительности собственной работы приложения между созданием хоста и `run`
  (вся цепочка около 280 мс на RTX 3060): **до ~210 мс выигрыша нет** (`new`
  успевает не хуже); **между ~210 и ~280 мс перекрытие частичное**; **от ~280 мс
  полное** (замер: 300 мс подготовки дали `gpu_init` 13 мс). Медианы замеров при
  0/100/200 мс определяются шумом, не различием путей (замеры в
  `task-12j-report.md`). `prewarm_ms` переживает пересоздание устройства
  (это длительность прогрева при запуске). `run` берёт прогрев, только если
  `config.gpu` и `config.transparent` совпали с переданными; иначе прогрев
  отбрасывается (ограниченное ожидание потока, запись в debug-журнал), GPU
  строится обычным путём. `GpuInfo::init` ждёт только остаток (прогрев,
  закончившийся раньше `run`, даёт около 0), а `GpuInfo::prewarm_ms` — честная
  собственная длительность прогрева. `startup --shown --with-gpu
  --pre-delay-ms=N` сравнивает пути.
- `Host` лучше создавать **после** ранних выходов (`--help`, проверка
  аргументов): до `run` он держит по одному пробному `ID3D12Device` на адаптер
  (иначе драйвер выгрузился бы). Отброшенный без `run` `Host` один раз
  дожидается рабочего потока (сотни мс на холодном драйвере), чтобы выход из
  процесса не застал драйвер посреди инициализации.
- **Бюджет дескрипторов.** `max_non_sampler_bindings` уменьшен до 65 536:
  wgpu-hal заводит по нему shader-visible кучу (около 32 Б на дескриптор:
  2 МБ вместо 32 МБ). Расходуется по одному дескриптору на каждую живую
  текстуру egui плюс привязки `Shape::Callback`. При исчерпании wgpu пишет в
  `log` «Unable to allocate descriptors», отвечает OutOfMemory и теряет
  устройство (пересоздание, затем `Broken`). Хост предупреждает
  (`tracing::warn!`) один раз на 80% бюджета и при потере устройства
  с такой причиной пишет `tracing::error!` с подсказкой.
- Диагностика: `EGUI_HOST_FORCE_WARP=1` пропускает аппаратный адаптер (при
  `allow_warp`) и проверяет путь отката; хост пишет `tracing::warn!` один раз.
  Пока переменная задана, отказ WARP — ошибка `Boot` без повтора на железе, в
  том числе при пересоздании устройства.

Захват кадра идёт до прохода UI; порядок конца кадра — `submit → free →
present`. Потеря устройства всегда пересоздаёт устройство; атлас шрифтов egui
хост восстанавливает сам и вызывает `HostApp::on_device_lost(ctx)` —
приложение заново создаёт свои `TextureHandle` и ресурсы paint-callback'ов.
Повторные пересоздания без успеха (> 2 подряд) переводят окно в `Broken`;
счётчик сбрасывается внешним событием окна, **выводящим из `Broken`**
(`Focused(true)`, `Resized`, чужой `RedrawRequested`): в здоровом окне поток
`Resized` лестницу восстановления не обнуляет. Если пересоздание устройства не
удалось, устройство остаётся «мёртвым»: каждая следующая неудача захвата сразу
ведёт к новому `RecreateDevice` (в пределах того же бюджета), а не к
повторам на негодном устройстве.

## Когда снимается ввод

Ввод снимается и `run_ui` выполняется ДО ожидания vsync (захват поверхности
идёт только для кадров, которые будут показаны). Это обычный цикл «ввод →
отрисовка → показ» (eframe, цикл dear-imgui на DX11) и цена того, что
неизменные кадры вообще не доходят до GPU: захват без показа на DX12 съедает
слот waitable-объекта. Ввод показанного кадра может быть старше не больше чем
на время ожидания vsync (до одного интервала монитора). После неизменного
прохода пол следующего — полный интервал монитора (после показанного — ¾), так
что поток неизменных кадров не обгоняет монитор. Худший случай по вводу после
неизменного прохода: ввод ждёт не больше чем refresh/4 дольше обычного (пол
был ¾, стал 1); от начала последнего прохода до следующего — не больше одного
интервала монитора.

## Диагностика: `HostStats`

`WindowCtl::stats()` / `Harness::stats()`:

| Поле | Смысл |
|------|-------|
| `frames` | проходов UI (кадров построено). Инвариант: `frames == presents + unchanged + skipped` (каждый проход попадает ровно в одну корзину; `skipped` — кадр не показан из-за ошибки поверхности или отсутствия рендера; кадр `Harness` считается показанным) |
| `presents` | кадров показано на экране (GPU-работа выполнена, `present` вызван) |
| `unchanged` | проходов, пропущенных как неотличимых от уже показанного кадра: ни тесселяции, ни буферов, ни `submit`, ни `present`. Платформенный вывод, команды, расписание, причины и статистика обработаны как у обычного кадра. Кадр с `Shape::Callback`, непустой `TexturesDelta`, другим `pixels_per_point`/размером/цветом очистки/параметрами тесселяции egui (сглаживание и т. п.), первый кадр и кадр после показа/ресайза/пересоздания поверхности или устройства/`Occluded`/сбоя не пропускаются никогда («сомнение — рисовать») |
| `drawn` | последний проход дошёл до GPU; `false` у неизменного кадра: его `acquire`/`tessellate`/`gpu` равны нулю и в среднее по ним не входят |
| `frames_by_cause: FrameCauses` | кадры по причине, **определённой в момент срабатывания срока** (`input`, `wake`, `egui_repaint`, `animation`, `os_redraw`, `resize`, `focus`, `show`, `retry`, `other`); сумма равна `frames`. Если кадр запрошен несколькими причинами (включая принудительную `os_redraw`), побеждает сильнейшая: `show > resize > focus > input > os_redraw > wake > retry > animation > egui_repaint > other` |
| `events` | событий окна winit, кроме `RedrawRequested`. Растёт, когда окно кто-то трогает (в т. ч. курсор над окном) — кадры по таким событиям законны |
| `wakes` | пачек пробуждений обработано |
| `posted` | сообщений Win32 отправлено (из-за слияния их на порядки меньше числа `wake()`) |
| `timer_wakes` | **холостые** пробуждения по сроку: срок сработал, а кадра и фоновой работы не было. В простое должно быть 0 |
| `skipped` | проходов, не доведённых до показа: ошибка поверхности (захват или `present`) либо отсутствие рендера; входит в инвариант `frames` |
| `background_runs` | запусков `background()` |
| `acquire` / `ui` / `tessellate` / `gpu` | фазы последнего кадра |
| `first_frame: PhaseTimes` | фазы самого первого кадра (сборка атласа шрифтов делает его в разы дороже). Среднее и максимум по фазам считайте **без него**: `demo` пропускает первый кадр и первый кадр после пересоздания устройства (`phases_outlier == true` для последнего кадра) и печатает первый отдельно (`first_ui_us`, `first_tess_us`, `first_gpu_us`) |
| `presence`, `refresh` | текущее присутствие, период обновления монитора |

## Тома и устройства (`on_volume`)

Хост ловит `WM_DEVICECHANGE` в подклассе окна (`platform/win32.rs`) и отдаёт
приложению изменения **томов**; приёмник подкласса только записывает событие и
будит цикл, хук идёт на следующем проходе — события, как и всё остальное,
без опроса и без таймеров.

Что доставляется (по документации Microsoft):

| Событие системы | `VolumeKind` | Приходит без регистрации |
|-----------------|--------------|--------------------------|
| `DBT_DEVICEARRIVAL` (`DBT_DEVTYP_VOLUME`) | `Arrived` | да: окна верхнего уровня получают рассылку томов сами |
| `DBT_DEVICEREMOVECOMPLETE` | `Removed` | да |
| `DBT_DEVICEQUERYREMOVE`, `DBT_DEVICEREMOVEPENDING` | `RemovePending` | **не обещано** для тома (см. ниже) |
| `DBT_DEVICEQUERYREMOVEFAILED` | `RemoveCancelled` | **не обещано** для тома |

- `RemovePending` объединяет `DBT_DEVICEQUERYREMOVE` (запрос, отменяемый:
  дальше возможен `RemoveCancelled`) и `DBT_DEVICEREMOVEPENDING` (окончательный):
  по значению их не различить. После `RemovePending` может прийти
  `RemoveCancelled` или `Removed`; `Removed` бывает и без него (система вправе
  снять устройство без запроса). `VolumeChange` и `VolumeKind` —
  `#[non_exhaustive]`: в `match` нужна ветка `_`, в тестах — `VolumeChange::new`.
- `drives` — буквы из `dbcv_unitmask` (одно сообщение может нести несколько);
  сообщение с пустой маской хост пропускает (документация не обещает, что
  том без буквы вообще рассылается).
- `network == true` — `DBTF_NET`: сетевой диск. Microsoft: сообщения о
  сетевых дисках шлются, когда подключение пропадает или появляется из-за
  **аппаратного** события, а не при каждой команде `net use`.
- Носители (CD/DVD) — `DBTF_MEDIA` — для окон в удалённом сеансе не приходят
  (только активный сеанс консоли). Отдельного поля нет: смена носителя тоже
  `Arrived`/`Removed` с теми же буквами.
- Одно событие может прийти несколько раз («несколько подсистем могут
  независимо слать сообщения для томов»): хук должен быть идемпотентным.
- **Синхронного ответа у хука нет.** Запрос съёма (`DBT_DEVICEQUERYREMOVE`)
  обрабатывается в оконной процедуре: хост отвечает «согласен» сразу (если
  цепочка подклассов сама не отказала) и не ждёт хук, который идёт на следующем
  проходе цикла. Закрывать дескрипторы «по запросу» из `on_volume` поэтому
  нельзя: к моменту хука запрос уже решён. Документированный путь для
  дескрипторов — `RegisterDeviceNotification(DBT_DEVTYP_HANDLE)` на
  собственный дескриптор приложения (событие `DBT_DEVICEQUERYREMOVE` приходит
  именно по такой регистрации, а «Windows может снять устройство и без него»);
  хост этого **не делает** (вне объёма). Следствие для приложений: не держите
  каталоги съёмных/сетевых томов открытыми дольше нужного (наблюдатель
  `ReadDirectoryChangesW` держит дескриптор) либо закрывайте его по `Removed`
  и открывайте заново по `Arrived`.
- Системное сообщение нужно обработать быстро (требование Microsoft); хост
  ничего не блокирует: решение откладывается циклу.
- Тесты приложения: `testing::Harness::volume_change(change)`; изменения
  доставляются на ближайшем `advance`, каждое отдельно, в порядке вызовов.

## Известные ограничения

- **Состояние дисплея и RDP.** Скрытие «дисплей выключен» берётся из
  `GUID_SESSION_DISPLAY_STATUS` (`RegisterPowerSettingNotification`, Windows 8+):
  по документации Microsoft это дисплей **сеанса приложения**, и «все
  приложения интерактивного сеанса должны использовать именно его» (консольный
  `GUID_CONSOLE_DISPLAY_STATE` описывает монитор консоли; до 12h хост слушал
  его и гасил ради RDP фильтром по сеансу консоли). Значения: 0 — выключен
  (скрытие), 1 — включён, 2 — затемнён (окно видно, кадры продолжаются).
  Фильтра по консоли/RDP больше нет (`ProcessIdToSessionId`,
  `WTSGetActiveConsoleSessionId`, `SM_REMOTESESSION` убраны). **Ручная проверка
  поведения в RDP не выполнялась**: опора — документация, а не эксперимент.
  Блокировка/разблокировка — `WTS_SESSION_LOCK/UNLOCK`;
  `WTS_CONSOLE_CONNECT`/`WTS_REMOTE_CONNECT` сбрасывают устаревшее «дисплей
  выключен». Самокоррекция: когда цикл засыпает после пробуждения (`Waker`,
  `Sender`, `Published`, `Interest`, запрос из потока) при сеансе, считающемся
  **заблокированным**, хост сверяет блокировку с системой
  (`WTSQuerySessionInformationW(WTSSessionInfoEx)`) и снимает скрытие, если оно
  ложное (кадр показа). **Не чаще раза в секунду**: при быстром источнике на
  заблокированном сеансе запросов не тысячи. Пропущенная сверка оставляет один
  фоновый срок (`request_background`), так что единичное событие не оставит
  ложное скрытие; срок разбудит цикл один раз и запустит `background()`. Без
  периодических таймеров. Скрытие одним выключенным дисплеем не сверяется:
  состояние дисплея нельзя запросить, и перерегистрация ради текущего значения вне
  подключения сеанса не
  делается (документация не обещает уведомления при регистрации); от
  пропущенного `DisplayOn` остаётся защита вводом (`KeyboardInput`,
  `MouseInput`, `CursorMoved`, `Focused(true)`). Каждое пробуждение при реально
  заблокированном сеансе стоит одного запроса к менеджеру сеансов.
  **Остаточный случай:** ложное скрытие по дисплею (`DisplayOff` после
  подключения сеанса либо потерянный `DisplayOn`) снимается только вводом.
  Смягчение «в меру возможного»: на `WTS_CONSOLE_CONNECT`/`WTS_REMOTE_CONNECT`
  хост заново регистрирует `GUID_SESSION_DISPLAY_STATUS` (событийно, без
  таймеров); Windows обычно присылает текущее значение сразу после регистрации,
  но это **наблюдаемое поведение, а не гарантия документации**.
  `WTS_REMOTE_DISCONNECT` не обрабатывается: восстановление идёт через
  `Broken` и `WM_PAINT` ОС при переподключении.
- Кадр по `Resized` рисуется сразу, поэтому на каждый размер приходится
  дополнительный кадр; `Occluded` засчитывается как сбой поверхности (DX12 его
  не сообщает).

## `demo` как инструмент профилирования

```text
cargo run -p egui-host --release --all-features --example demo -- [опции]
  --scenario <idle|anim|anim-every|data|table|interactive>   (по умолчанию interactive)
  --seconds <N>          выйти само через N секунд
  --transparent          прозрачное окно со скруглённой подложкой
  --tray                 трей (TrayMode::OnHide)
  --minimize-after <S>   свернуть окно на S-й секунде
  --tray-after <S>       спрятать в трей на S-й секунде
  --restore-after <S>    восстановить окно на S-й секунде
  --no-panel             без панели статистики
  --prof <FILE>          записать профиль prof-core в FILE (только с `--features prof`)
```

`--prof` без `--features prof` отвергается с ошибкой. С ним демо ставит
профайлер prof-core (фоновый коллектор, запись в файл `.prof`, футер пишется
перед выходом) и аллокатор `prof-alloc`, так что в записи есть счётчики
аллокаций по кадрам. Зоны кадра: `input`, `acquire`, `ui`, `platform_output`,
`tessellate`, `gpu` (внутри — `textures`, `buffers`, `encode`, `submit`,
`present`), в цикле — `wake` и `background`. Разбор: `prof stats FILE`
(`prof-cli` из useful-lib); имена `textures` и `platform_output` встречаются
дважды (разные места вызова), складывайте по имени. Зона `acquire` в записи
относится к ПРЕДЫДУЩЕМУ кадру: метка кадра ставится после захвата текстуры
(неудачный захват кадра не создаёт), а в prof-core нет зон с явными
временными метками, чтобы приписать её своему кадру.

```text
cargo run -p egui-host --example demo --release --features prof -- --scenario anim --seconds 5 --prof a.prof
prof stats a.prof
```

Сценарии: `idle` (ничего не меняется), `anim` (непрерывная анимация),
`anim-every` (`animation()` с периодом 100 мс), `data` (поток публикует
счётчик через `Published` раз в миллисекунду), `table` (поток пополняет
кольцо строк через `Published`, ~200 строк/с), `interactive` (панель с
переключателями). На stdout, в машинном виде:

- `DEMO pid=.. scenario=.. backend=.. tier=.. adapter=.. init_ms=..` — при старте;
- `ACTION t_ms=.. act=.. presence=..` — каждое сценарное действие;
- `STATS status=ok scenario=.. frames=.. presents=.. unchanged=.. cause_*=.. timer_wakes=.. hidden_ms=..
  frames_while_hidden=.. run_s=.. ...` — при выходе: поля `HostStats`, причины
  кадров, фазы (последнее / среднее / максимальное значение без первого
  кадра, `first_*_us` отдельно), частоты публикаций.

`examples/startup.rs` печатает `STARTUP phase=create|first_frame|shown ms=..`
и выходит из первого кадра (`--shown` измеряет и показ окна, `--with-gpu` строит хост через
`Host::with_gpu`, `--pre-delay-ms=N` имитирует подготовку приложения до `run`).

### Замер CPU

CPU снаружи по PID (он печатается в строке `DEMO`), без `unsafe` в примере:

```powershell
$p = Get-Process <exe>; $a = $p.CPU; Start-Sleep 10; $p.Refresh(); "{0:N2}% CPU" -f (($p.CPU - $a) / 10 / [Environment]::ProcessorCount * 100)
```

Замеряйте три состояния: в фокусе, в фоне (без фокуса), свёрнуто / в трее.
Ожидание: ≈ 0 % в простое и при скрытом окне.

## Тесты

- `cargo test -p egui-host --all-features` — модульные тесты (`pacing`, `ctl`,
  `wake`, `render`, `tray`, `config`) и Harness-тесты на виртуальных часах.
  Тесты с настоящим окном (`tests/window.rs`, `tests/exit_first.rs`) помечены
  `#[ignore]` и этой командой **не запускаются**.
- Фича `accesskit` (по умолчанию выключена) подключает UI Automation через AccessKit: включайте в приложении, которому нужна доступность (K14).
- Фича `testing` открывает `egui_host::testing::Harness`: настоящий `HostApp`
  через `Pacer`, `wake` и `egui::Context` на виртуальных часах, без окна и GPU
  (`advance`, `input`, `set_focused`, `minimize_like_windows`,
  `restore_same_size`, `stats`).
- Тесты с настоящим окном помечены `#[ignore]` и запускаются вручную:
  `cargo test -p egui-host --all-features --test window -- --ignored --test-threads=1`
  и `cargo test -p egui-host --all-features --test exit_first -- --ignored --test-threads=1`.
- Ручные проверки (Win+L, выключение дисплея, RDP, `--transparent` на WARP)
  требуют живого окна.

## Window metadata in background logic

`background` and empty repaint-gate rearming receive current native window
metadata (`raw.focused` and viewport info), including changes since the last
UI frame. Pending keyboard, text and viewport events stay with the backend
for the next UI frame. As defined by egui `run_logic`, other `InputState`
values and editor state still describe the last UI pass; use `raw.focused`
or `WindowCtl::focused()` for current native focus during background work.
The testing Harness starts focused and reproduces focus loss and same-size
restore in both `Frame` and the next UI input. These headless checks do not
replace native DPI, IME, RDP or session-restoration tests.

## Numeric and shutdown boundaries

An unrepresentable background frame floor, such as `Duration::MAX`, parks
future painting after the last frame. It never becomes an immediate retry.
An absolute deferred deadline remains available when focus restores a
representable floor. Background application deadlines remain separate.

Closing or dropping the message receiver releases accepted but undelivered
payloads even if external `Sender` clones survive. Concurrent delivery at
shutdown still requires application acknowledgements; a rejected send
returns ownership in `Closed<M>`. The live queue has no payload cap or
backpressure policy: producers must bound outstanding work themselves.

`ChromeStyle::normalized()` keeps ordinary values and colors; nonfinite
values use defaults, negative values become zero. Sizes are capped at 4096
points, hover fade at 10 seconds and hover zoom at 16. Drawing additionally
fits system buttons, icons and resize zones to their available geometry.
Resize uses the initiating primary press position; cursor hover uses the
latest position separately.
System buttons retain logical focus across native blur but ignore the
unfocused Enter/Space fake click; independent pointer and AccessKit clicks
remain valid.
Modified or repeated Enter/Space does not activate the focused button;
these input events remain available to other handlers.

The [H01–H04 modernization report](docs/MODERNIZATION-2026-10-08.md)
records compiled RED/GREEN and restored-stub evidence. Its idle/wake checks
use virtual time and logical counters, and do not claim CPU/RSS measurements
or native DPI/IME certification.

## Не цели

- Не кроссплатформенный хост: только Windows.
- Нет glow-бэкенда и eframe-совместимого API.
- Одно главное окно: нескольких окон и viewport'ов нет.
- Нет собственного таймера «сердцебиения» и опроса: кто хочет периодичность,
  просит её через `animation()` / `wake_after`.
- Не обходит ограничение Windows: окно в фокусе, но полностью закрытое другим,
  ОС не сообщает — при анимации оно рисует впустую (без анимации — 0 кадров).
- Не рисует тень прозрачного окна и не владеет содержимым подложки.

## WARP rendering cost

The software adapter retains the previous image and rasterizes a conservative
damage rectangle when only part of the UI changes. It redraws all overlapping
layers inside that rectangle, then copies the complete retained image to the
swapchain. Swapchain contents are never assumed to survive Present.
Shaders, dithering, resolution and frame pacing remain unchanged. Hardware
adapters continue using the direct rendering path. This requires surface
`COPY_DST` support and uses two additional four-byte-per-pixel textures.

Texture changes, callbacks, changed shape counts or clips, custom tessellation,
uncertain bounds and changes to the frame key require a full redraw.
Invalidation, resize and recovery release the retained textures. The benefit
depends on the changed area; continuously changing the entire window still
costs a full software render. Native measurements and the exact pixel oracle:
[validation](../egui-docking/docs/validation/dock-host-20261011/README.md).

## Native dialog ownership

CreationContext::native_window() returns a cloneable owned window handle
implementing HasWindowHandle and HasDisplayHandle. Keep it alive while a
worker displays a parented native dialog; release it when the worker stops.

## Optional system font fallback

Enable `system-fonts` explicitly (`default = ["tray"]` is unchanged):

```toml
egui-host = { path = "../egui-custom-mods/egui-host", default-features = false, features = ["system-fonts"] }
```

Without this feature the `fonts` module and its optional `skrifa` parser are
absent from the host dependency graph. The host never installs or loads system
fonts automatically.

`fonts::SystemFontFallbacks::load()` prepares a bounded Windows font set before
the event loop (or on a worker). Call `.install(ctx)` once after installing
application and icon fonts. It appends fonts to Proportional and Monospace;
primary fonts, theme metrics and custom named/icon families stay intact.
No OS-wide changes, downloads or font redistribution take place.

The loader checks regular face 0 in known installed TTF/TTC files using cmap
and scalable outlines, and adds another face only for missing probe characters.
Han, Kana and Hangul are checked separately through `fonts::CJK_PROBE`.
Limits: 24 MiB per file, 64 MiB retained, 128 MiB read per call. Invalid,
missing, oversized and noncontributing candidates appear in `FontFallbackReport`;
`missing` is the exact unsatisfied probe, not a claim of all-Unicode coverage.
Applications can use `load_from_directory` for packaged files/tests. Full
`Context::set_fonts` replaces the definitions and requires reinstalling fallback.
Font coverage does not imply IME support or complex-script shaping.

```rust,no_run
# #[cfg(feature = "system-fonts")]
# {
let fallback = egui_host::fonts::SystemFontFallbacks::load();
// Set the application's fonts before this call.
let ctx = egui::Context::default();
let report = fallback.install(&ctx);
if !report.missing.is_empty() {
    eprintln!("Missing system font coverage: {}", report.missing);
}
# }
```

## Display quality and localized chrome

Focused frame pacing follows the current monitor refresh rate (10–1000 Hz),
with presentation synchronized by the backend. Background pacing has a separate
configurable interval. No timer runs just to produce idle frames. Monitor moves,
display mode changes and DPI events update the corresponding host state.
Fractional DPI remains floating point until physical clipping/pixel snapping;
WARP damage is compared byte for byte with a full render, including live scale
changes. This verifies rendering logic, not every physical monitor or driver.

Use `chrome::title_bar_with_labels` and borrowed `chrome::ChromeLabels` for
application-language accessibility names. The existing `title_bar` still uses
Russian defaults and keeps the same button IDs, commands and focus behavior:

```rust
let labels = egui_host::chrome::ChromeLabels {
    minimize: "Minimize", maximize: "Maximize",
    restore: "Restore", close: "Close window",
};
// Pass &labels to title_bar_with_labels(ui, frame, &bar, &labels).
```

Architecture, consumer integration and the limits of native validation:
[display audit](../docs/HOST-DISPLAY-AUDIT-2026-10-11.md).

## Fair message delivery

Lossless `Sender` commands preserve FIFO ordering. A wake delivers up to 256
messages, with a cooperative budget of the smaller of one quarter of the monitor
interval and 2 ms. Unprocessed messages remain ahead of newer publications and
rearm the event loop. Shutdown releases the entire tail even with live senders.
An individual callback cannot be preempted, so keep `on_message` short.

Use `Published` for latest progress/state snapshots and `UiInterest` for worker
interest, rather than queueing every intermediate snapshot as a command. The
lossless queue is not a bounded-memory transport; the delivery budget protects
turn length, not producer admission.

WARP clips shapes before tessellation so epaint coarse culling can avoid geometry
outside damage. Full damage renders directly into the saved texture and copies
once to the surface; partial damage uses the scratch texture and preserves all
intersecting layers. The final native oracle retains exact pixel equivalence.
