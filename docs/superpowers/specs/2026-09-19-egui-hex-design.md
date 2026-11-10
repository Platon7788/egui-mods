# egui-hex — дизайн

Дата: 2026-09-19. Пункт 4 исходного плана портирования (удалён). Источник идей —
`Dear-imgui-custom-mod/crate/src/hex_viewer` (модель, не код). Потребитель № 1 —
панель Hex в VectRE; далее — просмотр памяти процесса (стриминговый источник с
дырками) и редактор патчей.

## 1. Цели и границы

**Цели.** Hex-просмотр/правка уровня ImHex/010/HxD для egui 0.36: три колонки
`адрес │ данные │ текст`, цветные слои (категории байтов, регионы потребителя,
автодетект строк/указателей/энтропии, патчи, совпадения поиска), overview-полоса
всего источника, инспектор данных, goto/поиск с масками, выделение и 8 форматов
копирования, правка поверх (overwrite) с undo/redo и оверлеем патчей, история
переходов, закладки. Источники до 2⁶⁴ байт без потери точности прокрутки.

**Не цели (v1, задокументированные решения).** Вставка/удаление байтов
(меняют смещения — для RE-инструмента не нужны); правка в режимах радикса/юнита
кроме `Hex/u8` и в текстовой колонке при `Utf8/Utf16Le`; фоновые потоки внутри
виджета (длительные операции — детерминированные state-machine с бюджетом,
потребитель может крутить их на своём потоке); регулярные выражения в поиске.

**Принципы.** Источник **только для чтения** — виджет не пишет в данные,
патчи живут в оверлее и забираются потребителем. Ни одной раскладки текста в
стабильном кадре: таблица галлей по тексту ячейки + `TextShape::override_text_color`.
Всё, что дороже O(видимое окно), — инкрементально с бюджетом мс/кадр.
Крейт не знает потребителя: цвета/шрифты — `HexTheme`, семантика — хук `HexView`.

## 2. Публичный API

### 2.1. Источник

```rust
pub trait HexSource {
    /// Длина в байтах (u64: стриминговые/виртуальные источники).
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool { self.len() == 0 }
    /// Адрес байта со смещением 0 (VA/RVA/0 для файла).
    fn base(&self) -> u64 { 0 }
    /// Прочитать `out.len()` байт со смещения `offset`. Возвращает число
    /// **ведущих** прочитанных байт; меньше запрошенного — дальше дырка
    /// (unmapped) или конец. Виджет продолжит чтение с `offset + n + 1`,
    /// а непрочитанные байты покажет как `??`.
    fn read(&self, offset: u64, out: &mut [u8]) -> usize;
    /// Растёт при изменении содержимого (живая память). Виджет сбрасывает
    /// кэши окна/overview/детекта и перечитывает.
    fn version(&self) -> u64 { 0 }
}
impl HexSource for [u8]; impl HexSource for Vec<u8>;
impl<T: HexSource + ?Sized> HexSource for &T | Box<T> | Arc<T>;
/// Срез с базовым адресом и версией.
pub struct BytesSource { pub bytes: Arc<[u8]>, pub base: u64, pub version: u64 }
```

Адреса в API — **абсолютные** (`base + offset`); смещения — только внутри.

### 2.2. Регионы (потребитель → виджет)

```rust
pub struct RegionId(u32);
pub enum RegionKind { Section, Function, String, Struct, Field, Import, Export, Data, Custom(u8) }
pub struct Region { pub start: u64, pub end: u64 /* искл., адреса */, pub color: Color32,
                    pub label: SmolStr, pub layer: u8, pub kind: RegionKind }
pub struct HexRegions { .. }  // add(Region) -> RegionId; extend; clear; get; iter; len;
                              // version(); at(addr) -> Option<RegionId> (верхний слой);
                              // stack_at(addr, &mut SmallVec<[RegionId; 4]>);
                              // next_boundary(addr) / prev_boundary(addr) -> Option<u64>
```

Слои: больший `layer` рисуется поверх (секция 0 ⊃ функция 1 ⊃ строка 2). Внутри
слоя регионы не пересекаются — при пересечении побеждает раньший по `start`
(решение). Индекс строится лениво при первом запросе после изменения: на слой —
отсортированные `starts`/`ends` + `partition_point`; запрос строки —
O(слои × (log n + k)). `version` растёт при каждой мутации — ключ кэшей.

### 2.3. Патчи и undo

