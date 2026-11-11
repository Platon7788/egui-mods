# Changelog

## Не выпущено

- Исправлено: открытая `Popup::show` гасила подсказки всех виджетов фонового слоя (`egui::Popup` отмечает себя открытой на слое-родителе, а `egui::Tooltip` прячет подсказки слоя с открытой панелью) — постоянная панель выключала подсказки всего приложения. Теперь `show` отмечается на собственном пустом слое; прежнее поведение меню — явно через `show_in(ui)` (документация `show_in` исправлена: она не «закрывает вложенные панели», а прячет подсказки слоя `ui`). Тест `popup_show_keeps_background_hints_show_in_hides_them`.
- Исправлено: длинный заголовок `header` выталкивал крестик за правый край панели — теперь заголовок обрезается «…» (полный текст — в подсказке egui), крестик внутри панели и нажимается. Тест `header_long_title_keeps_close_button_inside`.
- Тесты: `ComboBox` внутри `Card` открывается, выбирает и закрывается, карточка остаётся (`combo_box_inside_card_opens_selects_and_closes`); геометрия `Card`/`Popup` при `pixels_per_point` 1,5 (`geometry_holds_at_fractional_pixels_per_point`). Документация `CardStack::push`: размеры и высоту карточки задаёт стек. `Popup` и `Card` реализуют `Debug`.
- Исправлено: нефинитные `Card::pos`/`region`/`constrain_to` (и вывернутый регион) роняли egui в отладочной сборке (`debug_assert!` на NaN-прямоугольнике) — теперь заменяются углом региона, экраном и регионом; `Popup` с нефинитным якорем возвращает `None`. Тесты `card_with_bad_geometry_stays_finite`, `popup_with_non_finite_anchor_stays_finite`, `disabled_card_ignores_close_click`.
- Исправлено: `context_menu` красил пункты рамкой скина (скин применялся после `menu_style`); теперь порядок обратный, пункты без рамки, наведение — подложка `hover_bg`. Найдено на демо `egui-hint/examples/overlay_demo.rs` в светлом и тёмных паках.

### Новый крейт

- `Popup` — тонкая обёртка над `egui::Popup`: якорь (`PopupAnchor`), `align`/`align_alternatives`, `gap`, `width`, `title` с крестиком, скин `OverlaySkin`. Закрытие по умолчанию — Esc и крестик; клик снаружи — только `dismiss_on_outside_click(true)`. `PopupOutput { inner, closed, response }`. Без заголовка и `width` панель по содержимому, с заголовком — шириной `card_width`.
- `context_menu(response, &skin, …)` — `egui::Popup::context_menu` в том же скине (стиль меню egui плюс скин на `Ui`).
- `Card` — панель в правом верхнем углу региона на `egui::Area`: `region`, `constrain_to`, `top_right_at`, `pos`, `enabled`, `metrics`; наружная ширина — `OverlayMetrics::card_width`.
- `CardStack` — стопка карточек: `push` (по фактическому rect кадра) и `next_y` (по `memory.area_rect`) плюс `gap`.
- `header` — заголовок с крестиком: `WidgetInfo` роли `Button` для скринридера, hover — подложка внутри rect кнопки, фокус — рамка 1 px `StrokeKind::Inside`.
- Скин красит только дочерний `Ui`, `Style` контекста не меняется; числа метрик — через `sanitize`.
