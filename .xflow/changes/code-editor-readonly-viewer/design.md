# Design: code-editor как read-only просмотрщик псевдокода C

Запрос — [request-vectre.md](request-vectre.md). Номера разделов = номера пунктов запроса.
Все факты об egui 0.37.0 ниже сверены с исходниками в `~/.cargo/registry/src/*/egui-0.37.0`,
`epaint-0.37.0` в этой сессии, если не помечены «не проверено».

## Ограничения (общие)

- egui/epaint 0.37.0; `unsafe_code = deny` (исключение — счётный аллокатор в замере, см. §10).
- Всё новое opt-in: флаги по умолчанию выключены, слои пустые. При выключенных флагах и пустых
  слоях кадр editable-режима делает ту же работу, что сейчас (проверка: `highlight_builds`,
  тест «нулевого влияния» и снимок демо `dark` без изменений).
- Числа из публичных полей — через `egui_mods_core::sanitize`.
- Цвета — поля `EditorTheme`/`SyntaxColors`; палитра — только в мосте kit. Цвета данных хоста
  (фон строки, диапазона, глиф маркера) — данные, как `Mark` в `egui-listing`.
- Оверлеи (подсказки, меню) — только через `OverlaySkin` (`EditorTheme::overlay`), `egui-hint`,
  `egui-popup`; `Id` подсказок/меню — роли, не содержимое.
- Event-driven: ноль перерисовок в простое; задержка подсказки — `HoverDelay` (одна отложенная).
- Координаты API — байты документа (как `edit`, `matches()`); колонки курсора — Unicode scalar
  (как `cursor()`); внутренне выделение остаётся `CCursorRange` в символах.
- Тесты новых возможностей — один новый файл `code-editor/tests/viewer.rs` (один exe); лексер C —
  `src/lang/c/tests.rs` + существующие `invariants`/`lexer_invariants`/`lexer_hostile_linear`;
  замеры — существующий `tests/performance.rs`.

## Ключевые данные из кода (на них стоят вердикты)

1. `TextEdit` раскладывает весь документ: `layouter(&dyn TextBuffer, width) -> Arc<Galley>` —
   одна галлея на весь текст; курсор `CCursor` ↔ позиция, `select_word_at`, AccessKit
   (`accesskit_text.rs` идёт по **всем** `galley.rows`) требуют глифов для каждого символа.
   `Glyph` ≈ 70 байт + 4 вершины×20 + 6 индексов×4 ≈ 175 байт/символ (оценка по полям
   `epaint::text::Glyph`/`Vertex`, не замер). Отрисовка уже отсекается по строкам
   (`tessellate_text`: `coarse_tessellation_culling`), значит дорого не рисование, а раскладка
   и память.
2. `HighlightCache` уже хранит **галлею на логическую строку** (`Line.galley`) и склеивает их
   `Galley::concat` (строки — `Arc<Row>`). Значит общий слой геометрии «строка = галлея + экранное
   начало» можно построить и для TextEdit-пути, и для нового виртуального пути.
3. `TextEdit` читает события через `i.filtered_events(..)` — **не поглощает** их. Буквы в
   read-only видны в `ctx.input` после `show()`. Но `Memory::begin_pass` снимает фокус по Esc,
   если `EventFilter::escape` фокусного виджета `false` (по умолчанию так), а TextEdit сам
   реагирует на стрелки/Home/Enter.
4. Двойной клик TextEdit выделяет слово уже на **втором нажатии**
   (`TextCursorState::pointer_interaction`, `SelectGranularity::of_press`), раньше, чем
   `Response::double_clicked` (на отпускании).
5. `TextEdit` при фокусе каждый кадр кормит undoer копией текста (`feed_state(.., text.to_owned())`)
   — в read-only 4 МиБ memcpy на кадр в фокусе.
6. `egui::Tooltip` не показывает подсказку по фокусу; `Tooltip::always_open(ctx, layer,
   parent_widget, anchor)` использует тот же `next_tooltip_id(parent_widget)`, что и наведение,
   — дублей не будет.
7. `egui-listing`: фиксированная `row_h`, своё окно строк, галлея на строку, hit-test
   `Galley::cursor_from_pos`, AccessKit — плоские `Label`-узлы видимых строк (≤ 1024 символов).
8. `SyntaxDefinition::tokenize_line(line, state)` **не знает номер строки** — семантику по
   позиции через него не передать.

---

## Этап 0. Overlay: ctx-скин и подсказка по фокусу

### (з) Хранилище скина в ctx — вердикт

Кандидаты: (а) не делать (как решила волна overlay); (б) `install/current` в `ctx.data` как
явный запасной вариант для кода без доступа к теме, виджеты неявно не читают; (в) виджеты
берут ctx-скин, если в теме не задан (`Option<OverlaySkin>` в темах); (г) глобальный `static`.
Эталон: требования волны overlay — явный поток данных, тесты без глобального состояния, скин
только на дочернем `Ui`; условие переворота из той волны — «второе приложение с глобальным
`theme::overlay_skin()`» или ≥ 3 места без доступа к теме. Данные: у VectRE глобальный
`theme::overlay_skin()` уже есть, пользователь просит opt-in.
Гейты: (г) — падает (несколько `Context` в процессе/тестах делят состояние). (в) — падает
инвариант «явный поток» и ломает консистентность полей тем (`hex`/`listing`/`graph` —
не-`Option`). (а) — не выполняет просьбу.
**Вердикт: (б).** Хранилище — для хоста и для оверлеев, у которых темы нет; поля тем виджетов
остаются единственным источником для виджетов. Переворот к (в): виджет без собственной темы
(выпадающие `egui-menu`, п. 18 фидбэка) — тогда этот крейт может брать `current(ctx)`
как запасной вариант; это отдельное решение.

```rust
// egui-mods-core/src/overlay.rs
impl OverlaySkin {
    /// Положить скин в память контекста (не сохраняется между запусками).
    pub fn install(ctx: &egui::Context, skin: OverlaySkin);
    /// Убрать установленный скин.
    pub fn uninstall(ctx: &egui::Context);
    /// Установленный скин, если есть.
    #[must_use] pub fn installed(ctx: &egui::Context) -> Option<OverlaySkin>;
    /// Установленный или `from_style(&ctx.global_style())`.
    #[must_use] pub fn current(ctx: &egui::Context) -> OverlaySkin;
}
```

Поведение: `ctx.data_mut(|d| d.insert_temp(KEY, skin))`, `KEY` — постоянный `Id` роли
(`"egui-mods-core.overlay-skin"`). Один скин на `Context` (все вьюпорты). Нельзя звать внутри
замыканий `ctx.input/memory` (повторный захват блокировки — задокументировать). Цвета `Color32`
не бывают NaN; `shadow`/`corner` не санируются здесь (санация — при применении, как сейчас).
Тесты (`egui-mods-core`, существующий модуль тестов overlay): roundtrip install→installed,
`current` без install = `from_style`, uninstall, два `Context` независимы, `insert_temp` не
попадает в persistence.

### `HintOptions::on_focus(bool)`

Кандидаты: (а) показывать при любом `has_focus`; (б) только при фокусе, полученном с
клавиатуры, до первого «не-навигационного» ввода; (в) не делать. Эталон: поведение подсказок
по фокусу в Windows/WAI-ARIA (`aria-describedby` показывается при фокусе Tab, клик мышью не
должен открывать подсказку — как egui сам прячет подсказку после клика). (а) падает: клик по
кнопке мышью даёт фокус → подсказка сразу после клика, что egui специально запрещает
(`clicked_more_recently_than_moved`). **Вердикт: (б).**

```rust
impl HintOptions {
    /// Показывать подсказку виджета, пока он в клавиатурном фокусе (получен не нажатием
    /// указателя). По умолчанию `false`. На `HintAt` не влияет.
    pub fn on_focus(mut self, on: bool) -> Self;
}
```

Поведение (`HintExt::show_hint_ui`): если подсказка по наведению не открыта и
`opts.on_focus && response.has_focus()`:
- в кадре `response.gained_focus()` запомнить в `ctx.data` (ключ `response.id.with("egui-hint.kbd-focus")`)
  `(время, keyboard = !i.pointer.any_pressed() && !i.pointer.any_released())`; при потере фокуса — удалить;
- показывать, если `keyboard`, прошла `tooltip_delay` стиля (одна `request_repaint_after`), нет
  открытого egui-попапа (`egui::Popup::is_any_open`), и с момента фокуса не было нажатия
  указателя и событий `Text`/`Paste`/`Key` кроме Tab/Shift+Tab/стрелок (иначе — флаг
  «погашено» до следующего получения фокуса);
- якорь `Tooltip::always_open(ctx, layer, response.id, PopupAnchor::ParentRect(response.rect))`,
  `align(RectAlign::BOTTOM_START)`, альтернатива `TOP_START`; тот же id области, что у наведения
  (факт 6) — наведение и фокус не дублируются; `HintWhen` соблюдается; `suppressed()` — как есть.
- Нефинитный `response.rect` — не показывать.
Цена: одно чтение `ctx.data` на кадр у виджетов с `on_focus`, без аллокаций в простое.
Тесты (`egui-hint/tests`, существующий файл): Tab→фокус→после задержки подсказка видна (слой
`Order::Tooltip` в `FrameOutput`), клик мышью → нет, ввод текста гасит, наведение+фокус →
одна подсказка, нулевые перерисовки после показа.

README/CHANGELOG `egui-mods-core`, `egui-hint`; AGENTS.md — строка про `install/current`.

---

## 1. Язык C

Решение: встроенный `Language::C` (каталог `src/lang/c/{mod.rs,tests.rs}`, `builtin_syntax!`),
`from_extension`: `c`, `h`. `Language` получает `#[non_exhaustive]` в том же изменении (добавление
варианта и так ломает исчерпывающий `match`; ломаем один раз).

Лексика:
- ключевые слова C11 (+ `_Static_assert`, `_Alignas`, `_Thread_local`, `_Generic`, `_Noreturn`,
  `inline`, `restrict`) → `Keyword`; `true/false/NULL/nullptr` → `Keyword`;
- типы: базовые, `bool`, `size_t`, `ssize_t`, `ptrdiff_t`, `uintptr_t`, `intptr_t`,
  `u?int(8|16|32|64)_t` → `TypeName`; расширения псевдокода (документированная таблица):
  `__int8..__int64`, `_BYTE/_WORD/_DWORD/_QWORD/_OWORD`, `BYTE/WORD/DWORD/QWORD` → `TypeName`;
  `__fastcall/__stdcall/__cdecl/__thiscall/__usercall/__userpurge/__noreturn/__declspec/__unaligned` → `Keyword`;
- числа: десятичные, `0x`, `0b`, восьмеричные, с плавающей точкой (вкл. hex-float `0x1p3`),
  суффиксы `u/U/l/L/ul/UL/ull/ULL/ll/LL/f/F` в любом регистре и порядке → `Number`;
- строки `"…"` и символы `'…'` с экранированием и префиксами `L/u/U/u8`; `\` в конце строки —
  продолжение (`State::Quoted { quote }`);
- `//` (с продолжением по `\` в конце — правило C, новое состояние `CLineComment`), `/* */`
  (`State::BlockComment(1)`);
