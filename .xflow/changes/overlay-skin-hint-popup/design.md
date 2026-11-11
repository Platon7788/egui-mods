# Design

## Ограничения
- Виджетные крейты не знают про темы: `*Theme` заполняет потребитель через мосты kit. Скин в `egui-theme` — нельзя.
- `egui-mods-core` зависит только от `egui` (+ `smol_str`); цикла нет.
- Скин применяется к дочернему `Ui` (`OverlaySkin::apply(&mut Style)`), не к глобальному `Context`.
- Состояния кнопок: смена цвета внутри формы, без акцентной заливки, фокус — 1 px `StrokeKind::Inside`, expansion 0.
- Event-driven: ноль перерисовок в простое; задержку подсказки ведёт `egui::Tooltip`.
- Новое — opt-in, по умолчанию выключено; числа из публичных полей — через `egui_mods_core::sanitize`.
- Контраст: `fg` на `bg` ≥ 4.5:1, `warn`/`danger`/`close` ≥ 3:1 на каждом паке, в обоих режимах.
- Коммиты в master только fast-forward на зелёных гейтах; работа ведётся в sibling-worktree `../egui-custom-mods-overlay` (ветка `overlay-skin`).

## Отвергнуто
- Скин в `egui-theme` (ломает зависимость), отдельный `egui-overlay-skin` (лишний крейт), один крейт `egui-overlay` (общий у hint и popup только скин), «только глобальные Visuals» (ломает локальность).

## Не проверено на старте
- Умеет ли `egui::Popup` ограничиваться регионом (иначе `Card` остаётся на `Area`).
- Что `Tooltip::for_widget` сохраняет задержку и интерактивность под скином.
- Нужен ли скин `egui-menu`/`egui-modal`.

## Решения аудита (2026-11-11)
- Превью вкладок `egui-tabs` на `egui-hint` **не переводится**: это живая масштабированная копия тела вкладки на своём слое `Order::Tooltip` со своими режимами перерисовки, а не подсказка (решение по ревью; записано в README `egui-hint`).
- `egui_popup::Popup::show` отмечается открытой на собственном пустом слое-«родителе»: `egui::Tooltip::should_show_tooltip` прячет подсказки слоя, у которого в прошлом проходе была открытая `egui::Popup`, и постоянная панель на фоновом слое гасила подсказки всего приложения. Поведение меню (гасить подсказки слоя) — явно `show_in(ui)`.
- `HintOptions::suppress_while_pressed` не прячет интерактивную подсказку при нажатии внутри неё (иначе кнопку в ней не нажать).
- `egui-listing` показывает подсказки через `egui_hint::HintAt::show_with` (цикла нет: hint зависит только от egui и core); строки рисует сам листинг (моноширинный только заголовок — у `Hint::monospace` другой смысл).
- Подсказка узла `egui-graph` переведена на `egui-hint` в ревью API (см. ниже, п. 12). `CLOSE_RED` в `egui-modal`/`egui-toast` — хром окна/тоста, не оверлей скина (не переводится).

## Решения ревью API (2026-11-11)

Каждый пункт сверен с исходниками egui 0.37.0 (`containers/popup.rs`, `menu.rs`, `tooltip.rs`, `modal.rs`, `memory/mod.rs`, `context.rs`). Неверных пунктов нет; уточнения — в вердиктах.

1–2. **Якорь `Popup`.** Подтверждено: `PopupAnchor::Pointer` пересчитывается каждый кадр (`pointer_hover_pos`), без курсора — `None`; `PointerFixed` читает `Popup::position_of_id` → `memory.popup_position`, которую пишет только `open_memory(Bool(true))`, а слой при этом отмечается `open_popups`. Кандидаты: (а) обязательный якорь в `new`; (б) по умолчанию «точка открытия» своя (`ctx.data` по `id`, `(Pos2, pass)`, сброс при закрытии и при пропуске кадра); (в) оставить `Pointer` с документацией. Эталон — `egui::Popup::context_menu` (`at_pointer_fixed`): меню стоит там, где открылось. Вердикт: (б) — `Popup::new(id, &skin).show(..)` после клика работает без лишнего аргумента; явный `PointerFixed` переводится в ту же точку (п. 2 закрыт без запрета реэкспорта); без указателя — центр экрана, а не «нет панели». `Pointer` — только для неинтерактивного содержимого (документировано).