```rust
pub struct Patches { .. }  // get(off) -> Option<u8>; is_patched(off); len; is_empty; version();
                           // iter() -> (offset, orig, new); runs() -> Vec<PatchRun{offset, bytes}>;
                           // apply_to(buf, buf_offset); clear()
pub struct PatchRun { pub offset: u64, pub bytes: Vec<u8> }
pub struct Edit { pub offset: u64, pub old: SmallVec<[u8; 8]>, pub new: SmallVec<[u8; 8]>, pub kind: EditKind }
pub enum EditKind { Hex, Text, Paste, Revert, Api }   // разные природы не склеиваются
pub struct UndoStack { .. }  // push(Edit, now: f64) с коалесценцией; undo()/redo() -> Option<&Edit>;
                             // can_undo/can_redo; clear; break_coalescing; cap()/set_cap()
                             // (глубина — из `HexConfig::undo_depth`, применяется каждый кадр)
```

Правка = `patches.set(off, orig, new)` (при `new == orig` запись удаляется —
байт «непатчен»). Коалесценция: правка со смещением `last.offset + last.len`,
той же природы (hex/текст/вставка) и в пределах 1 с — дописывается в последний
`Edit`. `Backspace`/`Delete` — откат байта к оригиналу (тоже `Edit`).

### 2.4. Хуки потребителя

```rust
pub trait HexView {
    fn hint(&self, addr: u64, byte: Option<u8>, out: &mut Hint) -> bool { false }
    /// `module+off`/имя вместо hex-адреса строки. `true` — записано.
    fn format_address(&self, addr: u64, out: &mut String) -> bool { false }
    /// Значение под курсором похоже на указатель → имя (инспектор, детект).
    fn resolve_pointer(&self, value: u64) -> Option<SmolStr> { None }
    /// Кандидат-указатель для детекта. По умолчанию — внутри `[base, base+len)`.
    fn is_pointer_candidate(&self, value: u64, source_range: Range<u64>) -> bool
    /// Имя → адрес для goto.
    fn resolve_symbol(&self, name: &str) -> Option<u64> { None }
}
pub struct NoView;
```

### 2.5. Виджеты

```rust
pub fn hex_view(ui: &mut Ui, id: Id, source: &dyn HexSource, regions: &HexRegions,
                cfg: &HexConfig, theme: &HexTheme, keymap: &KeyMap,
                state: &mut HexState, view: &dyn HexView) -> HexEvents;
/// Инспектор — отдельный виджет на том же состоянии (курсор/выделение).
pub fn hex_inspector(ui: &mut Ui, id: Id, source: &dyn HexSource, cfg: &HexConfig,
                     theme: &HexTheme, state: &mut HexState, view: &dyn HexView) -> InspectorEvents;
```

### 2.6. Конфигурация

```rust
pub enum BytesPerRow { Auto, Fixed(u16) }     // Fixed: unit..=256, кратно unit
pub enum Radix { Hex, Dec, Oct, Bin }
pub enum Unit { U8, U16, U32, U64 }
pub enum Endian { Little, Big }
pub enum TextEncoding { Ascii, Latin1, Utf8, Utf16Le }
pub enum AddressWidth { Auto, Digits(u8) }    // Auto: по max-адресу, минимум 8
pub enum EditMode { ReadOnly, Explicit, Direct }
pub enum RegionStyle { Band, Ink, Both }
pub enum OverviewMode { Off, Regions, Entropy, Both }
pub enum CopyFormat { HexSpaced, HexCompact, CArray, RustArray, PythonBytes, Base64, Text, HexDump }
pub struct DetectConfig { strings: bool(true), min_string_len: u8(5), utf16: bool(true),
                          pointers: bool(true), pointer_size: u8(8), pointer_align: u8(4),
                          entropy: bool(false) }
pub struct SearchConfig { max_results: usize(100_000), budget_ms: f32(4.0), chunk: usize(256 KiB) }
pub struct HexConfig {
    bytes_per_row: BytesPerRow(Auto), group_bytes: u8(4), radix(Hex), unit(U8), endian(Little),
    text_column: bool(true), text_align: TextAlign(Right), text_encoding(Ascii),
    uppercase: bool(true), address_width(Auto), snap_scroll: bool(true),
    header: bool, labels: ColumnLabels { address: SmolStr, text: SmolStr } (русские по умолчанию,
    `ColumnLabels::english()` — английские), dividers: bool, group_dividers: bool,
    categories: bool(true), dim_zeros: bool(true), regions: RegionStyle(Band),
    detect: DetectConfig, edit: EditMode(ReadOnly), overview: OverviewMode(Regions),
    overview_width: f32(28), search: SearchConfig, font_size: f32(13), font_zoom: bool(true),
    auto_focus: bool(true), smooth_scroll: bool(true), flash_on_goto: bool(true),
    gutter: bool(true) /* закладки + энтропия */, link_columns: bool(true) /* hover/курсор в обеих */,
    highlight_selection: bool(true) /* вхождения выделения (≤ 64 байт) в окне */,
    copy_format: CopyFormat(HexSpaced), enter_follows_pointer: bool(true), undo_depth: usize(256),
}
```