- препроцессор: `#` первым непробельным символом → `#имя` = `Preprocessor`; у `include` —
  `<…>`/`"…"` = `String`; тело остальных директив лексируется как C (комментарии — `Comment`),
  без классов — `Preprocessor`; `\` в конце → `State::CDirective { block_comment: bool }`;
- лексические эвристики: идентификатор + (пробелы) + `(` и не ключевое слово → `Function`;
  `goto имя` и `имя:` в начале строки (не `case`/`default`, не `::`) → `Label`;
- операторы (вкл. `->`, `<<=`, `...`) → `Operator`; `()[]{};,` → `Punctuation`.
Границы: хвостовой `\r` отрезается макросом (CRLF = LF); Unicode-идентификаторы — как
`Identifier` по `char::is_alphanumeric || '_'`; линейность — без возвратов дальше текущего
токена. Стоимость — как у Rust-лексера. Влияние на editable: нет.
Тесты: по классам, многострочные состояния (`/*`, строка с `\`, директива с `\`), CRLF-оракул,
hostile-корпус, инварианты всех языков (автоматически через `Language::builtins()`).

## 2. Классы токенов

### (в) Вердикт: именованные варианты, `Custom(u16)` — нет

Кандидаты: (а) новые варианты `#[non_exhaustive]` enum + поля `SyntaxColors`; (б)
`TokenKind::Custom(u16)` + таблица `Vec<Color32>` в теме; (в) оба; (г) явный цвет в токене
(`color: Option<Color32>`, как у `egui-listing::Token`). Эталон: правило проекта «палитра —
только в мосте kit» и классы IDA/Ghidra (стабильный именованный набор).
Гейты: (г) — падает правило темы (цвет в данных токена мимо моста). (б) — мост kit не может
сопоставить «индекс 3» цвету палитры без знания его смысла → правило выполняется только
формально; плюс каждый хост заводит свою таблицу. (а) проходит, (в) проходит, но добавляет
поверхность без потребителя. **Вердикт: (а).** Переворот: второй потребитель с классами вне
набора — тогда (в) как расширение (`Custom` + `SyntaxColors::custom`), не ломая (а).

```rust
// token.rs — TokenKind уже #[non_exhaustive]
Function, Import, Global, Local, Param, Preprocessor, Label, Dim,
// theme.rs — SyntaxColors: новые pub-поля
pub function: Color32, pub import: Color32, pub global: Color32, pub local: Color32,
pub param: Color32, pub preprocessor: Color32, pub label: Color32, pub dim: Color32,
```
Значения пресетов `dark()/light()` — взять у `egui_listing::ListingTheme::dark()/light()` для
соответствующих классов (`Symbol`→function/global, `Label`, импорт — как у листинга), чтобы
C-панель и листинг совпадали; `dim` — смесь `plain` к фону (контраст ≥ 3:1). Ломающее:
литералы `SyntaxColors { .. }` без `..` у внешнего кода (в репозитории — только пресеты; kit
мутирует пресет — не ломается). Тест: каждый вариант `TokenKind` даёт свой цвет из своего поля.

## 3. Семантические диапазоны хоста (символы)

### (б) Вердикт: слой байтовых диапазонов от хоста

Кандидаты: (а) поле `symbol` в `Token`; (б) отдельный слой `set_spans(Vec<SemanticSpan>)` по
байтам документа; (в) новый метод `SyntaxDefinition` с расширенными токенами; (г) только
события «наведено/кликнуто смещение», символ ищет хост сам.
Эталон: как данные рождаются у потребителя (печатающий декомпилятор знает абсолютные смещения
каждого имени в момент печати) и факт 8 (лексер не знает номер строки).
Гейты: (а) ломает каждый внешний литерал `Token {..}` (все `SyntaxDefinition`) и упирается в
факт 8 — два `v1` в разных областях не различить → падает корректность. (в) — тот же факт 8.
(г) проходит корректность, но перекладывает на хост hit-test, подчёркивание, руку, подсветку
вхождений и подсказку (ровно то, что просят от редактора) → падает требование п. 3.
(б) проходит: идентичность по позиции, лексер не трогаем, данные рождаются у хоста как есть.
**Вердикт: (б)**, и тот же слой несёт перекраску (`kind`) — VectRE может оставить встроенный
`Language::C` и раскрасить `Import/Global/Local/Param/Dim` семантикой без своего лексера.
Переворот: если появится потребитель, у которого символы — функция текста строки (без позиций),
добавить (в) поверх, не трогая (б).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(pub u64);

/// Диапазон документа с семантикой хоста. Данные, не событие: поля открыты.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticSpan {
    pub range: Range<usize>,        // байты документа
    pub symbol: Option<SymbolId>,   // события, подсказка, вхождения
    pub kind: Option<TokenKind>,    // перекраска поверх лексера
    pub link: bool,                 // рука, подчёркивание, активация двойным кликом/Enter
}
impl SemanticSpan {
    pub fn symbol(range: Range<usize>, id: SymbolId) -> Self;
    pub fn link(range: Range<usize>, id: SymbolId) -> Self;
    pub fn styled(range: Range<usize>, kind: TokenKind) -> Self;
    pub fn with_kind(self, kind: TokenKind) -> Self;
}

impl CodeEditor {
    /// Заменить слой; возвращает число отброшенных диапазонов.
    pub fn set_spans(&mut self, spans: Vec<SemanticSpan>) -> usize;
    pub fn spans(&self) -> &[SemanticSpan];
    pub fn span_at(&self, offset: usize) -> Option<&SemanticSpan>;
    pub fn symbol_at_cursor(&self) -> Option<(SymbolId, Range<usize>)>;
    pub fn show_with(&mut self, ui: &mut Ui, id_salt: impl egui::AsIdSalt,
                     hooks: &mut dyn EditorHooks) -> EditorOutput;   // show = show_with(.., &mut ())
}

/// Колбэки хоста; все методы с умолчаниями. `()` — без хуков.
pub trait EditorHooks {
    fn symbol_hint(&mut self, symbol: SymbolId, range: Range<usize>, out: &mut egui_hint::Hint) -> bool { false }
    fn context_menu(&mut self, ui: &mut Ui, target: &ContextTarget) {}
    fn paint_overlay(&mut self, painter: &egui::Painter, geometry: &EditorGeometry) {}
}
impl EditorHooks for () {}

// EditorOutput (становится #[non_exhaustive]) — новые поля:
pub hovered_symbol: Option<(SymbolId, Range<usize>)>,
pub hovered_offset: Option<usize>,
pub symbol_clicked: Option<SymbolEvent>,
pub symbol_activated: Option<SymbolEvent>,
pub context: Option<ContextTarget>,
pub invalid_spans: usize,

#[derive(Clone, Debug, PartialEq, Eq)] #[non_exhaustive]
pub struct SymbolEvent { pub symbol: SymbolId, pub range: Range<usize>, pub modifiers: Modifiers, pub via: Activation }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] #[non_exhaustive]
pub enum Activation { Click, DoubleClick, Enter }
#[derive(Clone, Debug)] #[non_exhaustive]
pub struct ContextTarget { pub pos: Pos2, pub offset: Option<usize>, pub line: Option<usize>,
    pub symbol: Option<(SymbolId, Range<usize>)>, pub selection: Option<Range<usize>>, pub in_gutter: bool }
```

Валидация `set_spans`: сортировка по `start` (стабильная); отбросить пустые, `end > len`,
не на границе `char`, пересекающиеся с предыдущим принятым (первый побеждает). Многострочные
допустимы (раскладка режет по строкам). Индекс: отсортированный `Vec` + `partition_point` →
O(log n + k) на видимое окно. Память ≈ 40 байт/диапазон.
Жизнь при правках: любая правка текста в editable-режиме очищает слой (`spans()` пуст,
`EditorOutput::spans_cleared = true`), хост подаёт заново по `revision()`. `set_text` — очищает;
`load_text` — очищает всегда (байты устарели).
Раскраска `kind`: участвует в `prepare_line`; в TextEdit-пути `set_spans` помечает к
перераскладке только строки, у которых изменился хэш их перекрашивающих диапазонов (не весь
документ); в `Virtual` — сбрасывает окно.
События:
- наведение: `hovered_offset` из геометрии (§6), `hovered_symbol` — диапазон с `symbol`;
  над `link` — `CursorIcon::PointingHand` и подчёркивание по `config.symbol_underline:
  UnderlineMode::{Never, Hover (умолч.), Always}` цветом `theme.symbol_link`;
  только если `ui.rect_contains_pointer(text_rect)` (слои поверх перекрывают), не во время drag;
- клик (отпускание без drag) по диапазону с `symbol` → `symbol_clicked` (`Activation::Click`);
  каретка ставится как обычно;
- двойной клик по `link` при `config.activate_on_double_click` (умолч. `true`, действует только
  при наличии диапазонов) → `symbol_activated`, слово **не** выделяется: в `Virtual` — не
  выделяется вовсе; в TextEdit-пути (факт 4) — выделение отменяется восстановлением диапазона
  курсора начала кадра в `TextEditState` в том же проходе (видна одна кадровая вспышка —
  задокументировать; как распознать второе нажатие публичным API egui — проверить в исходнике
  при реализации, «не проверено»);
- Enter в read-only при каретке внутри `link` → `symbol_activated(Enter)`, Enter поглощается
  (в editable Enter остаётся вводом);
- правый клик → `context` всегда (дёшево); меню рисует редактор только при
  `config.context_menu` (§12): встроенные пункты + `hooks.context_menu(ui, &target)`.
  Меню — `egui_popup::menu_at(ui, root.with("context-menu"), pos, open, CloseOnClick,
  &theme.overlay, ..)`.
Подсказка: `HoverDelay<SymbolId>` (`config.hint_delay`, умолч. 0.4, NaN/∞/<0 → стиль egui),
`HintCache<SymbolId>` (сбрасывается при `set_spans`/смене текста), показ
`HintAt::pointer(root.with("symbol-hint")).show(ctx, layer, &theme.overlay, &hint)`.
`hooks.symbol_hint` вызывается один раз на символ до сброса кэша.

### (ж) Зависимость от egui-hint/egui-popup — вердикт

Кандидаты: (а) обычная зависимость; (б) feature `hint`; (в) без зависимости — только события.
Эталон: соседи `egui-hex`/`egui-listing`/`egui-graph` зависят от `egui-hint` напрямую и держат
`overlay: OverlaySkin` в теме; правило AGENTS «оверлеи только через скин»; цена фичи — ещё одна
комбинация в матрице `check.sh`. (в) падает п. 3 (подсказка у символа «как у egui-listing»)
и оставляет нынешний `on_hover_ui` маркеров вне скина. (б) проходит, но удваивает матрицу ради
двух крейтов, которые сами зависят только от `egui`+`core`. **Вердикт: (а)** —
`egui-hint` и `egui-popup` обычные зависимости; `EditorTheme::overlay: OverlaySkin`
(пресеты — `OverlaySkin::dark()/light()`); подсказки маркеров переводятся на `HintAt`/скин
(видимое изменение — в CHANGELOG). Скин берётся из темы, не из ctx (§з). Переворот: если
`egui-hint` получит тяжёлую зависимость — перевести в feature.

Стоимость кадра без диапазонов: одна проверка `spans.is_empty()`. С диапазонами: hit-test
одной точки (бинпоиск строки + `cursor_from_pos` одной галлеи) + бинпоиск диапазона.
Тесты: валидация (вне документа, внутри UTF-8, перекрытия, CRLF-хвост), hover/рука/подчёркивание,
клик, двойной клик (Virtual: без выделения; TextEdit: выделение восстановлено), Enter, правый
клик, подсказка после задержки и кэш, очистка при правке, ноль работы без диапазонов.

## 4. Подсветка одинаковых идентификаторов

Решение: `config.highlight_occurrences: bool` (умолч. `false`), цвет `theme.occurrence`.
Ключ: диапазон с `symbol` под указателем, иначе под кареткой → все видимые диапазоны с тем же
`SymbolId`; если символа нет — слово идентификатора (`alnum | _`, по границам слова, как
`whole_word` поиска) под указателем/кареткой, только если токен лексера — один из
идентификаторных классов (`Identifier, Function, TypeName, Label, Import, Global, Local, Param,
MacroCall`) → регистрозависимое сравнение по видимым строкам. Указатель приоритетнее каретки
(как `highlight.hover` листинга). Ключ из выделения не берётся.
Стоимость: только видимые строки, O(видимые байты) для текстового ключа, кэш по
`(ключ, revision, видимый диапазон)`; без ключа — ноль. Рисуется подложкой под текстом.
Границы: пустой документ/нет идентификатора → нет ключа; ключ внутри многобайтного символа —
слово определяется по границам `char`.
Тесты: символьный ключ, текстовый ключ, ключевое слово не подсвечивается, только видимые строки,
выключено по умолчанию.

## 5. Украшения хоста

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineHighlight { pub line: usize, pub color: Color32 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeHighlight { pub range: Range<usize>, pub color: Color32 }
impl CodeEditor {
    pub fn set_line_highlights(&mut self, v: Vec<LineHighlight>);          // сортировка по line
    pub fn set_range_highlights(&mut self, v: Vec<RangeHighlight>) -> usize; // отброшено
}
// MarkerKind (#[non_exhaustive] уже): + Custom { glyph: char, color: Color32 }
```
Порядок слоёв снизу вверх: фон → фон строк хоста → текущая строка → диапазоны хоста →
совпадения поиска → вхождения → выделение → текст → подчёркивание ссылок → `paint_overlay` →
каретка. Строки за концом документа не рисуются; перенесённая строка — фон на всех визуальных
рядах; диапазоны валидируются как в §3 (пересечения **допустимы**, рисуются по порядку,
альфа смешивается); многострочный диапазон — прямоугольник на каждый ряд, до конца ряда.
`Custom`-маркер: глиф моноширинным шрифтом min(шрифт, 13 pt) по центру полосы маркеров 24 px;
управляющий/пробельный `char` → точка цвета маркера; подсказка — `message` через скин.
Несколько маркеров строки — рисуется первый (как сейчас), подсказка — все.
`paint_overlay`: `Painter` с клипом `text_rect`, вызывается после текста, получает
`&EditorGeometry` (§6) — «наружу отдаём геометрию, а не внутренние decorations».
Стоимость: бинпоиск по видимым строкам, O(k) фигур. Без слоёв — ноль.
Тесты: фигуры нужного цвета в нужных строках (в т. ч. перенос), отбрасывание невалидных
диапазонов, глиф `Custom`, `paint_overlay` вызывается с видимыми строками.

## 6. Геометрия и hit-test

### (е) Вердикт: снимок видимых строк «галлея строки + начало», общий для обоих путей

Кандидаты: (а) методы над склеенной галлеей TextEdit; (б) снимок видимых логических строк
`(line, byte_start, char_start, origin, Arc<Galley> строки)` после кадра, единый для TextEdit и
`Virtual`; (в) моноширинная арифметика (`x = col × advance`). Эталон: штатный
`Galley::cursor_from_pos`/`pos_from_cursor` (оракул — тест уже сравнивает склейку с
`layout_job`). (в) падает на табах, CJK/эмодзи и запасных шрифтах (ширина ≠ advance). (а) не
существует в `Virtual` (там нет склейки). **Вердикт: (б)** (факт 2: в TextEdit-пути галлеи строк
уже есть в `HighlightCache`, начало = `galley_pos + concat.rows[первый ряд строки].pos`).

```rust
#[derive(Clone, Debug, Default)]
pub struct EditorGeometry { /* rows: Vec<GeometryLine>, text_clip: Rect, gutter: Rect */ }
impl EditorGeometry {
    pub fn pos_to_offset(&self, pos: Pos2) -> Option<usize>;
    pub fn offset_to_rect(&self, offset: usize) -> Option<Rect>;
    pub fn range_rects(&self, range: Range<usize>, out: &mut Vec<Rect>);
    pub fn line_rect(&self, line: usize) -> Option<Rect>;
    pub fn line_at_y(&self, y: f32) -> Option<usize>;
    pub fn visible_lines(&self) -> Range<usize>;
    pub fn text_clip(&self) -> Rect;
}
impl CodeEditor { pub fn geometry(&self) -> &EditorGeometry; } // снимок последнего show
```
Поведение на границах: нефинитный `pos` → `None`; вне `text_clip` (в т. ч. gutter) → `None`;
справа от текста строки → конец содержимого строки (до `\r\n`/`\n`); `offset > len` → `None`;
`offset` внутри многобайтного символа → прямоугольник этого символа (вниз до границы);
`offset` = конец строки (на `\r` или `\n`) → нулевой ширины прямоугольник после последнего
видимого символа; строка вне видимого окна → `None` (геометрия только видимых); пустой документ →
одна пустая строка 0. Снимок действителен до следующего `show`; `set_text/load_text` его
очищают (всё `None`). Перевод колонки галлеи в байт — по тексту галлеи строки (`job.text`), без
обращения к документу. Стоимость: `Vec` ≈ 60 записей с `Arc` на кадр (у `visible_rows` уже есть
аналогичная аллокация; буфер переиспользуется).
Тесты: оракул — `pos_from_cursor` для каждой позиции строк с UTF-8/CRLF/табом/переносом; NaN;
gutter; за концом; оба пути дают одинаковые ответы на одном документе (без переноса).

## 7. Прокрутка без потери выделения

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)] #[non_exhaustive]
pub enum LineAlign { Top, Center, IfNeeded }
impl CodeEditor {
    pub fn scroll_to_line(&mut self, line: usize, align: LineAlign); // каретка и фокус не трогаются
    pub fn reveal_line(&mut self, line: usize);                      // = IfNeeded
    pub fn set_cursor(&mut self, line: usize, column: usize);        // каретка без прокрутки
    pub fn select_range(&mut self, range: Range<usize>) -> Result<(), EditError>; // без прокрутки
    pub fn visible_line_range(&self) -> Range<usize>;               // последний кадр
}
// EditorOutput: + visible_lines: Range<usize>  (first_visible_line = visible_lines.start)
```
`goto` не меняется (каретка + центр). Реализация: отложенная команда применяется в следующем
`show` через `ui.scroll_to_rect(line_rect, align)` внутри области прокрутки (`Top`→`Align::Min`,
`Center`→`Align::Center`, `IfNeeded`→`None` — egui прокручивает минимально и только если не
видно). Прямоугольник строки: TextEdit — ряд склейки (`RowMap` line→первый ряд, бинпоиск);
`Virtual` — `line × row_h`. Строка за концом → последняя. Задержка — один кадр, как у `goto`
(`request_repaint`). Последняя команда за кадр побеждает. `select_range` — `InvalidRange` вне
документа/не на границе `char`.
Тесты: выделение и фокус не меняются; `IfNeeded` не двигает видимую строку; `Top/Center`;
`visible_lines` совпадает с геометрией; первый кадр после `set_text` (галлеи ещё нет).

