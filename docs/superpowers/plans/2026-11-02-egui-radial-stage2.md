# egui-radial, этап 2 (HexOrbit и HexField) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Два новых вида крейта `egui-radial` на общем движке — `HexOrbit` (12 сот на `ring(2)` вокруг шестигранной карточки хаба) и `HexField` (37 сот `ring(0..=3)` с лупой, параллаксом, тягой поля и слотами) — с теми же размещениями, моделью, состоянием, событиями, клавиатурой и доступностью, что у `Orbit`; критерии H1–H9 спеки.

**Architecture:** Конфигурация `Orbit` выносится в общий `view::Core`; три публичных билдера (`Orbit`, `HexOrbit`, `HexField`) получают одинаковые билдеры ядра и размещения из макросов, а размещения (`place::*`) работают через `&dyn Arrangement` и `ViewOpts`. Движок узнаёт «позиции» (место узла в фиксированной сетке сот), свободные слоты (`ItemKind::Free`, `TargetKey::Free`) и заглушки; раскладки сот — чистые функции в `arrange/hex.rs`; рисование сот — `paint/hex.rs` (картинка отдельно от хита: лупа и параллакс меняют только её); тяга поля — `engine/pan.rs`.

**Tech Stack:** Rust 1.99, edition 2024, egui/epaint/emath 0.37, `egui-mods-core`, `smallvec`, `egui-test-rig` (dev), AccessKit через egui.

**Spec:** `docs/superpowers/specs/2026-11-01-egui-radial-design.md` (§4, §5.1а, §5.3, §5.5, §7.5, §7.7, §7.9, §8, §9.2, §10, §13). Спека нормативна; где план уточняет её (раздел «Ruling»), Task 14 вносит уточнение в спеку. Макет: https://claude.ai/artifact/EWh8y6L8oKQpw9c9AZdtvL (копия кода — `scratchpad/radial_v2.html`, виды `hexorbit` и `field`). Прошлый план (формат, этап 1): `docs/superpowers/plans/2026-11-01-egui-radial.md`.

`scratchpad` ниже — `C:\Users\Platon\AppData\Local\Temp\claude\D--GitHub-Rust-Projects-egui-custom-mods\329fcd4c-4ef8-4a64-b32e-a3dd597182bb\scratchpad`.

## Global Constraints

- Rust 1.99, edition 2024; `unsafe` запрещён (`[lints] workspace = true`; счётные аллокаторы тестов — как уже сделано в `tests/stress.rs`, `tests/budget.rs`).
- Зависимости крейта: только `egui`, `egui-mods-core`, `smallvec` (+ `serde` за фичей). **Нет зависимости от `egui-nav`** — страж в `scripts/check.sh`.
- `Arrangement` и всё в `arrange` остаётся `pub(crate)` до закрытия этапа 3 (спека §5.1а).
- Комментарии и документация в коде — по-русски; README — английский; CHANGELOG («Не выпущено») — по-русски.
- Всё необязательное выключено по умолчанию: `pan`, `slots`, `shortcuts`, `movable`, `wheel_step`, `pinning`, `backdrop`, `hold_to_confirm`; выключенное не меняет поведение и не стоит кадров. Лупа и параллакс — часть вида `HexField` (не возможности ввода): включены, выключаются `lens(false)`/`parallax(false)` (Ruling R3).
- Простой = 0 кадров: после любого триггера `repaint_delay == Duration::MAX` в бюджете таблицы `tests/idle.rs`; лупа и параллакс просят кадры только пока идёт их анимация (0,2 с), неподвижный указатель над полем — 0 кадров.
- Состояния — сменой цвета внутри формы; фокус — 1 px по контуру внутри формы; заливок акцентом нет (макет красит слот под курсором `accent-soft` — у нас нет); форма картинки не растёт от наведения (растёт только от лупы, и это не меняет хит).
- Числа из публичных конфигов/состояния (`RadialState::pan`, `slots`, размеры) — через `egui_mods_core::sanitize`; NaN/∞/отрицательное не паникует и не рисует не конечных фигур.
- Аллокации: сборка модели и кадр движка — 0 на узел; рисование — число выделений за кадр не растёт с числом сот (тест `steady_allocations_do_not_scale_with_nodes` расширяется на соты).
- Бюджет: кадр egui целиком с `HexField` (37 сот, лупа движется) и с `HexOrbit` (12) ≤ 1 мс release; `Engine::run` ≤ 0,3 мс на 64 узла.
- Работа в `master`, без веток и worktree; `git add` только своих путей (в дереве бывают чужие `.xflow/`, `.superpowers/`, `*-FEEDBACK.md`); без `git add -A`; коммиты многострочные — через файл в scratchpad и `git commit -F`; трейлер `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`; не пушить до Task 15.
- Cargo строго последовательно, `CARGO_INCREMENTAL=0`; параллельные сборки запрещены; параллельно агенты только читают/правят без cargo; своих `target` нет.
- Гейты каждой задачи (одной очередью): `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features`, `CARGO_INCREMENTAL=0 cargo clippy -p egui-radial --all-targets --all-features -- -D warnings`, `cargo fmt -p egui-radial -- --check` (rustfmt пишет LF — фантомные «M» от CRLF смотреть `git diff`, не откатывать checkout). При итерациях — `--test <имя>` с теми же фичами. Финал — `bash scripts/check.sh` целиком.
- Визуальная проверка — release-скриншот реального окна: `taskkill //F //IM radial-demo.exe` перед каждой пересборкой; `CARGO_INCREMENTAL=0 cargo build -p egui-radial --example radial-demo --release`; съёмка `powershell -File scratchpad\radial_shot.ps1 -Exe target\release\examples\radial-demo.exe -Env "<ПЕРЕМЕННЫЕ>" -Actions "<m:x,y;c:x,y;w:мс;s:путь>"` (Alt нельзя, фокус — через Shift); увеличение `python scratchpad\crop.py <in> <out> x0 y0 x1 y1 3`. Файлы снимков — только в scratchpad.
- **Критический просмотр снимков исполнителем — обязательный шаг каждой визуальной задачи** (урок этапа 1: вид списка `Tiny` переделывали, потому что снимки не оценили). Исполнитель сам открывает каждый снимок и увеличение ×3 и письменно (в отчёте задачи) отвечает по списку «Критерии вида» ниже; любой «нет» — исправить и снять заново до коммита.
- **Критерии вида** (для всех визуальных шагов): (1) современно и аккуратно — плоско, без теней, свечений и градиентов; (2) ничего не обрезано: подписи, бейджи, чипы, карточка хаба, строка состояния, соты у края квадрата (кроме намеренной обрезки сдвинутого поля по квадрату, R12); (3) состояния плоские: наведение/фокус/выбор/совпадение — только цвет внутри формы и контур 1 px внутри, без акцентных заливок; (4) зазор между сотами одинаковый (нарисованная сота 93 % клетки), в покое соты не налезают друг на друга; (5) текст и значки отцентрованы по правилу `egui_mods_core::text` (значок — по чернилам, подписи — по строке), не налезают на бейдж и полосу прогресса; (6) пунктир слотов ровный, углы шестигранника без «каши»; (7) сравнение с макетом — таблица «макет / наше / решение» по размерам сот, зазору, карточке хаба, пунктиру, бейджу, полосе прогресса, лупе (числа макета — из `scratchpad/radial_v2.html`, функции `V.hexorbit`, `V.field`, `hexPair`, CSS `.vis`, `.ph`, `.hubhex`); отличия допустимы только по правилам проекта (без акцентных заливок, без свечений) и записываются.
- Модели исполнителей: Opus — Task 1, 3, 4, 5, 8, 9, 12, 13; Sonnet — Task 2, 6, 7, 10, 11, 14; Task 15 — ведущий агент.

## Ruling (решения плана; Task 14 вносит их в спеку)

