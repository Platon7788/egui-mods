# Changelog

## Не выпущено

- `DockLabels::english()` — готовые английские подписи.
- Новое событие `DockEvent::FocusChanged(Option<PanelId>)`: панель в фокусе сменилась за кадр (не больше одного, последним; `layout_changed` не ставит).
- Shift+F10 и клавиша меню на ленте в фокусе открывают контекстное меню активной вкладки под ней (при включённом `DockConfig::context_menu`); фокус — на первом включённом пункте, Esc возвращает его ленте.
- Исправлено: `set_active`, `dock_panel_back` и пункт «Вернуть в док» для группы, скрытой другой развёрнутой, оставляли панель невидимой — разворот снимается, кадр сообщает `MaximizeToggled(None)`.
- Исправлено: клик, закрывший последнюю вкладку группы, переводил фокус дока на уже удалённую группу.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); пример `fixed_splitter` — `ColorImage::pixels()`.
- Меню вкладки собирается через `egui_popup::SkinPopupExt::skin_menu` (рамка, `apply_menu`, `PopupKind::Menu`, раскладка) вместо своей копии тех же четырёх вызовов; новая зависимость `egui-popup` (только `egui` + `egui-mods-core`). Поведение прежнее.

- **Ломающее:** контекстное меню вкладок рисуется в скине: новое поле `DockTheme::overlay: egui_mods_core::overlay::OverlaySkin` (`OverlaySkin::dark()`/`light()` в пресетах; миграция: литералы `DockTheme` без `..DockTheme::dark()` дополнить полем; мост `egui-theme-kit::widgets::dock_theme` берёт `overlay_skin(p)`, фича `dock` включает `overlay`). Рамка, фон, цвет пунктов и наведение — по скину; пункты вьюера и поведение (клик, закрытие, флаги панели) прежние. Вид: меню теперь не в `Visuals` контекста, а в цветах скина (меню включается по-прежнему флагом `DockConfig::context_menu`). Меню вкладок остаётся на своей `egui::Popup` (а не `egui_popup::context_menu`): вкладка определяется запросом ленты, а не откликом одного виджета.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.

### Удаление наследия (2026-10-13) — ломающие изменения

- Формат раскладки 1 (0.1) больше не читается: `version` обязателен и равен 2;
  иначе `UnsupportedVersion` (JSON без `version` не разбирается serde).
- Удалено поле `DockTheme::focus` (полоса фокуса группы; фокус — по
  линии-акценту вкладки). Миграция: убрать присваивание.
- `DockConfig::context_menu` и `maximize_on_double_click` по умолчанию
  выключены; `DockConfig::docking()` включает их вместе с докингом. Без
  `context_menu` не показываются и пункты `DockViewer::context_menu`.
  Миграция: включить флаги явно или взять `DockConfig::docking()`.
- Методы цвета `TabItem` (`tab_color`, `dot_color`, `text_color`) в обёртке
  панели возвращают `Option<Color32>` (следом за `egui-tabs`);
  `DockConfig::default().tabs.drag_reorder` задан явно (`true`).
- Тесты: `snapshot_without_version_is_rejected_by_serde`,
  `double_click_and_menu_are_off_by_default`, проверки `DockConfig` в
  `docking_is_off_by_default`; тесты меню и разворота получили явные флаги.

### Миграция потребителей

- NxT-REDB (`apps/gui/src/`): `pane_dock.rs:181-182`
  `maximize_on_double_click: false, context_menu: false` теперь по
  умолчанию — убрать. `dock_layouts.rs`: сохранённая раскладка без `version`
  не разберётся и заменится стандартной (`.ok()` в `dock_layouts.rs:63`,
  `pane_dock.rs:171-172`); записанные с 2026-10-11 раскладки — формат 2.

### Прочее

- Публичный `splitter` вне дерева дока: логические px, min/max экземпляра, opt-in resize/клавиатура, Primary ownership и конечный release, отмена, reset, AccessKit и один commit-сигнал. Демо `fixed_splitter`, 12 headless регрессий.

