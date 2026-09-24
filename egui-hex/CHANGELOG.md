# Changelog

## Не выпущено

Аудит 23.09.2026 и новые возможности.

**Исправлено**
- `byte_at` брал байт из вида окна, собранного под патчи прошлого кадра: undo → новая правка →
  undo в одном кадре (и Ctrl+Z + ввод, и коммит нибла) воскрешали снятый патч. Окно теперь
  хранит сырые байты отдельно от вида с патчами.
- Источники около 2⁶⁴: переполнение `first * bpr` (паника в debug), потеря точности `f64`
  (курсор вне окна после goto, колесо не двигало на 2⁵⁸ строк). Прокрутка — точная строка `u64`
  + доля; вся арифметика строк насыщающая.
- Дырки: вызов `read` на байт дырки и бюджет только между чанками — миллионы вызовов за кадр на
  живой памяти. Новый `HexSource::next_readable`, бюджет проверяется и внутри чанка; документация
  `read` приведена к коду.
- Регионы, начинающиеся ниже `base`, «заворачивались» (`wrapping_sub`) и пропадали в стилях,
  overview и выделении двойным кликом.
- Delete/Backspace по выделению писал запись undo на каждый байт (256 записей — и старые
  правки молча терялись), ограничивал откат 1 МиБ; теперь одна групповая запись и обход только
  патчей диапазона.
- Вставка в текстовую колонку разбиралась как hex («Cafe» → `CA FE`); обрезка пробелов
  непоследовательна; непредставимые символы молча становились `?`.
- `write_bytes` читал источник дважды на байт — теперь один блок; redo правки в дырке ничего
  не делал.
- Overview пересчитывал всю энтропию на любую правку (мигание) и цвета регионов по версии
  патчей.
- Копирование до 64 МиБ синхронно и молча обрезалось.
- NaN/∞ в `font_size`, `overview_width`, `search.budget_ms` (паника `Duration::from_secs_f32`).
- 32-битные усечения `(len - off) as usize` до `min`.
- История сдвигала позицию, даже если точка вне источника.
- Кэш детекта не видел изменений хуков `HexView`; «RVA → VA» считался от начала среза.
- Поиск копировал все результаты каждый кадр; новый запуск показывал «устарели» по ключу
  старого; ASCII/Latin-1 молча заменяли символы на `?`.
- `cargo doc`: битая ссылка в `layout.rs`; мёртвый код и дубли (выделение Shift ×4, декодер
  LE/BE ×3, два чтения с дырками, `addr`/`addr_of`).

**Добавлено**
- `HexSource::next_readable`; проброс всех методов через `&T`/`Box`/`Arc`.
- `Patches`: хранение отрезками, `splice`, `revert_range`, `segments`, `covers`,
  `changes_since`, `refresh_originals`.
- Undo: группы (`UndoStack::begin_group/end_group`, `HexState::with_undo_group`), лимит памяти
  (`cfg.undo_bytes`), `EditKind::Fill`; `HexState::fill_offsets`/`fill_selection`.
- `HexState::set_linked_offsets` (подсветка синхронизации, `HexTheme::linked`),
  `HexEvents::viewport_changed: Option<Range<u64>>`, `copy_truncated`, `paste_rejected`.
- Инспектор: f16, bf16, u24/i24, u128/i128, дата/время DOS; модуль `values`.
- Goto-выражения (`eval_goto`, `GotoEnv`): `+ - *`, скобки, `$`, `$start`, `$end`, `$base`.
- Поиск: `SearchScope` (диапазон, назад, первое совпадение), `find_scoped`, флажки «в
  выделении» и «назад» в overlay; кодировка `TextEncoding::Utf16Be` (текст, копирование,
  вставка, поиск).
- Возможность `serde`: `HexConfig`, `Patches`, закладки (`serde_bookmarks`).
- AccessKit: `WidgetInfo` основного виджета, подписи кнопок overlay.
- `HexConfig::{copy_limit, paste_limit, undo_bytes, refresh_originals}`, `font_size_px`,
  `overview_width_px`, `SearchConfig::budget`; `HexView::{version, rva_base}`;
  `HexState::{scroll_position, replace_patches, refresh_originals, byte_at}`;
  `HexRegions` — `Send + Sync`.

