# Changelog

## Не выпущено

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
