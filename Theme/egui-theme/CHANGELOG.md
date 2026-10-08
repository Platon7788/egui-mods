# Changelog

## Не выпущено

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
