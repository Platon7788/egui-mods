# Changelog

## Не выпущено

- Рамка попапов самого egui под темой пака равна `overlay_skin(p).frame()` (заливка, обводка, тень, радиус; отступ — у каждого свой): см. `egui-theme`. Тест `popup_frame_matches_the_overlay_skin` — все паки. Карточки `modal_theme` и `toast_theme` берут заливку из палитры сами и цвет не сменили.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах).
- **Изменено (визуально):** мост `code-editor`: `code_editor_theme(p)` заполняет `overlay = overlay_skin(p)` (подсказки символов/маркеров, контекстное меню), `occurrence` (акцент, альфа 48/40), `current_line`, `search_match`, `symbol_link` (`link` ≥ 4.5:1 на фоне и подложке вхождений), `inline_text` (`ink_dim` ≥ 4.5:1), `gutter_label` (`ink_dim` с примесью акцента ≥ 4.5:1 на `well`) и `syntax.dim` (`muted` ≥ 3:1). Цвета классов токенов — оттенки пресета, подтянутые `readable_on` до 4.5:1 на фоне и подложках вхождений и строки каретки (на светлых и серых фонах паков часть классов пресета не читалась) — это касается и прежних классов (`keyword`, `type_name`, `string`, `number`, `comment`, `attribute`, `operator`, `punctuation`), а `current_line`/`search_match` теперь из палитры, а не из пресета: у прежних потребителей моста цвета сдвинулись; `plain` ≥ 4.5:1 и на подложке найденного. Фича `code-editor` включает `overlay`. Тест `editor_bridge_colors_are_readable_and_distinct_in_every_pack` — все паки: контраст и попарная различимость классов `function/import/global/local/param/preprocessor/label/plain/dim`. Светлый пресет `code-editor`: `global` отличен от `function` (в светлом листинге они равны).

- Мост `graph`: `GraphTheme::overlay = overlay_skin(p)` (подсказка узла на `egui-hint`), `tooltip_warning` удалено вместе с полем графа; фича `graph` включает `overlay`. Тест `graph_bridge_sets_chrome` проверяет скин.

- Мост `dock`: `DockTheme::overlay = overlay_skin(p)` (скин контекстного меню вкладок); фича `dock` включает `overlay`. Тест `dock_bridge_maps_chrome_and_nested_themes` проверяет поле.
- Мост `listing`: `ListingTheme::overlay = overlay_skin(p)`, поля `close`/`error` удалены вместе с полями листинга; фича `listing` включает `overlay`. Из теста `t03_palette_close` убран ряд `listing` (у листинга нет собственной роли Close, есть `overlay.close`).

### Мост `overlay` (скин оверлеев, 2026-11-10)

- Фича `overlay` (входит в `widgets`, тянет `egui-mods-core`): `widgets::overlay_skin(p)` → `egui_mods_core::overlay::OverlaySkin`. Фон — `surface`, поля — `well`, рамка — `hair`, наведение — `widget_hover_fill` (нейтральный непрозрачный сдвиг), `accent` — `link`, выделение — `selection_fill`/`selection_ink`, скругление — `corner`. `fg`/`fg_dim`/`warn`/`danger` доведены `readable_on` ≥ 4.5:1 на `surface`, `well` и заливке наведения, `close` (от `danger`) ≥ 3:1. Тест `overlay_skin_reads_on_every_pack`.

### Мост `radial` (egui-radial, 2026-11-01)

