# Аудит встроенных лексеров (2026-10-08)

Проверены UTF-8 диапазоны, межстрочное состояние, обычные Rust attributes,
незакрытые Markdown delimiters, длинные TOML dotted keys и вложенные Rhai templates.
Пользовательский `SyntaxDefinition` остаётся детерминированным построчным callback:
редактор проверяет диапазоны с `checked_add` и `is_char_boundary`, пропускает
некорректные токены и сообщает их число. Цвета классов задаются `SyntaxColors`.

## Исправлено

- Windows CRLF QA: завершающий CR мешал YAML scalar header/blank line,
  Markdown closing fence/thematic break и INI continuation/keyword. В этих
  трёх definitions используется borrowed lexical view без одного trailing CR;
  byte offsets остаются прежними, а исходный документ/LayoutJob сохраняют CR.
  Парные LF/CRLF последовательности проверяют одинаковые tokens/carry;
  headless editor test проверяет exact bytes, clean state и invalid_tokens=0.

- Rust: `#[doc = "]"]` раньше закрывал attribute внутри строки, а остаток
  переводил весь последующий код в `Str`. Scanner теперь пропускает строковые,
  raw/byte/C-string и символьные литералы, а также вложенные комментарии.
  `RustAttribute` сохраняет глубину скобок и внутреннее состояние между строками,
  включая пустые строки. Продолжение всего attribute получает цвет Attribute.
  Компактный `u16` хранит raw hashes + 1; для невалидного Rust delimiter свыше
  65534 hashes открытый literal сохраняет точное обычное raw-state, но внешний
  attribute state теряется. Валидный Rust delimiter помещается в этот диапазон.
- Markdown: повторные `[`/`<` без закрытия раньше многократно просматривали
  один и тот же хвост. Теперь поиски `]`, `)`, `>`, `://`, `@` и пробела идут
  только вперёд. Для code spans очереди backtick runs индексируются по длине:
  несовпадающие длины не вызывают повторного полного сканирования хвоста.
  Обработаны и строки с единственным конечным `>`: проверки содержимого
  autolink тоже не сканируют весь хвост для каждого `<`.
- TOML: `a.a.a.… = 1` и путь без `=` раньше заново просматривались для каждого
  сегмента. Результат lookahead и его граница разделяются сегментами одного пути;
  цвет каждого ключа и последующего строкового значения сохранён.
- Rhai: цепочка template → interpolation → token → template могла исчерпать
  стек UI-потока на незавершённом вводе. Scanner теперь итеративный; переносит
  brace depth, вложенные комментарии, строку внутри выражения и stack вложенных
  templates между строками. Двойной backtick экранирует один literal backtick.
  Компактный `u64` хранит до десяти parent templates с parent brace depth до 31;
  текущие brace/comment depth остаются точными `usize`. При превышении stack
  bound остаток строки получает один String token и backtick carry-state;
  глубина не усекается. [Грамматика Rhai](https://rhai.rs/book/language/string-interp.html)
  допускает comments/statements/nested templates внутри interpolation.
- XML CDATA сохраняет `XmlCdata` до точного `]]>`, включая пустые строки;
  после закрытия обычная XML подсветка возобновляется в той же строке.
  `XmlTag` переносит multiline attributes/quoted values и ожидание value после
  `=`; script/style raw body начинается после настоящего `>` и завершается
  только точным именем closing tag, а не `</script-other>`.
  Межстрочная CDATA разрешена [XML §2.7](https://www.w3.org/TR/xml/#sec-cdata-sect).
- YAML block scalar: без explicit indicator первая непустая content line
  устанавливает точный content indent; пустые строки до неё сохраняют pending
  state. Учитываются явный indicator `|2`/`>2` и compact mappings после `- `.
  Отступы свыше 65535 не усекаются. Это соответствует
  [block scalar headers](https://yaml.org/spec/1.2.2/#811-block-scalar-headers) и
  [compact block sequences](https://yaml.org/spec/1.2.2/#821-block-sequences).
- Dockerfile: `#` внутри instruction arguments больше не окрашивает остаток
  строки как Comment, например `ENV URL=https://example.test/#fragment`.
  Полнострочные comments/parser directives сохранены; shell-лексика внутри RUN
  не добавлена. [Dockerfile format](https://docs.docker.com/reference/dockerfile/#format)
  определяет inline `#` как часть аргументов.
- Публичные XmlTag/LuaShort состояния принимают только поддерживаемые ASCII
  кавычки. Невалидный non-ASCII quote раньше мог закрыть token внутри UTF-8
  символа и привести к panic при следующем slice. Проверены все 256 значений
  quote на UTF-8 строках; общий Str также проверен во всех builtin lexers.

## Проверка и измерения

`tests/lexer_hostile_regressions.rs` содержит ordinary/multiline Rust attributes,
100000 незакрытых Markdown delimiters, 700 различных длин code delimiter,
100000 сегментов TOML dotted key с `=` и без него, 100000 незавершённых вложенных
Rhai templates, multiline CDATA/interpolation, YAML sibling keys/explicit/deep
indent. Проверяются классы, состояние, упорядоченность и UTF-8 границы.
Порогов времени в тестах нет: они зависели бы от скорости машины и CI.

Отдельный `rustc --edition=2024 --test -O` probe в системном временном каталоге
компилирует реальные `src/lang` и эти integration fixtures без Cargo; успешно
пройдены все 272 теста. Это локальная проверка лексеров, а не замена workspace gate.

Повторы AB/BA на текущей Windows-машине: standalone `rustc --edition=2024 -O`,
baseline = Markdown/TOML из `36b702abd957f49ac0269351a75e2a885c0fb234`,
остальные lexer modules из worktree. В момент замера это был HEAD;
reproducer закрепляет revision, чтобы новый коммит не подменял baseline.
Далее приведён диапазон двух повторов каждого случая:

| Вход | До исправления | После исправления |
| --- | ---: | ---: |
| Markdown: 40000 `[` | 1180–1186 ms | 0.745–0.814 ms |
| TOML: 40000 `a.` + `a = 1` | 6299–6347 ms | 2.63–3.41 ms |

Числа подтверждают устранение конкретного повторного сканирования; это не SLA
для полного editor layout и не обещание такой скорости на другой машине.
Результаты, compiler/CPU/OS metadata и исходник:
`validation/lexer_microprobe.csv`, `.txt`, `.rs.in`.
Воспроизведение из корня репозитория:
`pwsh -File code-editor/docs/validation/lexer_microprobe.ps1`.
Исполняемые probes создаются на E:, исходный репозиторий не копируется целиком.

## Оставшиеся границы

- Rhai сохраняет bounded stack; более десяти nested templates или nested
  template внутри parent expression с brace depth >31 используют описанный fallback.
- XML/HTML не становится полноценным parser и не подсвечивает встроенные JS/CSS
  семантически; Dockerfile не является shell parser.

Эти ограничения отделены от уже исправленных потери состояния/стека и повторного
сканирования; для их устранения нужны отдельные state/grammar изменения и fixtures.
Новые возможности Rust использованы локально (let chains, `is_some_and`,
`is_none_or`); иных изменений ради версии компилятора не требуется.
