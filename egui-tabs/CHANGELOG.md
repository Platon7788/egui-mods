# Changelog

## Не выпущено

- Экранный диктор может нажать вкладку и её крестик: у узлов есть действие `Click` (прежде вкладки были только видны).
- Shift+F10 и клавиша меню на ленте в фокусе открывают контекстное меню активной вкладки под ней; место для своего меню — `TabResponse::context_menu_anchor()`. Фокус переходит на первый включённый пункт, Esc возвращает его ленте; для своих меню то же дают `menu_focus::enter` / `leave`. Меню от мыши — как раньше.
- **Ломающее для литералов без `..TabControlConfig::default()`:** поля `TabControlConfig::scroll_left_label` / `scroll_right_label` — имена кнопок `‹` `›` для экранного диктора.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); кэш превью — `font_image_resolution()` вместо удалённого `font_image_size()`.
- Выпадающий список вкладок (▾) при множестве вкладок: высота ограничена 60 % окна, вертикальная прокрутка (колесо и видимая полоса), при открытии список прокручен к активной вкладке; прежде длинный список выходил за экран и дальние вкладки были недоступны.
- `TabTheme::strip_opacity` (`0..=1`, по умолчанию `1` — как раньше) и `TabTheme::strip_fill()`: прозрачность полосы вкладок (фон под вкладками); вкладки, подписи и крестики остаются непрозрачными. Нечисло трактуется как `1`.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- AccessKit: вкладка — `Role::Tab` (было `SelectableLabel`).
- Во встроенных шрифтах egui 0.37 нет «▾» — кнопка выпадашки переполнения рисует значок `ICON_ARROW_DROP_DOWN` из `egui-icons` (`egui_icons::install` в `show`); имя AccessKit прежнее.

### Независимый цвет иконки (2026-10-16)

- `TabItem::icon_color()` задаёт цвет иконки отдельно от подписи. `None`
  сохраняет наследование текста. Работает для обычных и pinned-вкладок,
  изменение цвета подхватывается без сброса состояния вкладки.

### Подписи вкладок по центру на любом масштабе (2026-10-14)

- Подпись и значки вкладок рисуются от угла, привязанного к физическому пикселю
  (`text::ink_centered` с `pixels_per_point`).

### Удаление устаревшего (2026-10-13)

- **Поведение:** `TabControlConfig::drag_reorder` по умолчанию `false`
  (перетаскивание вкладок — opt-in). Миграция: `drag_reorder: true` там, где
  нужен drag-reorder. Пресет `segmented()` выглядит и ведёт себя как раньше.
- **Ломающее:** `TabControl::render` и `TabResponse::primary_action` удалены
  -> `tabs.show(ui)` и `resp.actions()` / `resp.closed()` / `resp.activated()`.
- **Ломающее:** `TabControlConfig::classic()` и `TabTheme::classic()` удалены;
  `TabControlConfig::ide()` -> `TabControlConfig::default()`. Прежний вид
  собирается полями (см. `tests/common/mod.rs`).
- **Ломающее:** поле `show_active_underline` удалено -> `accent_line:
  AccentLine::Underline` (бывшее `false` = `AccentLine::None`).
- **Ломающее:** `TabFill` и `AccentLine` больше не `Default`.
- **Ломающее:** встроенная модалка подтверждения закрытия удалена вместе с
  полями `confirm_close`, `confirm_title`, `confirm_text`, `confirm_text_dirty`,
  `confirm_ok`, `confirm_cancel` и зависимостью от `egui-modal` ->
  `defer_close: true` и собственный диалог по `TabAction::CloseRequested`.
- **Ломающее:** цвета `[u8; 3]` -> `egui::Color32`: `Badge::count` /
  `Badge::label`, `TabItem::tab_color` / `dot_color` / `text_color`
  (`Option<Color32>`). Миграция: `[r, g, b]` -> `Color32::from_rgb(r, g, b)`.
- **Ломающее:** `trapezoid_perimeter` (с аллокацией) удалён ->
  `trapezoid_perimeter_into(&mut buf, ..)`.

