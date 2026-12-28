# Changelog

## Не выпущено

- Знак «восстановить» отличим от «развернуть»: полоса вверху не тоньше 3 pt (была около 2, при 100 % сливалась с контуром).
- Зоны переноса заголовка больше не останавливают Tab: безымянных остановок на пустоте нет.
- Зависимости обновлены 27.12.2026: egui/epaint/emath, egui-winit, egui-wgpu и egui_system_font_provider 0.38.1 (нижняя граница: `=0.38.0` у потребителя больше не подходит); tray-icon 0.29 (muda 0.22.3). windows-sys по-прежнему 0.61.2 — та же версия, что у egui-winit 0.38, tray-icon и muda. Публичный API не менялся.

- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (egui-winit/egui-wgpu/egui_system_font_provider 0.38; fontique 0.13 и skrifa 0.49 — те же, что у egui_system_font_provider/epaint 0.38), tray-icon 0.27 (muda 0.22: обработчик `MenuEvent` — `Arc<dyn Fn>` в заменяемом `Mutex`; чужой `MenuEvent::set_event_handler` молча заменит обработчик хоста — README, MIGRATION), pollster 1.0.3. windows-sys остаётся 0.61.2 — та же версия, что у egui-winit/eframe 0.38, tray-icon 0.27 и muda 0.22: 0.101 дал бы потребителю вторую копию windows-sys/windows-link (`cargo deny`, `multiple-versions = "deny"`). Пример `demo` — `ColorImage::resolution()`/`pixels()` (поля стали приватными).
- `TrayConfig::icon(Icon)` / поле `icon: Option<Icon>`: отдельная иконка трея, по умолчанию прежняя иконка окна. `WindowCtl::set_tray_icon(Icon)` / `Frame` обновляет её через очередь команд, не меняя окно и обработчики событий; `OnHide` сохраняет обновление до следующего скрытия.

- Пример `fonts_live` (`required-features = ["fonts"]`, dev-зависимость `png`): живая проверка `HostConfig::fonts` в настоящем окне — «тофу», вертикаль смешанных шрифтов, чёткость при `FONTS_LIVE_PPP` 1,0/1,5/2,0, снимок `FONTS_LIVE_SHOT=<png>`. Дефектов хоста и шрифтов не найдено (Ruling B6 изменения `egui-fonts-bidi-warmup`).
- Новая опциональная фича `fonts` (зависимость `egui-fonts`): `HostConfig::fonts(FontSet)` — набор ставится в контекст один раз, до `create` и первого кадра (`egui_fonts::install`); ошибка установки пишется в `tracing::error!`, окно стартует с шрифтами egui по умолчанию, а итог (отчёт или ошибка) получает `create` — `CreationContext::fonts()` (ревью: ошибка больше не теряется в журнале). `testing::HarnessBuilder::fonts` — то же для `Harness`. Без фичи поле, зависимость и код отсутствуют (`scripts/check.sh` проверяет, что `egui-fonts` в графе `egui-host` без неё нет). Не сочетать `FontSet::system_fallback(true)` с `egui_host::fonts::install` (два системных провайдера; хост системные шрифты сам не ставит). Тесты: `config::tests::fonts_config_installs_once_without_errors`, `tests/driver.rs::fonts_set_is_installed_before_create_and_idles`.
- Минимальная версия Rust — 1.100 (тулчейн 1.100.0). `wgpu` 30.0.2, `tray-icon` 0.26.1. `fontique` 0.11 и `skrifa` 0.44 намеренно не подняты (0.13/0.50): их версии задаёт `egui_system_font_provider` 0.37 / `epaint` 0.37, иначе в бинаре две копии с несовместимыми типами.
- `chrome::title_bar_with` и `TitleLayout`: слоты заголовка и раскладка. `slots.menu` — меню правее названия (`egui-menu`), `slots.trailing` — значки справа перед кнопками системы (справа налево, встык; слот главнее меню, меню сжимается), `IconButton` — кнопка-значок в стиле кнопок системы (на всю высоту, смена цвета без заливки, подчёркивание фокуса, AccessKit-имя и подсказка, простой — 0 кадров). `WindowButtons` (`ALL` / `CLOSE_ONLY` / `NONE`) — какие кнопки системы рисуются; выключенная не занимает места, остальные прижимаются к краю. `double_click_maximize: Option<bool>` — по умолчанию как кнопка «развернуть». Название при меню — не больше `title_share` (0.4) места, меню всегда остаётся квадрат высоты полосы. Занятое слотами не переносит окно и не разворачивается двойным кликом; название и промежуток между меню и значками переносят как раньше. `title_bar` без слотов не изменился. Тесты: клики и перенос вокруг слотов, набор кнопок, политика двойного клика, значки справа налево, приоритет слота справа, враждебные числа, имя AccessKit, простой. Демо — меню «Файл / Вид / Справка» и два значка (`egui-icons`); на реальном окне проверены Alt и F10 (системное меню не включается), открытие, Down, Left/Right, Esc. `egui-menu` и `egui-icons` — dev-зависимости демо.
- `ViewportCommand::RequestPaste` больше не теряется: хост читает текст через существующий egui-winit clipboard, нормализует CRLF и планирует кадр ввода с `Event::Paste`. Проверены пустой буфер, Unicode и реальная вставка в TextEdit из системного буфера без его изменения.

