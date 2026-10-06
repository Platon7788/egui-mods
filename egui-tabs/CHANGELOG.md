# Changelog

## Не выпущено

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено (хуки внешнего перетаскивания для `egui-dock-lite`)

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
