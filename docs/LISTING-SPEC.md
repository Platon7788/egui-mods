# egui-listing — текущая спецификация

Виджет листинга дизассемблера для egui 0.37: виртуализация на миллионы
строк, xref-стрелки, токен-aware навигация/копирование/подсветка,
инлайн-редактирование комментария и переименование символа, IDA-совместимые
хоткеи. Виджет **не владеет данными** — источник (`ListingSource`) строит
окно рендера, дополнительные probes и явные операции по запросу. Состояние
одного документа принадлежит приложению. Наличие новых API не означает, что
VectRE уже обрабатывает новые events или использует row revisions.

Изменения контрактов — в [миграции](../egui-listing/docs/MIGRATION.md),
история — в [CHANGELOG](../egui-listing/CHANGELOG.md).

## Подтверждённые решения

| # | Решение | Обоснование |
|---|---------|-------------|
| 1 | Имя крейта `egui-listing` | универсальнее, чем `egui-disasm`: декомпилятор сядет на ту же токен-модель |
| 2 | `smol_str = "0.3"` для текста токенов | inline ≤ 23 байт → регистры/мнемоники/`sub_14003FA90` без heap; длинные — `Arc<str>` |
| 3 | Editing v1 = комментарий + rename символа | operand-format override — v2 |
| 4 | **Одна галлея на «код»-часть строки** (mnemonic ⇢ operands ⇢ comment), а не три колонки | mono-шрифт ⇒ паддинг пробелами даёт колонки как в IDA; `Galley::cursor_from_pos` даёт токен-хит-тест и char-selection бесплатно и Unicode-корректно |
| 5 | Ширины колонок — из свежих galley metrics и заданных паддингов, без drag-resize | адресные максимумы стабилизируют окно; скрывать колонки можно |
| 6 | Состояние в `ListingState`, которым владеет приложение (как `TableState`) | единообразие с vtable/vtree; приложение само решает, что персистить |
| 7 | При source version bump переносятся адресные якоря cursor/scroll и endpoints selection; editor проходит guard | remap не перечисляет выбранные строки; missing endpoints выпадают, конфликт editor возвращает draft |
| 8 | Нет `catch_unwind` вокруг `build_line` | источник доверенный, как `TableRow`; стоимость и `UnwindSafe`-шум не окупаются |
| 9 | Char-selection — внутри **одной** строки, в пределах код-галлеи | достаточно для «скопировать кусок операнда»; прямоугольник по байтам (Alt+drag) — v2 |

## Визуальная модель

```
┌lanes┐ seg:addr          bytes                    code (одна галлея)
   ┌─┐  .text:0000000140001000 48 83 EC 28          sub     rsp, 28h           ; comment
   │ │  .text:0000000140001004 E8 17 00 00 00       call    sub_140001020
   └─▶  .text:0000000140001009 48 83 C4 28          add     rsp, 28h
```

- Колонка 0 — xref-стрелки: `arrow_lanes × arrow_lane_w` px + 8 px под наконечник.
- Колонка 1 — адрес по `AddrFormat`: `Compact` (`0x140001000`), `SegOffset`
  (`.text:0000000140001000`), `Suffix` (`140001000h`).
- Колонка 2 — байты: до `bytes_max` байт, при переполнении последний триплет
  заменяется на `+`.
- Колонка 3 — код: `mnemonic` дополняется пробелами до `mnemonic_width`,
  затем operands-токены подряд, затем комментарий с паддингом до
  `comment_column` (минимум 2 пробела), `; ` + текст.
- Для строк без мнемоники (заголовок функции, метка, data без мнемоники,
  комментарий) operands начинаются с колонки 0 код-части.
- Заголовок функции: акцентная полоса 3 px слева от адреса + цвет
  `theme.function` + подчёркивание имени.
- Basic-block striping: строка с `block_start` переключает «чётность»
  фона (`theme.block_alt`, alpha ≈ 6).