### egui 0.37 (2026-10-17)

- `ViewportCommand::RequestPaintWhileHidden` (egui 0.37): разовый кадр скрытого окна — `ui` строится, вывод применяется, поверхность не трогается; ожидающий снимок скрытого окна выполняется так же (раньше ждал показа окна). Кадр раскладывается в размере последнего видимого окна (свёрнутому Windows отдаёт ~160×28), снимок — в текстуру захвата без поверхности; темп видимых кадров не меняется; команда из самого скрытого кадра — следующий кадр не чаще фонового темпа (иначе хост замирал бы, а стенд крутился). Тесты драйвера (один кадр на команду, снимок скрытого окна, команда из `ui` скрытого окна) и живая проверка `demo --shot-hidden` (свёрнутое окно, RTX 3060).
- Пробуждения по `request_repaint*` — через egui 0.37 `set_repaint_observer` вместо `set_request_repaint_callback`: наблюдатель видит каждый запрос, а не только приближающий срок. Пустые проходы `run_logic` у скрытого окна (`rearm_repaint_gate`), которые сбрасывали накопленную `repaint_delay`, удалены; тесты на потерю запросов рабочих потоков у скрытого окна краснеют без наблюдателя и зелёные с ним. **Приложение не должно ставить свой `set_repaint_observer`** (заменит хостовый).
- `ico` 0.5 → 0.6 (png 0.18): в графе потребителей уходят png 0.17, miniz_oxide 0.8 и bitflags 1 (просьба VectRE, deny `multiple-versions`).
- `system-fonts`: на промах fontique (ищет по письму) — перебор `fonts::FALLBACK_FAMILIES` по cmap (Segoe UI Emoji, Segoe UI Symbol, Microsoft YaHei, …): формы совместимости CJK U+FE30–FE4F и другие символы письма `Common`, emoji Unicode 9+ снова находятся, как у прежнего загрузчика; emoji — цветные. Оракул VectRE `︻┻┳═━∀シ一😀🦀🫠🚀🧠🪐` в тестах; демо `--fonts`.
- `Frame::detached(focused, maximized)` и `Frame::commands()`, публичный `#[non_exhaustive] Command`: `HostApp::ui`, `chrome::title_bar` и `resize_zones` рисуются вне цикла хоста (тесты, офскрин-снимки), команды читаются без изъятия из очереди. Заявка VectRE HOST-1.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- **Ломающее:** `system-fonts` больше не грузит CJK-файлы вручную: `fonts::SystemFontFallbacks`, `FontFallbackReport`, `CJK_PROBE` и прямая зависимость `skrifa` удалены. Вместо них — `fonts::install(ctx)` / `install_provider(ctx, SystemFontProvider)`: официальный egui 0.37 `FontProvider` (`egui_system_font_provider`, fontique, fallback ОС) — любое письмо по требованию, переживает `set_fonts`, файлы отображаются в память. Миграция: `SystemFontFallbacks::load().install(ctx)` → `egui_host::fonts::install(ctx)`; отчёта покрытия больше нет.
- Новая фича `default_fonts` (в `default`, как у eframe): встроенные шрифты egui. С egui 0.37 они не в умолчаниях egui; при `default-features = false` без своих шрифтов её нужно указать.
- `Context::request_screenshot` / `ViewportCommand::Screenshot` работают: кадр рисуется в `egui_wgpu::capture::CaptureState` (фича `capture`), копируется на экран и в буфер, обратный вызов — в том же кадре. Неизменный кадр при запросе не пропускается; запрос из фонового прохода или непоказанного кадра ждёт следующего показанного. На WARP сохранённый кадр после снимка перерисовывается целиком. Демо: `--shot FILE.ppm`.
- `damage`/`memo` учитывают `ClippedShape::transform_after_tessellation` (epaint 0.37): другое преобразование — другой кадр, область изменения переводится в координаты экрана.
- Документация: `request_repaint_after` в 0.37 больше не будит на кадр раньше — троттлингам нужен лишь допуск на дрожание таймера.

