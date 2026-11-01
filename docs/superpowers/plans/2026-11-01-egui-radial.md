# egui-radial Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Крейт `egui-radial` (круговые и сотовые панели) в workspace `egui-custom-mods`: общий движок + раскладки; этап 0 (спайк egui) и этап 1 (Orbit с размещениями `show`/`show_in`/`show_hud`/`show_popup`, сквозной ввод, клавиатура, AccessKit, элементы управления, мост темы, демо, документация). Этапы 2–4 (HexOrbit/HexField, Fan, Wheel) намечены в конце и детализируются после закрытия этапа 1.

**Architecture:** `engine` (попадание, события, фокус, страницы, фильтр, чипы, анимация, доступность, рисование) + `Arrangement` (чистая раскладка: позиции, формы, порядок, соседи, якоря) + `place` (размещения и слои). Все узлы — отдельные виджеты `click_and_drag`; нарисованное поглощает нажатие, пустое место прозрачно; точный `resolve` фильтрует. HUD — слой без выделения места, порядок и `pointer_over` через `Areas::set_state`. Независим от `egui-nav`.

**Tech Stack:** Rust 1.99, edition 2024, egui/epaint/emath 0.37, `egui-mods-core`, `egui-test-rig` (dev), AccessKit через egui.

**Spec:** `docs/superpowers/specs/2026-11-01-egui-radial-design.md` (редакция 4); протокол красной команды `.superpowers/radial/review-spec-findings.md`. Спека нормативна, план — её довод.

## Global Constraints

- Rust 1.99, edition 2024; `unsafe` запрещён (`[lints] workspace = true`).
- Зависимости крейта: только `egui`, `egui-mods-core`; dev: `egui-test-rig`, `egui-theme-kit` не нужен. **Нет зависимости от `egui-nav`** (ни прямой, ни через фичу).
- Комментарии и документация в коде — по-русски; README — английский; CHANGELOG («Не выпущено») — по-русски.
- Всё необязательное выключено по умолчанию (shortcuts, movable, wheel_step, hold_to_confirm, pan, slots, жесты); выключенное не меняет поведение и не стоит кадров.
- Простой = 0 кадров: `repaint_delay == Duration::MAX` после любого события-триггера (список в Task 14); ни одной бесконечной анимации.
- Состояния — сменой цвета внутри формы; фокус — 1 px по контуру внутри формы; заливки акцентом нет.
- Числа из публичных конфигов — через `egui_mods_core::sanitize`.
- Работа в `master`, без веток и worktree; `git add` только своих путей (в дереве бывают чужие `.xflow/`, `.superpowers/`); коммиты многострочные — через файл и `git commit -F`; без `git add -A`; не пушить до финального гейта (Task 20).
- Cargo строго последовательно, `CARGO_INCREMENTAL=0`; параллельные сборки запрещены; субагенты — только последовательно; без своих `target`.
- Гейты каждой задачи: `cargo test -p egui-radial --all-features`, `cargo clippy -p egui-radial --all-targets --all-features -- -D warnings`, `cargo fmt -p egui-radial -- --check` (rustfmt пишет LF — фантомные «M» от CRLF игнорировать, не откатывать). Финал — `bash scripts/check.sh` целиком.
- Визуальные правки проверяются скриншотом реального окна (процедура `menu_shot.ps1`/`crop.py` в scratchpad сессии; Alt нельзя, фокус через Shift).
- Модели исполнителей: Opus — Task 2, 7, 8, 9, 10, 11, 11b, 12, 13, 14, 19; Sonnet — остальные.

## Review Focus

Входы и условия, которые спека подразумевает, но тесты задач могут не покрыть; каждой строке соответствует тест в указанной задаче.

1. Клик по пустому месту HUD доходит до холста под ним; клик по нарисованному (узел, индикатор, отключённый, карточка хаба) — нет (Task 8, 11).
2. Нажатие на узле и увод на 20 pt не панорамирует холст (Task 8).
3. Тап без предшествующего hover и нажатие сразу после перескока курсора (Task 8).
4. Фокус хаба не ломает `wants_keyboard_input()` мира при `Focus::Off`; стрелки/Esc доходят до движка (Task 10, 11).
5. Alt+Tab (`WindowFocused(false)`) во время `hold_to_confirm` не выполняет действие (Task 12).
6. Два экземпляра/две сессии не делят состояние, фокус, сочетания (Task 9, 14).
7. Пустой/одиночный список, `capacity < 2`, NaN/∞ в размерах и значениях шага, диапазон шага нулевой (Task 3, 5, 12).
8. Несколько страниц + фильтр с совпадением на другой странице + смена состава во время открытого чипа (Task 7).

