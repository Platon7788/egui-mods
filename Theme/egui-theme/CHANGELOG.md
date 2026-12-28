# Changelog

## Не выпущено

- **Изменено (визуально):** рамка всплывающих слоёв в `visuals()` / `style_onto()` / `apply()` — та же, что у скина оверлеев `egui_theme_kit::widgets::overlay_skin`: `window_fill` — `surface` (был `ground`), `popup_shadow` — `[0, 4]`, размытие 12, чёрный 90/50 (была тень egui); `window_stroke` и `menu_corner_radius` уже совпадали. Попапы, которые рисует сам egui (`ComboBox`, меню, `on_hover_text`), теперь выглядят как панели `egui-popup` / `egui-hint`; `egui::Window` берёт тот же `window_fill`. Прежний вид: `style.visuals.window_fill = palette.ground.to_color32()` после `style_onto`.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); `Visuals::code.bg_color` вместо удалённого `code_bg_color`, канвас — `ColorImage::resolution()`/`pixels()`.
### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.

### Удаление устаревшего (2026-10-13)

- **Ломающее:** `ThemePalette::hover_fill` / `active_fill` удалены ->
  `widget_hover_fill` / `widget_pressed_fill` (или
  `mix(surface, accent, hover_mix())` / `active_mix()`).
- **Ломающее:** `ThemePalette::on_status` удалён -> `on_accent`.
- **Ломающее:** `ThemePalette::derived_semantic` / `categorical` / `special`
  удалены -> `SemanticTokens::derive(&palette)` (`.categorical`, `.special`).
- **Ломающее:** `Canvas::uv` удалён -> `uv_at_scale(rect, pixels_per_point)`.
- **Ломающее:** `canvas::decode_png` больше не публичная (внутри крейта —
  только для тестов); холст грузится через `Canvas::load` / `Canvas::from_pack`.
- Пример `theme-demo` собран на `PACK.apply` и `Canvas::from_pack`.

### Фокус и цвета на акценте (2026-10-12)

- Принято осознанно: у egui точка `RadioButton` и треугольник
  `CollapsingHeader` рисуются цветом текста виджета, поэтому при наведении они
  становятся акцентными (текст hover — `link()`). Это крошечные глифы, а не
  заливка фона кнопки.

- Новые производные методы `ThemePalette` (литералы паков не менялись):
  `accent_fill()` / `on_accent()` — заливка и чернила под акцентный контент
  (`cta`/`cta_ink`, если держат 4.5:1; иначе акцент, сдвинутый к чёрному до
  4.5:1 с белым); `status_fill(Status)` / `on_status()` — заливки ok/warn/danger
  под текст (цвет статуса сдвинут к чёрному до 4.5:1); `widget_hover_fill()`,
  `widget_pressed_fill()` — hover на 6 % к светлому полюсу, нажатие на 12 % к
  чёрному, без примеси акцента; `outline()` — `hair` до 3:1. Новый enum `Status`.
  Причина: SlateRider красил чёрным текст на акценте/статусах — акцент
  `#5B9BD5` даёт 2.96:1 с белым и 2.32:1 с `ink`, любой автоподбор брал почти
  чёрный.
- `visuals`: hover/нажатие больше не заливаются акцентом (hover — светлее покоя,
  нажатие — темнее), текст hover — `link()`, рамка — акцент 1 px, рамка
  покоя — `outline()` (≥ 3:1), `expansion` явно 0. Текст нажатого виджета —
  `ink`: в egui это и `strong_text_color()`, поэтому `ui.strong(..)` не меняет цвет.
- `link()` дополнительно держит 4.5:1 на заливках hover/нажатия.
  `hover_fill()` / `active_fill()` (с примесью акцента) не изменены — для
  потребителей.

### Смысловые токены потребителя (VectRE UI-6 №1, 2026-10-12)

- `SemanticTokens { categorical: [Rgba8; 8], special }` — отдельная структура:
  поля `ThemePalette` не менялись, литералы потребителей остаются рабочими.
  `SemanticTokens::derive(&palette)` и `ThemePalette::derived_semantic()` /
  `categorical()` / `special()` выводят токены детерминированно (фиксированные
  тона, светлота под >= 3:1 на фонах); `derive_categorical` / `derive_special`
  — то же по списку фонов.
- Все четыре пака публикуют явные токены (`SEMANTIC` в крейте пака): 8 категорий (красный, оранжевый,
  жёлтый, зелёный, бирюзовый, голубой, синий, фиолетовый) и пурпурный
  `special`; каждый >= 3:1 на `ground`/`surface`/`well`, попарно ΔE >= 18.
