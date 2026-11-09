# egui-radial: спайк egui 0.37 (этап 0)

Предмет: допущения §7.9 спецификации
`docs/superpowers/specs/2026-11-01-egui-radial-design.md` (п. 1–6) и замечания
красной команды К1–К12 (`.superpowers/radial/review-spec-findings.md`).

Метод: голый egui-код без виджета, синтетический ввод через `egui-test-rig`
(кадры, указатель, колесо, клавиши, `Event::Touch`, запросы AccessKit).
Тесты лежат в `egui-radial/tests/spike_input.rs`. Каждый тест утверждает
**наблюдаемое** поведение и остаётся стражем регрессии при обновлении egui.
Ссылки `файл:строка` даны от `egui-0.37.0/src` (crates.io).

```
CARGO_INCREMENTAL=0 cargo test -p egui-radial --test spike_input -- --nocapture
```

Итог: 31 тест, все зелёные. Вердикт §13 (кандидат C2) **в силе**. План не
останавливается. Найдены шесть поправок к спецификации (раздел «Поправки»),
все в пределах C2.

Сцена тестов: экран 400 × 400, квадрат панели 100..300, четыре узла 40 × 40
по сторонам света вокруг центра (200, 200). Центр — пустое место панели.
Холст мира — `ui.interact(весь экран, Sense::click_and_drag())` в корневом
`Ui` (`Order::Background`).

## Результаты

| № | Тест | Проверяет | Итог |
|---|---|---|---|
| 1 | `hud_layer_without_area_receives_input_on_registered_widget` | §7.9 п.1 | ПОДТВЕРЖДЕНО |
| 2 | `empty_space_of_hud_passes_click_to_canvas_below` | §7.9 п.2, К2(a) | ПОДТВЕРЖДЕНО |
| 2 | `small_middle_widget_inside_square_gets_click_through_hud` | К2(b) | ПОДТВЕРЖДЕНО |
| 2 | `scroll_area_under_empty_space_gets_wheel_but_not_under_node_with_set_state` | К2(c), колесо | ЧАСТИЧНО (над узлом колесо миру не идёт) |
| 2 | `allocated_square_in_same_layer_does_not_block_canvas` | `show` в потоке | ПОДТВЕРЖДЕНО |
| 3 | `hud_without_allocation_keeps_min_rect_empty` | К2 | ПОДТВЕРЖДЕНО |
| 3 | `allocated_square_blocks_canvas_below` | К2 | ПОДТВЕРЖДЕНО (блокирует) |
| 3 | `area_panel_blocks_canvas_below` | К2, К25 | ПОДТВЕРЖДЕНО (блокирует) |
| 4 | `layer_without_set_state_draws_above_but_hits_below_popup` | К3 | ПОДТВЕРЖДЕНО |
| 4 | `set_state_puts_layer_in_order` | §7.9 п.3, К3 | ПОДТВЕРЖДЕНО |
| 4 | `two_huds_with_set_state_have_deterministic_order` | К3, U8 | ПОДТВЕРЖДЕНО |
| 4 | `set_state_interactable_false_makes_whole_hud_click_through` | рецепт К1 | ПОДТВЕРЖДЕНО (ловушка) |
| 5 | `is_pointer_over_egui_true_over_node_false_over_empty_with_set_state` | К1, §7.9 п.3 | ПОДТВЕРЖДЕНО |
| 6 | `all_nodes_registered_give_click_on_first_frame_of_press` | §7.9 п.6, К4 | ПОДТВЕРЖДЕНО |
| 6 | `only_resolved_node_registered_misses_touch_tap` | К4 | ПОДТВЕРЖДЕНО (схема негодна) |
| 6 | `press_right_after_cursor_jump_hits_new_node` | §7.9 п.6 | ПОДТВЕРЖДЕНО |
| 6 | `release_on_neighbour_node_is_not_a_click` | §7.9 п.6 | ПОДТВЕРЖДЕНО |
| 6 | `pressed_node_unregistered_for_one_frame_loses_click` | К4 (закрепление) | ПОДТВЕРЖДЕНО |
| 7 | `node_with_click_and_drag_blocks_canvas_pan` | К12 | ПОДТВЕРЖДЕНО |
| 7 | `node_with_click_only_lets_canvas_pan_only_in_same_layer` | К12 | ЧАСТИЧНО |
| 7 | `near_node_edge_click_only_node_lets_canvas_pan_in_hud_layer` | К12 | ПОДТВЕРЖДЕНО (у края) |
| 7 | `disabled_node_swallows_click_inside_and_leaks_it_near_edge` | К11 | ПОДТВЕРЖДЕНО |
| 8 | `arrows_and_escape_without_filter_take_focus_from_hub` | К7(b), К7(c) | ПОДТВЕРЖДЕНО |
| 8 | `focus_lock_filter_keeps_arrows_and_escape_for_widget` | §7.9 п.4, К7 | ПОДТВЕРЖДЕНО |
| 8 | `focus_lock_filter_has_one_frame_delay` | К7 | ПОДТВЕРЖДЕНО |
| 8 | `enter_on_focused_hub_is_hub_click` | К7(d) | ПОДТВЕРЖДЕНО |
| 8 | `unfocused_hub_keeps_wants_keyboard_input_false` | §7.9 п.4 | ПОДТВЕРЖДЕНО (без `FOCUSABLE`) |
| 8 | `focusable_hub_takes_tab_focus_but_not_click_focus` | К7(a) | ЧАСТИЧНО (фокус только по Tab) |
| 9 | `child_ui_with_accessibility_parent_builds_valid_tree` | §7.9 п.5, К9 | ПОДТВЕРЖДЕНО |
| 9 | `hud_root_ui_with_role_parents_its_nodes` | §7.9 п.5 | ПОДТВЕРЖДЕНО |
| 10 | `interact_radius_attributes_near_miss_to_nearest_widget` | `interact_radius` | ИЗМЕРЕНО |

## Механизмы

### Хит-тест egui 0.37 в двух словах

1. В `begin_pass` берутся слои **прошлого прохода**. Из них выкидываются
   слои с `AreaState::interactable == false`, остальные сортируются по
   `Areas::compare_order` (context.rs:517–547).
2. Слои перебираются сверху вниз. Перебор обрывается на первом виджете, чей
   `interact_rect` целиком накрывает круг поиска радиуса `interact_radius`
   (5 pt, style.rs:1593). Всё, что ниже этого слоя, из рассмотрения выпадает
   (hit_test.rs:120–129). Чувство (`Sense`) виджета здесь **не учитывается**:
   отсекает и `hover`.
3. Виджет нижнего слоя, целиком лежащий внутри виджета другого слоя,
   скрывается (hit_test.rs:145–156).
4. Отключённому виджету снимаются CLICK и DRAG (hit_test.rs:131–139).
5. Среди оставшихся `hit_test_on_close` выбирает `click` и `drag`
   (hit_test.rs:206–400). Если прямых попаданий нет, берётся ближайший
   интерактивный виджет в круге поиска. Если прямое попадание есть только в
   drag-фон, а рядом маленький click+drag-виджет внутри него, побеждает
   маленький (hit_test.rs:259–273).
6. `potential_click_id` назначается при `Pressed` по `hits.click`
   (interaction.rs:160–170). Если виджета нет в текущих прямоугольниках, он
   обнуляется (interaction.rs:119–124).

### §7.9 п.1 — слой без `Area` интерактивен: ПОДТВЕРЖДЕНО

`Areas::is_interactable` возвращает `true` для слоя без `AreaState`
(memory/mod.rs:1240–1243), а `Order::Foreground` допускает взаимодействие
(layers.rs:41–46). Кнопка в `Ui::new(.., UiBuilder::new().layer_id(..))`
нажимается. `AreaState::load` для слоя пуст.

### §7.9 п.2 — сквозной ввод: ПОДТВЕРЖДЕНО, колесо — ЧАСТИЧНО

- Клик по пустому месту HUD получает холст на `Background`, клик по узлу —
  только узел.
- Маленькая кнопка в окне мира (`Area`, `Order::Middle`) целиком внутри
  квадрата панели нажимается сквозь пустое место HUD. Узлы её не накрывают,
  а правило п.3 выше срабатывает только при полном вложении.
- `show` в потоке, `allocate_rect(квадрат, Sense::hover())` в **том же** слое,
  что и холст: холст клик получает. Обрыв по п.2 и скрытие по п.3 работают
  только между **разными** слоями. Внутри слоя `hover`-виджет кликов не
  забирает: `hit_test_on_close` фильтрует по чувству.
