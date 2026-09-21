# egui-hex

Hex-просмотр и правка для egui 0.36: `адрес │ данные │ текст`, цветные слои
(категории байтов, регионы потребителя, автодетект строк/указателей/энтропии,
патчи, совпадения поиска), overview-полоса всего источника, инспектор данных,
goto/поиск с масками и бюджетом времени, выделение и 8 форматов копирования,
правка поверх (overwrite) с undo/redo и оверлеем патчей, история переходов,
закладки. Источники до 2⁶⁴ байт без потери точности прокрутки.

Дизайн: `docs/superpowers/specs/2026-09-19-egui-hex-design.md`. Источник идей —
`hex_viewer` из `Dear-imgui-custom-mod` (модель, не код).

## Быстрый старт

```rust
use egui_hex::{
    BytesSource, HexConfig, HexRegions, HexState, HexTheme, KeyMap, NoView, Region, RegionKind,
    hex_inspector, hex_view,
};

struct App {
    source: BytesSource,
    regions: HexRegions,
    state: HexState,
    cfg: HexConfig,
    theme: HexTheme,
    keymap: KeyMap,
}

impl App {
    fn new(bytes: Vec<u8>) -> Self {
        let mut regions = HexRegions::new();
        regions.add(
            Region::new(0x1000..0x2000, egui::Color32::LIGHT_BLUE, ".text")
                .kind(RegionKind::Section),
        );
        Self {
            source: BytesSource::new(bytes, 0x1_4000_0000),
            regions,
            state: HexState::new(),
            cfg: HexConfig::default(),
            theme: HexTheme::dark(),
            keymap: KeyMap::default(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let events = hex_view(
            ui,
            egui::Id::new("hex"),
            &self.source,
            &self.regions,
            &self.cfg,
            &self.theme,
            &self.keymap,
            &mut self.state,
            &NoView,
        );
        if let Some(addr) = events.follow {
            self.state.goto_offset(addr.wrapping_sub(self.source.base));
        }
        if events.patches_changed {
            // Патчи — в `self.state.patches()`; источник не тронут.
        }
        // Инспектор — отдельный виджет на том же состоянии, ставьте куда угодно.
        hex_inspector(ui, egui::Id::new("insp"), &self.source, &self.cfg, &self.theme, &mut self.state, &NoView);
    }
}
```

## Модель

- **`HexSource`** — источник только для чтения: `len()`, `base()` (адрес байта 0),
  `read(offset, out) -> usize` (число **ведущих** прочитанных байт; меньше запрошенного —
  дырка/конец, виджет продолжит с `offset + n + 1` и покажет `??`), `version()` (растёт при
  смене содержимого). Реализован для `[u8]`, `Vec<u8>`, `&T`, `Box<T>`, `Arc<T>`;
  `BytesSource` — `Arc<[u8]>` + база + версия.
- **`HexRegions`** — регионы потребителя (`Region { start, end, color, label, layer, kind }`) с
  ленивым индексом по слоям (`partition_point`). Больший `layer` рисуется поверх; внутри слоя
  регионы не пересекаются (при пересечении побеждает раньший `start`). `at`, `stack_at`,
  `next_boundary`/`prev_boundary`, `version()`.
- **`Patches`** — оверлей `offset → (оригинал, новое)`; `runs()`, `apply_to()`, `iter()`.
  Запись `new == orig` удаляется. `UndoStack` с коалесценцией набора (смежные байты той же
  природы в пределах 1 с — одна запись).
- **`HexView`** — хуки: `hint` (подсказка), `format_address` (`module+off` вместо hex),
  `resolve_pointer` (имя цели), `is_pointer_candidate` (детект), `resolve_symbol` (goto по имени).

Адреса в публичном API — абсолютные (`base + offset`); методы с суффиксом `_offset` работают
со смещениями.

## Виджет

`hex_view(ui, id, source, regions, cfg, theme, keymap, state, view) -> HexEvents`.

