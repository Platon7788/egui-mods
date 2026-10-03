# Переход на egui-host

Пути ниже — относительно корня репозитория потребителя (`E-NxT/`, `VectRE/`,
`Vectcore/`); номера строк не указаны намеренно. Общие правила для всех трёх
приложений:

- **Удалить свой код трея.** `egui-host` владеет процессными обработчиками
  `TrayIconEvent` и `MenuEvent` (`OnceCell` в `tray-icon` / `muda`): второй
  `set_event_handler` или опрос `receiver()` конфликтует с ним (чужое событие
  до установки фиксирует обработчик как `None`). Значки и меню `muda` до
  `Host::new` не создавать. Трей настраивается `HostConfig::tray(TrayConfig)`,
  события приходят как «показать» / «выйти» без участия приложения.
- **Удалить свой цикл событий, темп кадров, GPU и рамку:** их заменяют `Host`,
  `Pacer` внутри хоста, `render` внутри хоста и модуль `egui_host::chrome`.
- Любая передача данных из потока в UI — через `Waker` / `Sender` /
  `Published` / `Interest`, **не через голый `Arc<Mutex<T>>`** (см. README,
  «Правило пробуждения»).
- `Host::run` возвращает `Result<Box<A>, HostError<A>>`, `Panicked { app: Option<Box<A>> }`: приложение лежит в `Box` с выхода из `create`. Было `Result<A, ..>`: `*app` вернёт значение, если оно нужно по значению (для крупного `A` лучше не разыменовывать).
- Приложение реализует `HostApp`; `Host::new()` — один раз, до создания окна,
  чтобы `waker()` и `sender()` можно было раздать потокам заранее.
- После перехода — замер CPU (README, «Замер CPU») для фокуса, фона и
  свёрнутого окна: ожидание ≈ 0 % в простое.

---

## E-NxT

| Было | Стало |
|------|-------|
| `crates/shell/src/event_loop.rs` (цикл winit, `UserEvent`) | `Host::new` + `Host::run(config, create)` |
| `crates/shell/src/gpu.rs` (wgpu, выбор адаптера) | внутри хоста: DX12 → WARP, `GpuConfig` (`LowPower` по умолчанию), `GpuInfo` в `CreationContext::gpu` |
| `crates/shell/src/pacing.rs` (Focused / Background / Hidden) | внутри хоста: `Pacer`; тот же набор presence + `Broken`, `HostApp::animation()` |
| `crates/shell/src/tray.rs` (`set_event_handler`, значок) | `HostConfig::tray(TrayConfig)`; код трея удалить |
| `crates/shell/src/chrome/` (`titlebar.rs`, `resize.rs`, `win32.rs`) | `egui_host::chrome::{title_bar, resize_zones, ChromeStyle}`, `ChromeConfig` для DWM |
| `App` | `impl HostApp for App` (`ui`, `on_message`, `background`, `animation`, `on_close_requested`, `on_exit`) |
| `UserEvent::Repaint` из лицензии / движка (`event_loop.rs`) | `Waker::wake()` для «перерисуй»; данные — `Sender<Msg>` → `on_message` |
| `LogRing::arm_wake` (`crates/shell/src/logs.rs`, `console.rs`) | `Interest::observe` в кадре консоли + `Interest::notify` после записи в кольцо (данные — до `notify`) |
| ручная пересылка команд окну (свернуть / развернуть / показать) | `WindowCtl` / `Frame` (`minimize`, `restore`, `hide_to_tray`, `begin_drag`, `begin_resize`, `toggle_maximize`) |
| `ctx.set_request_repaint_callback` (`shell/event_loop.rs`) и `ctx.request_repaint()` из потоков (`process_icons.rs`) | callback удалить: хост ставит свой до `create`. Вызовы `ctx.request_repaint()` из потоков **продолжают работать без изменений** |
| кнопка «свернуть» заголовка прячет окно в трей (`shell/event_loop.rs`) | `TitleBar { minimize: MinimizeAction::HideToTray, .. }` (без трея хост сворачивает обычным способом) |
| заставка (splash): `ExitDecision::Immediate` для закрытия заставки, `Pending` для главного окна | заставка — `CloseDecision::Close`; главное окно возвращает `CloseDecision::Pending` и подтверждает выход сам: `WindowCtl::exit()` |

