# Changelog

## Не выпущено

- Исправлено: Esc закрывает диалог, под которым открыта панель `egui-popup`, в любом порядке отрисовки. Панель поверх диалога закрывается первой.
- **Поведение:** при закрытии диалога фокус возвращается виджету, у которого был до открытия (у стопки — в нижний диалог).
- Исправлено: `Modal::close` из другого окна срабатывает всегда и не закрывает следующее открытие.
- Кнопки и крестик (в обоих видах заголовка) сообщают экранному диктору роль, имя и доступность; имя крестика — `Modal::close_label` (по умолчанию «Закрыть»).
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); тест `card_header_default_is_unchanged` фиксирует прежний `item_spacing.y = 3` (в egui 0.38 по умолчанию 4: карточка на 2 px выше; геометрия заголовка не менялась).
### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- Во встроенных шрифтах egui 0.37 нет «✓» — значок `ModalIcon::Success` рисуется `ICON_CHECK` из `egui-icons` (`egui_icons::install` в `Modal::show`); «i», «?», «!», «×» — как были.

### Подписи кнопок по центру на любом масштабе (2026-10-14)

- Подпись кнопки футера центрируется по прописным (`text::caps_centered`) от угла,
  привязанного к физическому пикселю: по правилу «текст в рамке — по чернилам» при общей
  базовой линии соседних кнопок; при 150 % она больше не уходит на пиксель ниже середины.

### Удаление наследия (2026-10-13) — ломающие изменения

- `ModalMediator::footer(left, right)` — без неиспользуемого `ui`.
  Миграция: убрать первый аргумент `ui,`.
- Удалён псевдоним `FooterButtonHandle` (тип — `ButtonHandle`).
- `ModalTheme::focus_ring: Color32` (было `Stroke`, ширина игнорировалась;
  кольцо всегда 1 px Inside). Миграция: `Stroke::new(w, c)` -> `c`.
- Удалены `ModalOutcome::clicked_primary` / `clicked_cancel`; итог — `action`,
  новая `ModalAction::is_cancel()`. Миграция:
  `out.clicked_primary` -> `out.action == Some(ModalAction::Primary)`;
  `out.clicked_cancel` -> `out.action.is_some_and(ModalAction::is_cancel)`.
- `close_on_backdrop` по умолчанию `false`; удалены `Modal::decision` /
  `decision_preset`. Миграция: диалог с решением —
  `Modal::new(id).close_button(true)`; лёгким модалкам (палитра команд,
  отчёт) — `.close_on_backdrop(true)`.
- Удалён билдер `Modal::window_header`; вид заголовка — только
  `ModalTheme::header`. Удалён пример `header_compare`.
- Тесты: `modal_action_is_cancel`, `backdrop_is_opt_in_and_cross_is_explicit`
  (вместо `decision_preset_ignores_backdrop_and_has_cross`),
  `backdrop_click_ignored_by_default`, `window_header_comes_from_theme_field`;
  удалён `default_focus_ring_is_one_px` (ширины больше нет); `Seen::both`
  убран вместе с полями.

### Миграция потребителей

- VectRE (`crates/vect-ui/src/`): `m.footer(ui, …)` -> `m.footer(…)` в
  `app/drop_target.rs:127`, `app/hub.rs:64`, `app/sample.rs:180`,
  `confirm.rs:147`, `project_hub/confirm_dialog.rs:56`; `Modal::decision(id)`
  -> `Modal::new(id).close_button(true)` в `app/drop_target.rs:107`,
  `app/hub.rs:50`, `app/sample.rs:81`, `confirm.rs:133`,
  `project_hub/confirm_dialog.rs:45`; `clicked_primary` в `app/hub.rs:90`,
  `app/sample.rs:195`, `confirm.rs:190`, `project_hub/confirm_dialog.rs:68`;
  `clicked_cancel` в `app/drop_target.rs:144`.