### Заявка VectRE ADOPT-1 №5: счётчики в контекстном меню (2026-10-13)

- `TabMenuInfo` (`#[non_exhaustive]`, `Copy`): `id`, `index` (визуальная
  позиция), `closable` (сама вкладка), `others_closable`, `to_right_closable`
  (числа). `TabControl::menu_info(id)` — тот же снимок вне меню.
- Снимок считается только при открытом меню, без аллокаций: `others_closable` /
  `to_right_closable` (Vec) и счётчики используют общие итераторы с единым
  предикатом `ui_closable` (закрепление, `TabItem::is_closable`,
  `TabControlConfig::closable`).
- **Ломающее:** замыкание `show_with_context_menu[_and_owner]` получает
  `TabMenuInfo` вместо `TabId`. Миграция: `|ui, id|` → `|ui, info|` и `info.id`
  (или шаблон `|ui, TabMenuInfo { id, .. }|`).

### Фокус и цвета на акценте (2026-10-12)

- Сегментированная лента: кольцо фокуса — ровно по сегменту (раньше `rect.shrink(1)`
  с зазором 1 px).
- Обычная (трапециевидная) лента: клавиатурный фокус теперь виден — рамка 1 px
  `focus_ring` по контуру активной вкладки (раньше рисовалась только у сегментов).
- Кнопки `+`, `▾`, `‹`, `›`: при фокусе — рамка 1 px `focus_ring`, `Inside`, радиус
  кнопки (раньше фокус был невидим).
- Мост `tab_theme`: `focus_ring` — `accent`, `min_text_contrast` 4.5, hover — светлота;
  `tab_theme_for` для цветных заливок берёт `accent_fill` (см. `egui-theme-kit`).

### Единая формула цветной заливки (2026-10-12)

- `TabTheme::colored_fill(base, active, hover_t) -> Color32` — публичная
  (аддитивная): заливка вкладки при `TabFill::Colored` (приглушение
  неактивной, осветление при наведении 6 % / 15 %). Лента красит вкладки
  ею же; мосты тем (`egui-theme-kit::tab_theme_for`) считают по ней контраст
  вместо копий формул.

### Горячие клавиши и запросы закрытия (VectRE UI-1, 2026-10-12)

- **Ctrl+цифра / Ctrl+W / Ctrl+T — только с точными модификаторами.** Раньше
  `consume_key` (`matches_logically`) терпел лишние Alt/Shift, и лента с
  `keyboard_shortcuts` съедала Ctrl+Alt+цифра и Ctrl+Shift+цифра (слоты
  закладок `egui-listing` / `egui-hex`). Теперь такие нажатия остаются
  в событиях — в том числе Ctrl+Shift+W и Ctrl+Shift+T (раньше закрывали /
  добавляли вкладку). Цифры совпадают и по физической клавише (AZERTY /
  QWERTZ). Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+PgUp / Ctrl+PgDn не менялись.
- `TabControlConfig::digit_shortcuts: bool` (по умолчанию `true`, есть во
  всех пресетах): `false` — Ctrl+1…9 не потребляются вовсе, остальные
  сочетания работают. Новое публичное поле — собирайте конфиг через
  `..Default` / пресет.
- `show_with_context_menu_and_owner(ui, owns_shortcuts, add_contents)`;
  `show_with_context_menu` делегирует ей с `true` (как `show`).
- `others_closable(id)` / `to_right_closable(id)` — запросы без удаления:
  ровно то, что удалят `close_others` / `close_to_right` (закрываемые,
  не прикреплённые; визуальный порядок для «справа»). Сами методы закрытия
  теперь строятся на них. Для `defer_close`-потребителя: собрать список,
  подтвердить одним диалогом, закрыть самому.
- Использует новые `egui_mods_core::input::consume_key_exact` /
  `consume_digit_exact`.

### Визуальный редизайн вкладок: «IDE + шов» по умолчанию (2026-10-10)