## 8. Клавиши хоста

### (г) Вердикт: зарезервированные сочетания, поглощаемые до TextEdit/просмотрщика

Кандидаты: (а) `host_keys` + событие; (б) только гарантия «не поглощаем» и документация;
(в) колбэк `on_key`. Эталон: факт 3 — TextEdit не поглощает, но **действует** на клавиши
(стрелки, Enter, Home), а Esc снимает фокус ещё в `begin_pass`; «N» рождает и `Key`, и `Text`.
(б) падает для Esc (фокус уходит до `show`) и для любых клавиш, на которые TextEdit реагирует
(двойная реакция). (в) не даёт ничего сверх (а) и вводит повторный вход в `&mut` хоста внутри
кадра. **Вердикт: (а)** + документированная гарантия (б) для незарезервированных букв в read-only.

```rust
// EditorConfig
pub host_keys: Vec<egui::KeyboardShortcut>,   // умолч. пусто
// EditorOutput
pub host_keys: Vec<HostKey>,
#[derive(Clone, Debug, PartialEq, Eq)] #[non_exhaustive]
pub struct HostKey { pub shortcut: KeyboardShortcut, pub cursor: (usize, usize), pub offset: usize,
                     pub symbol: Option<(SymbolId, Range<usize>)> }
```
Поведение: только когда редактор владеет клавиатурой (`has_focus(ids.text)`; для Esc — как в
`search_shortcuts`: фокус прошлого кадра при отсутствии нового). Порядок: Esc при открытой
панели поиска закрывает поиск; затем `host_keys` (от специфичных к общим — сортировка по числу
модификаторов, как `keymap` листинга) через `consume_shortcut`; затем встроенные (поиск,
Enter-активация). Хост побеждает встроенные (явная резервация). Если сочетание без
`ctrl/command/alt` поглощено — удаляется и **следующее за ним** `Event::Text` этого кадра (символ
зависит от раскладки: «N» на русской — «т»; сопоставление по позиции события, а не по символу).
Esc в `host_keys` → `EventFilter { escape: true, .. }` у TextEdit/просмотрщика, фокус не теряется
(`Memory::begin_pass` читает фильтр фокусного виджета). В editable-режиме резервированные
буквы перестают печататься — документировать (рекомендовать модификаторы). Неисправные
сочетания (пустые) просто не совпадут.
Стоимость: O(host_keys) на кадр в фокусе; без фокуса/пусто — ноль.
Тесты: N/X/;/Esc/Alt+← возвращаются с кареткой и символом; буква не печатается и не
проходит в TextEdit; Esc не снимает фокус; Esc при открытом поиске закрывает поиск; без фокуса —
нет событий; незарезервированная буква видна в `ctx.input` после `show` (гарантия (б)).

## 9. Виртуальный текст: inline и колонка меток

### (д) Вердикт: только рисование поверх, вне документа и вне галлеи

