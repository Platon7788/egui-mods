# Tasks: code-editor-readonly-viewer

Исполнять строго по порядку (кроме отмеченных «независим»). Каждый этап — одна сессия
исполнителя. Перед этапом прочитать `AGENTS.md`, `design.md` (раздел этапа) и
`request-vectre.md`. Общие правила для всех этапов:
- код/комментарии по-русски, README по-английски; CHANGELOG «Не выпущено» по-русски;
- всё новое opt-in; числа из публичных полей — через `egui_mods_core::sanitize`;
- тесты новых возможностей — в `code-editor/tests/viewer.rs` (один новый файл на всю волну);
  лексер — `src/lang/c/tests.rs`; замеры — `tests/performance.rs`;
- во время этапа — только gate-образные команды для своих тестов:
  `CARGO_INCREMENTAL=0 cargo test -p code-editor --all-features --test viewer` (и
  `--lib` для модульных); clippy/fmt своего крейта — разрешены; **полный `bash scripts/check.sh`
  — только в этапе 13**; визуальная проверка — в этапе 11;
- не коммитить без указания пользователя; `docs/*-FEEDBACK.md` не трогать через `git add -A`.

## Этап 0. Overlay: ctx-скин и подсказка по фокусу — Sonnet
- [x] 0.1 `egui-mods-core/src/overlay.rs`: `OverlaySkin::install/uninstall/installed/current`
  (design §«Этап 0», ключ — постоянный `Id` роли, `insert_temp`). Документировать: не звать в
  замыканиях `ctx.input/memory`; виджеты ctx-скин неявно не читают.
- [x] 0.2 `egui-hint/src/show.rs`: `HintOptions::on_focus(bool)` (клавиатурный фокус, задержка
  стиля, гашение вводом/нажатием/попапом, якорь `ParentRect` `BOTTOM_START`, тот же id
  тултипа, что у наведения).
- [x] 0.3 Тесты: `egui-mods-core` (модуль тестов overlay), `egui-hint/tests/*` (существующий
  файл): сценарии из design.
- [x] 0.4 README/CHANGELOG `egui-mods-core`, `egui-hint`; строка в AGENTS.md (раздел `core::overlay`).
Готово: тесты зелёные, ноль перерисовок после показа подсказки по фокусу, умолчания не меняют
поведение (существующие тесты egui-hint/egui-popup зелёные).
Файлы: `egui-mods-core/src/overlay.rs`, `egui-hint/src/show.rs`, `egui-hint/tests/*.rs`,
README/CHANGELOG обоих, `AGENTS.md`.

## Этап 1. Язык C и классы токенов — Sonnet (независим от этапа 0)
- [x] 1.1 `TokenKind`: `Function, Import, Global, Local, Param, Preprocessor, Label, Dim`;
  `SyntaxColors` — 8 полей, `color()`; пресеты — значения из `egui_listing::ListingTheme`
  для соответствующих классов (визуальный паритет), `dim` ≥ 3:1 к фону.
- [x] 1.2 `src/lang/c/{mod.rs,tests.rs}`, новые `State`-варианты (`CLineComment`,
  `CDirective { block_comment }`, переиспользовать `BlockComment(1)`, `Quoted`); `Language::C`,
  `#[non_exhaustive]` на `Language`; `from_extension("c"|"h")`.
- [x] 1.3 C в `lexer_hostile_linear.rs`/`lexer_invariants.rs`/`lang/tests.rs` (CRLF-оракул).
- [x] 1.4 CHANGELOG (ломающее: `Language`, `SyntaxColors`), README (список языков, классы).
Готово: тесты лексера зелёные, инварианты всех языков зелёные, `cargo build -p egui-theme-kit
--features code-editor` собирается.
Файлы: `code-editor/src/{token.rs,theme.rs,lang/mod.rs,lang/state.rs,lang/c/*}`,
`code-editor/tests/{lexer_invariants.rs,lexer_hostile_linear.rs}`, README/CHANGELOG.

## Этап 2. Фундамент: геометрия, прокрутка, загрузка с сохранением вида — **Opus**
(hit-test геометрия — критичная логика)
- [x] 2.0 До правок снять эталон «нулевого влияния»: тест в `viewer.rs`, фиксирующий
  `highlight_builds` и число фигур кадра на документе 2000 строк без слоёв.
- [x] 2.1 `EditorGeometry` (design §6) из галлей строк `HighlightCache` + `RowMap`;
  `CodeEditor::geometry()`; построение в том же проходе, что `visible_rows`. (Сделано по рядам
  склейки + `RowMap` — design «Решения реализации», Р2.1.)
- [x] 2.2 `LineAlign`, `scroll_to_line`, `reveal_line`, `set_cursor`, `select_range`,
  `visible_line_range`, `EditorOutput::visible_lines` (design §7).