### 2.7. Тема

`HexTheme { bg, fg, fg_dim, hair, accent, header_bg, header_fg, addr, selection,
overlay: OverlaySkin (панели goto/поиска/закладок и предупреждение подсказки — цвета
не зависят от `egui::Visuals` потребителя; ранее `overlay_bg`, `overlay_fg`, `tooltip_warning`),
selection_outline, cursor, cursor_inactive, hover, cat_zero, cat_control,
cat_printable, cat_high, cat_ff, text, text_dot, patched, search, search_current,
hole, region_alpha: u8, detect_string, detect_pointer, entropy_low, entropy_mid,
entropy_high, bookmark, overview_bg, overview_viewport, flash, font_family:
FontFamily, font_ui: FontId }` + `dark()` (по умолчанию), `light()`.

### 2.8. Состояние, события, карта клавиш

```rust
pub struct HexState { .. }
impl HexState {
    // Состояние работает со СМЕЩЕНИЯМИ (суффикс `_offset(s)`): адрес = `source.base() + offset`.
    // Адреса — в событиях (`HexEvents`) и в хуках `HexView`.
    pub fn goto_offset(&mut self, offset: u64);           // курсор + история + скролл + flash
    pub fn scroll_to_offset(&mut self, offset: u64, align: ScrollAlign /* Top|Center|Nearest */);
    pub fn set_cursor_offset(&mut self, offset: u64); pub fn cursor_offset(&self) -> u64;
    pub fn select_offsets(&mut self, range: Range<u64>); pub fn selection_offsets(&self) -> Option<Range<u64>>;
    pub fn clear_selection(&mut self); pub fn column(&self) -> Column; pub fn is_editing(&self) -> bool;
    pub fn viewport_offsets(&self) -> Option<Range<u64>>; // смещения видимых строк
    pub fn request_goto(&mut self); pub fn request_search(&mut self, query: Option<&str>);
    pub fn find(&mut self, query: SearchQuery, source_len: u64, cfg: &HexConfig);
    pub fn search(&self) -> &SearchState; pub fn clear_search(&mut self);
    pub fn undo(&mut self, source: &dyn HexSource) -> bool;   // источник нужен для оригиналов
    pub fn redo(&mut self, source: &dyn HexSource) -> bool;
    pub fn write_byte(&mut self, source, offset, value, now) -> bool;   // программная правка
    pub fn write_bytes(&mut self, source, offset, bytes, now) -> bool;
    pub fn byte_at(&self, source, offset) -> Option<u8>;
    pub fn patches(&self) -> &Patches; pub fn take_patches(&mut self) -> Patches; pub fn clear_patches(&mut self);
    pub fn undo_stack(&self) -> &UndoStack;
    pub fn read_patched(&self, source: &dyn HexSource, offset: u64, out: &mut [u8]) -> usize;
    pub fn bookmarks_mut(&mut self) -> &mut Bookmarks; pub fn bookmarks(&self) -> &Bookmarks;
    pub fn history(&self) -> &NavigationHistory;
    pub fn set_font_size(&mut self, px: Option<f32>); pub fn font_size(&self) -> Option<f32>;
    pub fn scroll_row(&self) -> f64; pub fn overview_progress(&self) -> f32;
    pub fn overlay_open(&self) -> bool; pub fn close_overlays(&mut self);
    pub fn inspector_endian(&self, cfg: &HexConfig) -> Endian; pub fn set_inspector_endian(&mut self, e: Option<Endian>);
}
pub enum Column { Data, Text }
pub enum HexTarget { Byte { addr: u64, region: Option<RegionId> }, Address(u64), Overview(u64), Header, Empty }
pub struct HexEvents {
    cursor_moved: Option<u64>, selection_changed: bool, patches_changed: bool,
    activated: Option<u64> /* Enter */, double_clicked: Option<(u64, Column)>,
    hovered: Option<u64>, context: Option<(HexTarget, Pos2)>, follow: Option<u64> /* указатель */,
    goto_out_of_range: Option<u64>, navigated: Option<u64>, viewport_changed: bool,
    search_finished: bool, copied: bool, bookmarks_changed: bool, shown_rows: usize,
}
pub struct InspectorEvents { follow: Option<u64>, copied: bool }
pub struct KeyMap { left, right, up, down, page_up, page_down, home, end, doc_start, doc_end,
    select_all, copy, copy_as, paste, goto, find, find_next, find_prev, undo, redo, redo_alt,
    history_back, history_forward, edit /* F2 */, activate /* Enter */, switch_column /* Tab */,
    revert /* Backspace */, revert_alt /* Delete */, bookmark_toggle /* Ctrl+B */,
    bookmark_list /* Ctrl+K */, bookmark_slot_goto: Modifiers /* Ctrl+1..9 */,
    bookmark_slot_set: Modifiers /* Ctrl+Shift+1..9 */, next_region /* Alt+↓ */,
    prev_region /* Alt+↑ */, cancel /* Esc */, font_reset /* Ctrl+0 */ }
```