- Фича `radial` (входит в `widgets`, от `egui-nav` не зависит): `widgets::radial_theme(p)` → `egui_radial::RadialStyle` и поле `WidgetThemes::radial`. База — `RadialStyle::from_visuals` (метрики и время не меняются); фон площади — `ground`, узел и хаб — `surface`, под курсором — `widget_hover_fill` (нейтральный сдвиг, не акцент), контуры — `outline` (3:1), `warn`/`critical` — `warn`/`danger`. Цвета доведены `readable_on` на `ground`, узле и узле под курсором: `fg` ≥ 4.5:1, `fg_hover` и контур фокуса (= `ink`) ≥ 4.5:1, `fg_dim` (`muted`) ≥ 4.5:1, `accent` — `link` ≥ 4.5:1 (им подписан выбранный чип; сам `accent` паков на узле давал 3,0–4,2:1). Тест `radial_theme_matches_from_visuals_shape`; контраст по всем пакам — `egui-radial/tests/contrast.rs`; `scripts/check.sh` проверяет фичу отдельно.
- `radial_theme`: внешний трек `track_color` — `outline`, сдвинутый к `ground` и к холодному оттенку (`egui_radial::style::track_tone`), `track_opacity` — умолчание стиля.

### Мост `nav` (egui-nav, 2026-11-01)

- Фича `nav` (входит в `widgets`): `widgets::nav_theme(p)` → `egui_nav::NavStyle` и поле `WidgetThemes::nav`. Фон — `surface`, выбранный пункт — нейтральный сдвиг `surface` к `ink` на 6 % (не акцент), разделители — `hair`, `accent`/`warn`/`critical` — `accent`/`warn`/`danger`; размеры не меняются. Тексты доведены `readable_on` на фоне панели и выбранной строки: `fg` ≥ 4.5:1, `fg_hover` (= `ink`) ≥ 4.5:1, `fg_dim` ≥ 3:1. Тест `nav_theme_has_readable_text_on_all_packs`; `scripts/check.sh` проверяет фичу отдельно.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Фича `icons` — мост `widgets::icon_theme` к `egui-icons` (создание — `ok`, правка — `accent`, откат — `warn`, удаление — `danger`); `WidgetThemes::icons`; `ActiveTheme` кладёт тему значков в контекст при создании, смене пака и после правок `with_overrides`. Входит в `widgets`. Демо показывает значки в панели.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.

### Удаление устаревшего (2026-10-13)

- **Ломающее:** фича и модуль `chrome` удалены (вместе с зависимостью
  `egui-mods-core`) -> `egui_host::chrome`.
- **Ломающее:** `widgets::tab_theme` стал приватным -> `widgets::tab_theme_for(p,
  &cfg)`. `WidgetThemes.tabs` теперь строится как `tab_theme_for(p,
  &TabControlConfig::default())` (для `Surface` результат тот же, точка
  «не сохранено» при необходимости сдвигается до 3:1).
- Контракты `egui-theme` (`on_status`, `derived_semantic`, `Canvas::uv`) заменены
  на `on_accent`, `SemanticTokens::derive`, `uv_at_scale`; тесты и документация
  обновлены.
- **Ломающее:** `prof` больше не включает `tabs`; `prof_theme` не задаёт
  `tabs` / `splitter` (полей нет в `egui_prof::ProfTheme`: классическая
  раскладка панели удалена). Удалите `w.prof.tabs = ..` из переопределений
  `ActiveTheme`; вложенная тема таблицы (`table`) строится как прежде.

### Мост `modal` (заявки E-NxT №6, №8, 2026-10-12)

- `widgets::modal_theme`: `title_bg` из `well` — оконный заголовок модалки
  (`Modal::window_header(true)`) совпадает с `window_theme` по токенам
  (`well`/`hair`/`ink`/`danger`); умолчание `header` остаётся `Card`.
  `focus_ring` — `Stroke::new(1.0, accent)`. Тест
  `t05_modal_window_header_uses_window_theme_tokens`.

### Фокус и цвета на акценте (2026-10-12)

- `table_theme`: отмеченный чекбокс — `check_fill = accent_fill`, `check_mark = on_accent`
  (раньше чёрная галочка на светлом акценте SlateRider). Тест
  `table_check_mark_reads_on_check_fill` (все паки, ≥ 4.5:1).

Корень «чёрного текста» SlateRider: яркий `accent` (`#5B9BD5`) даёт 2.96:1 с белым
и 2.32:1 с `ink`, поэтому автоподбор чернил брал почти чёрный. Мосты теперь красят
заливки `accent_fill()` / `status_fill()` и берут `on_accent()` / `on_status()`.