- Строка курсора: `theme.cursor_line`; выделение: `theme.selection` поверх.
- Symbol-highlight: фон `theme.highlight` под всеми токенами с тем же
  `highlight_key`, что у токена под курсором мыши; «залипший» —
  `theme.highlight_locked`.

## Типы

```rust
pub struct SymbolId(pub u64);

pub enum TokenClass { Prefix, Mnemonic, Register, Immediate, Address, Symbol, Label, String, Keyword, Punct, Comment, Plain }
pub enum LinkTarget { Address(u64), Symbol(SymbolId), XrefList(u64), StringLit(u64) }
pub enum EditableRole { None, Comment, Label }
pub struct Token { text: SmolStr, class: TokenClass, link: Option<LinkTarget>, highlight_key: Option<u32>, editable: EditableRole, symbol: Option<SymbolId>, color: Option<Color32> }

pub enum LineKind { Instruction, Data, FunctionHeader, BlockLabel, Comment, Separator, Blank }
pub struct Line {
    kind: LineKind, address: Option<u64>, segment: SmolStr,
    bytes: SmallVec<[u8; 16]>, mnemonic: Option<Token>, prefix: Option<Token>,
    operands: SmallVec<[Token; 12]>, comment: Option<Token>, block_start: bool, dim: bool,
}

pub enum ArrowKind { Direct, Conditional, Loop }
pub struct JumpArrow { from_line: usize, to_line: usize, kind: ArrowKind }
pub enum XrefKind { Call, Jump, Read, Write, Offset }
pub struct Xref { addr: u64, kind: XrefKind, label: SmolStr }
pub struct LineMark { color: Color32, glyph: Option<char> }   // метка в гаттере (breakpoint и т.п.)
```

## Источник

```rust
pub trait ListingSource {
    fn line_count(&self) -> usize;
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>);
    fn find_by_address(&self, addr: u64) -> Option<usize>;
    fn version(&self) -> u64;

    fn row_revision(&self, index: usize) -> Option<u64> { None }
    fn line_id(&self, index: usize) -> Option<LineId> { None }
    fn can_edit_comment(&self, index: usize) -> bool { true }
    fn mark_address(&self, index: usize) -> MarkAddress { MarkAddress::Unknown }
    fn xrefs_availability(&self, addr: u64) -> XrefAvailability { XrefAvailability::Ready }

    fn resolve_symbol(&self, name: &str) -> Option<u64> { None }         // для Ctrl+G
    fn xrefs_to(&self, addr: u64, out: &mut Vec<Xref>) {}               // для X / popup
    fn xrefs_from(&self, addr: u64, out: &mut Vec<Xref>) {}
    fn line_arrows(&self, visible: &VisibleLines, out: &mut Vec<JumpArrow>) {}
    fn function_header_line(&self, line: usize) -> Option<usize> { None } // sticky header
    fn analysis_progress(&self) -> Option<(u64, u64)> { None }          // прогресс-полоска
    fn line_mark(&self, index: usize) -> Option<LineMark> { None }      // гаттер
}
```

