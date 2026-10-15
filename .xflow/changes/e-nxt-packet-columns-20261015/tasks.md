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
