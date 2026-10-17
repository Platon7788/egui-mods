# Changelog

## Не выпущено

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
- Замена внешнего `egui_material_icons` 0.8 (под egui 0.37 не выпущен) у
  потребителей workspace; таблица миграции — README.