### Удаление наследия (2026-10-13) — ломающие изменения

- `chrome::title_bar_with_labels` удалена: подписи кнопок — поле
  `TitleBar::labels` (`ChromeLabels::default()` — русские); новый
  `TitleBar::new(title, style)`. Миграция: литерал `TitleBar { .. }` получает
  `labels`, либо `..TitleBar::new(..)`;
  `title_bar_with_labels(ui, frame, &bar, &labels)` ->
  `title_bar(ui, frame, &TitleBar { labels, ..bar })`.
- `CreationContext::hwnd()` удалён: ручка окна — `native_window()`
  (владеющая, безопасная); raw `HWND` —
  `native_window().window_handle()?.as_raw()` (`RawWindowHandle::Win32`).
- Тестовые модули `h01…h04` переименованы по темам
  (`driver_metadata_tests`, `driver_shutdown_tests`, `pacing_limits_tests`,
  `wake_queue_tests`, `chrome_input_tests`), без изменений API.

### Миграция потребителей

- E-NxT (`crates/shell/src/`): `app.rs:1006-1016`
  `title_bar_with_labels(ui, frame, &TitleBar{…}, &chrome_labels(lang))` ->
  `title_bar(ui, frame, &TitleBar { minimize: MinimizeAction::HideToTray, labels: chrome_labels(lang), ..TitleBar::new("", &style) })`;
  `shell_app.rs:84` `Dialogs::new(cc.sender.clone(), cc.hwnd())` — передать
  `cc.native_window()`, в `dialogs.rs:52-115` вместо `hwnd: isize` и своей
  обёртки `ParentWindow` взять владеющую ручку
  (`rfd::…::set_parent(&owner)`, как в NxT-REDB `apps/gui/src/host.rs:66-72`);
  клон держать до конца потока диалога.
- NxT-REDB (`apps/gui/src/`): `app.rs:385-393` литерал `TitleBar { … }`
  получает `labels: egui_host::chrome::ChromeLabels::default()` (или
  `..TitleBar::new(..)`).
- Vectcore: `hwnd()` и `title_bar` не используются.

### Прочее

- Очередь `Sender` без потерь доставляет за проход не более 256 сообщений в
  кооперативном бюджете min(¼ интервала монитора, 2 мс). Необработанный хвост
  остаётся перед новыми сообщениями и снова будит цикл; порядок FIFO и
  освобождение при выходе сохранены. Уже начатый долгий обработчик прервать
  нельзя.