**Несовместимо**
- `HexEvents::viewport_changed`: `bool` → `Option<Range<u64>>`.
- `UndoStack::undo/redo` возвращают `Option<&[Edit]>` (запись может быть группой).
- `parse_paste(text, enc, column) -> Result<Vec<u8>, char>`.
- `Pattern::from_text` возвращает `Result`.
- Новые варианты `TextEncoding::Utf16Be`, `EditKind::Fill`; новые поля `HexConfig`, `HexTheme`,
  `SearchPopup`, `SearchState` (конструирование литералом — через `Default`).
- `SearchJob::results()` при обходе назад — по убыванию.

**Изменено**
- Общие куски вынесены в `egui-mods-core` (поведение не изменилось): санитизация чисел
  конфига (`font_size`, `overview_width`, `search.budget_ms`, «строк в окне» для прокрутки) —
  `sanitize::{finite_or, clamp_or, positive_or, non_negative_or}`; шаг масштаба шрифта по
  Ctrl+колесу — `text::zoomed_font_size` (тот же код, что у `egui-listing`); вертикальный
  сдвиг текста ячеек — `text::ink_center_y`; hex-запись байтов в `format_bytes`
  (`HexSpaced`, `HexCompact`, массивы, `HexDump`) — `fmt::push_hex_bytes`/`push_hex_byte`,
  вывод байт-в-байт прежний.
- Headless-тесты на общем стенде `egui-test-rig` (dev-зависимость): `tests/common` больше не
  собирает `RawInput`, события и развёртку фигур сам.
- README переведён на английский, как у остальных крейтов workspace (содержание прежнее).

## 0.1.0 — 2026-09-19

Первая версия.

- Модель: `HexSource` только для чтения (дырки, `version`), `BytesSource`, `HexRegions` со
  слоями и ленивым индексом, `Patches` (оверлей `оригинал/новое`, `runs`, `apply_to`),
  `UndoStack` с коалесценцией, хуки `HexView`.
- Виджет `hex_view`: колонки `[гаттер] │ адрес │ данные │ [текст] │ [overview] │ скроллбар`;
  радиксы/юниты/LE-BE, `Auto` bpr, кодировки текста ASCII/Latin-1/UTF-8/UTF-16LE; слои стилей
  (категории, регионы `Band/Ink/Both` с торцами, детект строк/указателей/энтропии, поиск,
  патчи, дырки, вхождения выделения, выделение единым контуром, курсор/hover в обеих колонках);
  прокрутка в строках `f64` (источники до 2⁶⁴), плавная прокрутка, вспышка цели; клавиатура
  и мышь (drag-выделение, двойной/тройной клик, скроллбар, overview); правка
  `ReadOnly/Explicit/Direct` ниблами и символами, вставка поверх, откат байта; поиск
  hex-маски/текст/целое с бюджетом на кадр; overview регионов/энтропии; overlays goto
  (`+off`, имена), поиск, «копировать как», закладки; подсказка со стандартными строками и
  хуком; события кадра.
- `hex_inspector`: целые/float/символы/указатель/RVA/время/GUID/LEB128, сводка выделения
  (сумма, CRC-32, энтропия).
- Кэш галлей ячеек с `override_text_color`; сброс по отпечатку шрифта и по зонду атласа
  глифов epaint.
- `NavigationHistory`/`Bookmarks` перенесены в `egui-mods-core` (реэкспорт в `egui-listing`).
- Подписи колонок — в конфиге (`ColumnLabels`), глубина undo — живой `cfg.undo_depth`,
  overlay-панели — в цветах темы, сводка инспектора кэшируется.
- Аудит 21.09.2026 (модель/пайплайн/ввод/доки/тесты): `read_patched` терял байты за первой
  дыркой; правка в дырке молча игнорировалась; ключ кэша галлей обрезал длинные подписи
  адреса и склеивал строки; bucket-ы overview не покрывали полосу на коротких источниках;
  мёртвые поля конфига/темы; спека приведена к коду.
- Визуальная ревизия 21.09.2026: текстовая колонка прижата к правому краю (`TextAlign`,
  раньше при фиксированном bpr справа зияла пустота), строки рисуются целиком
  (`snap_scroll`), инспектор перестал раздувать контейнер длинными значениями
  (боковая панель выдавливала hex-виджет), демо переключает все темы workspace.
- 74 unit + 39 headless-тестов виджета (на момент 0.1.0); демо `hex-demo` со скриншот-режимом
  (`HEX_DEMO_SCENE=image|memory|light|search|edit|pack:<id>`).