- `table_theme`: `meter_fill = accent_fill`, `meter_filled_text = on_accent`.
- `tab_theme`: `min_text_contrast = 4.5`, `focus_ring = accent` (был `selection_ink`),
  `tab_bg_hover` — `widget_hover_fill` (светлота, не акцент). `tab_theme_for` для
  цветных заливок (`compact`/`classic`): база `accent` — `accent_fill`, затемнённая до
  4.5:1 с `on_accent` на активной вкладке под курсором; `text_on_dark = on_accent`.
- `modal_theme`: только заливки — `primary`/`info = accent_fill`, `danger/warn/success =
  status_fill`, `question = solid_fill(muted)`; чернила модалки теперь светлые.
- `hex_theme`: `cursor = accent_fill α150`, новый `cursor_text`.
- `window_theme`: `focus = accent` (был `selection_ink`).
- `chrome`: кнопки заголовка рисуют фокус — рамка акцента 1 px `Inside` по кнопке.
- `prof_theme`: не менялась — чернила полос зон выбираются по контрасту к
  хэш-цвету зоны (не акценту), тёмные чернила на светлых зонах верны.
- Тесты `tests/t05_contrast.rs` (4 пака): `on_accent`/`accent_fill`, `on_status`/
  статусы, метр, модалка по видам и иконкам, чернила цветных вкладок на каждой
  заливке, цифры под курсором hex; регресс — ни один текст в тёмном паке не темнее
  `ground`.

### Радиус окна (`egui-window`, 2026-10-12)

- `widgets::window_theme` радиус окна не задаёт: `WindowTheme::corner_radius`
  остаётся `egui_window::CORNER_RADIUS` (6). `ThemePalette::corner` — радиус
  виджетов (2.0 у DarkOutlet / DayRider / NightRider), привязка сузила бы окна
  этих паков. Тест `window_bridge_keeps_default_corner_radius`.

### Мост `toast` (egui-toast, 2026-10-12)

- Фича `toast` (входит в `widgets`): `widgets::toast_theme(p)` →
  `egui_toast::ToastTheme` (карточка `ground`, обводка `hair`, текст
  `ink`/`ink_dim`, полосы `accent`/`ok`/`warn`/`danger`, кнопка действия
  `cta`/`cta_ink`) и поле `WidgetThemes::toast` (структура
  `#[non_exhaustive]`, поле добавлено под фичей). Тест
  `toast_bridge_uses_palette_and_is_readable` (во всех паках: `ink_dim` на
  `ground` ≥ 4.5:1, красный крестик на `ground` ≥ 3:1).

### Пара темы вкладок к пресету, правки потребителя (VectRE UI-1 №1, UI-6 №2/№3, 2026-10-12)

- `widgets::tab_theme_for(p, &TabControlConfig)`: под цветную заливку
  (`compact()`, `classic()`) шов прозрачный, а `dot_dirty` — `cta_ink`,
  сдвинутый до 3:1 на заливках активной и неактивной вкладки (раньше акцент:
  1,0:1 и 1,9:1); под `Surface` — как `tab_theme`, `dot_dirty` читается на
  поверхностях. `tab_theme(p)` не менялся (пара «IDE»); тест на всех паках и
  пресетах.
- `ActiveTheme::with_overrides(impl Fn(&ThemePalette, &mut WidgetThemes) +
  Send + Sync + 'static)` — правки потребителя (замыкание, хранится в `Arc`)
  накладываются сразу и после каждой пересборки `WidgetThemes` (`switch*`,
  `toggle_dark_light`, `picker`); `set_overrides` заменяет их на месте,
  `refresh_widgets()` пересобирает темы и накладывает правки заново (сменилась
  настройка хоста). `w.dock.tabs` / `w.prof.tabs` — собственные копии темы
  вкладок: compact-хосту переопределять и их (пример в README и в доках).
  Тесты `overrides_survive_pack_switch`, `closure_overrides_refresh_and_set`.
