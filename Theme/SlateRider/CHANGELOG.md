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

- Пак **Slate Rider** (`id = "slate-rider"`) — родная палитра NxT из
  Dear ImGui-темы оригинала (`Dear-imgui-custom-mod/crate/src/theme/dark.rs`),
  заявка E-NxT (`docs/E-NXT-FEEDBACK.md`, п. 1). Фоны и акцент — как в
  оригинале.
- Контраст WCAG AA (≥ 4.5:1 на ground/surface/well), тот же тон, светлее:
  - `muted` `#8A92A1` → `#979FAC` (на surface 3.93 → 4.61);
  - `danger` `#E06060` → `#E78282` (на surface 3.52 → 4.64).
- CTA: `cta = #3078BA` (акцент темнее, тот же тон), `cta_ink = #FFFFFF` —
  4.64:1 (у оригинала `FG` на `ACCENT` — 2.32:1).
- Фон `CANVAS_PNG` (фича `canvas`, по умолчанию включена): точечная сетка
  64×64 в тоне `hair` — точка каждые 8 px, крестик 5×5 в узле через 64 px;
  генератор `scripts/gen_canvas.py`. Тесты размера, классов пикселей и
  бесшовности.