Это сокращенная схема; все optional hooks перечислены в
[README](../egui-listing/README.md#listingsource). `VisibleLines` содержит
диапазон индексов и inclusive min/max всех адресов окна, независимо от порядка
и повторений. `Xref.addr` обозначает другую сторону ссылки в обеих секциях.

`LineBuilder` переиспользует SmallVec capacity, короткий SmolStr хранится inline;
длинный текст и рост буферов могут выделять память. Control characters заменяются
пробелами. `highlight_key` highlightable-классов вычисляется из текста.
`version` O(1), меняется при видимых правках и изменении permissions.
`row_revision: None` сохраняет полный fallback при version bump. Равные Some
на том же индексе между любыми, включая пропущенные, версиями удостоверяют
всю Line и metadata dependencies; optional LineId тоже должен совпадать.
LineId уникальны в документе и не переиспользуются для другой строки.
Вставка не переносит сертификат чужой строки на старый индекс; при дрейфе
version кэш сбрасывает доверие. `&S` перенаправляет все hooks исходному S.

## Состояние (`ListingState`)

```
cursor: Option<Cursor { line, address: Option<u64> }>
selection: MultiSelection            // по индексам строк
char_sel: Option<CharSelection { line, start, end }>   // char-индексы в код-галлее; приватно, char_selection() / set_char_selection()
highlight: SymbolHighlight { hover: Option<u32>, locked: Option<u32> }
history: NavigationHistory           // Anchor { address, viewport_offset }
bookmarks: Bookmarks                 // BTreeMap<u64, BookmarkEntry { slot, label }>
editing: Option<EditContext { line, address, role, symbol, buffer, focus_pending }>  // приватно: edit_context() / edit_buffer_mut() / take_edit() / cancel_edit()
scroll_row: f64; top_address: Option<u64>   // якорь прокрутки на version bump
font_size: Option<f32>               // Ctrl+scroll override
hide_addr / hide_bytes: bool
seen_version: Option<u64>; at_bottom: bool; last_line_count: usize
goto: Option<GotoPopup>; xref_panel (приватно; xrefs_popup() / xrefs_status()): Option<XrefPopup>; bookmark_popup: bool
ctx_target: Option<ContextTarget>    // что было под курсором при right-click
cache: LineCache                     // окно рендера (не персистится)
```

## Хоткеи (default `KeyMap`, все поля публичные и перебиндятся)

| Действие | Клавиши |
|----------|---------|
| goto | `Ctrl+G`, `G` |
| follow link | `Enter`, `Space` |
| back / forward | `Esc`, `Backspace`, `Alt+←` / `Alt+→` |
| rename symbol | `N` |
| edit comment | `;`, `:` |
| xrefs popup | `X` |
| lock/unlock highlight | `Shift+H` |
| find / find next / find prev | `Ctrl+F` / `F3` / `Shift+F3` (события наружу) |
| select all | `Ctrl+A` |
| copy / copy-as menu | `Ctrl+C` / `Ctrl+Shift+C` |
| toggle bookmark | `Ctrl+B` |
| bookmark list | `Ctrl+K` |
| bookmark slot set / goto | `Ctrl+Alt+1..9` / `Alt+1..9` |
| mark (цвет + подпись) / list | `M` / `Ctrl+M` |
| navigation | `↑ ↓ PgUp PgDn Home End`, `Ctrl+Home / Ctrl+End`, `Shift+↑↓` extend, `Ctrl+↑↓` scroll |
| font zoom | `Ctrl+wheel`, `Ctrl+0` сброс (только когда `cfg.font_zoom`) |

`*` в egui `Key` отсутствует — поэтому lock-highlight на `Shift+H`.
`Ctrl+0` занят сбросом шрифта — слоты закладок `1..=9`.

Добавлено после первого прогона демо (19.09.2026):

- **Маркеры** (`M`): цвет из `ListingTheme::mark_palette` + подпись; ставятся на
  строку курсора или на всё выделение; строка тонируется, слева полоска
  цвета, справа пилюля с подписью (на первой строке адреса); `Ctrl+M` —
  список; все batches `mark_changed` нужно обработать.
- **Drag через строки** — выделение диапазона (якорь = точка нажатия),
  авто-прокрутка у краёв body; внутри строки — char-selection.
- **Панель xrefs** — две секции «→ на адрес» (`xrefs_to`) и «← из строки»
  (`xrefs_from`; fallback по токенам строки нет); при
  переходах не закрывается, текущий адрес подсвечен; закрытие ×/Esc/`X`.
- `TokenClass::Label` для `loc_…` (teal) отдельно от `Symbol` (gold);
  `LineBuilder::label_ref` / `block_label`.
- `cfg.auto_focus` — хоткеи работают при наведении, если ничего не в
  фокусе (иначе после запуска клавиши молчат до клика).
- Фокус держится через `ui.interact(outer, id, …)` под собственным id +
  `set_focus_lock_filter` (иначе egui сам съедает стрелки/Esc).

Фокус и дополнительные возможности:

- Enter/Escape принадлежат редактору только при владении его фокусом;
  generic lost_focus отменяет сессию, не коммитит draft в фоне. Чужой TextEdit
  сохраняет фокус. Guard проверяет immutable origin, version/address/kind,
  optional LineId, role, old text/comment presence и permissions;
  interruption возвращает draft через edit_interrupted.
- Панели (xrefs/закладки/маркеры) возвращают фокус листингу после клика
  по строке; `auto_focus` перехватывает фокус при движении мыши, если
  фокус не у текстового поля (`Context::text_edit_focused`).
- Горизонтальная прокрутка код-части: `state.scroll_x`, Shift+wheel,
  тонкая полоса внизу body; хит-тест/редактор/подсветка учитывают сдвиг;
  код режется по своей колонке.
- Галлеи трёх колонок кэшируются в `LineCache` по ключу (hash текста +
  классы токенов + шрифт + отпечаток темы) и переезжают со слотами при
  прокрутке (`realign`); sticky header — так же.
- Мини-карта на скроллбаре: риски маркеров (своим цветом) и закладок по
  всему документу через `find_by_address` (до 512).
- Курсор не прячется под sticky header; hover/хит-тест не просвечивают
  через sticky и панели; колесо работает над скроллбаром; автоповтор
  клавиш двигает на число событий; Ctrl+C без выделения — строка курсора.
- `cfg.context_menu`, `cfg.horizontal_scroll`, `events.hovered_token`,
  `ListingState::visible_line`.

## Copy-форматы

`Line` (как на экране), `Address`, `Bytes` (`48 83 EC 28`), `CArray`
(`0x48, 0x83, …`), `Code` (`push rbx`), `IdaLine` (tab-separated
`seg:addr\tbytes\tcode`), `Assembly` (только код, для reassembly).
`Ctrl+C` = `cfg.default_copy` (`Line`), `Ctrl+Shift+C` — меню форматов.
Есть char-selection → копируется её подстрока.

## Events (`ListingEvents`)

`cursor_moved`, `selection_changed`, `clicked`, `double_clicked`,
`navigated(u64)`, `follow_failed(LinkTarget)`, `comment_edited { line,
address, text }`, `symbol_renamed { symbol, address, old, new }`,
`bookmark_toggled(u64, bool)`, `bookmark_changes: Vec<BookmarkChange { addr,
entry: Option<BookmarkEntry> }>`, `find_requested`, `find_next_requested`,
`find_prev_requested`, `copied(CopyFormat)`, `context(line, pos)`,
`context_action(id, ContextInfo)`, `xrefs_shown(u64)`, `hovered_token(line,
TokenRef)`, `view_changed`, `edit_interrupted`, `mark_changed` batches, `bulk_completed`
entries и `xrefs_requested` tokens. Изменения комментариев и
символов применяет приложение; библиотека не изменяет Source автоматически.

## Streaming

- Version bump переносит cursor/scroll по адресным якорям, selection — по
  endpoints интервалов с восстановлением union; события при реальных изменениях.
  Editor сохраняется только при успешной проверке origin.
- `auto_scroll_on_append`: как в vtable — если пользователь был на дне и
  строк стало больше, догоняем.
- `analysis_progress()` рисует progress, но не запускает repaint loop.

`Selection::None` запрещает line selection во всех input/navigation/remap
путях, сохраняя cursor и независимую char selection. Ctrl+A создает один
интервал. History capacity применяется перед early returns.
При смене документа нужен reset_document: свежие document state/caches/requests,
сохраненные font/hidden-column preferences и возвращенный EditContext draft.
Совпадение size/version/addresses не определяет identity документа. Без LineId
guard не отличает внешне одинаковую замену строки. Начинать редактор следует
через проверенный begin_edit, а не присваиванием public literal.

## Non-goals v1 (осознанно)

fold/unfold, operand-format override, полноценная minimap, find bar, peek
definition, split view, register value hints, diff mode,
line-flash при апдейте, drag-resize колонок, catch_unwind вокруг источника,
debugger overlays (вместо них `line_mark`), decompiler UI, multi-view sync.

## Производительность

- Cached render window зависит от viewport и visual spans; дополнительных
  rows требуют sticky/wrapped probes, editor/xrefs и явные bulk operations.
- Свежие galley metrics определяют колонки в том же кадре. Wrap применяется
  к LineKind::Comment. Scroll хранит logical index + долю visual span;
  wheel/nav учитывают visual rows, endpoint — реальный хвост. Snap сохраняет
  raw carry, subrow/endpoint разрешают дробную позицию для полного glyph.
  History offset визуальный, без гарантии точного deep continuation.
- `Line`-скретчи переиспользуются между кадрами: `SmallVec::clear` держит
  capacity, `SmolStr` короткие inline.
- Токен-хит-тест: `cursor_from_pos` → char-индекс → `partition_point` по
  спанам токенов.
- Xref packing сохраняет stable short-first/first-fit oracle и inclusive
  endpoints. До 512 arrows linear, далее first-conflict fast path + bounded
  tail-scan budget, затем interval unions, включая overflow lane. Worst case
  субквадратичен при bounded lanes; tree nodes и peak scratch требуют памяти
  и очистки. Widget cache по ordered endpoints/limit сохраняет packing, свежие
  direction/kind/geometry рисуются каждый кадр.
- Sticky content кешируется по version/header; layout/style обновляют
  presentation. Body меньше двух row heights не получает sticky.
- Один `ui.interact` на body (а не на строку); прокрутка/скроллбар как в
  vtable.

Private content fingerprints не пересчитывают неизменный cached text;
semantic tag keys учитывают index/version/neighbors отдельно от paint keys.
Public cache rebuild проверяет public content. Span memo зависит от
version/index/layout/width. filled_count — все valid filled slots, включая
reused, а не число новых build_line вызовов. На обычном warmed idle build_line
не вызывается, но дешевые Source hooks работают. Новые composition/galleys,
enabled a11y, длинные строки, panels и export могут выделять память.
Navigation panels virtualized; первый indexed bookmark/mark snapshot O(N).
Synthetic benchmarks отдельных helpers не доказывают universal zeroalloc
или performance всего приложения.

## Конфигурация, темы и доступность

Numeric config нормализуется на public boundaries. ListingConfig::normalized
задает effective limits: font 9..24, row height auto либо до 4096 egui points,
lanes 1..255, lane width 0..256 points, display bytes до 256, artificial padding
до 4096 chars, tooltip delay до 86400 seconds, history capacity 1..16384.
Source text не обрезается этими пределами. can_edit_comment default true,
editable (по умолчанию false, opt-in) и token roles совместно определяют
permissions; hover не требует разрешения редактировать. bulk_limits управляет
ресурсами; кадры по таймеру виджет не планирует.

Popup controls/progress используют scoped ListingTheme, включая close/error
и mark_palette, не меняя global style. Смена подписи существующего mark
сохраняет исходный цвет; явный swatch перекрашивает. Palette bridge — в theme-kit.
Pill/tag previews ограничены одной строкой в свободном code tail; полные
originals доступны на hover, включая пропущенные annotations через edge/gutter.
Resize/font/style меняют preview cache. AA pill contrast проверяется для
непрозрачного composited background; прозрачный host требует проверки его фона.

AccessKit публикует flat readonly Label на каждую видимую cached logical row:
clipped bounds, address/code/status, ID listing+index, до 1024 Unicode chars.
Mark/tag имеют отдельные caps, сохраняя место коду. Sticky не дублируется;
disabled AccessKit не строит эти строки; Click/Focus actions не добавляются.
Headless tree oracle не подтверждает native Windows screen reader delivery.

## Managed xrefs

Default Ready: synchronous hooks достоверны, empty обеих секций признается. Pending публикует xrefs_requested token
и Loading без data hooks; idle не refetch. apply_xrefs_reply принимает исходный
token/current source version: scope/reset/generation/cohort guards отвергают
поздний или чужой ответ. Success заменяет обе секции; Error/Stale сохраняют
последний результат. Refresh создает новый token, сохраняя title/lists/viewport;
close отзывает запрос. Панель приватна (xrefs_popup() — чтение); открывают её
open_xrefs / begin_xrefs_request / set_xrefs_ready. xrefs_shown уведомляет
открытие; managed worker dispatch выполняется по xrefs_requested, без дубля.

## Массовые действия

Символьное выделение хранит immutable logical UTF-8 origin отдельно от display
char offsets: eviction/rewrap не превращают Copy в row copy. Невосстановимый
origin сообщает SelectionUnavailable/SourceChanged/ConfigChanged через terminal
bulk outcome. Явное новое намерение, включая то же public tuple, задается
set_char_selection после актуального кадра (единственный публичный писатель);
устаревшее выделение не переинтерпретируется автоматически. MAX endpoints сохраняют clamp semantics.

Token Copy использует те же total/portion byte budgets и terminal events,
заменяет предыдущую bulk-задачу; literal payload не зависит от row/char selection.
Подписи token link/copy ограничены Unicode preview и одной visual row, полный
текст и LinkTarget сохраняются. copy_to_clipboard действует на все widget Copy.


Row copy/marks фиксируют selection ranges и source version/count при старте.
Default budgets: 256 rows, 2 ms cooperative time, 256 KiB на portion,
64 MiB весь clipboard. Маленькая операция может закончиться в том же кадре;
большая продолжится с progress/cancel. bulk_status показывает progress,
cancel_bulk отменяет. Source callbacks нельзя прервать изнутри.

Copy публикует CopyText и copied только при полном успехе; failure/cancel/source
change сохраняют clipboard. Слишком большая строка явно отвергается, а не
режется. Widget copy не ограничен 200000 строками. Standalone synchronous
CopyWriter без предела строк; render_copy возвращает число принятых строк.
Bytes/CArray берут raw bytes.
Bulk mark targets дедуплицируются; gathering не меняет marks, application
фиксирует готовый Mark/цвет при создании Apply job. Дальнейшая смена темы
не перекрашивает последующие порции этого задания. Application
публикует все batches. Отмена после частичного применения имеет явный Partial
outcome; уже примененные marks не откатываются. mark_address позволяет избежать
построения полной строки; MarkAddress::NoAddress подтверждает отсутствие адреса.

## Обновления источника и демо

Producer сначала синхронизированно публикует данные/прогресс, затем будит UI
через cloned egui::Context::request_repaint. Progress не делает continuous
frames; demo просит следующие кадры только во время streaming.
Таймерного опроса источника нет: Source без notifications будит UI сам. Host, input и другие widgets могут отдельно запрашивать repaint.

Widget занимает available bounded space; размещать в panel/fixed container,
не в unbounded ScrollArea. Демо:

```sh
cargo run -p egui-listing --example listing-demo --features knowledge --release
```

Knowledge lexer сохраняет цельные Unicode identifiers и quoted strings,
не разрешает имена внутри кавычек и ограничивает register families. Это
консервативный lexer, downstream detectors не являются полным assembler parser.
Scrollbar marker ticks уже есть; это не отдельная полнофункциональная minimap.

Headless проверки используют общий egui-test-rig (без локальных RawInput loops):
tests/basic.rs — input/layout/cache/lifecycle/bulk/xrefs и annotation geometry,
tests/accessibility.rs — реальные AccessKit nodes, tests/theme_popups.rs —
scoped popup theme. Итоговый workspace
gate — bash scripts/check.sh, быстрый цикл — bash scripts/check.sh --quick.