- WARP: отсечение по области изменения применяется до тесселяции (грубое
  отсечение epaint); полный кадр рисуется прямо в сохранённую текстуру и
  копируется один раз вместо двух. Нативный попиксельный эталон включает
  повёрнутый текст, толстые линии, отрицательные координаты и дробный DPI.
- `Pacer` принимает частоты 10–1000 Гц вместо прежнего предела 500 Гц; дробный
  и высокий DPI и смена масштаба покрыты нативным попиксельным эталоном WARP.
- `chrome::ChromeLabels`: приложение локализует имена кнопок для AccessKit
  (поле `TitleBar::labels`, по умолчанию русские подписи).
- WARP сохраняет предыдущий кадр и растеризует только консервативную область
  изменения. В swapchain копируется полное изображение; шейдеры, дизеринг,
  разрешение и частота кадров не понижаются. При paint-callback'ах, изменениях
  текстур, смене ключа кадра или сомнительных границах рисуется весь кадр;
  инвалидация, ресайз и восстановление сбрасывают сохранённые текстуры.
  Аппаратный путь не меняется.
- Системные запасные шрифты и `skrifa` вынесены в opt-in фичу
  `system-fonts`; по умолчанию модуль `fonts` и парсер не подключаются,
  автоматической загрузки шрифтов нет.
- `fonts::SystemFontFallbacks` (opt-in): проверка cmap и контуров для
  Han/Kana/Hangul, ограниченное чтение системных TTF/TTC, отчёт
  `missing`/`invalid`/`oversized`, основные и иконочные семейства не
  трогаются. Парсер `skrifa` 0.44 — тот же, что у egui/epaint 0.36: проверка
  «epaint примет этот face» идёт тем же парсером, а в графе остаётся один
  `skrifa` и один `read-fonts` (`cargo deny` с `multiple-versions = "deny"`
  у потребителей проходит). Своя фича — только `std`, без
  `autohint_shaping`; `check.sh` проверяет отсутствие дублей.
- Заголовок (`chrome`) сообщает AccessKit имена оконных кнопок и рисует
  клавиатурный фокус.
- `CreationContext::native_window` возвращает владеющую безопасную ручку окна
  для родительских нативных диалогов; удержание `Arc` защищает HWND до
  завершения рабочего потока.
- Документация: README описывает `HostConfig`, команды `WindowCtl` / `Frame`
  и перевод `ViewportCommand`; MIGRATION.md сокращён до VectRE (E-NxT и
  Vectcore уже перешли); удалены выполненные планы H01–H04 и отчёт
  модернизации 2026-10-08.

### Хост: focus и фоновая логика (2026-10-08)

- `Harness` согласует native focus с `Frame`, UI-вводом и восстановлением
  после сворачивания. Начальное виртуальное окно сфокусировано.
- Фоновая логика и пустой repaint-rearm сохраняют оконные metadata; native
  backend обновляет их без изъятия событий следующего UI-кадра. Скрытие в
  трей не объявляется сворачиванием. UI input/editor state сохраняются по
  контракту egui `run_logic`.

### Хост: сроки, очередь и chrome (2026-10-08)

- Непредставимый background floor паркует кадр вместо переполнения или
  раннего retry; абсолютный deferred deadline сохраняется до смены пола.
- Normal exit и уничтожение приёмника освобождают недоставленные сообщения,
  даже при живом внешнем `Sender`. Закрытие admission защищено mutex очереди;
  пользовательские payload уничтожаются вне него. Доставка при выходе не
  гарантируется; `Closed` возвращает сообщение отправителю.
- `ChromeStyle::normalized` сохраняет цвета/defaults и ограничивает числа:
  размеры до 4096 точек, hover fade до 10 секунд, hover zoom до 16. Фактические
  кнопки/значки/resize-зоны помещаются в доступную полосу/окно.