- Колесо над пустым местом прокручивает `ScrollArea` под HUD. Над узлом при
  `set_state` колесо **не** прокручивает: `ScrollArea` спрашивает
  `ui.rect_contains_pointer` (scroll_area.rs:1322–1328), а тот спрашивает
  `layer_id_at` (context.rs:3656–3679), и над узлом этот слой — HUD. Без
  `set_state` колесо над узлом уходит миру, но тогда ломается К1. `Scene`
  смотрит `resp.contains_pointer()` (scene.rs:264), то есть итог хит-теста.
  Узел HUD отсекает холст по п.2, поэтому над узлом `Scene` колесо не получит
  ни с `set_state`, ни без него. Вывод: колесо над **любым** узлом миру не
  идёт, как над любым окном egui. Это расходится с текстом §7.9 («иначе колесо
  идёт миру»), см. поправку П2.

### К2 — выделение места блокирует мир: ПОДТВЕРЖДЕНО

- `Ui::new` регистрирует виджет самого `Ui` с `Rect::NOTHING`
  (ui.rs:162–178). При `Drop` он обновляется до `min_rect` с чувством `Ui`
  (`hover`) (ui.rs:1090–1116, 3024–3028). `ui.interact` и `ui.painter()`
  `min_rect` не растят: после кадра у HUD `min_rect.size() == 0`.
- `allocate_rect(квадрат, hover)` в слое HUD: клик по пустому центру холст
  **не** получает, и кнопка окна мира внутри квадрата тоже. `hover`-квадрат
  накрывает круг поиска и обрывает перебор (п.2 выше).
- Панель в `Area` блокирует так же: `Area` по умолчанию регистрирует
  `Sense::click` на весь прямоугольник (area.rs:559). Запасной путь «`Area`
  на узел» (К25) дорог и вдобавок блокирует.

### К3 — голый слой вне порядка: ПОДТВЕРЖДЕНО; `set_state` чинит

- Без `set_state`: слой рисуется **поверх** popup. Он попадает в
  «страховочную сетку» после упорядоченных слоёв (layers.rs:267–281). При
  этом клик получает popup: в хит-тесте `compare_order` даёт `None < Some`
  (memory/mod.rs:1250–1260).
- С `set_state` каждый кадр слой входит в `Areas::order`
  (memory/mod.rs:1262–1281). Порядки отрисовки и попадания совпадают. Popup,
  открытый **после** появления HUD, встаёт выше: `Area` при появлении делает
  `move_to_top` (area.rs:606–611), а сортировка в `end_pass` ставит
  «желающих наверх» последними в своём `Order` (memory/mod.rs:1411).
  `ctx.move_to_top(hud)` поднимает HUD, и тоже согласованно.
- Два HUD: порядок задаётся первым появлением (первый вызов `set_state`
  дописывает слой в конец `order`) и меняется `move_to_top`, согласованно.
- Ловушка: «пустое» состояние нельзя задавать через `interactable: false`.
  Такой слой выкидывается из хит-теста следующего прохода целиком
  (context.rs:518–523), и клик по узлу уходит миру. Пустое состояние —
  прямоугольник вне экрана.

### К1 — `is_pointer_over_egui`: ПОДТВЕРЖДЕНО; `set_state` чинит

`is_pointer_over_egui` → `layer_id_at` → `Areas::layer_id_at`, а он видит
только слои с `AreaState` (memory/mod.rs:1284–1307, context.rs:3442–3466).
Без `set_state` над узлом выходит `false`, это и есть дефект К1. С
`set_state(прямоугольник узла под курсором | вне экрана)`:
`is_pointer_over_egui` и `egui_wants_pointer_input` дают `true` над узлом и
`false` над пустым местом. Над пустым местом `layer_id_at` возвращает
`Background`, а для него проверяется `root_ui_available_rect`.

### §7.9 п.6 / К4 — тап без hover: ПОДТВЕРЖДЕНО при регистрации всех узлов

- Все видимые узлы регистрируются каждый кадр. Тогда тап, поданный как его
  шлёт egui-winit (`Touch::Start` + `PointerMoved` + нажатие + `Touch::End` +
  отпускание + `PointerGone` в одном кадре, без hover), даёт клик узлу на
  первом же кадре. Мир клик не получает.
- Регистрируется только узел под курсором текущего кадра. Тогда тап **и**
  быстрый клик мышью после перескока уходят миру: в прошлом проходе узла не
  было. Схема C1 / «один `interact` на узел под курсором» негодна.
- Перескок курсора с узла 0 на узел 2 и клик в одном пакете: клик у узла 2,
  хит-тест идёт по позиции конца пакета.
- Нажатие на A, отпускание на соседе B: клика нет ни у A, ни у B (сдвиг
  больше `max_click_dist`). Тяга закреплена за A (`dragged`), мир не
  панорамируется. Движок трактует `drag_stopped` на A с `resolve(отпускание)
  ≠ A` как отмену.
- Узел, пропавший из регистрации хотя бы на кадр между нажатием и
  отпусканием, клик теряет (interaction.rs:119–124). Правило «узел с
  `Pressed` закреплён до отпускания» обязательно.
- Касание проверено моделью событий egui-winit. Ядро egui указатель из
  `Event::Touch` не выводит, это делает бэкенд. На устройстве не проверено.

### К12 — тяга с узла: ЧАСТИЧНО

- Узел `CLICK | DRAG`: тягу забирает узел, холст не панорамируется, и в слое
  HUD, и в том же слое.
- Узел только `CLICK` в том же слое: клик у узла, тяга у холста (ветка
  «interested in different things», hit_test.rs:380–388). Это и есть К12.
- Узел только `CLICK` в слое HUD: если указатель глубже 5 pt от края, узел
  отсекает холст целиком (п.2) и панорамы нет. Ближе 5 pt к краю круг поиска
  не накрыт, холст остаётся в списке, и мир панорамируется.
- Вывод: правило §7.9 «регистрировать с `CLICK | DRAG`» нужно в обоих
  размещениях.

### К11 — отключённые элементы: ПОДТВЕРЖДЕНО

`Ui::disable()` снимает с узла CLICK и DRAG. В середине узла слой HUD
всё равно отсекает мир, и клик не достаётся **никому**. У края (ближе 5 pt)
клик уходит миру. Серый узел регистрируется **включённым** с `CLICK | DRAG`,
результат игнорируется. Отключённость — только цвет.

### §7.9 п.4 / К7 — фокус и клавиатура: ПОДТВЕРЖДЕНО, К7(a) — ЧАСТИЧНО

- Без фильтра стрелка уводит фокус с хаба к кнопке мира справа (spatial
  navigation в `end_pass`, memory/mod.rs:635–650). Esc снимает фокус ещё в
  `begin_pass` (memory/mod.rs:598–601), и движок Esc не видит.
- `set_focus_lock_filter(hub, {arrows, escape})` каждый кадр: стрелка и Esc
  фокус не уводят и видны в `input.key_pressed`.
- Задержка в кадр: фильтр ставится, только если у виджета был фокус в
  прошлом кадре (memory/mod.rs:908–915). Стрелка в первом кадре после
  получения фокуса фокус уводит. При событийной перерисовке этот кадр и есть
  следующее нажатие. Рецепт: на `gained_focus()` хаб вызывает
  `ctx.request_repaint()`, и пустой кадр ставит фильтр до следующей клавиши.
- Enter на хабе в фокусе = `clicked()` хаба (`FAKE_PRIMARY_CLICKED`,
  context.rs:1758–1765). Это К7(d). Разрешается признаком «roving ≠ хаб».
- Клик мышью фокус в egui 0.37 **не даёт**: в пути клика нет
  `request_focus`. К7(a) срабатывает только по Tab. `Sense::click()` и
  `Sense::click_and_drag()` содержат `FOCUSABLE` (sense.rs:60–83). Хаб или
  узел с ними — остановка Tab: после второго Tab фокус у хаба, и
  `egui_wants_keyboard_input()` = `true`.
- Хаб и узлы с `Sense::CLICK | Sense::DRAG` (без `FOCUSABLE`) кликаются,
  фокуса не берут, Tab их пропускает, `egui_wants_keyboard_input()` остаётся
  `false`. Клавиши мира (`W`) egui не съедает.

### §7.9 п.5 / К9 — AccessKit: ПОДТВЕРЖДЕНО

- Дочерний `Ui` (`new_child`) с `accessibility_role(Menu)` и
  `accessibility_parent(кнопка-владелец)` даёт валидное дерево: у каждого
  узла ровно один родитель, все узлы достижимы. Узлы `ui.interact` внутри —
  дети меню (`interact` регистрирует родителя = `Ui`, ui.rs:944–967), меню —
  ребёнок кнопки (ui.rs:296–300).
- Корень HUD `Ui::new(.. accessibility_role(Toolbar))` — ребёнок корня окна
  (ui.rs:157–160 не вызывается без `accessibility_parent`), узлы — его дети.
- Голый `accesskit_node_builder` для `Id` без виджета подвешивается к корню
  окна (context.rs:651–686). Это К9.
- AccessKit `Click` по узлу с `CLICK` даёт `Response::clicked()`
  (context.rs:1767–1772). `Increment` виден через
  `input.has_accesskit_action_request`. Запрос `Focus` к узлу без `FOCUSABLE`
  egui игнорирует: ищет в `focus_widgets_cache`, memory/mod.rs:621–632. Но
  запрос виден движку, и тот сам переводит roving-фокус.

