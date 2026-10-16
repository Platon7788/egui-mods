- [x] 1.1 Аудит шапки, узких колонок, меню и resize; независимые header_align,
  per-column resizable, max и padding_x с прежними умолчаниями.
- [x] 1.2 Общая реализация для vtable/vtree, README/CHANGELOG и регрессии.
- [x] 1.3 Проверки модов и потребителя E-NxT; визуальный просмотр native-демо.
  Полный scripts/check.sh прошёл; последние API дополнительно проверены
  целевыми all-features тестами и clippy во всех трёх конфигурациях.

- [x] 1.4 2026-10-16: E-NxT input regressions — keyed row press/double-click
  during streaming, full code-editor viewport hit-test; fixtures and full gate.
  Полный bash scripts/check.sh завершён успешно: all/default/no-default,
  rustdoc, матрица feature bridges и host/window isolation.

- [x] 1.5 2026-10-16: независимый TabItem::icon_color для статусов соединений,
  regular/pinned/fallback регрессия, README/CHANGELOG/design.
  Регрессия прошла отдельно и в all-features прогоне; fmt, clippy во всех
  трёх конфигурациях и отдельный rustdoc -D warnings прошли.
- [x] 1.6 Завершить полный bash scripts/check.sh для изменения icon_color. (2026-10-16: полный гейт зелёный на дереве с 970aca0, target 30 ГБ)
  Прогон остановлен по просьбе пользователя поставить работу на паузу:
  all-features тесты ещё выполнялись, итогового OK нет. Лог (локальный,
  не в git): target/check-tools-20261016.log; отдельный rustdoc:
  target/tools-rustdoc94.log. Предыдущий полный gate для 1.4 был успешен.
  По запросу пользователя текущая реализация закоммичена для продолжения
  работы Claude; active change не архивирован.

- [x] 1.6 2026-10-16: vtree-паритет с 8063b81/1058638 — keyed identity строки
  через пересборку арены, remap_by_key, bulk expand/reveal_node, обход арены,
  view_rows, тесты колонок дерева (1.2 закрыт тестами); диск: profile.dev
  line-tables-only, check.sh CARGO_INCREMENTAL=0 + лимит target.