3. **`ui.menu_button` в `Popup`.** Подтверждено, и механизм точнее: внутри `Popup` `is_in_menu` истинно (вид `UiKind::Popup`), поэтому `menu_button` — `SubMenuButton`, а `SubMenu` берёт `MenuConfig::from_stack` корня меню — панели: `IgnoreClicks` + стиль `apply`. Кандидаты: (а) положить в `UiStackInfo` панели `MenuConfig { CloseOnClick, apply_menu }` — подменю egui в стиле меню скина, выбор пункта закрывает цепочку вместе с панелью (`CloseReason::Ui`); (б) сделать `menu_button` выпадающим (`MenuButton`) — нужен `MenuConfig::bar = true`, поле приватное, ставится только через `MenuBar::ui` (горизонтальная раскладка, `set_min_size(available_width)` ломает панель «по содержимому»); (в) оставить. Эталон — цепочка меню egui: любой `Popup` — корень меню. Вердикт: (а); выпадающий список, оставляющий панель открытой, — `menu_below` или `ComboBox` (README).

4. **Esc.** Подтверждено: `Popup::show` закрывает по `key_pressed(Escape)` без учёта фокуса и слоёв. Кандидаты: (а) по фокусу (Esc только при фокусе внутри панели) — мышиный пользователь без фокуса не закроет панель, а списки egui фокус не используют; (б) правило слоёв + поглощение; (в) как в egui. Эталон — `egui::Modal`: `is_top_modal && !any_popup_open && consume_key(Escape)`. Вердикт: (б). Панель берёт Esc, только если нет открытого попапа на памяти egui (`Popup::is_any_open` сейчас **или** в конце прошлого показа панели — список, нарисованный раньше панели, уже закрылся этим же Esc), она не под модальным слоем (`Memory::is_above_modal_layer`) и над ней нет другой панели `egui-popup` прошлого прохода (`Memory::layer_ids` — порядок слоёв); взятый Esc поглощается (`consume_key`), поэтому порядок отрисовки не важен. `response.should_close()` egui взводит на любой Esc — верны только `closed`/`reason` (документировано). Тот же признак «открыт чужой список» гасит клик снаружи (выбор пункта `ComboBox`). Ограничение: собственные `Area`-панели других крейтов (не на памяти egui) правилом не видны.

5. **`Card::show_in`.** Подтверждено (`Order::Foreground`). `Context::set_sublayer` в 0.37 есть (требует одинаковый `Order`, один уровень вложенности; подслои берутся заново каждый проход — вызывать каждый кадр). Вердикт: `show_in` — `Area` на `Order` родителя + подслой корня (родитель-подслой → его корень); hex и listing переведены (их регион — геометрия виджета в его слое, раскладка не меняется). `CardStack::push_in` переводит низ карточки в координаты слоя.

6. **Подсказка выключенного виджета и ширина.** `Tooltip::should_show_tooltip` сама обрабатывает выключенный виджет (`rect_contains_pointer`), запрет был только у нас (`self.enabled() &&`). `HintOptions::when(HintWhen)`. Ширина: все ширины оверлеев — наружные (документировано); `max_text_width` уместна — hex/listing/graph вручную считали «460 + рамка»; общий счёт рамки — `OverlayMetrics::content_width`/`outer_width` (дубль в трёх местах убран).

7. **Цепочечный `HintExt`.** Имена: `hint`/`hint_opts`/`hint_text`/`hint_ui`/`hint_ui_opts` (по образцу `on_hover_ui`/`on_hover_text`), низкоуровневые `show_hint`/`show_hint_ui`.

