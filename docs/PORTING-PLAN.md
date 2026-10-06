# egui-custom-mods — что заимствуется из `Dear-imgui-custom-mod` и с чего начать

Дата: 2026-09-18. Владелец: Oleksandr. Потребитель № 1 — VectRE (`D:\GitHub\Rust_Projects\VectRE`,
крейт `vect-ui`). Источник идей — `D:\GitHub\Rust_Projects\Dear-imgui-custom-mod\crate\src` (Dear ImGui,
Rust). Этот документ — задание агенту, который будет строить компоненты здесь.

## 1. Зачем

Штатные виджеты данных в egui — демо-уровня: `egui_extras::TableBuilder` кладёт виджет в каждую
ячейку с интервалами egui, не рисует сетку, держит ширины «первого кадра», скроллбар — поверх
текста; дерева, hex-просмотра, таблиц с сотнями тысяч строк, вкладок с бейджами и drag-reorder в
egui нет. У владельца всё это уже есть для Dear ImGui (`virtual_table`, `virtual_tree`, `disasm_view`,
`hex_viewer`, `code_editor`, `tab_control`, …). Здесь то же качество делается для egui — **по модели
и дизайну тех модулей, не переносом кода**: ImGui `DrawList` ↔ egui `Painter`, `ListClipper` ↔ свой
расчёт видимого диапазона по единому шагу строки, `TableFlags` ↔ свои `Config`-структуры.

## 2. Репозиторий и правила

- Cargo workspace `egui-custom-mods/`, один крейт на компонент: `egui-vtable`, `egui-dialogs`, `egui-tabs`, `egui-hex`,
  `egui-vtree`, `egui-code`, `egui-graph`, `egui-props`; общий фундамент `egui-mods-core`.
- Версии — как у потребителя: `egui = "=0.36.2"`, `epaint = "=0.36.2"`; `egui_material_icons = "=0.8.0"`
  (только там, где нужны иконки: стрелки сортировки, лупа). `edition = "2024"`, `rust-version = "1.99"`,
  `rust-toolchain.toml` — 1.99.0, rustfmt + clippy. `rustfmt.toml`: `newline_style = "Unix"`.
- Крейты **не знают потребителя**: никаких зависимостей на `vect-*`; цвета и шрифты приходят структурой
  темы (см. `TableTheme` ниже), потребитель заполняет её из своей темы.
- `unsafe_code = "deny"`; обоснованные локальные исключения — по актуальному `AGENTS.md`.
  `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
  && cargo test --workspace` — зелёные перед каждым коммитом.
- Никогда не писать egui-сигнатуру по памяти: egui ломает API каждый квартал. Читать исходники в
  `~/.cargo/registry/src/index.crates.io-*/{egui,epaint,egui_extras}-0.36.2/` (`grep -n "pub fn <name>"`).
- У каждого крейта — `examples/demo.rs` (окно с большим объёмом данных: 100 000 строк) для визуальной
  проверки без потребителя, и headless-тесты через `egui::Context::run_ui` с проверкой **фигур**
  (`FullOutput.shapes`): что рисуется только видимое, что ничего не выходит за rect, что скроллбар не
  пересекает текст. В тестах — сначала забрать `shapes` и вызвать `drop_without_applying_deltas()`
  (или очистить `textures_delta`), потом `assert!`: иначе красный тест паникует внутри
  `TexturesDelta::drop` и роняет весь тестовый бинарь. *Сейчас:* все тесты виджетов ходят через
  общий dev-крейт `egui-test-rig` (`Rig` + `FrameOutput`), который очищает дельты сам до возврата
  кадра; свой `RawInput`-цикл в тестах не пишется.
- Потребитель подключает крейты **живым path-dep** (`../egui-custom-mods/egui-vtable`), не пинит ревизии.
  Ломающее изменение API — с обновлением потребителя в тот же день; журнал изменений — `CHANGELOG.md`.
- Комментарии и доки — на русском, как в проектах владельца; коммиты — `feat(egui-vtable): …`, трейлер
  `Co-Authored-By: Claude <модель> <noreply@anthropic.com>`.

## 3. Порядок и что именно заимствовать