**Вид по умолчанию изменился.** `TabControlConfig::default()` равен `ide()`:
`fill = Surface`, `accent_line = Top`, высота 22, скос и перекрытие 11,
скругления 4 / 0 / 2, `strip_padding_top` 2, шрифт 12.5, `edge_feather` 1.5.
`TabTheme::default()`: лента темнее активной (`strip_bg` 18, `active_bg` 30,
`inactive_bg` 24), шов включён (`seam` — белый, alpha 24). Прежний вид:
`TabControlConfig::classic()` + `TabTheme::classic()` — прежние геометрия и
цвета; исправления кромок и баги ниже действуют и в нём. `compact()`
(Colored, без линии, 22 px, отступ 2, кромка 1.5) и `segmented()` (строится
от `classic()`) от умолчаний не зависят. Некорректные числа конфига
заменяются значениями нового умолчания.

Новые опции: `TabControlConfig::fill` (`TabFill`: `Surface` по умолчанию /
`Colored`), `accent_line` (`AccentLine`: `Top` по умолчанию / `Underline` /
`Bottom` / `None`), `strip_padding_top` (отрицательное — 0), `edge_feather`
(физ. px; `1.0` — штатное AA egui). `TabTheme`: `active_bg`, `inactive_bg`,
`tint`, `seam` (шов — 1 px по левой диагонали неактивных, только при левом
соседе того же рода), `inactive_accent_alpha`, `active_accent_alpha`
(контейнеры гасят линию активной в группах без фокуса). Новые публичные
поля — собирайте тему через `..Default`. `TabFill`, `AccentLine`,
`TabStyle`, `GradientStyle` — `#[non_exhaustive]`.

Исправления:
- разделитель `pinned | regular` рисуется только в зазоре и больше не
  перечёркивает правый край активной закреплённой;
- тёмный шов 1 px над полосой Underline: полоса рисуется до трапеции и
  заходит под её низ, тень под активной не рисуется;
- кромка AA не обрезается: клип заливки расширен на кромку (кроме анимации
  открытия/закрытия), целиком видимые вкладки клипуются областью,
  расширенной на кромку; полоса Underline — трапеция со скосом на
  продолжении диагонали; форма привязана к физическим пикселям (левая грань,
  ширина — целая, без дрожи при перетаскивании); полоса Top/Bottom — целое
  число px; тонкие фигуры не выворачивают внутреннее кольцо меша; буфер
  полосы-акцента переиспользуется (без аллокаций на кадр).

Тесты на классическую геометрию переведены на `classic()`; тест
`active_underline_has_positive_height` читает полосу как многоугольник.
Пример `tabs-styles` — сравнение стилей в тёмном и светлом паках.

### Контейнеры: клавиатурный фокус ленты (2026-10-10)

- `TabControl::strip_id() -> Option<Id>` — `Id` интерактивной области ленты
  (`None` до первого показа). Контейнер по нему узнаёт ещё до показа, какая
  лента держит клавиатурный фокус, и назначает ей клавиши через
  `show_with_shortcut_owner` (так `egui-docking` передаёт клавиши ленте в
  фокусе). Контракт `show_with_shortcut_owner` не менялся: `false`
  по-прежнему запрещает клавиши ленты.

### Owned drag (2026-10-08)

- Primary release завершает перенос в позиции самого события; поздний
  hover и release другой кнопки не меняют завершение. Автопрокрутка не
  выполняется в release-кадре, поэтому поздний hover не сдвигает viewport.
- Native blur, disabled/modal-blocked UI, потеря владельца, pinned/closing
  либо удалённая вкладка отменяют перенос без `Reordered`. Явная отмена
  непосредственно перед release не считается успешным завершением.
- Scroll-стрелки сохраняют собственный pointer owner при долгом удержании:
  outer strip больше не отбирает long-press. Обычный click сохранён.
- Autoscroll и удержание scroll-стрелки не запрашивают кадры на достигнутой
  границе. Отмена owned drag выполняется до мутации автопрокрутки.
- Неподвижный held drag не запрашивает кадры после затухания анимаций;
  input и реальные анимации сохраняют свои wakeups. `cancel_drag` сохраняет
  передачу drag владельцу дока.

