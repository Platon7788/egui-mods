# egui-listing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Крейт `egui-listing` — виртуализированный листинг дизассемблера (xref-стрелки, токен-aware навигация, копирование, подсветка, редактирование комментария/имени, IDA-хоткеи) для VectRE.

**Architecture:** Виджет `listing()` не владеет данными: `ListingSource` строит `Line` только для видимых индексов в переиспользуемые скретчи. Код-часть строки — одна `LayoutJob`-галлея (mono, паддинг пробелами), токены — байтовые спаны в ней; хит-тест через `Galley::cursor_from_pos`. Состояние — `ListingState`, принадлежит приложению, как `TableState`.

**Tech Stack:** Rust 1.98 / edition 2024, egui = epaint = "0.36", `egui-mods-core` (`visible_rows`, `MultiSelection`), `smol_str = "0.3"`, `smallvec = "1"`, `foldhash`. Dev: eframe 0.36 (glow).

**Spec:** `docs/LISTING-SPEC.md`

## Global Constraints

- `unsafe_code = "deny"` (workspace lints), `cargo clippy --workspace --all-targets -- -D warnings` чист.
- Комментарии и доки — на русском; идентификаторы — английские.
- README.md обязателен для крейта (learned rule).
- Единый visual language: акцент `rgb(88,156,240)`, красный `rgb(220,90,90)`, зелёный `rgb(80,200,120)`.
- Вертикальное центрирование текста — по `Galley::mesh_bounds.center().y`.
- Все события наружу — индексы строк источника + адреса.
- Конвенция коммитов: `feat(listing): …`, `docs(listing): …`, `test(listing): …`.

---

## File map

| Файл | Ответственность |
|------|-----------------|
| `egui-listing/Cargo.toml` | зависимости, example `listing-demo` |
| `src/lib.rs` | модули + re-exports |
| `src/types.rs` | `SymbolId, TokenClass, LinkTarget, EditableRole, Token, LineKind, Line, ArrowKind, JumpArrow, XrefKind, Xref, LineMark, AddrFormat` |
| `src/builder.rs` | `LineBuilder` (zero-alloc) |
| `src/source.rs` | trait `ListingSource` |
| `src/compose.rs` | `compose_code(&Line, &ListingConfig, &mut CodeText)` → текст + спаны; `format_address`, `format_bytes` |
| `src/config.rs` | `ListingConfig`, `CopyFormat` |
| `src/theme.rs` | `ListingTheme` + пресеты `dark/light/ida` |
| `src/events.rs` | `ListingEvents`, `CommentEdit`, `SymbolRename` |
| `src/history.rs` | `Anchor`, `NavigationHistory` |
| `src/bookmarks.rs` | `BookmarkEntry`, `Bookmarks` |
| `src/xref.rs` | `assign_lanes(&[JumpArrow], max_lanes) -> Vec<u8>` |
| `src/keymap.rs` | `KeyMap` (KeyboardShortcut-поля, `Default` = IDA) |
| `src/clipboard.rs` | `render_copy(format, lines, cfg) -> String` |
| `src/state.rs` | `ListingState`, `Cursor`, `CharSelection`, `EditContext`, `ContextTarget`, `LineCache` |
| `src/widget.rs` | `listing()` — геометрия, прокрутка, рендер строк, скроллбар, sticky, progress |
| `src/input.rs` | клики/drag/клавиатура/шорткаты → мутации state + events |
| `src/arrows.rs` | отрисовка xref-стрелок в margin |
| `src/popups.rs` | goto / xrefs / bookmarks overlay + контекстное меню + copy-as меню |
| `src/edit.rs` | инлайн TextEdit для comment/rename |
| `examples/demo.rs` | fake-disasm 100k + streaming |
| `tests/basic.rs` | headless smoke |
| `README.md` | документация |

---

### Task 1: Каркас крейта, `types.rs`, `builder.rs`

**Files:**
- Create: `egui-listing/Cargo.toml`, `src/lib.rs`, `src/types.rs`, `src/builder.rs`
- Modify: `Cargo.toml` (workspace members + deps `smol_str`, `smallvec`)