- Вид вкладок по умолчанию стал «IDE + шов» (`DockConfig::tabs` =
  `TabControlConfig::default()`). `DockTheme::dark()/light()` согласованы с
  новой темой вкладок: `content_bg` = `tabs.active_bg`, лента темнее
  активной.
- Полоса фокуса группы (`DockTheme::focus`) по умолчанию выключена
  (прозрачная): иначе она дублировала линию-акцент активной вкладки.
  Фокус читается по линии-акценту: в группах без фокуса её гасит
  `DockTheme::unfocused_accent_alpha` (0.45; пока фокуса нет нигде — не
  гасится). Само поле `DockTheme::focus` затем удалено (см. «Удаление
  наследия»).
- Документация: README описывает все `DockEvent`, дополнительные запросы,
  модуль `targets` и тесты `tests/splitter.rs`. Удалены выполненные аудит
  2026-10-07 с пробами, отчёт модернизации 2026-10-08, документ миграции на
  0.2 и каталог разовых замеров `docs/validation/dock-host-20261011`.

## 0.2.0 — 2026-10-10

Стабилизация публичного API. Внешних потребителей, кроме
`Theme/egui-theme-kit` (использует только `DockTheme`), нет, поэтому ломающие
изменения сделаны без переходных прослоек и `#[deprecated]`-дублей.
Ниже — каждое изменённое имя и сигнатура (отдельная таблица миграции
удалена: потребителей `egui-dock-lite` не осталось).

### Ломающие изменения

- **Крейт переименован** из `egui-dock-lite` в `egui-docking` (lib
  `egui_docking`, папка `egui-docking/`): он больше не «лёгкий». Имя
  `egui-dock` не выбрано намеренно — на crates.io есть популярный `egui_dock`
  с другим API. Зависимость: `egui-docking = { path = "../egui-docking" }`.
  Исторические отчёты аудита 2026-10-07 сохраняют прежнее имя.
- **Единые ошибки.** Новые `DockError` (`#[non_exhaustive]`, `Copy`, `Eq`,
  `Hash`, `Display`, `Error`): `UnknownPanel`, `UnknownGroup`, `NotDocked`,
  `NotFloating`, `InvalidTarget`, `EmptyPanels`, `SplitBudget` — каждый путь
  отказа программных операций имеет свой вариант. `Rejected<T>` — ошибка плюс
  **все переданные панели** (`error()`, `panels()`, `into_panels()`).
  Варианта `NoHome` нет: «вернуть в док» без известного дома по-прежнему
  успешно падает в первую группу (поведение сохранено), поэтому отказа там
  нет.
- **Программные операции возвращают `Result`** (`#[must_use]`):
  `split` -> `Result<GroupId, Rejected<T>>` (поглотил `try_split`, который
  удалён), `add_to_group` -> `Result<(), Rejected<T>>`, `add_floating` ->
  `Result<GroupId, DockError>`, `move_panel` / `dock_floating` /
  `dock_panel_back` / `set_active` / `set_maximized` -> `Result<(), DockError>`,
  `float_panel` -> `Result<GroupId, DockError>` (возвращает новое окно),
  `toggle_maximize` -> `Result<bool, DockError>` (новое состояние). `push`
  (`-> GroupId`) и `remove_panel` (`-> Option<DockPanel<T>>`) не изменились.
  Успехи без изменений определены и описаны: `set_active` для уже активной
  панели и `set_maximized(None)` без развёрнутой группы — `Ok`. Программные
  операции, как и раньше, не порождают `DockEvent`.
- **Восстановление раскладки — ровно 4 функции:** `DockState::from_layout`,
  `from_layout_with` (-> `Result<Self, RestoreError<T>>`), `apply_layout`,
  `apply_layout_with` (-> `Result<(), LayoutError>`). Удалены `try_from_layout`,
  `try_from_layout_with`, `try_apply_layout`, `try_apply_layout_with` и
  «мягкие» прежние `from_layout` / `apply_layout`. Фабрика, вернувшая `None`,
  — панель пропущена (не ошибка); чужой id — `RestoreError` со **всеми**
  созданными панелями. `apply_layout` при ошибке не меняет док.