`NavigationHistory`/`Anchor` и `Bookmarks`/`BookmarkEntry` переезжают из
`egui-listing` в `egui-mods-core` (второй потребитель); `egui-listing`
реэкспортирует их по прежним путям — API потребителя не меняется.

## 3. Модель кадра

Порядок в `hex_view` (сверху вниз, как алгоритм кадра):

0. **Площадь.** `allocate_space` + `interact(rect, id, click_and_drag)` под нашим `id`
   (dead-man switch фокуса). Фон.
1. **Шрифт/геометрия.** Ctrl+wheel → `state.font_size` (9..24). `Geometry`: `char_w` из
   галлеи `"0"`, `row_h = font_h + 2`, колонки (§4), `rows_fitting`, `bpr` (Auto — §4.2).
2. **Версия источника.** Смена `source.version()` — сброс окна/детекта/overview-энтропии,
   курсор/выделение остаются (адреса стабильны).
3. **Отложенный переход** (`pending`): goto/scroll_to/search-hit → `scroll_row`
   (с анимацией при `smooth_scroll`), flash-диапазон, история.
4. **Колесо.** `smooth_scroll_delta.y / row_h` → `scroll_row: f64`; Shift+wheel — нет
   горизонтали (ширина всегда помещается или `bpr` Auto). Overlay блокирует.
5. **Диапазон.** `total_rows = ceil(len / bpr)` (u64), `scroll_row` clamp, `first = floor`,
   `frac`, `visible_rows(frac·row_h, body_h, row_h, ...)` из core → `[first, last)`.
6. **Окно данных** (`window.rs`): один `read` на окно `[first·bpr − margin, last·bpr + margin)`
   (margin 64 байт для детекта) в `Vec<u8>` scratch, дырки — циклом «`n` меньше — сдвиг на
   `n+1`», битовая маска `valid`; поверх — `patches.range(...)`. Кэш по ключу
   `(first, last, bpr, source.version, patches.version)` — при простом кадре не читаем.
7. **Детект** (`detect.rs`) на окне с margin: строки ASCII/UTF-16LE (≥ `min_string_len`),
   указатели (значения `pointer_size` по `pointer_align`, фильтр `is_pointer_candidate`),
   энтропия строки (Шеннон по 64-байтному окну от начала строки). Кэш тем же ключом + cfg.
8. **Стили** (`style.rs`): на каждый байт окна — `CellStyle { fg, bg, flags }`
   (порядок §5). Совпадения поиска — `partition_point` по отсортированным результатам;
   вхождения выделения (≤ 64 байт) — скан окна.
9. **Ввод мышью** (`input.rs`): hit-test → `Hit { offset, column, nibble_hi, row }`;
   hover; клик/Shift/drag — курсор и выделение (якорь); двойной клик — регион/группа/строка
   или вход в правку; ПКМ — `context`; заголовок/гаттер/overview.
10. **Отрисовка** (`render.rs`): run-фоны, полосы регионов (скруглённые торцы на границах
    региона), контур выделения, текст ячеек из таблицы галлей (`glyphs.rs`), заголовок
    (sticky), разделители, гаттер (закладки, энтропия), flash, overview (`overview.rs`),
    скроллбар в своей полоске.
11. **Клавиатура** при `has_focus(id)`; `set_focus_lock_filter` (стрелки, Esc, Tab).
12. **Overlays** (`popups.rs`): goto, поиск, copy-as, закладки; тултип (`view.hint` +
    стандартные строки: адрес, значение hex/dec/bin, категория, регион(ы), детект).
13. **Задачи с бюджетом**: `search.step(budget)`, `overview.step(budget)` → `request_repaint`
    пока не завершены.
14. **События**: `viewport_changed` по сравнению `first/last/bpr` с прошлым кадром.

## 4. Геометрия

### 4.1. Колонки

`[гаттер 10] │ адрес (digits·char_w + 2·pad) │ данные │ [текст] │ [overview] │ скроллбар 10`.
`pad = 6 px`. Заголовок — `row_h` сверху (sticky). Разделители — `hair` с альфой 0.4 по
центру зазоров.

