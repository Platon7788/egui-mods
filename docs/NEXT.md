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

## OpenGL (glow) в workspace — снят (2026-10-18)

`prof-viewer` на egui-host (wgpu: DX12 → WARP), все демо — eframe с
`wgpu_no_default_features` и wgpu `dx12` + `wgsl` (как у egui-host): glow и
GL-бэкенд wgpu-hal в графе отсутствуют. Прежний пункт про eframe/glow
(PR #8461, нативная проверка переключения GL-контекста) снят вместе с glow.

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

## egui-radial

Этапы 1–2 (`Orbit`, `HexOrbit`, `HexField`, четыре размещения) готовы и описаны в
[`egui-radial/README.md`](../egui-radial/README.md) и
[`RADIAL-INTEGRATION.md`](RADIAL-INTEGRATION.md) (раздел «Соты»). Открыто:

- **этап 3 — следующий** (`Fan`), затем этап 4 (`Wheel`) (спека, раздел 9); `Arrangement` публикуется после этапа 3;
- профилирование выполнено ([`RADIAL-PERF.md`](RADIAL-PERF.md)); перемерить CPU окна на свободной машине;
- этапы 1–2 прошли ревью, финальный гейт и приёмку в реальном окне; открыто: нативная проверка в Vailcore, проход полировки (оттенки, прозрачность, анимации) по заметкам пользователя;
- известные пределы сот (этап 2): призраки закрепления в HUD рисуются кругом размера хаба даже для свёрнутого `HexOrbit` (доделать в этапе 3 вместе с `Fan`); одно выделение на кадр на наведённую заглушку при `lens(false)`; `Scene` читает колесо раньше панели (`pan(true)` в `show_in` внутри `Scene`); касания не проверялись; слой с преобразованием для `Tiny`-списка не проверен; при `pan(true)` наведение на пустое место сдвигает поле до ~14 pt, на тяге параллакс держится; невидимый фокус-хаб `HexField` опирается на поведение egui 0.37 — при обновлении egui проверять первым;
- известные пределы: клик в первые 0,55 с раскрытия может попасть в ещё невидимый узел; при A→B→C быстрее закрытия дорисовываются только чипы B; значения анимаций egui и записи `Areas` слоёв по новым `Id` egui не убирает (память экземпляра крейта убирается — Task 21);
- отложено из демо: статус при активном фильтре показывает выбранный узел другой страницы вместо первого совпадения.

## Native QA (headless не заменяет)

Отдельным этапом на живом окне: multi-DPI, IME, screen reader/AccessKit,
touch, multi-viewport и замеры настоящего renderer потребителя для
`egui-window`, `egui-docking`, `egui-vtable`/`egui-vtree`, `egui-listing`,
`egui-modal`, `egui-tabs`, `egui-graph`, `egui-hex` и тем.
