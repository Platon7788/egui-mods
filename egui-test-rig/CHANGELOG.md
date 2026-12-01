# Changelog

## Не выпущено

- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0; `Rig::instant_animations`/`set_instant_animations` — `Style::animation_time = 0` для стендов, меряющих затишье при стоящих часах (стоковая подсветка `ScrollArea`/линий размера egui 0.38 — `Ui::delayed_highlight` — нарастает по часам ввода).
### egui 0.37 (2026-10-17)

- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- `ev::wheel` выставляет `MouseWheelSource::Wheel` (новое поле `Event::MouseWheel`).
- Включает `egui/default_fonts`: с 0.37 встроенных шрифтов нет в умолчаниях egui, а тесты меряют текст.

- Документация: убран исторический абзац о прежних локальных `struct Rig`.
- Rig::set_focused задаёт настоящий RawInput focus между кадрами: проверки
  unfocused live-update без ложного WindowFocused event при focused=true.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Правило `unsafe`

- Безусловный `forbid(unsafe_code)` заменён на `deny(unsafe_code)`:
  допустимы обоснованные локальные исключения по правилам workspace.

### Добавлено

- `Rig::set_predicted_dt` / `predicted_dt`: независимый от часов прогноз
  длительности кадра для проверки отложенной перерисовки при разном FPS.
  По умолчанию сохраняется 1/60 с из RawInput; некорректные значения
  намеренно передаются без нормализации для тестирования сырого ввода.

- `Rig::fling(from, velocity, steps, modifiers, ..)` — бросок: нажатие,
  `steps` кадров движения с постоянной скоростью (точек в секунду по
  часам стенда) и отпускание в движении — `PointerState::velocity` при
  отпускании равна заданной (тесты инерции `egui-prof`).

- Крейт `egui-test-rig` — общий headless-стенд тестов виджетов (только
  `[dev-dependencies]`, зависит лишь от `egui`). Заменил копии `struct Rig`
  в `egui-graph`, `egui-listing`, `egui-tabs` (`basic`, `preview`),
  `egui-vtable` (`basic`, `lifecycle`), `egui-vtree` (`basic`, `parity`),
  `egui-window`, а также стенды `egui-hex/tests/common` и
  `egui-modal/src/tests.rs`.
- `Rig`: экран, детерминированные часы (`dt`, `set_dt`, `frame_dt`,
  `untimed`, `frame_untimed`), прогревочный кадр (`warmed_up`),
  синхронизация модификаторов (`ModifierSync::{Off, FromKeys,
  FromKeysAndPointer}`), AccessKit (`with_accesskit`), `resized`,
  `settle`, `drag`, полный контроль `RawInput` (`run`, `input_at`);
  свободная `run_frame` для тестов с собственным `Context`.
- `FrameOutput` без дельт текстур (сброшены до возврата — упавший `assert!`
  не превращается в панику внутри `TexturesDelta::drop`) и запросы к
  кадру: `flat`, `flat_clipped`, `text_hits`, `texts`, `galleys`,
  `find_text`, `has_text`, `rects`, `rects_with_fill`, `paths`,
  `clip_rects`, `commands`, `copied_text`, `cursor_icon`,
  `accesskit_update`, `repaint_delay`.
- Модуль `ev`: `click`, `click_button`, `right_click`, `double_click`,
  `press`, `release`, `key`, `text`, `pointer_button`, `key_event`,
  `wheel`.