Ширина ячейки данных в символах `cell_chars(radix, unit)`:

| | u8 | u16 | u32 | u64 |
|---|---|---|---|---|
| Hex | 2 | 4 | 8 | 16 |
| Dec | 3 | 5 | 10 | 20 |
| Oct | 3 | 6 | 11 | 22 |
| Bin | 8 | 16 | 32 | 64 |

`cells = bpr / unit_bytes`; между ячейками 1 символ; после каждых `group_cells =
max(1, group_bytes / unit_bytes)` ячеек — ещё 1 символ. `x(i) = data_x + i·cell_px +
(i / group_cells)·char_w`, `cell_px = (cell_chars + 1)·char_w`. Текстовая колонка — `bpr` ячеек по
`char_w`; при `TextAlign::Right` (по умолчанию) прижата к правому краю области строк с отступом
в символ, но не левее «естественной» позиции (через 2 символа после данных) — на узком окне
колонки не налезают. Overview — справа,
`overview_width`, отделена `hair`.

### 4.2. `BytesPerRow::Auto`

Максимальное `bpr`, кратное `max(group_bytes, unit_bytes)`, при котором `data_w + text_w`
помещается в доступную ширину; минимум `unit_bytes`, максимум 256. Пересчитывается при
смене ширины/шрифта/cfg; `scroll_row` при смене `bpr` пересчитывается так, чтобы верхний
адрес окна сохранился.

### 4.3. Hit-test

Обратная формула: `g = floor(rel / group_px)`, `within = rel − g·group_px`,
`i = g·group_cells + min(floor(within / cell_px), group_cells − 1)`; в зазоре — ближайшая
ячейка. Нибл: `within_cell < cell_px/2` (только `Hex/u8`). Строка: `first + floor((y −
body.top + frac·row_h) / row_h)`. Тест обратимости: для всех `bpr ∈ {1,4,8,16,24,32,64}`,
`group ∈ {1,2,4,8}`, радикс/юнит — `cell_at(center(cell_rect(i))) == i`.

Гранулярность курсора — байт; в режимах `unit > U8` курсор и выделение — по юниту.

## 5. Слои стилей (порядок применения)

1. `fg = categories ? palette[byte] : theme.fg`; `00` при `dim_zeros` — `cat_zero`.
   Текстовая колонка: печатный — `text`, иначе `text_dot` и символ `.`.
2. Регион (верхний слой в точке): `Band` → `bg = color·region_alpha`; `Ink` → `fg = color`;
   `Both`. Полоса на границе региона получает скруглённый торец.
3. Детект: строка → `fg = detect_string` (обе колонки); указатель → `fg = detect_pointer` +
   флаг подчёркивания (юнит целиком).
4. Совпадение поиска → `bg = search`; текущее → `search_current`.
5. Патч → `fg = patched` + подчёркивание.
6. Дырка → текст `??`/`?`, `fg = hole`.
7. Вхождения выделения (`highlight_selection`) → `bg = accent·0.18`.
8. Выделение → `bg = selection` (поверх, смешение); контур `selection_outline` по
   ортогональному полигону (§6.2).
9. Курсор → `bg = cursor` в активной колонке, `cursor_inactive` — в другой (`link_columns`);
   hover → `hover` в обеих.
10. Правка: активная ячейка — рамка `accent`, введённый нибл — `accent`, второй — `_`.

Палитра категорий: 256 записей, пересобирается при смене темы/cfg (fingerprint).

## 6. Отрисовка

### 6.1. Текст

`GlyphCache`: `HashMap<CellKey, Arc<Galley>>` (foldhash), `CellKey = { len: u8, bytes: [u8; 23] }`,
цвет — `Color32::PLACEHOLDER`, в `TextShape` — `override_text_color = Some(fg)`. Ключ кэша
дополнительно — fingerprint шрифта (размер, семейство); при смене — очистка. Лимит 16 384
записей; при превышении — удаление записей, не использованных > 60 кадров. В режиме
`Hex/u8` таблица заполняется 256 + 256 записями и стабильный кадр не раскладывает ни
одной галлеи (тест со счётчиком).

Фоны одной строки объединяются в run-прямоугольники (равный `bg` у соседних ячеек — один
`rect`, включая зазор), поэтому число фигур на строку ~ число переходов цвета, а не ячеек.

### 6.2. Выделение

Диапазон `[lo, hi)` по видимым строкам → полигон: одна строка — прямоугольник; две строки
с непересекающимися колонками — два прямоугольника; иначе — 8-вершинный ортогональный
контур (верх первой строки от `x(a0)`, правая кромка, низ последней до `x(b1)`, левая
кромка). Заливка — run-фоны; контур — `closed_line` со `selection_outline`. Отдельно для
данных и для текста.