### `interact_radius` (5 pt): ИЗМЕРЕНО

Клик в `d` pt правее края узла:

| Мир под панелью | d = 2 | d = 4 | d = 6 |
|---|---|---|---|
| нет виджета (игра вне egui) | — | узлу | никому |
| холст `click_and_drag` | холсту | — | — |
| холст `drag` (как `Scene` с `Sense::drag`) | — | узлу | никому |

В пустой клетке таблицы замера нет. Промах до 5 pt рядом с узлом egui
приписывает узлу, если под ним нет прямого click-попадания. То же в углах
ограничивающего квадрата круглого узла (`resolve` = «ничего»). Движок
поглощает такое нажатие без действия (§7.9) и `set_state` на него не ставит.
Игра вне egui по `egui_wants_pointer_input() == false` получит этот клик сама.
Двойного действия нет: узел без `resolve` не действует.

## Поправки к спецификации (в пределах C2)

- **П1. Чувство узла.** Везде, где §7.9 говорит `Sense::click_and_drag()`,
  нужно `Sense::CLICK | Sense::DRAG` без `FOCUSABLE`. Иначе каждый узел —
  остановка Tab и крадёт клавиатуру. Хаб при `Focus::Tab` —
  `Sense::click() | Sense::DRAG`. При `Focus::Off` хаб тоже без `FOCUSABLE`.
- **П2. Колесо над узлом** миру не уходит никогда, как над любым окном egui.
  Над пустым местом уходит. Текст §7.9 «иначе колесо идёт миру» читать как
  «над пустым местом».
- **П3. Пустое `set_state`** — прямоугольник вне экрана с
  `interactable: true`. `interactable: false` выключает весь слой из
  хит-теста.
- **П4. Отключённые узлы** — `Ui` не отключать. Регистрировать включёнными,
  отключённость — цвет и отказ от действия.
- **П5. Первый кадр фокуса** — `request_repaint()` на `gained_focus()`
  хаба. `surrender_focus` после клика не нужен (клик фокус не даёт), но
  безвреден.
- **П6. `max_rect` слоя HUD** — `ctx.content_rect()`. `interact_rect` узла =
  `clip_rect ∩ rect` (ui.rs:964), и узел вне `max_rect` корня не кликается.

Остаточный риск (документировать, не чинить): HUD, впервые появившийся при
уже открытом popup, первым `set_state` встаёт выше этого popup, пока тот не
получит нажатие или не переоткроется. API egui не даёт вставить слой ниже
существующих. Для двух HUD и для popup самой панели порядок верный.

## Ruling: §7.9 п.1–6

1. **Слой без `Area` получает ввод — принято как в спеке.** Корень
   `Ui::new(ctx, layer.id, UiBuilder::new().layer_id(layer).max_rect(ctx.content_rect()))`,
   по умолчанию `Order::Foreground`, `.order(Order)` настраивается.
   Ничего не выделять: только `ui.painter()` и `ui.interact`.
2. **Сквозной ввод — принято как в спеке**, с поправками П2 (колесо) и П6.
   `show`/`show_in` в потоке могут выделять квадрат: в том же слое он мир не
   блокирует.
3. **`Areas::set_state` каждый кадр — принято как в спеке**, с поправкой П3.
   Прямоугольник — ограничивающий прямоугольник узла под курсором по
   `resolve`, иначе вне экрана. Порядок двух HUD — первым появлением и
   `ctx.move_to_top(layer)`. Popup панели выше HUD автоматически. Запасной
   путь «`Area` на узел» не нужен.
4. **`set_focus_lock_filter` — принято как в спеке**, с поправками П1 и П5.
   WASD мира при `Focus::Off` не теряется, если ни хаб, ни узлы не
   `FOCUSABLE`.
5. **AccessKit через дочерний `Ui` — принято как в спеке.** В потоке —
   `new_child` с ролью и (для popup/меню) `accessibility_parent`. В HUD —
   сам корень `Ui::new` с ролью. `Focus` к узлам движок обрабатывает сам.
6. **Тап без hover, перескок, отпускание на соседе — принято как в спеке**
   (регистрация всех видимых узлов + фильтр `resolve` + закрепление узла с
   `Pressed`). Запасной путь «задержка в кадр» не нужен.

Вердикт §13 (C2) подтверждён. Опровергатель §13 («узлы-виджеты в слое HUD не
пропускают ввод к холсту под пустым местом») не сработал.

## Рецепты (для Task 8–11)

```rust
use egui::{accesskit::{Action, Role}, Align2, AreaState, Context, EventFilter,
           Id, LayerId, Order, Pos2, Rect, Response, Sense, Ui, UiBuilder, Vec2};

/// Чувство узла, хаба при Focus::Off, подложки и индикатора (П1).
fn node_sense() -> Sense { Sense::CLICK | Sense::DRAG }
/// Хаб при Focus::Tab — единственная остановка Tab.
fn hub_sense_tab() -> Sense { Sense::click() | Sense::DRAG }

/// Слой HUD (show_hud / show_popup): ничего не выделяет.
fn hud_ui(ctx: &Context, layer: LayerId, role: Role, label: &str) -> Ui {
    Ui::new(ctx.clone(), layer.id, UiBuilder::new()
        .layer_id(layer)                      // LayerId::new(order, hud_id)
        .max_rect(ctx.content_rect())          // П6
        .accessibility_role(role)              // Toolbar / Menu
        .accessibility_label(label))
}

/// Каждый кадр после регистрации узлов (К1, К3, П3).
fn set_hud_state(ctx: &Context, layer: LayerId, hot: Option<Rect>) {
    // hot — ограничивающий прямоугольник узла под курсором по resolve
    // (координаты слоя; при transform — обратное преобразование, К26).
    let r = hot.unwrap_or(Rect::from_min_size(Pos2::new(-1.0e4, -1.0e4), Vec2::ZERO));
    ctx.memory_mut(|m| m.areas_mut().set_state(layer, AreaState {
        pivot_pos: Some(r.min), pivot: Align2::LEFT_TOP, size: Some(r.size()),
        interactable: true,                    // false выключит слой целиком
        last_became_visible_at: None,
    }));
}

/// Узел: регистрируется каждый кадр, пока виден или закреплён нажатием.
/// `pressed_at` — точка нажатия, хранится движком между кадрами
/// (`press_origin` в кадре отпускания уже сброшен, input_state/mod.rs:1214).
fn node(ui: &mut Ui, id: Id, bounds: Rect, pressed_at: &mut Option<Pos2>,
        resolve_is_me: impl Fn(Pos2) -> bool) -> bool {
    let r: Response = ui.interact(bounds, id, node_sense());
    if r.is_pointer_button_down_on() && pressed_at.is_none() {
        *pressed_at = ui.input(|i| i.pointer.press_origin()); // запомнить при нажатии
    }
    let fired = if r.clicked_by(egui::PointerButton::Primary) {
        // Нажатие и отпускание в одном кадре: точку нажатия не успели
        // запомнить, берём точку клика (она в пределах max_click_dist).
        let at = pressed_at.take().or(r.interact_pointer_pos());
        at.is_some_and(&resolve_is_me)         // угол квадрата — поглощено без действия
    } else {
        r.clicked()                            // AccessKit Click / Enter (FAKE_PRIMARY_CLICKED)
    };
    if !r.is_pointer_button_down_on() && !r.dragged() { *pressed_at = None; }
    fired
}
// Закрепление: Id узла с is_pointer_button_down_on() || dragged() регистрируется
// и тогда, когда он ушёл со страницы/из раскладки (interaction.rs:119–124).
// drag_stopped() на A с resolve(отпускание) != A — отмена.

/// Хаб: фильтр фокуса (К7, П5).
fn hub(ui: &mut Ui, id: Id, rect: Rect, tab: bool) -> Response {
    let r = ui.interact(rect, id, if tab { hub_sense_tab() } else { node_sense() });
    if r.gained_focus() { ui.ctx().request_repaint(); }   // кадр, где встанет фильтр
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter {
            horizontal_arrows: true, vertical_arrows: true, escape: true, tab: false,
        }));
    }
    // r.clicked() при has_focus() и roving != хаб — это Enter по узлу, не клик хаба.
    // Esc без открытых чипов: ui.memory_mut(|m| m.surrender_focus(id)).
    r
}

/// Дерево AccessKit в потоке (show/show_in) и в popup с владельцем.
fn panel_ui(ui: &mut Ui, area: Rect, role: Role, owner: Option<Id>) -> Ui {
    let mut b = UiBuilder::new().id_salt("radial").max_rect(area).accessibility_role(role);
    if let Some(o) = owner { b = b.accessibility_parent(o); }
    ui.new_child(b)                            // в HUD вместо него — сам hud_ui
}
fn node_a11y(ui: &Ui, id: Id, r: &Response, role: Role, label: &str, k: usize, n: usize) {
    r.widget_info(|| egui::WidgetInfo::labeled(role, r.enabled(), label));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(role);
        node.add_action(Action::Click);
        node.set_position_in_set(k + 1);
        node.set_size_of_set(n);
    });
    // Click приходит как r.clicked(); Increment/Decrement/Expand/Collapse/Focus —
    // ui.input(|i| i.has_accesskit_action_request(id, Action::…)).
    // Focus: roving = узел; на хабе set_active_descendant(id.accesskit_id()).
}
```

