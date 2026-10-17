# Обратная связь от E-NxT (потребитель крейтов)

Живой список, как `VECTRE-FEEDBACK.md`: E-NxT (`../E-NxT`, лаунчер/шелл на egui 0.36, свой winit+wgpu
цикл, без eframe) подключает крейты path-dep'ами (`egui-window`, `egui-modal`, `egui-vtable`,
`Theme/egui-theme-kit` с фичами `packs, canvas, window, modal, vtable`) и записывает сюда просьбы.
Пункты с ☐ открыты, ☑ — закрыты на вашей стороне.

## Theme — новый пак «Slate Rider» (заявка 2026-09-27)

- ☑ 1. **Пак с родной палитрой NxT.** *(закрыт 2026-09-27)* E-NxT переключает скины на лету через `egui-theme-kit`
  (`Skin::{Nxt, NightRider, DarkOutlet, DayRider}` в `crates/theme/src/skin.rs`), но собственная палитра
  живёт у нас константой `NXT_DARK` (`crates/theme/src/tokens.rs`) и в kit не попадает: её нельзя выбрать
  в `egui_theme_kit::packs()`, у неё нет тестов контраста, канваса и мостов «из коробки». Просьба — завести
  пак по образцу Night Rider / Dark Outlet.

  **Имя.** Предлагаем **Slate Rider** — `egui-theme-slate-rider`, `id = "slate-rider"`,
  `NAME = "Slate Rider"`: сланцево-серо-синий фон, в линейке «…Rider» рядом с Night / Day Rider.
  Запасные варианты, если имя не ляжет: «Harbor Slate», «NxT Classic».

  **Источник цветов** — живая Dear ImGui-тема оригинального NxT:
  `../Dear-imgui-custom-mod/crate/src/theme/dark.rs` (сверено со скриншотами оригинала, не только с
  исходником). Отображение на `ThemePalette`:

  | Токен `ThemePalette` | Значение | Константа оригинала | Роль в оригинале |
  |---|---|---|---|
  | `ground` | `#2F343E` | `BG` | `WindowBg`, фон скроллбара |
  | `surface` | `#31353D` | `BG_CHILD` / `BG_POPUP` / `TITLE_BG` | карточки, попапы, заголовки окон |
  | `well` | `#2B2F38` | `STATUSBAR_BG` | статус-бар **и** nav-рейл (один общий тон хрома) |
  | `hair` | `#3F4654` | `BORDER` | рамки (в оригинале с α 0.70), разделители (α 0.50) |
  | `ink` | `#E0E4EA` | `FG` | основной текст |
  | `ink_dim` | `#A9B6C4` | — | в оригинале два уровня текста; это промежуточный уровень E-NxT |
  | `muted` | `#8A92A1` | `FG_MUTED` | подписи, disabled (в оригинале α 0.6) |
  | `accent` | `#5B9BD5` | `ACCENT` | кнопки, выделение, активный хром |
  | `selection_ink` | `#E0E4EA` | `FG` | текст на выделении |
  | `cta` | `#5B9BD5` | `ACCENT` (Button α 0.85) | основное действие |
  | `cta_ink` | см. п. «Контраст» | `FG` | текст на кнопке |
  | `ok` | `#5FB870` | `SUCCESS` | |
  | `warn` | `#D9A643` | `WARNING` | |
  | `danger` | `#E06060` | `DANGER` | |
  | `corner` | `6.0` | — | радиус E-NxT (окна `egui-window` тоже 6) |
  | `is_dark` | `true` | | |

  Дополнительные константы оригинала — на случай, если мостам (`widgets.rs`) пригодятся явные состояния
  вместо `hover_mix`/`active_mix`: `ACCENT_HOVER #6BAADF`, `ACCENT_ACTIVE #4A8AC4`; кнопки-«secondary» /
  `FrameBg` `SECONDARY #3B414D`, hover `#48505E`, active `#555E6E`; скроллбар grab `#48505E`, hover
  `#5A6375`, active = `ACCENT`; активная вкладка `#3B414D`; бейдж nav `#C03030`; затемнение модалки —
  чёрный α 0.50. Кнопки titlebar: свернуть `#FCBF00`, развернуть `#4FC3F7`, закрыть `#EF5350`.

  **Контраст (WCAG 2.x, посчитан по формуле `egui_theme::contrast_ratio`).** Пак, как и остальные, должен
  держать текстовые токены ≥ 4.5:1 на `ground`/`surface`/`well`. Оригинал местами не дотягивает:

  | Токен | на ground | на surface | на well | Статус |
  |---|---|---|---|---|
  | `ink #E0E4EA` | 9.79 | 9.64 | 10.50 | ок |
  | `ink_dim #A9B6C4` | 6.05 | 5.96 | 6.50 | ок |
  | `muted #8A92A1` | **3.99** | **3.93** | **4.28** | поднять |
  | `accent #5B9BD5` (как текст) | 4.22 | 4.16 | 4.53 | ок для заливок; ссылки — через `link()` |
  | `ok #5FB870` | 5.10 | 5.02 | 5.48 | ок |
  | `warn #D9A643` | 5.64 | 5.56 | 6.06 | ок |
  | `danger #E06060` | **3.57** | **3.52** | **3.84** | поднять |
  | `FG` на `ACCENT` (кнопка) | 2.32 | | | см. ниже |

  Просьба: поступить так же, как в Dark Outlet / Night Rider, — **тот же тон, светлее** до AA и
  комментарий `// Было #… (x.xx:1) — поднято до AA` рядом с полем, чтобы исходное значение осталось
  видно. Фоны (`ground`/`surface`/`well`/`hair`) и `accent` не трогать: это идентичность NxT.
  `cta_ink`: у оригинала `FG` на `ACCENT` — 2.32:1 (белый — 2.96:1), до AA доходит только тёмный текст
  (`#0C1016` → 6.44:1). Выбор за вами: тёмный `cta_ink`, либо `cta` темнее акцента (ближе к
  `ACCENT_ACTIVE`) с белым текстом. Нам важно, чтобы получилось читаемо; конкретный вариант не
  принципиален.

  **Канвас.** Не обязателен. Если делать, то еле заметная сетка/шестиугольники в тоне `#3F4654` поверх
  `#2F343E`, как тайл Night Rider (96×56). Плоский фон тоже подойдёт.

  **Что сделаем у себя, когда пак появится.** `Skin::Nxt` станет обёрткой над `slate-rider`
  (`Tokens::from_palette`), `NXT_DARK` → производная от `PALETTE`, фича `slate-rider` войдёт в `packs`.
  Тест E-NxT `palette_round_trips_through_tokens` уже проверяет отображение kit ↔ токены.

  **Сделано (2026-09-27):** крейт `egui-theme-slate-rider` (`Theme/SlateRider`), `id = "slate-rider"`,
  `NAME = "Slate Rider"`. В kit — фича `slate-rider` (входит в `packs`), в `packs()` — после Dark Outlet
  (порядок: тёмные, затем светлые; `default_pack()` по-прежнему Night Rider). Значения сверены с `dark.rs`
  оригинала; фоны (`ground`/`surface`/`well`/`hair`), `accent`, `ink`, `ink_dim`, `selection_ink`, `ok`,
  `warn`, `corner = 6` — ровно по таблице выше. Поднято (тот же тон HSL, светлее; комментарий `// Было …` в коде):
  - `muted` `#8A92A1` → **`#979FAC`**: 4.68 / 4.61 / 5.02 на ground / surface / well (ступени
    `ink` 9.64 > `ink_dim` 5.96 > `muted` 4.61 на surface сохранены);
  - `danger` `#E06060` → **`#E78282`**: 4.71 / 4.64 / 5.05.

  **CTA:** выбран вариант «светлый текст на затемнённом CTA» — так решено в Night Rider (`#F0F0F0` на `#476BA2`)
  и Dark Outlet (`#FFFFFF` на `#3871B8`), и кнопка NxT остаётся синей кнопкой со светлой подписью, как в оригинале.
  **`cta = #3078BA`** (тон `ACCENT`, темнее `ACCENT_ACTIVE #4A8AC4`), **`cta_ink = #FFFFFF`** — **4.64:1**.
  `accent` не тронут: выделение, прогресс, активный хром — прежний `#5B9BD5`. Если нужен «тот самый» цвет
  кнопки 1-в-1, альтернатива — тёмный `cta_ink` на `cta = accent` (6.44:1 с `#0C1016`), но это сменило бы
  привычный вид кнопки; оставили синий со светлым текстом.

  Явные состояния (`ACCENT_HOVER`/`ACTIVE`, `SECONDARY*`, скроллбар) в палитру не добавлены: у `ThemePalette`
  таких полей нет, мосты строят hover/active через `hover_mix`/`active_mix` одинаково для всех паков. Пак
  проходит все тесты контраста ядра (`egui-theme/tests/contrast.rs`) и мостов kit (vtable, tabs, window, modal,
  prof, dock, hex, listing, graph). Если понадобятся точные состояния оригинала — это отдельный пункт
  (новые поля палитры для всех паков).

  **Канвас:** `CANVAS_PNG` (фича пака `canvas` по умолчанию; в kit — через `canvas`), тайл **64×64**,
  бесшовный: точка 1 px каждые 8 px (`#3B424E` — `hair` над `ground` на 75 %, ΔL\* ≈ 6), в узле (32, 32)
  раз на тайл — крестик 5×5 (`#474F5F`, ΔL\* ≈ 12). Жёсткие пиксели, рисовать 1:1 с `LINEAR_REPEAT`.
  Генератор — `Theme/SlateRider/scripts/gen_canvas.py` (детерминированный). Скриншота-эталона нет:
  источник палитры — код темы.