Кандидаты: (а) вставлять текст в галлею строки (секция), отмечая «не документ»; (б) рисовать
отдельно после конца строки/в отдельной колонке gutter; (в) хост рисует сам через
`paint_overlay`. Эталон: требования п. 9 — поиск, копирование и каретка работают по документу.
(а) ломает инварианты TextEdit (глифы галлеи = символы буфера; курсор, `select_word_at`,
AccessKit читают галлею) → падает корректность. (в) работает, но заставляет хост повторять
ширину колонки и сдвиг текста → не выполняет «колонка слева» (gutter не его). **Вердикт: (б)**,
(в) остаётся доступным.

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineText { pub line: usize, pub text: String, pub color: Option<Color32> }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GutterLabel { pub line: usize, pub text: String }
impl CodeEditor {
    pub fn set_inline_texts(&mut self, v: Vec<InlineText>);
    pub fn set_gutter_labels(&mut self, v: Vec<GutterLabel>);
}
// EditorConfig: pub gutter_label_min_chars: usize (умолч. 0) — ширина колонки без прыжков
// EditorTheme: pub inline_text: Color32, pub gutter_label: Color32
```
Санация: только первая строка (обрезка по `\r`/`\n`), управляющие символы → `U+FFFD`,
предел 256 символов inline / 32 метка (обрезка с `…`). Inline рисуется шрифтом редактора после
последнего ряда строки с зазором в ширину пробела, цвет `color` или `theme.inline_text`;
несколько на строку — через пробел. Колонка меток — слева от номеров, ширина = max(символы
меток, `gutter_label_min_chars`) × ширина цифры + 8 px, считается при `set_gutter_labels`
(не по окну — без прыжков при прокрутке); нет меток и min = 0 → колонки нет (как сейчас).
Каретка не заходит в inline (нет глифов); клик по inline = клик за концом строки; выделение
его не покрывает; поиск/копирование/`selected_text` не видят; AccessKit не видит (переворот —
если нужен диктор). Горизонтальная прокрутка: ширина содержимого расширяется до конца
видимого inline (`Ui::expand_to_include_x` в области TextEdit; ширина в `Virtual`) — растёт
монотонно, не сжимается в пределах документа.
Тесты: `text()`/`selected_text()`/поиск не содержат inline; клик по inline ставит каретку в конец
строки; колонка меток сдвигает текст на рассчитанную ширину; санация; ширина при прокрутке
не меняется.

## 10. Виртуализированный read-only

### (а) Вердикт: отдельный путь отрисовки `ViewMode::Virtual` (opt-in), TextEdit — для правки

Цель и инвариант: 4 МиБ read-only — открыть без сотен мс и сотен МБ, сохранив выделение,
копирование, поиск, номера строк, все слои §3–§9; editable-режим не меняется.
Граница снизу (bound): раскладка = O(видимые строки); индекс строк = один проход memchr по
тексту; лексер — до последней видимой строки (состояние строки зависит от предыдущих);
память = текст + индекс + окно.

Кандидаты:
- (А) TextEdit, убрать лишнее (без `saved`-копии, без снимков undo), раскладка как есть;
- (Б) TextEdit со «заглушками» невидимых строк в галлее (ряды без глифов или синтетические глифы);
- (В) свой путь: строка = галлея, окно строк, своё выделение/клавиатура/копирование, hit-test
  по `Galley` (образец — `egui-listing`);
- (Г) несколько TextEdit по кускам документа;
- (Д) строки окна как выделяемые `Label` (кросс-виджетное выделение egui);
- (Е) оставить большие документы `egui-listing` (статус-кво).
Эталон (фиксирован до оценки): оракул — текущий TextEdit-путь на малом документе (каждая
операция выделения/копирования/поиска должна давать те же байты); требования — холодный кадр
`set_text`+первый `show` 1 МиБ ≤ 30 мс и 4 МиБ ≤ 100 мс; кадр прокрутки на страницу медиана ≤ 4 мс,
максимум ≤ 12 мс; простой ≤ 1 мс; прыжок в конец 4 МиБ (полный лексинг) ≤ 150 мс один раз;
удерживаемая память сверх текста ≤ 1.5 × размер текста + 8 МиБ окна; выделение 10⁵ строк
копируется целиком; поиск по всему документу. Входы: реальный (псевдокод ~40 Б/строка),
краевые (пустой, одна строка 1 МиБ, 4 МиБ коротких строк ≈ 10⁵…4·10⁵ строк, CRLF, CJK/эмодзи,
табы), враждебные (одна строка без `\n`, незакрытый `/*` в начале 4 МиБ).
Гейты:
- (А): структурно хранит глифы всех символов (факт 1) — оценка ≈ 175 Б/символ ≈ 700 МБ на 4 МиБ,
  холодная раскладка ≈ 731 мс/МБ × 4 → падает память и холодный кадр (оценка; проверить
  базовой линией в прототипе — это фальсификатор вердикта).
- (Б): курсор TextEdit считает символы по `glyphs.len()` ряда, `select_word_at`/AccessKit
  читают текст галлеи; ряды без глифов ломают отображение курсора, синтетические глифы
  возвращают память (А) → падает корректность.
- (Г): выделение и копирование через границу кусков, Shift+стрелки между ними → падает
  корректность.
- (Д): текст выделения собирается только из показанных в кадре `Label` → копирование
  ушедших за экран строк теряется; нет каретки клавиатуры → падает.
- (Е): не выполняет запрос (VectRE уходит с листинга именно ради вида редактора).
- (В): проходит все гейты по построению; риск — объём своего кода и паритет поведения.
**Вердикт: (В), provisional до замера прототипа (этап 3).** Adversarial pass за (А): «ноль
дублирования выделения и AccessKit» — сильный довод, но он не снимает гейт памяти: TextEdit
нуждается в глифах каждого символа ради курсора и диктора. Фальсификатор: базовая линия
TextEdit read-only 4 МиБ даёт холодный кадр ≤ 300 мс и ≤ 100 МБ сверх текста — тогда (В)
не нужен, достаточно (А). Область применимости: без переноса строк, ≤ ~10⁶ строк
(точность `f32` прокрутки: при высоте ≥ 2²⁴ px шаг округления ≥ 2 px; дальше — своя прокрутка
`f64` как у листинга, отдельная волна). Не проверено: реальная память `Galley` (замер),
поведение `ScrollArea::show_viewport` на 7·10⁶ px.
Почему не всегда `Virtual` для read-only: меняется поведение существующих потребителей
read-only (диктор с кареткой, тройной клик TextEdit), а паритет ещё не доказан. Переворот:
после волны паритет по тестам + приёмка VectRE → обсудить `Auto`/умолчание.

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)] #[non_exhaustive]
pub enum ViewMode { #[default] TextEdit, Virtual }
// EditorConfig: pub view: ViewMode
// EditorOutput: pub view: ViewMode   // фактически использованный путь
```
Правила: `Virtual` действует только при `read_only = true`; иначе используется TextEdit и
`EditorOutput::view == TextEdit` (без тихого отказа). `word_wrap` в `Virtual` игнорируется
(документировано). Переключение `Virtual → TextEdit` (снятие read-only) на большом документе
стоит одной полной раскладки — документировать. Курсор (`self.cursor`) и смещение прокрутки
(тот же `ScrollArea` id) общие у путей.

Устройство `Virtual` (`src/viewer.rs`, `src/viewer/*.rs`):
- индекс строк — существующий `line_bytes/line_chars` + `max_line_chars` (табы × tab_size) для
  оценки ширины; ширина растёт монотонно по мере раскладки строк;
- состояния лексера — `Vec<LineState>` с «фронтом»: досчитываются до нужной строки по
  требованию (окно, прыжок, поиск не нужен); токены и галлеи — только для окна;
- окно — кэш галлей строк по индексу строки и ключу вида (шрифт, цвета, `ppp`, проба шрифтов
  `fonts_changed`, ревизия слоя перекраски), вытеснение вне `[first − n, last + n]`;
  раскладка `prepare_line` (общая с TextEdit-путём, с учётом `SemanticSpan::kind`),
  `fonts.layout_job` без переноса;
- `ScrollArea::both().show_viewport` с размером `(ширина, line_count × row_h)`,
  `row_h = fonts.row_height(font)`; строки с запасными шрифтами выше `row_h` обрезаются по ряду
  (как в листинге; документировать);
- ввод: один `interact(viewport, ids.text, click_and_drag)` + фокус по клику,
  `memory.set_focus_lock_filter(ids.text, EventFilter { horizontal_arrows, vertical_arrows,
  escape: Esc ∈ host_keys, tab: false })`; каретка/выделение — общий `self.cursor`
  (`CCursorRange`, символы документа);
- мышь: клик, Shift-клик, drag (с автопрокруткой у края только во время drag), двойной клик —
  слово (по строке, правила `egui::text_selection::text_cursor_state` где публичны, иначе
  локальная копия по строке) или активация `link`, тройной — строка;
- клавиатура: ←/→ (Ctrl — слово в пределах строки и переход через `\n`), ↑/↓ с запоминанием x,
  Home/End, Ctrl+Home/End, PageUp/PageDown (по высоте окна), Shift — расширение, Ctrl+A,
  `Event::Copy` (и Ctrl+C, если интеграция не превратила его в `Copy`) → `selected_text()`
  (O(выделение)); `Cut/Paste/Text/IME` игнорируются;
- рисование: слои §5 → выделение → `painter.galley` строк окна → подчёркивания → хук →
  каретка (мигание как у TextEdit по `visuals.text_cursor`, через `request_repaint_after`,
  только в фокусе);
- поиск: панель, `find_next`, подложки совпадений через геометрию — без изменений API;
- AccessKit: узел редактора (роль `Document`, read-only) + плоские `Label`-узлы видимых строк,
  текст ≤ 1024 символов (по образцу `egui-listing/src/accessibility.rs`); каретка диктору не
  отдаётся (ограничение, задокументировать);
- `hint_text` пустого документа — рисуется как в TextEdit;
- память: нет `TextEdit` (нет undoer и его копии в кадре — факт 5), нет носителя `LayoutJob`;
  `saved` в read-only — `Saved::SameAsText` (без копии; копия создаётся при снятии read-only).
  Это изменение `saved` полезно и TextEdit-пути read-only.

Метрика прототипа (этап 3, release, `tests/performance.rs`, `--ignored`, один хост, чередуя
пути): холодный кадр `set_text`+`show` 1 МиБ/4 МиБ для `Virtual` и базовой линии TextEdit
read-only; медиана/максимум кадра прокрутки на страницу (30 шагов) и в простое; прыжок
`scroll_to_line(last)` с полным лексингом; память — счётный `GlobalAlloc` в этом тестовом файле
(узкий `#[allow(unsafe_code)]`, `// SAFETY:` — делегирование `System`, счётчик `AtomicUsize`):
удерживаемый объём после кадра минус размер текста. Пороги — выше. Стоп: не прошёл порог →
этап 4 не начинать, вернуть архитектору с цифрами.
Тесты паритета (оракул — TextEdit-путь на документе ≤ 200 строк без переноса): одинаковые
`selected_text()` после одинаковых последовательностей мыши/клавиш, одинаковая геометрия,
поиск, копирование `Event::Copy`; враждебные входы; ноль перерисовок в простое без фокуса.

## 11. Смена документа без сброса вида

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)] #[non_exhaustive]
pub struct LoadOptions { /* keep_scroll, keep_cursor, keep_search, keep_line_layers */ }
impl LoadOptions {
    pub fn new() -> Self;                       // всё false = set_text
    pub fn keep_view() -> Self;                 // всё true
    pub fn keep_scroll(self, on: bool) -> Self; pub fn keep_cursor(self, on: bool) -> Self;
    pub fn keep_search(self, on: bool) -> Self; pub fn keep_line_layers(self, on: bool) -> Self;
}
impl CodeEditor {
    pub fn load_text(&mut self, text: impl Into<String>, opts: LoadOptions);
    pub fn replace_text_keep_view(&mut self, text: impl Into<String>); // load_text(.., keep_view())
}
```
Поведение: документ новый — undo очищен, `saved = text`, `modified = false`, `revision += 1`.
`keep_cursor` — первичный и вторичный концы переводятся по (строка, колонка) с ограничением
строкой/длиной строки; `keep_scroll` — смещение `ScrollArea` не обнуляется (egui сам ограничит,
если документ короче); `keep_search` — `open/show_replace/query/replacement/options` сохраняются,
совпадения пересчитываются; `keep_line_layers` — маркеры, фон строк, метки gutter, inline
сохраняются (строки за концом не рисуются); байтовые слои (`spans`, `range_highlights`) всегда
очищаются. `HighlightCache` **не** сбрасывается: следующий кадр идёт инкрементальным путём по
общему префиксу/суффиксу (переименование в функции → перелексируются изменённые строки). В
`Virtual` фронт лексера откатывается к первой изменённой строке, окно сбрасывается.
Нужна правка: `reset` разделить на «сброс `TextEditState`» и «сброс прокрутки».
Тесты: прокрутка/каретка/запрос сохраняются, каретка за концом ограничена, undo пуст,
`highlight_builds` не полная перестройка (счётчик лексера как в существующем тесте Counting),
`set_text` ведёт себя как прежде.

## 12. Мелочи

- `config.gutter_line_select: bool` (умолч. `false`): клик по номеру/метке — выделение строки
  целиком (вкл. `\n`), Shift-клик — диапазон, drag по gutter — диапазон; фокус редактору.
  С `breakpoint_clicks` одновременно: breakpoint — полоса маркеров (левые 14 px), выделение —
  номера. Копирование такого выделения — строки целиком естественно (выделение по границам строк).
- `config.context_menu: bool` (умолч. `false`, сейчас меню нет): правый клик → меню в скине:
  «Копировать» (активно при непустом выделении), «Копировать строку», «Выделить всё», затем
  разделитель и `hooks.context_menu`. Правый клик вне выделения не сбрасывает его (как IDE).
- `EditorLabels`: `copy`, `copy_line`, `select_all` (EN/RU: «Copy»/«Копировать», «Copy line»/
  «Копировать строку», «Select all»/«Выделить всё»). Ломающее для литералов `EditorLabels {..}`.
- `#[non_exhaustive]` на всех новых enum и событиях (`ViewMode`, `LineAlign`, `Activation`,
  `UnderlineMode`, `SymbolEvent`, `HostKey`, `ContextTarget`, `LoadOptions`) и на
  `EditorOutput`. Данные хоста (`SemanticSpan`, `LineHighlight`, `RangeHighlight`, `InlineText`,
  `GutterLabel`) — открытые поля для литералов.
- Мост kit `code_editor_theme`: `overlay = overlay_skin(p)` (фича `code-editor` включает
  `overlay`), `occurrence`, `symbol_link` (accent), `inline_text`/`gutter_label`/`syntax.dim`
  (ink_dim / muted), цвета новых классов — из пресета крейта (как листинг: «семантика синтаксиса
  остаётся в пресете»). Тест контраста по всем пакам: `occurrence` и фон строк не губят
  контраст текста (≥ 4.5:1 `plain` на `background`+`occurrence`), `dim` ≥ 3:1.
- Демо `CODE_EDITOR_SCENE=c-readonly`: `Language::C`, `ViewMode::Virtual`, диапазоны-ссылки с
  подсказками, вхождения, фон строки «текущего адреса», маркер `Custom { '▶' }`, метки адресов
  в gutter, inline-комментарий, `host_keys` (N/X/;/Esc) со строкой статуса; снимок
  `docs/assets/c-readonly.png` для README.

## Влияние на editable-режим

При умолчаниях: новые поля конфигурации выключены, слои пусты, `ViewMode::TextEdit`.
Добавленная работа кадра — проверки пустоты слоёв и сборка `EditorGeometry` видимых строк
(замена `visible_rows`-обхода тем же проходом; без новых раскладок). Изменения поведения при
умолчаниях: подсказки маркеров рисуются через `egui-hint` в скине `theme.overlay` (вид, не
логика); `saved` в read-only без копии (невидимо). Тест «нулевого влияния»: на документе 2000
строк `highlight_builds` и число фигур кадра без слоёв равны прежним (снять до этапа 2 как
эталон).

## Ломающие изменения для потребителей (VectRE и др.)

1. `Language` — новый вариант `C` и `#[non_exhaustive]` → исчерпывающий `match` по `Language`
   требует `_`; `Language::builtins()` длиннее (порядок меню).
2. `SyntaxColors` — 8 новых полей; `EditorTheme` — `occurrence`, `symbol_link`, `inline_text`,
   `gutter_label`, `overlay` → внешние литералы без `..` не компилируются (мост kit — нет).