**Interfaces (Produces):**
```rust
pub struct SymbolId(pub u64);                         // Copy, Eq, Hash, Debug
pub enum TokenClass { Mnemonic, Register, Immediate, Address, Symbol, String, Keyword, Punct, Comment, Plain }
pub enum LinkTarget { Address(u64), Symbol(SymbolId), XrefList(u64), StringLit(u64) }
pub enum EditableRole { #[default] None, Comment, Label }
pub struct Token { pub text: SmolStr, pub class: TokenClass, pub link: Option<LinkTarget>, pub highlight_key: Option<u32>, pub editable: EditableRole }
impl Token { pub fn new(text: &str, class: TokenClass) -> Self /* highlight_key auto for Register/Symbol/Address/Immediate/String */ }
pub fn highlight_key_of(text: &str) -> u32   // foldhash, стабильно в рамках процесса
pub enum LineKind { #[default] Instruction, Data, FunctionHeader, BlockLabel, Comment, Separator, Blank }
pub struct Line { pub kind, pub address: Option<u64>, pub segment: SmolStr, pub bytes: SmallVec<[u8;16]>, pub mnemonic: Option<Token>, pub operands: SmallVec<[Token;12]>, pub comment: Option<Token>, pub block_start: bool }
impl Line { pub fn clear(&mut self); pub fn label_token(&self) -> Option<&Token> /* первый токен с EditableRole::Label */ }
pub enum ArrowKind { Direct, Conditional, Loop }
pub struct JumpArrow { pub from_line: usize, pub to_line: usize, pub kind: ArrowKind }
impl JumpArrow { pub fn lo(&self)->usize; pub fn hi(&self)->usize; pub fn span(&self)->usize }
pub enum XrefKind { Call, Jump, Read, Write, Offset }
pub struct Xref { pub from: u64, pub kind: XrefKind, pub label: SmolStr }
pub struct LineMark { pub color: Color32, pub glyph: Option<char> }
pub enum AddrFormat { #[default] Compact, SegOffset, Suffix }

pub struct LineBuilder<'a> { line: &'a mut Line }
impl<'a> LineBuilder<'a> {
  pub fn new(line: &'a mut Line) -> Self  // делает line.clear()
  pub fn kind(&mut self, k: LineKind) -> &mut Self
  pub fn address(&mut self, a: u64) -> &mut Self
  pub fn segment(&mut self, s: &str) -> &mut Self
  pub fn bytes(&mut self, b: &[u8]) -> &mut Self
  pub fn block_start(&mut self) -> &mut Self
  pub fn mnemonic(&mut self, m: &str) -> &mut Self
  pub fn register(&mut self, r: &str) -> &mut Self
  pub fn immediate(&mut self, t: &str) -> &mut Self
  pub fn address_ref(&mut self, t: &str, addr: u64) -> &mut Self
  pub fn symbol_ref(&mut self, t: &str, sym: SymbolId, addr: Option<u64>) -> &mut Self // link = addr.map(Address).or(Symbol)
  pub fn string_ref(&mut self, t: &str, addr: u64) -> &mut Self
  pub fn punct(&mut self, s: &str) -> &mut Self
  pub fn keyword(&mut self, s: &str) -> &mut Self
  pub fn plain(&mut self, s: &str) -> &mut Self
  pub fn label(&mut self, name: &str, sym: SymbolId) -> &mut Self  // Symbol + Label editable, без link
  pub fn comment(&mut self, s: &str) -> &mut Self                  // Comment + Comment editable
  pub fn token(&mut self, t: Token) -> &mut Self
}
```

- [ ] **Step 1: Cargo + lib.rs**

`egui-listing/Cargo.toml` по образцу `egui-vtable/Cargo.toml`; deps: `egui, epaint, emath, egui-mods-core, foldhash, smol_str, smallvec`; `[[example]] name = "listing-demo" path = "examples/demo.rs"`; `[lints] workspace = true`. В корневой `Cargo.toml`: member `egui-listing`, `smol_str = "0.3"`, `smallvec = "1"` в `[workspace.dependencies]`.

- [ ] **Step 2: Тесты `types.rs` / `builder.rs`**