- Native resize начинается по позиции primary press; более поздний hover
  в той же пачке не меняет выбранный край.
- Сфокусированная системная кнопка не получает fake keyboard click при
  native blur. Логический фокус, настоящий pointer click и независимый
  AccessKit Click сохраняются.
- Shared-фильтр также исключает modified/repeat Enter/Space без потребления
  чужих событий; plain свежая клавиша сохраняет обычную активацию.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Обновление зависимостей (2026-10-06)

- Rust 1.99; `ico` 0.5, `pollster` 1.0.1 и `tray-icon` 0.26.

### Ломающее

- `Host::run` возвращает `Result<Box<A>, HostError<A>>`, `HostError::Panicked { app }` — `Option<Box<A>>`. Хост держит приложение в `Box` с выхода из `create` (`Driver`, `Harness`, `Runner`): раньше `A` по значению проходил через `create` → `set_app` → поля → `exit()` → `run`, и приложение в ~50 КБ в debug-сборке переполняло 1 МиБ стека главного потока ещё до создания окна. Миграция: `app.field` и методы работают через `Deref`; `*app` даёт `A`.

### Остальное

- 12k: пакет доводки. **Изменение поведения:** паника в `create` теперь `HostError::Panicked { message, app: None }` (было `Boot("паника в create…")`): приложения, отображавшие `Boot` в «нет окна, работаем без него», больше не принимают панику за отсутствие окна. `GpuInfo` помечена `#[non_exhaustive]` (внешние литералы структуры не собираются; поля добавляются без ломки) и получила `transparent: bool` (окно реально компонуется с `PreMultiplied` через DComp; `false` при откате на непрозрачное окно, одно `tracing::warn!`). AccessKit: `ActionRequested`, пока окно не рисует, в egui не передаётся (запрос кадра остаётся); фоновый проход (`flush_background_output`) явно не передаёт `accesskit_update`, чтобы корневое дерево не свернуло дерево UIA. Комментарий порядка разборки (LIFO wndproc: `SysWatch` → `egui_state` → окно). Документация: README (стек и `create`, K14, прозрачность, цифры холодного старта), MIGRATION (раздел Vectcore).
- 12j: `Host::with_gpu(gpu, transparent)` — полный прогрев GPU с момента создания хоста (instance с `DxgiFromVisual` для прозрачного окна, адаптер, устройство, очередь, рендерер egui для `WARM_FORMAT`). `Host::new` без изменений. `Host::run` использует прогрев, если `config.gpu` и `config.transparent` совпали (чистая `prewarm_matches`), иначе отбрасывает его (debug-запись, ограниченный `Drop`) и строит GPU обычным путём. `GpuInfo::init` по-прежнему считает ожидание от `run`; новое поле `GpuInfo::prewarm_ms` — длительность работы прогрева (0 без прогрева; поле добавлено в публичную структуру). Пример `startup` получил `--with-gpu`. Порог пользы по подготовке до `run`: до ~210 мс выигрыша нет, ~210-280 мс частичное перекрытие, от ~280 мс полное (`prewarm_ms` переживает пересоздание устройства).
- 12i: feature `accesskit` (opt-in, `egui-winit/accesskit`): `init_accesskit` при создании невидимого окна; InitialTreeRequested включает дерево и просит кадр, ActionRequested уходит в egui-winit и просит кадр, AccessibilityDeactivated выключает дерево (как `on_accesskit_window_event` eframe). Запросы кадра идут обычным путём `request_frame(Input)`: скрытое окно и отравленный хост их отбрасывают. Обновление дерева применяется в `handle_platform_output` и на кадрах, пропущенных как неизменные.
- 12h: `HostApp::on_volume(change, win)` — тома (логические диски) для
  приложений, которые следят за каталогами (E-NxT). Подкласс окна ловит
  `WM_DEVICECHANGE` (`DBT_DEVTYP_VOLUME`; рассылка томов приходит окнам верхнего
  уровня без регистрации — документация `RegisterDeviceNotification`):
  `VolumeKind::{Arrived, RemovePending, RemoveCancelled, Removed}`, буквы дисков
  из `dbcv_unitmask` (`Drives`), `network` из `DBTF_NET`. Приёмник подкласса
  лишь записывает событие и будит цикл; хук идёт на следующем проходе, по одному
  на сообщение, в порядке прихода, без слияния, после `on_presence`, до кадра,
  `background()` и сообщений; вызывается и для скрытого окна. На
  `DBT_DEVICEQUERYREMOVE` хост отвечает системе «согласен» сразу (цепочка
  подклассов может отказать сама), хук синхронным не бывает; дескрипторные
  уведомления (`DBT_DEVTYP_HANDLE`) вне объёма — подробности и границы в README,
  «Тома и устройства». `testing::Harness::volume_change`, `Drives::from_letters`.