3. `EditorConfig` — новые поля → полные литералы без `..Default::default()` не компилируются.
4. `EditorLabels` — новые поля → литералы без `..` не компилируются (`russian()`/`default()` — да).
5. `EditorOutput` — `#[non_exhaustive]` и новые поля → только исчерпывающая деструктуризация.
6. Подсказки маркеров — в скине оверлеев (визуально).
7. Новые зависимости `egui-hint`, `egui-popup` (path, только `egui`+`core`).
`TokenKind`, `MarkerKind` уже `#[non_exhaustive]` — новые варианты не ломают. `show`, `set_text`,
`goto`, `edit`, поиск — без изменений.

## Риски и чего не делаем

Риски:
- **Паритет `Virtual` с TextEdit** (выделение, слова, клавиши, мигание) — самый крупный объём
  своего кода (оценка 1.5–2.5 тыс. строк с тестами). Смягчение: прототип и замер до остального,
  тесты паритета против TextEdit как оракула, ревью Opus.
- **Двойной клик в TextEdit-пути** — вспышка выделения на кадр; механизм распознавания второго
  нажатия не проверен. Полное решение — в `Virtual`.
- **Точность `f32` прокрутки** на ≥ ~10⁶ строк; **строки выше `row_h`** с запасными шрифтами.
- **Перераскладка при `set_spans` с `kind`** в TextEdit-пути на большом документе (только
  изменившиеся строки, но их может быть много) — документировать: для больших — `Virtual`.
- **Резервированные буквы в editable** блокируют ввод — это контракт, документировать.
- **Объём волны**: 13 этапов; при провале порога этапа 3 `Virtual` уходит в отдельную волну.
- Диск/сборки: гейт ~30 ГБ; держаться gate-образных команд.

Не делаем: перенос строк в `Virtual`, `Auto`, каретка для диктора в `Virtual`, своя `f64`
прокрутка, сдвиг диапазонов при правках, `TokenKind::Custom(u16)`, `LayoutJob` в inline,
ctx-хранилище `OverlayMetrics`, `on_focus` для `HintAt`, однострочный режим, ctx-скин как
неявный источник для виджетов.

Also: источники — декомпилятор VectRE (текст+семантика, обслужен слоем диапазонов), лексер C
(обслужен), тема kit (обслужена); потребители — VectRE C-панель (обслужена), существующие
editable/read-only пользователи (не затронуты при умолчаниях), диктор (TextEdit-путь — полностью,
`Virtual` — строки окна, отказ задокументирован); состояния — пустой документ, строка вне
окна (`None`), невалидный диапазон (отброшен со счётчиком), смена документа (слои: строковые
по опции, байтовые очищены), фокус потерян Esc (решено фильтром) | Frame change: «не TextEdit
для read-only вообще»: принят как opt-in `Virtual`, не как замена, до доказанного паритета.

---

## Решения реализации

### Этап 2 (2026-11-11)

**Р2.1 Источник геометрии — ряды склейки + `RowMap`, а не галлеи строк кеша.** Кандидаты:
(а) галлеи строк `HighlightCache` + начало по первому ряду склейки (как в §6); (б) ряды самой
склейки `output.galley` (их `Row` — те же `Arc`, что у галлей строк) + диапазон рядов строки из
`RowMap`; (в) `Galley::cursor_from_pos`/`pos_from_cursor` склейки целиком. Эталон: оракул —
нарисованная склейка; стоимость запроса O(строка). (в) падает: оба метода склейки идут по
всем рядам документа (O(документ) на запрос). (а) падает на точности: `Galley::concat` округляет
позицию **каждого** ряда к пикселям (`round_to_pixels`), поэтому ряды перенесённой строки в
галлее строки и на экране могут разойтись на долю пикселя; к тому же нужен доступ к
внутренностям кеша. (б) проходит: позиции — ровно нарисованные, данные уже есть, кеш не трогаем.
**Вердикт: (б).** `GeometryLine { galley, rows, text_start, origin }` общий: путь `Virtual`
положит галлею строки, `rows = 0..n`, `text_start = 0` — запросы не меняются. Чем подтверждено:
тест-оракул `geometry_matches_text_edit_for_utf8_crlf_tab_and_wrap` (каждый байт видимых строк,
UTF-8/CRLF/таб/перенос, editable и read-only) и `clicks_land_where_geometry_says` (реальные
клики TextEdit). Опровергло бы: egui перестанет делить `Arc<Row>` между склейкой и детьми (на
результат не влияет — ряды склейки самодостаточны).

**Р2.2 Прокрутка к строке — `scroll_with_delta` по вертикали, а не `scroll_to_rect`.**
`scroll_to_rect` с выравниванием (`Top`) добавляет `item_spacing` (строка встаёт на 8 px ниже
верха) и считает цель по **обеим** осям — горизонтальная прокрутка съезжает на `item_spacing`
(egui 0.37 `scroll_area.rs`, ветка `if let Some(align)`). Сдвиг в экранных координатах через
`Ui::scroll_with_delta(vec2(0, dy))` не трогает горизонталь, `Top` ставит строку ровно к верху,
`IfNeeded` — минимальный сдвиг без запаса; анимация — та же `Style::scroll_animation`. При
одновременных `goto` и `scroll_to_line` прокрутка к каретке не подаётся (иначе дельты egui
сложились бы): «последняя команда побеждает» — `goto` очищает отложенную прокрутку, а прокрутка
после `goto` подавляет его прокрутку к каретке. Тесты `scroll_to_line_keeps_cursor_selection_and_focus`,
`scroll_commands_last_wins_and_work_on_the_first_frame_after_set_text`. Опровергло бы: смена
семантики `scroll_with_delta` в egui (знак, анимация) — тесты `Top`/`IfNeeded` поймают.

**Р2.3 Границы hit-test.** (1) Ниже последней строки документа дальше 5 точек —
**конец документа**, как `Galley::cursor_from_pos` (`VMARGIN`) и клик TextEdit (в §6 было «эта
строка»: оракулом выбран клик). (2) Справа от CRLF-строки — конец содержимого (перед `\r`), как
в §6; TextEdit ставит каретку и после `\r` — расхождение задокументировано в rustdoc и в тесте.
(3) Точка ровно в середине глифа относится к следующей позиции (`Row::char_at`) — как у egui.
(4) В снимок попадают строки, ряд которых пересекает область текста с ненулевой высотой:
касание края — не видимость (иначе после `Top` первой видимой считалась бы предыдущая строка).
`visible_rows` не менялся (эталон). (5) `text_clip` — видимая область прокрутки ∩ клип `Ui`, а не
`TextEditOutput::text_clip_rect` (это прямоугольник галлеи: у пустого документа — нулевой
ширины). (6) Отклонённый пределом `max_len` кадр снимок не строит (раскладка показала текст,
который буфер уже вернул) — геометрия пуста до следующего кадра.

**Р2.4 `reset` разделён на `reset_state` и `reset_scroll`;** `load_text` с `keep_scroll`
переносит каретку **без** прокрутки к ней (`reveal_cursor = false`), иначе каретка в начале
вела бы к прокрутке в начало. Заказанный прежней заменой сброс прокрутки (до `show`)
сохраняется (`|=`). `set_text` = `load_text(LoadOptions::new())` + полная перестройка подсветки
(как раньше: `highlight_builds` обнуляется — эталон 2.0); `load_text` кеш не сбрасывает —
перелексирует только отличающиеся строки (тест со счётчиком лексера: одна строка).

**Р2.5 `Saved::SameAsText`** в read-only: копия создаётся в `ensure_saved_copy` — в начале
`show` и в `begin_edit` (через него идут все программные правки и замены поиска), если
`read_only` уже снят. Пользовательский ввод возможен только в `show`, программный — только через
`begin_edit`, поэтому до первой правки копия гарантированно снята с неизменённого текста.

**Р2.6 `ViewMode` пока с одним вариантом `TextEdit`** (`#[non_exhaustive]`): вариант `Virtual`
появится вместе с путём (этап 3) — без заглушки. `config.view` тоже на этапе 3.

**Р2.7 `EditorOutput::changed` после `set_text`** — документация обещала `true`, код давал
`false` (флаг ставился только программной правкой). Исправлено флагом `replaced`; рисование не
меняется (эталон 2.0 зелёный), отмечено в CHANGELOG как исправление.

**Р2.8 Тесты волны — `tests/viewer.rs`** (как в tasks.md: один exe на всю волну), хотя бриф этапа
повторил общее правило «в существующие файлы»: план волны явно заводит один новый файл, и
следующие этапы пишут туда же. Эталон 2.0 снят на коде до правок (отпечаток фигур, сборки,
задержка перерисовки) — стенд без синхронизации модификаторов, иначе она будит egui каждый кадр.

### Этап 3 (2026-11-11) — прототип `Virtual` и замер

**Р3.0 Решение go/no-go: ИДЁМ.** Замер `virtual_readonly_megabytes` (release, цифры —
`code-editor/docs/IMPLEMENTATION.md`, «Virtual: замер»), псевдокод C 1/4 МиБ, худший из двух
раундов AB/BA: холодный кадр 9.1 / 12.1 мс (порог 30 / 100); кадр прокрутки на страницу медиана
1.03 мс, максимум 1.72 мс (порог 4 / 12); простой ≤ 0.06 мс (порог 1); прыжок в конец 4 МиБ
33 мс (порог 150); память сверх текста 1.3 / 4.3 МиБ (порог 9.5 / 14). Фальсификатор вердикта (а)
не сработал: TextEdit read-only 4 МиБ — холодный кадр 1.2–2.1 с и 342 МиБ сверх текста (порог
фальсификатора 300 мс и 100 МБ). Этап 4 может начинаться. **Условие переворота:** повторный
замер (этап 4 «пороги держатся», 13.2) показывает, что `Virtual` с выделением/поиском/AccessKit
выходит за любой порог §10 на реалистичном документе, или паритет-тесты этапа 4 требуют держать
глифы всего документа (тогда — назад к (А) с обрезкой копий, `Virtual` в отдельную волну).
Известный провал вне порогов: одна строка 1 МиБ — 1.6–2.5 с и 245 МиБ у обоих путей (`Virtual`
раскладывает видимую строку целиком); лечение — горизонтальный срез длинной строки, отдельно.

**Р3.1 Высота ряда — высота пробной галлеи шрифта, не `Fonts::row_height`.** `row_height`
не округлён к пикселям (16.3 при 14 pt), а раскладка строки и склейка TextEdit ставят ряды по
округлённой высоте (16.0). С `row_height` строки `Virtual` расходились с TextEdit на 0.3 px на
строку (тест `virtual_geometry_matches_the_text_edit_path_without_wrap` это поймал). Берётся
`probe.rect.height()` той же пробы `"|"`, что следит за сменой атласа.

**Р3.2 Лексер — фронт с контрольными точками каждые 32 строки.** Кандидаты: (а) `Vec<LineState>`
на каждую строку; (б) разреженные точки + фронт; (в) без кеша — лексинг от начала до окна каждый
раз. (в) падает на кадре прокрутки в конце 4 МиБ (полный лексинг на кадр). (а) проходит, но
16 Б/строка — ещё 3 МиБ на 4 МиБ коротких строк, то есть удвоение памяти сверх текста. (б):
память `LineState` на 32 строки, цена состояния до фронта ≤ 31 строки лексинга (микросекунды);
окно, начинающее с фронта, двигает его бесплатно. **Вердикт: (б).** Замена документа
(`load_text`) откатывает фронт к контрольной точке не позже первой изменённой строки (общий
префикс memcmp); цепочка замен между кадрами сводится к минимуму строк; любая иная смена
ревизии (правка после снятия `read_only`) — полный сброс. Тест — оракул последовательного
лексинга в любом порядке доступа и после отката (`viewer::lexer::tests`).

**Р3.3 Окно галлей — `HashMap<строка, галлея>` с LRU по кадру показа.** Раскладываются видимые
строки ± 2; окно держит показанные + запас max(2×видимые, 128), вытеснение — когда переросло
вдвое (без работы в каждом кадре), строки текущего кадра не вытесняются. Смена текста, языка,
цветов, шрифта, `ppp` или атласа (проба) очищает окно. Ширина содержимого — max(самая длинная
строка в символах × ширина цифры, ширина разложенных строк); счёт по индексу строк раз на
ревизию (без обхода текста), растёт монотонно — оценка не учитывает табы/широкие символы.

**Р3.4 Позиции строк — `f64` от верха видимой области.** `y(строка) = верх области + (строка ×
ряд − смещение)` в `f64`: одна потеря точности `f32` на кадр, общая для всех строк, поэтому
соседние строки не расходятся. Сама прокрутка egui — `f32` (ограничение ~10⁶ строк осталось,
документировано в `EditorConfig::view`).