```rust
#[test] fn token_new_sets_key_for_register() { let t = Token::new("rax", TokenClass::Register); assert_eq!(t.highlight_key, Some(highlight_key_of("rax"))); }
#[test] fn token_new_no_key_for_punct() { assert!(Token::new(",", TokenClass::Punct).highlight_key.is_none()); }
#[test] fn builder_instruction() {
    let mut l = Line::default();
    LineBuilder::new(&mut l).kind(LineKind::Instruction).address(0x1000).segment(".text").bytes(&[0x48,0x83]).mnemonic("sub").register("rsp").punct(", ").immediate("28h").comment("stack");
    assert_eq!(l.mnemonic.as_ref().unwrap().text, "sub"); assert_eq!(l.operands.len(), 3); assert_eq!(l.comment.as_ref().unwrap().editable, EditableRole::Comment);
}
#[test] fn builder_clear_reuses() { /* build, then LineBuilder::new again → operands.is_empty(), address None */ }
#[test] fn label_token_found() { /* label("sub_1", SymbolId(1)) → label_token().unwrap().editable == Label */ }
#[test] fn jump_arrow_span_symmetric() { assert_eq!(JumpArrow{from_line:10,to_line:3,kind:ArrowKind::Loop}.span(), 7); }
```

- [ ] **Step 3: Реализация; `cargo test -p egui-listing`** → PASS
- [ ] **Step 4: Commit** `feat(listing): скелет крейта, модель токенов/строк, LineBuilder`

---

### Task 2: `source.rs`, `config.rs`, `theme.rs`, `events.rs`

**Interfaces (Produces):**
```rust
pub trait ListingSource {
    fn line_count(&self) -> usize;
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>);
    fn find_by_address(&self, addr: u64) -> Option<usize>;
    fn version(&self) -> u64;
    fn resolve_symbol(&self, _name: &str) -> Option<u64> { None }
    fn xrefs_to(&self, _addr: u64, _out: &mut Vec<Xref>) {}
    fn line_arrows(&self, _visible: Range<usize>, _out: &mut Vec<JumpArrow>) {}
    fn function_header_line(&self, _line: usize) -> Option<usize> { None }
    fn analysis_progress(&self) -> Option<(u64, u64)> { None }
    fn line_mark(&self, _index: usize) -> Option<LineMark> { None }
}
pub struct ListingConfig { row_h: f32 /*0=auto*/, font_size: f32 /*13*/, arrow_lanes: usize /*4*/, arrow_lane_w: f32 /*5*/, addr_format: AddrFormat, bytes_max: usize /*8*/, mnemonic_width: usize /*8*/, comment_column: usize /*40*/, selection: Selection /*Multi*/, keyboard_nav: bool, editable: bool /*true*/, copy_to_clipboard: bool, default_copy: CopyFormat /*Line*/, auto_scroll_on_append: bool, block_striping: bool, sticky_header: bool, font_zoom: bool, follow_on_double_click: bool, history_cap: usize /*100*/, show_gutter_marks: bool }
pub enum CopyFormat { Line, Address, Bytes, CArray, Code, IdaLine, Assembly }
impl CopyFormat { pub const ALL: [CopyFormat; 7]; pub fn label(self) -> &'static str }
pub struct ListingTheme { bg, fg, fg_dim, hair, accent, selection, hover, cursor_line, block_alt, highlight, highlight_locked, sticky_bg, addr, bytes, mnemonic, register, immediate, address, symbol, string, keyword, punct, comment, function, label, arrow, arrow_conditional, arrow_loop, arrow_active, bookmark, progress, font_family: FontFamily }
impl ListingTheme { pub fn dark()->Self; pub fn light()->Self; pub fn ida()->Self; pub fn color_for(&self, c: TokenClass)->Color32; pub fn font(&self, size: f32)->FontId }
impl Default for ListingTheme { dark() }
pub struct ListingEvents { cursor_moved: Option<usize>, selection_changed: bool, clicked: Option<usize>, double_clicked: Option<usize>, navigated: Option<u64>, follow_failed: Option<LinkTarget>, comment_edited: Option<CommentEdit>, symbol_renamed: Option<SymbolRename>, bookmark_toggled: Option<(u64,bool)>, find_requested: bool, find_next_requested: bool, copied: Option<CopyFormat>, context: Option<(usize, Pos2)> }
pub struct CommentEdit { pub line: usize, pub address: Option<u64>, pub text: String }
pub struct SymbolRename { pub symbol: SymbolId, pub address: Option<u64>, pub old: SmolStr, pub new: String }
```