- 12h: дисплей сеанса — `GUID_SESSION_DISPLAY_STATUS` (Windows 8+) вместо
  `GUID_CONSOLE_DISPLAY_STATE`: уведомление уже про сеанс процесса, фильтр по
  консоли/RDP (`ProcessIdToSessionId`, `WTSGetActiveConsoleSessionId`,
  `SM_REMOTESESSION`) удалён; затемнение (2) по-прежнему «виден»; сверка скрытого
  сеанса с системой делается только при предполагаемой блокировке. Поведение в
  RDP по документации, не проверено вручную. На `WTS_*_CONNECT` дисплейное
  уведомление регистрируется заново (попытка получить текущее значение;
  наблюдаемое поведение, не гарантия документации). `VolumeChange` и
  `VolumeKind` — `#[non_exhaustive]` (`VolumeChange::new` для тестов).
- 12g: ложное «сеанс скрыт» не замораживает экран. Состояние дисплея консоли
  учитывается только в активном сеансе консоли без RDP
  (`ProcessIdToSessionId`, `WTSGetActiveConsoleSessionId`, `SM_REMOTESESSION`);
  `WTS_CONSOLE_CONNECT`/`WTS_REMOTE_CONNECT` сбрасывают устаревшее состояние;
  сверка скрытого сеанса с системой (блокировка через `WTSSessionInfoEx`,
  только если блокировка предполагается; не чаще раза в секунду, пропуск
  оставляет один фоновый срок) снимает ложное скрытие. Логика — `session.rs`
  (чистая, под тестами), `unsafe` — только в `platform/win32.rs`.
- 12g: при `Broken` данные (пробуждения `now`/`after` видимого окна; скрытое
  окно не в счёт) запускают попытку
  восстановления с откатом 1, 2, 4 … 30 с (срок в `Pacer`, `WaitUntil`, без
  опроса); события окна по-прежнему повторяют сразу; удачный захват сбрасывает
  откат; `on_presence` не мигает при неудачных попытках.
- 12g: попытки восстановления по данным не открывают заново бюджет
  пересозданий устройства (`SurfaceHealth::reset_for_retry`); событие окна
  открывает его полностью. Пробная попытка (по данным и по событию окна)
  скрыта от приложения: хук и `ctl.presence()` видят `Broken`, а не мигающее
  `Focused`.
- 12g: `HostApp::on_presence(presence, win)` — вызов на каждую смену
  присутствия до следующего кадра/`background()`; по умолчанию пусто.
- 12g: `Interest::disarm()`.
- Неизменные кадры не доходят до GPU: после прохода UI хост сравнивает фигуры
  (`FullOutput::shapes`) с последним показанным кадром и, если совпали (и
  совпали `pixels_per_point`, размер, цвет очистки, `TexturesDelta` пуста),
  пропускает тесселяцию, буферы, `submit` и `present`. `HostStats::presents`,
  `HostStats::unchanged`, `HostStats::drawn`; `frames` по-прежнему считает
  проходы UI. Захват поверхности (`acquire`) теперь идёт ПОСЛЕ прохода UI и
  только для рисуемых кадров: на DX12 захват без `present` съедает слот
  waitable-объекта и следующий захват ждёт секунду. Обоснование — в
  `render.rs`; ключ тождественности — в `memo.rs`.