- Заливки для расчёта контраста `tab_theme_for` берутся из
  `egui_tabs::TabTheme::colored_fill` (копии формул в мосте удалены); тест
  проверяет активную/неактивную вкладку при наведении 0, 0.5, 1.
- `semantic_of` сравнивает пак целиком (`*pack == PACK`), канонический
  источник токенов; тест сверяет константы паков с `derived_semantic()`.
- `semantic_of(&pack) -> SemanticTokens` (явные токены пака или вывод из
  палитры), `ActiveTheme::semantic()`; реэкспорт `SemanticTokens`, `LogLevel`.
- Покой splitter поднят через `readable_on` до 3:1 на ground/surface/well; один источник для standalone и dock, регрессия всех поставляемых паков.
- `widgets::splitter_colors` доступен без `dock`; `dock_theme` использует ту же функцию для трёх состояний разделителя.

### Мост вкладок под новый вид по умолчанию (2026-10-10)

- `tab_theme`: лента (`strip_bg`) темнее фона контента — тёмные паки
  `ground` → чёрный на 28 %, светлые `ground` → `hair` на 38 %; активная
  вкладка (`active_bg`) = `ground` = `dock_theme().content_bg`;
  `inactive_bg` — между лентой и активной; `separator` — смесь ленты и
  `hair` (60 %); шов — `hair` с малой альфой (включён). Старый вид
  вкладок: `TabControlConfig::classic()` и `theme.seam = TRANSPARENT`.
- `dock_theme`: полоса фокуса группы выключена (`focus` прозрачный), фокус
  читается по линии-акценту активной вкладки (`unfocused_accent_alpha`).

- Добавлен opt-in мост `code-editor`: `widgets::code_editor_theme` и
  `WidgetThemes::code_editor`; включён в агрегат `widgets` и матрицу проверок.

### Canvas и единый Close mapping (2026-10-08)

- Canvas paint использует физический PPP, не публикует nonfinite geometry;
  oversized PNG отказывает до pixel decoding/upload. `uv` остаётся PPP=1,
  новый `uv_at_scale` задаёт масштаб явно.
- Tabs/Window/Modal Close теперь следует `ThemePalette::danger`, как Listing
  и TitleBar; вложенные Dock/Prof получают тот же mapping. Это намеренное
  изменение цвета крестиков прежних пресетов, API theme overrides сохраняется.

### Chrome: геометрия и accessibility (T01, 2026-10-08)

- Публичная высота `TitleBar` нормализуется при построении и отрисовке:
  диапазон 16..=4096 точек, NaN/±∞ заменяются стандартными 32.
- Цвет Close и его hover-фона берётся из `ThemePalette::danger`.
  Потеря native focus не активирует сфокусированную кнопку через Enter/Space;
  pointer click и независимый AccessKit Click сохраняются.
- Общий фильтр core не подтверждает modified/repeat Enter/Space и не
  потребляет эти события у других обработчиков.
- Кнопки окна имеют роль Button, доступные имена и hover-подсказки.
  Новое поле `TitleBar::labels` позволяет локализовать действия; стандартные
  `Cow`-строки статические и не добавляют аллокаций.
- Shared sanitize подключён обычной зависимостью только для фичи `chrome`;
  headless проверки используют dev-only `egui-test-rig`.

### Палитра шкал таблицы и дерева (2026-10-07)

- `table_theme`: fill из accent, track из well, filled text через contrast_ink,
  unfilled text из ink, unknown из muted, invalid из danger. Дерево использует
  тот же TableTheme. Роли остаются настраиваемыми; MeterColors задаёт override.

### Рамка рабочей области окна (2026-10-07)

- `widgets::window_theme` задаёт цвет внутренней рабочей области из `well`,
  её stroke — из `hair`; отображение включается явно в `WindowPanel`.

- Мост `listing_theme` настраивает новые роли закрытия и ошибок из
  `ThemePalette::danger`; категориальная палитра маркеров сохраняет пресет.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