## Не проверено спайком

- Стоимость `set_state` каждый кадр: вставка в `IdMap` и линейный
  `order.contains` по числу слоёв. Это ничтожно, но мерится бенчем этапа 1
  вместе с кадром на 64 узла.
- Настоящий экранный диктор и настоящий сенсорный бэкенд (тап смоделирован
  событиями egui-winit).
- Слои с трансформацией (К26) и `Scene` под HUD. `Scene` проверен только
  разбором кода (scene.rs:264), колесо — на `ScrollArea`.
- Пороги тяги HexField (К5): вне этого спайка, решение в §7.9 опирается на
  `drag_started` egui.

## Этап 2: соты (`HexOrbit`, `HexField`)

Предмет: риски решений R3–R6, R9, R15 плана
`docs/superpowers/plans/2026-11-02-egui-radial-stage2.md` (Task 1) и спеки
§7.9, §9.2: регистрация под лупой, тяга против клика, попадание в
шестигранник под преобразованием слоя, невидимый фокус-хаб, рисование сот без
аллокаций на соту.

Метод тот же: голый egui-код, ввод — `egui-test-rig`, тесты `s2_*` в
`egui-radial/tests/spike_input.rs`. Сцена: экран 400 × 400, квадрат панели
100..300, холст мира `click_and_drag` в корне; «соты» — `ring(0..=1)`
(7 клеток острием вверх, `S = 24`) вокруг (200, 200), каждая —
`ui.interact(плитка S·√3 × 2S, CLICK | DRAG)`; картинка 93 % клетки, у
«поднятой» лупой ×1,55. Площадь тяги — `CLICK | DRAG` на квадрат,
регистрируется первой. Слой HUD с `set_state` либо тот же слой, что и холст
(`show_in`). Ссылки `файл:строка` — от `egui-0.37.0/src`, `epaint-0.37.0/src`,
`emath-0.37.0/src`.

```
CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test spike_input s2_ -- --nocapture
```

Итог: 16 тестов, все зелёные (файл целиком — 48). План **не
останавливается**: тяга не ломает клик, сквозной ввод вне `pan(true)` не
затронут, лупа от хита отделима. Найдено десять поправок С1–С10 (раздел
«Поправки этапа 2»), внесены в план и спеку §7.9.

### Результаты

| Блок | Тест | Проверяет | Итог |
|---|---|---|---|
| а | `s2_enlarged_picture_over_neighbor_does_not_steal_click` | R4, H3 | ПОДТВЕРЖДЕНО (+ фильтр `resolve` обязателен в углах) |
| а | `s2_rect_moved_between_frames_hit_uses_previous_pass` | R7, фильтр | ОПРОВЕРГНУТО ожидание «свежий `resolve` спасает» → С7 |
| а | `s2_set_state_hot_rect_is_hit_rect_not_picture` | R3, К1 | ПОДТВЕРЖДЕНО |
| б | `s2_press_on_node_move_below_click_dist_is_click_not_pan` | R5, H4 | ПОДТВЕРЖДЕНО |
| б | `s2_press_on_node_move_beyond_click_dist_is_drag_not_click` | R5, R7, H4 | ПОДТВЕРЖДЕНО (+ С1, С2) |
| б | `s2_press_near_edge_leaving_rect_within_click_dist_is_drag_and_click` | R5 | ИЗМЕРЕНО: тяга **и** клик → С3 |
| б | `s2_long_still_hold_is_drag_by_time_but_not_moved` | R5 | ПОДТВЕРЖДЕНО мышью; касание → С4 |
| б | `s2_double_click_on_area_reaches_area_not_node` | R5, R7 | ПОДТВЕРЖДЕНО |
| б | `s2_area_drag_blocks_canvas_in_hud_layer` | R5 | ПОДТВЕРЖДЕНО |
| б | `s2_area_in_same_layer_click_goes_to` | R5 (`show_in`) | ПОДТВЕРЖДЕНО: клик и тяга — площади |
| б | `s2_other_widgets_not_hovered_while_dragging` | R6 | ПОДТВЕРЖДЕНО (+ С9) |
| б | `s2_wheel_over_area_and_over_node` | R5 (колесо) | HUD — ПОДТВЕРЖДЕНО при С5; `show_in` — ЧАСТИЧНО → С6 |
| в | `s2_hex_hit_under_layer_transform_matches_oracle` | §7.9 «Формы», К26 | ПОДТВЕРЖДЕНО (+ С8) |
| в | `s2_hex_hit_at_fractional_pixels_per_point` | то же, ppp 1,25/1,5/2 | ПОДТВЕРЖДЕНО |
| г | `s2_focus_hub_under_center_cell_click_goes_to_cell` | R9 | ПОДТВЕРЖДЕНО (+ С10) |
| д | `s2_hex_mesh_via_reused_path_allocs_constant` | R15 | ПОДТВЕРЖДЕНО |

### (а) Картинка отдельно от хита: ПОДТВЕРЖДЕНО

- Клетка A нарисована ×1,55 и накрывает картинкой полплитки восточного
  соседа B. Клик в B внутри картинки A, вне прямоугольника A получает B:
  egui картинку не видит, хит-тест идёт по зарегистрированным
  прямоугольникам (hit_test.rs:60–80).
- Прямоугольники плиток диагональных соседей перекрываются углами. В
  перекрытии egui называет **последнего зарегистрированного**
  (hit_test.rs:430, «in case of a tie, take the last one»). Точка в плитке A,
  попавшая и в прямоугольник СВ-соседа, «кликает» СВ; `resolve` по точной
  форме отдаёт A. Фильтр `resolve` (рецепт этапа 1) для сот обязателен, порядок
  регистрации цель не решает.
- `set_state` по `resolve` плиток: над увеличенной картинкой вне всех
  прямоугольников `is_pointer_over_egui` и `egui_wants_pointer_input` ложны,
  клик уходит миру; над плиткой истинны. Лупа хит не расширяет.
- **Сдвиг между кадрами (анимация `pan`).** Клетки сдвинуты на 30 pt в кадре
  нажатия. egui выбирает виджет по прямоугольникам **прошлого** прохода
  (context.rs:517–547, interaction.rs:160–170), то есть по картинке, которую
  пользователь видел, когда нажимал: клик получает B. «Свежие» формы кадра
  нажатия в той же точке дают A, клетку, которой под указателем на экране не
  было. Ожидание плана «фильтр `resolve` по свежим формам спасает»
  опровергнуто: фильтр должен брать сдвиг прошлого прохода (поправка С7).
  Сейчас `engine/input.rs` берёт цель нажатия `engine.resolve(origin)` по
  раскладке текущего кадра.

### (б) Тяга против клика: ПОДТВЕРЖДЕНО, с поправками

- Порог — `InputOptions::max_click_dist` = 6 pt (input_state/mod.rs:66, 114),
  читается `ctx.options(|o| o.input_options.max_click_dist)`. Поля
  `style.interaction.max_click_dist` в egui 0.37 нет (поправка С1).
- Узел `CLICK | DRAG` над площадью `CLICK | DRAG` в HUD. Сдвиг на 5 pt — клик
  соты, тяги нет ни у кого. Сдвиг на 7 pt — тяга соты, клика нет
  (`could_any_button_be_click`, input_state/mod.rs:1539–1555), площадь и мир
  тяги не получают: egui закрепляет тягу за виджетом нажатия.
- egui решает тягу `CLICK | DRAG`-виджета в кадре, где расстояние от нажатия
  впервые больше порога (interaction.rs:197–218). `drag_delta` кадров до
  решения пропадает: сумма `drag_delta` за жест = 1 pt при сдвиге 7 pt,
  `total_drag_delta()` = 7 pt (поправка С2).
- Нажатие у края соты и уход из её прямоугольника в пределах порога: egui
  решает тягу сразу («указатель вне виджета», interaction.rs:197–218) и при
  отпускании **ещё и** выдаёт клик (interaction.rs:174–184). Условие R5
  «`dragged()` и расстояние больше порога» обязательно, голый `dragged()` не
  годится (поправка С3).
- Неподвижное удержание мышью дольше `max_click_duration` (0,8 с,
  input_state/mod.rs:74, 115): `dragged()` по времени
  (`is_decidedly_dragging`, input_state/mod.rs:1566–1571), сдвиг 0, клика нет.
  Обоснование R5 «тяга требует расстояния» верно.
