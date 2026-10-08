# Глубокий аудит code-editor, 2026-10-08

Область: состояние документа, native TextEdit adapter, HEX-ввод, undo/redo,
IME/раскладка, поиск, кеш/геометрия, все встроенные лексеры, custom syntax,
конфигурация, тема, демо, тесты и ресурсные ограничения. Проверены исходники,
первоначальные fixtures и новые регрессии. Независимое ревью состояний и
лексеров дополнено проверкой интеграции. Это оценка текущего кода и доказательств,
а не гарантия отсутствия ошибок на любом вводе или устройстве.

## Решение по HEX

Опция `hex_auto_space` выключена по умолчанию и действует в `Language::Hex`.
Ввод `ABCD` даёт `AB CD `; вставка `F` между A/B в `AB CD` даёт `AF B CD`,
курсором после F и нового разделителя. Все исходные и введённые nibble остаются
в прежнем порядке. Нечётный остаток не исчезает и не дополняется нулём.

Форматируется только прилегающий ASCII hex run. Уже существующие пробелы,
табы, CRLF и nonhex-разделители не удаляются. Удаление остаётся буквальным:
Backspace по B в `AB CD` даёт `A CD`, а не переупаковывает весь документ.
Следующая HEX-вставка форматирует затронутый run. Paste/IME, загрузка,
программные команды и undo/redo сохраняют точные байты. Mixed Paste/IME pass
отключает преобразование целиком. Это редактор текста байтов, не binary parser;
offset/ASCII колонки требуют отдельной схемы приложения.

Архитектура, отвергнутые варианты и эталон сохранности:
[HEX-INPUT-DECISION.md](HEX-INPUT-DECISION.md).

## Найденные дефекты и исправления

| Область | Проблема до исправления | Решение и проверка |
| --- | --- | --- |
| Undo | Программная правка после undo оставляла прежнюю redo-ветку | `feed_state` перед конечным снимком; UI-регрессия старого/нового redo |
| IME | Локальная composition могла пережить скрытие/reset или обычную mutation | Синхронизация принятых событий, reset native state при смене документа/программной правке; регрессии навигации, игнорируемых newline, commit и скрытия |
| Раскладка | Фоновый/nested viewport мог освободить чужую lease, стереть регистрации или скрыть отказ восстановления | Viewport identity следует retained lease, отдельный seen для каждого pass; fake backend + вложенный shared Rig + failure/drop-retry regression |
| Адаптер ввода | Расширение Unicode uppercase могло нарушить finite char_limit | Бюджет после преобразования, без дополнительных HEX/indent расширений в bounded path; unit test ß → S |
| HEX | Простой автопробел не определял среднюю вставку, odd nibble и cursor | Локальный override `insert_text_at` с явным cursor mapping; известные сценарии и 600 детерминированных вставок |
| Rust/RON/Rhai | Узкие поля теряли глубину block comment/raw delimiter между строками | Точные `usize` carry variants, насыщаемая арифметика для hostile public state; deep regressions |
| Rust attributes | `]` внутри строк/комментариев завершал attribute и загрязнял carry | Независимые bracket/literal/comment состояния; ordinary/multiline fixtures |
| Markdown/TOML | Повторный просмотр одного хвоста давал квадратичную работу | Монотонный lookahead, индексация backtick runs; hostile-input tests и AB/BA microprobe |
| Rhai | Рекурсивные nested templates могли исчерпать стек | Итеративный bounded scanner, перенос state; 100000 незавершённых вложений без рекурсии |
| XML/YAML/Dockerfile | CDATA/tag/scalar state и inline `#` окрашивались неверно | Межстрочные состояния, точный indent/closing name и lexical fixtures |
| Публичный carry-state | Невалидный `quote` в XML/Lua мог разрезать UTF-8 и вызвать panic | Восстановление только поддерживаемых ASCII quotes; все 256 значений × Unicode fixtures и общий Str во всех built-ins |
| Windows CRLF | CR ломал YAML scalar headers/blank lines, Markdown closing fence и INI continuation/keyword | Borrowed lexical view без trailing CR; LF oracle + UI exact-byte/clean-state regression |

