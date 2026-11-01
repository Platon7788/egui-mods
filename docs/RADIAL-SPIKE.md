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