| # | Модуль-источник | Крейт | Потребитель в VectRE | Заимствуется |
|---|---|---|---|---|
| **1 — срочно** | `virtual_table` | `egui-vtable` | Сегменты, Функции, Импорты, Экспорты, Типы, Строки | `Row`-trait (значение/стиль ячейки, `compare`, фильтр), `ColumnDef` fixed/stretch/auto + align + min + sortable + hideable, `TableConfig` рамки/линии/плотность/режим выделения, кэш индекса, клиппер, заголовок с сортировкой и ресайзом, клавиатура, TSV-копирование |
| **2** | `confirm_dialog` + `chrome` (titlebar) | `egui-dialogs` | все модальные и инструментальные окна VectRE (Импорты/Экспорты/Типы, переименование, goto, подтверждения, ошибки) | заголовок с иконкой/названием/кнопками **без** треугольника сворачивания egui, перетаскивание только за заголовок, удержание внутри окна, модальная подложка (затемнение + блок ввода + Esc), фокус и Tab-порядок, ряд кнопок с default (Enter) / escape, стили Normal/Destructive, иконки Warning/Error/Info/Question примитивами, размер фиксированный или min/max, пресеты `confirm`, `prompt` (ввод строки/адреса с валидацией), `tool_window` (немодальное, только minimize/close, запоминает позицию по `Id`); `egui::Window`/`Modal` **не использовать** |
| 3 | `tab_control` | `egui-tabs` | вкладки открытых образцов | drag-reorder, overflow-выпадашка, **бейдж/индикатор состояния** на вкладке (анализ идёт), подтверждение закрытия, один hit-test |
| **4 — сделано 19.09.2026** | `hex_viewer` | `egui-hex` (спецификация `docs/superpowers/specs/2026-09-19-egui-hex-design.md`) | панель Hex, позже — память процесса | `HexSource` только для чтения (дырки, версия) + оверлей патчей с undo; `адрес │ данные │ текст` с радиксами/юнитами/кодировками и `Auto` bpr; слои: категории, регионы потребителя со слоями и торцами, автодетект строк/указателей/энтропии, поиск, патчи; overview-полоса; инспектор (целые/float/указатель/время/GUID/LEB128, CRC/энтропия выделения); поиск с масками и бюджетом; goto/история/закладки; прокрутка f64 до 2⁶⁴; кэш галлей с зондом атласа |
| 5 | `virtual_tree` | `egui-vtree` | Импорты по DLL, Типы→поля, Перекрёстки, образы проекта | арена узлов с генерационными id, плоский кэш видимых строк (пересборка только на expand/collapse), мультиколонки на общем `ColumnDef` из `egui-vtable`, выделение Ctrl/Shift |
| 6 | `code_editor` (read-only подмножество) | `egui-code` | панель C (псевдокод) | токенная подсветка, курсор/выделение/копия, поиск, фолдинг, спаны строка→адрес (клик по строке — переход) |
| **7 — сделано 19.09.2026** | `node_graph` + `force_graph` (инфраструктура) | `egui-graph` (спецификация `docs/superpowers/specs/2026-09-19-egui-graph-design.md`) | панель Graph (CFG), позже — редактор потоков задач | универсальный движок: `Graph<N>` + `Body` из спанов, Sugiyama (DFS-циклы, longest path, dummy, barycenter+transpose, Brandes–Köpf) с ортогональным роутингом по дорожкам и обратными рёбрами во внешнем канале, `Manual`/`LeftRight`, камера с плавным zoom, выделение/рамка/drag, пресеты ввода, клавиатура, hover-подсветка, LOD и кэш галлей, анимации, миникарта, DOT/SVG, фича `listing` |
| 8 | `property_inspector` | `egui-props` | свойства функции | позже |
| **9 — сделано 19.09.2026** | `disasm_view` | `egui-listing` (решение пересмотрено: **крейт**, спецификация `docs/LISTING-SPEC.md`) | листинг | `ListingSource` строит только видимые строки (zero-alloc `LineBuilder`), колонки `gutter │ arrows │ addr │ bytes │ code`, lane-packing стрелок, 11 классов токенов, symbol-highlight, переходы/история/Ctrl+G, панель xrefs to/from, комментарий `;` и rename `N`, закладки, маркеры `M`, drag-выделение, 7 форматов копирования, sticky header, streaming по адресам, Ctrl+wheel |
| — | `notifications`, `status_bar`, `nav_panel`, `file_manager`, `timeline`, `diff_viewer`, `theme`, `i18n`, `icons`, `fonts` | — | у VectRE свои | только идеи, не приоритет |