- ☑ 2. **`egui_theme::apply` и хост со своим `Style`.** *(закрыт 2026-09-27)* Мелочь, не блокирует. E-NxT применяет палитру
  своей функцией (`e_nxt_theme::style::apply`), потому что добавляет `text_options.subpixel_binning =
  false` (аналог `pixel_snap_h(true)` оригинала), `tooltip_delay = 0.3`, `item_spacing 6×6`. Было бы
  удобно получать от kit готовый `Visuals`/`Style` и накладывать свои правки поверх:
  `egui_theme::visuals(p)` уже есть; не хватает `style(p) -> Style`, чтобы не повторять раскладку
  радиусов и обводок виджетов.

  **Сделано (2026-09-27):** в `egui-theme` (и реэкспортом в `egui-theme-kit`):
  - `style(&palette) -> egui::Style` — `Style::default()` с `visuals(p)`: вся раскладка темы (заливки, радиусы
    `corner`, обводки `hair`/акцента, текст виджетов по состояниям, окна, меню, выделение) живёт в
    `Style::visuals`; отступы/шрифты/взаимодействие — по умолчанию egui, их хост правит сам;
  - `style_onto(&mut Style, &palette)` — заменить только visuals в уже настроенном стиле хоста (ровно то, что
    `apply` делает с каждым стилем контекста);
  - `preference(&palette) -> ThemePreference` — `Dark`/`Light` под палитру; `ThemePack::style()`.

  `apply` не изменился: тест `style_matches_apply_on_default_context` — `apply(ctx, p)` ≡
  `ctx.set_theme(preference(p)); ctx.all_styles_mut(|s| *s = style(p))` на контексте по умолчанию.
  Нюанс: `subpixel_binning` в egui 0.36 — поле `Visuals::text_options`, поэтому правки visuals — **после**
  `style(p)` и заново при каждом переключении скина (палитра заменяет visuals целиком):

  ```rust
  fn host_style(p: &egui_theme::ThemePalette) -> egui::Style {
      let mut style = egui_theme_kit::style(p);
      style.visuals.text_options.subpixel_binning = false; // аналог pixel_snap_h(true)
      style.interaction.tooltip_delay = 0.3;
      style.spacing.item_spacing = egui::vec2(6.0, 6.0);
      style
  }

  // старт и каждая смена скина:
  ctx.set_theme(egui_theme_kit::preference(p));
  let style = host_style(p);
  ctx.all_styles_mut(|s| *s = style.clone());
  ```

  Заодно (аудит тем, только добавления — существующие вызовы не ломаются): в kit появился
  `egui_theme_kit::ActiveTheme` — «восстановить id из настроек → применить → переключить на лету» одним объектом
  (`restore(ctx, saved_id)`, `switch_to_id`, `picker(ui)` для меню, `toggle_dark_light`, `paint_backdrop`,
  `widgets()` — все включённые мосты из одной палитры через `widgets::WidgetThemes`). Смена пака освобождает
  прежнюю текстуру холста и просит одну перерисовку, тот же пак — без действий. Для `Skin` E-NxT: после
  `theme.switch…` → `host_style(theme.palette())`, как выше.

