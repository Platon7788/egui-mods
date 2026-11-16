# Changelog

## Не выпущено

### Слой bidi, замер прогрева, живая проверка (16.11.2026)

- Новая фича `bidi` (не в `default`; без неё ни зависимости, ни кода): модуль `egui_fonts::bidi` —
  `visual(&str) -> Cow<str>`, `visual_in(&str, Direction)`, `base_direction`, `Direction`. Из логической строки
  получается строка, которую egui рисует в верном визуальном порядке (UAX #9: абзацы, явные маркеры, числа,
  пунктуация, скобки BD16, зеркалирование L4). Схема выбрана замером по `Galley`: RTL-прогон egui шейпит сам,
  поэтому меняется порядок групп RTL-символов, а не символов в них (Ruling B1). Чисто LTR строка — `Cow::Borrowed`.
- `unicode-bidi` 0.3.18 (Unicode 16.0) даёт уровни; L1/L2 свои (в `BidiInfo` квадрат по абзацам и `assert!`);
  таблица зеркал — из BidiMirroring 16.0 (`tools/gen_bidi_mirror.py`, 428 пар).
- Тесты: полный `BidiCharacterTest.txt` 16.0 (91 707 строк, `BIDI_CHARACTER_TEST=<путь>`) и выборка в
  `tests/data/`; сквозной `bidi_visual_matches_glyph_positions_in_galley`; случайные и враждебные строки
  (линейность, без паник).
- Демо: сцена `bidi` («до»/«после», первое RTL-слово зелёным), скриншот `docs/assets/bidi.png`; фича `demo`
  включает `bidi`. Тексты предупреждений сцены `scripts` исправлены (в строках были длинные прогоны пробелов).
- `size-probe` получил режимы прогрева (`cold|has_glyph|has_glyph_mono|layout|layout_sample`). Замер: прогрев по
  символу на грань снимает 0,2–0,5 мс из ~1 мс первого кадра — `FontSet::warm_up` не вводится (Ruling B5,
  README «Measured binary size»).
- Живая проверка `HostConfig::fonts` в окне хоста: `egui-host/examples/fonts_live.rs`; при ppp 1,0/1,5/2,0
  «тофу» нет, вертикаль и чёткость в норме (Ruling B6, `docs/assets/host-live-1.5.png`).
- `check.sh`: без фичи `bidi` в графе нет `unicode-bidi`; сквозной тест bidi с тремя фичами.
- Независимое ревью слоя bidi (Ruling B7): (1) кластер графемы на нечётном уровне распадался —
  `👍🏽` → `🏽👍`, `❤️` терял FE0F, метка уходила с `!́`; теперь кластер цельный (L3), уровни
  выровнены по кластерам (`unicode-segmentation` 1.13 — та же копия, что у epaint); (2) персидские
  цифры `۱۲۳` в LTR-строке шли быстрым путём без изменений, и egui рисовал `۳۲۱`; (3) группа из
  одних Common-символов арабского блока (`،؟`, числа сияк) разворачивалась, хотя `harfrust`
  шейпит её слева направо (таблица `NEUTRAL_SCRIPT`, `tools/gen_bidi_script.py` по Scripts 16.0);
  (4) основной шрифт с ивритом/арабским ломает схему молча — с фичей `bidi` `InstallReport::warnings`
  называет роль и шрифт (встроенный `mono-cascadia` содержит оба письма). Тесты:
  `grapheme_clusters_stay_whole_on_odd_levels`, `arabic_script_digits_in_ltr_text_are_handled`,
  `common_script_groups_are_not_reversed`, свойство «кластеры цельные» в случайных строках, новые
  враждебные образцы, три случая `Galley`, `bidi_warns_when_a_primary_font_contains_rtl_letters`.
  `include` пакета дополнен `tests/data/**` и `tools/**`; в `size-probe` ссылка на Ruling B5.

### Аудит (16.11.2026, второй)

- Исправлена гонка первой установки: два потока, одновременно ставившие набор в новый
  контекст, создавали по своему состоянию и провайдеру; провайдер проигравшего отвечал
  прежним набором и после смены набора. Теперь состояние вставляется «только если нет»
  под одной блокировкой (тест `concurrent_first_installs_leave_one_live_provider`).
- Кеш файлов забывает файлы, чьи байты больше никто не держит (не в текущем наборе и не в
  определениях egui) — при следующем промахе; листание многих файлов шрифтов больше не
  держит их все в памяти (тест `file_cache_forgets_files_nobody_uses`).
- `FontSource::File`: путь не к обычному файлу (каталог, канал, устройство) и файл больше
  4 ГиБ отвергаются до чтения (`FontError::Io`, `InvalidInput`).
- Предупреждение в `InstallReport::warnings` при `icons` + `nerd`: шрифт egui-icons и
  подмножество Nerd делят 1053 кодпоинта PUA, в `Proportional`/`Monospace` побеждают значки.
- Лицензия записи `nerd` — `MIT AND OFL-1.1` (было `MIT`; Weather Icons под OFL).
- Тест `notice_matches_every_font_file_by_size_and_sha256`: каждый файл шрифта сверяется со
  строкой `NOTICE` (размер, SHA-256), у каждого каталога со шрифтом есть `LICENSE*`.
- NOTICE: побайтная сверка Inter, Roboto, IBM Plex Sans/Mono, JetBrains Mono, Fira Code,
  Source Code Pro и Cascadia Code с архивами релизов; замечание о nameID 13 Cascadia.

### Ревью (16.11.2026)

- **Ломающее (до выпуска):** списки `InstallReport` (`installed`, `families`, `warnings`) —
  `Arc<[_]>` вместо `Vec`: повторный `install` того же набора возвращает отчёт без выделений.
