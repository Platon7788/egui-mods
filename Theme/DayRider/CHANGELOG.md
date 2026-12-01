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

- Фича `canvas` (по умолчанию включена): без неё ~2.3 МБ `CANVAS_PNG` не
  попадают в бинарь, `PACK.canvas_png == None`.
- Токен `selection_ink = #12304F` (текст на выделении, 8.61:1 и выше).
- README и этот журнал.
- Тест `ground_matches_canvas_intent` — как у остальных паков.

### Исправлено

- Документация: README переведён на английский и дополнен (`apply`,
  реэкспорты `apply_palette`/`visuals`). Контраст `selection_ink` в этом
  журнале был посчитан для альфы выделения 70 (тёмные паки) — 8.24:1; у
  светлой темы альфа 60, худший фон `well` — 8.61:1.

### Изменено

- Контраст WCAG AA (≥ 4.5:1 на ground/surface/well; худший фон — well):
  - `muted` `#8A95A3` → `#5F6A79` (на well 2.56 → 4.63);
  - `ink_dim` `#5A6674` → `#4E5965` (на well 4.94 → 6.02) — ступени
    текста остаются различимы;
  - `warn` `#C9922A` → `#88631C` (на surface 2.75 → 5.46, на well 4.60);
  - `danger` `#C94A4A` → `#BE3939` (на well 3.88 → 4.62);
  - `accent` = `cta` `#3D7EB8` → `#3B7AB2`: белый `cta_ink` 4.31 → 4.55;
  - `ok` `#2FA36B` → `#2B9663` (нетекстовые метки на ground 2.95 → 3.44).
- `egui-theme` подключается с `default-features = false`.

## 0.1.0

Первая версия.