- [ ] **Step 1: Тест** `theme_color_for_all_classes_nontransparent`, `config_default_sane` (`mnemonic_width>=4`, `comment_column>mnemonic_width`).
- [ ] **Step 2: Реализация, `cargo test`** → PASS
- [ ] **Step 3: Commit** `feat(listing): ListingSource, конфиг, темы, события`

---

### Task 3: `compose.rs`

**Interfaces (Produces):**
```rust
pub enum TokenRef { Mnemonic, Operand(usize), Comment }
pub struct TokenSpan { pub start: usize /*char idx*/, pub end: usize, pub byte_start: usize, pub byte_end: usize, pub token: TokenRef }
pub struct CodeText { pub text: String, pub spans: SmallVec<[TokenSpan; 16]>, pub comment_start: Option<usize> /*char idx*/ }
impl CodeText { pub fn clear(&mut self); pub fn span_at(&self, ch: usize) -> Option<&TokenSpan> /*partition_point*/; pub fn token<'l>(&self, line: &'l Line, r: TokenRef) -> Option<&'l Token> }
pub fn compose_code(line: &Line, cfg: &ListingConfig, out: &mut CodeText)
pub fn format_address(seg: &str, addr: u64, fmt: AddrFormat, out: &mut String)
pub fn format_bytes(bytes: &[u8], max: usize, out: &mut String)   // "48 83 EC 28", overflow → "48 83 … +"
```

Правила `compose_code`: mnemonic → текст, паддинг пробелами до `mnemonic_width` (минимум 1); operands подряд; comment: паддинг до `comment_column` (минимум 2), затем `"; "` + текст; для `LineKind::Comment` без мнемоники и operands — `"; "` + текст с колонки 0; `Separator` → `"; " + "-".repeat(60)`; `Blank` → пусто.

- [ ] **Step 1: Тесты**
```rust
#[test] fn compose_pads_mnemonic() { /* sub rsp → "sub     rsp" (8 колонок) */ }
#[test] fn compose_comment_column() { /* comment_start == Some(40); текст.chars().nth(40)==';' */ }
#[test] fn compose_long_operands_min_two_spaces() { /* operands длиннее 40 → между ними и ';' ровно 2 пробела */ }
#[test] fn span_at_finds_token() { /* char 8 → Operand(0) */ }
#[test] fn format_address_variants() { Compact "0x140001000"; SegOffset ".text:0000000140001000"; Suffix "140001000h" }
#[test] fn format_bytes_overflow() { 10 байт, max 8 → заканчивается на "+" и содержит 7 полных триплетов }
```
- [ ] **Step 2: Реализация, тесты** → PASS
- [ ] **Step 3: Commit** `feat(listing): compose — код-галлея с паддингом и спанами токенов`

---

### Task 4: `history.rs`, `bookmarks.rs`, `xref.rs`, `keymap.rs`