- E-NxT (`crates/shell/src/`): `footer` в `account_modal.rs:140`,
  `confirm.rs:102`, `processes.rs:735`; `Modal::decision` в
  `account_modal.rs:97`, `confirm.rs:86`; `.close_on_backdrop(true)` в
  `palette.rs:194` (проверить `windows.rs:331`).
- NxT-REDB (`apps/gui/src/`): `clicked_cancel` в `packet_create.rs:246`,
  `reference_section.rs:737, 842`, `revision_section.rs:539, 594`,
  `views.rs:627`, `workspace_close.rs:231`; `.close_on_backdrop(true)` в
  `inspect_hex.rs:225`; `.close_on_backdrop(false)` в `workspace_close.rs:250`
  теперь избыточен.

### Заявки E-NxT №6, №8 (2026-10-12)

- **№6, заголовок «как у окна».** `Modal::window_header(bool)` (затем
  удалён, см. «Удаление наследия») и
  `ModalTheme::header: ModalHeader { Card (умолчание), Window }`: компактная
  полоса высотой 26 points, как у `egui-window` (поля 10, заливка
  `ModalTheme::title_bg`, линия `separator`, шрифт 13.5, крестик того же вида с
  ростом на hover). Метрики и рисование — общий `egui_mods_core::chrome`, тот же,
  что использует окно. Скругление карточки в этом режиме —
  `ModalTheme::window_corner_radius` (по умолчанию 6, как `WindowTheme`).
  `Modal::title_icon(glyph, FontId)` — иконка-глиф (Material Icons и т. п.) в
  обоих видах заголовка. Новые поля `ModalTheme`: `header`, `title_bg`,
  `window_corner_radius`. Карточный заголовок (умолчание) не изменился
  (тест `card_header_default_is_unchanged`). Мост kit `modal_theme` заполняет
  `title_bg` из `well` (как `window_theme`). Тесты:
  `window_header_matches_egui_window_title_bar` (сверка с настоящим
  `WindowPanel`: иконка, текст, крестик, линия — в тех же точках),
  `window_header_is_26_high_flush_with_card_inner_edge`,
  `window_header_theme_field_and_builder_override`,
  `long_title_is_elided_in_window_header_not_wrapped`.
- **№8, скроллбар на контенте (исправление).** Правое поле тела теперь внутри
  `ScrollArea` (`content_margin`), а не снаружи; при прокрутке оно не меньше
  площади полосы (`bar_width + bar_inner_margin + bar_outer_margin`),
  без прокрутки — прежние 16 points. Сплошная полоса место берёт сама, без
  удвоения. В стандартном стиле egui (10 + 4) поле 16 вмещает полосу, раскладка
  не изменилась. Тесты: `scrollbar_never_overlaps_content_when_body_scrolls`,
  `no_extra_margin_when_body_does_not_scroll`, `default_style_bar_fits_in_body_padding`,
  `solid_bar_gets_no_double_reserve`.
- Фокус (правило владельца «ничего за пределами виджета»): кольцо фокуса кнопки —
  1 px `StrokeKind::Inside` по её форме (раньше `expand(2)` + `Outside` 1.5 px);
  у крестика закрытия при фокусе тоже кольцо 1 px Inside (карточный и оконный
  заголовки). `ModalTheme::from_visuals`: `focus_ring` 1 px акцентного цвета;
  мост kit — `Stroke::new(1.0, accent)`. Тесты:
  `focused_button_ring_is_one_px_inside`, `button_shapes_never_leave_the_button_rect`,
  `focused_close_cross_has_inside_ring_in_both_headers`.
### Мелкие правки по ревью (2026-10-12)

- Id карточки выводится в одном месте (`card_id(base)`); раньше
  `base.with("modal")` повторялось в четырёх местах и в тестах.
- `Modal::card_rect` возвращает `None`, если модалка не рисовалась в последнем
  кадре (раньше отдавала устаревший прямоугольник из памяти `Area`). Тесты:
  `card_rect_is_none_when_not_drawn_last_frame`, `card_id_is_single_source`.

