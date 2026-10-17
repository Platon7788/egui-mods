# NxT-REDB Studio → egui-custom-mods: заявки и ответы

Пункты с ☐ открыты, ☑ — закрыты на нашей стороне.

## code-editor, egui-mods-core, egui-vtable (заявка 2026-10-12; всё — коммит d50819f)

- ☑ 1. **[БЛОКЕР] code-editor: клик по редактору в фокусе вешает кадр.** *(закрыт 2026-10-12)*
  `Response::clicked()` внутри `ui.input(|i| ..)` в `CodeEditor::show` повторно захватывал блокировку
  контекста (debug — паника `Deadlock?` через 10 с, release — зависание).

  **Сделано:** `let clicked = output.response.clicked();` вычисляется до `ui.input`, внутри — только
  флаги (`interact_pointer_pos`, `dragged` блокировку не берут). Регрессия
  `click_into_focused_editor_completes_frame_and_keeps_focus` (`code-editor/tests/editor.rs`): без
  исправления падает за 10 с с `Deadlock?`, с ним — проходит. Аудит того же паттерна по всем модам
  (≈190 замыканий `input`/`input_mut`/`memory`/`data`/`graphics`/`fonts`/`options`/`viewport` в
  egui-custom-mods и useful-lib): других мест с повторным захватом нет.

- ☑ 2. **code-editor: нет placeholder / hint text.** *(закрыт 2026-10-12)*

  **Сделано:** `EditorConfig::hint_text: Option<String>` — рисуется в пустом документе шрифтом
  редактора, цветом `weak_text_color` (как `TextEdit::hint_text`). По умолчанию `None`. Тест
  `hint_text_is_painted_only_for_empty_document`.

  ```rust
  editor.config.hint_text = Some("Payload hex без opcode · пустой payload допустим".into());
  ```

- ☑ 3. **code-editor: нет предела длины документа.** *(закрыт 2026-10-12)*

  **Сделано:** `EditorConfig::max_len: Option<usize>` — байты UTF-8. Правка, после которой документ
  длиннее предела **и** длиннее прежнего, отклоняется целиком, без усечения:
  - ввод, Paste, IME commit, Enter/Tab (с автоотступом, HEX-пробелами и регистром — предел считается
    после форматирования). Отклоняется весь кадр ввода: текст кадра не рисуется ни над-лимитным, ни
    частично изменённым (вставка поверх выделения не съедает выделенное), в историю undo он не
    попадает, курсор и выделение — как до кадра, `changed` и `response.changed()` — `false`.
    Отклонённый IME commit убирает и preedit (композиция у ОС уже закончена): документ — как до
    композиции, это изменение (`changed`), курсор — на месте её начала;
  - `edit(..)` → `Err(EditError::TooLong)` (**новый вариант**: исчерпывающему `match` по `EditError`
    нужна ветка);
  - замена текущего / всех совпадений (панель поиска или `replace_current` / `replace_all`) — ничего
    не меняют (`false` / `0`).

  Отказ виден в `EditorOutput::edit_refused: bool` (новое поле) — в кадре отказа, для замен поиска —
  в ближайшем `show`. Не ограничиваются: undo/redo (восстанавливают прежние состояния), `set_text`
  (загрузка хоста) и укорачивающие правки документа, который уже длиннее предела. Обход
  «`set_text(previous)` + восстановить курсор» можно убрать.

  ```rust
  editor.config.max_len = Some(64 * 1024);
  let out = editor.show(ui, "payload");
  if out.edit_refused { /* статус «не больше 64 KiB» */ }
  ```

  Тесты: `max_len_refuses_whole_edit_without_painting_or_undo_entry`,
  `max_len_counts_utf8_bytes_and_allows_shrinking_oversized_document`,
  `max_len_refuses_programmatic_edits_and_replace_all`, `max_len_refusal_keeps_redo_history`,
  `max_len_refused_ime_commit_drops_the_preedit`.

- ☑ 4. **code-editor: гаттер появляется вместе с маркером и сдвигает текст.** *(закрыт 2026-10-12)*

  **Сделано:** `EditorConfig::reserve_marker_gutter: bool` — гаттер под маркеры (24 px) есть всегда,
  в том числе при `line_numbers: false` и без маркеров; первый маркер текст не сдвигает. По умолчанию
  выключено (прежнее поведение). Тест `reserved_marker_gutter_keeps_text_in_place_when_marker_appears`.

- ☑ 5. **filter_bar: нет предела длины строки.** *(закрыт 2026-10-12)*

  **Сделано:** `FilterBarOptions::char_limit: Option<usize>` — символы (Unicode scalar), как
  `TextEdit::char_limit`: ввод и вставка обрезаются по границе символа. По умолчанию `None`. Тест
  `char_limit_cuts_typing_and_paste_at_a_char_boundary`. Заодно (заявка E-NxT): текст и подсказка
  поля центрированы по вертикали при любой `interact_size.y`.

  ```rust
  filter_bar(ui, &mut text, FilterBarOptions { char_limit: Some(64), ..FilterBarOptions::new(hint, shown, total) });
  ```

- ☑ 6. **filter_bar + vtable: счётчик «N из M» отстаёт на кадр.** *(закрыт 2026-10-12)*

  **Сделано:** в `egui-vtable` — когда число видимых строк меняется (фильтр, строки, маска),
  `virtual_table` сам просит ещё один кадр. Счёт, нарисованный до таблицы из
  `state.visible_len()`, догоняет в следующем кадре без кода хоста и без ввода; в покое кадров нет
  (egui на запрос даёт два кадра, дальше тишина). Кэш «число совпадений» в `TableState` без строк
  посчитать нельзя: при `set_filter` строк нет, а `filtered_len_with` и есть этот пересчёт по
  требованию. Лишний `request_repaint` после таблицы у Studio можно убрать:

  ```rust
  let resp = filter_bar(ui, &mut text, FilterBarOptions::new(hint, state.visible_len(), rows.len()));
  if resp.changed() { state.set_filter(&text); }
  virtual_table(ui, id, &rows, version, &cols, &cfg, &theme, &mut state);
  ```

  Точный счёт в том же кадре, если строки под рукой — как раньше, `state.filtered_len(..)` /
  `filtered_len_with(..)` до `filter_bar`. Тест
  `changed_visible_len_requests_one_repaint_for_count_shown_before_table` (`egui-vtable/tests/basic.rs`).

## egui 0.37: системные шрифты (2026-10-17)

`egui_host::fonts::SystemFontFallbacks` удалён вместе с переходом на egui 0.37:
его заменил официальный `FontProvider` egui (`egui_system_font_provider`,
fontique, fallback ОС). Он находит шрифт для любого письма по требованию (не
только CJK), переживает `Context::set_fonts` и не копирует файлы в память.
Миграция `apps/gui`:

```rust
// было: let report = egui_host::fonts::SystemFontFallbacks::load().install(ctx);
egui_host::fonts::install(ctx);
```

Отчёта покрытия (`FontFallbackReport`) больше нет: шрифт подбирается при
первом недостающем символе. Тест `controls_tests.rs` проверяет покрытие через
`ui.fonts_mut(|f| f.has_glyph(&font, '日'))` после одного прохода
(`egui-host/src/fonts_tests.rs`). Остальные шаги перехода — `egui-host/MIGRATION.md`,
раздел «egui 0.37».