- [x] 2.3 `LoadOptions`, `load_text`, `replace_text_keep_view`; разделить `reset` на сброс
  состояния TextEdit и сброс прокрутки; `Saved::SameAsText` для read-only (design §11, §10).
- [x] 2.4 `EditorOutput` → `#[non_exhaustive]`; `EditorOutput::view` (пока всегда `TextEdit`).
- [x] 2.5 Тесты: оракул `pos_from_cursor` (UTF-8, CRLF, таб, перенос), NaN/gutter/за концом,
  прокрутка без смены выделения/фокуса, `IfNeeded`, keep_view (каретка, прокрутка, поиск,
  частичная перелексировка через счётчик лексера), эталон 2.0 не изменился.
Готово: все тесты `viewer.rs` и `editor.rs` зелёные; API этапа задокументирован в rustdoc.
Файлы: `code-editor/src/{lib.rs,widget.rs,highlight.rs}`, новый `src/geometry.rs`,
`tests/viewer.rs`.

## Этап 3. Прототип `ViewMode::Virtual` и замер (go/no-go) — **Opus**
- [x] 3.1 `ViewMode`, `src/viewer/` : индекс ширины, фронт состояний лексера, окно галлей с
  ключом вида и вытеснением, `ScrollArea::show_viewport`, рисование текста/номеров/маркеров,
  hit-test клика → каретка, геометрия `EditorGeometry` из окна; общий `prepare_line`.
- [x] 3.2 `tests/performance.rs`: замер `virtual_readonly_megabytes` (`--ignored`, release):
  1 МиБ и 4 МиБ — холодный `set_text`+`show`, прокрутка по странице (медиана/макс, 30 шагов),
  простой, прыжок в конец; та же база для TextEdit read-only, чередуя пути; счётный
  `GlobalAlloc` (узкий `#[allow(unsafe_code)]`, `// SAFETY:`) — удерживаемая память.
- [x] 3.3 Записать цифры в `code-editor/docs/IMPLEMENTATION.md` (раздел «Virtual: замер»).
Итог (2026-11-11): все пороги пройдены с запасом ≥ 2.5×, фальсификатор не сработал (TextEdit
4 МиБ — 1.2–2.1 с, 342 МиБ) → **идём**, решение и условие переворота — design.md Р3.0;
одна строка 1 МиБ — известный провал обоих путей (Р3.0). Устройство — Р3.1–Р3.7.
Порог (design §10): холодный 1 МиБ ≤ 30 мс, 4 МиБ ≤ 100 мс; прокрутка медиана ≤ 4 мс, макс
≤ 12 мс; простой ≤ 1 мс; прыжок в конец 4 МиБ ≤ 150 мс; память сверх текста ≤ 1.5×текст + 8 МиБ.
**Стоп-правило:** порог не пройден, или база TextEdit read-only 4 МиБ ≤ 300 мс и ≤ 100 МБ
(фальсификатор) → остановиться, вернуть архитектору цифры; этап 4 не начинать.
Файлы: `code-editor/src/{lib.rs,widget.rs,highlight.rs}`, `src/viewer/*`,
`tests/performance.rs`, `docs/IMPLEMENTATION.md`.

## Этап 4. `Virtual`: выделение, клавиатура, копирование, поиск, AccessKit — **Opus**
- [x] 4.1 Мышь: клик/Shift-клик/drag с автопрокруткой/двойной (слово)/тройной (строка); фокус
  и `set_focus_lock_filter`; мигание каретки как у TextEdit (только в фокусе). (Каретка
  статична — Р4.2; автопрокрутка — Р4.4.)
- [x] 4.2 Клавиатура (←/→, Ctrl-слово, ↑/↓ с x, Home/End, Ctrl+Home/End, PageUp/Down, Shift,
  Ctrl+A), `Event::Copy`/Ctrl+C; `Cut/Paste/Text/IME` игнор.
- [x] 4.3 Поиск: панель, `find_next`, подложки совпадений, навигация прокруткой; `hint_text`.
- [x] 4.4 AccessKit: узел документа + `Label` видимых строк (≤ 1024 символов).
- [x] 4.5 Тесты паритета против TextEdit-пути (оракул) + враждебные входы + ноль перерисовок в
  простое без фокуса + `EditorOutput::view` при `read_only = false` = `TextEdit`.
