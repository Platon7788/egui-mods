# Модернизация после аудита

Исходный аудит относится к `ab1c3753` и сохранён как историческая оценка:
[AUDIT-2026-10-07.md](AUDIT-2026-10-07.md). Его диагностические пробы
намеренно утверждают старые дефекты; после исправлений запускать их как
приёмочные тесты нельзя. Рабочие регрессии находятся в `tests/dock.rs`.

## Принятые решения

Инварианты выбора: владельцы не теряются, UI получает точное событие
владельца жеста, snapshot соответствует save-сигналу, idle не опрашивается
таймером. Полная arena/renderer замена не требовалась. При восстановлении
владельцы передаются без пользовательских `TabItem` callbacks; ошибки
бюджета выявляются до передачи. Паника пользовательского `Drop` или OOM
не являются транзакцией, которую библиотека обещает откатить.

- D01–D04: Primary release сохраняет собственную координату даже перед
  поздним hover/PointerGone. Потеря native/UI eligibility, владельца,
  источника или разрешения отменяет docking. Splitter меняет геометрию до
  отрисовки детей, сохраняя прежний приоритет зоны захвата.
- D05–D07/D10: назначен один keyboard owner; float target берётся по
  фактическому порядку слоёв egui. Активная вкладка входит в сохранённый
  layout и выдаёт `layout_changed`. Tiny/неконечные цели скрываются;
  публичные fraction/size нормализуются.
- D08–D09: `TabControl::take_all_items` не вызывает `TabItem`, pool
  восстановления индексируется без повторных линейных удалений.
  Программно удалённые окна очищаются при следующем `dock_area`;
  `DockState::forget_ui_state(ui, salt)` предназначен для окончательной
  утилизации дока в том же UI namespace, сохраняя данные панелей.
- D11: subtree minimum вычисляется одним postorder проходом за кадр;
  числовые defaults не строят строки; адаптированная tabs-конфигурация
  переиспользуется. Проверяется парным `tests/idle_cost.rs`, не обещанием FPS.
- D12: `LayoutLimits` по умолчанию — depth 128, nodes 4096, panel occurrences
  100000. `DockLayout::validate` итеративный; `try_from_layout` и
  `try_apply_layout` проверяют бюджет до фабрики/передачи владельцев.
  Runtime split ограничен структурным бюджетом. Стресс первоначально
  обнаружил Windows debug stack overflow на крупном enum; boxed leaf
  уменьшил узел, и тот же сценарий глубины 128 прошёл без увеличения стека.

## API и миграция

Разделитель меняет геометрию в текущем кадре, но выдаёт `layout_changed`
один раз при завершении или отмене изменённого жеста. Последний допустимый
размер сохраняется; возврат native focus с зажатой кнопкой не возобновляет
отменённый жест. Это исключает сохранение snapshot на каждом движении мыши.

Предпочтительны `try_apply_layout` / `try_from_layout`: ошибка возвращается
как `LayoutError`. Совместимый `apply_layout` при отказе оставляет док
неизменным; `from_layout` возвращает пустой док. `try_split` возвращает
отклонённые панели в `Err(Vec<DockPanel<T>>)`; старый `split` потребляет
аргумент при отказе. Все программные операции остаются решением приложения
и не подчиняются UI-запретам docking/float/close. PanelId должен быть уникален,
фабрика должна вернуть панель с запрошенным id.

Внешнее приложение ограничивает сырой JSON **до** serde: проверка уже
созданного `DockLayout` не ограничивает расходы десериализации. Бюджет
раскладки не является лимитом байтов прикладных панелей или временем callback.

## Проверки и предел доказательства

Исходный полный workspace gate прошёл. Новые 10 dock регрессий сначала
падали на исходной реализации, затем прошли; добавлены actual Z-order,
pre-validation и ownership/deep-tree проверки. Финальный полный gate прошёл:
all/default/no-default 1989/1896/1890 passed, 28/27/27 ignored; fmt, три
Clippy, rustdoc, ThemeKit matrix и Window/persistence — PASS.
Все workspace examples собраны. Парные замеры и общий итог —
[отчёт](../../docs/WIDGET-QUALITY-2026-10-08.md).
Headless CPU не доказывает native renderer FPS, DPI/IME, touch, screen reader
или multi-viewport UX. Keyboard-only docking остаётся отдельным UX расширением.

Also: dock panels/app factories/layout serde/tabs/window/theme consumers — served;
active/floating/hidden/maximized/defer-close/permanent removal — served;
native DPI/IME/touch/screen reader/multi-viewport — refused as unrun QA;
unbounded raw deserialization/app callbacks — refused as library guarantees.
| Frame change: локальные исправления и compact node — kept по регрессиям;
полная arena/renderer замена — refused без подтверждённой необходимости.