---

### Task 1: Скелет крейта, стиль, санитайзер

**Files:**
- Create: `egui-radial/Cargo.toml`, `egui-radial/src/lib.rs`, `egui-radial/src/style.rs`, `egui-radial/README.md`, `egui-radial/CHANGELOG.md`
- Modify: корневой `Cargo.toml` (member после `egui-nav`), `AGENTS.md` (строка крейта в списке), `scripts/check.sh` (если перечисляет крейты явно — проверить, добавить)
- Test: `egui-radial/src/style.rs` (`mod tests`)

**Interfaces:**
- Produces: `RadialStyle` (`#[non_exhaustive]`; `Clone`, `Debug`, `PartialEq`): поля — `node_size`, `ring_radius`, `hex_size`, `hub_size`, `chip_w`, `chip_h`, `chip_radius`, `chip_spread_deg`, `icon_size`, `anim_secs`, `stagger_ms`, `fill_opacity`, цвета `fg`, `fg_hover`, `fg_dim`, `fg_disabled`, `node_bg`, `node_bg_hover`, `line`, `accent`, `warn`, `critical`, `bg`; `RadialStyle::from_visuals(&Visuals) -> Self`; `pub(crate) fn normalized(&self) -> Self`; `pub(crate) fn scaled(&self, k: f32) -> Self` для `diameter/480`. Умолчания — таблица спеки §5.2.

- [ ] **Step 1: Write the failing tests** `normalized_clamps_hostile_numbers` (NaN/∞/−5/0/1e9 по каждому числовому полю → конечные, положительные, `fill_opacity ∈ 0..=1`, `icon_size ≤ 22`, `node_size ≥ 28`), `scaled_is_proportional`, `from_visuals_dark_and_light_differ_in_colors`.
- [ ] **Step 2: Run** `cargo test -p egui-radial` — FAIL.
- [ ] **Step 3: Implement** по образцу `egui-nav/src/style.rs` (структура, `normalized` через `egui_mods_core::sanitize`), без копирования логики навигации; `Cargo.toml` — как у `egui-nav` (workspace-поля, lints, features `serde`), зависимости `egui`, `egui-mods-core`; dev: `egui-test-rig`.
- [ ] **Step 4: Run** гейты — PASS.
- [ ] **Step 5: Commit** `feat(egui-radial): скелет крейта и RadialStyle`.

### Task 2: Спайк egui 0.37 — ввод, слои, фокус, доступность (этап 0)

**Files:**
- Create: `egui-radial/tests/spike_input.rs`, `docs/RADIAL-SPIKE.md`
- Modify: `egui-radial/Cargo.toml` (dev-зависимости, если нужны)

**Interfaces:**
- Produces: документ `docs/RADIAL-SPIKE.md` с решениями (go/no-go и выбранные приёмы), на которые опираются Task 8–11: как регистрировать узлы-виджеты, как делать слой HUD, как ставить `Areas::set_state`, как задавать фокус-фильтр, как строить дерево AccessKit.

Допущения проверяются **тестами на реальном egui** (`egui-test-rig`), без реализации виджета:

- [ ] **Step 1: Write the spike tests** (каждый — отдельный `#[test]` с говорящим именем, результат фиксируется в `docs/RADIAL-SPIKE.md`):
  1. `hud_layer_without_area_receives_input_on_registered_widget` — слой `Foreground` через `Ui::new(ctx, id, UiBuilder::new().layer_id(..))`, кнопка получает клик.
  2. `empty_space_of_hud_passes_click_to_canvas_below` — `click_and_drag` холст на `Background`, поверх слой HUD, в нём только `ui.interact` узлов в `Middle`/в том же слое; клик по пустому месту → холст `clicked()`.
  3. `hud_without_allocation_keeps_min_rect_empty` и `allocated_square_blocks_canvas_below` — подтверждает/опровергает К2 (выделение места блокирует).
  4. `layer_without_set_state_draws_above_but_hits_below_popup` — подтверждает К3; `set_state_puts_layer_in_order` — после `areas_mut().set_state` порядок отрисовки и попадания совпадает.
  5. `is_pointer_over_egui_true_over_node_false_over_empty_with_set_state` — К1.
  6. `all_nodes_registered_give_click_on_first_frame_of_press` и `only_resolved_node_registered_misses_touch_tap` — К4 (тап без hover).
  7. `node_with_click_and_drag_blocks_canvas_pan` и `node_with_click_only_lets_canvas_pan` — К12.
  8. `focus_lock_filter_keeps_arrows_and_escape_for_widget` и `unfocused_hub_keeps_wants_keyboard_input_false` — К7.
  9. `child_ui_with_accessibility_parent_builds_valid_tree` — К9 (родитель; Click/Increment через `AccessKit`-запрос).
  10. `interact_radius_attributes_near_miss_to_nearest_widget` — измерение `interact_radius`.