- `ThemePalette::derived_semantic()` (бывш. `semantic()`, имя подчёркивает
  вывод): константы паков `SEMANTIC` — кэш, тест `pack_semantic_consts_equal_derived`
  сверяет их с выводом. `LogLevel` помечен `#[non_exhaustive]`. Поиск светлоты
  `derive_categorical` больше не выходит за `0..=1` на светлых фонах; документ:
  3:1 и ΔE проверены только на поставляемых паках, для произвольных фонов
  подбор может выродиться.
- `ThemePalette::level_tint(LogLevel) -> (bg, fg)` — подложка строки журнала
  trace/debug/info/warn/error (`surface` + статусный цвет) и чернила >= 4.5:1.
- Новое: `LogLevel`, `delta_e` (CIE76), `derive_categorical`, `derive_special`, `SemanticTokens`,
  `CATEGORICAL_MIN_CONTRAST`, `CATEGORICAL_MIN_DELTA_E`; тесты
  `tests/semantic.rs`.

### Canvas: границы и DPI (2026-10-08)

- `paint`/`paint_tinted` учитывают фактический PPP: texel соответствует
  физическому пикселю. Новый `uv_at_scale` задаёт масштаб явно; `uv` сохраняет
  прежнюю PPP=1 семантику. Невалидная geometry/extent/scale и overflow не
  публикуют image mesh, public UV возвращает конечный пустой rect.
- `Canvas::load` ограничивает PNG dimensions текущим backend max_texture_side
  до pixel decoding; неподдерживаемый размер возвращает Err вместо debug panic
  при upload. Standalone `decode_png` сохраняет стандартные decoder limits;
  это не общий лимит CPU/GPU памяти.
- Исправлена документация texture name: это метка, не ключ дедупликации.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено

- `style(&palette) -> Style` — готовый стиль палитры (`Style::default()` +
  `visuals`), `style_onto(&mut Style, &palette)` — только visuals поверх
  стиля хоста, `preference(&palette)` — `ThemePreference` под палитру,
  `ThemePack::style()`. `apply` не изменился (тест
  `style_matches_apply_on_default_context`). Заявка E-NxT, п. 2.
- `tests/contrast.rs` и пример `theme-demo` охватывают пак Slate Rider.
- Токен `ThemePalette::selection_ink` — цвет текста на выделении.
- Производные цвета палитры (единый источник для `Visuals` и мостов
  `egui-theme-kit`): `selection_alpha`, `selection_fill`, `hover_mix`,
  `hover_fill`, `hover_overlay`, `active_mix`, `active_fill`, `link`.
- Цветовые утилиты: `contrast_ratio` (WCAG 2.x), `readable_on`, `mix`,
  `Rgba8::lerp`, `Rgba8::over`, `Rgba8::relative_luminance`.
- `compact_spacing(&mut Style)` — прежние плотные отступы, отдельно от
  `apply`.
- Тест `tests/contrast.rs`: пороги WCAG для каждого пака.
- README и этот журнал.

### Исправлено

- `selection.stroke` был акцентом: egui красит им выделенный текст, контраст
  акцента на заливке выделения — 1.94…3.42:1. Теперь — `selection_ink`
  (≥ 4.5:1).
- `hyperlink_color` — `link()` (акцент, доведённый до 4.5:1), а не сырой
  акцент (3.02…3.98:1 на фоне).
- Заливка выделения светлой темы: альфа 60, как в мостах kit (было 48 в
  `Visuals` и 60 в мостах).
- Документация: README переведён на английский (как у остальных крейтов
  workspace) и дополнен по коду — `ThemePack` и его методы,
  `selection_alpha`/`hover_mix`/`active_mix`, API `Canvas`
  (`load`, `from_pack`, `paint_tinted`, `uv`, `decode_png`); раздел о
  контрасте уточнён по `tests/contrast.rs` (ссылка — среди текстовых
  токенов, проверяются и текстовые слоты `Visuals`, `ok` — на
  `ground`/`surface`).

### Изменено (совместимость)

- `apply` больше не подменяет весь `Style` на `Style::default()`: меняются
  только `visuals`. Шрифты, отступы и `interaction` потребителя сохраняются;
  прежние отступы — `compact_spacing`.
- `ThemePalette` получил поле `selection_ink` — литералы палитры нужно
  дополнить.

## 0.1.0

Первая версия: `Rgba8`, `ThemePalette`, `ThemePack`, `visuals`/`apply`,
`Canvas`.