**Interfaces (Produces):**
```rust
pub struct Anchor { pub address: u64, pub viewport_offset: usize }
pub struct NavigationHistory { back: Vec<Anchor>, forward: Vec<Anchor>, cap: usize }
impl NavigationHistory { pub fn new(cap)->Self; pub fn push(&mut self, a: Anchor) /*clears forward, trims to cap*/; pub fn back(&mut self, current: Anchor)->Option<Anchor>; pub fn forward(&mut self, current: Anchor)->Option<Anchor>; pub fn can_back/can_forward(&self)->bool; pub fn clear(&mut self) }

pub struct BookmarkEntry { pub slot: Option<u8>, pub label: SmolStr }
pub struct Bookmarks { map: BTreeMap<u64, BookmarkEntry> }
impl Bookmarks { pub fn toggle(&mut self, addr: u64, label: &str)->bool /*true=added*/; pub fn contains(&self, addr)->bool; pub fn set_slot(&mut self, slot: u8, addr: u64, label: &str) /*снимает слот с другого адреса*/; pub fn slot(&self, slot: u8)->Option<u64>; pub fn remove(&mut self, addr)->bool; pub fn iter(&self)->impl Iterator<Item=(u64,&BookmarkEntry)>; pub fn len/is_empty }

pub fn assign_lanes(arrows: &[JumpArrow], max_lanes: usize) -> Vec<u8>
// жадно: сортировка по span asc, lane = минимальный индекс, где интервал [lo,hi] не пересекается с занятыми; переполнение → max_lanes-1

pub struct KeyMap { goto: KeyboardShortcut, goto_alt, follow, follow_alt, back, back_alt, history_back, history_forward, rename, comment, comment_alt, xrefs, toggle_highlight, find, find_next, select_all, copy, copy_as, bookmark_toggle, bookmark_list, up, down, page_up, page_down, home, end, doc_home, doc_end, scroll_up, scroll_down, font_reset }
impl Default for KeyMap { /* таблица из спецификации */ }
```

- [ ] **Step 1: Тесты**
```rust
history: push_then_back_returns_previous; back_pushes_current_to_forward; push_clears_forward; cap_trims_oldest.
bookmarks: toggle_twice_removes; set_slot_moves_between_addresses; iter_sorted_by_address.
xref: disjoint_share_lane_zero; nested_short_inside_long_gets_inner_lane (короткая=0, длинная=1); overflow_clamps_to_last_lane; empty_ok.
```
- [ ] **Step 2: Реализация** (lane-packing: `Vec<Vec<(usize,usize)>>` занятость, пересечение `a.lo <= b.hi && b.lo <= a.hi`) → PASS
- [ ] **Step 3: Commit** `feat(listing): история переходов, закладки, lane-packing стрелок, keymap`

---

### Task 5: `clipboard.rs`, `state.rs`

**Interfaces (Produces):**
```rust
pub fn render_copy(format: CopyFormat, lines: &[(Line, CodeText, String /*addr*/, String /*bytes*/)], out: &mut String)
// Line: "{addr}  {bytes:<W}  {code}" по строке; Address: адреса по строке; Bytes: hex через пробел, строки через \n;
// CArray: "0x48, 0x83, …" по 16 на строку; Code: code без паддинга комментария (trim_end); IdaLine: "{seg}:{addr}\t{bytes}\t{code}"; Assembly: code без комментария (до comment_start), trim.

pub struct Cursor { pub line: usize, pub address: Option<u64> }
pub struct CharSelection { pub line: usize, pub start: usize, pub end: usize /*char idx, start<=end*/ }
pub struct SymbolHighlight { pub hover: Option<u32>, pub locked: Option<u32> }  impl { pub fn active(&self)->Option<u32> /*locked.or(hover)*/ }
pub struct EditContext { pub line: usize, pub address: Option<u64>, pub role: EditableRole, pub symbol: Option<SymbolId>, pub old: SmolStr, pub buffer: String, pub focus_pending: bool }
pub enum ContextTarget { Token { line: usize, token: TokenRef }, Address(usize), Empty }
pub struct LineCache { pub first: usize, pub lines: Vec<Line>, pub codes: Vec<CodeText>, pub addrs: Vec<String>, pub bytes: Vec<String> }
impl LineCache { pub fn rebuild(&mut self, src: &dyn ListingSource, range: Range<usize>, cfg: &ListingConfig); pub fn get(&self, line: usize)->Option<(&Line,&CodeText,&str,&str)> }
pub struct ListingState { cursor, selection: MultiSelection, char_sel, highlight, history, bookmarks, editing, scroll_row: f32, top_address: Option<u64>, font_size: Option<f32>, hide_addr: bool, hide_bytes: bool, seen_version: u64, at_bottom: bool, last_line_count: usize, goto: Option<GotoPopup{buffer:String,error:Option<String>,focus_pending:bool}>, xref_popup: Option<XrefPopup{addr:u64, items:Vec<Xref>}>, bookmark_popup: bool, ctx_target: Option<ContextTarget>, pub(crate) cache: LineCache, pub(crate) arrows: Vec<JumpArrow>, pub(crate) lanes: Vec<u8> }
impl ListingState { pub fn new()->Self; pub fn scroll_to_line(&mut self, line) /*ставит pending*/; pub fn goto_address(&mut self, addr) /*pending*/; pub fn cursor_line(&self)->Option<usize>; pub fn is_selected(&self, line)->bool; pub fn set_cursor(&mut self, line, address); pub fn open_goto(&mut self) }
```