- Аудит удобства применения и переключения тем:
  - `ActiveTheme` — единый путь «восстановить из настроек → применить →
    переключить»: `restore(ctx, saved_id)`, `switch`/`switch_to_id`,
    `toggle_dark_light`, `picker(ui)` (переключатель в меню), `id()` для
    сохранения, `canvas()`/`paint_backdrop`, `widgets()`. Тот же пак — без
    действий и перерисовки; смена пака освобождает прежнюю текстуру холста
    и запрашивает одну перерисовку (тесты утечки текстур и перерисовок).
  - `widgets::WidgetThemes::from_palette` — все включённые мосты одним
    вызовом из одной палитры (тест совпадения с отдельными мостами).
  - `by_id_or_default(Option<&str>)`, `opposite(pack)`; тест стабильного
    порядка `packs()` (тёмные, затем светлые).
  - Реэкспорт `style`, `style_onto`, `preference` из `egui-theme`.
  - Демо на `ActiveTheme`, событийное: непрерывная перерисовка — только в
    режиме снимка (раньше `request_repaint` каждый кадр); кнопка
    «тёмная ↔ светлая».
  - README: сценарий «переключатель тем в меню».
  Изменения только добавляют API, существующие вызовы не ломаются.

- Пак Slate Rider (родная палитра NxT, заявка E-NxT): фича `slate-rider`
  (входит в `packs`), в `packs()` — после Dark Outlet (тёмные, затем
  светлые); `canvas` прокидывает `egui-theme-slate-rider?/canvas`. Все
  мосты и тесты контраста проходят и на нём; демо kit подхватывает пак
  из реестра.

- `widgets::prof_theme`: полировка `egui-prof` (этап 4 аудита UI) —
  новые применения цветов проверены во всех паках: `minimap_handle` —
  ушки ручек окна на полосе кадров (≥ 3:1 на `frame_bar_bg`),
  `plot_line` / `counter_line` — линия графика и точка значения под
  курсором (≥ 3:1 на фонах дорожек); линия места переноса дорожки — цвет
  `selection_edge` (уже ≥ 3:1). Контраст — в
  `prof_bridge_maps_chrome_and_nested_themes`.

- `widgets::prof_theme`: выделение и навигация `egui-prof` (этап 3 аудита
  UI) — `selection_fill` (выделение палитры), `selection_edge` (акцент) и
  `cursor_line` (`ink_dim`) доведены до ≥ 3:1 на `ground` / `surface` /
  `well` (дорожки, полоса кадров, миникарта), `flag` (`ok`, текст AA на
  фонах панели); контраст — в `prof_bridge_maps_chrome_and_nested_themes`.

- `widgets::prof_theme`: `minimap_handle` (ручки рамки окна миникарты
  `egui-prof`, этап 2 аудита UI) — акцент, сдвинутый к чернилам и
  доведённый до ≥ 3:1 на фоне миникарты; тест контраста во всех паках.

- `prof_theme`: живой вид и оси панели — `live_badge` (`danger`,
  доведённый до AA с чернилами `live_badge_ink` = `ink` или `ground`),
  `axis_text` (`ink_dim`, AA на фонах), `axis_grid` (`hair`),
  `frame_clipped` (`ink`); контраст — в `prof_bridge_maps_chrome_and_nested_themes`.

- `table_theme`: подпись у указателя при перетаскивании строк/узлов
  (`drag_label` в `egui-vtable`/`egui-vtree`) рисуется существующими
  цветами (`fg` на `bg`, рамка `drop_target`/`drop_denied`) — новых полей
  нет; контраст проверяет `table_bridge_drag_label_is_readable` (текст
  ≥ 4.5:1, рамка ≥ 3:1 во всех паках).

- `prof_theme`: строки панели вынесены из цветов темы в
  `egui_prof::ProfStrings` (`ProfTheme::strings`); мост их не трогает —
  язык выбирает приложение (`prof_theme(p).with_strings(ProfStrings::en())`
  или `.english()`). Проверка в `prof_bridge_maps_chrome_and_nested_themes`.

