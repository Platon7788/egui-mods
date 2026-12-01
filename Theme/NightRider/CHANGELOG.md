# Changelog

## Не выпущено

- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах).
### egui 0.37 (2026-10-17)

- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.

### Удаление устаревшего (2026-10-13)

- **Ломающее:** удалены `apply(ctx)`, `apply_palette`, `visuals` и `NAME`.
  Миграция: `apply(ctx)` -> `PACK.apply(ctx)`; `apply_palette` / `visuals` ->
  `egui_theme::apply` / `egui_theme::visuals(&PALETTE)`; `NAME` -> `PACK.name`.

### Смысловые токены (2026-10-12)

- `pub const SEMANTIC: SemanticTokens` — явные `categorical` (8 цветов) и
  `special` (пурпур); >= 3:1 на фонах пака, попарно ΔE >= 18 (тесты в `egui-theme`).

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Добавлено

- Фича `canvas` (по умолчанию включена): без неё `CANVAS_PNG` не
  собирается, `PACK.canvas_png == None`.
- Токен `selection_ink = #E0E8F4` (текст на выделении, 8.50:1 и выше).
- README и этот журнал.

### Исправлено

- Документация: README переведён на английский и дополнен (`apply`,
  реэкспорты `apply_palette`/`visuals`, размер тайла 96×56).

### Изменено

- Контраст WCAG AA (≥ 4.5:1 на ground/surface/well):
  - `muted` `#787878` → `#999999` (на surface 2.99 → 4.63);
  - `danger` `#C06058` → `#CF8680` (на surface 3.18 → 4.63).
- `egui-theme` подключается с `default-features = false`: декодер фона
  больше не включается паком принудительно.

## 0.1.0

Первая версия.