- **Запросы без аллокации:** `docked_groups()`, `floating_groups()`
  (`ExactSizeIterator`) и `group_panels(gid)` возвращают итераторы вместо
  `Vec`. Для `is_empty` у `floating_groups()` — `.len() == 0` или
  `.next().is_none()` (`ExactSizeIterator::is_empty` нестабилен).
- **`DockLayout`, `GroupLayout`, `FloatingLayout`, `LayoutNode` —
  `#[non_exhaustive]`**; конструкторы и сеттеры: `DockLayout::new(root,
  floating)` / `.with_maximized(id)`, `LayoutNode::split(...)` и
  `From<GroupLayout>`, `GroupLayout::new(panels).with_active(id)`,
  `FloatingLayout::new(rect, group).with_collapsed(b).with_home(id)`. Поля остаются
  публичными (чтение и присваивание); нельзя только литерал структуры.
- **`DockTarget` — `#[non_exhaustive]`.** `DropZone` и `SplitAxis` намеренно
  исчерпывающие (закрытые множества: центр и четыре стороны; две оси).
- **Единое именование флагов `DockPanel`:** `allow_dock` / `allow_float` /
  `allow_close` (билдеры), `set_allow_dock` / `set_allow_float` /
  `set_allow_close` (на лету), `can_dock` / `can_float` / `can_close` (итог).
  Было: `allow_docking`, `closable`, `set_allow_docking`, `set_closable`.
- `LayoutError` получил вариант `UnsupportedVersion(u32)`;
  `LayoutError::FactoryIdMismatch` теперь всегда возвращает панели через
  `RestoreError`.
- Разделитель без `keyboard_splitters` больше не фокусируется по Tab (раньше
  `Sense::drag()` egui делал его пустой остановкой Tab без действия).
- Сеттеры типов раскладки называются `with_*`, чтобы не совпадать с
  полями: `DockLayout::with_maximized`, `GroupLayout::with_active`,
  `FloatingLayout::with_collapsed` / `with_home`.
- `DockLayout::validate` отвергает и версию `0` (`UnsupportedVersion(0)`),
  не только новее `VERSION`.
- `Rejected<T>` без ограничения `TabItem` на `T`; добавлены
  `into_parts() -> (DockError, Vec<DockPanel<T>>)` и `Error::source()`
  (возвращает `DockError`).
- `add_floating` с пустым набором не расходует счётчик id групп («отказ не
  меняет состояние» теперь точно).
- Версия крейта — **0.2.0**.

### Формат снимка раскладки (версия 2)

- `DockLayout::version` (`DockLayout::VERSION = 2`). JSON без поля читается
  как версия 1 (формат 0.1), все новые поля — `#[serde(default)]`: старые
  снимки загружаются без изменений. Снимок новее поддерживаемой версии —
  `LayoutError::UnsupportedVersion(v)` во всех функциях восстановления, до
  вызова фабрики и до передачи владельцев.
- Порядок слоёв и событийная модель: egui применяет подъём слоя в конце
  прохода, поэтому после подъёма (`set_active` окна, нажатие на окно при ≥ 2
  окнах) док просит ровно один дополнительный кадр — `layout()` и
  `layout_changed` не отстают до следующего ввода. Цикла перерисовок нет.
  Восстановленные окна поднимаются по одному за кадр (иначе при нескольких
  подъёмах в одном кадре egui сохраняет прежний порядок старых слоёв с теми
  же id), а получившийся порядок принимается как база без `layout_changed`.
- `FloatingLayout::collapsed` — свёрнутое состояние окна восстанавливается;
  смена свёрнутости теперь `layout_changed` (она часть снимка).
- `FloatingLayout::home` — панель-якорь группы, откуда окно вынесли. После
  восстановления «вернуть в док» ведёт в **текущую** группу якоря; нет якоря —
  прежнее поведение (первая группа).