- Исправлено (критично): `exit()` из фоновой работы скрытого окна (трей /
  свёрнуто) не завершал `Host::run` до постороннего сообщения (winit 0.30 на
  Windows читает код выхода только после обработки сообщения). Все выходы идут
  через `exit_loop` (`exit()` + пробуждение). Тесты `exit_hidden`,
  `exit_hidden_tray`.
- `TrayConfig::quit_confirms` (по умолчанию `true`); `false` — «Выход» из трея
  завершает работу сразу, без `on_close_requested`.
- Кадр без отрисовки (`render` отсутствует) помечает фазы как выброс.
- Темп кадров привязан к расписанию (`Pacer`): кадр по сроку отсчитывает пол от
  срока, а не от пробуждения; фон держит 30 к/с вместо ~26.
- Причина кадра при нескольких запросах — сильнейшая по фиксированному порядку
  (ввод больше не записывается как `egui_repaint`).
- `HostStats::first_frame: PhaseTimes`; `demo` считает среднее и максимум фаз без
  первого кадра.
- Зоны prof-core (`--features prof`): `input`, `acquire`, `ui`, `platform_output`,
  `tessellate`, `gpu` / `textures` / `buffers` / `encode` / `submit` / `present`,
  `wake`, `background`. `demo --prof FILE` пишет профиль.

## 0.1.0 — 2026-10-03

Первая версия: общий Windows-хост egui 0.36 (winit 0.30, wgpu 30, DX12).

### Добавлено

**Хост и приложение**
- `Host::new` / `waker` / `sender` / `run(config, create)`; контракт `HostApp`:
  `ui`, `on_message`, `background`, `animation`, `on_close_requested`
  (`CloseDecision`), `on_device_lost`, `on_exit`; `CreationContext`
  (контекст egui, `Waker`, `Sender`, `GpuInfo`, `hwnd()`).
- `WindowCtl` и `Frame`: показать / восстановить / свернуть / развернуть /
  спрятать в трей / закрыть / выйти, размер, заголовок, цвет очистки,
  перетаскивание и ресайз; перевод `ViewportCommand` (для приложений на eframe).
- `HostError` (`Boot`, `Panicked`, `AlreadyRan`): нет GPU или окна — `Err`,
  паника приложения — процесс жив, окно закрыто, `on_exit` отработал.
- `HostConfig` и вложенные `ChromeConfig`, `PacingConfig`, `GpuConfig`
  (`GpuPower`), `TrayConfig` (`TrayMode`), `Icon` (RGBA и `.ico`).

**Пробуждение из потоков**
- `Waker` (`wake`, `wake_after`), `Sender<M>` (`Closed`), `Published<T>`,
  `Interest`. Слияние: любое число пробуждений до обработки — одно
  сообщение Win32.
- `ctx.request_repaint()` / `request_repaint_after` из рабочих потоков будят
  хост (обратный вызов egui, ставится до `create`); запросы из потока цикла и
  чужих окон игнорируются. Скрытое окно не «проглатывает» повторные запросы
  (пустые проходы egui возвращают его шлюз перерисовки), запросы из потока
  цикла вне прохода (`on_message`) тоже будят хост.

**Темп кадров**
- Событийный цикл без опроса и таймеров простоя: `Focused` (частота монитора,
  пол ¾ интервала), `Background` (`max(background_interval = 33.3 мс, refresh)`, т. е. больший из периодов), `Hidden`, `Broken`.
- `predicted_dt` выставляется по presence; сроки (`wake_after`,
  `request_repaint_after` egui) подчиняются полу кадра; запросы скрытого окна
  запоминаются — при показе ровно один кадр.
