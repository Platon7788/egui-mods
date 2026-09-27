# Changelog

## Не выпущено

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