### 6.3. Overview

Полоса `overview_width` px: `buckets = высота полосы` (1 px = bucket), bucket покрывает
`ceil(len / buckets)` байт. Цвет = смесь `Regions` (взвешенная по покрытию, разворачивается
проходом по регионам: O(регионы + buckets)) и/или `Entropy` (выборка до 4 КиБ с начала
bucket'а, градиент `entropy_low → mid → high`), считается инкрементально по бюджету
`budget_ms` (энтропия) — прогресс виден как дозаполнение сверху вниз. Индикатор viewport —
`overview_viewport` с рамкой `accent`; результаты поиска — тики `search`; закладки — тики
`bookmark`. Клик/drag — `scroll_row` так, чтобы bucket был по центру; hover — тултип с
адресом. Кэш по ключу `(len, regions.version, height, mode, source.version)`; результаты
поиска накладываются без пересчёта. Рисуется одним `Mesh`.

### 6.4. Заголовок, гаттер, скроллбар, flash

Заголовок: подписи из `cfg.labels` (по умолчанию «Адрес» / «Текст», `ColumnLabels::english()`
— английские) по центру своих колонок, смещения ячеек `00 01 …` (первый байт юнита); sticky,
фон `header_bg`, линия `hair`. Гаттер: закладка —
треугольник `bookmark` 6 px; энтропия — полоса 3 px градиентом. Скроллбар — как в листинге
(полоска справа, thumb ≥ 24 px, drag, клик по треку — страница; положение из `scroll_row /
max_scroll_row` в f64). Flash цели goto — заливка `flash` с ease-out 0.6 с.

## 7. Ввод

**Мышь.** Клик — курсор, якорь, снятие выделения; Shift+клик — выделение от якоря;
drag — выделение (якорь = press_origin); двойной клик по региону — выделить регион, по
данным без региона — группу (`group_bytes`), по адресу — строку; тройной клик — строка;
двойной клик при `Explicit` — вход в правку (если `edit != ReadOnly`), Ctrl+двойной — регион.
ПКМ — `context`. Колесо — прокрутка; Ctrl+wheel — масштаб. Клик по адресу — курсор в
начало строки, двойной — копирование адреса + flash. Overview — §6.3. Заголовок —
`context(Header)`.

**Клавиатура** (`KeyMap`): стрелки/PgUp/PgDn/Home/End/Ctrl+Home/End с Shift-расширением
от якоря; Ctrl+A; Ctrl+C (формат `cfg.copy_format`), Ctrl+Shift+C — меню формата;
Ctrl+V — вставка поверх с курсора (hex-текст → байты, иначе текст по кодировке;
только при `edit != ReadOnly`); Ctrl+G; Ctrl+F/F3/Shift+F3; Ctrl+Z/Y; Alt+←/→; F2 —
правка; Enter — `activated` + переход по указателю при `enter_follows_pointer` и
детекте; Tab — колонка; Backspace/Delete — откат байта; Ctrl+B/Ctrl+K/Ctrl+1..9;
Alt+↑/↓ — граница региона; Esc — правка → overlay → выделение.

**Правка.** `Explicit`: вход F2/двойной клик, курсор мигает (1 Гц), Esc — выход.
`Direct`: любой hex-символ/печатный символ сразу правит. Данные: два нибла → байт, курсор
→ следующий; уход с байта с одним ниблом — commit верхнего нибла (как HxD). Текст: символ
→ байт (ASCII/Latin-1), курсор → следующий. Все правки — через `Patches` + `UndoStack`;
источник не трогаем; `patches_changed`.

## 8. Поиск

```rust
pub enum SearchQuery { Hex(String), Text { text: String, encoding: TextEncoding, ignore_case: bool },
                       Integer { value: i128, width: u8, endian: Endian } }
pub struct Pattern { bytes: Vec<u8>, mask: Vec<u8> }   // 0xFF точно, 0x00 любой, 0xF0/0x0F нибл, 0xDF без регистра (буквы)
pub struct SearchJob { .. }  // new(pattern, len, cap, chunk_size); step(source, patches, budget) -> bool;
                             // progress(); results(); total(); take_results()
pub struct SearchState { query, pattern, results: Vec<u64> /* отсорт., ≤ cap */, total: u64,
                         current: Option<usize>, job: Option<SearchJob>, error: Option<String> }
                         // running() и progress() — методы поверх `job`
```

Разбор hex: токены `4D`, `??`, `?`, `4?`, `?D`, пробелы/запятые/`0x` игнорируются.
Матчинг по чанкам `chunk` байт + перекрытие `pattern.len − 1`, патчи накладываются на чанк.
Пропуск по первому точному байту (`position`), затем побайтовое сравнение с маской.
Совпадения перекрывающиеся (шаг 1). Результаты — отсортированы по построению; при `cap`
— дальше только счётчик `total`. F3 — ближайшее ≥ cursor+1, Shift+F3 — < cursor;
переход — `goto` без истории-дубликатов + выделение совпадения. Overlay поиска: поле,
режим (Hex/Text/Int), кодировка, регистр, endian/ширина, счётчик `k / total`,
прогресс-полоса, ↑↓, «×». Enter — запуск/следующее.

## 9. Инспектор

Читает до 16 байт с курсора (с патчами). Секции по порядку: целые (`u8/i8` — вместе с `bin`
в той же строке, затем `u16/i16`, `u32/i32`, `u64/i64`; dec + hex, переключатель LE/BE),
`f32`/`f64` (компактная запись, экспоненциальная вне `1e-6..1e12`), символы (ASCII, UTF-8,
UTF-16LE), указатель (`pointer_size`; `view.resolve_pointer` → имя; кнопка «→» → `follow`),
RVA→VA (`base + u32`), время (`unix32`, `unix64`, `FILETIME` — UTC, `YYYY-MM-DD HH:MM:SS`;
без зависимостей — свой civil-from-days), GUID, LEB128 (u/s). Клик по
значению — копирование (`copied`). При непустом выделении — секция «Выделение»: адреса,
длина, сумма, CRC32, энтропия (до 1 МиБ, кэш по `(range, versions)`). Виджет собран из
стандартных egui-виджетов (`Grid`, `Label`, `SelectableLabel`) в цветах темы —
это не горячий путь.

## 10. Производительность

- Стабильный кадр (`Hex/u8`, 64×32): 0 раскладок текста, ≤ 1 `read` окна (кэш), фигур ≈
  ячейки + переходы фона; 1 000 строк источника = 100 МБ — без разницы.
- Скролл/goto по источнику 2⁴⁰ байт — точность f64 по строкам, тест.
- Поиск: ≥ 200 МБ/с на `Vec<u8>` в release (бенч `#[ignore]`), бюджет 4 мс/кадр —
  UI не замирает; overview энтропии 1 ГиБ — ≤ 2 с суммарного бюджета.
- Регионы: 100 000 строк-регионов — окно за O(слои × (log n + k)); overview O(n + b).
- Аллокации на кадр: только при росте scratch/кэшей.

## 11. Тесты

Unit (`src`): `Patches` (set/revert/runs/apply), `UndoStack` (коалесценция по времени и
смежности, cap), `Pattern` (разбор масок/нибл/регистр, ошибки), `HexRegions` (индекс,
вложенность, границы), `detect` (строки/UTF-16/указатели/энтропия на синтетике),
`cell_chars`, инспектор (LE/BE, время, GUID, LEB128), `civil_from_days`, `crc32`.

Интеграционные (headless `Context::run_ui`, `Rig` с часами и клавиатурой, `shapes`):
1. Обратимость hit-test↔геометрии по сетке параметров (§4.3).
2. Рисуется только видимое; ничего за `rect`; скроллбар не над текстом; заголовок sticky.
3. Источник 2⁴⁰ байт: `goto` в конец, `viewport()` точный, скролл колесом с конца.
4. Стабильный кадр без раскладок (счётчик в `GlyphCache`); смена шрифта — очистка.
5. Выделение: drag, Shift+стрелки, Ctrl+A, двойной клик по региону/группе; контур
   присутствует; `selection_changed`.
6. Правка: `Explicit` не правит без входа; F2 → ниблы → патч → `patches_changed`;
   уход с одним ниблом — верхний нибл; Backspace — откат; undo/redo; коалесценция;
   `Direct`; `ReadOnly`; текстовая колонка; вставка hex/текста.
7. Поиск: hex-маски, текст (регистр), UTF-16LE, целое LE/BE, cap+total, F3/Shift+F3,
   подсветка совпадений в окне, дозаполнение по бюджету (несколько `step`), результаты
   с учётом патчей.
8. Регионы: верхний слой, полосы с торцами, hover-хинт, Alt+↑/↓, `Band/Ink`.
9. Детект: строка через границу окна (margin), указатель по хуку, энтропия в гаттере.
10. Overview: цвета bucket'ов по регионам, клик — навигация, индикатор viewport,
    инкрементальная энтропия.
11. Дырки: источник с unmapped-страницей — `??`, курсор/копирование не паникуют.
12. Инспектор: значения по известным байтам, LE/BE, указатель → `follow`.
13. Закладки: toggle/слоты/список; история Alt+←/→ восстанавливает viewport_offset.
14. `Auto` bpr: кратность группе, пересчёт при ширине, сохранение верхнего адреса.
15. Радиксы/юниты: ширины и hit-test, курсор по юниту, правка запрещена.
16. Вырожденные: пустой источник, 1 байт, крошечный rect, bpr=1/256, `text_column=false`,
    `overview=Off`, смена `source.version`.
17. Демо: `cargo run -p egui-hex --example hex-demo --release` — вкладки «Образ» (4 МиБ
    PE-подобный синтетик: секции/функции/строки/импорты как регионы, указатели) и
    «Память» (виртуальный 1 ТиБ источник с дырками); скриншот-режим `HEX_DEMO_SHOT`.

## 12. Файлы

```
egui-hex/Cargo.toml, README.md, CHANGELOG.md
src/lib.rs        — модули и реэкспорты
src/source.rs     — HexSource + impls + BytesSource
src/regions.rs    — Region/HexRegions/индекс
src/patches.rs    — Patches/PatchRun
src/undo.rs       — Edit/UndoStack
src/config.rs     — конфиг и перечисления, cell_chars
src/theme.rs      — HexTheme dark/light, палитра категорий
src/keymap.rs     — KeyMap
src/events.rs     — HexEvents/HexTarget/Hint/InspectorEvents
src/view.rs       — HexView/NoView
src/state.rs      — HexState, кэши, публичные методы
src/layout.rs     — Geometry, колонки, Auto bpr, hit-test
src/window.rs     — чтение окна + дырки + патчи (FrameWindow)
src/detect.rs     — строки/указатели/энтропия
src/style.rs      — CellStyle, пайплайн слоёв
src/glyphs.rs     — GlyphCache
src/render.rs     — строки/заголовок/разделители/гаттер/выделение/скроллбар/flash
src/overview.rs   — OverviewCache + отрисовка + ввод
src/search.rs     — SearchQuery/Pattern/SearchJob/SearchState
src/clipboard.rs  — форматы копирования, разбор вставки
src/inspector.rs  — hex_inspector + декодеры
src/input.rs      — мышь + клавиатура + правка
src/popups.rs     — goto/поиск/copy-as/закладки/тултип
src/widget.rs     — hex_view (алгоритм кадра)
examples/demo.rs  — демо + скриншот
tests/common/mod.rs, tests/widget.rs (модельные и геометрические сценарии — `#[cfg(test)]`
                    в соответствующих `src/*.rs`)