- **R1. Форма API.** Отдельные публичные типы `HexOrbit<'a>` и `HexField<'a>` рядом с `Orbit<'a>` (спека §5.1: «виды — публичные билдеры над `engine` + `Arrangement`»; §5.5: «свои у видов (`HexField::pan/slots`)»). Общее — модель `Radial`/`Node`/`Child`/`Hub`, `RadialState`, `RadialOutput`/`RadialEvent`, `Size`, `Host`/`Pinning`/`Placement`. Все три типа имеют **один и тот же** набор билдеров ядра (`style`, `size`, `selection`, `labels`, `capacity`, `filter`, `animate`, `animation_speed`, `enabled`, `align`, `focus`, `hub`, `backdrop`, `shortcuts`, `request_focus`, `movable`, `order`, `anchor`, `host`, `placement`, `pinning`, `dock_request_key`, `offset`, `close_on_click_outside`, `close_chips_on_click_outside`, `close_on_action`, `wheel_step`, `memory_ttl`), функцию `forget(ctx, id)` и размещения `show`/`show_in`/`show_hud`/`show_popup` — из макросов над `view::Core`, без копий кода. Свои билдеры: `HexOrbit::slots(bool)`; `HexField::{pan, slots, lens, parallax}(bool)`. Отвергнуто `Orbit::view(View::Hex..)`: билдеры `pan/slots/lens` у «орбиты» вводили бы в заблуждение, а этапы 3–4 (`Fan::corner`, `Wheel::open_at`) повторили бы проблему.
- **R2. Подписи сот — внутри клетки** под значком (как `lb2` макета: 10 pt при 480, по ширине ≤ 0,85 клетки, многоточие); режимы `Labels` и подавление классом — как у `Orbit`; у `HexField` подпись показывает ещё и лупа (`g > 0,5`). Название и подсказка: у `HexOrbit` — в карточке хаба (строки состояния нет), у `HexField` — строка состояния как у `Orbit`.
- **R3. Лупа и параллакс** включены у `HexField` (`lens(false)`, `parallax(false)` — выключить; у `HexOrbit` их нет). Лупа: `g = exp(−(d/σ)²)`, `σ = 68·k`, масштаб картинки `1 + 0,55·g`, сдвиг картинки от указателя `11·k·g`; центр лупы — указатель **без** сглаживания, сила лупы `0 ↔ 1` за 0,2 с (`animate_bool_with_time`, делится скоростью анимаций); лупа активна, только пока egui наводит **наш** виджет поля (сота, слот, площадь тяги) и нет тяги — заслонённое другим слоем поле лупу не включает.
- **R4. Параллакс:** картинка клетки сдвигается на `(указатель − центр квадрата) · 0,07 · (1 − g) · сила лупы` (к указателю); у клетки под указателем `g ≈ 1`, и параллакс её почти не трогает. Хит, раскладка, регистрация и AccessKit — по неподвижной форме клетки. Гарантия «цель не убегает» — оракул: при любой точке внутри поля нарисованная форма клетки `resolve(точка)` содержит точку.
- **R5. Тяга (`HexField::pan(true)`):** площадь тяги — виджет `Sense::CLICK | Sense::DRAG` на квадрат поля, регистрируется **первым** (ниже сот); `CLICK` нужен для двойного клика (поправка к §7.9, где сказано `Sense::drag()`). Тяга начинается с площади **и** с соты/слота/циклического узла (не с хаба, чипа, списка): когда egui решил тягу (`Response::dragged()`) и указатель ушёл от точки нажатия дальше `max_click_dist` (тот же порог egui — `ctx.options(|o| o.input_options.max_click_dist)`, спайк С1; тяга «по времени» без сдвига — не тяга). Решённая тяга снимает цель нажатия (удержание отменяется `HoldCancelled`, клика egui не выдаст). На время `pan(true)` квадрат поля — нарисованный элемент: поглощает нажатия и колесо (колесо шага над шагом при `wheel_step` работает), `pointer_over == true`, сквозной ввод к миру под полем выключен (документируется, §7.9).
- **R6. Пассивный ввод на время тяги:** лупа гаснет (сила → 0), наведение не подсвечивает и не меняет `hovered`, команд указателя нет, `set_state` слоя — квадрат поля; после отпускания всё возвращается со следующего кадра.
- **R7. Сдвиг поля:** `RadialState::pan` — в pt масштаба 480 (не зависит от диаметра), длина зажата `92`; не конечное → 0. На экране — `pan · k`. Во время тяги поле идёт за указателем сразу (в том же кадре — `Engine::relayout`); возвраты (двойной клик по площади, Home, сдвиг фильтром) — анимация 0,5 с (`animate_value_with_time` по осям, делится скоростью). Хит считается по показанному (анимированному) сдвигу — картинка и хит вместе, как в макете; цель нажатия — по сдвигу **прошлого прохода** (его видел пользователь, по нему же egui выбирает виджет): `resolve(p + (pan_now − pan_prev)·k)` (спайк С7). Во время тяги сдвиг — от точки нажатия: `pan_at_press + total_drag_delta() / k` (С2).
- **R8. Фильтр смещает поле:** при смене `first_match` на узел поля (не во время тяги) — `pan = −c · min(1, 92/|c|) · 0,6` (`c` — смещение клетки от центра, pt при 480), запоминается как «сдвиг фильтра»; фильтр очищен и `pan` с тех пор не трогали — назад к 0. Работает и при `pan(false)` (тогда это единственный источник сдвига, кроме приложения).
- **R9. У `HexField` нет хаба** (центр — первый узел, спека: «узлы от центра»): `HubKind::FocusOnly` — невидимый виджет фокуса на прямоугольнике центральной клетки, регистрируется перед сотами (клик достаётся соте), только при фокусируемости (`Focus::Tab`/`Manual`); `collapsed` игнорируется; `movable`/`pinning` игнорируются (ручки нет; документируется); roving при получении фокуса — центральная клетка; Home — центральная клетка и `pan → 0`. В классе `Hub` (< 160) рисуется шестигранная кнопка-хаб 1,75·S, нажатие — `HubClicked`.
- **R10. Слоты.** Позиции — индексы клеток вида (`HexOrbit`: 0..12 по `ring(2)` от верха по часовой; `HexField`: 0..37 — `ring(0)`, `ring(1)`, `ring(2)`, `ring(3)`). На странице: циклический узел — позиция `capacity − 1`; узел с `state.slots[k] == Some(id)` (k < capacity, не позиция циклического, не занята) — на позицию `k`; остальные — на свободные позиции по возрастанию. Свободные позиции `< capacity` при `slots(true)` — цели `ItemKind::Free` (`TargetKey::Free(k)`, нажатие/Enter/AccessKit Click → `RadialEvent::SlotRequested(k)`, роль `Button` «Свободный слот»); без `slots` — не цели (сквозной ввод). Заглушки (пунктир) рисуются у всех незанятых позиций: `HexOrbit` — все 12, `HexField` — `0..capacity`. Приложение на `SlotRequested(k)` добавляет узел и пишет `state.slots[k] = Some(id)`.
- **R11. Стрелки сот:** `HexOrbit` — по кольцу, как `Orbit`. `HexField` — 4 стрелки, ближайшая сота в конусе `cos > 0,45` (≈ ±63°), минимум `расстояние / cos`; ничья (|Δ| < 1e-3) — ближе к «столбцу» `column_x` (запоминается при первом ↑/↓, сбрасывается ←/→/Home/кликом), затем правее; Home — центральная; End — последняя по позиции. Так все шесть соседей достижимы: ← и → — запад/восток, ↑/↓ — северо-восток/северо-запад (юг) зигзагом по столбцу.
- **R12. Обрезка поля:** картинка `HexField` обрезается квадратом панели (`painter.with_clip_rect`), попадание — `square.contains(p) && shape.contains(p)`, прямоугольник регистрации — пересечение с квадратом (пустое — не регистрировать).
- **R13. Чипы:** `HexOrbit` — дуга радиуса 194·k вокруг центра под углом узла; `HexField` — радиус `|c| + 80·k` вокруг центра поля со сдвигом (чипы едут вместе с полем), у центральной клетки угол −90°; прижим к рамке — общий; список детей класса `Tiny` — общий движок без изменений.
- **R14. Дальние приглушены:** по расстоянию центра клетки (со сдвигом) от центра квадрата: > 150·k — картинка ×0,88 и значок/подпись ×0,55 непрозрачности; > 100·k — ×0,95 и ×0,8; фон и контур не меняются (цвет внутри формы).
- **R15. Рисование сот без аллокаций на соту:** заливки и контуры «неподнятых» сот (`g < 0,05`) — в один `epaint::Mesh` кадра через переиспользуемый `epaint::tessellator::Path` (сигнатуры проверить навыком `egui` до кода); «поднятые» лупой соты (обычно ≤ 7) — каждая своим мешем поверх, по возрастанию `g`; пунктир — отрезками `painter.line_segment`. Новых полей `RadialStyle` нет: метрики — константы `arrange/hex.rs` (спека §5.2), цвета — существующие токены.

**Поправки спайка этапа 2 (Task 1, `docs/RADIAL-SPIKE.md` «Этап 2: соты»; нормативны для Task 3–9).** R3, R4, R6, R9, R15 приняты, R5 и R7 уточнены:
- С1 (R5) — порог тяги `InputOptions::max_click_dist` (`ctx.options(|o| o.input_options.max_click_dist)`); поля `style.interaction.max_click_dist` нет.
- С2 (R5, R7) — сдвиг поля во время тяги от точки нажатия (`total_drag_delta()`), не сумма `drag_delta`: egui теряет путь до решения тяги (до 6 pt).
- С3 (R5) — egui может выдать в одном жесте `dragged()` **и** `clicked()` (уход из прямоугольника цели в пределах порога): клик засчитывается, тяга поля не начинается — условие расстояния обязательно.
- С4 (R5) — касание: неподвижное удержание > `max_click_duration` = `long_touched()`/`secondary_clicked()`; действия у сот нет, тяга этим касанием не начнётся (документировать).
- С5 (R5, R6) — в HUD при `pan(true)` `set_state` = квадрат поля (∩ клип) **каждый кадр**, а не только во время тяги (иначе колесо над пустым местом площади уходит `ScrollArea` мира, а клик поглощается).
- С6 (R5, `show`/`show_in`) — в том же слое площадь забирает клик и тягу, но не колесо: при `pan(true)` и `ui.rect_contains_pointer(квадрат)` вид гасит `ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO)` (спасает от объемлющей `ScrollArea`); `Scene`, в чьём содержимом лежит панель, колесо читает раньше — ограничение, документируется.
- С7 (R7) — цель нажатия по сдвигу прошлого прохода (см. R7); тест Task 9 `press_during_pan_animation_hits_shown_cell`.
- С8 (R3, R4) — указатель `InputState` экранный: центр лупы, параллакс и `resolve` — через `ctx.layer_transform_from_global(layer)`; `Response::hover_pos`/`interact_pointer_pos` уже в координатах слоя; прямоугольник `set_state` — в координатах слоя. Вращения слоёв нет.
- С9 (R6) — соседей во время тяги egui не наводит; тянущийся виджет остаётся `hovered()` — его подсветку гасит движок.
- С10 (R9) — клик мышью по любой соте (и центральной под хабом) снимает фокус с хаба; Space, как Enter, — `clicked()` хаба (roving-цели).

## Review Focus

Входы, которые спека подразумевает, но тесты задач могут не покрыть; каждой строке соответствует тест в указанной задаче.

