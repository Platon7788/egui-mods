# egui-listing — спецификация (v1)

Виджет листинга дизассемблера для egui 0.36: виртуализация на миллионы
строк, xref-стрелки, токен-aware навигация/копирование/подсветка,
инлайн-редактирование комментария и переименование символа, IDA-совместимые
хоткеи. Виджет **не владеет данными** — источник (`ListingSource`) строит
видимые строки по запросу, всё остальное живёт у потребителя (VectRE).

## Подтверждённые решения

| # | Решение | Обоснование |
|---|---------|-------------|
| 1 | Имя крейта `egui-listing` | универсальнее, чем `egui-disasm`: декомпилятор сядет на ту же токен-модель |
| 2 | `smol_str = "0.3"` для текста токенов | inline ≤ 23 байт → регистры/мнемоники/`sub_14003FA90` без heap; длинные — `Arc<str>` |
| 3 | Editing v1 = комментарий + rename символа | operand-format override — v2 |
| 4 | **Одна галлея на «код»-часть строки** (mnemonic ⇢ operands ⇢ comment), а не три колонки | mono-шрифт ⇒ паддинг пробелами даёт колонки как в IDA; `Galley::cursor_from_pos` даёт токен-хит-тест и char-selection бесплатно и Unicode-корректно |
| 5 | Ширины колонок — из символьных размеров формата, **не** drag-resize | `addr`/`bytes` детерминированы форматом; тянуть нечего. Скрывать — можно (контекстное меню) |
| 6 | Состояние в `ListingState`, которым владеет приложение (как `TableState`) | единообразие с vtable/vtree; приложение само решает, что персистить |
| 7 | При `source.version()` bump курсор, прокрутка, **выделение и открытый редактор** переносятся по адресам (снимок адресов выделения обновляется по `MultiSelection::generation()`) | живой анализ бампает версию каждый кадр — иначе нельзя ничего выделить; строки без адреса из выделения выпадают — честный caveat |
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

pub enum TokenClass { Mnemonic, Register, Immediate, Address, Symbol, String, Keyword, Punct, Comment, Plain }
pub enum LinkTarget { Address(u64), Symbol(SymbolId), XrefList(u64), StringLit(u64) }
pub enum EditableRole { None, Comment, Label }
pub struct Token { text: SmolStr, class: TokenClass, link: Option<LinkTarget>, highlight_key: Option<u32>, editable: EditableRole }

pub enum LineKind { Instruction, Data, FunctionHeader, BlockLabel, Comment, Separator, Blank }
pub struct Line {
    kind: LineKind, address: Option<u64>, segment: SmolStr,
    bytes: SmallVec<[u8; 16]>, mnemonic: Option<Token>,
    operands: SmallVec<[Token; 12]>, comment: Option<Token>, block_start: bool,
}

pub enum ArrowKind { Direct, Conditional, Loop }
pub struct JumpArrow { from_line: usize, to_line: usize, kind: ArrowKind }
pub enum XrefKind { Call, Jump, Read, Write, Offset }
pub struct Xref { from: u64, kind: XrefKind, label: SmolStr }
pub struct LineMark { color: Color32, glyph: Option<char> }   // метка в гаттере (breakpoint и т.п.)
```

## Источник

```rust
pub trait ListingSource {
    fn line_count(&self) -> usize;
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>);
    fn find_by_address(&self, addr: u64) -> Option<usize>;
    fn version(&self) -> u64;

    fn resolve_symbol(&self, name: &str) -> Option<u64> { None }         // для Ctrl+G
    fn xrefs_to(&self, addr: u64, out: &mut Vec<Xref>) {}               // для X / popup
    fn line_arrows(&self, visible: Range<usize>, out: &mut Vec<JumpArrow>) {}
    fn function_header_line(&self, line: usize) -> Option<usize> { None } // sticky header
    fn analysis_progress(&self) -> Option<(u64, u64)> { None }          // прогресс-полоска
    fn line_mark(&self, index: usize) -> Option<LineMark> { None }      // гаттер
}
```

`LineBuilder` — zero-alloc обёртка над `&mut Line` (SmallVec/SmolStr
переиспользуются между кадрами). `highlight_key` для `Register / Symbol /
Address / Immediate / String` считается автоматически как `foldhash(text)`.

## Состояние (`ListingState`)

```
cursor: Option<Cursor { line, address: Option<u64> }>
selection: MultiSelection            // по индексам строк
char_sel: Option<CharSelection { line, start, end }>   // char-индексы в код-галлее
highlight: SymbolHighlight { hover: Option<u32>, locked: Option<u32> }
history: NavigationHistory           // Anchor { address, viewport_offset }
bookmarks: Bookmarks                 // BTreeMap<u64, BookmarkEntry { slot, label }>
editing: Option<EditContext { line, address, role, symbol, buffer, focus_pending }>
scroll_row: f32; top_address: Option<u64>   // якорь прокрутки на version bump
font_size: Option<f32>               // Ctrl+scroll override
hidden_addr / hidden_bytes: bool
seen_version: u64; at_bottom: bool; last_line_count: usize
goto: Option<GotoPopup>; xref_popup: Option<XrefPopup>; bookmark_popup: bool
ctx_target: Option<ContextTarget>    // что было под курсором при right-click
scratch: LineCache                   // видимые строки текущего кадра (не персистится)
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
| find / find next | `Ctrl+F` / `F3` (события наружу) |
| select all | `Ctrl+A` |
| copy / copy-as menu | `Ctrl+C` / `Ctrl+Shift+C` |
| toggle bookmark | `Ctrl+B` |
| bookmark list | `Ctrl+K` |
| bookmark slot set / goto | `Ctrl+Alt+1..9` / `Ctrl+1..9` |
| mark (цвет + подпись) / list | `M` / `Ctrl+M` |
| navigation | `↑ ↓ PgUp PgDn Home End`, `Ctrl+Home / Ctrl+End`, `Shift+↑↓` extend, `Ctrl+↑↓` scroll |
| font zoom | `Ctrl+wheel`, `Ctrl+0` сброс (только когда `cfg.font_zoom`) |

