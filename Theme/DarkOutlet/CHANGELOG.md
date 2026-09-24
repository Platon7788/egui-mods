# Changelog

## Не выпущено

### Добавлено

- Фича `canvas` (по умолчанию включена): без неё `CANVAS_PNG` не
  собирается, `PACK.canvas_png == None`.
- Токен `selection_ink = #E8F0FC` (текст на выделении, 10.24:1 и выше).
- README и этот журнал.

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
