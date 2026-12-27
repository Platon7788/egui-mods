# Инвентарь workspace egui-custom-mods

Состояние на 2026-11-16 (база — коммит `73316e3`; добавлен `egui-fonts`, 29 крейтов).
Факты взяты из `cargo metadata --offline --no-deps` (версии, features, граф
зависимостей), из `lib.rs`/`Cargo.toml`/`examples/` крейтов и из их README.
Документ ничего не выдумывает: где подтверждения нет, стоит «—» или «не проверено».

## Содержание

1. [Назначение и как читать](#1-назначение-и-как-читать)
2. [Слои и карта крейтов](#2-слои-и-карта-крейтов)
3. [Карточки крейтов](#3-карточки-крейтов)
4. [Матрица возможностей](#4-матрица-возможностей)
5. [Карта документов](#5-карта-документов)
6. [Расхождения, найденные при инвентаризации](#6-расхождения-найденные-при-инвентаризации)

## 1. Назначение и как читать

Единая точка входа «что есть в workspace»: 29 крейтов, как они зависят друг от
друга, чем отличаются, где демо и какой документ за что отвечает. Это обзор, а не
спецификация: контракты и примеры кода живут в README крейтов, открытые задачи — в
[NEXT.md](NEXT.md), правила проекта — в [AGENTS.md](../AGENTS.md).

Как читать:

- Нужно понять, **какой крейт взять** — раздел 3 (карточки) и раздел 4 (матрица).
- Нужно понять, **что от чего зависит** — раздел 2 (граф сгенерирован из metadata).
- Нужно найти **документ** — раздел 5.
- Нужно знать, **чему верить меньше** — раздел 6.

Условные обозначения матрицы: «да» — подтверждено кодом и/или README; «—» — нет или
неприменимо (в коде и README не найдено); «не проверено» — утверждение не сверялось.
Подсчёты тестов — грубые (`grep '#[test]'`), макросы-генераторы не учтены.
Версия у всех крейтов `0.1.0`, кроме `egui-docking` и `egui-prof` (`0.2.0`); все
крейты `publish = false`, подключаются потребителем (VectRE) path-зависимостями.
MSRV — Rust 1.100 (`rust-version = "1.100"`), закреплён Rust 1.101.0 (`rust-toolchain.toml`), edition
2024; доступны все стабилизации до 1.100 включительно (правила — в AGENTS.md).

## 2. Слои и карта крейтов

Граф ниже сгенерирован скриптом из `cargo metadata` (только нормальные зависимости;
dev-зависимости не показаны). Сплошная стрелка — обязательная зависимость, пунктир —
optional (включается feature). `egui-test-rig` подключается только как
dev-зависимость, поэтому на графе без рёбер. Крейты `prof-*` и `disasm-knowledge`
лежат в соседнем репозитории `../useful-lib` (path-зависимости вне workspace).

```mermaid
graph LR
  subgraph core["Ядро"]
    egui_mods_core["egui-mods-core"]
    egui_test_rig["egui-test-rig"]
    egui_icons["egui-icons"]
    egui_fonts["egui-fonts"]
  end
  subgraph theme["Тема"]
    egui_theme["egui-theme"]
    th_night_rider["egui-theme-night-rider"]
    th_dark_outlet["egui-theme-dark-outlet"]
    th_slate_rider["egui-theme-slate-rider"]
    th_day_rider["egui-theme-day-rider"]
    th_kit["egui-theme-kit"]
  end
  subgraph ovl["Оверлеи"]
    egui_hint["egui-hint"]
    egui_popup["egui-popup"]
    egui_modal["egui-modal"]
    egui_toast["egui-toast"]
  end
  subgraph tbl["Таблицы и деревья"]
    egui_vtable["egui-vtable"]
    egui_vtree["egui-vtree"]
  end
  subgraph nav["Навигация"]
    egui_tabs["egui-tabs"]
    egui_nav["egui-nav"]
    egui_menu["egui-menu"]
    egui_radial["egui-radial"]
  end
  subgraph win["Окна и хост"]
    egui_window["egui-window"]
    egui_docking["egui-docking"]
    egui_host["egui-host"]
  end
  subgraph spec["Спец-виджеты"]
    egui_listing["egui-listing"]
    egui_graph["egui-graph"]
    egui_hex["egui-hex"]
    code_editor["code-editor"]
  end
  subgraph prof["Профайлер"]
    egui_prof["egui-prof"]
    prof_viewer["prof-viewer"]
  end
  subgraph ext["Соседний репозиторий useful-lib"]
    prof_core["prof-core"]
    prof_symbols["prof-symbols"]
    prof_shm["prof-shm"]
    disasm_knowledge["disasm-knowledge"]
  end
  code_editor --> egui_hint
  code_editor --> egui_mods_core
  code_editor --> egui_popup
  egui_docking --> egui_mods_core
  egui_docking --> egui_popup
  egui_docking --> egui_tabs
  egui_docking --> egui_window
  egui_fonts -.-> egui_icons
  egui_graph --> egui_hint
  egui_graph --> egui_icons
  egui_graph -.-> egui_listing
  egui_graph --> egui_mods_core
  egui_hex --> egui_hint
  egui_hex --> egui_icons
  egui_hex --> egui_mods_core
  egui_hex --> egui_popup
  egui_hint --> egui_mods_core
  egui_host -.-> egui_fonts
  egui_host --> egui_mods_core
  egui_host -.-> prof_core
  egui_listing -.-> disasm_knowledge
  egui_listing --> egui_hint
  egui_listing --> egui_icons
  egui_listing --> egui_mods_core
  egui_listing --> egui_popup
  egui_menu --> egui_mods_core
  egui_modal --> egui_icons
  egui_modal --> egui_mods_core
  egui_nav --> egui_mods_core
  egui_popup --> egui_mods_core
  egui_prof --> egui_icons
  egui_prof --> egui_mods_core
  egui_prof --> egui_vtable
  egui_prof --> egui_vtree
  egui_prof --> prof_core
  egui_prof --> prof_symbols
  egui_radial --> egui_mods_core
  egui_tabs --> egui_icons
  egui_tabs --> egui_mods_core
  th_dark_outlet --> egui_theme
  th_day_rider --> egui_theme
  th_kit -.-> code_editor
  th_kit -.-> egui_docking
  th_kit -.-> egui_graph
  th_kit -.-> egui_hex
  th_kit -.-> egui_icons
  th_kit -.-> egui_listing
  th_kit -.-> egui_modal
  th_kit -.-> egui_mods_core
  th_kit -.-> egui_nav
  th_kit -.-> egui_prof
  th_kit -.-> egui_radial
  th_kit -.-> egui_tabs
  th_kit --> egui_theme
  th_kit -.-> th_dark_outlet
  th_kit -.-> th_day_rider
  th_kit -.-> th_night_rider
  th_kit -.-> th_slate_rider
  th_kit -.-> egui_toast
  th_kit -.-> egui_vtable
  th_kit -.-> egui_window
  th_night_rider --> egui_theme
  th_slate_rider --> egui_theme
  egui_toast --> egui_mods_core
  egui_vtable --> egui_mods_core
  egui_vtree --> egui_mods_core
  egui_vtree --> egui_vtable
  egui_window --> egui_mods_core
  prof_viewer --> egui_host
  prof_viewer --> egui_icons
  prof_viewer --> egui_prof
  prof_viewer --> egui_tabs
  prof_viewer --> th_kit
  prof_viewer --> prof_core
  prof_viewer --> prof_shm
```

Что видно из графа (проверяемо по metadata):

- Фундамент один: `egui-mods-core` зависит только от `egui` и `smol_str`; от него
  зависят все виджетные крейты, кроме `egui-icons`, `egui-test-rig` и четырёх паков.
- `egui-radial` и `egui-nav` независимы друг от друга (ни прямо, ни через features;
  это проверяет `scripts/check.sh`).
- Виджетные крейты ничего не знают про темы: единственное место, где они
  встречаются с палитрой, — `egui-theme-kit` (все его зависимости от виджетов
  optional и включаются features-мостами).
- Единственные «горизонтальные» связи между виджетами: `egui-vtree` → `egui-vtable`,
  `egui-docking` → `egui-tabs` + `egui-window` + `egui-popup`, `egui-prof` →
  `egui-vtable` + `egui-vtree`, `egui-graph` → `egui-listing` (только `listing`),
  `egui-listing`/`egui-hex`/`egui-graph`/`code-editor` → `egui-hint` (+ `egui-popup`).
- `egui-fonts` зависит только от `egui`/`skrifa` (и `epaint` ради `color_fonts`); `egui-icons` и
  системный провайдер — optional; `egui-host` берёт его optional по feature `fonts`
  (`HostConfig::fonts`), обратной связи нет.
- Цикла на уровне крейтов нет. Цикл «Тема ↔ Профайлер» на уровне групп возникает
  только потому, что `prof-viewer` (приложение) берёт `egui-theme-kit`, а kit по
  feature `prof` тянет `egui-prof`.

Слои по назначению (группы графа): **Ядро** (общие помощники, значки, шрифты, тестовый
стенд), **Тема** (палитры и мосты), **Оверлеи** (подсказки, панели, модалки, тосты),
**Таблицы и деревья**, **Навигация** (вкладки, боковые панели, меню, круговые
панели), **Окна и хост** (плавающие окна, докинг, Windows-хост), **Спец-виджеты**
(листинг, граф, hex, редактор кода), **Профайлер**.

## 3. Карточки крейтов

Формат: назначение; версия; cargo-features; ключевое публичное API; демо; документы;
ограничения (из README/NEXT/design, не выдумано). «Внешние зависимости» — только
ключевые. Пути в «Демо» — команды `cargo run`; запускать их нужно из корня workspace.

### Ядро

#### egui-mods-core
- **Назначение.** Общий фундамент: клиппер видимых строк, интервальное выделение,
  кольцевые буферы, история, закладки, TSV, WCAG-цвета, скин оверлеев и прочие
  помощники, вынесенные после появления в ≥ 2 крейтах.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `smol_str`.
- **API.** Модули `clipper`, `selection`, `ring`, `history`, `bookmarks`, `tsv`
  (`BoundedTsv`), `nav`, `pointer`, `mask`, `glyphs`, `input`, `color`, `text`,
  `sanitize`, `filter_bar`, `fmt`, `chrome`, `paint`, `overlay`
  (`OverlaySkin`, `OverlayMetrics`; `OverlaySkin::install/installed/current/uninstall`),
  `shortcut`; реэкспорт `Bookmarks`, `MultiSelection`, `NavigationHistory`,
  `RingBuffer`, `visible_rows`, `atlas_probe`.
- **Демо.** `cargo run -p egui-mods-core --example filter-bar-demo --release`.
- **Документы.** [README](../egui-mods-core/README.md), [CHANGELOG](../egui-mods-core/CHANGELOG.md).
- **Ограничения.** Раздел Non-goals в README; помощник попадает сюда только после
  повторения в ≥ 2 крейтах.

#### egui-test-rig
- **Назначение.** Dev-only headless-стенд: `Context` с управляемыми часами, кадры
  с синтетическим вводом, разбор вывода кадра. Только `[dev-dependencies]`.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui` (`default_fonts`).
- **API.** `Rig`, `FrameOutput`, `TextHit`, `ev::*` (построители ввода), `ModifierSync`.
- **Демо:** нет. **Тесты:** 12 inline.
- **Документы.** [README](../egui-test-rig/README.md), [CHANGELOG](../egui-test-rig/CHANGELOG.md).
- **Ограничения.** Не для продакшн-кода. README и CHANGELOG в CRLF (см. раздел 6).

#### egui-fonts
- **Назначение.** Менеджер шрифтов: каталог встроенных шрифтов **по cargo-фичам**
  (`default = []` — без фич ни одного байта шрифта), `FontSet` (builder) и один вызов
  `install(&ctx, &set)`; UI/моно-шрифты — `FontInsert` (`Highest`), письменности, CJK,
  символы, emoji и именованные семейства (жирное, средний вес, курсив, заголовок) —
  один `FontProvider` по cmap (грань разбирается egui при первом символе, переживает
  `set_fonts`; замена определений с основными шрифтами — `egui_fonts::set_fonts`).
  Повтор `install` того же набора — без выделений; грани встроенных шрифтов — одни на
  процесс, файлы читаются один раз на контекст. Источники: встроенный, файл, байты, системный (`egui_system_font_provider`),
  значки `egui-icons`.
- **Версия:** 0.1.0. **Features:** `ui-inter|roboto|plex-sans|noto-sans`,
  `mono-jetbrains|fira-code|plex|source-code|cascadia`, `script-hebrew|arabic|devanagari|thai|armenian|georgian|bengali|tamil`,
  `cjk-sc|tc|jp|kr`, `symbols|symbols2|math|nerd`, `emoji-mono|emoji-color|emoji-color-flags`
  (цветные включают `epaint/color_fonts`), `system-fonts`, `icons`, `bidi` (слой UAX #9, `unicode-bidi` 0.3.18, не в `default`); псевдонимы
  `recommended`, `scripts-non-cjk`, `cjk-all`, `symbols-all`; `demo` (все шрифты, для примера
  `fonts-demo`). **Внешние:** `egui`, `skrifa` (тот же 0.44, что у epaint), `epaint` (только
  `color_fonts`), `egui_system_font_provider`, `egui-icons` и `unicode-bidi` (optional).
- **API.** `FontSet`, `install`, `set_fonts`, `InstallReport`, `FontSource`, `Role`, `FontError`,
  `UiFont`/`MonoFont`/`Script`/`Cjk`/`Symbols`/`Emoji` (варианты только включённых фич),
  `ui_family`/`mono_family`/`heading_family`, `catalog()`/`lookup`/`catalog_total_bytes`,
  `Tweak`/`start_tweak` (вертикальные поправки запасных граней); с фичей `bidi` —
  `egui_fonts::bidi::{layout, layouter, singleline_layouter, BidiOptions, Base, Outcome, Refusal, Laid}` (уровень `Galley`: перенос, `TextEdit`, выравнивание RTL) и `{visual, visual_in, base_direction, Direction}` (строка до раскладки); интеграция с хостом —
  `egui-host` feature `fonts` (`HostConfig::fonts`, итог — `CreationContext::fonts`).
- **Демо.** `cargo run -p egui-fonts --example fonts-demo --features demo --release`;
  `FONTS_DEMO_SCENE=ui|mono|scripts|bidi|cjk|emoji|symbols|mixed|align|report`,
  `FONTS_DEMO_SHOT=<png>`; пробник размера и прогрева — `--example size-probe`; живая проверка
  в окне хоста — `egui-host --example fonts_live`.
- **Документы.** [README](../egui-fonts/README.md) (в т. ч. измеренные размеры),
  [CHANGELOG](../egui-fonts/CHANGELOG.md), [NOTICE](../egui-fonts/NOTICE) и
  [assets/CATALOG.md](../egui-fonts/assets/CATALOG.md) (лицензии, SHA-256),
  дизайн и Ruling — `.xflow/changes/egui-fonts-manager/design.md` и
  `.xflow/changes/egui-fonts-bidi-warmup/design.md` (B1–B7: bidi, прогрев, живая проверка, ревью) и
  `.xflow/changes/egui-fonts-bidi-galley/design.md` (B8: bidi на уровне `Galley`; B9: независимое ревью, оракул, мышь в RTL).
- **Ограничения.** В egui 0.37 нет bidi (UAX #9): фича `bidi` даёт `layout` (перенос и редактирование RTL; щелчок мышью и стрелки вверх/вниз внутри RTL-слова — граница слова, ограничение egui) и `visual` (строка до раскладки); CJK — подмножества (GB 2312 / Big5 L1 /
  JIS X 0208 / KS X 1001), один вес; Nerd — подмножество только MIT/OFL (без CC BY и Material Design); шрифты разбираются на
  UI-потоке при первом символе. Открытое — [NEXT.md](NEXT.md), раздел egui-fonts.

#### egui-icons
- **Назначение.** Значки Material Symbols Rounded: константы `ICON_*` на весь шрифт;
  шрифт ставится через `FontProvider` egui и переживает `set_fonts`.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`; шрифт — в `assets/`,
  таблица значков генерируется `build.rs`.
- **API.** `icons::*`, `FONT_FAMILY`, `IconTheme` (цвета значков по роли действия);
  мост темы — `egui-theme-kit` feature `icons`.
- **Демо:** нет. **Документы.** [README](../egui-icons/README.md) (включая миграцию с
  `egui_material_icons` 0.8), [CHANGELOG](../egui-icons/CHANGELOG.md).
- **Ограничения.** Только заливка: `outlined()/filled()` и feature `outline` старого
  крейта не предоставляются.

### Тема

#### egui-theme
- **Назначение.** Ядро тем: токены палитры `ThemePalette`, дескриптор `ThemePack`,
  применение к `egui::Visuals`, производные цвета (в одном месте, чтобы мосты и
  `Visuals` брали их из одного источника), `contrast_ratio`.
- **Версия:** 0.1.0. **Features:** `canvas` (по умолчанию) → `dep:image` (декод PNG фона).
- **API.** `ThemePalette`, `ThemePack` (`apply(ctx)`), `Canvas`, `SemanticTokens`.
- **Демо.** `cargo run -p egui-theme --example theme-demo --release`.
- **Документы.** [README](../Theme/egui-theme/README.md), [CHANGELOG](../Theme/egui-theme/CHANGELOG.md),
  обзор паков — [Theme/README](../Theme/README.md).
- **Ограничения.** Контраст текстовых токенов ≥ 4.5:1 (WCAG AA) проверяет
  `tests/contrast.rs`.

#### Паки: egui-theme-night-rider, egui-theme-dark-outlet, egui-theme-slate-rider, egui-theme-day-rider
- **Назначение.** Четыре палитры (NightRider, DarkOutlet, SlateRider — тёмные;
  DayRider — светлая): константы `PALETTE`, `SEMANTIC`, `PACK`, `CANVAS_PNG`.
- **Версия:** 0.1.0. **Features:** `canvas` (по умолчанию, пустая: включает байты PNG
  канваса). **Внешние:** `egui`, `egui-theme`.
- **Демо:** нет (смотреть через `theme-kit-demo`). Генераторы канвасов — `scripts/gen_canvas.py` в каждом.
- **Документы.** README и CHANGELOG в каталогах [NightRider](../Theme/NightRider/README.md),
  [DarkOutlet](../Theme/DarkOutlet/README.md), [SlateRider](../Theme/SlateRider/README.md),
  [DayRider](../Theme/DayRider/README.md); сводка — [Theme/README](../Theme/README.md).
- **Ограничения.** У SlateRider нет эталонного скриншота (источник — тема NxT из Dear ImGui).

#### egui-theme-kit
- **Назначение.** Реестр паков, `ActiveTheme` (выбор/применение/переключение одним
  объектом) и мосты «палитра → тема виджета».
- **Версия:** 0.1.0. **Features** (default = `packs`, `canvas`):
  `packs` → четыре пака; `night-rider`/`dark-outlet`/`slate-rider`/`day-rider` — по
  одному; `canvas` → `egui-theme/canvas` + PNG включённых паков; мосты `hex`,
  `listing`, `graph`, `code-editor`, `vtable`, `tabs`, `window`, `modal`, `toast`,
  `nav`, `radial`, `prof` (+`vtable`), `dock` (+`tabs`,`window`,`overlay`), `icons`,
  `overlay`; `widgets` → все мосты. Мосты `hex`, `listing`, `graph`, `code-editor`
  дополнительно включают `overlay`.
- **API.** `by_id`, `default_pack`, `packs()`, `ActiveTheme`, `Canvas`; в `widgets`:
  `hex_theme`, `code_editor_theme`, `listing_theme`, `graph_theme`, `table_theme`,
  `tab_theme_for`, `window_theme`, `modal_theme`, `toast_theme`, `nav_theme`,
  `radial_theme`, `icon_theme`, `prof_theme`, `dock_theme`, `overlay_skin`,
  `splitter_colors`.
- **Демо.** `cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,widgets --release`;
  env `THEME_DEMO_PACK`, `THEME_DEMO_SHOT`.
- **Документы.** [README](../Theme/egui-theme-kit/README.md), [CHANGELOG](../Theme/egui-theme-kit/CHANGELOG.md).
- **Ограничения.** Моста для `egui-menu`, `egui-hint`/`egui-popup` (они берут
  `OverlaySkin` из `overlay_skin`), `egui-vtree` (общая `TableTheme`) отдельного нет.
  Безрамочное окно — не здесь, а в `egui-host::chrome`.

### Оверлеи

#### egui-hint
- **Назначение.** Подсказки в едином `OverlaySkin` поверх `egui::Tooltip`: содержимое —
  данные (`Hint`), кэш, цепочечный `HintExt`, ручной `HintAt`, `HoverDelay`.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `egui-mods-core`.
- **API.** `Hint`, `HintKind`, `HintLine`, `HintFont`, `HintCache`, `HintExt`
  (`hint`, `hint_text`, `hint_ui`), `HintAt`, `HintOptions`, `HintWhen`, `HoverDelay`.
- **Демо.** `cargo run -p egui-hint --example overlay-demo --release` (файл
  `examples/overlay_demo.rs`; общий для hint и popup); env `OVERLAY_DEMO_PACK`,
  `OVERLAY_DEMO_SHOT`, `OVERLAY_DEMO_SCENE` (`all`, `hint:N`, …).
- **Документы.** [README](../egui-hint/README.md) (раздел Migration), [CHANGELOG](../egui-hint/CHANGELOG.md),
  изменение [overlay-skin-hint-popup](../.xflow/changes/overlay-skin-hint-popup/design.md).
- **Ограничения.** Открытая подсказка в простое не просит перерисовок; превью вкладок
  `egui-tabs` остаются своим слоем намеренно.

#### egui-popup
- **Назначение.** Всплывающие панели в `OverlaySkin`: `Popup` у якоря, меню, `Card`/`CardStack`, `header`.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `egui-mods-core`.
- **API.** `Popup`, `PopupOutput`, `CloseReason`, `context_menu`, `menu_at`,
  `menu_below`, `SkinPopupExt`, `Card`, `CardStack`, `header`; реэкспорт
  `PopupAnchor`, `PopupCloseBehavior`, `RectAlign`, `SetOpenCommand` из egui.
- **Демо.** Нет своего; смотреть `overlay-demo` из `egui-hint` (см. выше).
- **Документы.** [README](../egui-popup/README.md), [CHANGELOG](../egui-popup/CHANGELOG.md).
- **Ограничения.** Один Esc закрывает один слой и не закрывает, пока выше egui-popup
  (`ComboBox`/меню), модалка или другая панель; клик снаружи — opt-in; ids слоёв —
  роли, а не содержимое (egui не освобождает слои).

#### egui-modal
- **Назначение.** Модальный диалог: подложка, тень, ловушка фокуса, Enter/Esc.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `egui-icons`.
- **API.** `Modal`, `ModalTheme`, `ModalHeader`, `ButtonKind`, `ModalAction`,
  `DismissReason`, `InitialFocus`, `ModalMediator`, `ModalOutcome`, `is_blocking`.
- **Демо.** `cargo run -p egui-modal --example modal-demo --release`.
- **Документы.** [README](../egui-modal/README.md), [CHANGELOG](../egui-modal/CHANGELOG.md).
- **Ограничения** (Non-goals): не окно общего назначения (нет перетаскивания и
  ресайза); нет мнемоник и готовых наборов кнопок. Нет каталога `tests/` (70 inline-тестов).

#### egui-toast
- **Назначение.** Тосты: очередь, info/success/warning/error, кнопки действий,
  автоскрытие с паузой по наведению, угол привязки.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `egui-mods-core`.
- **API.** `Toasts`, `Toast`, `ToastKind`, `ToastTheme`, `ToastEvents`,
  `ToastSender`, `ToastLabels`, `ToastDuration`, `ToastDismissReason`.
- **Демо.** `cargo run -p egui-toast --example toast-demo --release`; env `TOAST_DEMO_PACK`.
- **Документы.** [README](../egui-toast/README.md), [CHANGELOG](../egui-toast/CHANGELOG.md).
- **Ограничения.** Каталога `tests/` нет (64 inline-теста); утверждение «без
  перерисовок в простое» в README тестами из `tests/` не подкреплено.

### Таблицы и деревья

#### egui-vtable
- **Назначение.** Виртуальная таблица на 1M строк: сортировка, фильтр, ресайз,
  `CellKind`, inline-редактирование, стриминг 100k+/с.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `foldhash`.
- **API.** `virtual_table`, `virtual_table_with`, `TableState`, `TableSource`,
  `TableConfig`, `TableEvents`, `TableTheme`, `ColumnDef`, `CellKind`, `FifoWindow`,
  `StreamQueue`/`StreamSource`, `filter_bar`.
- **Демо.** `cargo run -p egui-vtable --example vtable-demo --release` (env `VTABLE_DEMO_SHOT`);
  `--example streaming`; бенчмарк `--example bench_stream -- --list`.
- **Документы.** [README](../egui-vtable/README.md), [CHANGELOG](../egui-vtable/CHANGELOG.md),
  [MIGRATION](../egui-vtable/docs/MIGRATION.md).
- **Ограничения.** Нет горизонтальной прокрутки (переполнение колонок обрезается);
  `text_editable` — однострочный `TextEdit`. README и CHANGELOG в CRLF.

#### egui-vtree
- **Назначение.** Виртуальное дерево на поколенческой арене; паритет с `egui-vtable`
  плюс вложенность; общий paint/layout через `egui_vtable::paint`/`layout`.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `foldhash`.
- **API.** `virtual_tree`, `virtual_tree_with`, `TreeArena`, `TreeState`,
  `TreeNode`, `TreeConfig`, `TreeEvents`, `PreparedTree`/`PreparedFlat`.
- **Демо.** `cargo run -p egui-vtree --example vtree-demo --release`; `--example bench_tree_stream`.
- **Документы.** [README](../egui-vtree/README.md), [CHANGELOG](../egui-vtree/CHANGELOG.md).
- **Ограничения.** Нет горизонтальной прокрутки; непустой фильтр обходит всё дерево
  при каждом структурном изменении (не для 100k узлов, меняющихся каждый кадр).
  README и CHANGELOG в CRLF.

### Навигация

#### egui-tabs
- **Назначение.** Полоса вкладок: трапециевидные вкладки, перетаскивание, выпадающий
  список переполнения, закреплённые, бейджи, точки статуса, Ctrl+Tab (MRU).
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `egui-icons`.
- **API.** `TabControl`, `TabResponse`, `TabTheme`, `PreviewConfig`/`PreviewMode`/`ContentCtx`.
- **Демо.** `cargo run -p egui-tabs --example tabs-demo --release`; `--example tabs-styles`
  (env `TABS_STYLES_PACKS`, `TABS_STYLES_ACTIVE`).
- **Документы.** [README](../egui-tabs/README.md), [CHANGELOG](../egui-tabs/CHANGELOG.md).
- **Ограничения** (Non-goals): по умолчанию рисует только полосу, тело — опционально
  (`show_with_content`); переименования на месте нет.

#### egui-nav
- **Назначение.** Панели навигации: `Sidebar` (группы, режимы `Expanded`/`Mini`/`Hidden`),
  `Rail` (рейка разделов + дерево), `Switcher` (список с фильтром, `Ctrl+K`),
  перетаскивание порядка.
- **Версия:** 0.1.0. **Features:** `serde` → `NavState`, `NavMode`, `NavId`, `NavStyle`, `Side`.
- **API.** `Sidebar`, `Rail`, `Switcher`, `Nav`, `Group`, `Item`, `Badge`, `NavState`,
  `NavMode`, `NavStyle`, `NavOutput`, `Reorder`.
- **Демо.** `cargo run -p egui-nav --example nav-demo --release`; env `NAV_DEMO_PACK`,
  `NAV_DEMO_MODE`, `NAV_DEMO_SIDE`, `NAV_DEMO_VIEW`, `NAV_DEMO_LONG`,
  `NAV_DEMO_REORDER`, `NAV_DEMO_TOOLTIPS`, `NAV_DEMO_COLLAPSIBLE`.
- **Документы.** [README](../egui-nav/README.md), [CHANGELOG](../egui-nav/CHANGELOG.md),
  [дизайн](superpowers/specs/2026-11-01-egui-nav-design.md), [план](superpowers/plans/2026-11-01-egui-nav.md),
  [подключение в Vailcore](NAV-VAILCORE-INTEGRATION.md).
- **Ограничения.** Порядок применяет приложение (перетаскивание — opt-in).

#### egui-menu
- **Назначение.** Полоса меню на штатных popup egui: данные вместо колбэков,
  переполнение в «…», Alt/F10, глобальные сочетания; встаёт в слот заголовка
  `egui_host::chrome::title_bar_with`.
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`, `egui-mods-core`.
- **API.** `MenuBar`, `MenuOutput`, `Menu`, `Item`, `Entry`, `MenuStyle`, `AltTracker`,
  `Fit`/`Overflow`/`fit`, `consume_shortcuts`.
- **Демо.** Нет своего; используется в демо `egui-host` (`cargo run -p egui-host --example demo --release`).
- **Документы.** [README](../egui-menu/README.md), [CHANGELOG](../egui-menu/CHANGELOG.md).
- **Ограничения.** Моста темы в kit нет (стиль — `MenuStyle`, задаёт потребитель).

#### egui-radial
- **Назначение.** Круговые панели на общем движке: `Orbit`, `Fan`, `HexOrbit`,
  `HexField`, `Wheel`; размещения `show`, `show_in`, `show_hud`, `show_popup`.
- **Версия:** 0.1.0. **Features:** `serde` (+`egui/serde`). **Внешние:** `egui`,
  `smallvec`, `log`. Независим от `egui-nav`.
- **API.** `Orbit`, `Fan`, `HexOrbit`, `HexField`, `Wheel`, `RadialState`,
  `RadialStyle`, `RadialEvent`/`RadialOutput`, `Pinning`/`Host`/`Placement`,
  `egui_radial::arrange` (`Arrangement`), `stats`.
- **Демо.** `cargo run --release -p egui-radial --example radial-demo`; десятки
  переменных `RADIAL_DEMO_*` (список — в `examples/demo/app.rs`, `RADIAL_DEMO_TRACE`
  — в `trace.rs`); сценарии съёмки в реальном окне — `scripts/radial-acceptance/`.
- **Документы.** [README](../egui-radial/README.md), [CHANGELOG](../egui-radial/CHANGELOG.md),
  [RADIAL-INTEGRATION](RADIAL-INTEGRATION.md), [RADIAL-PERF](RADIAL-PERF.md),
  [RADIAL-SPIKE](RADIAL-SPIKE.md), [спека](superpowers/specs/2026-11-01-egui-radial-design.md),
  планы в [docs/superpowers/plans](superpowers/plans/2026-11-03-egui-radial-stage34.md).
- **Ограничения.** README, раздел Known limits: уходящие элементы поглощают нажатие;
  колесо в том же слое, где панель; Ctrl+колесо (поле egui приватно); открытые
  пункты — [NEXT.md](NEXT.md) (касание на железе, DPI 125/150 % в реальном окне,
  Narrator, замеры CPU). Вид v7 веера и `FAN_BASE` — решения пользователя.

### Окна и хост

#### egui-window
- **Назначение.** Плавающее окно инструментов: перетаскивание, ресайз, сворачивание,
  привязка к краям, тема, сохраняемое состояние.
- **Версия:** 0.1.0. **Features:** `serde` (+`egui/serde`). **Внешние:** `egui`.
- **API.** `WindowPanel`, `WindowResponse`, `WindowState`, `WindowTheme`, `WindowLabels`.
- **Демо.** `cargo run -p egui-window --example window-demo --release`.
- **Документы.** [README](../egui-window/README.md), [CHANGELOG](../egui-window/CHANGELOG.md),
  изменения [audit](../.xflow/changes/egui-window-audit-20261007/design.md) и
  [modernization](../.xflow/changes/egui-window-modernization-20261007/design.md).
- **Ограничения.** Нет докинга (см. `egui-docking`) и анимации сворачивания; все окна
  на `Order::Middle`, поэтому не поднимаются выше `Order::Foreground` (попапов, модалок).

#### egui-docking
- **Назначение.** IDE-докинг на `egui-tabs` + `egui-window`: дерево сплитов из групп
  вкладок, плавающие окна, цели сброса, сериализуемая раскладка `DockLayout`.
- **Версия:** 0.2.0. **Features:** `serde` → `DockLayout` и родственные типы.
- **API.** `dock_area`, `dock_area_with`, `DockState`, `DockConfig`
  (`docking_enabled`, по умолчанию выкл.), `DockViewer`, `DockTheme`, `DockLabels`,
  `DockError`, `splitter` (`SplitterConfig`, `SplitterResponse`).
- **Демо.** `cargo run -p egui-docking --example dock-demo --release`;
  `--example fixed_splitter` (разделитель без дока).
- **Документы.** [README](../egui-docking/README.md), [CHANGELOG](../egui-docking/CHANGELOG.md),
  [VECTRE-DOCK-HOST](VECTRE-DOCK-HOST-2026-10-11.md), [audit](../.xflow/changes/egui-dock-lite-audit-20261007/design.md).
- **Ограничения.** README «Reliability and layout limits»: бюджет восстановления 128
  уровней / 4096 узлов / 100 000 вхождений панелей; вызывайте `forget_ui_state` перед
  уничтожением дока. Докинг в `prof-viewer` — открытый пункт [NEXT.md](NEXT.md).

#### egui-host
- **Назначение.** Windows-хост приложения: winit + wgpu DX12 → WARP, цикл по событиям
  с нулём холостых кадров, темп кадров, безрамочный хром, трей, пробуждение из любого потока.
- **Версия:** 0.1.0. **Features** (default = `tray`, `default_fonts`): `tray` →
  `tray-icon`; `default_fonts` → `egui/default_fonts`; `system-fonts` →
  `egui_system_font_provider`, `fontique`, `skrifa`; `fonts` → `egui-fonts`
  (`HostConfig::fonts(FontSet)`, ставится до `create`); `accesskit` →
  `egui-winit/accesskit`; `prof` → `prof-core`; `testing` (пусто) → модуль `testing`
  и тесты `driver`.
- **API.** `Host`, `HostApp`, `HostConfig`, `CreationContext`, `CloseDecision`,
  `WindowCtl`/`Frame`/`Command`, `HostStats`, `Waker`/`Sender`, `Drives`/`VolumeChange`;
  модули `chrome`, `fonts`, `testing`.
- **Демо.** `cargo run -p egui-host --example demo --release` (нужна `tray`; опции
  `--scenario`, `--seconds`, `--prof` — см. README); `--example startup` (аргументы
  `--shown`, `--transparent`, `--with-gpu`); env `EGUI_HOST_FORCE_WARP=1`.
- **Документы.** [README](../egui-host/README.md), [CHANGELOG](../egui-host/CHANGELOG.md),
  [MIGRATION](../egui-host/MIGRATION.md), [HOST-DISPLAY-AUDIT](HOST-DISPLAY-AUDIT-2026-10-11.md),
  [VECTRE-DOCK-HOST](VECTRE-DOCK-HOST-2026-10-11.md).
- **Ограничения.** README «Известные ограничения»: поведение при RDP вручную не
  проверялось; открытый раздел «Acceptance интеграции VectRE» в HOST-DISPLAY-AUDIT.
  Единственный крейт с `unsafe` в `src` (`platform/win32.rs`, модульный
  `allow(unsafe_code)`), второй — `code-editor/src/keyboard.rs`.

### Спец-виджеты

#### egui-listing
- **Назначение.** Листинг дизассемблера на миллионы строк: стрелки xref, навигация по
  токенам, горячие клавиши IDA, перенос комментариев, публичные цвета токенов.
- **Версия:** 0.1.0. **Features:** `knowledge` → `disasm-knowledge` (семантический слой x86).
- **API.** `listing`, `listing_with_menu`, `ListingSource`, `ListingConfig`,
  `ListingState`, `ListingTheme`, `KeyMap`, `LineBuilder`, `token_color`/`gap_color`,
  `Bookmarks`, bulk-действия (`BulkOutcome`…).
- **Демо.** `cargo run -p egui-listing --example listing-demo --release`.
- **Документы.** [README](../egui-listing/README.md), [CHANGELOG](../egui-listing/CHANGELOG.md),
  [MIGRATION](../egui-listing/docs/MIGRATION.md), [LISTING-SPEC](LISTING-SPEC.md).
- **Ограничения.** README «Design decisions / non-goals (v1)»; открытый пункт —
  semantic Copy и `KeyMap` ([NEXT.md](NEXT.md)); `knowledge` требует `../../useful-lib`.

#### egui-graph
- **Назначение.** Движок графов: раскладка Сугиямы, ортогональная маршрутизация,
  камера, миникарта, LOD, экспорт DOT/SVG, мост `listing` для CFG-узлов.
- **Версия:** 0.1.0. **Features:** `listing` → `egui-listing` (мост токенов). default пуст.
- **API.** `graph_view`, `graph_view_with`, `Graph`, `GraphState`, `GraphTheme`,
  `GraphView`, `Camera`, `Body`, `layout`, `export_dot`, `export_svg`.
- **Демо.** `cargo run -p egui-graph --example graph-demo --release`; env
  `GRAPH_DEMO_SHOT`, `GRAPH_DEMO_SCENE`, `GRAPH_DEMO_ZOOM`, `GRAPH_DEMO_FAUX`, `GRAPH_DEMO_NOBIN`.
- **Документы.** [README](../egui-graph/README.md), [CHANGELOG](../egui-graph/CHANGELOG.md),
  [дизайн](superpowers/specs/2026-09-19-egui-graph-design.md).
- **Ограничения.** README «Decisions and limitations (v1)»: синхронная раскладка;
  рёбра не интерактивны; faux-bold без `theme.font_bold`. AccessKit не подтверждён (раздел 4).

#### egui-hex
- **Назначение.** Hex-просмотрщик/редактор: источник только для чтения + слой патчей,
  дыры, регионы, обзор, инспектор, поиск с маской, группированный undo, goto-выражения.
- **Версия:** 0.1.0. **Features:** `serde` (+`smol_str/serde`).
- **API.** `hex_view`, `HexView`, `HexConfig`, `HexTheme`, `Patches`, `KeyMap`,
  `hex_inspector`, `eval_goto`, `Bookmarks`.
- **Демо.** `cargo run -p egui-hex --example hex-demo --release`; env `HEX_DEMO_SHOT`,
  `HEX_DEMO_SCENE` (`image`, `memory`, `sparse`, `light`, …).
- **Документы.** [README](../egui-hex/README.md), [CHANGELOG](../egui-hex/CHANGELOG.md),
  [дизайн](superpowers/specs/2026-09-19-egui-hex-design.md).
- **Ограничения.** README «Decisions and limitations (v1)»: только перезапись (без
  вставки/удаления байт); поиск и энтропия обзора — в UI-потоке с бюджетом;
  регистронезависимый поиск только для ASCII.

#### code-editor (Rust-имя `code_editor`)
- **Назначение.** Редактор кода на `TextEdit`: 16 языков (включая C), gutter, маркеры,
  поиск/замена; режим `ViewMode::Virtual` (только чтение) — окно построчных галлей
  для документов в мегабайты; слои хоста (символы, вхождения, подсветка, inline-текст).
- **Версия:** 0.1.0. **Features:** нет. **Внешние:** `egui`; `windows-sys` только под `cfg(windows)`.
- **API.** `CodeEditor`, `EditorConfig` (`view`, `host_keys`, `read_only`), `EditorOutput`,
  `EditorTheme` (поле `overlay`), `Language` (`Language::C`, `Custom`), `ViewMode`,
  `SyntaxDefinition`, `SemanticSpan`, `EditorHooks`, `SymbolEvent`, `HostKey`,
  `EditorGeometry`, `LineHighlight`/`RangeHighlight`/`InlineText`/`GutterLabel`.
- **Демо.** `cargo run -p code-editor --example code-editor-demo --release`; env
  `CODE_EDITOR_SCENE` (`dark|light|wrap|search|readonly|empty|scroll|lua|hex|c-readonly`),
  `CODE_EDITOR_THEME`, `CODE_EDITOR_SHOT`; `--example custom_highlighter`.
- **Документы.** [README](../code-editor/README.md), [CHANGELOG](../code-editor/CHANGELOG.md),
  [IMPLEMENTATION](../code-editor/docs/IMPLEMENTATION.md), [LEXER-AUDIT](../code-editor/docs/LEXER-AUDIT.md),
  [HEX-INPUT-DECISION](../code-editor/docs/HEX-INPUT-DECISION.md),
  изменение [code-editor-readonly-viewer](../.xflow/changes/code-editor-readonly-viewer/design.md) (запрос VectRE — `request-vectre.md` рядом).
- **Ограничения.** Вне `Virtual` документ целиком имеет геометрию и полные снимки undo
  `TextEdit`; Enter даёт LF даже в файле с CRLF; кодировка и конвертация строк —
  на стороне приложения. README и CHANGELOG в CRLF.

### Профайлер

#### egui-prof
- **Назначение.** Панель профайлера над `prof-core`: LOD-таймлайн на 10M+ зон, frame bar,
  миникарта, статистика, дерево вызовов, flame graph, сообщения, find zone, compare,
  блокировки; событийный живой режим (`with_live`).
- **Версия:** 0.2.0. **Features:** `symbol-server` → `prof-symbols/symbol-server`.
- **API.** `ProfPanel`, `ProfState`, `ProfConfig`, `ProfEvents`, `ProfTheme`,
  `ProfStrings`, `ProfWorkspace`/`prof_workspace`, `ProfSymbols`, `IdeLauncher`.
- **Демо.** `cargo run -p egui-prof --example prof-demo --release` (`-- --shm`,
  `-- --alloc --shm`); профиль `release-pdb` для имён функций в стеках.
- **Документы.** [README](../egui-prof/README.md), [CHANGELOG](../egui-prof/CHANGELOG.md),
  [изменение profiler-system-audit](../.xflow/changes/profiler-system-audit-ui-20261008/design.md),
  спека профайлера — `../useful-lib/prof-core/docs/SPEC.md` (вне этого репозитория).
- **Ограничения.** README «Known limitations»; открыто в [NEXT.md](NEXT.md): граф вызовов
  на `egui-graph`, горячие стеки, границы ресурсов, native acceptance. Требует
  соседний репозиторий `../useful-lib`.

#### prof-viewer
- **Назначение.** Отдельное приложение-профайлер: живые сессии других процессов
  (`prof-shm`, Windows) и файлы `.prof`, вкладки на `egui-tabs`, темы.
- **Версия:** 0.1.0. **Features:** `symbol-server` → `egui-prof/symbol-server`.
- **Запуск.** `cargo run -p prof-viewer --release -- [--lobby NAME] [FILE.prof …]`; env
  `PROF_VIEWER_VIEW`, `PROF_VIEWER_MEMORY_TAB`, `PROF_VIEWER_HOT_ZONE`,
  `PROF_VIEWER_SETTINGS`, `PROF_VIEWER_MAX_INPUT_MIB`, `PROF_VIEWER_MAX_MODEL_MIB`,
  `PROF_VIEWER_SCREENSHOT`, `PROF_VIEWER_SCREENSHOT_AFTER_MS`, `PROF_SHM_LOBBY`.
- **Документы.** [README](../prof-viewer/README.md), [CHANGELOG](../prof-viewer/CHANGELOG.md).
- **Ограничения.** Живые сессии — только Windows; файлы — везде. Докинг и сохранение
  раскладки — открытый пункт [NEXT.md](NEXT.md). Нет автотестов в `tests/` (31 inline).

## 4. Матрица возможностей

Колонки — крейты (три таблицы по слоям, строки одни и те же). Правила значений — в
разделе 1. «да*» — только частично или в одной подсистеме, пояснение в сноске под
таблицей. Основание: `Cargo.toml`/metadata (features), `grep` по `src/` (AccessKit:
`accesskit`/`widget_info`; скин: `OverlaySkin`/`egui_hint`/`egui_popup`), README.

### 4.1. Ядро, тема, оверлеи

| Возможность | mods-core | test-rig | icons | fonts | theme (+4 пака) | theme-kit | hint | popup | modal | toast |
|---|---|---|---|---|---|---|---|---|---|---|
| Виртуализация | — | — | — | — | — | — | — | — | — | — |
| serde (feature) | — | — | — | — | — | — | — | — | — | — |
| AccessKit / a11y | да* | инструмент (читает дерево) | — | — | — | — | — | да* | да | да |
| Мост темы через kit | определяет `OverlaySkin` | — | да (`icons`) | — (пак шрифт не диктует) | ядро | это он | да (`overlay`) | да (`overlay`) | да (`modal`) | да (`toast`) |
| OverlaySkin / hint / popup | определяет скин | — | — | — | — | мост `overlay_skin` | да | да | — | — |
| Без холостых перерисовок | не применимо | не применимо | не применимо | один repaint при `install`, повтор — 0 (тест) | не применимо | один repaint при смене темы | да (README) | да (README) | да (README) | да (README) |
| Демо / сцена | `filter-bar-demo` | — | — | `fonts-demo` + `FONTS_DEMO_SCENE` | `theme-demo` | `theme-kit-demo` | `overlay-demo` | в `overlay-demo` | `modal-demo` | `toast-demo` |
| Opt-in флаги | — | — | — | каждая шрифтовая фича, `system-fonts`, `icons` | `canvas` (default) | features-мосты | `HintOptions` | `Popup` (outside-click) | — | — |

\* `egui-mods-core`: `widget_info` в `filter_bar` и обработка AccessKit Click в `input`; `egui-popup`:
`header` задаёт подпись для скринридера. Глубина a11y по крейтам не измерялась.

### 4.2. Таблицы, навигация, окна, хост

| Возможность | vtable | vtree | tabs | nav | menu | radial | window | docking | host |
|---|---|---|---|---|---|---|---|---|---|
| Виртуализация | да (1M строк) | да | — | да (только `Switcher`: раскладываются видимые строки) | — | — | — | — | — |
| serde (feature) | — | — | — | да | — | да | да | да | — |
| AccessKit / a11y | да | да | да | да | да | да (полная) | да | да | да (`accesskit`) |
| Мост темы через kit | да (`vtable`) | через `TableTheme` (`vtable`) | да (`tabs`) | да (`nav`) | — | да (`radial`) | да (`window`) | да (`dock`) | `chrome` в хосте (палитра из `ActiveTheme`) |
| OverlaySkin / hint / popup | — | — | свой слой превью (по замыслу) | — | — | — | — | да (`DockTheme::overlay`, popup) | — |
| Без холостых перерисовок | да (README, тесты) | да (README, тесты) | да (README) | да (README, тесты) | да (README) | да (раздел «Idle guarantee») | да (README) | да (README) | да (нуль холостых кадров) |
| Демо / сцена | `vtable-demo`, `streaming` | `vtree-demo` | `tabs-demo`, `tabs-styles` | `nav-demo` | в демо host | `radial-demo` | `window-demo` | `dock-demo`, `fixed_splitter` | `demo`, `startup` |
| Opt-in флаги | — | — | `show_with_content`, превью | перетаскивание порядка | — | `pan`, `slots`, `session` | — | `docking_enabled` | `tray`, `system-fonts`, `fonts`, `accesskit`, `prof` |

### 4.3. Спец-виджеты и профайлер

| Возможность | listing | graph | hex | code-editor | prof | prof-viewer |
|---|---|---|---|---|---|---|
| Виртуализация | да (миллионы строк) | LOD и отсечение (не строки) | да (строки; источник 1 ТиБ с дырами) | да, только `ViewMode::Virtual` | LOD-таймлайн 10M+ зон | не проверено |
| serde (feature) | — | — | да | — | — | — |
| AccessKit / a11y | да (`widget_info`) | — (не найдено) | да | да | да | не проверено |
| Мост темы через kit | да (`listing`) | да (`graph`) | да (`hex`) | да (`code-editor`) | да (`prof`) | потребитель kit (`prof`, `tabs`) |
| OverlaySkin / hint / popup | да (`ListingTheme::overlay`, hint, popup) | да (`GraphTheme::overlay`, hint) | да (`HexTheme::overlay`, hint, popup) | да (`EditorTheme::overlay`, hint, popup) | — | — |
| Без холостых перерисовок | не проверено | да (README, тесты) | да (README) | да (README) | да (событийный `with_live`) | да (README «Event-driven») |
| Демо / сцена | `listing-demo` | `graph-demo` + `GRAPH_DEMO_SCENE` | `hex-demo` + `HEX_DEMO_SCENE` | demo + `CODE_EDITOR_SCENE` (10 сцен) | `prof-demo` | сам бинарь |
| Opt-in флаги | `knowledge` | `listing` | `serde` | `ViewMode::Virtual`, `host_keys`, слои хоста | `symbol-server`, `follow_smooth_ms` | `symbol-server` |

## 5. Карта документов

Что актуально, что историческое. «Живой» — правится вместе с кодом; «снимок» —
фиксирует состояние на дату и не обязан совпадать с кодом.

| Документ | Что описывает | Статус |
|---|---|---|
| [README.md](../README.md) | вход в репозиторий: крейты, стек, сборка, демо, документация | живой |
| [AGENTS.md](../AGENTS.md) | правила и раздел Layout для агентов (CLAUDE.md ссылается на него) | живой |
| [docs/INVENTORY.md](INVENTORY.md) | этот документ: инвентарь | снимок на дату в шапке |
| [docs/NEXT.md](NEXT.md) | только открытые пункты (профайлер, VectRE, listing Copy, code-editor, egui-fonts, radial, native QA) | живой |
| [egui-fonts](../egui-fonts/README.md): README, [CHANGELOG](../egui-fonts/CHANGELOG.md), [NOTICE](../egui-fonts/NOTICE), [assets/CATALOG.md](../egui-fonts/assets/CATALOG.md), [assets/SUBSETS.md](../egui-fonts/assets/SUBSETS.md) | контракт, размеры, лицензии и SHA-256 шрифтов, воспроизведение подмножеств | живые |
| [.xflow/changes/egui-fonts-manager](../.xflow/changes/egui-fonts-manager/design.md) | дизайн `egui-fonts`, Ruling R1–R16 (возможности epaint, ассеты, интеграция) | контракт изменения (пока не архивирован) |
| README/CHANGELOG крейта | контракт крейта и журнал («Не выпущено» — на русском) | живой |
| `docs/MIGRATION.md` в [egui-vtable](../egui-vtable/docs/MIGRATION.md), [egui-listing](../egui-listing/docs/MIGRATION.md), [egui-host](../egui-host/MIGRATION.md) | миграции потребителей | живой |
| [code-editor/docs](../code-editor/docs/IMPLEMENTATION.md) | реализация, аудит лексеров, решение по hex-вводу, снимки `assets/` | живой |
| [LISTING-SPEC.md](LISTING-SPEC.md) | текущая спецификация листинга | живой |
| [RADIAL-INTEGRATION.md](RADIAL-INTEGRATION.md), [NAV-VAILCORE-INTEGRATION.md](NAV-VAILCORE-INTEGRATION.md) | инструкции подключения в Vailcore | живые |
| [RADIAL-PERF.md](RADIAL-PERF.md) | цена мода и бюджет кадра (разделы 15–17 — аудит 09–10.11.2026) | живой |
| [RADIAL-SPIKE.md](RADIAL-SPIKE.md) | спайк egui 0.37 (этап 0) | историческое |
| [HOST-DISPLAY-AUDIT-2026-10-11.md](HOST-DISPLAY-AUDIT-2026-10-11.md), [VECTRE-DOCK-HOST-2026-10-11.md](VECTRE-DOCK-HOST-2026-10-11.md) | аудит хоста и контракт DOCK-1/HOST-1 | снимок; раздел «Acceptance интеграции VectRE» открыт |
| [VECTRE-FEEDBACK.md](VECTRE-FEEDBACK.md), [E-NXT-FEEDBACK.md](E-NXT-FEEDBACK.md), [VECTCORE-FEEDBACK.md](VECTCORE-FEEDBACK.md), [NXT-REDB-STUDIO-FEEDBACK.md](NXT-REDB-STUDIO-FEEDBACK.md) | заявки и ответы потребителей (правит и их сторона) | живые; не добавлять `git add -A` вслепую |
| [docs/superpowers/specs](superpowers/specs/2026-11-01-egui-radial-design.md) | дизайн-спеки graph, hex, nav, radial | историческое/опорное (radial обновлялся 09.11) |
| [docs/superpowers/plans](superpowers/plans/2026-11-03-egui-radial-stage34.md) | планы nav и radial (этапы 1–4) | историческое (задачи выполнены) |
| [.xflow/changes/](../.xflow/changes/code-editor-readonly-viewer/design.md) | контракты изменений: дизайн, proposal, задачи | все 12 каталогов — все пункты `tasks.md` закрыты (исторические); активным в `.xflow/.active` значится `code-editor-readonly-viewer`; в `archive/` один пакет |
| `scripts/` ([check.sh](../scripts/check.sh), [radial-acceptance/README](../scripts/radial-acceptance/README.md)) | гейт качества и сценарии съёмки | живые |

Прочее: `Theme/README.md` — обзор паков (живой, но частично устарел, см. раздел 6);
`code-editor/NOTICE` — атрибуция лицензий.

## 6. Расхождения, найденные при инвентаризации

Здесь только то, что подтверждено файлами. Документацию, помеченную «исправлено»,
правили в этой же работе; дефекты кода (раздел «Код и сборка») тоже исправлены там, где указано.

### Документация (исправлено)

1. Корневой README утверждал `egui-tabs → egui-modal`; по metadata `egui-tabs`
   зависит от `egui-icons` и `egui-mods-core`, `egui-modal` — нет. Исправлено.
2. Корневой README утверждал `egui-prof → … + egui-tabs`; фактически `egui-prof` →
   `egui-vtable`, `egui-vtree`, `egui-icons`, `egui-mods-core`, `prof-core`,
   `prof-symbols`; `egui-tabs` использует `prof-viewer`. Исправлено.
3. В таблице корневого README не было отдельных строк для `egui-theme`, четырёх
   паков и `egui-theme-kit` (одна строка «Theme/»), а список демо пропускал
   `overlay-demo`, `nav-demo`, `radial-demo`, `tabs-styles`, `custom_highlighter`,
   `streaming`, `theme-demo`, `filter-bar-demo`, `startup`. Исправлено.
4. Корневой README утверждал «каждый виджетный крейт имеет `examples/`»: у
   `egui-menu` и `egui-popup` каталога нет (демо popup — в `egui-hint`, меню — в демо
   `egui-host`). Исправлено.
5. AGENTS.md ссылался на `docs/assets/c-readonly.png`; файл лежит в
   `code-editor/docs/assets/c-readonly.png` (корневого `docs/assets` нет). Исправлено.
6. README `egui-theme-kit`: в таблице features не сказано, что `hex`, `listing`,
   `graph`, `code-editor` включают `overlay`. Исправлено.
7. `Theme/README.md` перечисляет features-мосты «hex/listing/graph/vtable/tabs/window/modal»
   (в kit их 15) — см. таблицу в README kit. Исправлено ссылкой.

### Документация (открыто)

8. `egui-host/README.md` был целиком на русском (77 КБ), вопреки правилу «README крейтов — на
   английском»; переведён на английский, пометка «README in Russian» убрана из AGENTS.md. Исправлено.
9. `egui-test-rig`, `egui-vtable`, `egui-vtree`: README и CHANGELOG были в CRLF, хотя
   `.gitattributes` (`* text=auto eol=lf`) требует LF, а CRLF допустим только у
   `code-editor`. Приведены к LF (в индексе уже был LF). Исправлено.
10. В `egui-prof/Cargo.toml` версия `0.2.0` с первого коммита крейта, релизов и тегов
    не было (`publish = false`); в `egui-prof/CHANGELOG.md` добавлена честная пометка,
    что всё накопленное относится к «Не выпущено». Исправлено.
11. `.xflow/.active` указывает на `code-editor-readonly-viewer`, хотя все пункты
    его `tasks.md` закрыты; архивацию делает человек (`xflow change archive`).
12. `egui-mods-core/src/lib.rs` пишет «сам крейт не зависит ни от одного крейта
    workspace»; это верно для обычных зависимостей, но у крейта есть dev-зависимость
    `egui-test-rig`. Формально не противоречие, оговорка в документации отсутствует.

### Код и сборка

13. `scripts/check.sh`: цикл «egui-theme-kit: каждая фича отдельно» не включает
    feature `overlay` (и `widgets`), хотя AGENTS.md и README kit обещают проверку
    каждой feature отдельно. **Исправлено:** в цикл добавлены `overlay` и `widgets`.
14. 95 атрибутов `#[allow(clippy::too_many_arguments)]` вне `tests/` (`egui-vtable` 27,
    `egui-prof` 25, `egui-listing` 19, `egui-vtree` 10, остальные в `egui-hex`,
    `egui-tabs`, `egui-nav`, `code-editor`, `egui-modal`, `egui-radial`) избыточны:
    `too_many_arguments = "allow"` задан в `[workspace.lints.clippy]`, и все крейты,
    кроме `egui-host`, наследуют его. Без обоснования; аналогично избыточны
    `too_many_lines`, `must_use_candidate`, `cast_*` у `egui-prof` (pedantic выключен). **Исправлено:** удалено 102 избыточных атрибута в 40 файлах (pedantic выключен, `too_many_arguments` разрешён в workspace).
15. `egui-host/Cargo.toml` не наследует workspace-линты, а дублирует их своим блоком
    `[lints.*]` с дополнительными allow (`needless_lifetimes`, `match_same_arms`, …);
    списки расходятся с `[workspace.lints.clippy]`. **Исправлено:** `egui-host` наследует `[lints] workspace = true`; собственные списки совпадали с workspace построчно, послаблений не было.
16. `egui-host/src/platform/win32.rs:9` — `#![allow(unsafe_code)]` на весь модуль,
    а AGENTS.md требует «narrowly scoped» (у `code-editor/src/keyboard.rs` —
    точечные `#[allow]` на каждый блок). Основание в шапке файла есть. **Оставлено осознанно:** `unsafe` стоит почти в каждой функции FFI-модуля; к `allow` добавлены `reason` и развёрнутое обоснование.
17. `egui-host/src/platform/win32.rs:270` (`subclass_proc`) и `:400`
    (`decode_device_change`): `unsafe fn` без раздела `# Safety` (у `decode_power`,
    `:469`, он есть); для `:400` инварианты изложены прозой, для `:270` — нет. **Исправлено:** у `subclass_proc` добавлен `# Safety`; у `decode_device_change` раздел уже был.
18. Прочие `allow` без обоснования: `egui-prof/src/frame_tail.rs:49-50`
    (`dead_code` на полях гарда), `egui-radial/src/lib.rs:68,73` (`dead_code` у
    doctest-заглушек, комментарий выше есть), `egui-listing/src/addr_select.rs:463`,
    `egui-nav/src/switcher/filter.rs:177` (`single_range_in_vec_init`),
    `Theme/egui-theme-kit/src/active.rs:294` (`unused_self`). `#[expect]` с `reason`
    используется только в `egui-radial/src/place/hud.rs:600`. **Исправлено:** добавлены `reason`, лишние `allow` удалены.
19. Публичные элементы без `///` (грубая оценка, `pub fn/struct/enum/trait/const/type/mod`
    без `///` строкой выше; `pub mod x;` с докой в самом модуле дают ложные
    срабатывания): `egui-hex` 88/371, `egui-listing` 60/264, `egui-graph` 53/192,
    `egui-mods-core` 42/197, `egui-prof` 29/245, `egui-vtable` 26/280, `egui-vtree`
    25/172, `code-editor` 19/152, `egui-docking` 10/137, `egui-window` 9/48; чисто —
    `egui-hint`, `egui-popup`, `egui-nav`, `egui-menu`, `egui-icons`, паки.
    Примеры: `egui-hex/src/config.rs:44`, `egui-listing/src/builder.rs:75`,
    `egui-graph/src/body.rs:111`, `egui-mods-core/src/bookmarks.rs:31`,
    `egui-vtable/src/api.rs:317` (`Sizing`), `egui-vtree/src/arena.rs:305` (`NodeId`),
    `code-editor/src/keyboard.rs:10` (`KeyboardLayoutStatus`),
    `egui-docking/src/layout.rs:300` (`GroupLayout`), `egui-window/src/lib.rs:505`
    (`draggable`), `egui-prof/src/camera.rs:166`. **Открыто:** `#![warn(missing_docs)]` включён только в `egui-docking`, `egui-radial`, `egui-hex/src/layout.rs`; массовое документирование публичного API — отдельная работа (в [NEXT.md](NEXT.md)).
20. Проверено и в порядке: `unsafe` в непроверочном коде есть только в
    `egui-host/src/platform/win32.rs` и `code-editor/src/keyboard.rs`, у всех блоков
    `// SAFETY:` рядом (кроме п. 17 — это объявления, не блоки); мёртвых feature нет
    (`symbol-server` и `default_fonts` — сквозные, не требуют `cfg`); path-зависимости
    между крейтами везде без `version` (`*`), расхождения версий нет; README и CHANGELOG
    есть у всех 29 крейтов; все markdown-ссылки корня, `docs/`, крейтов существуют.
21. `scripts/check.sh` получил шаг «egui-fonts: матрица фич»: clippy без фич, со всеми и
    по каждой фиче отдельно (список — из `[features]` `egui-fonts/Cargo.toml`), тесты и
    rustdoc без фич и со всеми, плюс шаг `egui-host` с фичей `fonts` и проверка, что без неё
    `egui-fonts` в графе `egui-host` нет.
