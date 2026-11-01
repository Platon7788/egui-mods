# Changelog

## Не выпущено

- Каркас крейта: `NavStyle` (метрики и цвета, `from_visuals`), `Side`, единая ось значков (`icon_axis`, `row_geom`).
- Модель `Nav`/`Group`/`Item` (`Glyph`, `Badge`, `NavId`: явный `with_id` или путь подписей с номером повтора), `Nav::find`/`flatten`, сохраняемое `NavState` и `NavMode` (режим и ширина по ключу вида; `serde` за фичей).