## egui-mods-core — `filter_bar` (заявка 2026-10-12)

- ☑ 3. **Текст в поле фильтра прижат к верху.** *(закрыт 2026-10-12)* `filter_bar` кладёт `TextEdit::singleline` в
  `edit_rect` высотой `interact_size.y` через `ui.place`, но без `.vertical_align(egui::Align::Center)`.
  У `TextEdit` по умолчанию `Align2::LEFT_TOP`, поэтому при высоте поля больше естественной (у E-NxT
  `interact_size.y = 22`) введённый текст и подсказка сидят на 2–3 px выше счёта «N из M» и крестика,
  которые центрированы. Видно на скриншоте окна «Процессы» E-NxT (`target/ui-shots/processes_*.png`,
  сцена `ui_shot_shell_parts`). Просьба: `.vertical_align(Align::Center)` у поля (у E-NxT тот же фикс
  везде — `form::center_text`). Обходить на своей стороне не будем — поле целиком ваше.

  **Сделано (2026-10-12):** у поля `.vertical_align(Align::Center)` — диагноз верный: `ui.place`
  растягивает `TextEdit` на всю высоту `edit_rect` (раскладка `centered_and_justified`), а атом текста
  выровнен `LEFT_TOP`. Теперь текст, подсказка, лупа, счёт и крестик на одной средней линии при любой
  `interact_size.y`. API не менялся — у E-NxT ничего делать не нужно, только обновить зависимость.
  Тест `text_and_hint_are_centered_in_a_tall_bar` (высота 32, текст и подсказка: отклонение центра
  ≤ 1 px; до правки — 8.5 px). Проверено release-скриншотом `filter-bar-demo` (новая строка
  «Высокое поле», `interact_size.y = 22`).