- Порядок окон — от заднего к переднему по реальным слоям egui прошлого кадра
  (до первого показа — порядок хранения); при восстановлении окна поднимаются
  по очереди, и порядок слоёв совпадает со снимком. Перестановка слоёв —
  `layout_changed`.

### Добавлено

- **Клавиатурные разделители (opt-in):** `DockConfig::keyboard_splitters`
  (по умолчанию `false`). Разделитель получает фокус по Tab; стрелки вдоль
  оси двигают на 10 px, с `Shift` — на 1 px; `Home` / `End` — к минимуму /
  максимуму с учётом `min_group_size`. Одно `layout_changed` на изменение; в
  AccessKit у `Role::Splitter` числовое значение — доля первой части в % и
  действия `Increment` / `Decrement` (шаг 10 px) / `SetValue` (проценты, с
  учётом минимумов), как у `egui::Slider`. `Home` и `End` в одном кадре —
  побеждает `End`.
  Без флага поведения нет (см. выше про Tab). Кадров в простое не
  запрашивается; единственный разовый кадр — при получении фокуса, чтобы
  egui применил фильтр стрелок.
- `DockEvents` — `PartialEq`/`Eq`; `DockConfig` — `PartialEq`;
  `LayoutError`/`LayoutLimits` — `Hash`.
- `#![warn(missing_docs)]`; у всех публичных функций с `Result` — разделы
  `# Errors`.
- Программные операции вынесены из `state.rs` в `ops.rs` (без изменения
  поведения); ошибки — `error.rs`.
- README: обзор API, ошибки, версии и формат снимка, клавиатура.
  Отдельный документ миграции на 0.2 (позже удалён). Демо показывает переключатель
  `keyboard_splitters` и обработку отказа `apply_layout`.

### Решения

- `pub mod targets` **остаётся публичным**: геометрия компаса и кнопок
  краёв нужна приложениям, рисующим свои оверлеи цели сброса или
  проверяющим попадание (и тестам); док использует те же функции для
  отрисовки и hit-test, поэтому расхождения быть не может. Функции чистые и
  стабильные по сигнатуре.
- `DockConfig`, `DockLabels`, `DockTheme` сохраняют публичные поля и **не**
  `#[non_exhaustive]` (иначе запрещён `..Default::default()`): новые поля
  добавляются только со значением по умолчанию, не меняющим поведение.

### Доработка (2026-10-10)

**Версия.** Изменения ниже ломают API; они вошли в 0.2.0. Имена `try_*`,
упомянутые в этом блоке, заменены четырьмя функциями выше.

- Ревью-правки: `try_from_layout_with` двухфазный (фабрика по всем id, затем
  дерево) и возвращает `Err(RestoreError<T>)` со всеми созданными панелями
  (`into_panels()`), ничего не уничтожается. `try_from_layout` отдаёт только
  `LayoutError` (созданные панели уничтожаются). `from_layout` оставляет
  годные панели, а панель с чужим id не вставляется и **уничтожается**.
- Раунд 2: двойной клик по разделителю игнорирует невидимую (обрезанную)
  часть; итог сравнивается с долей до жеста, поэтому возврат в исходное
  положение (в т. ч. после дрожания между кликами) не даёт `layout_changed`;
  простое нажатие на разделитель без движения больше не сдвигает его
  (смещение захвата запоминается). Запрос вьюера закрывает меню всегда, даже
  если действие недоступно. `from_layout` / `apply_layout` — совместимые
  варианты (не `#[deprecated]`).
- Окно над собой: цели под окном-источником больше не рисуются (то же
  условие, что и в hit-test).
- Двойной клик в Т-стыке вложенных сплитов сбрасывает ровно один разделитель
  (родителя — как и drag).
- Нажатие в обрезанной (невидимой) части не фокусирует скрытую группу.
- Фокус клавиатуры в плавающем окне поднимает окно; поиск ленты в фокусе —
  один проход без обращений к дереву, без работы без фокуса.
- `dock_area_with` принимает `&mut dyn DockViewer<T>` (`?Sized` и
  `impl DockViewer for &mut V`); `TabMenuAction` — `Hash`.