Готово: паритет-тесты зелёные; повторить замер этапа 3 — пороги держатся.
Итог (2026-11-11): паритет мыши/клавиатуры/копирования/поиска с TextEdit-путём — тесты
`virtual_*` в `tests/viewer.rs` зелёные, эталон 2.0 не изменился; повторный замер — пороги
держатся (4 МиБ: холодный 12.7 мс, Ctrl+A+копия 1.0 мс, поиск 9 кадров по ≤ 3.9 мс,
память 5.9 МиБ), IMPLEMENTATION.md «Повторный замер этапа 4»; решения — design.md Р4.1–Р4.6.
Файлы: `code-editor/src/viewer/*`, `src/widget.rs`, `tests/viewer.rs`.

## Этап 5. Семантические диапазоны, события, подсказки, меню — Sonnet (+ ревью Opus в этапе 12)
Зависит от 2 (геометрия), 3–4 (оба пути).
- [x] 5.1 Зависимости `egui-hint`, `egui-popup`; `EditorTheme::overlay` (пресеты
  `OverlaySkin::dark/light`); подсказки маркеров → `HintAt` в скине.
- [x] 5.2 `SymbolId`, `SemanticSpan`, `set_spans` (валидация, счётчик), `spans`, `span_at`,
  `symbol_at_cursor`; перекраска `kind` в `prepare_line` (TextEdit — только изменившиеся
  строки по хэшу; Virtual — сброс окна); очистка при правке (`spans_cleared`).
- [x] 5.3 `EditorHooks`, `show_with`; события `hovered_*`, `symbol_clicked`,
  `symbol_activated` (двойной клик — оба пути, Enter в read-only), `context`; рука и
  `UnderlineMode`, `theme.symbol_link`; `config.activate_on_double_click`, `hint_delay`.
- [x] 5.4 Подсказка: `HoverDelay<SymbolId>` + `HintCache` + `HintAt::pointer(root.with("symbol-hint"))`.
- [x] 5.5 Тесты из design §3.
Готово: тесты зелёные; без диапазонов эталон 2.0 не изменился.
Итог (2026-11-11): слой диапазонов, события, подсказка, меню и перекраска в обоих путях; `symbol_hint` вместо `hint_for` и остальные решения — design.md Р5.1–Р5.7; тесты — `tests/viewer.rs` (13 новых) и `highlight::tests`.
Файлы: `code-editor/Cargo.toml`, `src/{lib.rs,widget.rs,theme.rs,highlight.rs}`, новый
`src/spans.rs`, `src/viewer/*`, `tests/viewer.rs`.

## Этап 6. Подсветка вхождений — Sonnet
Зависит от 5.
- [x] 6.1 `config.highlight_occurrences`, `theme.occurrence`; ключ (символ → слово
  идентификаторного класса), только видимые строки, кэш по (ключ, ревизия, окно); оба пути.
- [x] 6.2 Тесты design §4.
Итог (2026-11-11): оба пути; решения — design.md Р6.1–Р6.3; тесты — `tests/viewer.rs` (4 новых).
Файлы: `src/{widget.rs,theme.rs}`, `src/viewer/*`, новый `src/occurrences.rs`, `tests/viewer.rs`.

## Этап 7. Украшения, маркеры, inline, метки gutter, хук рисования — Sonnet
Зависит от 2 (и 5 — для `EditorHooks::paint_overlay`).
- [x] 7.1 `LineHighlight`, `RangeHighlight`, порядок слоёв (design §5); `MarkerKind::Custom`.
- [x] 7.2 `InlineText`, `GutterLabel`, `gutter_label_min_chars`, `theme.inline_text`,
  `theme.gutter_label`; санация; расширение ширины содержимого (design §9).
- [x] 7.3 `paint_overlay` с `EditorGeometry`; оба пути.
- [x] 7.4 Тесты design §5, §9.
Итог (2026-11-11): слои, маркер `Custom`, inline, колонка меток и хук в обоих путях; решения — design.md Р7.1–Р7.6; тесты — `tests/viewer.rs` (10 новых, вкл. 10⁶ строк слоёв) и `layers::tests`.
Файлы: `src/{lib.rs,widget.rs,theme.rs}`, новый `src/layers.rs`, `src/viewer/*`, `tests/viewer.rs`.

## Этап 8. Клавиши хоста — Sonnet
Зависит от 5 (символ в `HostKey`).
- [x] 8.1 `config.host_keys`, `HostKey`, `EditorOutput::host_keys`; порядок (поиск-Esc →
  хост → встроенные), удаление следующего `Event::Text`, `EventFilter.escape` у TextEdit и
  просмотрщика; гарантия «незарезервированные буквы в read-only видны в `ctx.input`» в rustdoc.
- [x] 8.2 Тесты design §8 (оба пути).
Итог (2026-11-11): `HostKey`/`host_keys` в обоих путях, порядок «Esc поиска → хост → Enter/поиск»; Esc/Tab — фильтр фокуса; решения — design.md Р8.1–Р8.4; тесты — `tests/viewer.rs` (4 новых) и `host_keys::tests`.
Файлы: `src/{lib.rs,widget.rs}`, новый `src/host_keys.rs`, `src/viewer/*`, `tests/viewer.rs`.

