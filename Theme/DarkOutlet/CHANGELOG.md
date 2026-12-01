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
- Токен `selection_ink = #E8F0FC` (текст на выделении, 10.24:1 и выше).
- README и этот журнал.
- Генератор холста `scripts/gen_canvas.py` (как у остальных паков):
  ячейка 4×4 из трёх серых, восстановлена по поставляемому тайлу и
  воспроизводит его попиксельно; тест `ground_matches_canvas_intent`.

### Исправлено

- Документация: README переведён на английский и дополнен (`apply`,
  реэкспорты `apply_palette`/`visuals`, размер тайла 128×128, у пака нет
  скрипта-генератора канваса).

### Изменено

- Контраст WCAG AA (≥ 4.5:1 на ground/surface/well):
  - `muted` `#686868` → `#8C8C8C` (на surface 2.79 → 4.62);
  - `ink_dim` `#8C8C8C` → `#A1A1A1` (4.62 → 6.01) — чтобы ступени
    ink > ink_dim > muted остались различимы;
  - `danger` `#C84A4A` → `#D36E6E` (на surface 3.35 → 4.60).
- `egui-theme` подключается с `default-features = false`.

## 0.1.0

Первая версия.