- То же удержание **пальцем** (`Event::Touch` + эмуляция указателя) — долгое
  касание: `long_touched()` = `secondary_clicked()` (response.rs:216), цели
  нажатия и тяги сняты (interaction.rs:142–154). Последующее движение того же
  касания тягу не начинает (поправка С4).
- Двойной клик по пустому месту площади — `double_clicked()` площади, не соты.
  По соте — соте. Тяга с площади в HUD забирает тягу и клик у холста.
- `show_in` (тот же слой): площадь зарегистрирована после холста и лежит
  сверху. Клик и тяга достаются площади (hit_test.rs:364–379), холст ничего не
  получает, но `contains_pointer()` холста истинен: слой не отсекается.
- Во время тяги с соты соседи не наведены. `hovered` получает только
  тянущийся (interaction.rs:257–262; context.rs:1838–1841 гасит наведение
  остальных при нажатой кнопке). `contains_pointer()` соседа под курсором
  истинен. Сам тянущийся остаётся `hovered()` (поправка С9). После отпускания
  наведение возвращается со следующего кадра.
- **Колесо** (мир — `ScrollArea` или настоящий `egui::Scene`):

  | Размещение, `set_state` | Над пустым местом площади | Над сотой | Вне квадрата |
  |---|---|---|---|
  | HUD, квадрат (рецепт `pan(true)`) | ScrollArea — нет, Scene — нет | нет / нет | крутится / крутится |
  | HUD, прямоугольник соты (рецепт этапа 1) | **ScrollArea — крутится**, Scene — нет | — | — |
  | `show_in`, тот же слой | крутится / крутится | крутится / крутится | — |
  | `show_in` + `smooth_scroll_delta = 0` над квадратом | ScrollArea — нет, **Scene — крутится** | — | — |

  `ScrollArea` спрашивает `rect_contains_pointer` → `layer_id_at`
  (scroll_area.rs:1322–1328, context.rs:3656–3679), `Scene` — итог хит-теста
  `contains_pointer()` (scene.rs:263–264). При `set_state` по соте площадь
  поглощает клик над пустым местом, а колесо там уходит `ScrollArea`:
  несогласованно (поправка С5). В том же слое ничего не отсекается. Погасить
  колесо в `ctx.input_mut` помогает против объемлющей `ScrollArea`: она читает
  ввод после содержимого (scroll_area.rs:1370). `Scene`, в чьём содержимом
  лежит панель, читает колесо **до** содержимого (`register_pan_and_zoom`,
  scene.rs:222, содержимое — scene.rs:237), и погасить его нельзя (поправка С6).

### (в) Попадание в шестигранник под преобразованием: ПОДТВЕРЖДЕНО

- Слою HUD задано `ctx.set_transform_layer(layer, TSTransform { scaling: 1.5,
  translation: (70, 60) })`, клетки зарегистрированы в координатах слоя.
  Плотная сетка полупикселей по всему полю (143 178 точек при ppp 1;
  224 473 / 324 628 / 579 618 при ppp 1,25 / 1,5 / 2). Там `resolve` по
  `ctx.layer_transform_from_global(layer) * p` и копии
  `Shape::Hex::contains` совпадает с оракулом «по полуплоскостям» (образы
  вершин на экране) всюду вне полосы ±0,5 px у рёбер.
- Кадры с указателем в центрах пикселей (2 116 / 3 249 / 4 624 / 3 721
  кадров):
  - `InputState::pointer.hover_pos()` отдаёт **экранную** точку: egui её сам
    не переводит.
  - `Response::hover_pos()` и `interact_pointer_pos()` уже в координатах слоя
    (response.rs:629–639, context.rs:1826–1836).
  - Клетка оракула `contains_pointer()`: хит-тест переводит точку в слой сам
    (hit_test.rs:54–56).
  - `is_pointer_over_egui` истинен ровно над сотами при `set_state` с
    прямоугольником **в координатах слоя**: `Areas::layer_id_at` переводит его
    на экран сам (memory/mod.rs:1294–1298).

  Это поправка С8.
- Радиус поиска egui (5 pt) сравнивается с расстоянием в координатах слоя
  (hit_test.rs:70–73). При масштабе 1,5 на экране он 7,5 pt.
- Вращение: `TSTransform` egui 0.37 — только `scaling` и `translation`
  (emath ts_transform.rs:11–17). **Вращение слоёв egui не поддерживает;
  шестигранник всегда острием вверх.** Тест разбирает `TSTransform` без `..`,
  и сборка упадёт, если поле вращения появится.

### (г) Невидимый фокус-хаб `HexField`: ПОДТВЕРЖДЕНО

Хаб `Sense::click() | Sense::DRAG` (фокусируемый) на прямоугольнике
центральной клетки зарегистрирован раньше клетки `CLICK | DRAG`:
- клик мышью получает клетка: при равных прямоугольниках egui берёт
  последнего, hit_test.rs:430;
- Tab даёт фокус хабу;
- Enter и Space — `clicked()` хаба (context.rs:1758–1765). Клетка их не
  получает, и движок относит их к roving-цели, как у `Orbit`;
- дерево AccessKit валидно: хаб и клетки — дети корня HUD, роль хаба своя.

Клик мышью по клетке (и по центральной под хабом) при хабе в фокусе
**снимает** фокус. `surrender_focus_on` по умолчанию срабатывает на нажатия, а
наведена клетка сверху, не хаб (context.rs:1843–1852). Это поправка С10.

### (д) Рисование сот без аллокаций на соту: ПОДТВЕРЖДЕНО

Заливка и контур 1 px внутри для 12 и 49 сот собираются в один `Mesh` через
переиспользуемый `epaint::tessellator::Path` (`feathering = 1/ppp`). Сетку
резервирует `Mesh::reserve_vertices/reserve_triangles` по числу сот. Счётчик
выделений текущего потока:

| Способ | Рисование, 12 / 49 сот | Кадр egui + `ctx.tessellate`, 12 / 49 |
|---|---|---|
| один `Mesh` через `Path` | 3 / 3 (вершины, индексы, `Arc` фигуры) | 28 / 28 |
| `Shape::convex_polygon` на соту | 12 / 49 (`Vec` точек на соту) | 46 / 87 |

Сигнатуры egui 0.37 для Task 6–8:
- `Path::default()`, `clear()`, `add_line_loop(&[Pos2])` (≥ 2 точек, иначе
  `assert!`, tessellator.rs:432–435);
- `fill_and_stroke(feathering, fill, &PathStroke, &mut Mesh)`
  (tessellator.rs:485–502, может развернуть обход);
- `PathStroke { width, color: ColorMode::Solid(c), kind: StrokeKind::Inside }`
  (stroke.rs:118–122). `ColorMode::UV` выделяет память
  (tessellator.rs:1113), брать только `Solid`;
- `Mesh::reserve_vertices/reserve_triangles` (mesh.rs:186–197);
- `Shape::mesh(impl Into<Arc<Mesh>>)` (shape.rs:384).

`Path` — `Clone + Debug + Default` (tessellator.rs:326), его можно хранить
между кадрами в состоянии движка.

### Поправки этапа 2 (внесены в план и спеку §7.9)

- **С1 (R5).** Порог тяги — `ctx.options(|o| o.input_options.max_click_dist)`
  (`InputOptions`), не `style.interaction.max_click_dist`.
- **С2 (R5, R7).** Сдвиг поля во время тяги — от точки нажатия:
  `pan = pan_at_press + total_drag_delta() / k`. Сумма `drag_delta` теряет
  путь до решения тяги (до 6 pt), и поле отстаёт от руки.
- **С3 (R5).** В одном жесте egui может выдать `dragged()` и `clicked()`
  (уход из прямоугольника цели в пределах порога). Клик засчитывается
  (фильтр `resolve` точки нажатия), тяга поля не начинается: условие
  расстояния R5 обязательно.
- **С4 (R5).** Касание: неподвижное удержание > `max_click_duration` —
  `long_touched()` (= `secondary_clicked()`). Действия у сот на него нет,
  тяга этим касанием уже не начнётся (egui сняла цели). Документировать.
- **С5 (R5, R6).** В HUD при `pan(true)` `set_state` — квадрат поля
  (∩ клип) **каждый кадр**, не только во время тяги. С прямоугольником соты
  площадь поглощает клик, а колесо над пустым местом уходит `ScrollArea` мира.
- **С6 (R5, `show`/`show_in`).** В том же слое площадь забирает клик и тягу,
  но не колесо. При `pan(true)` и указателе над квадратом
  (`ui.rect_contains_pointer(квадрат)`) вид гасит колесо:
  `ctx.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO)`. Это спасает от
  объемлющей `ScrollArea`. `Scene`, в чьём содержимом лежит панель, колесо
  читает раньше — ограничение `show_in`, документируется.