Чек-лист E-NxT:

- [ ] трей: «Выход» завершает работу сразу — `TrayConfig::new(..).quit_confirms(false)`
      (по умолчанию окно восстанавливается и спрашивает `on_close_requested`);
- [ ] удалить `set_event_handler`-код из `crates/shell/src/tray.rs` и всё,
      что читает события трея;
- [ ] удалить `event_loop.rs`, `gpu.rs`, `pacing.rs`, `chrome/`;
- [ ] `Host::new()` в самом начале `main`; лицензия, логи, движок получают
      `Waker` / `Sender` оттуда;
- [ ] консоль: `Interest` вместо `arm_wake`; запись данных строго до `notify()`;
- [ ] убрать `set_request_repaint_callback`; `ctx.request_repaint()` из потоков
      (`process_icons.rs`) переписывать не нужно;
- [ ] заголовок: `TitleBar { minimize: MinimizeAction::HideToTray, .. }` вместо
      перехвата кнопки «свернуть»;
- [ ] заставка: `ExitDecision::Immediate` → `CloseDecision::Close`, главное окно —
      `CloseDecision::Pending` + `exit()`;
- [ ] монитор процессов: `HostApp::on_presence(Presence::Hidden, ..)` — отправить
      `StopProcessMonitor`, на `Focused`/`Background` — `StartProcessMonitor`
      (раньше монитор работал и скрытым, будя `background()` на каждую дельту);
- [ ] начальное присутствие хуком не сообщается: монитор читает
      `ctl.presence()` при первом вызове хука или кадре;
- [ ] папки игр (`notify` / `ReadDirectoryChangesW`): `HostApp::on_volume` —
      на `VolumeKind::Arrived` (USB, сетевой диск вернулся; `change.drives`,
      `change.network`) заново поставить слежение за папками на этих буквах;
      на `Removed` — снять наблюдателей (дескриптор каталога держит том).
      Синхронного ответа на «безопасное извлечение» хук не даёт (запрос съёма
      тома хост подтверждает сразу, без хука): чтобы Windows не писала
      «устройство занято», приложению нужна собственная регистрация
      `RegisterDeviceNotification(DBT_DEVTYP_HANDLE)` на свои дескрипторы или
      короткоживущие дескрипторы; хост это не берёт. Хук идемпотентный: одно
      событие может прийти повторно;
- [ ] консоль закрыта — `Interest::disarm()` (следующая строка лога не будит цикл);
- [ ] заголовок и зоны ресайза — `chrome::title_bar` в начале кадра и
      `chrome::resize_zones` после остального содержимого; контейнер заголовка
      с `Frame::NONE`.

Заметка: текущий темп кадров E-NxT (коммит `f743602`) распознаёт сворачивание
только по `Resized(0, 0)`, а безрамочное окно Windows сворачивает в
`Resized(160×28)` — такое окно считается видимым и крутит кадры. Хост
определяет свёртку через `is_minimized`; ошибка исчезает с переходом.

---

## VectRE

| Было | Стало |
|------|-------|
| `crates/vect-ui/src/event_loop.rs`, `event_loop/host.rs` | `Host::run`; `UserEvent` исчезает |
| `crates/vect-ui/src/gpu.rs` | внутри хоста (`GpuConfig`, `GpuInfo`) |
| `crates/vect-ui/src/chrome/` | `egui_host::chrome` |
| `crates/vect-ui/src/tray.rs` (свои обработчики событий) | `HostConfig::tray(TrayConfig)`; код трея удалить |
| `tick_hidden` + `HIDDEN_TICK` (опрос раз в 250 мс при скрытом окне) | `HostApp::background()` + `Waker::wake_after(d)`: фон просыпается ровно по сроку, кадры не рисуются |
| `UserEvent::Forward` (пересылка запуска второго экземпляра) | `Sender<Forwarded>` (создаётся в `Host::new` до окна, отдаётся модулю `single_instance`); обработка — `HostApp::on_message` |
| `restore_window` | `WindowCtl::restore()` (и `show()` / `focus()`) прямо в `on_message` |
| `set_request_repaint_callback` (`event_loop/host.rs`) и `ctx.request_repaint()` из потоков (`dialogs.rs`, `project_hub/probe.rs`, поток шрифтов-замен) | callback удалить: хост ставит свой до `create`. Вызовы из потоков **продолжают работать без изменений** |
| `SURFACE_RETRY` | убрать: ошибки поверхности и повторы ведёт хост (`SurfaceHealth`, `Broken`) |
| `crates/vect-ui/src/harness.rs` (парковка 20 мс) | парковаться на `Waker` (`wake` / `wake_after`) вместо таймера |
| ответы MCP-хоста (`crates/vect-ui/src/mcp_host/link.rs`) в UI | `Sender<Msg>` / `Published<T>` |