1. Над `HexField`-HUD открыт popup (или окно egui): лупа не включается, соты не подсвечиваются, клик достаётся popup (Task 8: `lens_off_when_field_is_covered_by_popup`).
2. Тяга началась на шаге с `wheel_step` или на узле с `hold_to_confirm`: удержание отменяется без действия; колесо над шагом без тяги по-прежнему шагает (Task 9: `pan_from_hold_node_cancels_hold`, `wheel_step_still_works_with_pan_on`).
3. Смена размера/класса и мусор в `RadialState::pan` при сдвинутом поле: сдвиг сохраняется в масштабе 480, центр достижим, NaN → 0 без паники (Task 9: `pan_survives_resize_and_class_change`, `garbage_pan_is_zeroed`).
4. Фильтр меняется во время тяги или сразу после: поле не «дерётся» с рукой, сдвиг фильтра применяется только вне тяги (Task 9: `filter_does_not_shift_field_during_drag`).
5. `state.slots`: id узла на другой странице, скрытый узел, два слота на один id, индекс ≥ capacity, позиция циклического узла (Task 3: `slot_pins_survive_hostile_state`).

---

### Task 1: Спайк рисков этапа 2

**Files:**
- Modify: `egui-radial/tests/spike_input.rs` (дописать тесты с префиксом `s2_`), `docs/RADIAL-SPIKE.md` (раздел «Этап 2: соты» — таблица, механизмы, Ruling)

**Interfaces:**
- Produces: раздел `docs/RADIAL-SPIKE.md` «Этап 2» с ответами OK/ОПРОВЕРГНУТО и выбранным приёмом для Task 3–9 (регистрация под лупой, тяга против клика, попадание в шестигранник под преобразованием слоя, невидимый фокус-хаб, рисование сот без аллокаций).

Голый egui-код без виджета крейта, ввод — `egui-test-rig`, сцена как у спайка этапа 1 (экран 400 × 400, холст мира `CLICK | DRAG` в корне, «соты» — `ui.interact` прямоугольников клеток в слое HUD с `Areas::set_state` и в том же слое для `show_in`).

- [ ] **Step 1: Тесты (а) — картинка отдельно от хита:**
  - `s2_enlarged_picture_over_neighbor_does_not_steal_click` — клетка A нарисована ×1,55 поверх соседа B, клик в точку B внутри картинки A → `clicked` у B, не у A.
  - `s2_rect_moved_between_frames_hit_uses_previous_pass` — сдвиг прямоугольников клеток на 30 pt между кадрами (как анимация `pan`), нажатие в новом месте в кадре сдвига: какой виджет получил нажатие; записать, нужен ли фильтр `resolve` по свежим формам (ожидание: egui решает по прошлому проходу, фильтр `resolve` движка спасает).
  - `s2_set_state_hot_rect_is_hit_rect_not_picture` — `is_pointer_over_egui` над увеличенной картинкой вне хита соседей ложен/истинен строго по прямоугольникам регистрации.
- [ ] **Step 2: Тесты (б) — тяга против клика:**
  - `s2_press_on_node_move_below_click_dist_is_click_not_pan`, `s2_press_on_node_move_beyond_click_dist_is_drag_not_click` — узел `CLICK|DRAG` над площадью `CLICK|DRAG`; сдвиг `max_click_dist − 1` и `+ 1`.
  - `s2_long_still_hold_is_drag_by_time_but_not_moved` — нажатие без сдвига дольше `max_click_duration`: `dragged()` и сдвиг 0 (обоснование: тяга требует расстояния, R5).
  - `s2_double_click_on_area_reaches_area_not_node`, `s2_area_drag_blocks_canvas_in_hud_layer`, `s2_area_in_same_layer_click_goes_to` (записать, кто получает клик/тягу/колесо при `show_in` в слое холста).
  - `s2_other_widgets_not_hovered_while_dragging` — во время тяги с узла соседи `hovered() == false` (основа R6).
  - `s2_wheel_over_area_and_over_node` — куда уходит колесо (`ScrollArea` и `Scene`-подобный холст под HUD) над площадью и над узлом.
- [ ] **Step 3: Тесты (в) — попадание в шестигранник под преобразованием и масштабом:**
  - `s2_hex_hit_under_layer_transform_matches_oracle` — слою HUD задан `ctx.set_transform_layer(layer, TSTransform { scaling: 1.5, translation })`; точки сетки 0,5 pt в окне; `pointer.hover_pos()` в `Ui` слоя переводится в локальные координаты (проверить, делает ли это egui сам) и `Shape::Hex::contains` (копия формулы в тесте) совпадает с оракулом «точка в шестиугольнике по полуплоскостям» везде, кроме полосы ±0,5 px у границы.
  - `s2_hex_hit_at_fractional_pixels_per_point` — то же при `pixels_per_point` 1,25 / 1,5 / 2.
  - Вращение: `TSTransform` egui 0.37 вращения не содержит — записать в документ «вращение слоёв egui не поддерживает; шестигранник всегда острием вверх».
- [ ] **Step 4: Тесты (г) — невидимый фокус-хаб `HexField`:**
  - `s2_focus_hub_under_center_cell_click_goes_to_cell` — хаб `click()|DRAG` (фокусируемый) на прямоугольнике центральной клетки, зарегистрирован раньше клетки `CLICK|DRAG`: клик мышью → клетка; Tab → хаб в фокусе; Enter → `clicked()` у хаба (движок отнесёт к roving-цели); дерево AccessKit валидно.