- **С7 (R7, фильтр §7.9).** Цель нажатия — по сдвигу поля **прошлого
  прохода** (показанного пользователю). Если сдвиг изменился с прошлого
  кадра: `resolve(p + (pan_now − pan_prev)·k)`. egui выбирает виджет по
  прошлому проходу сам. Свежая раскладка дала бы клетку, которой под
  указателем не было. Во время тяги не нужно (кнопка уже нажата).
  *Волна 2 (A1):* обобщено — цель разрешается по снимку всего изображения
  прошлого прохода (сдвиг, анимации раскрытия, страницы и чипов), поправка
  сдвигом больше не нужна.
- **С8 (R3, R4, К26).** Указатель из `InputState` — экранный. Центр лупы,
  параллакс и `resolve` по нему считать через
  `ctx.layer_transform_from_global(layer)`. `Response::hover_pos()` и
  `interact_pointer_pos()` уже в координатах слоя. Прямоугольник
  `set_state` — в координатах слоя. Вращения нет.
- **С9 (R6).** Соседей во время тяги egui не наводит сам. Тянущийся виджет
  остаётся `hovered()`: подсветку цели нажатия на время тяги гасит движок.
- **С10 (R9).** Клик мышью по любой соте (и по центральной под хабом) снимает
  фокус с хаба. Space, как и Enter, — `clicked()` хаба.

### Ruling этапа 2

- **R3 (лупа) — принято** с С8: центр лупы — указатель в координатах слоя.
  Хит лупа не меняет (блок а).
- **R4 (параллакс) — принято**: картинка двигается, хит и регистрация
  неподвижны, `set_state` — по плиткам.
- **R5 (тяга) — принято** с С1–С6: площадь `CLICK | DRAG` первой, тяга с
  площади и с соты по `dragged()` **и** расстоянию > `max_click_dist`, сдвиг от
  точки нажатия, `set_state` = квадрат при `pan(true)`, колесо в том же слое
  гасится вручную (кроме `Scene`-родителя).
- **R6 (пассивный ввод на время тяги) — принято** с С9.
- **R7 (сдвиг поля) — уточнено** С2 и С7: хит нажатия — по показанному
  (прошлого прохода) сдвигу.
- **R9 (фокус-хаб) — принято** с С10: хаб `click() | DRAG` на прямоугольнике
  центральной клетки, перед клетками; клик мыши — клетке; Enter/Space —
  roving-цели.
- **R15 (рисование одним `Mesh`) — принято**, сигнатуры выше.

Остановки плана нет. Тяга не ломает клик (порог egui, С3). Сквозной ввод вне
`pan(true)` не меняется: площади нет. Лупа от хита отделима.

### Не проверено спайком этапа 2

- Настоящий сенсорный бэкенд (касания смоделированы событиями egui-winit).
- `Scene` с панелью в соседнем слое при `show_hud` проверен, вложение
  `show_in` в `Scene` — только колесо.
- Анимация открытия `Orbit` (радиус) тоже меняет раскладку между кадрами:
  С7 к ней применима, но этап 1 её не учитывала. *Закрыто волной 2 (A1):*
  регистрация — показанной позой, разрешение — по снимку прошлого прохода
  (оракул `input_passthrough::a1_*`, шаг 1/240 с).

## Этап 3: веер (`Fan`)

Предмет: риски решений R-C1–R-C3 и R-F5 плана
`docs/superpowers/plans/2026-11-03-egui-radial-stage34.md` (Task 1) с учётом
утверждённого дизайна v7 (раздел плана «УТВЕРЖДЁННЫЙ ДИЗАЙН»): ячейки —
четырёхугольники без срезов, хаб — правильный восьмиугольник, подложка —
оффсет-многоугольник с углами «ровный отступ», срез `c` = 3 pt только у
карточки и плашек.

Метод прежний: голый egui-код, ввод — `egui-test-rig`, тесты `s3_*` в
`egui-radial/tests/spike_input.rs`. Формы — копии формул макета v7
(`v5_core.js`: `rayChord`, `facetQuad`, `fanPlate`, `hubPoly`;
`v7_build.py`: `bevelSel`), веер `BottomRight`, 7 ячеек, `k = 1`
(`g = 4`, `p = 6`, хорды 142/196, апофема хаба 26, хаб в 38 pt от углов).
Регистрация — ограничивающие прямоугольники `CLICK | DRAG`: части подложки
(или вся подложка одним прямоугольником), хаб, хиты ячеек; холст мира
`click_and_drag` в корне; HUD с `set_state` по `resolve` или тот же слой
(`show_in`). Покрытие растра — `scratchpad/p34_raster.py` по выгрузке
треугольников (`RADIAL_SPIKE_DUMP=<папка>`).

```
CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test spike_input s3_ -- --nocapture
RADIAL_SPIKE_DUMP=<scratchpad> … s3_plate_selective_feather_mesh; python p34_raster.py <scratchpad>
```

Итог: 7 тестов, все зелёные (файл целиком — 55). Серия **не
останавливается**: подложка рисуется без швов и не выходит за контур, захват
тяги относительно хаба держит хаб под указателем. Одно ожидание плана
опровергнуто (HUD сам не пропускает углы прямоугольников, Ф1), найдены
поправки Ф1–Ф4.

### Результаты

| Блок | Тест | Проверяет | Итог |
|---|---|---|---|
| а | `s3_rotated_trapezoid_hit_matches_oracle` | R-C1, §7.9 «Формы», слой ×1,5 | ПОДТВЕРЖДЕНО |
| а | `s3_bbox_corner_of_neighbor_resolves_by_shape` | R-C3, фильтр `resolve` | ПОДТВЕРЖДЕНО |
| а | `s3_plate_parts_cover_contour` | R-C2 (оракул покрытия, Т-стыки) | ПОДТВЕРЖДЕНО (+ Ф2) |
| б | `s3_plate_parts_absorb_hud_passes_outside` | R-C3 (HUD) | ОПРОВЕРГНУТО «`set_state` пропускает углы» → Ф1 |
| б | `s3_show_in_plate_slop_area` | R-C2 (`show_in`) | ИЗМЕРЕНО: 16,1 % → 4,6 % (≤ 5 %) |
| в | `s3_plate_selective_feather_mesh` + `p34_raster.py` | R-C2 (рисование) | ПОДТВЕРЖДЕНО с Ф2; `Path::fill` — ОПРОВЕРГНУТО |
| г | `s3_hud_drag_grab_rebase_keeps_point_under_pointer` | R-F5 | ПОДТВЕРЖДЕНО (+ Ф3) |

### (а) Попадание в повёрнутые четырёхугольники: ПОДТВЕРЖДЕНО

- Слой HUD `TSTransform { scaling: 1.5, translation: (−80, −80) }`, формы в
  координатах слоя: 7 нарисованных ячеек (4 вершины), 7 хитов ячеек (вся
  клетка полярного разбиения, R-C3), хаб-восьмиугольник, карточка и плашка со
  срезом 3 pt (8 вершин), 9 выпуклых частей подложки и сама подложка
  (невыпуклая, 14 вершин). Сетка 0,5 pt по экрану, 2 034 716 проверок:
  попадание полуплоскостями (граница включена) по `T⁻¹·p` совпадает с
  оракулом чётности по образам вершин на экране вне полосы ±0,5 pt у рёбер;
  подложка — объединение частей. 3 364 кадра с указателем: `InputState` —
  экранная точка, виджет цели `resolve` — `contains_pointer()`,
  `is_pointer_over_egui` истинен ровно над формами (`set_state` в
  координатах слоя, С8 этапа 2). Вращения слоёв в egui нет
  (emath ts_transform.rs:11–17): «повёрнутая» трапеция — это вершины на
  лучах в координатах слоя, egui об этом не знает.
- Угол соседа: точка (103,8; 257,8) слоя — в форме хита 0 и в прямоугольнике
  хита 1 (зарегистрирован позже). egui называет 1 (последний из прямых
  попаданий, hit_test.rs:430), `resolve` по `interact_pointer_pos` — 0.
  Прямоугольники клиньев перекрываются сильнее сот: фильтр `resolve`
  обязателен для каждой ячейки.
- R-C2, оракул покрытия (n = 3…7, растр 0,25 pt, 700–740 тыс. точек на n):
  точка в контуре по чётности ⇔ точка в объединении частей; сумма площадей
  частей = площадь контура; у каждого шва есть двойник в соседней части с
  **побитово** теми же концами (нет Т-стыков). Контур — 11–14 вершин
  (`PLATE_MAX = 24` с запасом), частей 4–9, вершин в части ≤ 6
  (`POLY_MAX = 8` с запасом; ячейка — 4, хаб и прямоугольник со срезом — 8).
  Разбиение — Ф2.

### (б) Сквозной ввод подложки: для HUD ОПРОВЕРГНУТО, есть рецепт

- HUD с `set_state` по `resolve`, подложка частями. Внутри контура клик
  поглощён (`Part`), холст ничего не получает. В прямоугольнике подложки вне
  всех прямоугольников частей клик уходит миру.