## egui-vtable — подпись `CellKind::Button` (заявка 2026-10-12)

- ☑ 4. **Подпись кнопки в ячейке не обрезается.** *(закрыт 2026-10-12)* `paint::button_rect` ограничивает ширину пилюли
  шириной ячейки (`min(cell_w)`), но `draw_button` рисует подпись целиком по центру — длинный текст
  вылезает за пилюлю с обеих сторон и срезается клипом ячейки («‹ выше (DE (Frankfurt) →»). У
  `CellKind::Text` такого нет — там `…`. Пример: таблица аккаунтов E-NxT, колонка VPN — кнопка с
  текстом «Как выше (DE (Frankfurt) → NL)» в колонке ~170 px (сцена `ui_shot_profile_page`,
  `target/ui-shots/profile_accounts.png`). Просьба: когда подпись шире `rect − 2·pad`, обрезать её
  с `…` (как `egui_mods_core::text::elided_job`), полный текст — в подсказке/AccessKit-имени.
  Сейчас мы дали колонке растягиваться; со стороны E-NxT обходить не будем.

  **Сделано (2026-10-12):** `CellKind::Button`: подпись шире `rect − 2·8` px обрезается с `…` тем же
  `egui_mods_core::text::elided_job`, что и `CellKind::Text` (через `paint::truncated_galley`, без
  дублирования). Полный текст — в подсказке при наведении (когда подпись реально обрезана) и в имени
  AccessKit (`WidgetInfo::labeled` всегда получал полный текст). Влезающая подпись рисуется ровно как
  раньше: тот же `layout_no_wrap`, повторная раскладка только при переполнении, так что в частом случае
  аллокаций не прибавилось. Проверка на соседях: `CellKind::Badge` страдал тем же (метка в сжатой колонке
  резалась клипом) — теперь тоже `…` + подсказка; `Checkbox`/`Meter`/`Arrow` подписей внутри формы не
  имеют. `paint::draw_button`/`draw_badge` (`#[doc(hidden)]`/внутренние) теперь возвращают `bool` «обрезано».
  Тесты (`egui-vtable/tests/basic.rs`): `button_long_label_is_elided_inside_the_pill`,
  `button_short_label_is_not_elided`, `button_label_that_just_fits_is_not_elided`,
  `button_elided_label_keeps_full_text_in_hover_tooltip`, `badge_long_label_is_elided_inside_the_pill`,
  `badge_short_label_is_not_elided`. Проверено release-скриншотом `vtable-demo` (колонка «Действие»
  80 px, «Открыть в новой вкладке» → «Откры…» внутри пилюли). E-NxT: ничего менять не нужно, колонку можно
  снова делать фиксированной.

## egui-window — радиус окна в публичном API (заявка 2026-10-12)

- ☑ 5. **`CORNER_R` приватный, а потребителю он нужен.** *(закрыт 2026-10-12)* E-NxT скругляет внутренние полосы
  окна «Настройки» (нижние углы панели категорий и контента — `settings/view.rs`) ровно по радиусу
  окна `egui-window`, а он `pub(crate) const CORNER_R: u8 = 6` (`lib.rs:97`). Поэтому у нас копия
  `WINDOW_CORNER_RADIUS = 6` с комментарием «должно совпадать» — если радиус у вас поменяется, наши
  углы тихо разойдутся с рамкой. Просьба: публичный способ узнать радиус — `pub const CORNER_RADIUS`
  или поле `WindowTheme::corner_radius` (тогда его сможет задать и мост kit из `ThemePalette::corner`).
  `body_frame_corner_radius` — другое (рамка тела, 4).

  **Сделано (2026-10-12):** в `egui-window`:
  - `WindowTheme::corner_radius: u8` (по умолчанию `6`) — радиус рамки, тела, заголовка и тени окна;
    рисуется не больше 13 (половина высоты заголовка), иначе скругления заголовка перекрылись бы;
  - `pub const egui_window::CORNER_RADIUS: u8 = 6` — значение по умолчанию (бывшая приватная `CORNER_R`);
  - `body_frame_corner_radius` — отдельное поле, не тронуто. Поведение по умолчанию не изменилось.

  Мост kit (`widgets::window_theme`) радиус **не задаёт**: `ThemePalette::corner` — радиус виджетов
  (2.0 у DarkOutlet / DayRider / NightRider, 6.0 только у Slate Rider), и привязка визуально сузила бы
  окна трёх паков с 6 до 2 (другие мосты обходят это через `.max(4.0)`). Тест
  `window_bridge_keeps_default_corner_radius` закрепляет это.
  Тесты (`egui-window/tests/basic.rs`): `default_corner_radius_is_the_public_constant_six`,
  `theme_corner_radius_rounds_body_border_title_and_shadow`,
  `oversized_corner_radius_is_clamped_to_half_title_height`, `body_frame_corner_radius_stays_independent`.
  E-NxT: убрать копию `WINDOW_CORNER_RADIUS = 6` и брать `egui_window::CORNER_RADIUS` (или
  `theme.window.corner_radius`, если зададите своё значение в `WindowTheme`) — тогда углы внутренних
  полос не разойдутся с рамкой.

## Модалки: заголовок, прокрутка, колесо (заявка 2026-10-12, вечер)

Контекст: в E-NxT формы (мастер профиля, «Добавить аккаунт», VPN) переехали с `egui-window` на
`egui_modal::Modal::decision` ради backdrop / focus trap / `is_blocking`. Пользователь сравнил их с окном
«Настройки» (`egui-window`) и просит тот же аккуратный вид. Сцены: `ui_shot_modals`,
`ui_shot_vpn_dialog` → `target/ui-shots/{wizard_*,account_modal,dialog_*}.png`.

- ☑ 6. **egui-modal: компактный заголовок «как у окна».** *(закрыт 2026-10-12)* Сейчас заголовок модалки — поля 16/14/10 px,
  `title_font` 15 pt, без подложки, около 56 px высотой; у `egui-window` — полоса ~24–28 px с заливкой
  `title_bg`, иконкой-глифом слева, шрифтом 13.5 и ✕ справа. Рядом с окнами модалка выглядит тяжелее.
  Просьба: стиль заголовка, совпадающий с chrome `egui-window` — например
  `ModalTheme::header: ModalHeader { Card (как сейчас), Window }` или билдер `.window_header(true)`:
  высота и поля как у `WindowPanel`, заливка `title_bg`, линия `title_separator`, шрифт 13.5,
  **иконка-глиф** (`.title_icon(glyph: &str, font: FontId)` — у нас Material Icons, `ModalIcon` не
  подходит), ✕ того же вида, что у окна. В мосте kit — из тех же токенов, что `window_theme`, чтобы окно
  и модалка одной темы совпадали пиксель в пиксель.

  **Сделано (2026-10-12, ce8651f):** оконный заголовок включается `Modal::….window_header(true)` либо
  `ModalTheme::header = ModalHeader::Window` (умолчание `Card` — вид прежний). Полоса 26 pt с заливкой
  `ModalTheme::title_bg`, линией `separator`, шрифтом 13.5, ✕ того же вида, что у окна: метрики и рисование
  общие с `egui-window` (`egui_mods_core::chrome`). Иконка-глиф — `.title_icon("{e8b8}", FontId::new(14.0,
  family_material))` (работает в обоих видах). Радиус карточки в этом режиме — `ModalTheme::window_corner_radius`
  (6, как `WindowTheme`). Мост kit `modal_theme` берёт `title_bg` из `well` — те же токены, что `window_theme`.
  Тесты: `window_header_matches_egui_window_title_bar` (сверка с настоящим `WindowPanel`),
  `window_header_is_26_high_flush_with_card_inner_edge`, `card_header_default_is_unchanged`,
  `t05_modal_window_header_uses_window_theme_tokens`. Что менять E-NxT: в формах `.window_header(true)
  .title_icon(..)` вместо `.icon(ModalIcon::…)`. Фон тела модалки — `card_fill` (`ground`), у окна —
  `surface`; чтобы совпасть с окном и по телу, задайте `card_fill = surface`. Заодно фокус кнопок и ✕
  модалки — 1 px `Inside` ровно по форме (было `expand(2)` + `Outside` 1.5 px, выпирало на 3.5 px).
- ☑ 7. **egui-vtable / egui-vtree: колесо не «съедается» таблицей.** *(закрыт 2026-10-12)* `widget.rs` (vtable ~235,
  vtree ~439) читает `i.smooth_scroll_delta.y`, но не вычитает использованное. Внутри прокручиваемого
  родителя (тело `egui-modal`, `ScrollArea` формы «Настройки → Сеть») колесо над таблицей сначала крутит
  **родителя**, и только когда тот упёрся — саму таблицу. Ожидаемо (как вложенные `ScrollArea` egui):
  таблица под курсором забирает столько дельты, сколько смогла прокрутить
  (`input_mut(|i| i.smooth_scroll_delta.y -= used)`), а остаток у края списка отдаёт родителю.
  Тест: дерево стран в `ScrollArea` выше экрана — колесо над деревом двигает дерево, родитель стоит.

  **Сделано (2026-10-12, b6d7fad):** таблица и дерево под курсором вычитают из `smooth_scroll_delta`
  ровно то, что прокрутили сами; остаток у края списка уходит родителю — как вложенные `ScrollArea` egui.
  Тесты: `wheel_over_table_scrolls_the_table_and_leftover_at_the_edge_goes_to_the_parent` и парный для
  дерева (оба внутри `ScrollArea` выше экрана). API не менялся, у E-NxT ничего делать не нужно. Заодно
  (аудит 2026-10-12): кнопки и бейджи в ячейках — шрифт на шаг меньше, hover/нажатие без заливки акцентом,
  фокус 1 px внутри пилюли; `TableTheme::check_fill`/`check_mark` (мост kit — белая галочка).
- ☑ 8. **egui-modal: скроллбар тела ложится на контент.** *(закрыт 2026-10-12)* Поля тела (`BODY_PAD_X`) стоят *снаружи*
  `ScrollArea`, поэтому контент доходит до правого края области прокрутки, и плавающий скроллбар рисуется
  поверх правой границы групп/рамок (`dialog_full.png`, режим «Свои страны»). В окне «Настройки» E-NxT
  отступ стоит *внутри* `ScrollArea`, и полоса ложится в него. Просьба: учитывать полосу в теле модалки —
  правый отступ внутри `ScrollArea` (`content_margin`) не меньше ширины полосы
  (`spacing.scroll.bar_width + bar_inner_margin + bar_outer_margin`), либо резерв только когда тело
  действительно прокручивается. Обходить у себя не будем: тело модалки — ваше.

  **Сделано (2026-10-12, ce8651f):** правое поле тела перенесено внутрь `ScrollArea` (`content_margin`).
  Когда тело прокручивается, оно не меньше площади полосы (`bar_width + bar_inner_margin + bar_outer_margin`);
  когда нет — прежние 16 pt. Сплошная полоса место берёт сама, без удвоения. Тесты:
  `scrollbar_never_overlaps_content_when_body_scrolls`, `no_extra_margin_when_body_does_not_scroll`,
  `default_style_bar_fits_in_body_padding`, `solid_bar_gets_no_double_reserve`. От E-NxT ничего не требуется.

## ⚠ egui-custom-mods перешли на egui 0.37 (2026-10-17, master `c772228`)

- ☐ **Нужно действие на стороне E-NxT.** Крейты подключены path-dep'ами из рабочего дерева
  `../egui-custom-mods`, а master теперь на `egui`/`epaint`/`egui-winit`/`egui-wgpu` **0.37.0**. С `egui = "0.36"`
  в `E-NxT/Cargo.toml` граф получает две версии egui, и типы (`Ui`, `Context`, …) между вашими крейтами и
  нашими не совпадут: `cargo check --locked` уже отказывает, следующая сборка упадёт. Переход:
  1. `egui = "0.37"` в workspace (`winit 0.30`, `wgpu 30`, `accesskit_winit 0.34` — без изменений).
  2. Ломающие правки egui 0.37 — список в `egui-host/MIGRATION.md`, раздел «egui 0.37»: `Id::new` →
     `Id::unique`, `Ui::id`/`UiBuilder::id` → `scope_id`, `WidgetType` → `egui::Role`, поле
     `MouseWheel::source`, `ScrollArea` `state.offset` → `clamped_offset()`, `request_screenshot(callback)`
     вместо `ViewportCommand::Screenshot` + `Event::Screenshot`, `TextEdit::align`, `ClippedShape::new`.
  3. Шрифты: `fonts.rs` начинает с `FontDefinitions::default()`. В egui 0.37 он пуст без фичи
     `default_fonts` (её больше нет в умолчаниях egui). egui-host у вас с фичами по умолчанию — его новая фича
     `default_fonts` (в `default`) включает её; отдельно ничего не нужно.
  4. `request_repaint_after` больше не будит на кадр раньше: свои троттлинги с допуском «predicted_dt»
     (если есть) замените допуском на дрожание таймера (~2 мс).
  5. Стиль egui просторнее (`button_padding` 8×2, `interact_size.y` 20) — темы `egui-theme` перекрывают
     цвета и скругления, но не `interact_size`.
  Новое, чем можно пользоваться: `ctx.request_screenshot` работает под egui-host (`ui_shot.rs`);
  `egui_host::fonts::install(ctx)` (фича `system-fonts`) — шрифты ОС для любого письма по требованию;
  `Frame::detached(focused, maximized)` + `Frame::commands()` — рисовать `chrome::title_bar` в тестах.