- [ ] **Step 2: Run** `cargo test -p egui-radial --test spike_input -- --nocapture`; **результаты (OK/ОПРОВЕРГНУТО)** записать в `docs/RADIAL-SPIKE.md` вместе с коротким объяснением механизма (ссылки на `file:line` egui).
- [ ] **Step 3: Ruling** в конце документа: для каждого п.1–6 §7.9 — «принято как в спеке» либо запасной путь, принятый вместо; если опровергнуто допущение, нарушающее вердикт §13 — **остановить план** и вернуть вопрос пользователю.
- [ ] **Step 4: Commit** `docs(egui-radial): спайк egui 0.37 — ввод, слои, фокус, доступность`.

### Task 3: Геометрия (чистая)

**Files:** Create `egui-radial/src/geom.rs`; Test: `mod tests` там же и `egui-radial/tests/geom_oracle.rs`.

**Interfaces — Produces** (все `pub(crate)`): `polar(cx, cy, r, deg) -> Pos2`; `axial_to_px(q, r, s) -> Vec2`; `px_to_axial(Vec2, s) -> (i32, i32)`; `ring(n) -> Vec<(i32, i32)>` (по часовой от верха); `Shape::{Circle{c, r}, Hex{c, s}, Sector{c, r0, r1, a0, a1}, Pill{rect, r}}` и `Shape::contains(Pos2) -> bool`, `Shape::bounds() -> Rect`; `clamp_chip(center, size, bounds, margin) -> Pos2`; `class(diameter, prev: Option<Class>) -> Class` (`Class::{Full, Compact, Tiny, Hub}`, гистерезис ±8); `fit(avail: Vec2, min, max) -> f32` (зажим только сверху, inf/NaN → `max`); `paginate(n, capacity) -> Pages` (`size = capacity − 1`, один циклический узел, `capacity < 2` → 2).

- [ ] **Step 1: Failing tests:** `axial_roundtrips_for_all_cells_ring0_to_ring4`, `ring_has_6n_unique_cells_in_clockwise_order_from_top`, `hex_contains_matches_pixel_oracle_on_dense_grid` (оракул-перебор по сетке 0,25 pt, граница ±0,5), `circle_sector_pill_contains_vs_oracle`, `clamp_chip_stays_inside_bounds_for_all_angles`, `class_has_hysteresis_no_flicker_on_boundary_jitter`, `fit_clamps_only_from_above_and_handles_inf_nan`, `paginate_cycles_pages_and_handles_capacity_0_1_2_and_n_0_1`.
- [ ] **Step 2: Run** — FAIL. **Step 3: Implement** чистые функции без `Ui`. **Step 4: Run** гейты — PASS. **Step 5: Commit** `feat(egui-radial): геометрия и оракул попаданий`.

### Task 4: Анимационные функции (чистые)

**Files:** Create `egui-radial/src/anim.rs` (+ tests).

**Interfaces — Produces:** `stagger(t: f32, i: usize, n: usize, per: f32) -> f32` (0..=1, монотонна, `t = 0 → 0`, `t = 1 → 1`); `spring_overshoot(t: f32) -> f32` (перелёт ≤ ~15 %, `1` при `t = 1`, без NaN); `shortest_angle_delta(from_deg, to_deg) -> f32` (накапливаемый угол кометы).