- В прямоугольнике виджета, но вне всех форм (точка (209,3; 153,3) — угол
  хита ячейки 4 за внешней хордой подложки), клик **поглощён** (`Cell(4)`),
  хотя `is_pointer_over_egui` там ложен. `set_state` хит-тест не фильтрует:
  egui перебирает виджеты всех слоёв по их прямоугольникам
  (hit_test.rs:62–85), а `AreaState` задаёт только порядок слоёв
  (context.rs:517–547) и `layer_id_at`. Ожидание плана «в HUD углы
  пропускают (покрытие по `resolve`)» неверно (поправка Ф1).
- Рецепт «прокол»: если `resolve(наведение)` пуст и кнопки отпущены
  (`!PointerState::any_down()`), виджеты, чей прямоугольник содержит точку
  наведения, регистрируются с пустым прямоугольником (`Rect::NOTHING`,
  хит-тест его пропускает, hit_test.rs:68). Клик мышью в угол уходит миру,
  `is_pointer_over_egui` и поглощение согласованы. Остаток: сдвиг, нажатие и
  отпускание **в одном кадре** (тап без наведения, рывок) поглощаются углом:
  egui решает по прямоугольникам прошлого прохода (С7). Тап по форме
  работает (без наведения прокола нет, К4).
- `show_in` (тот же слой), доля квадрата веера 246 × 246 «поглощено, но вне
  формы» (сетка 0,5 pt): подложка одним прямоугольником — **16,1 %**,
  частями — **4,6 %** (ожидание плана ≤ 5 % выполнено; остаток — углы
  хитов ячеек и частей у внешней ломаной). egui подтверждает на сетке 8 pt
  (561 / 370 / 370 точек дальше 6 pt от краёв прямоугольников): клик уходит
  миру ⇔ точка вне всех прямоугольников; с проколом — ⇔ точка вне форм.

### (в) Меш подложки без швов: ПОДТВЕРЖДЕНО (с Ф2); `Path::fill` — ОПРОВЕРГНУТО

- Свой тесселятор выпуклой части: внутренний многоугольник (рёбра контура
  сдвинуты внутрь на `f = 1/ppp`, швы на месте) — непрозрачный веер; у
  каждого ребра контура — полоса: внешний край — само ребро (α = 0),
  внутренний — сдвинутое (α = 1). Полоса целиком внутри контура. Меш пула
  (`Arc::get_mut`, как `paint::hex`): подложка — меш 0, ячейки и хаб (все
  рёбра в маске) — меш 1. Треугольники выгружены из `FrameOutput`:
  тесселятор копирует `Shape::Mesh` как есть (epaint tessellator.rs:1597).
- `p34_raster.py`: физические пиксели при ppp, 6 × 6 подвыборок, «over» по
  вершинным альфам. Для n = 3 и 7, ppp 1 / 1,25 / 1,5 / 2 (52 / 64
  треугольника):

  | Меш | Пиксели глубже `f` (мин) | Пиксели на швах (мин) | Альфа вне контура (макс) |
  |---|---|---|---|
  | свой, маска рёбер (Ф2) | 1,00000 | 1,00000 (972–3 838 пикс.) | 0 |
  | `Path::fill` по частям | 0,826 | 0,826 — шов виден | 0,68–0,73 |

  Поперёк шва внутри полосы растушёвки альфа непрерывна: разность в точках
  ±0,002 px не больше 0,0013 — это наклон самой полосы, не скачок. egui
  растушёвывает каждое ребро полосой по обе стороны (`0,5·f` наружу,
  tessellator.rs:913): на шве две полупрозрачные полосы дают 0,83, а край
  выходит за контур.
- Первый вариант (внутренние вершины полосы считались в каждой части от
  её рёбер) давал у шва вершины, равные лишь до 1e-5 pt: щели-иглы, одна
  подвыборка из 36 на шве пустая (0,972 при ppp 1,5 и при n = 7, ppp 1). С
  общими вершинами (Ф2) — 1,00000 везде.
- Выделения за кадр (установившийся режим): рисование 0 / 0, кадр egui
  целиком с тесселяцией 23 / 23 при 3 / 7 ячейках — не растут.

### (г) Тяга HUD с захватом относительно хаба: ПОДТВЕРЖДЕНО

- Слой HUD ×1,25 со сдвигом (40, 30), окно 1000 × 800; хаб — виджет
  `CLICK | DRAG`, нажатие в (6, −4) pt слоя от центра хаба, путь по диагонали
  через центр рамки и назад шагом 7 pt (236 кадров). Ориентация `Auto` — по
  хабу относительно центра рамки с гистерезисом 16 pt, `hub_offset` —
  ±(317/2 − 38). Перенос — до регистрации, как в `place::hud::drag`:
  `PointerState::is_decidedly_dragging` (input_state/mod.rs:1566–1571)
  истинен с первого кадра сдвига больше `max_click_dist`; `latest_pos`
  (input_state/mod.rs:1326) — экранный, перевод `T⁻¹`
  (`layer_transform_to_global(..).inverse()`).
- Захват относительно хаба: хаб = `T⁻¹·p − grab_хаба`, центр = хаб −
  `hub_offset(ориентация)`. 4 смены ориентации, центр квадрата прыгает на
  237,8 pt слоя, а захваченная точка хаба остаётся под указателем на
  **каждом** кадре: ошибка 0,000 pt. `dragged()` хаба — каждый кадр.
- Захват относительно центра (как в `place::hud` сейчас): хаб уходит
  из-под указателя на вектор смены `hub_offset` — до 426 pt экрана. egui
  тягу при этом не теряет: `dragged()` держится по `Id`, а не по
  прямоугольнику (interaction.rs:109–241), так что ошибка видна только
  глазом. Поправка Ф3.

### Поправки этапа 3

- **Ф1 (R-C3, §7.9).** В HUD `set_state` по `resolve` не пропускает углы
  ограничивающих прямоугольников: egui отдаёт клик виджету
  (hit_test.rs:62–85). Нужен прокол: при `resolve(наведение) == None` и
  `!any_down()` виджеты, содержащие точку наведения, регистрируются с
  `Rect::NOTHING` (закреплённое нажатие не трогается — кнопка нажата). Это
  касается всех целей HUD (части подложки, хиты ячеек, хаб), не только
  подложки; углы сот и орбиты в HUD сейчас тоже поглощаются. Остаток —
  нажатие с прыжком указателя в одном кадре — документируется. У
  `show`/`show_in` углы по R-C3 поглощаются (решение плана), прокол там не
  нужен; если решат пропускать, тот же рецепт работает (проверен).
- **Ф2 (R-C2).** Разбиение подложки и вершины полосы:
  - части — клинья из вершины веера (отсечение контура полуплоскостями через
    хаб, Сазерленд — Ходжмен с ε = 1e-3); швы — лучи границ ячеек и лучи
    через вершины выреза (восьмиугольник `хаб + g` правильный, луч из
    центра через его вершину — биссектриса угла). Тогда у вершины контура
    шов делит угол пополам, а в остальных точках шва контур прямой;
    соседний клин считает точку шва с `−d` и получает её побитово той же;
  - внутренние вершины полосы — **общие** для частей у шва: вершина
    контура — пересечение сдвинутых прямых двух рёбер контура; точка шва на
    прямом ребре — пересечение сдвинутой прямой ребра с лучом шва из хаба;
    внутренняя точка — на месте. Считать их от контура, а не от рёбер части
    (в спайке — `plate_inner`, поиск по побитовому равенству, без выделений).
    Для `Plate` удобнее хранить части списками индексов в общий массив
    вершин (контур + точки швов);
  - `Path::fill` egui для подложки непригоден (швы и выход за контур).
- **Ф3 (R-F5).** `grab` — относительно хаба (`T⁻¹·p_нажатия − хаб`), центр
  квадрата каждый кадр считается от хаба. Для видов с `hub_offset = 0` это
  то же, что сейчас; `place::hud` меняется только в этом месте.
- **Ф4 (R-C2, R-C3).** Цифры поглощения для документации `show_in`: углы
  прямоугольников частей и хитов — 4,6 % квадрата веера (подложка одним
  прямоугольником — 16,1 %).

### Ruling этапа 3

- **R-C1 (`Shape::Poly`, `POLY_MAX = 8`) — принято.** Полуплоскости
  совпадают с оракулом под преобразованием слоя; в утверждённом дизайне
  ячейка — 4 вершины, хаб и прямоугольник со срезом — 8, часть подложки ≤ 6.
- **R-C2 (`Plate` + выпуклые части, свой тесселятор с маской рёбер) —
  принято с Ф2.** Опровергатель плана (шов при ppp 1,25/1,5) не сработал при
  общих вершинах полосы.
- **R-C3 (хит — вся клетка, рисунок меньше) — уточнено Ф1:** в HUD углы
  пропускаются только проколом, без него поглощаются.
- **R-F5 (позиционирование по хабу) — принято с Ф3.**

Остановки серии нет.

### Не проверено спайком этапа 3