### Диалоги с решением, поиск крестика в тестах (VectRE UIFIX-1, 2026-10-12)

- (Пресет затем удалён вместе со сменой умолчания `close_on_backdrop`, см.
  «Удаление наследия».) `Modal::decision(id_salt)` / `.decision_preset()` — пресет диалога с
  решением: `close_on_backdrop(false).close_button(true)`. Умолчание
  `close_on_backdrop` (`true`) **не менялось**; в доке `close_on_backdrop`,
  крейта и README добавлен абзац «для диалогов с решением выключайте: клик
  мимо читается как Отмена».
- `Modal::close_button_id(id_salt)`, `Modal::close_button_rect(ctx, id_salt)`
  и `Modal::card_rect(ctx, id_salt)` — id и прямоугольники по итогам
  последнего кадра для тестов приложения (`ctx.read_response`). Тесты:
  `close_button_rect_matches_drawn_cross`, `close_button_rect_none_without_cross`,
  `decision_preset_ignores_backdrop_and_has_cross`.

### Исправлено (M01 — жизненный цикл и ввод, 2026-10-08)

- Внешний `Modal::close` заказывает repaint после публикации запроса и будит
  простаивающее реактивное приложение.
- Enter/Esc и возвращаемые click-ответы модальных кнопок не активируют
  действия без native-фокуса; запомненный фокус сохраняется при AltTab.
- Primary внутри disabled scope больше не подтверждается fallback Enter.
- Точное потребление Enter/Esc сохраняет соседние Shift/Alt/Ctrl chords хосту.
- Фокусная кнопка также не подтверждается modified/repeat Enter/Space;
  независимые pointer и AccessKit клики сохраняются.
- Фильтр fake-click переиспользует shared core helper; строгий запрет всех
  модальных действий без native focus сохраняется отдельно.
- Forced `Popup::open(true)` учитывается вместе с Memory-попапами: первый Esc
  не закрывает модалку под открытым popup.
- NaN/±∞ длительности fade заменяются стандартными 0.12 секунды, отрицательные
  — нулём: закрытая карточка не остаётся вечным ghost.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Исправлено (раскладка футера)

- Тело короче доступной высоты: `ScrollArea::show` отдаёт `inner_rect` до
  `auto_shrink`, и раскладка футера считалась сдвинутой каждый кадр —
  каждый кадр с открытой модалкой шёл двумя проходами
  (`request_discard`), после трёх подряд egui рисовал «PERF WARNING».
  Теперь высота тела — `min(inner_rect, content_size)`, проход один.
- Низкое окно (тело меньше 64 px — умолчание `min_scrolled_height`):
  прокрутка не сжималась до `body_max`, раскладка не сходилась никогда,
  карточка вылезала за верх экрана. Прокрутке задан `min_scrolled_height`
  = `MIN_BODY_H`.
- `max_passes = 1` (или проходы исчерпаны): сдвиг футера показывался как
  есть, а событийное приложение не перерисовывалось до ввода — теперь
  заказывается перерисовка, раскладка досчитывается следующим кадром.

### Изменено (дедупликация workspace)

- Крестик заголовка рисуется общим `egui_mods_core::paint::cross`,
  подпись кнопки центрируется `egui_mods_core::text::line_centered` —
  геометрия прежняя, фигуры кадра те же.
- Тесты переведены на общий стенд `egui-test-rig` (dev-зависимость):
  кадры, события клавиш и мыши, AccessKit — через него.
- README переведён на английский (как у остальных крейтов workspace),
  содержание сверено с кодом.

### Добавлено (второй проход аудита)

- `ModalTheme` (`.theme(&t)`, по умолчанию `ModalTheme::from_visuals` —
  вид прежний): подложка, тень, карточка, радиусы, шрифты, цвета кнопок и
  иконок, крестик, кольцо фокуса, `fade_time`; `button_colors`,
  `icon_colors`, `ButtonColors`. Мост из палитры —
  `egui_theme_kit::widgets::modal_theme`.