- [ ] **Step 1: Тесты render_copy** для каждого формата на 2 строках (используя `compose_code`).
- [ ] **Step 2: Реализация** → PASS
- [ ] **Step 3: Commit** `feat(listing): форматы копирования и ListingState`

---

### Task 6: `widget.rs` — рендер без интерактива

**Files:** `src/widget.rs`, `src/lib.rs` (export `listing`)

**Interfaces (Produces):**
```rust
pub fn listing(ui: &mut Ui, id: Id, source: &dyn ListingSource, cfg: &ListingConfig, theme: &ListingTheme, keymap: &KeyMap, state: &mut ListingState) -> ListingEvents
pub(crate) struct Geometry { outer: Rect, body: Rect, scroll: Rect, margin_w: f32, addr_x: f32, addr_w: f32, bytes_x: f32, bytes_w: f32, code_x: f32, row_h: f32, font: FontId, char_w: f32, need_bar: bool }
pub(crate) fn line_at_y(g: &Geometry, scroll_y: f32, y: f32) -> Option<usize>
pub(crate) fn row_y(g: &Geometry, scroll_y: f32, line: usize) -> f32
```

Алгоритм `listing()` (в порядке):
1. allocate outer (`Sense::click_and_drag`), фон `theme.bg`.
2. `effective_font_size = state.font_size.unwrap_or(cfg.font_size)`, `row_h = if cfg.row_h>0 {cfg.row_h} else {size+6}`; `char_w = painter.layout_no_wrap("M")` ширина.
3. version bump (`source.version() != state.seen_version`) → перенос курсора по адресу, `scroll_row` по `top_address`, схлопывание selection, сброс char_sel/editing.
4. pending `scroll_to` / `goto_address` из state.
5. wheel (Ctrl+wheel → font zoom при `cfg.font_zoom`, шаг 1px, диапазон 9..=24), clamp, auto_scroll_on_append, `visible_rows`.
6. `state.cache.rebuild(source, range, cfg)`; `top_address = cache первый с адресом`.
7. `state.arrows.clear(); source.line_arrows(range, &mut state.arrows); state.lanes = assign_lanes(...)`.
8. рисование строк: striping (чётность по `block_start`, считая от первой видимой — striping «скачет» при скролле, поэтому парность считаем по **абсолютному** числу block_start до range.first? нельзя без O(n). Решение: парность = `line.address.map(|a| (a >> 4) & 1)` — детерминированно по адресу, не по скроллу), cursor_line, selection, gutter mark, function header accent bar + underline, addr/bytes/code галлеи, highlight под токенами, char_sel rect.
9. sticky header (если `cfg.sticky_header` и `function_header_line(range.first)` < range.first): строка поверх body top с `sticky_bg` + hair снизу.
10. стрелки (`arrows::draw`) — Task 8.
11. скроллбар (копия из vtable с hover-expand).
12. progress bar внизу если `analysis_progress`.
13. input (Task 7) → events.

- [ ] **Step 1: Реализовать шаги 1–9, 11, 12.** Код-галлея: `LayoutJob` с секциями по спанам (`TextFormat { font_id, color: theme.color_for(class), underline: если function/label }`), `painter.layout_job(job)`; вертикально по `mesh_bounds.center().y`.
- [ ] **Step 2: `cargo clippy --workspace --all-targets -- -D warnings`** чист.
- [ ] **Step 3: Commit** `feat(listing): базовый рендер листинга — колонки, striping, sticky header, скроллбар`