## Этап 9. Мелочи: выделение по gutter, меню, подписи — Sonnet
Зависит от 5 (меню), 7 (колонка меток).
- [x] 9.1 `gutter_line_select` (клик/Shift/drag; сосуществование с `breakpoint_clicks`).
- [x] 9.2 `context_menu`: «Копировать», «Копировать строку», «Выделить всё» + хуки; оба пути.
- [x] 9.3 `EditorLabels`: `copy`, `copy_line`, `select_all` (EN/RU).
- [x] 9.4 Тесты.
Итог (2026-11-11): выделение по gutter, встроенные пункты меню, меню с клавиатуры, подписи EN/RU; решения — design.md Р9.1–Р9.5; тесты — `tests/viewer.rs` (4 новых).
Файлы: `src/{lib.rs,widget.rs,labels.rs}`, `src/viewer/*`, `tests/viewer.rs`.

## Этап 10. Мост темы kit — Sonnet
Зависит от 1, 5, 6, 7.
- [x] 10.1 `Theme/egui-theme-kit/src/widgets.rs::code_editor_theme`: `overlay`, `occurrence`,
  `symbol_link`, `inline_text`, `gutter_label`, `syntax.dim`; фича `code-editor` включает
  `overlay` (`Cargo.toml`).
- [x] 10.2 Тест по всем пакам: контраст (`plain` на фоне+`occurrence` ≥ 4.5:1, `dim` ≥ 3:1),
  `WidgetThemes::code_editor == code_editor_theme`.
- [x] 10.3 README/CHANGELOG kit.
Файлы: `Theme/egui-theme-kit/{Cargo.toml,src/widgets.rs,README.md,CHANGELOG.md}`.

## Этап 11. Демо `c-readonly`, документация, снимок — Sonnet
Зависит от всех предыдущих.
- [x] 11.1 `examples/demo.rs`: сцена `CODE_EDITOR_SCENE=c-readonly` (design §12), строка статуса
  событий (клик, активация, host_keys).
- [x] 11.2 Снимок `CODE_EDITOR_SHOT` → `code-editor/docs/assets/c-readonly.png`; визуальная
  самопроверка реальным рендером (скриншот + увеличенный фрагмент + Read): подчёркивание,
  вхождения, «▶», метки, inline, выделение в `Virtual`.
- [x] 11.3 README `code-editor` (Features/API/Boundaries: `Virtual`, слои, ограничения
  диктора/переноса/f32), CHANGELOG (все ломающие изменения из design), `docs/IMPLEMENTATION.md`
  (решения reframing кратко), AGENTS.md (строка `code-editor`: «Whole-document layout…» →
  уточнить про `ViewMode::Virtual`).
Файлы: `code-editor/{examples/demo.rs,README.md,CHANGELOG.md,docs/IMPLEMENTATION.md,docs/assets/c-readonly.png}`, `AGENTS.md`.

## Этап 12. Ревью — **Opus**
- [x] 12.1 Ревью диффа волны против design.md: hit-test и геометрия на границах, паритет
  `Virtual`, двойной клик TextEdit-пути, `host_keys` (удаление `Text`, Esc), очистка слоёв,
  `load_text`, ноль перерисовок, opt-in/нулевое влияние, `Id` ролей, санация.
- [x] 12.2 Исправить найденное или записать в design.md («Решения ревью») с вердиктом.
Итог (2026-11-11): 15 дефектов исправлено, каждый с тестом; п. 4(а) — конечная анимация полос
прокрутки egui, не дефект; эталон нулевого влияния дополнен взаимодействиями, снятыми на коде до
волны; решения и вердикты — design.md РР.1–РР.10.

## Этап 13. Финальный гейт — Sonnet (исполняет), результат — пользователю
- [x] 13.1 `bash scripts/check.sh` (полный; бюджет диска — см. AGENTS.md).
- [x] 13.2 Повторный замер этапа 3 в release; цифры — в README/IMPLEMENTATION.
- [x] 13.3 Сообщить пользователю итог и что VectRE может начинать (п. 1, 3, 5, 8, 10 готовы
  после этапов 1–5, 7, 8). `docs/VECTRE-FEEDBACK.md` не трогать без указания пользователя.

## Зависимости (кратко)
0 ∥ 1 → 2 → 3 (go/no-go) → 4 → 5 → {6, 7} → 8 → 9 → 10 → 11 → 12 → 13.
Только в конце проверяются: полный гейт (13), реальный рендер и снимок (11), повторный замер
(13.2). Для VectRE минимальный набор (п. 1, 3, 5, 8, 10) готов после этапа 8.