- `prof_theme`: цвета стеков и исходника — `stack_inline`
  (`accent`↔`ok`), `stack_unresolved` (`ink_dim`), `source_count`
  (`warn`) — текст AA на `ground`/`surface`/фоне таблицы;
  `source_line_bg` — `ground`↔`warn` 22 % (текст таблицы на нём — AA).
  Тест контраста в `prof_bridge_maps_chrome_and_nested_themes`.

### Добавлено (мост профайлера: стеки и выделения)

- `prof_theme`: `mem_live` («живо» в списке выделений, живые байты в
  дереве стеков) — `accent`, `mem_unknown` («судьба неизвестна»,
  «неизвестно из-за потерь») — `warn`↔`ink_dim`; оба доведены
  `readable_on` до AA на `ground` и `surface` (таблица — на `ground`),
  проверка во всех паках.

### Добавлено (мост профайлера: память)

- `prof_theme` заполняет цвета вида «Память» и дорожек памяти
  `egui-prof`: `mem_leak` / `mem_peak` / `mem_free` — `danger` /
  `warn` / `ok`, доведённые `readable_on` до AA (4.5:1) на `ground` и
  `surface` (это текст сводки и таблиц); `mem_line` и шесть
  `mem_pools` (`accent`, `ok`, `warn`, `danger`, смеси
  `accent`↔`danger` и `accent`↔`ok`) — не ниже 3:1 (графика);
  `mem_alloc` — `accent`, `mem_fill` — `accent` с альфой 36.
- `prof_bridge_maps_chrome_and_nested_themes` проверяет контраст этих
  цветов во всех паках и что цвета пулов различимы.

### Проверено (мост профайлера)

- `prof_bridge_maps_chrome_and_nested_themes`: новый семантический цвет
  `ProfTheme::restricted` (пометки ограничений записи, из пресета)
  читается на `ground` и `surface` всех паков (WCAG AA ≥ 4.5:1).
- Мост `prof_theme`: `lock_wait` (полоса ожиданий блокировок и ссылка в
  виде «Блокировки») — `danger` палитры, доведённый `readable_on` до AA
  на `ground` / `surface`; проверяется тем же тестом.

### Добавлено (перетаскивание строк таблицы/дерева)

- Мост `table_theme` заполняет новые поля `egui_vtable::TableTheme`:
  `drop_target` — `accent` (рамка/линия цели сброса), `drop_denied` —
  `danger` (строка, куда нельзя). Тест
  `table_bridge_drop_colors_are_visible`: оба ≥ 3:1 к фону таблицы
  (WCAG 1.4.11, графика) во всех паках и различимы.

### Добавлено (мост дока)

- Фича `dock` (входит в `widgets`, включает `tabs` и `window`) и
  `widgets::dock_theme(&palette) -> egui_docking::DockTheme`: база —
  `DockTheme::dark()/light()`, фон и тело панелей — `ground`, разделитель —
  `hair` (hover — `hair`↔`accent`, drag — `accent`), фокус — `accent`,
  превью сброса — `selection_fill` + `accent`, кнопки целей — `surface`
  (hover — `surface`↔`accent` 35 %) / `hair` / `ink_dim`, текст пустого
  дока — `ink_dim`; вложенные `tabs` / `window` — мостами `tab_theme` /
  `window_theme`. Тест `dock_bridge_maps_chrome_and_nested_themes`;
  `scripts/check.sh` проверяет фичу отдельно.

### Добавлено (сегменты вкладок)

- Мост `tab_theme` заполняет новые поля `egui_tabs::TabTheme` для
  `TabStyle::Segmented`: `segment_bg` — `surface`, `segment_bg_hover` — как
  `tab_bg_hover`, `segment_border` — `hair`, `focus_ring` — `selection_ink`.
  Проверка — в тесте `tab_bridge_distinguishes_states`.

### Добавлено (мост профайлера)