Чек-лист VectRE:

- [ ] удалить обработчики и опрос трея в `crates/vect-ui/src/tray.rs`;
- [ ] удалить собственные цикл событий, темп кадров, GPU, рамку;
- [ ] `tick_hidden` / `HIDDEN_TICK` → `background()` с `wake_after`
      (помните: фон скрытого окна полом кадров не ограничен — выбирайте период
      сами);
- [ ] второй экземпляр: `Sender<Forwarded>` до окна; `restore` — в `on_message`
      (`on_message` вызывается и при скрытом окне);
- [ ] убрать `SURFACE_RETRY`;
- [ ] убрать `set_request_repaint_callback` (`event_loop/host.rs`); вызовы
      `ctx.request_repaint()` в `dialogs.rs`, `project_hub/probe.rs` и потоке
      шрифтов-замен менять не нужно;
- [ ] `harness.rs` — на `Waker`;
- [ ] «удалить нечего» проверить поиском: `set_event_handler`, `receiver()`
      не должны остаться нигде в приложении.

---

## Vectcore

| Было | Стало |
|------|-------|
| `eframe::run_native` (`crates/launcher-shell/src/lib.rs`) | `Host::new()` + `Host::run(HostConfig, create)`; рекомендуемый вызов `Host::with_gpu(gpu, transparent)` вместо `new` (те же `gpu`/`transparent`, что в `HostConfig`); польза зависит от работы до `run`, см. порог в чек-листе |
| `raw_input_hook` с `predicted_dt = 0.0` (`lib.rs`) | убрать: хост выставляет `predicted_dt` сам (`refresh` в фокусе, `max(background_interval, refresh)` в фоне) |
| `Cadence::decide(focused, occluded, minimized)` (`crates/launcher-shell/src/pacing.rs`) | убрать: темп задаёт `Pacer` по presence; анимация — `HostApp::animation()` |
| `Tray::poll` / `receiver()` (`crates/launcher-shell/src/tray.rs`) + `request_repaint_after(500 мс)` | убрать вместе: хост получает события трея без опроса и таймеров |
| `Mutex<Phase>` (фаза загрузки, `crates/launcher-core/src/drive.rs`) | остаётся: `launcher-core` безголовый (без egui и без `egui-host`), его типов хоста не знает. Вместо `Published<Phase>` хук `Driver::set_notify`: оболочка отдаёт драйверу замыкание `move \|\| waker.wake()` (`wake_on_publish` в `launcher-shell`), `Publisher` зовёт его после записи данных (новая фаза, смена `Status`, счётчики байт не чаще 4 раз в секунду). Окно просыпается только по публикации |
| текстуры скина (эмблема), загруженные в egui | `HostApp::on_device_lost`: `skin.forget_textures()`, следующий кадр загрузит их заново |
| `set_request_repaint_callback` (`lib.rs`) и `ctx.request_repaint()` из потоков | callback удалить: хост ставит свой до `create`; вызовы из потоков **продолжают работать без изменений** |
| `ViewportCommand` заголовка (`lib.rs`: `ctx.send_viewport_cmd`) | продолжает работать как есть: хост переводит команды (`Visible`, `Minimized`, `Maximized`, `Close`, `StartDrag`, …) в `WindowCtl`; не поддержанные пишутся в журнал на уровне debug |
| `with_transparent(true)` | `HostConfig::transparent(true)` (DirectComposition; тень DWM не включается) |
| `vendor/eframe` | **удалён** (Vectcore, коммит `9a84a6a`): `eframe`, glow, `[patch.crates-io]`, `examples/bare.rs`, зависимости `tray-icon` и `Win32_Graphics_Dwm`. Холодный старт K10 хуже glow: окно показывается на ~107 мс позже (медианы `shown_ms` в безопасном режиме: glow 182.7, wgpu 290.2; RTX 3060, DX12, `with_gpu`; создание устройства D3D12 в драйвере). Владелец принял разрыв |