- `ModalOutcome::action: Option<ModalAction>` (`Primary`, `Cancel`,
  `Dismissed(DismissReason)`) — одно действие на кадр; `#[must_use]` на
  `ModalOutcome`.
- `Modal::close(ctx, id_salt)`, `is_blocking(ctx)`.
- `.initial_focus(InitialFocus)` (по умолчанию «Отмена» при Danger-primary)
  и кольцо фокуса у кнопок; `ButtonHandle::enabled(bool)`; `.busy(bool)`
  (спиннер, кнопки выключены, Esc/фон/крестик/Enter не действуют);
  `FooterSide::dont_ask_again`; `.esc_when_typing(bool)`;
  `.enter_confirms_danger(bool)`; `.fade(bool)` — появление и
  исчезновение; `ModalMediator::is_busy`.
- AccessKit: узел карточки с ролью `Dialog`, флагом modal и меткой из
  заголовка.
- Тесты: Tab/Shift+Tab по кругу внутри карточки, Tab+Enter не жмёт фон,
  Enter в кадре открытия и автоповтор, высокое тело прокручивается при
  видимом футере, длинный заголовок, `max_height` NaN/−1/0/∞, клик «Отмена»
  + Enter в одном кадре, фокус до первого показа, Esc при открытом
  ComboBox, две модалки в одном кадре, одинаковый `id_salt`, Danger и
  Enter, выключенная primary, «занято», программное закрытие, начальный
  фокус, AccessKit, контраст WCAG кнопок.

### Исправлено (второй проход аудита)

- Подложка и обёртка карточки брали клавиатурный фокус
  (`Sense::click_and_drag` включает FOCUSABLE): Tab попадал на подложку, и
  Tab + Enter «кликал» по фону — отмена. Теперь `CLICK | DRAG` без фокуса.
- Enter, открывший модалку, подтверждал её в том же кадре; зажатый Enter
  (автоповтор) подтверждал цепочку модалок. Клавиши кадра открытия и
  повторы игнорируются.
- `set_max_height` не обрезал и не прокручивал: высокое содержимое
  выталкивало кнопки за экран. Тело — в `ScrollArea`, футер всегда виден.
- Клик «Отмена» + Enter в одном кадре давали `clicked_primary` и
  `clicked_cancel` одновременно — теперь побеждает отмена.
- `max_height` NaN/отрицательный — debug-assert egui «Negative size».
- Длинный заголовок распирал карточку за экран — переносится.
- Фокус, заказанный приложением до первого показа, снимался (trap не
  знал виджет) — теперь сохраняется.
- Чернила кнопок выбирались по порогу BT.601: Dark Outlet danger 3.37:1
  (hover 2.82), Day Rider primary hover 3.82, стандартный egui danger
  4.00. Теперь — максимальный контраст WCAG (`egui_mods_core::color`),
  hover не опускает контраст ниже 4.5:1.
- Esc при фокусе в поле сразу закрывал диалог — теперь сначала снимает
  фокус.
- Две модалки, открытые в одном кадре, обе считали себя верхней, и Esc
  закрывал нижнюю.
- Enter съедался, когда primary нет или она `Danger`.
- Двойное затемнение под стопкой модалок — затемняет только верхняя.
- База обычной кнопки — `weak_bg_fill` (как у кнопок egui); одна раскладка
  подписи на кнопку вместо двух; мёртвая ветка в отрисовке иконки;
  дубли `ButtonHandle`/`FooterButtonHandle` сведены в один тип.

### Изменено (совместимость, второй проход)

- `ModalIcon`, `ButtonKind` — `#[non_exhaustive]`: `match` вне крейта
  требует ветку `_`.
