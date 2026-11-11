# code-editor-readonly-viewer

## Зачем

VectRE переводит C-панель псевдокода дизассемблера с `egui-listing` на `code-editor`
(`read_only = true`): нужен вид редактора (номера строк, выделение любого куска, поиск) и
интерактивность IDA/Ghidra (кликабельные имена, связь строк с адресами листинга). Дословный
запрос из 12 пунктов — [request-vectre.md](request-vectre.md). VectRE начнёт переход, когда
готовы п. 1, 3, 5, 8, 10.

Сегодня `code-editor` этого не умеет: 9 цветовых классов, нет языка C, нет слоя символов и
событий по ним, украшения (`decorations`) внутренние, нет hit-test API, `goto` всегда двигает
каретку, read-only держит весь документ в раскладке TextEdit (холодная раскладка 1 МБ — 731 мс;
по оценке структуры `Galley` — порядка 175 байт на символ, т. е. сотни МБ на 4 МиБ — замерить),
`set_text` сбрасывает вид.

Дополнительно пользователь просит довести два отложенных в волне overlay решения как opt-in:
хранилище скина в `ctx` (`OverlaySkin::install/current`) и подсказку по клавиатурному фокусу
(`HintOptions::on_focus`) — этап 0.

## Что делаем

0. **Overlay (этап 0):** `OverlaySkin::install/installed/current/uninstall` в
   `egui-mods-core::overlay`; `HintOptions::on_focus(bool)` в `egui-hint`. Оба выключены по
   умолчанию, виджетные крейты ctx-скин неявно не читают.
1. `Language::C` (C11 + stdint + расширения псевдокода IDA: `__int64`, `__fastcall`, `_DWORD`…),
   `.c/.h`; `Language` становится `#[non_exhaustive]`.
2. Новые классы `TokenKind`: `Function`, `Import`, `Global`, `Local`, `Param`, `Preprocessor`,
   `Label`, `Dim` + поля `SyntaxColors`.
3. Слой семантических диапазонов хоста `SemanticSpan { range, symbol, kind, link }` по байтам
   документа; события наведения/клика/активации, подсказки через `egui-hint`, контекстное меню
   через `egui-popup`, трейт хуков `EditorHooks`.
4. Подсветка вхождений (символ или текст идентификатора) в видимых строках.
5. Слой украшений хоста: фон строк и диапазонов, `MarkerKind::Custom { glyph, color }`,
   хук `paint_overlay` с геометрией.
6. Геометрия `EditorGeometry`: `pos_to_offset`, `offset_to_rect`, `range_rects`, `line_rect`.
7. Прокрутка без каретки: `scroll_to_line(line, LineAlign)`, `reveal_line`, `set_cursor`,
   `visible_lines`.
8. Зарезервированные клавиши хоста `EditorConfig::host_keys` → `EditorOutput::host_keys`.
9. Виртуальный текст: `InlineText` в конце строки и колонка `GutterLabel` слева — не в документе.
10. Виртуализированный read-only: `ViewMode::Virtual` — свой путь отрисовки по образцу
    `egui-listing` (строка = галлея, окно, hit-test по `Galley`), без TextEdit, без undo и без
    лишних копий текста.
11. `load_text(text, LoadOptions)` / `replace_text_keep_view(text)`.
12. Выделение строк по gutter, копирование строк, меню «Копировать/Выделить всё», подписи
    `EditorLabels` (RU/EN), мост темы kit, демо `CODE_EDITOR_SCENE=c-readonly` + снимок.

Всё новое — opt-in: при выключенных флагах и пустых слоях редактируемый режим и текущий
read-only ведут себя и рисуют как сейчас (кроме явно перечисленных в design.md ломающих
изменений API).

## Чего не делаем (в этой волне)

- Перенос строк (`word_wrap`) в `ViewMode::Virtual`; режим `Auto` по размеру документа.
- Каретка/выделение для экранного диктора (AccessKit text-runs) в `Virtual` — только строки окна.
- Сдвиг семантических диапазонов при правках в редактируемом режиме (слой очищается).
- `TokenKind::Custom(u16)`, `LayoutJob` в inline-тексте, ctx-хранилище `OverlayMetrics`.
- Однострочный режим (п. 13 `VECTRE-FEEDBACK.md`), folding, LSP, regex-поиск.
- Семантика C (VectRE даёт её сам через слой диапазонов и/или `SyntaxDefinition`).
