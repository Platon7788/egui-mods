## 0. Подготовка
- [x] 0.1 Аудит всех ☐ против кода; сделанное отмечено ☑ (`4e6dac0`)

## 1. egui-tabs (UI-1 №2–4) — конфликт клавиш «из коробки»
- [ ] 1.1 Ctrl+цифра / Ctrl+W/T только при точных модификаторах + `digit_shortcuts`
- [ ] 1.2 Согласовать умолчания слотов закладок egui-listing / egui-hex с Ctrl+1…9
- [ ] 1.3 `show_with_context_menu` с владельцем клавиш
- [ ] 1.4 `others_closable` / `to_right_closable` (запросы без удаления)

## 2. Темы (UI-1 №1, UI-6 №1–3)
- [ ] 2.1 Тема вкладок для `compact()`: шов, `dot_dirty` читаемый на заливке + тест контраста
- [ ] 2.2 `ActiveTheme::with_overrides`
- [ ] 2.3 Палитра: `categorical[8]`, `special`, `level_tint(level)` + проверка контраста во всех паках

## 3. egui-window (UI-7 №1–3)
- [ ] 3.1 `WindowResponse::layout_changed`
- [ ] 3.2 `WindowPanel::drawn_rect(ctx, id_salt)` / `layer_id`
- [ ] 3.3 `fit_restored(true)`

## 4. egui-vtable / egui-vtree / egui-mods-core (UI-4, UI-6 №5, STR-UI №2, H5)
- [ ] 4.1 `BoundedTsv::finish_partial`, `CopyOverflow`, событие `copy_truncated`
- [ ] 4.2 Набор колонок копии (STR-UI 2 = UI-4 2)
- [ ] 4.3 `take_copy_request_with` → модификаторы
- [ ] 4.4 `filter_bar` со счётом «N из M»
- [ ] 4.5 `TreeState::matched_len`
- [ ] 4.6 `export_order` / `filtered_preorder` / позиция узла
- [ ] 4.7 H5: `paint_drag_label` публичный; сброс над шапкой (`NoDrop`/`drop_hovering`)

## 5. egui-hex / egui-graph (UI-3 №1–4, H7 №4–6)
- [ ] 5.1 hex: публичное копирование форматом
- [ ] 5.2 hex: английские подписи (`HexLabels`)
- [ ] 5.3 hex: `pub use SmolStr`, `HexEvents::clicked`
- [ ] 5.4 hex: `collapse_holes`
- [ ] 5.5 graph: `copy_text`, `layout_budget_fallback()`

## 6. egui-listing (UI-3 №5, UI-5 №1, UI-2 №3, H7 №1–3, MG №1–2, STR-UI №1)
- [ ] 6.1 Shift+F3 `find_prev`
- [ ] 6.2 Пункты хоста в контекстном меню
- [ ] 6.3 `Token::font_family`
- [ ] 6.4 `reveal_line`, `copy_formats`, `LineKind::Text`
- [ ] 6.5 Выделение по адресам: чтение и запись
- [ ] 6.6 xrefs извне: секция «из строки» по токенам

## 7. Тосты с действиями (UI-5 №2 = UI-6 №6)
- [ ] 7.1 Компонент тостов (решить: новый крейт или egui-mods-core)

## 8. egui-modal (UIFIX-1)
- [ ] 8.1 Умолчание/док `close_on_backdrop`; `close_button_rect`

## 9. egui-prof (PROF-1 №1–5)
- [ ] 9.1 Слот приложения в карточке источника
- [ ] 9.2 Запрос учёта памяти (`memory_accounting`)
- [ ] 9.3 Итог IO в карточке источника
- [ ] 9.4 `with_source_label`
- [ ] 9.5 Команда IDE в панели

## 10. prof-core / prof-alloc / prof-stack (RV-F4, useful-lib)
- [ ] 10.1 Воспроизвести потерю зон при учёте памяти (`flush`+`read`)
- [ ] 10.2 Ускорить приём событий памяти; политика бэклога не роняет зоны; предупреждение в панели
- [ ] 10.3 Растущая арена `prof-stack`; `stacks_dropped` в предупреждении
- [ ] 10.4 Гонка коллектора при первой записи (расследование)
- [ ] 10.5 README prof-alloc: сквозная цена

## 11. Финал
- [ ] 11.1 Все пункты VECTRE-FEEDBACK.md ☑ с ответами; три репо синхронны с origin