- [ ] **Step 1: Failing tests:** `stagger_is_monotone_and_bounded`, `stagger_endpoints_exact_for_any_i_n`, `spring_ends_at_one_and_never_nan`, `shortest_angle_never_exceeds_180_and_accumulates_without_wrap_jump`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): анимационные функции`.

### Task 5: Модель данных

**Files:** Create `egui-radial/src/model.rs` (+ tests).

**Interfaces — Produces:** `Glyph` (`new(text)`, `font(FontId)`), `Badge` (`count(u32)`, `dot()`, `warning()`, `critical()`), `RadialId(u64)` (из `.id(impl Hash)` либо хеша пути подписей; `from_label_path`), `Node<'a, A>` с конструкторами `new(label, action)`, `toggle(label, checked)`, `stepper(label, value, range, step)`, `gauge(label, value)`, `container(label)` и модификаторами `id`, `glyph`, `badge`, `progress`, `checked`, `hint`, `shortcut`, `enabled`, `visible`, `hold_to_confirm(Duration)`, `wheel_step`, `child(Child)`; `Child<'a, A>` (те же конструкторы, **без `child`**); `Radial<'a, A>` (`new`, `node`, `nodes()` итератор, `len`, сквозной обход «узел + дети» с `RadialId`, `find(id)`); `Hub` (`glyph`, `badge`, `progress`); `Selection::{Persistent, Momentary, None}`; `Labels::{Auto, Always, None}`; `Focus::{Tab, Manual, Off}`. Подписи — `Cow<'a, str>`; `A: Clone` нужен только при возврате.

- [ ] **Step 1: Failing tests:** `ids_are_stable_for_explicit_id_and_change_with_label_path_otherwise`, `repeated_labels_get_distinct_ids_by_repeat_number`, `stepper_value_is_clamped_and_nan_dropped`, `gauge_and_progress_sanitize_nan_and_range`, `child_cannot_have_children` (compile-fail через `trybuild` не нужен: тест-комментарий и `static_assertions`-подобная проверка отсутствием метода — проверить через doctest `compile_fail`), `building_model_twice_reuses_buffers_without_per_node_alloc` (счётчик аллокаций через `std::alloc` кастомный аллокатор в тесте-бенче, помечен `#[ignore]` + запускается отдельной командой), `explicit_id_collision_is_detected_in_debug`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): модель Radial/Node/Child`.

### Task 6: Состояние

**Files:** Create `egui-radial/src/state.rs` (+ tests).

**Interfaces — Produces:** `RadialState` (`Clone`, `Default`, `Debug`, `serde` за фичей, `#[serde(default)]`): `selected: Option<u64>`, `open: Option<u64>`, `page: usize`, `collapsed: bool`, `pan: Vec2`, `slots: Vec<Option<u64>>`, `hud_pos: Option<Pos2>`; методы `select(RadialId)`, `select_none()`, `set_open`, `set_page`, `clamp_to(&Radial, pages)` (зажим при смене состава).

- [ ] **Step 1: Failing tests:** `default_state_is_empty`, `serde_roundtrip_and_old_state_missing_fields` (под `serde`), `clamp_to_drops_unknown_ids_and_clamps_page`, `state_is_independent_per_instance_when_cloned`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): RadialState`.

### Task 7: Движок — ядро (раскладка, страницы, фильтр, события)

**Files:** Create `egui-radial/src/arrange.rs` (трейт `Arrangement` + `HexRing` для тестов), `egui-radial/src/engine/{mod,layout,filter,events}.rs`; Test: `egui-radial/tests/engine_core.rs`.

**Interfaces:**
- Consumes: Task 3 (`geom`), Task 5 (`model`), Task 6 (`state`).
- Produces: `pub(crate) trait Arrangement { fn items(&self, n: usize, d: f32, st: &StyleScaled) -> Vec<Slot>; fn neighbors(&self, i: usize, dir: Dir) -> Option<usize>; fn chip_anchor(&self, i: usize) -> (Pos2, f32); fn decor(&self, ..) -> Decor; }`, `Slot { shape: Shape, label_anchor: Anchor, order: usize }`; `Frame` (кадр движка: узлы, страницы, совпадения фильтра, `first_match`); `RadialEvent<A>`, `RadialOutput<A>` (`#[non_exhaustive]`, поля спеки §5.5); `filter::matches(&Node, &str, cache)`; автопереход страницы по фильтру.

- [ ] **Step 1: Failing tests:** `orbit_like_hexring_places_n_slots_without_overlap`, `pages_cycle_and_last_page_node_is_back_to_start`, `filter_is_case_insensitive_unicode_and_matches_children`, `filter_on_other_page_autojumps_and_emits_page_changed_once`, `first_match_is_first_in_visible_order`, `empty_filter_result_flagged_for_status_line`, `membership_change_with_open_chip_drops_open_if_node_gone` (Review Focus 8), `lowercase_cache_does_not_allocate_per_frame` (бенч-тест, `#[ignore]`), `events_vec_is_empty_without_alloc_in_idle`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): ядро движка — раскладка, страницы, фильтр, события`.

### Task 8: Движок — ввод: узлы-виджеты, поглощение, `show`/`show_in`

**Files:** Create `egui-radial/src/engine/input.rs`, `egui-radial/src/place/{mod,inline}.rs`; Test: `egui-radial/tests/input_passthrough.rs`.

**Interfaces:**
- Consumes: Task 2 (решения спайка), Task 7.
- Produces: `engine::input::register(ui, frame) -> Interactions` (по `Id` узла: `clicked/dragged/pressed/released/hovered`, `resolve(press_origin)`-фильтр, закрепление `Pressed`), поглощение нарисованного (`Sense::click_and_drag`), `Orbit::show(ui, &Radial, &mut RadialState)` и `show_in(ui, rect, ..)` (минимальная раскладка `HexRing`/Orbit-заглушка для теста), `Size::{Fixed, Fit}`, `RadialOutput::{pointer_over, used_rect, class}`.

- [ ] **Step 1: Failing tests (фикстура U8 в виде встроенной панели):** `click_on_empty_space_reaches_canvas_below`, `click_on_node_does_not_reach_canvas`, `click_on_indicator_or_disabled_node_is_absorbed`, `press_on_node_and_drag_20pt_does_not_pan_canvas`, `tap_without_hover_activates_node` (Review Focus 3), `release_on_neighbor_node_is_not_a_click_on_neighbor`, `corner_of_circle_bbox_absorbs_without_action`, `show_allocates_square_and_show_in_does_not`, `two_instances_have_independent_response_ids`, `fit_square_follows_available_and_class_hub_below_min`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): ввод — узлы-виджеты, поглощение, show/show_in`.

