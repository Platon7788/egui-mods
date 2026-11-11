# overlay-skin-hint-popup

Единый «скин» оверлеев (подсказки и панели) и два тонких крейта над ним: `egui-hint` и `egui-popup`.

## Зачем
Сейчас скин оверлея размазан: `egui-hex` (`overlay_bg/fg`, `tooltip_warning`, зашитый `CLOSE_RED`), `egui-listing` (`popup_style`, ~20 полей `Visuals`), `egui-graph` (HUD-плашка), `egui-tabs` (`preview_border`). `popup_area`/`popup_pos`/`header` продублированы в hex и listing. Мост kit заполняет их несогласованно (hex `overlay_fg = ink`, graph `= ink_dim`).

## Что делаем
1. `egui-mods-core::overlay` — `OverlaySkin` (данные, без палитры) + `OverlayMetrics`.
2. `egui-theme-kit::widgets::overlay_skin(&ThemePalette)` — один мост на всех; тест контраста по всем пакам.
3. `egui-popup` — `Popup` (обёртка `egui::Popup`) и `Card`/`CardStack` (панели в углу региона).
4. `egui-hint` — `Response::hint`, модель `HintLine`, кэш по ключу.
5. Миграция hex, listing, tabs preview, docking context_menu; удаление дублей без прослоек.

## Вне объёма
`egui-toast`, `egui-modal`, `egui-menu`, HUD-плашка `egui-graph` (только `tooltip_warning`).