8. **`HoverDelay<K>`.** `Tooltip::seconds_since_last_tooltip` и `style.interaction.tooltip_grace_time` — публичные в 0.37. Своя задержка — `with_delay`/`set_delay` (у listing/graph — их `tooltip_delay`). Hex получил `HexConfig::tooltip_delay = 0.4` (как листинг и граф; прежде без задержки — изменение поведения в CHANGELOG).

9. **Динамические `Id`.** Подтверждено в listing (`("annotation-hint", line, tag)`). Аудит: hex и graph — постоянные роли; docking `("dock-menu", group)` — оставлено: число групп ограничено, а один `Id` на всю область показал бы меню (состояние в памяти egui) в той группе, что рисуется первой; `a11y-row`/`edit` в listing — `Id` виджетов, не слоёв.

10. **Трансформация слоя.** `HintAt::show*` и `Popup::show_in`/`for_response` применяют `layer_transform_to_global`; `Popup::show` — глобальные координаты.

11. **Одна модель `Hint`.** Кандидаты: (а) `egui_hint::Hint` — буфер с `&mut`-методами (как `std::process::Command`), hex/listing/graph реэкспортируют; (б) оставить потребляющие методы и конвертеры; (в) минимум — `From`. Эталон — `Command`: строитель, который же переиспользуемый буфер. Цена для VectRE (по коду `vect-ui`): `ListingSource::hint(.., out: &mut egui_listing::Hint)` с `out.title/push`, `hint.lines[0].text`, `HintKind::Text/Dim` — всё сохранено (поле `lines` открыто, `&mut`-методы те же); ломается только `match` по `HintKind` без `_` (в VectRE таких нет) и `egui_hint::Hint::new().text(..)` как значение (`vect-ui/src/overlay.rs` `Tip::tip` — передача аргументом компилируется). Цена для собственных потребителей egui-hint — `.take()` в `let h = Hint::new()...`. Вердикт: (а); `monospace(bool)` → `font(HintFont)`; `#[non_exhaustive]` на `HintKind`/`HintLine`/`HintFont`.

12. **Подсказка графа.** `GraphTheme::overlay` (мост kit `graph_theme` берёт `overlay_skin`, фича `graph` включает `overlay`), `tooltip_warning` удалено; `HintAt` + `HoverDelay`. Задача 10 закрыта.

13. **Меню.** `SkinPopupExt` (`skin`, `skin_menu` — как `docking` area.rs и VectRE `menu_at`/`menu_below`), `menu_at(ui, id, pos, open, close, &skin, ..)` и `menu_below(&response, close, &skin, ..)` — параметр `close` оставлен по коду VectRE (`CloseOnClickOutside` для меню с полями/подменю). `menu_at` помнит точку последней команды открытия. Docking переведён на `skin_menu`.

14–20. Сделано: `Popup::open(&mut bool)`, `#[must_use]` на `show`/`show_in`; заголовок — `accessible_name`, `Popup::for_response`/`anchor_widget`; `HintCache::get`/`insert`; `#[must_use]` на `HintAt`/`HintOptions`/`Hint::new`, `#[non_exhaustive]` на `HintKind`/`HintLine`/`CloseReason` (не на `OverlaySkin`/`OverlayMetrics`); префикс предупреждения — при `push`; `OverlaySkin: Copy`; README egui-popup без таблицы «hints, menus».

### Отложено
- **Скин в `ctx` (`OverlaySkin::install/current`).** Не делаем: скин — поле темы виджета, явный поток данных, тесты без глобального состояния. Переворот, если (а) ≥ 3 места рисуют оверлей без доступа к теме (выпадающие `egui-menu`, `egui-modal`, чужие `ComboBox`) или (б) глобальный `theme::overlay_skin()` как у VectRE появится во втором приложении — тогда хранилище в `ctx.data` с явным запасным `from_style`.
- **Клавиатурная подсказка по фокусу (п. 22)** — не делаем в этом ревью.
- Пункты 18–19 `VECTRE-FEEDBACK.md` (скин выпадающих `egui-menu`, рамка попапов `egui-theme::style_onto`) — вне объёма.