### Task 9: Orbit — раскладка, рисование, чипы, подписи

**Files:** Create `egui-radial/src/orbit.rs`, `egui-radial/src/paint.rs`; Test: `egui-radial/tests/orbit.rs`.

**Interfaces:** Produces: публичный билдер `Orbit` (`new(id)`, все билдеры ядра из спеки §5.5 кроме размещений HUD/popup), раскладка `OrbitArrangement`, рисование кольца/трека/кометы/узлов/бейджей/колец прогресса/подписей, чипы (`Shape::Pill`) с прижимом, строка состояния, анимация раскрытия (`animate_value_with_time` + `stagger`), хаб (раскрыть/свернуть, свёрнутый статус `Hub`), `Labels`, `fill_opacity`.

- [ ] **Step 1: Failing tests:** `ring_nodes_equal_angles_from_top_clockwise`, `chips_open_on_enter_and_stay_inside_bounds_at_every_angle`, `labels_auto_show_hover_selected_match_only`, `status_line_always_shows_title_and_live_text`, `collapsed_draws_only_hub_and_keeps_square`, `hub_shows_status_when_collapsed`, `comet_goes_shortest_way_and_accumulates`, `fill_opacity_scales_background_only`, `two_orbits_two_sessions_independent_state`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): Orbit — раскладка, рисование, чипы, подписи`.

### Task 10: Клавиатура, фокус, AccessKit

**Files:** Create `egui-radial/src/engine/keys.rs`, `egui-radial/src/engine/a11y.rs`; Test: `egui-radial/tests/keys_a11y.rs`.

**Interfaces:** Consumes: Task 2/9. Produces: roving-фокус движка, фокус-фильтр хаба (`set_focus_lock_filter`), правило первого кадра, `Focus::{Tab, Manual, Off}` + `surrender_focus` после клика при `Off`, Enter не кликает хаб, Esc в два этапа (чипы → закрыть/вернуть фокус); AccessKit: дочерний `Ui` с `accessibility_parent`, роли по таблице §7.8, `active_descendant`, опрос запросов действий; сочетания клавиш (`consume_first`, правило двух экземпляров).

- [ ] **Step 1: Failing tests:** `arrows_do_not_leave_via_egui_spatial_nav`, `escape_reaches_engine_and_closes_chips_then_returns_focus`, `enter_on_roving_node_is_not_a_hub_click`, `focus_off_does_not_set_wants_keyboard_input_after_click` (Review Focus 4), `home_end_wrap_and_page_node_reachable`, `tab_has_single_stop`, `shortcuts_only_when_enabled_and_first_instance_wins`, `shortcut_does_not_steal_from_text_edit`, `a11y_roles_and_states_by_node_kind`, `a11y_parent_is_menu_and_click_returns_action`, `a11y_increment_on_stepper_returns_stepped`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): клавиатура, фокус и доступность`.

### Task 11: Размещения `show_hud` и `show_popup`, слои, перенос

**Files:** Create `egui-radial/src/place/{hud,popup}.rs`; Test: `egui-radial/tests/hud_popup.rs`.

**Interfaces:** Consumes: Task 2 (`set_state`), Task 8–10. Produces: `show_hud(ctx, hud_id, ..)` (слой `Foreground`, `min_rect` пуст, `Areas::set_state` по узлу под курсором, `order(Order)`/`bring_to_front`, `movable` с `hud_pos` и `Moved`), `show_popup(ctx, anchor, open, ..)` (закрытие Esc/клик вне/выбор, захват/возврат фокуса, анимация открытия от `open` и момента открытия в `Memory`, прижим к `content_rect`), `RadialOutput::pointer_over`, `HubClicked` для класса `Hub`.