---

### Task 7: `input.rs` — клики, выделение, клавиатура, hover-подсветка

**Interfaces (Produces):**
```rust
pub(crate) fn handle_pointer(ui, id, g: &Geometry, body_resp: &Response, source, cfg, state, events, scroll_y)
pub(crate) fn handle_keyboard(ui, id, g, source, cfg, keymap, state, events, page_rows, max_scroll_row)
pub(crate) fn hit_token(g, state, scroll_y, pos: Pos2, galleys: &[Arc<Galley>]) -> Option<(usize, TokenRef)>
pub(crate) fn move_cursor(state, cfg, line, address, extend: bool, page_rows, max_scroll_row, events)
```

- Клик по строке → `MultiSelection::single/toggle/range_to` (как vtable `handle_row_click`), курсор, `events.clicked`.
- Hover: `hit_token` → `state.highlight.hover = token.highlight_key`.
- Double-click → `events.double_clicked`; при `cfg.follow_on_double_click` и наличии link → `navigation::follow` (Task 9).
- Secondary click → `state.ctx_target`, `events.context`.
- Клавиатура: как vtable + `Ctrl+Home/End`, `Ctrl+↑/↓` scroll без курсора, `Shift+↑↓` extend. Шорткаты — через `ui.input_mut(|i| i.consume_shortcut(&keymap.x))`, **специфичные первыми** (`copy_as` до `copy`, `toggle_highlight` до `rename`…). Все буквенные хоткеи — только когда `state.editing.is_none() && state.goto.is_none()`.
- Char-selection: `body_resp.drag_started()` → `(line, CCursor)` через `galley.cursor_from_pos(pos - galley_pos)`; `dragged()` → end; `drag_stopped` с start!=end → `state.char_sel`; любой клик сбрасывает.

- [ ] **Step 1: Реализация + тест** (`tests/basic.rs`: headless `egui::Context::run` 3 кадра с fake-источником из 1000 строк; после кадра — `state.cache.lines.len() > 0`, `state.cache.lines.len() <= 100`).
- [ ] **Step 2: clippy чист → Commit** `feat(listing): ввод — выделение, курсор, клавиатура, hover-подсветка, char-selection`

---

### Task 8: `arrows.rs` — xref-стрелки

```rust
pub(crate) fn draw_arrows(painter: &Painter, g: &Geometry, scroll_y: f32, arrows: &[JumpArrow], lanes: &[u8], cursor_line: Option<usize>, theme: &ListingTheme, cfg: &ListingConfig)
```
Геометрия: lane `k` → `x = g.outer.left() + g.margin_w - 8.0 - (k as f32 + 0.5) * cfg.arrow_lane_w`. From-line: горизонталь от `x_text_edge-2` до `x`, вертикаль `x` от `y_from` до `y_to` (обрезка по body), у to-line горизонталь до `x_text_edge-2` + треугольник-наконечник 4×3 px. Цвет по kind; активная (cursor на from/to) — `arrow_active`, толщина 1.5, рисуется последней. Outside-of-view концы: вертикаль тянется до края body без стрелки.

- [ ] **Step 1: Реализация, визуальная проверка в демо (Task 11), clippy.**
- [ ] **Step 2: Commit** `feat(listing): xref-стрелки в margin с lane-packing и активной подсветкой`

---

### Task 9: `navigation` (в `input.rs`) + `popups.rs` — follow, история, goto, xrefs

```rust
pub(crate) fn follow(target: LinkTarget, source, state, cfg, events, page_rows) -> bool
pub(crate) fn navigate_to_line(state, line, address, page_rows, push_history: bool)
pub(crate) fn parse_goto(input: &str, source) -> Result<u64, String>   // "0x1000" | "1000h" | "1000" (hex) | "name" | "name+0x30" | "name-4"
pub(crate) fn show_goto_popup(ui, id, g, source, state, events, page_rows)
pub(crate) fn show_xref_popup(ui, id, g, state, events, page_rows)      // список; клик → navigate
pub(crate) fn show_bookmark_popup(ui, id, g, state, events, page_rows)
pub(crate) fn context_menu(ui, source, cfg, state, events)               // по state.ctx_target
pub(crate) fn copy_as_menu(...)
```
Поп-апы — `egui::Area` с `Order::Foreground`, fixed_pos = правый верх body + 8 px, `Frame::popup(ui.style())`. Esc закрывает. Goto: `TextEdit` с автофокусом, Enter → parse → `navigate_to_line(push_history=true)`, ошибка — красным под полем.

