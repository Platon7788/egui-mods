# Changelog

## Не выпущено

- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах).
### 0.1.0 (2026-10-17) — новый крейт

- Значки Material Symbols Rounded (заполненный стиль): `icons::ICON_*` для всех
  значков шрифта, генерация при сборке из таблицы кодов рядом со шрифтом.
- `install(ctx)` — шрифт через egui 0.37 `FontProvider`: основной в семействе
  `egui-icons`, запасной в конце Proportional и Monospace; переживает
  `Context::set_fonts`, повторный вызов ничего не делает. `font_insert()` для
  своих `FontDefinitions`.
- `Icon` (`codepoint`, `rich_text`, `family`, `role`, `color`), `icon_button`.
- `IconRole` (создание, правка, откат, удаление) по таблице значков и
  `IconTheme` — цвета ролей в контексте; мост `egui_theme_kit::widgets::icon_theme`
  (фича `icons`), `ActiveTheme` ставит тему пака сам.
- Без вертикальной поправки шрифта (у egui_material_icons было +0.05): значок по центру строки в пределах полупикселя на кеглях 12–24 и масштабах 100–150 % (`tests/centering.rs`; +0.05 сдвигал на 2 px).
- Замена внешнего `egui_material_icons` 0.8 (под egui 0.37 не выпущен) у
  потребителей workspace; таблица миграции — README.
