# Переход на egui-host

E-NxT и Vectcore уже работают на `egui-host`; осталось перевести VectRE.
Пути ниже — относительно корня `VectRE/`; номера строк не указаны намеренно.
Общие правила:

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
- `Host::run` возвращает `Result<Box<A>, HostError<A>>`, `Panicked { app: Option<Box<A>> }`: приложение лежит в `Box` с выхода из `create`. `*app` вернёт значение, если оно нужно по значению (для крупного `A` лучше не разыменовывать).
- Приложение реализует `HostApp`; `Host::new()` — один раз, до создания окна,
  чтобы `waker()` и `sender()` можно было раздать потокам заранее.
- Паника в `create` — `HostError::Panicked { app: None }`, не `Boot`: режим
  «без окна» для неё не подходит.
- `ctx.send_viewport_cmd(..)` заголовка переписывать не нужно: хост переводит
  поддержанные команды в `WindowCtl` (README, «Команды окна»).
- После перехода — замер CPU (README, «Замер CPU») для фокуса, фона и
  свёрнутого окна: ожидание ≈ 0 % в простое.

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
- [ ] заголовок и зоны ресайза — `chrome::title_bar` в начале кадра и
      `chrome::resize_zones` после остального содержимого; контейнер заголовка
      с `Frame::NONE`; подписи кнопок для AccessKit — `TitleBar::labels`;
- [ ] «удалить нечего» проверить поиском: `set_event_handler`, `receiver()`
      не должны остаться нигде в приложении.