**Р3.5 Переход между путями.** Вход в `Virtual` освобождает раскладку TextEdit (кеш подсветки,
`RowMap`) и `TextEditState` (с undo — копиями текста), `reset_state` — при возвращении TextEdit
начнёт с каретки редактора. Кадр TextEdit освобождает состояние `Virtual`. Счётчик
`highlight_builds` переживает освобождение. Эталон «нулевого влияния» зелёный (общий
`gutter_row` и `scroll_shift` вынесены без изменения фигур и `Id`).

**Р3.6 Прокрутка командой доходит через два кадра** (egui применяет смещение анимации в начале
следующего прохода, даже при `ScrollAnimation::none()`); как и у TextEdit-пути. Замер считает
«кадром прокрутки» кадр, показавший новую страницу, кадры команды — отдельно (~0.05 мс).

**Р3.7 Чего в этапе 3 нет (структура допускает, этап 4):** выделение и drag, клавиатура и
`set_focus_lock_filter`, мигание каретки (сейчас статичная в фокусе — без перерисовок),
копирование, поиск (подложки и панель), AccessKit, `hint_text`. Ввод — один `interact` на
видимую область (`ids.text`), каретка по клику через `EditorGeometry::pos_to_offset`.

### Этап 4 (2026-11-11) — паритет `Virtual` с TextEdit только для чтения

**Р4.1 Поиск по большому документу — порции по байтам на UI-потоке.** Кандидаты:
(а) синхронный проход, как у TextEdit-пути; (б) фоновый поток над `Arc`-копией текста;
(в) возобновляемый проход порциями фиксированного размера за кадр; (г) поиск только по
видимому окну. Эталон: оракул — прежний `visit_matches` по всему тексту (те же диапазоны,
`char_matches`, `truncated`); требование — кадр не блокируется, поиск по всему документу,
ноль перерисовок после конца. (а) падает на «не блокирует»: TextEdit-путь на 4 МиБ — кадр
0.4–0.9 с (замер). (г) падает на «по всему документу» (счёт, F3 за экраном). (б) проходит,
но копия текста на ревизию, синхронизация и отмена — больше кода, чем выигрыш при ≤ 4 мс
кадра у (в). (в) проходит: окно порции продлевается на наибольшую длину совпадения в
байтах (у сравнения по lowercase — 4 байта на символ запроса), принимаются совпадения с
началом в порции, поэтому решения те же, что у одного прохода (тест на всех размерах
порции 1…61 байт с расширениями `İ`/`ẞ`/`K`, границами слов и пределом). **Вердикт: (в)**,
512 КиБ за кадр: 4 МиБ — 9 кадров по ≤ 3.9 мс (самое медленное сравнение). «Найти далее»
до конца прохода откладывается до его конца (`pending_find`), публичный `find_next` и
`refresh_search` остаются синхронными (явный вызов хоста). Переворот: кадр порции > 12 мс
на реальном железе — уменьшить порцию или считать её по времени.

**Р4.2 Каретка не мигает (отклонение от §10 «мигание как у TextEdit»).** Кандидаты:
(а) мигание через `request_repaint_after`, как у редактируемого TextEdit; (б) статичная
каретка в фокусе; (в) без каретки, как у TextEdit только для чтения. Эталон: оракул —
TextEdit read-only (каретку не рисует, эталон 2.0: `focused-idle` без перерисовок) и
правило проекта «ноль перерисовок в простое». (в) падает: навигация с клавиатуры невидима.
(а) падает на правиле простоя (2 перерисовки в секунду в фокусе). **Вердикт: (б)** — тест
`virtual_idle_needs_no_repaint_with_focus_selection_and_open_search`. Переворот: просьба
потребителя о мигании — включить по `visuals.text_cursor.blink` через одну
`request_repaint_after`.

**Р4.3 Паритет мыши и клавиатуры без склейки документа.** Правила egui (слово, строка,
↑/↓ по x, Ctrl-слово, Home/End, Shift-клик, drag словами/строками) применяются к срезу
из одной-трёх строк вокруг каретки: границы слов UAX #29 всегда проходят по разрыву строки
(WB3a/WB3b), «следующее слово» не уходит дальше начала соседней строки. Публичные функции
egui (`ccursor_next_word`/`ccursor_previous_word`) вызываются как есть на срезе; закрытые
(`select_word_at`, `select_line_at`, `extend_granular_select`, `pointer_interaction`,
счёт кликов нажатия `press_click_count`) перенесены локально без изменения правил; серия
пустых строк у `select_line_at` обходится по символам, как у egui. Каретка по точке — как
`cursor_from_pos` склейки (справа от CRLF-строки — после `\r`, выше/ниже документа больше
5 точек — начало/конец), строка вне окна раскладывается по требованию. Оракул — тесты
`virtual_mouse_selection_matches_the_text_edit_path` (клики, Shift-клик, drag, двойной и
тройной клик на всех строках, drag словами) и
`virtual_keyboard_navigation_and_copy_match_the_text_edit_path` (~120 клавиш). Найдено:
двойной/тройной клик справа от CRLF-строки TextEdit egui 0.37 не переживает (переполнение
`CharIndex` в `select_word_at`, отладочная сборка); `Virtual` ограничивает колонку
(тест враждебных входов). Тройной клик одним кадром egui считает и двойным (слово
побеждает у обоих путей) — тесты дают третий клик отдельным кадром.

**Р4.4 Автопрокрутка при drag и прокрутка за кареткой.** Кандидаты для drag: (а) каждый кадр
«показать строку под указателем» от вида кадра; (б) скорость × `stable_dt`, сдвиг без
анимации. Эталон: запаздывание egui — сдвиг кадра N виден в кадре N+1, анимация ещё позже
(Р3.6). (а) при пересчёте от устаревшего вида накапливает перелёт. (б) складывает сдвиги
и не зависит от вида — **вердикт (б)**; кадры просим, пока прокручивать есть куда. Прокрутка
за кареткой с клавиатуры — один сдвиг на событие от текущего вида (цель = вид + нужное,
идемпотентно и при анимации); все сдвиги `Virtual` ограничены достижимым диапазоном
(`Frame::reachable`): недостижимый сдвиг (центр строки 0 после `set_text`) заводил анимацию к
цели за краем, и следующая команда (PageDown) недолетала на 17 точек (тест это поймал).

**Р4.5 AccessKit без закрытого API egui.** `register_accesskit_parent` закрыт, поэтому узел
строки — дочерний `Ui` с явным `Id` (`scope_id`), `accessibility_parent(документ)` и ролью
`Label`; он ничего не размещает (пустой прямоугольник виджета — ввод и курсор не
перехватывает, тест). Строится, только если AccessKit включён (узел документа создался).

**Р4.6 Мелкие решения.** Выделение рисуется только в фокусе (как TextEdit), через
`paint_text_selection` egui на галлеях строк плюс полоса выделенного `\n` в полвысоты ряда
(как у склейки); копирование — `Event::Copy` и сырые Ctrl/Cmd+C, Ctrl+Insert, Copy (если
интеграция их не перевела); Tab/Esc не захватываются (фильтр фокуса `tab: false`,
`escape: false` до `host_keys` этапа 8). Повторный замер: пороги §10 держатся (цифры —
IMPLEMENTATION.md, «Повторный замер этапа 4»); фазы выделения и поиска замеряются
отдельными раундами — освобождение 1.26 ГиБ кучи TextEdit-прогона давало выброс холодного
кадра следующего прогона `Virtual` до 98–125 мс (опыт без этих фаз: 12–15 мс).

### Этап 5 (2026-11-11) — семантические диапазоны, события, подсказки, меню

**Р5.1 Имя хука подсказки — `symbol_hint(символ, диапазон, &mut Hint) -> bool` (design §3), а не
`hint_for(SymbolId) -> Option<Hint>` из запроса VectRE.** Кандидаты: (а) `hint_for -> Option<Hint>`
(как в запросе); (б) `symbol_hint(.., &mut Hint) -> bool`. Эталон: правило проекта «`Hint` —
переиспользуемый `&mut`-буфер» (`ListingSource::hint`, `HintCache`) и диапазон нужен хосту (один
символ — много вхождений). (а) заставляет аллоцировать `Hint` на каждый вызов и не передаёт диапазон.
**Вердикт: (б)**; смысл тот же, что просил VectRE. Хук зовётся один раз на символ до сброса кэша,
результат «нет подсказки» тоже кэшируется (пустой `Hint`) — отсчёт задержки для такого символа
больше не запускается.

**Р5.2 «Под указателем» — символ, а не позиция каретки (`EditorGeometry::char_at`).**
`pos_to_offset` отдаёт позицию каретки: правая половина последней буквы имени уже относится к
следующей позиции и выпала бы из диапазона. Кандидаты: (а) `pos_to_offset`; (б) `pos_to_offset` и
проверка соседних символов по `offset_to_rect` (`char_at`, `pub(crate)`); (в) ширина по `advance`.
(в) падает на табах/CJK; (а) — на правой половине. **Вердикт: (б).** Тот же `char_at` задаёт
`hovered_offset`, `ContextTarget::offset` и клик по символу. Тест
`hover_reports_symbol_offset_hand_and_underline_in_both_paths` (правая половина `r`).

**Р5.3 Перекраска `kind` в TextEdit-пути — хэш диапазонов строки.** `LineSpans` (срез слоя и начало
строки) идёт в `line_job` из обоих путей; `HighlightCache` хранит ревизию слоя и `span_hash` строки
(0 — перекрашивающих диапазонов нет). Смена ревизии пересчитывает хэши (O(строки · log диапазонов))
и перекладывает только строки с изменившимся хэшем: лексер заново не нужен (состояние строки от
слоя не зависит), `highlight_builds` не растёт. Диапазон не на границе символа (текст успел
измениться внутри кадра, слой ещё не очищен) молча пропускается — паники нет. `Virtual`: ревизия слоя
в `ViewKey` — окно сбрасывается. Пустой слой — ревизия 0, ни одной лишней операции (эталон
«нулевого влияния» зелёный). Тест — `highlight::tests::host_spans_recolor_only_lines_whose_span_hash_changed`
и `spans_recolor_tokens_in_the_virtual_window`.

**Р5.4 Двойной клик по ссылке: отмена выделения слова.** Кандидаты: (а) подавить события указателя
до TextEdit (невозможно: `PointerState` уже посчитан в `begin_pass`, TextEdit читает его, а не
события); (б) отключить TextEdit на кадр (`interactive(false)` — теряет фокус и каретку); (в)
восстановить `TextEditState` каретки начала кадра после `show` + `request_repaint` — **вердикт (в)**,
как в design §3; вспышка — один кадр. Распознавание: свой `ClickCounter` (копия счёта egui; второе
нажатие известно уже при нажатии) и `Response::double_clicked` при отпускании; точка нажатия — по
снимку геометрии прошлого кадра (скролл внутри одного кадра пренебрежим). В `Virtual` выделение не
происходит вовсе (`pointer_interaction` пропускается), фокус берётся. Событие `DoubleClick` — одно, на
кадре отпускания; клик того же кадра `symbol_clicked` не даёт. Enter — до показа: `consume_key` только
если каретка (внутри диапазона или сразу за его концом) в ссылке с символом, иначе Enter остаётся
виджету.

**Р5.5 Подсказка и меню без холостых кадров.** `HoverDelay<SymbolId>` (одна отложенная
перерисовка) → `HintCache` → `HintAt::pointer(root.with("symbol-hint"))`; отсчёт сбрасывается при
нажатой кнопке, открытом меню и смене слоя. Меню — `egui_popup::menu_at(root.with("context-menu"))`:
цель клика хранится, пока `menu_at` не вернёт `None` (закрыто пунктом, кликом снаружи, Esc);
`CloseOnClick`; содержимое — `EditorHooks::context_menu(ui, &ContextTarget)` (встроенные пункты
«Копировать/Копировать строку/Выделить всё» — этап 9). Событие `context` приходит и при
`context_menu = false`. Подсказки маркеров gutter — `hint_ui` (строки собираются, только когда
подсказка показана).

**Р5.6 (отменено ревью, РР.3) `EditorTheme` перестала быть `Eq`** (`OverlaySkin` содержит `f32` в тени): единственный
вариант без отдельной обёртки скина; ни один потребитель в репозитории `Eq` не использовал.

**Р5.7 `hovered_offset` и `hovered_symbol` — только при непустом слое.** Без слоя хост берёт
`geometry().pos_to_offset`; иначе hit-test O(строка) на каждый кадр наведения был бы платой за
несуществующую возможность (длинная строка 1 МиБ). Задокументировано в `EditorOutput`.