- Кнопка рисуется при `.primary()`/`.cancel()`/`.plain()` (или при
  отбрасывании handle); `button(ui, ..)` держит `ui` до пометки.
  `FooterButtonHandle` — псевдоним `ButtonHandle`, `FooterSide` получил
  параметр времени жизни.
- Аргумент `ui` у `m.footer(ui, ..)` не используется: футер рисуется в
  своей зоне под телом.
- Esc/крестик/фон/`Modal::close` дают `action = Dismissed(..)` и
  `clicked_cancel`; `.cancel()` при Esc больше не «нажимается».
- Кнопки модалки берут цвета из `ModalTheme`; иконка ошибки теперь цвета
  `danger` (по умолчанию `error_fg_color`).
- Новая зависимость `egui-mods-core` (цветовые утилиты). Граница
  `Debug` у `Modal::new` остаётся: её требует `egui::Id::new`.

### Добавлено

- Focus trap: карточка регистрируется модальным слоем egui
  (`Memory::set_modal_layer`) — Tab и клики не уходят под подложку
  (пункт 8 VectRE).
- `Modal::close_on_escape(bool)`, `Modal::enter_when_typing(bool)`,
  `Modal::max_height(f32)`.
- `ModalOutcome::still_open`.
- `Modal::close_button(bool)` — необязательный крестик в заголовке
  (`rgb(220, 90, 90)`, 7 px, +20 % на hover, по умолчанию выключен); клик —
  отмена. Раньше документация `open()` упоминала крестик, которого не было.
- Тесты: клик по затемнению (и его отключение), клик по карточке, крестик,
  Enter на сфокусированной кнопке, focus trap, две модалки одновременно.

### Исправлено

- Enter потреблялся до отрисовки содержимого: «Отмена», выбранная Tab'ом,
  + Enter срабатывала как primary. Теперь, если фокус на виджете карточки,
  Enter остаётся ему (egui превращает Enter/Space в клик по кнопке в
  фокусе).
- Проверка «идёт набор» (`text_edit_focused`) была глобальной: поле под
  модалкой блокировало Enter-подтверждение. Теперь учитывается только фокус
  внутри карточки, а верхняя модалка снимает фокус с виджетов вне её
  (focus trap), — поле под подложкой больше не принимает ввод.
- Ширина карточки ограничена шириной экрана за вычетом полей.
- Primary-кнопка берёт акцент из `selection.bg_fill` (непрозрачно), а не из
  `selection.stroke` — это цвет текста на выделении (так его теперь задаёт
  `egui-theme`).
- Enter больше не срабатывает как `primary`, пока фокус в текстовом поле
  (пункт 2).
- Esc и Enter потребляются (`InputState::consume_key`) и обрабатываются
  только у верхней модалки; Esc игнорируется, когда открыт popup. Раньше на
  одно нажатие реагировали и модалка, и окно под ней (пункт 3).
- Карточка не растёт кадр за кадром от содержимого, занимающего всю
  доступную высоту: высота ограничена константой кадра, а не размером
  прошлого (пункт 4).
- Разделитель заголовка рисуется по `ui.min_rect()` — при клампе
  `max_width` линия выходила за карточку (пункт 7).
- Затемнение берёт `Context::content_rect()` вместо `viewport_rect()` —
  учитываются вырезы и системные полосы.

### Изменено (совместимость)

- `ModalMediator` без параметра времени жизни (был лишний `PhantomData`),
  `ButtonHandle<'a, 'b>` → `ButtonHandle<'b>`.
- `ModalOutcome::was_open` теперь означает «была открыта в начале кадра» и
  остаётся `true` в кадре закрытия; «открыта после кадра» — это
  `still_open` (пункт 6).
- Esc и клик по затемнению выставляют `clicked_cancel`, даже если кнопки
  `.cancel()` в карточке нет.

## 0.1.0

Первая версия. Ширина кнопки по тексту и цвета из темы приложения
(пункты 1 и 5 VectRE).
