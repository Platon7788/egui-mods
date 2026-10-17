# Что дальше (открытые пункты, 13.10.2026)

Здесь только незакрытая работа. Сделанное — в `CHANGELOG.md` крейтов,
контракты для потребителей — в их `README.md` и `docs/MIGRATION.md`.
Перед любой новой работой — `bash scripts/check.sh` (и матрица проверок
useful-lib из её `NEXT.md`); правила — [`AGENTS.md`](../AGENTS.md).

## Профайлер (главная незавершённая работа)

Полная замена puffin + Tracy: ядро в соседнем репозитории `../useful-lib`
(`prof-core`, `prof-fast`, `prof-cli`, `prof-shm`, `prof-symbols`), UI — здесь
(`egui-prof`, `prof-viewer`). Всё сделанное уже в `master` обоих репозиториев.

- **Точка входа:** [`../useful-lib/prof-core/docs/NEXT.md`](../../useful-lib/prof-core/docs/NEXT.md) — порядок фаз, как проверять.
- **Нормативный спек:** [`../useful-lib/prof-core/docs/SPEC.md`](../../useful-lib/prof-core/docs/SPEC.md) — решения пользователя §13 обязательны, долги §14.

| Шаг | Крейт | Суть |
|---|---|---|
| Фаза 3, хвост | `egui-prof` | граф вызовов на `egui-graph` |
| Вьюер | `prof-viewer` | докинг на `egui-docking`, сохранение раскладки |
| Стеки, развитие | `egui-prof` | горячие стеки в флейм-графе («откуда вызывается» деревом), символы в экспорте Chrome, предзагрузка модулей захвата в фоне при открытии файла |
| Границы ресурсов | `egui-prof` | metadata COW / последние pending owners, общий RSS и весь кадр UI без жёсткого cap; хвосты времени на больших Unicode-входах; CLI auto-hot Source может сохранить шаг Scope (P2) |
| Native acceptance | `egui-prof`, `prof-viewer` | полные PDB, живой SHM, IME/DPI, multi-viewport |

## eframe/glow: PR #8461 в eframe 0.37.0 — осталась нативная проверка

[PR #8461](https://github.com/emilk/egui/pull/8461) слит 2026-10-06; итоговый
[commit `0ac5a6a`](https://github.com/emilk/egui/commit/0ac5a6a7faf0ac6c8907890e88a02fb9b647383b)
отслеживает viewport, на поверхности которого GL-контекст действительно сделан
current, и учитывает уничтожение поверхности (переносить в приложение только
shortcut «одно окно» нельзя). Workspace переведён на `eframe 0.37.0`: в его
`native/glow_integration.rs` (строки 1123–1163) отслеживается `current_viewport`
и сбрасывается в `None` при make-not-current — эквивалент `0ac5a6a`, сверено по
исходнику релиза. Первые два пункта ниже выполнены; открыта нативная проверка.

Область: `prof-viewer` и демо с eframe feature `glow` (`eframe::run_native`).
`egui-host` и VectRE на wgpu не затронуты. Обновление одного `glow` eframe не
заменяет. Политика — только released stable: без git/main override и
локального patch.

Приёмка (первые два пункта закрыты переходом на 0.37.0):

- Проверить в исходнике конкретного релиза итоговый commit или эквивалент
  (actual current viewport, инвалидация tracking при уничтожении поверхности);
  ссылки на merged PR недостаточно.
- Согласованно обновить egui/eframe-семейство и `Cargo.lock`, проверить
  ограничения path-потребителей, пройти `bash scripts/check.sh`.
- На Windows с настоящим eframe/glow: одно и несколько окон,
  immediate/deferred viewports, закрытие и повторное открытие дочернего окна,
  доступные suspend/resume; корректность изображения и lifecycle, CPU — парными
  замерами до/после в одинаковой конфигурации. Недоступный переход отметить
  непроверенным. Headless Rig native GL context switches не проверяет.

Статус: **не применено; ожидает релиза и проверок**.

## VectRE

- Заявки и ответы обеих сторон — [`VECTRE-FEEDBACK.md`](VECTRE-FEEDBACK.md)
  (правит и сторона VectRE).
- DOCK-1 / HOST-1: контракт отдельного splitter, `system-fonts` и хоста —
  [VECTRE-DOCK-HOST](VECTRE-DOCK-HOST-2026-10-11.md); открыт раздел
  «Acceptance интеграции VectRE» в
  [HOST-DISPLAY-AUDIT](HOST-DISPLAY-AUDIT-2026-10-11.md) (реальный App на
  `egui-host`, физические DPI/герцовки/RDP/IME/Narrator, hardware vs WARP).
- `egui-listing`: внедрение в VectRE сохранения bulk marks, восстановления
  interrupted draft, optional `LineId`/revisions и managed xrefs
  ([MIGRATION](../egui-listing/docs/MIGRATION.md)); compile compatibility
  сама этого не внедряет.

## egui-listing: semantic Copy

`input::pressed` проверяет только `consume_shortcut`, а egui-winit 0.37.0
заменяет голый Ctrl+C на `Event::Copy` и не публикует `Key::C` (Ctrl+Shift+C
с 0.37 приходит как `Key::C`, #8668). `State::set_clipboard_shortcuts(false)`
(#5615) отключает замену на весь хост и ломает копирование в `TextEdit` —
не решение.
Нужно согласовать semantic Copy с настраиваемым `KeyMap`, copy-as и
владением редактора (в table/tree уже исправлено); raw-Key headless тест
этого не ловит.

## code-editor

Штатный `TextEdit` копирует текст на правке и хранит до 100 полных снимков
undo (программная правка клонирует историю: egui отдаёт undoer только копией);
редактор не виртуализирован. Native IME/DPI не заявлены проверенными.
API и границы — [README](../code-editor/README.md).

## Native QA (headless не заменяет)

Отдельным этапом на живом окне: multi-DPI, IME, screen reader/AccessKit,
touch, multi-viewport и замеры настоящего renderer потребителя для
`egui-window`, `egui-docking`, `egui-vtable`/`egui-vtree`, `egui-listing`,
`egui-modal`, `egui-tabs`, `egui-graph`, `egui-hex` и тем.