**Наблюдение (до этапа, не от слоя).** TextEdit-путь read-only в фокусе после клика с указателем над
текстом просит перерисовку каждый кадр (`repaint_delay = 0`) и без слоя диапазонов (проверено
отдельным прогоном); `Virtual` тих. Тесты этапа проверяют простой TextEdit-пути без фокуса.
Вынесено в открытые вопросы отчёта.

### Этап 6 (2026-11-11) — подсветка вхождений

**Р6.1 Ключ — «токена нет или идентификаторный класс», а не «токен идентификаторного класса».**
Кандидаты: (а) требовать токен из списка design §4; (б) разрешить слово без токена и с токеном
идентификаторного класса; (в) разбирать слово по тексту без лексера. Эталон: данные — ни один
встроенный лексер не выдаёт `TokenKind::Identifier` (`grep`: обычные идентификаторы остаются
промежутками «plain»), а `Language::None` токенов не имеет вовсе. (а) падает: с ним не подсветится
ни одна обычная переменная (в тесте первая же проверка — пусто). (в) падает на ключевых словах,
строках и числах (тест `keywords_numbers_and_punctuation_are_not_keys`). **Вердикт: (б)**:
слово — ключ, если токена в его начале нет (число без токена — не слово) или класс токена
`Identifier/Function/TypeName/Label/Import/Global/Local/Param/MacroCall`. Класс берётся лексингом
одной строки от её входного состояния (кеш подсветки в TextEdit, фронт лексера в `Virtual`),
ответ запоминается на слово и ревизию. Следствие: тип `int` в C — `TypeName`, а значит ключ.
Опровергло бы: встроенный лексер, начавший выдавать токены `Keyword` для идентификаторов.

**Р6.2 Каретка даёт ключ только в фокусе и без выделения.** Кандидаты: (а) всегда; (б) только в
фокусе и при пустом выделении. Эталон: в просмотрщике каретка стоит в начале документа с первого
кадра, пользователь её не ставил (design §4: «ключ из выделения не берётся»). (а) подсвечивает слово
в начале документа до первого клика; **(б)**. Указатель приоритетнее каретки; указатель над
пробелом или пунктуацией ключа не даёт — работает каретка.

**Р6.3 Поиск вхождений — по тексту видимых строк, предел 2048 за кадр.** Эталон: кадр без O(документ).
Совпадения — `match_indices` слова + проверка границ (`alnum | _`), кеш по (ключ, ревизия документа,
ревизия слоя, диапазон видимых строк): указатель, неподвижный над тем же словом, и прокрутка внутри
тех же строк ничего не пересчитывают. Предел нужен потому, что `range_rects` стоит O(строка) на
диапазон: на враждебной строке в 1 МиБ десятки тысяч вхождений дали бы квадрат. Совпадение в
строках и комментариях тоже рисуется (текстовое сравнение; документировано).

### Этап 7 (2026-11-11) — украшения, маркеры, inline, метки gutter, хук рисования

**Р7.1 Индекс диапазонов хоста — блоки по 64 с максимумом конца.** Кандидаты: (а) как у `spans`
(бинпоиск по `end`) — требует непересечения, а у диапазонов хоста пересечения допустимы (design §5);
(б) префиксный максимум конца — O(слой) при одном длинном диапазоне в начале; (в) блоки по 64 с
максимумом конца (`visit`: бинпоиск верхней границы по началу, пропуск блоков с максимумом ≤ начала
окна). **Вердикт: (в)** — обход O(n/64 + видимые), 10⁶ диапазонов + один на весь документ дают
кадр по числу видимых строк (тест `a_million_lines_of_layers_stay_visible_window_only`, подложек
ровно по числу видимых строк). Построчные слои (`LineHighlight`, `InlineText`, `GutterLabel`) —
отсортированные `Vec` и бинпоиск.

**Р7.2 Слои под текстом TextEdit-пути собираются после геометрии.** Они нужны в `Shape::Vec` на месте
`background` (под текстом TextEdit), а геометрия строится после него. Подложка строки каретки
вынесена из `decorations` в `TextPass::current_line`, `paint_gutter` отдаёт совпадения отдельным
вектором; порядок: фон строк хоста → строка каретки → диапазоны → совпадения → вхождения. При
пустых слоях набор и порядок фигур прежние (эталон 2.0 зелёный без правок).

**Р7.3 Каретка и хук: `paint_overlay` — над кареткой (отклонение от design §5 «хук → каретка»).**
Каретку TextEdit-пути рисует сам `TextEdit` до любого нашего кода; в `Virtual` порядок «хук ниже
каретки» потребовал бы передать хуки в замыкание прокрутки и вынести подчёркивание. Одинаковое
правило для обоих путей важнее: хук зовётся один раз за кадр после подчёркиваний и лежит над
кареткой (документировано в `EditorHooks::paint_overlay` и `layers.rs`).

**Р7.4 Имя `set_inline_suffix` (запрос VectRE и бриф этапа), а не `set_inline_texts` (design §9);**
тип данных — `InlineText` как в design. Несколько записей одной строки сливаются в одно задание
раскладки через пробел.

**Р7.5 Ширина под inline: накопленный максимум, вне `word_wrap`.** TextEdit-путь —
`Ui::expand_to_include_x` после `TextEdit::show` (по видимым рядам галлеи), `Virtual` — слагаемое
ширины содержимого (по галлеям окна); `Layers::grow_extent` хранит максимум по ключу размера
шрифта, сбрасывается при замене документа, правке и смене слоя (монотонно между ними — тест
`inline_text_is_painting_only_and_widens_the_scroll_area`: максимум прокрутки не меняется, когда
inline-строка ушла за край). При переносе строк расширение отключено: оно включило бы
горизонтальную прокрутку у перенесённого текста; inline тогда просто обрезается областью.

**Р7.6 Колонка меток правее полосы маркеров и левее номеров;** ширина — `max(самая длинная метка,
gutter_label_min_chars ≤ 32) × ширина цифры + 8` (`Metrics::label_width`, входит в `gutter_width`),
текст обрезается по своей колонке; метки задают видимость gutter. Глиф `Custom` центрируется по
чернилам (`ink_centered`) в той же точке, что и точка маркера (левые 14 px), размер ≤ 13 pt.
Данные хоста (`LineHighlight`, `RangeHighlight`, `InlineText`, `GutterLabel`) — открытые поля
(design §12), не `#[non_exhaustive]`; чисел с плавающей точкой в них нет, так что NaN/∞ входить
нечему (числовые поля конфигурации — `usize`, предел 32).

### Этап 8 (2026-11-11) — клавиши хоста

**Р8.1 Свой проход по `events`, а не `consume_shortcut`.** Кандидаты: (а) `input_mut(consume_shortcut)` по
отсортированному списку; (б) один проход по событиям кадра. Эталон: `consume_shortcut` возвращает `bool` и
удаляет *все* совпавшие события — нужно удалить ещё и следующий `Text` *именно этого* нажатия и отдать хосту
каждое нажатие (автоповтор) отдельно. (а) этого не умеет. **Вердикт: (б)** — сначала неизменяемая проверка
«есть ли совпадение» (кадр без совпадений не мутирует `input`), затем один проход с пересборкой вектора событий;
специфичность — по числу модификаторов сочетания (`weight`), без сортировки и аллокаций на кадр. Совпадение —
`Modifiers::matches_logically`, как у `consume_key` (лишние Shift/Alt события не мешают, поэтому Shift+N
различается только через более специфичное сочетание). `Text` удаляется по *модификаторам события* (нет
`ctrl`/`command`/`alt`), а не сочетания: Alt+N, совпавшее с сочетанием N, своего `Text` не имеет, и чужой
`Text` рядом не удаляется; удаление не заходит за следующее нажатие.

**Р8.2 Esc/Tab — фильтр фокуса виджета, возврат фокуса на первом кадре.** `Memory::begin_pass` читает фильтр
фокусного виджета *прошлого* кадра, а `set_focus_lock_filter` работает только со второго кадра фокуса
(`had_focus_last_frame`). Кандидаты: (а) только фильтр; (б) фильтр + возврат фокуса. На первом кадре с фокусом
(клик и сразу Esc) фильтр не знает о резервации, фокус уходит до `show`. **Вердикт: (б)** — тот же признак,
что у `search_escape` (`focused().is_none() && had_focus_last_frame`), но только для Esc; при попадании фокус
запрашивается заново. Путь TextEdit: `TextEdit::event_filter(host_filter(get_event_filter()))` (база сохраняет
`tab = true` от `code_editor()`); `Virtual`: тот же `host_filter` поверх фильтра просмотрщика. Без клавиш хоста
фильтр не трогается (эталон нулевого влияния). Tab зарезервировать можно тем же способом.

**Р8.3 Порядок кадра.** `claim_keys` (Esc поиска → `take_host_keys`) идёт *до* `begin_links` — иначе Enter у
ссылки поглотился бы раньше хоста; остальные сочетания поиска (`search_shortcuts`) остались на прежнем месте.
`search_shortcuts` разделён на `search_escape` и остаток; ранний `return` после Esc убран (Ctrl+F в том же
кадре, что и Esc, теперь тоже обрабатывается — различие невидимо).

**Р8.4 Позиция каретки — на начало кадра.** `HostKey::cursor/offset/symbol` — состояние до обработки кадра
виджетом (то, что видел пользователь в момент нажатия). Автоповтор — отдельные `HostKey`.

### Этап 9 (2026-11-11) — выделение по gutter, встроенное меню, подписи

**Р9.1 Один виджет на весь gutter, создаётся до виджетов рядов, применяется после снимка геометрии.**
Кандидаты: (а) виджет на видимый ряд (как breakpoint); (б) один виджет gutter. Эталон: перетаскивание живёт на
виджете нажатия; id ряда — по слоту кадра, прокрутка меняет его смысл. **Вердикт: (б)**, `Sense::CLICK | DRAG`
без `FOCUSABLE` (клик не отнимает фокус и не добавляет остановку Tab). Создан до виджетов рядов, чтобы маркеры
и breakpoint лежали выше; `breakpoint_clicks` + `gutter_line_select` → виджет выделения начинается правее
`MARKER_STRIP` (14 px), а виджет breakpoint ряда сужен до неё; маркеры без breakpoint остаются hover-виджетами
на всю ширину (проверено тестом: клик по номеру строки с маркером выделяет). Нажатие распознаётся по
`primary_pressed && (hovered || is_pointer_button_down_on)` — нажатие и отпускание в одном кадре снимают второе,
но оставляют первое. Строка — по снимку геометрии *этого* кадра (`line_at_y`, при drag — с упором в крайнюю
видимую строку). Эффект: путь TextEdit кладёт каретку в `TextEditState` и `self.cursor`, `Virtual` — в
`self.cursor`; фокус запрашивается *после* виджета текста (его создание снимает фокус при нажатии «в стороне»);
`request_repaint` только при смене выделения. Якорь Shift-клика — выделение последнего жеста, пока оно не
менялось (иначе — строка `secondary` текущего выделения). Автопрокрутки при drag за краем нет (документировано).

**Р9.2 Правая кнопка не меняет выделение — сверкой состояния `TextEdit`, а не `output.cursor_range`.**
`TextEditOutput::cursor_range` отстаёт от указателя на кадр (проверено отладочным прогоном: на кадре нажатия
он ещё старый), поэтому условие «выделение сдвинулось» по нему не срабатывало. **Вердикт:** при жесте
правой кнопки над текстом (`secondary_gesture`, только при `context_menu`) читается `TextEditState` и, если его
каретка отличается от `self.cursor`, возвращается `self.cursor` (как откат двойного клика по ссылке);
`Virtual` пропускает `pointer_interaction` и автопрокрутку.

**Р9.3 Разделитель меню — `EditorHooks::has_context_menu` (умолч. `true`, у `()` — `false`).** Кандидаты:
(а) всегда рисовать разделитель — у `()` меню кончалось бы им; (б) мерить вывод хука — повторный вызов хука
или лишняя резервация высоты; (в) метод-признак. **Вердикт: (в)**; умолчание `true`, потому что типичный хост,
переопределяющий `context_menu`, хочет разделитель. Цена: хост только с `symbol_hint` и включённым
`context_menu` получит лишний разделитель, пока не переопределит метод.