- [ ] **Step 1: Failing tests (фикстура U8 целиком):** `hud_over_canvas_passes_wheel_and_click_from_empty_space`, `is_pointer_over_egui_true_over_node_false_over_empty`, `two_huds_have_deterministic_order_and_bring_to_front_works`, `popup_over_hud_draws_and_hits_above`, `movable_off_by_default_and_drag_moves_hud_immediately_and_emits_moved_on_release`, `movable_clamps_to_content_rect`, `popup_closes_on_escape_click_outside_and_action_with_options`, `popup_focus_returns_to_previous_widget`, `popup_open_animation_plays_each_time_open_toggles`, `hub_class_emits_hub_clicked_instead_of_internal_popup`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): show_hud и show_popup, слои и перенос`.

### Task 11b: Рамка (`Host`), положение относительно рамки, закрепление и открепление

**Files:** Create `egui-radial/src/place/pin.rs`, `egui-radial/tests/pinning.rs`; Modify `place/hud.rs`, `state.rs` (`RadialState::placement`), `orbit.rs` (builders `host`, `pinning`), `engine/events.rs` (`Pinned`, `Unpinned`, `DockRequested`, `Moved` в координатах рамки), демо.

**Interfaces:** `Host::{Screen, Rect(Rect)}`; `Placement::{Floating{frac: Vec2, offset: Vec2}, Pinned{anchor: Anchor, margin: f32}}` (`serde`); `Anchor` (9 значений); `Pinning::{Off, Snap{threshold, unpin_distance, anchors}}`; чистые функции `pin::{anchor_points, nearest_anchor, to_abs, to_rel, clamp_to_host}`. Спека §6.1.

- [ ] **Step 1: Failing tests:** `placement_survives_host_resize_floating_and_pinned`, `pinned_follows_host_edges_when_host_changes`, `drag_shows_ghost_anchors_and_snaps_within_threshold`, `release_near_anchor_emits_pinned_and_state_is_pinned`, `drag_beyond_unpin_distance_emits_unpinned_and_goes_floating`, `host_rect_clips_panel_and_clamps_drag`, `hidden_parent_keeps_state_when_not_called`, `two_tabs_two_placements_independent`, `pinning_off_by_default_no_ghosts_no_events`, `pin_math_oracle_roundtrip_with_degenerate_hosts` (0, 1 pt, huge, NaN), `ghosts_request_frames_only_while_dragging`, `host_screen_is_content_rect_and_order_middle_for_tab_scope`.
- [ ] **Step 2: Run** — FAIL; **Step 3: Implement** (Opus), в демо добавить перенос/закрепление и вкладку-родителя («панель живёт во вкладке: переключение вкладок, изменение размера»); скриншоты призраков якорей и закреплённого состояния.
- [ ] **Step 4:** гейты; **Step 5: Commit** `feat(egui-radial): рамка Host, положение, закрепление и открепление`.

### Task 12: Элементы управления — переключатель, шаг, индикатор, удержание

**Files:** Create `egui-radial/src/engine/controls.rs`; Test: `egui-radial/tests/controls.rs`.

**Interfaces:** Consumes: Task 5, 8–10. Produces: события `Toggled`, `Stepped`, `HoldProgress/HoldCancelled`; шаг: клик по половинам чипа, `wheel_step`, ←/→; `hold_to_confirm` с отменами; индикатор.

- [ ] **Step 1: Failing tests:** `toggle_returns_toggled_with_new_value_and_does_not_set_selected`, `stepper_clicks_halves_arrows_and_wheel_when_enabled_only`, `stepper_clamps_range_and_ignores_nan_and_zero_range` (Review Focus 7), `gauge_absorbs_click_and_returns_no_event`, `hold_fires_after_duration_and_shows_ring`, `hold_cancels_on_release_window_focus_lost_pointer_gone_leave_shape_escape` (Review Focus 5), `hold_with_keyboard_uses_key_down`, `hold_accesskit_click_requires_confirmation`, `repaint_requested_only_while_holding`, `selection_none_never_writes_selected`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): переключатель, шаг, индикатор, удержание`.

### Task 13: Живые значения и анимации

**Files:** Modify `egui-radial/src/paint.rs`, `engine/*`; Create `egui-radial/src/engine/live.rs`; Test: `egui-radial/tests/live.rs`.

**Interfaces:** Produces: сравнение значений с прошлым кадром (один `Vec` в `Memory`), анимация перехода бейджа/кольца/индикатора (`animate_value_with_time`), «подпрыгивание» одним затухающим значением.

- [ ] **Step 1: Failing tests:** `badge_change_animates_then_stops`, `progress_ring_changes_only_on_data_change`, `unchanged_data_zero_repaints`, `live_state_survives_page_change`.
- [ ] **Step 2–4:** run/implement/gates. **Step 5: Commit** `feat(egui-radial): живые значения`.

