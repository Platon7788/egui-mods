# Changelog

## Не выпущено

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
  исправлений этой модернизации: `docs/AUDIT-2026-10-07.md`.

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

- `egui-dock-lite` — лёгкий докинг панелей в духе IDE на `egui-tabs` +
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
