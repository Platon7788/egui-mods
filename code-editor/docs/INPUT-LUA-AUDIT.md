# Ввод, раскладка и Lua: решение и аудит (2026-10-08)

Применён `C:/Users/Platon/.claude/skills/reframing-hard-problems/SKILL.md`.

Эталоны: исходные байты документа и native TextEdit undo для ввода;
[Lua 5.5 §3.1](https://www.lua.org/manual/5.5/manual.html#3.1) для лексики;
[ActivateKeyboardLayout](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-activatekeyboardlayout)
и [GetKeyboardLayoutList](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getkeyboardlayoutlist)
для OS ownership. Gates: исходный документ/Paste/IME/undo не преобразуются;
курсор учитывает расширение Unicode; фокус соседнего редактора изолирован;
раскладка не устанавливается и не меняется для процесса, ручной выбор сохраняется;
отказы видимы; все токены упорядочены и лежат на UTF-8 границах.

Сценарии: обычный ввод/blur; ß→SS; Hex и переключение языка; смешанный Paste;
IME commit; отключение/скрытие/read-only/drop; две opt-in формы; недоступный
English, отказ активации/восстановления, неправильный поток; long brackets
с 300 знаками =, несовпадающие/перекрывающиеся delimiters, пустые строки,
вложенность комментариев 65536, raw hashes 300 и произвольный UTF-8.

Выбраны TextBuffer-преобразование с консервативным origin gate и coordinator
в конце egui pass. Общая нормализация документа отвергнута: меняет загрузку,
Paste и снимки undo. Переписывание глобальных InputState events отвергнуто:
может повлиять на соседние widgets. Побочный эффект на каждом show отвергнут:
не закрывает hidden/drop и конфликтует при передаче фокуса. Coordinator
определяет единственного владельца по фактическому фокусу и seen текущего pass.
Backend изолирован; тестовый backend задаёт точный эталон состояния и ошибки.
Отсутствие английской раскладки не запускает её установку. Минимальный unsafe
необходим для Win32 FFI; safe-альтернатива в стандартной библиотеке отсутствует.
Заявлений об ускорении native пути нет. В default-off нет регистрации plugin,
Win32 вызовов или преобразования текста.

Ручной override прекращает владение, повторного навязывания до нового фокуса нет.
При неуспешном restore lease остаётся для повторной попытки; при wrong-thread
ничего не активируется. Контракт — один Context/coordinator на UI-потоке;
multi-Context политика и аварийное завершение процесса требуют внимания хоста.
На других платформах возвращается Unsupported. Статус запрашивается после pass,
а не в середине `show`. Нативный HKL тест не равен проверке foreground IME/DPI.
При включении English во время preedit активация откладывается до commit/cancel;
регистровые преобразования/отступы не применяются к незавершённой композиции.
Загрузка и программная правка сбрасывают прежний native composition range,
который больше не относится к текущему тексту; сохранённая история undo остаётся.

## Подсветчики

Проверены интерфейс, кеш состояния, все built-ins, их прежние fixtures и стресс.
Найдены и исправлены потери глубины комментария и raw delimiter между строками
в Rust/RON/Rhai. Для malformed Rust raw delimiter >255 сохраняется визуальное
состояние, но это не делает конструкцию валидной по Rust grammar. Lua — новый
лексер 5.5: ключевые слова (включая global), комментарии -- и long brackets,
многострочные строки, escapes, \z, decimal/hex exponents, составные операторы.
Built-ins не являются полноценными parser/semantic highlighters: JSON5 mapping
приближённый; XML/HTML не разбирает вложенные JS/CSS; SQL не выбирает диалект;
ASM подсветка не assembler validator. Корректность исполняемого кода проверяет
внешний parser/LSP; цвета встроенного лексера не доказывают валидность программы.

API собственной подсветки сохранён и усилен Custom(u64). Реальный пример
`examples/custom_highlighter.rs` переносит состояние; invalid ranges остаются
наблюдаемыми и не меняют документ. Callback должен быть детерминированным.
Непроверенные области: произвольный сторонний callback, semantic completeness
всех диалектов, реальный foreground IME/DPI и production performance SLA.

Also: keyboard Text/Paste/IME, Win32 installed HKL, Lua/custom lexer → редакторы
одного UI Context; normal/hidden/disabled/drop обслужены, отсутствующий English,
неподдерживаемая OS/wrong-thread явно отклонены | Frame change: OS lease вместо
флага документа: kept — закрывает жизненный цикл и передачу фокуса.

Окончательный полный gate после source freeze: exit 0; all 2402 passed / 35
ignored, default 2309 / 34, no-default 2303 / 34, failures 0. Прошли fmt,
три strict Clippy, rustdoc, theme matrix и window persistence. Редактор —
323 passed, два отдельных ignored tests (native HKL и paired UI performance).
Native HKL запускался отдельно: исходный 0x4190419, English 0x4090409,
восстановление при hidden/drop подтверждено. Custom highlighter example exit 0;
Lua/HEX native demo exit 0, PNG просмотрены. Доказательства и параметры —
[validation/README.md](validation/README.md), общий отчёт —
[DEEP-AUDIT.md](DEEP-AUDIT.md). Foreground IME/DPI не заявлены проверенными.