**Р9.4 «Обход меню в read-only по стандарту» — открытие меню с клавиатуры.** Задание неоднозначно; принято как
стандартные клавиши ОС для контекстного меню: `Key::Menu` и Shift+F10 у сфокусированного редактора (только при
`context_menu`, иначе клавиши не поглощаются), меню встаёт у левого низа каретки (левый верх области текста,
если каретка не видна), `EditorOutput::context` приходит и тогда. Для режима только чтения это единственный
способ без мыши. Если имелось в виду иное — открытый вопрос.

**Р9.5 Пункты меню.** «Копировать» — `target.selection` на момент открытия (правый клик выделение не меняет),
«Копировать строку» — содержимое строки под указателем *без* перевода строки (в отличие от выделения по
gutter), «Выделить всё» — через `navigate` (применится со следующего кадра, как `goto`). После любого
встроенного пункта фокус возвращается редактору (нажатие в меню сняло его при создании виджета текста). Подписи
других новых элементов этапов 5–9 с пользовательским текстом не найдены (хардкод-строк нет: подсказки маркеров
и символов — данные хоста; узлы AccessKit — без имён); добавлены только `copy`/`copy_line`/`select_all`.

### Этап 10–11 (2026-11-11) — мост темы, демо и снимок

**Р10.1 Классы токенов в мосте — тон пресета, подтянутый `readable_on` до 4.5:1.** Кандидаты: (а) оставить цвета пресета
(как было в мосте для старых классов); (б) подтянуть все классы к фону и подложкам; (в) брать цвета из палитры. Эталон —
данные: на `SlateRider` (ground `#2F343E`, светлее пресетного фона) часть классов пресета (`param`, `preprocessor`) дала
контраст ниже 4.5:1; на светлых паках аналогично. (в) ломает «семантику синтаксиса остаётся в пресете» и перекрашивает
классы одного оттенка в оттенки палитры. **Вердикт: (б)** для всех классов, кроме `dim` (≥ 3:1, `muted`). Проверяется на
чистом фоне, подложке `occurrence` и `current_line`; подложка поиска — только для `plain` (тёплая подложка `warn`
заставляла сдвигать каждый тёплый класс и стягивала `function` и `import` в один тон на `SlateRider`). Опровергло бы:
паки с фоном, при котором 4.5:1 недостижимо без потери тона.

**Р10.2 Светлый пресет: `global` ≠ `function`.** В светлом `ListingTheme` `symbol` и `function` равны (20, 60, 200), и тест
различимости классов по всем пакам упал на `day-rider` (расстояние 0). Кандидаты: оставить паритет с листингом и ослабить
тест; развести цвета в пресете редактора. **Вердикт: развести** — в редакторе оба класса — ссылки, различимость важнее
паритета с одним светлым цветом листинга: `global` = (95, 55, 195). Тёмный пресет не менялся.

**Р11.1 Снимок `c-readonly` держит `RawInput::focused = true`.** Окно снимка не получает фокус ОС, а без него egui
снимает фокус виджета, и выделение `Virtual` (как и `TextEdit`) не рисуется — выделение пропало на первом снимке при
`has_focus() == false`. Сценарий ввода идёт через `App::raw_input_hook` и не прекращается после запроса снимка (иначе
фокус терялся именно в кадре снимка). Само поведение (выделение рисуется только в фокусе) — как у `TextEdit`, не дефект.

## Решения ревью (этап 12, 2026-11-11)

Ревью — по коду, не по отчётам исполнителей: три независимых чтения (геометрия + `Virtual`; слои,
поиск, клавиши хоста, gutter; API, документация, мост kit, overlay/hint) и собственная проверка
спорных мест прогоном. Каждое исправление — с регрессионным тестом (красным на коде до правки —
проверено откатом правки, где это было возможно).

**РР.1 Наблюдение этапа 5 («TextEdit read-only в фокусе просит перерисовку каждый кадр») — не
дефект, вердикт: оставить.** Причины перерисовки (`Context::repaint_causes`) — только
`egui-0.37.0/src/containers/scroll_area.rs:832/833/1611`: `animate_bool_responsive` появления
плавающих полос прокрутки и их подсветки при наведении на `ScrollArea`. Анимация конечна —
12 кадров (≈ 0.2 с при 60 Гц) — и одинакова без клика (только наведение), с фокусом и без, в обоих
путях; после неё `repaint_delay = MAX`. Исполнитель смотрел окно короче анимации. Тест
`read_only_focused_with_pointer_over_text_settles_in_both_paths` (оба пути, клик/наведение:
затихание ≤ 20 кадров и 10 кадров тишины). Переворот: ноль кадров и на наведение — это стиль egui
(`ScrollStyle::floating`, анимации), не код редактора.

**РР.2 Эталон «нулевого влияния» был слаб на вводе мыши** (только `request_focus`, `goto`, `Text`,
поиск, ↓). Дополнен `zero_impact_interaction_baseline_without_new_features`: наведение, клик,
Shift-клик, `Copy`, двойной и правый клик, колесо, PageDown, Shift+↓, Enter, буква, Ctrl+A, копия
всего документа (дважды), Esc, клик по gutter — editable, read-only и перенос. Значения сняты
**на коде до волны** (временный `git worktree` HEAD 90f8428, тот же сценарий и отпечаток) и
совпали с текущим кодом побитово с первого прогона: нулевое влияние подтверждено и для мыши.

**РР.3 `EditorTheme` снова `Eq`.** Р5.6 опирался на неверный факт: `OverlaySkin` чисел с плавающей
точкой не содержит (12 `Color32`, `epaint::Shadow` из целых, `u8`, `bool`). `OverlaySkin: Eq` —
добавление, не ломает; ломающее изменение волны снято, README/CHANGELOG исправлены. Тест
`editor_theme_and_overlay_skin_stay_eq`.

**РР.4 Клавиши хоста: Tab.** (а) Зарезервированный Tab на первом кадре с фокусом уводил фокус:
`begin_pass` выставил направление по фильтру прошлого кадра, а Р8.2 возвращал только Esc. Теперь
поглощённый Tab гасит направление (`move_focus(FocusDirection::None)`) до создания виджета текста.
(б) `host_filter` ставил `tab`/`escape = true` для сочетаний с любыми модификаторами — резервация
Ctrl+Tab или Shift+Esc отнимала у `Virtual` обычные Tab (ловушка фокуса: просмотрщик Tab не
обрабатывает) и Esc. Фильтр ставится только для сочетания без модификаторов (по
`matches_logically` оно ловит и Shift+Tab); Shift+Tab отдельно — через (а). Тесты
`tab_as_a_host_key_keeps_focus_even_on_the_first_focused_frame`,
`modified_tab_or_escape_host_keys_leave_plain_tab_and_escape_to_egui`, `host_keys::tests`.

**РР.5 `Virtual`: пустое окно после замены на более короткий документ.** С `keep_scroll` кадр замены
брал смещение прошлого документа (окно `first = lines`, пусто), egui ограничивает смещение в конце
кадра без перерисовки, а `Virtual` (в отличие от TextEdit, Р2.4) кадр не просил. Теперь
`program_changed` просит один кадр. Тест `virtual_shorter_replace_keep_view_repaints_into_a_filled_window`
(документ короче прокрутки, но выше области — полосы не анимируются и дефект не маскируют).
Попутно `ScrollArea` пути `Virtual` — `content_margin(0)`: отступ из стиля сдвигал строки
относительно `viewport` (`virtual_ignores_the_style_scroll_content_margin`).

**РР.6 `Virtual`: копия и страницы за кадр.** Сырое Ctrl+C и `Event::Copy` одного кадра (eframe web
шлёт оба) копировали выделение дважды — теперь одна копия на выделение за кадр
(`virtual_copy_key_and_copy_event_in_one_frame_copy_once`). Несколько PageUp/PageDown за кадр
перезаписывали сдвиг (вид — страница, каретка — две), PageDown+↓ мог увести каретку за край —
сдвиги складываются, затем доводка `IfNeeded`
(`virtual_several_page_keys_in_one_frame_keep_the_caret_on_screen`).

**РР.7 Враждебные входы: цена кадра на длинной строке.** (а) `EditorGeometry::range_rects`/
`offset_to_rect`/`pos_to_offset` считали колонку `chars().count()` от начала строки на каждый
запрос: подложки вхождений (≤ 2048), совпадений (≤ 10⁴), подчёркиваний на строке в 1 МиБ — до
10⁹–10¹⁰ операций на кадр. Кандидаты: обход отсортированных диапазонов бегущим курсором (новый API
у каждого вызывающего); отсечение по x (ASCII-строка целиком на экране не лечится); индекс строки
снимка. Вердикт — `LineChars` в `GeometryLine`: ASCII — O(1), длинная не-ASCII — отметки каждые
4 КиБ (O(4 КиБ) на запрос), строится раз за кадр в `push` (без аллокаций у коротких строк). Оракул —
`geometry::tests::line_chars_match_direct_counting`. (б) Перекраска `kind`: `line_job` перебирал все
диапазоны строки на каждый токен — теперь бинарный поиск по слою (`recolors_in`, оракул
`recolors_in_matches_filtering_all_recolors`). (в) Порционный поиск считал символы только на
совпадениях — кадр, нашедший далёкое первое совпадение, считал весь пропущенный кусок; счёт
догоняет порцию (`search_in_portions_matches_one_pass_for_every_budget` проверяет `counted ≥ from`).
(г) `total_chars` — из индекса строк, а не счётом хвоста несколько раз за кадр.

**РР.8 Мелкие исправления.** Gutter: нажатие ниже последней строки сбрасывает якорь
(`gutter_drag_from_below_the_document_does_not_reuse_the_old_anchor`). Поиск: ждущий F3 при потом
выключенном `search_enabled` двигается сам (было: бесконечные кадры —
`virtual_pending_find_completes_after_search_is_disabled`); `invalidate_highlighting` сохраняет
ждущий F3 (`virtual_pending_find_survives_invalidate_highlighting`). `egui-hint` `on_focus`:
состояние фокуса ведётся и при открытой подсказке наведения (`typing_while_hovered_dismisses_focus_hint`).
Мёртвый счётчик `LexFront::lexed` удалён; устаревшие rustdoc (`load_text` в `Virtual`,
`replace_text_keep_view` — построчные слои, ключ окна — ревизия `spans`, `set_spans` — «первый после
сортировки», `host_keys` — Tab) исправлены.

**РР.9 Именование для VectRE.** Имена дизайна остаются (Р5.1, Р7.4); добавлены `#[doc(alias)]` —
поиск rustdoc находит API по именам запроса без дублирования: `set_symbols`, `hint_for`,
`first_visible_line`, `host_key`, `context_menu`. README — раздел «Breaking changes (unreleased)»:
`symbol_clicked`/`symbol_activated` несут `SymbolEvent` (`.symbol`), `host_keys: Vec<HostKey>`,
inline — только текст; список `#[non_exhaustive]` дополнен.

**РР.10 Мост kit — визуальное изменение прежних классов.** `readable_on(.., 4.5)` теперь применяется и
к старым классам (`keyword`…`punctuation`), `current_line`/`search_match` — из палитры. Вердикт:
оставить (контраст по всем пакам — правило проекта), но это изменение вида у прежних потребителей —
отмечено «Изменено (визуально)» в CHANGELOG kit и `code-editor`. Светлый `global` (95, 55, 195) —
оставить: отличим от `keyword`/`function`, тест различимости классов по пакам зелёный.

**Не исправлено (вердикты).**
- Выделение на строке в 1 МиБ: `paint_text_selection` egui (`Arc::make_mut`) копирует галлею
  выделенной строки каждый кадр — как у TextEdit; часть известного провала «одна строка 1 МиБ»
  (Р3.0, горизонтальный срез — отдельная работа).
- Аллокации кадра показа `Virtual` (строка пробы `"|"` для `layout_no_wrap`, `filtered_events` в
  фокусе, `Vec` подложек) — O(1) мелких аллокаций на кадр, в простое кадров нет; пул не заводим.
- `Scan::ascii = text.is_ascii()` — один SIMD-проход на новый запрос (≤ 4 МиБ — доли мс).
- `HoverDelay::set_delay` проверяет `is_finite() && >= 0` вручную (совпадает с
  `sanitize::non_negative_or`; крейт вне волны); верхнего предела нет — выбор хоста.
- Подсказка по фокусу взводится и при программном `request_focus` (фокус не от указателя) — по
  design Этапа 0.
- Снимок `docs/assets/c-readonly.png` актуален (метки адресов, «▶», фон строки, вхождения `status`,
  inline-комментарии, подсказка в скине); выделение на нём не различимо — пересъёмка вместе с
  повторным замером в этапе 13.
