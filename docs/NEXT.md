# Что дальше (открытые пункты, 09.11.2026)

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

Этапы 1–4 построены, прошли ревью и приёмку в реальном окне: `Orbit`,
`HexOrbit`, `HexField`, `Fan`, `Wheel` и четыре размещения; `Arrangement`
опубликован (`egui_radial::arrange`, `CustomView` не публикуется). Описание —
[`egui-radial/README.md`](../egui-radial/README.md) и
[`RADIAL-INTEGRATION.md`](RADIAL-INTEGRATION.md) (разделы «Соты», «Веер»,
«Колесо»); спека — [`superpowers/specs/2026-11-01-egui-radial-design.md`](superpowers/specs/2026-11-01-egui-radial-design.md)
(§9.3, §9.4 — пределы); план — [`superpowers/plans/2026-11-03-egui-radial-stage34.md`](superpowers/plans/2026-11-03-egui-radial-stage34.md).
Сценарии съёмки реального окна — [`scripts/radial-acceptance/`](../scripts/radial-acceptance/README.md)
(двигают настоящую мышь). Открыто (09.11.2026):

1. **Сверки с макетом нет.** Файлы макетов v5/v7 утрачены (артефакты claude.ai
   `CNJEaRjApd1o66BKKThKKo`, `5tC1qqCmZRMZBBnn2hRrBe` — вне репозитория);
   критерий вида 8 («макет / наше / решение») для веера и колеса не проверен.
2. **Касание** не проверялось и не заявлено (тап шлёт `PointerGone` в том же
   кадре; жест пальцем не пробовали).
3. **Потеря фокуса окна посреди жеста** колеса в реальном окне не пробовалась
   (только стенд `focus_lost_cancels_gesture`).
4. **DPI 125 % / 150 %:** приёмка шла при 100 %; дробный `ppp` 1,25 / 1,5 не
   проверен — ни вид (контуры, подписи), ни швы выпуклых частей подложки веера
   (только модель растеризатора) и шов ступени ряда на реальном GPU.
5. **Контур 1 px размыт** на осевых рёбрах (два пикселя по ~50 %, привязки к
   пиксельной сетке нет; `paint::poly::outline_inside`, общий у веера и колеса;
   заметно у хаба в фокусе в светлой теме). Там же: плитка колеса без места под
   бейдж бейдж не рисует; зазоры между секторами прозрачны.
6. **`FAN_BASE` в узкой док-панели (R-F12):** квадрат веера включает ряд детей и
   в `Plates`, поэтому в окнах уже 304 pt веер мельче v7 (220 × 480: `k` 0,72
   против 0,85), карточка в узкой панели уступает строке состояния. Опровергло бы:
   жалоба потребителя с узкой док-панелью — тогда `base_side` по модели.
7. **Веер в узких окнах и подписи (не сделано, меняет утверждённый вид v7):** при
   `k < 0,75` бейджи ячеек пропадают; в панели 220 ряд детей крупнее родителей;
   режима «значок + сокращение» (`fit_label`/`MIN_CHARS` колеса) в ячейках и ряду
   детей нет — `RowLabels::Abbr` и «ряд с сокращениями» `FanChildren::Auto`
   рисуют только значки. Вводить — с приёмкой глазами при `k = 1` и в узкой панели.
8. **Narrator / AccessKit** с экранным диктором вручную не проверялись (дерево
   покрыто тестами `keys_a11y`).
9. **Реальное окно, замеры:** CPU простоя, кадры и 10-минутный прогон колеса
   (`RADIAL_DEMO_PERF=wheel*`) не измерялись; CPU окна веера и орбиты — перемерить
   на свободной машине ([`RADIAL-PERF.md`](RADIAL-PERF.md)); один 10-минутный
   прогон `fanhud` останавливался (повтор без остановки, причина не выяснена).
10. **Прочие пределы веера** (спека §9.3): доля поглощённого вне формы в `show_in`
    4,6 % при допуске 5 %; страницы детей («ещё…») в живом окне не проверены;
    выбора ребёнка по углу с клавиатуры нет; призраки закрепления (тон на глаз,
    девять перекрываются, активный закрыт веером); подложка тонкая на очень
    светлом/тёмном фоне радара.
11. **Унаследованное из этапов 1–2:** egui не освобождает записи `Areas` по `Id`;
    `is_pointer_over_egui` отстаёт на кадр (читать `RadialOutput::pointer_over`);
    `Scene` читает колесо мыши раньше панели (`pan(true)` в `show_in` внутри
    `Scene`); слой с преобразованием для `Tiny`-списка не проверен; невидимый фокус-якорь
    `HexField` опирается на поведение egui 0.37 — при обновлении egui проверять
    первым; нативная проверка в Vailcore и проход полировки (оттенки,
    прозрачность, анимации) по заметкам пользователя.

Перед сборками — `df -h /d` (диск D бывает почти полон).

## Native QA (headless не заменяет)

Отдельным этапом на живом окне: multi-DPI, IME, screen reader/AccessKit,
touch, multi-viewport и замеры настоящего renderer потребителя для
`egui-window`, `egui-docking`, `egui-vtable`/`egui-vtree`, `egui-listing`,
`egui-modal`, `egui-tabs`, `egui-graph`, `egui-hex` и тем.