### Task 14: Простой — параметризованный тест по всем триггерам; тема; мост

**Files:** Create `egui-radial/tests/idle.rs`; `Theme/egui-theme-kit/src/widgets.rs` (функция `radial_theme`, feature `radial`), `Theme/egui-theme-kit/Cargo.toml` (фича и зависимость, **без** `egui-nav`), `scripts/check.sh` (цикл по фичам: добавить `radial`); `egui-radial/tests/contrast.rs`.

**Interfaces:** Produces: `egui_theme_kit::widgets::radial_theme(&ThemePalette) -> RadialStyle`; тест простоя: после каждого из триггеров `repaint_delay == MAX` — раскрытие, выбор, фильтр, смена бейджа/прогресса, уход лупы (заготовка), комета, смена страницы, отмена удержания, закрытие popup/возврат фокуса, сворачивание, смена класса, перенос HUD, `Tiny`-popup.

- [ ] **Step 1: Failing tests:** `idle_after_every_trigger` (таблица триггеров), `contrast_wcag_icon_3_to_1_label_4_5_to_1_dark_and_light_all_packs`, `radial_theme_matches_from_visuals_shape`.
- [ ] **Step 2–4:** run/implement (в т. ч. исправить нарушители простоя) / гейты (`cargo test -p egui-theme-kit --all-features`). **Step 5: Commit** `feat(egui-radial): тест простоя по всем триггерам, мост темы radial`.

### Task 15: Демо `radial-demo`

**Files:** Create `egui-radial/examples/demo/{main,app,model}.rs`; Modify `egui-radial/Cargo.toml` (`[[example]] name = "radial-demo"`, dev-зависимости `eframe`, `egui-host`/`egui-theme-kit` по образцу `egui-nav` demo).

Демо повторяет макет v2 на egui: вкладка с `Orbit` (`show`), HUD над «радаром» (холст с кликом/колесом) с панелью автобоя (кнопки Старт/Стоп с `hold_to_confirm`, переключатели режима, шаг порога HP, индикатор цели, свёрнутый статус хаба), второй HUD, popup по горячей клавише; пульт: подписи, ёмкость, класс размера (ползунок размера), тема, `fill_opacity`, событие «+1 загрузка/+17 %», журнал `RadialEvent`.

- [ ] **Step 1:** реализовать; **Step 2:** `cargo build -p egui-radial --example radial-demo --release`; **Step 3:** реальное окно, скриншоты (покой, фильтр «пам», свёрнуто с статусом, чипы, HUD над радаром, светлая, `Tiny`) — просмотреть и увеличить; исправить визуальные дефекты; **Step 4: Commit** `feat(egui-radial): демо radial-demo`.

### Task 16: Документация этапа 1

**Files:** Modify `egui-radial/README.md` (EN), `egui-radial/CHANGELOG.md` (RU), корневые `README.md`, `AGENTS.md`; Create `docs/RADIAL-INTEGRATION.md` (сценарии U1–U8, раздел «Vailcore: док-пространство и HUD над радаром», правила `.id`, `Focus::Off` для HUD, `pointer_over`, `show_in` против `show`).

- [ ] **Step 1:** написать; **Step 2:** `cargo doc -p egui-radial --no-deps -- -D warnings`; **Step 3:** `bash scripts/check.sh --quick`; **Step 4: Commit** `docs(egui-radial): документация этапа 1`.

### Task 17: Общее ревью крейта (Opus) и одна волна исправлений

**Files:** `.superpowers/sdd/<plan>/review-final-findings.md` (рабочая область SDD).

- [ ] **Step 1:** Opus читает весь крейт + спеку, ищет слабые и неоптимальные места (аллокации на кадр, клоны, повторные обходы, лишние запросы кадров, дубли, мёртвый API, расхождения со спекой), результат — файл находок.
- [ ] **Step 2:** одна волна исправлений одним исполнителем (Opus), один сужённый ре-ревью; остаток — в ledger с решениями.
- [ ] **Step 3: Commit** по логическим группам.

### Task 18: Профилирование демо, бюджет кадра, оптимизация и стабильность анимаций (обязательно)

**Files:** Create `egui-radial/tests/budget.rs` (`#[ignore]`, запуск `-- --ignored`), `docs/RADIAL-PERF.md` (методика, цифры до/после), скрипты замера в scratchpad сессии; правки в `egui-radial/src/*` по результатам.

Требование пользователя: измерить на демо (release), как сильно мод «ест» ресурсы, изучить оптимизации, поднять качество, стабильность, надёжность и плавность анимаций: **ни просадок кадра, ни «масложора»**.