- Повторный `install` того же набора — быстрый путь: сравнение `FontSet` по указателю
  (клоны делят `Arc`) или по значению, проверка имён основных шрифтов, 0 выделений
  (было 18 выделений и ~18 мкс на вызов в debug; тест `repeated_install_of_the_same_set_does_not_allocate`
  со счётным аллокатором). `FontSet: Eq`, клон — O(1).
- Грани встроенных шрифтов строятся один раз на процесс (`LazyLock`), cmap готов заранее
  (`Charmap` над `&'static`, `MappingIndex` для байт приложения): промах провайдера по 31 грани —
  ~15 мкс в release, 136 мкс в debug (было 754 мкс).
- `FontSource::File` читается один раз на контекст; перечитывается при смене размера или
  времени изменения файла (тест `file_is_read_once_per_context_and_reread_when_it_changes`).
- Новое `set_fonts(&ctx, &set, FontDefinitions)`: замена определений с основными шрифтами
  набора одним шагом. Пара `Context::set_fonts` + `install` в кадре, где текст уже
  раскладывался, теряла основной шрифт (egui применяет определения со следующего прохода);
  `apply_to` + `set_fonts` + `install` задваивал имя. Демо переведено на `set_fonts`
  (переключатели меняли набор той же парой — механизм теста ниже). Тест `set_fonts_inside_a_pass_keeps_the_primary_font_once`.
- Символы с `Emoji_Presentation=Yes` в BMP (60 кодпоинтов по `emoji-data.txt` Unicode 18.0:
  `⚡ ⭐ ✅ ⚽ ⌚` …) идут в emoji-шрифт раньше символьных; текстовые (`❤ ⚠ ↔`) — как раньше.
- Провайдер сверяет поколение атомарно и держит конфигурацию слабой ссылкой: без блокировок
  на пути запроса, устаревшие провайдеры не держат прежние наборы в памяти.
- **Лицензии:** из подмножества Nerd убран набор Material Design Icons (`md`, 6896 глифов):
  Pictogrammers Free License не называет лицензию отдельных значков. `nerd` — 1560 кодпоинтов,
  0,60 МиБ (было 1,87); NOTICE/CATALOG/SUBSETS обновлены; в `LICENSE-COMPONENTS.txt` добавлены
  уведомления MIT оставленных наборов (Devicons, FA Extension, Octicons, Seti-UI, Powerline,
  IEC, Hack).
- `#![warn(missing_docs)]`.

### 0.1.0 — новый крейт

- Каталог встроенных шрифтов по cargo-фичам (`default = []`: без фич ни одного байта):
  UI (Inter, Roboto, IBM Plex Sans, Noto Sans), моноширинные (JetBrains Mono, Fira Code,
  IBM Plex Mono, Source Code Pro, Cascadia Code), письменности Noto (иврит, арабский,
  деванагари, тайский, армянский, грузинский, бенгальский, тамильский), CJK (SC/TC/JP/KR,
  подмножества), символы (`symbols`, `symbols2`, `math`, `nerd`), emoji (`emoji-mono`,
  `emoji-color`, `emoji-color-flags`); групповые фичи `recommended`, `scripts-non-cjk`,
  `cjk-all`, `symbols-all`. Цветные emoji включают `epaint/color_fonts`.
- `FontSet` (builder) и `install(&Context, &FontSet) -> Result<InstallReport, FontError>`:
  основные шрифты — `FontInsert` `Highest`, запасные и именованные семейства
  (`ui_family`, `mono_family`, `heading_family`) — `FontProvider` по cmap (`skrifa`);
  идемпотентна, атомарна, один repaint; `FontSet::apply_to` для своих `FontDefinitions`.
- Источники `FontSource`: встроенный, файл, байты, статические байты; ошибки значением
  (`FontError`). Фичи `system-fonts` (`egui_system_font_provider`) и `icons` (`egui-icons`).
- Регион Han — `FontSet::han`, иначе порядок каталога и предупреждение в отчёте; кана —
  из японского региона; emoji не забирают Latin-1; стартовые `y_offset_factor` (R5).
- `catalog()`, `catalog_total_bytes()`, `InstallReport::embedded_bytes`.
- Демо `fonts-demo` (фича `demo` = все шрифты, `required-features`): сцены `ui|mono|scripts|cjk|emoji|symbols|mixed|align|report`,
  переключатели UI/моно/Han/emoji/символов с повторным `install`, «без шрифтов egui», снимок окна `FONTS_DEMO_SHOT`;
  снимки в `docs/assets/`. Пробник `size-probe` для замера размера и времени первого символа.
- По снимкам проверена вертикаль запасных граней (иврит, арабский, тайский, армянский, грузинский, Han/Kana/Hangul, символы:
  в пределах 1 px при 26 px, Inter и JetBrains Mono) — стартовые `y_offset_factor` оставлены.
- Тесты `rtl_order_without_bidi` (R3: буквы слова RTL верны, порядок слов и смешанный текст — слева направо) и
  `color_emoji_glyphs_are_color` (R1). README: измеренные размеры (baseline 4,12 МиБ; `recommended` +2,12; письменности +1,77;
  `cjk-all` +6,92; цветные emoji с флагами +5,30 из-за `vello_cpu`/`png`; всё — +29,88 МиБ), время первого символа CJK/emoji
  (0,7–1,7 мс в release, прогрев не нужен), ограничения (bidi, ZWJ-семья в COLRv1, ❤/⚠ из символов, PUA основного шрифта).
- Интеграция: `egui-host` feature `fonts` (`HostConfig::fonts(FontSet)`, установка до `create`).