- [ ] **Step 5: Тест (д) — рисование 49 шестигранников без аллокаций на соту:** `s2_hex_mesh_via_reused_path_allocs_constant` — счётчик выделений (как в `tests/stress.rs`) при рисовании 12 и 49 шестигранников с заливкой и контуром 1 px внутри в один `Mesh` через переиспользуемый `epaint::tessellator::Path` (с `feathering = 1/ppp`): число выделений за кадр не зависит от числа сот; для сравнения — `PathShape::convex_polygon` на соту (растёт).
- [ ] **Step 6: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test spike_input -- --nocapture`; итоги OK/ОПРОВЕРГНУТО со ссылками `файл:строка` egui-0.37 — в `docs/RADIAL-SPIKE.md`.
- [ ] **Step 7: Ruling в документе:** для R3–R6, R9, R15 — «принято» либо заменённый приём. Если опровергнуто так, что тяга неизбежно ломает клик или сквозной ввод вне `pan(true)`, или лупа не отделима от хита, — **остановить план** и вернуть вопрос пользователю.
- [ ] **Step 8: Commit** `docs(egui-radial): спайк этапа 2 — лупа, тяга, попадание в соты`.

### Task 2: Общая конфигурация видов и размещения через `&dyn Arrangement` (без смены поведения)

**Files:**
- Create: `egui-radial/src/view.rs`
- Modify: `egui-radial/src/orbit.rs` (поля → `Core`, билдеры — из макроса), `egui-radial/src/place/{mod,inline,hud,popup,list}.rs` (`Orbit` → `Core` + `ViewOpts` + `&dyn Arrangement`), `egui-radial/src/lib.rs` (`mod view;`), `egui-radial/src/paint/mod.rs` (`PaintInput::view`)
- Test: существующие `tests/*.rs` без правок; `egui-radial/src/view.rs` (`mod tests`)

**Interfaces:**
- Produces (все `pub(crate)`):
  - `struct Core<'a>` — ровно нынешние поля `Orbit` (`salt`, `style`, `size`, …, `memory_ttl`) и `fn new(id: impl AsIdSalt, capacity: usize) -> Self` (умолчания `Orbit::new`, кроме `capacity`).
  - `enum ViewKind { Orbit, HexOrbit, HexField }`; `struct ViewOpts { kind: ViewKind, slots: bool, pan: bool, lens: bool, parallax: bool }` (`Copy`).
  - `trait View<'a> { fn core(&self) -> &Core<'a>; fn opts(&self) -> ViewOpts; }`.
  - `fn arrangement(kind: ViewKind) -> &'static dyn Arrangement` (`Orbit` → `&OrbitArrangement`). В этой задаче `ViewKind` содержит только `Orbit`; варианты `HexOrbit`/`HexField` и их раскладки добавляет Task 4 (заглушек и `unreachable!` нет).
  - `macro_rules! core_builders { ($ty:ident) => { … } }` — все билдеры ядра R1 и `forget`, документация — нынешняя у `Orbit` (одна копия текста в макросе); `macro_rules! placements { ($ty:ident) => { … } }` — `show`, `show_in`, `show_hud`, `show_popup` как обёртки над `place::inline::show`, `place::inline::show_in`, `place::hud::show_hud`, `place::popup::show_popup`, которые становятся свободными `fn …<'a, V: View<'a>, A: Clone>(v: &V, …)`.
  - `place::panel<A: Clone>(core: &Core<'_>, opts: ViewOpts, ui: &mut Ui, instance: Id, place: &Place, radial: &Radial<'_, A>, state: &mut RadialState) -> (RadialOutput<A>, Extra)`; внутри `Pass` хранит `arr: &'static dyn Arrangement` вместо литерала `&OrbitArrangement` (три места).
  - `PaintInput::view: ViewKind`.

- [ ] **Step 1: Write the failing test** `view::tests::orbit_builders_write_core` — каждый билдер ядра `Orbit` пишет своё поле `Core` (`capacity`, `filter`, `wheel_step`, `movable`, `memory_ttl`, `animation_speed`), а `Orbit::new` даёт `capacity == 8`.
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --lib view` — FAIL (нет модуля).
- [ ] **Step 3: Implement** перенос: `pub struct Orbit<'a> { core: Core<'a> }`, `impl View for Orbit` (`opts` — `ViewKind::Orbit`, остальное `false`), `core_builders!(Orbit)`, `placements!(Orbit)`; публичная поверхность `Orbit` (имена, сигнатуры, rustdoc) не меняется — сверить `cargo doc -p egui-radial --no-deps` до/после (список методов `Orbit` тот же).
- [ ] **Step 4: Run** гейты — PASS, все тесты этапа 1 зелёные без правок.
- [ ] **Step 5: Commit** `refactor(egui-radial): общая конфигурация видов и размещения через Arrangement`.

### Task 3: Движок — позиции, свободные слоты, заглушки, хаб видов

**Files:**
- Modify: `egui-radial/src/arrange.rs` → переместить `git mv egui-radial/src/arrange.rs egui-radial/src/arrange/mod.rs` и дополнить; `egui-radial/src/engine/{mod,frame,command,input,a11y,keys}.rs`; `egui-radial/src/paint/{mod,status}.rs` (ветки для `ItemKind::Free`: подпись «Свободный слот» в строке состояния, `Free` не рисуется орбитой)
- Test: `egui-radial/src/engine/tests.rs` (через тестовую `HexRing`, научив её позициям)

**Interfaces:**
- Consumes: Task 2 (`ViewOpts`).
- Produces:
  - `arrange::Params` + `positions: &'s [u16]` (пусто — место `i` у элемента `i`); снять `#[expect(dead_code)]` с `pan`, `collapsed`, когда начнут читаться (Task 4).
  - `arrange::HubKind { Button, Card, FocusOnly }`; `Decor { hub: Shape, kind: HubKind }` (`OrbitArrangement` — `Button`).
  - `arrange::NavHint { column_x: Option<f32> }` (`Copy`, `Default`).
  - Трейт `Arrangement`: `fn positions(&self, p: &Params<'_>) -> usize { 0 }` (число фиксированных позиций; 0 — кольцо без позиций); `fn placeholders(&self, used: &[u16], capacity: usize, p: &Params<'_>, out: &mut Vec<Shape>) { out.clear() }`; `neighbor(&self, slots: &[Slot], i: usize, dir: Dir, hint: NavHint) -> Nav` (новый параметр; умолчание прежнее).
  - `frame::Item::pos: u16`; `frame::ItemKind::Free { pos: u16 }`; `frame::TargetKey::Free(u16)`; `FrameInput::{positions: usize, free_slots: bool, collapsible: bool}` и `with_positions(self, n: usize, free_slots: bool) -> Self`, `with_collapsible(self, on: bool) -> Self` (умолчания: 0, `false`, `true`); `frame.collapsed = state.collapsed && input.collapsible`.
  - Распределение позиций (R10) — чистая `fn assign_positions(items: &mut [Item], pins: &[Option<u64>], capacity: usize, nav: bool, used: &mut SmallVec<[bool; 64]>)` в `frame.rs`; свободные `Free` дописываются после узлов и циклического по возрастанию позиции, только при `free_slots`.
  - `Command::Activate(TargetKey::Free(k))` → `RadialEvent::SlotRequested(k as usize)` (состояние не меняется, при выключенной панели — поглощение без события); `Free` не выбирается, не раскрывается, не совпадает с фильтром (при активном фильтре `dimmed`), не входит в `first_match`.
  - `Engine`: поля `positions: Vec<u16>`, `placeholders: Vec<Shape>`; `pub(crate) fn placeholders(&self) -> &[Shape]`; `pub(crate) fn relayout(&mut self, arr: &dyn Arrangement, params: &Params<'_>)` — хвост `run_inner` (раскладка мест, декор, заглушки, чипы/список) без сборки кадра; `run_inner` зовёт его.
  - `Engine::resolve`: `TargetKey::Free` только у целей кадра; хаб `FocusOnly` не разрешается.
  - `input::widget_id(instance, TargetKey::Free(k))` = `instance.with(("egui-radial.free", k))`; `input::register`: хаб `FocusOnly` регистрируется только при `hub_focusable`, с прямоугольником `decor.hub.bounds()`, его клик мышью невозможен (клетка выше), клик клавиатурой — к roving-цели, без roving — ничего.
  - `a11y`: `Free` — `Role::Button`, подпись `paint::TEXT_FREE_SLOT = "Свободный слот"` (рядом с `TEXT_MORE`/`TEXT_BACK`, `pub(crate)`; ею же подписана строка состояния), действие `Click`; «k из n» считает только узлы и циклический.

- [ ] **Step 1: Write the failing tests** (в `engine/tests.rs`, `HexRing` с `positions() = 12`):
  - `positions_fill_from_zero_and_nav_takes_last` — 5 узлов, capacity 12 → позиции 0..5; 20 узлов → страница 0: позиции 0..10 узлы, 11 — циклический.
  - `slot_pins_place_node_on_requested_position` — `state.slots = [None, None, None, Some(id_c)]` → узел `c` на позиции 3, остальные — 0, 1, 2, 4…
  - `slot_pins_survive_hostile_state` (Review Focus 5) — пин на узел другой страницы (игнор), на скрытый узел (игнор), два слота на один id (берётся меньший индекс), индекс ≥ capacity (игнор), индекс позиции циклического (игнор), неизвестный id (`clamp_to` → `None`); позиции уникальны и `< capacity`.
  - `free_items_only_with_free_slots_and_emit_slot_requested` — без `free_slots` `Free` нет; с ним — `Free{pos}` для каждой незанятой позиции `< capacity`, `Activate(Free(7))` → ровно одно `SlotRequested(7)`, `snapshot` не изменился; выключенная панель — поглощение без события.
  - `free_items_ignore_filter_selection_and_first_match` — фильтр: `Free` `dimmed`, `first_match` — узел; `Selection::Persistent` — `selected` не меняется.
  - `placeholders_cover_unused_positions` — `HexRing`: 5 узлов → 7 заглушек; `relayout` с другим `Params::pan` двигает места без сборки кадра (кадр тот же `items`).
  - `not_collapsible_ignores_state_collapsed` — `with_collapsible(false)`, `state.collapsed = true` → `frame.collapsed == false`.
  - `focus_only_hub_is_not_resolved` — `resolve(центр)` при `HubKind::FocusOnly` — цель центральной клетки или `None`, не `Hub`.
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --lib engine` — FAIL.
- [ ] **Step 3: Implement** по Interfaces; `OrbitArrangement` — позиций нет, поведение `Orbit` прежнее; все `match` по `ItemKind`/`TargetKey` (keys, a11y, paint, status, controls, live) получают ветку `Free` с поведением выше.
- [ ] **Step 4: Run** гейты — PASS (этап 1 зелёный без правок тестов).
- [ ] **Step 5: Commit** `feat(egui-radial): позиции, свободные слоты и заглушки в движке`.

### Task 4: Раскладки `HexOrbitArrangement` и `HexFieldArrangement`

**Files:**
- Create: `egui-radial/src/arrange/hex.rs`
- Modify: `egui-radial/src/arrange/mod.rs` (`mod hex;`), `egui-radial/src/geom.rs` (снять `#[cfg_attr(not(test), expect(dead_code…))]` у `axial_to_px`, `px_to_axial`, `ring`, `Shape::Hex`), `egui-radial/src/view.rs` (`ViewKind::{HexOrbit, HexField}`, `arrangement()`)
- Test: `egui-radial/src/arrange/hex.rs` (`mod tests`)

**Interfaces:**
- Consumes: Task 3 (`Params::positions`, `HubKind`, трейт).
- Produces (`pub(crate)`):
  - Константы (pt при 480, умножаются на `k = d/480`): `HEX_ORBIT_CELLS: [(i8, i8); 12]`, `HEX_FIELD_CELLS: [(i8, i8); 37]`, `HEX_DRAW = 0.93`, `HUB_HEX_K = 1.75`, `HEX_CHIP_RADIUS = 194.0`, `FIELD_CHIP_GAP = 80.0`, `LENS_SIGMA = 68.0`, `LENS_GAIN = 0.55`, `LENS_SHIFT = 11.0`, `LENS_SECS = 0.2`, `PARALLAX = 0.07`, `PAN_LIMIT = 92.0`, `PAN_SECS = 0.5`, `FILTER_PAN_K = 0.6`, `NAV_COS = 0.45`, `FAR: [(f32, f32, f32); 2] = [(150.0, 0.88, 0.55), (100.0, 0.95, 0.8)]`.
  - `struct HexOrbitArrangement;` — `positions = 12`, `fit_capacity = 12`; клетка `HEX_ORBIT_CELLS[pos]`, сторона `S = clamp(hex_size, MIN_TARGET/√3, d / 9.2)` (всё кольцо с хабом в квадрате); `Slot { shape: Hex { c, s: S }, angle: угол клетки, label: якорь внутри клетки (центр, сдвиг вниз 0,45·S), chip: ChipAnchor { center, radius: 194·k, angle }, order: pos, cell }`; `decor` — `Hex { c: center, s: 1.75·S }`, `HubKind::Card`; `placeholders` — все 12 незанятых.
  - `Params::hub_class: bool` (новое поле: класс размера `Hub`; размещение ставит его из `class`, `OrbitArrangement` и `HexOrbitArrangement` не читают).
  - `struct HexFieldArrangement;` — `positions = fit_capacity = field_cells(d, S)`; клетки `HEX_FIELD_CELLS[..n]` со сдвигом `p.pan · k`; `chip: ChipAnchor { center: center + pan·k, radius: |c| + 80·k, angle: угол клетки или −90 }`; `decor` — центральная клетка с `HubKind::FocusOnly`, при `p.hub_class` — шестигранник 1,75·S с `HubKind::Button`; `placeholders` — незанятые `< capacity`.
  - `fn field_cells(d: f32, s: f32) -> usize` — 1, 7, 19 или 37: наибольшее число колец `R ≤ 3`, при котором `(2R + 1)·√3·s ≤ d`; мусор → 1.
  - `fn hex_side(style: &RadialStyle, d: f32, across: f32) -> f32` — общий зажим стороны (`across` — сколько сторон помещается в диаметре).
  - `struct Lens { offset: Vec2, scale: f32, g: f32 }`; `fn lens(cell: Pos2, pointer: Pos2, k: f32, strength: f32) -> Lens` (R3; `strength = 0` → `Lens { ZERO, 1.0, 0.0 }`; не конечное → то же).
  - `fn parallax(pointer: Pos2, center: Pos2, g: f32, strength: f32) -> Vec2` (R4).
  - `fn far(dist: f32, k: f32) -> (f32, f32)` (R14; масштаб и непрозрачность значка).
  - `fn clamp_pan(pan: Vec2) -> Vec2` (R7, длина ≤ 92, не конечное → 0); `fn filter_pan(cell_480: Vec2) -> Vec2` (R8).

- [ ] **Step 1: Write the failing tests:**
  - `cell_tables_match_geom_ring` — `HEX_ORBIT_CELLS == ring(2)`, `HEX_FIELD_CELLS == ring(0) ++ ring(1) ++ ring(2) ++ ring(3)`, без повторов.
  - `hexorbit_places_12_from_top_clockwise_without_overlap` (H1) — `d ∈ {480, 300, 200, 160}`, `n ∈ 0..=14`: мест `min(n, 12)`, место 0 строго над центром, углы растут по часовой, соседние клетки не перекрываются (расстояние центров ≥ √3·S − 1e-3), хаб не задевает клетки, всё внутри квадрата.
  - `hexfield_rings_from_center_and_capacity_by_diameter` (H1) — `d = 480` → 37, `field_cells` для `d` на границах (1/7/19/37), место 0 — центр, порядок колец.
  - `hex_hit_matches_oracle_and_tiles_have_no_gaps` (H2) — сетка 0,25 pt по квадрату: каждая точка внутри объединения клеток попадает ровно в одну клетку (граница ±0,5 — допуск); форма `contains` совпадает с оракулом полуплоскостей; при `d` 160/300/480 и сдвиге `pan`.
  - `pan_moves_cells_and_chip_anchors_together` — `pan = (30, −20)` → центры и якоря чипов сдвинуты на `pan·k`.
  - `degenerate_sizes_and_garbage_do_not_panic` — `d ∈ {0, 1, NaN, ∞, 1e9}`, `pan` NaN/1e9, `hex_size` NaN: формы конечны, `fit_capacity ≥ 1`.
  - `lens_profile_matches_spec` — `g(0) = 1`, `g(68k) = e⁻¹`, масштаб `1,55` в центре, сдвиг ≤ `11k` и направлен от указателя, `strength = 0` — нейтрально, NaN — нейтрально.
  - `picture_under_pointer_contains_pointer` (оракул R4) — для каждой точки сетки 1 pt внутри поля (`d` 480 и 220, `pan` 0 и (60, 40)): нарисованный шестигранник клетки `resolve(точка)` (центр + `offset` + параллакс, сторона `S·0,93·far·scale`) содержит точку.
  - `far_and_pan_helpers` — пороги 100/150 при `k = 1` и `k = 0,5`; `clamp_pan` длины 92; `filter_pan` — 0,6 от зажатого.
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --lib arrange` — FAIL.
- [ ] **Step 3: Implement** по Interfaces; `ViewKind::HexOrbit`/`HexField` в `view::arrangement`.
- [ ] **Step 4: Run** гейты — PASS.
- [ ] **Step 5: Commit** `feat(egui-radial): раскладки сот HexOrbit и HexField`.

### Task 5: Стрелки в сторону и клавиатура сот

**Files:**
- Modify: `egui-radial/src/arrange/hex.rs` (`neighbor` у `HexFieldArrangement`), `egui-radial/src/engine/keys.rs` (`KeyMemory::column_x`, roving при фокусе для `FocusOnly`, Home), `egui-radial/src/engine/a11y.rs` (корень `HexField` и описание невидимого хаба)
- Test: `egui-radial/src/arrange/hex.rs` (`mod tests`), `egui-radial/tests/keys_a11y.rs` (дописать)

**Interfaces:**
- Consumes: Task 3 (`NavHint`, `HubKind::FocusOnly`), Task 4 (раскладки).
- Produces: `fn hex_neighbor(slots: &[Slot], i: usize, dir: Dir, column_x: Option<f32>) -> Option<usize>` (R11; End — место с наибольшим `order`); `KeyMemory::column_x: Option<f32>` (в координатах поля без сдвига: `slot.shape.bounds().center().x − pan·k`), сбрасывается ←/→/Home/End/кликом/сменой roving мышью; у `HubKind::FocusOnly` roving при получении фокуса — место позиции 0 (не хаб), Enter/Space на хабе в фокусе — к roving-цели; Home у `HexField` — место позиции 0 (сброс `pan` добавит Task 9).

- [ ] **Step 1: Write the failing tests:**
  - `hex_neighbor_matches_bruteforce_oracle` (H6) — для `HexFieldArrangement` (37, 19, 7 мест; `pan` 0 и (40, −25)) и каждой пары (место, стрелка): ответ равен перебору «все места в конусе `cos > 0,45`, минимум `d/cos`, ничья по `|x − column_x|`, затем правее»; при `column_x = None` ничья — правее.
  - `all_six_neighbors_reachable` — из центра: → восток, ← запад, ↑ и ↓ — северо-восток/юго-восток, затем с `column_x` центра повторное ↑ возвращается в столбец (зигзаг); каждая из шести соседних клеток центра достижима не более чем двумя нажатиями.
  - `no_neighbor_beyond_edge` — с крайних клеток стрелка наружу — `Nav::None`; 1 место — всё `None`, кроме Home/End.
  - `tests/keys_a11y.rs`: `hexfield_tab_focuses_hidden_hub_and_roving_starts_at_center`, `hexfield_enter_activates_roving_cell_not_hub`, `hexfield_home_goes_to_center`, `hexfield_click_on_center_cell_is_cell_action`, `hexorbit_arrows_walk_ring_like_orbit`, `free_slot_reachable_by_arrows_and_enter_requests_slot` (`slots(true)`; Enter → `SlotRequested(k)`), `a11y_free_slot_is_button_and_click_requests_slot`. (Тесты на публичном API пишутся здесь, а включаются после Task 6/7: до них помечены `#[ignore = "Task 6/7"]` и снимают пометку в этих задачах.)
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --lib arrange::hex` — FAIL.
- [ ] **Step 3: Implement** по Interfaces.
- [ ] **Step 4: Run** гейты — PASS (`#[ignore]`-тесты пропущены).
- [ ] **Step 5: Commit** `feat(egui-radial): стрелки в сторону и клавиатура сот`.

### Task 6: Вид `HexOrbit` — билдер, рисование, демо, снимки

**Files:**
- Create: `egui-radial/src/hexorbit.rs`, `egui-radial/src/paint/hex.rs`, `egui-radial/tests/hex.rs`
- Modify: `egui-radial/src/lib.rs` (`pub use hexorbit::HexOrbit;`), `egui-radial/src/paint/mod.rs` (ветка вида; `timing`, `live_times`, `fill_shape`, `focus_outline`, `progress`-полоса и `badge_of` — `pub(super)` для `hex`), `egui-radial/src/place/mod.rs` (`FrameInput::with_positions`, `slots`), `egui-radial/examples/demo/{app,model}.rs` (вкладка «Орбита из сот», `RADIAL_DEMO_TAB=hexorbit`, `RADIAL_DEMO_SLOTS=1`, обработка `SlotRequested`)
- Test: `egui-radial/tests/hex.rs`, снятие `#[ignore]` с `hexorbit_*` в `tests/keys_a11y.rs`

**Interfaces:**
- Consumes: Task 2 (макросы), Task 3–5.
- Produces: `pub struct HexOrbit<'a> { core: Core<'a>, slots: bool }`; `HexOrbit::new(id: impl AsIdSalt) -> Self` (`capacity` по умолчанию 12); `HexOrbit::slots(self, on: bool) -> Self`; `core_builders!(HexOrbit)`, `placements!(HexOrbit)`. Рисование `paint::hex::paint_hexorbit` (трек — замкнутая ломаная через центры 12 клеток `HEX_ORBIT_CELLS`, прорисовка длиной пути по доле кольца как у орбиты; узлы вылетают от центра той же ступенькой; сота — заливка `node_bg`/`node_bg_hover`, контур 1 px внутри `line`/`fg_dim`/`accent` (выбран, совпал), нарисована на 93 % клетки; значок по чернилам; подпись R2; бейдж — правый верхний угол клетки; прогресс/индикатор — полоса внизу клетки 56 % ширины на высоте 17 % снизу, удержание перекрывает полосу; переключатель — отметка под значком; шаг — значение с «−/+» по половинам; заглушки — пунктир 3/4 ·k цвета `line`, при `slots(true)` ещё «+» и наведение цветом внутри (контур `fg_dim`, «+» `fg_hover`, заливка `node_bg_hover × 0,5`); карточка хаба — шестигранник 1,75·S: развёрнута — заголовок строки состояния (`frame::status`, 12,5·k, `fg`) и подсказка/живое значение (10·k, `fg_dim`), ширина текста ≤ 84·k с многоточием, «Ничего не найдено» при пустом фильтре; свёрнута — значок `Hub` (или плюс) и бейдж/полоса статуса `Hub`; фокус хаба — контур 1 px внутри). Рисование сот — по R15.

- [ ] **Step 1: Write the failing tests** (`tests/hex.rs`, сцена: экран 1000 × 640, мир — холст `CLICK|DRAG`, `HexOrbit` `show_in` 480 × 480 с центром (300, 320)):
  - `hexorbit_twelve_positions_and_dashed_free` — 5 узлов: клики по центрам позиций 0..4 → `Action` соответствующих узлов; клик по центру позиции 7 → событий нет, холст мира получил клик (заглушка прозрачна без `slots`).
  - `hexorbit_slots_request_position` — `slots(true)`: клик по позиции 7 → `SlotRequested(7)`, мир клика не получил.
  - `hexorbit_hub_card_shows_title_and_hint_of_hovered` — наведение на узел с `hint` → в `FrameOutput::texts()` есть подпись и подсказка внутри прямоугольника хаба; без наведения и выбора — пусто/статус; свёрнутая — только хаб.
  - `hexorbit_pages_put_nav_on_last_position` — 15 узлов, capacity 12: позиция 11 — «Ещё», клик → `PageChanged(1)`.
  - `hexorbit_chips_on_radius_194_stay_inside` — раскрытие узла с детьми: центры чипов на расстоянии 194·k ± 1 от центра (до прижима) и внутри квадрата.
  - `hexorbit_hit_is_full_tile_drawn_is_93_percent` — точка в зазоре между нарисованными сотами (внутри клетки, вне 93 %) → действие клетки.
  - `hexorbit_class_degrades` — `Size::Fit`: 300 → `Compact` (подписи только `Auto`), 200 → `Tiny` (список детей у узла), 120 → `Hub` (только хаб, `HubClicked`).
  - `hexorbit_focus_outline_inside_and_no_accent_fill` — наведение/фокус: заливки сот только `node_bg`/`node_bg_hover` (никогда `accent`), контур фокуса 1 px внутри (проверка по вершинам меша сот ≤ радиуса формы).
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test hex` — FAIL.
- [ ] **Step 3: Implement** по Interfaces; демо: вкладка с `HexOrbit` (12 позиций: 9 узлов, из них с детьми, с бейджем, с прогрессом, переключатель, шаг; пульт — `slots`, подписи, ёмкость, класс размера, тема, фильтр общий).
- [ ] **Step 4: Run** гейты — PASS.
- [ ] **Step 5: Скриншоты** (release, процедура Global Constraints): `RADIAL_DEMO_TAB=hexorbit` — покой; наведение на узел (карточка хаба с подписью и подсказкой); фильтр «пам»; раскрытые чипы; свёрнуто со статусом; `RADIAL_DEMO_SLOTS=1` с наведением на слот; светлая (`RADIAL_DEMO_LIGHT=1`); `Tiny` (узкое окно). Увеличение ×3 каждой сцены.
- [ ] **Step 6: Критический просмотр** по «Критериям вида» (п. 1–7) с таблицей сравнения с макетом `V.hexorbit`; исправить всё «нет», переснять.
- [ ] **Step 7: Commit** `feat(egui-radial): вид HexOrbit`.

### Task 7: Вид `HexField` — билдер, поле без лупы и тяги, демо, снимки

**Files:**
- Create: `egui-radial/src/hexfield.rs`
- Modify: `egui-radial/src/lib.rs` (`pub use hexfield::HexField;`), `egui-radial/src/paint/hex.rs` (`paint_hexfield`), `egui-radial/src/place/mod.rs` (`collapsible = false` у `HexField`, `Params::hub_class`, обрезка R12), `egui-radial/src/engine/input.rs` (прямоугольник регистрации ∩ квадрат у `HexField`), `egui-radial/examples/demo/{app,model}.rs` (вкладка «Сотовое поле», `RADIAL_DEMO_TAB=hexfield`, ≥ 22 узла)
- Test: `egui-radial/tests/hex.rs`, снятие `#[ignore]` с `hexfield_*` в `tests/keys_a11y.rs`

**Interfaces:**
- Consumes: Task 2–6.
- Produces: `pub struct HexField<'a> { core: Core<'a>, pan: bool, slots: bool, lens: bool, parallax: bool }`; `HexField::new(id: impl AsIdSalt) -> Self` (`capacity` 37, `lens`/`parallax` `true`, `pan`/`slots` `false`); билдеры `pan`, `slots`, `lens`, `parallax` (`(self, on: bool) -> Self`; `lens`/`parallax` начинают действовать в Task 8, `pan` — в Task 9, полный rustdoc пишется там; здесь — поле и однострочный rustdoc без обещаний поведения); `core_builders!(HexField)`, `placements!(HexField)` (rustdoc у `hub`, `movable`, `pinning` — «у `HexField` игнорируется, кроме класса `Hub`», R9). Рисование `paint_hexfield`: соты от центра, заглушки, дальние приглушены (R14), подписи R2, строка состояния как у `Orbit`, обрезка R12, в классе `Hub` — кнопка-хаб.

- [ ] **Step 1: Write the failing tests** (`tests/hex.rs`):
  - `hexfield_nodes_from_center_in_ring_order` (H1) — 10 узлов: узел 0 в центре, 1..6 — `ring(1)` от верха по часовой, 7..9 — начало `ring(2)`; клики по центрам → действия своих узлов.
  - `hexfield_capacity_37_and_pages` — 40 узлов: позиция 36 — «Ещё».
  - `hexfield_has_no_hub_and_ignores_collapsed` — `state.collapsed = true` → соты видны и кликаются; событий `Collapsed` нет; `Size::Fixed(120)` → класс `Hub`: одна кнопка-хаб, клик → `HubClicked`.
  - `hexfield_far_cells_dimmed_by_color` — значок клетки кольца 3 нарисован с непрозрачностью ≤ 0,55 от центральной, фон клетки тот же.
  - `hexfield_free_cells_pass_through_without_slots` — клик по незанятой клетке без `slots` → мир получил клик; с `slots(true)` → `SlotRequested(k)` с позицией клетки.
  - `hexfield_status_line_names_hovered` — наведение → подпись узла в строке состояния.
  - `hexfield_clip_and_hit_inside_square` — `state.pan` с сотами за краем квадрата: клик за краем квадрата по «продолжению» клетки → мир; формы рисования обрезаны квадратом (`FrameOutput::flat_clipped` — клип ⊆ квадрата).
  - `two_hexfields_independent` — два `HexField` в одном окне: свои фокус, roving, состояние.
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test hex` — FAIL.
- [ ] **Step 3: Implement** по Interfaces; демо: вкладка `HexField` в `show_in` + пульт (`pan`, `slots`, `lens`, `parallax`, подписи, ёмкость, размер); обработка `SlotRequested` — новый узел «Новый» и `state.slots[k] = Some(id)`.
- [ ] **Step 4: Run** гейты — PASS.
- [ ] **Step 5: Скриншоты** `RADIAL_DEMO_TAB=hexfield` (`RADIAL_DEMO_LENS=0` — без лупы до Task 8): покой; наведение; фильтр; чипы узла кольца 2; слоты (`RADIAL_DEMO_SLOTS=1`); светлая; `Compact` и `Hub`. Увеличение ×3.
- [ ] **Step 6: Критический просмотр** по «Критериям вида» с таблицей сравнения с макетом `V.field` (без лупы); исправить, переснять.
- [ ] **Step 7: Commit** `feat(egui-radial): вид HexField`.

### Task 8: Лупа и параллакс `HexField`

**Files:**
- Modify: `egui-radial/src/paint/{mod,hex}.rs` (`PaintInput::{lens: Option<Pos2>, lens_on: bool, parallax_on: bool}`; `PaintMemory::hex: HexPaint { path: epaint::tessellator::Path, order: Vec<(f32, u16)>, lens_at: Option<Pos2> }`), `egui-radial/src/place/mod.rs` (источник `lens`: указатель в координатах слоя — `ctx.layer_transform_from_global(layer)` от `InputState`, спайк С8, — когда `io.hovered` — сота/слот поля или площадь тяги наведена, и нет тяги), `egui-radial/src/hexfield.rs` (rustdoc `lens`, `parallax`), демо (пульт)
- Test: `egui-radial/tests/hex.rs`, `egui-radial/tests/idle.rs` (строки «лупа»)

**Interfaces:**
- Consumes: Task 4 (`lens`, `parallax`, `far`, константы), Task 7.
- Produces: картинка клетки = `placed(форма, центр + offset + parallax, S·0,93·far·scale)`; порядок рисования — «неподнятые» одним мешем, «поднятые» (`g ≥ 0,05`) по возрастанию `g` поверх (R15); подписи «рядом» (`g > 0,5`); сила лупы — `animate_bool_with_time(instance.with("egui-radial.lens"), lens.is_some(), LENS_SECS / speed)`, при угасании центр — последний `lens_at`; `lens(false)` — сила 0 без анимации, `parallax(false)` — параллакс 0; регистрация, `set_state`, AccessKit, `resolve` лупу не видят.

- [ ] **Step 1: Write the failing tests** (`tests/hex.rs`):
  - `lens_never_changes_hit_rects` (H3) — 20 положений указателя по полю: `ctx.read_response(widget_id)` каждой соты (id через `RadialOutput::instance` и `RadialId::egui_id`) — прямоугольник тот же, что без указателя; клик в точку на картинке увеличенного соседа → действие клетки под точкой по хиту.
  - `lens_enlarges_picture_near_pointer` — вершины меша клетки под указателем дальше от её центра в 1,5 ± 0,06 раза (по сравнению с покоем), у клетки на расстоянии > 3σ — без изменения.
  - `lens_fades_and_then_idles` (H8) — указатель вошёл и замер: кадры просятся ≤ `0,2 с · 60 + EGUI_SLACK`, потом `repaint_delay == MAX`; ушёл — то же; движение указателя без смены соты — кадры только от ввода egui.
  - `lens_off_when_field_is_covered_by_popup` (Review Focus 1) — `HexField` в `show_hud`, над ним `egui::Area` (`Order::Foreground` выше) или `show_popup` другой панели: указатель над перекрытием — сила лупы 0, сота не наведена.
  - `lens_off_and_parallax_off_builders` — `lens(false)`: меш клетки под указателем как в покое; `parallax(false)`: клетки вдали от указателя не сдвинуты.
  - `parallax_shifts_picture_toward_pointer_not_hit` — указатель у правого края поля: картинка центральной клетки сдвинута вправо на `≤ 0,07·|указатель − центр|`, хит тот же.
  - `idle.rs`: строки `lens_enter_rest`, `lens_leave`, `lens_move_between_cells` в таблицу триггеров (сцена — `HexField` 300 pt внизу справа или своя мини-таблица `idle_after_hex_triggers`, бюджет `anim = LENS_SECS`).
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test hex` — FAIL.
- [ ] **Step 3: Implement** по Interfaces.
- [ ] **Step 4: Run** гейты (в т. ч. `--test idle`) — PASS.
- [ ] **Step 5: Скриншоты** `RADIAL_DEMO_TAB=hexfield`: указатель на центральной клетке, на клетке кольца 2, между двумя клетками, у края поля; угасание (снимок через 100 мс после ухода указателя). Увеличение ×3 области лупы.
- [ ] **Step 6: Критический просмотр:** «Критерии вида» + (а) поднятая сота целиком поверх соседей (значки соседей не лезут на неё), (б) подпись «рядом» читается и не обрезана, (в) картинка под указателем содержит указатель, (г) сравнение с макетом `lens()` (σ, +55 %, сдвиг 11); исправить, переснять.
- [ ] **Step 7: Commit** `feat(egui-radial): лупа и параллакс HexField`.

### Task 9: Тяга поля, двойной клик, сдвиг фильтром, пассивный ввод

**Files:**
- Create: `egui-radial/src/engine/pan.rs`
- Modify: `egui-radial/src/engine/{mod,input,controls,keys}.rs`, `egui-radial/src/place/mod.rs` (показанный сдвиг до `Engine::run`, `relayout` после тяги, `set_state` R6), `egui-radial/src/hexfield.rs` (rustdoc `pan`), демо (пульт `pan`, `RADIAL_DEMO_PAN=1`, `RADIAL_DEMO_HEX_PAN=x,y`)
- Test: `egui-radial/tests/hex.rs`, `egui-radial/tests/idle.rs`

**Interfaces:**
- Consumes: Task 1 (Ruling тяги), Task 3 (`Engine::relayout`), Task 4 (`clamp_pan`, `filter_pan`, `PAN_LIMIT`, `PAN_SECS`), Task 5 (Home).
- Produces:
  - `engine::pan::PanMemory { shown: Vec2, filter_pan: Option<Vec2>, last_match: Option<RadialId> }` (в записи экземпляра); `fn shown(ctx: &Context, id: Id, mem: &mut PanMemory, target: Vec2, immediate: bool, secs: f32) -> Vec2` (две оси `animate_value_with_time`; `immediate` — нулевое время); `fn filter_shift(mem: &mut PanMemory, first_match_cell: Option<(RadialId, Vec2)>, filter_active: bool, dragging: bool, pan: &mut Vec2) -> bool` (R8; `true` — `pan` изменён).
  - `input::InputOptions::pan: Option<Rect>` (квадрат поля при `pan(true)`); `Interactions::{pan_delta: Vec2, panning: bool, pan_home: bool}` (`pan_home` — двойной клик по площади); `Press::panning: bool`; решение тяги — R5 (`dragged()` и расстояние от `press_origin` > `ctx.options(|o| o.input_options.max_click_dist)`, С1, С3), с решённой тягой `press.target = None`, `hovered = None` (подсветку тянущегося гасит движок, С9); цель нажатия — по показанному сдвигу прошлого прохода (С7).
  - Размещение: `state.pan = clamp_pan(pan_at_press + total_drag_delta / k)` (С2: от точки нажатия, `pan_delta` — это `total_drag_delta`), затем `inst.engine.relayout(arr, &Params { pan: shown, .. })` в том же кадре; `pan_home` и Home (`HexField`) → `state.pan = 0` (анимация); `extra.hot_rect = square` **каждый кадр** при `pan(true)` (С5); в `show`/`show_in` при `pan(true)` и указателе над квадратом — `ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO)` (С6); `RadialOutput::pointer_over == true` над квадратом поля при `pan(true)`.

- [ ] **Step 1: Write the failing tests** (`tests/hex.rs`, сцена с миром под полем):
  - `pan_off_by_default_free_space_passes_to_world` — без `pan` тяга с пустого места поля тянет мир.
  - `drag_on_area_pans_field_same_frame` (H4) — `pan(true)`: тяга с пустого места на (40, 0) → `state.pan.x ≈ 40/k` (зажат 92), центры сот сдвинуты в кадре тяги; мир `dragged() == false`.
  - `press_on_cell_move_below_threshold_clicks_beyond_pans` (H4) — сдвиг `max_click_dist − 1` → `Action` узла и `pan` 0; `+ 1` и дальше → тяга, ни `Action`, ни `Selected`.
  - `long_still_press_is_not_pan` — нажатие без сдвига 1,5 с и отпускание → не тяга (клика нет — так решает egui; `pan` 0).
  - `pan_from_hold_node_cancels_hold` (Review Focus 2) — узел с `hold_to_confirm`, нажать и увести: `HoldCancelled`, нет `Action`.
  - `wheel_step_still_works_with_pan_on` (Review Focus 2) — шаг с `wheel_step`: колесо над шагом → `Stepped`; колесо над пустым местом поля миру не уходит (R5, задокументировано).
  - `double_click_on_area_returns_field_home_animated` — `pan` (60, 0) → двойной клик по пустому месту: `state.pan == 0` сразу, показанный сдвиг идёт 0,5 с, затем простой; двойной клик по соте — два `Action`, `pan` не тронут.
  - `home_key_returns_home` — фокус поля, Home → roving центр, `pan` 0.
  - `filter_shifts_field_to_first_match_and_back` (H7) — фильтр с совпадением в кольце 3 → `pan == filter_pan(c)`; очистка фильтра → 0; если пользователь сдвинул поле после фильтра — очистка не трогает.
  - `filter_does_not_shift_field_during_drag` (Review Focus 4) — смена фильтра в кадрах тяги: `pan` следует руке; после отпускания сдвиг фильтра применяется при следующей смене `first_match`, не задним числом.
  - `passive_input_while_panning` — во время тяги: лупа 0, `hovered` пуст (подсветок нет), `pointer_over == true`.
  - `pan_survives_resize_and_class_change` (Review Focus 3) — `pan` (60, 30) при 480 → окно 300 → те же 60/30 в `state`, на экране ×0,625; класс `Compact` — поле достижимо, центр кликается.
  - `garbage_pan_is_zeroed` (Review Focus 3) — `state.pan = (NaN, 1e9)` → после кадра `(0, 0)`/зажат, фигуры конечны.
  - `hud_hexfield_pan_blocks_world_only_inside_square` — `show_hud` с `pan(true)`: клик вне квадрата — миру, внутри — нет; колесо над пустым местом площади `ScrollArea` мира не крутит (С5).
  - `press_during_pan_animation_hits_shown_cell` (С7) — двойной клик по площади запускает возврат; нажатие в кадре, где показанный сдвиг изменился, в точке соты B прошлого кадра → `Action` B, не соседа по свежей раскладке.
  - `drag_and_click_in_one_gesture_is_click` (С3) — нажатие у края соты, уход из её прямоугольника на 3 pt, отпускание → `Action` соты, `pan` 0.
  - `pan_follows_hand_from_press_origin` (С2) — сдвиг 7 pt шагами по 1 pt → `state.pan.x ≈ 7/k`, а не 1/k.
  - `show_in_pan_wheel_does_not_scroll_parent` (С6) — `show_in` внутри `ScrollArea`, `pan(true)`: колесо над квадратом её не крутит, вне квадрата — крутит.
  - `idle.rs`: строки `pan_drag_release`, `pan_double_click_home`, `filter_shift_field`.
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test hex` — FAIL.
- [ ] **Step 3: Implement** по Interfaces.
- [ ] **Step 4: Run** гейты (в т. ч. `--test idle`, `--test input_passthrough`) — PASS.
- [ ] **Step 5: Скриншоты** `RADIAL_DEMO_TAB=hexfield RADIAL_DEMO_PAN=1`: середина тяги (`d` + `m:` + `s:` до `u`), после отпускания, сдвиг фильтром (`RADIAL_DEMO_FILTER=<узел кольца 3>`), край квадрата со сдвинутым полем (обрезка), после двойного клика. Увеличение ×3 края.
- [ ] **Step 6: Критический просмотр** по «Критериям вида» (п. 2 — обрезка только квадратом поля, без «рваных» сот по краю рамки) и сравнение с макетом (`lim = 92`, сдвиг фильтром 0,6); исправить, переснять.
- [ ] **Step 7: Commit** `feat(egui-radial): тяга поля, двойной клик и сдвиг фильтром`.

### Task 10: Простой и сквозной ввод по сотам — таблицы

**Files:**
- Modify: `egui-radial/tests/idle.rs` (таблица `idle_after_hex_triggers`; шапка модуля — убрать «Уход лупы (`HexField`) — этап 2»), `egui-radial/tests/input_passthrough.rs` (фикстура U8 с `HexOrbit`/`HexField` в HUD)
- Test: те же

**Interfaces:**
- Consumes: Task 6–9 (публичный API).

- [ ] **Step 1: Write the tests:** `idle_after_hex_triggers` — строки (каждая на свежей сцене, `animate(false)` и с анимацией, бюджет по самой длинной анимации): раскрытие/сворачивание `HexOrbit`, выбор, фильтр (`HexOrbit` и сдвиг поля), смена страницы, чипы, смена бейджа/прогресса, слот (`SlotRequested`), стрелки по полю, лупа вход/уход/переход, тяга и отпускание, двойной клик «на место», Home, смена класса, неподвижный указатель над полем (0 кадров сразу после угасания); `hud_hexorbit_empty_space_passes_click_and_wheel`, `hud_hexfield_free_cell_passes_without_slots_and_pan`, `hexorbit_hub_card_absorbs_click_without_world`, `is_pointer_over_egui_over_cell_true_over_free_false`.
- [ ] **Step 2: Run** `--test idle`, `--test input_passthrough`; нарушители простоя — найти и исправить в коде (не ослаблять бюджет).
- [ ] **Step 3: Run** гейты — PASS.
- [ ] **Step 4: Commit** `test(egui-radial): простой и сквозной ввод для сот`.

### Task 11: Профилирование, стресс и бюджет сот

**Files:**
- Modify: `egui-radial/tests/stress.rs` (шестая и седьмая панели: `HexOrbit` `show_hud` и `HexField` `show_in` со случайными `pan`/`slots`/`lens`/`parallax`, случайным `state.pan` и `state.slots`, в т. ч. мусорными), `egui-radial/tests/budget.rs` (`hex_frame_budget`, расширение `steady_allocations_do_not_scale_with_nodes` на `HexField` 7/19/37 сот), `egui-radial/examples/demo/perf.rs` (сценарии замера вкладок сот), `docs/RADIAL-PERF.md` (раздел «8. Соты (этап 2)»), `egui-radial/README.md` (строки таблицы «Performance budget»)

**Interfaces:**
- Consumes: Task 6–9.

- [ ] **Step 1: Стресс:** панели 6–7 в каждом кадре; проверки те же (без паники, конечные фигуры и границы AccessKit, рост живой памяти ≤ `GROWTH_LIMIT`); прогон обязан показать лупу (сила > 0) и тягу хотя бы в 0,5 % кадров. Run `--test stress` (по умолчанию) и `RADIAL_STRESS_FRAMES=200000`.
- [ ] **Step 2: Бенчи** (`#[ignore]`, release, `-- --ignored --nocapture`): `hex_frame_budget` — сценарии «покой», «лупа ведётся по полю», «тяга», «фильтр со сдвигом», «раскрытие `HexOrbit`»; кадр egui целиком p50/p95/p99 ≤ 1 мс, `Engine::run` ≤ 0,3 мс; выделения за кадр панели — не растут с 7 → 19 → 37 сотами.
- [ ] **Step 3: Реальное окно** (`RADIAL_DEMO_PERF`, методика `docs/RADIAL-PERF.md` §2.2, интерливенно ×3): простой вкладок сот — CPU % всех ядер ≈ 0 и 0 кадров; ведение указателя по полю — время кадра p50/p95/p99 и число кадров ≥ 2× медианы; 10 минут циклов тяга/фильтр/слоты — рост памяти 0.
- [ ] **Step 4: Оптимизация по профилю** — только то, что меняет ранжирование (меш сот, сортировка «поднятых», кэш галлей подписей сот по `RadialId` и размеру, лишние `relayout`); цифры до/после — в `docs/RADIAL-PERF.md` §8.
- [ ] **Step 5: Run** гейты — PASS.
- [ ] **Step 6: Commit** `perf(egui-radial): бюджет, стресс и профиль сот`.

### Task 12: Реальное окно — приёмка этапа 2 (H9)

**Files:** снимки только в scratchpad; правки при дефектах в `egui-radial/src/*` и демо.

- [ ] **Step 1: Сценарии в живом окне** (release, мышь и клавиатура вручную через `radial_shot.ps1`): `HexOrbit` во вкладке и в HUD над «радаром» (клик по пустому месту — радару, по соте/карточке — нет; колесо над пустым — радару); `HexField` с лупой — цель не убегает (медленный проход указателем по кольцу 3: каждая сота кликается там, где нарисована под указателем); тяга против клика (короткий дрожащий клик — действие, тяга — поле); двойной клик «на место»; фильтр со сдвигом; стрелки в сторону по полю и Home; слоты (+ узел «Новый» встаёт в клетку); `Tiny`/`Hub` в узкой док-панели; светлая тема; `is_pointer_over_egui` над сотой/слотом.
- [ ] **Step 2: Снимки** каждой сцены + увеличение ×3; **критический просмотр** по «Критериям вида» и итоговая таблица сравнения с макетом (оба вида) в отчёте задачи.
- [ ] **Step 3:** исправить дефекты (гейты после правок), переснять; **Commit** `fix(egui-radial): приёмка этапа 2 в реальном окне` (если были правки).

### Task 13: Ревью этапа (Opus) и одна волна исправлений

**Files:** правки по находкам в `egui-radial/src/*`, `egui-radial/tests/*`.

- [ ] **Step 1:** Opus читает весь диф этапа (`git diff <коммит до Task 2>..HEAD -- egui-radial docs/RADIAL-*`), спеку §9.2 и этот план: аллокации на кадр и на соту, повторные обходы и `relayout`, лишние запросы кадров, расхождения со спекой и с Ruling, дубли кода рисования сот/орбиты, мёртвый API, rustdoc публичных `HexOrbit`/`HexField`, утечка `Arrangement` в публичный API.
- [ ] **Step 2:** тот же Opus сам исправляет найденное одной волной (гейты); повторного круга ревью нет — остаток с решениями перечисляется в отчёте.
- [ ] **Step 3: Commit** по логическим группам, `fix(egui-radial): правки по ревью этапа 2`.

### Task 14: Документация этапа 2

**Files:**
- Modify: `egui-radial/README.md` (EN: разделы `HexOrbit`, `HexField` — пример, билдеры, лупа/параллакс, `pan`/`slots`, `SlotRequested` и `state.slots`, что игнорируется у `HexField`, клавиатура сот, бюджет), `egui-radial/CHANGELOG.md` («Не выпущено», RU), `egui-radial/src/lib.rs` (шапка: этап 2 готов), `docs/superpowers/specs/2026-11-01-egui-radial-design.md` (шапка «Реализация»; §5.1 модули `view`, `hexorbit`, `hexfield`, `arrange/hex`, `paint/hex`, `engine/pan`; §5.5 — R1; §7.2 — R2; §7.7 — R11; §7.9 — R5, R6, R12; §9.2 — абзац «Реализация (этап 2)» с R3, R4, R7–R10, R13–R15; §10 — строки простоя «лупа», «тяга», «слот»), `docs/RADIAL-INTEGRATION.md` (раздел «Соты»: когда `HexOrbit`, когда `HexField`, слоты и сохранение `state.slots`/`pan`, `pan(true)` выключает сквозной ввод в квадрате поля, `HexField` в HUD), корневые `README.md`, `AGENTS.md` (строка `egui-radial`: «Этапы 1–2 готовы: `Orbit`, `HexOrbit`, `HexField` …»), `docs/NEXT.md` (раздел egui-radial: этап 3 — следующий)

- [ ] **Step 1:** написать; примеры README и `RADIAL-INTEGRATION.md` — компилируемые (doctest уже подключён в `lib.rs`).
- [ ] **Step 2: Run** `CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --doc`, `cargo doc -p egui-radial --no-deps` с `RUSTDOCFLAGS="-D warnings"`.
- [ ] **Step 3: Run** `bash scripts/check.sh --quick`.
- [ ] **Step 4: Commit** `docs(egui-radial): документация этапа 2 — HexOrbit и HexField`.

### Task 15: Финальный гейт, пуш, очистка, память

- [ ] **Step 1:** `bash scripts/check.sh` целиком (`XIPC_SOURCE_DIR` подставляется сам; ~30 ГБ `target`) — зелёный.
- [ ] **Step 2:** `git status` — в коммитах только свои пути; `git fetch origin` и проверка, что `origin/master` — предок `HEAD`; `git push origin master`.
- [ ] **Step 3:** `cargo clean` — последним шагом работы с cargo.
- [ ] **Step 4:** память: обновить заметку проекта (`egui-radial` этап 2 закрыт, коммиты, что открыто к этапу 3), `xflow_learn` с неочевидными находками (тяга против клика, лупа отдельно от хита, рисование сот одним мешем); финальное сообщение пользователю со всеми Ruling.

---

## Самопроверка (writing-plans)

**Покрытие спеки:**

| Требование | Задача |
|---|---|
| §9.2 `HexOrbit`: карточка 1,75·S со значком/названием/подсказкой; `ring(2)` 12 мест; лишние — пунктир; трек — ломаная; чипы 194 | 4, 6 |
| §9.2 `HexField`: `ring(0..=3)` 37, от центра; слоты `SlotRequested` opt-in; лупа σ 68 +55 %; параллакс ×0,07; тяга opt-in; двойной клик — на место; дальние приглушены; фильтр смещает поле | 3, 4, 7, 8, 9 |
| H1 кольца и порядок | 4, 6, 7 |
| H2 точное попадание (вся плитка без зазоров, оракул) | 1 (в), 4, 6 |
| H3 лупа не меняет хит | 1 (а), 4, 8 |
| H4 тяга против клика (порог egui) | 1 (б), 9 |
| H5 слоты | 3, 6, 7 |
| H6 стрелки в сторону (оракул-перебор) | 5 |
| H7 фильтр смещает поле | 9 |
| H8 простой | 8, 9, 10 |
| H9 реальное окно | 6, 7, 8, 9, 12 |
| §5.1а `Arrangement` приватен до этапа 3; движок общий | Global Constraints, 2, 3 |
| §5.3/§5.4 модель и состояние без новых аллокаций на узел; `pan`/`slots` в `RadialState` | 3, 4, 9, 11 |
| §5.5 «свои у видов `HexField::pan/slots`» | R1, 6, 7 |
| §7.5 чипы и список `Tiny` | 6 (R13), общий движок |
| §7.7 клавиатура сот, Home — центральная | 5, 9 |
| §7.9 сквозной ввод, поглощение нарисованного, тяга `Sense` на площадь, координаты слоя (К26) | 1, 3, 9, 10 |
| §8 «цель убегает», «мёртвые зазоры» | 4 (оракул R4), 6 |
| §10 простой по всем триггерам, производительность, реальное окно | 10, 11, 12 |
| §13 «не проверено: стоимость отрисовки шестигранников» | 1 (д), 11 |

**Согласованность имён:** `Core`, `ViewKind`, `ViewOpts`, `View`, `arrangement()` (Task 2) используются в 4, 6, 7; `Params::positions`, `HubKind`, `NavHint`, `placeholders()`, `relayout()`, `ItemKind::Free`, `TargetKey::Free(u16)` (Task 3) — в 4, 5, 6, 7, 9; `HEX_*`, `lens()`, `parallax()`, `far()`, `clamp_pan()`, `filter_pan()`, `field_cells()`, `hex_side()` (Task 4) — в 5, 7, 8, 9; `hex_neighbor()`, `KeyMemory::column_x` (Task 5) — в 9 (Home); `PanMemory`, `shown()`, `filter_shift()`, `InputOptions::pan`, `Interactions::{pan_delta, panning, pan_home}` (Task 9) — только в 9–11. `Params::hub_class` вводится в Task 4 и читается в Task 7.