- Примеры в `lib.rs` и README компилируются как doctest (`no_run`, README
  подключён через `include_str!`).

- Клавиатура: лента с клавиатурным фокусом (Tab) получает клавиши даже в
  неактивной группе, в том числе в плавающем окне; `focused` дока следует за
  фокусом ленты, глобальные сочетания (`keyboard_shortcuts`) идут ровно одной
  группе, без двойной обработки. Клик этого кадра по-прежнему первый.
- Цели сброса (кнопки краёв, компас, группы, превью) строятся и проверяются
  по видимой части: область дока ∩ clip-прямоугольник `Ui`. Док в
  `ScrollArea` больше не принимает сброс в невидимую часть.
- Одиночная вкладка, оторванная от плавающего окна, над телом своего же окна
  не видит целей под ним; перенос окна целиком — как раньше.
- Двойной клик по разделителю возвращает долю 50 % (с учётом минимальных
  размеров), `layout_changed` — один раз.
- Восстановление: `DockState::try_from_layout_with` / `try_apply_layout_with`
  с собственным `LayoutLimits`; `LayoutError::FactoryIdMismatch` — фабрика
  вернула панель с чужим id (нет дубликатов `PanelId`; `from_layout`
  такую панель не вставляет и уничтожает; см. RestoreError). `LayoutLimits` и `LayoutError`
  `#[non_exhaustive]`: `LayoutLimits::new` и сеттеры `max_depth` /
  `max_nodes` / `max_panels`; все поля и варианты документированы.
  **Ломающее для внешнего кода:** литерал `LayoutLimits { .. }` и
  исчерпывающий `match` по `LayoutError`.
- Документация: `from_layout` при отказе даёт пустой док, `apply_layout` —
  оставляет состояние; `split` и `remove_panel` — `#[must_use]` (отказ
  `split` уничтожает панели, `try_split` их возвращает).
- Стоимость кадра: заголовок плавающего окна копируется только при смене;
  `panels()` — ленивый обход, `panel_count()` без выделений; из `min_extent`
  убран неиспользуемый параметр. Поведение не менялось.
- Новое: `DockViewer` и `dock_area_with` — свои пункты контекстного меню
  вкладки (перед встроенными, разделитель только при наличии своих),
  `TabMenuAction` — запрос встроенного действия. `dock_area` не изменился.
  В `examples/demo.rs` — пример ("Сбросить панель").
- Тесты: фокус клавиатуры во второй/плавающей ленте, clip, окно над собой,
  двойной клик, лимиты и id фабрики, вьюер; `tests/ownership.rs` (Drop-счётчик
  панелей), неигнорируемые idle-тесты в `tests/idle_cost.rs`.
- README: устаревший раздел «Quality audit» заменён на «Quality».

### Надёжность и стоимость кадра (2026-10-08)

- Авторитетный Primary release, cancel/focus/permissions, splitter geometry
  текущего кадра, один keyboard owner и actual floating Z-order.
- Изменение разделителя публикует save-сигнал один раз при завершении или
  отмене; disposal отменяет также собственный splitter drag.
- Active snapshot dirty-сигнал, callback-free transfer, retirement cleanup,
  clipped targets и публичные числовые границы.
- `LayoutLimits`, `LayoutError`, `try_from_layout`, `try_apply_layout`,
  `try_split` с возвратом владельцев; `forget_ui_state` для disposal.
- O(N) postorder minima, reuse tabs-config, компактный boxed leaf вместо
  debug stack overflow на глубоком дереве. Headless регрессии и cost probe.

- Добавлен аудит качества от 2026-10-07 с восемью диагностическими пробами,
  оценками и очередностью улучшений. Отчёт описывает исходное состояние до
  исправлений этой модернизации (отчёт и пробы позже удалены: все находки
  закрыты).

- Окончательное удаление плавающей группы UI-операцией освобождает её
  `WindowPanel`-состояние. Перенос части вкладок, обычное скрытие и
  `defer_close` сохраняют состояние оставшегося окна.