- Настоящий растеризатор GPU: покрытие считает модель с подвыборками в
  `p34_raster.py`. Общие вершины рёбер побитово равны, а для таких рёбер
  правило растеризации GPU щелей не даёт.
- Второй ряд детей (`FanChildren::Row`) со «ступенью» контура. У вогнутой
  вершины ступени шов вдоль продолжения ступени (луч не через хаб) не
  делит угол пополам, и общая вершина полосы с одной стороны ляжет мимо шва.
  Правило для Task 4: шов из вогнутой вершины — по биссектрисе её угла до
  ближайшего луча-шва (точка встречи — вершина обеих частей). По умолчанию
  утверждены плашки (`Plates`), ступени нет.
- Ориентации, кроме `BottomRight`, проверены только формулами (отражение
  знаками; при `sx·sy = −1` обход меняет знак, `convex_contains` берёт знак
  площади).

## Этап 4: колесо (`Wheel`)

Предмет: риски R-W7 (захват жеста), R-W9 (клик мира), W8 плана
`docs/superpowers/plans/2026-11-03-egui-radial-stage34.md` (Task 13). Метод
прежний: голый egui-код, тесты `s4_*` в `egui-radial/tests/spike_input.rs`.
Сцена 400 × 400: мир — холст `CLICK | DRAG` на весь экран, либо `ScrollArea`
(`ScrollSource::ALL` — по умолчанию мышью она не тянется, `drag: OnTouch`,
scroll_area.rs:282), либо `Scene`; «колесо» — слой `Foreground` без `Area`
с площадью `Sense::drag()` на `content_rect` и `set_state` на неё же,
открывается кодом теста в кадре нажатия.

```
CARGO_INCREMENTAL=0 cargo test -p egui-radial --all-features --test spike_input s4_ -- --nocapture
```

Итог: 11 тестов, все зелёные (файл целиком — 66). Серия **не останавливается**.

| Блок | Тест | Итог |
|---|---|---|
| а | `s4_set_dragged_id_in_press_frame_blocks_world_drag` | ПОДТВЕРЖДЕНО: холст `dragged()`/`drag_started()` ложны во всех кадрах, площадь `dragged()` до отпускания, `drag_stopped()` в кадре отпускания; контроль без захвата — холст тянется |
| а | `s4_release_after_move_no_world_click` | ПОДТВЕРЖДЕНО: сдвиг > 6 pt — клика мира нет |
| а | `s4_release_without_move_world_click` | **R-W9 ПОДТВЕРЖДЕНО:** без сдвига холст получает `clicked()`; вторичная кнопка — `secondary_clicked()` и его `context_menu` открывается |
| б | `s4_gesture_widget_dragged_outside_rect` | ПОДТВЕРЖДЕНО: за рамкой площадь `dragged()`, отпускание где угодно — `drag_stopped()` |
| б | `s4_escape_aborts_gesture` | ПОДТВЕРЖДЕНО: `dragged()` снят, не возобновляется, `any_down` остаётся |
| б | `s4_focus_lost_mid_gesture` | `any_down` и тяга остаются, `InputState::focused == false` |
| б | `s4_pointer_gone_mid_gesture` | `any_down` и тяга остаются, `hover_pos == None` |
| в | `s4_scroll_area_and_scene_not_panned_during_gesture` | ПОДТВЕРЖДЕНО (W8): смещение 0; колесо мыши в жесте миру не уходит |
| г | `s4_open_frame_press_not_close` | ПОДТВЕРЖДЕНО с поправкой Ж2 |
| г | `s4_press_release_same_frame` | ПОДТВЕРЖДЕНО: `any_down` ложен → режим «щелчком» |
| д | `s4_octagon_sectors_hit_under_transform` | ПОДТВЕРЖДЕНО: 4332 точки, ppp 1,25/1,5/2, слой ×1,5 |

### Механизмы (со ссылками на egui 0.37.0)

- **Захват.** `Context::set_dragged_id` (context.rs:4776) ставит `dragged` и
  `potential_drag_id` сразу; дальше `interact` берёт `dragged =
  prev_snapshot.dragged` (interaction.rs) и не выбирает нового, пока не
  придёт `Released` (там `dragged = None`). Холст `CLICK | DRAG` ждёт решения
  тяги и после захвата её не получает. Вызывать до `interact` площади — тогда
  её `Response::dragged()` истинен уже в кадре открытия.
- **R-W9 принято без изменений.** Клик решается при `Released` по
  `potential_click_id`, взятому при `Pressed` (interaction.rs:161–165,
  :174–180) — от прошлого кадра, до кода колеса; `set_dragged_id` его не
  трогает, `potential_click_id` недоступен (`pub(crate)`). Если не было
  решительной тяги (сдвиг ≤ `max_click_dist` = 6 и ≤ `max_click_duration`),
  холст получает клик. Мир приложения обязан игнорировать клик, пока
  `RadialOutput::pointer_over` (истинен и в кадре отпускания).
- **Ж1. Отмена жеста — свои проверки колеса.** Esc egui снимает сам
  (interaction.rs:137); `WindowFocused(false)` чистит только клавиши
  (input_state/mod.rs:443) и **не** отпускает кнопку; `PointerGone`
  (input_state/mod.rs:1219) не отпускает кнопку и не снимает тягу. Отмена
  колеса: `!input.focused` или `hover_pos().is_none()` при зажатой кнопке, и
  потеря `dragged()` при ещё зажатой кнопке (Esc).
- **Ж2. Кадр открытия.** `set_state` обновляет `Areas` сразу, поэтому после
  него в том же кадре `is_pointer_over_egui()` уже истинен; правило «закрыть
  по нажатию вне» нужно считать до `set_state` с защитой кадра открытия (или
  после него — тогда защита не нужна). Колесо проверяет по `RadialOutput`
  после `set_state`.
- **Ж3. `any_down` как признак жеста.** В кадре, где нажатие и отпускание
  вместе, `any_down` ложен: колесо открывается в режиме «щелчком», без
  захвата; мир получает свой клик этого кадра.
- **Ж4. Клип слоя.** Виджеты слоя вне `clip_rect` корня слоя (там
  `content_rect` в координатах слоя) не попадают в хит-тест; квадрат колеса
  у HUD должен лежать внутри `content_rect` слоя.

### Ruling этапа 4

- **R-W7 (захват `set_dragged_id` в кадре открытия, площадь `Sense::drag()`
  на рамку) — принято**, дополнения Ж1–Ж3.
- **R-W9 — принято без изменений** (документируется в Task 22).
- W8 (мир не панорамируется) — подтверждено для холста, `ScrollArea`, `Scene`.

### Не проверено спайком этапа 4

- Касание: тап шлёт `PointerGone` в том же кадре, жест пальцем не проверялся
  (спека §13).
- Реальное окно winit: потеря фокуса и `PointerGone` — по событиям egui.

### Итог этапа 4 (после построения колеса)

Допущения спайка Task 13 подтвердились в построенном виде (`tests/wheel.rs`,
`tests/input_passthrough.rs`, `tests/idle.rs`, `engine/gesture.rs`):

- **Захват тяги.** `Context::set_dragged_id` в кадре открытия popup с зажатой
  кнопкой (`PointerState::any_down`) держит мир неподвижным (`world_not_panned_during_gesture`,
  холст и `ScrollArea`, контроль «без захвата — холст тянется»). Нажатие и
  отпускание одним кадром (`any_down` ложен) и открытие горячей клавишей — режим
  «щелчком», без захвата.
- **Отмены (Ж1).** Esc egui снимает сам; `WindowFocused(false)` и `PointerGone`
  кнопку не отпускают — их отслеживает `engine::gesture` (`escape_cancels_gesture`,
  `focus_lost_cancels_gesture`, `pointer_gone_cancels_gesture`); у каждого теста
  есть контроль «без отмены выбор есть».
- **R-W9 принято без изменений** и документировано (README, rustdoc `Wheel`,
  `RADIAL-INTEGRATION.md` «Колесо»); тест `world_click_after_still_release_is_flagged`
  закрепляет, что холст получает клик, а `pointer_over` истинен.
- **Поправка Ж2 реализована:** указатель, вставший на сектор в кадре открытия, при
  отсутствии кадра движка не считается учтённым движением (`open_and_pointer_in_same_frame_opens_tiles`).
- **Что нашли при построении.** Выход индекса в `Engine::wheel_hot` при уменьшении
  модели между кадрами (стресс); плитка по числу детей первой страницы на последней
  странице (ревью); цифры обходили `hold_to_confirm` (ревью).
- **Ограничения, которых спайк не видел** (исправлены ревью Task 21):
  `Gesture::max_moved` считался в экранных pt против порога в pt панели (теперь
  делится на масштаб слоя); открытие горячей клавишей при уже зажатой кнопке брало
  старый `press_origin` (теперь точка открытия). Реальное окно winit проверено
  приёмкой Task 20 (08.11.2026); касание не проверялось.