- Фича `prof` (входит в `widgets`, включает `vtable` и `tabs`) и
  `widgets::prof_theme(&palette) -> egui_prof::ProfTheme`: база —
  `ProfTheme::dark()/light()`, хром из палитры (фоны `ground`/`surface`/
  `well`, текст `ink`/`ink_dim`/`muted`, линии `hair`, выделение
  `selection_fill`, акцент `accent`), бюджет кадра — `warn`, превышение —
  `danger`; вложенные `table`/`tabs` — мостами `table_theme`/`tab_theme`.
  Тест `prof_bridge_maps_chrome_and_nested_themes`.

### Добавлено

- Фича `modal` (входит в `widgets`) и `widgets::modal_theme(&palette)` —
  `egui_modal::ModalTheme` из палитры: карточка `ground`, линии `hair`,
  primary — `cta`, опасное — `danger`, иконки — `warn`/`ok`/`accent`/`muted`,
  кольцо фокуса — `selection_ink`.
- Тест `modal_buttons_meet_wcag`: кнопки модалки (обычная, основная,
  опасная; покой и hover) ≥ 4.5:1 во всех паках и в `Visuals::dark/light`.
- `scripts/check.sh` проверяет фичу `modal` отдельно.
- Мост `widgets::window_theme(p) -> egui_window::WindowTheme` (фича
  `window`, входит в `widgets`): тело — `surface`, заголовок — `well`,
  рамка/разделитель — `hair`, текст — `ink`, стрелка — `ink_dim`/`ok`,
  «во весь экран» — `ink_dim`/`accent`, фокус — `selection_ink`, штриховка
  ресайза — `muted`/`accent`, тень — одна размытая (`black α96/48`); крестик —
  общий `rgb(220, 90, 90)`.
- Мост `tab_theme`: пресет мягкого тега `tag_fill`/`tag_text` из палитры.
- Тест `packs_meet_wcag_text_contrast`: пороги WCAG для всех собранных паков.
- Этот журнал.

### Исправлено

- Мост `table_theme`: `fg_dim` (текст заголовков колонок) — `ink_dim`, как у
  hex/listing, а не `muted` (~3:1).
- Выделение и hover в мостах hex/listing/vtable берутся из ядра
  (`ThemePalette::selection_fill`, `hover_overlay`) — те же, что в
  `egui::Visuals`. Раньше: альфа выделения светлой темы 60 против 48 в
  `Visuals`, hover — белая/чёрная дымка против подмеса акцента.
- Локальный `mix` удалён — используется `egui_theme::mix` (вывод
  `tab_theme` не изменился).
- `cargo test --no-default-features` падал в
  `registry_is_addressable_by_id` (реестр без паков пуст по контракту) —
  тест включается только с паками; без паков проверяется пустой реестр.
- Модульный `#![allow(dead_code)]` в `widgets` заменён точечными `cfg`.
- Битая intra-doc-ссылка на `chrome` без фичи `chrome`.
- Документация: README переведён на английский и сверен с кодом — в списке
  виджетных крейтов не хватало `egui-window` и `egui-modal`; утверждение
  «каждый мост берёт `*Theme::dark()`/`light()`» верно только для
  hex/listing/graph (vtable/tabs — от `default()`, window — от
  `WindowTheme::DEFAULT`, modal — от `ModalTheme::from_visuals`); пример
  реестра переприсваивал неизменяемую `pack`; описаны `first_dark`/
  `first_light`, реэкспорты ядра, поведение кнопок chrome (закрытие только
  сообщается, свернуть/развернуть — сразу) и тест модалки. Дублирующиеся
  разделы «Добавлено» в «Не выпущено» слиты в один.

### Изменено

- Фича `canvas` теперь включает и байты PNG паков (`<пак>?/canvas`); паки
  подключаются с `default-features = false`. Без `canvas` картинки паков
  (Day Rider — ~2.3 МБ) не попадают в бинарь, `canvas_png == None`.
  Поведение по умолчанию прежнее.

## 0.1.0

Первая версия: реестр паков, мосты hex/listing/graph/vtable/tabs, chrome.