- Системные события (блокировка сеанса, выключение дисплея) доставляются
  через сабклассинг окна.

**Окно и отрисовка**
- Рамка без системных декораций: `chrome::title_bar` (кнопка «свернуть» —
  `MinimizeAction::Minimize` или `HideToTray`), `chrome::resize_zones`,
  `ChromeStyle`; тень, тёмный режим и скругление DWM (`ChromeConfig`).
- Прозрачное окно: DirectComposition (`DxgiFromVisual`, `PreMultiplied`).
- wgpu: DX12 на аппаратном адаптере → WARP, `LowPower` по умолчанию,
  `desired_maximum_frame_latency = 1`; восстановление после потери устройства
  и ошибок поверхности с эскалацией в `Broken`.
- Трей (фича `tray`, по умолчанию): `Always` / `OnHide`, меню «Показать» /
  «Выход».

**Диагностика и тесты**
- `HostStats` (счётчики, фазы кадра, `presence`, `refresh`), `FrameCauses`
  (`frames_by_cause`), `GpuInfo`, `GpuTier`.
- Фича `testing`: `Harness` на виртуальных часах без окна и GPU.
- Примеры `demo` (сценарии профилирования, строки `DEMO` / `ACTION` /
  `STATS`) и `startup` (холодный старт).
- Опциональная фича `prof` (интеграция с `prof-core`).

### Проектные решения

- **Presence: `Hidden` приоритетнее `Broken`.** Свёрнутое окно со сломанной
  поверхностью не рисует в любом случае, а `background()` должен работать;
  `Broken` значим только для видимого окна. Выход из `Broken` — по событию
  окна (`Resized`, `Focused(true)`, `RedrawRequested`).
- **`wake_after` переживает сворачивание:** срок видимого окна у скрытого
  запускает `background()`; будущий срок к моменту показа становится кадром,
  прошедший — сбрасывается.
- **Отложенные сроки подчиняются полу кадра**, а фоновая работа скрытого окна
  полом не ограничена: частоту выбирает приложение через `wake_after`.
- **Системные события — через сабклассинг окна** (`SetWindowSubclass` в
  `platform::win32`), а не через хук сообщений winit; подкласс всегда
  передаёт сообщение дальше и снимает себя на `WM_NCDESTROY`.
- **Транспорт пробуждения — `Fn()`:** вид пробуждения не передаётся.
- **Порядок контрактов пробуждения:** `Published::read` снимает флаг до
  чтения; `Interest::observe` взводится до чтения; производитель пишет данные
  до `notify`. `take` сбрасывает `posted` до чтения срока.
- **Конец кадра: `submit → free → present`.** Потеря устройства всегда
  пересоздаёт устройство; атлас шрифтов восстанавливается хостом,
  `HostApp::on_device_lost` — для собственных текстур приложения.
- **Трей владеет процессными обработчиками** `TrayIconEvent` / `MenuEvent`
  (`OnceCell`): приложения обязаны удалить свой код трея. Регистрация значка
  проверяется пробой `NIM_MODIFY` в момент скрытия; `OnHide` при неудаче
  сворачивает окно обычным образом. Наведение на значок хост не обрабатывает
  и кадров не планирует.
- **Свёрнутое безрамочное окно** распознаётся через `is_minimized`
  (`Resized(160×28)`), а не только по размеру `(0, 0)`.
- **После `exit()` кадры не рисуются и окно не показывается**; выход из
  первого кадра — ровно один кадр без показа окна.
- **Причины кадров (`frames_by_cause`) определяются в момент срабатывания
  срока**; `timer_wakes` — холостые пробуждения по сроку (без кадра и без
  фоновой работы).
- Синтетическое отпускание кнопки после `begin_drag` / `begin_resize` не
  нужно: winit сам посылает отпускание по `WM_EXITSIZEMOVE`.
- `unsafe` — только в `platform::win32` под локальным `allow`; в остальном
  крейте `unsafe_code = "deny"`.