`*` в egui `Key` отсутствует — поэтому lock-highlight на `Shift+H`.
`Ctrl+0` занят сбросом шрифта — слоты закладок `1..=9`.

Добавлено после первого прогона демо (19.09.2026):

- **Маркеры** (`M`): цвет из палитры `MARK_PALETTE` + подпись; ставятся на
  строку курсора или на всё выделение; строка тонируется, слева полоска
  цвета, справа пилюля с подписью (на первой строке адреса); `Ctrl+M` —
  список; событие `mark_changed`.
- **Drag через строки** — выделение диапазона (якорь = точка нажатия),
  авто-прокрутка у краёв body; внутри строки — char-selection.
- **Панель xrefs** — две секции «→ на адрес» (`xrefs_to`) и «← из строки»
  (`xrefs_from`, по умолчанию — из токенов строки со ссылками); при
  переходах не закрывается, текущий адрес подсвечен; закрытие ×/Esc/`X`.
- `TokenClass::Label` для `loc_…` (teal) отдельно от `Symbol` (gold);
  `LineBuilder::label_ref` / `block_label`.
- `cfg.auto_focus` — хоткеи работают при наведении, если ничего не в
  фокусе (иначе после запуска клавиши молчат до клика).
- Фокус держится через `ui.interact(outer, id, …)` под собственным id +
  `set_focus_lock_filter` (иначе egui сам съедает стрелки/Esc).

Аудит 19.09.2026 (финальные правки перед закрытием крейта):

- Коммит редактора — `resp.lost_focus() && Enter` (однострочный `TextEdit`
  снимает фокус в том же кадре; `has_focus()` там уже `false`). Тот же
  баг был в vtable/vtree — исправлен вместе с фокусом клавиатуры.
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
`bookmark_toggled(u64, bool)`, `find_requested`, `find_next_requested`,
`copied(CopyFormat)`.

## Streaming

- Каждый кадр: `if source.version() != state.seen_version` → курсор
  переносится по адресу; `scroll_row` — так, чтобы `top_address` остался
  верхней строкой; выделение схлопывается до курсора; char-selection и
  editing сбрасываются.
- `auto_scroll_on_append`: как в vtable — если пользователь был на дне и
  строк стало больше, догоняем.
- `analysis_progress()` → полоска 2 px внизу body.

## Non-goals v1 (осознанно)

fold/unfold, operand-format override, minimap, find bar, peek
definition, rich tooltips, split view, register value hints, diff mode,
line-flash при апдейте, drag-resize колонок, catch_unwind вокруг источника,
debugger overlays (вместо них `line_mark`), decompiler UI, multi-view sync.

## Производительность

- Видимые строки: `visible_rows` из mods-core, ≈ 50 строк × (3 галлеи) на
  кадр; галлеи кэшируются egui по (text, font).
- `Line`-скретчи переиспользуются между кадрами: `SmallVec::clear` держит
  capacity, `SmolStr` короткие inline.
- Токен-хит-тест: `cursor_from_pos` → char-индекс → `partition_point` по
  спанам токенов.
- Xref-стрелки: источник отдаёт только для видимого диапазона; lane-packing
  O(k log k), k ≈ 10.
- Sticky header: +1 `build_line` на кадр.
- Один `ui.interact` на body (а не на строку); прокрутка/скроллбар как в
  vtable.