Колонки: `[гаттер: закладки/энтропия] │ адрес │ данные │ [текст] │ [overview] │ скроллбар`.
Кадр: геометрия → видимые строки → одно чтение окна (+ margin) с патчами и дырками → детект →
стили на байт → отрисовка → ввод → overlays → задачи с бюджетом → события.

- **Подписи колонок** — `cfg.labels` (`ColumnLabels::default()` — «Адрес»/«Текст»,
  `ColumnLabels::english()` — «Address»/«Text», либо свои): крейт не навязывает язык интерфейса.
- **Данные**: радикс `Hex/Dec/Oct/Bin` × юнит `u8/u16/u32/u64` × LE/BE; группировка;
  `BytesPerRow::Auto` (по ширине, кратно группе) или `Fixed`. Текст: `ASCII/Latin-1/UTF-8/UTF-16LE`
  (многобайтовый символ — в первой ячейке, продолжения `·`); колонка прижата к правому краю
  (`TextAlign::Right`, как HxD/010/IDA) — свободное место уходит между данными и текстом.
- **Строки целые**: `snap_scroll` (по умолчанию включён) рисует кадр от округлённой строки,
  сохраняя дробную позицию внутри — плавное колесо без «половинок» строк сверху.
- **Слои** (порядок): категория (`00`/управляющие/печатные/high/`FF`) → регион (`Band`/`Ink`/`Both`,
  скруглённые торцы на границах) → детект (строки ASCII/UTF-16, указатели с подчёркиванием) →
  поиск → патч (цвет + подчёркивание) → дырка `??` → вхождения выделения → выделение (единый
  контур) → курсор/hover (зеркалятся в обеих колонках).
- **Ввод**: клик/Shift/drag — выделение с якорем; двойной клик — регион или группа (при
  `Explicit` — вход в правку); тройной — строка; ПКМ — `HexEvents::context`; колесо; Ctrl+колесо —
  масштаб шрифта; скроллбар (drag, клик по треку); overview (клик/drag).
- **Клавиатура** (`KeyMap`, всё перебиндивается): стрелки/PgUp/PgDn/Home/End/Ctrl+Home/End
  (+Shift — выделение), Ctrl+A, Ctrl+C, Ctrl+Shift+C (копировать как…), Ctrl+V (поверх), Ctrl+G,
  Ctrl+F, F3/Shift+F3, Ctrl+Z/Y, Alt+←/→ (история), F2 (правка), Enter (`activated` + переход по
  указателю), Tab (колонка), Backspace/Delete (откат байта), Ctrl+B/K/1…9 (закладки),
  Alt+↑/↓ (границы регионов), Esc.
- **Правка**: `EditMode::{ReadOnly, Explicit, Direct}`; ниблами в данных (`Hex/u8`) и символами
  в тексте (`ASCII/Latin-1`); уход с одним ниблом коммитит верхний; всё — в `Patches` + undo.
- **Поиск**: `SearchQuery::{Hex("4D 5A ?? 4?"), Text{encoding, ignore_case}, Integer{value, width,
  endian}}`; `SearchJob` — state-machine с бюджетом (`cfg.search.budget_ms` на кадр), чанки с
  перекрытием, патчи учитываются, дырки пропускаются, результаты ≤ `max_results` + общий счётчик.
- **Overview**: карта источника по регионам и/или энтропии (инкрементально), индикатор viewport,
  тики совпадений и закладок.
- **Инспектор** (`hex_inspector`): u8…u64/i8…i64 (dec/hex), f32/f64, символы, указатель (имя через
  хук, кнопка перехода), RVA→VA, unix32/64, FILETIME, GUID, LEB128; для выделения — длина, сумма,
  CRC-32, энтропия (до 1 МиБ).