- [ ] **Step 1: Методика.** CPU — в % ВСЕХ ядер (как Диспетчер задач; % одного ядра только с подписью), эталон простоя ≈ 0 %; частота кадров и время кадра p50/p95/p99 и число кадров ≥ 2× медианы (подвисания) — на release-сборке демо с профайлером `egui-prof` либо со счётчиками кадров в демо; память (рабочий набор, приватные байты) и счётчик аллокаций за кадр (счётный аллокатор в бенч-бинарнике).
- [ ] **Step 2: Сценарии замера** (интерливенно, одна сборка, один хост, повтор ×3): (а) простой, все виды, окно в фокусе и без фокуса: CPU и кадры = 0; (б) раскрытие/сворачивание с анимацией; (в) наведение и движение курсора по узлам; (г) фильтр, набор текста, смена страниц; (д) `hold_to_confirm` в процессе; (е) HUD поверх «радара» с постоянно перерисовываемым холстом (панель не должна добавлять заметной цены); (ж) 8/32/64/128 узлов; (з) 10 минут циклов открытия/закрытия/фильтров: рост памяти и дескрипторов = 0 (утечки).
- [ ] **Step 3: Бюджет.** 64 узла: построение модели и кадр движка ≤ 0,3 мс (release) каждый, 0 аллокаций на узел в установившемся режиме, кадр целиком ≤ 1 мс на 64 узлах с анимацией; простой — 0 кадров. Цифры и пороги в `docs/RADIAL-PERF.md`.
- [ ] **Step 4: Оптимизация по профилю** (только то, что меняет ранжирование): горячие аллокации (String/Vec на кадр, галереи текста — кэш по `RadialId` и стилю, переиспользуемые буферы), повторные обходы, лишние `interact`/`set_state`, стоимость отрисовки (меши против множества `Shape`), вторые прогоны движка, дубль раскладки; сглаживание анимаций (единая функция времени, без рывков при смене открытого узла, перелёт без дрожи, комета без скачка), пропуски кадров при `request_repaint`.
- [ ] **Step 5: Стабильность и надёжность:** стресс-тест враждебного ввода (случайные события указателя, клавиш, фокуса, смена размера и состава каждый кадр, 10⁶ итераций без паники и без роста памяти) — ручной генератор случайных событий в тесте.
- [ ] **Step 6: Commit** `perf(egui-radial): профилирование демо и оптимизация`; результаты в `docs/RADIAL-PERF.md`, README (EN) — краткая таблица бюджета.

### Task 19: Реальное окно — приёмка этапа 1

**Files:** Скриншоты только в scratchpad; правки при дефектах.

- [ ] **Step 1:** HUD над радаром: клик по пустому месту выбирает цель на «радаре», по узлу — нет; WASD (эмуляция фокуса в игре) не теряется; Alt+Tab во время удержания не срабатывает; `is_pointer_over_egui` на живом окне; **Step 2:** прогнать идею с пользователем (скриншоты и демо), исправить; **Step 3: Commit** если были правки.

### Task 20: Финальный гейт, пуш, очистка

- [ ] **Step 1:** `bash scripts/check.sh` целиком (в нём `XIPC_SOURCE_DIR` подставляется сам; ~30 ГБ target); **Step 2:** обновить `docs/NEXT.md`, корневые README/CHANGELOG; **Step 3:** коммит и `git push origin master` (только свои файлы); **Step 4:** `cargo clean` — последним шагом; удалить рабочую область SDD; финальное сообщение со всеми `Ruling:`.

---

## Этапы 2–4 (намечены; детализируются после закрытия этапа 1)

- **Этап 2 — HexOrbit и HexField:** геометрия сот (`Shape::Hex`), раскладки `HexOrbitArrangement` и `HexFieldArrangement`, карточка хаба, слоты и `SlotRequested`, лупа (картинка отдельно от хита), параллакс, тяга (`pan`, `Sense::drag` на площадь, порог egui), фильтр смещает поле, стрелки в сторону, демо-вкладка, документация. Критерии H1–H9. Модель исполнителей: Opus для раскладок/лупы/тяги.
- **Этап 3 — Fan:** `Corner::{..., Auto}`, раскладка, подложка-сектор, переворот по углу, `Auto` по якорю и `content_rect`; публикация `Arrangement` как расширения (по итогам трёх видов). Критерии F1–F5.
- **Этап 4 — Wheel:** раскладка секторов, жест (`open_at`, `Sense::drag` на площадь на время жеста, гистерезис чипов), клавиатура колеса, невидимый фокусный виджет; может быть отложен. Критерии W1–W8.