Фундамент `egui-mods-core` (аналог `utils`/`input`/`theme`): токены темы, клиппер (видимый диапазон по
шагу), кэш галлей по видимым строкам, модель выделения (`None | Single | Multi` с якорем и
Shift/Ctrl), карта клавиш, TSV/CSV-экспорт, `Id`-состояние через `ui.data_mut`. Выделять в core по мере
того, как второй крейт начнёт это повторять, не раньше.

## 4. ТЗ на `egui-vtable` (самое срочное)

### 4.1. Интерфейсы (VectRE будет звать ровно это)

```rust
pub trait TableRow {
    /// Текст ячейки в буфер (без аллокаций на кадр).
    fn cell(&self, col: usize, out: &mut String);
    fn row_style(&self) -> Option<RowStyle> { None }          // bg / fg / weak
    fn cell_style(&self, col: usize) -> Option<CellStyle> { None }
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering;
    /// Совпадение с фильтром (без учёта регистра — забота реализации).
    fn matches(&self, needle: &str) -> bool;
}

pub enum Sizing { Fixed(f32), Stretch(f32) /* вес */, Auto }
pub enum Align { Left, Right, Center }
pub struct ColumnDef { pub name: String, pub sizing: Sizing, pub align: Align, pub min: f32,
                       pub sortable: bool, pub mono: bool, pub hideable: bool }

pub enum Selection { None, Single, Multi }
pub struct Borders { pub outer: bool, pub inner_h: bool, pub inner_v: bool }
pub struct TableConfig { pub row_h: f32 /* 18 */, pub header: bool, pub borders: Borders,
                         pub row_bg: bool, pub selection: Selection, pub resizable: bool, pub hover: bool }

pub struct TableTheme { pub bg: Color32, pub fg: Color32, pub fg_dim: Color32, pub hair: Color32,
                        pub selection: Color32, pub hover: Color32, pub header_bg: Color32,
                        pub accent: Color32, pub font_mono: FontId, pub font_ui: FontId }

pub struct TableState { /* sort: Option<(usize, bool)>, widths, hidden, selected: BTreeSet<usize>,
                          anchor, scroll_row: f32, filter: String, index: IndexCache */ }

pub struct TableEvents { pub clicked: Option<usize>, pub double_clicked: Option<usize>,
                         pub activated: Option<usize> /* Enter */, pub context: Option<(usize, Pos2)>,
                         pub sort_changed: bool, pub selection_changed: bool }

/// `rows_version` растёт у потребителя при любой смене `rows` — ключ кэша индекса.
pub fn virtual_table<R: TableRow>(ui: &mut Ui, id: Id, rows: &[R], rows_version: u64,
    cols: &[ColumnDef], cfg: &TableConfig, theme: &TableTheme, state: &mut TableState) -> TableEvents;

impl TableState { pub fn scroll_to_row(&mut self, idx: usize); pub fn select(&mut self, idx: usize);
                  pub fn selected(&self) -> impl Iterator<Item = usize> + '_; pub fn set_filter(&mut self, s: &str); }
```
Индексы в `TableEvents`/`selected` — **в исходном `rows`**, не в отсортированном порядке.

### 4.2. Поведение

- Виртуализация: единый `row_h`; рисуются только строки `[first_visible, last_visible]`; собственная
  прокрутка (колесо, перетаскивание полосы, ↑ ↓ PgUp PgDn Home End); полоса прокрутки — **в отдельной
  полоске справа**, никогда поверх текста; `scroll_to_row`.
- Заголовок: подписи по выравниванию колонки; клик — сортировка (стрелка иконкой); повторный клик —
  обратный порядок; перетаскивание разделителя — ресайз не ниже `min`; ПКМ по заголовку — меню
  скрытия/показа колонок (`hideable`).
- Сетка: `outer` — рамка 1 px `hair`; `inner_h` — линия под строкой (`hair` с альфой ~60); `inner_v` —
  линии между колонками; `row_bg` — чередование (по умолчанию выкл.); hover — мягкая заливка;
  выделение — `selection` на всю строку; фокус — клавиатура работает после клика по таблице.
- Ячейки: `painter.text` с `Align`, обрезка по ширине с `…` и подсказка полным текстом при hover
  обрезанной ячейки; `mono` — `font_mono`; `RowStyle`/`CellStyle` перекрывают тему.
- Индекс: фильтр + сортировка кэшируются по ключу `(rows.len(), rows_version, filter, sort)`; **на кадр
  — ни одной сортировки и ни одного клона строки**.
- Копирование: `Ctrl+C` — выделенные строки TSV в `ctx.copy_text`; `Ctrl+A` — все (при `Multi`).
- Контекстное меню самого компонента нет — потребитель получает `context: (row, pos)` и рисует своё.