- Отклонённый `defer_close`-запрос не считается повторным открытием и не
  разворачивает свёрнутое окно.

### Надёжность плавающих окон (2026-10-07)

- Снимок раскладки сохраняет запрошенную геометрию `egui-window`, включая
  свёрнутое окно: viewport shrink больше не заменяет размер урезанным rect.
- `layout_changed` отмечает окончание primary move/resize, включая финальное
  движение в кадре release; active, finish и cancel имеют отдельный смысл.
- Добавлены consumer-регрессии resize completion, shrink/snapshot и восстановление
  в новом контексте (с JSON roundtrip при `serde`).

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено (новый крейт)

- `egui-docking` — лёгкий докинг панелей в духе IDE на `egui-tabs` +
  `egui-window` (решение §13 п. 9 спецификации профайлера
  `useful-lib/prof-core/docs/SPEC.md`).
- `DockState<T: TabItem>`: дерево бинарных сплитов (`SplitAxis`, доли) с
  листьями-группами вкладок (`egui_tabs::TabControl`) и плавающие окна
  (`egui_window::WindowPanel`) со своей группой.
- `dock_area(ui, id, &mut state, &config, &theme, |ui, &mut T, &PanelCtx|)
  -> DockEvents` — отрисовка за кадр; события `Activated`, `Closed`,
  `CloseRequested`, `Moved`, `Floated`, `Docked`, `MaximizeToggled`,
  `AddRequested`, флаги `layout_changed()` / `is_dragging()`.
- **Докинг выключен по умолчанию** (`DockConfig::docking_enabled = false`):
  фиксированная раскладка — сплиты и вкладки, без перетаскивания панелей
  между группами, сплита, выноса и возврата; ресайз разделителей
  (`resizable_splits`), перестановка и закрытие вкладок остаются. Запреты
  уровня панели: `DockPanel::allow_docking` / `allow_float` / `closable`.
- Перетаскивание (с флагом): отрыв вкладки от ленты (`tear_off_distance`),
  цели — «компас» над группой (центр / лево / право / верх / низ), кнопки у
  краёв всей области, лента чужой группы, плавающее окно; превью места
  сброса; сброс мимо целей — вынос в окно; перетаскивание окна за заголовок
  на цель — возврат в док; `Esc` отменяет.
- Контекстное меню вкладки: «открепить в окно», «вернуть в док» (в группу,
  откуда вынесли), «развернуть / восстановить», «закрыть».
- Разворот группы на всю область (двойной клик по вкладке, меню,
  `set_maximized` / `toggle_maximize`); фокус группы с полосой-акцентом.
- Разделители: минимальный размер групп (`min_group_size`, с учётом
  вложенных сплитов), двойной клик — 50 %, NaN-доли нормализуются.
- Программное API: `split`, `push`, `add_to_group`, `add_floating`,
  `move_panel(DockTarget)`, `float_panel`, `dock_panel_back`,
  `dock_floating`, `remove_panel`, `set_active`, запросы панелей, групп и
  прямоугольников прошлого кадра.
- Раскладка: `DockLayout` / `LayoutNode` / `GroupLayout` /
  `FloatingLayout` со стабильными `PanelId` (`PanelId::named` — FNV-1a);
  `layout()`, `from_layout(layout, make)`, `apply_layout(layout)`; фича
  `serde`.
- `DockTheme` (пресеты `dark()` / `light()`) — все цвета дока и вложенные
  `TabTheme` / `WindowTheme`; мост палитры — `egui_theme_kit::widgets::
  dock_theme` (фича `dock`).
- `DockConfig` — числа нормализуются каждый кадр
  (`egui_mods_core::sanitize`), подписи — `DockLabels`.
- AccessKit: `Splitter` у разделителей, `TabPanel` у тела активной панели,
  `Group` у области; ленты и окна — роли `egui-tabs` / `egui-window`.
- Демо `dock-demo` (переключатель докинга, сохранение / восстановление
  раскладки, тёмная / светлая тема) и headless-тесты на `egui-test-rig`.
