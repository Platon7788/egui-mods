# Миграция egui-dock-lite 0.1 -> egui-docking 0.2

Выпуск 0.2.0 стабилизирует публичный API. Переходных прослоек нет: старые
имена удалены. Ниже — каждое изменённое имя и сигнатура. Подробности и
причины — в `CHANGELOG.md`.

## Имя крейта

| Было | Стало |
|---|---|
| `egui-dock-lite = { path = "../egui-dock-lite" }` | `egui-docking = { path = "../egui-docking" }` |
| `use egui_dock_lite::…` | `use egui_docking::…` |

## Ошибки операций

Новые типы: `DockError` (`#[non_exhaustive]`, `Copy`) и `Rejected<T>` (ошибка
плюс все переданные панели).

| Вариант `DockError` | Когда |
|---|---|
| `UnknownPanel(PanelId)` | панели нет |
| `UnknownGroup(GroupId)` | группы нет (в том числе как цели) |
| `NotDocked(GroupId)` | нужна группа дерева, дано плавающее окно |
| `NotFloating(GroupId)` | нужно плавающее окно, дана группа дерева |
| `InvalidTarget` | `Center` для сплита; перенос в свою группу / окно; `Float` как цель возврата; окно в само себя |
| `EmptyPanels` | пустой набор там, где нужна хотя бы одна панель |
| `SplitBudget` | сплит превысил структурный предел дерева |

## Программные операции

| 0.1 | 0.2 |
|---|---|
| `split(g, zone, f, panels) -> Option<GroupId>` (отказ уничтожал панели) | `split(g, zone, f, panels) -> Result<GroupId, Rejected<T>>` |
| `try_split(g, zone, f, panels) -> Result<GroupId, Vec<DockPanel<T>>>` | удалён; используйте `split` и `Rejected::into_panels()` |
| `add_to_group(g, p) -> Result<(), DockPanel<T>>` | `add_to_group(g, p) -> Result<(), Rejected<T>>` (`rejected.into_panels()` вместо панели) |
| `add_floating(panels, rect) -> Option<GroupId>` | `add_floating(panels, rect) -> Result<GroupId, DockError>` (`None` -> `Err(EmptyPanels)`) |
| `move_panel(p, t) -> bool` | `move_panel(p, t) -> Result<(), DockError>` |
| `dock_floating(g, t) -> bool` | `dock_floating(g, t) -> Result<(), DockError>` |
| `float_panel(p, rect) -> bool` | `float_panel(p, rect) -> Result<GroupId, DockError>` (id нового окна) |
| `dock_panel_back(p) -> bool` | `dock_panel_back(p) -> Result<(), DockError>` |
| `set_active(p) -> bool` | `set_active(p) -> Result<(), DockError>` (повтор для активной — `Ok`) |
| `set_maximized(Option<GroupId>) -> bool` | `set_maximized(Option<GroupId>) -> Result<(), DockError>` |
| `toggle_maximize(g) -> bool` | `toggle_maximize(g) -> Result<bool, DockError>` (`Ok(true)` — теперь развёрнута) |
| `push(p) -> GroupId` | без изменений |
| `remove_panel(p) -> Option<DockPanel<T>>` | без изменений |

Правило замены: `if dock.move_panel(..) { .. }` -> `if dock.move_panel(..).is_ok() { .. }`;
`assert!(dock.set_active(..))` -> `dock.set_active(..).unwrap()`.

## Запросы

| 0.1 | 0.2 |
|---|---|
| `docked_groups() -> Vec<GroupId>` | `docked_groups() -> impl Iterator<Item = GroupId> + '_` |
| `floating_groups() -> Vec<GroupId>` | `floating_groups() -> impl ExactSizeIterator<Item = GroupId> + '_` |
| `group_panels(g) -> Vec<PanelId>` | `group_panels(g) -> impl Iterator<Item = PanelId> + '_` |

`v[0]` -> `.next().unwrap()`; `v.len()` -> `.count()` (для `floating_groups`
— `.len()`); `v.is_empty()` -> `.next().is_none()`; сравнение с `Vec` ->
`.collect::<Vec<_>>()`. Итератор заимствует док: чтобы менять док в цикле,
сначала соберите id.

## Восстановление раскладки

| 0.1 | 0.2 |
|---|---|
| `from_layout(&l, make) -> Self` (при отказе пустой док, чужая панель уничтожалась) | `from_layout(&l, make) -> Result<Self, RestoreError<T>>` |
| `try_from_layout(&l, make) -> Result<Self, LayoutError>` | удалён; `from_layout(..)` (`.map_err(\|e\| e.error())`) |
| `try_from_layout_with(&l, limits, make) -> Result<Self, RestoreError<T>>` | `from_layout_with(&l, limits, make)` |
| `apply_layout(&l)` (молча) | `apply_layout(&l) -> Result<(), LayoutError>` |
| `try_apply_layout(&l) -> Result<(), LayoutError>` | удалён; `apply_layout(&l)` |
| `try_apply_layout_with(&l, limits)` | `apply_layout_with(&l, limits)` |

Фабрика `make` по-прежнему возвращает `None` для исчезнувших панелей
(пропускаются без ошибки).

## Снимок раскладки

| 0.1 | 0.2 |
|---|---|
| `DockLayout { root, floating, maximized }` (литерал) | `DockLayout::new(root, floating)` + `.with_maximized(id)`; структура `#[non_exhaustive]`, поля читаются и присваиваются |
| — | `DockLayout::version`, `DockLayout::VERSION == 2` |
| `LayoutNode::Group(GroupLayout { panels, active })` | `LayoutNode::from(GroupLayout::new(panels).with_active(id))`; `LayoutNode::split(axis, ratio, a, b)`; `LayoutNode` — `#[non_exhaustive]` (в `match` ветка `_`) |
| `FloatingLayout { group, pos, size }` (литерал) | `FloatingLayout::new(rect, group)` + `.with_collapsed(b)` + `.with_home(id)`; поля `collapsed`, `home` |
| `LayoutError` (3 варианта + `FactoryIdMismatch`) | + `UnsupportedVersion(u32)` |

JSON формата 0.1 (без `version`, `collapsed`, `home`) читается как версия 1.
Версия `0` и версия новее `DockLayout::VERSION` отклоняются. Сеттеры типов
раскладки — `with_maximized`, `with_active`, `with_collapsed`, `with_home`.
`Rejected<T>`: `error()`, `panels()`, `into_panels()`, `into_parts()`.

## Остальное

| 0.1 | 0.2 |
|---|---|
| `DockPanel::allow_docking(b)` | `DockPanel::allow_dock(b)` |
| `DockPanel::closable(b)` | `DockPanel::allow_close(b)` |
| `DockPanel::set_allow_docking(b)` | `DockPanel::set_allow_dock(b)` |
| `DockPanel::set_closable(b)` | `DockPanel::set_allow_close(b)` |
| `match` по `DockTarget` без ветки `_` | `DockTarget` — `#[non_exhaustive]`: добавьте `_` |
| разделитель фокусировался по Tab без действия | не фокусируется; клавиатура — `DockConfig { keyboard_splitters: true, .. }` |

`DropZone` и `SplitAxis` остаются исчерпывающими. `DockConfig`, `DockLabels`,
`DockTheme` не менялись по форме (новое поле `keyboard_splitters` имеет
значение по умолчанию `false`; код с `..Default::default()` собирается как
раньше, литерал без `..` потребует нового поля).