Подробный языковой разбор, primary sources, замеры и честные границы:
[LEXER-AUDIT.md](LEXER-AUDIT.md). Lua 5.5 добавлен отдельным stateful lexer;
custom `SyntaxDefinition` получает `LineState::Custom(u64)` и исполняемый пример.

## Оценка и границы

Оценка — инженерное суждение для обычного встроенного редактора исходников,
а не среднее арифметическое тестов или сертификация. Общая оценка **8/10**.

| Направление | Оценка | Почему не 10 |
| --- | ---: | --- |
| Сохранность текста/правки | 9/10 | Проверенные UTF-8 ranges, exact snapshots и read-only; колонка считает scalar, не grapheme, Enter в CRLF может добавить LF |
| История и интеграция ввода | 8/10 | Native machinery и регрессии; private IME purpose требует адаптера под конкретную версию egui и реального foreground IME-тестирования |
| Подсветка | 8/10 | Stateful lexer, защита диапазонов и hostile-input tests; это не compiler parser, SQL dialect/semantic symbol resolution отсутствуют |
| Производительность | 8/10 | Idle layout reuse, инкрементальные строки, устранены подтверждённые O(n²)/recursive пути; общий layout/undo всё ещё зависит от полного документа |
| API/сопровождение | 8/10 | Явные opt-in, статусы ошибок, configurable theme, custom syntax; нет LSP/folding/multicursor, native adapter требует upgrade review |

Оставшиеся существенные ограничения:

- `TextEdit` хранит full-string undo snapshots, редактор сохраняет saved baseline,
  полную геометрию и кеш строк. Это не RAM-capped и не виртуализированный large-file
  editor. Лимит результатов поиска ограничивает результаты, не весь расход RAM.
  Case-insensitive поиск создаёт lowercase-копию и Unicode offset map. Для больших
  read-only данных предназначен listing; rope/piece table требует отдельного
  редактирующего backend и парных замеров полного пути, не косметической замены.
- В egui 0.36.2 native composition purpose закрыт. Неоднозначные mixed IME/undo
  или пустой Cut после preedit обрабатываются консервативно; активация раскладки
  может задержаться до ясного normal mutation/commit. Реальная foreground IME,
  accessibility, несколько DPI и независимые Context на одном OS-потоке не
  доказаны headless тестами. Host должен координировать multi-Context политику.
- Автопробел не задаёт overwrite semantics и не запрещает произвольный текст.
  Специально введённый пробел сохраняется даже после автоматического separator.
- Rhai использует документированный fallback при более десяти nested parent
  templates или parent brace depth >31. XML/HTML не разбирает вложенные JS/CSS;
  JSON5 mapping приблизительный. Цвет не доказывает валидность программы.
- Сторонний highlighter должен быть детерминированным и сам ограничивать свою
  работу/память; редактор проверяет диапазоны, но не перехватывает callback panic.
  При изменении внутренней модели callback требуется `invalidate_highlighting()`.

Использован безопасный Rust: checked UTF-8 ranges, локальные состояния, enums,
borrowed/Cow input, стабильные Arc handles и итеративные scanners. Обновления
ради синтаксической новизны не вносились. Unsafe нужен только для четырёх Win32
FFI-вызовов; каждый имеет локальный allow и русский SAFETY-инвариант. Замеров,
которые оправдывали бы unsafe для String/лексеров, нет.

## Проверки

Конечные результаты полного workspace gate и нативных проверок записываются
в [validation/README.md](validation/README.md); воспроизводимый runner сохраняет
PDB, обязательный для существующих symbol tests профайлера. Проверки не исключают
крейты и не отключают assertions. Скриншоты Lua и HEX проверены визуально.

Also: normal source editor / byte-text entry / custom syntax → UI-приложение;
обычные сценарии покрыты, parser/LSP и large-file backend остаются вне текущего
контракта | Frame change: оценивать сохранность и стоимость полного пути,
а не количество опций или новизну Rust syntax: kept — определяет реальные риски.