- [ ] **Step 1: Тест `parse_goto`** (hex-варианты, symbol, symbol+off, ошибка).
- [ ] **Step 2: Реализация, clippy → Commit** `feat(listing): переходы, история Alt+←/→, Ctrl+G, xrefs popup, контекстное меню`

---

### Task 10: `edit.rs` — комментарий + rename

```rust
pub(crate) fn begin_edit(state, cache_line: &Line, code: &CodeText, line: usize, role: EditableRole)
pub(crate) fn show_editor(ui, id, g, scroll_y, state, events, theme) // TextEdit поверх токена: x = code_x + pos_from_cursor(span.start).x, w = max(120, span width + 40)
```
Enter → `events.comment_edited` / `symbol_renamed` (old из токена), `state.editing = None`, `request_focus(id)`. Esc / lost_focus → отмена. Для comment без существующего токена (пустой) — редактор ставится на `comment_column`.

- [ ] **Step 1: Реализация, clippy → Commit** `feat(listing): инлайн-редактирование комментария и rename символа`

---

### Task 11: Копирование, закладки, `examples/demo.rs`

- `Ctrl+C` → `render_copy(cfg.default_copy, …)` для выделенных строк (или char_sel подстрока) → `ctx.copy_text`; `Ctrl+Shift+C` → `copy_as_menu`.
- `Ctrl+B` toggle (label = code text trimmed), `Ctrl+K` popup, слоты `Ctrl+Alt+N` / `Ctrl+N`. Закладка рисуется как ромб `theme.bookmark` в гаттере (левее адреса).
- Demo: `FakeDisasm` — генерирует 100k строк: функции по 20–120 инструкций, заголовок `sub_XXXX proc near`, блоки с `loc_XXXX:`, jcc/jmp внутри функции (→ `line_arrows`), `call sub_YYYY` (→ link + xrefs), строковые `lea rcx, aHello`, data-строки `db`, комментарии; `resolve_symbol` по имени; кнопка «streaming» добавляет 500 строк/кадр; toolbar: FPS, курсор, адрес, счётчик, тема-переключатель (dark/light/ida), чекбоксы hide addr/bytes, кнопка Goto. `install_system_fonts` как в vtree-demo.

- [ ] **Step 1: Реализация, `cargo run -p egui-listing --example listing-demo`** — визуальная проверка всех фич.
- [ ] **Step 2: Commit** `feat(listing): копирование в 7 форматах, закладки, демо fake-disasm 100k + streaming`

---

### Task 12: README, тесты, финальная проверка

- [ ] `egui-listing/README.md` в стиле vtable (Features → Quick start → Config → Hotkeys → Events → Performance → Non-goals).
- [ ] `tests/basic.rs`: пустой источник не паникует; 1M строк — `cache.lines.len() < 200`; version bump переносит курсор по адресу; `render_copy` форматы.
- [ ] `cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
- [ ] Обновить `docs/PORTING-PLAN.md` (раздел «egui-listing») и корневой README если есть.
- [ ] Commit `docs(listing): README, headless-тесты, обновление плана порта`.

## Self-review

- Spec coverage: колонки (T3/T6), стрелки (T4/T8), selection 2 режима (T7), copy 7 форматов (T5/T11), editing (T10), навигация+история+goto (T9), контекстное меню (T9), хоткеи (T4/T7), закладки (T11), streaming (T6), highlight (T7), sticky/progress/zoom/auto-scroll (T6), gutter marks (T6), демо (T11), README (T12). Non-goals задокументированы в спеке.
- Types: `CodeText`, `TokenRef`, `TokenSpan` — определены в T3 и используются T5–T10 под теми же именами; `Geometry` — T6, используется T7–T10.