### Контейнеры и кэши (2026-10-08)

- `take_all_items` передаёт владельцев без callbacks и без повторного
  выбора преемника; id не переиспользуются.
- `show_with_shortcut_owner` задаёт единственного получателя клавиатуры;
  disabled/native-unfocused/modal-blocked ленты не потребляют shortcuts.
- Изменение только badge-family или immutable font-data Arc инвалидирует
  ширины. Байты TTF не сравниваются каждый кадр.
- Геометрические defaults со строками создаются один раз, вместо каждой
  ленты/кадра. Shared Rig регрессии сравнивают cached и fresh измерения.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено (хуки внешнего перетаскивания для `egui-docking`)

- `TabControl::drag_source() -> Option<TabId>` — вкладка, которую сейчас
  тянут мышью, в том числе до порога `drag_threshold` и при движении
  только по вертикали (`TabResponse::dragging()` в этих случаях ещё
  `None`). По нему докинг «отрывает» вкладку, когда курсор ушёл с ленты.
- `TabControl::cancel_drag()` — прервать drag-reorder без перестановки и
  без `Reordered` при отпускании; новый drag — только новым нажатием.
- `PartialEq` у `TabControlConfig` и `TabTheme` — владелец многих лент
  (док) копирует конфигурацию и тему в ленту только при изменении.
- Обратно совместимо: поведение ленты без вызова хуков не меняется. Тест
  `drag_source_and_cancel_drag`.

### Добавлено (сегментированный стиль, клавиатура, Debug)

- `TabStyle { Trapezoid, Segmented }` и поле `TabControlConfig::style`
  (по умолчанию `Trapezoid` — прежний вид). `Segmented` — компактный
  переключатель видов: плоские прямоугольные сегменты встык одной высоты,
  общая рамка и разделители, скругление внешних углов крайних сегментов
  (`top_corner_radius`), без скоса, перекрытия и крестиков (закрытие из UI
  выключено независимо от `closable`); содержимое центрируется, если
  сегмент шире его. Активный — заливка вкладки (`tab_color`/`accent`),
  неактивные — `segment_bg`/`segment_bg_hover`, в фокусе — кольцо
  `focus_ring` вокруг активного.
- Пресет `TabControlConfig::segmented()`: `Segmented`, высота 22, без `+`,
  drag-reorder, закрытия средней кнопкой, анимации появления и
  полосы-акцента.
- `TabTheme`: поля `segment_bg`, `segment_bg_hover`, `segment_border`,
  `focus_ring` (со значениями по умолчанию; мост `egui-theme-kit`
  `tab_theme` заполняет их из палитры).
- Клавиатура в фокусе ленты (любой стиль): ←/→ — соседняя вкладка в
  визуальном порядке по кругу, Home/End — первая/последняя. Лента в фокусе
  ставит egui `EventFilter { horizontal_arrows }`, чтобы стрелки не уводили
  фокус. Без фокуса стрелки не обрабатываются (и при
  `keyboard_shortcuts = true`).
- `TabControl::request_focus()` — фокус ленте на ближайшем кадре;
  `TabResponse::has_focus()`.
- `impl Debug for TabControl<T>` без требования `T: Debug`: id и заголовки
  в порядке хранения, активная, MRU, стиль, drag / ожидающее закрытие /
  вкладка контекстного меню.
- Тесты: `debug_lists_tabs_without_requiring_item_debug`,
  `segmented_preset_turns_off_closing_and_decorations`,
  `segmented_draws_flat_adjacent_equal_height_segments_without_close`,
  `segmented_centers_content_in_wide_segment`,
  `focused_strip_switches_with_arrows_home_and_end`,
  `segmented_click_activates_and_accesskit_marks_selected_tab`,
  `segmented_style_zeroes_skew_and_overlap_and_changes_signature`.

### Изменено (внутреннее)

- Отрисовка содержимого вкладки (точка, иконка, заголовок, бейдж,
  крестик) вынесена из `draw_tab` в общую `draw_content` — её же зовёт
  сегментированный стиль. Трапеции рисуются как прежде.