egui-mods-core/src/{history.rs, bookmarks.rs} — переезд из egui-listing (реэкспорт)
```

Зависимости: `egui`, `epaint`, `emath`, `egui-mods-core`, `foldhash`, `smol_str`,
`smallvec`; dev — `eframe`. `unsafe_code = deny`, workspace lints.

## 13. Решения и ограничения

- Только overwrite; вставка/удаление — не в v1 (смещения регионов/адресов стабильны).
- Правка только в `Hex/u8` (данные) и `Ascii/Latin1` (текст); прочие режимы — просмотр.
- Дырки: `read` возвращает ведущие байты; виджет продолжает с `n + 1` — O(row) вызовов
  только на строках с дырками.
- Регионы одного слоя не пересекаются; при нарушении побеждает раньший `start`.
- Поиск/энтропия — на UI-потоке с бюджетом; `SearchJob`/`OverviewCache` — чистые
  state-machine, потребитель может вызывать `step` где угодно.
- Без регистра — только ASCII-буквы (маска `0xDF`).
- UTF-8/UTF-16: символ в первой ячейке, продолжения — `·` приглушённо; широкие глифы
  могут выходить в ячейки-продолжения, клип по ширине ряда ячеек.
- Инспектор — обычные egui-виджеты (не горячий путь); строки UI — русские, как в
  листинге.
- `Bookmarks`/`NavigationHistory` — в `egui-mods-core`, `egui-listing` реэкспортирует.
- Копирование выделения — cap 64 МиБ.
- Правка байта внутри дырки допускается: оригинал неизвестен, принимается `0x00` — откат
  снимает патч, и байт снова показывается как `??`. Вырожденный случай «записать `0x00`
  в дырку» патча не создаёт.
- Результаты поиска после правки/смены источника не пересчитываются автоматически: overlay
  помечает их «устарели», `F3` продолжает ходить по старым.
- Подписи колонок — в `cfg.labels`; крейт не навязывает язык интерфейса потребителю.
- Скроллбар считает положение в f64; `smooth_scroll_delta` egui — f32, но применяется
  как приращение к f64 — точность не теряется.