Чек-лист Vectcore:

- [ ] удалить опрос `receiver()` в `crates/launcher-shell/src/tray.rs`
      (`OnceCell` обработчики принадлежат хосту) и 500 мс-пробуждение;
- [ ] удалить `raw_input_hook` (`predicted_dt = 0`), `Cadence`, свой `dt`;
- [ ] `launcher-core` остаётся безголовым: `Mutex<Phase>` не заменять на
      `Published<Phase>`, а подключить `Driver::set_notify` к `Waker` хоста
      (`driver.set_notify(Arc::new(move || waker.wake()))` до `run`); ручные
      пробуждения UI из потоков удалить;
- [ ] **не будить скрытое окно данными, которые `background()` не потребляет.**
      Каждая публикация при `Hidden` вызывает `background()` (кадров нет, но цикл
      просыпается): счётчики загрузки и прочее, что нужно только на экране,
      не должны давать `wake` в трей; пробуждение только для того, что читает
      `background()` (ответ повышенной установки, запрос закрытия);
- [x] `ui`: первой строкой `profiling::finish_frame!();` (feature `profile`;
      граница кадра иначе не отмечается: хост кадры не размечает за приложение).
      Уже сделано в Vectcore;
- [ ] `animation()`: период по закешированному `Presence` (30 Гц в фокусе, 1 Гц в
      фоне, `None` скрытому), `on_presence` обновляет кеш; начальное значение
      `Presence::Focused`, кеш обновляется и из `frame.presence()`;
- [ ] `on_device_lost`: `skin.forget_textures()`;
- [x] доступность: feature `accesskit` у `egui-host` (Narrator/UIA; скрытое окно
      ради запросов не просыпается). Уже включена в Vectcore (features
      workspace `["tray", "accesskit"]`);
- [ ] `Host::with_gpu(gpu, transparent)` вместо `Host::new()` — рекомендуемый
      вызов (внедряется в финальном раунде Vectcore; `gpu`/`transparent`
      обязаны совпасть с `HostConfig`). Порог пользы по работе до `run`
      (чтение конфигурации, подготовка скина, сеть): **до ~210 мс выигрыша нет;
      между ~210 и ~280 мс перекрытие частичное; от ~280 мс полное** (замер:
      300 мс дали `gpu_init` 13 мс). Медианы при 0/100/200 мс определяются
      шумом;
- [ ] паника в `create` теперь `HostError::Panicked { app: None }`, а не `Boot`:
      `ShellError::NoWindow` для неё не подходит (хост не должен идти в режим
      без окна, как при ошибке цикла или GPU);
- [ ] когда `GpuInfo::transparent` false (откат на непрозрачное окно), рисовать
      квадратную подложку вместо скруглённых углов поверх чёрного; значение
      может смениться после пересоздания устройства, поэтому читать его в каждом
      кадре (`frame.gpu().transparent`; в тестах `Harness::set_gpu_info(GpuInfo::for_test(..))`);
- [ ] прозрачность: после `run` смотреть `GpuInfo::transparent` — `false`
      значит откат на непрозрачное окно, скруглённую подложку не рисовать;
- [ ] убрать `set_request_repaint_callback` (`lib.rs`); `ctx.request_repaint()`
      из потоков остаётся как есть;
- [ ] заголовок на `ViewportCommand` не переписывать;
- [ ] `with_transparent` → `HostConfig::transparent`; подложку со скруглением
      рисовать самому;
- [ ] счётчик скорости загрузки считать по **реальному** времени между кадрами
      (`Instant`), не по `unstable_dt.min(0.1)`: при 1 кадре/с в фоне
      заниженный `dt` завышает скорость в 10 раз; разрыв дольше самого
      медленного такта (скрытое окно) сбрасывает счётчик и прошлый итог;
- [x] до удаления `vendor/eframe` — замер K10 рядом с glow на той же машине
      (сделан, разрыв принят владельцем; см. строку про `vendor/eframe`).