### Исправлено (текст)

- `TabControlConfig::confirm_text_dirty` по умолчанию содержал длинную
  полосу пробелов между предложениями (потерянный `\` переноса строки) —
  теперь один пробел.

### Изменено (внутреннее)

- Контраст текста вкладок считается общей утилитой
  `egui_mods_core::color` (новая зависимость `egui-mods-core`); результат
  прежний.
- Дубликаты вынесены в `egui-mods-core`, поведение прежнее: однострочная
  раскладка заголовка с `…` — `text::elided_job`; центрирование глифов по
  `mesh_bounds` — `text::ink_center_y` / `text::ink_centered`; две
  диагонали крестика — `paint::cross`; санитизация чисел конфигурации,
  темы превью, `PreviewConfig` и прокрутки — `sanitize::{clamp_or,
  non_negative_or, positive_or, finite_or}`. Цветовые `lighten` / `muted` /
  `lerp_color` остаются своими: их формулы (сдвиг к 255, клампы) не
  совпадают бит в бит с `color::mix_toward`, а цвета сверяются с эталоном.
- Тесты переведены на общий стенд `egui-test-rig` (dev-зависимость):
  прогревочный кадр, часы 1 с / 1/60 с и `ModifiersChanged` перед
  событиями сохранены.

### Исправлено (документация)

- README: `widgets::tab_theme` принимает `&ThemePalette`
  (`tab_theme(&pack.palette)`, было `tab_theme(pack.palette)`); описаны
  необязательные методы `TabItem` (`dot_color`, `text_color` и др.) и
  `force_invalidate()`.
- Комментарий `title_galley` утверждал, что цвет не входит в ключ кэша
  галлей egui; входит — один ключ получается потому, что и измерение, и
  отрисовка раскладываются с `Color32::PLACEHOLDER`.

### Изменено (ломает совместимость по полям)

- `Badge { text, color: [u8; 3] }` → `Badge { text, fill: Color32, text_color: Color32 }`.
  Конструкторы `Badge::label` / `Badge::count` сохранены и рисуют как раньше
  (непрозрачная пилюля, белый текст); ломается только прямое обращение к полю
  `color`. Запрос VectRE (docs/VECTRE-FEEDBACK.md, 2026-09-23).

### Изменено (поведение)

- Крестик по умолчанию виден только у активной и наведённой вкладки (~70 %,
  100 % — при наведении на сам крестик); прежнее поведение —
  `close_on_hover_only = false`.
- `Dirty` у закрываемой вкладки рисуется одной точкой в слоте крестика (раньше —
  ещё и слева); при наведении на вкладку точка становится крестиком. У
  незакрываемой `Dirty` точка остаётся в слоте статуса.
- Точки `Warning` / `Error` пульсируют (`pulse_status`, по умолчанию `true`;
  перерисовка ~30 Гц только пока такие точки видны).
- Скролл ленты плавный (экспоненциальный); новые вкладки, добавленные после
  первого показа, «вырастают» (`animate_open`, по умолчанию `true`).
- Живой drag: вкладка едет за курсором, соседи расступаются; маркер вставки
  убран. `Reordered` — по-прежнему один раз, при отпускании.
- `move_tab(id, index)` принимает индекс **визуального** порядка и зажимает его
  в группу вкладки (прикреплённые остаются префиксом); `set_pinned` переносит
  вкладку в конец группы прикреплённых / начало обычных.

- `TabStatus::default()` и `TabItem::status()` по умолчанию — `TabStatus::None`
  (было `Active`): вкладки без явного статуса больше не рисуют зелёную точку и
  не резервируют под неё место (вкладки стали на ~13 px уже). Кому точка нужна —
  верните `TabStatus::Active` из `status()`.
- Лента выше на `accent_bar_h` − 1 px (по умолчанию 27 px вместо 26): под
  активной вкладкой теперь реально видна полоса-акцент высотой `accent_bar_h`
  (раньше её высота была 0), разделитель под активной не рисуется.
- `render()` возвращает самое значимое действие кадра
  (`Closed` > `CloseRequested` > `Reordered` > `Activated` > `DoubleClicked` >
  `AddRequested`); полный список — новый `show()`.
- Закрытие активной вкладки виджетом эмиттит `Closed` **и** `Activated`
  преемника; преемник — последняя использованная (MRU) вкладка
  (`TabControlConfig::close_activation`, `Neighbor` — визуальный сосед).
  `remove()` выбирает преемника так же (тихо, без событий).
- Id виджетов выводятся из `ui.make_persistent_id(id_salt)` — два `TabControl`
  с одинаковым `id_salt` в разных окнах больше не делят состояние.
- Средняя кнопка мыши закрывает вкладку (`middle_click_close`, по умолчанию `true`).
- Выпадашка `▾` показывает все вкладки в визуальном порядке (скрытые — курсивом)
  и появляется (и занимает место) только при переполнении и
  `overflow_dropdown = true`.
- Заголовок автоконтрастен к заливке (`TabTheme::auto_contrast_text`,
  по умолчанию `true`): при контрасте ниже `min_text_contrast` берётся
  `text_on_light` / `text_on_dark`.
- Прикреплённая вкладка рисует иконку (или первую букву заголовка) по центру +
  точку статуса вместо обрезка заголовка; ширина учитывает реальную ширину
  глифа.

### Исправлено

- Выпадашка `▾` была открыта всегда (`Popup::from_response`) — теперь
  `Popup::menu`: открывается кликом, закрывается выбором / кликом мимо / Esc.
  Выбор прокручивает ленту к вкладке.
- Ширина под бейдж при измерении (+12) не совпадала с отрисовкой (+16) —
  заголовок обрезался на 4 px. Измерение и отрисовка идут через одну функцию
  раскладки слотов (точка, иконка, заголовок, бейдж, крестик).
- Паника `clamp` при `tab_min_width > tab_max_width` или NaN; все числа
  конфигурации (и размеры шрифтов) санитизируются на входе кадра.
- Кэш ширин не видел изменений через `get_mut` / `iter_mut` и смены
  конфигурации / масштаба / шрифтов — теперь подпись содержимого на вкладку
  (без аллокаций) + подпись конфигурации; перемеряются только изменившиеся.
- «Мёртвые зоны» кликов в перекрытии соседних вкладок: все клики / drag /
  ПКМ / СКМ идут через один `Response` ленты и точный hit-test по трапециям.
- При прокрутке обычные вкладки наезжали на прикреплённые и кнопки — отрисовка
  и хиты обрезаны областью обычных вкладок.
- Drag-reorder: хранится `TabId` (а не индекс); исчезновение вкладки во время
  drag, отпускание вне ленты, drop за последнюю вкладку, маркер вставки,
  автоскролл у краёв.
- Заливка трапеции сглажена: `convex_polygon` для `Flat`, для градиентов —
  mesh с AA-кольцом (раньше — «лесенка» на диагонали и скруглениях).
- Вертикальное центрирование по `mesh_bounds` (заголовок — по эталону `Xg`,
  одна базовая линия у всех вкладок; иконка и бейдж — по своим глифам).
- Длинный заголовок обрезается с `…` (однострочный `LayoutJob`), а не клипом.
- Колесо над лентой больше не прокручивает родительский `ScrollArea`, если
  лента прокрутилась.
- Затраты кадра: `badge()` — один вызов на вкладку, галлеи с отложенным цветом
  (один ключ кэша egui для измерения и отрисовки), tooltip — только для
  вкладки под курсором, буферы периметра переиспользуются, без `Vec<Response>`.
- `remove()` сбрасывает `context_tab`, ожидающее подтверждение закрытия, drag и
  контекстное меню.

### Добавлено

- `Badge::styled(text, fill, text_color)` — заливка с альфой (полупрозрачный
  «мягкий» тег; `Color32::TRANSPARENT` — пилюля не рисуется, только текст) и
  произвольный цвет текста вместо зашитого `WHITE`.
- `TabTheme::tag_fill` / `TabTheme::tag_text` + `TabTheme::tag(text)` — пресет
  мягкого тега. `egui_theme_kit::widgets::tab_theme` заполняет его из палитры
  (тёмные темы — затемняющая подложка, светлые — высветляющая; текст — `ink`).
- `TabControl::show(ui) -> TabResponse` — все действия кадра без аллокаций
  (`actions()`, `activated()`, `closed()`, `primary_action()`), `hovered()`,
  `dragging()`, `context_menu_requested()`, `strip_rect()`.
- `show_with_context_menu(ui, |ui, id| -> R)` — встроенное контекстное меню;
  `close_others(id)`, `close_to_right(id)` возвращают закрытые id.
- API порядка: `move_tab`, `reorder_to`, `visual_order`, `mru_order`,
  `set_pinned` / `is_pinned` (перекрывают `TabItem::is_pinned`), `scroll_to`
  (и авто-прокрутка к активной при `set_active` / активации).
- Клавиатура: Ctrl+Tab / Ctrl+Shift+Tab (MRU), Ctrl+PgUp / Ctrl+PgDn
  (визуальный порядок), Ctrl+W — при фокусе на ленте или глобально с
  `keyboard_shortcuts = true`.
- Двойной клик по пустому месту ленты → `AddRequested`
  (`add_on_double_click`, всегда при `show_add_button`).
- AccessKit: лента — `TabList`, вкладки — `Tab` с заголовком и признаком
  выбора; крестик, `+`, `▾` подписаны.
- Поля конфигурации: `title_font`, `badge_font`, `keyboard_shortcuts`,
  `middle_click_close`, `add_on_double_click`, `close_activation`,
  `confirm_title` / `confirm_text` / `confirm_ok` / `confirm_cancel`,
  `close_label` / `add_label` / `overflow_label`.
- Поля темы: `auto_contrast_text`, `min_text_contrast`, `text_on_light`,
  `text_on_dark`.
- `trapezoid_perimeter_into` — периметр в переиспользуемый буфер.
- **Превью содержимого вкладки при наведении** (`TabControlConfig::preview:
  Option<PreviewConfig>`, по умолчанию выключено): содержимое неактивной
  вкладки рисуется тем же колбэком в отдельном слое `Order::Tooltip`,
  уменьшенном `set_transform_layer` (без render-to-texture); слой не
  интерактивен, `Ui` выключен, узел скрыт от AccessKit. Режимы
  `PreviewMode::{Live, Throttled, Snapshot}` (кэш фигур слоя между тиками),
  проявление с лёгким ростом, размещение под лентой с переворотом вверх.
  Не показывается для активной вкладки, при `TabItem::show_preview() == false`,
  drag, зажатой кнопке, открытом popup / модалке, после прокрутки и нажатия
  клавиши; текстовая подсказка вкладки на это время скрыта.
- `show_with_content(ui, |ui, id, item, ContentCtx| ..)` — лента + тело активной
  вкладки + превью одним колбэком; заглушка `empty_text` при пустой ленте.
  `preview_ui`, `content_id`, `preview_layer_id`, `invalidate_preview`;
  `ContentCtx`, `PreviewConfig`, `PreviewMode`, `PREVIEW_TAG` (вложенная лента
  в превью отключает у себя hover / превью / drag).
- `TabResponse::preview()`, `TabResponse::deactivated()`.
- Кнопки прокрутки `‹ ›` (`scroll_buttons`, `scroll_speed`), анимация закрытия
  (`animate_close`, `close_anim_secs`; `Closed` — после анимации),
  `open_anim_secs`, активация долгим наведением (`hover_activate_secs`),
  разделитель групп прикреплённых / обычных, `clear()`.
- Клавиши: Ctrl+1…8, Ctrl+9 (последняя), Ctrl+T (`AddRequested`).
- `confirm_text_dirty` — текст модалки для `Dirty`; подсказки у `+` и `▾`.
- Поля темы превью: `preview_bg`, `preview_border`, `preview_border_width`,
  `preview_rounding`, `preview_shadow`, `preview_padding`.