`HexState` API: `goto_offset`, `scroll_to_offset(…, ScrollAlign)`, `set_cursor_offset`,
`select_offsets`, `selection_offsets`, `viewport_offsets`, `request_goto`, `request_search`,
`find`, `search`, `undo/redo(source)`, `write_byte(s)`, `read_patched`, `patches`,
`take_patches`, `clear_patches`, `bookmarks`, `history`, `set_font_size`, `overlay_open`,
`close_overlays`.

## Производительность

- Текст ячеек — из таблицы галлей с `TextShape::override_text_color`; в `Hex/u8` стабильный кадр
  не раскладывает ни одной галлеи и не читает источник (тест). Фоны одной строки сливаются в
  прогоны одинакового цвета.
- Кэш галлей сбрасывается при смене шрифта и при пересоздании атласа глифов epaint (зонд по UV —
  иначе старые галлеи рисуют чужие глифы; тест `glyph_cache_survives_font_atlas_recreation`).
- Прокрутка — в строках `f64`; источник 2⁴⁰ байт — `goto` в конец без потери точности (тест).
- Регионы: окно за O(слои × (log n + k)); overview O(регионы + buckets).

## Демо

```
cargo run -p egui-hex --example hex-demo --release
```

Вкладки «Образ» (синтетический PE-подобный образ 4 МиБ: секции/функции/строки/импорты как
регионы, таблица указателей) и «Память» (виртуальный 1 ТиБ источник с дырками). Тулбар — все
режимы; справа — инспектор; ПКМ — контекстное меню потребителя. Снимок изнутри приложения:
`HEX_DEMO_SHOT=<png> HEX_DEMO_SCENE=image|memory|light|search|edit`.

## Тесты

```
cargo test -p egui-hex
```

Unit-тесты модулей (источник с дырками, регионы, патчи, undo, поиск, детект, стили, кэш галлей,
геометрия с обратимостью hit-test по сетке радикс×юнит×bpr×группа, инспектор) и headless-тесты
виджета (`tests/widget.rs`): только видимое, ничего за rect, стабильный кадр без раскладок и
чтений, источник 2⁴⁰, дырки, выделение/клавиатура/двойные клики/контекст, правка во всех
режимах, вставка, копирование, регионы и Alt+↑/↓, детект и подсказки, поиск по кадрам и F3,
overlays, overview, закладки и история, Auto bpr, смена версии источника, пересоздание атласа.

## Решения и ограничения (v1)

- Только overwrite; вставка/удаление байтов — не в v1 (смещения регионов стабильны).
- Правка байта внутри дырки допускается: оригинал неизвестен, принимается `0x00` — откат снимает
  патч, и байт снова показывается как `??` (записать в дырку ровно `0x00` — no-op).
- Правка данных — только в `Hex/u8`; текста — только `ASCII/Latin-1`.
- Регионы одного слоя не пересекаются; при нарушении побеждает раньший `start`.
- Поиск и энтропия overview — на UI-потоке с бюджетом; `SearchJob` и `OverviewCache::step`
  — чистые state-machine, потребитель может гонять их сам.
- Без учёта регистра — только ASCII-буквы (маска `0xDF`).
- Результаты поиска после правки/смены источника не пересчитываются автоматически —
  overlay показывает «устарели», F3 ходит по старым.
- Глубина undo — `cfg.undo_depth`, применяется каждый кадр; уменьшение отбрасывает старые записи.
- Подмена источника с той же длиной и версией окно не заметит — растите `version()`.
- Инспектор собран из стандартных egui-виджетов и рисует собственный фон `theme.bg`; панели
  overlay — `theme.overlay_bg`/`overlay_fg`, поэтому цвета не зависят от `egui::Visuals` хоста.
- Инспектор никогда не расширяет контейнер: длинные значения (u64, GUID, FILETIME) обрезаются
  с многоточием и полным текстом в подсказке — иначе боковая панель росла бы и выдавливала
  сам hex-виджет.
- Копирование — не более 64 МиБ.