### 4.3. Тесты (headless, обязательны)

1. 10 000 строк в rect высотой 300 px → `Shape::Text` на колонку ≤ 20.
2. Ни одна фигура не выходит за rect таблицы (при ширинах 120 / 300 / 1100 px).
3. Полоса прокрутки не пересекает текст: `max x` текста ≤ `inner.right() − bar_w`.
4. Клик по заголовку меняет `state.sort` и порядок `clicked`-индексов; повторный — обратный.
5. Shift+↓ расширяет выделение; Ctrl+клик добавляет; `Single` — ровно одна строка.
6. Обрезанная ячейка получает `…`, а её полный текст — в подсказке.
7. Ресайз не опускает ширину ниже `min`.
8. Индекс не пересчитывается без смены ключа (счётчик `#[cfg(test)]`), пересчитывается при смене
   фильтра / сортировки / `rows_version`.
9. Пустая таблица и таблица из одной строки — без паник, сетка на месте.
10. Демо `cargo run -p egui-vtable --example demo`: 100 000 строк, сортировка по любой колонке, ресайз,
    фильтр — без заметных задержек (снимок окна — в отчёт).

### 4.4. Критерий приёмки

VectRE переводит на `egui-vtable` пять таблиц (Сегменты `Имя | Старт`, Функции `Имя | Старт | Длина`,
Импорты с группами по DLL, Экспорты `Имя | Адрес | Ординал`, Типы `Имя | Размер`) и удаляет
`egui_extras::TableBuilder` из `vect-ui`. Плотность 18 px, моноширинные числа справа, сетка, выделение
на всю строку, скроллбар в своей полоске — то, что на скриншотах владельца из Dear ImGui.

## 4a. ТЗ на `egui-dialogs` (второе по срочности)

Сегодняшняя база в VectRE — `crates/vect-ui/src/modal.rs` (окна Импорты/Экспорты 640×700 с minimize/close,
диалог переименования F2). Перенести идею в крейт и расширить:

```rust
pub struct DialogTheme { pub bg, pub title_bg, pub fg, pub fg_dim, pub hair, pub accent, pub danger, pub scrim: Color32, pub font_title, pub font_ui: FontId }
pub enum Icon { None, Info, Question, Warning, Error }        // рисуются примитивами painter'а, без шрифта
pub enum Size { Fixed(Vec2), Range { min: Vec2, max: Vec2 } }
pub struct DialogConfig { pub title: String, pub icon: Icon, pub size: Size, pub modal: bool,
                          pub closable: bool, pub minimizable: bool, pub draggable: bool /* за заголовок */ }
pub enum Verdict { Ok, Cancel, Closed }
/// Модальное окно: подложка на всё окно, ввод блокируется, Esc = Cancel, Enter = default-кнопка.
pub fn modal<R>(ctx: &Context, id: Id, cfg: &DialogConfig, theme: &DialogTheme, body: impl FnOnce(&mut Ui) -> R) -> (Option<Verdict>, Option<R>);
/// Немодальное инструментальное окно (Импорты/Экспорты/Типы): только minimize/close, позиция по Id.
pub fn tool_window<R>(ctx: &Context, id: Id, cfg: &DialogConfig, theme: &DialogTheme, body: impl FnOnce(&mut Ui) -> R) -> ToolWindowResult<R>;
pub fn confirm(ctx, id, theme, title, message, ok_label, destructive: bool) -> Option<bool>;
pub fn prompt(ctx, id, theme, title, hint, value: &mut String, validate: impl Fn(&str) -> Result<(), String>) -> Option<Verdict>;
```
Тесты: подложка перекрывает весь экран и перехватывает клик; Esc/Enter дают вердикты; окно не выходит
за экран при перетаскивании; `tool_window` помнит позицию между кадрами по `Id`; ничего не рисуется за
пределами окна; заголовок без треугольника (нет `Shape::Path`-треугольника в фигурах заголовка).

## 5. Как VectRE подключит

`Cargo.toml` воркспейса VectRE: `egui-vtable = { path = "../egui-custom-mods/egui-vtable" }`;
`crates/vect-ui/src/theme.rs`: `pub fn table_theme() -> egui_vtable::TableTheme` из `vect-theme`.
План VectRE: `docs/superpowers/plans/2026-09-18-ida-parity.md`, задачи A7 (подключение) и A8 (миграция).
